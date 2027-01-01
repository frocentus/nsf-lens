//! What the names in a script stand for.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::lexer::{self, Kind, Token};
use super::objects::Object;
use super::suggest::Search;
use super::{Found, Problem, Severity, Sources};
use crate::script_compiler::classes;

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    /// Nothing is reported about it.
    Unknown,
    Variant,
    Integer,
    Long,
    Single,
    Double,
    Currency,
    String,
    Boolean,
    Byte,
    /// The result of an operation: a number or text.
    Scalar,
    Nothing,
    Null,
    /// A class or a type of the user, by its name in upper case.
    Named(String),
    /// A method without a result.
    None,
}

impl Type {
    /// Whether it is certainly no object, array or list.
    pub fn is_scalar(&self) -> bool {
        !matches!(
            self,
            Type::Unknown | Type::Variant | Type::Nothing | Type::Named(_) | Type::None
        )
    }

    pub fn is_number(&self) -> bool {
        self.is_scalar() && !matches!(self, Type::String | Type::Scalar | Type::Null)
    }

    pub fn from_suffix(suffix: char) -> Self {
        match suffix {
            '%' => Type::Integer,
            '&' => Type::Long,
            '!' => Type::Single,
            '#' => Type::Double,
            '@' => Type::Currency,
            _ => Type::String,
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "INTEGER" => Type::Integer,
            "LONG" => Type::Long,
            "SINGLE" => Type::Single,
            "DOUBLE" => Type::Double,
            "CURRENCY" => Type::Currency,
            "STRING" => Type::String,
            "BOOLEAN" => Type::Boolean,
            "BYTE" => Type::Byte,
            "VARIANT" => Type::Variant,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    One,
    /// The number of dimensions, if it is known.
    Array(Option<usize>),
    List,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    pub type_: Type,
    pub shape: Shape,
    /// An array whose size cannot change, or the name of a `ForAll`.
    pub is_fixed: bool,
    /// A string with a length, such as `String * 5`.
    pub has_length: bool,
}

impl Variable {
    pub fn new(type_: Type) -> Self {
        Self {
            type_,
            shape: Shape::One,
            is_fixed: false,
            has_length: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Constant {
    Number(f64),
    Text(String),
}

#[derive(Debug, Clone)]
pub struct Parameter {
    pub name: String,
    pub variable: Variable,
    pub is_by_value: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Sub,
    Function,
    PropertyGet,
    PropertySet,
}

#[derive(Debug, Clone)]
pub struct Procedure {
    pub role: Role,
    pub name: String,
    pub parameters: Vec<Parameter>,
    /// Written in another language, so the types of arguments are not checked.
    pub is_foreign: bool,
    pub result: Variable,
}

#[derive(Debug, Clone)]
pub struct Property {
    pub variable: Variable,
    pub can_get: bool,
    pub can_set: bool,
    pub has_parameters: bool,
}

#[derive(Debug, Clone)]
pub enum Meaning {
    Variable(Variable),
    Constant(Type, Option<Constant>),
    Procedure(Rc<Procedure>),
    Property(Property),
}

#[derive(Debug, Clone)]
pub struct Named {
    pub meaning: Meaning,
    /// Written with `Public` or `Private`.
    pub is_public: Option<bool>,
    /// The place of the declaration.
    pub at: usize,
}

#[derive(Debug, Default)]
pub struct Class {
    pub base: Option<String>,
    /// A type of the user has only variables.
    pub is_record: bool,
    pub members: HashMap<String, Named>,
    /// Written with `Public` or `Private`.
    pub is_public: Option<bool>,
    /// The place of the declaration.
    pub at: usize,
}

/// What a script declares outside of its procedures.
#[derive(Debug, Default)]
pub struct Module {
    pub names: HashMap<String, Named>,
    pub classes: HashMap<String, Rc<Class>>,
    pub is_public: bool,
    /// All names need a declaration.
    pub needs_declarations: bool,
    /// Names get other types by their first letter.
    pub has_letters: bool,
    pub uses: Vec<(String, Token)>,
    /// It has `UseLSX`, whose classes are not known.
    pub has_extensions: bool,
    /// It has `UseLSX "*javacon"`, or loads a library with Java code.
    pub has_java: bool,
    /// Private names can be used, too, as the script is another part of the same.
    pub is_open: bool,
    /// How names are written, only for suggestions.
    pub spelling: HashMap<String, String>,
}

impl Module {
    pub fn read(tokens: &[Token]) -> Self {
        let mut checker = Checker::new(tokens);
        checker.is_quiet = true;
        checker.is_complete = false;
        checker.check_module();
        checker.own
    }

    pub fn is_visible(&self, is_public: Option<bool>) -> bool {
        self.is_open || is_public.unwrap_or(self.is_public)
    }
}

/// What is known about the class of an object.
#[derive(Clone)]
pub enum ClassOf {
    Own(Rc<Class>),
    Notes(&'static classes::Class),
    /// It exists, but its members are not known.
    Opaque,
    Missing,
}

/// The procedure whose lines are read.
#[derive(Debug, Default)]
pub struct Body {
    pub names: HashMap<String, Meaning>,
    /// Names of `ForAll`. They have no meaning outside of its lines.
    pub aliases: HashSet<String>,
    pub labels: HashSet<String>,
    pub procedure: Option<Rc<Procedure>>,
    /// Its first token.
    pub begin: usize,
}

/// The declarations of a script that another one uses.
#[derive(Debug)]
pub struct OtherScript {
    module: Module,
    includes: Vec<(String, Token)>,
    /// Nothing in it can declare more.
    is_whole: bool,
}

/// The text of a script, and whether all its names can be used.
type Key = (String, bool);

impl OtherScript {
    pub fn module(&self) -> &Module {
        &self.module
    }
}

/// Scripts that were read before, as script libraries can be long.
#[derive(Debug, Default)]
pub struct Known {
    /// Each has the round in which it was needed last.
    scripts: RefCell<HashMap<Key, (Rc<OtherScript>, u64)>>,
    round: Cell<u64>,
}

impl Known {
    fn read(&self, source: String, is_open: bool) -> Rc<OtherScript> {
        let round = self.round.get();
        let mut scripts = self.scripts.borrow_mut();
        let entry = scripts.entry((source, is_open)).or_insert_with_key(|key| {
            let read = lexer::read(&key.0);
            let mut module = Module::read(&read.tokens);
            module.is_open = is_open;
            module.spell(&key.0, &read.tokens);
            let script = OtherScript {
                is_whole: !module.has_extensions,
                includes: read.includes,
                module,
            };
            (Rc::new(script), round)
        });
        entry.1 = round;
        entry.0.clone()
    }

    /// Begins another check. What was not needed lately is forgotten.
    pub fn next_round(&self) {
        let round = self.round.get() + 1;
        self.round.set(round);
        let mut scripts = self.scripts.borrow_mut();
        scripts.retain(|_, (_, used)| *used + KEPT_ROUNDS > round);
    }
}

const KEPT_ROUNDS: u64 = 20;

pub struct Checker<'a> {
    pub tokens: &'a [Token],
    pub at: usize,
    pub problems: Vec<Problem>,
    /// Only the declarations are read, and mistakes are not reported.
    pub is_quiet: bool,
    /// All names from other scripts are known.
    pub is_complete: bool,
    /// The classes for Java are there.
    pub has_java: bool,
    /// The script belongs to a form or to actions, which forms can share.
    pub is_part: bool,
    pub own: Module,
    /// The own classes and types whose declaration has been read.
    pub declared: HashSet<String>,
    pub others: Vec<Rc<OtherScript>>,
    /// The name of each of them.
    pub origins: Vec<String>,
    /// The public names of the libraries, with the one that has each.
    pub in_libraries: HashMap<String, String>,
    pub body: Option<Body>,
    /// The class whose lines are read.
    pub class: Option<String>,
    /// The objects of `With`.
    pub with: Vec<(Type, Option<Object>)>,
    /// In a statement, the names in front end here, as values follow.
    pub stop: Option<usize>,
    /// How deep the expression or statement is that is read.
    pub depth: usize,
    /// Only for suggestions.
    pub search: Option<Box<Search<'a>>>,
}

/// The mistake has been reported.
#[derive(Debug)]
pub struct Reported;
pub type Result<T> = std::result::Result<T, Reported>;

impl<'a> Checker<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        Self {
            tokens,
            at: 0,
            problems: Vec::new(),
            is_quiet: false,
            is_complete: true,
            has_java: false,
            is_part: false,
            own: Module::default(),
            declared: HashSet::new(),
            others: Vec::new(),
            origins: Vec::new(),
            in_libraries: HashMap::new(),
            body: None,
            class: None,
            with: Vec::new(),
            stop: None,
            depth: 0,
            search: None,
        }
    }

    /// Reads the declarations of the libraries, also of those that these use.
    pub fn load(&mut self, includes: &[(String, Token)], sources: &dyn Sources, known: &Known) {
        let mut waiting: Vec<_> = self.own.uses.clone();
        waiting.reverse();
        let mut done = HashSet::new();
        self.is_complete &= !self.own.has_extensions;
        self.has_java = self.own.has_java;
        if let Some(globals) = sources.globals() {
            self.is_part = true;
            let script = known.read(globals, false);
            self.is_complete &= script.is_whole;
            self.has_java |= script.module.has_java;
            self.include(&script.includes, sources, known, None);
            let uses = script.module.uses.iter();
            waiting.splice(0..0, uses.map(|(name, place)| (name.clone(), far(place))));
            self.others.push(script);
            self.origins.push("Globals".to_owned());
        }
        self.include(includes, sources, known, Some(()));
        let mut used = None;
        while let Some((name, place)) = waiting.pop() {
            let is_here = place.end != 0;
            if is_here {
                used = Some(place.clone());
            }
            if !done.insert(name.to_uppercase()) {
                continue;
            }
            match sources.library(&name) {
                Found::Source(source) => {
                    let script = known.read(source, false);
                    self.is_complete &= script.is_whole;
                    self.has_java |= script.module.has_java;
                    self.include(&script.includes, sources, known, None);
                    let uses = script.module.uses.iter().rev();
                    waiting.extend(uses.map(|(name, place)| (name.clone(), far(place))));
                    self.add_library(&name, &script.module, used.as_ref());
                    self.others.push(script);
                    self.origins.push(name);
                }
                Found::Java => self.has_java = true,
                Found::Missing => {
                    self.is_complete = false;
                    if is_here {
                        let message = format!("there is no script library \"{name}\"");
                        self.report(&place, &message, Severity::Error);
                    }
                }
                Found::Unknown => {
                    self.is_complete = false;
                    if is_here {
                        let message = format!(
                            "the script library \"{name}\" cannot be read here, so unknown names \
                             are not reported"
                        );
                        self.report(&place, &message, Severity::Information);
                    }
                }
            }
        }
    }

    /// Notes refuses two libraries with the same public name.
    fn add_library(&mut self, library: &str, module: &Module, place: Option<&Token>) {
        let mut twice: Vec<(&String, String)> = Vec::new();
        for (name, named) in &module.names {
            if module.is_visible(named.is_public) {
                let known = self.in_libraries.insert(name.clone(), library.to_string());
                twice.extend(known.map(|other| (name, other)));
            }
        }
        if let (Some((name, other)), Some(place)) = (twice.iter().min(), place) {
            let message =
                format!("{name} is public in the script libraries \"{other}\" and \"{library}\"");
            self.report(place, &message, Severity::Error);
        }
    }

    fn include(
        &mut self,
        includes: &[(String, Token)],
        sources: &dyn Sources,
        known: &Known,
        is_here: Option<()>,
    ) {
        for (name, place) in includes {
            match sources.include(name) {
                Found::Source(source) => {
                    let script = known.read(source, true);
                    // A part of a procedure can be in it, too.
                    let has_names = !script.module.names.is_empty();
                    self.is_complete &= script.includes.is_empty() && has_names;
                    self.has_java |= script.module.has_java;
                    self.others.push(script);
                    self.origins.push(name.clone());
                }
                Found::Missing if is_here.is_some() => {
                    let message = format!("there is no file \"{name}\"");
                    self.report(place, &message, Severity::Error);
                    self.is_complete = false;
                }
                _ => {
                    self.is_complete = false;
                    if is_here.is_some() {
                        let message = format!(
                            "the file \"{name}\" for %INCLUDE cannot be read here, so unknown names \
                             are not reported"
                        );
                        self.report(place, &message, Severity::Information);
                    }
                }
            }
        }
    }

    pub fn report(&mut self, place: &Token, message: &str, severity: Severity) {
        if !self.is_quiet {
            self.problems.push(Problem {
                line: place.line,
                start: place.start,
                end: place.end.max(place.start + 1),
                message: message.to_string(),
                severity,
            });
        }
    }

    /// Reports a mistake at a token, after which the statement can go on.
    pub fn note(&mut self, at: usize, message: &str) {
        if let Some(place) = self.tokens.get(at.min(self.tokens.len().saturating_sub(1))) {
            let place = place.clone();
            self.report(&place, message, Severity::Error);
        }
    }

    /// Reports what may be a mistake.
    pub fn inform(&mut self, at: usize, message: &str) {
        if let Some(place) = self.tokens.get(at) {
            let place = place.clone();
            self.report(&place, message, Severity::Information);
        }
    }

    /// Reports a mistake after which the rest of the statement has no meaning.
    pub fn fail<T>(&mut self, at: usize, message: &str) -> Result<T> {
        self.note(at, message);
        Err(Reported)
    }

    pub fn kind(&self) -> &'a Kind {
        self.tokens.get(self.at).map_or(&Kind::End, |t| &t.kind)
    }

    pub fn word(&self) -> &'a str {
        self.word_at(self.at)
    }

    pub fn word_at(&self, at: usize) -> &'a str {
        self.tokens.get(at).and_then(Token::word).unwrap_or("")
    }

    pub fn is(&self, symbol: &str) -> bool {
        self.is_at(self.at, symbol)
    }

    pub fn is_at(&self, at: usize, symbol: &str) -> bool {
        self.tokens.get(at).is_some_and(|t| t.is(symbol))
    }

    pub fn is_end(&self) -> bool {
        self.tokens.get(self.at).map_or(true, Token::is_end)
    }

    pub fn take(&mut self, symbol: &str) -> bool {
        let is = self.is(symbol);
        self.at += usize::from(is);
        is
    }

    pub fn take_word(&mut self, word: &str) -> bool {
        let is = self.word() == word;
        self.at += usize::from(is);
        is
    }

    pub fn expect(&mut self, symbol: &str) -> Result<()> {
        match self.take(symbol) {
            true => Ok(()),
            false => self.missing(&format!("'{symbol}'")),
        }
    }

    pub fn expect_word(&mut self, word: &str) -> Result<()> {
        match self.take_word(word) {
            true => Ok(()),
            false => {
                let word = word[..1].to_string() + &word[1..].to_lowercase();
                self.could_be(&[&word]);
                self.missing(&word)
            }
        }
    }

    /// Something else is expected at this place.
    pub fn missing<T>(&mut self, what: &str) -> Result<T> {
        self.could_be_missing(what);
        // At the end of a line there is nothing to mark but the last token.
        let at = match self.is_end() && self.at > 0 && !self.tokens[self.at - 1].is_end() {
            true => self.at - 1,
            false => self.at,
        };
        let message = match self.is_end() {
            true => format!("{what} is missing after this"),
            false => format!("{what} is expected here"),
        };
        self.fail(at, &message)
    }

    /// What a name stands for, and whether it is a private one of another script.
    pub fn meaning(&self, name: &str) -> Option<Meaning> {
        if let Some(body) = &self.body {
            if let Some(meaning) = body.names.get(name) {
                return Some(meaning.clone());
            }
        }
        let is_word = super::words::is_reserved(name);
        if let (Some(class), false) = (&self.class, is_word) {
            if let Ok(Some(member)) = self.member(class, name) {
                return Some(member.meaning);
            }
        }
        if let Some(named) = self.own.names.get(name) {
            return Some(named.meaning.clone());
        }
        let mut others = self.others.iter().filter_map(|script| {
            let module = &script.module;
            let named = module.names.get(name)?;
            module
                .is_visible(named.is_public)
                .then(|| named.meaning.clone())
        });
        others.next()
    }

    pub fn class_of(&self, name: &str) -> ClassOf {
        if let Some(class) = self.own.classes.get(name) {
            return ClassOf::Own(class.clone());
        }
        for script in &self.others {
            if let Some(class) = script.module.classes.get(name) {
                // Members can have a type that is private in its library.
                return ClassOf::Own(class.clone());
            }
        }
        if let Some(index) = classes::find(name) {
            let class = classes::class(index);
            if class.library == classes::Library::Java && !self.has_java {
                return match self.is_complete {
                    true => ClassOf::Missing,
                    false => ClassOf::Opaque,
                };
            }
            return match classes::has_members(index) || class.has_items {
                true => ClassOf::Notes(class),
                false => ClassOf::Opaque,
            };
        }
        match super::words::is_class(name) || !self.is_complete {
            true => ClassOf::Opaque,
            false => ClassOf::Missing,
        }
    }

    /// Whether this is certainly an object of a class.
    pub fn is_object(&self, type_: &Type) -> bool {
        match type_ {
            Type::Named(name) => match self.class_of(name) {
                ClassOf::Own(class) => !class.is_record,
                ClassOf::Notes(_) => true,
                ClassOf::Opaque => classes::find(name).is_some() || super::words::is_class(name),
                ClassOf::Missing => false,
            },
            _ => false,
        }
    }

    /// A member of a class of the user or of those that it extends. An error
    /// means that one of these is not known.
    pub fn member(&self, class: &str, name: &str) -> std::result::Result<Option<Named>, ()> {
        let mut class = class.to_string();
        for _ in 0..50 {
            let ClassOf::Own(found) = self.class_of(&class) else {
                return Err(());
            };
            if let Some(member) = found.members.get(name) {
                return Ok(Some(member.clone()));
            }
            match &found.base {
                Some(base) => class.clone_from(base),
                None => return Ok(None),
            }
        }
        Err(())
    }

    /// Whether an object of one class can be in a variable of the other.
    pub fn are_related(&self, one: &str, other: &str) -> bool {
        one == other || self.extends(one, other) || self.extends(other, one)
    }

    pub fn extends(&self, class: &str, base: &str) -> bool {
        let mut class = class.to_string();
        for _ in 0..50 {
            if class == base {
                return true;
            }
            match self.class_of(&class) {
                ClassOf::Own(found) => match &found.base {
                    Some(next) => class.clone_from(next),
                    // What the other one is cannot matter any more, if it is known.
                    None => return matches!(self.class_of(base), ClassOf::Missing),
                },
                ClassOf::Notes(found) => {
                    return match self.class_of(base) {
                        ClassOf::Notes(base) => {
                            let places = (classes::find(found.name), classes::find(base.name));
                            matches!(places, (Some(found), Some(base))
                                if classes::comes_from(found, base))
                        }
                        ClassOf::Own(_) => false,
                        _ => true,
                    }
                }
                _ => return true,
            }
        }
        true
    }
}

/// The place of something in another script, which cannot be shown here.
fn far(place: &Token) -> Token {
    Token {
        end: 0,
        start: 0,
        ..place.clone()
    }
}

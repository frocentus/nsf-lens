//! Finds out what could be written at a place of a script.
//!
//! For this, the word or text at the place gets another name. The check reads the
//! script as always, and remembers what it knows when it comes to that name.

use std::collections::{HashMap, HashSet};

use super::expressions::{name_of, type_of, Callee, Value};
use super::items::Items;
use super::java::{JavaPlace, JavaTypes};
use super::lexer::{self, Kind, Token, Tokens};
use super::names;
use super::objects::Variables;
use super::scope::{
    Checker, ClassOf, Constant, Known, Meaning, Module, Procedure, Role, Shape, Type, Variable,
};
use super::{is_script_of_globals, Scripts, Sources};
use crate::script_compiler::classes::{self, events, Slot};
use crate::script_compiler::{class_constants, types};

/// What a suggested name stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptNameKind {
    Variable,
    Constant,
    /// A Sub, or a function of the script or the language.
    Function,
    /// A member of an object.
    Field,
    Property,
    Method,
    Class,
    /// A type with `Type`, or one of the language.
    Type,
    Event,
    Label,
    Library,
    Keyword,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptName {
    pub text: String,
    pub kind: ScriptNameKind,
    /// Its type or arguments.
    pub detail: String,
    /// The script library that it is from, or the file.
    pub origin: String,
    /// Lower ones are nearer to the place.
    pub rank: usize,
}

/// What could be written at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggestions {
    Names(Vec<ScriptName>),
    Java(JavaPlace),
}

/// A place in a line, with the word or text that is there already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptSpot {
    pub place: Suggestions,
    /// In units of UTF-16, without quotation marks.
    pub start: usize,
    pub end: usize,
}

/// A procedure or method with its parameters, such as `Left(text, count)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallForm {
    pub text: String,
    /// The places of the parameters in the text, in units of UTF-16.
    pub parameters: Vec<(usize, usize)>,
}

/// What is called around a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCall {
    pub forms: Vec<CallForm>,
    /// The form that fits to the arguments.
    pub form: usize,
    /// The argument at the place.
    pub argument: usize,
}

/// The name that the place gets.
pub const HERE: &str = "ZZ_NSF_LENS_IS_HERE";

/// Functions can return what other procedures have set, and so on.
const MOST_ROUNDS: usize = 5;

/// What is looked for, and what is known of the variables so far.
pub struct Search<'a> {
    pub types: &'a dyn JavaTypes,
    pub sources: &'a dyn Sources,
    pub lines: Vec<&'a str>,
    /// By their names, only those that were set in the procedure that is read.
    pub now: Variables,
    /// Those outside of procedures, as the last time that the script was read.
    pub everywhere: Variables,
    /// The same for this time. If two differ, it is not known.
    pub found: Variables,
    pub place: Option<Suggestions>,
    /// Whether the place can also have the name of an item.
    pub items: Option<Items>,
    /// The items whose names follow a point in the script.
    pub used_items: Vec<String>,
    /// Nothing that is set further below can change the place.
    is_certain: bool,
    call: Option<ScriptCall>,
}

/// A script with a place in it.
#[derive(Clone, Copy)]
pub struct Cursor<'a> {
    pub source: &'a str,
    pub line: usize,
    pub character: usize,
}

/// What else the search needs.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub sources: &'a dyn Sources,
    pub known: &'a Known,
    pub types: &'a dyn JavaTypes,
}

/// Finds out what could be written at a place of a script.
pub fn spot(cursor: Cursor, around: Around) -> Option<ScriptSpot> {
    let (source, start, end) = marked(cursor, false)?;
    let place = search(&source, around, |search| search.place.take())?;
    Some(ScriptSpot { place, start, end })
}

/// Finds the procedure or method in whose arguments a place is.
pub fn call(cursor: Cursor, around: Around) -> Option<ScriptCall> {
    let (source, ..) = marked(cursor, true)?;
    search(&source, around, |search| search.call.take())
}

fn search<T>(
    source: &str,
    around: Around,
    mut result: impl FnMut(&mut Search) -> Option<T>,
) -> Option<T> {
    let read = lexer::read(source);
    let mut everywhere = Variables::new();
    for round in 1.. {
        // Now it is known what is set further below.
        let mut search = follow(source, &read, around, everywhere);
        let is_last = search.is_certain || search.found == search.everywhere;
        if is_last || round == MOST_ROUNDS {
            return result(&mut search);
        }
        everywhere = search.found;
    }
    None
}

fn follow<'a>(
    source: &'a str,
    read: &'a Tokens,
    around: Around<'a>,
    everywhere: Variables,
) -> Search<'a> {
    let mut checker = Checker::new(&read.tokens);
    checker.own = Module::read(&read.tokens);
    checker.own.spell(source, &read.tokens);
    checker.load(&read.includes, around.sources, around.known);
    checker.search = Some(Box::new(Search {
        types: around.types,
        sources: around.sources,
        lines: source.split('\n').collect(),
        now: Variables::new(),
        everywhere,
        found: Variables::new(),
        place: None,
        items: None,
        used_items: Vec::new(),
        is_certain: false,
        call: None,
    }));
    checker.find_item();
    checker.check_module();
    checker.add_items();
    *checker.search.expect("it was set above")
}

/// The script of a design file in which a line is, and the line there.
pub fn in_design<T>(
    cursor: Cursor,
    around: Around,
    find: impl FnOnce(Cursor, Around) -> Option<T>,
) -> Option<T> {
    let scripts = Scripts::read(cursor.source);
    let mut list = scripts.list.iter().rev();
    let (name, from, script) = list.find(|s| s.1 <= cursor.line)?;
    let line = cursor.line - from;
    if line >= script.split('\n').count() {
        return None;
    }
    let part = scripts.part(around.sources);
    let sources = match is_script_of_globals(name) {
        true => around.sources,
        false => &part,
    };
    let cursor = Cursor {
        source: script,
        line,
        ..cursor
    };
    find(cursor, Around { sources, ..around })
}

/// The script with the other name, and the place of the word or text in the line
/// that it replaces. `None` in remarks, and in numbers unless these matter.
fn marked(cursor: Cursor, with_numbers: bool) -> Option<(String, usize, usize)> {
    let mut lines: Vec<&str> = cursor.source.split('\n').collect();
    let line = *lines.get(cursor.line)?;
    let (text, start, end) = marked_line(line, cursor.character, with_numbers)?;
    lines[cursor.line] = &text;
    Some((lines.join("\n"), start, end))
}

fn marked_line(line: &str, character: usize, numbers: bool) -> Option<(String, usize, usize)> {
    let mut units = 0;
    let mut chars = line.char_indices();
    let cursor = chars.find_map(|(at, char)| {
        let is_here = units >= character;
        units += char.len_utf16();
        is_here.then_some(at)
    });
    let cursor = cursor.unwrap_or(line.trim_end_matches('\r').len());
    let before = &line[..cursor];

    let mut open = None;
    for (at, char) in before.char_indices() {
        match open {
            Some((_, end)) if char == end => open = None,
            Some(_) => {}
            None if char == '\'' => return None,
            None if char == '{' => open = Some((at + 1, '}')),
            None if matches!(char, '"' | '|') => open = Some((at + 1, char)),
            None => {}
        }
    }
    let is_letter = |c: char| c.is_alphanumeric() || c == '_';
    let (start, end, text) = match open {
        Some((start, quote)) => {
            let close = line[cursor..].find(quote).map(|at| cursor + at);
            // Without an end, what follows is not a part of the text.
            let rest = close.map_or("", |at| &line[at..]);
            let end = if close.is_some() { "" } else { "\"" };
            let text = format!("{}{HERE}{end}{rest}", &line[..start]);
            (start, close.unwrap_or(cursor), text)
        }
        None => {
            let start = before.trim_end_matches(is_letter).len();
            if !numbers && is_number(&before[..start], &before[start..]) {
                return None;
            }
            let rest = line[cursor..].trim_start_matches(is_letter);
            let text = format!("{}{HERE}{rest}", &line[..start]);
            (start, line.len() - rest.len(), text)
        }
    };
    let units = |at: usize| line[..at].encode_utf16().count();
    Some((text, units(start), units(end)))
}

/// Whether a word is the beginning of a number, or follows a suffix.
fn is_number(before: &str, word: &str) -> bool {
    if word.starts_with(|c: char| c.is_ascii_digit()) {
        return true;
    }
    let is_letter = |c: char| c.is_alphanumeric() || c == '_';
    if let Some(before) = before.strip_suffix('.') {
        // `1.5`, but not `list1.Count`
        let word = &before[before.trim_end_matches(is_letter).len()..];
        return word.starts_with(|c: char| c.is_ascii_digit());
    }
    // `&HFF`
    let is_code = before.ends_with('&') && word.starts_with(['h', 'H', 'o', 'O', 'b', 'B']);
    let is_suffix = word.is_empty()
        && before.ends_with(['$', '%', '&', '!', '#', '@'])
        && before[..before.len() - 1].ends_with(is_letter);
    is_code || is_suffix
}

/// What a name is needed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Its value.
    Value,
    /// It begins a statement.
    Statement,
    /// It follows `Call`.
    Call,
    /// It follows `Set`.
    Target,
}

/// Statements of the language. Those of several words are written at once.
const STATEMENTS: [&str; 56] = [
    "Beep",
    "Call",
    "ChDir",
    "ChDrive",
    "Close",
    "Const",
    "Delete",
    "Dim",
    "Do",
    "DoEvents",
    "End",
    "Erase",
    "Error",
    "Evaluate",
    "Execute",
    "Exit",
    "FileCopy",
    "For",
    "ForAll",
    "Get",
    "GoSub",
    "GoTo",
    "If",
    "Input",
    "Kill",
    "Let",
    "Line Input",
    "Lock",
    "LSet",
    "MessageBox",
    "MkDir",
    "MsgBox",
    "Name",
    "On Error",
    "On Event",
    "Open",
    "Print",
    "Put",
    "Randomize",
    "ReDim",
    "Reset",
    "Resume",
    "Return",
    "RmDir",
    "RSet",
    "Seek",
    "Select Case",
    "SendKeys",
    "Set",
    "SetFileAttr",
    "Sleep",
    "Static",
    "Stop",
    "Unlock",
    "While",
    "With",
];
const MORE_STATEMENTS: [&str; 2] = ["Write", "Yield"];

const DECLARATIONS: [&str; 13] = [
    "Class", "Const", "Declare", "Dim", "Function", "Option", "Private", "Property", "Public",
    "Sub", "Type", "Use", "UseLSX",
];

const BASIC_TYPES: [&str; 9] = [
    "Boolean", "Byte", "Currency", "Double", "Integer", "Long", "Single", "String", "Variant",
];

const VALUES: [&str; 8] = [
    "Empty", "False", "New", "Not", "Nothing", "Null", "PI", "True",
];

const OPERATORS: [&str; 9] = ["And", "Eqv", "Imp", "Is", "IsA", "Like", "Mod", "Or", "Xor"];

/// The places of names by their distance.
const NEAR: usize = 1;
const IN_CLASS: usize = 2;
const IN_SCRIPT: usize = 3;
const ELSEWHERE: usize = 4;
const OF_LANGUAGE: usize = 5;
const OF_NOTES: usize = 6;

pub fn entry(
    text: impl Into<String>,
    kind: ScriptNameKind,
    detail: String,
    rank: usize,
) -> ScriptName {
    ScriptName {
        text: text.into(),
        kind,
        detail,
        origin: String::new(),
        rank,
    }
}

fn keyword(text: &str, rank: usize) -> ScriptName {
    entry(text, ScriptNameKind::Keyword, String::new(), rank)
}

impl Checker<'_> {
    /// Whether something is looked for, and a token is the place.
    pub fn is_here(&self, at: usize) -> bool {
        self.search.is_some() && self.word_at(at) == HERE
    }

    fn is_text_here(&self, at: usize) -> bool {
        let kind = self.tokens.get(at).map(|t| &t.kind);
        self.search.is_some() && matches!(kind, Some(Kind::Text(text)) if text == HERE)
    }

    /// The first one who knows the place is right.
    pub fn is_place(&mut self, place: Suggestions, is_certain: bool) {
        if let Some(search) = &mut self.search {
            if search.place.is_none() {
                search.place = Some(place);
                search.is_certain = is_certain;
            }
        }
    }

    fn are_names(&mut self, names: Vec<ScriptName>) {
        // Nothing that follows makes a difference.
        self.is_place(Suggestions::Names(names), true);
    }

    /// Other words that are possible at the next token, if it is the place.
    pub fn could_be(&mut self, words: &[&str]) {
        self.could_be_with_rank(words, 0);
    }

    fn could_be_with_rank(&mut self, words: &[&str], rank: usize) {
        if !self.is_here(self.at) {
            return;
        }
        let new = words.iter().map(|word| keyword(word, rank));
        match self.search.as_mut().and_then(|s| s.place.as_mut()) {
            Some(Suggestions::Names(names)) => {
                // `Error` is a function, too.
                names.retain(|name| !words.contains(&name.text.as_str()));
                names.extend(new);
            }
            Some(Suggestions::Java(_)) => {}
            None => self.are_names(new.collect()),
        }
    }

    /// The words in a message about what is missing, such as `GoTo or Resume`.
    pub fn could_be_missing(&mut self, what: &str) {
        let is_known = self.search.as_ref().is_some_and(|s| s.place.is_some());
        if self.is_here(self.at) && !is_known {
            let what = what.replace(" or ", ", ");
            let words: Vec<&str> = what.split(", ").collect();
            let is_word = |w: &&str| w.starts_with(|c: char| c.is_ascii_uppercase());
            if words.iter().all(is_word) {
                self.could_be(&words);
            }
        }
    }

    pub fn find_operator(&mut self) {
        self.could_be_with_rank(&OPERATORS, NEAR);
    }

    /// A name whose kind depends on what it is needed for.
    pub fn find_name(&mut self, need: Need) {
        if self.is_here(self.at) {
            let names = self.names_for(need);
            self.are_names(names);
        }
    }

    /// A statement, or one of the words that end or divide the block around it.
    pub fn find_statement(&mut self, words: &[&str], is_only: bool) {
        if !self.is_here(self.at) {
            return;
        }
        let mut names: Vec<_> = words.iter().map(|word| keyword(word, 0)).collect();
        if !is_only {
            names.extend(self.names_for(Need::Statement));
            let statements = STATEMENTS.iter().chain(&MORE_STATEMENTS);
            names.extend(statements.map(|word| keyword(word, OF_LANGUAGE)));
        }
        self.are_names(names);
    }

    /// The beginning of a declaration, also behind `Public` and such.
    pub fn find_declaration(&mut self, has_prefix: bool) {
        match has_prefix {
            true => self.could_be(&["Class", "Const", "Function", "Property", "Sub", "Type"]),
            false => self.could_be(&DECLARATIONS),
        }
    }

    /// The name of a new procedure that Notes calls itself.
    pub fn find_new_procedure(&mut self, role: Role, in_class: bool) {
        if role == Role::Sub {
            match in_class {
                true => self.could_be(&["Delete", "New"]),
                false => self.could_be(&["Initialize", "Terminate"]),
            }
        }
    }

    /// A type after `As`.
    pub fn find_type(&mut self, can_be_new: bool) {
        if !self.is_here(self.at) {
            return;
        }
        let mut names = self.classes(|_| true);
        let basic = |name: &&str| entry(*name, ScriptNameKind::Type, String::new(), OF_LANGUAGE);
        names.extend(BASIC_TYPES.iter().map(basic));
        if can_be_new {
            names.push(keyword("New", OF_LANGUAGE));
        }
        self.are_names(names);
    }

    /// A class after `New`.
    pub fn find_new(&mut self) {
        if self.is_here(self.at) {
            let names = self.classes(|class| match class {
                ClassOf::Own(class) => !class.is_record,
                ClassOf::Notes(class) => class.new.is_some(),
                _ => false,
            });
            self.are_names(names);
        }
    }

    /// The class that another one extends.
    pub fn find_base(&mut self) {
        if self.is_here(self.at) {
            let names =
                self.classes(|class| matches!(class, ClassOf::Own(class) if !class.is_record));
            self.are_names(names);
        }
    }

    pub fn find_library(&mut self) {
        if !self.is_text_here(self.at) {
            return;
        }
        let libraries = self.search.as_ref().map(|s| s.sources.libraries());
        let uses: HashSet<_> = self.own.uses.iter().map(|u| u.0.to_uppercase()).collect();
        let libraries = libraries.into_iter().flatten();
        let names = libraries.filter(|name| !uses.contains(&name.to_uppercase()));
        let names = names.map(|name| entry(name, ScriptNameKind::Library, String::new(), 0));
        self.are_names(names.collect());
    }

    pub fn find_extension(&mut self) {
        if self.is_text_here(self.at) {
            let name = classes::JAVA.to_lowercase();
            self.are_names(vec![entry(name, ScriptNameKind::Library, String::new(), 0)]);
        }
    }

    pub fn find_label(&mut self) {
        if !self.is_here(self.at) {
            return;
        }
        let Some(body) = &self.body else { return };
        let here = self.near_spelling();
        let labels = body.labels.iter().map(|label| {
            let text = here.get(label.as_str());
            let text = text.cloned().unwrap_or_else(|| label.clone());
            entry(text, ScriptNameKind::Label, String::new(), NEAR)
        });
        let labels = labels.collect();
        self.are_names(labels);
    }

    pub fn find_event(&mut self) {
        if !self.is_here(self.at) {
            return;
        }
        let mut list: Vec<ScriptName> = Vec::new();
        for event in events::all() {
            let name = names::proper(event.name).unwrap_or(event.name);
            let class = self.class_name(event.class);
            match list.iter_mut().find(|e| e.text == name) {
                Some(known) => known.detail += &format!(", {class}"),
                None => list.push(entry(name, ScriptNameKind::Event, class, 0)),
            }
        }
        self.are_names(list);
    }

    /// The member of an object after a point, or after the name of a base class
    /// and two points.
    pub fn find_member(&mut self, object: &Value, at: usize, of_base: bool) {
        if !self.is_here(at) {
            return;
        }
        if let Some(value) = self.java_of(object) {
            return self.is_place(Suggestions::Java(JavaPlace::Member(value)), false);
        }
        if let (Type::Named(class), true) = (&object.variable.type_, object.is_one()) {
            let has_items = class == "NOTESDOCUMENT";
            let names = self.members(class, of_base);
            self.is_place(Suggestions::Names(names), false);
            if has_items {
                self.can_be_item(Items::Members);
            }
        }
    }

    fn members(&self, class: &str, of_base: bool) -> Vec<ScriptName> {
        let mut list = Vec::new();
        let mut seen = HashSet::new();
        let mut class = class.to_owned();
        for rank in 0..50 {
            match self.class_of(&class) {
                ClassOf::Own(found) => {
                    let inside = self.class.as_ref();
                    let inside = inside.is_some_and(|c| *c == class || self.extends(c, &class));
                    for (name, member) in &found.members {
                        let is_hidden = name == HERE || !of_base && is_life_cycle(name);
                        if is_hidden || !seen.insert(name.clone()) {
                            continue;
                        }
                        let is_public = member
                            .is_public
                            .unwrap_or(!matches!(member.meaning, Meaning::Variable(_)));
                        if is_public || inside {
                            let text = self.spelling(&format!("{class}.{name}"));
                            let text = text.unwrap_or(name).to_owned();
                            let kind = kind_of_member(&member.meaning);
                            list.push(entry(text, kind, self.detail(&member.meaning), rank));
                        }
                    }
                    match &found.base {
                        Some(base) => class.clone_from(base),
                        None => break,
                    }
                }
                ClassOf::Notes(found) => {
                    let index = classes::find(found.name).into_iter();
                    for (depth, base) in index.flat_map(classes::bases).enumerate() {
                        for member in classes::class(base).members {
                            if seen.insert(member.name.to_owned()) {
                                list.push(self.member_of_class(member, rank + depth));
                            }
                        }
                    }
                    break;
                }
                ClassOf::Opaque | ClassOf::Missing => break,
            }
        }
        list
    }

    fn member_of_class(&self, member: &classes::Member, rank: usize) -> ScriptName {
        let name = names::proper(member.name).unwrap_or(member.name);
        let (kind, detail) = match member.kind {
            classes::Kind::Method => {
                let form = self.form_of_slots(name, member.parameters, Some(member.result));
                (ScriptNameKind::Method, form.text)
            }
            classes::Kind::Read => {
                let type_ = self.type_of_slot(member.result);
                (ScriptNameKind::Property, format!("{type_} (read-only)"))
            }
            classes::Kind::Property => (ScriptNameKind::Property, self.type_of_slot(member.result)),
        };
        entry(name, kind, detail, rank)
    }

    /// All classes and types that the script can use.
    fn classes(&self, is_wanted: impl Fn(&ClassOf) -> bool) -> Vec<ScriptName> {
        let mut list = Vec::new();
        let mut seen = HashSet::new();
        let own = (&self.own, String::new(), IN_SCRIPT);
        let others = self.others_with_origins();
        let others = others.map(|(module, origin)| (module, origin, ELSEWHERE));
        for (module, origin, rank) in std::iter::once(own).chain(others) {
            for (name, class) in &module.classes {
                let is_visible = rank == IN_SCRIPT || module.is_visible(class.is_public);
                let is_wanted = is_visible && is_wanted(&ClassOf::Own(class.clone()));
                if name == HERE || !is_wanted || !seen.insert(name.clone()) {
                    continue;
                }
                let (kind, detail) = match (&class.base, class.is_record) {
                    (_, true) => (ScriptNameKind::Type, "Type".to_owned()),
                    (Some(base), _) => (
                        ScriptNameKind::Class,
                        format!("Class As {}", self.class_name(base)),
                    ),
                    (None, _) => (ScriptNameKind::Class, "Class".to_owned()),
                };
                let mut entry = entry(self.class_name(name), kind, detail, rank);
                entry.origin.clone_from(&origin);
                list.push(entry);
            }
        }
        for class in classes::all() {
            let is_there = class.library != classes::Library::Java || self.has_java;
            let is_wanted = is_there && is_wanted(&ClassOf::Notes(class));
            if is_wanted && seen.insert(class.name.to_owned()) {
                let name = names::proper(class.name).unwrap_or(class.name);
                list.push(entry(name, ScriptNameKind::Class, String::new(), OF_NOTES));
            }
        }
        list
    }

    fn others_with_origins(&self) -> impl Iterator<Item = (&Module, String)> {
        let origins = self.origins.iter().cloned();
        self.others.iter().map(|o| o.module()).zip(origins)
    }

    fn names_for(&self, need: Need) -> Vec<ScriptName> {
        let mut list = Vec::new();
        let mut seen = HashSet::from([HERE.to_owned()]);
        self.add_near_names(need, &mut list, &mut seen);
        let own = (&self.own, String::new(), IN_SCRIPT);
        let others = self.others_with_origins();
        let others = others.map(|(module, origin)| (module, origin, ELSEWHERE));
        for (module, origin, rank) in std::iter::once(own).chain(others) {
            for (name, named) in &module.names {
                let is_visible = rank == IN_SCRIPT || module.is_visible(named.is_public);
                let is_event = matches!(name.as_str(), "INITIALIZE" | "TERMINATE");
                let is_wanted = is_visible && !is_event && self.fits(&named.meaning, need);
                if is_wanted && seen.insert(name.clone()) {
                    let text = module.spelling.get(name).unwrap_or(name);
                    let detail = self.detail(&named.meaning);
                    let mut entry = entry(text, kind_of_name(&named.meaning), detail, rank);
                    entry.origin.clone_from(&origin);
                    list.push(entry);
                }
            }
        }
        if need != Need::Value {
            return list;
        }
        for forms in names::FUNCTIONS {
            let name = forms.split('(').next().unwrap_or_default();
            if seen.insert(name.to_uppercase()) {
                let detail = forms.replace('|', " \u{b7} ");
                list.push(entry(name, ScriptNameKind::Function, detail, OF_LANGUAGE));
            }
        }
        list.extend(VALUES.iter().map(|word| keyword(word, OF_LANGUAGE)));
        for (name, value) in class_constants::all() {
            if seen.insert((*name).to_owned()) {
                let detail = match value {
                    types::Value::Integer(value) => value.to_string(),
                    types::Value::Long(value) => value.to_string(),
                    _ => String::new(),
                };
                list.push(entry(*name, ScriptNameKind::Constant, detail, OF_NOTES));
            }
        }
        list
    }

    /// The names in the procedure and in its class.
    fn add_near_names(&self, need: Need, list: &mut Vec<ScriptName>, seen: &mut HashSet<String>) {
        if let Some(body) = &self.body {
            let here = self.near_spelling();
            let spelled = |name: &String| here.get(name.as_str()).unwrap_or(name).clone();
            for (name, meaning) in &body.names {
                if seen.insert(name.clone()) && self.fits(meaning, need) {
                    let detail = self.detail(meaning);
                    list.push(entry(spelled(name), kind_of_name(meaning), detail, NEAR));
                }
            }
            let procedure = body.procedure.as_ref();
            let has_result =
                |p: &&std::rc::Rc<Procedure>| matches!(p.role, Role::Function | Role::PropertyGet);
            if let Some(procedure) = procedure.filter(has_result) {
                if need != Need::Call && seen.insert(procedure.name.clone()) {
                    let detail = self.form_of_procedure(procedure, None).text;
                    let name = spelled(&procedure.name);
                    list.push(entry(name, ScriptNameKind::Function, detail, NEAR));
                }
            }
        }
        let Some(class) = &self.class else { return };
        if matches!(need, Need::Value | Need::Call | Need::Statement) {
            let detail = self.class_name(class);
            list.push(entry("Me", ScriptNameKind::Keyword, detail, IN_CLASS));
        }
        for mut member in self.members(class, false) {
            let name = member.text.to_uppercase();
            let meaning = self.member(class, &name).ok().flatten();
            let is_wanted = meaning.is_some_and(|m| self.fits(&m.meaning, need));
            if is_wanted && seen.insert(name) {
                member.rank = IN_CLASS;
                list.push(member);
            }
        }
    }

    /// Whether a name makes sense at a place.
    fn fits(&self, meaning: &Meaning, need: Need) -> bool {
        let can_have_members =
            |v: &Variable| v.shape != Shape::One || !v.type_.is_scalar() && v.type_ != Type::None;
        match (meaning, need) {
            (Meaning::Procedure(procedure), Need::Value) => procedure.role != Role::Sub,
            (Meaning::Procedure(_), need) => need != Need::Target,
            (Meaning::Constant(..), need) => need == Need::Value,
            (Meaning::Property(property), Need::Value) => property.can_get,
            (Meaning::Property(property), Need::Call) => can_have_members(&property.variable),
            (Meaning::Property(_), _) => true,
            (Meaning::Variable(variable), Need::Call | Need::Target) => can_have_members(variable),
            (Meaning::Variable(_), _) => true,
        }
    }

    /// The spelling of a name outside of procedures, as in its declaration.
    fn spelling(&self, key: &str) -> Option<&str> {
        let others = self.others.iter().map(|o| &o.module().spelling);
        let mut all = std::iter::once(&self.own.spelling).chain(others);
        all.find_map(|spelling| spelling.get(key))
            .map(String::as_str)
    }

    /// The spelling of the names in the procedure, where they come first.
    fn near_spelling(&self) -> HashMap<&str, String> {
        let begin = self.body.as_ref().map_or(self.at, |body| body.begin);
        let mut found = HashMap::new();
        let Some(search) = &self.search else {
            return found;
        };
        // Labels can follow further below.
        for (at, token) in self.tokens.iter().enumerate().skip(begin) {
            let is_end = self.word_at(at) == "END" && at > begin && self.tokens[at - 1].is_end();
            let next = self.word_at(at + 1);
            if is_end && matches!(next, "SUB" | "FUNCTION" | "PROPERTY") {
                break;
            }
            if let Some(word) = token.word() {
                let text = || text_of(&search.lines, token);
                found.entry(word).or_insert_with(text);
            }
        }
        found
    }

    fn class_name(&self, name: &str) -> String {
        let own = self.spelling(&format!("{name}."));
        let name = own.or_else(|| names::proper(name)).unwrap_or(name);
        name.to_owned()
    }

    fn type_name_of(&self, variable: &Variable) -> String {
        let name = match &variable.type_ {
            Type::None => return String::new(),
            Type::Named(name) => self.class_name(name),
            type_ => name_of(type_).to_owned(),
        };
        match variable.shape {
            Shape::One => name,
            Shape::Array(_) => format!("{name}()"),
            Shape::List => format!("List As {name}"),
        }
    }

    fn type_of_slot(&self, slot: Slot) -> String {
        match (slot.class, slot.type_()) {
            _ if slot.is_any_text() => "Variant".to_owned(),
            (Some(class), _) => self.class_name(classes::class(class).name),
            (None, Some(type_)) => name_of(&type_of(type_)).to_owned(),
            (None, None) => String::new(),
        }
    }

    fn detail(&self, meaning: &Meaning) -> String {
        match meaning {
            Meaning::Variable(variable) => self.type_name_of(variable),
            Meaning::Constant(_, Some(Constant::Text(text))) => format!("\"{text}\""),
            Meaning::Constant(_, Some(Constant::Number(number))) => number.to_string(),
            Meaning::Constant(..) => String::new(),
            Meaning::Procedure(procedure) => self.form_of_procedure(procedure, None).text,
            Meaning::Property(property) => {
                let type_ = self.type_name_of(&property.variable);
                match property.can_set {
                    true => type_,
                    false => format!("{type_} (read-only)"),
                }
            }
        }
    }

    /// A procedure as it is declared. A `New` has the name of its class.
    fn form_of_procedure(&self, procedure: &Procedure, class: Option<&str>) -> CallForm {
        let name = self.spelling(&format!("{}(", procedure.name));
        let name = name.unwrap_or(&procedure.name);
        let begin = match (class, procedure.role) {
            (Some(class), _) => format!("New {}", self.class_name(class)),
            (None, Role::Sub) => format!("Sub {name}"),
            (None, Role::Function) => format!("Function {name}"),
            (None, _) => format!("Property {name}"),
        };
        let parameters = procedure.parameters.iter().map(|parameter| {
            let text = self.spelling(&format!("{}({}", procedure.name, parameter.name));
            let text = text.unwrap_or(&parameter.name);
            let type_ = self.type_name_of(&Variable::new(parameter.variable.type_.clone()));
            let by_value = if parameter.is_by_value { "ByVal " } else { "" };
            match parameter.variable.shape {
                Shape::One => format!("{by_value}{text} As {type_}"),
                Shape::Array(_) => format!("{by_value}{text}() As {type_}"),
                Shape::List => format!("{by_value}{text} List As {type_}"),
            }
        });
        let result = match procedure.role {
            Role::Sub => String::new(),
            _ => self.type_name_of(&procedure.result),
        };
        form(&begin, parameters, &result)
    }

    /// Only the types of the parameters are known, not their names.
    fn form_of_slots(&self, name: &str, slots: &[Slot], result: Option<Slot>) -> CallForm {
        let parameters = slots.iter().map(|slot| match slot.is_optional() {
            true => format!("[{}]", self.type_of_slot(*slot)),
            false => self.type_of_slot(*slot),
        });
        let result = result.map(|slot| self.type_of_slot(slot));
        form(name, parameters, &result.unwrap_or_default())
    }

    /// The arguments from a token on can have the place in them. Those of a
    /// call inside come later and count more.
    fn find_call(&mut self, from: usize, forms: impl FnOnce(&Self) -> Vec<CallForm>) {
        if self.search.is_none() {
            return;
        }
        let (mut depth, mut count, mut argument) = (0, 0, None);
        for at in from..self.tokens.len() {
            let token = &self.tokens[at];
            if token.is_end() || depth == 0 && token.is(")") {
                break;
            }
            depth += i32::from(token.is("(")) - i32::from(token.is(")"));
            count += usize::from(depth == 0 && token.is(","));
            if self.is_here(at) || self.is_text_here(at) {
                argument = Some(count);
            }
        }
        let Some(argument) = argument else { return };
        let forms = forms(self);
        let fits = |form: &CallForm| form.parameters.len() > count;
        let form = forms.iter().position(fits);
        let form = form.unwrap_or(forms.len().saturating_sub(1));
        if let (Some(search), false) = (&mut self.search, forms.is_empty()) {
            search.call = Some(ScriptCall {
                forms,
                form,
                argument,
            });
        }
    }

    pub fn find_call_of_procedure(&mut self, from: usize, procedure: &Procedure) {
        self.find_call(from, |s| vec![s.form_of_procedure(procedure, None)]);
    }

    pub fn find_call_of_function(&mut self, from: usize, name: &str) {
        self.find_call(from, |_| {
            let forms = names::function(name).into_iter().flatten();
            forms.map(form_of_function).collect()
        });
    }

    pub fn find_call_of_method(&mut self, from: usize, member: &classes::Member) {
        self.find_call(from, |s| {
            let name = names::proper(member.name).unwrap_or(member.name);
            vec![s.form_of_slots(name, member.parameters, Some(member.result))]
        });
    }

    pub fn find_call_of_callee(&mut self, from: usize, at: usize, callee: &Callee) {
        let name = self.word_at(at);
        match callee {
            Callee::Own(procedure) => self.find_call_of_procedure(from, procedure),
            Callee::Notes(slots) => self.find_call(from, |s| {
                vec![s.form_of_slots(names::proper(name).unwrap_or(name), slots, None)]
            }),
        }
    }

    pub fn find_call_of_new(&mut self, from: usize, class: &str) {
        self.find_call(from, |s| match s.class_of(class) {
            ClassOf::Own(_) => match s.member(class, "NEW").ok().flatten().map(|m| m.meaning) {
                Some(Meaning::Procedure(new)) => vec![s.form_of_procedure(&new, Some(class))],
                _ => Vec::new(),
            },
            ClassOf::Notes(found) => {
                let name = format!("New {}", s.class_name(class));
                let slots = found
                    .new
                    .map(|(_, slots)| s.form_of_slots(&name, slots, None));
                slots.into_iter().collect()
            }
            _ => Vec::new(),
        });
    }
}

/// Procedures that run when an object begins or ends.
fn is_life_cycle(name: &str) -> bool {
    matches!(name, "NEW" | "DELETE")
}

fn kind_of_member(meaning: &Meaning) -> ScriptNameKind {
    match meaning {
        Meaning::Procedure(_) => ScriptNameKind::Method,
        Meaning::Property(_) => ScriptNameKind::Property,
        Meaning::Variable(_) | Meaning::Constant(..) => ScriptNameKind::Field,
    }
}

fn kind_of_name(meaning: &Meaning) -> ScriptNameKind {
    match meaning {
        Meaning::Procedure(_) => ScriptNameKind::Function,
        Meaning::Property(_) => ScriptNameKind::Property,
        Meaning::Variable(_) => ScriptNameKind::Variable,
        Meaning::Constant(..) => ScriptNameKind::Constant,
    }
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

fn form(begin: &str, parameters: impl Iterator<Item = String>, result: &str) -> CallForm {
    let mut text = format!("{begin}(");
    let mut places = Vec::new();
    for parameter in parameters {
        if !places.is_empty() {
            text += ", ";
        }
        let from = utf16(&text);
        text += &parameter;
        places.push((from, utf16(&text)));
    }
    text.push(')');
    if !result.is_empty() {
        text += " As ";
        text += result;
    }
    CallForm {
        text,
        parameters: places,
    }
}

/// From a text such as `Left(text, count)`, which has only ASCII letters.
fn form_of_function(text: &str) -> CallForm {
    let from = text.find('(').map_or(text.len(), |at| at + 1);
    let mut parameters = Vec::new();
    let mut at = from;
    for part in text[from..].split(',') {
        let name = part.trim_matches([' ', '[', ']', ')']);
        if !name.is_empty() {
            let begin = at + part.find(name).unwrap_or_default();
            // `[class] object` is one argument.
            parameters.push((begin, begin + name.len()));
        }
        at += part.len() + 1;
    }
    CallForm {
        text: text.to_owned(),
        parameters,
    }
}

/// A word as it is written, without its suffix.
pub fn text_of(lines: &[&str], token: &Token) -> String {
    let line = lines.get(token.line).copied().unwrap_or_default();
    let units = line.encode_utf16().skip(token.start);
    let text: Vec<u16> = units.take(token.end.saturating_sub(token.start)).collect();
    let text = String::from_utf16_lossy(&text);
    text.trim_end_matches(['%', '&', '!', '#', '@', '$'])
        .to_owned()
}

impl Module {
    /// Remembers how the declared names are written. Classes have the key
    /// `CLASS.`, members `CLASS.NAME`, procedures also `NAME(` and their
    /// parameters `NAME(PARAMETER`.
    pub fn spell(&mut self, source: &str, tokens: &[Token]) {
        let lines: Vec<&str> = source.split('\n').collect();
        let mut spelling = HashMap::new();
        let mut add = |key: String, name: &str, at: usize, meaning: Option<&Meaning>| {
            let (from, to) = statement_around(tokens, at);
            let find = |from: usize, name: &str| {
                let mut places = from..to;
                let place = places.find(|&at| tokens[at].word() == Some(name))?;
                Some((place, text_of(&lines, &tokens[place])))
            };
            let Some((place, text)) = find(from, name) else {
                return;
            };
            if let Some(Meaning::Procedure(procedure)) = meaning {
                for parameter in &procedure.parameters {
                    if let Some((_, text)) = find(place + 1, &parameter.name) {
                        spelling.insert(format!("{name}({}", parameter.name), text);
                    }
                }
                spelling.insert(format!("{name}("), text.clone());
            }
            spelling.insert(key, text);
        };
        for (name, named) in &self.names {
            add(name.clone(), name, named.at, Some(&named.meaning));
        }
        for (class, found) in &self.classes {
            add(format!("{class}."), class, found.at, None);
            for (name, named) in &found.members {
                let key = format!("{class}.{name}");
                add(key, name, named.at, Some(&named.meaning));
            }
        }
        self.spelling = spelling;
    }
}

/// The tokens of the statement that ends at or contains a token.
fn statement_around(tokens: &[Token], at: usize) -> (usize, usize) {
    let to = at.min(tokens.len());
    let mut from = to;
    while from > 0 && !tokens[from - 1].is_end() {
        from -= 1;
    }
    let rest = tokens[to..].iter().position(Token::is_end);
    (from, rest.map_or(tokens.len(), |count| to + count))
}

#[cfg(test)]
mod tests {
    use super::super::{Found, ScriptChecker};
    use super::*;

    struct NoJava;

    impl JavaTypes for NoJava {
        fn result(&self, _: &str, _: &str, _: usize, _: bool) -> Option<String> {
            None
        }

        fn property(&self, _: &str, _: &str) -> Option<String> {
            None
        }
    }

    /// Has the library `Tools`, which uses `Base`.
    struct Libraries;

    const TOOLS: &str = "Option Public\nUse \"Base\"\nConst Vat = 0.2\nPrivate hidden As Integer\n\
         Class Invoice As Record\nPublic Sum As Double\nPrivate lines List As String\n\
         Sub New(Doc As NotesDocument, ByVal kind As String)\nEnd Sub\n\
         Function total(Rate As Double) As Double\nEnd Function\nEnd Class\n\
         Private Class Secret\nEnd Class\n\
         Function makeInvoice(Number As Long, parts() As String) As Invoice\nEnd Function\n";
    const BASE: &str = "Public Type Address\nStreet As String\nEnd Type\n\
         Public Class Record\nPrivate Stored As NotesDocument\nPublic where As Address\n\
         Property Get Source As NotesDocument\nEnd Property\n\
         Property Set Title As String\nEnd Property\nEnd Class\nPrivate Sub Hide\nEnd Sub\n";

    impl Sources for Libraries {
        fn library(&self, name: &str) -> Found {
            match name {
                "Tools" => Found::Source(TOOLS.to_owned()),
                "Base" => Found::Source(BASE.to_owned()),
                _ => Found::Missing,
            }
        }

        fn libraries(&self) -> Vec<String> {
            vec!["Base".to_owned(), "Tools".to_owned()]
        }
    }

    fn place_in(script: &str) -> (String, (usize, usize)) {
        let at = script.find('^').unwrap();
        let before = &script[..at];
        let from = before.rfind('\n').map_or(0, |at| at + 1);
        let place = (before.matches('\n').count(), utf16(&before[from..]));
        (script.replace('^', ""), place)
    }

    /// The names at the `^`, the nearest first.
    fn names(script: &str) -> Vec<ScriptName> {
        let (script, place) = place_in(script);
        let checker = ScriptChecker::default();
        let spot = match script.starts_with("title: ") {
            true => checker.suggest_in_design(&script, place, &Libraries, &NoJava),
            false => checker.suggest_in_script(&script, place, &Libraries, &NoJava),
        };
        let Some(Suggestions::Names(mut names)) = spot.map(|s| s.place) else {
            return Vec::new();
        };
        names.sort_by_key(|n| (n.rank, n.text.to_uppercase()));
        let mut twice = HashSet::new();
        assert!(names.iter().all(|n| twice.insert(n.text.to_uppercase())));
        assert!(names.iter().all(|n| n.text.to_uppercase() != HERE));
        names
    }

    const START: &str = "Option Declare\nUse \"Tools\"\nDim Common As Variant\n\
         Class Box\nPrivate inner As NotesView\nPublic Size As Integer\n\
         Sub Fill(What As Variant)\nEnd Sub\nEnd Class\n\
         Sub Later(ByVal How As Integer, Many() As String, Some List As Long)\n\
         Set common = New NotesStream\nEnd Sub\n\
         Function Count(Limit As Integer) As Long\n\
         Dim Session As New NotesSession, db As NotesDatabase, thing As Variant, b As Box, i%\n";

    fn in_procedure(lines: &str) -> Vec<ScriptName> {
        names(&format!("{START}{lines}\nEnd Function\n"))
    }

    fn texts(names: &[ScriptName]) -> Vec<&str> {
        names.iter().map(|n| n.text.as_str()).collect()
    }

    fn detail<'a>(names: &'a [ScriptName], text: &str) -> &'a str {
        let found = names.iter().find(|n| n.text == text);
        &found
            .unwrap_or_else(|| panic!("{text} in {names:?}"))
            .detail
    }

    #[test]
    fn suggests_members() {
        let session = in_procedure("Print session.^");
        assert_eq!(
            detail(&session, "CurrentDatabase"),
            "NotesDatabase (read-only)"
        );
        assert_eq!(
            detail(&session, "GetDatabase"),
            "GetDatabase(String, String, [Variant]) As NotesDatabase"
        );
        let has = |lines: &str, name: &str| texts(&in_procedure(lines)).contains(&name);
        for (lines, name) in [
            ("session.CurrentDatabase.^", "AllDocuments"),
            (
                "Print session.CurrentDatabase.AllDocuments.GetFirstDocument().^",
                "UniversalID",
            ),
            (
                "Call session.GetDatabase(\"\", \"a\").Get^View(\"x\")",
                "GetView",
            ),
            ("With db\nPrint .^\nEnd With", "FilePath"),
            ("If db.^", "FilePath"),
            ("If db.Title = \"\" Then db.^", "FilePath"),
            ("Print CStr(db.^)", "FilePath"),
            ("Set thing = db.AllDocuments\nthing.^", "GetFirstDocument"),
            (
                "Set thing = db\nSet thing = thing.AllDocuments\nthing.^",
                "GetFirstDocument",
            ),
            ("ForAll v In db.Views\nv.^", "SelectionFormula"),
            ("Common.^", "ReadText"),
            ("makeInvoice(1, x).^", "total"),
            ("makeInvoice(1, x).Source.^", "UniversalID"),
            ("makeInvoice(1, x).where.^", "Street"),
        ] {
            assert!(has(lines, name), "{lines}");
        }
        assert_eq!(texts(&in_procedure("b.^")), ["Fill", "Size"]);
        assert_eq!(
            detail(&in_procedure("b.^"), "Fill"),
            "Sub Fill(What As Variant)"
        );
        let invoice = in_procedure("makeInvoice(1, x).^");
        assert_eq!(
            texts(&invoice),
            ["Sum", "total", "Source", "Title", "where"]
        );
        assert_eq!(
            detail(&invoice, "total"),
            "Function total(Rate As Double) As Double"
        );
        assert_eq!(detail(&invoice, "Source"), "NotesDocument (read-only)");
        for nothing in [
            "thing.^",
            "x.^",
            "i.^",
            "1.^",
            "db.Title.^",
            "' db.^",
            "Print \"db.^",
        ] {
            assert_eq!(in_procedure(nothing), [], "{nothing}");
        }
    }

    #[test]
    fn suggests_members_in_a_class() {
        let inside = |lines: &str| {
            names(&format!(
                "Use \"Tools\"\nClass Order As Invoice\nPrivate Total2 As Double\n\
                 Sub New(Doc As NotesDocument, kind As String)\n{lines}\nEnd Sub\nEnd Class\n"
            ))
        };
        let expected = [
            "Total2", "lines", "Sum", "total", "Source", "Stored", "Title", "where",
        ];
        assert_eq!(texts(&inside("Me.^")), expected);
        let base = inside("Call Invoice..^");
        assert_eq!(texts(&base)[..2], ["lines", "New"]);
        let values = inside("Print ^");
        assert_eq!(detail(&values, "Me"), "Order");
        assert!(texts(&values).contains(&"Total2") && texts(&values)[0] == "Doc");
    }

    #[test]
    fn suggests_names() {
        let values = in_procedure("i = ^");
        let near = ["b", "Count", "db", "i", "Limit", "Session", "thing"];
        assert_eq!(texts(&values)[..7], near);
        assert_eq!(detail(&values, "Session"), "NotesSession");
        assert_eq!(detail(&values, "Vat"), "0.2");
        assert_eq!(
            detail(&values, "makeInvoice"),
            "Function makeInvoice(Number As Long, parts() As String) As Invoice"
        );
        let invoice = values.iter().find(|n| n.text == "makeInvoice").unwrap();
        assert_eq!(invoice.origin, "Tools");
        assert_eq!(detail(&values, "Left"), "Left(text, count)");
        assert_eq!(detail(&values, "EMBED_ATTACHMENT"), "1454");
        let has = |names: &[ScriptName], name: &str| texts(names).contains(&name);
        for hidden in ["Later", "hidden", "Hide", "What", "Dim", "Me"] {
            assert!(!has(&values, hidden), "{hidden}");
        }

        let statement = in_procedure("^");
        assert_eq!(texts(&statement)[0], "End Function");
        for name in ["Later", "db", "Dim", "If", "Common", "makeInvoice"] {
            assert!(has(&statement, name), "{name}");
        }
        assert!(!has(&statement, "Vat") && !has(&statement, "Left"));
        assert_eq!(
            detail(&statement, "Later"),
            "Sub Later(ByVal How As Integer, Many() As String, Some List As Long)"
        );
        let call = in_procedure("Call ^");
        assert!(has(&call, "Later") && has(&call, "db") && !has(&call, "i"));
        let set = in_procedure("Set ^ = db");
        assert!(has(&set, "db") && has(&set, "Count") && !has(&set, "i") && !has(&set, "Later"));
        // It is declared further below.
        assert!(!has(&in_procedure("i = ^\nDim late As Long"), "late"));
        for nothing in [
            "Dim ^",
            "i = 12^",
            "i = &HF^",
            "s$^",
            "Rem ^",
            "%REM\n^\n%END REM",
        ] {
            assert_eq!(in_procedure(nothing), [], "{nothing}");
        }
    }

    #[test]
    fn suggests_types() {
        let types = in_procedure("Dim x As ^");
        assert_eq!(texts(&types)[..4], ["Box", "Address", "Invoice", "Record"]);
        assert_eq!(detail(&types, "Invoice"), "Class As Record");
        let has = |names: &[ScriptName], name: &str| texts(names).contains(&name);
        assert!(has(&types, "New") && has(&types, "String") && has(&types, "NotesUIDocument"));
        assert!(!has(&types, "Secret") && !has(&types, "JavaSession"));
        for lines in ["Dim x As New ^", "Set thing = New ^"] {
            let new = in_procedure(lines);
            assert!(has(&new, "Box") && has(&new, "NotesDateTime"), "{lines}");
            assert!(!has(&new, "Address") && !has(&new, "NotesView") && !has(&new, "String"));
        }
        let parameter = names("Use \"Tools\"\nSub A(x As ^)\nEnd Sub\n");
        assert!(has(&parameter, "Invoice") && !has(&parameter, "New"));
        let base = names("Use \"Tools\"\nClass A As ^\nEnd Class\n");
        assert_eq!(texts(&base), ["A", "Invoice", "Record"]);
        let java = names("UseLSX \"*javacon\"\nDim x As ^\n");
        assert!(has(&java, "JavaSession"));
    }

    #[test]
    fn suggests_words_of_the_language() {
        let first = |lines: &str, count: usize| {
            let names = in_procedure(lines);
            let names: Vec<_> = texts(&names).into_iter().take(count).collect();
            names.join(", ")
        };
        for (lines, expected) in [
            ("If i = 1 Then\n^", "Else, ElseIf, End If"),
            ("If i = 1 Then\nElse\n^", "End If, b, Count"),
            ("Select Case i\n^", "Case, Case Else, End Select"),
            ("Select Case i\n^", "Case, Case Else, End Select"),
            ("Select Case i\nCase 1\nDo\n^", "Loop, b"),
            ("For i = 1 To 2\n^", "Next, b"),
            ("If i = 1 Then\nEnd ^", "If"),
            ("End ^", "Function"),
            ("Exit ^", "Function"),
            ("Do\nForAll x In thing\nExit ^", "Do, ForAll, Function"),
            ("Dim x ^", "As, List"),
            ("If i = 1 ^", "Then"),
            ("For i = 1 ^", "To"),
            ("For i = 1 To 2 ^", "Step"),
            ("ForAll x ^", "In"),
            ("Do ^", "Until, While"),
            ("Do\nLoop ^", "Until, While"),
            ("On Error ^", "GoTo, Resume Next"),
            ("On ^", "Error, Event"),
            ("Resume ^", "Next"),
            ("Select ^", "Case"),
        ] {
            let count = expected.matches(',').count() + 1;
            assert_eq!(first(lines, count), expected, "{lines}");
        }
        assert!(first("i = i ^", 99).contains("And, Eqv"));
        let labels = in_procedure("GoTo ^\nFinish:\nPrint 1\nAgain:");
        assert_eq!(texts(&labels), ["Again", "Finish"]);
        let events = in_procedure("On Event ^");
        assert_eq!(detail(&events, "QuerySave"), "NotesUIDocument");

        let outside = |script: &str| texts(&names(script)).join(" ");
        assert!(outside("^").starts_with("Class Const Declare Dim Function Option"));
        assert_eq!(
            outside("Public ^"),
            "Class Const Function Property Sub Type"
        );
        assert_eq!(outside("Option ^"), "Base Compare Declare Explicit Public");
        assert_eq!(outside("Sub ^"), "Initialize Terminate");
        assert_eq!(outside("Class A\nSub ^\nEnd Class"), "Delete New");
        assert_eq!(
            outside("Class A\n^\nEnd Class"),
            "End Class Function Private Property Public Sub"
        );
        assert_eq!(outside("Class A\nProperty ^\nEnd Class"), "Get Set");
        assert_eq!(outside("Type A\nx As Long\nEnd ^"), "Type");
        assert_eq!(outside("Use \"Base\"\nUse \"^\""), "Tools");
        assert_eq!(outside("UseLSX \"^"), "*javacon");
    }

    #[test]
    fn replaces_the_word_at_the_place() {
        let found = |line: &str| {
            let (script, place) = place_in(&format!("Sub A\nDim db As NotesDatabase\n{line}\n"));
            let checker = ScriptChecker::default();
            let spot = checker.suggest_in_script(&script, place, &Libraries, &NoJava)?;
            Some((spot.start, spot.end))
        };
        assert_eq!(found("Print \"\u{1F600}\", db.Ti^tle"), Some((15, 20)));
        assert_eq!(found("Pri^"), Some((0, 3)));
        assert_eq!(found("^"), Some((0, 0)));
    }

    #[test]
    fn suggests_in_a_design_file() {
        let form =
            "title: Order\n\n---- globals (LotusScript) ----\nPublic Common As NotesView\n\n\
                    ---- LotusScript ----\nSub Click(Source As Button)\n^\nEnd Sub\n\
                    ---- field A, value (formula) ----\n1\n";
        let names = names(form);
        let shared = names.iter().find(|n| n.text == "Common").unwrap();
        assert_eq!((&*shared.detail, &*shared.origin), ("NotesView", "Globals"));
        assert_eq!(detail(&names, "Source"), "Button");
    }

    fn call_at(lines: &str) -> Option<(String, String)> {
        let (script, place) = place_in(&format!("{START}{lines}\nEnd Function\n"));
        let checker = ScriptChecker::default();
        let call = checker.call_in_script(&script, place, &Libraries, &NoJava)?;
        let form = &call.forms[call.form];
        let units: Vec<u16> = form.text.encode_utf16().collect();
        let argument = form.parameters.get(call.argument);
        let argument = argument.map(|p| String::from_utf16(&units[p.0..p.1]).unwrap());
        Some((form.text.clone(), argument.unwrap_or_default()))
    }

    #[test]
    fn finds_the_call() {
        for (lines, text, argument) in [
            ("Print Left(^", "Left(text, count)", "text"),
            ("Print Left(\"a, b\", 1^)", "Left(text, count)", "count"),
            ("Print Left(Mid(i, 2), ^)", "Left(text, count)", "count"),
            (
                "Print Left(Mid(\"a^\", 2), 3)",
                "Mid(text, start [, count])",
                "text",
            ),
            ("Print InStr(a, ^)", "InStr(text, find)", "find"),
            (
                "Print InStr(1, a, ^)",
                "InStr(start, text, find [, compare])",
                "find",
            ),
            (
                "MsgBox \"a\", ^",
                "MsgBox(text [, buttons [, title]])",
                "buttons",
            ),
            (
                "Set db = session.GetDatabase(\"\", \"^\")",
                "GetDatabase(String, String, [Variant]) As NotesDatabase",
                "String",
            ),
            (
                "Call Later(1, ^)",
                "Sub Later(ByVal How As Integer, Many() As String, Some List As Long)",
                "Many() As String",
            ),
            (
                "Later 1, x, ^",
                "Sub Later(ByVal How As Integer, Many() As String, Some List As Long)",
                "Some List As Long",
            ),
            (
                "Set thing = New Invoice(Nothing, ^",
                "New Invoice(Doc As NotesDocument, ByVal kind As String)",
                "ByVal kind As String",
            ),
            (
                "Dim x As New NotesDateTime(^)",
                "New NotesDateTime(String)",
                "String",
            ),
            ("b.Fill ^", "Sub Fill(What As Variant)", "What As Variant"),
        ] {
            let expected = Some((text.to_owned(), argument.to_owned()));
            assert_eq!(call_at(lines), expected, "{lines}");
        }
        for nothing in [
            "Print ^",
            "Print Left(1, 2)^",
            "Print (^)",
            "' Left(^",
            "x(^)",
        ] {
            assert_eq!(call_at(nothing), None, "{nothing}");
        }
    }
}

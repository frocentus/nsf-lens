//! Reads the tokens and creates names and declarations, in the same order as
//! the compiler of Notes.

use std::collections::HashMap;

use super::builtins::{self, Returns};
use super::classes::{self, Kind};
use super::constants::{stored, Calculator};
use super::lexer::{Line, Mark, Position, Source, Token};
use super::libraries::{Export, Find, Libraries};
use super::object::{Declarations, Names, Place};
use super::syntax::*;
use super::types::{Operator, Type, Value};

pub type Result<T> = std::result::Result<T, String>;

/// Words that cannot be the name of a variable or a procedure.
const RESERVED: &[&str] = &[
    "ACCESS",
    "ALIAS",
    "AND",
    "ANY",
    "APPEND",
    "AS",
    "BASE",
    "BIN",
    "BINARY",
    "BIND",
    "BOOLEAN",
    "BYTE",
    "BYVAL",
    "CALL",
    "CASE",
    "CLASS",
    "CLOSE",
    "COMPARE",
    "CONST",
    "CSTRING",
    "CURRENCY",
    "DECLARE",
    "DEFBOOL",
    "DEFBYTE",
    "DEFCUR",
    "DEFDBL",
    "DEFINT",
    "DEFLNG",
    "DEFSNG",
    "DEFSTR",
    "DEFVAR",
    "DELETE",
    "DIM",
    "DO",
    "DOUBLE",
    "ELSE",
    "ELSEIF",
    "EMPTY",
    "END",
    "EQV",
    "ERASE",
    "ERL",
    "ERR",
    "ERROR",
    "EVALUATE",
    "EVENT",
    "EXECUTE",
    "EXIT",
    "EXPLICIT",
    "FALSE",
    "FIELDS",
    "FOR",
    "FORALL",
    "FROM",
    "FUNCTION",
    "GET",
    "GOSUB",
    "GOTO",
    "IF",
    "IMP",
    "IN",
    "INPUT",
    "INTEGER",
    "IS",
    "ISELEMENT",
    "KILL",
    "LET",
    "LIB",
    "LIKE",
    "LINE",
    "LIST",
    "LISTTAG",
    "LOCK",
    "LONG",
    "LOOP",
    "LSET",
    "ME",
    "MOD",
    "NAME",
    "NEW",
    "NEXT",
    "NOCASE",
    "NOPITCH",
    "NOT",
    "NOTHING",
    "NULL",
    "ON",
    "OPEN",
    "OPTION",
    "OR",
    "OUTPUT",
    "PI",
    "PITCH",
    "PRESERVE",
    "PRINT",
    "PRIVATE",
    "PROPERTY",
    "PUBLIC",
    "PUT",
    "RANDOM",
    "READ",
    "REDIM",
    "REM",
    "REMOVE",
    "RESET",
    "RESUME",
    "RETURN",
    "RSET",
    "RUN",
    "SEEK",
    "SELECT",
    "SENDKEYS",
    "SET",
    "SHARED",
    "SHELL",
    "SINGLE",
    "SPC",
    "STATIC",
    "STEP",
    "STOP",
    "STRING",
    "SUB",
    "TAB",
    "THEN",
    "TO",
    "TRUE",
    "TYPE",
    "UNICODE",
    "UNLOCK",
    "UNTIL",
    "USE",
    "USELSX",
    "VARIANT",
    "WEND",
    "WHILE",
    "WIDTH",
    "WITH",
    "WRITE",
    "XOR",
    "YIELD",
];

/// The functions that convert, and `Abs`, which is one instruction as well.
const CONVERSIONS: [(&str, Type); 9] = [
    ("CBOOL", Type::Boolean),
    ("CBYTE", Type::Byte),
    ("CCUR", Type::Currency),
    ("CDBL", Type::Double),
    ("CINT", Type::Integer),
    ("CLNG", Type::Long),
    ("CSNG", Type::Single),
    ("CSTR", Type::String),
    ("CVAR", Type::Variant),
];

/// Number in the declarations, and flags.
pub const VARIABLE: u16 = 3;
const FUNCTION: u16 = 7;
const SUB: u16 = 8;
const PARAMETER: u16 = 1;
const LOCAL: u16 = 2;
/// A variable that is used without `Dim`, but with a suffix.
const IMPLICIT: u16 = 4;
const PUBLIC: u16 = 0x10;
/// The variables of a procedure cannot need more bytes.
const MAX_LOCALS: u16 = 0x7FFF;
const BY_VALUE: u16 = 0x0800;
/// Limits of this compiler, so that no script needs too much of the stack.
const MAX_NESTING: usize = 40;
const MAX_OPERATORS: usize = 200;

#[derive(Clone)]
enum Known {
    Variable(Variable),
    Constant(Value, Symbol),
}

/// A declaration that comes behind those with `Dim`.
pub enum Late {
    /// The state of a loop, with its offset.
    Loop(u16),
    /// A variable without `Dim`.
    Variable {
        place: Place,
        flags: u16,
        id: u16,
        name: String,
        rest: [u16; 3],
    },
    /// A member of a class of Notes.
    Member(u8, usize),
    /// The name of an item.
    Item(u16, String),
    /// The name of a declaration in a library.
    Import(String),
}

pub struct Script {
    pub names: Names,
    pub declarations: Declarations,
    pub globals_size: u16,
    pub procedures: Vec<Procedure>,
    pub procedure_names: Vec<String>,
    pub late: Vec<Late>,
    /// The names and lines of the parts of the source.
    pub sections: Vec<(u16, u16)>,
    pub libraries: Libraries,
    /// The line and name of each `Use`.
    pub uses: Vec<(u16, u16)>,
    /// The procedures of libraries that are used.
    pub imported: Vec<Imported>,
}

/// Name, number of the declaration, type of the result, and types of the
/// parameters, with `true` for `ByVal`.
pub type Imported = (String, usize, Option<Type>, Vec<(Type, bool)>);

/// The procedure that is being read.
struct Current {
    number: usize,
    name: String,
    known: HashMap<String, Known>,
    size: u32,
    labels: Vec<Label>,
}

struct Label {
    name: String,
    /// Its place in the declarations, if it was there already.
    symbol: Option<u16>,
}

pub struct Parser<'a> {
    find: &'a Find<'a>,
    lines: &'a [Line],
    /// The marks that are not read yet, and the number of lines in front.
    marks: &'a [(usize, Mark)],
    line: usize,
    position: usize,
    script: Script,
    /// All procedures of the script, also those that are still to come, and
    /// what each returns.
    procedures: HashMap<String, Returned>,
    module: HashMap<String, Known>,
    current: Option<Current>,
    /// The variables of the loops around the statement.
    counting: Vec<Variable>,
    public: bool,
    public_names: Vec<String>,
    must_declare: bool,
    /// How many blocks and expressions are around the current one.
    nesting: usize,
    /// The members and items that were used already.
    used: HashMap<(Option<u8>, String), usize>,
    /// Where the arguments of the last member began, and where they ended.
    last_arguments: Option<(usize, usize)>,
}

#[derive(Clone, Copy)]
enum Returned {
    Nothing,
    Value(Type),
    /// A type that this compiler does not know.
    Unknown,
}

/// What ends the statements of a block.
enum End {
    /// `End Sub` and `End Function`
    Procedure,
    If,
    Next,
    Wend,
    Loop,
    Select,
}

fn public_twice(name: &str) -> String {
    format!("{name} is public in a library, too")
}

/// What a function returns, from the line that begins it.
fn returned(tokens: &[Token]) -> Returned {
    let type_ = match tokens {
        [.., Token::Word(word, None), Token::Word(name, None)] if word == "AS" => {
            classes::find(name).map_or_else(|| Type::from_name(name), |c| Some(Type::Object(c)))
        }
        _ => tokens.iter().find_map(|token| match token {
            Token::Word(word, _) if word == "FUNCTION" => None,
            Token::Word(word, _) if matches!(word.as_str(), "PUBLIC" | "PRIVATE" | "STATIC") => {
                None
            }
            Token::Word(_, suffix) => Some(suffix.unwrap_or(Type::Variant)),
            _ => None,
        }),
    };
    type_.map_or(Returned::Unknown, Returned::Value)
}

impl<'a> Parser<'a> {
    pub fn read(
        source: &'a Source,
        module: &str,
        find: &'a Find<'a>,
    ) -> std::result::Result<Script, (Position, String)> {
        let mut parser = Self {
            find,
            lines: &source.lines,
            marks: &source.marks,
            line: 0,
            position: 0,
            script: Script {
                names: Names::new(module),
                declarations: Declarations::new(),
                globals_size: 0,
                procedures: Vec::new(),
                procedure_names: Vec::new(),
                late: Vec::new(),
                sections: Vec::new(),
                libraries: Libraries::default(),
                uses: Vec::new(),
                imported: Vec::new(),
            },
            procedures: HashMap::new(),
            module: HashMap::new(),
            current: None,
            counting: Vec::new(),
            public: false,
            public_names: Vec::new(),
            must_declare: false,
            nesting: 0,
            used: HashMap::new(),
            last_arguments: None,
        };
        match parser.read_module() {
            Ok(()) => Ok(parser.script),
            Err(message) => {
                let line = parser.lines.get(parser.line).or(parser.lines.last());
                Err((line.map_or(Position::START, |line| line.place), message))
            }
        }
    }

    fn read_module(&mut self) -> Result<()> {
        self.find_procedures();
        self.read_marks()?;
        while self.line < self.lines.len() {
            let public = match self.peek_word() {
                Some("PUBLIC") => Some(true),
                Some("PRIVATE") => Some(false),
                _ => None,
            };
            if public.is_some() {
                self.position += 1;
            }
            // `Option Public` is only valid for what follows it.
            let public = public.unwrap_or(self.public);
            match self.peek_word() {
                Some("OPTION") => self.read_option()?,
                Some("DECLARE") => self.skip_forward()?,
                Some("USE") => self.read_use()?,
                Some("DIM") => {
                    self.position += 1;
                    self.read_variables(public)?;
                }
                Some("CONST") => self.read_constants(public)?,
                Some("SUB" | "FUNCTION") => self.read_procedure(public)?,
                Some(word) if !RESERVED.contains(&word) && self.position > 0 => {
                    self.read_variables(public)?;
                }
                Some(word) => return Err(format!("{word} cannot be compiled here yet")),
                None => return Err("this line cannot be compiled".into()),
            }
            self.next_line()?;
        }
        Ok(())
    }

    /// Adds the names of the parts that begin in front of the current line, and
    /// of the files.
    fn read_marks(&mut self) -> Result<()> {
        while let [(before, mark), marks @ ..] = self.marks {
            if *before > self.line {
                break;
            }
            self.marks = marks;
            let (name, line) = match mark {
                Mark::Section(name, line) => (name.as_str(), *line),
                Mark::Include(name) => {
                    self.script.names.add(name);
                    continue;
                }
            };
            let name = match name {
                "(Options)" => 0xFFFF,
                "(Forward)" => 3,
                "(Declarations)" => 0,
                name if name.starts_with('(') => {
                    return Err(format!("the part {name} cannot be compiled yet"));
                }
                name => self.script.names.add(&name.to_ascii_uppercase()),
            };
            self.script.sections.push((name, line));
        }
        Ok(())
    }

    /// Notes knows the procedures that follow, too.
    fn find_procedures(&mut self) {
        for line in self.lines {
            let mut words = line.tokens.iter().map(|token| match token {
                Token::Word(word, _) => word.as_str(),
                _ => "",
            });
            let mut word = words.next();
            if let Some("PUBLIC" | "PRIVATE" | "STATIC") = word {
                word = words.next();
            }
            if let (Some(kind @ ("SUB" | "FUNCTION")), Some(name)) = (word, words.next()) {
                let returned = match kind {
                    "SUB" => Returned::Nothing,
                    _ => returned(&line.tokens),
                };
                self.procedures.insert(name.to_string(), returned);
            }
        }
    }

    fn read_option(&mut self) -> Result<()> {
        self.position += 1;
        match self.word()?.as_str() {
            "PUBLIC" => self.public = true,
            "DECLARE" | "EXPLICIT" => self.must_declare = true,
            option => return Err(format!("Option {option} cannot be compiled yet")),
        }
        Ok(())
    }

    fn read_use(&mut self) -> Result<()> {
        self.position += 1;
        let Some(Token::Text(name)) = self.peek() else {
            return Err("the name of the library is missing".into());
        };
        self.position += 1;
        if name.trim() != name {
            return Err("spaces around the name of a library cannot be compiled yet".into());
        }
        let names = &mut self.script.names;
        let line = self.lines[self.line].place.number;
        self.script.uses.push((line, names.add(name)));
        let libraries = &mut self.script.libraries;
        let index = libraries.add(self.find, name)?;
        libraries.declare(names, &mut self.script.declarations, index);
        let mut names = self.public_names.iter();
        match names.find(|name| self.script.libraries.export(name).is_some()) {
            Some(name) => Err(public_twice(name)),
            None => Ok(()),
        }
    }

    /// Notes refuses a public name that a library has, too.
    fn check_public(&mut self, name: &str) -> Result<()> {
        if self.script.libraries.export(name).is_some() {
            return Err(public_twice(name));
        }
        self.public_names.push(name.to_string());
        Ok(())
    }

    /// Declares a name of a library, if it is one and nothing else is meant.
    fn import(&mut self, name: &str) -> Result<()> {
        if self.known(name).is_some() || self.procedures.contains_key(name) {
            return Ok(());
        }
        let Some(export) = self.script.libraries.export(name) else {
            return Ok(());
        };
        let export = export.clone();
        self.script.names.add(name);
        let number = self.script.late.len();
        let symbol = Symbol::Late(number);
        match export {
            Export::Variable(type_) => {
                let storage = Storage::Library;
                let variable = Variable {
                    type_,
                    storage,
                    symbol,
                };
                self.module
                    .insert(name.to_string(), Known::Variable(variable));
            }
            Export::Constant(value) => {
                self.module
                    .insert(name.to_string(), Known::Constant(value, symbol));
            }
            Export::Procedure {
                result, parameters, ..
            } => {
                let returned = result.map_or(Returned::Nothing, Returned::Value);
                self.procedures.insert(name.to_string(), returned);
                let imported = (name.to_string(), number, result, parameters);
                self.script.imported.push(imported);
            }
            Export::Other => {
                return Err(format!(
                    "{name} of a library has a type that cannot be compiled yet"
                ))
            }
        }
        self.script.late.push(Late::Import(name.to_string()));
        Ok(())
    }

    /// `Declare Sub Name(...)` for a procedure of the script, which Designer
    /// writes itself.
    fn skip_forward(&mut self) -> Result<()> {
        self.position += 1;
        let mut word = self.word()?;
        if matches!(word.as_str(), "PUBLIC" | "PRIVATE") {
            word = self.word()?;
        }
        if !matches!(word.as_str(), "SUB" | "FUNCTION") {
            return Err("this declaration cannot be compiled yet".into());
        }
        let name = self.word()?;
        if !self.procedures.contains_key(&name) || self.rest_has("LIB") {
            return Err("functions of other libraries cannot be compiled yet".into());
        }
        if !self.accept("(") || self.accept(")") {
            // Only here Notes also takes the class of the result from it.
            let result = self.type_of(None)?;
            self.class_of(result);
        } else {
            // It takes the names of the parameters from it, but not their types.
            loop {
                self.accept_word("BYVAL");
                let (name, _) = self.name()?;
                self.script.names.add(&name);
                if self.accept("(") {
                    return Err("arrays cannot be compiled yet".into());
                }
                while !matches!(self.peek(), None | Some(Token::Symbol("," | ")"))) {
                    self.position += 1;
                }
                if !self.accept(",") {
                    break;
                }
            }
        }
        self.position = self.tokens().len();
        Ok(())
    }

    fn rest_has(&self, word: &str) -> bool {
        self.tokens()[self.position..]
            .iter()
            .any(|token| matches!(token, Token::Word(found, _) if found == word))
    }

    fn read_variables(&mut self, public: bool) -> Result<()> {
        loop {
            self.read_variable(public)?;
            if !self.accept(",") {
                return Ok(());
            }
        }
    }

    fn read_variable(&mut self, public: bool) -> Result<()> {
        let (name, suffix) = self.name()?;
        if self.accept("(") || self.accept_word("LIST") {
            return Err("arrays and lists cannot be compiled yet".into());
        }
        let type_ = self.type_of(suffix)?;
        self.add_variable(&name, type_, public, None)?;
        Ok(())
    }

    /// Reads `As ...`.
    fn type_of(&mut self, suffix: Option<Type>) -> Result<Type> {
        if !self.accept_word("AS") {
            return Ok(suffix.unwrap_or(Type::Variant));
        }
        if suffix.is_some() {
            return Err("the name already has a type".into());
        }
        let word = self.word()?;
        if word == "STRING" && self.peek() == Some(&Token::Symbol("*")) {
            return Err("strings with a fixed length cannot be compiled yet".into());
        }
        if let Some(class) = classes::find(&word) {
            return Ok(Type::Object(class));
        }
        Type::from_name(&word).ok_or_else(|| format!("the type {word} cannot be compiled yet"))
    }

    /// Adds a variable. Its `implicit` flags are there if it has no `Dim`.
    fn add_variable(
        &mut self,
        name: &str,
        type_: Type,
        public: bool,
        implicit: Option<u16>,
    ) -> Result<Variable> {
        self.check_new(name)?;
        if public && self.current.is_none() {
            self.check_public(name)?;
        }
        let id = self.script.names.add(name);
        let class = self.class_of(type_);
        let align = |size: u32| size.next_multiple_of(u32::from(type_.alignment()));
        let (place, flags, offset, storage): (_, _, _, fn(u16) -> Storage) = match &mut self.current
        {
            Some(current) => {
                let offset = align(current.size);
                current.size = offset + u32::from(type_.size());
                (
                    Place::Locals(current.number),
                    LOCAL | implicit.unwrap_or(0),
                    offset,
                    Storage::Local,
                )
            }
            None => {
                let offset = align(u32::from(self.script.globals_size));
                self.script.globals_size =
                    small(offset + u32::from(type_.size())).ok_or("too many variables")?;
                let flags = if public { PUBLIC } else { 0 };
                (Place::Module, flags, offset, Storage::Module)
            }
        };
        let offset = small(offset).ok_or("too many variables")?;
        let rest = [type_.number(), offset, class];
        let symbol = if implicit.is_some() {
            self.script.late.push(Late::Variable {
                place,
                flags,
                id,
                name: name.to_string(),
                rest,
            });
            Symbol::Late(self.script.late.len() - 1)
        } else {
            let declarations = &mut self.script.declarations;
            Symbol::At(declarations.add(place, VARIABLE, flags, (id, name), rest))
        };
        let variable = Variable {
            type_,
            storage: storage(offset),
            symbol,
        };
        self.remember(name, Known::Variable(variable));
        Ok(variable)
    }

    /// The declaration of the class of an object.
    fn class_of(&mut self, type_: Type) -> u16 {
        match type_ {
            Type::Object(class) => {
                let names = &mut self.script.names;
                self.script.declarations.class(names, class)
            }
            _ => 0,
        }
    }

    fn check_new(&self, name: &str) -> Result<()> {
        let known = match &self.current {
            Some(current) => &current.known,
            None => &self.module,
        };
        let procedure = self.procedures.contains_key(name);
        if known.contains_key(name) || self.current.is_none() && procedure {
            return Err(format!("{name} is declared twice"));
        }
        if builtins::is_function(name) {
            return Err(format!("{name} is the name of a function already"));
        }
        if procedure {
            return Err(format!(
                "a variable with the name of a procedure ({name}) cannot be compiled yet"
            ));
        }
        Ok(())
    }

    fn remember(&mut self, name: &str, known: Known) {
        match &mut self.current {
            Some(current) => current.known.insert(name.to_string(), known),
            None => self.module.insert(name.to_string(), known),
        };
    }

    fn read_constants(&mut self, public: bool) -> Result<()> {
        self.position += 1;
        loop {
            let (name, suffix) = self.name()?;
            self.check_new(&name)?;
            if public && self.current.is_none() {
                self.check_public(&name)?;
            }
            let id = self.script.names.add(&name);
            self.expect("=")?;
            let expression = self.expression()?;
            let is_literal = matches!(expression, Expression::Constant(_));
            let mut calculator = Calculator {
                names: &mut self.script.names,
                declarations: &mut self.script.declarations,
            };
            let value = match (fold(&expression)?, suffix) {
                // This is the constant itself, and not another one.
                (Some(value), None) if is_literal => value,
                (Some(value), Some(type_)) if is_literal && value.type_() == type_ => value,
                (Some(_), _) => {
                    let (value, new) = calculator.calculate(&expression)?;
                    calculator.settle(value, new, suffix.unwrap_or(Type::Variant))?
                }
                (None, _) => return Err("the value is not constant".into()),
            };
            let (place, flags) = match &self.current {
                Some(current) => (Place::Locals(current.number), LOCAL),
                None => (Place::Module, if public { PUBLIC } else { 0 }),
            };
            let position = self.script.declarations.add_constant(
                place,
                flags,
                (id, &name),
                value.type_().number(),
                stored(&mut self.script.names, &value),
            );
            self.remember(&name, Known::Constant(value, Symbol::At(position)));
            if !self.accept(",") {
                return Ok(());
            }
        }
    }

    fn read_procedure(&mut self, public: bool) -> Result<()> {
        let function = self.word()? == "FUNCTION";
        let (name, suffix) = self.name()?;
        if public {
            self.check_public(&name)?;
        }
        let id = self.script.names.add(&name);
        let mut parameters = Vec::new();
        if self.accept("(") && !self.accept(")") {
            loop {
                let by_value = self.accept_word("BYVAL");
                let (name, suffix) = self.name()?;
                let id = self.script.names.add(&name);
                if self.accept("(") || self.accept_word("LIST") {
                    return Err("arrays and lists cannot be compiled yet".into());
                }
                let type_ = self.type_of(suffix)?;
                if by_value && matches!(type_, Type::Object(_)) {
                    return Err("objects cannot be passed by value".into());
                }
                self.class_of(type_);
                parameters.push((name, id, Parameter { type_, by_value }));
                if !self.accept(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        let result = match function {
            true => Some(self.type_of(suffix)?),
            false if suffix.is_some() => return Err("a Sub has no type".into()),
            false => None,
        };

        let result_class = result.map_or(0, |type_| self.class_of(type_));
        let mut classes = Vec::new();
        for (_, _, parameter) in &parameters {
            classes.push(self.class_of(parameter.type_));
        }

        let public = public && !matches!(name.as_str(), "INITIALIZE" | "TERMINATE");
        let declarations = &mut self.script.declarations;
        let (number, symbol) = declarations.add_procedure(
            if function { FUNCTION } else { SUB },
            if public { PUBLIC } else { 0 },
            (id, &name),
            result.map_or(0, Type::number),
        );
        match name.as_str() {
            "INITIALIZE" => declarations.initialize = symbol,
            "TERMINATE" => declarations.terminate = symbol,
            _ => {}
        }
        if self.script.procedure_names.contains(&name) || parameters.len() > 255 {
            return Err("this procedure cannot be compiled".into());
        }
        let mut known = HashMap::new();
        let place = Place::Locals(number);
        if let Some(type_) = result {
            let rest = [type_.number(), 0, result_class];
            let symbol = declarations.add(place, VARIABLE, PARAMETER, (id, &name), rest);
            let storage = Storage::Reference(0);
            let variable = Variable {
                type_,
                storage,
                symbol: Symbol::At(symbol),
            };
            known.insert(name.clone(), Known::Variable(variable));
        }
        let mut list = Vec::new();
        for (index, (name, id, parameter)) in parameters.into_iter().enumerate() {
            let class = classes[index];
            let index = index as u16 + u16::from(function);
            let type_ = parameter.type_;
            let flag = if parameter.by_value { BY_VALUE } else { 0 };
            let rest = [type_.number() | flag, index, class];
            let symbol = declarations.add(place, VARIABLE, PARAMETER, (id, &name), rest);
            let storage = match parameter.by_value {
                true => Storage::Copy,
                false => Storage::Reference(index),
            };
            let variable = Known::Variable(Variable {
                type_,
                storage,
                symbol: Symbol::At(symbol),
            });
            if known.insert(name.clone(), variable).is_some() {
                return Err(format!("{name} is declared twice"));
            }
            list.push(parameter);
        }
        declarations.set_parameters(number, list.len() as u16);

        self.current = Some(Current {
            number,
            name: name.clone(),
            known,
            size: 0,
            labels: Vec::new(),
        });
        self.next_line()?;
        let body = self.block(&End::Procedure)?;
        self.position += 1;
        if self.word()? != if function { "FUNCTION" } else { "SUB" } {
            return Err("the end does not match the procedure".into());
        }
        let current = self.current.take().ok_or("")?;
        let size = small(current.size).filter(|&size| size <= MAX_LOCALS);
        let size = size.ok_or("too many variables")?;
        if let Some(label) = current.labels.iter().find(|label| label.symbol.is_none()) {
            return Err(format!("the label {} is not in the procedure", label.name));
        }
        // The labels are declared where they are, and not where they are used.
        let labels = current.labels.iter();
        let labels = labels.filter_map(|label| label.symbol).collect();
        self.script.declarations.set_locals_size(number, size);
        self.script.procedure_names.push(name);
        self.script.procedures.push(Procedure {
            number,
            symbol,
            result,
            parameters: list,
            labels,
            body,
        });
        Ok(())
    }

    /// The number of a label.
    fn label(&mut self, name: &str) -> Result<usize> {
        self.script.names.add(name);
        let labels = &mut self.current.as_mut().ok_or("")?.labels;
        let known = labels.iter().position(|label| label.name == name);
        Ok(known.unwrap_or_else(|| {
            let (name, symbol) = (name.to_string(), None);
            labels.push(Label { name, symbol });
            labels.len() - 1
        }))
    }

    /// The label behind `GoTo` and similar.
    fn target(&mut self) -> Result<usize> {
        let (name, suffix) = self.name()?;
        if suffix.is_some() {
            return Err("a label has no type".into());
        }
        self.label(&name)
    }

    /// Reads a label in front of a statement, if there is one.
    fn read_label(&mut self) -> Result<Option<StatementKind>> {
        let [Token::Word(name, None), Token::Symbol(":"), ..] = self.tokens() else {
            return Ok(None);
        };
        if RESERVED.contains(&name.as_str()) || builtins::is_function(name) {
            return Err(format!("{name} cannot be a label"));
        }
        let number = self.label(name)?;
        let current = self.current.as_mut().ok_or("")?;
        let label = &mut current.labels[number];
        if label.symbol.is_some() {
            return Err(format!("the label {name} is there twice"));
        }
        let id = self.script.names.add(name);
        let declarations = &mut self.script.declarations;
        label.symbol = Some(declarations.add_label(current.number, (id, name)));
        self.position = 2;
        Ok(Some(StatementKind::Label(number)))
    }

    /// Reads statements up to the word that ends them, but not this word.
    fn block(&mut self, end: &End) -> Result<Block> {
        self.nest()?;
        let mut statements = Vec::new();
        loop {
            let Some(line) = self.lines.get(self.line) else {
                return Err("the end of a block is missing".into());
            };
            if self.position == 0 {
                if let Some(kind) = self.read_label()? {
                    statements.push(Statement {
                        line: Some(line.place),
                        kind,
                    });
                }
            }
            if self.at_end(end) {
                self.nesting -= 1;
                return Ok(Block {
                    statements,
                    end: line.place,
                });
            }
            let only_label = self.position > 0 && self.peek().is_none();
            if only_label {
                self.next_line()?;
                continue;
            }
            if let Some(kind) = self.statement()? {
                statements.push(Statement {
                    line: Some(line.place),
                    kind,
                });
            }
            self.next_line()?;
        }
    }

    fn at_end(&self, end: &End) -> bool {
        let rest = self.tokens().get(self.position..).unwrap_or_default();
        let mut words = rest.iter().map(|token| match token {
            Token::Word(word, _) => word.as_str(),
            _ => "",
        });
        let first = words.next();
        let second = words.next();
        match end {
            End::Procedure => first == Some("END") && matches!(second, Some("SUB" | "FUNCTION")),
            End::If => {
                matches!(first, Some("ELSE" | "ELSEIF" | "ENDIF"))
                    || first == Some("END") && second == Some("IF")
            }
            End::Next => first == Some("NEXT"),
            End::Wend => first == Some("WEND"),
            End::Loop => first == Some("LOOP"),
            End::Select => {
                first == Some("CASE") || first == Some("END") && second == Some("SELECT")
            }
        }
    }

    /// Reads one statement, with all lines that belong to it. Declarations have
    /// no code.
    fn statement(&mut self) -> Result<Option<StatementKind>> {
        let Some(word) = self.peek_word().map(str::to_string) else {
            return Err("this statement cannot be compiled yet".into());
        };
        self.import(&word)?;
        let next = self.tokens().get(self.position + 1).cloned();
        let statement = match word.as_str() {
            "DIM" => {
                self.position += 1;
                return self.read_new_objects();
            }
            "CONST" => {
                self.read_constants(false)?;
                return Ok(None);
            }
            "LET" => {
                self.position += 1;
                self.assignment()?
            }
            "CALL" if self.calls_object()? => {
                self.position += 1;
                match self.operand()? {
                    Expression::Member(access) => self.call_member(*access)?,
                    Expression::Item(item) => StatementKind::CallItem(*item),
                    _ => return Err("this cannot be called yet".into()),
                }
            }
            "CALL" => {
                self.position += 1;
                let (name, _) = self.name()?;
                self.import(&name)?;
                self.script.names.add(&name);
                let arguments = match self.accept("(") {
                    true => self.arguments(")")?,
                    false => Vec::new(),
                };
                self.call(name, arguments)?
            }
            "SET" => self.read_set()?,
            "IF" => self.read_if()?,
            "FOR" => self.read_for()?,
            "WHILE" => self.read_while()?,
            "DO" => self.read_do()?,
            "SELECT" => self.read_select()?,
            "PRINT" => self.read_print()?,
            "EXIT" => {
                self.position += 1;
                match self.word()?.as_str() {
                    "FOR" => StatementKind::ExitFor,
                    "DO" => StatementKind::ExitDo,
                    "SUB" | "FUNCTION" => StatementKind::ExitProcedure,
                    what => return Err(format!("Exit {what} cannot be compiled yet")),
                }
            }
            "END"
                if matches!(next, None | Some(Token::Symbol(":")))
                    || matches!(&next, Some(Token::Word(word, _)) if word == "ELSE") =>
            {
                self.position += 1;
                StatementKind::End
            }
            "GOTO" => {
                self.position += 1;
                StatementKind::GoTo(self.target()?)
            }
            "GOSUB" => {
                self.position += 1;
                StatementKind::GoSub(self.target()?)
            }
            "RETURN" => {
                self.position += 1;
                StatementKind::Return
            }
            "BEEP" => {
                self.position += 1;
                StatementKind::Builtin(&[6, 1], None)
            }
            "RANDOMIZE" => {
                self.position += 1;
                match self.is_at_end() {
                    // The time of the day.
                    true => StatementKind::Builtin(&[6, 0x36, 6, 8], None),
                    false => {
                        StatementKind::Builtin(&[6, 8], Some((self.expression()?, Type::Single)))
                    }
                }
            }
            "SLEEP" => {
                self.position += 1;
                StatementKind::Builtin(&[6, 0x5E], Some((self.expression()?, Type::Double)))
            }
            "ON" => self.read_on()?,
            "RESUME" => {
                self.position += 1;
                StatementKind::Resume(match self.peek() {
                    Some(Token::Number(Value::Integer(0))) => {
                        self.position += 1;
                        Resume::Same
                    }
                    Some(Token::Word(word, _)) if word == "NEXT" => {
                        self.position += 1;
                        Resume::Next
                    }
                    Some(Token::Word(word, _)) if word != "ELSE" => Resume::Label(self.target()?),
                    _ => Resume::Same,
                })
            }
            "ERROR" => {
                self.position += 1;
                let number = self.expression()?;
                let text = match self.accept(",") {
                    true => Some(self.expression()?),
                    false => None,
                };
                StatementKind::Error(number, text)
            }
            "ERR" if next == Some(Token::Symbol("=")) => {
                self.position += 2;
                StatementKind::SetErr(self.expression()?)
            }
            "MSGBOX" | "MESSAGEBOX" => {
                self.position += 1;
                let mut arguments = Vec::new();
                loop {
                    arguments.push(match self.peek() {
                        Some(Token::Symbol(",")) | None => None,
                        _ => Some(self.expression()?),
                    });
                    if !self.accept(",") {
                        break;
                    }
                }
                if arguments.len() > 3 || arguments[0].is_none() {
                    return Err("these arguments are not valid".into());
                }
                arguments.resize_with(3, || None);
                StatementKind::MessageBox(arguments)
            }
            _ if RESERVED.contains(&word.as_str()) => {
                return Err(format!("the statement {word} cannot be compiled yet"))
            }
            _ if next == Some(Token::Symbol("=")) => self.assignment()?,
            _ if self.starts_object(next.as_ref()) => self.object_statement()?,
            _ => {
                self.position += 1;
                if !self.procedures.contains_key(&word) {
                    return Err(format!("{word} cannot be compiled here yet"));
                }
                self.script.names.add(&word);
                let arguments = match self.peek() {
                    None => Vec::new(),
                    _ => self.arguments("")?,
                };
                self.call(word, arguments)?
            }
        };
        Ok(Some(statement))
    }

    fn read_on(&mut self) -> Result<StatementKind> {
        self.position += 1;
        if self.peek_word() != Some("ERROR") {
            let value = self.expression()?;
            let returns = match self.word()?.as_str() {
                "GOTO" => false,
                "GOSUB" => true,
                word => return Err(format!("{word} is not expected here")),
            };
            let mut labels = Vec::new();
            while labels.is_empty() || self.accept(",") {
                labels.push(self.target()?);
            }
            if labels.len() > 255 {
                return Err("too many labels".into());
            }
            return Ok(StatementKind::OnValue(value, returns, labels));
        }
        self.position += 1;
        let number = match self.peek() {
            Some(Token::Word(word, _)) if matches!(word.as_str(), "GOTO" | "RESUME") => 0,
            Some(Token::Number(Value::Integer(number @ 0..))) => {
                self.position += 1;
                *number as u16
            }
            Some(Token::Word(name, None)) => {
                self.import(name)?;
                self.script.names.add(name);
                self.position += 1;
                match self.known(name) {
                    Some(Known::Constant(Value::Integer(number @ 0..), _)) => *number as u16,
                    _ => return Err(format!("{name} is not the number of an error")),
                }
            }
            _ => return Err("the number of the error cannot be compiled".into()),
        };
        let resume = match self.word()?.as_str() {
            "GOTO" => false,
            "RESUME" => true,
            word => return Err(format!("{word} is not expected here")),
        };
        let handler = match self.peek() {
            Some(Token::Number(Value::Integer(0))) if !resume => {
                self.position += 1;
                self.error_state()?;
                Handler::Off
            }
            _ if resume => {
                self.expect_word("NEXT")?;
                Handler::Next(self.error_state()?)
            }
            _ => {
                let label = self.target()?;
                Handler::GoTo(label, self.error_state()?)
            }
        };
        Ok(StatementKind::OnError(number, handler))
    }

    /// Each handler has some memory of its own.
    fn error_state(&mut self) -> Result<u16> {
        let current = self.current.as_mut().ok_or("")?;
        let offset = current.size.next_multiple_of(4);
        current.size = offset + 24;
        small(offset).ok_or_else(|| "too many variables".into())
    }

    /// Reads the variables of a `Dim`, which can create objects.
    fn read_new_objects(&mut self) -> Result<Option<StatementKind>> {
        let tokens = self.tokens();
        let new = |token: &Token| matches!(token, Token::Word(word, _) if word == "NEW");
        if !tokens.iter().any(new) {
            self.read_variables(false)?;
            return Ok(None);
        }
        let mut objects = Vec::new();
        loop {
            let next = self.tokens().get(self.position + 2);
            if !next.is_some_and(new) {
                self.read_variable(false)?;
            } else {
                let (name, suffix) = self.name()?;
                self.expect_word("AS")?;
                self.expect_word("NEW")?;
                let class = self.new_class()?;
                if suffix.is_some() {
                    return Err("the name already has a type".into());
                }
                let variable = self.add_variable(&name, Type::Object(class), false, None)?;
                let arguments = self.new_arguments()?;
                objects.push(StatementKind::New(variable, class, arguments));
            }
            if !self.accept(",") {
                return Ok(Some(StatementKind::NewObjects(objects)));
            }
        }
    }

    fn new_class(&mut self) -> Result<u8> {
        let word = self.word()?;
        let class = classes::find(&word).ok_or_else(|| format!("the class {word} is not known"))?;
        match classes::class(class).new {
            Some(_) => Ok(class),
            None => Err(format!("objects of {word} cannot be created")),
        }
    }

    fn new_arguments(&mut self) -> Result<Vec<Expression>> {
        match self.accept("(") {
            true => self.arguments(")"),
            false => Ok(Vec::new()),
        }
    }

    fn read_set(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let next = self.tokens().get(self.position + 1);
        if self.starts_object(next) {
            let target = self.operand()?;
            self.expect("=")?;
            return self.set_part(target);
        }
        let (name, suffix) = self.name()?;
        self.import(&name)?;
        let variable = self.variable(&name, suffix, true)?;
        self.expect("=")?;
        if self.accept_word("NEW") {
            let class = self.new_class()?;
            self.class_of(Type::Object(class));
            let arguments = self.new_arguments()?;
            return Ok(StatementKind::New(variable, class, arguments));
        }
        Ok(StatementKind::Set(variable, self.expression()?))
    }

    /// Reads the object for a property, an item or an element.
    fn set_part(&mut self, target: Expression) -> Result<StatementKind> {
        if self.peek_word() == Some("NEW") {
            return Err("a new object can only be stored in a variable yet".into());
        }
        let value = self.expression()?;
        match target {
            Expression::Member(access) => {
                let member = &classes::class(access.class).members[access.member];
                match (member.kind, member.result.class) {
                    (Kind::Property, Some(_)) => Ok(StatementKind::SetMember(*access, value)),
                    _ => Err(format!("{} cannot be set to an object", member.name)),
                }
            }
            Expression::Item(item) => Ok(StatementKind::SetItem(*item, value)),
            Expression::Element(variable, indexes) => {
                Ok(StatementKind::SetElement(variable, indexes, value))
            }
            _ => Err("this cannot be set yet".into()),
        }
    }

    /// Whether the statement has no more tokens.
    fn is_at_end(&self) -> bool {
        matches!(self.peek(), None | Some(Token::Symbol(":"))) || self.peek_word() == Some("ELSE")
    }

    /// Whether a function is called here for a member of what it returns.
    fn is_object_of_call(&self, position: usize) -> bool {
        let tokens = self.tokens().get(position..).unwrap_or_default();
        let [Token::Word(name, None), Token::Symbol("("), rest @ ..] = tokens else {
            return false;
        };
        if self.known(name).is_some() || !self.procedures.contains_key(name) {
            return false;
        }
        let mut open = 1;
        let end = rest.iter().position(|token| {
            match token {
                Token::Symbol("(") => open += 1,
                Token::Symbol(")") => open -= 1,
                _ => {}
            }
            open == 0
        });
        end.is_some_and(|end| rest.get(end + 1) == Some(&Token::Symbol(".")))
    }

    /// Whether `Call` stands in front of a member of an object.
    fn calls_object(&mut self) -> Result<bool> {
        let name = self.tokens().get(self.position + 1).cloned();
        let Some(Token::Word(word, None)) = name else {
            return Ok(false);
        };
        self.import(&word)?;
        let next = |offset| self.tokens().get(self.position + offset);
        let is_variant =
            matches!(self.known(&word), Some(Known::Variable(v)) if v.type_ == Type::Variant);
        Ok(self.is_object_of_call(self.position + 1)
            || next(2) == Some(&Token::Symbol("."))
            || is_variant && next(2) == Some(&Token::Symbol("(")))
    }

    /// Whether a statement begins with a member of an object, or an element.
    fn starts_object(&self, next: Option<&Token>) -> bool {
        if self.is_object_of_call(self.position) {
            return true;
        }
        let known = self.peek_word().and_then(|word| self.known(word));
        let Some(Known::Variable(variable)) = known else {
            let is_function = |word| self.procedures.contains_key(word);
            let is_member = next == Some(&Token::Symbol("."));
            return known.is_none() && is_member && self.peek_word().is_some_and(is_function);
        };
        match next {
            Some(Token::Symbol(".")) => true,
            Some(Token::Symbol("(")) => variable.type_ == Type::Variant,
            _ => false,
        }
    }

    /// Reads `object.member = value`, `array(0) = value` or a call without
    /// `Call`.
    fn object_statement(&mut self) -> Result<StatementKind> {
        self.last_arguments = None;
        let target = self.operand()?;
        if self.accept("=") {
            let value = self.expression()?;
            return match target {
                Expression::Member(access) => {
                    let member = &classes::class(access.class).members[access.member];
                    match member.kind {
                        Kind::Property => Ok(StatementKind::LetMember(*access, value)),
                        _ => Err(format!("{} cannot be set", member.name)),
                    }
                }
                Expression::Item(item) => Ok(StatementKind::LetItem(*item, value)),
                Expression::Element(variable, indexes) => {
                    Ok(StatementKind::LetElement(variable, indexes, value))
                }
                _ => Err("this cannot be set yet".into()),
            };
        }
        // Parentheses do not belong to a call without `Call`, but to its first
        // argument.
        if let Some((start, end)) = self.last_arguments {
            if end == self.position {
                self.position = start;
            }
        }
        let arguments = match self.is_at_end() {
            true => Vec::new(),
            false => self.method_arguments("")?,
        };
        match target {
            Expression::Member(mut access) => {
                access.arguments = arguments;
                self.call_member(*access)
            }
            Expression::Item(mut item) => {
                item.arguments = arguments;
                Ok(StatementKind::CallItem(*item))
            }
            _ => Err("this statement cannot be compiled yet".into()),
        }
    }

    fn call_member(&mut self, access: Access) -> Result<StatementKind> {
        let member = &classes::class(access.class).members[access.member];
        match member.kind {
            Kind::Method => Ok(StatementKind::CallMember(access)),
            _ => Err(format!("{} cannot be called", member.name)),
        }
    }

    /// Reads the members behind an object or a value.
    fn members(&mut self, mut object: Expression, mut type_: Type) -> Result<Expression> {
        loop {
            if type_ == Type::Variant && self.accept("(") {
                let indexes = self.arguments(")")?;
                if indexes.is_empty() || indexes.len() > 8 {
                    return Err("this index cannot be compiled".into());
                }
                object = match object {
                    Expression::Variable(variable) => Expression::Element(variable, indexes),
                    object => Expression::Indexed(Box::new(object), indexes),
                };
                match self.peek() {
                    Some(Token::Symbol("(")) => {
                        return Err("this cannot be compiled behind an element yet".into());
                    }
                    Some(Token::Symbol(".")) => continue,
                    _ => return Ok(object),
                }
            }
            if !self.accept(".") {
                return Ok(object);
            }
            let class = match type_ {
                Type::Object(class) => Some(class),
                Type::Variant => None,
                _ => return Err("this value has no members".into()),
            };
            let Some(Token::Word(name, None)) = self.peek().cloned() else {
                return Err("the name of a member is missing".into());
            };
            self.position += 1;
            let id = self.script.names.add(&name);
            let found = match class.map(classes::class) {
                Some(known) => {
                    let member = known.member(&name);
                    let other = classes::OTHER_DOCUMENT_MEMBERS.contains(&name.as_str());
                    if member.is_none() && (!known.has_items || other) {
                        return Err(format!("{name} of {} cannot be compiled yet", known.name));
                    }
                    member
                }
                None => None,
            };
            let (Some(class), Some(member)) = (class, found) else {
                let symbol = self.use_late((None, name.clone()), Late::Item(id, name));
                let start = self.position;
                let is_indexed = self.accept("(");
                let arguments = match is_indexed {
                    true => self.method_arguments(")")?,
                    false => Vec::new(),
                };
                object = Expression::Item(Box::new(Item {
                    object,
                    symbol,
                    is_indexed,
                    arguments,
                }));
                type_ = Type::Variant;
                self.last_arguments = Some((start, self.position));
                continue;
            };
            let symbol = self.use_late((Some(class), name), Late::Member(class, member));
            let start = self.position;
            let details = &classes::class(class).members[member];
            let arguments = match details.kind == Kind::Method && self.accept("(") {
                true => self.method_arguments(")")?,
                false => Vec::new(),
            };
            self.last_arguments = Some((start, self.position));
            object = Expression::Member(Box::new(Access {
                object,
                class,
                member,
                symbol,
                arguments,
            }));
            match details.result.type_() {
                Some(result) => type_ = result,
                None => return Ok(object),
            }
        }
    }

    /// The number of a declaration, which is only added once.
    fn use_late(&mut self, key: (Option<u8>, String), late: Late) -> usize {
        *self.used.entry(key).or_insert_with(|| {
            self.script.late.push(late);
            self.script.late.len() - 1
        })
    }

    fn assignment(&mut self) -> Result<StatementKind> {
        let (name, suffix) = self.name()?;
        let variable = self.variable(&name, suffix, true)?;
        self.expect("=")?;
        Ok(StatementKind::Let(variable, self.expression()?))
    }

    fn call(&mut self, name: String, arguments: Vec<Expression>) -> Result<StatementKind> {
        if !self.procedures.contains_key(&name) {
            return Err(format!("{name} is not a procedure of the script"));
        }
        Ok(StatementKind::Call(name, arguments))
    }

    fn read_if(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let condition = self.expression()?;
        self.expect_word("THEN")?;
        if self.peek().is_some() {
            let then = self.short_statements()?;
            let otherwise = match self.accept_word("ELSE") {
                true => Some(self.short_statements()?),
                false => None,
            };
            return Ok(StatementKind::ShortIf(condition, then, otherwise));
        }
        self.next_line()?;
        let then = self.block(&End::If)?;
        let mut else_ifs = Vec::new();
        let mut otherwise = None;
        loop {
            match self.word()?.as_str() {
                "ELSEIF" if otherwise.is_none() => {
                    let condition = self.expression()?;
                    self.expect_word("THEN")?;
                    self.next_line()?;
                    else_ifs.push((condition, self.block(&End::If)?));
                }
                "ELSE" if otherwise.is_none() => {
                    self.next_line()?;
                    otherwise = Some(self.block(&End::If)?);
                }
                "END" => {
                    self.position += 1;
                    break;
                }
                word => return Err(format!("{word} is not expected here")),
            }
        }
        Ok(StatementKind::If(If {
            condition,
            then,
            else_ifs,
            otherwise,
        }))
    }

    /// The statements behind `Then` or `Else` in the same line.
    fn short_statements(&mut self) -> Result<Vec<Statement>> {
        let mut statements = Vec::new();
        loop {
            if matches!(
                self.peek_word(),
                Some("FOR" | "WHILE" | "DO" | "SELECT" | "IF")
            ) {
                return Err("this statement cannot be compiled in one line yet".into());
            }
            let kind = self
                .statement()?
                .ok_or("a declaration cannot be compiled here yet")?;
            statements.push(Statement { line: None, kind });
            if !self.accept(":") {
                return Ok(statements);
            }
        }
    }

    fn read_for(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let (name, suffix) = self.name()?;
        self.import(&name)?;
        let variable = self.variable(&name, suffix, true)?;
        self.expect("=")?;
        let from = self.expression()?;
        self.expect_word("TO")?;
        let to = self.expression()?;
        let step = match self.accept_word("STEP") {
            true => Some(self.expression()?),
            false => None,
        };
        self.next_line()?;
        if self.counting.contains(&variable) {
            return Err("the variable of this loop counts in an outer loop already".into());
        }
        self.counting.push(variable);
        let body = self.block(&End::Next)?;
        self.counting.pop();
        self.position += 1;
        if self.peek().is_some() {
            let (end, suffix) = self.name()?;
            if end != name || self.variable(&end, suffix, true)? != variable {
                return Err("Next has another variable than For".into());
            }
        }
        let current = self.current.as_mut().ok_or("")?;
        let offset = current.size.next_multiple_of(8);
        current.size = offset + 72;
        let offset = small(offset).ok_or("too many variables")?;
        Ok(StatementKind::For(For {
            variable,
            from,
            to,
            step,
            body,
            number: self.add_loop(offset),
        }))
    }

    /// The declarations of the loops come behind all others.
    fn add_loop(&mut self, offset: u16) -> usize {
        self.script.late.push(Late::Loop(offset));
        self.script.late.len() - 1
    }

    fn read_while(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let condition = self.expression()?;
        self.next_line()?;
        let body = self.block(&End::Wend)?;
        self.position += 1;
        Ok(StatementKind::Do(Do {
            head: Some(Condition::While(condition)),
            body,
            tail: None,
        }))
    }

    fn read_do(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let head = self.condition()?;
        self.next_line()?;
        let body = self.block(&End::Loop)?;
        self.position += 1;
        let tail = self.condition()?;
        if head.is_some() && tail.is_some() {
            return Err("a loop cannot have two conditions".into());
        }
        Ok(StatementKind::Do(Do { head, body, tail }))
    }

    fn condition(&mut self) -> Result<Option<Condition>> {
        Ok(if self.accept_word("WHILE") {
            Some(Condition::While(self.expression()?))
        } else if self.accept_word("UNTIL") {
            Some(Condition::Until(self.expression()?))
        } else {
            None
        })
    }

    fn read_select(&mut self) -> Result<StatementKind> {
        self.position += 1;
        self.expect_word("CASE")?;
        let value = self.expression()?;
        self.next_line()?;
        if !self.at_end(&End::Select) {
            return Err("a statement in front of the first Case is not valid".into());
        }
        let mut cases = Vec::new();
        let mut otherwise = None;
        while self.word()? == "CASE" {
            let line = self.lines[self.line].place;
            if otherwise.is_some() {
                return Err("Case Else must be the last one".into());
            }
            if self.accept_word("ELSE") {
                self.next_line()?;
                otherwise = Some(self.block(&End::Select)?.statements);
                continue;
            }
            let mut conditions = Vec::new();
            loop {
                conditions.push(self.read_case()?);
                if !self.accept(",") {
                    break;
                }
            }
            self.next_line()?;
            cases.push((line, conditions, self.block(&End::Select)?.statements));
        }
        self.position += 1;
        Ok(StatementKind::Select(Select {
            value,
            cases,
            otherwise: otherwise.unwrap_or_default(),
        }))
    }

    fn read_case(&mut self) -> Result<Case> {
        let is = self.accept_word("IS");
        if let Some(Token::Symbol(symbol)) = self.peek() {
            if let Some(operator) = comparison(symbol) {
                self.position += 1;
                return Ok(Case::Is(operator, self.expression()?));
            }
        }
        if is {
            return Err("an operator is missing".into());
        }
        let value = self.expression()?;
        Ok(match self.accept_word("TO") {
            true => Case::Range(value, self.expression()?),
            false => Case::Equal(value),
        })
    }

    fn read_print(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let mut items = Vec::new();
        let mut open = false;
        loop {
            match self.peek() {
                None => break,
                Some(Token::Word(word, _)) if word == "ELSE" => break,
                Some(Token::Symbol(":")) => break,
                Some(Token::Symbol(";")) => {
                    self.position += 1;
                    open = true;
                }
                Some(Token::Symbol(",")) => {
                    self.position += 1;
                    items.push(PrintItem::Comma);
                    open = true;
                }
                _ if self.accept_word("TAB") => {
                    self.expect("(")?;
                    items.push(PrintItem::Tab(self.expression()?));
                    self.expect(")")?;
                    open = false;
                }
                _ => {
                    items.push(PrintItem::Value(self.expression()?));
                    open = false;
                }
            }
        }
        if items.len() > 255 {
            return Err("too many values".into());
        }
        Ok(StatementKind::Print(items, open))
    }

    /// The arguments of a call, up to `end` or to the end of the statement.
    fn arguments(&mut self, end: &str) -> Result<Vec<Expression>> {
        self.any_arguments(end, false)
    }

    /// Those of a method can be left out if they are optional.
    fn method_arguments(&mut self, end: &str) -> Result<Vec<Expression>> {
        self.any_arguments(end, true)
    }

    fn any_arguments(&mut self, end: &str, can_miss: bool) -> Result<Vec<Expression>> {
        let mut arguments = Vec::new();
        if !end.is_empty() && self.accept(end) {
            return Ok(arguments);
        }
        loop {
            arguments.push(match self.peek() {
                Some(Token::Symbol("," | ")")) if can_miss => Expression::Missing,
                _ => self.expression()?,
            });
            if !self.accept(",") {
                break;
            }
        }
        if !end.is_empty() {
            self.expect(end)?;
        }
        Ok(arguments)
    }

    /// Reads an expression with all operators.
    fn expression(&mut self) -> Result<Expression> {
        self.nest()?;
        let expression = self.binary(0)?;
        self.nesting -= 1;
        Ok(expression)
    }

    fn nest(&mut self) -> Result<()> {
        self.nesting += 1;
        match self.nesting <= MAX_NESTING {
            true => Ok(()),
            false => Err("this is nested too deeply".into()),
        }
    }

    /// Operators with a higher level are calculated first.
    fn binary(&mut self, level: usize) -> Result<Expression> {
        // These can stand before each operand, and take all that binds more.
        const NOT: usize = 5;
        const SIGN: usize = 12;
        if level > 13 {
            self.nest()?;
            let operand = if self.accept_word("NOT") {
                Ok(Expression::Not(Box::new(self.binary(NOT)?)))
            } else if self.accept("-") {
                Ok(Expression::Negate(Box::new(self.binary(SIGN)?)))
            } else if self.accept("+") {
                self.binary(SIGN)
            } else {
                self.operand()
            };
            self.nesting -= 1;
            return operand;
        }
        let mut count = 0;
        let mut left = self.binary(level + 1)?;
        if level == 6 && self.accept_word("IS") {
            let right = self.binary(level + 1)?;
            return Ok(Expression::Is(Box::new(left), Box::new(right)));
        }
        while let Some(operator) = self.operator(level) {
            self.position += 1;
            let right = self.binary(level + 1)?;
            count += 1;
            if count > MAX_OPERATORS {
                return Err("this expression is too long".into());
            }
            left = Expression::Binary(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn operator(&self, level: usize) -> Option<Operator> {
        Some(match (level, self.peek()?) {
            (0, Token::Word(word, None)) if word == "IMP" => Operator::Imp,
            (1, Token::Word(word, None)) if word == "EQV" => Operator::Eqv,
            (2, Token::Word(word, None)) if word == "XOR" => Operator::Xor,
            (3, Token::Word(word, None)) if word == "OR" => Operator::Or,
            (4, Token::Word(word, None)) if word == "AND" => Operator::And,
            (6, Token::Word(word, None)) if word == "LIKE" => Operator::Like,
            (6, Token::Symbol(symbol)) => return comparison(symbol),
            (7, Token::Symbol("&")) => Operator::Concatenate,
            (8, Token::Symbol("+")) => Operator::Add,
            (8, Token::Symbol("-")) => Operator::Subtract,
            (9, Token::Word(word, None)) if word == "MOD" => Operator::Modulo,
            (10, Token::Symbol("\\")) => Operator::DivideWhole,
            (11, Token::Symbol("*")) => Operator::Multiply,
            (11, Token::Symbol("/")) => Operator::Divide,
            (13, Token::Symbol("^")) => Operator::Power,
            _ => return None,
        })
    }

    fn operand(&mut self) -> Result<Expression> {
        let token = self.peek().cloned().ok_or("a value is missing")?;
        self.position += 1;
        let (word, suffix) = match token {
            Token::Number(value) => return Ok(Expression::Constant(value)),
            Token::Text(text) => {
                self.script.names.add(&text);
                return Ok(Expression::Constant(Value::String(text)));
            }
            Token::Symbol("(") => {
                let expression = self.expression()?;
                self.expect(")")?;
                return Ok(Expression::Group(Box::new(expression)));
            }
            Token::Symbol(symbol) => return Err(format!("'{symbol}' is not expected here")),
            Token::Word(word, suffix) => (word, suffix),
        };
        match word.as_str() {
            "TRUE" => return Ok(Expression::Constant(Value::Boolean(true))),
            "FALSE" => return Ok(Expression::Constant(Value::Boolean(false))),
            "NOTHING" => return Ok(Expression::Nothing),
            _ => {}
        }
        if let Some((_, type_)) = CONVERSIONS.iter().find(|(name, _)| *name == word) {
            self.expect("(")?;
            let value = self.expression()?;
            self.expect(")")?;
            return Ok(Expression::Convert(*type_, Box::new(value)));
        }
        if builtins::find(&word, 0).is_some() {
            return self.builtin(&word, suffix);
        }
        if RESERVED.contains(&word.as_str()) {
            return Err(format!("{word} cannot be compiled here yet"));
        }
        self.import(&word)?;
        let open = self.peek() == Some(&Token::Symbol("("));
        if let Some(&returned) = self.procedures.get(&word) {
            let own = self.current.as_ref().is_some_and(|c| c.name == word);
            if !own || open {
                if let Returned::Nothing = returned {
                    return Err(format!("{word} has no value"));
                }
                self.script.names.add(&word);
                let arguments = match self.accept("(") {
                    true => self.arguments(")")?,
                    false => Vec::new(),
                };
                let call = Expression::Call(word, arguments);
                if self.peek() != Some(&Token::Symbol(".")) {
                    return Ok(call);
                }
                return match returned {
                    Returned::Value(type_) => self.members(call, type_),
                    _ => Err("the type of this function is not known".into()),
                };
            }
        }
        if let Some(Known::Variable(variable)) = self.known(&word) {
            let variable = *variable;
            let member = self.peek() == Some(&Token::Symbol("."));
            if member || open && variable.type_ == Type::Variant {
                if suffix.is_some() {
                    return Err(format!("{word} cannot be compiled in this form yet"));
                }
                return self.members(Expression::Variable(variable), variable.type_);
            }
        }
        if open {
            return Err(format!("{word} cannot be called or indexed yet"));
        }
        if let Some(Known::Constant(value, position)) = self.known(&word) {
            return Ok(Expression::Named(value.clone(), *position));
        }
        Ok(Expression::Variable(self.variable(&word, suffix, false)?))
    }

    fn builtin(&mut self, name: &str, suffix: Option<Type>) -> Result<Expression> {
        let mut arguments = Vec::new();
        if self.accept("(") && !self.accept(")") {
            loop {
                arguments.push(match self.peek() {
                    Some(Token::Symbol("," | ")")) => None,
                    _ => Some(self.expression()?),
                });
                if !self.accept(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        // The position to start at comes first, but only if it is there.
        if name == "INSTR" && arguments.len() == 2 {
            arguments.insert(0, None);
        }
        let function = builtins::find(name, arguments.len()).ok_or("")?;
        let result = match (function.returns, suffix) {
            (Returns::Text | Returns::OnlyText, Some(Type::String)) => Some(Type::String),
            (Returns::Text, None) => Some(Type::Variant),
            (Returns::Is(type_), None) => Some(type_),
            (Returns::SameNumber, None) => None,
            _ => return Err(format!("{name} cannot be compiled in this form yet")),
        };
        if arguments.len() > function.arguments.len() {
            return Err(format!("{name} has too many arguments"));
        }
        if !function.runs {
            let mut constant = true;
            for argument in arguments.iter().flatten() {
                constant &= fold(argument)?.is_some();
            }
            if constant {
                return Err(format!("{name} cannot be compiled with constants yet"));
            }
        }
        Ok(Expression::Builtin(function, arguments, result))
    }

    fn known(&self, name: &str) -> Option<&Known> {
        self.current
            .as_ref()
            .and_then(|current| current.known.get(name))
            .or_else(|| self.module.get(name))
    }

    /// The variable with the name. Without `Option Declare`, it is created.
    fn variable(&mut self, name: &str, suffix: Option<Type>, target: bool) -> Result<Variable> {
        match self.known(name) {
            Some(Known::Variable(variable)) => match suffix {
                Some(type_) if type_ != variable.type_ => {
                    Err(format!("{name} is declared with another type"))
                }
                _ => Ok(*variable),
            },
            Some(Known::Constant(..)) => Err(format!("{name} is a constant")),
            None if builtins::is_function(name) || self.procedures.contains_key(name) => {
                Err(format!("{name} cannot be compiled here yet"))
            }
            None if self.must_declare => Err(format!("{name} is not declared")),
            // A misspelled or unsupported function would look the same.
            None if !target => Err(format!("{name} is not known")),
            None => {
                let flag = if suffix.is_some() { IMPLICIT } else { 0 };
                self.add_variable(name, suffix.unwrap_or(Type::Variant), false, Some(flag))
            }
        }
    }

    fn tokens(&self) -> &'a [Token] {
        self.lines
            .get(self.line)
            .map_or(&[], |line| &line.tokens[..])
    }

    fn peek(&self) -> Option<&'a Token> {
        self.tokens().get(self.position)
    }

    fn peek_word(&self) -> Option<&'a str> {
        match self.peek() {
            Some(Token::Word(word, _)) => Some(word),
            _ => None,
        }
    }

    fn word(&mut self) -> Result<String> {
        let word = self.peek_word().ok_or("a word is missing")?.to_string();
        self.position += 1;
        Ok(word)
    }

    /// The name of a variable or procedure.
    fn name(&mut self) -> Result<(String, Option<Type>)> {
        match self.peek() {
            Some(Token::Word(word, suffix)) if !RESERVED.contains(&word.as_str()) => {
                self.position += 1;
                Ok((word.clone(), *suffix))
            }
            Some(Token::Word(word, _)) => Err(format!("{word} is not a valid name")),
            _ => Err("a name is missing".into()),
        }
    }

    fn accept(&mut self, symbol: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Symbol(found)) if *found == symbol);
        self.position += usize::from(found);
        found
    }

    fn accept_word(&mut self, word: &str) -> bool {
        let found = self.peek_word() == Some(word);
        self.position += usize::from(found);
        found
    }

    fn expect(&mut self, symbol: &str) -> Result<()> {
        match self.accept(symbol) {
            true => Ok(()),
            false => Err(format!("'{symbol}' is missing")),
        }
    }

    fn expect_word(&mut self, word: &str) -> Result<()> {
        match self.accept_word(word) {
            true => Ok(()),
            false => Err(format!("{word} is missing")),
        }
    }

    /// Everything in the line must have been read.
    fn next_line(&mut self) -> Result<()> {
        match self.peek() {
            None => {}
            Some(Token::Symbol(":")) => {
                return Err("several statements in one line cannot be compiled yet".into())
            }
            Some(_) => return Err("the end of this line cannot be compiled".into()),
        }
        self.line += 1;
        self.position = 0;
        self.read_marks()
    }
}

fn small(value: u32) -> Option<u16> {
    u16::try_from(value).ok()
}

fn comparison(symbol: &str) -> Option<Operator> {
    Some(match symbol {
        "<" => Operator::Less,
        "<=" => Operator::LessOrEqual,
        "=" => Operator::Equal,
        ">=" => Operator::GreaterOrEqual,
        ">" => Operator::Greater,
        "<>" => Operator::Unequal,
        _ => return None,
    })
}

/// The value of an expression that only consists of constants.
pub fn fold(expression: &Expression) -> Result<Option<Value>> {
    Ok(match expression {
        Expression::Constant(value) | Expression::Named(value, _) => Some(value.clone()),
        Expression::Group(inner) => fold(inner)?,
        Expression::Binary(operator, left, right) => match (fold(left)?, fold(right)?) {
            (Some(left), Some(right)) => operator.fold(&left, &right)?,
            _ => None,
        },
        Expression::Negate(inner) => match fold(inner)? {
            Some(value) => Some(negate(&value)?),
            None => None,
        },
        Expression::Not(inner) => match fold(inner)? {
            Some(Value::Integer(value)) => Some(Value::Integer(!value)),
            Some(Value::Long(value)) => Some(Value::Long(!value)),
            Some(Value::Boolean(value)) => Some(Value::Boolean(!value)),
            Some(Value::Compared(value)) => Some(Value::Compared(!value)),
            Some(value @ Value::Double(_)) => match value.convert(Type::Long)? {
                Value::Long(value) => Some(Value::Long(!value)),
                _ => None,
            },
            Some(_) => return Err("this constant cannot be compiled yet".into()),
            None => None,
        },
        Expression::Variable(_)
        | Expression::Convert(..)
        | Expression::Builtin(..)
        | Expression::Missing
        | Expression::Nothing
        | Expression::Member(_)
        | Expression::Item(_)
        | Expression::Element(..)
        | Expression::Indexed(..)
        | Expression::Is(..)
        | Expression::Call(..) => None,
    })
}

fn negate(value: &Value) -> Result<Value> {
    let number = match value {
        Value::Integer(value) => {
            // `&H8000` cannot be negated, but `-32768` is a `Long` and can.
            let value = value.checked_neg();
            return Ok(Value::Integer(
                value.ok_or("the constant is too large for the type")?,
            ));
        }
        Value::Long(value) => f64::from(*value),
        Value::Double(value) => return Ok(Value::Double(0.0 - value)),
        Value::Boolean(value) => return Ok(Value::Integer(i16::from(*value))),
        Value::String(_) => match value.convert(Type::Double)? {
            Value::Double(value) => return Ok(Value::Double(0.0 - value)),
            _ => return Err("this text cannot be negated".into()),
        },
        _ => return Err("this constant cannot be negated yet".into()),
    };
    Ok(Value::Double(-number).convert(Type::Long)?)
}

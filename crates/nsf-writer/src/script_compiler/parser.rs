//! Reads the tokens and creates names and declarations, in the same order as
//! the compiler of Notes.

use std::collections::{HashMap, HashSet};

use super::builtins::{self, Returns};
use super::class_constants;
use super::classes::{self, Kind, OPTIONAL};
use super::constants::{call, stored, upper_text, Calculator};
use super::lexer::{Line, Mark, Position, Source, Token};
use super::libraries::{Export, Find, Libraries, Loaded, DEFINED, FIXED, LOAD, LOAD_EXTENSION};
use super::object::{Declarations, Names, Place, NO_NAME};
use super::syntax::*;
use super::types::{Operator, Type, Value};
use super::References;
use crate::script_check::words;

pub mod external;
mod files;
mod linked;
mod own;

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
    "CHARSET",
    "CLASS",
    "CLOSE",
    "CONST",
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
    "LSSERVER",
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

/// How texts are compared, and the parts of `Option Compare`.
const NO_CASE: u8 = 1;
const BINARY: u8 = 2;
const NO_PITCH: u8 = 4;
const CASES: u8 = 1;
const PITCHES: u8 = 2;
const STRCOMP: &[u8] = &[6, 0x34];

/// Number in the declarations, and flags.
const VARIABLE: u16 = 3;
const PROCEDURE: u16 = 7;
const PARAMETER: u16 = 1;
const LOCAL: u16 = 2;
/// The flag of a variable without a name.
const HIDDEN: u16 = 0x8000;
/// A variable that is used without `Dim`, but with a suffix.
const IMPLICIT: u16 = 4;
/// An array whose bounds are set later.
const DYNAMIC: u16 = 8;
const MAX_LENGTH: i16 = 0x3FFF;
/// The name of a `ForAll`.
const ELEMENT: u16 = 5;
const PUBLIC: u16 = 0x10;
/// A variable of a procedure that keeps its value.
const STATIC: u16 = 0x20;
/// A member of an own class.
const MEMBER: u16 = 3;
/// What is in a `Type`: texts, or the values of another one.
const HAS_TEXT: u16 = 4;
const HAS_RECORDS: u16 = 8;
/// The variables of a procedure cannot need more bytes.
const MAX_LOCALS: u16 = 0x7FFF;
const BY_VALUE: u16 = 0x0800;
const NO_CLASS: &str = "Me is only valid in a class";
const NO_PROCEDURE: &str = "this is only valid in a procedure";
/// Limits of this compiler, so that no script needs too much of the stack.
const MAX_NESTING: usize = 40;
const MAX_OPERATORS: usize = 200;
/// Operators and members in a whole expression, with all that is in its
/// parentheses. Each can make it deeper by one. With this many, a release build
/// needs about 200 KB of the stack, and the main thread has 1 MB.
const MAX_STEPS: usize = 400;
/// An array cannot have more.
const MAX_DIMENSIONS: usize = 8;
/// With more bytes of variables, Notes writes a later form.
const MAX_GLOBALS: u32 = 0xFF00;

#[derive(Clone)]
enum Known {
    Variable(Variable),
    /// The name of a `ForAll`, and whether it is one around the statement.
    Element(Variable, bool),
    Constant(Value, Symbol),
}

/// A declaration that comes behind those with `Dim`.
pub enum Late {
    /// The state of a loop, with its flags and its offset.
    Loop(u16, u16),
    /// The bounds of an array.
    Array(Array),
    /// The library of a function with `Declare`.
    Library,
    /// A variable without `Dim`, or the name of a `ForAll`.
    Variable {
        kind: u16,
        place: Place,
        flags: u16,
        id: u16,
        name: String,
        rest: [u16; 3],
    },
    /// A member of a class of Notes.
    Member(u8, usize),
    /// The class of an object, and the member of one that it extends.
    Inherited(u8, u8, usize),
    /// An event of a class of Notes.
    Event(u8, usize),
    /// The name of an item.
    Item(u16, String, Option<Type>),
    /// A function of the script language, with its name.
    Runtime(u16, &'static external::Runtime),
    /// The name of a declaration in a library.
    Import(String, usize),
    /// A constant of the classes of Notes.
    Constant(u16, String, Value),
    /// A member of a class of a library, with the dimensions of an array.
    Linked(u16, usize, usize),
    /// One of a library that is there already.
    Imported(u16),
}

pub struct Array {
    /// The declaration of the variable.
    pub variable: Symbol,
    /// The bytes of an element.
    pub size: u16,
    /// The first index of each dimension, and the number of them. There is
    /// nothing if it is not known how many dimensions there are.
    pub bounds: Vec<(i16, u16)>,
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
    /// The name of the globals of the design element, if it has them.
    pub globals: Option<u16>,
    pub libraries: Libraries,
    /// The line and name of each `Use`.
    pub uses: Vec<(u16, u8, u16)>,
    /// The procedures of libraries that are used.
    pub imported: Vec<Imported>,
    /// The types of the parameters of functions of other libraries.
    pub externals: HashMap<String, Vec<u16>>,
    /// The late declarations of objects in a `ForAll`, whose classes can follow
    /// them.
    pub elements: Vec<(usize, Type)>,
    pub classes: Vec<Class>,
}

/// Name, number of the declaration, type of the result, and types of the
/// parameters, with `true` for `ByVal`.
pub type Imported = (String, Symbol, Option<Type>, Vec<Parameter>);

/// The procedure that is being read.
struct Current {
    number: usize,
    name: String,
    kind: Procedural,
    /// The class that it is a method of.
    class: Option<u16>,
    /// Whether variables keep their values: always, or in this statement.
    is_static: bool,
    /// The places of its parameters.
    parameters: Vec<u16>,
    known: HashMap<String, Known>,
    /// The names of the script that it has used. It cannot declare them itself
    /// any more.
    used: HashSet<String>,
    size: u32,
    labels: Vec<Label>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Procedural {
    Sub,
    Function,
    Get,
    Set,
}

impl Procedural {
    /// The word behind `End`.
    fn word(self) -> &'static str {
        match self {
            Self::Sub => "SUB",
            Self::Function => "FUNCTION",
            Self::Get | Self::Set => "PROPERTY",
        }
    }
}

struct Label {
    name: String,
    /// Its place in the declarations, if it was there already.
    symbol: Option<u16>,
}

pub struct Parser<'a> {
    find: &'a Find<'a>,
    java: &'a dyn Fn(&str) -> bool,
    formula: &'a dyn Fn(&str) -> std::result::Result<Vec<u8>, String>,
    lines: &'a [Line],
    spelled: &'a HashMap<String, String>,
    /// The marks that are not read yet, and the number of lines in front.
    marks: &'a [(usize, Mark)],
    line: usize,
    position: usize,
    script: Script,
    /// All procedures of the script, also those that are still to come, and
    /// what each returns.
    procedures: HashMap<String, Returned>,
    /// Those of them that are properties.
    properties: HashMap<String, ScriptProperty>,
    module: HashMap<String, Known>,
    /// The own classes, and their variables that are declared already.
    classes: HashMap<String, u16>,
    fields: HashMap<(u16, String), Known>,
    record_flags: HashMap<u16, u16>,
    /// Where the bounds of a `ReDim` begin, which are no indexes.
    bounds_at: Option<usize>,
    /// Where nothing more is read for now.
    end_at: Option<usize>,
    /// Whether the value that is read begins with `Me`.
    is_from_me: bool,
    /// The types that `DefInt` and similar give to names with these letters.
    defaults: [Option<Type>; 26],
    /// The line of the statement, if that is not the last one.
    mark: Option<Position>,
    /// Whether an `If` with one line is read. There, `:` ends all statements.
    is_short: bool,
    /// Whether the last `Next` also ends the loop around it.
    in_next: bool,
    /// Variables without a declaration.
    implied: Vec<Symbol>,
    /// Those that always need the sign behind their name.
    signed: Vec<Symbol>,
    /// Whether a statement with `Call` was read, in any procedure.
    has_call: bool,
    current: Option<Current>,
    /// The variables of the loops around the statement.
    counting: Vec<Variable>,
    /// The objects of `With` around the statement.
    withs: Vec<Variable>,
    /// The first index of arrays, and whether it can still change.
    base: i16,
    has_base: bool,
    /// Whether the bounds of a `ReDim`, or the argument of `IsElement`, are
    /// read.
    in_bounds: bool,
    in_is_element: bool,
    has_arrays: bool,
    arrays: Vec<KnownArray>,
    public: bool,
    public_names: Vec<String>,
    public_classes: Vec<String>,
    must_declare: bool,
    /// The names of variables that procedures have used without a declaration.
    undeclared: HashSet<String>,
    /// The length of the string whose declaration is being read.
    length: u16,
    /// The lengths of the strings in variables that have one.
    lengths: HashMap<Symbol, u16>,
    /// What `Option Compare` has said.
    compared: u8,
    /// How many blocks and expressions are around the current one.
    nesting: usize,
    /// Whether an expression is being read, and how many operators and members
    /// it has so far.
    in_expression: bool,
    steps: usize,
    /// The members and items that were used already.
    used: HashMap<(Option<u8>, String), usize>,
    /// Where the arguments of the last member began, and where they ended.
    last_arguments: Option<(usize, usize)>,
}

/// A property that is in no class.
struct ScriptProperty {
    has_parameters: bool,
    /// The script has only `Property Get`.
    is_read_only: bool,
    /// What is known as soon as one part was read, and its flags.
    parts: Option<(Property, u16)>,
}

struct KnownArray {
    /// Its number among the late declarations.
    late: usize,
    dimensions: usize,
    is_dynamic: bool,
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
    /// `End Sub`, `End Function` and `End Property`
    Procedure,
    If,
    Next,
    ForAll,
    With,
    Wend,
    Loop,
    Select,
}

/// The name of `Property Set` of a script among its procedures.
pub fn property_set(name: &str) -> String {
    format!("{name}=")
}

fn public_twice(name: &str) -> String {
    format!("{name} is public in a library, too")
}

impl<'a> Parser<'a> {
    pub fn read(
        source: &'a Source,
        module: &str,
        References {
            library,
            java,
            formula,
            ..
        }: References<'a>,
        globals: Option<&str>,
        loaded: &Loaded,
    ) -> std::result::Result<Script, (Position, String)> {
        let mut parser = Self {
            find: library,
            java,
            formula,
            lines: &source.lines,
            spelled: &source.spelled,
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
                libraries: Libraries::new(loaded),
                globals: None,
                uses: Vec::new(),
                imported: Vec::new(),
                externals: HashMap::new(),
                elements: Vec::new(),
                classes: Vec::new(),
            },
            procedures: HashMap::new(),
            properties: HashMap::new(),
            module: HashMap::new(),
            classes: HashMap::new(),
            fields: HashMap::new(),
            record_flags: HashMap::new(),
            bounds_at: None,
            end_at: None,
            is_from_me: false,
            defaults: [None; 26],
            mark: None,
            is_short: false,
            in_next: false,
            implied: Vec::new(),
            signed: Vec::new(),
            has_call: false,
            current: None,
            counting: Vec::new(),
            withs: Vec::new(),
            base: 0,
            has_base: false,
            in_bounds: false,
            in_is_element: false,
            has_arrays: false,
            arrays: Vec::new(),
            public: false,
            public_names: Vec::new(),
            public_classes: Vec::new(),
            must_declare: false,
            undeclared: HashSet::new(),
            length: 0,
            lengths: HashMap::new(),
            compared: 0,
            nesting: 0,
            in_expression: false,
            steps: 0,
            used: HashMap::new(),
            last_arguments: None,
        };
        let used = globals.map_or(Ok(()), |name| parser.use_globals(name));
        match used.and_then(|()| parser.read_module()) {
            Ok(()) => Ok(parser.script),
            Err(message) => {
                let line = parser.lines.get(parser.line).or(parser.lines.last());
                Err((line.map_or(Position::START, |line| line.place), message))
            }
        }
    }

    fn read_module(&mut self) -> Result<()> {
        self.prepare_libraries();
        self.find_classes();
        self.find_defaults()?;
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
            let is_static = public.is_none() && self.accept_word("STATIC");
            let public = match is_static && self.accept_word("PUBLIC") {
                true => Some(true),
                false if is_static && self.accept_word("PRIVATE") => Some(false),
                false => public,
            };
            // `Option Public` is only valid for what follows it.
            let public = public.unwrap_or(self.public);
            match self.peek_word() {
                Some("SUB" | "FUNCTION" | "PROPERTY") => {
                    self.read_procedure(public, is_static, None)?;
                }
                _ if is_static => return Err("Static needs a Sub or Function here".into()),
                Some("OPTION") if self.position == 0 => self.read_option()?,
                Some("DECLARE") => self.skip_forward()?,
                Some("USE") => self.read_use()?,
                Some("USELSX") => self.read_extension()?,
                Some("DIM") => {
                    self.position += 1;
                    self.read_variables(public)?;
                }
                Some("CONST") => self.read_constants(public)?,
                Some("CLASS") => self.read_class(public)?,
                Some("TYPE") => self.read_record(public)?,
                // It was read already.
                Some(word) if self.position == 0 && default_statement(word).is_some() => {
                    self.position = self.tokens().len();
                }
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
                name => self.script.names.add(&upper_text(name)),
            };
            self.script.sections.push((name, line));
        }
        Ok(())
    }

    /// Reads `DefInt` and similar, as they change what procedures return.
    fn find_defaults(&mut self) -> Result<()> {
        let mut is_late = false;
        for line in 0..self.lines.len() {
            let tokens = &self.lines[line].tokens;
            let word = match &tokens[..] {
                [Token::Word(front, None), Token::Word(class, None), ..]
                    if matches!(front.as_str(), "PUBLIC" | "PRIVATE") && class == "CLASS" =>
                {
                    class
                }
                [Token::Word(word, None), ..] => word,
                _ => "",
            };
            if let Some(type_) = default_statement(word) {
                if is_late {
                    return Err(format!("{word} must stand in front of all declarations"));
                }
                self.line = line;
                self.read_defaults(type_)?;
                self.next_line()?;
            }
            // Notes refuses it behind all other lines.
            let is_external =
                |token: &Token| matches!(token, Token::Word(lib, None) if lib == "LIB");
            is_late |= match word {
                "OPTION" | "USE" | "USELSX" | "CLASS" | "END" => false,
                "DECLARE" => tokens.iter().any(is_external),
                _ => default_statement(word).is_none(),
            };
        }
        self.line = 0;
        self.position = 0;
        Ok(())
    }

    /// Notes knows the procedures that follow, too.
    fn find_procedures(&mut self) {
        let mut in_class = false;
        for line in self.lines {
            if class_line(&line.tokens).is_some() {
                in_class = true;
            } else if in_class {
                in_class = !ends_class(&line.tokens);
                continue;
            }
            let mut words = line.tokens.iter().map(|token| match token {
                Token::Word(word, _) => word.as_str(),
                _ => "",
            });
            let mut word = words.next();
            while let Some("PUBLIC" | "PRIVATE" | "STATIC") = word {
                word = words.next();
            }
            let part = match word {
                Some("PROPERTY") => words.next(),
                _ => None,
            };
            let kind = match (word, part) {
                (Some("PROPERTY"), Some("GET" | "SET")) => "PROPERTY",
                (Some(kind @ ("SUB" | "FUNCTION")), _) => kind,
                _ => continue,
            };
            let Some(name) = words.next().map(str::to_string) else {
                continue;
            };
            let returned = match kind {
                "SUB" => Returned::Nothing,
                _ => self.returned(&line.tokens),
            };
            if kind == "PROPERTY" {
                let has_parameters = line.tokens.windows(2).any(|tokens| {
                    tokens[0] == Token::Symbol("(") && tokens[1] != Token::Symbol(")")
                });
                let other = self.properties.get(&name);
                let property = ScriptProperty {
                    has_parameters,
                    is_read_only: part == Some("GET") && other.map_or(true, |p| p.is_read_only),
                    parts: None,
                };
                self.properties.insert(name.clone(), property);
            }
            self.procedures.insert(name, returned);
        }
    }

    fn read_option(&mut self) -> Result<()> {
        self.position += 1;
        match self.word()?.as_str() {
            "PUBLIC" => self.public = true,
            "DECLARE" | "EXPLICIT" => self.must_declare = true,
            "BASE" => {
                self.base = match self.peek() {
                    Some(Token::Number(Value::Integer(base @ (0 | 1)))) => *base,
                    _ => return Err("the base must be 0 or 1".into()),
                };
                if self.has_arrays || std::mem::replace(&mut self.has_base, true) {
                    return Err("Option Base must stand once, in front of all arrays".into());
                }
                self.position += 1;
            }
            "COMPARE" => self.read_comparison()?,
            option => return Err(format!("Option {option} cannot be compiled yet")),
        }
        Ok(())
    }

    fn read_comparison(&mut self) -> Result<()> {
        // Notes calculates constants of procedures in front of it later.
        if !self.script.procedures.is_empty() {
            return Err("Option Compare must stand in front of all procedures".into());
        }
        loop {
            let word = self.word()?;
            let (value, part) = match word.as_str() {
                "CASE" => (0, CASES),
                "NOCASE" | "TEXT" => (NO_CASE, CASES),
                "PITCH" => (0, PITCHES),
                "NOPITCH" => (NO_PITCH, PITCHES),
                "BINARY" => (BINARY, CASES | PITCHES),
                _ => return Err(format!("Option Compare {word} is not known")),
            };
            if self.compared & part != 0 {
                return Err("Option Compare says this twice".into());
            }
            self.compared |= part;
            self.script.declarations.comparison |= value;
            if !self.accept(",") {
                return Ok(());
            }
        }
    }

    /// The globals are used in front of everything else.
    fn use_globals(&mut self, name: &str) -> Result<()> {
        let libraries = &mut self.script.libraries;
        let index = libraries.add(self.find, name)?;
        let names = &mut self.script.names;
        libraries.declare(names, &mut self.script.declarations, index);
        self.script.globals = Some(names.add(name));
        self.use_java();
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
        self.script.uses.push((line, LOAD, names.add(name)));
        // Nothing else stands for a library with Java code.
        if (self.java)(name) {
            self.script.libraries.load_java();
            self.use_java();
            return Ok(());
        }
        let libraries = &mut self.script.libraries;
        let index = libraries.add(self.find, name)?;
        libraries.declare(names, &mut self.script.declarations, index);
        self.use_java();
        let libraries = &self.script.libraries;
        let mut names = self.public_names.iter();
        let mut classes = self.public_classes.iter();
        let name = names.find(|name| libraries.export(name).is_some());
        let is_class = |name: &&String| {
            let class = libraries.find_class(name);
            class.is_some_and(|(.., is_used)| is_used)
        };
        match name.or_else(|| classes.find(is_class)) {
            Some(name) => Err(public_twice(name)),
            None => Ok(()),
        }
    }

    fn read_extension(&mut self) -> Result<()> {
        self.position += 1;
        let Some(Token::Text(name)) = self.peek() else {
            return Err("the name of the extension is missing".into());
        };
        self.position += 1;
        let script = &mut self.script;
        let line = self.lines[self.line].place.number;
        let id = script.names.add(name);
        script.uses.push((line, LOAD_EXTENSION, id));
        let index = script.libraries.add_extension(name)?;
        let (names, declarations) = (&mut script.names, &mut script.declarations);
        script.libraries.declare(names, declarations, index);
        self.use_java();
        Ok(())
    }

    /// The declarations of the classes for Java name the extension.
    fn use_java(&mut self) {
        let name = self.script.libraries.java_name();
        self.script.declarations.java = name.map(str::to_string);
    }

    /// The class of Notes with a name. Those for Java need `UseLSX` or a library
    /// with Java code, which can come later.
    fn class_of_notes(&self, name: &str) -> Option<u8> {
        let class = classes::find(name)?;
        let is_java = classes::class(class).library == classes::Library::Java;
        (!is_java || self.script.libraries.has_java).then_some(class)
    }

    /// The same for a class that is used here.
    fn used_class(&self, name: &str) -> Result<Option<u8>> {
        let class = self.class_of_notes(name);
        let is_java = |class| classes::class(class).library == classes::Library::Java;
        // Notes declares it in another place then.
        if class.is_some_and(is_java) && !self.script.libraries.uses_java() {
            return Err(format!(
                "{name} in front of the Use or UseLSX for it cannot be compiled yet"
            ));
        }
        Ok(class)
    }

    /// Notes refuses a public name that a library has, too.
    fn check_public(&mut self, name: &str) -> Result<()> {
        if self.script.libraries.export(name).is_some() {
            return Err(public_twice(name));
        }
        if class_constants::find(name).is_some() {
            return Err(format!("{name} is a constant of the classes of Notes"));
        }
        self.public_names.push(name.to_string());
        Ok(())
    }

    /// Declares a name of a library, if it is one and nothing else is meant.
    fn import(&mut self, name: &str) -> Result<()> {
        self.import_name(name)?;
        if let Some(current) = &mut self.current {
            let is_known = self.module.contains_key(name) || self.procedures.contains_key(name);
            if !current.known.contains_key(name) && is_known {
                current.used.insert(name.to_string());
            }
        }
        Ok(())
    }

    /// Whether the next name is this one, and arguments follow.
    fn is_called(&self, name: &str) -> bool {
        let rest = self.tokens().get(self.position.saturating_sub(1)..);
        let is_call = |tokens: &[Token]| matches!(tokens, [Token::Word(word, None), Token::Symbol("("), ..] if word == name);
        rest.is_some_and(|rest| rest.windows(2).take(2).any(is_call))
    }

    /// Whether a library or the classes of Notes have the name.
    fn is_elsewhere(&self, name: &str) -> bool {
        self.script.libraries.export(name).is_some() || class_constants::find(name).is_some()
    }

    fn import_name(&mut self, name: &str) -> Result<()> {
        if let Some(Known::Variable(variable)) = self.known(name) {
            // It can be a variable of a base class.
            if let Symbol::Member(class, member) = variable.symbol {
                self.script.names.add(name);
                self.use_linked(class, member);
            }
        }
        if self.known(name).is_some() || self.procedures.contains_key(name) {
            return Ok(());
        }
        // A member of the class hides it.
        if self.has_member(name) {
            return Ok(());
        }
        let Some(export) = self.script.libraries.export(name) else {
            // The classes of Notes have constants as well.
            if let Some(value) = class_constants::find(name) {
                let id = self.script.names.add(name);
                let symbol = Symbol::Late(self.script.late.len());
                let constant = Late::Constant(id, name.to_string(), value.clone());
                self.script.late.push(constant);
                self.module
                    .insert(name.to_string(), Known::Constant(value, symbol));
            } else if self.is_called(name) {
                self.import_runtime(name);
            }
            return Ok(());
        };
        let export = export.clone();
        let library = self.script.libraries.origin(name);
        let library = library.ok_or_else(|| format!("{name} cannot be compiled yet"))?;
        let export = self.linked_export(library, &export)?;
        self.script.names.add(name);
        let number = self.script.late.len();
        let symbol = Symbol::Late(number);
        let mut dimensions = 0;
        match export {
            Export::Variable {
                type_,
                mut shape,
                dimensions: count,
                is_dynamic,
                length,
            } => {
                if length > 0 {
                    self.lengths.insert(symbol, length);
                }
                if let Shape::Array(index) = &mut shape {
                    *index = self.arrays.len();
                    self.has_arrays = true;
                    dimensions = count;
                    self.arrays.push(KnownArray {
                        late: number,
                        dimensions,
                        is_dynamic,
                    });
                }
                let storage = Storage::Library;
                let variable = Variable {
                    type_,
                    shape,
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
                let imported = (name.to_string(), symbol, result, parameters);
                self.script.imported.push(imported);
            }
            Export::External {
                result,
                parameters,
                types,
                ..
            } => {
                let returned = result.map_or(Returned::Nothing, Returned::Value);
                self.procedures.insert(name.to_string(), returned);
                let numbers = types[1..].iter().map(|(number, _)| *number).collect();
                self.script.externals.insert(name.to_string(), numbers);
                let imported = (name.to_string(), symbol, result, parameters);
                self.script.imported.push(imported);
            }
            Export::Property {
                type_,
                parameters,
                flags,
                ..
            } => {
                let has_parameters = !parameters.is_empty();
                let property = ScriptProperty {
                    has_parameters,
                    is_read_only: false,
                    parts: None,
                };
                self.properties.insert(name.to_string(), property);
                let returned = Returned::Value(type_);
                self.procedures.insert(name.to_string(), returned);
                for (flags, name) in flags.iter().zip([name.to_string(), property_set(name)]) {
                    if flags & DEFINED != 0 {
                        let part = (name, symbol, Some(type_), parameters.clone());
                        self.script.imported.push(part);
                    }
                }
            }
            Export::Other => {
                return Err(format!(
                    "{name} of a library has a type that cannot be compiled yet"
                ))
            }
        }
        self.script
            .late
            .push(Late::Import(name.to_string(), dimensions));
        Ok(())
    }

    /// `Declare Sub Name(...)` for a procedure of the script, which Designer
    /// writes itself.
    fn skip_forward(&mut self) -> Result<()> {
        let has_prefix = self.position > 0;
        self.position += 1;
        // Only the procedure itself decides whether it is static.
        let is_static = self.accept_word("STATIC");
        let mut word = self.word()?;
        let public = match word.as_str() {
            "PUBLIC" => true,
            "PRIVATE" => false,
            _ => self.public,
        };
        if matches!(word.as_str(), "PUBLIC" | "PRIVATE") {
            word = self.word()?;
        }
        if matches!(word.as_str(), "CLASS" | "TYPE") && !is_static {
            if has_prefix {
                return Err("Declare must stand in front of Public and Private".into());
            }
            // Notes finds these without it.
            self.member_name()?;
            if word == "CLASS" && self.accept_word("AS") {
                self.word()?;
            }
            return Ok(());
        }
        if word == "PROPERTY" {
            word = self.word()?;
            if !matches!(word.as_str(), "GET" | "SET") || self.rest_has("LIB") {
                return Err(format!("{word} is not expected here"));
            }
        } else if !matches!(word.as_str(), "SUB" | "FUNCTION") {
            return Err("this declaration cannot be compiled yet".into());
        }
        if self.rest_has("LIB") {
            if is_static {
                return Err("a function of another library cannot be static".into());
            }
            if has_prefix {
                return Err("Declare must stand in front of Public and Private".into());
            }
            let (name, suffix) = self.name()?;
            return self.read_external(public, word == "FUNCTION", &name, suffix);
        }
        let name = self.word()?;
        if !self.procedures.contains_key(&name) {
            return Err(format!("{name} is not in the script"));
        }
        self.skip_parameters()
    }

    /// Reads what follows the name in a declaration without a body.
    fn skip_parameters(&mut self) -> Result<()> {
        if !self.accept("(") || self.accept(")") {
            // Only here Notes also takes the class of the result from it.
            let result = self.type_of("", None)?;
            self.class_of(result);
        } else {
            // It takes the names of the parameters from it, but not their types.
            loop {
                self.accept_word("BYVAL");
                let (name, _) = self.name()?;
                self.script.names.add(&name);
                if self.accept("(") {
                    self.expect(")")?;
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
        self.script.names.add(&name);
        if self.accept("(") {
            let bounds = self.bounds()?;
            let type_ = self.type_and_length(&name, suffix)?;
            self.add_array(&name, type_, bounds, public, None)?;
            return Ok(());
        }
        let shape = match self.accept_word("LIST") {
            true => Shape::List,
            false => Shape::Single,
        };
        let type_ = self.type_and_length(&name, suffix)?;
        self.add_variable(&name, type_, shape, public, None)?;
        Ok(())
    }

    /// Reads the bounds in a `Dim`, which are constants. There are none for a
    /// dynamic array.
    fn bounds(&mut self) -> Result<Vec<(i16, u16)>> {
        let mut bounds = Vec::new();
        self.has_arrays = true;
        if self.accept(")") {
            return Ok(bounds);
        }
        loop {
            let last = self.bound()?;
            let (first, last) = match self.accept_word("TO") {
                true => (last, self.bound()?),
                false => (self.base, last),
            };
            let count = i32::from(last) - i32::from(first) + 1;
            let count = u16::try_from(count).ok().filter(|&count| count > 0);
            bounds.push((first, count.ok_or("the bounds of the array are not valid")?));
            if !self.accept(",") {
                break;
            }
        }
        self.expect(")")?;
        match bounds.len() <= MAX_DIMENSIONS {
            true => Ok(bounds),
            false => Err("an array can only have 8 dimensions".into()),
        }
    }

    fn bound(&mut self) -> Result<i16> {
        let expression = self.expression()?;
        fold(&expression)?.ok_or("the bounds of the array are not constant")?;
        let mut calculator = Calculator {
            names: &mut self.script.names,
            declarations: &mut self.script.declarations,
        };
        let (value, new) = calculator.calculate(&expression)?;
        match calculator.settle(value, new, Type::Integer)? {
            Value::Integer(bound) => Ok(bound),
            _ => Err("the bounds of the array are not valid".into()),
        }
    }

    /// Adds an array. It is dynamic if there are no bounds, or if a `ReDim`
    /// declares it, whose number of dimensions is then known.
    fn add_array(
        &mut self,
        name: &str,
        type_: Type,
        bounds: Vec<(i16, u16)>,
        public: bool,
        dimensions: Option<(usize, u16)>,
    ) -> Result<Variable> {
        self.has_arrays = true;
        let index = self.arrays.len();
        let is_dynamic = bounds.is_empty();
        let bounds = match dimensions {
            Some((dimensions, _)) => vec![(0, 0); dimensions],
            None => bounds,
        };
        let (size, layout) = self.array_layout(type_, &bounds, is_dynamic)?;
        self.arrays.push(KnownArray {
            late: usize::MAX,
            dimensions: bounds.len(),
            is_dynamic,
        });
        let shape = Shape::Array(index);
        let flags = if is_dynamic { DYNAMIC } else { 0 } | dimensions.map_or(0, |(_, flag)| flag);
        let variable = self.add_symbol(name, type_, shape, layout, (public, flags), false)?;
        self.arrays[index].late = self.script.late.len();
        self.script.late.push(Late::Array(Array {
            variable: variable.symbol,
            size,
            bounds,
        }));
        Ok(variable)
    }

    /// The bytes and the alignment of a value.
    fn layout(&self, type_: Type) -> (u32, u16) {
        match type_ {
            Type::Record(class) => {
                let class = &self.script.classes[usize::from(class)];
                (class.size, class.alignment)
            }
            // Notes counts no alignment for these.
            Type::String if self.length > 0 => (2 * u32::from(self.length), 0),
            _ => (type_.size().into(), type_.alignment()),
        }
    }

    /// The size of an element, and the size and the alignment of the array.
    fn array_layout(
        &self,
        type_: Type,
        bounds: &[(i16, u16)],
        is_dynamic: bool,
    ) -> Result<(u16, (u32, u16))> {
        let (element, alignment) = self.layout(type_);
        let size = bounds.iter().try_fold(element, |size, (_, count)| {
            size.checked_mul((*count).into())
        });
        let layout = match is_dynamic {
            true => (4, 4),
            false => (size.ok_or("the array is too large")?, alignment),
        };
        Ok((small(element).ok_or("the array is too large")?, layout))
    }

    /// Checks the number of indexes. The first statement with a dynamic array
    /// decides how many there are.
    fn check_dimensions(&mut self, index: usize, count: usize) -> Result<()> {
        let array = &mut self.arrays[index];
        if array.dimensions != count && array.late == usize::MAX {
            return Err("this array cannot be used before its declaration yet".into());
        }
        if array.dimensions == count {
            return Ok(());
        }
        if array.dimensions > 0 || count == 0 || count > MAX_DIMENSIONS {
            return Err("the array has another number of dimensions".into());
        }
        array.dimensions = count;
        let bounds = vec![(0, 0); count];
        // There is room for one dimension.
        let again = match &mut self.script.late[array.late] {
            Late::Array(known) if count == 1 => {
                known.bounds = bounds;
                return Ok(());
            }
            Late::Import(_, dimensions) | Late::Linked(_, _, dimensions) if count == 1 => {
                *dimensions = 1;
                return Ok(());
            }
            Late::Array(known) => Array {
                variable: known.variable,
                size: known.size,
                bounds,
            },
            _ => Array {
                variable: Symbol::Late(array.late),
                size: 0,
                bounds,
            },
        };
        self.script.late.push(Late::Array(again));
        Ok(())
    }

    /// Reads `As ...` in a declaration, where a string can have a length.
    fn type_and_length(&mut self, name: &str, suffix: Option<Type>) -> Result<Type> {
        let tokens = self.tokens().get(self.position..).unwrap_or_default();
        let has_length = matches!(tokens, [Token::Word(as_, None), Token::Word(string, None), Token::Symbol("*"), ..]
            if as_ == "AS" && string == "STRING");
        if !has_length || suffix.is_some() {
            return self.type_of(name, suffix);
        }
        self.position += 3;
        let length = match self.peek() {
            Some(Token::Number(value)) => value.clone(),
            Some(Token::Word(name, None)) => {
                let late = self.script.late.len();
                self.import(name)?;
                for late in late..self.script.late.len() {
                    self.declare_now(late);
                }
                match self.known(name) {
                    Some(Known::Constant(value, _)) => value.clone(),
                    _ => return Err(format!("{name} is not a constant")),
                }
            }
            _ => return Err("the length of the string is missing".into()),
        };
        self.position += 1;
        self.length = match length {
            Value::Integer(length @ 1..=MAX_LENGTH) => length as u16,
            _ => return Err("the length of the string is not valid".into()),
        };
        Ok(Type::String)
    }

    /// The type of a name without `As` and without a sign, which `DefInt` and
    /// similar statements change.
    fn default_type(&self, name: &str) -> Type {
        let first = name.bytes().next().unwrap_or_default();
        let index = first.wrapping_sub(b'A');
        let type_ = self.defaults.get(usize::from(index)).copied().flatten();
        type_.unwrap_or(Type::Variant)
    }

    /// Reads the letters behind `DefInt` and similar.
    fn read_defaults(&mut self, type_: Type) -> Result<()> {
        self.position += 1;
        loop {
            let first = self.letter()?;
            let last = match self.accept("-") {
                true => self.letter()?,
                false => first,
            };
            for default in &mut self.defaults[first.min(last)..=first.max(last)] {
                if default.replace(type_).is_some() {
                    return Err("a letter can only have one type".into());
                }
            }
            if !self.accept(",") {
                return Ok(());
            }
        }
    }

    /// The number of a letter in the alphabet.
    fn letter(&mut self) -> Result<usize> {
        match self.word()?.as_bytes() {
            [letter @ b'A'..=b'Z'] => Ok(usize::from(letter - b'A')),
            _ => Err("a letter is missing".into()),
        }
    }

    /// Reads `As ...` behind a name.
    fn type_of(&mut self, name: &str, suffix: Option<Type>) -> Result<Type> {
        if !self.accept_word("AS") {
            return Ok(suffix.unwrap_or_else(|| self.default_type(name)));
        }
        if suffix.is_some() {
            return Err("the name already has a type".into());
        }
        let word = self.word()?;
        if word == "STRING" && self.peek() == Some(&Token::Symbol("*")) {
            return Err("a length is not possible here".into());
        }
        if let Some(type_) = self.own_type(&word)? {
            return Ok(type_);
        }
        if let Some(class) = self.used_class(&word)? {
            return Ok(Type::Object(class));
        }
        Type::from_name(&word).ok_or_else(|| format!("the type {word} cannot be compiled yet"))
    }

    /// Adds a variable. Its `implicit` flags are there if it has no `Dim`.
    fn add_variable(
        &mut self,
        name: &str,
        type_: Type,
        shape: Shape,
        public: bool,
        implicit: Option<u16>,
    ) -> Result<Variable> {
        let layout = match shape {
            Shape::Single => self.layout(type_),
            _ => (4, 4),
        };
        let flags = (public, implicit.unwrap_or(0));
        self.add_symbol(name, type_, shape, layout, flags, implicit.is_some())
    }

    /// Adds a variable with its size and alignment. The flags are whether it is
    /// public, and others.
    fn add_symbol(
        &mut self,
        name: &str,
        type_: Type,
        shape: Shape,
        (size, alignment): (u32, u16),
        (public, flags): (bool, u16),
        is_late: bool,
    ) -> Result<Variable> {
        if public {
            self.check_public_type(type_)?;
        }
        let more_flags = flags;
        // Notes gives the values of a `Type` twice the space.
        let is_record = matches!(type_, Type::Record(_)) && shape != Shape::List;
        let size = if is_record {
            size.saturating_mul(2)
        } else {
            size
        };
        self.check_new(name)?;
        if public && self.current.is_none() {
            self.check_public(name)?;
        }
        let id = self.script.names.add(name);
        let length = std::mem::take(&mut self.length);
        let class = self.class_of(type_).max(length);
        let align = |size: u32| size.next_multiple_of(u32::from(alignment.max(1)));
        let is_static = self
            .current
            .as_ref()
            .is_some_and(|current| current.is_static);
        let (place, flags, offset, storage): (_, _, _, fn(u16) -> Storage) = match &mut self.current
        {
            Some(current) if !is_static => {
                let offset = align(current.size);
                current.size = offset.checked_add(size).ok_or("too many variables")?;
                (
                    Place::Locals(current.number),
                    LOCAL | more_flags,
                    offset,
                    Storage::Local,
                )
            }
            current => {
                let offset = align(u32::from(self.script.globals_size));
                let size = offset.checked_add(size);
                let size = size.filter(|&size| size <= MAX_GLOBALS).and_then(small);
                self.script.globals_size = size.ok_or("too many variables")?;
                let (place, flags) = match current {
                    Some(current) => (Place::Locals(current.number), STATIC),
                    None if public => (Place::Module, PUBLIC),
                    None => (Place::Module, 0),
                };
                (place, flags | more_flags, offset, Storage::Module)
            }
        };
        let offset = small(offset).ok_or("too many variables")?;
        let fixed = if length > 0 { FIXED } else { 0 };
        let rest = [shape.number(type_) | fixed, offset, class];
        let symbol = if is_late {
            self.script.late.push(Late::Variable {
                kind: VARIABLE,
                place,
                flags,
                id,
                name: name.to_string(),
                rest,
            });
            Symbol::Late(self.script.late.len() - 1)
        } else {
            let declarations = &mut self.script.declarations;
            let symbol = declarations.add(place, VARIABLE, flags, (id, name), rest);
            if let Shape::Array(_) = shape {
                declarations.add_array_place();
            }
            if let Type::Own(class) | Type::Record(class) = type_ {
                declarations.use_class(symbol, class);
            }
            Symbol::At(symbol)
        };
        let variable = Variable {
            type_,
            shape,
            storage: storage(offset),
            symbol,
        };
        if length > 0 {
            self.lengths.insert(symbol, length);
        }
        self.remember(name, Known::Variable(variable));
        Ok(variable)
    }

    /// The length of the strings in a variable, or 0 if it is not fixed.
    fn length_of(&self, variable: Symbol) -> u16 {
        self.lengths.get(&variable).copied().unwrap_or_default()
    }

    /// The declaration of the class of an object.
    fn class_of(&mut self, type_: Type) -> u16 {
        match type_ {
            Type::Object(class) => {
                let names = &mut self.script.names;
                self.script.declarations.class(names, class)
            }
            Type::Own(class) | Type::Record(class) => {
                let script = &mut self.script;
                let (names, declarations) = (&mut script.names, &mut script.declarations);
                script.libraries.class(names, declarations, class)
            }
            _ => 0,
        }
    }

    fn check_new(&self, name: &str) -> Result<()> {
        let known = match &self.current {
            Some(current) => &current.known,
            None => &self.module,
        };
        let is_used = |current: &Current| current.used.contains(name);
        let is_module = self.current.is_none();
        if self.current.as_ref().is_some_and(is_used) || is_module && self.undeclared.contains(name)
        {
            return Err(format!("{name} is used before its declaration"));
        }
        if known.contains_key(name) || is_module && self.procedures.contains_key(name) {
            return Err(format!("{name} is declared twice"));
        }
        if builtins::is_function(name) {
            return Err(format!("{name} is the name of a function already"));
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
            let late = self.script.late.len();
            let expression = self.expression()?;
            for late in late..self.script.late.len() {
                self.declare_now(late);
            }
            let is_literal = matches!(expression, Expression::Constant(_));
            let mut calculator = Calculator {
                names: &mut self.script.names,
                declarations: &mut self.script.declarations,
            };
            let value = match (fold(&expression)?, suffix) {
                // This is the constant itself, and not another one.
                (Some(value), None)
                    if is_literal || matches!(expression, Expression::Named(..)) =>
                {
                    value
                }
                (Some(value), Some(type_)) if is_literal && value.type_() == type_ => value,
                (Some(_), _) => {
                    let (value, new) = calculator.calculate(&expression)?;
                    calculator.settle(value, new, suffix.unwrap_or(Type::Variant))?
                }
                (None, _) => return Err("the value is not constant".into()),
            };
            // The name stands for the text itself.
            let value = match value {
                Value::Marked(value) => Value::Variant(value),
                Value::Variant(text) if text.type_() == Type::String => *text,
                Value::Variant(value) => match *value {
                    Value::Boolean(value) => Value::Compared(value),
                    value => Value::Variant(Box::new(value)),
                },
                value => value,
            };
            let (place, flags) = match &self.current {
                Some(current) => (Place::Locals(current.number), self.local_flags()),
                None => (Place::Module, if public { PUBLIC } else { 0 }),
            };
            let position = self.script.declarations.add_constant(
                place,
                flags,
                (id, &name),
                value.plain().type_().number(),
                stored(&mut self.script.names, &value),
            );
            self.remember(&name, Known::Constant(value, Symbol::At(position)));
            if !self.accept(",") {
                return Ok(());
            }
        }
    }

    /// Reads a procedure of the script, or one of a class.
    fn read_procedure(&mut self, public: bool, is_static: bool, class: Option<u16>) -> Result<()> {
        let kind = match self.word()?.as_str() {
            "SUB" => Procedural::Sub,
            "FUNCTION" => Procedural::Function,
            _ => match self.word()?.as_str() {
                "GET" => Procedural::Get,
                "SET" => Procedural::Set,
                word => return Err(format!("{word} is not expected here")),
            },
        };
        let function = matches!(kind, Procedural::Function | Procedural::Get);
        let property = matches!(kind, Procedural::Get | Procedural::Set);
        let (name, suffix) = match class {
            Some(_) => self.member_name()?,
            None => self.name()?,
        };
        if class.is_none() && builtins::is_statement_or_function(&name) {
            return Err(format!("{name} is the name of a function already"));
        }
        if property && class.is_none() && matches!(&name[..], "INITIALIZE" | "TERMINATE") {
            return Err(format!("{name} must be a Sub"));
        }
        let is_second = property
            && self
                .properties
                .get(&name)
                .is_some_and(|p| p.parts.is_some());
        if public && class.is_none() && !is_second {
            self.check_public(&name)?;
        }
        let id = self.script.names.add(&name);
        let mut parameters = Vec::new();
        if self.accept("(") && !self.accept(")") {
            loop {
                let by_value = self.accept_word("BYVAL");
                let (name, suffix) = self.name()?;
                if builtins::is_statement_or_function(&name) {
                    return Err(format!("{name} is the name of a function already"));
                }
                let id = self.script.names.add(&name);
                let shape = if self.accept("(") {
                    if !self.accept(")") {
                        return Err("a parameter cannot have bounds".into());
                    }
                    self.has_arrays = true;
                    self.arrays.push(KnownArray {
                        late: usize::MAX,
                        dimensions: 0,
                        is_dynamic: true,
                    });
                    Shape::Array(self.arrays.len() - 1)
                } else if self.accept_word("LIST") {
                    Shape::List
                } else {
                    Shape::Single
                };
                let type_ = self.type_of(&name, suffix)?;
                let is_object = type_.is_object() || matches!(type_, Type::Record(_));
                if by_value && (shape != Shape::Single || is_object) {
                    return Err("this cannot be passed by value".into());
                }
                self.class_of(type_);
                let parameter = Parameter {
                    type_,
                    shape,
                    by_value,
                };
                parameters.push((name, id, parameter));
                if !self.accept(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        let result = match function || property {
            true => Some(self.type_of(&name, suffix)?),
            false if suffix.is_some() => return Err("a Sub has no type".into()),
            false => None,
        };

        let result_class = result.map_or(0, |type_| self.class_of(type_));
        let mut classes = Vec::new();
        for (_, _, parameter) in &parameters {
            classes.push(self.class_of(parameter.type_));
        }

        if let Some(Type::Record(_)) = result {
            return Err("a function cannot return a Type".into());
        }
        if let (true, Some(type_)) = (public, result) {
            // The parameters may have private classes.
            if class.map_or(true, |class| self.class(class).is_public) {
                self.check_public_type(type_)?;
            }
        }
        if class.is_some() && !public && matches!(&name[..], "NEW" | "DELETE") {
            return Err(format!("{name} cannot be private"));
        }
        if parameters.len() > 250 {
            return Err("this procedure has too many parameters".into());
        }
        let list: Vec<Parameter> = parameters.iter().map(|(_, _, p)| *p).collect();
        let place = match class {
            Some(class) => {
                self.check_method(class, &name, kind, result, &list)?;
                Place::Own(class.into())
            }
            None => Place::Module,
        };
        let public =
            public && (class.is_some() || !matches!(&name[..], "INITIALIZE" | "TERMINATE"));
        let flags = if class.is_some() { MEMBER } else { 0 }
            | if public { PUBLIC } else { 0 }
            | if is_static { STATIC } else { 0 };
        let (number, symbol) = match (property, class) {
            (true, Some(class)) => {
                self.add_property(class, (id, &name), kind, flags, result, list.clone())?
            }
            (true, None) => {
                self.add_script_property((id, &name), kind, flags, result, list.clone())?
            }
            _ => {
                let number = PROCEDURE + u16::from(!function);
                let result = result.map_or(0, Type::number);
                let declarations = &mut self.script.declarations;
                declarations.add_procedure(place, number, flags, (id, &name), result)
            }
        };
        let declarations = &mut self.script.declarations;
        match (class, name.as_str()) {
            (None, "INITIALIZE") => declarations.initialize = symbol,
            (None, "TERMINATE") => declarations.terminate = symbol,
            _ => {}
        }
        let name_in_list = match class {
            Some(class) => format!("{class}.{name}.{}", kind as u8),
            None if kind == Procedural::Set => property_set(&name),
            None => name.clone(),
        };
        if self.script.procedure_names.contains(&name_in_list) {
            return Err(format!("{name} is declared twice"));
        }
        if let (Some(class), false) = (class, property) {
            let member = self.member_mut(class, &name)?;
            member.symbol = Some(Symbol::At(symbol));
            member.is_private = !public;
            member.kind = MemberKind::Method {
                result,
                parameters: Some(list.clone()),
            };
        }
        let declarations = &mut self.script.declarations;
        let mut known = HashMap::new();
        let place = Place::Locals(number);
        if let Some(type_) = result {
            let flag = if property { BY_VALUE } else { 0 };
            let rest = [type_.number() | flag, 0, result_class];
            let symbol = declarations.add(place, VARIABLE, PARAMETER, (id, &name), rest);
            if let Type::Own(class) = type_ {
                declarations.use_class(symbol, class);
            }
            let storage = match property {
                true => Storage::Copy,
                false => Storage::Reference(0),
            };
            let variable = Variable {
                type_,
                shape: Shape::Single,
                storage,
                symbol: Symbol::At(symbol),
            };
            known.insert(name.clone(), Known::Variable(variable));
        }
        let mut places = Vec::new();
        for (index, (name, id, parameter)) in parameters.into_iter().enumerate() {
            let class = classes[index];
            let index = index as u16 + u16::from(result.is_some());
            let type_ = parameter.type_;
            let flag = if parameter.by_value { BY_VALUE } else { 0 };
            let rest = [parameter.shape.number(type_) | flag, index, class];
            let symbol = declarations.add(place, VARIABLE, PARAMETER, (id, &name), rest);
            if let Type::Own(class) | Type::Record(class) = type_ {
                declarations.use_class(symbol, class);
            }
            if let Shape::Array(array) = parameter.shape {
                declarations.add_array_place();
                self.arrays[array].late = self.script.late.len();
                let size = match type_ {
                    Type::Record(class) => self.script.classes[usize::from(class)].size,
                    _ => type_.size().into(),
                };
                self.script.late.push(Late::Array(Array {
                    variable: Symbol::At(symbol),
                    size: small(size).ok_or("the array is too large")?,
                    bounds: Vec::new(),
                }));
            }
            places.push(symbol);
            let storage = match parameter.by_value {
                true => Storage::Copy,
                false => Storage::Reference(index),
            };
            let variable = Known::Variable(Variable {
                type_,
                shape: parameter.shape,
                storage,
                symbol: Symbol::At(symbol),
            });
            if known.insert(name.clone(), variable).is_some() {
                return Err(format!("{name} is declared twice"));
            }
        }
        let count = list.len() + usize::from(kind == Procedural::Set);
        declarations.set_parameters(number, count as u16);

        self.current = Some(Current {
            number,
            name: name.clone(),
            kind,
            class,
            is_static,
            parameters: places,
            known,
            used: HashSet::new(),
            size: 0,
            labels: Vec::new(),
        });
        let first = match (class, name.as_str()) {
            (Some(class), "NEW") => self.read_base_call(class)?,
            _ => None,
        };
        let last = match (class, name.as_str()) {
            (Some(class), "DELETE") => self.base_use(class, "DELETE", Vec::new()),
            _ => None,
        };
        self.next_line()?;
        let body = self.block(&End::Procedure)?;
        self.position += 1;
        if self.word()? != kind.word() {
            return Err("the end does not match the procedure".into());
        }
        let current = self.current.take().ok_or(NO_PROCEDURE)?;
        let size = small(current.size).filter(|&size| size <= MAX_LOCALS);
        let size = size.ok_or("too many variables")?;
        if let Some(label) = current.labels.iter().find(|label| label.symbol.is_none()) {
            return Err(format!("the label {} is not in the procedure", label.name));
        }
        // The labels are declared where they are, and not where they are used.
        let labels = current.labels.iter();
        let labels = labels.filter_map(|label| label.symbol).collect();
        self.script.declarations.set_locals_size(number, size);
        self.script.procedure_names.push(name_in_list);
        self.script.procedures.push(Procedure {
            first,
            last,
            number,
            symbol,
            result,
            parameters: list,
            labels,
            body: Some(body),
        });
        Ok(())
    }

    /// The number of a label.
    fn label(&mut self, name: &str) -> Result<usize> {
        self.script.names.add(name);
        let labels = &mut self.current.as_mut().ok_or(NO_PROCEDURE)?.labels;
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
        if is_reserved(name) {
            return Err(format!("{name} cannot be a label"));
        }
        let number = self.label(name)?;
        let current = self.current.as_mut().ok_or(NO_PROCEDURE)?;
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
            if std::mem::take(&mut self.in_next) {
                // The same `Next` ends this loop, too.
                self.nesting -= 1;
                return match end {
                    End::Next => {
                        self.in_next = true;
                        Ok(Block {
                            statements,
                            end: self.end_of_statement(line.place),
                        })
                    }
                    _ => Err("Next has another variable than For".into()),
                };
            }
            if self.position == 0 {
                if let Some(kind) = self.read_label()? {
                    statements.push(Statement {
                        line: Some(line.place_of(0)),
                        kind,
                    });
                }
            }
            if self.at_end(end) {
                self.nesting -= 1;
                return Ok(Block {
                    statements,
                    end: self.end_of_statement(line.place),
                });
            }
            let only_label = !self.is_short && self.position > 0 && self.peek().is_none();
            if only_label {
                self.next_line()?;
                continue;
            }
            if let Some(kind) = self.statement()? {
                let place = match self.is_short {
                    true => self.here(),
                    false => line.place,
                };
                statements.push(Statement {
                    line: Some(self.mark.take().unwrap_or(place)),
                    kind,
                });
            }
            if !self.in_next {
                self.next_line()?;
            }
        }
    }

    /// The line where the statement ends that is next. `place` is the last line
    /// of all that `_` joins.
    fn end_of_statement(&self, place: Position) -> Position {
        if !self.is_short {
            return place;
        }
        let rest = self.tokens().get(self.position..).unwrap_or_default();
        let is_end = |token: &Token| match token {
            Token::Symbol(symbol) => *symbol == ":",
            Token::Word(word, _) => word == "ELSE",
            _ => false,
        };
        let len = rest.iter().position(is_end).unwrap_or(rest.len());
        self.lines[self.line].place_of(self.position + len)
    }

    /// Ends the first line of a block. In an `If` with one line, the place is
    /// kept for the statement.
    fn end_of_head(&mut self) -> Result<Option<Position>> {
        let place = self.is_short.then(|| self.here());
        self.next_line()?;
        Ok(place)
    }

    /// The line of the next token.
    fn here(&self) -> Position {
        self.lines[self.line].place_of(self.position)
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
            End::Procedure => {
                first == Some("END") && matches!(second, Some("SUB" | "FUNCTION" | "PROPERTY"))
            }
            End::If => {
                matches!(first, Some("ELSE" | "ELSEIF" | "ENDIF"))
                    || first == Some("END") && second == Some("IF")
            }
            End::Next => first == Some("NEXT"),
            End::ForAll => first == Some("END") && second == Some("FORALL"),
            End::With => first == Some("END") && second == Some("WITH"),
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
        if self.is_in_with() {
            return self.object_statement().map(Some);
        }
        let Some(word) = self.peek_word().map(str::to_string) else {
            return Err("this statement cannot be compiled yet".into());
        };
        self.import(&word)?;
        if let Some(recursion) = self.read_recursion(&word)? {
            return Ok(Some(recursion));
        }
        let statement = match word.as_str() {
            "DIM" => {
                self.position += 1;
                return self.read_new_objects();
            }
            "STATIC" => {
                self.position += 1;
                let current = self.current.as_mut().ok_or(NO_PROCEDURE)?;
                if current.class.is_some() {
                    return Err("a method cannot have static variables".into());
                }
                let before = std::mem::replace(&mut current.is_static, true);
                let objects = self.read_new_objects()?;
                self.current.as_mut().ok_or(NO_PROCEDURE)?.is_static = before;
                return Ok(objects);
            }
            "CONST" => {
                self.read_constants(false)?;
                return Ok(None);
            }
            "IF" => self.read_if()?,
            "FOR" => self.read_for()?,
            "FORALL" => self.read_for_all()?,
            "WHILE" => self.read_while()?,
            "DO" => self.read_do()?,
            "SELECT" => self.read_select()?,
            "WITH" => self.read_with()?,
            _ => self.simple_statement(&word)?,
        };
        self.has_call |= word == "CALL";
        Ok(Some(statement))
    }

    /// Reads a statement without a block. It is apart from the others, as it
    /// needs much more of the stack.
    fn simple_statement(&mut self, word: &str) -> Result<StatementKind> {
        let next = self.tokens().get(self.position + 1).cloned();
        // This is a call with a member of the object of `With`.
        let is_apart = self
            .lines
            .get(self.line)
            .is_some_and(|line| line.is_apart(self.position + 1));
        if !self.is_use(word, false) {
            if let Some(statement) = self.read_file_statement(word)? {
                return Ok(statement);
            }
        }
        Ok(match word {
            "LET" => {
                self.position += 1;
                if let Some(word) = self.peek_word() {
                    self.import(word)?;
                }
                let next = self.tokens().get(self.position + 1);
                match self.starts_object(next) {
                    true => self.object_assignment()?,
                    false => self.assignment()?,
                }
            }
            "CALL" if self.calls_object()? => {
                self.position += 1;
                match self.operand()? {
                    Expression::Member(access) => self.call_member(*access)?,
                    Expression::Item(item) => StatementKind::CallItem(*item),
                    // The name of a function is its result in it as well.
                    Expression::Call(name, arguments) => StatementKind::Call(name, arguments),
                    Expression::Use(use_) => self.use_method(*use_)?,
                    _ => return Err("this cannot be called yet".into()),
                }
            }
            "CALL" => {
                self.position += 1;
                let (name, _) = self.name()?;
                self.import(&name)?;
                if self.known(&name).is_none() && !self.procedures.contains_key(&name) {
                    self.import_runtime(&name);
                }
                if self.has_type_sign(self.position - 1) {
                    return Err(format!("{name} has another type"));
                }
                self.script.names.add(&name);
                let can_miss = external::Runtime::find(&name).is_some();
                let arguments = match self.accept("(") {
                    true => self.any_arguments(")", can_miss)?,
                    false => Vec::new(),
                };
                self.call(name, arguments)?
            }
            "SET" => self.read_set()?,
            "ME" => self.object_statement()?,
            "DELETE" => {
                self.position += 1;
                if let Some(word) = self.peek_word() {
                    self.import(word)?;
                }
                match self.operand()? {
                    object @ (Expression::Variable(_) | Expression::Element(..)) => {
                        StatementKind::Delete(object)
                    }
                    _ => return Err("this cannot be deleted, or not yet".into()),
                }
            }
            "REDIM" => self.read_redim()?,
            "ERASE" => {
                self.position += 1;
                let mut erased = Vec::new();
                loop {
                    if let Some(word) = self.peek_word() {
                        self.import(word)?;
                    }
                    erased.push(self.operand()?);
                    if !self.accept(",") {
                        break StatementKind::Erase(erased);
                    }
                }
            }
            "PRINT" => self.read_print()?,
            "EXIT" => {
                self.position += 1;
                match self.word()?.as_str() {
                    "FOR" => StatementKind::Exit(Loop::For),
                    "FORALL" => StatementKind::Exit(Loop::ForAll),
                    "DO" => StatementKind::Exit(Loop::Do),
                    what @ ("SUB" | "FUNCTION" | "PROPERTY") => {
                        let current = self.current.as_ref().ok_or(NO_PROCEDURE)?;
                        if current.kind.word() != what {
                            return Err(format!("Exit {what} does not match the procedure"));
                        }
                        StatementKind::ExitProcedure
                    }
                    what => return Err(format!("Exit {what} cannot be compiled yet")),
                }
            }
            "END"
                if matches!(next, None | Some(Token::Symbol(":")))
                    || matches!(&next, Some(Token::Word(word, _)) if word == "ELSE") =>
            {
                self.position += 1;
                StatementKind::End(None)
            }
            "END"
                if !matches!(&next, Some(Token::Word(word, _))
                    if matches!(&word[..], "SUB" | "FUNCTION" | "PROPERTY" | "IF" | "FORALL"
                        | "WITH" | "SELECT" | "CLASS" | "TYPE")) =>
            {
                self.position += 1;
                StatementKind::End(Some(self.expression()?))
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
            "DOEVENTS" | "YIELD" => {
                self.position += 1;
                StatementKind::Builtin(&[6, 3], None)
            }
            "STOP" => {
                self.position += 1;
                StatementKind::Builtin(&[0x18], None)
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
            "EVALUATE" | "EXECUTE" => {
                self.position += 1;
                StatementKind::Run(self.run(word == "EVALUATE")?)
            }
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
            "MID" | "MIDB" => {
                self.name()?;
                self.expect("(")?;
                let target = self.changed_text()?;
                self.expect(",")?;
                let start = Some(self.expression()?);
                let length = match self.accept(",") {
                    true => Some(self.expression()?),
                    false => None,
                };
                self.expect(")")?;
                self.expect("=")?;
                let function = if word == "MID" { 5 } else { 6 };
                StatementKind::ChangeText(function, target, vec![start, length], self.expression()?)
            }
            "LSET" | "RSET" => {
                self.position += 1;
                let target = self.changed_text()?;
                self.expect("=")?;
                let function = if word == "LSET" { 4 } else { 9 };
                StatementKind::ChangeText(function, target, Vec::new(), self.expression()?)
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
                if arguments.len() > 3
                    || matches!(
                        (arguments.first(), arguments.last()),
                        (Some(None), _) | (_, Some(None))
                    )
                {
                    return Err("these arguments are not valid".into());
                }
                arguments.resize_with(3, || None);
                StatementKind::MessageBox(arguments)
            }
            _ if RESERVED.contains(&word) => {
                return Err(format!("the statement {word} cannot be compiled yet"))
            }
            _ if is_apart && !self.is_procedure(word) => self.object_statement()?,
            _ if next == Some(Token::Symbol("="))
                && !self.is_use(word, false)
                && !self.is_script_property(word) =>
            {
                self.assignment()?
            }
            _ if !is_apart && self.starts_object(next.as_ref()) => self.object_statement()?,
            _ => {
                self.position += 1;
                if self.known(word).is_none() && !self.procedures.contains_key(word) {
                    self.import_runtime(word);
                }
                if self.procedure(word).is_none() || self.has_type_sign(self.position - 1) {
                    return Err(format!("{word} cannot be compiled here yet"));
                }
                if self.behind_parentheses(self.position) == Some(&Token::Symbol("=")) {
                    return Err(format!("{word} is a procedure and cannot be set"));
                }
                self.script.names.add(word);
                let arguments = match self.peek() {
                    None => Vec::new(),
                    _ => self.any_arguments("", external::Runtime::find(word).is_some())?,
                };
                self.call(word.to_string(), arguments)?
            }
        })
    }

    /// `On Event Name From object Call procedure`, or `Remove`.
    fn read_on_event(&mut self) -> Result<StatementKind> {
        let name = self.word()?;
        self.script.names.add(&name);
        self.expect_word("FROM")?;
        if let Some(word) = self.peek_word() {
            // Notes writes the position of the member instead of the procedure.
            if word == "ME" {
                return Err("Notes makes wrong code for an event of a member behind Me".into());
            }
            self.import(word)?;
        }
        let object = self.operand()?;
        let Ok(Type::Object(class)) = self.type_of_object(&object) else {
            return Err("the class of this object is not known".into());
        };
        let class_name = classes::class(class).name;
        let event = classes::events::find(class_name, &name);
        let event = event.ok_or_else(|| format!("{class_name} has no known event {name}"))?;
        let key = (Some(class), format!("on event {name}"));
        self.use_late(key, Late::Event(class, event));
        let is_on = match self.word()?.as_str() {
            "CALL" => true,
            "REMOVE" => false,
            word => return Err(format!("{word} is not expected here")),
        };
        let mut handler = None;
        if is_on || !self.is_at_end() {
            let word = self.word()?;
            self.import(&word)?;
            if self.is_use(&word, false) {
                return Err(format!("{word} is a member of the class"));
            }
            if self.procedures.contains_key(&word) && self.procedure(&word).is_none() {
                return Err(format!("{word} is a variable here"));
            }
            self.script.names.add(&word);
            handler = Some(word);
        }
        Ok(StatementKind::OnEvent(object, event, handler, is_on))
    }

    fn read_on(&mut self) -> Result<StatementKind> {
        self.position += 1;
        if self.accept_word("EVENT") {
            return self.read_on_event();
        }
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
        if !self.current.as_ref().ok_or(NO_PROCEDURE)?.is_static {
            return self.reserve(24, 4);
        }
        let offset = u32::from(self.script.globals_size).next_multiple_of(4);
        let end = Some(offset + 24).filter(|&end| end <= MAX_GLOBALS);
        self.script.globals_size = end.and_then(small).ok_or("too many variables")?;
        Ok(offset as u16)
    }

    /// Finds room for something hidden in the memory of the procedure, which it
    /// has also if it keeps its values.
    fn reserve(&mut self, size: u32, alignment: u32) -> Result<u16> {
        let current = self.current.as_mut().ok_or(NO_PROCEDURE)?;
        let offset = current.size.next_multiple_of(alignment);
        current.size = offset.saturating_add(size);
        small(offset).ok_or_else(|| "too many variables".into())
    }

    /// The flags of what a procedure declares.
    fn local_flags(&self) -> u16 {
        match &self.current {
            Some(current) if current.is_static => LOCAL | STATIC,
            _ => LOCAL,
        }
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
                self.script.names.add(&name);
                let type_ = self.new_class()?;
                if suffix.is_some() {
                    return Err("the name already has a type".into());
                }
                let variable = self.add_variable(&name, type_, Shape::Single, false, None)?;
                let arguments = self.new_arguments()?;
                let object = Expression::New(type_, arguments);
                let object = StatementKind::Set(variable.into(), object);
                objects.push((self.here(), object));
            }
            if !self.accept(",") {
                self.mark = objects.first().map(|(place, _)| *place);
                return Ok(Some(StatementKind::NewObjects(objects)));
            }
        }
    }

    fn new_class(&mut self) -> Result<Type> {
        let word = self.word()?;
        match self.own_type(&word)? {
            Some(type_ @ Type::Own(_)) => return Ok(type_),
            Some(_) => return Err(format!("{word} is no class")),
            None => {}
        }
        let class = self.used_class(&word)?;
        let class = class.ok_or_else(|| format!("the class {word} is not known"))?;
        match classes::class(class).new {
            Some(_) => Ok(Type::Object(class)),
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
        if let Some(word) = self.peek_word() {
            self.import(word)?;
        }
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
        let value = self.new_value(Some(variable.type_))?;
        Ok(StatementKind::Set(variable.into(), value))
    }

    /// Reads a text that a statement changes in its place.
    fn changed_text(&mut self) -> Result<Expression> {
        if let Some(word) = self.peek_word() {
            self.import(word)?;
        }
        let next = self.tokens().get(self.position + 1);
        if self.starts_object(next) {
            return self.operand();
        }
        let (name, suffix) = self.name()?;
        self.import(&name)?;
        let variable = self.variable(&name, suffix, true)?;
        Ok(Expression::Variable(variable.into()))
    }

    /// Reads what follows `Set` and the target, whose type can be known.
    fn new_value(&mut self, target: Option<Type>) -> Result<Expression> {
        if self.accept_word("BIND") {
            return self.bind(target);
        }
        if !self.accept_word("NEW") {
            return self.expression();
        }
        let class = self.new_class()?;
        self.class_of(class);
        Ok(Expression::New(class, self.new_arguments()?))
    }

    /// Reads the name of an object, and the class if it is there.
    fn bind(&mut self, target: Option<Type>) -> Result<Expression> {
        let class = match self.peek_word() {
            Some(name) => {
                self.position += 1;
                classes::find(name).ok_or_else(|| format!("the class {name} is not known"))?
            }
            None => match target {
                Some(Type::Object(class)) => class,
                _ => return Err("the class behind Bind is missing".into()),
            },
        };
        self.expect("(")?;
        let name = self.expression()?;
        self.expect(")")?;
        self.class_of(Type::Object(class));
        Ok(Expression::Bind(class, Box::new(name)))
    }

    /// Reads the object for a property, an item or an element.
    fn set_part(&mut self, target: Expression) -> Result<StatementKind> {
        let type_ = self.type_of_object(&target).ok();
        let value = self.new_value(type_)?;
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
            Expression::Variable(target) => Ok(StatementKind::Set(target, value)),
            Expression::Use(use_) => {
                let use_ = self.set_property(*use_)?;
                Ok(StatementKind::SetProperty(use_, value))
            }
            Expression::Call(name, arguments) if self.is_script_property(&name) => {
                Ok(StatementKind::PutProperty(name, arguments, value, true))
            }
            _ => Err("this cannot be set yet".into()),
        }
    }

    /// Whether a function of the script language has a type behind its name.
    fn has_type_sign(&self, position: usize) -> bool {
        matches!(self.tokens().get(position), Some(Token::Word(word, Some(_)))
            if external::Runtime::find(word).is_some())
    }

    /// Whether the statement has no more tokens.
    fn is_at_end(&self) -> bool {
        matches!(self.peek(), None | Some(Token::Symbol(":"))) || self.peek_word() == Some("ELSE")
    }

    /// Whether a function is called here for a member of what it returns.
    fn is_object_of_call(&self, position: usize) -> bool {
        let tokens = self.tokens().get(position..).unwrap_or_default();
        let [Token::Word(name, None), Token::Symbol("("), ..] = tokens else {
            return false;
        };
        let is_own = self
            .current
            .as_ref()
            .is_some_and(|current| current.name == *name && current.kind == Procedural::Function);
        if !is_own && self.known(name).is_some() || !self.procedures.contains_key(name) {
            return false;
        }
        self.behind_parentheses(position + 1) == Some(&Token::Symbol("."))
    }

    /// What follows the parentheses that begin at a position.
    fn behind_parentheses(&self, start: usize) -> Option<&Token> {
        let mut open = 0;
        for (index, token) in self.tokens().iter().enumerate().skip(start) {
            match token {
                Token::Symbol("(") => open += 1,
                Token::Symbol(")") => open -= 1,
                _ => {}
            }
            if open == 0 {
                return self.tokens().get(index + 1).filter(|_| index > start);
            }
        }
        None
    }

    /// Whether `Call` stands in front of a member of an object.
    fn calls_object(&mut self) -> Result<bool> {
        if self.tokens().get(self.position + 1) == Some(&Token::Symbol(".")) {
            return Ok(true);
        }
        let name = self.tokens().get(self.position + 1).cloned();
        let Some(Token::Word(word, None)) = name else {
            return Ok(false);
        };
        self.import(&word)?;
        let next = |offset| self.tokens().get(self.position + offset);
        let is_new = self.known(&word).is_none() && !self.procedures.contains_key(&word);
        if is_new
            && word != "ME"
            && next(2) == Some(&Token::Symbol("."))
            && !self.is_use(&word, false)
            && self.named_class(&word, self.position + 2).is_none()
        {
            return Err(format!("{word} is not declared"));
        }
        let is_variant = match self.known(&word) {
            Some(Known::Variable(v)) => v.type_ == Type::Variant || v.shape != Shape::Single,
            _ => false,
        };
        Ok(self.is_object_of_call(self.position + 1)
            || self.is_use(&word, next(2) == Some(&Token::Symbol("(")))
            || next(2) == Some(&Token::Symbol("."))
            || is_variant && next(2) == Some(&Token::Symbol("(")))
    }

    /// Whether a statement begins with a member of an object, or an element.
    fn starts_object(&self, next: Option<&Token>) -> bool {
        if self.is_in_with() || self.is_object_of_call(self.position) {
            return true;
        }
        let open = next == Some(&Token::Symbol("("));
        if self.peek_word().is_some_and(|word| {
            word == "ME"
                || self.is_use(word, open)
                || self.is_script_property(word)
                || self.named_class(word, self.position + 1).is_some()
        }) {
            return true;
        }
        let known = self.peek_word().and_then(|word| self.known(word));
        let Some(Known::Variable(variable) | Known::Element(variable, true)) = known else {
            let is_function = |word| self.procedures.contains_key(word);
            let is_member = next == Some(&Token::Symbol("."));
            // An object that is not declared looks like this.
            let is_new = |word| !builtins::is_statement_or_function(word);
            return known.is_none()
                && is_member
                && self
                    .peek_word()
                    .is_some_and(|word| is_function(word) || is_new(word));
        };
        match next {
            Some(Token::Symbol(".")) => true,
            Some(Token::Symbol("(")) => {
                variable.type_ == Type::Variant || variable.shape != Shape::Single
            }
            _ => false,
        }
    }

    /// Where the name at the beginning of a statement ends, if a point behind
    /// a space follows: `object.Method .member`. The argument is then a member
    /// of the object of `With`.
    fn argument_of_with(&self) -> Option<usize> {
        let line = self.lines.get(self.line)?;
        let mut depth = 0;
        for (index, token) in line.tokens.iter().enumerate().skip(self.position) {
            match token {
                Token::Symbol("(") => depth += 1,
                Token::Symbol(")") => depth -= 1,
                _ if depth > 0 => {}
                Token::Symbol(".") if index > self.position && line.is_apart(index) => {
                    return Some(index);
                }
                Token::Symbol(".") => {}
                Token::Word(..)
                    if index == self.position || line.tokens[index - 1] == Token::Symbol(".") => {}
                _ => return None,
            }
        }
        None
    }

    /// Whether a name can only be that of a procedure of the script.
    fn is_procedure(&self, name: &str) -> bool {
        self.procedures.contains_key(name)
            && !self.is_use(name, false)
            && self.known(name).is_none()
    }

    /// Reads `object.member = value`, `array(0) = value` or a call without
    /// `Call`.
    fn object_assignment(&mut self) -> Result<StatementKind> {
        let target = self.operand()?;
        self.expect("=")?;
        self.let_part(target)
    }

    /// Reads the value for a property, an item or an element.
    fn let_part(&mut self, target: Expression) -> Result<StatementKind> {
        let value = self.expression()?;
        match target {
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
            Expression::Variable(target) => Ok(StatementKind::Let(target, value)),
            Expression::Use(use_) => {
                let use_ = self.set_property(*use_)?;
                Ok(StatementKind::LetProperty(use_, value))
            }
            Expression::Call(name, arguments) if self.is_script_property(&name) => {
                Ok(StatementKind::PutProperty(name, arguments, value, false))
            }
            _ => Err("this cannot be set yet".into()),
        }
    }

    fn object_statement(&mut self) -> Result<StatementKind> {
        self.last_arguments = None;
        let is_from_me = self.peek_word() == Some("ME");
        self.end_at = self.argument_of_with();
        let target = self.operand();
        self.end_at = None;
        let target = target?;
        if self.accept("=") {
            return self.let_part(target);
        }
        // Parentheses do not belong to a call without `Call`, but to its first
        // argument.
        if let Some((start, end)) = self.last_arguments {
            if end == self.position {
                self.position = start;
            }
        }
        self.is_from_me = is_from_me;
        let arguments = match self.is_at_end() {
            true => Vec::new(),
            false => self.method_arguments("")?,
        };
        self.is_from_me = false;
        match target {
            Expression::Member(mut access) => {
                access.arguments = arguments;
                self.call_member(*access)
            }
            Expression::Item(mut item) => {
                item.arguments = arguments;
                Ok(StatementKind::CallItem(*item))
            }
            Expression::Use(mut use_) => {
                use_.arguments = arguments;
                self.use_method(*use_)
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
        let first = self.position;
        loop {
            let has_indexes = self.bounds_at != Some(self.position);
            if type_ == Type::Variant && has_indexes && self.accept("(") {
                self.step()?;
                let indexes = self.arguments(")")?;
                if indexes.is_empty() || indexes.len() > 8 {
                    return Err("this index cannot be compiled".into());
                }
                object = match object {
                    Expression::Variable(target)
                        if target.indexes.is_empty()
                            && !matches!(target.storage, Storage::Element(_)) =>
                    {
                        Expression::Element(target, indexes)
                    }
                    Expression::Variable(target) if !target.indexes.is_empty() => {
                        return Err("an element cannot have an index of its own".into());
                    }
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
                let is_element =
                    matches!(&object, Expression::Variable(v) if !v.indexes.is_empty());
                let is_member = self.position > first && has_indexes;
                if (is_member || is_element) && self.peek() == Some(&Token::Symbol("(")) {
                    return Err("this value cannot have an index".into());
                }
                return Ok(object);
            }
            self.step()?;
            if let Type::Own(class) | Type::Record(class) = type_ {
                let owner = match object {
                    Expression::Me(_) => Owner::Me,
                    object => Owner::Object(object),
                };
                let (member, result) = self.own_member(owner, class)?;
                object = member;
                match result {
                    Some(result) => type_ = result,
                    None => return Ok(object),
                }
                continue;
            }
            let accessed = match type_ {
                Type::Object(class) => Some(class),
                Type::Variant => None,
                _ => return Err("this value has no members".into()),
            };
            let Some(Token::Word(name, suffix)) = self.peek().cloned() else {
                return Err("the name of a member is missing".into());
            };
            self.position += 1;
            let id = self.script.names.add(&name);
            let found = match accessed {
                Some(class) => {
                    let known = classes::class(class);
                    let member = classes::find_member(class, &name);
                    if member.is_none() && !known.has_items {
                        return Err(format!("{name} of {} cannot be compiled yet", known.name));
                    }
                    member
                }
                None => None,
            };
            let Some((class, member)) = found else {
                // Each type behind the name makes another one.
                let key = match suffix {
                    Some(type_) => format!("{name}\0{}", type_.number()),
                    None => name.clone(),
                };
                let symbol = self.use_late((None, key), Late::Item(id, name, suffix));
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
                // Nothing can follow a value with another type.
                type_ = suffix.filter(|_| !is_indexed).unwrap_or(Type::Variant);
                self.last_arguments = Some((start, self.position));
                continue;
            };
            let symbol = if accessed == Some(class) {
                self.use_late((accessed, name), Late::Member(class, member))
            } else {
                self.script
                    .late
                    .push(Late::Inherited(accessed.unwrap_or(class), class, member));
                self.script.late.len() - 1
            };
            let start = self.position;
            let details = &classes::class(class).members[member];
            if suffix.is_some() && suffix != details.result.type_() {
                return Err(format!("{} has another type", details.name));
            }
            let arguments = match details.kind == Kind::Method && self.accept("(") {
                true => self.method_arguments(")")?,
                false => Vec::new(),
            };
            // Empty parentheses behind a property mean nothing.
            let is_empty = matches!(
                self.tokens().get(self.position..self.position + 2),
                Some([Token::Symbol("("), Token::Symbol(")")])
            );
            if details.kind != Kind::Method && is_empty && self.bounds_at != Some(self.position) {
                self.position += 2;
            }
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
        self.import(&name)?;
        let variable = self.variable(&name, suffix, true)?;
        self.expect("=")?;
        Ok(StatementKind::Let(variable.into(), self.expression()?))
    }

    fn call(&mut self, name: String, arguments: Vec<Expression>) -> Result<StatementKind> {
        if self.procedure(&name).is_none() {
            return Err(format!("{name} is not a procedure of the script"));
        }
        if self.properties.contains_key(&name) {
            return Err(format!("{name} cannot be called"));
        }
        Ok(StatementKind::Call(name, arguments))
    }

    fn read_if(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let condition = self.expression()?;
        let place = self.here();
        // Only this statement can stand here without it.
        let is_jump = self.peek_word() == Some("GOTO");
        if !is_jump {
            self.expect_word("THEN")?;
        }
        if self.peek().is_some() || self.is_short {
            let has_lines =
                |token: &Token| matches!(token, Token::Text(text) if text.contains('\n'));
            if self.tokens()[self.position..].iter().any(has_lines) {
                return Err("a text with several lines cannot stand in an If with one line".into());
            }
            if self.peek().is_none() {
                return Err("this If needs its statements in the same line".into());
            }
            let was_short = std::mem::replace(&mut self.is_short, true);
            let then = self.short_statements()?;
            if is_jump && then.len() > 1 {
                return Err("THEN is missing".into());
            }
            let otherwise = match self.accept_word("ELSE") {
                true => Some((self.here(), self.short_statements()?)),
                false => None,
            };
            self.is_short = was_short;
            self.mark = Some(place);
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
        self.nest()?;
        let mut statements: Vec<Statement> = Vec::new();
        let mut is_first = true;
        loop {
            while self.accept(":") {
                is_first = false;
            }
            if self.is_at_end() {
                break;
            }
            let statement = self.statement()?;
            // Notes has already read what follows.
            let here = self.here();
            let place = self.mark.take().unwrap_or(here);
            if self.in_next {
                return Err("Next has another variable than For".into());
            }
            if let Some(kind) = statement {
                // The first one is in the line of `Then`.
                let has_line = !is_first
                    || matches!(
                        kind,
                        StatementKind::NewObjects(_)
                            | StatementKind::ShortIf(..)
                            | StatementKind::For(_)
                            | StatementKind::ForAll(_)
                            | StatementKind::With(..)
                            | StatementKind::Do(_)
                            | StatementKind::Select(_)
                    );
                let line = has_line.then_some(place);
                statements.push(Statement { line, kind });
            }
            if !matches!(self.peek(), Some(Token::Symbol(":"))) {
                break;
            }
        }
        self.nesting -= 1;
        Ok(statements)
    }

    fn read_for(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let (name, suffix) = self.name()?;
        self.import(&name)?;
        let variable = self.variable(&name, suffix, true)?;
        if matches!(variable.storage, Storage::Element(_)) {
            return Err("the name of a ForAll cannot count".into());
        }
        // Notes accepts one with a length.
        if variable.type_ == Type::String && self.length_of(variable.symbol) == 0 {
            return Err("a text cannot count".into());
        }
        self.expect("=")?;
        let from = self.expression()?;
        self.expect_word("TO")?;
        let to = self.expression()?;
        let step = match self.accept_word("STEP") {
            true => Some(self.expression()?),
            false => None,
        };
        let place = self.end_of_head()?;
        if self.counting.contains(&variable) {
            return Err("the variable of this loop counts in an outer loop already".into());
        }
        self.counting.push(variable);
        let body = self.block(&End::Next)?;
        self.counting.pop();
        let is_in_list = std::mem::take(&mut self.in_next);
        if !is_in_list {
            self.position += 1;
        }
        if is_in_list || !self.is_at_end() {
            let (end, suffix) = self.name()?;
            if end != name || self.variable(&end, suffix, true)? != variable {
                return Err("Next has another variable than For".into());
            }
            let end = self.tokens().len();
            let line = &self.lines[self.line];
            if is_in_list && end > 0 && line.place_of(end - 1) != line.place_of(end) {
                return Err("an empty line behind this Next cannot be compiled yet".into());
            }
            self.in_next = self.accept(",");
        }
        self.mark = place;
        let offset = self.reserve(72, 8)?;
        Ok(StatementKind::For(For {
            variable: variable.into(),
            from,
            to,
            step,
            body,
            number: self.add_loop(offset),
        }))
    }

    /// Whether a member of the object of `With` is next.
    fn is_in_with(&self) -> bool {
        !self.withs.is_empty() && self.peek() == Some(&Token::Symbol("."))
    }

    fn read_with(&mut self) -> Result<StatementKind> {
        self.position += 1;
        if let Some(word) = self.peek_word() {
            self.import(word)?;
        }
        let object = self.operand()?;
        let type_ = self.type_of_object(&object)?;
        let place = self.end_of_head()?;
        // Notes finds room for it in one place, and uses it in another.
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.is_static)
        {
            return Err(
                "With cannot be in a static procedure, as Notes compiles it wrongly".into(),
            );
        }
        // Notes has it in a variable without a name.
        let (size, _) = self.layout(type_);
        let offset = self.reserve(size, 4)?;
        let current = self.current.as_ref().ok_or(NO_PROCEDURE)?;
        let late = self.script.late.len();
        self.script.late.push(Late::Variable {
            kind: VARIABLE,
            place: Place::Locals(current.number),
            flags: LOCAL | HIDDEN,
            id: NO_NAME,
            name: String::new(),
            rest: [type_.number(), offset, 0],
        });
        if type_ != Type::Variant {
            self.script.elements.push((late, type_));
        }
        let variable = Variable {
            type_,
            shape: Shape::Single,
            storage: Storage::Local(offset),
            symbol: Symbol::Late(late),
        };
        self.withs.push(variable);
        let body = self.block(&End::With)?;
        self.withs.pop();
        self.position += 2;
        self.mark = place;
        Ok(StatementKind::With(variable.into(), object, body))
    }

    /// The type of an object with members.
    fn type_of_object(&self, object: &Expression) -> Result<Type> {
        self.check_order(object)?;
        let type_ = match object {
            // Notes does not use its class.
            Expression::Me(_)
            | Expression::Element(..)
            | Expression::Indexed(..)
            | Expression::Item(_) => Some(Type::Variant),
            Expression::Variable(target) => Some(target.type_),
            Expression::Member(access) => classes::class(access.class).members[access.member]
                .result
                .type_(),
            Expression::Call(name, _) => match self.procedures.get(name) {
                Some(Returned::Value(type_)) => Some(*type_),
                _ => None,
            },
            Expression::Use(use_) => match &self.class(use_.class).members[use_.member].kind {
                MemberKind::Method { result, .. } => *result,
                MemberKind::Property(property) => property.type_,
                MemberKind::Variable { .. } => None,
            },
            _ => None,
        };
        match type_ {
            Some(type_ @ (Type::Object(_) | Type::Own(_) | Type::Variant)) => Ok(type_),
            _ => Err("With needs an object".into()),
        }
    }

    /// Notes does not know the class of a property without `Property Set` in
    /// front of it, and looks for its members in the wrong place.
    fn check_order(&self, object: &Expression) -> Result<()> {
        let Expression::Call(name, _) = object else {
            return Ok(());
        };
        let property = self.properties.get(name);
        let is_behind = property.is_some_and(|p| p.is_read_only && p.parts.is_none());
        // A variant has no class that Notes could know.
        let is_variant = matches!(
            self.procedures.get(name),
            Some(Returned::Value(Type::Variant))
        );
        match is_behind && !is_variant {
            true => Err(format!(
                "Property Get {name} must stand in front of where its members are used"
            )),
            false => Ok(()),
        }
    }

    /// The declarations of the loops come behind all others.
    fn add_loop(&mut self, offset: u16) -> usize {
        let flags = self.local_flags();
        self.script.late.push(Late::Loop(flags, offset));
        self.script.late.len() - 1
    }

    fn read_for_all(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let (name, suffix) = self.name()?;
        if suffix.is_some() {
            return Err("the name of ForAll has no type".into());
        }
        let id = self.script.names.add(&name);
        self.expect_word("IN")?;
        let known = match self.current.as_ref().and_then(|c| c.known.get(&name)) {
            None => None,
            Some(Known::Element(known, false)) => Some(*known),
            _ => return Err(format!("{name} is used for something else already")),
        };
        if known.is_none() && !self.procedures.contains_key(&name) {
            self.import_name(&name)?;
        }
        // It is declared in front of all that the values need.
        let late = self.script.late.len();
        let mut offset = 0;
        if known.is_none() {
            self.add_loop(0);
            offset = self.reserve(72, 8)?;
        }
        if let Some(word) = self.peek_word() {
            self.import(word)?;
        }
        let values = self.operand()?;
        let type_ = match &values {
            Expression::Whole(variable) => variable.type_,
            Expression::Use(_)
            | Expression::Variable(_)
            | Expression::Element(..)
            | Expression::Item(_)
            | Expression::Indexed(..)
            | Expression::Member(_)
            | Expression::Call(..) => self.element_of_collection(&values).unwrap_or(Type::Variant),
            _ => return Err("ForAll cannot use this value".into()),
        };
        let length = match &values {
            Expression::Whole(variable) => self.length_of(variable.symbol),
            _ => 0,
        };
        let by_value = match &values {
            Expression::Variable(target) => target.is_by_value(),
            Expression::Element(variable, _) => variable.is_by_value(),
            _ => false,
        };
        let variable = match known {
            None => self.add_element((id, &name), (type_, length, by_value), late, offset)?,
            Some(known)
                if known.type_ == type_
                    && known.storage == Storage::Element(by_value)
                    && self.length_of(known.symbol) == length =>
            {
                known
            }
            _ => return Err(format!("{name} already stands for values of another type")),
        };
        self.remember(&name, Known::Element(variable, true));
        let place = self.end_of_head()?;
        let body = self.block(&End::ForAll)?;
        self.remember(&name, Known::Element(variable, false));
        self.position += 2;
        self.mark = place;
        Ok(StatementKind::ForAll(ForAll {
            variable,
            values,
            body,
        }))
    }

    /// The type of the objects in a collection of Notes.
    fn element_of_collection(&mut self, values: &Expression) -> Option<Type> {
        match self.type_of_object(values) {
            Ok(Type::Object(class)) => classes::class(class).element().map(Type::Object),
            _ => None,
        }
    }

    /// Adds the name of a `ForAll` with the place for the state of the loop.
    fn add_element(
        &mut self,
        (id, name): (u16, &str),
        (type_, length, by_value): (Type, u16, bool),
        late: usize,
        offset: u16,
    ) -> Result<Variable> {
        if builtins::is_function(name) {
            return Err(format!("{name} cannot be the name of ForAll yet"));
        }
        let flag = if by_value { BY_VALUE } else { 0 };
        let flags = self.local_flags();
        let current = self.current.as_ref().ok_or(NO_PROCEDURE)?;
        let place = Place::Locals(current.number);
        let fixed = if length > 0 { FIXED } else { 0 };
        self.script.late[late] = Late::Variable {
            kind: ELEMENT,
            place,
            flags,
            id,
            name: name.to_string(),
            rest: [type_.number() | flag | fixed, offset, length],
        };
        if matches!(type_, Type::Object(_) | Type::Own(_) | Type::Record(_)) {
            self.script.elements.push((late, type_));
        }
        if length > 0 {
            self.lengths.insert(Symbol::Late(late), length);
        }
        Ok(Variable {
            type_,
            shape: Shape::Single,
            storage: Storage::Element(by_value),
            symbol: Symbol::Late(late),
        })
    }

    fn read_redim(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let preserve = self.accept_word("PRESERVE");
        let mut resized = Vec::new();
        loop {
            resized.push(self.read_resize(preserve)?);
            if !self.accept(",") {
                return Ok(StatementKind::ReDim(resized));
            }
        }
    }

    fn read_resize(&mut self, preserve: bool) -> Result<Resize> {
        let (target, name, suffix) = match self.resized_member()? {
            Some(target) => (Some(target), String::new(), None),
            None => {
                let (name, suffix) = self.name()?;
                self.import(&name)?;
                self.script.names.add(&name);
                // Variables of a base class follow behind the bounds.
                match self.known(&name) {
                    Some(Known::Variable(variable)) if variable.storage == Storage::Library => {
                        let variable = *variable;
                        if let Shape::Array(index) = variable.shape {
                            let array = &self.arrays[index];
                            let is_open = array.is_dynamic && array.dimensions == 0;
                            // There is room for one dimension; more follow
                            // behind the bounds.
                            if is_open && self.count_bounds() == 1 {
                                self.check_dimensions(index, 1)?;
                            }
                        }
                        self.import_now(variable);
                    }
                    _ => {}
                }
                (None, name, suffix)
            }
        };
        let is_result = |current: &Current| {
            let variable = match &target {
                Some(target) => Some(target.variable.symbol),
                None => match self.known(&name) {
                    Some(Known::Variable(variable)) => Some(variable.symbol),
                    _ => None,
                },
            };
            let result = match current.known.get(&current.name) {
                Some(Known::Variable(result)) => Some(result.symbol),
                _ => None,
            };
            result.is_some() && variable == result
        };
        if self.current.as_ref().is_some_and(is_result) || self.is_use(&name, true) {
            return Err("the result of a function cannot be in ReDim".into());
        }
        self.expect("(")?;
        let mut bounds = Vec::new();
        self.in_bounds = true;
        loop {
            let last = self.expression()?;
            bounds.push(match self.accept_word("TO") {
                true => (last, self.expression()?),
                false => (Expression::Constant(Value::Integer(self.base)), last),
            });
            if !self.accept(",") {
                break;
            }
        }
        self.expect(")")?;
        self.in_bounds = false;
        if bounds.len() > MAX_DIMENSIONS {
            return Err("an array can only have 8 dimensions".into());
        }
        let has_type = self.peek_word() == Some("AS");
        let type_ = self.type_and_length(&name, suffix)?;
        let has_type = has_type || suffix.is_some();
        let variable = match (&target, self.known(&name)) {
            (Some(target), _) => target.variable,
            (_, known) => match known {
                Some(Known::Variable(variable)) => *variable,
                Some(_) => return Err(format!("{name} is not an array")),
                None if self.has_member(&name) && self.is_elsewhere(&name) => {
                    return Err(format!("{name} is used in front of its declaration"));
                }
                None => {
                    let flag = if suffix.is_some() { IMPLICIT } else { 0 };
                    let dimensions = Some((bounds.len(), flag));
                    let length = self.length;
                    let variable = self.add_array(&name, type_, Vec::new(), false, dimensions)?;
                    if suffix.is_some() {
                        self.signed.push(variable.symbol);
                    }
                    self.length = length;
                    variable
                }
            },
        };
        let type_ = has_type.then_some(type_);
        if target.is_none() && self.implied.contains(&variable.symbol) {
            return Err(format!("{name} is used in front of its declaration"));
        }
        let resized = self.check_resize((&name, suffix), variable, type_, bounds.len());
        if target.is_none() {
            self.import_now(variable);
        }
        self.length = 0;
        self.class_of(type_.unwrap_or(Type::Variant));
        resized?;
        Ok(Resize {
            variable: target.unwrap_or_else(|| variable.into()),
            preserve,
            bounds,
            type_,
        })
    }

    /// Notes declares a variable of a library that is in a `ReDim` in the same
    /// pass as those with a `Dim`.
    fn import_now(&mut self, variable: Variable) {
        let symbol = match variable.symbol {
            Symbol::Member(class, member) => self.class(class).members[member].symbol,
            symbol => Some(symbol),
        };
        if let Some(Symbol::Late(late)) = symbol {
            self.declare_now(late);
        }
    }

    /// Declares a name of a library or of the classes of Notes in front of what
    /// follows.
    fn declare_now(&mut self, late: usize) {
        let script = &mut self.script;
        let (names, declarations) = (&mut script.names, &mut script.declarations);
        let position = match &script.late[late] {
            Late::Import(name, dimensions) => {
                let libraries = &mut script.libraries;
                libraries.import(names, declarations, name, *dimensions)
            }
            Late::Constant(id, name, value) => {
                declarations.add_imported_constant(names, (*id, name), value)
            }
            Late::Linked(class, member, dimensions) => {
                let libraries = &mut script.libraries;
                libraries.import_member(names, declarations, (*class, *member), *dimensions)
            }
            _ => return,
        };
        script.late[late] = Late::Imported(position);
    }

    /// The number of dimensions in the parentheses that follow.
    fn count_bounds(&self) -> usize {
        let (mut depth, mut count) = (0, 1);
        for token in &self.tokens()[self.position..] {
            match token {
                Token::Symbol("(") => depth += 1,
                Token::Symbol(")") => depth -= 1,
                Token::Symbol(",") if depth == 1 => count += 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
        }
        count
    }

    fn check_resize(
        &mut self,
        (name, suffix): (&str, Option<Type>),
        variable: Variable,
        type_: Option<Type>,
        dimensions: usize,
    ) -> Result<()> {
        match variable.shape {
            Shape::Array(index) => {
                if !self.arrays[index].is_dynamic {
                    return Err(format!("the bounds of {name} cannot change"));
                }
                let length = self.length_of(variable.symbol);
                if type_.is_some_and(|type_| type_ != variable.type_ || length != self.length) {
                    return Err(format!("{name} is declared with another type"));
                }
                self.check_dimensions(index, dimensions)?;
            }
            Shape::Single if variable.type_ == Type::Variant && suffix.is_none() => {
                if variable.storage == Storage::Copy {
                    return Err("a parameter by value cannot become an array".into());
                }
            }
            _ => return Err(format!("{name} is not an array")),
        }
        Ok(())
    }

    fn read_while(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let condition = self.expression()?;
        let place = self.end_of_head()?;
        let body = self.block(&End::Wend)?;
        self.position += 1;
        self.mark = place;
        Ok(StatementKind::Do(Do {
            head: Some(Condition::While(condition)),
            body,
            tail: None,
        }))
    }

    fn read_do(&mut self) -> Result<StatementKind> {
        self.position += 1;
        let place = self.here();
        let head = self.condition()?;
        self.next_line()?;
        let mut body = self.block(&End::Loop)?;
        self.position += 1;
        body.end = self.here();
        let tail = self.condition()?;
        self.mark = Some(place);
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
        let place = self.end_of_head()?;
        if !self.at_end(&End::Select) {
            return Err("a statement in front of the first Case is not valid".into());
        }
        let mut cases = Vec::new();
        let mut otherwise = None;
        while self.word()? == "CASE" {
            let mut line = self.lines[self.line].place;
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
            if self.is_short {
                line = self.here();
            }
            self.next_line()?;
            cases.push((line, conditions, self.block(&End::Select)?.statements));
        }
        self.position += 1;
        self.mark = place;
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
        let file = match self.peek() {
            Some(Token::Symbol("#")) => {
                let number = self.file_number(true)?;
                self.expect(",")?;
                Some(number)
            }
            _ => None,
        };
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
                _ if self.accept_word("SPC") => {
                    self.expect("(")?;
                    items.push(PrintItem::Spaces(self.expression()?));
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
        Ok(StatementKind::Print(file, items, open))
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
        let expression = self.whole(|parser| parser.binary(0))?;
        self.nesting -= 1;
        Ok(expression)
    }

    /// Reads an expression or a part of one, and counts its operators and
    /// members from the beginning if it is not in another one.
    fn whole(&mut self, read: impl FnOnce(&mut Self) -> Result<Expression>) -> Result<Expression> {
        if self.in_expression {
            return read(self);
        }
        self.in_expression = true;
        self.steps = 0;
        let expression = read(self);
        self.in_expression = false;
        expression
    }

    /// Counts an operator or a member.
    fn step(&mut self) -> Result<()> {
        self.steps += 1;
        match self.steps <= MAX_STEPS {
            true => Ok(()),
            false => Err("this expression is too long".into()),
        }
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
        loop {
            if level == 6 && self.accept_word("ISA") {
                self.step()?;
                let class = self.binary(level + 1)?;
                left = Expression::IsA(Box::new(left), Box::new(class));
                continue;
            }
            let Some(operator) = self.operator(level) else {
                break;
            };
            self.position += 1;
            self.step()?;
            let right = self.binary(level + 1)?;
            count += 1;
            if count > MAX_OPERATORS {
                return Err("this expression is too long".into());
            }
            left = Expression::Binary(Box::new(Binary::new(operator, left, right)));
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
        // This is so for all that is in the arguments, too.
        let is_me = self.is_from_me || self.peek_word() == Some("ME");
        let before = std::mem::replace(&mut self.is_from_me, is_me);
        let operand = self.whole(Self::read_operand);
        self.is_from_me = before;
        operand
    }

    fn read_operand(&mut self) -> Result<Expression> {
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
            Token::Symbol(".") => {
                self.position -= 1;
                let object = self.withs.last().ok_or("'.' is only valid here in With")?;
                return self.members(Expression::Variable((*object).into()), object.type_);
            }
            Token::Symbol(symbol) => return Err(format!("'{symbol}' is not expected here")),
            Token::Word(word, suffix) => (word, suffix),
        };
        match word.as_str() {
            "TRUE" if suffix.is_none() => return Ok(Expression::Constant(Value::Boolean(true))),
            "FALSE" if suffix.is_none() => return Ok(Expression::Constant(Value::Boolean(false))),
            "NOTHING" if suffix.is_none() => return Ok(Expression::Nothing),
            "PI" if suffix.is_none() => {
                return Ok(Expression::Constant(Value::Double(std::f64::consts::PI)))
            }
            "NULL" if suffix.is_none() => return Ok(Expression::Constant(Value::Null)),
            "ME" if suffix.is_none() => {
                let class = self.current.as_ref().and_then(|current| current.class);
                let class = class.ok_or(NO_CLASS)?;
                return self.members(Expression::Me(class), Type::Own(class));
            }
            _ => {}
        }
        if let Some(base) = self.named_class(&word, self.position) {
            self.position += 2;
            let (object, type_) = self.own_member(Owner::Base, base)?;
            return match type_ {
                Some(type_) => self.members(object, type_),
                None => Ok(object),
            };
        }
        if self.is_use(&word, self.peek() == Some(&Token::Symbol("("))) {
            self.position -= 1;
            let class = self.current.as_ref().and_then(|current| current.class);
            let (object, type_) = self.own_member(Owner::Me, class.ok_or(NO_CLASS)?)?;
            return match type_ {
                Some(type_) => self.members(object, type_),
                None => Ok(object),
            };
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
        match word.as_str() {
            "ISELEMENT" => {
                if std::mem::replace(&mut self.in_is_element, true) {
                    return Err("IsElement cannot stand in another one".into());
                }
                self.expect("(")?;
                let element = self.operand()?;
                self.expect(")")?;
                self.in_is_element = false;
                let is_element = match &element {
                    Expression::Variable(target) => {
                        target.shape == Shape::List && !target.indexes.is_empty()
                    }
                    Expression::Element(..) => true,
                    Expression::Item(item) => item.is_indexed,
                    _ => false,
                };
                return match is_element {
                    true => Ok(Expression::IsElement(Box::new(element))),
                    false => Err("IsElement needs an element of a list".into()),
                };
            }
            "LISTTAG" => {
                if suffix.is_some() {
                    return Err("ListTag has no type".into());
                }
                self.expect("(")?;
                let (name, suffix) = self.name()?;
                self.expect(")")?;
                return match self.known(&name) {
                    Some(Known::Element(variable, true)) if suffix.is_none() => {
                        Ok(Expression::ListTag(*variable))
                    }
                    _ => Err("ListTag needs the name of a ForAll".into()),
                };
            }
            "EVALUATE" | "EXECUTE" => {
                if suffix.is_some() {
                    return Err(format!("{word} has no type"));
                }
                self.expect("(")?;
                let result = self.run(word == "EVALUATE")?;
                self.expect(")")?;
                return Ok(result);
            }
            _ => {}
        }
        if RESERVED.contains(&word.as_str()) {
            return Err(format!("{word} cannot be compiled here yet"));
        }
        self.import(&word)?;
        let open = self.peek() == Some(&Token::Symbol("("));
        if let Some(returned) = self.procedure(&word) {
            let own = self.current.as_ref().filter(|c| c.name == word);
            // In a property, its name always stands for the value.
            let is_value = own.is_some_and(|c| {
                c.class.is_none() && matches!(c.kind, Procedural::Get | Procedural::Set)
            });
            if own.is_none() || open && !is_value || self.is_behind_call(&word) {
                if let Returned::Nothing = returned {
                    return Err(format!("{word} has no value"));
                }
                self.script.names.add(&word);
                let can_miss = external::Runtime::find(&word).is_some();
                // The parentheses can also be those of an index.
                let is_part = self.peek_next() != Some(&Token::Symbol(")"))
                    && self
                        .properties
                        .get(&word)
                        .is_some_and(|p| !p.has_parameters);
                let arguments = match !is_part && self.accept("(") {
                    true => self.any_arguments(")", can_miss)?,
                    false => Vec::new(),
                };
                if is_part && open && !matches!(returned, Returned::Value(Type::Variant)) {
                    return Err(format!("{word} has no parameters"));
                }
                let call = Expression::Call(word, arguments);
                let indexed = self.peek() == Some(&Token::Symbol("("));
                if self.peek() != Some(&Token::Symbol(".")) && !indexed {
                    return Ok(call);
                }
                self.check_order(&call)?;
                return match returned {
                    Returned::Value(type_) => self.members(call, type_),
                    _ => Err("the type of this function is not known".into()),
                };
            }
        }
        if let Some(Known::Variable(variable)) = self.known(&word) {
            let variable = *variable;
            if variable.shape != Shape::Single {
                if suffix.is_none() && self.signed.contains(&variable.symbol) {
                    return Err(no_sign(&word));
                }
                if suffix.is_some_and(|suffix| suffix != variable.type_) {
                    return Err(format!("{word} is declared with another type"));
                }
                let has_indexes = self.bounds_at != Some(self.position) && self.accept("(");
                let indexes = match has_indexes {
                    true => self.arguments(")")?,
                    false => Vec::new(),
                };
                if indexes.is_empty() {
                    if has_indexes && self.in_bounds {
                        return Err(format!("{word}() cannot be used in ReDim"));
                    }
                    return Ok(Expression::Whole(variable.into()));
                }
                match variable.shape {
                    Shape::Array(index) => self.check_dimensions(index, indexes.len())?,
                    _ if indexes.len() > 1 => return Err("a list has one index".into()),
                    _ => {}
                }
                let target = Target {
                    owner: None,
                    variable,
                    indexes,
                };
                return self.members(Expression::Variable(target), variable.type_);
            }
            let member = self.peek() == Some(&Token::Symbol("."));
            if member || open && variable.type_ == Type::Variant {
                if suffix.is_some() {
                    return Err(format!("{word} cannot be compiled in this form yet"));
                }
                return self.members(Expression::Variable(variable.into()), variable.type_);
            }
        }
        if let Some(Known::Element(variable, true)) = self.known(&word) {
            if suffix.is_some() {
                return Err(format!("{word} cannot be compiled in this form yet"));
            }
            let variable = *variable;
            return self.members(Expression::Variable(variable.into()), variable.type_);
        }
        if open {
            return Err(format!("{word} cannot be called or indexed yet"));
        }
        if let Some(Known::Constant(value, position)) = self.known(&word) {
            return Ok(Expression::Named(value.clone(), *position));
        }
        let has_member = self.known(&word).is_none() && self.peek() == Some(&Token::Symbol("."));
        let variable = self.variable(&word, suffix, false)?;
        let object = Expression::Variable(variable.into());
        match has_member {
            true => self.members(object, variable.type_),
            false => Ok(object),
        }
    }

    /// The arguments of `Evaluate` or `Execute`.
    fn run(&mut self, is_formula: bool) -> Result<Expression> {
        let text = self.position;
        let script = self.expression()?;
        if !is_formula {
            return Ok(Expression::Execute(Box::new(script)));
        }
        let document = match self.accept(",") {
            true => Some(self.expression()?),
            false => None,
        };
        // Notes only compiles a text that stands there alone.
        let formula = match &script {
            Expression::Constant(Value::String(formula))
                if matches!(self.tokens()[text], Token::Text(_)) =>
            {
                let compiled = (self.formula)(formula);
                let error = |error| format!("the formula has an error: {error}");
                Formula::Compiled(compiled.map_err(error)?)
            }
            _ => Formula::Text(script),
        };
        Ok(Expression::Evaluate(Box::new(Evaluate {
            formula,
            document,
        })))
    }

    fn builtin(&mut self, name: &str, suffix: Option<Type>) -> Result<Expression> {
        let mut arguments = Vec::new();
        if self.accept("(") && !self.accept(")") {
            loop {
                // Only these functions allow the sign.
                if arguments.len() == 1 && matches!(name, "INPUT" | "INPUTB" | "INPUTBP") {
                    self.accept("#");
                }
                arguments.push(match self.peek() {
                    Some(Token::Symbol("," | ")")) => None,
                    _ => Some(self.expression()?),
                });
                if !self.accept(",") {
                    break;
                }
            }
            self.expect(")")?;
            if let Some(None) = arguments.last() {
                return Err("an argument is missing in front of ')'".into());
            }
        }
        // The position to start at comes first, but only if it is there.
        if name.starts_with("INSTR") && arguments.len() == 2 {
            arguments.insert(0, None);
        }
        if matches!(name, "INSTRB" | "INSTRBP") && arguments.len() > 3 {
            return Err(format!("{name} has too many arguments"));
        }
        let function = builtins::find(name, arguments.len())
            .ok_or_else(|| format!("{name} cannot be compiled here yet"))?;
        let result = match (function.returns, suffix) {
            (Returns::Text, Some(Type::String)) => Some(Type::String),
            (Returns::Text, None) => Some(Type::Variant),
            (Returns::Is(type_), None) => Some(type_),
            (Returns::SameNumber, None) => None,
            _ => return Err(format!("{name} cannot be compiled in this form yet")),
        };
        if arguments.len() > function.arguments.len() {
            return Err(format!("{name} has too many arguments"));
        }
        let comparison = self.script.declarations.comparison;
        // Only this function tells the machine to compare the bytes.
        let is_known = comparison != BINARY || function.instructions == STRCOMP;
        let place = |argument: &(_, _)| argument.1 == builtins::COMPARISON;
        if let (Some(place), true) = (function.arguments.iter().position(place), is_known) {
            if arguments.len() <= place {
                arguments.resize_with(place + 1, || None);
            }
            if comparison != 0 {
                arguments[place].get_or_insert(Expression::Implied(comparison));
            }
        }
        let value = Expression::Builtin(function, arguments, result);
        // This shows what cannot be calculated.
        fold(&value)?;
        Ok(value)
    }

    fn known(&self, name: &str) -> Option<&Known> {
        self.current
            .as_ref()
            .and_then(|current| {
                let known = current.known.get(name);
                // The result of a method with such a name needs `Me`.
                let is_word = current.class.is_some()
                    && current.name == name
                    && (builtins::is_statement_or_function(name) || RESERVED.contains(&name));
                let known = known.filter(|_| !is_word);
                known.or_else(|| self.field(current.class?, name))
            })
            .or_else(|| self.module.get(name))
    }

    /// What a procedure returns, unless a variable of this one hides its name.
    fn procedure(&self, name: &str) -> Option<Returned> {
        let is_hidden = self.current.as_ref().is_some_and(|current| {
            let is_result = current.name == name && current.kind != Procedural::Sub;
            current.known.contains_key(name) && !is_result
        });
        self.procedures.get(name).filter(|_| !is_hidden).copied()
    }

    /// The variable with the name. Without `Option Declare`, it is created.
    fn variable(&mut self, name: &str, suffix: Option<Type>, target: bool) -> Result<Variable> {
        match self.known(name) {
            Some(Known::Element(..)) if suffix.is_some() => {
                Err(format!("{name} is the name of a ForAll and has no type"))
            }
            Some(Known::Element(_, false)) => Err(format!("{name} is the name of a ForAll")),
            Some(Known::Variable(variable)) if variable.shape != Shape::Single => {
                Err(format!("{name} is an array or a list"))
            }
            Some(Known::Variable(variable) | Known::Element(variable, true)) => match suffix {
                Some(type_) if type_ != variable.type_ => {
                    Err(format!("{name} is declared with another type"))
                }
                None if self.signed.contains(&variable.symbol) => Err(no_sign(name)),
                _ => Ok(*variable),
            },
            Some(Known::Constant(..)) => Err(format!("{name} is a constant")),
            None if builtins::is_function(name) || self.procedures.contains_key(name) => {
                Err(format!("{name} cannot be compiled here yet"))
            }
            None if self.has_member(name) => {
                Err(format!("{name} is used in front of its declaration"))
            }
            None if external::Runtime::find(name).is_some() => Err(format!("{name} is a function")),
            None if self.must_declare => Err(format!("{name} is not declared")),
            // A function that is not supported would look the same.
            None if !target && (words::is_reserved(name) || words::is_function(name)) => {
                Err(format!("{name} cannot be compiled here yet"))
            }
            None => {
                let flag = if suffix.is_some() { IMPLICIT } else { 0 };
                let type_ = suffix.unwrap_or_else(|| self.default_type(name));
                let variable = self.add_variable(name, type_, Shape::Single, false, Some(flag))?;
                self.implied.push(variable.symbol);
                if suffix.is_some() {
                    self.signed.push(variable.symbol);
                }
                self.undeclared.insert(name.to_string());
                Ok(variable)
            }
        }
    }

    fn tokens(&self) -> &'a [Token] {
        self.lines
            .get(self.line)
            .map_or(&[], |line| &line.tokens[..])
    }

    fn peek(&self) -> Option<&'a Token> {
        if self.end_at == Some(self.position) {
            return None;
        }
        self.tokens().get(self.position)
    }

    fn peek_next(&self) -> Option<&'a Token> {
        self.tokens().get(self.position + 1)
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
            None if self.is_short => return Err("the end of a block is missing".into()),
            None => {}
            Some(Token::Symbol(":")) if self.is_short => {
                while self.accept(":") {}
                return Ok(());
            }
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

/// The type that a statement such as `DefInt` gives to names.
fn default_statement(word: &str) -> Option<Type> {
    Some(match word {
        "DEFBOOL" => Type::Boolean,
        "DEFBYTE" => Type::Byte,
        "DEFCUR" => Type::Currency,
        "DEFDBL" => Type::Double,
        "DEFINT" => Type::Integer,
        "DEFLNG" => Type::Long,
        "DEFSNG" => Type::Single,
        "DEFSTR" => Type::String,
        "DEFVAR" => Type::Variant,
        _ => return None,
    })
}

fn no_sign(name: &str) -> String {
    format!("{name} needs the sign of its type, as it has no declaration")
}

/// Whether a word of the language cannot be a label.
pub fn is_reserved(name: &str) -> bool {
    const STATEMENTS: [&str; 3] = ["DOEVENTS", "MSGBOX", "MESSAGEBOX"];
    RESERVED.contains(&name) || STATEMENTS.contains(&name) || builtins::is_function(name)
}

/// The name of the class or `Type` that begins in a line, and whether it is a
/// class.
fn class_line(tokens: &[Token]) -> Option<(&str, bool)> {
    let tokens = match tokens {
        [Token::Word(word, _), rest @ ..] if word == "PUBLIC" || word == "PRIVATE" => rest,
        _ => tokens,
    };
    match tokens {
        [Token::Word(word, None), Token::Word(name, None), ..] if word == "CLASS" => {
            Some((name, true))
        }
        [Token::Word(word, None), Token::Word(name, None)] if word == "TYPE" => Some((name, false)),
        _ => None,
    }
}

fn ends_class(tokens: &[Token]) -> bool {
    matches!(tokens, [Token::Word(end, _), Token::Word(what, _), ..]
        if end == "END" && matches!(what.as_str(), "CLASS" | "TYPE"))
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
        Expression::Constant(value) => Some(value.clone()),
        Expression::Named(value, _) => Some(value.marked()),
        Expression::Group(inner) => fold(inner)?,
        Expression::Binary(binary) if binary.is_variable.get() => None,
        Expression::Binary(binary) => {
            let value = match (fold(&binary.left)?, fold(&binary.right)?) {
                (Some(left), Some(right)) => binary.operator.fold(&left, &right)?,
                _ => None,
            };
            binary.is_variable.set(value.is_none());
            value
        }
        Expression::Builtin(function, arguments, type_) => call(function, arguments, *type_)?,
        // The value below is only calculated once, as this can be there many
        // times in a row.
        Expression::Negate(inner) => match fold(inner)? {
            Some(Value::Null) => Some(Value::Null),
            Some(value) => Some(negate(&value)?),
            None => None,
        },
        Expression::Not(inner) => match fold(inner)? {
            Some(Value::Null) => Some(Value::Null),
            Some(Value::Integer(value)) => Some(Value::Integer(!value)),
            Some(Value::Long(value)) => Some(Value::Long(!value)),
            Some(Value::Boolean(value)) => Some(Value::Boolean(!value)),
            Some(Value::Compared(value)) => Some(Value::Compared(!value)),
            Some(Value::Marked(value)) => {
                let type_ = value.type_();
                fold(&Expression::Not(Box::new(Expression::Constant(*value))))?.map(|value| {
                    match value.type_() == type_ {
                        true => value.into_marked(),
                        false => value,
                    }
                })
            }
            Some(Value::Variant(value)) => {
                fold(&Expression::Not(Box::new(Expression::Constant(*value))))?
                    .map(Value::into_variant)
            }
            Some(value @ Value::Double(_)) => match value.convert(Type::Long)? {
                Value::Long(value) => Some(Value::Long(!value)),
                _ => None,
            },
            Some(_) => return Err("this constant cannot be compiled yet".into()),
            None => None,
        },
        Expression::Variable(_)
        | Expression::Convert(..)
        | Expression::Evaluate(_)
        | Expression::Execute(_)
        | Expression::Implied(_)
        | Expression::Missing
        | Expression::Nothing
        | Expression::Member(_)
        | Expression::Item(_)
        | Expression::Element(..)
        | Expression::Indexed(..)
        | Expression::Is(..)
        | Expression::IsA(..)
        | Expression::New(..)
        | Expression::Bind(..)
        | Expression::Whole(_)
        | Expression::IsElement(_)
        | Expression::ListTag(_)
        | Expression::Me(_)
        | Expression::Use(_)
        | Expression::Call(..) => None,
    })
}

pub fn negate(value: &Value) -> Result<Value> {
    let number = match value {
        Value::Variant(value) => return Ok(negate(value)?.into_variant()),
        Value::Marked(value) => return Ok(negate(value)?.into_marked()),
        Value::Integer(value) => {
            // `&H8000` cannot be negated, but `-32768` is a `Long` and can.
            let value = value.checked_neg();
            return Ok(Value::Integer(
                value.ok_or("the constant is too large for the type")?,
            ));
        }
        Value::Long(value) => f64::from(*value),
        Value::Double(value) => return Ok(Value::Double(0.0 - value)),
        Value::Single(value) => return Ok(Value::Single(0.0 - value)),
        Value::Currency(value) => return Ok(Value::Currency(0 - value)),
        Value::Boolean(value) => return Ok(Value::Integer(i16::from(*value))),
        Value::String(_) => match value.convert(Type::Double)? {
            Value::Double(value) => return Ok(Value::Double(0.0 - value)),
            _ => return Err("this text cannot be negated".into()),
        },
        _ => return Err("this constant cannot be negated yet".into()),
    };
    Ok(Value::Double(-number).convert(Type::Long)?)
}

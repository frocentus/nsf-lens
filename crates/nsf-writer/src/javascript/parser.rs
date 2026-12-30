//! Reads a script to its end or to the first mistake.
//!
//! Nothing is built from it, as only mistakes are looked for. For the browser it
//! is the language of today, which includes that of the Notes client; for the
//! server that of the engine in Notes 14.5, which does not know `let` and others.

use std::ops::Range;

use super::lexer::{Kind, Lexer, Token};
use super::Dialect;

/// Why reading ended early.
pub(super) enum Stop {
    /// A mistake, with its place in characters.
    Mistake(Range<usize>, String),
    /// The script is too deep to be read, which is no mistake.
    TooDeep,
}

impl Stop {
    pub fn mistake(self) -> Option<(Range<usize>, String)> {
        match self {
            Self::Mistake(place, message) => Some((place, message)),
            Self::TooDeep => None,
        }
    }
}

pub(super) type Read<T> = Result<T, Stop>;

pub(super) fn fail(place: Range<usize>, message: &str) -> Stop {
    Stop::Mistake(place, message.to_owned())
}

/// Parentheses, blocks and functions in each other. More need too much memory.
const DEEPEST: usize = 200;

/// Words that are never a name.
const RESERVED: [&str; 36] = [
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
];
/// Those that the engine on the server reserves in addition. It accepts none of
/// them behind a point, either.
const RESERVED_ON_SERVER: [&str; 23] = [
    "abstract",
    "boolean",
    "byte",
    "char",
    "double",
    "final",
    "float",
    "goto",
    "implements",
    "int",
    "interface",
    "long",
    "native",
    "package",
    "private",
    "protected",
    "public",
    "short",
    "static",
    "synchronized",
    "throws",
    "transient",
    "volatile",
];

/// Those of them that are types, which the engine takes as a value as well.
const TYPES_ON_SERVER: [&str; 8] = [
    "boolean", "byte", "char", "double", "float", "int", "long", "short",
];

/// Operators with two sides, and how strongly they bind.
const OPERATORS: [(&str, u8); 25] = [
    ("??", 1),
    ("||", 1),
    ("&&", 2),
    ("|", 3),
    ("^", 4),
    ("&", 5),
    ("==", 6),
    ("!=", 6),
    ("===", 6),
    ("!==", 6),
    ("<", 7),
    (">", 7),
    ("<=", 7),
    (">=", 7),
    ("instanceof", 7),
    ("in", 7),
    ("<<", 8),
    (">>", 8),
    (">>>", 8),
    ("+", 9),
    ("-", 9),
    ("*", 10),
    ("/", 10),
    ("%", 10),
    ("**", 11),
];
const POWER: u8 = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Name,
    Member,
    Call,
    Array,
    Object,
    /// `a = b`, which can be a name with a default value.
    Assignment,
    /// A function with an arrow. Nothing can follow it.
    Arrow,
    /// An operator in front, which cannot have `**` behind it.
    Prefixed,
    Other,
}

/// What was read, and what it can be used for.
#[derive(Debug, Clone, Copy)]
struct Value {
    shape: Shape,
    start: usize,
    end: usize,
    /// It can stand in front of `=`.
    is_target: bool,
    /// It can be a parameter.
    is_parameter: bool,
    /// The place of `=` in `{ a = 1 }`, which is only right in a target.
    default_at: Option<usize>,
}

/// What surrounds a statement.
#[derive(Debug, Clone, Default)]
struct Place {
    is_function: bool,
    is_async: bool,
    is_generator: bool,
    loops: usize,
    switches: usize,
    /// The names in front of statements, and whether they are loops.
    labels: Vec<String>,
}

pub(super) struct Parser {
    lexer: Lexer,
    token: Token,
    /// Where the token before ends.
    before: usize,
    dialect: Dialect,
    place: Place,
    /// `in` belongs to the head of a loop.
    is_loop_head: bool,
    depth: usize,
}

impl Parser {
    pub fn new(source: &str, dialect: Dialect, is_function: bool) -> Read<Self> {
        let mut lexer = Lexer::new(source, dialect);
        let token = lexer.next()?;
        let place = Place {
            is_function,
            ..Place::default()
        };
        Ok(Self {
            lexer,
            token,
            before: 0,
            dialect,
            place,
            is_loop_head: false,
            depth: 0,
        })
    }

    /// Lets `await` stand outside of functions.
    pub fn allow_await(&mut self) {
        self.place.is_async = true;
    }

    /// Whether a part outside of texts is calculated later.
    pub fn is_computed(&self) -> bool {
        self.lexer.is_computed
    }

    /// Reads all of it.
    pub fn program(&mut self) -> Read<()> {
        while self.token.kind != Kind::End {
            self.statement(false)?;
        }
        Ok(())
    }

    /// Reads up to a brace that was not opened, and returns its place.
    pub fn until_brace(&mut self) -> Read<usize> {
        while !self.sees("}") {
            if self.token.kind == Kind::End {
                return Err(self.unexpected());
            }
            self.statement(false)?;
        }
        Ok(self.token.start)
    }

    fn is_server(&self) -> bool {
        self.dialect == Dialect::Server
    }

    // Tokens

    fn text_of(&self, token: &Token) -> String {
        self.lexer.text[token.start..token.end].iter().collect()
    }

    fn advance(&mut self) -> Read<()> {
        self.before = self.token.end;
        self.token = self.lexer.next()?;
        Ok(())
    }

    fn is_text(&self, text: &str) -> bool {
        let token = &self.lexer.text[self.token.start..self.token.end];
        token.len() == text.len() && token.iter().copied().eq(text.chars())
    }

    /// Whether the token is this sign or word.
    fn sees(&self, text: &str) -> bool {
        matches!(self.token.kind, Kind::Sign | Kind::Word) && self.is_text(text)
    }

    fn take(&mut self, text: &str) -> Read<bool> {
        let is_there = self.sees(text);
        if is_there {
            self.advance()?;
        }
        Ok(is_there)
    }

    fn expect(&mut self, text: &str) -> Read<()> {
        match self.take(text)? {
            true => Ok(()),
            false => Err(self.missing(&format!("'{text}'"))),
        }
    }

    /// The place of the token, or of the last character of the script.
    fn here(&self) -> Range<usize> {
        match self.token.kind {
            Kind::End => self.before.saturating_sub(1)..self.before,
            _ => self.token.start..self.token.end,
        }
    }

    fn missing(&self, wanted: &str) -> Stop {
        fail(self.here(), &format!("{wanted} is expected here"))
    }

    fn unexpected(&self) -> Stop {
        match self.token.kind {
            Kind::End => fail(self.here(), "the script ends too early"),
            _ => {
                let text = self.text_of(&self.token);
                let short: String = text.chars().take(30).collect();
                let dots = if short.len() < text.len() { "…" } else { "" };
                fail(self.here(), &format!("{short}{dots} is not possible here"))
            }
        }
    }

    /// The token after this one, without moving on.
    fn next_token(&mut self) -> Option<Token> {
        let (at, is_computed) = (self.lexer.at, self.lexer.is_computed);
        let next = self.lexer.next().ok();
        self.lexer.at = at;
        self.lexer.is_computed = is_computed;
        next
    }

    fn next_is(&mut self, texts: &[&str]) -> bool {
        self.next_token().is_some_and(|t| {
            let is_fit = matches!(t.kind, Kind::Sign | Kind::Word);
            is_fit && texts.contains(&self.text_of(&t).as_str())
        })
    }

    /// Whether a name follows this token in the same line.
    fn name_follows(&mut self) -> bool {
        let next = self.next_token();
        next.is_some_and(|t| t.kind == Kind::Word && !t.is_first && !self.is_reserved(&t))
    }

    fn is_reserved(&self, token: &Token) -> bool {
        let text = &self.lexer.text[token.start..token.end];
        // The longest word has 12 letters.
        if text.len() > 12 {
            return false;
        }
        let text: String = text.iter().collect();
        match text.as_str() {
            "await" => self.place.is_async,
            "yield" => self.place.is_generator,
            text => {
                RESERVED.contains(&text) || self.is_server() && RESERVED_ON_SERVER.contains(&text)
            }
        }
    }

    fn sees_name(&self) -> bool {
        self.token.kind == Kind::Word && !self.is_reserved(&self.token)
    }

    fn name(&mut self) -> Read<()> {
        match (self.sees_name(), self.token.kind) {
            (true, _) => self.advance(),
            (false, Kind::Word) => {
                let message = format!("{} cannot be a name", self.text_of(&self.token));
                Err(fail(self.here(), &message))
            }
            _ => Err(self.missing("a name")),
        }
    }

    /// A statement can end with its line.
    fn end_statement(&mut self) -> Read<()> {
        if self.take(";")? || self.can_end() {
            return Ok(());
        }
        match self.sees(")") || self.sees("]") {
            true => Err(self.unexpected()),
            false => Err(self.missing("';' or an operator")),
        }
    }

    fn can_end(&self) -> bool {
        self.sees("}") || self.token.kind == Kind::End || self.token.is_first
    }

    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(Stop::TooDeep);
        }
        let result = read(self);
        self.depth -= 1;
        result
    }

    // Statements

    /// `is_single` for the statement of an `if` or a loop.
    fn statement(&mut self, is_single: bool) -> Read<()> {
        self.deeper(|p| p.any_statement(is_single))
    }

    fn any_statement(&mut self, is_single: bool) -> Read<()> {
        if self.token.kind != Kind::Word {
            return match () {
                () if self.sees("{") => self.block(),
                () if self.sees(";") => self.advance(),
                () => self.expression_statement(),
            };
        }
        let word = self.text_of(&self.token);
        match word.as_str() {
            "var" => {
                self.advance()?;
                self.declarations(false)?;
                self.end_statement()
            }
            "function" => self.function(true),
            "if" => self.conditions(),
            "for" => self.for_loop(),
            "while" => {
                self.advance()?;
                self.condition()?;
                self.body()
            }
            "do" => {
                self.advance()?;
                self.body()?;
                self.expect("while")?;
                self.condition()?;
                match self.is_server() {
                    true => self.end_statement(),
                    // Here, the semicolon can always be left out.
                    false => self.take(";").map(|_| ()),
                }
            }
            "break" | "continue" => self.jump(word == "break"),
            "return" => {
                if !self.place.is_function && !self.is_server() {
                    return Err(fail(self.here(), "return is only possible in a function"));
                }
                self.advance()?;
                if !self.sees(";") && !self.can_end() {
                    self.expression()?;
                }
                self.end_statement()
            }
            "throw" => {
                self.advance()?;
                if self.token.is_first && !self.is_server() {
                    return Err(fail(self.here(), "this has to be in the line of throw"));
                }
                self.expression()?;
                match self.is_server() {
                    // Here, the semicolon can always be left out.
                    true => self.take(";").map(|_| ()),
                    false => self.end_statement(),
                }
            }
            "with" => {
                self.advance()?;
                self.condition()?;
                self.statement(true)
            }
            "switch" => self.switch(),
            "try" => self.try_block(),
            "debugger" => {
                self.advance()?;
                self.end_statement()
            }
            _ if self.is_server() => self.server_statement(&word),
            _ => self.browser_statement(&word, is_single),
        }
    }

    fn expression_statement(&mut self) -> Read<()> {
        self.expression()?;
        self.end_statement()
    }

    fn labelled_or_expression(&mut self) -> Read<()> {
        if !self.sees_name() || !self.next_is(&[":"]) {
            return self.expression_statement();
        }
        let name = self.text_of(&self.token);
        self.advance()?;
        self.advance()?;
        self.place.labels.push(name);
        let result = self.statement(true);
        self.place.labels.pop();
        result
    }

    /// What only the server knows.
    fn server_statement(&mut self, word: &str) -> Read<()> {
        match word {
            "import" => {
                self.advance()?;
                self.name()?;
                while self.take(".")? {
                    self.name()?;
                }
                self.end_statement()
            }
            "synchronized" => {
                self.advance()?;
                self.condition()?;
                self.block()
            }
            // It measures the time of a block.
            "__profile" if self.next_is(&["("]) => {
                self.advance()?;
                self.arguments()?;
                match self.sees("{") {
                    true => self.block(),
                    false => self.end_statement(),
                }
            }
            "let" | "const" | "class" => {
                let next = self.next_token();
                match next.is_some_and(|t| t.kind == Kind::Word && !t.is_first) {
                    true => {
                        let message = format!("server JavaScript does not know {word}");
                        Err(fail(self.here(), &message))
                    }
                    false => self.labelled_or_expression(),
                }
            }
            _ => self.labelled_or_expression(),
        }
    }

    /// What only the browser knows.
    fn browser_statement(&mut self, word: &str, is_single: bool) -> Read<()> {
        let is_declaration = match word {
            "const" | "class" => true,
            "let" => {
                self.name_follows()
                    || self.next_is(&["["])
                    || !is_single && (self.next_is(&["{"]) || self.next_token_is_name())
            }
            "using" => self.name_follows() && !self.next_is(&["of", "in"]),
            _ => false,
        };
        if is_declaration && is_single {
            return Err(fail(
                self.here(),
                &format!("{word} is only possible in a block"),
            ));
        }
        match word {
            "class" => self.class(true),
            "const" => {
                self.advance()?;
                self.declarations(true)?;
                self.end_statement()
            }
            "let" | "using" if is_declaration => {
                self.advance()?;
                self.declarations(false)?;
                self.end_statement()
            }
            "async" if self.function_follows() => self.function(true),
            "await" if self.place.is_async && self.next_is(&["using"]) => {
                self.advance()?;
                self.browser_statement("using", is_single)
            }
            "import" if !self.next_is(&["(", "."]) => self.import(),
            "export" => self.export(),
            _ => self.labelled_or_expression(),
        }
    }

    fn next_token_is_name(&mut self) -> bool {
        let next = self.next_token();
        next.is_some_and(|t| t.kind == Kind::Word && !self.is_reserved(&t))
    }

    fn function_follows(&mut self) -> bool {
        let next = self.next_token();
        next.is_some_and(|t| !t.is_first) && self.next_is(&["function"])
    }

    fn block(&mut self) -> Read<()> {
        let start = self.token.start;
        self.expect("{")?;
        while !self.sees("}") {
            if self.token.kind == Kind::End {
                return Err(self.not_closed(start));
            }
            self.statement(false)?;
        }
        self.advance()
    }

    /// The end of the script says little about the place of the mistake.
    fn not_closed(&self, start: usize) -> Stop {
        let sign = self.lexer.text[start];
        let message = format!("this {sign} is never closed");
        fail(start..start + 1, &message)
    }

    /// An expression in parentheses.
    fn condition(&mut self) -> Read<()> {
        let start = self.token.start;
        self.expect("(")?;
        self.with_in(|p| p.expression())?;
        self.close(start, ")")
    }

    fn close(&mut self, start: usize, sign: &str) -> Read<()> {
        match self.token.kind {
            Kind::End => Err(self.not_closed(start)),
            _ if self.sees(sign) => self.advance(),
            _ => Err(self.missing(&format!("'{sign}' or an operator"))),
        }
    }

    fn body(&mut self) -> Read<()> {
        self.place.loops += 1;
        let result = self.statement(true);
        self.place.loops -= 1;
        result
    }

    /// `if` with all of its `else if`, which can be many.
    fn conditions(&mut self) -> Read<()> {
        loop {
            self.expect("if")?;
            self.condition()?;
            self.statement(true)?;
            if !self.take("else")? {
                return Ok(());
            }
            if !self.sees("if") {
                return self.statement(true);
            }
        }
    }

    fn for_loop(&mut self) -> Read<()> {
        self.advance()?;
        let is_await = self.place.is_async && self.take("await")?;
        let start = self.token.start;
        self.expect("(")?;
        self.is_loop_head = true;
        let kind = self.first_part();
        self.is_loop_head = false;
        let is_target = kind?;
        let is_of = !self.is_server() && self.sees("of");
        if is_target && (is_of || !is_await && self.sees("in")) {
            self.advance()?;
            match is_of {
                true => self.assignment_value()?,
                false => self.expression()?,
            }
            self.close(start, ")")?;
            return self.body();
        }
        self.expect(";")?;
        if !self.sees(";") {
            self.expression()?;
        }
        self.expect(";")?;
        if !self.sees(")") {
            self.expression()?;
        }
        self.close(start, ")")?;
        self.body()
    }

    /// The part up to the first semicolon, `in` or `of`. Returns whether it can
    /// get values from what follows.
    fn first_part(&mut self) -> Read<bool> {
        if self.sees(";") {
            return Ok(false);
        }
        let is_browser = !self.is_server();
        let is_declaration = self.sees("var")
            || is_browser && self.sees("const")
            || is_browser
                && self.sees("let")
                && (self.next_token_is_name() || self.next_is(&["[", "{"]))
                && !self.next_is(&["of"])
            || is_browser && self.sees("using") && self.name_follows() && !self.next_is(&["of"]);
        if is_declaration {
            self.advance()?;
            let count = self.declarations(false)?;
            return Ok(count == 1);
        }
        let value = self.assignment()?;
        if self.sees("in") || is_browser && self.sees("of") {
            let is_target = value.is_target || value.shape == Shape::Call || self.is_server();
            return match is_target {
                true => Ok(true),
                false => Err(self.no_target(&value)),
            };
        }
        self.finished(&value)?;
        while self.take(",")? {
            self.assignment_value()?;
        }
        Ok(false)
    }

    fn jump(&mut self, is_break: bool) -> Read<()> {
        let word = self.here();
        self.advance()?;
        if self.sees_name() && !self.token.is_first {
            let name = self.text_of(&self.token);
            if !self.place.labels.contains(&name) && !self.is_server() {
                let message = format!("there is no statement with the name {name} around this");
                return Err(fail(self.here(), &message));
            }
            self.advance()?;
        } else if !self.is_server() {
            let can_leave = self.place.loops > 0 || is_break && self.place.switches > 0;
            if !can_leave {
                let message = match is_break {
                    true => "break is only possible in a loop or in switch",
                    false => "continue is only possible in a loop",
                };
                return Err(fail(word, message));
            }
        }
        self.end_statement()
    }

    fn switch(&mut self) -> Read<()> {
        self.advance()?;
        self.condition()?;
        let start = self.token.start;
        self.expect("{")?;
        self.place.switches += 1;
        let mut has_default = false;
        while !self.sees("}") {
            if self.token.kind == Kind::End {
                return Err(self.not_closed(start));
            }
            if self.sees("default") {
                if has_default {
                    return Err(fail(self.here(), "there is a second default"));
                }
                has_default = true;
                self.advance()?;
            } else if self.take("case")? {
                self.expression()?;
            } else {
                return Err(self.missing("case, default or '}'"));
            }
            self.expect(":")?;
            while !["case", "default", "}"].iter().any(|t| self.sees(t))
                && self.token.kind != Kind::End
            {
                self.statement(false)?;
            }
        }
        self.place.switches -= 1;
        self.advance()
    }

    fn try_block(&mut self) -> Read<()> {
        self.advance()?;
        self.block()?;
        let has_catch = self.take("catch")?;
        if has_catch {
            if self.is_server() {
                self.expect("(")?;
                self.name()?;
                self.expect(")")?;
            } else if self.take("(")? {
                self.binding()?;
                // The engine of the Notes client knows conditions here.
                if self.take("if")? {
                    self.expression()?;
                }
                self.expect(")")?;
            }
            self.block()?;
        }
        if self.take("finally")? {
            return self.block();
        }
        match has_catch {
            true => Ok(()),
            false => Err(self.missing("catch or finally")),
        }
    }

    /// Returns how many there are without a value that `in` could give them.
    fn declarations(&mut self, needs_value: bool) -> Read<usize> {
        let mut count = 0;
        loop {
            let is_pattern = self.sees("[") || self.sees("{");
            self.binding()?;
            self.optional_type()?;
            count += 1;
            let has_value = self.take("=")?;
            if has_value {
                self.assignment_value()?;
            } else if (needs_value || is_pattern)
                && !(self.is_loop_head && (self.sees("in") || self.sees("of")))
            {
                return Err(self.missing("'=' and a value"));
            }
            if !self.take(",")? {
                return Ok(count);
            }
        }
    }

    /// Types are only possible on the server: `var doc:NotesDocument`.
    fn optional_type(&mut self) -> Read<()> {
        if !self.is_server() || !self.take(":")? {
            return Ok(());
        }
        if TYPES_ON_SERVER.iter().any(|t| self.sees(t)) {
            return self.advance();
        }
        loop {
            if !self.sees_name() {
                return Err(self.missing("a type"));
            }
            self.advance()?;
            if !self.take(".")? {
                return Ok(());
            }
        }
    }

    /// A name, or several in brackets or braces.
    fn binding(&mut self) -> Read<()> {
        if self.is_server() || !(self.sees("[") || self.sees("{")) {
            return self.name();
        }
        let value = self.deeper(|p| p.primary())?;
        match value.is_parameter {
            true => Ok(()),
            false => Err(self.no_target(&value)),
        }
    }

    fn import(&mut self) -> Read<()> {
        self.advance()?;
        if self.token.kind == Kind::Text {
            self.advance()?;
            return self.end_import();
        }
        if self.sees_name() {
            self.advance()?;
            if !self.take(",")? {
                self.expect("from")?;
                self.text()?;
                return self.end_import();
            }
        }
        if self.take("*")? {
            self.expect("as")?;
            self.name()?;
        } else {
            self.names_of_module()?;
        }
        self.expect("from")?;
        self.text()?;
        self.end_import()
    }

    fn end_import(&mut self) -> Read<()> {
        if self.take("with")? {
            self.primary()?;
        }
        self.end_statement()
    }

    fn text(&mut self) -> Read<()> {
        match self.token.kind {
            Kind::Text => self.advance(),
            _ => Err(self.missing("a text")),
        }
    }

    fn names_of_module(&mut self) -> Read<()> {
        self.expect("{")?;
        while !self.sees("}") {
            for part in 0..2 {
                if part > 0 && !self.take("as")? {
                    break;
                }
                match self.token.kind {
                    Kind::Word | Kind::Text => self.advance()?,
                    _ => return Err(self.missing("a name")),
                }
            }
            if !self.take(",")? {
                break;
            }
        }
        self.expect("}")
    }

    fn export(&mut self) -> Read<()> {
        self.advance()?;
        if self.take("default")? {
            if self.sees("function") || self.sees("class") || self.sees("async") {
                self.assignment_value()?;
                self.take(";")?;
                return Ok(());
            }
            self.assignment_value()?;
            return self.end_statement();
        }
        if self.take("*")? {
            if self.take("as")? {
                self.advance()?;
            }
            self.expect("from")?;
            self.text()?;
            return self.end_import();
        }
        if self.sees("{") {
            self.names_of_module()?;
            if self.take("from")? {
                self.text()?;
            }
            return self.end_import();
        }
        self.statement(false)
    }

    // Functions and classes

    /// From `function` or `async` on.
    fn function(&mut self, is_statement: bool) -> Read<()> {
        let is_async = !self.is_server() && self.take("async")?;
        self.expect("function")?;
        let is_generator = !self.is_server() && self.take("*")?;
        if is_statement || !self.sees("(") {
            self.name()?;
        }
        self.parameters_and_body(is_async, is_generator)
    }

    fn parameters_and_body(&mut self, is_async: bool, is_generator: bool) -> Read<()> {
        self.in_function(is_async, is_generator, |p| {
            let start = p.token.start;
            p.expect("(")?;
            while !p.sees(")") {
                if p.token.kind == Kind::End {
                    return Err(p.not_closed(start));
                }
                let is_rest = p.take("...")?;
                p.binding()?;
                p.optional_type()?;
                if !p.is_server() && !is_rest && p.take("=")? {
                    p.assignment_value()?;
                }
                if p.sees(")") {
                    break;
                }
                if is_rest {
                    return Err(p.missing("')'"));
                }
                if !p.take(",")? {
                    return Err(p.missing("',' or ')'"));
                }
                if p.is_server() && p.sees(")") {
                    return Err(p.missing("a name"));
                }
            }
            p.advance()?;
            p.optional_type()?;
            p.block()
        })
    }

    fn in_function<T>(
        &mut self,
        is_async: bool,
        is_generator: bool,
        read: impl FnOnce(&mut Self) -> Read<T>,
    ) -> Read<T> {
        let place = Place {
            is_function: true,
            is_async,
            is_generator,
            ..Place::default()
        };
        let place = std::mem::replace(&mut self.place, place);
        let result = self.with_in(read);
        self.place = place;
        result
    }

    /// In parentheses and functions, `in` is an operator again.
    fn with_in<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        let is_loop_head = std::mem::replace(&mut self.is_loop_head, false);
        let result = read(self);
        self.is_loop_head = is_loop_head;
        result
    }

    fn class(&mut self, is_statement: bool) -> Read<()> {
        self.advance()?;
        if is_statement || !self.sees("{") && !self.sees("extends") {
            self.name()?;
        }
        if self.take("extends")? {
            let value = self.postfix()?;
            self.finished(&value)?;
        }
        let start = self.token.start;
        self.expect("{")?;
        while !self.sees("}") {
            if self.token.kind == Kind::End {
                return Err(self.not_closed(start));
            }
            if !self.take(";")? {
                self.deeper(|p| p.class_member())?;
            }
        }
        self.advance()
    }

    /// Whether the token is a word in front of a member, and not its name.
    fn is_modifier(&mut self, word: &str) -> bool {
        self.sees(word) && !self.next_is(&["(", "=", ";", "}", ",", ":"]) && {
            let next = self.next_token();
            next.is_some_and(|t| t.kind != Kind::End)
        }
    }

    fn class_member(&mut self) -> Read<()> {
        if self.is_modifier("static") {
            self.advance()?;
            if self.sees("{") {
                return self.in_function(false, false, |p| p.block());
            }
        }
        if self.method_or_name()? {
            return Ok(());
        }
        if self.take("=")? {
            self.in_function(false, false, |p| p.assignment_value())?;
        }
        self.end_statement()
    }

    /// Reads the name of a member, and all of it if it is a method.
    fn method_or_name(&mut self) -> Read<bool> {
        let mut is_async = false;
        if self.is_modifier("async") {
            let next = self.next_token();
            if next.is_some_and(|t| !t.is_first) {
                self.advance()?;
                is_async = true;
            }
        }
        let is_generator = self.take("*")?;
        let is_accessor = !is_async
            && !is_generator
            && (self.is_modifier("get") || self.is_modifier("set"))
            && !self.next_is(&["*"]);
        if is_accessor {
            self.advance()?;
        }
        self.name_of_member()?;
        if is_async || is_generator || is_accessor || self.sees("(") {
            self.parameters_and_body(is_async, is_generator)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// A word, number, text, or something calculated in brackets.
    fn name_of_member(&mut self) -> Read<()> {
        if self.is_server() && self.token.kind == Kind::Word {
            return self.name();
        }
        match self.token.kind {
            Kind::Word | Kind::Number | Kind::Text | Kind::Private => self.advance(),
            _ if self.sees("[") && !self.is_server() => {
                let start = self.token.start;
                self.advance()?;
                self.with_in(|p| p.assignment_value())?;
                self.close(start, "]")
            }
            Kind::End => Err(self.unexpected()),
            _ => Err(self.missing("a name")),
        }
    }

    // Expressions

    fn expression(&mut self) -> Read<()> {
        self.assignment_value()?;
        while self.take(",")? {
            self.assignment_value()?;
        }
        Ok(())
    }

    fn assignment_value(&mut self) -> Read<()> {
        let value = self.assignment()?;
        self.finished(&value)
    }

    /// `{ a = 1 }` is only possible in front of `=` and `=>`.
    fn finished(&self, value: &Value) -> Read<()> {
        match value.default_at {
            Some(at) => Err(fail(at..at + 1, "':' is expected here")),
            None => Ok(()),
        }
    }

    fn no_target(&self, value: &Value) -> Stop {
        fail(value.start..value.end, "nothing can be assigned to this")
    }

    fn value(&self, shape: Shape, start: usize) -> Value {
        let is_target = matches!(shape, Shape::Name | Shape::Member);
        Value {
            shape,
            start,
            end: self.before,
            is_target,
            is_parameter: shape == Shape::Name,
            default_at: None,
        }
    }

    fn assignment(&mut self) -> Read<Value> {
        self.deeper(|p| p.any_assignment())
    }

    fn any_assignment(&mut self) -> Read<Value> {
        let start = self.token.start;
        if self.place.is_generator && self.sees("yield") {
            self.advance()?;
            let is_empty = self.can_end() || [")", "]", ",", ";", ":"].iter().any(|t| self.sees(t));
            if !is_empty {
                self.take("*")?;
                self.assignment_value()?;
            }
            return Ok(self.value(Shape::Other, start));
        }
        let value = self.choice()?;
        if value.shape == Shape::Arrow || self.token.kind != Kind::Sign {
            return Ok(value);
        }
        let is_plain = self.is_text("=");
        let is_other = !is_plain && {
            let text = self.text_of(&self.token);
            let is_comparison = ["==", "===", "!=", "!==", "<=", ">="].contains(&text.as_str());
            text.ends_with('=') && !is_comparison
        };
        if !is_plain && !is_other {
            return Ok(value);
        }
        // Calls are only refused when the script runs, and so is everything on the
        // server.
        let is_list = matches!(value.shape, Shape::Array | Shape::Object);
        let is_right = value.is_target && (is_plain || !is_list) || value.shape == Shape::Call;
        if !is_right && !self.is_server() {
            return Err(self.no_target(&value));
        }
        self.advance()?;
        self.assignment_value()?;
        Ok(Value {
            shape: Shape::Assignment,
            is_target: is_plain && value.is_target,
            is_parameter: is_plain && value.is_parameter,
            ..self.value(Shape::Other, start)
        })
    }

    /// `a ? b : c`, and what is stronger.
    fn choice(&mut self) -> Read<Value> {
        let start = self.token.start;
        let value = self.binary(1)?;
        if value.shape == Shape::Arrow || !self.sees("?") {
            return Ok(value);
        }
        self.finished(&value)?;
        self.advance()?;
        self.with_in(|p| p.assignment_value())?;
        self.expect(":")?;
        self.assignment_value()?;
        Ok(self.value(Shape::Other, start))
    }

    /// The strength of the operator at this place.
    fn operator(&self) -> Option<u8> {
        if !matches!(self.token.kind, Kind::Sign | Kind::Word)
            || self.is_loop_head && self.sees("in")
        {
            return None;
        }
        let found = OPERATORS.iter().find(|(text, _)| self.is_text(text));
        found.map(|(_, strength)| *strength)
    }

    /// Operators that bind at least as strongly as `weakest`.
    fn binary(&mut self, weakest: u8) -> Read<Value> {
        let start = self.token.start;
        let mut value = self.unary()?;
        loop {
            let strength = self.operator().filter(|s| *s >= weakest);
            let Some(strength) = strength.filter(|_| value.shape != Shape::Arrow) else {
                return Ok(value);
            };
            self.finished(&value)?;
            if strength == POWER && value.shape == Shape::Prefixed {
                let message = "parentheses are needed around what is in front of **";
                return Err(fail(self.here(), message));
            }
            self.advance()?;
            // Those of the same strength are read here, except for `**`.
            let next = if strength == POWER {
                POWER
            } else {
                strength + 1
            };
            let right = self.deeper(|p| p.binary(next))?;
            self.finished(&right)?;
            value = self.value(Shape::Other, start);
        }
    }

    fn unary(&mut self) -> Read<Value> {
        let start = self.token.start;
        if self.sees("++") || self.sees("--") {
            self.advance()?;
            let value = self.deeper(|p| p.unary())?;
            self.check_step(&value)?;
            return Ok(self.value(Shape::Other, start));
        }
        let is_operator = match self.token.kind {
            Kind::Sign => ["+", "-", "!", "~"].iter().any(|t| self.is_text(t)),
            Kind::Word => {
                ["typeof", "void", "delete"].iter().any(|t| self.is_text(t))
                    || self.place.is_async && self.is_text("await")
            }
            // `#name in object`
            Kind::Private => {
                self.advance()?;
                return match self.sees("in") {
                    true => Ok(self.value(Shape::Other, start)),
                    false => Err(self.missing("in")),
                };
            }
            _ => false,
        };
        if is_operator {
            let shape = match self.is_text("await") {
                true => Shape::Other,
                false => Shape::Prefixed,
            };
            self.advance()?;
            let value = self.deeper(|p| p.unary())?;
            self.finished(&value)?;
            return Ok(self.value(shape, start));
        }
        let value = self.postfix()?;
        let is_step = self.sees("++") || self.sees("--");
        // On the server, they belong to the line above, even if a name follows.
        let is_next = self.token.is_first && !self.is_server();
        if !is_step || is_next || value.shape == Shape::Arrow {
            return Ok(value);
        }
        self.check_step(&value)?;
        self.advance()?;
        Ok(self.value(Shape::Other, start))
    }

    /// Whether `++` and `--` can change this.
    fn check_step(&self, value: &Value) -> Read<()> {
        let is_right = match value.shape {
            Shape::Array | Shape::Object => false,
            Shape::Call => true,
            _ => value.is_target,
        };
        match is_right || self.is_server() {
            true => Ok(()),
            false => Err(self.no_target(value)),
        }
    }

    /// A value with its members, calls and so on.
    fn postfix(&mut self) -> Read<Value> {
        let start = self.token.start;
        let mut value = match self.sees("new") {
            true => self.new_object()?,
            false => self.primary()?,
        };
        let mut is_optional = false;
        while value.shape != Shape::Arrow {
            let shape = if self.take(".")? {
                self.member()?;
                Shape::Member
            } else if self.take("?.")? {
                is_optional = true;
                if self.sees("(") {
                    self.arguments()?;
                } else if self.sees("[") {
                    self.index()?;
                } else {
                    self.member()?;
                }
                Shape::Other
            } else if self.sees("[") {
                self.index()?;
                Shape::Member
            } else if self.sees("(") {
                self.arguments()?;
                Shape::Call
            } else if self.token.kind == Kind::Template {
                self.template()?;
                Shape::Other
            } else {
                break;
            };
            self.finished(&value)?;
            let shape = if is_optional { Shape::Other } else { shape };
            value = self.value(shape, start);
        }
        Ok(value)
    }

    /// The name behind a point.
    fn member(&mut self) -> Read<()> {
        match self.token.kind {
            Kind::Word if self.is_server() => self.name(),
            Kind::Word | Kind::Private => self.advance(),
            _ => Err(self.missing("a name")),
        }
    }

    fn index(&mut self) -> Read<()> {
        let start = self.token.start;
        self.advance()?;
        self.with_in(|p| p.expression())?;
        self.close(start, "]")
    }

    fn arguments(&mut self) -> Read<()> {
        let start = self.token.start;
        self.expect("(")?;
        self.with_in(|p| {
            while !p.sees(")") {
                if p.token.kind == Kind::End {
                    return Err(p.not_closed(start));
                }
                p.take("...")?;
                p.assignment_value()?;
                if p.sees(")") {
                    break;
                }
                if p.token.kind != Kind::End && !p.take(",")? {
                    return Err(p.missing("',' or ')'"));
                }
                if p.is_server() && p.sees(")") {
                    return Err(p.unexpected());
                }
            }
            p.advance()
        })
    }

    fn new_object(&mut self) -> Read<Value> {
        let start = self.token.start;
        self.advance()?;
        if !self.is_server() && self.take(".")? {
            self.expect("target")?;
            return Ok(self.value(Shape::Other, start));
        }
        let value = match self.sees("new") {
            true => self.deeper(|p| p.new_object())?,
            false => self.primary()?,
        };
        self.finished(&value)?;
        loop {
            if self.take(".")? {
                self.member()?;
            } else if self.sees("[") {
                self.index()?;
            } else if self.token.kind == Kind::Template {
                self.template()?;
            } else {
                break;
            }
        }
        if self.sees("(") {
            self.arguments()?;
        }
        Ok(self.value(Shape::Other, start))
    }

    fn primary(&mut self) -> Read<Value> {
        let start = self.token.start;
        match self.token.kind {
            Kind::Number | Kind::Text => {
                self.advance()?;
                Ok(self.value(Shape::Other, start))
            }
            Kind::Template => {
                self.template()?;
                Ok(self.value(Shape::Other, start))
            }
            Kind::Word => self.word(),
            Kind::Sign if self.sees("(") => self.parentheses(false),
            Kind::Sign if self.sees("[") => self.with_in(|p| p.array()),
            Kind::Sign if self.sees("{") => self.with_in(|p| p.object()),
            Kind::Sign if self.sees("/") || self.sees("/=") => {
                self.lexer.regular_expression(start)?;
                self.token.end = self.lexer.at;
                self.advance()?;
                Ok(self.value(Shape::Other, start))
            }
            _ => Err(self.unexpected()),
        }
    }

    fn word(&mut self) -> Read<Value> {
        let start = self.token.start;
        let word = self.text_of(&self.token);
        match word.as_str() {
            "this" | "null" | "true" | "false" => self.advance()?,
            "function" => self.function(false)?,
            "async" if !self.is_server() => return self.async_value(),
            "class" if !self.is_server() => self.class(false)?,
            "super" if !self.is_server() => {
                self.advance()?;
                if !["(", ".", "["].iter().any(|t| self.sees(t)) {
                    return Err(self.missing("'(' or '.'"));
                }
            }
            "import" if !self.is_server() && self.next_is(&["(", "."]) => self.advance()?,
            _ => {
                let is_type = self.is_server() && TYPES_ON_SERVER.contains(&word.as_str());
                if !self.sees_name() && !is_type {
                    return Err(self.unexpected());
                }
                self.advance()?;
                if self.sees("=>") && !self.token.is_first {
                    return self.arrow(start, false);
                }
                return Ok(self.value(Shape::Name, start));
            }
        }
        Ok(self.value(Shape::Other, start))
    }

    /// `async` can be a name as well.
    fn async_value(&mut self) -> Read<Value> {
        let start = self.token.start;
        if self.function_follows() {
            self.function(false)?;
            return Ok(self.value(Shape::Other, start));
        }
        let next = self.next_token().filter(|t| !t.is_first);
        let is_name = next.is_some_and(|t| t.kind == Kind::Word && !self.is_reserved(&t));
        let is_list = next.is_some() && self.next_is(&["("]);
        self.advance()?;
        if is_name && self.next_is(&["=>"]) {
            self.advance()?;
            return self.arrow(start, true);
        }
        if is_list {
            let value = self.parentheses(true)?;
            return Ok(Value { start, ..value });
        }
        if self.sees("=>") && !self.token.is_first {
            return self.arrow(start, false);
        }
        Ok(self.value(Shape::Name, start))
    }

    /// An expression in parentheses or the parameters of a function with an arrow;
    /// with `is_async`, the arguments of a function that is called `async`.
    fn parentheses(&mut self, is_async: bool) -> Read<Value> {
        let start = self.token.start;
        self.advance()?;
        // The first thing that is only possible in parameters.
        let mut only_parameters = None;
        let mut are_parameters = true;
        let mut values = 0;
        let mut last = self.value(Shape::Other, start);
        let mut default_at = None;
        self.with_in(|p| {
            while !p.sees(")") {
                if p.token.kind == Kind::End {
                    return Err(p.not_closed(start));
                }
                let begin = p.here();
                let is_rest = !p.is_server() && p.take("...")?;
                last = p.assignment()?;
                values += 1;
                default_at = default_at.or(last.default_at);
                are_parameters &= last.is_parameter;
                if is_rest && !is_async {
                    only_parameters = only_parameters.clone().or(Some(begin));
                }
                if p.token.kind == Kind::End {
                    return Err(p.not_closed(start));
                }
                let comma = p.here();
                if !p.take(",")? {
                    break;
                }
                if p.sees(")") {
                    if !is_async {
                        only_parameters = only_parameters.clone().or(Some(comma));
                    }
                    are_parameters &= !is_rest;
                }
                // Nothing can follow the last parameter `...a`.
                are_parameters &= !is_rest;
            }
            match p.sees(")") {
                true => Ok(()),
                false => Err(p.missing("')' or an operator")),
            }
        })?;
        let end = self.here();
        self.advance()?;
        let is_arrow = !self.is_server() && self.sees("=>") && !self.token.is_first;
        if is_arrow {
            return match are_parameters {
                true => self.arrow(start, is_async),
                false => Err(fail(self.here(), "in front of => are no parameters")),
            };
        }
        if let Some(place) = only_parameters.or((values == 0 && !is_async).then_some(end)) {
            let text: String = self.lexer.text[place.clone()].iter().collect();
            return Err(fail(place, &format!("{text} is not possible here")));
        }
        if let Some(at) = default_at {
            return Err(fail(at..at + 1, "':' is expected here"));
        }
        if is_async {
            return Ok(self.value(Shape::Call, start));
        }
        let is_target = values == 1 && matches!(last.shape, Shape::Name | Shape::Member);
        let shape = match last.shape {
            Shape::Call if values == 1 => Shape::Call,
            Shape::Name | Shape::Member if is_target => Shape::Member,
            _ => Shape::Other,
        };
        Ok(Value {
            is_target,
            ..self.value(shape, start)
        })
    }

    /// From the arrow on.
    fn arrow(&mut self, start: usize, is_async: bool) -> Read<Value> {
        let is_loop_head = self.is_loop_head;
        self.advance()?;
        if self.sees("{") {
            self.in_function(is_async, false, |p| p.deeper(|p| p.block()))?;
        } else {
            self.in_function(is_async, false, |p| {
                p.is_loop_head = is_loop_head;
                p.assignment_value()
            })?;
        }
        Ok(self.value(Shape::Arrow, start))
    }

    fn array(&mut self) -> Read<Value> {
        let start = self.token.start;
        self.advance()?;
        let mut list = Value {
            is_target: true,
            is_parameter: true,
            ..self.value(Shape::Array, start)
        };
        while !self.sees("]") {
            if self.token.kind == Kind::End {
                return Err(self.not_closed(start));
            }
            if self.take(",")? {
                continue;
            }
            let is_rest = !self.is_server() && self.take("...")?;
            let value = self.assignment()?;
            list.add(&value);
            if is_rest && value.shape == Shape::Assignment {
                list.is_target = false;
                list.is_parameter = false;
            }
            if self.sees("]") {
                break;
            }
            if self.token.kind == Kind::End {
                return Err(self.not_closed(start));
            }
            // The engine on the server does without commas.
            if !self.take(",")? && !self.is_server() {
                return Err(self.missing("',' or ']'"));
            }
            // `[...a, b]` cannot get values.
            list.is_target &= !is_rest;
            list.is_parameter &= !is_rest;
        }
        self.advance()?;
        list.end = self.before;
        Ok(list)
    }

    fn object(&mut self) -> Read<Value> {
        let start = self.token.start;
        self.advance()?;
        let mut list = Value {
            is_target: true,
            is_parameter: true,
            ..self.value(Shape::Object, start)
        };
        while !self.sees("}") {
            if self.token.kind == Kind::End {
                return Err(self.not_closed(start));
            }
            self.property(&mut list)?;
            if self.sees("}") {
                break;
            }
            if self.token.kind == Kind::End {
                return Err(self.not_closed(start));
            }
            if !self.take(",")? {
                return Err(self.missing("',' or '}'"));
            }
            if self.is_server() && self.sees("}") {
                let message = "server JavaScript needs another property behind the comma";
                return Err(fail(self.here(), message));
            }
        }
        self.advance()?;
        list.end = self.before;
        Ok(list)
    }

    fn property(&mut self, list: &mut Value) -> Read<()> {
        if self.is_server() {
            self.name_of_member()?;
            self.expect(":")?;
            return self.assignment_value();
        }
        if self.take("...")? {
            let value = self.assignment()?;
            let is_simple = !matches!(
                value.shape,
                Shape::Array | Shape::Object | Shape::Assignment
            );
            list.add(&value);
            let is_last = self.sees("}");
            list.is_target &= is_simple && is_last;
            list.is_parameter &= is_simple && is_last;
            return Ok(());
        }
        let name = self.token;
        if self.method_or_name()? {
            list.is_target = false;
            list.is_parameter = false;
            return Ok(());
        }
        if self.take(":")? {
            let value = self.assignment()?;
            list.add(&value);
            return Ok(());
        }
        // `{ a }` or `{ a = 1 }`
        if name.kind != Kind::Word || self.is_reserved(&name) {
            return Err(self.missing("':'"));
        }
        if self.sees("=") {
            list.default_at = list.default_at.or(Some(self.token.start));
            self.advance()?;
            self.assignment_value()?;
        }
        Ok(())
    }

    fn template(&mut self) -> Read<()> {
        let start = self.token.start;
        self.lexer.at = self.token.end;
        while !self.lexer.template_part(start)? {
            self.advance()?;
            self.with_in(|p| p.expression())?;
            if !self.sees("}") {
                return Err(self.missing("'}' or an operator"));
            }
            self.lexer.at = self.token.end;
        }
        self.token.end = self.lexer.at;
        self.advance()
    }
}

impl Value {
    /// This list has another part.
    fn add(&mut self, part: &Value) {
        self.is_target &= part.is_target;
        self.is_parameter &= part.is_parameter;
        self.default_at = self.default_at.or(part.default_at);
    }
}

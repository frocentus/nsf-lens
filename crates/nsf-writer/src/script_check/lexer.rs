//! Divides any LotusScript source into tokens with their places.
//!
//! Unlike the lexer of the compiler, this one goes on after a mistake.

use super::{Problem, Severity};

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A name or keyword in upper case, and its suffix, such as `$`.
    Word(String, Option<char>),
    /// A number, unless it could not be read.
    Number(Option<f64>),
    Text(String),
    Symbol(&'static str),
    Colon,
    /// The end of a line that does not continue.
    End,
}

/// Lines count from 0, and columns are in units of UTF-16.
#[derive(Debug, Clone)]
pub struct Token {
    pub kind: Kind,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    /// Whether a space is in front.
    pub is_apart: bool,
}

impl Token {
    pub fn word(&self) -> Option<&str> {
        match &self.kind {
            Kind::Word(word, _) => Some(word),
            _ => None,
        }
    }

    pub fn is(&self, symbol: &str) -> bool {
        matches!(self.kind, Kind::Symbol(s) if s == symbol)
    }

    pub fn is_end(&self) -> bool {
        matches!(self.kind, Kind::End | Kind::Colon)
    }
}

#[derive(Default)]
pub struct Tokens {
    pub tokens: Vec<Token>,
    pub problems: Vec<Problem>,
    /// The names of included files, and the places of the directives.
    pub includes: Vec<(String, Token)>,
    /// Parts were left out, as they are only for some systems.
    pub has_conditions: bool,
}

const SYMBOLS: [&str; 23] = [
    "<=", ">=", "<>", "=<", "=>", "><", "..", "+", "-", "*", "/", "\\", "^", "&", "=", "<", ">",
    "(", ")", ",", ";", ".", "#",
];

/// A text that goes on in the next line.
struct Open {
    text: String,
    end: char,
    line: usize,
    start: usize,
}

struct Reader {
    out: Tokens,
    open: Option<Open>,
    line: usize,
}

pub fn read(source: &str) -> Tokens {
    let mut reader = Reader {
        out: Tokens::default(),
        open: None,
        line: 0,
    };
    let mut remark: Option<Token> = None;
    // For each open %IF, whether its lines count and whether some have counted.
    let mut conditions: Vec<(bool, bool, Token)> = Vec::new();
    let mut continues = false;
    for (line, text) in source.split('\n').enumerate() {
        reader.line = line;
        let text = text.strip_suffix('\r').unwrap_or(text);
        if reader.open.is_none() && !continues {
            if let Some((directive, rest)) = directive(text) {
                let place = whole(text, line);
                let is_counted = conditions.iter().all(|c| c.0);
                match directive.as_str() {
                    "ENDREM" if remark.is_some() => remark = None,
                    "REM" if remark.is_some() => {
                        reader.problem(&place, "a %REM cannot begin in another one");
                    }
                    _ if remark.is_some() => {}
                    "REM" => remark = Some(place),
                    "IF" => {
                        reader.out.has_conditions = true;
                        conditions.push((true, true, place));
                    }
                    "ELSE" | "ELSEIF" if !conditions.is_empty() => {
                        if let Some(last) = conditions.last_mut() {
                            last.0 = !last.1;
                        }
                    }
                    "ENDIF" if !conditions.is_empty() => {
                        conditions.pop();
                    }
                    _ if !is_counted => {}
                    "INCLUDE" => {
                        let name = rest.trim().trim_matches('"').to_string();
                        reader.out.includes.push((name, place));
                    }
                    _ => reader.problem(&place, "this directive is not known or has no beginning"),
                }
                continue;
            }
        }
        if remark.is_some() || !conditions.iter().all(|c| c.0) {
            continue;
        }
        continues = reader.read_line(text);
    }
    if let Some(open) = reader.open.take() {
        let place = Token {
            kind: Kind::End,
            line: open.line,
            start: open.start,
            end: open.start + 1,
            is_apart: true,
        };
        reader.problem(&place, "this text has no end");
    }
    if let Some(place) = remark {
        reader.problem(&place, "this %REM has no %END REM");
    }
    for (_, _, place) in conditions {
        reader.problem(&place, "this %IF has no %END IF");
    }
    reader.end();
    reader.out
}

/// The whole line without the spaces around it.
fn whole(text: &str, line: usize) -> Token {
    let start = utf16(text) - utf16(text.trim_start());
    Token {
        kind: Kind::End,
        line,
        start,
        end: start + utf16(text.trim()),
        is_apart: true,
    }
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The name of a directive in one word, and what follows.
fn directive(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start().strip_prefix('%')?;
    let word = |text: &str| {
        text.find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(text.len())
    };
    let len = word(text);
    let (mut name, mut rest) = (text[..len].to_ascii_uppercase(), &text[len..]);
    let is_end = name == "END";
    if is_end {
        let after = rest.trim_start();
        let len = word(after);
        name += &after[..len].to_ascii_uppercase();
        rest = &after[len..];
    }
    // `%END IF` has to be in two words, but `%ENDREM` is also right. Only a
    // space can follow `%REM`.
    let is_apart = rest.is_empty() || rest.starts_with(char::is_whitespace);
    match name.as_str() {
        "ENDIF" if !is_end => Some(("?".to_string(), rest)),
        "REM" | "ENDREM" if !is_apart => Some(("?".to_string(), rest)),
        _ => Some((name, rest)),
    }
}

impl Reader {
    fn problem(&mut self, place: &Token, message: &str) {
        self.out.problems.push(Problem {
            line: place.line,
            start: place.start,
            end: place.end,
            message: message.to_string(),
            severity: Severity::Error,
        });
    }

    fn push(&mut self, kind: Kind, start: usize, end: usize, is_apart: bool) {
        self.out.tokens.push(Token {
            kind,
            line: self.line,
            start,
            end,
            is_apart,
        });
    }

    fn end(&mut self) {
        let is_ended = |t: &Token| t.kind == Kind::End;
        if !self.out.tokens.last().map_or(true, is_ended) {
            let at = self.out.tokens.last().map_or(0, |t| t.end);
            let line = self.out.tokens.last().map_or(0, |t| t.line);
            self.push(Kind::End, at, at + 1, false);
            if let Some(last) = self.out.tokens.last_mut() {
                last.line = line;
            }
        }
    }

    /// Returns whether the next line continues this one.
    fn read_line(&mut self, text: &str) -> bool {
        let mut rest = text;
        if self.open.is_some() {
            match self.go_on(text) {
                Some(after) => rest = after,
                None => return false,
            }
        }
        // Lines can be long, so places are counted on.
        let (mut read, mut start) = (0, 0);
        loop {
            let before = rest.len();
            rest = rest.trim_start_matches([' ', '\t', '\u{A0}', '\u{C}']);
            let is_apart = rest.len() != before || rest.len() == text.len();
            let here = text.len() - rest.len();
            start += utf16(&text[read..here]);
            read = here;
            let Some(first) = rest.chars().next() else {
                break;
            };
            if first == '\'' {
                break;
            }
            if first == '_' {
                let after = rest[1..].trim_start();
                if after.is_empty() || after.starts_with('\'') {
                    return true;
                }
            }
            let digit = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
            let len;
            let kind;
            if matches!(first, '"' | '|' | '{') {
                let end = if first == '{' { '}' } else { first };
                self.open = Some(Open {
                    text: String::new(),
                    end,
                    line: self.line,
                    start,
                });
                let Some(after) = self.go_on(&rest[1..]) else {
                    if first != '"' {
                        // It goes on in the next line.
                        return false;
                    }
                    self.open = None;
                    let place = whole(rest, self.line);
                    let place = Token {
                        start,
                        end: start + place.end,
                        ..place
                    };
                    self.problem(&place, "this text has no end");
                    self.push(Kind::Text(String::new()), start, place.end, is_apart);
                    break;
                };
                if let Some(last) = self.out.tokens.last_mut() {
                    last.is_apart = is_apart;
                }
                rest = after;
                continue;
            } else if digit(rest) || first == '.' && digit(&rest[1..]) {
                (len, kind) = number(rest);
            } else if first == '&' && rest[1..].starts_with(['H', 'h', 'O', 'o', 'B', 'b']) {
                (len, kind) = match radix(rest) {
                    Some(found) => found,
                    None => {
                        let place = Token {
                            end: start + 2,
                            start,
                            ..whole("", self.line)
                        };
                        self.problem(&place, "this number cannot be read");
                        (2, Kind::Number(None))
                    }
                };
            } else if first.is_alphabetic() || first == '_' || first == '~' {
                let (length, word) = name(rest);
                if word == "REM" && self.out.tokens.last().map_or(true, Token::is_end) {
                    break;
                }
                let after = &rest[length..];
                let suffix = after.chars().next().filter(|c| "%&!#$@".contains(*c));
                len = length + usize::from(suffix.is_some());
                kind = Kind::Word(word, suffix);
            } else if first == ':' {
                (len, kind) = (1, Kind::Colon);
            } else if let Some(symbol) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) {
                (len, kind) = (symbol.len(), Kind::Symbol(symbol));
            } else {
                len = first.len_utf8();
                kind = Kind::Symbol("?");
            }
            self.push(kind, start, start + utf16(&rest[..len]), is_apart);
            rest = &rest[len..];
        }
        self.end();
        false
    }

    /// Reads up to the end of the open text. Two such characters are one in it.
    fn go_on<'a>(&mut self, text: &'a str) -> Option<&'a str> {
        let mut open = self.open.take()?;
        let mut chars = text.char_indices().peekable();
        while let Some((position, char)) = chars.next() {
            if char != open.end || chars.next_if(|&(_, next)| next == open.end).is_some() {
                open.text.push(char);
            } else {
                // The place is that of the beginning, up to the end of its line.
                let end = match open.line == self.line {
                    true => open.start + utf16(&text[..position]) + 2,
                    false => open.start + 1,
                };
                self.out.tokens.push(Token {
                    kind: Kind::Text(open.text),
                    line: open.line,
                    start: open.start,
                    end,
                    is_apart: true,
                });
                return Some(&text[position + 1..]);
            }
        }
        open.text.push('\n');
        self.open = Some(open);
        None
    }
}

/// The length of a name and the name in upper case. `~` is in front of a
/// character that names cannot have otherwise.
fn name(text: &str) -> (usize, String) {
    let mut word = String::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(position, char)) = chars.peek() {
        if char == '~' {
            chars.next();
            match chars.next() {
                Some((_, char)) => word.push(char),
                None => return (text.len(), word),
            }
        } else if char.is_alphanumeric() || char == '_' {
            word.push(char);
            chars.next();
        } else {
            return (position, word.to_uppercase());
        }
    }
    (text.len(), word.to_uppercase())
}

fn number(text: &str) -> (usize, Kind) {
    let digits = |from: usize| {
        text[from..]
            .find(|c: char| !c.is_ascii_digit())
            .map_or(text.len(), |len| from + len)
    };
    let mut len = digits(0);
    if text[len..].starts_with('.') {
        len = digits(len + 1);
    }
    if text[len..].starts_with(['E', 'e']) {
        let sign = usize::from(text[len + 1..].starts_with(['+', '-']));
        let end = digits(len + 1 + sign);
        if end > len + 1 + sign {
            len = end;
        }
    }
    let value = text[..len].parse().ok();
    let has_suffix = text[len..].starts_with(['%', '&', '!', '#', '@']);
    (len + usize::from(has_suffix), Kind::Number(value))
}

/// `&HFF`, `&O17` or `&B101`
fn radix(text: &str) -> Option<(usize, Kind)> {
    let radix = match text.as_bytes()[1].to_ascii_uppercase() {
        b'H' => 16,
        b'O' => 8,
        _ => 2,
    };
    let digits = &text[2..];
    let end = digits.find(|c: char| !c.is_digit(radix));
    let len = end.unwrap_or(digits.len());
    u64::from_str_radix(&digits[..len], radix).ok()?;
    let has_suffix = digits[len..].starts_with(['%', '&']);
    // Large ones are negative, so the value is left open.
    Some((2 + len + usize::from(has_suffix), Kind::Number(None)))
}

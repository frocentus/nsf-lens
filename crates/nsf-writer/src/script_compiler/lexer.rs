//! Divides the source into statements and these into tokens.

use std::collections::HashMap;

use super::constants::upper;
use super::types::{Type, Value};
use super::CompileError;

const TOO_MANY_LINES: &str = "the script has too many lines";
/// Begins the line in front of each part of the source.
const MARK: &str = "'++LotusScript Development Environment:2:";

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    /// A name or keyword in upper case, and the type of its suffix.
    Word(String, Option<Type>),
    Number(Value),
    Text(String),
    Symbol(&'static str),
}

/// Where a statement stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// The line of the source, from 1. This is what the compiled form knows. For
    /// an included file it is the line of `%INCLUDE`.
    pub number: u16,
    /// The line where the user finds it. Each `:` between statements counts as a
    /// line in the number above.
    pub source: usize,
    /// The number of the included file, and the line in it.
    pub included: Option<(usize, usize)>,
    /// Whether an included file included another one in front of it. Then the
    /// compiled form does not have the line again.
    pub nested: bool,
}

impl Position {
    /// The place of errors that belong to no line.
    pub const START: Position = Position {
        number: 1,
        source: 1,
        included: None,
        nested: false,
    };
}

/// A line of the source, together with the lines that continue it.
#[derive(Debug)]
pub struct Line {
    /// The last line.
    pub place: Position,
    pub tokens: Vec<Token>,
    /// The first token in each line, and the number of this line. There is
    /// nothing for lines of included files.
    parts: Vec<(usize, u16)>,
    /// The points with a space in front of them.
    apart: Vec<usize>,
}

impl Line {
    /// Whether a token is a point behind a space. It then does not belong to a
    /// name at the beginning of a statement.
    pub fn is_apart(&self, token: usize) -> bool {
        self.apart.contains(&token)
    }

    /// The line of a token, or of the last one.
    pub fn place_of(&self, token: usize) -> Position {
        let token = token.min(self.tokens.len().saturating_sub(1));
        let part = self.parts.iter().rev().find(|(first, _)| *first <= token);
        Position {
            number: part.map_or(self.place.number, |(_, number)| *number),
            ..self.place
        }
    }
}

/// What gives a name to the script, but is no statement.
pub enum Mark {
    /// A part of the source, such as `(Options)` or a procedure.
    Section(String, u16),
    /// An included file.
    Include(String),
}

/// The lines of the source and of all files that it includes.
#[derive(Default)]
pub struct Source {
    pub lines: Vec<Line>,
    /// The marks, and the number of lines in front of each.
    pub marks: Vec<(usize, Mark)>,
    /// The functions of other libraries as the source writes them.
    pub spelled: HashMap<String, String>,
    files: Vec<String>,
    /// The `:` that Notes has counted as lines.
    counted: usize,
    /// The last line with files that include others.
    nested: u16,
}

const SYMBOLS: [&str; 21] = [
    "<=", ">=", "<>", "=<", "=>", "><", "+", "-", "*", "/", "\\", "^", "&", "=", "<", ">", "(",
    ")", ",", ";", "#",
];

/// Notes includes this many files in each other.
const MAX_INCLUDES: usize = 16;
/// Files that include others several times can be endless otherwise.
const MAX_LINES: usize = 0x1_0000;

pub fn read(
    source: &str,
    include: &dyn Fn(&str) -> Option<String>,
) -> Result<Source, CompileError> {
    let mut result = Source::default();
    result.read(source, include, None, 0)?;
    Ok(result)
}

impl Source {
    pub fn error(&self, place: Position, message: &str) -> CompileError {
        let included = place
            .included
            .map(|(file, line)| (self.files[file].clone(), line));
        CompileError {
            line: place.source,
            included,
            message: message.to_string(),
        }
    }

    /// Reads the source, or a file that it includes: its number, and the line of
    /// the source.
    fn read(
        &mut self,
        text: &str,
        include: &dyn Fn(&str) -> Option<String>,
        file: Option<(usize, Position)>,
        depth: usize,
    ) -> Result<(), CompileError> {
        let mut tokens = Vec::new();
        let mut parts = Vec::new();
        let mut apart = Vec::new();
        let mut raw = String::new();
        let mut open = None;
        let mut remark = false;
        let mut condition: Option<Condition> = None;
        // Whether a line that is left out continues.
        let mut is_skipping = false;
        let mut place = Position::START;
        for (index, text) in text.split('\n').enumerate() {
            place = match file {
                Some((file, place)) => Position {
                    number: place.number,
                    source: place.source,
                    included: Some((file, index + 1)),
                    nested: self.nested == place.number,
                },
                None => Position {
                    number: u16::try_from(index + 1 + self.counted)
                        .ok()
                        .filter(|&number| number < 0xFF00)
                        .ok_or_else(|| CompileError::new(index + 1, TOO_MANY_LINES))?,
                    source: index + 1,
                    included: None,
                    nested: false,
                },
            };
            if self.lines.len() + self.marks.len() > MAX_LINES {
                return Err(self.error(place, TOO_MANY_LINES));
            }
            let text = text.strip_suffix('\r').unwrap_or(text);
            if remark {
                if is_directive(text, "%REM") {
                    return Err(self.error(place, "a %REM cannot begin in another one"));
                }
                remark = !is_directive(text, "%END REM") && !is_directive(text, "%ENDREM");
                continue;
            }
            if tokens.is_empty() && open.is_none() {
                if let (None, Some(mark)) = (file, text.strip_prefix(MARK)) {
                    if condition.is_some() {
                        return Err(self.error(place, NO_END_IF));
                    }
                    let name = mark
                        .split(':')
                        .nth(1)
                        .ok_or_else(|| self.error(place, "the mark of this part has no name"))?;
                    let mark = Mark::Section(name.to_string(), place.number);
                    self.marks.push((self.lines.len(), mark));
                    continue;
                }
                let is_left_out = condition.as_ref().is_some_and(|condition| !condition.is_on);
                if is_directive(text, "%REM") && !is_left_out {
                    remark = true;
                    continue;
                }
                if let Some(directive) = read_condition(text) {
                    if is_skipping {
                        return Err(self.error(place, "a line before %If continues"));
                    }
                    directive
                        .and_then(|directive| directive.apply(&mut condition))
                        .map_err(|m| self.error(place, &m))?;
                    continue;
                }
                if is_left_out {
                    is_skipping = self
                        .skip(text, place, is_skipping)
                        .map_err(|m| self.error(place, m))?;
                    continue;
                }
                if text.trim_start().starts_with('%') {
                    let name = read_include(text).map_err(|m| self.error(place, &m))?;
                    if depth == MAX_INCLUDES {
                        return Err(self.error(place, "too many files include each other"));
                    }
                    let Some(text) = include(&name) else {
                        let message = format!("the file \"{name}\" for %INCLUDE is missing");
                        return Err(self.error(place, &message));
                    };
                    let mark = Mark::Include(name.clone());
                    self.marks.push((self.lines.len(), mark));
                    self.files.push(name);
                    if file.is_some() {
                        self.nested = place.number;
                    }
                    let file = Some((self.files.len() - 1, place));
                    let text = text.replace("\r\n", "\n").replace('\r', "\n");
                    // Old files can have this character at the end.
                    let text = text.strip_suffix('\u{1A}').unwrap_or(&text);
                    self.read(text, include, file, depth + 1)?;
                    continue;
                }
            }
            let before = tokens.len();
            raw.push_str(text);
            raw.push('\n');
            let end = read_line(text, &mut tokens, &mut apart, open.take())
                .map_err(|message| self.error(place, &message))?;
            if tokens.len() > before && file.is_none() {
                parts.push((before, place.number));
            }
            let continues = match end {
                LineEnd::Closed => false,
                LineEnd::Continued => true,
                LineEnd::InText(text) => {
                    open = Some(text);
                    true
                }
            };
            if !continues {
                self.find_spelling(&tokens, &raw);
                raw.clear();
            }
            if !continues && !tokens.is_empty() {
                let line = Line {
                    place,
                    tokens: std::mem::take(&mut tokens),
                    parts: std::mem::take(&mut parts),
                    apart: std::mem::take(&mut apart),
                };
                self.divide(line)
                    .map_err(|message| self.error(place, message))?;
            }
        }
        if remark && file.is_some() {
            return Err(self.error(place, "%REM has no end"));
        }
        if open.is_some() {
            return Err(self.error(place, NO_END));
        }
        if condition.is_some() {
            return Err(self.error(place, NO_END_IF));
        }
        match tokens.is_empty() {
            true => Ok(()),
            false => Err(self.error(place, "the last line cannot be continued")),
        }
    }
}

impl Source {
    /// Reads a line that `%If` leaves out. Notes does not check it, but counts
    /// each `:` as in other lines. Returns whether the next line continues it.
    fn skip(&mut self, text: &str, place: Position, continues: bool) -> Result<bool, &'static str> {
        if text.trim_start().starts_with('%') {
            // A remark does not hide anything here.
            let is_known = ["%INCLUDE", "%REM", "%END REM", "%ENDREM"]
                .iter()
                .any(|directive| is_directive(text, directive));
            return match is_known && !continues {
                true => Ok(false),
                false => Err("this directive cannot be compiled inside of %If yet"),
            };
        }
        let mut tokens = Vec::new();
        match read_line(text, &mut tokens, &mut Vec::new(), None) {
            Ok(LineEnd::Closed) if continues => return Ok(false),
            Ok(LineEnd::Closed) => {}
            Ok(LineEnd::Continued) => return Ok(true),
            _ if text.contains(':') || continues => {
                return Err("this line, which %If leaves out, cannot be compiled yet");
            }
            _ => return Ok(false),
        }
        if place.included.is_none() && text.contains(':') {
            let count = self.lines.len();
            self.divide(Line {
                place,
                tokens,
                parts: vec![(0, place.number)],
                apart: Vec::new(),
            })?;
            self.lines.truncate(count);
        }
        Ok(false)
    }

    /// Remembers how a line with `Declare ... Lib` writes the names.
    fn find_spelling(&mut self, tokens: &[Token], line: &str) {
        let has = |word: &str| matches_word(tokens, word);
        if !has("DECLARE") || !has("LIB") {
            return;
        }
        let mut words = line
            .split(|letter| !is_letter(letter))
            .filter(|word| !word.is_empty());
        while let Some(word) = words.next() {
            if word.eq_ignore_ascii_case("SUB") || word.eq_ignore_ascii_case("FUNCTION") {
                if let Some(name) = words.next() {
                    let known = self.spelled.entry(name.chars().filter_map(upper).collect());
                    known.or_insert_with(|| name.to_string());
                }
            }
        }
    }

    /// Adds the statements of a line, which `:` divides. Notes counts each of
    /// these as a line, but not in a line that is continued or has `a.b() = 1`, and not the first
    /// one behind `Case`. An `If` with its statements in the same line stays as
    /// it is.
    fn divide(&mut self, mut line: Line) -> Result<(), &'static str> {
        const COLON: Token = Token::Symbol(":");
        let counts = line.place.included.is_none()
            && line.parts.len() < 2
            && !has_empty_arguments(&line.tokens);
        let mut is_behind_case = false;
        while !line.tokens.is_empty() {
            let is_label = starts_with_label(&line.tokens);
            if is_label && is_behind_case {
                return Err("a label cannot stand behind Case");
            }
            let start = if is_label { 2 } else { 0 };
            let word = |index: usize, word: &str| matches!(line.tokens.get(index), Some(Token::Word(found, _)) if found == word);
            let is_if = word(start, "IF");
            let then = (start..line.tokens.len()).find(|&index| word(index, "THEN"));
            let is_case = word(start, "CASE");
            let has_rest = then.is_some_and(|then| then + 1 < line.tokens.len());
            let is_short = is_if && has_rest && !is_behind_case;
            let colon = match is_short {
                true => None,
                false => (start..line.tokens.len()).find(|&index| line.tokens[index] == COLON),
            };
            let Some(colon) = colon else {
                self.lines.push(line);
                return Ok(());
            };
            if is_if && then.is_some_and(|then| then + 1 == colon) {
                return Err("a ':' cannot stand behind Then");
            }
            if line.place.included.is_some() {
                return Err(
                    "several statements in one line of an included file cannot be compiled yet",
                );
            }
            let rest = line.tokens.split_off(colon + 1);
            line.tokens.truncate(colon);
            let mut next = Line {
                place: line.place,
                tokens: rest,
                parts: Vec::new(),
                apart: line
                    .apart
                    .iter()
                    .filter_map(|token| token.checked_sub(colon + 1))
                    .collect(),
            };
            for &(first, number) in &line.parts {
                match first.checked_sub(colon + 1) {
                    Some(first) if first > 0 => next.parts.push((first, number)),
                    _ if next.parts.is_empty() => next.parts.push((0, number)),
                    _ => next.parts[0].1 = number,
                }
            }
            if counts && !is_case {
                self.counted += 1;
                next.place.number += 1;
                next.parts.iter_mut().for_each(|(_, number)| *number += 1);
            }
            line.parts.retain(|(first, _)| *first <= colon);
            if let (false, Some(&(_, number))) = (counts, line.parts.last()) {
                line.place.number = number;
            }
            if !line.tokens.is_empty() {
                self.lines.push(line);
            }
            is_behind_case = is_case;
            line = next;
        }
        Ok(())
    }
}

/// Whether a line has a statement like `a.b() = 1`.
fn has_empty_arguments(tokens: &[Token]) -> bool {
    let mut depth = 0;
    let mut is_target = true;
    let mut before = [None, None];
    for token in tokens {
        match token {
            Token::Symbol("(") => depth += 1,
            Token::Symbol(")") => depth -= 1,
            Token::Symbol(":") if depth == 0 => is_target = true,
            Token::Symbol("=") if depth == 0 => {
                let is_empty = before == [Some("("), Some(")")];
                if is_target && is_empty {
                    return true;
                }
                is_target = false;
            }
            Token::Symbol(".") => {}
            Token::Word(word, _) if word == "THEN" || word == "ELSE" => is_target = true,
            Token::Word(word, _) if word == "LET" => {}
            Token::Word(word, _) => {
                let is_name = depth > 0 || before[1] == Some(".");
                is_target &= is_name || !super::parser::is_reserved(word);
            }
            _ => is_target &= depth > 0,
        }
        before = [
            before[1],
            match token {
                Token::Symbol(symbol) => Some(*symbol),
                _ => None,
            },
        ];
    }
    false
}

/// Whether the first token is a label. Other words of the language are
/// statements there.
fn starts_with_label(tokens: &[Token]) -> bool {
    matches!(tokens, [Token::Word(name, None), Token::Symbol(":"), ..]
        if !super::parser::is_reserved(name))
}

const NO_END_IF: &str = "%If has no %End If";
/// These are true for the compiler of the client for Windows, and no others.
pub const PLATFORMS: [&str; 2] = ["WIN32", "WINDOWS"];

/// The state between `%If` and `%End If`.
struct Condition {
    /// Whether the current part is compiled.
    is_on: bool,
    was_on: bool,
    has_else: bool,
}

enum Directive {
    If(bool),
    ElseIf(bool),
    Else,
    EndIf,
}

impl Directive {
    fn apply(self, condition: &mut Option<Condition>) -> Result<(), String> {
        const NO_IF: &str = "%If is missing";
        match (self, condition) {
            (Self::If(is_on), condition @ None) => {
                *condition = Some(Condition {
                    is_on,
                    was_on: is_on,
                    has_else: false,
                });
            }
            (Self::If(_), _) => return Err("Notes has no %If inside of another one".into()),
            (Self::EndIf, condition @ Some(_)) => *condition = None,
            (Self::ElseIf(_) | Self::Else, Some(Condition { has_else: true, .. })) => {
                return Err("%Else has to be the last part".into());
            }
            (Self::ElseIf(is_true), Some(condition)) => {
                condition.is_on = is_true && !condition.was_on;
                condition.was_on |= is_true;
            }
            (Self::Else, Some(condition)) => {
                condition.is_on = !condition.was_on;
                condition.has_else = true;
            }
            (_, None) => return Err(NO_IF.into()),
        }
        Ok(())
    }
}

/// Reads the directives that leave out parts of the source.
fn read_condition(text: &str) -> Option<Result<Directive, String>> {
    let text = text.trim_start_matches([' ', '\t']);
    let words = text.split('\'').next()?.to_ascii_uppercase();
    let mut words = words.split([' ', '\t']).filter(|word| !word.is_empty());
    let name = words.next()?;
    let mut platform = || {
        let word = words.next().unwrap_or_default();
        match !word.is_empty() && word.chars().all(is_letter) {
            true => Ok(PLATFORMS.contains(&word)),
            false => Err("the name behind this directive cannot be compiled yet".to_string()),
        }
    };
    let directive = match name {
        "%IF" => platform().map(Directive::If),
        "%ELSEIF" => platform().map(Directive::ElseIf),
        "%ELSE" => Ok(Directive::Else),
        "%ENDIF" => Err("Notes only knows %End If".into()),
        "%END" => match words.next() {
            Some("IF") => Ok(Directive::EndIf),
            _ => return None,
        },
        _ => return None,
    };
    Some(directive.and_then(|directive| match words.next() {
        Some(_) => Err("the end of this line cannot be compiled".into()),
        None => Ok(directive),
    }))
}

/// Returns the name of the file.
fn read_include(text: &str) -> Result<String, String> {
    const NAME: &str = "the name of the file for %INCLUDE is missing";
    let text = text.trim();
    let len = text.find([' ', '\t']).unwrap_or(text.len());
    let directive = text[..len].to_ascii_uppercase();
    if directive != "%INCLUDE" {
        return Err(format!("the directive {directive} cannot be compiled yet"));
    }
    let mut tokens = Vec::new();
    let is_closed = matches!(
        read_line(&text[len..], &mut tokens, &mut Vec::new(), None)?,
        LineEnd::Closed
    );
    match (is_closed, &mut tokens[..]) {
        (true, [Token::Text(name)]) if !name.is_empty() => Ok(std::mem::take(name)),
        (true, [Token::Text(name), _, ..]) if !name.is_empty() => {
            Err("the end of this line cannot be compiled".into())
        }
        _ => Err(NAME.into()),
    }
}

fn is_directive(text: &str, directive: &str) -> bool {
    let words: Vec<_> = text.split_whitespace().collect();
    let found = words.join(" ").to_uppercase();
    found == directive || found.starts_with(&format!("{directive} "))
}

/// A text whose end is in another line: what is there, and the character that
/// ends it.
type OpenText = (String, char);

enum LineEnd {
    Closed,
    /// The next line continues this one.
    Continued,
    /// The text goes on in the next line.
    InText(OpenText),
}

const NO_END: &str = "the text has no end";

fn read_line(
    text: &str,
    tokens: &mut Vec<Token>,
    apart: &mut Vec<usize>,
    open: Option<OpenText>,
) -> Result<LineEnd, String> {
    let mut rest = text;
    if let Some((mut value, end)) = open {
        value.push('\n');
        rest = match read_text(rest, (value, end), tokens) {
            Ok(rest) => rest,
            Err(open) => return Ok(LineEnd::InText(open)),
        };
    }
    loop {
        let before = rest.len();
        rest = rest.trim_start_matches([' ', '\t']);
        let Some(first) = rest.chars().next() else {
            return Ok(LineEnd::Closed);
        };
        let is_apart = rest.len() < before || before == text.len();
        if first == '\'' {
            return Ok(LineEnd::Closed);
        }
        if first == '_' {
            let after = rest[1..].trim_start();
            if after.is_empty() || after.starts_with('\'') {
                return Ok(LineEnd::Continued);
            }
        }
        let digit = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
        if matches!(first, '"' | '|' | '{') {
            let end = if first == '{' { '}' } else { first };
            rest = match read_text(&rest[1..], (String::new(), end), tokens) {
                Ok(rest) => rest,
                Err(_) if end == '"' => return Err(NO_END.into()),
                Err(open) => return Ok(LineEnd::InText(open)),
            };
        } else if digit(rest) || first == '.' && digit(&rest[1..]) {
            rest = read_number(rest, tokens)?;
        } else if first == '&' && rest[1..].starts_with(['H', 'h', 'O', 'o', 'B', 'b']) {
            rest = read_radix(rest, tokens)?;
        } else if tokens.last() == Some(&Token::Symbol(".")) && has_escape(rest) {
            let mut word = String::new();
            let mut letters = rest.chars();
            loop {
                let mut next = letters.clone();
                match next.next() {
                    Some('~') => match next.next().filter(char::is_ascii_graphic) {
                        Some(letter) => word.push(letter),
                        None => return Err("a character is missing behind ~".into()),
                    },
                    Some(letter) if is_letter(letter) => word.push(letter),
                    _ => break,
                }
                letters = next;
            }
            rest = letters.as_str();
            if rest.starts_with(|c| Type::from_suffix(c).is_some()) {
                return Err("this name with ~ cannot be compiled yet".into());
            }
            tokens.push(Token::Word(word.chars().filter_map(upper).collect(), None));
        } else if is_letter(first) {
            let len = rest.find(|c| !is_letter(c)).unwrap_or(rest.len());
            let word: String = rest[..len].chars().filter_map(upper).collect();
            if word == "REM" {
                return Ok(LineEnd::Closed);
            }
            rest = &rest[len..];
            let suffix = rest.chars().next().and_then(Type::from_suffix);
            // Notes reads `a&b` as the variable `a&`, too.
            if suffix.is_some() {
                rest = &rest[1..];
            }
            if rest.starts_with(|c: char| !c.is_ascii()) {
                return Err("this character in a name cannot be compiled yet".into());
            }
            tokens.push(Token::Word(word, suffix));
        } else if let Some(symbol) = SYMBOLS.iter().find(|symbol| rest.starts_with(**symbol)) {
            rest = &rest[symbol.len()..];
            tokens.push(Token::Symbol(match *symbol {
                "=<" => "<=",
                "=>" => ">=",
                "><" => "<>",
                symbol => symbol,
            }));
        } else if first == ':' {
            rest = &rest[1..];
            tokens.push(Token::Symbol(":"));
        } else if first == '.' {
            rest = &rest[1..];
            if is_apart {
                apart.push(tokens.len());
            }
            tokens.push(Token::Symbol("."));
        } else {
            return Err(format!("'{first}' cannot be compiled yet"));
        }
    }
}

fn matches_word(tokens: &[Token], word: &str) -> bool {
    let is_word = |token: &Token| matches!(token, Token::Word(found, _) if found == word);
    tokens.iter().any(is_word)
}

/// Whether a character belongs to a name. Notes allows all beyond ASCII there,
/// but it is only known for letters what their upper case is.
fn is_letter(letter: char) -> bool {
    letter == '_' || letter.is_alphanumeric() && (letter.is_ascii() || upper(letter).is_some())
}

/// Whether a name follows with `~`, which makes the next character a part of it.
fn has_escape(text: &str) -> bool {
    let other = text.find(|letter| !is_letter(letter));
    other.is_some_and(|other| text[other..].starts_with('~'))
}

/// Reads up to the end of a text and returns what follows, or else the text up
/// to here. Two of the characters that end it are one in the text.
fn read_text<'a>(
    text: &'a str,
    (mut value, end): OpenText,
    tokens: &mut Vec<Token>,
) -> Result<&'a str, OpenText> {
    let mut chars = text.char_indices().peekable();
    while let Some((position, char)) = chars.next() {
        if char != end {
            value.push(char);
        } else if chars.next_if(|&(_, next)| next == end).is_some() {
            value.push(end);
        } else {
            tokens.push(Token::Text(value));
            return Ok(&text[position + 1..]);
        }
    }
    Err((value, end))
}

fn read_number<'a>(text: &'a str, tokens: &mut Vec<Token>) -> Result<&'a str, String> {
    const TOO_LARGE: &str = "the number is too large";
    let digits = |from: usize| {
        text[from..]
            .find(|c: char| !c.is_ascii_digit())
            .map_or(text.len(), |len| from + len)
    };
    let mut len = digits(0);
    let mut whole = true;
    if text[len..].starts_with('.') {
        len = digits(len + 1);
        whole = false;
    }
    if text[len..].starts_with(['E', 'e']) {
        let sign = usize::from(text[len + 1..].starts_with(['+', '-']));
        let end = digits(len + 1 + sign);
        if end > len + 1 + sign {
            len = end;
            whole = false;
        }
    }
    let number: f64 = text[..len].parse().map_err(|_| TOO_LARGE)?;
    let rest = &text[len..];
    let suffix = rest.chars().next().and_then(Type::from_suffix);
    let value = match suffix {
        None if whole && number <= 32_767.0 => Value::Integer(number as i16),
        None if whole && number <= 2_147_483_647.0 => Value::Long(number as i32),
        None => Value::Double(number),
        Some(Type::String) => return Err("a number cannot end with '$'".into()),
        Some(type_) => Value::Double(number).convert(type_)?,
    };
    tokens.push(Token::Number(value));
    Ok(&rest[usize::from(suffix.is_some())..])
}

/// `&HFF`, `&O17` or `&B101`
fn read_radix<'a>(text: &'a str, tokens: &mut Vec<Token>) -> Result<&'a str, String> {
    let radix = match text.as_bytes()[1].to_ascii_uppercase() {
        b'H' => 16,
        b'O' => 8,
        _ => 2,
    };
    let digits = &text[2..];
    let len = digits
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(digits.len());
    let number = u32::from_str_radix(&digits[..len], radix)
        .map_err(|_| "this number cannot be read".to_string())?;
    let rest = &digits[len..];
    let suffix = rest.chars().next().and_then(Type::from_suffix);
    let rest = &rest[usize::from(suffix.is_some())..];
    if rest.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return Err("this number cannot be read".into());
    }
    tokens.push(Token::Number(match (u16::try_from(number), suffix) {
        (Ok(number), None | Some(Type::Integer)) => Value::Integer(number as i16),
        (_, None | Some(Type::Long)) => Value::Long(number as i32),
        (Err(_), Some(Type::Integer)) => return Err("the number is too large".into()),
        _ => return Err("this number cannot be compiled yet".into()),
    }));
    Ok(rest)
}

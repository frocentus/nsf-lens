//! Divides JavaScript into words and signs.

use super::parser::{fail, Stop};
use super::Dialect;

/// Stands for a part that an XPage calculates before the browser sees the script.
pub(super) const COMPUTED: char = '\u{E000}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    End,
    /// A name or a word of the language.
    Word,
    /// `#name` in a class.
    Private,
    Number,
    Text,
    /// A backquote, where a template begins.
    Template,
    Sign,
}

/// A part of the script, with its place in characters.
#[derive(Debug, Clone, Copy)]
pub(super) struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    /// Whether it is the first one of a line.
    pub is_first: bool,
}

pub(super) struct Lexer {
    pub text: Vec<char>,
    pub at: usize,
    pub dialect: Dialect,
    /// Whether a part outside of texts is calculated later.
    pub is_computed: bool,
}

/// All signs, the longer ones first.
const SIGNS: [&str; 57] = [
    ">>>=", "...", "===", "!==", "**=", "<<=", ">>=", ">>>", "&&=", "||=", "??=", "=>", "==", "!=",
    "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "<<", ">>", "**", "{", "}", "(", ")", "[", "]", ";", ",", "<", ">", "+", "-", "*", "/", "%",
    "&", "|", "^", "!", "~", "?", ":", "=", ".",
];
/// Those that server JavaScript does not have.
const NEWER_SIGNS: [&str; 9] = ["...", "**=", "&&=", "||=", "??=", "=>", "??", "?.", "**"];

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

/// Signs that word processors put into scripts. Letters of all languages can be in
/// names, and not everything that is a letter is known here.
fn is_no_letter(c: char) -> bool {
    matches!(c, '\u{A1}'..='\u{A9}' | '\u{AB}'..='\u{B4}' | '\u{B6}' | '\u{B8}' | '\u{B9}'
        | '\u{BB}'..='\u{BF}' | '\u{D7}' | '\u{F7}' | '\u{200E}'..='\u{203E}'
        | '\u{2041}'..='\u{2053}' | '\u{2055}'..='\u{205E}' | '\u{20A0}'..='\u{20BF}'
        | '\u{2190}'..='\u{23FF}' | '\u{2500}'..='\u{27BF}')
}

fn begins_word(c: char) -> bool {
    c.is_ascii_alphabetic()
        || matches!(c, '_' | '$' | '\\')
        || !c.is_ascii() && !is_space(c) && !is_no_letter(c)
}

fn continues_word(c: char) -> bool {
    begins_word(c) || c.is_ascii_digit()
}

impl Lexer {
    pub fn new(source: &str, dialect: Dialect) -> Self {
        let text: Vec<char> = source.chars().collect();
        let mut at = 0;
        if text.starts_with(&['#', '!']) && dialect == Dialect::Browser {
            at = text
                .iter()
                .position(|c| is_line_end(*c))
                .unwrap_or(text.len());
        }
        Self {
            text,
            at,
            dialect,
            is_computed: false,
        }
    }

    fn peek(&self, ahead: usize) -> Option<char> {
        self.text.get(self.at + ahead).copied()
    }

    fn sees(&self, text: &str) -> bool {
        let mut rest = self.text[self.at..].iter();
        text.chars().all(|c| rest.next() == Some(&c))
    }

    fn skip_line(&mut self) {
        while self.peek(0).is_some_and(|c| !is_line_end(c)) {
            self.at += 1;
        }
    }

    /// Skips spaces and comments; returns whether a line ended.
    fn skip(&mut self) -> Result<bool, Stop> {
        let mut is_first = self.at == 0;
        while let Some(c) = self.peek(0) {
            if is_line_end(c) {
                is_first = true;
                self.at += 1;
            } else if is_space(c) {
                self.at += 1;
            } else if self.sees("//") {
                self.skip_line();
            } else if self.sees("/*") {
                let start = self.at;
                self.at += 2;
                while !self.sees("*/") {
                    match self.peek(0) {
                        Some(c) => is_first |= is_line_end(c),
                        None => return Err(fail(start..start + 2, "this comment has no end")),
                    }
                    self.at += 1;
                }
                self.at += 2;
            } else if self.dialect == Dialect::Browser
                && (self.sees("<!--") || is_first && self.sees("-->"))
            {
                // Old pages hide their scripts from older browsers.
                self.skip_line();
            } else {
                break;
            }
        }
        Ok(is_first)
    }

    pub fn next(&mut self) -> Result<Token, Stop> {
        let is_first = self.skip()?;
        let start = self.at;
        let token = |kind, end| Token {
            kind,
            start,
            end,
            is_first,
        };
        let Some(c) = self.peek(0) else {
            return Ok(token(Kind::End, start));
        };
        let after = self.peek(1);
        if c.is_ascii_digit() || c == '.' && after.is_some_and(|c| c.is_ascii_digit()) {
            self.number()?;
            return Ok(token(Kind::Number, self.at));
        }
        if matches!(c, '"' | '\'') {
            self.quoted(c)?;
            return Ok(token(Kind::Text, self.at));
        }
        let is_server = self.dialect == Dialect::Server;
        if begins_word(c) && !(is_server && c == '\\') {
            self.word()?;
            return Ok(token(Kind::Word, self.at));
        }
        // The engine takes `@` alone and `@1` as names, too.
        if c == '@' && is_server {
            self.at += 1;
            self.word()?;
            return Ok(token(Kind::Word, self.at));
        }
        if c == '#' && !is_server && after.is_some_and(begins_word) {
            self.at += 1;
            self.word()?;
            return Ok(token(Kind::Private, self.at));
        }
        if c == '`' && !is_server {
            self.at += 1;
            return Ok(token(Kind::Template, self.at));
        }
        let found = SIGNS
            .iter()
            .filter(|s| !(is_server && NEWER_SIGNS.contains(s)));
        let mut found = found.filter(|s| self.sees(s));
        // `a?.5:b` is no optional member.
        let is_condition = c == '?' && self.peek(2).is_some_and(|c| c.is_ascii_digit());
        let sign = found.find(|s| !(**s == "?." && is_condition));
        match sign {
            Some(sign) => {
                self.at += sign.len();
                Ok(token(Kind::Sign, self.at))
            }
            None => Err(fail(
                start..start + 1,
                &format!("the character {c} is not possible here"),
            )),
        }
    }

    fn word(&mut self) -> Result<(), Stop> {
        while let Some(c) = self.peek(0).filter(|c| continues_word(*c)) {
            self.is_computed |= c == COMPUTED;
            if c == '\\' {
                let start = self.at;
                self.at += 1;
                if self.dialect == Dialect::Server || self.peek(0) != Some('u') || !self.escape() {
                    return Err(fail(
                        start..start + 1,
                        "the character \\ is not possible here",
                    ));
                }
            } else {
                self.at += 1;
            }
        }
        Ok(())
    }

    /// Skips what follows a backslash; returns whether it is complete.
    fn escape(&mut self) -> bool {
        let is_hex = |c: Option<char>| c.is_some_and(|c| c.is_ascii_hexdigit());
        let c = self.peek(0);
        self.at += usize::from(c.is_some());
        let count = match c {
            Some('u') if self.peek(0) == Some('{') => {
                self.at += 1;
                let start = self.at;
                while is_hex(self.peek(0)) {
                    self.at += 1;
                }
                let is_complete = self.at > start && self.peek(0) == Some('}');
                self.at += usize::from(is_complete);
                return is_complete;
            }
            Some('u') => 4,
            Some('x') => 2,
            // A line that goes on in the next one.
            Some('\r') if self.peek(0) == Some('\n') => {
                self.at += 1;
                0
            }
            Some(_) => 0,
            None => return false,
        };
        let is_complete = (0..count).all(|i| is_hex(self.peek(i)));
        self.at += if is_complete { count } else { 0 };
        is_complete
    }

    fn quoted(&mut self, quote: char) -> Result<(), Stop> {
        let start = self.at;
        self.at += 1;
        loop {
            match self.peek(0) {
                Some(c) if c == quote => {
                    self.at += 1;
                    return Ok(());
                }
                Some('\\') => {
                    let begin = self.at;
                    self.at += 1;
                    // On the server, no text goes on in the next line.
                    if self.dialect == Dialect::Server && self.peek(0).is_some_and(is_line_end) {
                        return Err(fail(start..begin, "this text has no end"));
                    }
                    // The server takes other characters as they are.
                    if !self.escape() && self.peek(0).is_some() && self.dialect == Dialect::Browser
                    {
                        let message = "hexadecimal digits are missing here";
                        return Err(fail(begin..begin + 2, message));
                    }
                }
                Some('\n' | '\r') | None => {
                    return Err(fail(start..self.at, "this text has no end"));
                }
                Some(_) => self.at += 1,
            }
        }
    }

    /// Reads a number for the server, where anything can follow without a space. What
    /// is no part of the number is read as the next word.
    fn server_number(&mut self) {
        let start = self.at;
        let skip = |lexer: &mut Self, radix: u32| {
            while lexer.peek(0).is_some_and(|c| c.is_digit(radix)) {
                lexer.at += 1;
            }
        };
        if self.peek(0) == Some('0') && matches!(self.peek(1), Some('x' | 'X')) {
            if self.peek(2).is_some_and(|c| c.is_ascii_hexdigit()) {
                self.at += 2;
                skip(self, 16);
            } else {
                self.at += 1;
            }
            return;
        }
        skip(self, 10);
        let mut is_whole = true;
        if self.peek(0) == Some('.') {
            self.at += 1;
            is_whole = false;
            skip(self, 10);
        }
        let sign = usize::from(matches!(self.peek(1), Some('+' | '-')));
        let has_power = matches!(self.peek(0), Some('e' | 'E'))
            && self.peek(1 + sign).is_some_and(|c| c.is_ascii_digit());
        if has_power {
            self.at += 1 + sign;
            is_whole = false;
            skip(self, 10);
        }
        let digits = &self.text[start..self.at];
        if is_whole && digits[0] == '0' {
            // `08` is the octal number `0` with `8` behind it.
            let end = digits.iter().position(|c| !c.is_digit(8));
            if let Some(end) = end {
                self.at = start + end;
                return;
            }
        }
        // The type, as in Java.
        if matches!(self.peek(0), Some('d' | 'D' | 'f' | 'F' | 'l' | 'L')) {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Result<(), Stop> {
        if self.dialect == Dialect::Server {
            self.server_number();
            return Ok(());
        }
        let start = self.at;
        let digits = |lexer: &mut Self, radix: u32| {
            let begin = lexer.at;
            while lexer.peek(0).is_some_and(|c| c.is_digit(radix))
                || lexer.at > begin
                    && lexer.peek(0) == Some('_')
                    && lexer.peek(1).is_some_and(|c| c.is_digit(radix))
            {
                lexer.at += 1;
            }
            lexer.at > begin
        };
        let radix = match (self.peek(0), self.peek(1)) {
            (Some('0'), Some('x' | 'X')) => 16,
            (Some('0'), Some('o' | 'O')) => 8,
            (Some('0'), Some('b' | 'B')) => 2,
            _ => 10,
        };
        let mut is_complete = true;
        if radix == 10 {
            let is_old =
                self.peek(0) == Some('0') && self.peek(1).is_some_and(|c| c.is_ascii_digit());
            digits(self, 10);
            // `010.toString()` is possible, as it is an octal number.
            let is_octal = is_old && self.text[start..self.at].iter().all(|c| *c < '8');
            if self.peek(0) == Some('.') && !is_octal {
                self.at += 1;
                digits(self, 10);
            }
            if matches!(self.peek(0), Some('e' | 'E')) {
                let sign = usize::from(matches!(self.peek(1), Some('+' | '-')));
                let has_digits = self.peek(1 + sign).is_some_and(|c| c.is_ascii_digit());
                if has_digits {
                    self.at += 1 + sign;
                    digits(self, 10);
                } else {
                    is_complete = false;
                }
            }
        } else {
            self.at += 2;
            is_complete = digits(self, radix);
        }
        if self.peek(0) == Some('n') {
            self.at += 1;
        }
        let has_more = self
            .peek(0)
            .is_some_and(|c| continues_word(c) && c != COMPUTED);
        if !is_complete || has_more {
            while self.peek(0).is_some_and(continues_word) {
                self.at += 1;
            }
            return Err(fail(start..self.at, "this is no number"));
        }
        Ok(())
    }

    /// Reads a regular expression whose first slash is at `start`.
    pub fn regular_expression(&mut self, start: usize) -> Result<(), Stop> {
        self.at = start + 1;
        let mut is_class = false;
        loop {
            match self.peek(0) {
                None => break,
                Some(c) if is_line_end(c) => break,
                Some('\\') if self.peek(1).is_some_and(|c| !is_line_end(c)) => self.at += 2,
                Some('/') if !is_class => {
                    self.at += 1;
                    let flags = self.at;
                    while self.peek(0).is_some_and(continues_word) {
                        self.at += 1;
                    }
                    let given = &self.text[flags..self.at];
                    let is_known =
                        |i: usize| "dgimsuvy".contains(given[i]) && !given[..i].contains(&given[i]);
                    if self.dialect == Dialect::Browser && !(0..given.len()).all(is_known) {
                        let message = "these letters are not possible behind a regular expression";
                        return Err(fail(flags..self.at, message));
                    }
                    return Ok(());
                }
                Some(c) => {
                    is_class = c == '[' || is_class && c != ']';
                    self.at += 1;
                }
            }
        }
        Err(fail(start..self.at, "this regular expression has no end"))
    }

    /// Reads a part of a template, up to its end or to `${`. Returns whether it
    /// ends there. `start` is where the template begins.
    pub fn template_part(&mut self, start: usize) -> Result<bool, Stop> {
        loop {
            match self.peek(0) {
                Some('`') => {
                    self.at += 1;
                    return Ok(true);
                }
                Some('$') if self.peek(1) == Some('{') => {
                    self.at += 2;
                    return Ok(false);
                }
                Some('\\') => self.at += 2,
                Some(_) => self.at += 1,
                None => return Err(fail(start..start + 1, "this text has no end")),
            }
        }
    }
}

//! Divides the source into statements and these into tokens.

use super::types::{Type, Value};
use super::CompileError;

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

/// A line of the source, together with the lines that continue it.
#[derive(Debug)]
pub struct Line {
    /// The number of the last line, from 1.
    pub number: u16,
    pub tokens: Vec<Token>,
}

/// A part of the source, such as `(Options)` or a procedure.
pub struct Section {
    pub name: String,
    pub line: u16,
}

const SYMBOLS: [&str; 20] = [
    "<=", ">=", "<>", "=<", "=>", "><", "+", "-", "*", "/", "\\", "^", "&", "=", "<", ">", "(",
    ")", ",", ";",
];

pub fn read(source: &str) -> Result<(Vec<Line>, Vec<Section>), CompileError> {
    let mut lines = Vec::new();
    let mut sections = Vec::new();
    let mut tokens = Vec::new();
    let mut remark = false;
    for (index, text) in source.split('\n').enumerate() {
        let number = u16::try_from(index + 1)
            .ok()
            .filter(|&number| number < 0xFF00)
            .ok_or_else(|| CompileError::new(index + 1, "the script has too many lines"))?;
        let error = |message: &str| CompileError::new(index + 1, message);
        let text = text.strip_suffix('\r').unwrap_or(text);
        if remark {
            remark = !is_directive(text, "%END REM");
            continue;
        }
        if tokens.is_empty() {
            if let Some(mark) = text.strip_prefix(MARK) {
                let name = mark
                    .split(':')
                    .nth(1)
                    .ok_or_else(|| error("the mark of this part has no name"))?;
                sections.push(Section {
                    name: name.to_string(),
                    line: number,
                });
                continue;
            }
            if is_directive(text, "%REM") {
                remark = true;
                continue;
            }
            if text.trim_start().starts_with('%') {
                return Err(error("directives such as %INCLUDE cannot be compiled yet"));
            }
        }
        let continues = read_line(text, &mut tokens).map_err(|message| error(&message))?;
        if !continues && !tokens.is_empty() {
            lines.push(Line {
                number,
                tokens: std::mem::take(&mut tokens),
            });
        }
    }
    match tokens.is_empty() {
        true => Ok((lines, sections)),
        false => Err(CompileError::new(
            source.lines().count(),
            "the last line cannot be continued",
        )),
    }
}

fn is_directive(text: &str, directive: &str) -> bool {
    let words: Vec<_> = text.split_whitespace().collect();
    let found = words.join(" ").to_uppercase();
    found == directive || found.starts_with(&format!("{directive} "))
}

/// Returns whether the next line continues this one.
fn read_line(text: &str, tokens: &mut Vec<Token>) -> Result<bool, String> {
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        let Some(first) = rest.chars().next() else {
            return Ok(false);
        };
        if first == '\'' {
            return Ok(false);
        }
        if first == '_' {
            let after = rest[1..].trim_start();
            if after.is_empty() || after.starts_with('\'') {
                return Ok(true);
            }
        }
        let digit = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
        if first == '"' {
            rest = read_text(&rest[1..], '"', tokens)?;
        } else if first == '|' {
            rest = read_text(&rest[1..], '|', tokens)?;
        } else if first == '{' {
            rest = read_text(&rest[1..], '}', tokens)?;
        } else if digit(rest) || first == '.' && digit(&rest[1..]) {
            rest = read_number(rest, tokens)?;
        } else if first == '&' && rest[1..].starts_with(['H', 'h', 'O', 'o', 'B', 'b']) {
            rest = read_radix(rest, tokens)?;
        } else if first.is_ascii_alphabetic() || first == '_' {
            let len = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(rest.len());
            let word = rest[..len].to_ascii_uppercase();
            if word == "REM" {
                return Ok(false);
            }
            rest = &rest[len..];
            let suffix = rest.chars().next().and_then(Type::from_suffix);
            // Notes reads `a&b` as the variable `a&`, too.
            if suffix.is_some() {
                rest = &rest[1..];
            }
            if rest.starts_with(|c: char| !c.is_ascii()) {
                return Err("names with letters other than A to Z cannot be compiled yet".into());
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
            tokens.push(Token::Symbol("."));
        } else {
            return Err(format!("'{first}' cannot be compiled yet"));
        }
    }
}

/// Reads up to the end of a text. Two such characters are one in the text.
fn read_text<'a>(text: &'a str, end: char, tokens: &mut Vec<Token>) -> Result<&'a str, String> {
    let mut value = String::new();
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
    match end {
        '"' => Err("the text has no end".into()),
        _ => Err("texts with several lines cannot be compiled yet".into()),
    }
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
    if rest.starts_with(|c: char| c.is_ascii_alphanumeric() || Type::from_suffix(c).is_some()) {
        return Err("this number cannot be compiled yet".into());
    }
    tokens.push(Token::Number(match u16::try_from(number) {
        Ok(number) => Value::Integer(number as i16),
        Err(_) => Value::Long(number as i32),
    }));
    Ok(rest)
}

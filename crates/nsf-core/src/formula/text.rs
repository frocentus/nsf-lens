//! Functions for texts.

use std::collections::HashSet;

use super::functions::Call;
use super::value::{FormulaError, Outcome, Problem, Value, MAX_SIZE};
use crate::decode_lmbcs;

/// The byte at which character `count` starts, or the end of the text.
fn offset(text: &str, count: i64) -> usize {
    match usize::try_from(count) {
        Ok(count) => text.char_indices().nth(count).map_or(text.len(), |c| c.0),
        Err(_) => 0,
    }
}

/// The last `count` characters start here.
fn offset_from_end(text: &str, count: i64) -> usize {
    match usize::try_from(count) {
        Ok(0) | Err(_) => text.len(),
        Ok(count) => text.char_indices().nth_back(count - 1).map_or(0, |c| c.0),
    }
}

/// The start or end of a piece: a number of characters or a text to look for.
enum Place<'a> {
    Count(i64),
    Text(&'a str),
}

impl<'a> Place<'a> {
    fn read(value: &'a Value) -> Result<Self, FormulaError> {
        match value {
            Value::Number(_) => value.count().map(Self::Count),
            _ => value.first_text().map(Self::Text),
        }
    }
}

/// Everything before the first occurrence of `separator`, if there is one.
fn split<'a>(text: &'a str, separator: &str, last: bool) -> Option<(&'a str, &'a str)> {
    match (separator.is_empty(), last) {
        (true, _) => None,
        (_, false) => text.split_once(separator),
        (_, true) => text.rsplit_once(separator),
    }
}

fn left<'a>(text: &'a str, place: &Place<'_>) -> &'a str {
    match place {
        Place::Count(count) if *count < 0 => text,
        Place::Count(count) => &text[..offset(text, *count)],
        Place::Text(separator) => split(text, separator, false).map_or("", |s| s.0),
    }
}

fn right<'a>(text: &'a str, place: &Place<'_>) -> &'a str {
    match place {
        Place::Count(count) if *count < 0 => text,
        Place::Count(count) => &text[offset_from_end(text, *count)..],
        Place::Text(separator) => split(text, separator, false).map_or("", |s| s.1),
    }
}

fn left_back<'a>(text: &'a str, place: &Place<'_>) -> &'a str {
    match place {
        Place::Count(count) if *count < 0 => "",
        Place::Count(count) => &text[..offset_from_end(text, *count)],
        Place::Text(separator) => split(text, separator, true).map_or("", |s| s.0),
    }
}

fn right_back<'a>(text: &'a str, place: &Place<'_>) -> &'a str {
    match place {
        Place::Count(count) if *count < 0 => "",
        Place::Count(count) => &text[offset(text, *count)..],
        Place::Text(separator) => split(text, separator, true).map_or("", |s| s.1),
    }
}

/// A piece that starts at a place and has a length or ends at another text.
fn middle<'a>(text: &'a str, start: &Place<'_>, end: &Place<'_>) -> &'a str {
    // What lies before the start, and what behind it.
    let (before, after) = match start {
        Place::Count(count) if *count < 0 => return "",
        Place::Count(count) => text.split_at(offset(text, *count)),
        Place::Text(start) => match split(text, start, false) {
            Some(parts) => parts,
            None => return "",
        },
    };
    match end {
        Place::Count(count) if *count < 0 => right(before, &Place::Count(-count)),
        Place::Count(count) => left(after, &Place::Count(*count)),
        Place::Text("") => match start {
            Place::Count(1..) => after,
            _ => "",
        },
        Place::Text(end) => split(after, end, false).map_or(after, |s| s.0),
    }
}

/// Like [`middle`], but the start is counted or searched from the end, and a
/// piece that ends at a text lies in front of the start.
fn middle_back<'a>(text: &'a str, start: &Place<'_>, end: &Place<'_>) -> &'a str {
    let length = text.chars().count() as i64;
    let (before, after, at_text) = match start {
        Place::Text(start) => match split(text, start, true) {
            Some((before, after)) => (before, after, true),
            None => return "",
        },
        Place::Count(0) => (text, "", false),
        // Counted beyond the start, a piece ends with the first character.
        Place::Count(count) if *count >= length && matches!(end, Place::Text(_)) => {
            (left(text, &Place::Count(1)), "", false)
        }
        Place::Count(count) if *count < 0 => {
            let (before, after) = text.split_at(offset(text, 1 - count));
            (before, after, false)
        }
        Place::Count(count) => {
            let place = (length - count + 1).max(0);
            let (before, after) = text.split_at(offset(text, place));
            (before, after, false)
        }
    };
    match (start, end) {
        (Place::Count(1), Place::Count(..=-1)) => "",
        (_, Place::Count(count)) if *count < 0 => right(before, &Place::Count(-count)),
        (_, Place::Count(count)) => left(after, &Place::Count(*count)),
        (Place::Count(count), Place::Text(end)) => {
            if *count < 0 {
                return "";
            }
            match end.is_empty() && *count <= length {
                true => "",
                false => split(before, end, true).map_or(before, |s| s.1),
            }
        }
        (_, Place::Text("")) if at_text => "",
        (_, Place::Text(end)) => split(before, end, true).map_or(before, |s| s.1),
    }
}

/// Word number `number`, counted from the end if it is negative.
fn word<'a>(text: &'a str, separator: &str, number: i64) -> &'a str {
    if separator.is_empty() {
        return "";
    }
    let index = |n: i64| usize::try_from(n - 1).unwrap_or(0);
    let found = match number < 0 {
        true => text.rsplit(separator).nth(index(-number)),
        false => text.split(separator).nth(index(number)),
    };
    found.unwrap_or("")
}

fn proper_case(text: &str) -> String {
    let mut before = ' ';
    let change = |c: char| {
        let inside = before.is_alphabetic() || before == '\'';
        before = c;
        match inside {
            true => single_case(c, char::to_lowercase),
            false => single_case(c, char::to_uppercase),
        }
    };
    text.chars().map(change).collect()
}

fn soundex(text: &str) -> String {
    let code = |c: char| match c.to_ascii_uppercase() {
        'B' | 'F' | 'P' | 'V' => Some('1'),
        'C' | 'G' | 'J' | 'K' | 'Q' | 'S' | 'X' | 'Z' => Some('2'),
        'D' | 'T' => Some('3'),
        'L' => Some('4'),
        'M' | 'N' => Some('5'),
        'R' => Some('6'),
        _ => None,
    };
    let mut letters = text.chars();
    let first = letters.next().unwrap_or('?');
    let mut result = String::from(single_case(first, char::to_uppercase));
    let mut last = code(first);
    for letter in letters.take_while(|c| c.is_alphabetic()) {
        let next = code(letter);
        if let Some(digit) = next.filter(|_| next != last) {
            result.push(digit);
        }
        // Letters with the same number count once, also across H and W.
        if !matches!(letter.to_ascii_uppercase(), 'H' | 'W') {
            last = next;
        }
    }
    result.chars().chain("000".chars()).take(4).collect()
}

/// `a b  c` for `  a b    c `: single spaces, none at the ends.
fn trim(text: &str) -> String {
    let words = text.split(' ').filter(|w| !w.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

impl Call<'_> {
    pub(super) fn text(&self) -> Outcome {
        let each = |f: &dyn Fn(&str) -> String| {
            let list = self.values[0].texts()?.iter();
            Ok(Value::Text(list.map(|text| f(text)).collect()))
        };
        let any = |f: fn(&str, &str) -> bool| {
            let (texts, parts) = (self.values[0].texts()?, self.values[1].texts()?);
            let mut texts = texts.iter();
            let found = texts.any(|text| parts.iter().any(|part| f(text, part)));
            Ok(Value::truth(found))
        };
        match (self.name, self.values.len()) {
            ("Text", 1 | 2) => self.format(),
            ("Name", _) => self.part_of_name(),
            ("Left" | "Right" | "LeftBack" | "RightBack", 2) => {
                self.values[0].texts()?;
                let place = Place::read(&self.values[1])?;
                match self.name {
                    "Left" => each(&|t| left(t, &place).into()),
                    "Right" => each(&|t| right(t, &place).into()),
                    "LeftBack" => each(&|t| left_back(t, &place).into()),
                    _ => each(&|t| right_back(t, &place).into()),
                }
            }
            ("Middle" | "MiddleBack", 3) => {
                self.values[0].texts()?;
                let start = Place::read(&self.values[1])?;
                let end = Place::read(&self.values[2])?;
                match self.name {
                    "Middle" => each(&|t| middle(t, &start, &end).into()),
                    _ => each(&|t| middle_back(t, &start, &end).into()),
                }
            }
            ("Word", 3) => {
                self.values[0].texts()?;
                let separator = self.values[1].first_text()?;
                let number = self.values[2].count()?;
                each(&|t| word(t, separator, number).into())
            }
            ("UpperCase", 1) => each(&|t| change_case(t, char::to_uppercase)),
            ("LowerCase", 1) => each(&|t| change_case(t, char::to_lowercase)),
            ("ProperCase", 1) => each(&proper_case),
            ("Soundex", 1) => each(&soundex),
            ("FileDir", 1) => each(&|path| {
                let end = path.rfind(['\\', '/']).map_or(0, |i| i + 1);
                path[..end].into()
            }),
            ("Trim", 1) => {
                let list = self.values[0].texts()?.iter().map(|t| trim(t));
                Ok(Value::Text(list.filter(|t| !t.is_empty()).collect()).settle())
            }
            ("Length", 1) if self.keywords.is_empty() => {
                let list = self.values[0].texts()?.iter();
                let lengths = list.map(|t| t.chars().count() as f64);
                Ok(Value::Number(lengths.collect()))
            }
            ("Ascii", 1) => each(&|text| {
                let plain = text.chars().map(|c| match c {
                    'ä' => 'a',
                    'ö' => 'o',
                    'ü' => 'u',
                    'Ä' => 'A',
                    'Ö' => 'O',
                    'Ü' => 'U',
                    c => base_letter(c),
                });
                let plain: Vec<char> = plain.collect();
                let foreign = plain.iter().any(|c| !c.is_ascii());
                match foreign && self.has("AllInRange") {
                    true => String::new(),
                    false => {
                        let plain = plain.into_iter();
                        plain.map(|c| if c.is_ascii() { c } else { '?' }).collect()
                    }
                }
            }),
            ("Char", 1) => {
                let list = self.values[0].numbers()?.iter();
                let characters = list.map(|n| match (*n as i64 & 0xFF) as u8 {
                    0 => "\n".to_string(),
                    code @ 1..=0x7F => char::from(code).to_string(),
                    code => decode_lmbcs(&[code]),
                });
                Ok(Value::Text(characters.collect()))
            }
            ("Contains", 2) => any(|text, part| text.contains(part)),
            ("Begins", 2) => any(|text, part| text.starts_with(part)),
            ("Ends", 2) => any(|text, part| text.ends_with(part)),
            ("Matches", 2) => {
                let texts = self.values[0].texts()?;
                let patterns = self.values[1].texts()?;
                let mut found = false;
                for pattern in patterns {
                    let pattern = Pattern::read(pattern).ok_or(FormulaError::PATTERN)?;
                    for text in texts {
                        found |= pattern.matches(text);
                    }
                }
                Ok(Value::truth(found))
            }
            ("Like", 2 | 3) => {
                let texts = self.values[0].texts()?;
                let patterns = self.values[1].texts()?;
                let escape = match self.values.get(2) {
                    Some(value) => value.first_text()?.chars().next(),
                    None => None,
                };
                let patterns = patterns.iter().map(|p| like(p, escape));
                let patterns: Vec<Vec<Piece>> = patterns.collect();
                let mut texts = texts.iter();
                let found = texts.any(|t| patterns.iter().any(|p| fits(p, t, true)));
                Ok(Value::truth(found))
            }
            ("ReplaceSubstring", 3) => {
                let texts = self.values[0].texts()?;
                let (from, to) = (self.values[1].texts()?, self.values[2].texts()?);
                let mut result = Vec::new();
                for text in texts {
                    let mut text = text.clone();
                    for (index, from) in from.iter().enumerate() {
                        let to = to.get(index).or(to.last()).map_or("", |t| t);
                        if !from.is_empty() {
                            text = text.replace(from.as_str(), to);
                        }
                        if text.len() > MAX_SIZE {
                            return Err(Problem::TooExpensive);
                        }
                    }
                    result.push(text);
                }
                Ok(Value::Text(result))
            }
            ("Repeat", 2 | 3) => {
                let texts = self.values[0].texts()?;
                let once_or = |count: i64| usize::try_from(count).unwrap_or(1);
                let count = once_or(self.values[1].count()?);
                let limit = match self.values.get(2) {
                    Some(limit) => once_or(limit.count()?),
                    None => usize::MAX,
                };
                let size = self.values[0].size().saturating_mul(count.min(limit));
                if size > MAX_SIZE * 32 {
                    return Err(Problem::TooExpensive);
                }
                let repeat = |text: &String| {
                    let length = text.chars().count().max(1);
                    let count = count.min((limit / length).saturating_add(1));
                    text.repeat(count).chars().take(limit).collect()
                };
                Ok(Value::Text(texts.iter().map(repeat).collect()))
            }
            ("Implode", 1 | 2) => {
                let list = self.values[0].texts()?;
                let separator = match self.values.get(1) {
                    _ if list.len() < 2 => "",
                    Some(separator) => separator.first_text()?,
                    None => " ",
                };
                if separator.len().saturating_mul(list.len()) > MAX_SIZE {
                    return Err(Problem::TooExpensive);
                }
                Ok(Value::text(list.join(separator)))
            }
            ("Explode", 1..=4) => self.explode(),
            ("Keywords", 2 | 3) => self.known_words(),
            ("URLEncode" | "URLDecode", 2) => {
                let set = self.values[0].first_text()?;
                if !set.eq_ignore_ascii_case("UTF-8") {
                    return Err(Problem::Unsupported);
                }
                let list = self.values[1].texts()?.iter();
                Ok(Value::Text(match self.name {
                    "URLEncode" => list.map(|t| url_encode(t)).collect(),
                    _ => list.map(|t| url_decode(t)).collect(),
                }))
            }
            _ => Err(Problem::Unsupported),
        }
    }

    /// The words of a list that occur in texts, in the order of the list.
    fn known_words(&self) -> Outcome {
        let texts = self.values[0].texts()?;
        let separators = match self.values.get(2) {
            Some(separators) => Some(separators.first_text()?),
            None => None,
        };
        let mut found = HashSet::new();
        let words = self.values[1].texts()?;
        for text in texts {
            match separators {
                Some("") => found.extend(words.iter().filter(|w| text.contains(&***w)).cloned()),
                // With separators of its own, a word must have one before it.
                Some(set) => found.extend(text.split(|c| set.contains(c)).skip(1).map(Into::into)),
                None => found.extend(
                    text.split(|c| "?.,!;:[]{}<>() ".contains(c))
                        .map(Into::into),
                ),
            }
        }
        let words = words.iter().filter(|w| !w.is_empty() && found.contains(*w));
        Ok(Value::Text(words.cloned().collect()).settle())
    }

    fn explode(&self) -> Outcome {
        if let Value::Time(entries) = &self.values[0] {
            return self.explode_days(entries);
        }
        let texts = self.values[0].texts()?;
        let separators = match self.values.get(1) {
            Some(separators) => separators.first_text()?,
            None => " ,;",
        };
        let flag = |index: usize| match self.values.get(index) {
            Some(value) => value.first_number().map(|n| Some(n != 0.0)),
            None => Ok(None),
        };
        let keep_empty = flag(2)?.unwrap_or(false);
        let at_lines = flag(3)?.unwrap_or(true);
        if separators.is_empty() {
            return Ok(self.values[0].clone());
        }
        let is_separator = |c: char| separators.contains(c) || at_lines && c == '\n';
        let parts = texts.iter().flat_map(|t| t.split(is_separator));
        let parts = parts.filter(|p| keep_empty || !p.is_empty());
        Ok(Value::Text(parts.map(String::from).collect()).settle())
    }
}

fn change_case<I: Iterator<Item = char>>(text: &str, change: fn(char) -> I) -> String {
    text.chars().map(|c| single_case(c, change)).collect()
}

fn url_encode(text: &str) -> String {
    let encode = |b: u8| match b.is_ascii_alphanumeric() || b"-_.*".contains(&b) {
        true => char::from(b).to_string(),
        false => format!("%{b:02X}"),
    };
    text.bytes().map(encode).collect()
}

fn url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let digits = bytes.get(index + 1..index + 3);
        let digits = digits.and_then(|d| std::str::from_utf8(d).ok());
        let code = digits.and_then(|d| u8::from_str_radix(d, 16).ok());
        match (byte, code) {
            (b'%', Some(code)) => {
                result.push(code);
                index += 2;
            }
            _ => result.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

/// What a piece of a pattern stands for.
#[derive(Debug, Clone, PartialEq)]
enum Symbol {
    Any,
    One(char),
    /// Ranges of characters, or everything but them.
    Set(Vec<(char, char)>, bool),
}

#[derive(Debug, Clone, PartialEq)]
struct Piece {
    symbol: Symbol,
    /// Any number of them, also none.
    many: bool,
}

/// The pattern language of `@Matches`.
#[derive(Debug)]
enum Pattern {
    /// One of these.
    Or(Vec<Pattern>),
    /// All of these.
    And(Vec<Pattern>),
    Not(Box<Pattern>),
    Pieces(Vec<Piece>),
}

impl Pattern {
    /// `None` if the text is not a pattern.
    fn read(text: &str) -> Option<Self> {
        let characters: Vec<char> = text.chars().collect();
        let mut place = 0;
        let pattern = Self::alternatives(&characters, &mut place, 0)?;
        (place == characters.len()).then_some(pattern)
    }

    fn alternatives(text: &[char], place: &mut usize, depth: usize) -> Option<Self> {
        let mut alternatives = Vec::new();
        loop {
            let mut all = vec![Self::term(text, place, depth)?];
            while text.get(*place) == Some(&'&') {
                *place += 1;
                all.push(Self::term(text, place, depth)?);
            }
            alternatives.push(Self::And(all));
            if text.get(*place) != Some(&'|') {
                return Some(Self::Or(alternatives));
            }
            *place += 1;
        }
    }

    fn term(text: &[char], place: &mut usize, depth: usize) -> Option<Self> {
        if depth > 50 {
            return None;
        }
        match text.get(*place) {
            Some('!') => {
                *place += 1;
                return Self::term(text, place, depth + 1).map(|p| Self::Not(Box::new(p)));
            }
            Some('(') => {
                *place += 1;
                let inner = Self::alternatives(text, place, depth + 1)?;
                (text.get(*place) == Some(&')')).then_some(())?;
                *place += 1;
                return Some(inner);
            }
            _ => {}
        }
        let mut pieces = Vec::new();
        while let Some(&c) = text.get(*place) {
            if matches!(c, '|' | '&' | ')') {
                break;
            }
            *place += 1;
            if c == '*' {
                pieces.push(Piece {
                    symbol: Symbol::Any,
                    many: true,
                });
                continue;
            }
            let many = c == '+';
            let c = match many {
                true => {
                    *place += 1;
                    *text.get(*place - 1)?
                }
                false => c,
            };
            let symbol = match c {
                '?' => Symbol::Any,
                '\\' => {
                    *place += 1;
                    Symbol::One(*text.get(*place - 1)?)
                }
                '{' => Self::set(text, place)?,
                '(' | '!' | '*' | '+' => return None,
                c => Symbol::One(c),
            };
            pieces.push(Piece { symbol, many });
        }
        Some(Self::Pieces(pieces))
    }

    /// `{A-FX}` or `{!A-F}`, after the brace.
    fn set(text: &[char], place: &mut usize) -> Option<Symbol> {
        let excluded = text.get(*place) == Some(&'!');
        if excluded {
            *place += 1;
        }
        let mut ranges = Vec::new();
        loop {
            let from = *text.get(*place)?;
            *place += 1;
            if from == '}' {
                return Some(Symbol::Set(ranges, excluded));
            }
            match (text.get(*place), text.get(*place + 1)) {
                (Some('-'), Some(&to)) if to != '}' => {
                    ranges.push((from, to));
                    *place += 2;
                }
                _ => ranges.push((from, from)),
            }
        }
    }

    fn matches(&self, text: &str) -> bool {
        match self {
            Self::Or(patterns) => patterns.iter().any(|p| p.matches(text)),
            Self::And(patterns) => patterns.iter().all(|p| p.matches(text)),
            Self::Not(pattern) => !pattern.matches(text),
            Self::Pieces(pieces) => fits(pieces, text, false),
        }
    }
}

/// The pattern of `@Like`: `_` is one character and `%` any text.
fn like(pattern: &str, escape: Option<char>) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut characters = pattern.chars();
    while let Some(c) = characters.next() {
        let symbol = match c {
            c if Some(c) == escape => Symbol::One(characters.next().unwrap_or(c)),
            '_' | '%' => Symbol::Any,
            c => Symbol::One(c),
        };
        let many = c == '%' && symbol == Symbol::Any;
        pieces.push(Piece { symbol, many });
    }
    pieces
}

/// Does the whole text fit the pieces? Nothing fits an empty pattern.
fn fits(pieces: &[Piece], text: &str, case_matters: bool) -> bool {
    if pieces.is_empty() {
        return false;
    }
    let text: Vec<char> = text.chars().collect();
    let is = |symbol: &Symbol, c: char| match symbol {
        Symbol::Any => true,
        Symbol::One(one) if case_matters => *one == c,
        Symbol::One(one) => {
            single_case(*one, char::to_lowercase) == single_case(c, char::to_lowercase)
        }
        Symbol::Set(ranges, excluded) => {
            ranges.iter().any(|(from, to)| (*from..=*to).contains(&c)) != *excluded
        }
    };
    // The places in the text that the pieces so far can reach.
    let mut reached = vec![false; text.len() + 1];
    reached[0] = true;
    for piece in pieces {
        let mut next = vec![false; text.len() + 1];
        for place in 0..=text.len() {
            next[place] = match piece.many {
                true => {
                    reached[place]
                        || place > 0 && next[place - 1] && is(&piece.symbol, text[place - 1])
                }
                false => place > 0 && reached[place - 1] && is(&piece.symbol, text[place - 1]),
            };
        }
        reached = next;
    }
    reached[text.len()]
}

/// The letter without its accent. `ä`, `ö`, `ü` and `ß` count as two letters
/// and do not appear here.
fn base_letter(c: char) -> char {
    let base = match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'å' | 'ã' | 'æ' | 'ª' => 'a',
        'ç' => 'c',
        'ð' => 'd',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ı' => 'i',
        'ñ' => 'n',
        'ó' | 'ò' | 'ô' | 'õ' | 'ø' | 'º' => 'o',
        'ú' | 'ù' | 'û' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => return c,
    };
    match c.is_uppercase() {
        true => base.to_ascii_uppercase(),
        false => base,
    }
}

/// Changes the case of a character unless that takes several characters.
fn single_case<I: Iterator<Item = char>>(c: char, change: fn(char) -> I) -> char {
    let mut changed = change(c);
    match (changed.next(), changed.next()) {
        (Some(changed), None) => changed,
        _ => c,
    }
}

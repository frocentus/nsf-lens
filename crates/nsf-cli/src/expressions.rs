//! The language of expressions such as `#{empty order.name ? 'new' : order.name}` in XPages.
//! Those with a prefix, as in `#{javascript:…}`, are in other languages.

use std::ops::Range;

/// The names after each other in `order.customer.name`, with their places.
pub type Path<'a> = Vec<(&'a str, usize)>;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Expression<'a> {
    /// The place after its `}`.
    pub end: usize,
    /// The values that are found by their names alone.
    pub paths: Vec<Path<'a>>,
}

/// A place that the XPages runtime does not accept.
#[derive(Debug, PartialEq, Eq)]
pub struct Fault {
    pub part: Range<usize>,
    pub message: String,
}

const WORDS: &[&str] = &[
    "and", "or", "not", "empty", "eq", "ne", "lt", "gt", "le", "ge", "div", "mod", "true", "false",
    "null",
];
const BETWEEN: &[&str] = &[
    "and", "or", "eq", "ne", "lt", "gt", "le", "ge", "div", "mod", "&&", "||", "==", "!=", "<=",
    ">=", "<", ">", "+", "-", "*", "/", "%",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    Value,
    /// A sign, or a word of the language.
    Sign,
    /// A text without an end, or with a wrong sign after `\`.
    BadText,
    End,
}

/// Reads the expression that begins after `#{` at `start`.
pub fn read(text: &str, start: usize) -> Result<Expression<'_>, Fault> {
    let mut reader = Reader {
        text,
        at: start,
        kind: Kind::End,
        part: start..start,
        paths: Vec::new(),
        depth: 0,
    };
    reader.next();
    reader.expression()?;
    if reader.word() != "}" {
        return Err(reader.fault());
    }
    Ok(Expression {
        end: reader.part.end,
        paths: reader.paths,
    })
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    kind: Kind,
    part: Range<usize>,
    paths: Vec<Path<'a>>,
    depth: usize,
}

type Step = Result<(), Fault>;

impl<'a> Reader<'a> {
    fn next(&mut self) {
        let rest = &self.text[self.at..];
        let start = self.at + (rest.len() - rest.trim_start().len());
        let (kind, length) = token(&self.text[start..]);
        self.kind = kind;
        self.at = start + length;
        self.part = start..self.at;
    }

    fn word(&self) -> &'a str {
        &self.text[self.part.clone()]
    }

    fn is_sign(&self, sign: &str) -> bool {
        self.kind == Kind::Sign && self.word() == sign
    }

    fn take(&mut self, sign: &str) -> bool {
        let is_there = self.is_sign(sign);
        if is_there {
            self.next();
        }
        is_there
    }

    fn need(&mut self, sign: &str) -> Step {
        match self.take(sign) {
            true => Ok(()),
            false => Err(self.fault()),
        }
    }

    fn fail(&self, message: impl Into<String>) -> Fault {
        Fault {
            part: self.part.clone(),
            message: message.into(),
        }
    }

    /// What is here cannot be here.
    fn fault(&self) -> Fault {
        let word = self.word();
        match (self.kind, word) {
            (Kind::End, _) => self.fail("the expression has no end }"),
            (Kind::BadText, _) => self.bad_text(),
            (_, "(") => self.fail(
                "such expressions cannot call methods; write #{javascript:…}, or only the name \
                 of a property",
            ),
            (_, "=") => self.fail("to compare, write == or eq"),
            (_, "?") => self.fail("this needs two values, as in a ? b : c"),
            _ => self.fail(format!("{word} cannot be here in an expression")),
        }
    }

    fn bad_text(&self) -> Fault {
        let quote = &self.word()[..1];
        self.fail(format!(
            "this text has no end {quote}, or a \\ before another sign than {quote} and \\"
        ))
    }

    fn expression(&mut self) -> Step {
        // Nobody writes that many.
        if self.depth > 100 {
            return Err(self.fail("this expression has too many parts within each other"));
        }
        self.depth += 1;
        self.operand()?;
        while self.kind == Kind::Sign && BETWEEN.contains(&self.word()) {
            self.next();
            self.operand()?;
        }
        if self.is_sign("?") {
            let question = self.fault();
            self.next();
            self.expression()?;
            if !self.is_sign(":") {
                return Err(match self.word() {
                    "}" | "" => question,
                    _ => self.fault(),
                });
            }
            self.next();
            self.expression()?;
        }
        self.depth -= 1;
        Ok(())
    }

    fn operand(&mut self) -> Step {
        while ["not", "!", "-", "empty"].iter().any(|s| self.take(s)) {}
        let mut path = None;
        match self.kind {
            Kind::Name => {
                let name = (self.word(), self.part.start);
                self.next();
                if !self.function()? {
                    path = Some(vec![name]);
                }
            }
            Kind::Value => self.next(),
            Kind::Sign if matches!(self.word(), "true" | "false" | "null") => self.next(),
            Kind::Sign if self.is_sign("(") => {
                self.next();
                self.expression()?;
                self.need(")")?;
            }
            Kind::BadText => return Err(self.bad_text()),
            Kind::Sign if matches!(self.word(), "}" | ")" | "]" | "," | ":" | "?") => {
                return Err(self.fail("a value is missing here"));
            }
            _ => return Err(self.fault()),
        }
        loop {
            if self.take(".") {
                let name = (self.word(), self.part.start);
                match self.kind {
                    Kind::Name => {}
                    Kind::Sign if WORDS.contains(&name.0) => {
                        let message = format!(
                            "{0} is a word of the language; write ['{0}'] without the point",
                            name.0
                        );
                        return Err(self.fail(message));
                    }
                    _ => return Err(self.fail("the name of a property is missing here")),
                }
                if let Some(path) = &mut path {
                    path.push(name);
                }
                self.next();
            } else if self.take("[") {
                self.paths.extend(path.take());
                self.expression()?;
                self.need("]")?;
            } else {
                break;
            }
        }
        self.paths.extend(path);
        Ok(())
    }

    /// After the first name of a function, such as `f:name(a, b)` or `name(a)`.
    fn function(&mut self) -> Result<bool, Fault> {
        let before = (self.at, self.kind, self.part.clone());
        let has_name = !self.take(":")
            || self.kind == Kind::Name && {
                self.next();
                true
            };
        if !(has_name && self.take("(")) {
            (self.at, self.kind, self.part) = before;
            return Ok(false);
        }
        if !self.take(")") {
            self.expression()?;
            while self.take(",") {
                self.expression()?;
            }
            self.need(")")?;
        }
        Ok(true)
    }
}

/// The kind and the length of the first part of a text.
fn token(text: &str) -> (Kind, usize) {
    let Some(first) = text.chars().next() else {
        return (Kind::End, 0);
    };
    let bytes = text.as_bytes();
    if matches!(first, '"' | '\'') {
        let mut at = 1;
        while let Some(&byte) = bytes.get(at) {
            match byte {
                b'\\'
                    if bytes
                        .get(at + 1)
                        .is_some_and(|b| [b'\\', bytes[0]].contains(b)) =>
                {
                    at += 2
                }
                b'\\' => break,
                _ if byte == bytes[0] => return (Kind::Value, at + 1),
                _ => at += 1,
            }
        }
        let line = text.find(['\n', '}']).unwrap_or(text.len());
        return (Kind::BadText, line.max(1));
    }
    let digits = |from: usize| {
        let rest = bytes[from.min(bytes.len())..].iter();
        rest.take_while(|b| b.is_ascii_digit()).count()
    };
    if first.is_ascii_digit() || first == '.' && digits(1) > 0 {
        let mut at = digits(0);
        if bytes.get(at) == Some(&b'.') {
            at += 1 + digits(at + 1);
        }
        if matches!(bytes.get(at), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
            let count = digits(at + 1 + sign);
            if count > 0 {
                at += 1 + sign + count;
            }
        }
        return (Kind::Value, at);
    }
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    // Notes takes `#` as the first letter of a name.
    if is_part(first) || first == '#' {
        let rest = &text[first.len_utf8()..];
        let length = text.len() - rest.trim_start_matches(is_part).len();
        let is_word = WORDS.contains(&&text[..length]);
        return (if is_word { Kind::Sign } else { Kind::Name }, length);
    }
    let two = ["&&", "||", "==", "!=", "<=", ">="];
    let length = match two.iter().any(|sign| text.starts_with(sign)) {
        true => 2,
        false => first.len_utf8(),
    };
    (Kind::Sign, length)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marked part of an expression with a mistake.
    fn marked(text: &str) -> Option<&str> {
        let fault = read(text, 2).err()?;
        assert!(!fault.message.is_empty());
        Some(&text[fault.part])
    }

    #[test]
    fn right_expressions() {
        for text in [
            "#{a.b}",
            "#{ a.b['x'].c[d.e + 1] }",
            "#{!empty a.b}",
            "#{empty a ? 'x:y' : b ? c : d}",
            "#{a eq 1 && b ne 2 || not c}",
            "#{'it\\'s'}",
            "#{'a}b'}",
            "#{1.5e3 + .5 div 2 mod -3 % 4}",
            "#{f:g(a, 1)}",
            "#{a ? b:c}",
            "#{a ? b:(c)}",
            "#{f(a)[1].b}",
            "#{true.a}",
            "#{\u{e4}.b}",
        ] {
            assert_eq!(read(text, 2).map(|e| e.end), Ok(text.len()), "{text}");
        }
        assert_eq!(read("#{a}}", 2).map(|e| e.end), Ok(4));
    }

    #[test]
    fn wrong_expressions() {
        for (text, part) in [
            ("#{a.b()}", "("),
            ("#{a = 1}", "="),
            ("#{a === b}", "="),
            ("#{a +}", "}"),
            ("#{}", "}"),
            ("#{a ? b}", "?"),
            ("#{a", ""),
            ("#{a.empty}", "empty"),
            ("#{a..b}", "."),
            ("#{a b}", "b"),
            ("#{'a}", "'a"),
            ("#{'a\\n'}", "'a\\n'"),
            ("#{(a}", "}"),
            ("#{a & b}", "&"),
            ("#{1.5e}", "e"),
            ("#{+a}", "+"),
        ] {
            assert_eq!(marked(text), Some(part), "{text}");
        }
    }

    #[test]
    fn names_of_values() {
        let found = read("#{a.b == c ? d[e.f].g : h(i.j)}", 2).unwrap();
        let paths = found.paths.iter();
        let paths: Vec<String> = paths
            .map(|p| p.iter().map(|n| n.0).collect::<Vec<_>>().join("."))
            .collect();
        assert_eq!(paths, ["a.b", "c", "d", "e.f", "i.j"]);
    }
}

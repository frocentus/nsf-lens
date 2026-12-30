//! JavaScript in the source of XPages and custom controls.
//!
//! Code for the server is in `#{javascript:…}` or `${javascript:…}`, anywhere in
//! an attribute or a text. Scripts for the browser are only looked at where it is
//! certain that they are some, and what the server puts into them is not known.

use std::ops::Range;

use super::lexer::COMPUTED;
use super::parser::{Parser, Stop};
use super::{first_mistake, Dialect, ScriptPlace};

/// A mistake, with its place in the characters of the XPage.
type Mistake = (Range<usize>, String);

/// Attributes and elements such as `xp:this.onclick` with a script for the browser.
const EVENTS: [&str; 24] = [
    "onblur",
    "onchange",
    "onclick",
    "onClientLoad",
    "onComplete",
    "ondblclick",
    "onError",
    "onfocus",
    "onhelp",
    "onkeydown",
    "onkeypress",
    "onkeyup",
    "onload",
    "onmousedown",
    "onmousemove",
    "onmouseout",
    "onmouseover",
    "onmouseup",
    "onreset",
    "onselect",
    "onStart",
    "onsubmit",
    "ontouchstart",
    "onunload",
];
const EXPRESSIONS: [&str; 2] = ["#{", "${"];
/// How many places are tried as the end of code that has a mistake.
const MOST_BRACES: usize = 50;
const SERVER_CODE: &str = "javascript:";

/// A value without the entities and `CDATA` of XML.
#[derive(Default)]
struct Decoded {
    text: Vec<char>,
    /// Where each character is in the XPage.
    places: Vec<Range<usize>>,
}

impl Decoded {
    fn push(&mut self, c: char, place: Range<usize>) {
        self.text.push(c);
        self.places.push(place);
    }

    /// The place of some of the characters.
    fn place(&self, range: Range<usize>) -> Range<usize> {
        let last = self.places.len().saturating_sub(1);
        let first = self.places.get(range.start.min(last));
        let end = self.places.get(
            range
                .end
                .saturating_sub(1)
                .clamp(range.start.min(last), last),
        );
        match (first, end) {
            (Some(first), Some(end)) => first.start..end.end,
            _ => 0..0,
        }
    }
}

struct Element {
    /// Without the prefix, such as `eventHandler` or `this.script`.
    name: String,
    /// Whether it can hold scripts of another language.
    has_type: bool,
    text: Decoded,
}

struct Reader {
    text: Vec<char>,
    at: usize,
    open: Vec<Element>,
    mistakes: Vec<Mistake>,
}

/// The first mistake of each piece of code. Mistakes in the XML end the search.
pub(super) fn mistakes(source: &str) -> Vec<Mistake> {
    let mut reader = Reader {
        text: source.chars().collect(),
        at: 0,
        open: Vec::new(),
        mistakes: Vec::new(),
    };
    while reader.part().is_some() {}
    let mut mistakes = reader.mistakes;
    mistakes.sort_by_key(|(place, _)| place.start);
    mistakes
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

impl Reader {
    fn sees(&self, text: &str) -> bool {
        starts_with(&self.text[self.at..], text)
    }

    /// Goes to the end of `text`, and returns the place of what is in front of it.
    fn skip_to(&mut self, text: &str) -> Option<Range<usize>> {
        let start = self.at;
        while !self.sees(text) {
            if self.at >= self.text.len() {
                return None;
            }
            self.at += 1;
        }
        let end = self.at;
        self.at += text.len();
        Some(start..end)
    }

    fn name(&mut self) -> String {
        let start = self.at;
        while self.text.get(self.at).is_some_and(|c| is_name(*c)) {
            self.at += 1;
        }
        let name = &self.text[start..self.at];
        let prefix = name.iter().position(|c| *c == ':').map_or(0, |at| at + 1);
        name[prefix..].iter().collect()
    }

    fn skip_spaces(&mut self) {
        while self.text.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    /// Reads a tag, a comment or a character. Returns `None` at the end.
    fn part(&mut self) -> Option<()> {
        self.text.get(self.at)?;
        if self.sees("<!--") {
            self.skip_to("-->")?;
        } else if self.sees("<![CDATA[") {
            self.at += "<![CDATA[".len();
            let inside = self.skip_to("]]>")?;
            if let Some(element) = self.open.last_mut() {
                for at in inside {
                    element.text.push(self.text[at], at..at + 1);
                }
            }
        } else if self.sees("<?") || self.sees("<!") {
            self.skip_to(">")?;
        } else if self.sees("</") {
            self.skip_to(">")?;
            self.close();
        } else if self.sees("<") {
            self.at += 1;
            self.tag()?;
        } else {
            let (c, place) = self.character();
            if let Some(element) = self.open.last_mut() {
                element.text.push(c, place);
            }
        }
        Some(())
    }

    /// The next character, which can be written as `&lt;` or `&#xA;`.
    fn character(&mut self) -> (char, Range<usize>) {
        let start = self.at;
        let c = self.text[start];
        self.at += 1;
        if c == '&' {
            let rest = self.text[self.at..].iter().take(10);
            let name: String = rest.take_while(|c| **c != ';').collect();
            let number = |digits: &str, radix| u32::from_str_radix(digits, radix).ok();
            let found = match name.as_str() {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                name => match (name.strip_prefix("#x"), name.strip_prefix('#')) {
                    (Some(digits), _) => number(digits, 16).and_then(char::from_u32),
                    (None, Some(digits)) => number(digits, 10).and_then(char::from_u32),
                    _ => None,
                },
            };
            if let Some(found) = found {
                self.at += name.chars().count() + 1;
                return (found, start..self.at);
            }
        }
        (c, start..self.at)
    }

    fn tag(&mut self) -> Option<()> {
        let name = self.name();
        let mut attributes = Vec::new();
        let is_empty = loop {
            self.skip_spaces();
            if self.sees("/>") {
                self.at += 2;
                break true;
            }
            if self.sees(">") {
                self.at += 1;
                break false;
            }
            let attribute = self.name();
            self.skip_spaces();
            if attribute.is_empty() || !self.sees("=") {
                return None;
            }
            self.at += 1;
            self.skip_spaces();
            let quote = *self.text.get(self.at).filter(|c| ['"', '\''].contains(c))?;
            self.at += 1;
            let mut value = Decoded::default();
            while *self.text.get(self.at)? != quote {
                let (c, place) = self.character();
                value.push(c, place);
            }
            self.at += 1;
            attributes.push((attribute, value));
        };
        let has_type = attributes.iter().any(|(name, _)| name == "type");
        for (attribute, value) in &attributes {
            let place = script_place(&name, attribute, has_type);
            check(value, place, &mut self.mistakes);
        }
        if !is_empty {
            self.open.push(Element {
                name,
                has_type,
                text: Decoded::default(),
            });
        }
        Some(())
    }

    fn close(&mut self) {
        let Some(element) = self.open.pop() else {
            return;
        };
        let property = element.name.strip_prefix("this.");
        let place = match (property, self.open.last()) {
            (Some(property), Some(owner)) => script_place(&owner.name, property, owner.has_type),
            _ => None,
        };
        check(&element.text, place, &mut self.mistakes);
    }
}

fn starts_with(text: &[char], wanted: &str) -> bool {
    let mut text = text.iter();
    wanted.chars().all(|c| text.next() == Some(&c))
}

/// Where the value of a property runs, if it is a script for the browser.
fn script_place(element: &str, property: &str, has_type: bool) -> Option<ScriptPlace> {
    match (element, property) {
        ("eventHandler" | "executeClientScript", "script") => Some(ScriptPlace::Event),
        // With a type, it can be anything, such as a template.
        ("scriptBlock", "value") if !has_type => Some(ScriptPlace::Page),
        (_, name) if EVENTS.contains(&name) => Some(ScriptPlace::Event),
        _ => None,
    }
}

/// Checks the code for the server in a value, and all of it if it is a script.
fn check(value: &Decoded, place: Option<ScriptPlace>, mistakes: &mut Vec<Mistake>) {
    let known = mistakes.len();
    // The script as the browser gets it, but with signs for what is not known.
    let mut script = value.text.clone();
    let mut at = 0;
    while at < value.text.len() {
        if !EXPRESSIONS
            .iter()
            .any(|e| starts_with(&value.text[at..], e))
        {
            at += 1;
            continue;
        }
        let begin = at + 2;
        let end = if starts_with(&value.text[begin..], SERVER_CODE) {
            let is_whole = value.text[..at].iter().all(|c| c.is_whitespace());
            let begin = begin + SERVER_CODE.len();
            match server_code(&value.text[begin..], is_whole) {
                Ok(end) => begin + end,
                Err(Some((place, message))) => {
                    let place = value.place(begin + place.start..begin + place.end);
                    mistakes.push((place, message));
                    return;
                }
                Err(None) => return,
            }
        } else {
            let rest = value.text[begin..].iter();
            match rest.take_while(|c| **c != '}').count() + begin {
                end if end < value.text.len() => end,
                // This is no expression.
                _ => {
                    at = begin;
                    continue;
                }
            }
        };
        script[at..=end].fill(COMPUTED);
        at = end + 1;
    }
    let Some(place) = place.filter(|_| mistakes.len() == known) else {
        return;
    };
    let script: String = script.into_iter().collect();
    if let Some((place, message)) = first_mistake(&script, place) {
        mistakes.push((value.place(place), message));
    }
}

/// Finds the brace that ends the code. The error is empty if nothing can be said
/// about it. `is_whole` if nothing is in front of the code.
fn server_code(code: &[char], is_whole: bool) -> Result<usize, Option<Mistake>> {
    let parser = |end: usize| {
        let source: String = code[..end].iter().collect();
        Parser::new(&source, Dialect::Server, true)
    };
    let program = |end: usize| parser(end).and_then(|mut p| p.program());
    let is_brace = |at: &usize| code[*at] == '}';
    let found = parser(code.len()).and_then(|mut p| p.until_brace());
    let last = code.iter().rposition(|c| !c.is_whitespace());
    if let Some(last) = last.filter(|last| is_whole && is_brace(last)) {
        // All of it can be one piece, in which a comment hides the last brace.
        let result = program(last);
        if result.is_ok() {
            return Ok(last);
        }
        let begins_other = |c: &[char]| EXPRESSIONS.iter().any(|e| starts_with(c, e));
        if matches!(&found, Ok(end) if !code[*end..].windows(2).any(begins_other)) {
            // There is a brace too many.
            return result.map(|()| last).map_err(Stop::mistake);
        }
    }
    let Err(stop) = found else {
        return found.map_err(Stop::mistake);
    };
    let mut braces = (0..code.len()).filter(is_brace).take(MOST_BRACES);
    let end = braces.find(|end| Some(*end) != last && program(*end).is_ok());
    end.ok_or_else(|| stop.mistake())
}

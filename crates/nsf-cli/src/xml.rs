//! Reads XML as it is while a person writes it: with the place of each part, and as
//! far as it goes.

use std::ops::Range;

/// A part of the text, in bytes.
pub type Part = Range<usize>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: Part,
    /// Between the quotation marks.
    pub value: Part,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tag {
    pub name: Part,
    pub attributes: Vec<Attribute>,
    /// It ends with `/>`.
    pub is_empty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Open(Tag),
    Close(Part),
    /// It can have codes such as `&lt;`.
    Text(Part),
    /// The contents of `<![CDATA[…]]>`.
    Data(Part),
}

/// Where a text ends that is not complete. The numbers are where the word begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// Outside of tags.
    Text,
    TagName(usize),
    CloseName(usize),
    /// In a tag, where the name of an attribute can be.
    AttributeName(Tag, usize),
    /// Behind a name, before the value.
    AfterName,
    /// In the value of an attribute with this name.
    Value(Tag, Part, usize),
    Data(usize),
    /// In a comment or a declaration.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Xml {
    pub tokens: Vec<Token>,
    pub end: End,
    /// The first thing that is no XML, and why.
    pub fault: Option<(Part, String)>,
}

const ENTITIES: [(&str, &str); 5] = [
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("amp", "&"),
];

pub fn read(text: &str) -> Xml {
    let mut reader = Reader {
        text,
        at: 0,
        fault: None,
    };
    let mut tokens = Vec::new();
    let end = loop {
        match reader.next() {
            Ok(Some(token)) => tokens.push(token),
            Ok(None) => {}
            Err(end) => break end,
        }
    };
    Xml {
        tokens,
        end,
        fault: reader.fault,
    }
}

/// The text without its codes.
pub fn decoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        rest = &rest[at..];
        let end = rest.find(';').unwrap_or(0);
        let code = rest.get(1..end).and_then(character);
        match code {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// What a code such as `lt` or `#160` means.
fn character(code: &str) -> Option<char> {
    let number = match code.strip_prefix('#') {
        Some(number) => match number.strip_prefix('x') {
            Some(number) => u32::from_str_radix(number, 16),
            None => number.parse(),
        },
        None => {
            let known = ENTITIES.iter().find(|(name, _)| *name == code)?;
            return known.1.chars().next();
        }
    };
    char::from_u32(number.ok()?)
}

/// Whether a letter can be in the name of a tag or attribute.
pub fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    fault: Option<(Part, String)>,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn fault(&mut self, part: Part, message: impl Into<String>) {
        self.fault.get_or_insert((part, message.into()));
    }

    /// The end of what follows, or the end of the text.
    fn until(&self, end: &str) -> Option<usize> {
        self.rest().find(end).map(|at| self.at + at)
    }

    fn name(&mut self) -> Part {
        let start = self.at;
        let length = self.rest().find(|c| !is_name(c));
        self.at += length.unwrap_or(self.rest().len());
        start..self.at
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    fn next(&mut self) -> Result<Option<Token>, End> {
        let rest = self.rest();
        if rest.is_empty() {
            return Err(End::Text);
        }
        if !rest.starts_with('<') {
            let start = self.at;
            self.at = self.until("<").unwrap_or(self.text.len());
            let part = start..self.at;
            self.check_codes(part.clone());
            return Ok(Some(Token::Text(part)));
        }
        if rest.starts_with("<![CDATA[") {
            let start = self.at + "<![CDATA[".len();
            let Some(end) = self.until("]]>") else {
                return Err(End::Data(start));
            };
            self.at = end + 3;
            return Ok(Some(Token::Data(start..end)));
        }
        let others = [("<!--", "-->"), ("<?", "?>"), ("<!", ">")];
        if let Some((_, end)) = others.iter().find(|(begin, _)| rest.starts_with(begin)) {
            self.at = self.until(end).ok_or(End::Other)? + end.len();
            return Ok(None);
        }
        if rest.starts_with("</") {
            self.at += 2;
            let name = self.name();
            if self.at == self.text.len() {
                return Err(End::CloseName(name.start));
            }
            self.skip_space();
            match self.rest().starts_with('>') {
                true => self.at += 1,
                false => self.fault(name.clone(), "'>' is missing behind this name"),
            }
            return Ok(Some(Token::Close(name)));
        }
        self.at += 1;
        self.tag().map(|tag| tag.map(Token::Open))
    }

    fn tag(&mut self) -> Result<Option<Tag>, End> {
        let name = self.name();
        if self.at == self.text.len() {
            return Err(End::TagName(name.start));
        }
        if name.is_empty() {
            self.fault(
                name.start - 1..name.start,
                "'<' has to be written as &lt; in a text",
            );
            return Ok(None);
        }
        let mut tag = Tag {
            name,
            ..Tag::default()
        };
        loop {
            self.skip_space();
            let rest = self.rest();
            if rest.is_empty() {
                return Err(End::AttributeName(tag, self.at));
            }
            if rest.starts_with('>') {
                self.at += 1;
                return Ok(Some(tag));
            }
            if rest.starts_with("/>") {
                self.at += 2;
                tag.is_empty = true;
                return Ok(Some(tag));
            }
            if rest.starts_with('<') {
                self.fault(tag.name.clone(), "'>' is missing at the end of this tag");
                return Ok(Some(tag));
            }
            let name = self.name();
            if name.is_empty() {
                // Such as a second quotation mark.
                let length = rest_char(self.rest());
                let part = self.at..self.at + length;
                self.at = part.end;
                self.fault(part, "the name of a property is expected here");
                continue;
            }
            if self.at == self.text.len() {
                return Err(End::AttributeName(tag, name.start));
            }
            self.attribute(&mut tag, name)?;
        }
    }

    fn attribute(&mut self, tag: &mut Tag, name: Part) -> Result<(), End> {
        self.skip_space();
        if !self.rest().starts_with('=') {
            self.fault(name, "a value is missing, such as =\"…\"");
            return match self.at == self.text.len() {
                true => Err(End::AfterName),
                false => Ok(()),
            };
        }
        self.at += 1;
        self.skip_space();
        let quote = self.rest().chars().next().ok_or(End::AfterName)?;
        if !matches!(quote, '"' | '\'') {
            self.fault(name, "its value has to be between quotation marks");
            return Ok(());
        }
        self.at += 1;
        let start = self.at;
        let Some(end) = self.until(quote.encode_utf8(&mut [0; 4])) else {
            return Err(End::Value(tag.clone(), name, start));
        };
        self.at = end + 1;
        let value = start..end;
        if let Some(at) = self.text[value.clone()].find('<') {
            let at = start + at;
            self.fault(at..at + 1, "'<' has to be written as &lt; in a value");
        }
        self.check_codes(value.clone());
        let text = self.text;
        let mut known = tag.attributes.iter();
        if known.any(|a| text[a.name.clone()] == text[name.clone()]) {
            let message = format!("{} was already set in this tag", &text[name.clone()]);
            self.fault(name.clone(), message);
        }
        tag.attributes.push(Attribute { name, value });
        Ok(())
    }

    fn check_codes(&mut self, part: Part) {
        let text = &self.text[part.clone()];
        for (at, _) in text.match_indices('&') {
            let rest = &text[at..];
            let end = rest.find(';').unwrap_or(0);
            if rest.get(1..end).and_then(character).is_some() {
                continue;
            }
            let start = part.start + at;
            let is_code = end > 1 && rest[1..end].chars().all(|c| is_name(c) || c == '#');
            let (end, message) = match is_code {
                true => (
                    start + end + 1,
                    format!(
                        "XML does not know {}; write the letter, or its number as &#…;",
                        &rest[..=end]
                    ),
                ),
                false => (start + 1, "'&' has to be written as &amp;".to_owned()),
            };
            self.fault(start..end, message);
            return;
        }
    }
}

fn rest_char(text: &str) -> usize {
    text.chars().next().map_or(0, char::len_utf8)
}

/// An element of a file that a program has written, with the text in it. Its
/// attributes do not matter here.
#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    /// The element around the others.
    pub fn of(text: &str) -> Option<Self> {
        let mut open = vec![Self::default()];
        for token in read(text).tokens {
            match token {
                Token::Open(tag) => {
                    let node = Self {
                        name: text[tag.name].to_owned(),
                        ..Self::default()
                    };
                    match tag.is_empty {
                        true => open.last_mut()?.children.push(node),
                        false => open.push(node),
                    }
                }
                Token::Close(_) if open.len() > 1 => {
                    let node = open.pop()?;
                    open.last_mut()?.children.push(node);
                }
                Token::Close(_) => return None,
                Token::Text(part) => open.last_mut()?.text += &decoded(&text[part]),
                Token::Data(part) => open.last_mut()?.text += &text[part],
            }
        }
        let [root] = &mut open[..] else {
            return None;
        };
        root.children.pop()
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Self> {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The text of the first element on a way such as `property-extension/required`.
    pub fn get(&self, path: &str) -> Option<&str> {
        let mut node = self;
        for name in path.split('/') {
            node = node.children.iter().find(|c| c.name == name)?;
        }
        Some(node.text.trim()).filter(|t| !t.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_complete_texts() {
        let text = "<?xml version=\"1.0\"?>\n<!-- <a> --><a b='1' c = \"x>y\"><d/>\
                    t&amp;u<![CDATA[<e>]]></a>";
        let xml = read(text);
        assert_eq!((xml.end, xml.fault), (End::Text, None));
        let shown = xml.tokens.iter().map(|token| match token {
            Token::Open(tag) => {
                let values = tag.attributes.iter();
                let values = values
                    .map(|a| format!(" {}={}", &text[a.name.clone()], &text[a.value.clone()]));
                let values: String = values.collect();
                format!(
                    "<{}{values}{}",
                    &text[tag.name.clone()],
                    if tag.is_empty { "/" } else { "" }
                )
            }
            Token::Close(name) => format!("/{}", &text[name.clone()]),
            Token::Text(part) => format!("text {}", &text[part.clone()]),
            Token::Data(part) => format!("data {}", &text[part.clone()]),
        });
        let shown: Vec<_> = shown.filter(|t| t.trim() != "text").collect();
        assert_eq!(
            shown,
            ["<a b=1 c=x>y", "<d/", "text t&amp;u", "data <e>", "/a"]
        );
    }

    #[test]
    fn tells_where_a_text_ends() {
        let end = |text: &str| match read(text).end {
            End::Text => "text".to_owned(),
            End::TagName(at) => format!("tag {}", &text[at..]),
            End::CloseName(at) => format!("close {}", &text[at..]),
            End::AttributeName(tag, at) => format!("{} name {}", &text[tag.name], &text[at..]),
            End::AfterName => "after".to_owned(),
            End::Value(tag, name, at) => {
                format!("{} {}={}", &text[tag.name], &text[name], &text[at..])
            }
            End::Data(at) => format!("data {}", &text[at..]),
            End::Other => "other".to_owned(),
        };
        assert_eq!(end("<a>b"), "text");
        assert_eq!(end("<"), "tag ");
        assert_eq!(end("<a><xp:te"), "tag xp:te");
        assert_eq!(end("<a></"), "close ");
        assert_eq!(end("<a b='1' "), "a name ");
        assert_eq!(end("<a b='1' c"), "a name c");
        assert_eq!(end("<a b "), "after");
        assert_eq!(end("<a b="), "after");
        assert_eq!(end("<a b='1' c=\"x'"), "a c=x'");
        assert_eq!(end("<a><![CDATA[#{x"), "data #{x");
        assert_eq!(end("<a><!-- <b"), "other");
    }

    #[test]
    fn finds_what_is_no_xml() {
        let fault = |text: &str| {
            let (part, message) = read(text).fault?;
            Some(format!("{}: {message}", &text[part]))
        };
        assert_eq!(fault("<a b='&#160;&#xA0;&lt;'>&quot;</a>"), None);
        let faults = [
            ("<a b='&nbsp;'/>", "&nbsp;: XML does not know &nbsp;;"),
            ("<a>x && y</a>", "&: '&' has to be written"),
            ("<a>x < y</a>", "<: '<' has to be written as &lt; in a text"),
            ("<a b='<'/>", "<: '<' has to be written as &lt; in a value"),
            ("<a b='1' b='2'/>", "b: b was already set"),
            ("<a b/>", "b: a value is missing"),
            ("<a b=1/>", "b: its value has to be"),
            ("<a <b/></a>", "a: '>' is missing"),
            ("<a b='1''/>", "': the name of a property"),
            ("<a></a <b/>", "a: '>' is missing"),
        ];
        for (text, start) in faults {
            let found = fault(text).unwrap_or_default();
            assert!(found.starts_with(start), "{text}: {found}");
        }
    }

    #[test]
    fn reads_every_beginning() {
        let text = "<a b='&ä;'>ü<![CDATA[ö]]><!-- ß --></a>";
        let ends = text.char_indices().map(|(at, _)| at);
        for end in ends {
            read(&text[..end]);
            read(&text[end..]);
        }
    }

    #[test]
    fn decodes_texts() {
        assert_eq!(decoded("a&lt;b &amp;&#228;&#xE4; &no; &"), "a<b &ää &no; &");
    }

    #[test]
    fn finds_texts_of_nodes() {
        let node = Node::of("<r><a><b> 1 </b></a><a><b/></a></r>").unwrap();
        assert_eq!(node.get("a/b"), Some("1"));
        assert_eq!(node.all("a").count(), 2);
        assert_eq!(node.all("a").nth(1).unwrap().get("b"), None);
        assert!(Node::of("<r><a></r>").is_none());
        assert!(Node::of("</r>").is_none());
    }
}

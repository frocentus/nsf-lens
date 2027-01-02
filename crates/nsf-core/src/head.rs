//! The first lines in the text of a design element: its names, its comment, who may use it
//! and what a refresh of the design does to it.

use crate::design::{DesignKind, DesignSource};
use crate::design_text::one_line;
use crate::formula::{abbreviate, canonicalize};

/// Set in elements that a refresh of the design leaves alone.
const PROTECTED: char = 'P';
/// Set in elements whose copies are protected as well.
const PASSES_ON: char = 'r';
/// Set in the help documents that a refresh replaces. The others stay as they are.
const REFRESHED: char = 'R';
/// The last one of a view.
const LAST: char = 'Y';

const TITLE: &str = "title";
const ALIAS: &str = "alias";
const COMMENT: &str = "comment";
const LANGUAGE: &str = "language";
const CREATORS: &str = "who may create documents";
const DOCUMENT_READERS: &str = "who may read documents";
const READERS: &str = "who may use it";
const PROTECTION: &str = "protected from refresh";
const PASSING_ON: &str = "passes protection on";
const TEMPLATE: &str = "inherits from template";

/// Names, comment, language, access and protection of a design element.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesignHead {
    pub title: String,
    pub aliases: Vec<String>,
    pub comment: String,
    /// Such as `de` or `de-AT`. Empty if it is not for a single one.
    pub language: String,
    /// Who may create documents with a form. Everybody if it is empty.
    pub creators: Vec<String>,
    /// Who may use a view or an agent, or read the documents that are created with a form.
    /// Everybody if it is empty.
    pub readers: Vec<String>,
    /// A refresh of the design leaves the element alone.
    pub is_protected: bool,
    /// Copies of the element in other databases are protected as well.
    pub passes_protection: bool,
    /// The name of the template that the element comes from, if it is another one than that
    /// of the database.
    pub template: String,
}

/// The name as users write it, if it is still clear what it stands for.
fn short_name(name: &str) -> String {
    let short = abbreviate(name);
    match canonicalize(&short) == name {
        true => short,
        false => name.to_owned(),
    }
}

impl DesignHead {
    /// The lines of an element of this kind.
    pub fn text(&self, kind: DesignKind) -> String {
        let mut out = format!("{TITLE}: {}\n", one_line(&self.title));
        let mut add = |name: &str, value: &str| out += &format!("{name}: {}\n", one_line(value));
        let aliases = self.aliases.iter().filter(|a| **a != self.title);
        aliases.for_each(|alias| add(ALIAS, alias));
        if !self.comment.is_empty() {
            add(COMMENT, &self.comment);
        }
        if !self.language.is_empty() {
            add(LANGUAGE, &self.language);
        }
        for name in &self.creators {
            add(CREATORS, &short_name(name));
        }
        for name in &self.readers {
            add(Self::readers_line(kind), &short_name(name));
        }
        if self.is_protected != Self::is_usually_protected(kind) {
            add(PROTECTION, if self.is_protected { "yes" } else { "no" });
        }
        if self.passes_protection {
            add(PASSING_ON, "yes");
        }
        if !self.template.is_empty() {
            add(TEMPLATE, &self.template);
        }
        out
    }

    /// Reads such lines, each with its number. `name` is the title if there is none.
    ///
    /// Returns what is wrong with them.
    pub fn parse(kind: DesignKind, name: &str, lines: &[(usize, &str)]) -> Result<Self, String> {
        let mut out = Self {
            is_protected: Self::is_usually_protected(kind),
            ..Self::default()
        };
        let mut seen: Vec<&str> = Vec::new();
        for (number, line) in lines {
            let fail = |detail: String| Err(format!("line {number}: {detail}"));
            let Some((key, value)) = line.split_once(':') else {
                return fail(format!("the line '{line}' is not understood"));
            };
            let (key, value) = (key.trim_end(), value.trim());
            let is_list = [ALIAS, CREATORS, DOCUMENT_READERS, READERS].contains(&key);
            if !is_list && seen.contains(&key) {
                return fail(format!("'{key}' is there twice"));
            }
            seen.push(key);
            let is_yes = || match value {
                "yes" => Ok(true),
                "no" => Ok(false),
                _ => Err(format!("line {number}: '{key}' is either yes or no")),
            };
            if is_list && value.is_empty() {
                return fail(format!("the name behind '{key}' is missing"));
            }
            match key {
                TITLE => out.title = value.to_owned(),
                ALIAS => out.aliases.push(value.to_owned()),
                COMMENT => out.comment = value.to_owned(),
                LANGUAGE => out.language = value.to_owned(),
                CREATORS if kind == DesignKind::Form => out.creators.push(canonicalize(value)),
                READERS | DOCUMENT_READERS if key == Self::readers_line(kind) => {
                    out.readers.push(canonicalize(value));
                }
                PROTECTION => out.is_protected = is_yes()?,
                PASSING_ON => out.passes_protection = is_yes()?,
                TEMPLATE => out.template = value.to_owned(),
                CREATORS | READERS | DOCUMENT_READERS => {
                    return fail(format!("this element has no line '{key}'"));
                }
                _ => return fail(format!("the line '{line}' is not understood")),
            }
        }
        if out.title.is_empty() {
            out.title = name.to_owned();
        }
        Ok(out)
    }

    /// Whether a line begins with one of the names that these lines have in any element.
    pub fn is_line(line: &str) -> bool {
        let known = [
            TITLE,
            ALIAS,
            COMMENT,
            LANGUAGE,
            CREATORS,
            DOCUMENT_READERS,
            READERS,
            PROTECTION,
            PASSING_ON,
            TEMPLATE,
        ];
        let name = line.split_once(':').map(|l| l.0.trim_end());
        name.is_some_and(|name| known.contains(&name))
    }

    /// The names of the lines that an element of this kind can have.
    pub fn line_names(kind: DesignKind) -> Vec<&'static str> {
        let mut out = vec![TITLE];
        if Self::has_aliases(kind) {
            out.push(ALIAS);
        }
        if Self::has_comment(kind) {
            out.push(COMMENT);
        }
        if Self::has_language(kind) {
            out.push(LANGUAGE);
        }
        if kind == DesignKind::Form {
            out.push(CREATORS);
        }
        if Self::has_readers(kind) {
            out.push(Self::readers_line(kind));
        }
        out.extend([PROTECTION, PASSING_ON, TEMPLATE]);
        out
    }

    /// Whether elements of this kind can have aliases, and another title.
    pub fn has_aliases(kind: DesignKind) -> bool {
        use DesignKind::*;
        !matches!(kind, SharedField | SharedActions | Help | DatabaseScript)
    }

    pub fn has_comment(kind: DesignKind) -> bool {
        use DesignKind::*;
        !matches!(kind, SharedActions | Help | DatabaseScript)
    }

    /// Whether elements of this kind can be for one language. XPages have files with their
    /// texts in other languages instead.
    pub fn has_language(kind: DesignKind) -> bool {
        use DesignKind::*;
        !matches!(kind, XPage | CustomControl | Java | Theme | Properties)
    }

    /// Whether this is the code of a language, such as `de` or `de-AT`.
    pub fn is_language(code: &str) -> bool {
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '-';
        !code.is_empty() && code.len() <= 20 && code.chars().all(is_part)
    }

    /// Whether Designer has a list of users for elements of this kind.
    pub fn has_readers(kind: DesignKind) -> bool {
        use DesignKind::*;
        matches!(kind, Form | View | Folder | Agent)
    }

    fn readers_line(kind: DesignKind) -> &'static str {
        match kind {
            DesignKind::Form => DOCUMENT_READERS,
            _ => READERS,
        }
    }

    fn is_usually_protected(kind: DesignKind) -> bool {
        kind == DesignKind::Help
    }

    /// `$Flags` with the protection of this element.
    pub fn flags(&self, kind: DesignKind, old: &str) -> String {
        let mut out = old.to_owned();
        let mut set = |letter: char, on: bool| {
            if on == out.contains(letter) {
                return;
            }
            out.retain(|c| c != letter);
            if on {
                let is_view = out.ends_with(LAST);
                out.insert(out.len() - usize::from(is_view), letter);
            }
        };
        match kind {
            DesignKind::Help => {
                set(REFRESHED, !self.is_protected);
                if !self.is_protected {
                    set(PROTECTED, false);
                }
            }
            _ => set(PROTECTED, self.is_protected),
        }
        set(PASSES_ON, self.passes_protection);
        out
    }
}

impl DesignSource {
    /// Names, comment, language, access and protection.
    pub fn head(&self) -> DesignHead {
        DesignHead {
            title: self.title.clone(),
            aliases: self.aliases.clone(),
            comment: self.comment.clone(),
            language: self.language.clone(),
            creators: self.creators.clone(),
            readers: self.readers.clone(),
            is_protected: match self.kind {
                DesignKind::Help => !self.flags.contains(REFRESHED),
                _ => self.flags.contains(PROTECTED),
            },
            passes_protection: self.flags.contains(PASSES_ON),
            template: self.template.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(text: &str) -> Vec<(usize, &str)> {
        text.lines().enumerate().map(|(i, l)| (i + 1, l)).collect()
    }

    #[test]
    fn lines_are_read_as_they_are_written() {
        let form = "title: Order\nalias: ord\ncomment: For the shop\n\
                    language: de-AT\nwho may create documents: [Sales]\n\
                    who may create documents: Anna Test/Acme\n\
                    who may read documents: */Acme\nprotected from refresh: yes\n\
                    passes protection on: yes\ninherits from template: Shop\n";
        let head = DesignHead::parse(DesignKind::Form, "x", &numbered(form)).unwrap();
        assert_eq!(head.creators, ["[Sales]", "CN=Anna Test/O=Acme"]);
        assert_eq!(head.readers, ["*/O=Acme"]);
        assert_eq!(head.text(DesignKind::Form), form);
        assert_eq!(head.flags(DesignKind::Form, "C"), "CPr");
        assert_eq!(head.flags(DesignKind::View, "3Y"), "3PrY");
        assert_eq!(head.flags(DesignKind::View, "PrY"), "PrY");
        assert_eq!(DesignHead::default().flags(DesignKind::Form, "PCr"), "C");

        // Without a title, it is the name of the file.
        let none = DesignHead::parse(DesignKind::View, "All", &[]).unwrap();
        assert_eq!(none.text(DesignKind::View), "title: All\n");
        for wrong in [
            "title: A\ntitle: B",
            "alias:",
            "who may create documents: A",
            "who may read documents: A",
            "protected from refresh: maybe",
            "color: red",
            "text",
            "language: de\nlanguage: en",
        ] {
            let lines = numbered(wrong);
            let error = DesignHead::parse(DesignKind::View, "x", &lines).unwrap_err();
            assert!(
                error.starts_with(&format!("line {}: ", lines.len())),
                "{error}"
            );
        }
    }

    #[test]
    fn help_documents_are_protected_unless_they_say_otherwise() {
        let help = DesignKind::Help;
        let head = DesignHead::parse(help, "About", &[]).unwrap();
        assert_eq!(head.text(help), "title: About\n");
        assert_eq!(head.flags(help, "R"), "");
        let line = [(1, "protected from refresh: no")];
        let head = DesignHead::parse(help, "About", &line).unwrap();
        assert_eq!(head.flags(help, ""), "R");
        assert!(head.text(help).ends_with("protected from refresh: no\n"));
    }

    #[test]
    fn names_are_only_short_if_that_is_clear() {
        assert_eq!(
            short_name("CN=Anna Test/OU=Shop/O=Acme"),
            "Anna Test/Shop/Acme"
        );
        assert_eq!(short_name("[Admin]"), "[Admin]");
        assert_eq!(short_name("Sales"), "Sales");
        // This would become another name.
        assert_eq!(short_name("Anna Test/Acme"), "Anna Test/Acme");
    }
}

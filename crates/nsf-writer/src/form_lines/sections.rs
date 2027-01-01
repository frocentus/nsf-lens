//! The sections in the text of a form or page, which the user can expand and collapse.

use nsf_core::{
    find_sections, FontStyle, Locale, Result, SectionLook, SectionRecords, Timedate,
    AROUND_SECTION_END, CONTROLLED, SECTION_END,
};

use super::plan::Plan;
use super::{compile_text, long, short, Body, NewParts, BEGIN, END};
use crate::edit::refuse;

type Outcome<T> = std::result::Result<T, String>;
type Face<'a> = &'a mut dyn FnMut(&FontStyle) -> Outcome<u8>;

/// How the marks in the text begin.
pub(super) const SECTION: &str = "section";
pub(super) const END_OF_SECTION: &str = "end of section";
/// The event of the formula for the title.
pub(super) const TITLE: &str = "title";

/// Properties of a section with their new values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionProperties {
    /// Whether it is expanded and so on, for [`SectionLook::set_words`].
    pub words: Option<String>,
    /// The others, for [`SectionLook::set`]. An empty value is the usual one.
    pub others: Vec<(String, String)>,
    /// The formula for its title.
    pub title: Option<String>,
}

/// What is different in a section that stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionChange {
    /// As its mark in the text, such as `section s1`.
    pub name: String,
    pub properties: SectionProperties,
}

/// The name in the mark that begins a section.
pub(super) fn name_of(piece: &str) -> Option<&str> {
    mark(piece, SECTION)
}

/// The name of the section that a mark ends.
pub(super) fn ended(piece: &str) -> Option<&str> {
    mark(piece, END_OF_SECTION)
}

fn mark<'a>(piece: &'a str, begin: &str) -> Option<&'a str> {
    let name = piece.strip_prefix(begin)?.strip_prefix(' ')?;
    nsf_core::is_style_name(name).then_some(name)
}

/// The name of the section if this is a line with one of its marks, and whether it is that at
/// the end.
pub(super) fn mark_of_line(line: &str) -> Option<(&str, bool)> {
    let piece = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    let begin = name_of(piece).map(|n| (n, false));
    begin.or_else(|| ended(piece).map(|n| (n, true)))
}

/// Whether the line of a section says that the title comes from a formula.
pub(super) fn needs_formula(words: &str) -> bool {
    SectionLook::needs_formula(words)
}

pub(super) fn is_controlled(words: &str) -> bool {
    words.split(',').any(|w| w.trim() == CONTROLLED)
}

impl SectionProperties {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `face` returns the number of a typeface.
    pub(super) fn apply(&self, look: &mut SectionLook, face: Face<'_>) -> Outcome<()> {
        if let Some(words) = &self.words {
            look.set_words(words)?;
        }
        for (key, value) in &self.others {
            look.set(key, value, face)?;
        }
        Ok(())
    }

    fn apply_all(
        &self,
        look: &mut SectionLook,
        face: Face<'_>,
        locale: &Locale,
        changed: Timedate,
    ) -> Outcome<()> {
        self.apply(look, face)?;
        if let Some(text) = &self.title {
            let formula = compile_text(text, locale, changed);
            look.set_formula(&formula.map_err(|e| format!("{TITLE} (formula): {e}"))?);
        }
        Ok(())
    }

    /// The records of a new section in front of its contents, and those behind them.
    pub(super) fn records(
        &self,
        title: &str,
        name: &str,
        face: Face<'_>,
        locale: &Locale,
        changed: Timedate,
    ) -> Result<[Vec<u8>; 2]> {
        let mut look = SectionLook::default();
        let applied = self.apply_all(&mut look, face, locale, changed);
        applied.map_err(|e| refuse(title, format!("{SECTION} {name}: {e}")))?;
        let end = [short(SECTION_END, &[]), short(END, &AROUND_SECTION_END)];
        Ok([begin(title, &look)?, end.concat()])
    }
}

fn begin(title: &str, look: &SectionLook) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for (signature, body) in look.parts() {
        match signature {
            _ if body.is_empty() => {}
            s if s > 0xFF => out.extend(long(title, s, body)?),
            s => out.extend(short(s, body)),
        }
    }
    Ok(out)
}

/// The sections in the records of a form.
pub(super) fn find(body: &Body<'_>) -> Vec<SectionRecords> {
    let parts: Vec<(u16, &[u8])> = body.parts.iter().map(|p| (p.signature, p.body)).collect();
    find_sections(&parts)
}

/// Whether the records between the last paragraph and a place leave no space for the end of a
/// section: it would have no contents, or a table would be the last thing in it.
pub(super) fn needs_paragraph(signatures: &[u16]) -> bool {
    let begun = signatures
        .iter()
        .rposition(|s| *s == nsf_core::SECTION_TITLE);
    let ended = signatures.iter().rposition(|s| *s == SECTION_END);
    let is_empty = begun.is_some() && begun > ended;
    let last = signatures.iter().rfind(|s| ![BEGIN, END].contains(s));
    is_empty || last.is_some_and(|s| super::tables::TABLE_ENDS.contains(s))
}

impl Plan<'_, '_> {
    /// The field with the access of a section is in the same paragraph, so both stay there.
    pub(super) fn check_access(&self, name: &str) -> Result<()> {
        let at = self.pieces.get(name);
        let is_controlled = self.sections.iter().any(|s| {
            let kind = self.body.parts[s.first].body.first();
            Some(&s.first) == at && kind.map(|k| u16::from(*k)) == Some(nsf_core::CONTROLLED_KIND)
        });
        match is_controlled {
            true => self.fail(format!("[{name}] has '{CONTROLLED}' and cannot be moved")),
            false => Ok(()),
        }
    }

    /// Give a section other properties.
    pub(super) fn change_section(
        &mut self,
        change: &SectionChange,
        new_parts: &NewParts<'_>,
    ) -> Result<()> {
        let name = &change.name;
        let at = self.pieces.get(name).copied();
        let section = at.and_then(|at| self.sections.iter().find(|s| s.first == at));
        let Some(section) = section.cloned() else {
            return self.fail(format!("has no [{name}]"));
        };
        let parts = &self.body.parts;
        let own: Vec<(u16, &[u8])> = parts.iter().map(|p| (p.signature, p.body)).collect();
        let mut look = SectionLook::read(&own, &section);
        let face = &mut |font: &FontStyle| new_parts.faces.face(font);
        let (locale, changed) = (new_parts.locale, new_parts.changed);
        let applied = (change.properties).apply_all(&mut look, face, locale, changed);
        applied.map_err(|e| refuse(self.title, format!("{name}: {e}")))?;
        let records = begin(self.title, &look)?;
        for i in section.begin.clone() {
            self.replaced[i] = Some(Vec::new());
        }
        self.replaced[section.first] = Some(records);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::form_lines::tables::tests::{text_of, with, write};
    use crate::form_lines::tests::{form, FORM, TIME};
    use crate::{create_design, NewDesign, NewKind};

    const MARKS: [(&str, &str); 2] = [
        ("Title\n", "Title\n[section top]\nInside\n"),
        ("B: [B] [C]\n", "B: [B] [C]\n[end of section top]\n"),
    ];
    const LIST: &str = "
---- sections ----
top: expanded
    title: More about it
    border: single line, red
    when printing: expanded
";

    /// A form with a section around its table.
    fn with_section() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = with(FORM, &MARKS);
        let new = new.replace("\n---- tables", &format!("{LIST}\n---- tables"));
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        (raw, id, text)
    }

    fn changed(raw: &[u8], id: u32, text: &str, changes: &[(&str, &str)]) -> (Vec<u8>, String) {
        let raw = write(raw, id, &with(text, changes)).unwrap().unwrap();
        let text = text_of(&raw, id);
        (raw, text)
    }

    fn error(raw: &[u8], id: u32, text: &str, changes: &[(&str, &str)]) -> String {
        write(raw, id, &with(text, changes))
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn sections_are_added_and_removed() {
        let (raw, id, text) = with_section();
        assert!(text.contains("Title\n[section s1]\nInside\n"), "{text}");
        assert!(text.contains("[C]\n[end of section s1]\n"), "{text}");
        assert!(text.contains(&LIST.replace("top", "s1")), "{text}");
        // Lines at both of its ends, in it and outside of it.
        let lines = [
            ("[section s1]\n", "Before\n[section s1]\nFirst\n"),
            (
                "[end of section s1]\n",
                "Last\n[end of section s1]\nAfter\n",
            ),
        ];
        let (raw, text) = changed(&raw, id, &text, &lines);
        let begin = "Title\nBefore\n[section s1]\nFirst\nInside\n";
        assert!(text.contains(begin), "{text}");
        let end = "[C]\nLast\n[end of section s1]\nAfter\n";
        assert!(text.contains(end), "{text}");
        // Its contents stay without it.
        let list = LIST.replace("top", "s1");
        let without = [
            ("[section s1]\n", ""),
            ("[end of section s1]\n", ""),
            (&list[..], ""),
        ];
        let (_, text) = changed(&raw, id, &text, &without);
        assert!(!text.contains("section"), "{text}");
        assert!(text.contains("Before\nFirst\nInside\n"), "{text}");
        assert!(text.contains("[C]\nLast\nAfter\n"), "{text}");
    }

    #[test]
    fn marks_of_sections_move() {
        let (raw, id, text) = with_section();
        let moved = [
            ("[section s1]\nInside\n", "Inside\n[section s1]\n"),
            ("[end of section s1]\n", ""),
            ("[end of table]\n", "[end of table]\n[end of section s1]\n"),
        ];
        let (_, text) = changed(&raw, id, &text, &moved);
        assert!(text.contains("Inside\n[section s1]\n"), "{text}");
        // A table cannot be the last thing in it, so an empty line is between them.
        let end = text.split("[end of section s1]\n").next().unwrap();
        assert!(end.trim_end().ends_with("[end of table]"), "{text}");
        let behind = text.split("[end of section s1]\n").nth(1).unwrap();
        assert!(behind.lines().next().unwrap().contains("B: "), "{text}");
    }

    #[test]
    fn properties_of_sections_change() {
        let (raw, id, text) = with_section();
        let look = [
            ("s1: expanded\n", "s1: collapsed, title from a formula\n"),
            ("    title: More about it\n", ""),
            ("    border: single line, red\n", "    border: tab, blue\n"),
        ];
        let message = error(&raw, id, &text, &look);
        assert!(message.contains("needs a section"), "{message}");
        let code = "\n---- section s1, title (formula) ----\n";
        let with_code = with(&text, &look) + code + "\"For \" + @UserName\n";
        let raw = write(&raw, id, &with_code).unwrap().unwrap();
        let text = text_of(&raw, id);
        assert!(text.contains("\ns1: collapsed, title from a formula\n    border: tab, blue\n"));
        assert!(
            text.contains(&format!("{code}\"For \" + @UserName")),
            "{text}"
        );
        // Another formula, and none.
        let (raw, text) = changed(&raw, id, &text, &[("\"For \"", "\"Only for \"")]);
        assert!(text.contains("\"Only for \" + @UserName"), "{text}");
        let whole = format!("{code}\"Only for \" + @UserName\n");
        let title = "s1: expanded\n    title: Plain\n";
        let plain = [
            (&whole[..], ""),
            ("s1: collapsed, title from a formula\n", title),
        ];
        let message = error(&raw, id, &text, &plain[1..]);
        assert!(
            message.contains("says nothing about a formula"),
            "{message}"
        );
        let (_, text) = changed(&raw, id, &text, &plain);
        assert!(text.contains(title) && !text.contains(code), "{text}");
    }

    #[test]
    fn new_forms_can_have_sections_without_styles() {
        let text = "title: A\n\n---- text ----\nA\n[section s1]\n[B]\n[section s2]\n\
                    [end of section s2]\n[end of section s1]\nC\n\n---- fields ----\n\
                    B: text, editable\n\n---- sections ----\ns1: collapsed\n    title: One\n\
                    s2: expanded\n    title: Two\n";
        let raw = crate::create_database("Test", TIME).unwrap();
        let new = NewDesign {
            kind: NewKind::Form,
            title: "A",
            contents: text.as_bytes(),
        };
        let db = nsf_core::Database::open(&raw).unwrap();
        let (raw, ids) = create_design(&db, &[new], &nsf_core::Locale::us(), TIME).unwrap();
        let found = text_of(&raw, ids[0]);
        let marks = text.split("\n\n").nth(1).unwrap();
        assert!(found.contains(marks), "{found}");
        assert!(
            found.contains(text.split("\n\n").nth(3).unwrap()),
            "{found}"
        );
    }

    #[test]
    fn wrong_marks_of_sections_are_refused() {
        let (raw, id, text) = with_section();
        let list = LIST.replace("top", "s1");
        for (changes, expected) in [
            (
                &[("[end of section s1]\n", "")][..],
                "needs a line with [end of section s1]",
            ),
            (&[(&list[..], "")], "needs a line in the section 'sections'"),
            (
                &[
                    ("[end of section s1]\n", ""),
                    ("[A]", "[A]\n[end of section s1]"),
                ],
                "have to be in the same cell",
            ),
            (
                &[("s1: expanded", "s1: expanded, controlled access")],
                "can only be added in Designer",
            ),
            (&[("s1: expanded", "s1: open")], "'open' is not possible"),
            (
                &[("    title: More", "    size: 3\n    title: More")],
                "size",
            ),
        ] {
            let message = error(&raw, id, &text, changes);
            assert!(message.contains(expected), "{expected}: {message}");
        }
    }
}

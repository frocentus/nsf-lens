//! Sections in the text of forms and pages, which the user can expand and collapse: where
//! their records are, and what Designer has in their properties.

use std::collections::HashMap;
use std::ops::Range;

use crate::hotspots::{find_containers, Found};
use crate::reader::{u16_at, u32_at};
use crate::text_styles::{color_text, parse_color, FontStyle};
use crate::{color_by_number, color_number, decode_lmbcs, encode_lmbcs};

const BEGIN: u16 = 0xDD;
const END: u16 = 0xDE;
/// The record that begins a section or another hotspot, and the one that ends it.
pub const SECTION: u16 = 0xFFAD;
pub const SECTION_END: u16 = 0xAE;
/// Its title and its look.
pub const SECTION_TITLE: u16 = 0xFFAC;
/// The exact color of the border.
const COLOR: u16 = 0xD2;
/// Which of the borders with a gradient it is.
const BORDER_KIND: u16 = 0x62;
/// Around all of a section, around the title, and around its end.
pub const AROUND_SECTION: [u8; 4] = [0, 0, 0xAD, 0xFF];
pub const AROUND_TITLE: [u8; 4] = [0, 0, 0xAC, 0xFF];
pub const AROUND_SECTION_END: [u8; 4] = [0, 0, 0xAE, 0];

/// The number at the beginning of the record: a usual section, and one with a field that says
/// who can change what is in it.
pub const SECTION_KIND: u16 = 12;
pub const CONTROLLED_KIND: u16 = 13;
/// The contents of the record of a new section.
pub const NEW_SECTION: [u8; 8] = [SECTION_KIND as u8, 0, 8, 0, 0, 0, 0, 0];

/// The flags, the font and the number of the color are in front of the title.
const FONT: usize = 4;
const HEAD: usize = 8;
const IS_EXPANDED: u32 = 2;
const PREVIEW_ONLY: u32 = 4;
const HAS_FORMULA: u32 = 0x2000;
const HIDES_TITLE: u32 = 0x4000;
const HAS_COLOR: u32 = 0x0400_0000;
/// The kind of the border, in three bits.
const BORDER: u32 = 28;
const BORDER_MASK: u32 = 7;
/// The border whose kind is in a record of its own.
const GRADIENT: u32 = 7;
const KIND: usize = 8;

const BORDERS: [(&str, u32, u8); 10] = [
    ("none", 1, 0),
    ("shadow", 0, 0),
    ("single line", 2, 0),
    ("double line", 3, 0),
    ("triple line", 4, 0),
    ("two lines", 5, 0),
    ("window title", 6, 0),
    ("gradient", GRADIENT, 0),
    ("tab", GRADIENT, 1),
    ("diagonal tab", GRADIENT, 2),
];
/// What can happen to the section by itself: the bits for expanding and for collapsing it.
const EVENTS: [(&str, u32, u32); 4] = [
    ("when reading", 0x10, 0x100),
    ("when editing", 0x40, 0x400),
    ("when printing", 0x80, 0x800),
    ("in the preview", 0x20, 0x200),
];
const EXPANDED: &str = "expanded";
const COLLAPSED: &str = "collapsed";
const FROM_FORMULA: &str = "title from a formula";
/// A section that has a field for its access.
pub const CONTROLLED: &str = "controlled access";

const TITLE_KEY: &str = "title";
const FONT_KEY: &str = "title font";
const BORDER_KEY: &str = "border";
const HIDES_KEY: &str = "title when expanded";
const PREVIEW_KEY: &str = "preview only";
const HIDDEN: &str = "hidden";
const YES: &str = "yes";
const USUAL_FONT: &str = "sans-serif 10";
const USUAL_BORDER: &str = "none, teal";

/// The records of a section by their numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionRecords {
    /// Those in front of its contents. A field for the access is none of them.
    pub begin: Range<usize>,
    /// The record that begins it, and that with its title.
    pub first: usize,
    pub title: usize,
    /// Those behind the contents.
    pub end: Range<usize>,
    /// The record that ends it.
    pub last: usize,
}

/// Find the sections in records, given by their signatures and contents. Only those are found
/// whose records are all known, and whose contents are in one cell.
pub fn find_sections(records: &[(u16, &[u8])]) -> Vec<SectionRecords> {
    let found = find_containers(records).into_iter();
    let found = found.filter_map(|f| match f {
        Found::Section(section) => Some(section),
        Found::Hotspot(_) => None,
    });
    found.collect()
}

/// Whether a record begins a section, and no other hotspot.
pub(crate) fn begins_section(signature: u16, body: &[u8]) -> bool {
    signature == SECTION
        && body.len() >= 6
        && [SECTION_KIND, CONTROLLED_KIND].contains(&u16_at(body, 0))
}

/// The records of a section in front of its contents, and the number of that with the title,
/// if this one begins it.
pub(crate) fn begin_of(records: &[(u16, &[u8])], at: usize) -> Option<(Range<usize>, usize)> {
    let has = |at: usize, record: (u16, &[u8])| records.get(at) == Some(&record);
    let is_enclosed = at > 0 && has(at - 1, (BEGIN, &AROUND_SECTION));
    let mut next = at + 1;
    // Some end what is around the first record at once.
    next += usize::from(is_enclosed && has(next, (END, &AROUND_SECTION)));
    let has_more = has(next, (BEGIN, &AROUND_TITLE));
    next += usize::from(has_more);
    let title = next;
    records
        .get(title)
        .filter(|r| r.0 == SECTION_TITLE && r.1.len() >= HEAD)?;
    next += 1;
    if has_more {
        let own = records[next..].iter();
        next += own
            .take_while(|r| [COLOR, BORDER_KIND].contains(&r.0))
            .count();
        if !has(next, (END, &AROUND_TITLE)) {
            return None;
        }
        next += 1;
    }
    Some((at - usize::from(is_enclosed)..next, title))
}

/// The records of a section behind its contents, which this one ends.
pub(crate) fn end_of(records: &[(u16, &[u8])], at: usize, contents: usize) -> Range<usize> {
    let has =
        |at: usize, signature: u16| records.get(at) == Some(&(signature, &AROUND_SECTION_END[..]));
    let start = at - usize::from(at > contents && has(at - 1, BEGIN));
    start..at + 1 + usize::from(has(at + 1, END))
}

/// The mark in front of the contents of a section, without its brackets.
pub fn section_begin(name: &str) -> String {
    format!("section {name}")
}

/// The mark behind them.
pub fn section_end(name: &str) -> String {
    format!("end of section {name}")
}

/// A section in the text of a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignSection {
    /// Its number such as `s1`.
    pub name: String,
    pub look: SectionLook,
    pub title_font: FontStyle,
}

impl DesignSection {
    /// The properties that are not the usual ones, except [`SectionLook::words`].
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let look = &self.look;
        let usual = |text: String, usual: &str| Some(text).filter(|t| t != usual);
        let mut out = vec![
            (TITLE_KEY, usual(look.text(), "")),
            (FONT_KEY, usual(self.title_font.to_string(), USUAL_FONT)),
            (BORDER_KEY, usual(look.border(), USUAL_BORDER)),
        ];
        out.extend(EVENTS.map(|(key, expands, collapses)| {
            let is_set = |bit: u32| look.flags() & bit != 0;
            let value = match (is_set(expands), is_set(collapses)) {
                (true, _) => Some(EXPANDED.to_owned()),
                (false, true) => Some(COLLAPSED.to_owned()),
                (false, false) => None,
            };
            (key, value)
        }));
        for (key, bit, value) in [
            (HIDES_KEY, HIDES_TITLE, HIDDEN),
            (PREVIEW_KEY, PREVIEW_ONLY, YES),
        ] {
            out.push((key, (look.flags() & bit != 0).then(|| value.to_owned())));
        }
        out.into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
    }
}

/// The contents of the records with the properties of a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionLook {
    /// The record that begins it.
    pub begin: Vec<u8>,
    pub title: Vec<u8>,
    /// Empty for a section from an old version.
    pub color: Vec<u8>,
    pub kind: Vec<u8>,
}

impl Default for SectionLook {
    /// A collapsed one without a title, as Designer makes it if nothing else is said.
    fn default() -> Self {
        let mut look = Self {
            begin: NEW_SECTION.to_vec(),
            title: [&[0; FONT][..], &[1, 0, 0, 10]].concat(),
            color: Vec::new(),
            kind: Vec::new(),
        };
        // The usual one is known.
        let _ = look.set_border(USUAL_BORDER);
        look.set_title(&[0]);
        look
    }
}

impl SectionLook {
    /// The names of the lines that a section can have.
    pub fn keys() -> Vec<&'static str> {
        let events = EVENTS.iter().map(|e| e.0);
        let first = [TITLE_KEY, FONT_KEY, BORDER_KEY].into_iter();
        first
            .chain(events)
            .chain([HIDES_KEY, PREVIEW_KEY])
            .collect()
    }

    pub fn read(records: &[(u16, &[u8])], section: &SectionRecords) -> Self {
        let find = |signature: u16| {
            let mut own = records[section.title + 1..section.begin.end].iter();
            let found = own.find(|r| r.0 == signature);
            found.map_or(Vec::new(), |r| r.1.to_vec())
        };
        Self {
            begin: records[section.first].1.to_vec(),
            title: records[section.title].1.to_vec(),
            color: find(COLOR),
            kind: find(BORDER_KIND),
        }
    }

    /// Its records in front of the contents.
    pub fn parts(&self) -> [(u16, &[u8]); 7] {
        [
            (BEGIN, &AROUND_SECTION),
            (SECTION, &self.begin),
            (BEGIN, &AROUND_TITLE),
            (SECTION_TITLE, &self.title),
            (COLOR, &self.color),
            (BORDER_KIND, &self.kind),
            (END, &AROUND_TITLE),
        ]
    }

    fn flags(&self) -> u32 {
        u32_at(&self.title, 0)
    }

    fn set_flag(&mut self, flag: u32, is_set: bool) {
        let flags = match is_set {
            true => self.flags() | flag,
            false => self.flags() & !flag,
        };
        self.title[..4].copy_from_slice(&flags.to_le_bytes());
    }

    /// Whether a field says who can change what is in it.
    pub fn is_controlled(&self) -> bool {
        u16_at(&self.begin, 0) == CONTROLLED_KIND
    }

    fn has_formula(&self) -> bool {
        self.flags() & HAS_FORMULA != 0
    }

    /// Where its title begins.
    fn start(&self) -> usize {
        let has_color = self.flags() & HAS_COLOR != 0;
        (HEAD + if has_color { 2 } else { 0 }).min(self.title.len())
    }

    fn set_title(&mut self, title: &[u8]) {
        self.title.truncate(self.start());
        self.title.extend(title);
    }

    /// Where the formula for the title is in its record.
    pub fn formula(&self) -> Option<Range<usize>> {
        let start = self.start();
        let size = self
            .title
            .get(start..start + 2)
            .filter(|_| self.has_formula())?;
        let size = usize::from(u16_at(size, 0));
        Some(start..(start + size).min(self.title.len()))
    }

    /// Whether it is expanded, and where its title comes from.
    pub fn words(&self) -> String {
        let mut words = match self.flags() & IS_EXPANDED {
            0 => COLLAPSED.to_owned(),
            _ => EXPANDED.to_owned(),
        };
        for (is_there, word) in [
            (self.has_formula(), FROM_FORMULA),
            (self.is_controlled(), CONTROLLED),
        ] {
            if is_there {
                words += ", ";
                words += word;
            }
        }
        words
    }

    /// Whether a line for a section says that its title comes from a formula.
    pub fn needs_formula(words: &str) -> bool {
        words.split(',').any(|w| w.trim() == FROM_FORMULA)
    }

    /// Take over the line of a section, except for the formula.
    pub fn set_words(&mut self, words: &str) -> Result<(), String> {
        let (mut state, mut has_formula, mut is_controlled) = (None, false, false);
        for word in words.split(',').map(str::trim) {
            let is_new = match word {
                EXPANDED | COLLAPSED => state.replace(word == EXPANDED).is_none(),
                FROM_FORMULA => !std::mem::replace(&mut has_formula, true),
                CONTROLLED => !std::mem::replace(&mut is_controlled, true),
                _ => {
                    return Err(format!(
                        "'{word}' is not possible for a section: it is '{EXPANDED}' or \
                         '{COLLAPSED}', and then '{FROM_FORMULA}' can follow"
                    ))
                }
            };
            if !is_new {
                return Err(format!("'{words}': this has two words for the same thing"));
            }
        }
        let is_expanded =
            state.ok_or_else(|| format!("'{words}': '{EXPANDED}' or '{COLLAPSED}' is missing"))?;
        if is_controlled != self.is_controlled() {
            return Err(match is_controlled {
                true => format!("'{CONTROLLED}' can only be added in Designer"),
                false => format!("'{CONTROLLED}' can only be removed in Designer"),
            });
        }
        if has_formula != self.has_formula() {
            self.set_flag(HAS_FORMULA, has_formula);
            self.set_title(&[0]);
        }
        self.set_flag(IS_EXPANDED, is_expanded);
        Ok(())
    }

    /// The title that no formula calculates.
    pub fn text(&self) -> String {
        if self.has_formula() {
            return String::new();
        }
        let title = self.title[self.start()..].split(|b| *b == 0).next();
        let title = decode_lmbcs(title.unwrap_or_default());
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub(crate) fn title_font(&self, faces: &HashMap<u8, String>) -> FontStyle {
        let font = &self.title[FONT..HEAD];
        FontStyle::read([font[0], font[1], font[2], font[3]], faces)
    }

    fn border(&self) -> String {
        let border = self.flags() >> BORDER & BORDER_MASK;
        let kind = self.kind.get(KIND).copied().unwrap_or(0);
        let kind = if border == GRADIENT { kind } else { 0 };
        let found = BORDERS.iter().find(|b| (b.1, b.2) == (border, kind));
        let name = match found {
            Some(border) => border.0.to_owned(),
            None => format!("style {border}.{kind}"),
        };
        let color = match *self.color {
            [flags, _, ..] if flags & 8 != 0 => None,
            [flags, _, red, green, blue, ..] if flags & 1 != 0 => Some([red, green, blue]),
            _ if self.flags() & HAS_COLOR != 0 && self.title.len() >= HEAD + 2 => {
                color_by_number(u16_at(&self.title, HEAD))
            }
            _ => Some([0, 0, 0]),
        };
        format!("{name}, {}", color_text(color))
    }

    fn set_border(&mut self, text: &str) -> Result<(), String> {
        let (name, color) = text.split_once(',').unwrap_or((text, "teal"));
        let (name, color) = (name.trim(), color.trim());
        let border = BORDERS.iter().find(|b| b.0 == name);
        let &(_, border, kind) = border.ok_or_else(|| {
            let names: Vec<&str> = BORDERS.iter().map(|b| b.0).collect();
            format!("'{name}' is no border: possible are {}", names.join(", "))
        })?;
        let color = parse_color(color).ok_or_else(|| {
            format!("'{color}' is no color; use a name such as 'teal', or '#008080'")
        })?;
        let title = self.title[self.start()..].to_vec();
        self.set_flag(BORDER_MASK << BORDER, false);
        self.set_flag(border << BORDER | HAS_COLOR, true);
        self.title.truncate(HEAD);
        let number = color.map_or(0, |c| color_number(c).0);
        self.title.extend([number, 0]);
        self.title.extend(title);
        self.color = match color {
            Some([red, green, blue]) => vec![1, 0, red, green, blue, 0],
            None => vec![9, 0, 0, 0, 0, 0],
        };
        self.kind.clear();
        if border == GRADIENT {
            self.kind = vec![1, 0, 0x80, 0, 0, 0, 0, 0, kind, 0, 0, 0];
        }
        Ok(())
    }

    /// Give it a formula for its title.
    pub fn set_formula(&mut self, formula: &[u8]) {
        self.set_flag(HAS_FORMULA, true);
        self.set_title(&[formula, &[0]].concat());
    }

    /// Change one of the lines below a section. An empty value is the usual one. `face` returns
    /// the number of a typeface.
    pub fn set(
        &mut self,
        key: &str,
        value: &str,
        face: &mut dyn FnMut(&FontStyle) -> Result<u8, String>,
    ) -> Result<(), String> {
        let only = |word: &str| match value {
            "" => Ok(false),
            value if value == word => Ok(true),
            _ => Err(format!(
                "'{key}: {value}' is not possible, only '{key}: {word}'"
            )),
        };
        match key {
            TITLE_KEY if self.has_formula() => {
                if !value.is_empty() {
                    return Err(format!(
                        "it has '{FROM_FORMULA}', so it can have no line '{TITLE_KEY}'"
                    ));
                }
            }
            TITLE_KEY => self.set_title(&[&encode_lmbcs(value)[..], &[0]].concat()),
            FONT_KEY => {
                let font = FontStyle::parse(if value.is_empty() { USUAL_FONT } else { value })?;
                let number = font.number_of_color("the title of a section")?;
                let stored = [face(&font)?, font.attributes, number, font.size];
                self.title[FONT..HEAD].copy_from_slice(&stored);
            }
            BORDER_KEY => {
                self.set_border(if value.is_empty() {
                    USUAL_BORDER
                } else {
                    value
                })?;
            }
            HIDES_KEY => self.set_flag(HIDES_TITLE, only(HIDDEN)?),
            PREVIEW_KEY => self.set_flag(PREVIEW_ONLY, only(YES)?),
            _ => {
                let event = EVENTS.iter().find(|e| e.0 == key);
                let &(_, expands, collapses) =
                    event.ok_or_else(|| format!("'{key}' is no property of a section"))?;
                if !["", EXPANDED, COLLAPSED].contains(&value) {
                    return Err(format!(
                        "'{key}: {value}' is not possible: use '{EXPANDED}' or '{COLLAPSED}', or \
                         leave the line out"
                    ));
                }
                self.set_flag(expands, value == EXPANDED);
                self.set_flag(collapses, value == COLLAPSED);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: [u8; 11] = [2, 0, 0, 0x14, 1, 0, 0, 10, 4, 0, 0];

    fn face(_: &FontStyle) -> Result<u8, String> {
        Ok(1)
    }

    fn shown(look: SectionLook) -> String {
        let title_font = look.title_font(&HashMap::new());
        let name = "s1".to_owned();
        let section = DesignSection {
            name,
            look,
            title_font,
        };
        let lines = section.lines().into_iter();
        let lines = lines.map(|(key, value)| format!("; {key}: {value}"));
        section.look.words() + &lines.collect::<String>()
    }

    #[test]
    fn sections_are_found_with_their_records() {
        let text = (0xFF85, &b"\0\0\0\x0ctext"[..]);
        let first = (SECTION, &NEW_SECTION[..]);
        let title = (SECTION_TITLE, &TITLE[..]);
        let enclosed = [
            text,
            (BEGIN, &AROUND_SECTION),
            first,
            (BEGIN, &AROUND_TITLE),
            title,
            (COLOR, &[1, 0, 0, 0, 0, 0]),
            (END, &AROUND_TITLE),
            text,
            (SECTION_END, &[]),
            (END, &AROUND_SECTION_END),
        ];
        let found = find_sections(&enclosed);
        let [section] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!((section.begin.clone(), section.end.clone()), (1..7, 8..10));
        assert_eq!((section.first, section.title, section.last), (2, 4, 8));
        // Those from old versions have nothing around them.
        let plain = [first, title, text, (SECTION_END, &[])];
        let found = find_sections(&plain);
        assert_eq!((found[0].begin.clone(), found[0].end.clone()), (0..2, 3..4));
        // Without a title, or without an end.
        assert_eq!(find_sections(&[first, text, (SECTION_END, &[])]), []);
        assert_eq!(find_sections(&[first, title, text]), []);
    }

    #[test]
    fn properties_of_sections_become_lines() {
        assert_eq!(shown(SectionLook::default()), "collapsed");
        let mut look = SectionLook::default();
        look.set_words("expanded").unwrap();
        for (key, value) in [
            ("title", "More"),
            ("title font", "sans-serif 12, bold"),
            ("border", "diagonal tab, red"),
            ("when reading", "expanded"),
            ("when printing", "collapsed"),
            ("title when expanded", "hidden"),
            ("preview only", "yes"),
        ] {
            look.set(key, value, &mut face).unwrap();
        }
        let all = "expanded; title: More; title font: sans-serif 12, bold; border: diagonal tab, \
                   red; when reading: expanded; when printing: collapsed; title when expanded: \
                   hidden; preview only: yes";
        assert_eq!(shown(look.clone()), all);
        for key in SectionLook::keys() {
            look.set(key, "", &mut face).unwrap();
        }
        look.set_words("collapsed").unwrap();
        assert_eq!(look, SectionLook::default());
        // A bit that is not known stays, and is no part of the border.
        look.title[3] |= 0x80;
        assert_eq!(shown(look.clone()), "collapsed");
        look.set("border", "shadow, teal", &mut face).unwrap();
        assert_eq!(look.title[3] & 0xF0, 0x80);
    }

    #[test]
    fn a_title_can_come_from_a_formula() {
        let mut look = SectionLook::default();
        look.set("title", "Old", &mut face).unwrap();
        look.set_words("collapsed, title from a formula").unwrap();
        assert_eq!(look.text(), "");
        look.set_formula(&[4, 0, 1, 2]);
        let formula = look.formula().unwrap();
        assert_eq!(look.title[formula], [4, 0, 1, 2]);
        assert_eq!(shown(look.clone()), "collapsed, title from a formula");
        assert!(look.set("title", "New", &mut face).is_err());
        look.set_words("collapsed").unwrap();
        assert_eq!(look, SectionLook::default());
    }

    #[test]
    fn wrong_properties_are_refused() {
        let mut look = SectionLook::default();
        for words in [
            "",
            "open",
            "expanded, collapsed",
            "title from a formula",
            "expanded, controlled access",
        ] {
            assert!(look.set_words(words).is_err(), "{words}");
        }
        for (key, value) in [
            ("border", "dotted"),
            ("border", "shadow, nothing"),
            ("when reading", "open"),
            ("preview only", "no"),
            ("title when expanded", "yes"),
            ("name", "x"),
        ] {
            assert!(look.set(key, value, &mut face).is_err(), "{key}: {value}");
        }
        assert_eq!(look, SectionLook::default());
    }
}

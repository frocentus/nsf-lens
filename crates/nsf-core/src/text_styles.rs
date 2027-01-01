//! Fonts and paragraph styles of forms and pages, with names, as in the section
//! `styles` of their text.
//!
//! Notes stores a font with each text, and a number of a paragraph style with each
//! paragraph. Neither has a name. Here, equal ones get a common one.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use crate::cd::walk_cd;
use crate::design::{DesignSource, TextPart, TextPartKind};
use crate::table_looks::CellStyle;
use crate::{color_by_number, decode_lmbcs, nearest_color};

/// The name of the font and the paragraph style without a mark in the text.
pub const DEFAULT_STYLE: &str = "default";
/// The name of the font of the titles of columns, if they name no other.
pub const TITLE_STYLE: &str = "titles";
/// The field of an element with the names of its styles.
pub const STYLE_NAMES: &str = "$NsfLensStyles";
/// Where a paragraph starts that is not indented, in twips.
const NO_INDENT: u16 = 1440;
const TWIPS_PER_CM: f64 = 1440.0 / 2.54;
const MAX_TABS: usize = 20;
const TAB_KINDS_STORED: usize = 16;

const FACES: [(&str, u8); 5] = [
    ("serif", 0),
    ("sans-serif", 1),
    ("multilingual", 2),
    ("user-interface", 3),
    ("monospace", 4),
];
const ATTRIBUTES: [(&str, u8); 6] = [
    ("bold", 1),
    ("italic", 2),
    ("underlined", 4),
    ("struck through", 8),
    ("superscript", 0x10),
    ("subscript", 0x20),
];
/// With this bit, the two above it are the kind of a shadow and no attributes.
const EFFECT: u8 = 0x80;
const COLORS: [(&str, u16); 16] = [
    ("black", 0),
    ("white", 1),
    ("red", 2),
    ("lime", 3),
    ("blue", 4),
    ("magenta", 5),
    ("yellow", 6),
    ("cyan", 7),
    ("dark red", 8),
    ("green", 9),
    ("dark blue", 10),
    ("purple", 11),
    ("olive", 12),
    ("teal", 13),
    ("gray", 14),
    ("light gray", 15),
];
const SYSTEM_COLOR: &str = "system color";

/// How a text or field looks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontStyle {
    pub face: String,
    pub size: u8,
    /// The bits of Notes, such as 1 for bold.
    pub attributes: u8,
    /// Red, green and blue, or the color that the system has for texts.
    pub color: Option<[u8; 3]>,
}

impl FontStyle {
    /// Reads the four bytes that Notes stores. `faces` are those of the element.
    pub fn read(font: [u8; 4], faces: &HashMap<u8, String>) -> Self {
        let [face, attributes, color, size] = font;
        let name = FACES.iter().find(|f| f.1 == face).map(|f| f.0.to_owned());
        let name = name.or_else(|| faces.get(&face).cloned());
        Self {
            face: name.unwrap_or_else(|| format!("typeface {face}")),
            size,
            attributes: attributes & Self::visible(attributes),
            color: Some(color_by_number(color.into()).unwrap_or_default()),
        }
    }

    /// The bits of attributes that a text can show.
    pub fn visible(attributes: u8) -> u8 {
        match attributes & EFFECT {
            0 => 0x3F,
            _ => 0x0F,
        }
    }

    /// Takes the exact color from a record that follows the text.
    pub fn read_color(&mut self, body: &[u8]) {
        let [flags, _, red, green, blue, ..] = *body else {
            return;
        };
        if flags & 8 != 0 {
            self.color = None;
        } else if flags & 1 != 0 {
            self.color = Some([red, green, blue]);
        }
    }

    /// The number of the color, as views have no exact ones for texts.
    pub(crate) fn number_in_view(&self) -> Result<u8, String> {
        self.number_of_color("a text in a view")
    }

    /// The number of the color for something, as `what` calls it, that has no exact ones.
    pub(crate) fn number_of_color(&self, what: &str) -> Result<u8, String> {
        let color = self
            .color
            .ok_or_else(|| format!("{what} cannot have the system color"))?;
        let (number, is_exact) = color_number(color);
        if is_exact {
            return Ok(number);
        }
        let near = Self {
            color: color_by_number(number.into()),
            ..self.clone()
        };
        Err(format!(
            "{what} can only have the 240 colors of Notes; the nearest is in '{near}'"
        ))
    }

    /// The number of the typeface, if it is not one that the element has to list.
    pub fn known_face(&self) -> Option<u8> {
        let known = FACES.iter().find(|f| f.0 == self.face).map(|f| f.1);
        known.or_else(|| self.face.strip_prefix("typeface ")?.parse().ok())
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts = text.split(',').map(str::trim);
        let first = parts.next().unwrap_or_default();
        let missing = || format!("'{first}' is no font; one such as 'Arial 10' is expected");
        let (face, size) = first.rsplit_once(' ').ok_or_else(missing)?;
        let size: u8 = size.parse().map_err(|_| missing())?;
        let face = face.trim();
        if face.is_empty() {
            return Err(missing());
        }
        if face.len() > 31 || face.contains(char::is_control) {
            return Err(format!("'{face}' is too long for the name of a font"));
        }
        let known = FACES.iter().find(|f| f.0.eq_ignore_ascii_case(face));
        let mut out = Self {
            face: known.map_or(face, |f| f.0).to_owned(),
            size,
            attributes: 0,
            color: Some([0; 3]),
        };
        let mut has_color = false;
        for part in parts {
            if let Some((_, bit)) = ATTRIBUTES.iter().find(|a| a.0 == part) {
                if out.attributes & bit != 0 {
                    return Err(format!("'{part}' is there twice"));
                }
                out.attributes |= bit;
                continue;
            }
            let color = parse_color(part)
                .ok_or_else(|| format!("'{part}' is no color and no property of a font"))?;
            if has_color {
                return Err(format!("'{part}' is a second color"));
            }
            (out.color, has_color) = (color, true);
        }
        if out.attributes & 0x30 == 0x30 {
            return Err("'subscript' does not fit 'superscript'".into());
        }
        Ok(out)
    }
}

impl fmt::Display for FontStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.face.replace([',', '\n'], " "), self.size)?;
        for (name, bit) in ATTRIBUTES {
            if self.attributes & bit != 0 {
                write!(f, ", {name}")?;
            }
        }
        match self.color {
            Some([0, 0, 0]) => Ok(()),
            color => write!(f, ", {}", color_text(color)),
        }
    }
}

pub(crate) fn color_text(color: Option<[u8; 3]>) -> String {
    let Some(rgb) = color else {
        return SYSTEM_COLOR.to_owned();
    };
    let named = COLORS.iter().find(|c| color_by_number(c.1) == Some(rgb));
    match named {
        Some((name, _)) => (*name).to_owned(),
        None => format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
    }
}

/// A color such as `dark blue` or `#1f4e79`. The inner `None` is the color of the system.
pub fn parse_color(text: &str) -> Option<Option<[u8; 3]>> {
    if text == SYSTEM_COLOR {
        return Some(None);
    }
    if let Some((_, number)) = COLORS.iter().find(|c| c.0 == text) {
        return Some(color_by_number(*number));
    }
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some(Some([part(0)?, part(2)?, part(4)?]))
}

/// The number of a color, and whether it is exactly this one.
pub fn color_number(rgb: [u8; 3]) -> (u8, bool) {
    let named = COLORS.iter().find(|c| color_by_number(c.1) == Some(rgb));
    match named {
        Some((_, number)) => (*number as u8, true),
        None => {
            let number = nearest_color(rgb);
            (number, color_by_number(number.into()) == Some(rgb))
        }
    }
}

/// Where a paragraph begins or ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Margin {
    Twips(u16),
    Percent(u16),
}

const ALIGNMENTS: [(&str, u16); 5] = [
    ("left aligned", 0),
    ("right aligned", 1),
    ("justified", 2),
    ("centered", 3),
    ("no line breaks", 4),
];
/// The formula is in a section of its own.
const BY_FORMULA: &str = "hidden by a formula";
/// The right margin also counts on the screen.
const SHOW_RIGHT_MARGIN: u16 = 0x80;
/// Without it, the preview hides what is hidden when reading or editing.
const OWN_PREVIEW: u16 = 0x100;
const PREVIEW: u16 = 0x6000;
/// Which of the three flags has a property, and its bit.
const FLAGS: [(&str, usize, u16); 15] = [
    ("new page", 0, 1),
    ("keep with next", 0, 2),
    ("keep together", 0, 4),
    ("hidden when reading", 0, 0x10),
    ("hidden when editing", 0, 0x20),
    ("hidden when printing", 0, 0x40),
    ("hidden when copying", 0, 0x200),
    ("hidden in the preview", 0, 0x2000),
    ("hidden when editing in the preview", 0, 0x4000),
    ("hidden in Notes", 0, 0x8000),
    ("hidden on the web", 1, 1),
    ("hidden on mobile devices", 2, 2),
    ("hidden when embedded", 2, 1),
    ("right to left", 1, 0x4000),
    (BY_FORMULA, 0, 0x800),
];
const LISTS: [(&str, u16, u16); 9] = [
    ("bullets", 0x400, 0),
    ("circles", 0x400, 0x800),
    ("squares", 0x400, 0x1000),
    ("checked boxes", 0x400, 2),
    ("empty boxes", 0x400, 0x2000),
    ("numbers", 0x1000, 0),
    ("letters A", 0x1000, 0x1800),
    ("letters a", 0x1000, 0x1802),
    ("Roman numbers I", 0x1000, 0x802),
];
const ROMAN_SMALL: (&str, u16, u16) = ("Roman numbers i", 0x1000, 0x1002);
const LIST_BITS: (u16, u16) = (0x1400, 0x3802);
const TAB_KINDS: [&str; 4] = ["", "right ", "decimal ", "centered "];

/// Positions in the definition of a paragraph style.
const ALIGNMENT: usize = 2;
const LINE_SPACING: usize = 4;
const SPACE_BEFORE: usize = 6;
const SPACE_AFTER: usize = 8;
const TAB_COUNT: usize = 16;
const TABS: usize = 18;
const FLAGS_1: usize = 58;
const TAB_TYPES: usize = 60;
const FLAGS_2: usize = 64;
const DEFINITION: usize = 66;
/// Newer definitions go on with the margins as they were given, and some with more
/// flags after them.
const WITH_MARGINS: usize = 78;
const FLAGS_3: usize = 82;
const WITH_FLAGS: usize = 86;
const HAS_FLAGS: u16 = 0x8000;
/// Each margin with its two places, and the bits for a length, percent and a default.
const MARGINS: [(&str, usize, usize, [u16; 3]); 3] = [
    ("left", 10, 66, [4, 8, 0x100]),
    ("right", 12, 74, [0x40, 0x80, 0x400]),
    ("first line", 14, 70, [0x10, 0x20, 0x200]),
];

/// How a paragraph looks, and where it is hidden.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ParagraphStyle {
    pub alignment: u16,
    /// Left, right and that of the first line.
    pub margins: [Margin; 3],
    /// In halves of a line: 0 for one line, 1 for one and a half.
    pub line_spacing: u16,
    pub before: u16,
    pub after: u16,
    /// The kind and the position of each.
    pub tabs: Vec<(u8, u16)>,
    /// The bits of Notes that a text can show.
    flags: [u16; 3],
}

impl Default for ParagraphStyle {
    fn default() -> Self {
        Self {
            alignment: 0,
            margins: [
                Margin::Twips(NO_INDENT),
                Margin::Twips(0),
                Margin::Twips(NO_INDENT),
            ],
            line_spacing: 0,
            before: 0,
            after: 0,
            tabs: Vec::new(),
            flags: [0; 3],
        }
    }
}

fn u16_at(body: &[u8], at: usize) -> u16 {
    let bytes = body.get(at..at + 2);
    bytes.map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

/// All bits that a text can show.
fn shown_flags() -> [u16; 3] {
    let mut out = [LIST_BITS.0, LIST_BITS.1, 0];
    for (_, flags, bit) in FLAGS {
        out[flags] |= bit;
    }
    out
}

fn list_of(flags: [u16; 3]) -> Option<&'static str> {
    let bits = (flags[0] & LIST_BITS.0, flags[1] & LIST_BITS.1);
    let mut lists = LISTS.iter().chain([&ROMAN_SMALL]);
    lists.find(|l| (l.1, l.2) == bits).map(|l| l.0)
}

impl ParagraphStyle {
    /// The definition that Notes stores for a new style, with its number.
    pub fn new_definition(&self, number: u16) -> Vec<u8> {
        let mut plain = vec![0; WITH_MARGINS];
        let defaults = MARGINS.iter().fold(0, |bits, m| bits | m.3[2]);
        let [left, right, first] = MARGINS.map(|m| m.3);
        let words = [
            (0, number),
            (MARGINS[0].1, NO_INDENT),
            (MARGINS[2].1, NO_INDENT),
            (FLAGS_1, OWN_PREVIEW),
            (FLAGS_2, defaults | left[0] | right[1] | first[0]),
        ];
        for (at, word) in words {
            plain[at..at + 2].copy_from_slice(&word.to_le_bytes());
        }
        self.write(&Self::default(), &plain)
    }

    pub fn is_hidden_by_formula(&self) -> bool {
        self.flags[0] & 0x800 != 0
    }

    /// Reads the definition that Notes stores.
    pub fn read(body: &[u8]) -> Self {
        let mut flags = [u16_at(body, FLAGS_1), u16_at(body, FLAGS_2), 0];
        if flags[1] & HAS_FLAGS != 0 && u16_at(body, WITH_MARGINS) == 1 {
            flags[2] = u16_at(body, FLAGS_3);
        }
        let is_new = body.len() >= WITH_MARGINS;
        let types =
            u32::from(u16_at(body, TAB_TYPES)) | u32::from(u16_at(body, TAB_TYPES + 2)) << 16;
        let count = usize::from(u16_at(body, TAB_COUNT)).min(MAX_TABS);
        let tabs = (0..count).map(|i| {
            let position = u16_at(body, TABS + 2 * i) as i16;
            let kind = types.checked_shr(2 * i as u32).unwrap_or(0) as u8 & 3;
            // Old ones only are negative.
            let kind = if kind == 0 && position < 0 { 2 } else { kind };
            (kind, position.unsigned_abs())
        });
        let shown = shown_flags();
        Self {
            alignment: u16_at(body, ALIGNMENT),
            margins: MARGINS.map(|(name, at, given, [_, percent, default])| {
                match (flags[1] & default != 0, flags[1] & percent != 0) {
                    (true, _) if name == "right" => Margin::Twips(0),
                    (true, _) => Margin::Twips(NO_INDENT),
                    (_, true) if is_new => Margin::Percent(u16_at(body, given + 2)),
                    // Notes does not use the old value.
                    (_, true) => Margin::Percent(0),
                    _ if is_new => Margin::Twips(u16_at(body, given)),
                    _ => Margin::Twips(u16_at(body, at)),
                }
            }),
            line_spacing: u16_at(body, LINE_SPACING),
            before: u16_at(body, SPACE_BEFORE),
            after: u16_at(body, SPACE_AFTER),
            tabs: tabs.collect(),
            flags: [0, 1, 2].map(|i| flags[i] & shown[i]),
        }
    }

    /// The definition with what is different from `before`. The rest stays as it
    /// is in `body`.
    pub fn write(&self, before: &Self, body: &[u8]) -> Vec<u8> {
        let mut out = body.to_vec();
        out.resize(out.len().max(DEFINITION), 0);
        let shown = shown_flags();
        let has_new_flags = self.flags[2] != before.flags[2];
        let has_new_margins = self.margins != before.margins;
        let extends = out.len() < WITH_MARGINS && (has_new_flags || has_new_margins);
        if extends {
            out.splice(DEFINITION..DEFINITION, [0; WITH_MARGINS - DEFINITION]);
        }
        if has_new_flags {
            out.resize(out.len().max(WITH_FLAGS), 0);
        }
        let third = u16_at(&out, FLAGS_3);
        let mut put = |at: usize, value: u16| out[at..at + 2].copy_from_slice(&value.to_le_bytes());
        let mut second = u16_at(body, FLAGS_2);
        let numbers = [
            (ALIGNMENT, before.alignment, self.alignment),
            (LINE_SPACING, before.line_spacing, self.line_spacing),
            (SPACE_BEFORE, before.before, self.before),
            (SPACE_AFTER, before.after, self.after),
        ];
        for (at, old, new) in numbers {
            if old != new {
                put(at, new);
            }
        }
        for (i, (name, at, given, bits)) in MARGINS.into_iter().enumerate() {
            if self.margins[i] == before.margins[i] && !extends {
                continue;
            }
            let [length, percent, default] = bits;
            // A default stays one.
            if self.margins[i] == before.margins[i] && second & default != 0 {
                continue;
            }
            second &= !(length | percent | default);
            match self.margins[i] {
                Margin::Twips(value) => {
                    second |= length;
                    put(at, if name == "right" { 0 } else { value });
                    put(given, value);
                }
                Margin::Percent(value) => {
                    second |= percent;
                    put(given + 2, value);
                }
            }
        }
        if self.tabs != before.tabs {
            put(TAB_COUNT, self.tabs.len() as u16);
            let mut types = 0u32;
            for i in 0..MAX_TABS {
                let (kind, position) = self.tabs.get(i).copied().unwrap_or_default();
                // Only the first ones have a place for it, see `parse_tabs`.
                types |= u32::from(kind).checked_shl(2 * i as u32).unwrap_or(0);
                put(TABS + 2 * i, position);
            }
            put(TAB_TYPES, types as u16);
            put(TAB_TYPES + 2, (types >> 16) as u16);
        }
        let mut first = u16_at(body, FLAGS_1);
        if self.margins[1] != before.margins[1] {
            first |= SHOW_RIGHT_MARGIN;
        }
        if self.flags != before.flags {
            first = first & !shown[0] | self.flags[0];
            if first & PREVIEW != 0 {
                first |= OWN_PREVIEW;
            }
            second = second & !shown[1] | self.flags[1];
        }
        if has_new_flags {
            second |= HAS_FLAGS;
            put(WITH_MARGINS, 1);
            put(FLAGS_3, third & !shown[2] | self.flags[2]);
        }
        put(FLAGS_1, first);
        put(FLAGS_2, second);
        out
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self::default();
        let mut has = [false; 3];
        let mut seen: Vec<&str> = Vec::new();
        let is_empty = text.trim().is_empty() || text.trim() == "plain";
        for part in text.split(',').map(str::trim).filter(|_| !is_empty) {
            let unknown = || format!("'{part}' is no property of a paragraph");
            let key: &str;
            if let Some((_, value)) = ALIGNMENTS.iter().find(|a| a.0 == part) {
                key = "an alignment";
                out.alignment = *value;
            } else if let Some(flag) = FLAGS.iter().find(|f| f.0 == part) {
                key = flag.0;
                out.flags[flag.1] |= flag.2;
            } else if let Some(list) = LISTS.iter().chain([&ROMAN_SMALL]).find(|l| l.0 == part) {
                key = "a list";
                out.flags[0] |= list.1;
                out.flags[1] |= list.2;
            } else if let Some(value) = part.strip_prefix("line spacing ") {
                key = "line spacing";
                out.line_spacing = parse_lines(value).ok_or_else(unknown)?;
            } else if let Some(value) = part.strip_prefix("space before ") {
                key = "space before";
                out.before = parse_lines(value).ok_or_else(unknown)?;
            } else if let Some(value) = part.strip_prefix("space after ") {
                key = "space after";
                out.after = parse_lines(value).ok_or_else(unknown)?;
            } else if let Some(value) = part.strip_prefix("tabs ") {
                key = "tabs";
                out.tabs = parse_tabs(value).ok_or_else(unknown)?;
            } else {
                let found = MARGINS.iter().enumerate().find_map(|(i, margin)| {
                    let value = part.strip_prefix(margin.0)?.strip_prefix(' ')?;
                    Some((i, margin.0, value))
                });
                let (i, name, value) = found.ok_or_else(unknown)?;
                key = name;
                has[i] = true;
                out.margins[i] = parse_margin(value).ok_or_else(unknown)?;
            }
            if seen.contains(&key) {
                return Err(format!("'{part}': {key} is there twice"));
            }
            seen.push(key);
        }
        // The first line begins where the others do.
        if !has[2] {
            out.margins[2] = out.margins[0];
        }
        Ok(out)
    }
}

/// Notes stores half lines and shows 1 for none, as for the space between lines.
fn lines_text(halves: u16) -> String {
    (f64::from(halves) / 2.0 + 1.0).to_string()
}

fn parse_lines(text: &str) -> Option<u16> {
    let halves = text.parse::<f64>().ok()? * 2.0 - 2.0;
    let is_whole = halves.fract() == 0.0 && (0.0..=1000.0).contains(&halves);
    is_whole.then_some(halves as u16)
}

pub(crate) fn twips_text(twips: u16) -> String {
    let cm = f64::from(twips) / TWIPS_PER_CM;
    let texts = (0..5).map(|digits| format!("{cm:.digits$}"));
    let mut exact = texts.filter(|t| parse_twips(t) == Some(twips));
    exact.next().unwrap_or_else(|| cm.to_string()) + "cm"
}

pub(crate) fn parse_twips(cm: &str) -> Option<u16> {
    let twips = (cm.trim().parse::<f64>().ok()? * TWIPS_PER_CM).round();
    (0.0..=65535.0).contains(&twips).then_some(twips as u16)
}

fn margin_text(margin: Margin) -> String {
    match margin {
        Margin::Twips(twips) => twips_text(twips),
        Margin::Percent(percent) => format!("{percent}%"),
    }
}

fn parse_margin(text: &str) -> Option<Margin> {
    if let Some(percent) = text.strip_suffix('%') {
        let percent = percent.parse().ok();
        return percent.filter(|p| *p <= 1000).map(Margin::Percent);
    }
    parse_twips(text.strip_suffix("cm")?).map(Margin::Twips)
}

fn parse_tabs(text: &str) -> Option<Vec<(u8, u16)>> {
    let tabs = text.split('/').map(|tab| {
        let tab = tab.trim();
        let kinds = TAB_KINDS.iter().enumerate().skip(1);
        let mut kinds = kinds.filter_map(|(i, k)| Some((i as u8, tab.strip_prefix(k)?)));
        let (kind, position) = kinds.next().unwrap_or((0, tab));
        let position = parse_twips(position.strip_suffix("cm")?)?;
        (position <= 0x7FFF).then_some((kind, position))
    });
    let tabs: Option<Vec<_>> = tabs.collect();
    // Notes stores the kinds of the first ones only.
    tabs.filter(|t| t.len() <= MAX_TABS && t.iter().skip(TAB_KINDS_STORED).all(|t| t.0 == 0))
}

impl fmt::Display for ParagraphStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        if self.alignment != 0 {
            let name = ALIGNMENTS.iter().find(|a| a.1 == self.alignment);
            parts.push(name.map_or("left aligned", |a| a.0).to_owned());
        }
        let [left, right, first] = self.margins;
        if left != Margin::Twips(NO_INDENT) {
            parts.push(format!("left {}", margin_text(left)));
        }
        if first != left {
            parts.push(format!("first line {}", margin_text(first)));
        }
        if right != Margin::Twips(0) {
            parts.push(format!("right {}", margin_text(right)));
        }
        let spaces = [
            ("line spacing", self.line_spacing),
            ("space before", self.before),
            ("space after", self.after),
        ];
        for (name, value) in spaces {
            if value != 0 {
                parts.push(format!("{name} {}", lines_text(value)));
            }
        }
        if !self.tabs.is_empty() {
            let tabs = self.tabs.iter();
            let tabs = tabs.map(|(k, p)| TAB_KINDS[usize::from(*k)].to_owned() + &twips_text(*p));
            parts.push(format!("tabs {}", tabs.collect::<Vec<_>>().join(" / ")));
        }
        parts.extend(list_of(self.flags).map(str::to_owned));
        let flags = FLAGS.iter();
        let flags = flags.filter(|(_, flags, bit)| self.flags[*flags] & bit != 0);
        parts.extend(flags.map(|(name, ..)| (*name).to_owned()));
        match parts.is_empty() {
            true => f.write_str("plain"),
            false => f.write_str(&parts.join(", ")),
        }
    }
}

/// What a name in the section `styles` stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StyleLook {
    Font(FontStyle),
    Paragraph(ParagraphStyle),
    Cell(CellStyle),
}

/// What a style is for. Each kind has a default of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Font,
    Paragraph,
    Cell,
}

impl StyleKind {
    /// How the names begin that are made here.
    fn letter(self) -> &'static str {
        match self {
            Self::Font => "f",
            Self::Paragraph => "p",
            Self::Cell => "c",
        }
    }
}

impl fmt::Display for StyleLook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StyleLook::Font(font) => font.fmt(f),
            StyleLook::Paragraph(paragraph) => paragraph.fmt(f),
            StyleLook::Cell(cell) => cell.fmt(f),
        }
    }
}

/// A line of the section `styles`, such as `font label: Arial 10, bold`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextStyle {
    pub name: String,
    pub look: StyleLook,
    /// The numbers of the paragraph styles in the element.
    pub numbers: Vec<u16>,
    /// The formula that hides the paragraphs, if the look has `hidden by a formula`.
    pub hide_when: Option<String>,
}

impl TextStyle {
    pub fn parse(line: &str) -> Result<Self, String> {
        let wrong = || {
            format!("'{line}' is no style; a line such as 'font title: Arial 16, bold' is expected")
        };
        let (head, look) = line.split_once(':').ok_or_else(wrong)?;
        let (kind, name) = head.split_once(' ').ok_or_else(wrong)?;
        if !is_style_name(name) {
            return Err(format!(
                "'{name}' cannot be the name of a style: a letter, then letters, digits, _ and -"
            ));
        }
        let look = look.trim();
        let look = match kind {
            "font" => FontStyle::parse(look).map(StyleLook::Font),
            "paragraph" => ParagraphStyle::parse(look).map(StyleLook::Paragraph),
            "cell" => CellStyle::parse(look).map(StyleLook::Cell),
            _ => return Err(wrong()),
        };
        Ok(Self {
            name: name.to_owned(),
            look: look.map_err(|e| format!("style {name}: {e}"))?,
            numbers: Vec::new(),
            hide_when: None,
        })
    }

    pub fn is_font(&self) -> bool {
        self.kind() == StyleKind::Font
    }

    pub fn kind(&self) -> StyleKind {
        match self.look {
            StyleLook::Font(_) => StyleKind::Font,
            StyleLook::Paragraph(_) => StyleKind::Paragraph,
            StyleLook::Cell(_) => StyleKind::Cell,
        }
    }

    /// Whether two have the same name and are for the same.
    pub fn has_name_of(&self, other: &Self) -> bool {
        self.name == other.name && self.kind() == other.kind()
    }
}

impl fmt::Display for TextStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind() {
            StyleKind::Font => "font",
            StyleKind::Paragraph => "paragraph",
            StyleKind::Cell => "cell",
        };
        write!(f, "{kind} {}: {}", self.name, self.look)
    }
}

const HIDDEN_BEGIN: &str = "paragraph ";
const HIDDEN_END: &str = ", hide when (formula)";

/// The formulas that hide paragraphs, each with the heading of its section and all styles
/// that have it.
pub fn hide_formulas(styles: &[TextStyle]) -> Vec<(String, &str)> {
    let mut found: Vec<(&str, Vec<&str>)> = Vec::new();
    for style in styles {
        let Some(formula) = style.hide_when.as_deref() else {
            continue;
        };
        match found.iter_mut().find(|f| f.0 == formula) {
            Some((_, names)) => names.push(&style.name),
            None => found.push((formula, vec![&style.name])),
        }
    }
    let heading = |names: &[&str]| format!("{HIDDEN_BEGIN}{}{HIDDEN_END}", names.join(", "));
    let found = found.into_iter();
    found.map(|(text, names)| (heading(&names), text)).collect()
}

/// The names in the heading of a section with a formula that hides paragraphs.
pub fn styles_of_hide_heading(heading: &str) -> Option<Vec<&str>> {
    let names = heading.strip_prefix(HIDDEN_BEGIN)?;
    let names = names.strip_suffix(HIDDEN_END)?;
    Some(names.split(',').map(str::trim).collect())
}

pub fn is_style_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(char::is_alphabetic)
        && name.chars().count() <= 32
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// The typefaces from the field `$Fonts` by number.
pub fn font_faces(value: &[u8]) -> HashMap<u8, String> {
    const FONT_TABLE: u16 = 0xFF8B;
    const ENTRY: usize = 34;
    let records = walk_cd(value).records.into_iter();
    let tables = records.filter(|r| r.signature == FONT_TABLE && r.body.len() >= 2);
    let entries = tables.flat_map(|r| r.body[2..].chunks_exact(ENTRY));
    let named = entries.filter_map(|entry| {
        let name = entry[2..].split(|b| *b == 0).next()?;
        let name = decode_lmbcs(name);
        (!name.is_empty()).then_some((entry[0], name))
    });
    named.collect()
}

/// The definitions of the paragraph styles of an element by number, each with the
/// formula that hides it.
pub(crate) type Definitions<'d> = BTreeMap<u16, (&'d [u8], &'d [u8])>;

/// Paragraph styles with one name.
struct Group<'d> {
    look: ParagraphStyle,
    formula: &'d [u8],
    name: Option<usize>,
    numbers: Vec<u16>,
    count: usize,
}

/// The numbers of the font, the paragraph style and that of the cell of a piece of text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PieceStyles {
    pub(crate) font: Option<usize>,
    pub(crate) paragraph: Option<usize>,
    pub(crate) cell: Option<usize>,
}

/// Gives names to all fonts, paragraph styles and looks of cells. `fonts` are those of
/// the pieces of the text with their number of characters, `paragraphs` the numbers of
/// the styles of the lines, and `cells` the looks for the marks of cells. `stored` are
/// the lines of the field with the names.
///
/// Returns the styles, and those of each piece.
pub(crate) fn name_styles(
    fonts: &[(Option<FontStyle>, usize)],
    paragraphs: &[Option<u16>],
    cells: &[Option<CellStyle>],
    definitions: &Definitions<'_>,
    stored: &[String],
) -> (Vec<TextStyle>, Vec<PieceStyles>) {
    let mut names = StoredNames::read(stored);

    let mut used: Vec<(&FontStyle, usize)> = Vec::new();
    for (font, count) in fonts {
        if let Some(font) = font {
            match used.iter_mut().find(|u| u.0 == font) {
                Some(entry) => entry.1 += count,
                None => used.push((font, *count)),
            }
        }
    }
    let most = |counts: &mut dyn Iterator<Item = usize>| {
        let mut best = (0, 0);
        for (i, count) in counts.enumerate() {
            if count > best.1 {
                best = (i, count);
            }
        }
        best.0
    };
    let default = most(&mut used.iter().map(|u| u.1));
    let looks: Vec<StyleLook> = used
        .iter()
        .map(|u| StyleLook::Font((*u.0).clone()))
        .collect();
    let looks = looks.into_iter().map(|l| (l, Vec::new()));
    let mut styles = names.assign(looks, default, StyleKind::Font);
    let font_count = styles.len();
    let part_styles = fonts.iter().map(|(font, _)| {
        let font = font.as_ref()?;
        styles
            .iter()
            .position(|s| s.look == StyleLook::Font(font.clone()))
    });
    let part_styles: Vec<_> = part_styles.collect();

    // Those with the same look and formula are one.
    let mut groups: Vec<Group<'_>> = Vec::new();
    for (number, (body, formula)) in definitions {
        let count = paragraphs.iter().filter(|p| **p == Some(*number)).count();
        let look = ParagraphStyle::read(body);
        // Unless the user has given them different names.
        let name = names.of_number(*number, &look);
        // Designer gives new numbers, which have no name yet.
        let fits = |g: &Option<usize>| *g == name || name.is_none();
        let mut same = groups.iter_mut();
        let same = same.find(|g| g.look == look && g.formula == *formula && fits(&g.name));
        match same {
            Some(group) => {
                group.numbers.push(*number);
                group.count += count;
            }
            None => groups.push(Group {
                look,
                formula,
                name,
                numbers: vec![*number],
                count,
            }),
        }
    }
    // A formula stays with a style that has a name, also if no line has it.
    groups.retain(|g| g.count > 0 || g.name.is_some() && !g.formula.is_empty());
    let default = most(&mut groups.iter().map(|g| g.count));
    let looks = groups.into_iter();
    let looks = looks.map(|g| (StyleLook::Paragraph(g.look), g.numbers));
    styles.extend(names.assign(looks, default, StyleKind::Paragraph));
    let line_styles = paragraphs.iter().map(|number| {
        let mut found = styles.iter().skip(font_count);
        Some(font_count + found.position(|s| number.is_some_and(|n| s.numbers.contains(&n)))?)
    });
    let line_styles: Vec<_> = line_styles.collect();

    let mut counts: Vec<(&CellStyle, usize)> = Vec::new();
    for cell in cells.iter().flatten() {
        match counts.iter_mut().find(|c| c.0 == cell) {
            Some(count) => count.1 += 1,
            None => counts.push((cell, 1)),
        }
    }
    let default = most(&mut counts.iter().map(|c| c.1));
    let looks = counts.into_iter();
    let looks = looks.map(|(look, _)| (StyleLook::Cell(look.clone()), Vec::new()));
    styles.extend(names.assign(looks, default, StyleKind::Cell));
    let cell_style = |cell: &Option<CellStyle>| {
        let cell = cell.as_ref()?;
        let is_same = |s: &TextStyle| matches!(&s.look, StyleLook::Cell(c) if c == cell);
        styles.iter().position(is_same)
    };
    let cell_styles: Vec<_> = cells.iter().map(cell_style).collect();
    // The user has given them an order. New ones come last.
    let order = std::mem::take(&mut names.reserved);
    styles.extend(names.unused(&styles));
    let place = |s: &TextStyle| {
        let mut known = order.iter();
        let place = known.position(|(name, kind)| *name == s.name && *kind == s.kind());
        place.unwrap_or(order.len())
    };
    let mut sorted: Vec<usize> = (0..styles.len()).collect();
    sorted.sort_by_key(|i| place(&styles[*i]));
    let moved = |old: Option<usize>| sorted.iter().position(|i| Some(*i) == old);
    let pieces = part_styles.into_iter().zip(line_styles).zip(cell_styles);
    let pieces = pieces.map(|((font, paragraph), cell)| PieceStyles {
        font: moved(font),
        paragraph: moved(paragraph),
        cell: moved(cell),
    });
    let styles = sorted.iter().map(|i| styles[*i].clone()).collect();
    (styles, pieces.collect())
}

/// In the numbers of a font: the titles of columns are behind their values, and the
/// parts of a calendar are behind them.
const TITLES: u16 = 1000;
const CALENDARS: u16 = 2000;

/// The styles of a view, and which of them the values and the title of each column
/// have, and the parts of a calendar.
type ViewFonts = (Vec<TextStyle>, Vec<(usize, usize)>, Vec<usize>);

/// Gives names to the fonts of the values and the titles of the columns of a view,
/// and of a calendar. `stored` are the lines of the field with the names.
pub(crate) fn name_column_fonts(
    values: &[FontStyle],
    titles: &[FontStyle],
    calendar: &[FontStyle],
    stored: &[String],
) -> ViewFonts {
    let mut styles = StoredNames::read(stored).styles;
    styles.retain(TextStyle::is_font);
    let given = styles.len();
    let mut kinds: Vec<Vec<usize>> = Vec::new();
    for (looks, first, own, other, letter) in [
        (values, 1, DEFAULT_STYLE, TITLE_STYLE, "f"),
        (titles, TITLES + 1, TITLE_STYLE, DEFAULT_STYLE, "t"),
        (calendar, CALENDARS + 1, DEFAULT_STYLE, "", "c"),
    ] {
        // Titles do not get the names that were made for values.
        let is_calendar = first > CALENDARS;
        let start = if is_calendar { 0 } else { styles.len() };
        let has_look = |s: &TextStyle, look: &FontStyle| s.look == StyleLook::Font(look.clone());
        let known = |styles: &[TextStyle], i: usize, look: &FontStyle| {
            let number = u16::try_from(i).ok().and_then(|i| i.checked_add(first));
            let find = |is: &dyn Fn(&TextStyle) -> bool| {
                let mut all = styles.iter().enumerate();
                let fits = |i: usize| i < given || i >= start;
                all.position(|(i, s)| fits(i) && has_look(s, look) && is(s))
            };
            let has_number = |s: &TextStyle| number.is_some_and(|n| s.numbers.contains(&n));
            let named = find(&has_number).or_else(|| find(&|s| s.name == own));
            named.or_else(|| find(&|s| s.name != other))
        };
        // The most common look that has no name yet, unless the user has named it.
        let mut counts: Vec<(&FontStyle, usize)> = Vec::new();
        for (i, look) in looks.iter().enumerate() {
            if known(&styles, i, look).is_some() {
                continue;
            }
            match counts.iter_mut().find(|c| c.0 == look) {
                Some(count) => count.1 += 1,
                None => counts.push((look, 1)),
            }
        }
        let most = counts.iter().map(|c| c.1).max();
        let main = counts.iter().position(|c| Some(c.1) == most);
        let is_taken = styles.iter().any(|s| s.name == own);
        let mut last = 0;
        for (i, (look, _)) in counts.iter().enumerate() {
            let name = match Some(i) == main && !is_taken && !is_calendar {
                true => own.to_owned(),
                false => loop {
                    last += 1;
                    let name = format!("{letter}{last}");
                    if !styles.iter().any(|s| s.name == name) {
                        break name;
                    }
                },
            };
            styles.push(TextStyle {
                name,
                look: StyleLook::Font((*look).clone()),
                numbers: Vec::new(),
                hide_when: None,
            });
        }
        let found = looks.iter().enumerate();
        // All of them have a name now.
        kinds.push(
            found
                .map(|(i, l)| known(&styles, i, l).unwrap_or(0))
                .collect(),
        );
    }
    let new = |name: &str, styles: &[TextStyle]| styles.iter().position(|s| s.name == name);
    let mut order: Vec<usize> = (0..styles.len()).collect();
    if stored.is_empty() {
        for name in [TITLE_STYLE, DEFAULT_STYLE] {
            if let Some(at) = new(name, &styles).and_then(|i| order.iter().position(|o| *o == i)) {
                order[..=at].rotate_right(1);
            }
        }
    }
    let place = |old: usize| order.iter().position(|o| *o == old).unwrap_or(0);
    let pairs = kinds[0].iter().zip(&kinds[1]);
    let fonts = pairs.map(|(v, t)| (place(*v), place(*t))).collect();
    let calendar = kinds[2].iter().map(|c| place(*c)).collect();
    for style in &mut styles {
        style.numbers.clear();
    }
    let styles = order.iter().map(|i| styles[*i].clone()).collect();
    (styles, fonts, calendar)
}

/// The lines for the field with the names of the fonts of columns. `columns` has the
/// names for the values and the title of each, and `calendar` those of its parts.
pub fn stored_column_styles(
    styles: &[TextStyle],
    columns: &[(String, String)],
    calendar: &[String],
) -> Vec<String> {
    let mut styles = styles.to_vec();
    for style in &mut styles {
        let numbers = (1..).zip(columns).flat_map(|(i, (value, title))| {
            let value = (*value == style.name).then_some(i);
            [value, (*title == style.name).then_some(TITLES + i)]
        });
        let parts = (CALENDARS + 1..).zip(calendar);
        let parts = parts.filter(|(_, name)| **name == style.name);
        style.numbers = numbers.flatten().chain(parts.map(|p| p.0)).collect();
    }
    stored_styles(&styles)
}

/// The names that a user has given.
struct StoredNames {
    styles: Vec<TextStyle>,
    /// All of them, also those that are taken.
    reserved: Vec<(String, StyleKind)>,
}

impl StoredNames {
    /// The lines are those of the section, for a paragraph with ` = ` and the numbers.
    fn read(lines: &[String]) -> Self {
        let styles = lines.iter().filter_map(|line| {
            let (line, numbers) = line.split_once(" = ").unwrap_or((line, ""));
            let mut style = TextStyle::parse(line).ok()?;
            style.numbers = numbers.split(' ').filter_map(|n| n.parse().ok()).collect();
            Some(style)
        });
        let styles: Vec<TextStyle> = styles.collect();
        Self {
            reserved: styles.iter().map(|s| (s.name.clone(), s.kind())).collect(),
            styles,
        }
    }

    /// Which of the names a paragraph style has.
    fn of_number(&self, number: u16, look: &ParagraphStyle) -> Option<usize> {
        let is_look = |s: &TextStyle| matches!(&s.look, StyleLook::Paragraph(p) if p == look);
        let mut styles = self.styles.iter();
        styles.position(|s| s.numbers.contains(&number) && is_look(s))
    }

    /// The name for a look, which is then taken.
    fn take(&mut self, look: &StyleLook, numbers: &[u16]) -> Option<String> {
        let same = |s: &TextStyle| s.look == *look;
        let has_number = |s: &TextStyle| s.numbers.iter().any(|n| numbers.contains(n));
        let exact = self.styles.iter().position(|s| same(s) && has_number(s));
        let at = exact.or_else(|| self.styles.iter().position(same))?;
        Some(self.styles.remove(at).name)
    }

    /// Looks that nobody has named get a letter and a number.
    fn assign(
        &mut self,
        looks: impl Iterator<Item = (StyleLook, Vec<u16>)>,
        default: usize,
        kind: StyleKind,
    ) -> Vec<TextStyle> {
        let letter = kind.letter();
        let looks: Vec<_> = looks.collect();
        let stored: Vec<_> = looks.iter().map(|(l, n)| self.take(l, n)).collect();
        // Also if no text has it now.
        let is_default = |s: &TextStyle| s.name == DEFAULT_STYLE && s.kind() == kind;
        let has_default = stored.iter().flatten().any(|n| n == DEFAULT_STYLE)
            || self.styles.iter().any(is_default);
        let mut last = 0;
        let mut out: Vec<TextStyle> = Vec::new();
        for (i, ((look, numbers), name)) in looks.into_iter().zip(&stored).enumerate() {
            let name = match name {
                Some(name) => name.clone(),
                None if i == default && !has_default => DEFAULT_STYLE.to_owned(),
                None => {
                    let is_free = |name: &String| {
                        !self.reserved.iter().any(|r| r.0 == *name)
                            && !out.iter().any(|s| s.name == *name)
                    };
                    let own = numbers.first().map(|n| format!("{letter}{n}"));
                    own.filter(is_free).unwrap_or_else(|| loop {
                        last += 1;
                        let name = format!("{letter}{last}");
                        if is_free(&name) {
                            break name;
                        }
                    })
                }
            };
            out.push(TextStyle {
                name,
                look,
                numbers,
                hide_when: None,
            });
        }
        // The default comes first.
        let at = out.iter().position(|s| s.name == DEFAULT_STYLE);
        if let Some(at) = at {
            out[..=at].rotate_right(1);
        }
        out
    }

    /// Styles that no text has yet.
    fn unused(self, others: &[TextStyle]) -> Vec<TextStyle> {
        let is_free = |s: &TextStyle| {
            let same = |o: &TextStyle| {
                o.name == s.name && (s.name != DEFAULT_STYLE || o.kind() == s.kind())
                    || s.kind() != StyleKind::Paragraph && o.look == s.look
            };
            !others.iter().any(same)
        };
        let left = self.styles.into_iter().filter(is_free);
        let mut out: Vec<TextStyle> = left
            .map(|s| TextStyle {
                numbers: Vec::new(),
                ..s
            })
            .collect();
        out.dedup_by(|a, b| a.has_name_of(b));
        out
    }
}

/// The lines for the field with the names.
pub fn stored_styles(styles: &[TextStyle]) -> Vec<String> {
    let lines = styles.iter().map(|style| {
        let numbers: Vec<String> = style.numbers.iter().map(u16::to_string).collect();
        match numbers.is_empty() {
            true => style.to_string(),
            false => format!("{style} = {}", numbers.join(" ")),
        }
    });
    lines.collect()
}

/// The lines of the text with the names of their styles in braces, and the section
/// `styles`.
impl DesignSource {
    pub(crate) fn styled_text(&self) -> String {
        let name = |style: Option<usize>| Some(self.styles.get(style?)?.name.as_str());
        let mut parts = self.parts.iter().peekable();
        let mut out = String::new();
        for (number, line) in self.text.split('\n').enumerate() {
            let is_other = |p: &&&TextPart| p.line == number && p.kind == TextPartKind::Other;
            let bars = parts.peek().filter(is_other);
            let bars = bars.and_then(|p| cell_mark(line.get(p.start..)?).filter(|_| p.start == 0));
            let mut marks: Vec<(usize, &str)> = Vec::new();
            let mut font = DEFAULT_STYLE;
            let (mut paragraph, mut cell) = (None, None);
            while let Some(part) = parts.next_if(|p| p.line <= number) {
                paragraph = paragraph.or(name(part.paragraph));
                cell = cell.or(name(part.cell));
                if let Some(new) = name(part.font).filter(|new| *new != font) {
                    marks.push((part.start, new));
                    font = new;
                }
            }
            if number > 0 {
                out.push('\n');
            }
            if line.trim().is_empty() {
                out += line;
                continue;
            }
            let mark = |name: Option<&str>| match name.filter(|name| *name != DEFAULT_STYLE) {
                Some(name) => format!("{{{name}}}"),
                None => String::new(),
            };
            let mut at = 0;
            if let Some(bars) = bars {
                // The style of a cell comes directly behind its mark.
                out += &line[..bars];
                out += &mark(cell);
                if line[bars..].trim().is_empty() {
                    continue;
                }
                at = bars + usize::from(line[bars..].starts_with(' '));
                out += &line[bars..at];
            }
            out += &mark(paragraph);
            for (start, name) in marks {
                push_literal(&mut out, &line[at..start], true);
                out += &format!("{{{name}}}");
                at = start;
            }
            push_literal(&mut out, &line[at..], false);
        }
        out
    }
}

/// How long the mark of a cell is that a line of a form begins with: two bars for the
/// first one of a row, and what tells that a merged cell goes on at the right or below.
pub fn cell_mark(line: &str) -> Option<usize> {
    let rest = line.strip_prefix('|')?;
    let rest = rest.strip_prefix('|').unwrap_or(rest);
    let after = |rest: &str| rest.is_empty() || rest.starts_with([' ', '{']);
    let merged = rest.strip_prefix(['>', 'v']).filter(|r| after(r));
    let rest = merged.or(Some(rest).filter(|r| after(r)))?;
    Some(line.len() - rest.len())
}

/// The length of the name of a style with the brace behind it.
fn name_length(text: &str) -> Option<usize> {
    let end = text.find('}')?;
    is_style_name(&text[..end]).then_some(end + 1)
}

/// Braces that would be taken for a mark are doubled.
fn push_literal(out: &mut String, text: &str, before_mark: bool) {
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let after = rest.trim_start_matches('{');
        let braces = &rest[..rest.len() - after.len()];
        out.push_str(braces);
        if name_length(after).is_some() || after.is_empty() && before_mark {
            out.push_str(braces);
        }
        rest = after;
    }
    out.push_str(rest);
}

/// A line of the section `text` without the names in braces, and these names with
/// their places in it.
pub fn read_marks(line: &str) -> (String, Vec<(usize, &str)>) {
    let mut out = String::new();
    let mut marks = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let after = rest.trim_start_matches('{');
        let braces = rest.len() - after.len();
        let Some(length) = name_length(after) else {
            out.push_str(&rest[..braces]);
            rest = after;
            continue;
        };
        out.push_str(&rest[..braces / 2]);
        if braces % 2 == 1 {
            marks.push((out.len(), &after[..length - 1]));
        } else {
            out.push_str(&after[..length]);
        }
        rest = &after[length..];
    }
    out.push_str(rest);
    (out, marks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_tabs_are_possible() {
        let mut tabs: Vec<String> = (1..=MAX_TABS).map(|i| format!("{i}cm")).collect();
        tabs[TAB_KINDS_STORED - 1].insert_str(0, "right ");
        let text = format!("tabs {}", tabs.join(" / "));
        let style = ParagraphStyle::parse(&text).unwrap();
        let read = ParagraphStyle::read(&style.new_definition(1));
        assert_eq!(read.to_string(), text);
        tabs[TAB_KINDS_STORED].insert_str(0, "right ");
        assert!(ParagraphStyle::parse(&format!("tabs {}", tabs.join(" / "))).is_err());
        tabs.push("21cm".to_owned());
        assert!(ParagraphStyle::parse(&format!("tabs {}", tabs.join(" / "))).is_err());
        // Any bytes can be read.
        let _ = ParagraphStyle::read(&[0xFF; 90]);
    }

    #[test]
    fn fonts() {
        let faces = HashMap::from([(5, "Arial".to_owned())]);
        let texts = [
            ([5, 1, 0, 16], "Arial 16, bold"),
            ([1, 0, 0, 10], "sans-serif 10"),
            (
                [3, 0x26, 2, 9],
                "user-interface 9, italic, underlined, subscript, red",
            ),
            ([4, 0x90, 233, 9], "monospace 9, #"),
            ([9, 0, 1, 9], "typeface 9 9, white"),
        ];
        for (font, text) in texts {
            let font = FontStyle::read(font, &faces);
            assert!(font.to_string().starts_with(text), "{font}");
            assert_eq!(FontStyle::parse(&font.to_string()), Ok(font));
        }
        let mut font = FontStyle::read([1, 0, 0, 10], &faces);
        font.read_color(&[1, 0, 0x12, 0x34, 0x56, 0]);
        assert_eq!(font.to_string(), "sans-serif 10, #123456");
        font.read_color(&[8, 0, 0, 0, 0, 0]);
        assert_eq!(font.to_string(), "sans-serif 10, system color");
        for wrong in ["Arial", "10", "Arial 10, bolt", "Arial 10, red, blue"] {
            assert!(FontStyle::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn paragraphs() {
        let texts = [
            "plain",
            "centered, space before 1.5, space after 2",
            "left 3cm, first line 2.54cm, right 90%, line spacing 1.5",
            "tabs 2cm / right 5cm / decimal 7.25cm, bullets, hidden when editing",
            "Roman numbers i, keep together, hidden on the web, right to left",
            "left 5%, right 1cm, hidden on mobile devices",
        ];
        for text in texts {
            let style = ParagraphStyle::parse(text).unwrap();
            assert_eq!(style.to_string(), text);
            let before = ParagraphStyle::read(&[0; DEFINITION]);
            let body = style.write(&before, &[0; DEFINITION]);
            assert_eq!(ParagraphStyle::read(&body), style, "{text}");
            assert_eq!(style.write(&style, &body), body);
            let new = style.new_definition(7);
            assert_eq!(ParagraphStyle::read(&new), style, "{text}");
            assert_eq!(new[..2], [7, 0]);
        }
        for wrong in [
            "left",
            "left 3",
            "space after 1.3",
            "centered, justified",
            "tabs",
        ] {
            assert!(ParagraphStyle::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn new_numbers_join_a_style_with_a_name() {
        let plain = ParagraphStyle::default();
        let bodies: Vec<_> = (1..=4).map(|n| plain.new_definition(n)).collect();
        let formulas: [&[u8]; 4] = [&[], &[], &[], &[1]];
        let numbers = 1..=4u16;
        let all = numbers.zip(bodies.iter().map(|b| &b[..]).zip(formulas));
        let paragraphs = [1, 2, 3, 4].map(Some);
        let pieces = [(None, 0), (None, 0), (None, 0), (None, 0)];
        let stored = ["paragraph default: plain = 1", "paragraph a: plain = 2"];
        let stored = stored.map(str::to_owned);
        let cells = [None, None, None, None];
        let (styles, _) = name_styles(&pieces, &paragraphs, &cells, &all.collect(), &stored);
        let found: Vec<_> = styles
            .iter()
            .map(|s| (&s.name[..], &s.numbers[..]))
            .collect();
        // Another formula is another style.
        let expected: [(&str, &[u16]); 3] = [("default", &[1, 3]), ("a", &[2]), ("p4", &[4])];
        assert_eq!(found, expected);
    }

    #[test]
    fn marks() {
        let read = |line| read_marks(line);
        assert_eq!(
            read("{a}Name: {b}[Name]"),
            ("Name: [Name]".into(), vec![(0, "a"), (6, "b")])
        );
        assert_eq!(read("{{a} {1} { }"), ("{a} {1} { }".into(), vec![]));
        assert_eq!(read("{{{a}x"), ("{x".into(), vec![(1, "a")]));
        for text in ["{a}", "{{a}", "{{", "{", "x{{b}}", "{1}", "{a"] {
            for before_mark in [false, true] {
                let mut out = String::new();
                push_literal(&mut out, text, before_mark);
                let mark = if before_mark { "{m}" } else { "" };
                out += mark;
                let (read, marks) = read_marks(&out);
                assert_eq!(read, text);
                assert_eq!(marks.len(), usize::from(before_mark));
            }
        }
    }
}

//! The buttons in forms and pages: what Designer has in their properties.

use std::collections::HashMap;

use crate::design_text::one_line;
use crate::text_styles::{
    color_number, color_text, parse_color, parse_twips, twips_text, FontStyle,
};
use crate::{decode_lmbcs, encode_lmbcs};

/// The record of the button itself: its look, its font and its label.
pub(crate) const BUTTON: u16 = 0xFFAB;
/// What can follow it: the color of the font and of the background, what the button is
/// for, and attributes for HTML.
pub(crate) const FONT_COLOR: u16 = 0xD2;
pub(crate) const BACKGROUND: u16 = 0x72;
pub(crate) const PURPOSE: u16 = 0x62;

const FLAGS: usize = 0;
const WIDTH: usize = 2;
const HEIGHT: usize = 4;
const LINES: usize = 6;
const FONT: usize = 8;
const LABEL: usize = 12;

const NO_WRAP: u16 = 0x0002;
const FIXED: u16 = 0x0200;
const MINIMUM: u16 = 0x0400;
const FIT: u16 = 0x0800;
const CHARACTERS: u16 = 0x4800;
const WIDTHS: u16 = 0x4E00;

/// Words that are a bit in the flags.
const WORDS: [(&str, u16, u16); 4] = [
    ("no wrapping", NO_WRAP, NO_WRAP),
    ("rounded", 0x3000, 0x1000),
    ("square", 0x3000, 0x2000),
    ("right to left", 0x0100, 0x0100),
];
const PURPOSES: [(&str, u8); 3] = [("OK", 1), ("cancel", 2), ("help", 4)];
const DEFAULT: &str = "default";
const FITS: &str = "as wide as its label";
/// Where these two are in their record.
const PURPOSE_AT: usize = 8;
const DEFAULT_AT: usize = 9;

const USUAL_FONT: &str = "sans-serif 10";

/// A button in the text of a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignButton {
    /// Its label, or something similar if another button or a field has this name.
    pub name: String,
    pub look: ButtonLook,
    pub font: FontStyle,
}

impl DesignButton {
    /// The properties that are not the usual ones, with their values, except
    /// [`ButtonLook::words`].
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let label = one_line(&self.look.label());
        if label != self.name {
            out.push(("label", label));
        }
        let font = self.font.to_string();
        if font != USUAL_FONT {
            out.push(("font", font));
        }
        out.extend(self.look.background().map(|b| ("background", b)));
        out.extend(self.look.html_lines());
        out
    }
}

/// The name for a button with this label.
pub(crate) fn button_name(label: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let name = one_line(label).replace('[', "(").replace(']', ")");
    let name = if name.is_empty() { "unnamed" } else { &name };
    if !is_taken(name) {
        return name.to_owned();
    }
    let mut names = (2..).map(|n| format!("{name} ({n})"));
    names.find(|n| !is_taken(n)).unwrap_or_default()
}

/// The look of a button, as Notes stores it. All are the contents of records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ButtonLook {
    pub button: Vec<u8>,
    pub font_color: Vec<u8>,
    pub background: Vec<u8>,
    pub purpose: Vec<u8>,
    pub html: Vec<u8>,
}

const HTML_SIZE: usize = 22;
/// In the order in which their texts are stored.
const HTML_KEYS: [&str; 6] = [
    "HTML id",
    "HTML class",
    "HTML style",
    "HTML title",
    "HTML attributes",
    "HTML name",
];
const SYSTEM: [u8; 6] = [9, 0, 0, 0, 0, 0];
const NONE: &str = "none";

fn word(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn put_word(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn size(text: &str) -> Result<u16, String> {
    let twips = text.trim().strip_suffix("cm").and_then(parse_twips);
    twips.ok_or_else(|| format!("'{text}' is no width; an example is '5cm wide'"))
}

impl ButtonLook {
    /// A button as Designer makes it.
    pub fn new(label: &str) -> Self {
        let mut button = vec![0; LABEL];
        put_word(&mut button, WIDTH, 2880);
        put_word(&mut button, LINES, 1);
        button[FONT..LABEL].copy_from_slice(&[1, 0, 0, 10]);
        button.extend(encode_lmbcs(label));
        Self {
            button,
            background: SYSTEM.to_vec(),
            purpose: vec![1, 0, 0x82, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            ..Self::default()
        }
    }

    /// The names of all lines below a button.
    pub fn keys() -> impl Iterator<Item = &'static str> {
        ["label", "font", "background"].into_iter().chain(HTML_KEYS)
    }

    pub fn label(&self) -> String {
        let label = self.button.get(LABEL..).unwrap_or_default();
        let end = label.iter().position(|b| *b == 0).unwrap_or(label.len());
        decode_lmbcs(&label[..end])
    }

    pub fn set_label(&mut self, label: &str) -> Result<(), String> {
        let new = encode_lmbcs(label);
        if new.len() > 2000 || label.contains(char::is_control) {
            return Err(format!("the label '{label}' is not possible"));
        }
        self.button.truncate(LABEL);
        self.button.extend(new);
        self.forget_height();
        Ok(())
    }

    /// Notes stores how high the button was when it was shown.
    fn forget_height(&mut self) {
        put_word(&mut self.button, HEIGHT, 0);
    }

    /// The font without an exact color.
    pub(crate) fn font(&self, faces: &HashMap<u8, String>) -> FontStyle {
        let font = self.button.get(FONT..LABEL);
        let font = font.map_or([1, 0, 0, 10], |f| [f[0], f[1], f[2], f[3]]);
        FontStyle::read(font, faces)
    }

    /// Nothing is the usual font. `face` is the number of the typeface in the element.
    pub fn set_font(&mut self, font: &FontStyle, face: u8) -> Result<(), String> {
        let color = font.color;
        let color = color.ok_or("the text of a button cannot have the system color")?;
        let (number, is_exact) = color_number(color);
        let hidden = self.button[FONT + 1] & !FontStyle::visible(font.attributes);
        self.button[FONT] = face;
        self.button[FONT + 1] = font.attributes | hidden;
        self.button[FONT + 2] = number;
        self.button[FONT + 3] = font.size;
        let [red, green, blue] = color;
        self.font_color = match is_exact {
            true => Vec::new(),
            false => vec![1, 0, red, green, blue, 0],
        };
        self.forget_height();
        Ok(())
    }

    /// The width, the number of lines and the options, in one line.
    pub fn words(&self) -> String {
        let flags = word(&self.button, FLAGS);
        let width = word(&self.button, WIDTH);
        let mut out = vec![match flags & WIDTHS {
            0 => format!("at most {} wide", twips_text(width)),
            FIXED => format!("{} wide", twips_text(width)),
            MINIMUM => format!("at least {} wide", twips_text(width)),
            FIT => FITS.to_owned(),
            CHARACTERS => format!("{width} characters wide"),
            other => format!("unknown width {other:x}"),
        }];
        if flags & WIDTHS == 0 {
            out.push(match word(&self.button, LINES) {
                1 => "1 line".to_owned(),
                n => format!("{n} lines"),
            });
        }
        for (name, mask, value) in WORDS {
            if flags & mask == value {
                out.push(name.to_owned());
            }
        }
        let at = |at: usize| self.purpose.get(at).copied().unwrap_or(0);
        for (name, value) in PURPOSES {
            if at(PURPOSE_AT) == value {
                out.push(name.to_owned());
            }
        }
        if at(DEFAULT_AT) & 1 != 0 {
            out.push(DEFAULT.to_owned());
        }
        out.join(", ")
    }

    pub fn set_words(&mut self, text: &str) -> Result<(), String> {
        if text == self.words() {
            return Ok(());
        }
        let mut width = None;
        let mut lines = None;
        let (mut mask, mut flags) = (0, 0);
        let (mut purpose, mut is_default) = (None, false);
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let is_new = if part == FITS {
                let old = word(&self.button, WIDTH);
                width.replace((FIT, old)).is_none()
            } else if let Some(text) = part.strip_suffix(" characters wide") {
                let count = text.trim().parse().ok().filter(|n| (1..=1000).contains(n));
                let count = count.ok_or_else(|| format!("'{part}': 1 to 1000 are possible"))?;
                width.replace((CHARACTERS, count)).is_none()
            } else if let Some(text) = part.strip_suffix(" wide") {
                let (kind, text) = match (text.strip_prefix("at most "), text) {
                    (Some(text), _) => (0, text),
                    (None, text) => match text.strip_prefix("at least ") {
                        Some(text) => (MINIMUM, text),
                        None => (FIXED, text),
                    },
                };
                width.replace((kind, size(text)?)).is_none()
            } else if let Some(count) = (part.strip_suffix(" lines")).or(part.strip_suffix(" line"))
            {
                let count = count.trim().parse().ok().filter(|n| (1..=100).contains(n));
                let count: u16 = count.ok_or_else(|| format!("'{part}': 1 to 100 are possible"))?;
                lines.replace(count).is_none()
            } else if let Some((_, bits, value)) = WORDS.iter().find(|w| w.0 == part) {
                let is_new = mask & bits == 0;
                mask |= bits;
                flags |= value;
                is_new
            } else if let Some((_, value)) = PURPOSES.iter().find(|p| p.0 == part) {
                purpose.replace(*value).is_none()
            } else if part == DEFAULT {
                !std::mem::replace(&mut is_default, true)
            } else {
                return Err(format!(
                    "'{part}' is not known for a button; an example is 'at most 5cm wide, 1 line, \
                     rounded, default'"
                ));
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        let (kind, width) = width.unwrap_or((0, 2880));
        if kind != 0 && lines.is_some() {
            return Err("a number of lines is only for buttons with 'at most … wide'".into());
        }
        let known = WORDS.iter().fold(WIDTHS, |bits, w| bits | w.1);
        let others = word(&self.button, FLAGS) & !known;
        put_word(&mut self.button, FLAGS, others | kind | flags);
        put_word(&mut self.button, WIDTH, width);
        if kind == 0 {
            put_word(&mut self.button, LINES, lines.unwrap_or(1));
        }
        self.forget_height();
        if self.purpose.is_empty() && (purpose.is_some() || is_default) {
            self.purpose = Self::new("").purpose;
        }
        if self.purpose.len() > DEFAULT_AT {
            self.purpose[PURPOSE_AT] = purpose.unwrap_or(0);
            // Another bit is set for some buttons that are not the default one.
            let others = self.purpose[DEFAULT_AT] & !1;
            self.purpose[DEFAULT_AT] = others | u8::from(is_default);
        }
        Ok(())
    }

    /// The color behind the label, if it is not that of the system.
    pub fn background(&self) -> Option<String> {
        let [flags, _, red, green, blue, ..] = *self.background.as_slice() else {
            return None;
        };
        match flags {
            f if f & 8 != 0 => None,
            f if f & 4 != 0 => Some(NONE.to_owned()),
            _ => Some(color_text(Some([red, green, blue]))),
        }
    }

    pub fn set_background(&mut self, text: &str) -> Result<(), String> {
        self.background = match (text, parse_color(text)) {
            ("", _) => SYSTEM.to_vec(),
            (NONE, _) => vec![5, 0, 255, 255, 255, 0],
            (_, Some(None)) => SYSTEM.to_vec(),
            (_, Some(Some([red, green, blue]))) => vec![1, 0, red, green, blue, 0],
            _ => {
                return Err(format!(
                    "'{text}' is no color; use a name such as 'light gray', or '#f0f0f0'"
                ))
            }
        };
        Ok(())
    }

    fn html_texts(&self) -> Option<([&[u8]; 6], &[u8])> {
        let mut at = HTML_SIZE;
        let mut out: [&[u8]; 6] = [&[]; 6];
        for (i, text) in out.iter_mut().enumerate() {
            let end = at + usize::from(word(&self.html, 2 * i));
            *text = self.html.get(at..end)?;
            at = end;
        }
        Some((out, &self.html[at..]))
    }

    /// The attributes for HTML that are there, with their names.
    pub fn html_lines(&self) -> Vec<(&'static str, String)> {
        let texts = self.html_texts().map(|t| t.0).unwrap_or_default();
        let texts = HTML_KEYS.into_iter().zip(texts);
        let texts = texts.map(|(key, text)| (key, decode_lmbcs(text).replace('\0', "")));
        texts.filter(|t| !t.1.is_empty()).collect()
    }

    pub fn set_html(&mut self, key: &str, value: &str) -> Result<(), String> {
        let index = HTML_KEYS.iter().position(|k| *k == key);
        let index = index.ok_or_else(|| format!("'{key}' is no property of a button"))?;
        if self.html.is_empty() {
            self.html.resize(HTML_SIZE, 0);
        }
        let texts = self.html_texts();
        let (mut texts, rest) = texts.ok_or("the HTML attributes are not readable")?;
        let new = encode_lmbcs(value);
        texts[index] = &new;
        let mut html = self.html[..HTML_SIZE].to_vec();
        for (i, text) in texts.iter().enumerate() {
            let size = u16::try_from(text.len()).map_err(|_| "this text is too long")?;
            put_word(&mut html, 2 * i, size);
        }
        html.extend(texts.concat());
        html.extend(rest);
        if html.iter().all(|b| *b == 0) {
            html.clear();
        }
        self.html = html;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_button_can_be_changed() {
        let usual = ButtonLook::new("Save");
        assert_eq!(usual.words(), "at most 5.08cm wide, 1 line");
        for words in [
            "at most 2.54cm wide, 3 lines, no wrapping, rounded, right to left, OK, default",
            "at least 1.27cm wide, square, cancel",
            "3cm wide, help",
            "20 characters wide",
            "as wide as its label, default",
        ] {
            let mut look = usual.clone();
            look.set_words(words).unwrap();
            assert_eq!(look.words(), words);
            look.set_words("").unwrap();
            assert_eq!(look.words(), usual.words());
            assert_eq!(look, usual);
        }
        for (words, expected) in [
            ("big", "is not known"),
            ("5 wide", "is no width"),
            ("0 characters wide", "1 to 1000"),
            ("at most 5cm wide, 0 lines", "1 to 100"),
            ("5cm wide, 2 lines", "only for buttons with 'at most"),
            ("rounded, square", "does not fit"),
            ("default, default", "does not fit"),
        ] {
            let error = usual.clone().set_words(words).unwrap_err();
            assert!(error.contains(expected), "{words}: {error}");
        }
    }

    #[test]
    fn unknown_bits_of_a_button_stay() {
        let mut look = ButtonLook::new("Save");
        look.purpose[DEFAULT_AT] = 2;
        look.button[FLAGS] = 0x10;
        assert_eq!(look.words(), "at most 5.08cm wide, 1 line");
        look.set_words("5.08cm wide, default").unwrap();
        assert_eq!((look.purpose[DEFAULT_AT], look.button[FLAGS]), (3, 0x10));
    }

    #[test]
    fn colors_and_html_attributes_can_be_changed() {
        let usual = ButtonLook::new("Save");
        let mut look = usual.clone();
        assert_eq!(look.background(), None);
        for color in ["none", "red", "#123456"] {
            look.set_background(color).unwrap();
            assert_eq!(look.background().as_deref(), Some(color));
        }
        assert!(look.set_background("reddish").is_err());
        look.set_background("").unwrap();
        look.set_html("HTML class", "big").unwrap();
        look.set_html("HTML id", "x").unwrap();
        let lines = [
            ("HTML id", "x".to_owned()),
            ("HTML class", "big".to_owned()),
        ];
        assert_eq!(look.html_lines(), lines);
        look.set_html("HTML id", "").unwrap();
        look.set_html("HTML class", "").unwrap();
        assert_eq!(look, usual);
        assert!(look.set_html("HTML klass", "x").is_err());
    }

    #[test]
    fn names_of_buttons_are_unique() {
        let taken = ["Save", "Save (2)"];
        let name = |label| button_name(label, |n| taken.contains(&n));
        assert_eq!(name("Save"), "Save (3)");
        assert_eq!(name("[x]"), "(x)");
        assert_eq!(name(""), "unnamed");
    }
}

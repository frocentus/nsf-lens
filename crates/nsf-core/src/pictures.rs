//! The images and horizontal rules in the text of forms and pages: what Designer has in
//! their properties.

use std::collections::HashMap;
use std::fmt;

use crate::colors::color_by_number;
use crate::design_text::one_line;
use crate::frames::link_formulas;
use crate::table_looks::{html_lines, set_html};
use crate::text_styles::{
    color_number, color_text, parse_color, parse_twips, twips_text, FontStyle,
};
use crate::{decode_lmbcs, encode_lmbcs};

/// The record that begins an image, and what can follow it in this order: its type and size
/// in pixels, the text for those who do not see it, its caption, how it is aligned with the
/// text, on which side of it the text is, the image resource, and attributes for HTML.
pub const GRAPHIC: u16 = 0x99;
pub const IMAGE_HEADER: u16 = 0x7D;
pub const ALTERNATE_TEXT: u16 = 0xFFCA;
pub const CAPTION: u16 = 0xFF76;
pub const ALIGNMENT: u16 = 0xDF;
pub const SIDE: u16 = 0xE0;
pub const RESOURCE: u16 = 0xFFF6;
pub const IMAGE_HTML: u16 = 0xFF7A;
/// All records behind the first one that belong to an image. The others are its position, its
/// frame, and the contents of images that are not in a resource, in several formats.
pub const IMAGE_RECORDS: [u16; 21] = [
    IMAGE_HEADER,
    0x7C,
    0x95,
    0x96,
    0x97,
    0x98,
    0x9A,
    0x9B,
    0x9C,
    0x9D,
    0x9E,
    0x9F,
    0xA0,
    0x52,
    0xFFFC,
    ALTERNATE_TEXT,
    CAPTION,
    ALIGNMENT,
    SIDE,
    RESOURCE,
    IMAGE_HTML,
];
/// The contents of the records around an image.
pub const AROUND_IMAGE: [u8; 4] = [1, 0, 0x99, 0];

/// A horizontal rule, its color, and the contents of the records around both.
pub const RULE: u16 = 0xFFC9;
pub const RULE_COLOR: u16 = 0xD2;
const TEXT: u16 = 0xFF85;
pub const AROUND_RULE: [u8; 4] = [1, 0, 0xC9, 0xFF];

/// Whether a record between a horizontal rule and the end of what is around it is part of it:
/// its color, or an empty text, which the import of DXL adds.
pub fn is_part_of_rule(signature: u16, body: &[u8]) -> bool {
    match signature {
        RULE_COLOR => true,
        TEXT => body.len() <= 4,
        _ => false,
    }
}

// In the record `GRAPHIC`.
const SIZES: [usize; 2] = [0, 2];
const IS_SCALED: usize = 16;
const VERSION: usize = 18;
const FLAGS: usize = 19;
const TEXT_AROUND: u8 = 2;
const GRAPHIC_SIZE: usize = 22;
// In the record `CAPTION`.
const PLACE: usize = 2;
const CAPTION_FONT: usize = 3;
const CAPTION_COLOR: usize = 7;
const CAPTION_HEAD: usize = 24;
// In the record `ALTERNATE_TEXT`.
const TEXT_HEAD: usize = 8;
// In the record `RESOURCE`.
const IS_FORMULA: u8 = 1;
const NAME_SIZE: usize = 8;
const NAME: usize = 30;
const PIXELS: std::ops::Range<usize> = 2..6;

const ALIGNMENTS: [(&str, u16); 3] = [("middle", 1), ("top", 2), ("bottom", 5)];
const BASELINE: &str = "baseline";
const SIDES: [(&str, u16); 2] = [("left", 1), ("right", 2)];
const AROUND: &str = "around";
const PLACES: [(&str, u8); 2] = [("below", 0), ("center", 1)];
const USUAL_FONT: &str = "sans-serif 9";

const RESOURCE_KEY: &str = "resource";
const TEXT_KEY: &str = "alternate text";
const CAPTION_KEY: &str = "caption";
const PLACE_KEY: &str = "caption place";
const FONT_KEY: &str = "caption font";
const KEYS: [&str; 11] = [
    RESOURCE_KEY,
    TEXT_KEY,
    CAPTION_KEY,
    PLACE_KEY,
    FONT_KEY,
    "HTML id",
    "HTML class",
    "HTML style",
    "HTML title",
    "HTML attributes",
    "HTML name",
];

/// How the text begins those of the kinds of images, and the codes of the second one.
pub const IMAGE: &str = "image";
pub const COMPUTED_IMAGE: &str = "computed image";
pub const EMBEDDED_IMAGE: &str = "embedded image";

fn word(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn known<T: Copy + PartialEq>(list: &[(&str, T)], name: &str) -> Option<T> {
    list.iter().find(|e| e.0 == name).map(|e| e.1)
}

/// Where an image comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// An image resource with a fixed name.
    Resource,
    /// A formula calculates the name.
    Computed,
    /// The element itself has the contents.
    Embedded,
}

impl ImageKind {
    /// How the text begins it in brackets.
    pub fn text(self) -> &'static str {
        match self {
            Self::Resource => IMAGE,
            Self::Computed => COMPUTED_IMAGE,
            Self::Embedded => EMBEDDED_IMAGE,
        }
    }
}

/// An image in the text of a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignImage {
    pub kind: ImageKind,
    /// That of the resource, or something similar if another image has this name. The others
    /// have a letter and a number.
    pub name: String,
    pub look: ImageLook,
    pub caption_font: FontStyle,
}

impl DesignImage {
    /// The properties that are not the usual ones, with their values, except
    /// [`ImageLook::words`].
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let look = &self.look;
        let resource = one_line(&look.resource());
        if self.kind == ImageKind::Resource && resource != resource_name(&self.name) {
            out.push((RESOURCE_KEY, resource));
        }
        let text = one_line(&look.alternate_text());
        if !text.is_empty() {
            out.push((TEXT_KEY, text));
        }
        let caption = one_line(&look.caption_text());
        if !caption.is_empty() {
            out.push((CAPTION_KEY, caption));
            let place = look.caption.get(PLACE).copied().unwrap_or(0);
            let name = PLACES.iter().find(|p| p.1 == place);
            if place != 0 {
                let name = name.map_or_else(|| place.to_string(), |p| p.0.to_owned());
                out.push((PLACE_KEY, name));
            }
            let font = self.caption_font.to_string();
            if font != USUAL_FONT {
                out.push((FONT_KEY, font));
            }
        }
        out.extend(html_lines(&look.html));
        out
    }
}

/// The name of the resource of an image with this name in the text: `a.gif (2)` is another
/// image with the same resource as `a.gif`.
pub fn resource_name(name: &str) -> &str {
    let parts = name.strip_suffix(')').and_then(|n| n.rsplit_once(" ("));
    let parts = parts.filter(|(name, number)| {
        !name.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    });
    parts.map_or(name, |p| p.0)
}

/// The name for an image with this resource.
pub(crate) fn image_name(resource: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let name = one_line(resource).replace('[', "(").replace(']', ")");
    if !is_taken(&name) {
        return name;
    }
    let mut names = (2..).map(|n| format!("{name} ({n})"));
    names.find(|n| !is_taken(n)).unwrap_or_default()
}

/// The look of an image, as Notes stores it. All are the contents of records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageLook {
    pub graphic: Vec<u8>,
    pub header: Vec<u8>,
    pub text: Vec<u8>,
    pub caption: Vec<u8>,
    pub alignment: Vec<u8>,
    pub side: Vec<u8>,
    pub resource: Vec<u8>,
    pub html: Vec<u8>,
}

impl ImageLook {
    /// An image from a resource. Without a name, a formula is still missing.
    pub fn new(resource: &str) -> Result<Self, String> {
        let mut out = Self {
            graphic: vec![0; GRAPHIC_SIZE],
            ..Self::default()
        };
        out.graphic[VERSION] = 1;
        out.set_resource(resource)?;
        Ok(out)
    }

    /// The names of all lines below an image.
    pub fn keys() -> impl Iterator<Item = &'static str> {
        KEYS.into_iter()
    }

    /// The part that is in a record with this signature.
    pub fn part_mut(&mut self, signature: u16) -> Option<&mut Vec<u8>> {
        Some(match signature {
            GRAPHIC => &mut self.graphic,
            IMAGE_HEADER => &mut self.header,
            ALTERNATE_TEXT => &mut self.text,
            CAPTION => &mut self.caption,
            ALIGNMENT => &mut self.alignment,
            SIDE => &mut self.side,
            RESOURCE => &mut self.resource,
            IMAGE_HTML => &mut self.html,
            _ => return None,
        })
    }

    /// All records with their signatures in the order in which they are stored.
    pub fn parts(&self) -> [(u16, &Vec<u8>); 8] {
        [
            (GRAPHIC, &self.graphic),
            (IMAGE_HEADER, &self.header),
            (ALTERNATE_TEXT, &self.text),
            (CAPTION, &self.caption),
            (ALIGNMENT, &self.alignment),
            (SIDE, &self.side),
            (RESOURCE, &self.resource),
            (IMAGE_HTML, &self.html),
        ]
    }

    pub fn kind(&self) -> ImageKind {
        if self.formula().is_some() {
            return ImageKind::Computed;
        }
        match self.resource().is_empty() {
            true => ImageKind::Embedded,
            false => ImageKind::Resource,
        }
    }

    /// The name of the image resource, if it is a fixed one.
    pub fn resource(&self) -> String {
        let head = self.resource.get(..NAME).unwrap_or_default();
        // Others have more in front of the name.
        let is_name =
            head.starts_with(&[0; 4]) && word(head, 4) == 3 && head[10..].iter().all(|b| *b == 0);
        let size = usize::from(word(head, NAME_SIZE));
        let name = self.resource.get(NAME..NAME + size).filter(|_| is_name);
        decode_lmbcs(name.unwrap_or_default())
    }

    fn set_link(&mut self, flags: u8, data: &[u8]) -> Result<(), String> {
        let size = u16::try_from(data.len()).map_err(|_| "this is too long for an image")?;
        let mut new = vec![0; NAME];
        new[0] = flags;
        new[4] = 3;
        new[6] = 0x13;
        new[NAME_SIZE..NAME_SIZE + 2].copy_from_slice(&size.to_le_bytes());
        new.extend(data);
        self.resource = new;
        // The type and the size in pixels are those of the old one; Notes finds them again.
        if self.header.len() < GRAPHIC_SIZE {
            self.header = vec![0; GRAPHIC_SIZE];
        }
        self.header[..2].copy_from_slice(&[3, 0]);
        self.header[PIXELS].fill(0);
        if word(&self.graphic, IS_SCALED) == 0 {
            for at in SIZES {
                self.graphic[at..at + 2].fill(0);
            }
        }
        Ok(())
    }

    pub fn set_resource(&mut self, name: &str) -> Result<(), String> {
        if name.len() > 1000 || name.contains(char::is_control) {
            return Err(format!("'{name}' cannot be the name of an image resource"));
        }
        self.set_link(0, &encode_lmbcs(name))
    }

    /// The compiled formula with the name of the image resource, if there is one.
    pub(crate) fn formula(&self) -> Option<&[u8]> {
        link_formulas(&self.resource)[0]
    }

    /// `formula` is compiled.
    pub fn set_formula(&mut self, formula: &[u8]) -> Result<(), String> {
        self.set_link(IS_FORMULA, formula)
    }

    pub fn alternate_text(&self) -> String {
        let end = TEXT_HEAD + usize::from(word(&self.text, 0));
        decode_lmbcs(self.text.get(TEXT_HEAD..end).unwrap_or_default())
    }

    pub fn caption_text(&self) -> String {
        let end = CAPTION_HEAD + usize::from(word(&self.caption, 0));
        decode_lmbcs(self.caption.get(CAPTION_HEAD..end).unwrap_or_default())
    }

    pub(crate) fn caption_font(&self, faces: &HashMap<u8, String>) -> FontStyle {
        let font = self.caption.get(CAPTION_FONT..CAPTION_COLOR);
        let font = font.map_or([1, 0, 0, 9], |f| [f[0], f[1], f[2], f[3]]);
        let mut out = FontStyle::read(font, faces);
        out.read_color(self.caption.get(CAPTION_COLOR..).unwrap_or_default());
        out
    }

    /// The size, the alignment and the side, in one line.
    pub fn words(&self) -> String {
        let mut out = Vec::new();
        if word(&self.graphic, IS_SCALED) != 0 {
            let [width, height] = SIZES.map(|at| twips_text(word(&self.graphic, at)));
            out.push(format!("{width} wide"));
            out.push(format!("{height} high"));
        }
        let name = |list: &[(&str, u16)], what: &str, body: &[u8]| {
            let value = word(body, 0);
            let known = list.iter().find(|a| a.1 == value);
            known.map_or_else(|| format!("{what} {value}"), |a| a.0.to_owned())
        };
        let is_around = self
            .graphic
            .get(FLAGS)
            .is_some_and(|f| f & TEXT_AROUND != 0);
        let mut usual = 0;
        if !self.side.is_empty() {
            out.push(name(&SIDES, "side", &self.side));
        } else if is_around {
            out.push(AROUND.to_owned());
            usual = 2;
        }
        let alignment = word(&self.alignment, 0);
        if alignment != usual {
            out.push(match alignment {
                0 => BASELINE.to_owned(),
                _ => name(&ALIGNMENTS, "alignment", &self.alignment),
            });
        }
        out.join(", ")
    }

    pub fn set_words(&mut self, text: &str) -> Result<(), String> {
        if text == self.words() {
            return Ok(());
        }
        let mut sizes = [None; 2];
        let (mut side, mut alignment) = (None, None);
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let number = |what: &str| part.strip_prefix(what)?.trim().parse::<u16>().ok();
            let is_new = if let Some(value) = known(&SIDES, part).or_else(|| number("side ")) {
                side.replace(value).is_none()
            } else if part == AROUND {
                side.replace(0).is_none()
            } else if part == BASELINE {
                alignment.replace(0).is_none()
            } else if let Some(value) = known(&ALIGNMENTS, part).or_else(|| number("alignment ")) {
                alignment.replace(value).is_none()
            } else {
                let size = |end: &str| part.strip_suffix(end).map(str::trim);
                let (at, size) = match (size(" wide"), size(" high")) {
                    (Some(size), _) => (0, size),
                    (_, Some(size)) => (1, size),
                    _ => {
                        return Err(format!(
                            "'{part}' is not known for an image; an example is '5cm wide, 2cm \
                             high, middle', and possible are also top, bottom, left, right and \
                             around"
                        ))
                    }
                };
                let twips = size.strip_suffix("cm").and_then(parse_twips);
                let twips = twips.filter(|t| *t > 0).ok_or_else(|| {
                    format!("'{part}' is no size; an example is '5cm wide, 2cm high'")
                })?;
                sizes[at].replace(twips).is_none()
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        if self.graphic.len() < GRAPHIC_SIZE {
            return Err("this image is stored in an unknown way".into());
        }
        let was_scaled = word(&self.graphic, IS_SCALED) != 0;
        let sizes = match sizes {
            [Some(width), Some(height)] => Some([width, height]),
            [None, None] if !was_scaled => None,
            [None, None] => Some([0; 2]),
            _ => return Err("an image needs a width and a height, or none of both".into()),
        };
        if let Some(sizes) = sizes {
            for (at, size) in SIZES.into_iter().zip(sizes) {
                self.graphic[at..at + 2].copy_from_slice(&size.to_le_bytes());
            }
            self.graphic[IS_SCALED] = u8::from(sizes != [0; 2]);
        }
        let record = |value: u16| match value {
            0 => Vec::new(),
            value => value.to_le_bytes().to_vec(),
        };
        // Notes stores this for a text on both sides.
        let usual = if side == Some(0) { 2 } else { 0 };
        self.alignment = record(alignment.unwrap_or(usual));
        self.side = record(side.unwrap_or(0));
        self.graphic[FLAGS] &= !TEXT_AROUND;
        if side.is_some() {
            self.graphic[FLAGS] |= TEXT_AROUND;
        }
        Ok(())
    }

    /// Change one of the lines below an image. An empty value is the usual one. `face` returns
    /// the number of a typeface.
    pub fn set(
        &mut self,
        key: &str,
        value: &str,
        face: &mut dyn FnMut(&FontStyle) -> Result<u8, String>,
    ) -> Result<(), String> {
        let new = encode_lmbcs(value);
        let size = u16::try_from(new.len()).ok().filter(|n| *n < 0x8000);
        let size = size.ok_or("this text is too long")?.to_le_bytes();
        match key {
            RESOURCE_KEY => self.set_resource(value)?,
            TEXT_KEY => {
                self.text.clear();
                if !new.is_empty() {
                    self.text = [&size[..], &[0; TEXT_HEAD - 2], &new].concat();
                }
            }
            CAPTION_KEY if new.is_empty() => self.caption.clear(),
            CAPTION_KEY => {
                let mut head = self.caption.get(..CAPTION_HEAD).map_or_else(
                    || {
                        let mut head = vec![0; CAPTION_HEAD];
                        head[CAPTION_FONT..=CAPTION_COLOR].copy_from_slice(&[1, 0, 0, 9, 1]);
                        head
                    },
                    <[u8]>::to_vec,
                );
                head[..2].copy_from_slice(&size);
                self.caption = [head, new].concat();
            }
            PLACE_KEY | FONT_KEY if self.caption.is_empty() => {
                if !value.is_empty() {
                    return Err(format!("'{key}' needs a line '{CAPTION_KEY}'"));
                }
            }
            PLACE_KEY => {
                let place = match value {
                    "" => Some(0),
                    value => known(&PLACES, value).or_else(|| value.parse().ok()),
                };
                self.caption[PLACE] = place.ok_or_else(|| {
                    format!("'{value}' is no place for a caption; possible are below and center")
                })?;
            }
            FONT_KEY => {
                let text = if value.is_empty() { USUAL_FONT } else { value };
                let font = FontStyle::parse(text)?;
                let (color, number) = match font.color {
                    Some(rgb) => ([1, 0, rgb[0], rgb[1], rgb[2], 0], color_number(rgb).0),
                    None => ([9, 0, 0, 0, 0, 0], 0),
                };
                let own = [face(&font)?, font.attributes, number, font.size];
                self.caption[CAPTION_FONT..CAPTION_COLOR].copy_from_slice(&own);
                self.caption[CAPTION_COLOR..CAPTION_COLOR + 6].copy_from_slice(&color);
            }
            _ => set_html(&mut self.html, key, value)?,
        }
        Ok(())
    }
}

/// How the text begins a horizontal rule in brackets.
pub const RULE_TEXT: &str = "horizontal rule";
const USUAL_HEIGHT: u16 = 105;
const FLAT: &str = "flat";
const BOTH_COLORS: &str = " to ";
// In the record `RULE`, and that of its color.
const HAS_COLOR: u32 = 1;
const HAS_GRADIENT: u32 = 2;
const IN_PERCENT: u32 = 4;
const IS_FLAT: u32 = 8;
const RULE_SIZE: usize = 12;
const NO_COLOR: u16 = 0xFFFF;
const SYSTEM: u8 = 8;
const HAS_SECOND: u8 = 0x10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleWidth {
    Percent(u16),
    Twips(u16),
}

/// A color, or that of the system.
type RuleColor = Option<[u8; 3]>;

/// The look of a horizontal rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleLook {
    width: RuleWidth,
    height: u16,
    /// Without it, there is one that depends on the client.
    color: Option<RuleColor>,
    /// The color at the other side.
    gradient: Option<RuleColor>,
    is_flat: bool,
}

impl RuleLook {
    /// Nothing if there is something unknown in it. `color` is the record that follows.
    pub fn read(rule: &[u8], color: &[u8]) -> Option<Self> {
        let rule = rule.get(..RULE_SIZE).filter(|_| rule.len() == RULE_SIZE)?;
        let flags = u32::from_le_bytes(rule[..4].try_into().ok()?);
        if flags & !(HAS_COLOR | HAS_GRADIENT | IN_PERCENT | IS_FLAT) != 0 {
            return None;
        }
        if flags & HAS_COLOR == 0 && !color.is_empty() {
            return None;
        }
        let width = word(rule, 4);
        let exact = |at: usize| -> Option<RuleColor> {
            let [flags, _, red, green, blue, _] = *color.get(at..at + 6)? else {
                return None;
            };
            Some((flags & SYSTEM == 0).then_some([red, green, blue]))
        };
        let read = |flag: u32, at: usize, exact: Option<RuleColor>| -> Option<Option<RuleColor>> {
            if flags & flag == 0 {
                return Some(None);
            }
            let number = || Some(color_by_number(word(rule, at)));
            Some(Some(exact.or_else(number)?))
        };
        let out = Self {
            width: match flags & IN_PERCENT {
                0 => RuleWidth::Twips(width),
                _ => RuleWidth::Percent(width),
            },
            height: word(rule, 6),
            color: read(HAS_COLOR, 8, exact(0))?,
            gradient: read(HAS_GRADIENT, 10, exact(6))?,
            is_flat: flags & IS_FLAT != 0,
        };
        // The text has to have all of it.
        (Self::parse(&out.to_string()).as_ref() == Ok(&out)).then_some(out)
    }

    /// Reads what is in the brackets.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self {
            width: RuleWidth::Percent(100),
            height: USUAL_HEIGHT,
            color: None,
            gradient: None,
            is_flat: false,
        };
        let words = text.strip_prefix(RULE_TEXT).unwrap_or_default().trim();
        let words = match words {
            "" => "",
            words => words
                .strip_prefix(':')
                .ok_or("this is no horizontal rule")?,
        };
        let mut found = [false; 4];
        for part in words.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let twips = |size: &str| size.strip_suffix("cm").and_then(parse_twips);
            let number = if let Some(width) = part.strip_suffix(" wide") {
                let width = width.trim();
                let percent = width.strip_suffix('%').map(|p| p.trim().parse().ok());
                out.width = match percent {
                    Some(percent) => {
                        let percent = percent.filter(|p| (1..=100).contains(p));
                        RuleWidth::Percent(percent.ok_or("1% to 100% are possible")?)
                    }
                    None => RuleWidth::Twips(twips(width).ok_or_else(|| {
                        format!("'{part}' is no width; examples are '50% wide' and '5cm wide'")
                    })?),
                };
                0
            } else if let Some(height) = part.strip_suffix(" high") {
                out.height = twips(height.trim())
                    .ok_or_else(|| format!("'{part}' is no height; an example is '0.1cm high'"))?;
                1
            } else if part == FLAT {
                out.is_flat = true;
                2
            } else {
                let (first, second) = match part.split_once(BOTH_COLORS) {
                    Some((first, second)) => (first, Some(second)),
                    None => (part, None),
                };
                let color = |text: &str| {
                    parse_color(text.trim()).ok_or_else(|| {
                        format!(
                            "'{part}' is not known for a horizontal rule; an example is \
                             '[{RULE_TEXT}: 50% wide, 0.1cm high, red, {FLAT}]'"
                        )
                    })
                };
                out.color = Some(color(first)?);
                out.gradient = second.map(color).transpose()?;
                3
            };
            if std::mem::replace(&mut found[number], true) {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        Ok(out)
    }

    /// The contents of the record, and those of its color if it has one.
    pub fn records(&self) -> (Vec<u8>, Vec<u8>) {
        let mut flags = 0;
        let (is_percent, width) = match self.width {
            RuleWidth::Percent(width) => (true, width),
            RuleWidth::Twips(width) => (false, width),
        };
        for (flag, is_set) in [
            (HAS_COLOR, self.color.is_some()),
            (HAS_GRADIENT, self.gradient.is_some()),
            (IN_PERCENT, is_percent),
            (IS_FLAT, self.is_flat),
        ] {
            flags |= if is_set { flag } else { 0 };
        }
        let number = |color: Option<RuleColor>| match color {
            Some(Some(rgb)) => color_number(rgb).0.into(),
            Some(None) => 0,
            None => NO_COLOR,
        };
        let mut rule = flags.to_le_bytes().to_vec();
        for value in [
            width,
            self.height,
            number(self.color),
            number(self.gradient),
        ] {
            rule.extend(value.to_le_bytes());
        }
        let exact = |color: RuleColor| match color {
            Some([red, green, blue]) => [1, 0, red, green, blue, 0],
            None => [1 | SYSTEM, 0, 0, 0, 0, 0],
        };
        let mut color = self.color.map_or(Vec::new(), |c| exact(c).to_vec());
        if let Some(second) = self.gradient {
            color[0] |= HAS_SECOND;
            color.extend(exact(second));
        }
        (rule, color)
    }
}

/// What is in the brackets.
impl fmt::Display for RuleLook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut words = Vec::new();
        match self.width {
            RuleWidth::Percent(100) => {}
            RuleWidth::Percent(width) => words.push(format!("{width}% wide")),
            RuleWidth::Twips(width) => words.push(format!("{} wide", twips_text(width))),
        }
        if self.height != USUAL_HEIGHT {
            words.push(format!("{} high", twips_text(self.height)));
        }
        if let Some(color) = self.color {
            let second = self.gradient.map(color_text);
            let second = second.map_or(String::new(), |c| format!("{BOTH_COLORS}{c}"));
            words.push(color_text(color) + &second);
        }
        if self.is_flat {
            words.push(FLAT.to_owned());
        }
        match words.is_empty() {
            true => f.write_str(RULE_TEXT),
            false => write!(f, "{RULE_TEXT}: {}", words.join(", ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(look: &mut ImageLook, key: &str, value: &str) -> Result<(), String> {
        look.set(key, value, &mut |_| Ok(1))
    }

    fn image(look: ImageLook) -> DesignImage {
        DesignImage {
            kind: look.kind(),
            name: "a.gif".into(),
            caption_font: look.caption_font(&HashMap::new()),
            look,
        }
    }

    #[test]
    fn images_are_stored_as_in_notes() {
        let mut look = ImageLook::new("logo.gif").unwrap();
        assert_eq!(look.kind(), ImageKind::Resource);
        assert_eq!(look.resource(), "logo.gif");
        assert_eq!(look.words(), "");
        look.set_words("2.54cm wide, 1.27cm high, top").unwrap();
        set(&mut look, "alternate text", "Alt ö").unwrap();
        set(&mut look, "caption", "Cap").unwrap();
        set(&mut look, "HTML id", "i").unwrap();
        // The records that Notes makes of the same image in DXL.
        let mut size = vec![0xA0, 5, 0xD0, 2];
        size.extend([0; 12]);
        size.extend([1, 0, 1, 0, 0, 0]);
        let mut header = vec![3, 0];
        header.extend([0; 20]);
        assert_eq!((&look.graphic, &look.header), (&size, &header));
        assert_eq!(look.text, b"\x05\0\0\0\0\0\0\0Alt\x20\x94");
        assert_eq!(look.alignment, [2, 0]);
        assert_eq!(look.resource[..10], [0, 0, 0, 0, 3, 0, 0x13, 0, 8, 0]);
        assert_eq!(look.resource[30..], *b"logo.gif");
        assert_eq!(look.caption[..8], [3, 0, 0, 1, 0, 0, 9, 1]);
        assert_eq!(look.caption[24..], *b"Cap");
        assert_eq!(look.html[..2], [1, 0]);
    }

    #[test]
    fn words_of_an_image_can_be_changed() {
        let usual = ImageLook::new("a").unwrap();
        for (words, side, alignment, flags) in [
            ("5cm wide, 2cm high", vec![], vec![], 0),
            ("middle", vec![], vec![1, 0], 0),
            ("bottom", vec![], vec![5, 0], 0),
            ("left", vec![1, 0], vec![], 2),
            ("right, top", vec![2, 0], vec![2, 0], 2),
            ("around", vec![], vec![2, 0], 2),
            ("around, bottom", vec![], vec![5, 0], 2),
            ("around, baseline", vec![], vec![], 2),
            ("side 7, alignment 3", vec![7, 0], vec![3, 0], 2),
        ] {
            let mut look = usual.clone();
            look.set_words(words).unwrap();
            assert_eq!(look.words(), words);
            assert_eq!(
                (&look.side, &look.alignment),
                (&side, &alignment),
                "{words}"
            );
            assert_eq!(look.graphic[FLAGS], flags, "{words}");
            look.set_words("").unwrap();
            assert_eq!(look, usual);
        }
        for (words, expected) in [
            ("big", "'big' is not known for an image"),
            ("5cm wide", "a width and a height"),
            ("0cm wide, 1cm high", "is no size"),
            ("5 wide, 2cm high", "is no size"),
            ("left, right", "does not fit"),
            ("top, bottom", "does not fit"),
        ] {
            let error = usual.clone().set_words(words).unwrap_err();
            assert!(error.contains(expected), "{words}: {error}");
        }
    }

    #[test]
    fn lines_of_an_image_can_be_changed() {
        let mut look = ImageLook::new("a.gif").unwrap();
        let lines = [
            ("resource", "b.gif"),
            ("alternate text", "x"),
            ("caption", "y"),
            ("caption place", "center"),
            ("caption font", "sans-serif 12, bold, #123456"),
            ("HTML class", "z"),
        ];
        for (key, value) in lines {
            set(&mut look, key, value).unwrap();
        }
        let found = image(look.clone()).lines();
        assert_eq!(found, lines.map(|(key, value)| (key, value.to_owned())));
        // The font stays with another text.
        set(&mut look, "caption", "other").unwrap();
        assert_eq!(image(look.clone()).lines()[4].1, lines[4].1);
        for (key, _) in lines.into_iter().rev() {
            let value = if key == "resource" { "a.gif" } else { "" };
            set(&mut look, key, value).unwrap();
        }
        assert_eq!(look, ImageLook::new("a.gif").unwrap());
        for (key, value, expected) in [
            ("caption place", "center", "needs a line 'caption'"),
            ("caption font", "Arial 9", "needs a line 'caption'"),
            ("resource", "a\nb", "cannot be the name"),
        ] {
            let error = set(&mut look, key, value).unwrap_err();
            assert!(error.contains(expected), "{key}: {error}");
        }
    }

    #[test]
    fn names_of_images() {
        for (name, resource) in [
            ("a.gif", "a.gif"),
            ("a.gif (2)", "a.gif"),
            ("a (b).gif", "a (b).gif"),
            ("a (b)", "a (b)"),
            (" (2)", " (2)"),
        ] {
            assert_eq!(resource_name(name), resource);
        }
        let taken = ["a", "a (2)"];
        assert_eq!(image_name("a", |n| taken.contains(&n)), "a (3)");
        assert_eq!(image_name("b[1]", |n| taken.contains(&n)), "b(1)");
    }

    #[test]
    fn rules_are_read_and_written() {
        let hex = |text: &str| -> Vec<u8> {
            let bytes = (0..text.len()).step_by(2);
            bytes
                .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
                .collect()
        };
        for (rule, color, text) in [
            ("0400000064006900ffffffff", "", "horizontal rule"),
            (
                "0c00000032006900ffffffff",
                "",
                "horizontal rule: 50% wide, flat",
            ),
            (
                "08000000e0102001ffffffff",
                "",
                "horizontal rule: 7.62cm wide, 0.508cm high, flat",
            ),
            (
                "0500000064006900e700ffff",
                "010012345600",
                "horizontal rule: #123456",
            ),
            (
                "0f0000006400690002000400",
                "1100ff00000001000000ff00",
                "horizontal rule: red to blue, flat",
            ),
            (
                "0d000000640069000000ffff",
                "090000000000",
                "horizontal rule: system color, flat",
            ),
        ] {
            let (rule, color) = (hex(rule), hex(color));
            let look = RuleLook::read(&rule, &color).unwrap();
            assert_eq!(look.to_string(), text);
            assert_eq!(RuleLook::parse(text).as_ref(), Ok(&look));
            assert_eq!(look.records().1, color, "{text}");
            assert_eq!(look.records().0[..8], rule[..8], "{text}");
        }
        assert!(RuleLook::read(&hex("1400000064006900ffffffff"), &[]).is_none());
        for (text, expected) in [
            ("horizontal rule: big", "is not known for a horizontal rule"),
            ("horizontal rule: 0% wide", "1% to 100%"),
            ("horizontal rule: 5 wide", "is no width"),
            ("horizontal rule: 5 high", "is no height"),
            ("horizontal rule: red, blue", "does not fit"),
            ("horizontal rules", "is no horizontal rule"),
        ] {
            let error = RuleLook::parse(text).unwrap_err();
            assert!(error.contains(expected), "{text}: {error}");
        }
    }
}

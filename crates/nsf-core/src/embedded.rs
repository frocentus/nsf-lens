//! Views and outlines that are embedded in forms and pages: what Designer has in their
//! properties.

use std::collections::HashMap;

use crate::controls::{self, DATE_LOOK, EDITOR_LOOK, LINK_ICON};
use crate::design_text::one_line;
use crate::frames::link_formulas;
use crate::pictures::ImageLook;
use crate::table_looks::{Fill, TableLook};
use crate::text_styles::{color_number, parse_twips, twips_text, FontStyle};
use crate::{decode_lmbcs, encode_lmbcs};

/// The records of an embedded element: the one with its name that is in front of it, itself,
/// the frame for a click, its size and fonts, its properties, the image of the twisties, the
/// frame for a double click, a name for formulas and scripts, and what is around it.
pub const ELEMENT_LINK: u16 = 0xFF71;
pub const ELEMENT: u16 = 0xFFAD;
pub const TARGET: u16 = 0xFFF2;
pub const PLACEHOLDER: u16 = 0xFFEA;
pub const OUTLINE_LOOK: u16 = 0xFFEC;
pub const VIEW_LOOK: u16 = 0xFFED;
pub const TWISTIE: u16 = 0xFFF6;
pub const SECOND_TARGET: u16 = 0xFF75;
pub const ELEMENT_NAME: u16 = 0xFF64;
pub const BORDER: u16 = 0xFFFC;
pub const HTML: u16 = 0xFF7A;

// In the record `ELEMENT_LINK`, whose name also ends with a zero.
const LINK_KIND: usize = 6;
const LINK_SIZE: usize = 8;
const LINK_HEAD: usize = 30;
// In the record `ELEMENT`.
const USUAL_FLAGS: u32 = 8;
const HAS_FORMULA: u32 = 0x10;
// In the record `PLACEHOLDER`.
pub(crate) const FLAGS: usize = 2;
pub(crate) const WIDTH: usize = 6;
pub(crate) const HEIGHT: usize = 8;
const CHARACTERS: usize = 14;
pub(crate) const PLACEHOLDER_SIZE: usize = 58;
pub(crate) const FITS_WIDTH: u32 = 1;
pub(crate) const OLD_FIT: u32 = 0x20;
/// An outline has scrollbars with this bit, and a view has none.
pub(crate) const SCROLLBARS: u32 = 8;
pub(crate) const FITS_HEIGHT: u32 = 0x80;
const IS_HORIZONTAL: u32 = 0x200;
const CONTENTS_WIDE: u32 = 0x1000;
pub(crate) const FIXED_WIDTH: u32 = 0x2000;
pub(crate) const FIXED_HEIGHT: u32 = 0x4000;
const CONTENTS_HIGH: u32 = 0x8000;
const IN_CHARACTERS: u32 = 0x1_0000;
pub(crate) const THIN_SCROLLBARS: u32 = 0x4_0000;
// In the record `VIEW_LOOK`, whose flags are at the beginning.
const CATEGORY_SIZE: usize = 8;
const LINES: usize = 10;
const NAME_SIZE: usize = 12;
const VIEW_SIZE: usize = 28;
const AS_APPLET: u32 = 2;
const AS_VIEW: u32 = 4;
const HAS_LINES: u32 = 8;
const HAS_NAME: u32 = 0x1000;
const VIEW_WORDS: [(&str, u32); 10] = [
    ("no header", 0x20),
    ("action bar", 0x80),
    ("selection margin", 0x100),
    ("not the margin of the view", 0x400),
    ("selection follows the mouse", 0x10),
    ("transparent", 1),
    ("entries as links", 0x40),
    ("only the current thread", 0x200),
    ("calendar entries summarized", 0x800),
    ("latest first", 0x2000),
];
// In the record `OUTLINE_LOOK`, whose flags are at the beginning.
const TITLE_STYLE: usize = 22;
const TEXT_SIZES: [usize; 4] = [20, 42, 44, 242];
const COLUMN_WIDTH: usize = 246;
const OUTLINE_SIZE: usize = 266;
const HORIZONTAL: u32 = 1;
const WITH_APPLET: u32 = 8;
const OPENED: [(&str, u32); 4] = [
    ("as saved", 0x2_0000),
    ("all", 0x8000),
    ("first level", 0x1_0000),
    ("none", 0x4_0000),
];
const OPENED_BITS: u32 = 0x7_8000;
const HAS_TWISTIE_IMAGE: u32 = 0x20_0000;
const TITLES: [(&str, u16); 3] = [("none", 0), ("simple", 1), ("hierarchical", 2)];
/// Each with the bit that it stands for, and whether it means that the bit is missing.
const OUTLINE_WORDS: [(&str, u32, bool); 9] = [
    ("horizontal", HORIZONTAL, false),
    ("flat", 0x200, true),
    ("no twisties", 0x20, true),
    ("twisties of the system", 0x80_0000, false),
    ("contents of views", 0x4000, false),
    ("unread marks of folders", 0x40_0000, false),
    ("unread marks of folders kept", 0x100_0000, false),
    ("one font", 0x1000, false),
    ("one background", 0x2000, false),
];

/// The texts of an outline behind its properties, in this order, each with its bit.
const TEXTS: [(&str, u32); 4] = [
    ("image label", 2),
    ("name", 0x400),
    ("target frame", 0x800),
    ("root entry", 0x8_0000),
];
const REPEATS: [(&str, u16); 5] = [
    ("once", 0),
    ("tiled vertically", 1),
    ("tiled horizontally", 2),
    ("tiled", 3),
    ("resized", 4),
];
const PLACES: [&str; 9] = [
    "top left",
    "top",
    "top right",
    "left",
    "middle",
    "right",
    "bottom left",
    "bottom",
    "bottom right",
];

/// What the text can say about the title, the entries at the top, and those below them, and
/// where it is.
struct Level {
    /// Its font with the color, then the colors of a selected entry and of one under the mouse.
    font: &'static str,
    font_at: usize,
    colors: [(&'static str, usize); 3],
    /// The backgrounds of these three.
    fills: [(&'static str, usize); 3],
    /// The image in the background, whether there is one, and how it is repeated.
    image: (&'static str, usize, usize),
    /// The place of an entry from the top and left, its height, and the bit for a fixed one.
    entry: (&'static str, [usize; 3], u32),
    /// The places of the label and of the image, from the top and left, with the alignment.
    parts: [(&'static str, [usize; 3]); 2],
}

/// The background of all of the outline, like those of the levels.
const BACKGROUND: (&str, usize) = ("background", 88);
const BACKGROUND_IMAGE: (&str, usize, usize) = ("background image", 198, 166);
const NO_KEY: &str = "";

const LEVELS: [Level; 3] = [
    Level {
        font: "title font",
        font_at: 22,
        colors: [
            ("title font", 206),
            (NO_KEY, 148),
            ("title under the mouse", 224),
        ],
        fills: [
            ("title background", 94),
            (NO_KEY, 100),
            ("title background under the mouse", 106),
        ],
        image: ("title background image", 200, 168),
        entry: ("title entry", [24, 26, 28], 0x40),
        parts: [
            ("title label", [70, 76, 82]),
            ("title image", [184, 192, 176]),
        ],
    },
    Level {
        font: "top level font",
        font_at: 10,
        colors: [
            ("top level font", 212),
            ("top level selected", 154),
            ("top level under the mouse", 230),
        ],
        fills: [
            ("top level background", 112),
            ("top level background selected", 118),
            ("top level background under the mouse", 124),
        ],
        image: ("top level background image", 202, 170),
        entry: ("top level entry", [30, 32, 34], 0x80),
        parts: [
            ("top level label", [72, 78, 84]),
            ("top level image", [186, 194, 178]),
        ],
    },
    Level {
        font: "sublevel font",
        font_at: 26,
        colors: [
            ("sublevel font", 218),
            ("sublevel selected", 160),
            ("sublevel under the mouse", 236),
        ],
        fills: [
            ("sublevel background", 130),
            ("sublevel background selected", 136),
            ("sublevel background under the mouse", 142),
        ],
        image: ("sublevel background image", 204, 172),
        entry: ("sublevel entry", [36, 38, 40], 0x100),
        parts: [
            ("sublevel label", [74, 80, 86]),
            ("sublevel image", [188, 196, 180]),
        ],
    },
];
/// From the left, for the entries below others and for all labels but that of the title.
const USUAL_INDENTS: [usize; 3] = [38, 78, 80];
const USUAL_INDENT: u16 = 288;
pub(crate) const USUAL_FONT: [u8; 4] = [1, 0, 0, 10];
pub(crate) const BLACK: [u8; 6] = [1, 0, 0, 0, 0, 0];
pub(crate) const NOTHING: [u8; 6] = [5, 0, 255, 255, 255, 0];

pub(crate) const ELEMENT_KEY: &str = "element";
pub(crate) const NAME_KEY: &str = "name";
pub(crate) const TARGET_KEY: &str = "target frame";
const SECOND_KEY: &str = "double click frame";
const WEB_KEY: &str = "on the web";
const LINES_KEY: &str = "lines on the web";
const OPENED_KEY: &str = "opened";
const TITLE_KEY: &str = "title";
const TWISTIE_KEY: &str = "twistie image";
const COLUMN_KEY: &str = "column width";
pub(crate) const BORDER_KEY: &str = "border";
const ON_WEB: &str = "HTML";
const APPLET: &str = "applet";
const LIKE_VIEW: &str = "as in the view";
const BY_FORMULA: &str = "by a formula";
const FITTED: &str = "as high as its contents";

pub(crate) fn word(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

pub(crate) fn put(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub(crate) fn flags(data: &[u8], at: usize) -> u32 {
    u32::from(word(data, at)) | u32::from(word(data, at + 2)) << 16
}

pub(crate) fn put_flags(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub(crate) fn size_of(data: &[u8]) -> Result<u16, String> {
    let size = u16::try_from(data.len()).ok().filter(|n| *n < 0x4000);
    size.ok_or_else(|| "this text is too long".to_owned())
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", one_line(name))
}

pub(crate) fn cm(text: &str) -> Option<u16> {
    text.trim().strip_suffix("cm").and_then(parse_twips)
}

/// A record with the size of a text at its beginning.
pub(crate) fn text_record(text: &[u8], head: usize) -> Result<Vec<u8>, String> {
    let size = size_of(text)?;
    let mut out = vec![0; head];
    out[..2].copy_from_slice(&size.to_le_bytes());
    out.extend(text);
    Ok(out)
}

pub(crate) fn read_text(record: &[u8], head: usize) -> String {
    let end = head + usize::from(word(record, 0));
    decode_lmbcs(record.get(head..end).unwrap_or_default())
}

/// The same record as that of an image in a text.
fn image_link(name: &str) -> Result<Vec<u8>, String> {
    Ok(ImageLook::new(name)?.resource)
}

fn image_text(resource: &[u8]) -> String {
    if link_formulas(resource)[0].is_some() {
        return BY_FORMULA.to_owned();
    }
    let look = ImageLook {
        resource: resource.to_vec(),
        ..ImageLook::default()
    };
    quoted(&look.resource())
}

/// The name between quotes at the beginning, and what follows it.
fn take_name(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.strip_prefix('"')?.split_once('"')?;
    let rest = rest.trim();
    let is_end = rest.is_empty() || rest.starts_with(',');
    (!name.is_empty() && is_end).then(|| (name, rest.trim_start_matches(',').trim()))
}

fn no_image(value: &str) -> String {
    format!("'{value}' is no image; the name of an image resource between quotes is expected")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedKind {
    View,
    Outline,
    Navigator,
    Editor,
    DatePicker,
    Scheduler,
    FolderPane,
    Upload,
    /// The icon of a link to a document, view or database.
    LinkIcon,
}

impl EmbeddedKind {
    pub const ALL: [Self; 9] = [
        Self::View,
        Self::Outline,
        Self::Navigator,
        Self::Editor,
        Self::DatePicker,
        Self::Scheduler,
        Self::FolderPane,
        Self::Upload,
        Self::LinkIcon,
    ];

    /// The kind of an element with this number in its record.
    pub fn of(number: u16) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|k| k.numbers().0 == number && *k != Self::LinkIcon)
    }

    /// How the text begins it in brackets.
    pub fn text(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Outline => "outline",
            Self::Navigator => "navigator",
            Self::Editor => "editor",
            Self::DatePicker => "date picker",
            Self::Scheduler => "group scheduler",
            Self::FolderPane => "folder pane",
            Self::Upload => "file upload",
            Self::LinkIcon => "link icon",
        }
    }

    /// Whether it shows another element, whose name it has. The others only have a number.
    pub fn has_name(self) -> bool {
        !self.computed().is_empty()
    }

    /// The same if its name is computed. Empty for those without a name.
    pub fn computed(self) -> &'static str {
        match self {
            Self::View => "computed view",
            Self::Outline => "computed outline",
            Self::Navigator => "computed navigator",
            Self::Editor => "computed editor",
            _ => "",
        }
    }

    /// The number of the element in its record, and that of what it shows.
    pub(crate) fn numbers(self) -> (u16, u16) {
        match self {
            Self::View => (19, 2),
            Self::Outline => (27, 0x16),
            Self::Navigator => (21, 4),
            Self::Editor => (34, 3),
            Self::DatePicker => (30, 0),
            Self::Scheduler => (31, 0),
            Self::FolderPane => (20, 0),
            Self::Upload => (24, 0),
            Self::LinkIcon => (0, 0),
        }
    }
}

/// An embedded element in the text of a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignEmbedded {
    /// As the text has it between the brackets, such as `view: Orders`.
    pub piece: String,
    pub look: EmbeddedLook,
    /// Those of the title and of the entries at the top and below them.
    pub fonts: [FontStyle; 3],
}

impl DesignEmbedded {
    /// How the lists begin the line with the properties.
    pub fn listed(&self) -> String {
        self.piece.replacen(": ", " ", 1)
    }

    /// The properties that are not the usual ones, except [`EmbeddedLook::words`].
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let name = self.piece.split_once(": ").map_or("", |p| p.1);
        let element = one_line(&self.look.element());
        let has_name = self.look.kind.has_name() && !self.look.is_computed();
        if has_name && element != crate::resource_name(name) {
            out.push((ELEMENT_KEY, element));
        }
        let usual = EmbeddedLook::new(self.look.kind);
        for key in self
            .look
            .kind
            .keys()
            .into_iter()
            .filter(|k| *k != ELEMENT_KEY)
        {
            let font = match self.look.kind.is_control() {
                true => (key == "font").then_some(0),
                false => LEVELS.iter().position(|l| l.font == key),
            };
            let value = match font {
                Some(level) => {
                    let font = self.fonts[level].to_string();
                    Some(font).filter(|f| *f != usual.font(level, &HashMap::new()).to_string())
                }
                None => {
                    let value = self.look.value(key);
                    value.filter(|v| usual.value(key).as_ref() != Some(v))
                }
            };
            out.extend(value.map(|v| (key, v)));
        }
        out
    }
}

impl EmbeddedKind {
    /// The names of all lines below such an element.
    pub fn keys(self) -> Vec<&'static str> {
        if self.is_control() {
            return controls::keys(self);
        }
        let mut out = vec![ELEMENT_KEY, NAME_KEY, TARGET_KEY];
        match self {
            Self::View => out.extend([SECOND_KEY, WEB_KEY, LINES_KEY]),
            Self::Outline => {
                out.extend([
                    TEXTS[3].0,
                    OPENED_KEY,
                    TITLE_KEY,
                    TWISTIE_KEY,
                    TEXTS[0].0,
                    COLUMN_KEY,
                    WEB_KEY,
                    BACKGROUND.0,
                    BACKGROUND_IMAGE.0,
                ]);
                for level in &LEVELS {
                    out.push(level.font);
                    out.extend(level.colors[1..].iter().map(|c| c.0));
                    out.extend(level.fills.iter().map(|c| c.0));
                    out.extend([level.image.0, level.entry.0]);
                    out.extend(level.parts.iter().map(|p| p.0));
                }
                out.retain(|k| *k != NO_KEY);
            }
            _ => {}
        }
        out.push(BORDER_KEY);
        out
    }
}

/// What is behind the properties of an outline.
struct Tail {
    texts: [Vec<u8>; 4],
    /// The images in the background of all of it, the title, the top and the others.
    images: [Vec<u8>; 4],
}

/// The look of an embedded element, as Notes stores it. All are the contents of records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedLook {
    pub kind: EmbeddedKind,
    pub link: Vec<u8>,
    pub body: Vec<u8>,
    pub target: Vec<u8>,
    pub placeholder: Vec<u8>,
    pub details: Vec<u8>,
    pub twistie: Vec<u8>,
    pub second_target: Vec<u8>,
    pub name: Vec<u8>,
    pub border: Vec<u8>,
    /// The attributes for HTML.
    pub html: Vec<u8>,
}

impl EmbeddedLook {
    /// Nothing but the kind.
    pub fn empty(kind: EmbeddedKind) -> Self {
        Self {
            kind,
            link: Vec::new(),
            body: Vec::new(),
            target: Vec::new(),
            placeholder: Vec::new(),
            details: Vec::new(),
            twistie: Vec::new(),
            second_target: Vec::new(),
            name: Vec::new(),
            border: Vec::new(),
            html: Vec::new(),
        }
    }

    /// One as Designer creates it, but without its name, and a view is HTML on the web.
    pub fn new(kind: EmbeddedKind) -> Self {
        if kind.is_control() {
            return controls::new(kind);
        }
        let mut out = Self::empty(kind);
        let mut placeholder = vec![0; PLACEHOLDER_SIZE];
        put(&mut placeholder, 0, kind.numbers().0);
        for at in [10, 22, 26] {
            placeholder[at..at + 4].copy_from_slice(&USUAL_FONT);
        }
        placeholder[32..38].copy_from_slice(&NOTHING);
        placeholder[38..44].copy_from_slice(&BLACK);
        let (bits, width, height) = match kind {
            EmbeddedKind::View => (0x4408, 5040, 2880),
            _ => (0x4409, 100, 1440),
        };
        put_flags(&mut placeholder, FLAGS, bits);
        put(&mut placeholder, WIDTH, width);
        put(&mut placeholder, HEIGHT, height);
        out.placeholder = placeholder;
        out.details = match kind {
            EmbeddedKind::View => vec![0; VIEW_SIZE],
            _ => {
                let mut data = vec![0; OUTLINE_SIZE];
                put_flags(&mut data, 0, 0x2_0220);
                for at in USUAL_INDENTS {
                    put(&mut data, at, USUAL_INDENT);
                }
                for at in (46..70).step_by(4) {
                    data[at..at + 4].copy_from_slice(&USUAL_FONT);
                }
                for at in (88..148).step_by(6) {
                    data[at..at + 6].copy_from_slice(&NOTHING);
                }
                for at in [148, 154, 160, 206, 212, 218, 224, 230, 236] {
                    data[at..at + 6].copy_from_slice(&BLACK);
                }
                data
            }
        };
        out
    }

    /// The part that is in a record with this signature.
    pub fn part_mut(&mut self, signature: u16) -> Option<&mut Vec<u8>> {
        Some(match (signature, self.kind) {
            (LINK_ICON, EmbeddedKind::LinkIcon) => &mut self.body,
            (TARGET, EmbeddedKind::LinkIcon) => &mut self.target,
            (_, EmbeddedKind::LinkIcon) => return None,
            (DATE_LOOK, EmbeddedKind::DatePicker) | (EDITOR_LOOK, EmbeddedKind::Editor) => {
                &mut self.details
            }
            (HTML, EmbeddedKind::Upload) => &mut self.html,
            (ELEMENT_LINK, _) => &mut self.link,
            (ELEMENT, _) => &mut self.body,
            (TARGET, _) => &mut self.target,
            (PLACEHOLDER, _) => &mut self.placeholder,
            (OUTLINE_LOOK, EmbeddedKind::Outline) | (VIEW_LOOK, EmbeddedKind::View) => {
                &mut self.details
            }
            (TWISTIE, EmbeddedKind::Outline) => &mut self.twistie,
            (SECOND_TARGET, _) => &mut self.second_target,
            (ELEMENT_NAME, _) => &mut self.name,
            (BORDER, _) => &mut self.border,
            _ => return None,
        })
    }

    /// All records with their signatures in the order in which they are stored.
    pub fn parts(&self) -> [(u16, &Vec<u8>); 10] {
        let details = match self.kind {
            EmbeddedKind::View => VIEW_LOOK,
            EmbeddedKind::DatePicker => DATE_LOOK,
            EmbeddedKind::Editor => EDITOR_LOOK,
            _ => OUTLINE_LOOK,
        };
        let body = match self.kind {
            EmbeddedKind::LinkIcon => LINK_ICON,
            _ => ELEMENT,
        };
        [
            (ELEMENT_LINK, &self.link),
            (body, &self.body),
            (TARGET, &self.target),
            (PLACEHOLDER, &self.placeholder),
            (details, &self.details),
            (TWISTIE, &self.twistie),
            (SECOND_TARGET, &self.second_target),
            (ELEMENT_NAME, &self.name),
            (BORDER, &self.border),
            (HTML, &self.html),
        ]
    }

    /// Whether all that the properties need is there.
    pub fn is_complete(&self) -> bool {
        let is_known = match self.kind {
            EmbeddedKind::View => self.details.len() >= VIEW_SIZE,
            EmbeddedKind::Outline => self.tail().is_some(),
            _ => return controls::is_complete(self),
        };
        is_known && self.placeholder.len() == PLACEHOLDER_SIZE && self.body.len() >= 8
    }

    pub fn is_computed(&self) -> bool {
        self.kind.has_name() && flags(&self.body, 2) & HAS_FORMULA != 0
    }

    /// The name of the view or outline, if it is a fixed one.
    pub fn element(&self) -> String {
        if self.is_computed() {
            return String::new();
        }
        let name = self.body.get(8..).unwrap_or_default();
        let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
        decode_lmbcs(&name[..end])
    }

    fn set_body(&mut self, flags: u32, data: &[u8]) -> Result<(), String> {
        let size = size_of(data)?;
        let mut body = self.kind.numbers().0.to_le_bytes().to_vec();
        body.extend(flags.to_le_bytes());
        body.extend(size.to_le_bytes());
        body.extend(data);
        self.body = body;
        Ok(())
    }

    pub fn set_element(&mut self, name: &str) -> Result<(), String> {
        if !self.kind.has_name() {
            return Ok(());
        }
        if name.is_empty() || name.len() > 1000 || name.contains(char::is_control) {
            let kind = self.kind.text();
            return Err(format!("'{name}' cannot be the name of the {kind}"));
        }
        let name = [&encode_lmbcs(name)[..], &[0]].concat();
        self.set_body(USUAL_FLAGS, &name)?;
        let mut link = vec![0; LINK_HEAD];
        link[4] = 3;
        put(&mut link, LINK_KIND, self.kind.numbers().1);
        // That of a navigator does not end with a zero.
        let is_navigator = self.kind == EmbeddedKind::Navigator;
        let name = &name[..name.len() - usize::from(is_navigator)];
        put(&mut link, LINK_SIZE, size_of(name)?);
        // It stays in the same database.
        let has_database = is_navigator && self.link.len() > LINK_HEAD && self.link[0] & 1 == 0;
        if has_database {
            link[0] = self.link[0];
            link[LINK_HEAD - 8..].copy_from_slice(&self.link[LINK_HEAD - 8..LINK_HEAD]);
        }
        link.extend(name);
        self.link = link;
        Ok(())
    }

    /// `formula` is compiled.
    pub fn set_formula(&mut self, formula: &[u8]) -> Result<(), String> {
        self.link.clear();
        if self.kind.is_control() {
            let mut link = vec![0; LINK_HEAD];
            (link[0], link[4]) = (1, 3);
            put(&mut link, LINK_KIND, self.kind.numbers().1);
            put(&mut link, LINK_SIZE, size_of(formula)?);
            link.extend(formula);
            self.link = link;
        }
        self.set_body(USUAL_FLAGS | HAS_FORMULA, formula)
    }

    /// The compiled formula for the only category that a view shows. An empty one is none.
    pub fn set_category(&mut self, formula: &[u8]) -> Result<(), String> {
        if self.kind != EmbeddedKind::View || self.details.len() < VIEW_SIZE {
            return Err("only an embedded view can show a single category".into());
        }
        let size = size_of(formula)?;
        self.details.truncate(VIEW_SIZE);
        put(&mut self.details, CATEGORY_SIZE, size);
        self.details.extend(formula);
        Ok(())
    }

    pub fn has_category(&self) -> bool {
        self.kind == EmbeddedKind::View && word(&self.details, CATEGORY_SIZE) != 0
    }

    fn tail(&self) -> Option<Tail> {
        let mut rest = self.details.get(OUTLINE_SIZE..)?;
        let mut texts: [Vec<u8>; 4] = Default::default();
        for (text, at) in texts.iter_mut().zip(TEXT_SIZES) {
            let size = usize::from(word(&self.details, at));
            *text = rest.get(..size)?.to_vec();
            rest = &rest[size..];
        }
        let mut images: [Vec<u8>; 4] = Default::default();
        let own = LEVELS.iter().map(|l| l.image.1);
        let places = [BACKGROUND_IMAGE.1].into_iter().chain(own);
        for (image, at) in images.iter_mut().zip(places) {
            if word(&self.details, at) == 0 {
                continue;
            }
            let size = usize::from(word(rest, 2));
            if word(rest, 0) != TWISTIE || size < 4 {
                return None;
            }
            *image = rest.get(4..size)?.to_vec();
            rest = rest.get(size.next_multiple_of(2)..).unwrap_or_default();
        }
        // Designer fills up an odd size.
        (rest.is_empty() || rest == [0]).then_some(Tail { texts, images })
    }

    fn set_tail(&mut self, tail: &Tail) -> Result<(), String> {
        self.details.truncate(OUTLINE_SIZE);
        for (text, at) in tail.texts.iter().zip(TEXT_SIZES) {
            put(&mut self.details, at, size_of(text)?);
            self.details.extend(text);
        }
        let own = LEVELS.iter().map(|l| l.image.1);
        let places = [BACKGROUND_IMAGE.1].into_iter().chain(own);
        for (image, at) in tail.images.iter().zip(places) {
            put(&mut self.details, at, u16::from(!image.is_empty()));
            if image.is_empty() {
                continue;
            }
            self.details.extend(TWISTIE.to_le_bytes());
            let size = size_of(image)? + 4;
            self.details.extend(size.to_le_bytes());
            self.details.extend(image);
            // The end of the record itself is filled up when it is written.
            if size % 2 != 0 {
                self.details.push(0);
            }
        }
        Ok(())
    }

    fn placeholder_flags(&self) -> u32 {
        flags(&self.placeholder, FLAGS)
    }

    /// The size and the options in one line.
    pub fn words(&self) -> String {
        if self.kind.is_control() {
            return controls::words(self);
        }
        let (bits, own) = (self.placeholder_flags(), flags(&self.details, 0));
        let is_view = self.kind == EmbeddedKind::View;
        let has = |bit: u32| bits & bit != 0;
        let width = word(&self.placeholder, WIDTH);
        let mut out = vec![match () {
            () if has(FITS_WIDTH) => format!("{width}% wide"),
            () if is_view || !has(CONTENTS_WIDE) => format!("{} wide", twips_text(width)),
            () if has(IN_CHARACTERS) => {
                format!("{} characters wide", word(&self.placeholder, CHARACTERS))
            }
            () => "as wide as its contents".to_owned(),
        }];
        out.push(match () {
            () if has(FITS_HEIGHT) => "as high as the window".to_owned(),
            () if !is_view && has(CONTENTS_HIGH) => FITTED.to_owned(),
            () => format!("{} high", twips_text(word(&self.placeholder, HEIGHT))),
        });
        let mut add = |text: &str| out.push(text.to_owned());
        match (is_view, has(SCROLLBARS)) {
            (true, false) if has(THIN_SCROLLBARS) => add("thin scrollbars"),
            (true, false) => add("scrollbars"),
            (false, false) => add("no scrollbars"),
            _ => {}
        }
        match is_view {
            true => {
                for (name, _) in VIEW_WORDS.iter().filter(|w| own & w.1 != 0) {
                    add(name);
                }
            }
            false => {
                let words = OUTLINE_WORDS.iter();
                for (name, _, _) in words.filter(|w| (own & w.1 == 0) == w.2) {
                    add(name);
                }
            }
        }
        out.join(", ")
    }

    /// The opposite of [`Self::words`]. What is missing is as in a new element.
    pub fn set_words(&mut self, text: &str) -> Result<(), String> {
        if self.kind.is_control() {
            return controls::set_words(self, text);
        }
        if text == self.words() {
            return Ok(());
        }
        let is_view = self.kind == EmbeddedKind::View;
        let usual = Self::new(self.kind);
        let mut bits = self.placeholder_flags();
        let mut own = flags(&self.details, 0);
        for (_, bit) in VIEW_WORDS.iter().filter(|_| is_view) {
            own &= !bit;
        }
        for (_, bit, is_missing) in OUTLINE_WORDS.iter().filter(|_| !is_view) {
            own = if *is_missing { own | bit } else { own & !bit };
        }
        let scrollbars = SCROLLBARS | THIN_SCROLLBARS;
        bits = bits & !scrollbars & !IS_HORIZONTAL | SCROLLBARS;
        let mut sizes: [Option<(u32, u16)>; 2] = [None; 2];
        let before = self.words();
        let before: Vec<&str> = before.split(", ").take(2).collect();
        let mut found: Vec<&str> = Vec::new();
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            if found.contains(&part) {
                return Err(format!("'{part}' is there twice"));
            }
            found.push(part);
            let size = |end: &str| part.strip_suffix(end).map(str::trim);
            let new = match (size(" wide"), size(" high"), part) {
                (_, _, "as high as the window") => Some((1, (FITS_HEIGHT, 0))),
                (_, _, FITTED) if !is_view => Some((1, (CONTENTS_HIGH, 0))),
                (_, _, "as wide as its contents") if !is_view => Some((0, (CONTENTS_WIDE, 0))),
                (Some(width), _, _) => {
                    let percent = width.strip_suffix('%').and_then(|n| n.parse().ok());
                    // The import of DXL makes elements with more than all of the window.
                    let is_old = before.first() == Some(&part);
                    let percent = percent.filter(|n| is_old || (1..=100).contains(n));
                    let letters = width.strip_suffix(" characters");
                    let letters = letters.filter(|_| !is_view).and_then(|n| n.parse().ok());
                    let fixed = if is_view { 0 } else { FIXED_WIDTH };
                    let size = (percent.map(|n| (FITS_WIDTH, n)))
                        .or_else(|| letters.map(|n| (CONTENTS_WIDE | IN_CHARACTERS, n)))
                        .or_else(|| cm(width).filter(|n| *n > 0).map(|n| (fixed, n)));
                    let size = size.ok_or_else(|| {
                        format!("'{part}' is no width; examples are '100% wide' and '8cm wide'")
                    })?;
                    Some((0, size))
                }
                (_, Some(height), _) => {
                    let size = cm(height).filter(|n| *n > 0).ok_or_else(|| {
                        format!(
                            "'{part}' is no height; examples are '5cm high' and 'as high as the \
                             window'"
                        )
                    })?;
                    Some((1, (FIXED_HEIGHT, size)))
                }
                _ => None,
            };
            if let Some((at, size)) = new {
                if sizes[at].replace(size).is_some() {
                    return Err(format!("'{part}' is a second size"));
                }
                continue;
            }
            match (part, is_view) {
                ("scrollbars", true) => bits &= !SCROLLBARS,
                ("thin scrollbars", true) => bits = bits & !SCROLLBARS | THIN_SCROLLBARS,
                ("no scrollbars", false) => bits &= !SCROLLBARS,
                _ => {
                    let view = VIEW_WORDS.iter().filter(|_| is_view);
                    let view = view.map(|w| (w.0, w.1, false));
                    let outline = OUTLINE_WORDS.iter().filter(|_| !is_view).copied();
                    let known: Vec<_> = view.chain(outline).collect();
                    let Some((_, bit, is_missing)) = known.iter().find(|w| w.0 == part) else {
                        let names: Vec<_> = known.iter().map(|w| w.0).collect();
                        let bars = match is_view {
                            true => "scrollbars, thin scrollbars",
                            false => "no scrollbars",
                        };
                        return Err(format!(
                            "'{part}' is not possible for the {}; an example is '100% wide, 5cm \
                             high', and possible are also {bars}, {}",
                            self.kind.text(),
                            names.join(", ")
                        ));
                    };
                    own = if *is_missing { own & !bit } else { own | bit };
                }
            }
        }
        if found.contains(&"scrollbars") && found.contains(&"thin scrollbars") {
            return Err("'scrollbars' and 'thin scrollbars' do not fit each other".into());
        }
        let is_wide = usual.placeholder_flags() & (FITS_WIDTH | FIXED_WIDTH);
        let usual = [(is_wide, WIDTH), (FIXED_HEIGHT, HEIGHT)]
            .map(|(bit, at)| (bit, word(&usual.placeholder, at)));
        let all = [
            FITS_WIDTH | OLD_FIT | CONTENTS_WIDE | FIXED_WIDTH | IN_CHARACTERS,
            FITS_HEIGHT | FIXED_HEIGHT | CONTENTS_HIGH,
        ];
        for (i, at) in [WIDTH, HEIGHT].into_iter().enumerate() {
            let (bit, size) = sizes[i].unwrap_or(usual[i]);
            // The size stays as it is, with bits that the text does not show.
            if found.contains(&before[i]) {
                continue;
            }
            bits = bits & !all[i] | bit;
            match bit {
                // Notes only uses the bits of these.
                FITS_HEIGHT | CONTENTS_HIGH => {
                    // A view has the bit for a fixed height, too.
                    bits |= if is_view { FIXED_HEIGHT } else { 0 };
                }
                CONTENTS_WIDE => put(&mut self.placeholder, at, 0),
                bit if bit & IN_CHARACTERS != 0 => {
                    put(&mut self.placeholder, at, 0);
                    put(&mut self.placeholder, CHARACTERS, size);
                }
                _ => put(&mut self.placeholder, at, size),
            }
        }
        if !is_view && own & HORIZONTAL != 0 {
            bits |= IS_HORIZONTAL;
        }
        put_flags(&mut self.placeholder, FLAGS, bits);
        put_flags(&mut self.details, 0, own);
        Ok(())
    }

    /// The font of a level with its color.
    pub fn font(&self, level: usize, faces: &HashMap<u8, String>) -> FontStyle {
        if self.kind.is_control() {
            return controls::font(self, faces);
        }
        let level = &LEVELS[level];
        let font = self.placeholder.get(level.font_at..level.font_at + 4);
        let font = font.map_or(USUAL_FONT, |f| [f[0], f[1], f[2], f[3]]);
        let mut out = FontStyle::read(font, faces);
        let color = self.details.get(level.colors[0].1..);
        out.read_color(color.unwrap_or_default());
        out
    }

    pub(crate) fn fonts(&self, faces: &HashMap<u8, String>) -> [FontStyle; 3] {
        [0, 1, 2].map(|level| self.font(level, faces))
    }

    fn fill(&self, at: usize) -> Option<String> {
        let fill = Fill::read(self.details.get(at..at + 6)?)?;
        Some(match fill {
            Fill::Transparent => "none".to_owned(),
            fill => fill.to_string(),
        })
    }

    fn place(&self, [top, left, kind]: [usize; 3], bit: Option<u32>) -> String {
        let mut out = Vec::new();
        let size = |at: usize| Some(word(&self.details, at)).filter(|n| *n != 0);
        match bit {
            Some(bit) if flags(&self.details, 0) & bit != 0 => {
                out.push(format!("{} high", twips_text(word(&self.details, kind))));
            }
            Some(_) => out.push(FITTED.to_owned()),
            None => {
                let place = word(&self.details, kind);
                let known = PLACES.get(usize::from(place));
                out.push(known.map_or_else(|| format!("place {place}"), |p| (*p).to_owned()));
            }
        }
        out.extend(size(left).map(|n| format!("{} from the left", twips_text(n))));
        out.extend(size(top).map(|n| format!("{} from the top", twips_text(n))));
        out.join(", ")
    }

    fn set_place(
        &mut self,
        value: &str,
        [top, left, kind]: [usize; 3],
        bit: Option<u32>,
    ) -> Result<(), String> {
        let (mut from_top, mut from_left, mut own) = (None, None, None);
        for part in value.split(',').map(str::trim) {
            let size = |end: &str| part.strip_suffix(end).and_then(cm);
            let is_new = if let Some(size) = size(" from the left") {
                from_left.replace(size).is_none()
            } else if let Some(size) = size(" from the top") {
                from_top.replace(size).is_none()
            } else {
                let known = match bit {
                    Some(_) if part == FITTED => Some(0),
                    Some(_) => size(" high").filter(|n| *n > 0),
                    None => (PLACES.iter().position(|p| *p == part).map(|n| n as u16))
                        .or_else(|| part.strip_prefix("place ")?.parse().ok()),
                };
                let known = known.ok_or_else(|| match bit {
                    Some(_) => format!(
                        "'{part}' is no place for an entry; an example is '0.8cm high, 0.5cm from \
                         the left, 0.1cm from the top'"
                    ),
                    None => format!(
                        "'{part}' is no place in an entry; an example is 'left, 0.5cm from the \
                         left', and possible are {}",
                        PLACES.join(", ")
                    ),
                })?;
                own.replace(known).is_none()
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        put(&mut self.details, top, from_top.unwrap_or(0));
        put(&mut self.details, left, from_left.unwrap_or(0));
        let own = own.unwrap_or(0);
        put(&mut self.details, kind, own);
        if let Some(bit) = bit {
            let all = flags(&self.details, 0) & !bit;
            put_flags(&mut self.details, 0, if own == 0 { all } else { all | bit });
        }
        Ok(())
    }

    /// The number of a text of an outline, and of the image in one of its backgrounds with the
    /// place of the way in which it is repeated.
    fn image_place(key: &str) -> Option<(usize, usize)> {
        let own = LEVELS.iter().map(|l| l.image);
        let mut all = [BACKGROUND_IMAGE].into_iter().chain(own).enumerate();
        all.find(|(_, image)| image.0 == key)
            .map(|(i, image)| (i, image.2))
    }

    fn fill_place(key: &str) -> Option<usize> {
        let own = LEVELS.iter().flat_map(|l| l.fills);
        let mut all = [BACKGROUND].into_iter().chain(own);
        all.find(|f| f.0 == key).map(|f| f.1)
    }

    fn color_place(key: &str) -> Option<usize> {
        let mut all = LEVELS.iter().flat_map(|l| &l.colors[1..]);
        all.find(|c| c.0 == key).map(|c| c.1)
    }

    fn entry_place(key: &str) -> Option<([usize; 3], Option<u32>)> {
        let entry = LEVELS.iter().find(|l| l.entry.0 == key);
        let part = || LEVELS.iter().flat_map(|l| l.parts).find(|p| p.0 == key);
        (entry.map(|l| (l.entry.1, Some(l.entry.2)))).or_else(|| part().map(|p| (p.1, None)))
    }

    /// What the line `key` tells, except for the fonts. Nothing if the element has none.
    fn value(&self, key: &str) -> Option<String> {
        if self.kind.is_control() {
            return controls::value(self, key);
        }
        let some = |text: String| Some(one_line(&text)).filter(|t| !t.is_empty());
        let own = flags(&self.details, 0);
        let frame = |record: &[u8]| match word(record, 2) & 1 {
            0 => some(read_text(record, 8)),
            _ => None,
        };
        if key == BORDER_KEY {
            let look = TableLook {
                frame: self.border.clone(),
                ..TableLook::default()
            };
            let mut lines = look.lines().into_iter();
            return lines.find(|l| l.0 == "frame").map(|l| l.1);
        }
        if self.kind == EmbeddedKind::View {
            return match key {
                NAME_KEY => some(read_text(&self.name, 26)),
                TARGET_KEY => frame(&self.target),
                SECOND_KEY => frame(&self.second_target),
                WEB_KEY => Some(
                    match own & (AS_APPLET | AS_VIEW) {
                        0 => ON_WEB,
                        AS_APPLET => APPLET,
                        _ => LIKE_VIEW,
                    }
                    .to_owned(),
                ),
                LINES_KEY if own & HAS_LINES != 0 => Some(word(&self.details, LINES).to_string()),
                _ => None,
            };
        }
        let tail = self.tail()?;
        if let Some(i) = TEXTS.iter().position(|t| t.0 == key) {
            return some(decode_lmbcs(&tail.texts[i]));
        }
        if let Some((i, repeat)) = Self::image_place(key) {
            if tail.images[i].is_empty() {
                return None;
            }
            let repeat = word(&self.details, repeat);
            let name = REPEATS.iter().find(|r| r.1 == repeat);
            let name = name.map_or_else(|| repeat.to_string(), |r| r.0.to_owned());
            let image = image_text(&tail.images[i]);
            return Some(match repeat {
                0 => image,
                _ => format!("{image}, {name}"),
            });
        }
        let color = Self::fill_place(key).or_else(|| Self::color_place(key));
        if let Some(at) = color {
            return self.fill(at);
        }
        if let Some((places, bit)) = Self::entry_place(key) {
            return Some(self.place(places, bit));
        }
        match key {
            OPENED_KEY => {
                let bits = own & OPENED_BITS;
                // The first one that is found is what Notes does.
                let known = OPENED.iter().find(|o| bits & o.1 != 0);
                known.map(|o| o.0.to_owned())
            }
            TITLE_KEY => {
                let style = word(&self.details, TITLE_STYLE);
                let known = TITLES.iter().find(|t| t.1 == style);
                Some(known.map_or_else(|| style.to_string(), |t| t.0.to_owned()))
            }
            TWISTIE_KEY if !self.twistie.is_empty() => Some(image_text(&self.twistie)),
            COLUMN_KEY => Some(word(&self.details, COLUMN_WIDTH))
                .filter(|n| *n != 0)
                .map(twips_text),
            WEB_KEY => Some(
                if own & WITH_APPLET != 0 {
                    APPLET
                } else {
                    ON_WEB
                }
                .to_owned(),
            ),
            _ => None,
        }
    }

    /// Change one of the lines below an element. An empty value is the usual one. `face`
    /// returns the number of a typeface.
    pub fn set(
        &mut self,
        key: &str,
        value: &str,
        face: &mut dyn FnMut(&FontStyle) -> Result<u8, String>,
    ) -> Result<(), String> {
        let new = encode_lmbcs(value);
        size_of(&new)?;
        if key == ELEMENT_KEY {
            return self.set_element(value);
        }
        if key == BORDER_KEY {
            let mut look = TableLook {
                frame: self.border.clone(),
                ..TableLook::default()
            };
            look.set("frame", value)?;
            self.border = look.frame;
            return Ok(());
        }
        if self.kind.is_control() {
            return controls::set(self, key, value, face);
        }
        let mut own = flags(&self.details, 0);
        let mut bit = |bit: u32, is_set: bool| {
            own = if is_set { own | bit } else { own & !bit };
        };
        let record = |head: usize| match new.is_empty() {
            true => Ok(Vec::new()),
            false => text_record(&new, head),
        };
        let one_of = |names: &[&str]| {
            let names = names.join(", ");
            format!("'{value}' is not possible for '{key}'; possible are {names}")
        };
        if self.kind == EmbeddedKind::View {
            match key {
                NAME_KEY => {
                    self.name = record(26)?;
                    bit(HAS_NAME, !new.is_empty());
                    put(&mut self.details, NAME_SIZE, size_of(&new)?);
                }
                TARGET_KEY => self.target = record(8)?,
                SECOND_KEY => self.second_target = record(8)?,
                WEB_KEY => {
                    let bits = match value {
                        "" | ON_WEB => 0,
                        APPLET => AS_APPLET,
                        LIKE_VIEW => AS_VIEW,
                        _ => return Err(one_of(&[ON_WEB, APPLET, LIKE_VIEW])),
                    };
                    bit(AS_APPLET | AS_VIEW, false);
                    bit(bits, true);
                }
                LINES_KEY => {
                    let lines = match value {
                        "" => 0,
                        value => (value.parse().ok().filter(|n| *n > 0))
                            .ok_or_else(|| format!("'{value}' is no number of lines"))?,
                    };
                    put(&mut self.details, LINES, lines);
                    bit(HAS_LINES, lines != 0);
                }
                _ => return Err(format!("'{key}' is not possible for a view")),
            }
            put_flags(&mut self.details, 0, own);
            return Ok(());
        }
        let unknown = "this outline is stored in an unknown way";
        let mut tail = self.tail().ok_or(unknown)?;
        let usual = Self::new(self.kind);
        if let Some(i) = TEXTS.iter().position(|t| t.0 == key) {
            bit(TEXTS[i].1, !new.is_empty());
            tail.texts[i] = new;
            put_flags(&mut self.details, 0, own);
            return self.set_tail(&tail);
        }
        if let Some((i, repeat)) = Self::image_place(key) {
            let mut kind = 0;
            if value.is_empty() {
                tail.images[i].clear();
            } else {
                let formula = value.strip_prefix(BY_FORMULA);
                let formula = formula.filter(|_| link_formulas(&tail.images[i])[0].is_some());
                let words = match formula {
                    Some(words) => words.trim_start_matches(',').trim(),
                    None => {
                        let (name, words) = take_name(value).ok_or_else(|| no_image(value))?;
                        tail.images[i] = image_link(name)?;
                        words
                    }
                };
                let known = REPEATS.iter().find(|r| r.0 == words || words.is_empty());
                let known = known.ok_or_else(|| {
                    let names = REPEATS.map(|r| r.0).join(", ");
                    format!("'{words}' is not possible for an image; possible are {names}")
                })?;
                kind = known.1;
            }
            put(&mut self.details, repeat, kind);
            return self.set_tail(&tail);
        }
        if let Some(level) = LEVELS.iter().find(|l| l.font == key) {
            let font = match value {
                "" => FontStyle::read(USUAL_FONT, &HashMap::new()),
                value => FontStyle::parse(value)?,
            };
            let number = font.color.map_or(0, |rgb| color_number(rgb).0);
            let color = font.color.map_or(Fill::System, Fill::Color);
            let bytes = [face(&font)?, font.attributes, number, font.size];
            self.placeholder[level.font_at..level.font_at + 4].copy_from_slice(&bytes);
            let at = level.colors[0].1;
            self.details[at..at + 6].copy_from_slice(&color.bytes());
            return Ok(());
        }
        let color = Self::fill_place(key).or_else(|| Self::color_place(key));
        if let Some(at) = color {
            let bytes = match value {
                "" => <[u8; 6]>::try_from(&usual.details[at..at + 6]).unwrap_or(BLACK),
                "none" if Self::fill_place(key).is_some() => NOTHING,
                value => Fill::parse(value)?.bytes(),
            };
            self.details[at..at + 6].copy_from_slice(&bytes);
            return Ok(());
        }
        if let Some((places, bit)) = Self::entry_place(key) {
            return match value {
                "" => self.set_place(&usual.place(places, bit), places, bit),
                value => self.set_place(value, places, bit),
            };
        }
        match key {
            OPENED_KEY => {
                let known = OPENED.iter().find(|o| o.0 == value || value.is_empty());
                let known = known.ok_or_else(|| one_of(&OPENED.map(|o| o.0)))?;
                bit(OPENED_BITS, false);
                bit(known.1, true);
            }
            TITLE_KEY => {
                let known = TITLES.iter().find(|t| t.0 == value || value.is_empty());
                let known = known.ok_or_else(|| one_of(&TITLES.map(|t| t.0)))?;
                put(&mut self.details, TITLE_STYLE, known.1);
            }
            TWISTIE_KEY => {
                self.twistie = match value {
                    "" => Vec::new(),
                    value => {
                        let name = take_name(value).filter(|n| n.1.is_empty());
                        image_link(name.ok_or_else(|| no_image(value))?.0)?
                    }
                };
                bit(HAS_TWISTIE_IMAGE, !value.is_empty());
            }
            COLUMN_KEY => {
                let width = match value {
                    "" => 0,
                    value => cm(value).ok_or_else(|| {
                        format!("'{value}' is no width; one such as '3cm' is expected")
                    })?,
                };
                put(&mut self.details, COLUMN_WIDTH, width);
            }
            WEB_KEY => match value {
                "" | ON_WEB => bit(WITH_APPLET, false),
                APPLET => bit(WITH_APPLET, true),
                _ => return Err(one_of(&[ON_WEB, APPLET])),
            },
            _ => return Err(format!("'{key}' is not possible for an outline")),
        }
        put_flags(&mut self.details, 0, own);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(look: &mut EmbeddedLook, key: &str, value: &str) -> Result<(), String> {
        look.set(key, value, &mut |f| Ok(f.known_face().unwrap_or(5)))
    }

    #[test]
    fn sizes_keep_what_the_words_do_not_show() {
        // As the import of DXL makes it.
        let mut outline = EmbeddedLook::new(EmbeddedKind::Outline);
        put(&mut outline.placeholder, WIDTH, 2880);
        assert_eq!(outline.words(), "2880% wide, 2.54cm high");
        outline.set_words("2880% wide, 5cm high, flat").unwrap();
        assert_eq!(outline.words(), "2880% wide, 5cm high, flat");
        assert!(outline.set_words("2881% wide").is_err());
        // Older versions have another bit for the width of the window.
        let mut view = EmbeddedLook::new(EmbeddedKind::View);
        put_flags(&mut view.placeholder, FLAGS, 0x44A9);
        put(&mut view.placeholder, WIDTH, 100);
        assert_eq!(view.words(), "100% wide, as high as the window");
        view.set_words("100% wide, as high as the window, transparent")
            .unwrap();
        assert_eq!(view.placeholder_flags(), 0x44A9);
        view.set_words("").unwrap();
        assert_eq!(view.placeholder_flags() & !0x400, 0x4008);
        assert_eq!(view.words(), "8.89cm wide, 5.08cm high");
    }

    #[test]
    fn all_lines_can_be_set_and_reset() {
        for kind in [EmbeddedKind::View, EmbeddedKind::Outline] {
            let mut usual = EmbeddedLook::new(kind);
            usual.set_element("X").unwrap();
            for key in kind.keys() {
                let values: &[&str] = match key {
                    ELEMENT_KEY => continue,
                    WEB_KEY => &[APPLET],
                    LINES_KEY => &["20"],
                    OPENED_KEY => &["all", "first level", "none"],
                    TITLE_KEY => &["simple", "hierarchical"],
                    TWISTIE_KEY => &["\"a.gif\""],
                    COLUMN_KEY => &["3cm"],
                    BORDER_KEY => &["solid 1px"],
                    k if k.ends_with("background image") => &["\"a\"", "\"ab\", tiled"],
                    k if k.ends_with(" image") => &["right, 1cm from the left"],
                    k if k.ends_with(" entry") => &["1cm high, 2cm from the top"],
                    k if k.ends_with(" label") && k != TEXTS[0].0 => &["bottom"],
                    k if k.ends_with(" font") => &["Arial 12, bold, #123456"],
                    k if k.contains("under") || k.contains("selected") => &["red"],
                    k if k.ends_with("background") => &["system color", "#010203"],
                    _ => &["Größe"],
                };
                for value in values {
                    let mut look = usual.clone();
                    set(&mut look, key, value).unwrap();
                    assert!(look.is_complete());
                    let faces = HashMap::from([(5, "Arial".to_owned())]);
                    let element = DesignEmbedded {
                        piece: format!("{}: X", kind.text()),
                        fonts: look.fonts(&faces),
                        look: look.clone(),
                    };
                    let mut lines = element.lines();
                    lines.retain(|l| l.0 != ELEMENT_KEY);
                    assert_eq!(lines, [(key, (*value).to_owned())]);
                    set(&mut look, key, "").unwrap();
                    let mut same = usual.clone();
                    // An empty border is one without lines.
                    same.border.clone_from(&look.border);
                    assert_eq!(look, same, "{key}");
                }
            }
        }
    }
}

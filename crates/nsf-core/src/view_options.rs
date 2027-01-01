//! The look and behavior of views and folders: what Designer has in the
//! properties of a view.

use crate::color_by_number;
use crate::form_items::{frame_item, frame_text, NONE};
use crate::text_styles::{color_number, color_text, parse_color};
use crate::view_links::{computed_image_record, image_record, image_text};

/// All options with what they are if the text does not name them. The text always
/// has the marked ones.
const OPTIONS: [(&str, &str, bool); 41] = [
    (HIERARCHY, "no", true),
    ("background", "white", true),
    (IMAGE, NONE, false),
    (REPEAT, "once", false),
    ("alternate rows", "none", true),
    ("grid", "none", true),
    (HEADINGS, "beveled", true),
    ("heading background", "white", false),
    ("heading lines", "1", false),
    ("lines per row", "1", true),
    ("shrink rows", "no", false),
    ("row spacing", "1", false),
    ("extend last column", "no", false),
    ("unread marks", "none", true),
    ("unread rows", "black", false),
    ("totals", "black", false),
    ("selection margin", "yes", false),
    ("margin", "0px", false),
    ("margin background", "white", false),
    ("margin border", "yes", false),
    ("space below headings", "0px", false),
    ("collapsed", "no", false),
    (FRAME, NONE, false),
    ("opens at", "last position", false),
    ("on refresh", "show indicator", false),
    ("evaluate actions", "no", false),
    ("new documents", "no", false),
    ("customizations", "yes", false),
    ("view switcher", "no", false),
    ("navigator", "no", false),
    ("colored icons", "no", false),
    (DEFAULT, "no", false),
    ("show in menu", "no", false),
    ("default design", "no", false),
    ("public access", "no", false),
    ("empty categories", "yes", false),
    ("unique keys", "no", false),
    ("index refresh", "after first use", false),
    ("index discard", "after 45 days", false),
    ("restricted initial build", "no", false),
    ("log updates", "no", false),
];
const HEADINGS: &str = "headings";
const IMAGE: &str = "background image";
/// This only means something if the background has an image.
const REPEAT: &str = "background repeat";
const REPEAT_NAMES: [(&str, u8); 6] = [
    ("once", 1),
    ("vertically", 2),
    ("horizontally", 3),
    ("tiled", 4),
    ("size to fit", 5),
    ("centered", 6),
];
const REPEAT_AT: usize = 6;
const HAS_IMAGE: (usize, u8) = (3, 0x02);
const FRAME: &str = "open in frame";
const DEFAULT: &str = "default view";
/// In `$Flags`.
const CALENDAR: char = 'c';
const HIERARCHY: &str = "responses in a hierarchy";

/// The three parts of `$ViewFormat` about the whole view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Head,
    View,
    More,
}
use Part::{Head, More, View};

/// Options that are a bit, and whether the bit means "no".
const SWITCHES: [(&str, Part, usize, u8, bool); 12] = [
    (HIERARCHY, Head, 6, 0x02, true),
    ("collapsed", Head, 6, 0x01, false),
    ("selection margin", Head, 7, 0x02, true),
    ("shrink rows", Head, 7, 0x08, false),
    ("extend last column", Head, 7, 0x40, false),
    ("colored icons", Head, 8, 0x02, false),
    ("customizations", More, 2, 0x10, true),
    ("evaluate actions", More, 2, 0x20, false),
    ("margin border", More, 2, 0x40, true),
    ("new documents", More, 3, 0x01, false),
    ("view switcher", More, 3, 0x08, false),
    ("navigator", More, 3, 0x10, false),
];
/// Options with some values, and the bits that they share.
type Choice = (&'static str, Part, usize, u8, &'static [(&'static str, u8)]);
const CHOICES: [Choice; 4] = [
    (
        "opens at",
        Head,
        6,
        0x60,
        &[("last position", 0), ("top", 0x20), ("bottom", 0x40)],
    ),
    (
        "unread marks",
        Head,
        6,
        0x14,
        &[("none", 0), ("standard", 0x04), ("documents only", 0x10)],
    ),
    (
        "on refresh",
        Head,
        7,
        0x30,
        &[
            ("show indicator", 0),
            ("refresh from top", 0x10),
            ("refresh from bottom", 0x20),
            ("refresh", 0x30),
        ],
    ),
    (
        "row spacing",
        View,
        25,
        0xFF,
        &[("1", 0), ("1.25", 1), ("1.5", 2), ("1.75", 3), ("2", 4)],
    ),
];
/// Colors: where the exact one is, and where the number that older versions know.
const COLORS: [(&str, usize, Option<usize>); 7] = [
    ("background", 6, Some(26)),
    (ALTERNATE, 12, Some(20)),
    (GRID, 18, None),
    ("margin background", 32, None),
    ("heading background", 38, None),
    (UNREAD, 46, Some(12)),
    ("totals", 52, Some(16)),
];
const ALTERNATE: &str = "alternate rows";
const GRID: &str = "grid";
const UNREAD: &str = "unread rows";
/// The exact color counts, and there is no color.
const IS_EXACT: u8 = 1;
const NO_COLOR: u8 = 4;
/// In the head: alternate rows have a color of their own.
const ALTERNATES: (usize, u8) = (6, 0x80);
const GRIDS: [(&str, u8); 5] = [
    ("none", 0),
    ("solid", 1),
    ("dashed", 2),
    ("dotted", 4),
    ("dashed and dotted", 8),
];
const BOLD: (usize, u8) = (2, 0x80);
/// Headings are none, simple or flat; without a bit, they are beveled.
const NO_HEADINGS: (usize, u8) = (7, 0x01);
const SIMPLE_HEADINGS: (usize, u8) = (7, 0x04);
const FLAT_HEADINGS: (usize, u8) = (8, 0x01);
const ROW_LINES: usize = 24;
const HEADING_LINES: usize = 28;
/// Top, right, bottom and left.
const MARGINS: [usize; 4] = [24, 28, 30, 26];
const BELOW_HEADINGS: usize = 44;
/// The numbers that Notes 3 has for the first 16 colors.
const OLD_BACKGROUND: usize = 2;
const OLD_NUMBERS: [u8; 16] = [0, 1, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 2, 1];

const HEAD_SIZE: usize = 10;
const VIEW_SIZE: usize = 38;
const MORE_SIZE: usize = 66;
/// The most hours or days, and the most pixels.
const MOST: u32 = 9999;
const UNKNOWN: &str = ViewOptions::UNKNOWN;
const OLD_VERSION: &str = "an old version of Notes made this view, which has no place for this; \
                           save it in Designer first";

/// The look and behavior of a view or folder, as Notes stores them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewOptions {
    /// The three parts of `$ViewFormat` about the whole view: its start, what is
    /// behind the texts of the columns, and what is behind the data of the columns.
    /// Views of old versions lack the last one, or both.
    pub head: Vec<u8>,
    pub view: Vec<u8>,
    pub more: Vec<u8>,
    /// What is behind the formulas that hide the columns, and the record with the image in
    /// the background.
    pub even_more: Vec<u8>,
    pub image: Vec<u8>,
    /// The item `$FrameInfo`.
    pub frame: Vec<String>,
    /// The items `$Index` and `$Flags`.
    pub index: String,
    pub flags: String,
    pub unique_keys: bool,
    pub logs_updates: bool,
    pub public_access: bool,
    /// Whether Notes opens the database with this one. The database knows it, not the
    /// view: see [`crate::Database::is_default`].
    pub is_default: bool,
}

pub(crate) fn yes_or_no(value: bool) -> String {
    if value { "yes" } else { "no" }.to_owned()
}

pub(crate) fn is_yes(value: &str) -> Result<bool, String> {
    match value {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err("this is either yes or no".into()),
    }
}

/// The name of an option, if there is one with this name.
fn find(name: &str) -> Option<&'static (&'static str, &'static str, bool)> {
    OPTIONS.iter().find(|o| o.0 == name)
}

pub(crate) fn one_of<'a>(names: impl Iterator<Item = &'a str>) -> String {
    format!("this is one of: {}", names.collect::<Vec<_>>().join(", "))
}

impl ViewOptions {
    /// What the text shows for values that no version of Notes is known to write.
    pub const UNKNOWN: &'static str = "unknown";
    /// Tells whether this is the default view of the database.
    pub const DEFAULT: &'static str = DEFAULT;
    /// The image in the background. Its value can be a formula, whose lines are behind an
    /// empty one: see [`ViewOptions::set_image_formula`].
    pub const IMAGE: &'static str = IMAGE;

    /// The names of all options with their values if nothing else is given.
    pub fn defaults() -> impl Iterator<Item = (&'static str, &'static str)> {
        OPTIONS.iter().map(|o| (o.0, o.1))
    }

    /// One line for each option that is different from the usual, and for the most
    /// important ones.
    pub fn text(&self) -> String {
        let is_calendar = self.is_calendar();
        let lines = OPTIONS.iter().filter(|o| o.0 != HEADINGS || !is_calendar);
        let lines = lines.filter_map(|(name, usual, always)| {
            let value = self.get(name)?;
            (*always || value != *usual).then(|| with_formula(name, &value))
        });
        lines.collect()
    }

    /// Let a compiled formula give the name of the image in the background.
    pub fn set_image_formula(&mut self, formula: &[u8]) -> Result<(), String> {
        self.put_image(computed_image_record(formula)?)
    }

    fn put_image(&mut self, image: Vec<u8>) -> Result<(), String> {
        let (at, bit) = HAS_IMAGE;
        let is_old = self.even_more.len() <= REPEAT_AT + 1;
        self.put(More, at, bit, if image.is_empty() { 0 } else { bit })?;
        if is_old {
            return Err(OLD_VERSION.into());
        }
        // Views without an image can have any number.
        if image.is_empty() || self.image.is_empty() {
            self.even_more[REPEAT_AT..REPEAT_AT + 2].copy_from_slice(&[1, 0]);
        }
        self.image = image;
        Ok(())
    }

    /// Does the view show its documents in a calendar? See [`crate::Calendar`].
    pub fn is_calendar(&self) -> bool {
        self.flags.contains(CALENDAR)
    }

    pub fn set_calendar(&mut self, on: bool) {
        if on != self.is_calendar() {
            self.set_flag(CALENDAR, on);
        }
    }

    /// The bytes that tell which headings a calendar has.
    pub fn calendar_headings(&self) -> [u8; 2] {
        [7, 8].map(|at| self.byte(Head, at).unwrap_or(0))
    }

    pub fn set_calendar_headings(&mut self, headings: [u8; 2]) {
        if let Some(bytes) = self.head.get_mut(7..9) {
            bytes.copy_from_slice(&headings);
        }
    }

    fn part(&self, part: Part) -> Option<&Vec<u8>> {
        let (bytes, size) = match part {
            Head => (&self.head, HEAD_SIZE),
            View => (&self.view, VIEW_SIZE),
            More => (&self.more, MORE_SIZE),
        };
        (bytes.len() >= size).then_some(bytes)
    }

    fn byte(&self, part: Part, at: usize) -> Option<u8> {
        self.part(part)?.get(at).copied()
    }

    fn put(&mut self, part: Part, at: usize, mask: u8, value: u8) -> Result<(), String> {
        if self.part(part).is_none() {
            return Err(OLD_VERSION.into());
        }
        let bytes = match part {
            Head => &mut self.head,
            View => &mut self.view,
            More => &mut self.more,
        };
        bytes[at] = bytes[at] & !mask | value & mask;
        Ok(())
    }

    /// The value of an option, as the text shows it. `None` if there is no option
    /// with this name.
    pub fn get(&self, name: &str) -> Option<String> {
        let (_, usual, _) = find(name)?;
        Some(self.stored(name).unwrap_or_else(|| (*usual).to_owned()))
    }

    /// `None` if the view has no place for it.
    fn stored(&self, name: &str) -> Option<String> {
        if let Some((_, part, at, bit, inverted)) = SWITCHES.iter().find(|s| s.0 == name) {
            let is_set = self.byte(*part, *at)? & bit != 0;
            return Some(yes_or_no(is_set != *inverted));
        }
        if let Some((_, part, at, mask, values)) = CHOICES.iter().find(|c| c.0 == name) {
            return Some(value_name(values, self.byte(*part, *at)? & mask));
        }
        let has = |place: (usize, u8)| Some(self.byte(Head, place.0)? & place.1 != 0);
        Some(match name {
            ALTERNATE if !has(ALTERNATES)? => "none".into(),
            GRID => {
                let style = value_name(&GRIDS, self.byte(More, BOLD.0)? & 0x0F);
                match &style[..] {
                    "none" | UNKNOWN => style,
                    _ => format!("{style}, {}", self.color(name)?),
                }
            }
            UNREAD => {
                let is_transparent = self
                    .byte(More, 46)
                    .is_some_and(|flags| flags & NO_COLOR != 0);
                let color = match is_transparent {
                    true => "transparent".into(),
                    false => self.color(name)?,
                };
                let is_bold = self.byte(More, BOLD.0).is_some_and(|b| b & BOLD.1 != 0);
                color + if is_bold { ", bold" } else { "" }
            }
            _ if COLORS.iter().any(|c| c.0 == name) => self.color(name)?,
            "headings" if has(NO_HEADINGS)? => "none".into(),
            "headings" if has(FLAT_HEADINGS)? => "flat".into(),
            "headings" if has(SIMPLE_HEADINGS)? => "simple".into(),
            "headings" => "beveled".into(),
            IMAGE if self.image.is_empty() => return None,
            IMAGE => image_text(&self.image),
            REPEAT if self.image.is_empty() => return None,
            REPEAT => match self.even_more.get(REPEAT_AT..REPEAT_AT + 2)? {
                [repeat, 0] => value_name(&REPEAT_NAMES, *repeat),
                _ => UNKNOWN.to_owned(),
            },
            FRAME if self.frame.is_empty() => return None,
            FRAME => frame_text(&self.frame),
            "lines per row" => self.byte(View, ROW_LINES)?.max(1).to_string(),
            "heading lines" => self.byte(View, HEADING_LINES)?.max(1).to_string(),
            "margin" => {
                let mut sizes = Vec::new();
                for at in MARGINS {
                    sizes.push(self.pixels(at)?);
                }
                // As in CSS: what is missing at the end is like the opposite side.
                for (last, same) in [(3, 1), (2, 0), (1, 0)] {
                    if sizes.len() == last + 1 && sizes[last] == sizes[same] {
                        sizes.pop();
                    }
                }
                let sizes = sizes.iter().map(|s| format!("{s}px"));
                sizes.collect::<Vec<_>>().join(" ")
            }
            "space below headings" => format!("{}px", self.pixels(BELOW_HEADINGS)?),
            DEFAULT => yes_or_no(self.is_default),
            "show in menu" => yes_or_no(!self.flags.contains('Y')),
            "default design" => yes_or_no(self.flags.contains('d')),
            "public access" => yes_or_no(self.public_access),
            "unique keys" => yes_or_no(self.unique_keys),
            "log updates" => yes_or_no(self.logs_updates),
            "empty categories" => yes_or_no(self.index_option("C").is_none()),
            "restricted initial build" => yes_or_no(self.index_option("B").is_some()),
            "index refresh" => match self.index_option("OMR") {
                None => "after first use".into(),
                Some(('O', _)) => "automatic".into(),
                Some(('M', _)) => "manual".into(),
                Some((_, hours)) => format!("every {} hours", hours?),
            },
            "index discard" => match self.index_option("TP") {
                None => "after 45 days".into(),
                Some(('T', _)) => "after each use".into(),
                Some((_, hours)) => match hours? {
                    hours if hours % 24 == 0 => format!("after {} days", hours / 24),
                    hours => format!("after {hours} hours"),
                },
            },
            _ => return None,
        })
    }

    fn pixels(&self, at: usize) -> Option<u16> {
        let bytes = self.part(More)?.get(at..at + 2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn color(&self, name: &str) -> Option<String> {
        let (_, at, number) = COLORS.iter().find(|c| c.0 == name)?;
        let exact = self.part(More).map(|m| &m[*at..*at + 5]);
        let color = match exact.filter(|c| c[0] & IS_EXACT != 0) {
            Some(color) => [color[2], color[3], color[4]],
            None => color_by_number(self.byte(View, (*number)?)?.into())?,
        };
        Some(color_text(Some(color)))
    }

    /// The first of these letters in `$Index`, with its number.
    fn index_option(&self, letters: &str) -> Option<(char, Option<u32>)> {
        self.index.split('/').find_map(|option| {
            let (letter, number) = option.trim().split_once('=').unwrap_or((option.trim(), ""));
            let letter = letter.trim().chars().next()?.to_ascii_uppercase();
            letters
                .contains(letter)
                .then(|| (letter, number.trim().parse().ok()))
        })
    }

    /// Replace the options with these letters. Notes writes them in a certain order.
    fn set_index_option(&mut self, letters: &str, option: Option<String>) {
        const ORDER: &str = "LTPROMBC";
        let letter = |option: &str| option.chars().next().unwrap_or(' ').to_ascii_uppercase();
        let old = self.index.split('/').map(|o| o.trim().to_owned());
        let old = old.filter(|o| !o.is_empty() && !letters.contains(letter(o)));
        let mut all: Vec<String> = old.chain(option).collect();
        all.sort_by_key(|o| ORDER.find(letter(o)).unwrap_or(ORDER.len()));
        self.index = all.iter().map(|o| format!("/{o}")).collect();
    }

    fn set_flag(&mut self, flag: char, on: bool) {
        self.flags.retain(|f| f != flag);
        if on {
            self.flags.insert(0, flag);
        }
    }

    /// Give an option another value. What already means the same stays as it is.
    ///
    /// Returns what is wrong if there is no such option or value, or if the view has
    /// the layout of an old version that has no place for it.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let before = self.clone();
        let result = self.change(name, value.trim());
        if result.is_err() || self.get(name) == before.get(name) {
            *self = before;
        }
        result
    }

    fn change(&mut self, name: &str, value: &str) -> Result<(), String> {
        if find(name).is_none() {
            return Err(format!("'{name}' is no option of a view"));
        }
        if self.get(name).is_some_and(|present| present == value) {
            return Ok(());
        }
        if name == HEADINGS && self.is_calendar() {
            return Err("a calendar has them in a section of its own".into());
        }
        if let Some((_, part, at, bit, inverted)) = SWITCHES.iter().find(|s| s.0 == name) {
            let on = is_yes(value)? != *inverted;
            return self.put(*part, *at, *bit, if on { *bit } else { 0 });
        }
        if let Some((_, part, at, mask, values)) = CHOICES.iter().find(|c| c.0 == name) {
            return self.put(*part, *at, *mask, value_of(values, value)?);
        }
        let switch = |on: bool, bit: u8| if on { bit } else { 0 };
        match name {
            ALTERNATE => {
                let is_none = value == "none";
                if is_none {
                    self.put(More, 12, NO_COLOR, NO_COLOR)?;
                } else {
                    self.set_color(name, value)?;
                }
                let (at, bit) = ALTERNATES;
                self.put(Head, at, bit, switch(!is_none, bit))?;
            }
            GRID => {
                let (style, color) = match value.split_once(',') {
                    Some((style, color)) => (style.trim_end(), Some(color.trim())),
                    None => (value, None),
                };
                let style = value_of(&GRIDS, style)?;
                match color {
                    Some(_) if style == 0 => return Err("no grid has no color".into()),
                    Some(color) => self.set_color(name, color)?,
                    None => {}
                }
                self.put(More, BOLD.0, 0x0F, style)?;
            }
            UNREAD => {
                let (color, is_bold) = match value.split_once(',') {
                    Some((color, more)) if more.trim() == "bold" => (color.trim_end(), true),
                    Some(_) => return Err("only 'bold' can follow the color".into()),
                    None => (value, false),
                };
                match color {
                    "transparent" => self.put(More, 46, NO_COLOR, NO_COLOR)?,
                    color => self.set_color(name, color)?,
                }
                self.put(More, BOLD.0, BOLD.1, switch(is_bold, BOLD.1))?;
            }
            _ if COLORS.iter().any(|c| c.0 == name) => self.set_color(name, value)?,
            "headings" => {
                let kinds = ["beveled", "simple", "flat", "none"];
                if !kinds.contains(&value) {
                    return Err(one_of(kinds.into_iter()));
                }
                let bits = [
                    ("none", NO_HEADINGS),
                    ("simple", SIMPLE_HEADINGS),
                    ("flat", FLAT_HEADINGS),
                ];
                for (kind, (at, bit)) in bits {
                    self.put(Head, at, bit, switch(kind == value, bit))?;
                }
            }
            IMAGE => self.put_image(image_record(value)?)?,
            REPEAT if self.image.is_empty() => {
                return Err(format!(
                    "there is no image in the background; add one with '{IMAGE}'"
                ));
            }
            REPEAT => {
                let repeat = value_of(&REPEAT_NAMES, value)?;
                let place = self.even_more.get_mut(REPEAT_AT..REPEAT_AT + 2);
                place.ok_or(OLD_VERSION)?.copy_from_slice(&[repeat, 0]);
            }
            FRAME => self.frame = frame_item(value)?,
            "lines per row" => self.put(View, ROW_LINES, 0xFF, count(value, 9)?)?,
            "heading lines" => self.put(View, HEADING_LINES, 0xFF, count(value, 5)?)?,
            "margin" => {
                let sizes = value.split_whitespace().map(pixels);
                let sizes = sizes.collect::<Result<Vec<_>, _>>()?;
                let [top, right, bottom, left] = match sizes[..] {
                    [all] => [all; 4],
                    [top, right] => [top, right, top, right],
                    [top, right, bottom] => [top, right, bottom, right],
                    [top, right, bottom, left] => [top, right, bottom, left],
                    _ => {
                        let detail = "this is one size for all sides, or those of the top, the \
                                      right, the bottom and the left, as in 0px 0px 1px 2px";
                        return Err(detail.into());
                    }
                };
                for (at, size) in MARGINS.into_iter().zip([top, right, bottom, left]) {
                    self.put_pixels(at, size)?;
                }
            }
            "space below headings" => self.put_pixels(BELOW_HEADINGS, pixels(value)?)?,
            DEFAULT => self.is_default = is_yes(value)?,
            "show in menu" => {
                let hidden = !is_yes(value)?;
                self.set_flag('Y', hidden);
            }
            "default design" => self.set_flag('d', is_yes(value)?),
            "public access" => self.public_access = is_yes(value)?,
            "unique keys" => self.unique_keys = is_yes(value)?,
            "log updates" => self.logs_updates = is_yes(value)?,
            "empty categories" => {
                let hidden = !is_yes(value)?;
                self.set_index_option("C", hidden.then(|| "C".into()));
            }
            "restricted initial build" => {
                let on = is_yes(value)?;
                self.set_index_option("B", on.then(|| "B".into()));
            }
            "index refresh" => {
                let option = match value {
                    "after first use" => None,
                    "automatic" => Some("O".into()),
                    "manual" => Some("M".into()),
                    _ => match value.strip_prefix("every ").and_then(hours) {
                        Some(hours) => Some(format!("R={hours}")),
                        None => {
                            let detail = "this is one of: after first use, automatic, manual, \
                                          every 12 hours";
                            return Err(detail.into());
                        }
                    },
                };
                self.set_index_option("OMR", option);
            }
            "index discard" => {
                let option = match value {
                    "after 45 days" => None,
                    "after each use" => Some("T".into()),
                    _ => match value.strip_prefix("after ").and_then(hours) {
                        Some(hours) => Some(format!("P={hours}")),
                        None => {
                            let detail = "this is one of: after each use, after 45 days, or \
                                          another number of days or hours";
                            return Err(detail.into());
                        }
                    },
                };
                self.set_index_option("TP", option);
            }
            _ => return Err(format!("'{name}' cannot be changed")),
        }
        Ok(())
    }

    fn put_pixels(&mut self, at: usize, size: u16) -> Result<(), String> {
        let [low, high] = size.to_le_bytes();
        self.put(More, at, 0xFF, low)?;
        self.put(More, at + 1, 0xFF, high)
    }

    fn set_color(&mut self, name: &str, value: &str) -> Result<(), String> {
        let no_color = || format!("'{value}' is no color; write one as #ffcc00, or a name as blue");
        let color = parse_color(value).flatten().ok_or_else(no_color)?;
        let place = COLORS.iter().find(|c| c.0 == name);
        let (_, at, number) = place.ok_or_else(no_color)?;
        for (i, byte) in [IS_EXACT, 0, color[0], color[1], color[2]]
            .into_iter()
            .enumerate()
        {
            self.put(More, at + i, 0xFF, byte)?;
        }
        if let Some(place) = number {
            self.put(View, *place, 0xFF, color_number(color).0)?;
            self.put(View, place + 1, 0xFF, 0)?;
        }
        if name == "background" {
            let nearest = (0..OLD_NUMBERS.len()).min_by_key(|n| {
                let own = color_by_number(*n as u16).unwrap_or_default();
                let parts = own.iter().zip(color);
                parts
                    .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
                    .sum::<u32>()
            });
            let old = OLD_NUMBERS[nearest.unwrap_or(0)];
            self.put(View, OLD_BACKGROUND, 0xFF, old)?;
        }
        Ok(())
    }
}

/// A line with a name and its value, which can be a formula: it begins with an empty line
/// and follows below.
pub(crate) fn with_formula(name: &str, value: &str) -> String {
    match value.strip_prefix('\n') {
        Some(formula) => {
            let lines = formula.lines().map(|line| format!("    {line}\n"));
            format!("{name}:\n{}", lines.collect::<String>())
        }
        None => format!("{name}: {value}\n"),
    }
}

pub(crate) fn value_name(values: &[(&str, u8)], stored: u8) -> String {
    let found = values.iter().find(|v| v.1 == stored);
    found.map_or(UNKNOWN, |v| v.0).to_owned()
}

pub(crate) fn value_of(values: &[(&str, u8)], name: &str) -> Result<u8, String> {
    let found = values.iter().find(|v| v.0 == name).map(|v| v.1);
    found.ok_or_else(|| one_of(values.iter().map(|v| v.0)))
}

fn count(value: &str, most: u8) -> Result<u8, String> {
    let number = value.parse().ok().filter(|n| (1..=most).contains(n));
    number.ok_or_else(|| format!("this is a number from 1 to {most}"))
}

fn pixels(value: &str) -> Result<u16, String> {
    let number = value.strip_suffix("px").unwrap_or(value).parse::<u16>();
    let number = number.ok().filter(|n| u32::from(*n) <= MOST);
    number.ok_or_else(|| format!("'{value}' is no size; write it as 2px"))
}

/// `3 days` or `1 hour`.
fn hours(value: &str) -> Option<u32> {
    let (number, unit) = value.split_once(' ')?;
    let factor = match unit {
        "hour" | "hours" => 1,
        "day" | "days" => 24,
        _ => return None,
    };
    let number = number
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=MOST).contains(n))?;
    Some(number * factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> ViewOptions {
        let mut options = ViewOptions {
            head: vec![0; HEAD_SIZE],
            view: vec![0; VIEW_SIZE],
            more: vec![0; MORE_SIZE],
            ..ViewOptions::default()
        };
        options.head[6] = 0x02;
        options
    }

    #[test]
    fn an_image_and_a_frame_are_set() {
        let mut options = plain();
        let lines = |options: &ViewOptions| {
            let text = options.text();
            let is_new =
                |l: &&str| l.contains("image") || l.contains("repeat") || l.contains("frame");
            text.lines()
                .filter(is_new)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        // Some views without an image have another number.
        options.even_more = vec![8, 0, 0, 0, 0, 0, 6, 0];
        assert_eq!(lines(&options), [""; 0]);
        assert!(options.set(REPEAT, "tiled").is_err());
        options.set(IMAGE, "\"a.gif\"").unwrap();
        assert_eq!(lines(&options), ["background image: \"a.gif\""]);
        assert_eq!((options.more[3], options.even_more[6]), (0x02, 1));
        for (name, number) in REPEAT_NAMES {
            options.set(REPEAT, name).unwrap();
            assert_eq!(options.even_more[6], number);
            assert_eq!(options.get(REPEAT).unwrap(), name);
        }
        options.set(FRAME, "\"Top\" in \"Main\"").unwrap();
        assert_eq!(options.frame, ["Main", "Top"]);
        assert_eq!(lines(&options).len(), 3);
        options.set(IMAGE, "none").unwrap();
        options.set(FRAME, "none").unwrap();
        assert_eq!(lines(&options), [""; 0]);
        assert_eq!((options.more[3], options.even_more[6]), (0, 1));
        // Views of old versions have no place for it.
        options.even_more.clear();
        assert!(options.set(IMAGE, "\"a.gif\"").is_err());
        assert_eq!(options.more[3], 0);
    }

    #[test]
    fn options_have_the_places_that_notes_uses() {
        /// Name, value, and the bytes that Notes has for it: h, v and m are the parts.
        type Case = (&'static str, &'static str, &'static [(char, usize, u8)]);
        let cases: [Case; 24] = [
            (HIERARCHY, "yes", &[('h', 6, 0)]),
            ("collapsed", "yes", &[('h', 6, 0x03)]),
            ("unread marks", "standard", &[('h', 6, 0x06)]),
            ("unread marks", "documents only", &[('h', 6, 0x12)]),
            ("opens at", "top", &[('h', 6, 0x22)]),
            ("opens at", "bottom", &[('h', 6, 0x42)]),
            ("on refresh", "refresh", &[('h', 7, 0x30)]),
            ("selection margin", "no", &[('h', 7, 0x02)]),
            ("shrink rows", "yes", &[('h', 7, 0x08)]),
            ("extend last column", "yes", &[('h', 7, 0x40)]),
            ("headings", "none", &[('h', 7, 0x01)]),
            ("headings", "simple", &[('h', 7, 0x04)]),
            ("headings", "flat", &[('h', 8, 0x01)]),
            ("colored icons", "yes", &[('h', 8, 0x02)]),
            ("row spacing", "1.75", &[('v', 25, 3)]),
            ("lines per row", "9", &[('v', 24, 9)]),
            ("heading lines", "5", &[('v', 28, 5)]),
            ("customizations", "no", &[('m', 2, 0x10)]),
            ("evaluate actions", "yes", &[('m', 2, 0x20)]),
            ("margin border", "no", &[('m', 2, 0x40)]),
            ("new documents", "yes", &[('m', 3, 0x01)]),
            (
                "margin",
                "1px 2px 3px 4px",
                &[('m', 24, 1), ('m', 28, 2), ('m', 30, 3), ('m', 26, 4)],
            ),
            ("space below headings", "7px", &[('m', 44, 7)]),
            (
                "totals",
                "#123456",
                &[
                    ('m', 52, 1),
                    ('m', 54, 0x12),
                    ('m', 55, 0x34),
                    ('m', 56, 0x56),
                    ('v', 16, 0xE7),
                ],
            ),
        ];
        for (name, value, bytes) in cases {
            let mut options = plain();
            options.set(name, value).unwrap();
            let mut expected = plain();
            for (part, at, byte) in bytes {
                match part {
                    'h' => expected.head[*at] = *byte,
                    'v' => expected.view[*at] = *byte,
                    _ => expected.more[*at] = *byte,
                }
            }
            assert_eq!(options, expected, "{name}: {value}");
            assert_eq!(options.get(name).as_deref(), Some(value));
        }
    }

    #[test]
    fn colors_can_be_missing_or_old() {
        let mut options = plain();
        // Without an exact color, the number counts.
        options.view[12] = 2;
        assert_eq!(options.get(UNREAD).unwrap(), "red");
        options.set(UNREAD, "transparent, bold").unwrap();
        assert_eq!((options.more[46], options.more[2]), (NO_COLOR, 0x80));
        assert_eq!(options.get(UNREAD).unwrap(), "transparent, bold");
        options.set(UNREAD, "red").unwrap();
        assert_eq!(options.more[46..51], [1, 0, 0xFF, 0, 0]);
        assert_eq!(options.more[2], 0);

        options.set(ALTERNATE, "#f0f4fa").unwrap();
        assert_eq!((options.head[6], options.more[12]), (0x82, 1));
        assert_eq!(options.get(ALTERNATE).unwrap(), "#f0f4fa");
        options.set(ALTERNATE, "none").unwrap();
        assert_eq!((options.head[6], options.more[12]), (0x02, 5));
        assert_eq!(options.get(ALTERNATE).unwrap(), "none");

        options.set(GRID, "dotted, gray").unwrap();
        assert_eq!(options.get(GRID).unwrap(), "dotted, gray");
        options.set(GRID, "none").unwrap();
        // The color stays for the next one.
        options.set(GRID, "solid").unwrap();
        assert_eq!(options.get(GRID).unwrap(), "solid, gray");

        options.set("background", "red").unwrap();
        assert_eq!((options.view[2], options.view[26]), (9, 2));
    }

    #[test]
    fn items_have_options_too() {
        let mut options = plain();
        options.flags = "F3Y".into();
        options.index = "/C /X".into();
        for (name, value) in [
            ("index refresh", "every 5 hours"),
            ("index discard", "after 10 days"),
            ("restricted initial build", "yes"),
            ("show in menu", "yes"),
            ("default design", "yes"),
        ] {
            options.set(name, value).unwrap();
            assert_eq!(options.get(name).as_deref(), Some(value));
        }
        // What is not understood stays.
        assert_eq!(options.index, "/P=240/R=5/B/C/X");
        assert_eq!(options.flags, "dF3");
        options.set("index refresh", "manual").unwrap();
        options.set("index discard", "after 45 days").unwrap();
        options.set("empty categories", "yes").unwrap();
        assert_eq!(options.index, "/M/B/X");
        options.set("index discard", "after 30 hours").unwrap();
        assert_eq!(options.get("index discard").unwrap(), "after 30 hours");
    }

    #[test]
    fn the_text_has_what_is_unusual() {
        let mut options = plain();
        for (name, usual) in ViewOptions::defaults() {
            options.set(name, usual).unwrap();
        }
        let text = options.text();
        let usual = "responses in a hierarchy: no\nbackground: white\nalternate rows: none\n\
                     grid: none\nheadings: beveled\nlines per row: 1\nunread marks: none\n";
        assert_eq!(text, usual);
        options.set("margin", "2px").unwrap();
        assert_eq!(options.text(), format!("{usual}margin: 2px\n"));
        for (value, shown) in [
            ("1 2", "1px 2px"),
            ("1px 2px 1px 2px", "1px 2px"),
            ("0 0 1px", "0px 0px 1px"),
        ] {
            options.set("margin", value).unwrap();
            assert_eq!(options.get("margin").unwrap(), shown);
        }
    }

    #[test]
    fn values_that_stay_are_not_written() {
        let mut options = plain();
        options.view[24] = 0;
        options.view[12] = 2;
        let before = options.clone();
        options.set("lines per row", "1").unwrap();
        options.set(UNREAD, "#FF0000").unwrap();
        assert_eq!(options, before);
        options.head[6] |= 0x60;
        assert_eq!(options.get("opens at").unwrap(), UNKNOWN);
    }

    #[test]
    fn wrong_values_are_refused() {
        let mut options = plain();
        let before = options.clone();
        for (name, value) in [
            ("collapsed", "maybe"),
            ("background", "reddish"),
            ("background", "system color"),
            (GRID, "none, red"),
            (GRID, "solid, reddish"),
            (GRID, "wavy"),
            (UNREAD, "red, italic"),
            ("headings", "round"),
            ("lines per row", "0"),
            ("lines per row", "10"),
            ("heading lines", "6"),
            ("row spacing", "3"),
            ("margin", ""),
            ("margin", "1 2 3 4 5"),
            ("margin", "70000"),
            ("index refresh", "every 0 hours"),
            ("index discard", "after 3 weeks"),
            ("opens at", UNKNOWN),
            ("color", "red"),
        ] {
            assert!(options.set(name, value).is_err(), "{name}: {value}");
            assert_eq!(options, before, "{name}: {value}");
        }
        // Views of old versions have no place for some of them.
        options.more.clear();
        let error = options.set("margin", "1px").unwrap_err();
        assert!(error.contains("old version"), "{error}");
        assert_eq!(options.get("margin").unwrap(), "0px");
        options.set("collapsed", "yes").unwrap();
    }
}

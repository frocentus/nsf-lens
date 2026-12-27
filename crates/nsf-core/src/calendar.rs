//! What views have in addition if they show their documents in a calendar.

use std::collections::HashMap;

use crate::text_styles::{color_number, color_text, parse_color, FontStyle};
use crate::{color_by_number, ViewOptions};

/// All properties with what they are if the text does not name them. The text always
/// has the marked ones.
const OPTIONS: [(&str, &str, bool); 28] = [
    (FORMATS, ALL_FORMATS, true),
    (FIRST, LAST_USED, true),
    (HEADINGS, "tabs", true),
    (SLOTS, "8:00 to 18:00, 60 minutes", true),
    ("change time slots", "no", false),
    ("time slot icons", "no", false),
    ("group times", "no", false),
    ("mark conflicts", "no", false),
    ("month heading", "yes", false),
    ("today button", "yes", false),
    ("format button", "yes", false),
    ("day tab", "yes", false),
    ("week tab", "yes", false),
    ("month tab", "yes", false),
    ("meetings", "no", false),
    ("trash", "no", false),
    ("owner name", "yes", false),
    ("large numbers", "no", false),
    ("day separators", "light gray", true),
    ("today", "red", true),
    ("busy times", "light gray", true),
    ("day background", "white", true),
    ("other months background", "white", true),
    ("other months text", "gray", true),
    ("grid background", "white", true),
    ("work hours background", "white", true),
    ("to do background", "white", true),
    ("heading background", "white", true),
];
const FORMATS: &str = "formats";
const FIRST: &str = "first format";
const HEADINGS: &str = "headings";
const SLOTS: &str = "time slots";
const LAST_USED: &str = "last used";
const ALL_FORMATS: &str = "one day, two days, work week, one week, two weeks, one month, one year";

/// Offsets in `$CalendarFormat`, which has two parts.
const FORMAT_BITS: usize = 1;
const FONTS: [usize; 4] = [2, 6, 10, 102];
/// Notes takes these if it is told no others.
const USUAL_FONTS: [[u8; 4]; 4] = [[1, 0, 0, 9], [1, 0, 0, 9], [1, 1, 0, 10], [1, 0, 0, 9]];
/// The exact colors of the first three fonts.
const FONT_COLORS: [usize; 3] = [78, 84, 90];
const FLAGS: usize = 18;
const SLOT_TIMES: [usize; 3] = [22, 24, 26];
const MINOR_VERSION: usize = 40;
const FIRST_FORMAT: usize = 41;
const SIGNATURE: usize = 58;
const SIZE: usize = 118;

const FORMAT_NAMES: [(&str, u8); 7] = [
    ("one day", 0x20),
    ("two days", 0x01),
    ("work week", 0x40),
    ("one week", 0x02),
    ("two weeks", 0x04),
    ("one month", 0x08),
    ("one year", 0x10),
];
const HAS_SLOTS: u8 = 0x02;
/// Properties that are a bit of one of the two bytes, and whether it means "no".
const SWITCHES: [(&str, usize, u8, bool); 14] = [
    ("mark conflicts", 0, 0x01, false),
    ("time slot icons", 0, 0x04, false),
    ("group times", 0, 0x08, false),
    ("change time slots", 0, 0x10, false),
    ("month heading", 0, 0x20, true),
    ("today button", 0, 0x40, true),
    ("trash", 0, 0x80, false),
    ("meetings", 1, 0x01, false),
    ("format button", 1, 0x02, true),
    ("day tab", 1, 0x04, true),
    ("week tab", 1, 0x08, true),
    ("month tab", 1, 0x10, true),
    ("large numbers", 1, 0x20, false),
    ("owner name", 1, 0x40, true),
];

/// Where a color is stored.
#[derive(Clone, Copy)]
enum ColorAt {
    /// The exact one behind its flags, and perhaps the number for older versions.
    Flagged(usize, Option<usize>),
    /// Only the exact one, since this minor version of the format.
    Plain(usize, u8),
}
use ColorAt::{Flagged, Plain};
const COLORS: [(&str, ColorAt); 10] = [
    ("day separators", Flagged(28, Some(14))),
    ("today", Flagged(96, Some(16))),
    ("busy times", Flagged(34, Some(20))),
    ("day background", Flagged(60, None)),
    ("other months background", Flagged(66, None)),
    ("other months text", Flagged(72, None)),
    ("grid background", Plain(42, 3)),
    ("work hours background", Plain(46, 4)),
    ("to do background", Plain(50, 4)),
    ("heading background", Plain(54, 4)),
];
const IS_EXACT: u8 = 1;
const NEWEST_MINOR: u8 = 4;
/// Older formats have no work week.
const WORK_WEEK_SINCE: u8 = 2;
/// In the second byte with the flags of `$ViewFormat`, and in the third one.
const TABS: u8 = 0x04;
const NO_HEADINGS: u8 = 0x08;
const DAY_MINUTES: u16 = 24 * 60;

/// How a view shows its documents in a calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    /// The item `$CalendarFormat`.
    pub format: Vec<u8>,
    /// The two bytes of `$ViewFormat` that tell which headings the calendar has.
    pub headings: [u8; 2],
}

impl Default for Calendar {
    /// All properties have their usual values.
    fn default() -> Self {
        let mut out = Self {
            format: vec![0; SIZE],
            headings: [0; 2],
        };
        out.format[0] = 1;
        out.format[MINOR_VERSION] = NEWEST_MINOR;
        out.format[SIGNATURE..SIGNATURE + 2].copy_from_slice(&[0x23, 0x03]);
        for (at, font) in FONTS.into_iter().zip(USUAL_FONTS) {
            out.format[at..at + 4].copy_from_slice(&font);
        }
        for (name, usual) in Self::defaults() {
            // Also what an empty format means anyway.
            let result = out.change(name, usual);
            debug_assert!(result.is_ok(), "{name}: {usual}");
        }
        out
    }
}

impl Calendar {
    /// The names of the lines that say which font a part of the calendar has.
    pub const FONTS: [&'static str; 4] = [
        "day font",
        "time slot font",
        "heading font",
        "one week font",
    ];

    /// The names of all properties with their values if nothing else is given.
    pub fn defaults() -> impl Iterator<Item = (&'static str, &'static str)> {
        OPTIONS.iter().map(|o| (o.0, o.1))
    }

    /// Notes 4 and 5 stored less than this.
    pub fn is_complete(&self) -> bool {
        self.format.len() >= SIZE && self.format[SIGNATURE..SIGNATURE + 2] == [0x23, 0x03]
    }

    /// One line for each property that is different from the usual, and for the most
    /// important ones.
    pub fn text(&self) -> String {
        let lines = OPTIONS.iter().filter_map(|(name, usual, always)| {
            let value = self.get(name)?;
            (*always || value != *usual).then(|| format!("{name}: {value}\n"))
        });
        lines.collect()
    }

    fn byte(&self, at: usize) -> u8 {
        self.format.get(at).copied().unwrap_or(0)
    }

    fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.byte(at), self.byte(at + 1)])
    }

    fn put_word(&mut self, at: usize, value: u16) {
        self.format[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    /// The value of a property, as the text shows it. `None` if there is no property
    /// with this name.
    pub fn get(&self, name: &str) -> Option<String> {
        if let Some((_, at, bit, inverted)) = SWITCHES.iter().find(|s| s.0 == name) {
            let is_on = (self.byte(FLAGS + at) & bit != 0) != *inverted;
            return Some(if is_on { "yes" } else { "no" }.into());
        }
        if let Some((_, place)) = COLORS.iter().find(|c| c.0 == name) {
            return Some(match self.color(*place) {
                Some(color) => color_text(Some(color)),
                None => usual_of(name).into(),
            });
        }
        Some(match name {
            FORMATS => {
                let bits = self.byte(FORMAT_BITS);
                let has_work_week = self.byte(MINOR_VERSION) >= WORK_WEEK_SINCE;
                let names = FORMAT_NAMES.iter().filter(|(name, bit)| {
                    bits & bit != 0 && (*name != "work week" || has_work_week)
                });
                let names: Vec<_> = names.map(|f| f.0).collect();
                match names.is_empty() {
                    true => ViewOptions::UNKNOWN.into(),
                    false => names.join(", "),
                }
            }
            FIRST => match self.byte(FIRST_FORMAT) {
                0 => LAST_USED.into(),
                first => {
                    let known = FORMAT_NAMES.iter().find(|f| f.1 == first);
                    known.map_or(ViewOptions::UNKNOWN, |f| f.0).into()
                }
            },
            HEADINGS if self.headings[0] & TABS != 0 => "tabs".into(),
            HEADINGS if self.headings[1] & NO_HEADINGS != 0 => "none".into(),
            HEADINGS => "plain".into(),
            SLOTS if self.byte(FLAGS) & HAS_SLOTS == 0 => "none".into(),
            SLOTS => {
                let [start, end, duration] = SLOT_TIMES.map(|at| self.word(at));
                let time = |minutes: u16| format!("{}:{:02}", minutes / 60, minutes % 60);
                let text = format!("{} to {}, {duration} minutes", time(start), time(end));
                match parse_slots(&text) {
                    Some(_) => text,
                    None => ViewOptions::UNKNOWN.into(),
                }
            }
            _ => return None,
        })
    }

    /// `None` if the format is too old for this color.
    fn color(&self, place: ColorAt) -> Option<[u8; 3]> {
        let exact = |at: usize| self.format.get(at..at + 3)?.try_into().ok();
        match place {
            Flagged(at, _) if self.byte(at) & IS_EXACT != 0 => exact(at + 2),
            Flagged(_, number) => color_by_number(self.word(number?)),
            Plain(at, since) if self.byte(MINOR_VERSION) >= since => exact(at),
            Plain(..) => None,
        }
    }

    /// Give a property another value. What already means the same stays as it is.
    ///
    /// Returns what is wrong if there is no such property or value, or if the
    /// calendar has the layout of an old version.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let value = value.trim();
        let present = self.get(name);
        let present = present.ok_or_else(|| format!("'{name}' is no property of a calendar"))?;
        if present == value {
            return Ok(());
        }
        let before = self.clone();
        let result = self.change(name, value);
        if result.is_err() || self.get(name).as_ref() == Some(&present) {
            *self = before;
        }
        result
    }

    fn change(&mut self, name: &str, value: &str) -> Result<(), String> {
        self.check_layout()?;
        if let Some((_, at, bit, inverted)) = SWITCHES.iter().find(|s| s.0 == name) {
            let is_on = match value {
                "yes" => true,
                "no" => false,
                _ => return Err("this is either yes or no".into()),
            };
            self.format[FLAGS + at] &= !bit;
            if is_on != *inverted {
                self.format[FLAGS + at] |= bit;
            }
            return Ok(());
        }
        if let Some((_, place)) = COLORS.iter().find(|c| c.0 == name) {
            let color = parse_color(value).flatten();
            let color = color.ok_or_else(|| {
                format!("'{value}' is no color; write one as #ffcc00, or a name as blue")
            })?;
            match *place {
                Flagged(at, number) => {
                    self.format[at..at + 2].copy_from_slice(&[IS_EXACT, 0]);
                    self.format[at + 2..at + 5].copy_from_slice(&color);
                    if let Some(at) = number {
                        self.put_word(at, color_number(color).0.into());
                    }
                }
                Plain(at, _) => {
                    self.renew();
                    self.format[at..at + 3].copy_from_slice(&color);
                }
            }
            return Ok(());
        }
        let format_of = |name: &str| {
            let found = FORMAT_NAMES.iter().find(|f| f.0 == name);
            found.map(|f| f.1).ok_or_else(|| {
                let names = FORMAT_NAMES.map(|f| f.0).join(", ");
                format!("'{name}' is no format of a calendar; there are: {names}")
            })
        };
        match name {
            FORMATS => {
                let mut bits = 0;
                for name in value.split(',') {
                    bits |= format_of(name.trim())?;
                }
                self.renew();
                self.format[FORMAT_BITS] = bits;
            }
            FIRST if value == LAST_USED => self.format[FIRST_FORMAT] = 0,
            FIRST => {
                let first = format_of(value)?;
                self.renew();
                self.format[FIRST_FORMAT] = first;
            }
            HEADINGS => {
                let (tabs, none) = match value {
                    "tabs" => (TABS, 0),
                    "plain" => (0, 0),
                    "none" => (0, NO_HEADINGS),
                    _ => return Err("this is one of: tabs, plain, none".into()),
                };
                self.headings[0] = self.headings[0] & !TABS | tabs;
                self.headings[1] = self.headings[1] & !NO_HEADINGS | none;
            }
            SLOTS if value == "none" => self.format[FLAGS] &= !HAS_SLOTS,
            _ => {
                let times = parse_slots(value).ok_or(
                    "this is either none, or times and a length, as in 8:00 to 18:00, 60 minutes",
                )?;
                for (at, time) in SLOT_TIMES.into_iter().zip(times) {
                    self.put_word(at, time);
                }
                self.format[FLAGS] |= HAS_SLOTS;
            }
        }
        Ok(())
    }

    fn check_layout(&self) -> Result<(), String> {
        match self.is_complete() {
            true => Ok(()),
            false => Err(
                "an old version of Notes made this calendar, which has no place for \
                          this; save it in Designer first"
                    .into(),
            ),
        }
    }

    /// Makes it the newest format, in which all colors count.
    fn renew(&mut self) {
        let minor = self.byte(MINOR_VERSION);
        for (name, place) in COLORS {
            if let Plain(at, since) = place {
                if since > minor {
                    let usual = parse_color(usual_of(name)).flatten().unwrap_or_default();
                    self.format[at..at + 3].copy_from_slice(&usual);
                }
            }
        }
        if minor < WORK_WEEK_SINCE {
            self.format[FORMAT_BITS] &= !0x40;
        }
        self.format[MINOR_VERSION] = minor.max(NEWEST_MINOR);
    }

    /// The fonts in the order of [`Self::FONTS`].
    pub fn fonts(&self, faces: &HashMap<u8, String>) -> [FontStyle; 4] {
        let mut out = FONTS.map(|at| {
            let font = self.format.get(at..at + 4).and_then(|f| f.try_into().ok());
            FontStyle::read(font.unwrap_or(USUAL_FONTS[0]), faces)
        });
        for (font, at) in out.iter_mut().zip(FONT_COLORS) {
            if self.byte(at) & IS_EXACT != 0 {
                font.color = self.color(Flagged(at, None));
            }
        }
        out
    }

    /// The numbers of the typefaces of these fonts.
    pub fn faces(&self) -> [u8; 4] {
        FONTS.map(|at| self.byte(at))
    }

    /// Store a font with the number of its typeface.
    pub fn set_font(&mut self, index: usize, face: u8, font: &FontStyle) -> Result<(), String> {
        self.check_layout()?;
        let color = font.number_in_view()?;
        let at = *FONTS.get(index).ok_or("a calendar has four fonts")?;
        self.format[at..at + 4].copy_from_slice(&[face, font.attributes, color, font.size]);
        if let Some(at) = FONT_COLORS.get(index) {
            self.format[*at..at + 6].fill(0);
        }
        Ok(())
    }
}

fn usual_of(name: &str) -> &'static str {
    let found = OPTIONS.iter().find(|o| o.0 == name);
    found.map_or(ViewOptions::UNKNOWN, |o| o.1)
}

/// The start, the end and the length of the time slots, in minutes.
fn parse_slots(text: &str) -> Option<[u16; 3]> {
    let time = |text: &str| -> Option<u16> {
        let (hours, minutes) = text.trim().split_once(':')?;
        let is_number =
            |t: &str| (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
        if !is_number(hours) || !is_number(minutes) || minutes.len() != 2 {
            return None;
        }
        let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
        (minutes < 60).then_some(hours * 60 + minutes)
    };
    let (times, duration) = text.split_once(',')?;
    let (start, end) = times.split_once(" to ")?;
    let (start, end) = (time(start)?, time(end)?);
    let duration = duration.trim().strip_suffix(" minutes")?.trim();
    let duration: u16 = duration.parse().ok()?;
    let is_right = start < end && end <= DAY_MINUTES && duration <= DAY_MINUTES;
    is_right.then_some([start, end, duration])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_the_usual_values_at_first() {
        let calendar = Calendar::default();
        for (name, usual) in Calendar::defaults() {
            assert_eq!(calendar.get(name).as_deref(), Some(usual), "{name}");
        }
        assert_eq!(calendar.text().lines().count(), 14);
        assert!(calendar.is_complete());
        // The bytes that Notes stores for the same.
        assert_eq!(calendar.format[..2], [1, 0x7F]);
        assert_eq!(calendar.format[18..20], [2, 0]);
        assert_eq!(calendar.format[22..28], [0xE0, 1, 0x38, 4, 0x3C, 0]);
        assert_eq!(calendar.format[60..65], [1, 0, 0xFF, 0xFF, 0xFF]);
        assert_eq!(calendar.format[72], 1);
    }

    #[test]
    fn changes_every_property_and_nothing_else() {
        let values = [
            (FORMATS, "one day, work week, one year"),
            (FIRST, "two weeks"),
            (HEADINGS, "none"),
            (HEADINGS, "plain"),
            (SLOTS, "7:30 to 24:00, 15 minutes"),
            (SLOTS, "none"),
        ];
        let switches = SWITCHES.map(|s| (s.0, if s.3 { "no" } else { "yes" }));
        let colors = COLORS.map(|c| (c.0, "#123456"));
        for (name, value) in values.into_iter().chain(switches).chain(colors) {
            let mut calendar = Calendar::default();
            calendar.set(name, value).unwrap();
            assert_eq!(calendar.get(name).as_deref(), Some(value), "{name}");
            for (other, usual) in Calendar::defaults().filter(|d| d.0 != name) {
                assert_eq!(
                    calendar.get(other).as_deref(),
                    Some(usual),
                    "{name}: {other}"
                );
            }
            calendar.set(name, usual_of(name)).unwrap();
            assert_eq!(calendar.text(), Calendar::default().text());
        }
    }

    #[test]
    fn refuses_wrong_values() {
        let mut calendar = Calendar::default();
        for (name, value, part) in [
            (FORMATS, "one day, decade", "'decade' is no format"),
            (FORMATS, "", "'' is no format"),
            (FIRST, "never", "'never' is no format"),
            (HEADINGS, "flat", "one of: tabs, plain, none"),
            (SLOTS, "18:00 to 8:00, 60 minutes", "either none, or times"),
            (SLOTS, "8:00 to 25:00, 60 minutes", "either none, or times"),
            (SLOTS, "8:00 to 18:00", "either none, or times"),
            ("today", "bright", "'bright' is no color"),
            ("trash", "maybe", "either yes or no"),
            ("weather", "sunny", "'weather' is no property"),
        ] {
            let detail = calendar.set(name, value).unwrap_err();
            assert!(detail.contains(part), "{detail}");
        }
        assert_eq!(calendar, Calendar::default());
        calendar.format.truncate(58);
        assert!(calendar
            .set("trash", "yes")
            .unwrap_err()
            .contains("old version"));
        assert_eq!(calendar.get("day background").as_deref(), Some("white"));
    }

    #[test]
    fn older_formats_get_the_new_colors() {
        let mut calendar = Calendar::default();
        calendar.format[MINOR_VERSION] = 1;
        calendar.format[42..58].fill(0);
        assert_eq!(calendar.get("grid background").as_deref(), Some("white"));
        assert!(!calendar.get(FORMATS).unwrap().contains("work week"));
        calendar.set("to do background", "yellow").unwrap();
        assert_eq!(calendar.format[MINOR_VERSION], 4);
        assert_eq!(calendar.get("grid background").as_deref(), Some("white"));
        assert_eq!(calendar.get("to do background").as_deref(), Some("yellow"));
        assert!(!calendar.get(FORMATS).unwrap().contains("work week"));
    }

    #[test]
    fn has_four_fonts() {
        let mut calendar = Calendar::default();
        let faces = HashMap::from([(5, "Verdana".to_owned())]);
        let font = FontStyle::parse("Verdana 12, bold, blue").unwrap();
        for index in 0..4 {
            calendar.set_font(index, 5, &font).unwrap();
            assert_eq!(calendar.fonts(&faces)[index], font);
        }
        assert_eq!(calendar.faces(), [5; 4]);
        calendar.format[78..83].copy_from_slice(&[1, 0, 1, 2, 3]);
        assert_eq!(calendar.fonts(&faces)[0].color, Some([1, 2, 3]));
        let odd = FontStyle::parse("Verdana 12, #010203").unwrap();
        assert!(calendar
            .set_font(0, 5, &odd)
            .unwrap_err()
            .contains("240 colors"));
    }
}

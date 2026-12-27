//! How a column of a view looks and behaves, besides its sorting and width: what
//! Designer has in the other tabs of the properties of a column.

use std::collections::HashMap;

use crate::{decode_lmbcs, encode_lmbcs, FontStyle};

/// The parts of `$ViewFormat` about one column.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColumnLook {
    /// The 32 bytes in front of the texts.
    pub column: Vec<u8>,
    /// The 46 bytes behind the texts. Very old views do not have them.
    pub about: Vec<u8>,
    /// How dates and times look; empty if this was never set.
    pub dates: Vec<u8>,
    /// How numbers look; empty if this was never set.
    pub numbers: Vec<u8>,
    /// What came with later versions; empty if nothing of it was set.
    pub more: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Column,
    About,
    More,
}
use Part::{About, Column, More};

const FLAGS_3: usize = 24;
const HIDE_FORMULA: u8 = 0x08;
const HIDE_SIZE: usize = 26;
/// In the flags of the first part.
const HIDDEN: u8 = 0x08;
const HAS_DATES: u8 = 0x40;
const HAS_NUMBERS: u8 = 0x80;
/// In the second byte of the flags.
const HAS_MORE: u8 = 0x80;
const MORE_SIZE: u8 = 0x54;
const LINE_NUMBER: usize = 16;
const FONT: usize = 14;
const TITLE_FONT: usize = 2;
const DATA_TYPE: usize = 28;
const NUMBERS: usize = 20;
const DATES: usize = 24;

/// Words that exclude each other, with the bits for each. Without a word, all bits
/// are 0.
type Group = (Part, usize, u8, &'static [(&'static str, u8)]);
const GROUPS: [Group; 20] = [
    (Column, 2, 0x80, &[("fixed width", 0x80)]),
    (Column, 2, 0x40, &[("icons", 0x40)]),
    (Column, 19, 0x20, &[("links", 0x20)]),
    (About, 24, 0x20, &[("colors", 0x20)]),
    (About, 25, 0x02, &[("colors of the user", 0x02)]),
    (About, 25, 0x01, &[("editable", 0x01)]),
    (Column, 3, 0x04, &[("twistie", 0x04)]),
    (Column, 2, 0x20, &[("no details", 0x20)]),
    (About, 24, 0x02, &[(CASE, 0x02)]),
    (About, 24, 0x04, &[(ACCENTS, 0x04)]),
    (More, 4, 0x08, &[("sorting on demand", 0x08)]),
    (
        Column,
        31,
        0xF0,
        &[
            ("separated by spaces", 0x10),
            ("separated by commas", 0x20),
            ("separated by semicolons", 0x30),
            ("separated by new lines", 0x40),
            ("separated by blank lines", 0x50),
        ],
    ),
    (
        Column,
        18,
        0xC0,
        &[("title right", 0x40), ("title centered", 0x80)],
    ),
    (About, 25, 0x10, &[(HIDDEN_TITLE, 0x10)]),
    (More, 4, 0x04, &[("fills window", 0x04)]),
    (More, 4, 0x01, &[("second row below", 0x01)]),
    (
        More,
        10,
        0xFF,
        &[("wrapped if narrow", 1), ("hidden if narrow", 2)],
    ),
    (
        More,
        18,
        0xFF,
        &[("bottom of tile", 1), ("not in tiles", 2)],
    ),
    (
        More,
        LINE_NUMBER,
        0xFF,
        &[
            ("row 2", 2),
            ("row 3", 3),
            ("row 4", 4),
            ("row 5", 5),
            ("row 6", 6),
            ("row 7", 7),
            ("row 8", 8),
            ("row 9", 9),
        ],
    ),
    (About, 25, 0x04, &[(HIDDEN_IN_5, 0x04)]),
];
const CASE: &str = "case sensitive";
const ACCENTS: &str = "accent sensitive";
const HIDDEN_TITLE: &str = "hidden title";
const HIDDEN_IN_5: &str = "hidden in Notes 5";

/// The parts of a date with their number, and of a time.
const DATE_PARTS: [(&str, u8); 10] = [
    ("date", 0),
    ("weekday month day year", 1),
    ("year month", 2),
    ("weekday month day", 3),
    ("weekday", 4),
    ("month", 5),
    ("month day", 6),
    ("year month day", 7),
    ("day", 8),
    ("year", 9),
];
const TIME_PARTS: [(&str, u8); 5] = [
    ("time", 0),
    ("hours", 1),
    ("hours minutes", 2),
    ("hours minutes seconds", 3),
    ("hours minutes seconds hundredths", 4),
];
const NO_DATE_OR_TIME: &str = "none";
/// Words about dates, each with its byte and bits.
const DATE_WORDS: [(&str, usize, u8, u8); 8] = [
    ("time zone if needed", 22, 0xFF, 1),
    ("time zone", 22, 0xFF, 2),
    ("today as a word", 20, 0x01, 0x01),
    ("four-digit years", 20, 0x02, 0x02),
    ("four-digit years if needed", 20, 0x04, 0x04),
    ("other years only", 20, 0x08, 0x08),
    ("24 hours", 3, 0x40, 0x40),
    ("Hijri calendar", 3, 0x01, 0x01),
];
const SHOWS_TIME: u8 = 0x04;
const SHOWS_DATE: u8 = 0x08;
/// Such a block, as Notes makes it, with the separators at its end.
const PLAIN_DATES: [u8; 34] = [
    0x58, 0x43, 0, 0, 0x80, 2, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, b' ', b'/', b'/', b':',
];
const DATES_SIZE: usize = 30;
const ORDER: usize = 5;
const SEPARATORS: usize = 15;
const WEEKDAYS: [&str; 4] = ["www", "wwww", "(www)", "(wwww)"];
const YEARS: [&str; 2] = ["YY", "YYYY"];
const MONTHS: [&str; 4] = ["M", "MM", "MMM", "MMMM"];
const DAYS: [&str; 2] = ["D", "DD"];
/// The parts of a format by their byte: the weekday, year, month and day.
const DATE_ORDERS: [[usize; 4]; 3] = [[12, 13, 14, 11], [11, 13, 14, 12], [11, 14, 13, 12]];

const FORMATS: [&str; 4] = ["general", "fixed", "scientific", "currency"];
const ANY_DECIMALS: u8 = 0x08;
const NUMBER_WORDS: [(&str, u8); 4] = [
    ("thousands separators", 0x01),
    ("negative in parentheses", 0x02),
    ("percent", 0x04),
    ("bytes", 0x10),
];
const NUMBERS_SIZE: usize = 52;

fn choices<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<String> = names.map(|n| format!("'{n}'")).collect();
    names.join(", ")
}

/// Splits at commas that are not in quotation marks.
fn split(text: &str) -> Vec<&str> {
    let mut quoted = false;
    let is_end = |c: char| {
        quoted ^= c == '"';
        c == ',' && !quoted
    };
    text.split(is_end).map(str::trim).collect()
}

/// The text in the quotation marks behind a word.
fn quoted<'a>(part: &'a str, word: &str) -> Option<&'a str> {
    let text = part.strip_prefix(word)?.trim();
    let text = text.strip_prefix('"')?.strip_suffix('"')?;
    (!text.contains(['"', '\u{FFFD}'])).then_some(text)
}

impl ColumnLook {
    /// All words for the line of a column, in groups that exclude each other.
    pub fn groups() -> impl Iterator<Item = impl Iterator<Item = &'static str>> {
        GROUPS.iter().map(|g| g.3.iter().map(|w| w.0))
    }

    /// The group of a word, and the word.
    pub fn find(word: &str) -> Option<(usize, &'static str)> {
        let mut words = GROUPS.iter().enumerate();
        words.find_map(|(i, g)| Some((i, g.3.iter().find(|w| w.0 == word)?.0)))
    }

    /// Does the word only concern columns that sort the view?
    pub fn is_about_sorting(word: &str) -> bool {
        [CASE, ACCENTS].contains(&word)
    }

    /// Has the group something to do with the sortings of the view?
    pub fn concerns_sorting(group: usize) -> bool {
        let words = GROUPS.get(group).map_or(&[][..], |g| g.3);
        words
            .iter()
            .any(|w| Self::is_about_sorting(w.0) || w.0 == "sorting on demand")
    }

    fn byte(&self, part: Part, at: usize) -> Option<u8> {
        let bytes = match part {
            Column => &self.column,
            About => &self.about,
            More => &self.more,
        };
        bytes.get(at).copied()
    }

    /// The word of each group that has one.
    pub fn words(&self) -> impl Iterator<Item = &'static str> + '_ {
        GROUPS.iter().filter_map(|(part, at, mask, words)| {
            let bits = self.byte(*part, *at)? & mask;
            Some(words.iter().find(|w| w.1 == bits)?.0)
        })
    }

    pub fn has(&self, word: &str) -> bool {
        self.words().any(|w| w == word)
    }

    fn has_all_parts(&self) -> Result<(), String> {
        match self.about.len() > FLAGS_3 + 1 {
            true => Ok(()),
            false => Err(
                "the view was saved by an old version of Notes, which had no such \
                          properties of columns"
                    .into(),
            ),
        }
    }

    /// Set the word of a group, or none of them.
    pub fn set(&mut self, group: usize, word: Option<&str>) -> Result<(), String> {
        self.has_all_parts()?;
        let (part, at, mask, words) = GROUPS.get(group).ok_or("there is no such property")?;
        let bits = match word {
            None => 0,
            Some(word) => {
                let found = words.iter().find(|w| w.0 == word);
                found
                    .ok_or_else(|| format!("'{word}' is no property of a column"))?
                    .1
            }
        };
        if *part == More && self.more.is_empty() {
            if bits == 0 {
                return Ok(());
            }
            self.more = vec![0; MORE_SIZE.into()];
            self.more[..3].copy_from_slice(&[0x61, 0x43, MORE_SIZE]);
            self.more[LINE_NUMBER] = 1;
            self.about[FLAGS_3 + 1] |= HAS_MORE;
        }
        // The columns are in the first row.
        let bits = match (*part, *at, bits) {
            (More, LINE_NUMBER, 0) => 1,
            (_, _, bits) => bits,
        };
        let bytes = match part {
            Column => &mut self.column,
            About => &mut self.about,
            More => &mut self.more,
        };
        let byte = bytes
            .get_mut(*at)
            .ok_or("the column has an unknown layout")?;
        *byte = *byte & !mask | bits;
        if words.iter().any(|w| w.0 == HIDDEN_IN_5) {
            self.hide_in_notes_5(bits != 0);
        }
        Ok(())
    }

    /// Notes 5 sees a hidden column, and later versions one with a formula that hides
    /// it, which is missing.
    fn hide_in_notes_5(&mut self, on: bool) {
        let has_formula = self.about[HIDE_SIZE..HIDE_SIZE + 2] != [0, 0];
        self.column[2] = self.column[2] & !HIDDEN | if on { HIDDEN } else { 0 };
        let flag = if on || has_formula { HIDE_FORMULA } else { 0 };
        self.about[FLAGS_3] = self.about[FLAGS_3] & !HIDE_FORMULA | flag;
    }

    /// The font of the values, or that of the title.
    pub fn font(&self, title: bool, faces: &HashMap<u8, String>) -> FontStyle {
        let (bytes, at) = match title {
            true => (&self.about, TITLE_FONT),
            false => (&self.column, FONT),
        };
        let font = bytes.get(at..at + 4).and_then(|b| b.try_into().ok());
        // Views without this part have small titles.
        FontStyle::read(font.unwrap_or([1, 0, 0, if title { 9 } else { 10 }]), faces)
    }

    /// Store the font with the number of its typeface.
    pub fn set_font(&mut self, title: bool, face: u8, font: &FontStyle) -> Result<(), String> {
        let color = font.color.ok_or("a column cannot have the system color")?;
        let (number, is_exact) = crate::color_number(color);
        if !is_exact {
            let near = FontStyle {
                color: crate::color_by_number(number.into()),
                ..font.clone()
            };
            return Err(format!(
                "texts in views can only have the 240 colors of Notes; the nearest is in \
                 '{near}'"
            ));
        }
        let (bytes, at) = match title {
            true => (&mut self.about, TITLE_FONT),
            false => (&mut self.column, FONT),
        };
        let place = bytes.get_mut(at..at + 4);
        let place = place.ok_or("the view was saved by an old version of Notes")?;
        place.copy_from_slice(&[face, font.attributes, number, font.size]);
        Ok(())
    }

    fn has_flag(&self, flag: u8) -> bool {
        self.byte(About, FLAGS_3).unwrap_or(0) & flag != 0
    }

    /// How numbers look, if this is something special.
    pub fn numbers_text(&self) -> Option<String> {
        let own =
            Some(&self.numbers).filter(|n| n.len() >= NUMBERS_SIZE && self.has_flag(HAS_NUMBERS));
        let basic = match own {
            Some(own) => own.get(2..5),
            None => self.column.get(NUMBERS..NUMBERS + 3),
        };
        let [digits, format, flags] = *basic? else {
            return None;
        };
        let name = FORMATS.get(usize::from(format));
        let Some(name) = name else {
            return Some("unknown".into());
        };
        let mut parts = vec![(*name).to_owned()];
        if format != 0 {
            parts.push(match flags & ANY_DECIMALS {
                0 => format!("{digits} decimals"),
                _ => "any decimals".into(),
            });
        }
        let words = NUMBER_WORDS.iter().filter(|w| flags & w.1 != 0);
        parts.extend(words.map(|w| w.0.to_owned()));
        if let Some(own) = own {
            let [decimal, thousands, currency] = number_signs(own)?;
            if own[6] == 1 {
                for (name, sign) in [("decimal sign", decimal), ("thousands sign", thousands)] {
                    if !sign.is_empty() {
                        parts.push(format!("{name} \"{sign}\""));
                    }
                }
            }
            if own[31] == 1 {
                parts.push(format!("currency \"{currency}\""));
            }
            for (bit, word) in [(1, "currency behind"), (2, "currency with space")] {
                if own[32] & bit != 0 {
                    parts.push(word.into());
                }
            }
        }
        (parts.len() > 1).then(|| parts.join(", "))
    }

    /// Change how numbers look. An empty text stands for nothing special.
    pub fn set_numbers(&mut self, text: &str) -> Result<(), String> {
        self.has_all_parts()?;
        if text.is_empty() {
            self.column[NUMBERS..NUMBERS + 4].fill(0);
            self.numbers.clear();
            self.about[FLAGS_3] &= !HAS_NUMBERS;
            return Ok(());
        }
        let parts = split(text);
        let format = FORMATS.iter().position(|f| *f == parts[0]);
        let format = format.ok_or_else(|| {
            let known = choices(FORMATS.into_iter());
            format!(
                "'{}' is no format of numbers; possible are {known}",
                parts[0]
            )
        })?;
        let mut decimals = None;
        let (mut flags, mut position) = (0, 0);
        let (mut decimal, mut thousands, mut currency) = (None, None, None);
        for part in &parts[1..] {
            let digits = part
                .strip_suffix(" decimals")
                .or(part.strip_suffix(" decimal"));
            let digits = digits.map(|d| match d {
                "any" => Some(None),
                digits => digits.parse::<u8>().ok().filter(|d| *d <= 15).map(Some),
            });
            let is_new = if let Some(digits) = digits {
                let digits = digits.ok_or("there can be 0 to 15 decimals")?;
                decimals.replace(digits).is_none()
            } else if let Some((_, bit)) = NUMBER_WORDS.iter().find(|w| w.0 == *part) {
                let is_new = flags & bit == 0;
                flags |= bit;
                is_new
            } else if let Some(sign) = quoted(part, "decimal sign") {
                decimal.replace(sign).is_none()
            } else if let Some(sign) = quoted(part, "thousands sign") {
                thousands.replace(sign).is_none()
            } else if let Some(sign) = quoted(part, "currency") {
                currency.replace(sign).is_none()
            } else if let Some(bit) = match *part {
                "currency behind" => Some(1),
                "currency with space" => Some(2),
                _ => None,
            } {
                let is_new = position & bit == 0;
                position |= bit;
                is_new
            } else {
                return Err(format!("'{part}' is not known for numbers"));
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        let digits = match (format, decimals) {
            (0, None) => 0,
            (0, _) => return Err("numbers have decimals only with another format".into()),
            (_, None) => {
                let detail =
                    "how many decimals? One of them is expected, as in 'fixed, 2 decimals'";
                return Err(detail.into());
            }
            (_, Some(None)) => 0,
            (_, Some(Some(digits))) => digits,
        };
        if matches!(decimals, Some(None)) || format == 0 {
            flags |= ANY_DECIMALS;
        }
        let is_own = decimal.is_some() || thousands.is_some();
        let sign = |sign: Option<&str>| encode_lmbcs(sign.unwrap_or_default());
        let (decimal, thousands) = (sign(decimal), sign(thousands));
        // This one ends with a zero.
        let mut name = sign(currency);
        if currency.is_some() {
            name.push(0);
        }
        if [&decimal, &thousands, &name].iter().any(|s| s.len() > 20) {
            return Err("this sign is too long".into());
        }
        let mut out = vec![0; NUMBERS_SIZE];
        out[..6].copy_from_slice(&[0x59, 0x43, digits, format as u8, flags, 0]);
        out[6] = is_own.into();
        out[8] = decimal.len() as u8;
        out[12] = thousands.len() as u8;
        out[30] = is_own.into();
        out[31] = currency.is_some().into();
        out[32] = position;
        out[33] = name.len() as u8;
        out[41] = is_own.into();
        out.extend([decimal, thousands, name].concat());
        self.numbers = out;
        self.column[NUMBERS..NUMBERS + 4].copy_from_slice(&[digits, format as u8, flags, 0]);
        self.about[FLAGS_3] |= HAS_NUMBERS;
        self.column[DATA_TYPE..DATA_TYPE + 2].fill(0);
        Ok(())
    }

    /// How dates and times look, if this is not left to the settings of the user.
    pub fn dates_text(&self) -> Option<String> {
        let unknown = || Some("unknown".to_owned());
        let own = Some(&self.dates).filter(|n| n.len() >= DATES_SIZE && self.has_flag(HAS_DATES));
        let Some(own) = own else {
            return self.old_dates_text();
        };
        let part = |names: &[(&str, u8)], stored: u8| {
            let found = names.iter().find(|n| n.1 == stored);
            found.map(|n| n.0.to_owned())
        };
        let mut parts = Vec::new();
        if own[3] & SHOWS_DATE != 0 {
            let Some(date) = part(&DATE_PARTS, own[19]) else {
                return unknown();
            };
            parts.push(date);
        }
        if own[3] & SHOWS_TIME != 0 {
            let Some(time) = part(&TIME_PARTS, own[21]) else {
                return unknown();
            };
            parts.push(time);
        }
        if parts.is_empty() {
            parts.push(NO_DATE_OR_TIME.into());
        }
        let words = DATE_WORDS.iter().filter(|w| own[w.1] & w.2 == w.3);
        parts.extend(words.map(|w| w.0.to_owned()));
        if own[2] == 1 {
            match date_format(own) {
                Some(format) => parts.push(format!("format \"{format}\"")),
                None => return unknown(),
            }
        }
        Some(parts.join(", "))
    }

    /// From the bytes that all versions know.
    fn old_dates_text(&self) -> Option<String> {
        let [date, time, zone, shows] = *self.column.get(DATES..DATES + 4)? else {
            return None;
        };
        if [date, time, zone, shows] == [0, 0, 0, 2] {
            return None;
        }
        let (date, more) = match date {
            0 => ("year month day", None),
            2 => ("month day", None),
            3 => ("year month", None),
            4 => ("year month day", Some("four-digit years")),
            _ => return Some("unknown".into()),
        };
        let time = match time {
            0 => "hours minutes seconds",
            1 => "hours minutes",
            _ => return Some("unknown".into()),
        };
        let mut parts = match shows {
            0 => vec![date],
            1 => vec![time],
            _ => vec![date, time],
        };
        let zone = DATE_WORDS.iter().find(|w| w.1 == 22 && w.3 == zone);
        parts.extend(zone.map(|w| w.0));
        parts.extend(more);
        Some(parts.join(", "))
    }

    /// Change how dates and times look. An empty text leaves it to the user.
    pub fn set_dates(&mut self, text: &str) -> Result<(), String> {
        self.has_all_parts()?;
        if text.is_empty() {
            self.column[DATES..DATES + 4].copy_from_slice(&[0, 0, 0, 2]);
            self.dates.clear();
            self.about[FLAGS_3] &= !HAS_DATES;
            return Ok(());
        }
        let mut out = PLAIN_DATES.to_vec();
        let (mut date, mut time, mut none) = (None, None, false);
        let mut format = None;
        for part in split(text) {
            let is_new = if let Some(found) = DATE_PARTS.iter().find(|d| d.0 == part) {
                date.replace(found.1).is_none()
            } else if let Some(found) = TIME_PARTS.iter().find(|t| t.0 == part) {
                time.replace(found.1).is_none()
            } else if part == NO_DATE_OR_TIME {
                !std::mem::replace(&mut none, true)
            } else if let Some((_, at, mask, bits)) = DATE_WORDS.iter().find(|w| w.0 == part) {
                let is_new = out[*at] & mask == 0;
                out[*at] |= bits;
                is_new
            } else if let Some(text) = quoted(part, "format") {
                format.replace(text).is_none()
            } else {
                let known = DATE_PARTS.iter().chain(&TIME_PARTS).map(|d| d.0);
                let known = choices(known.chain(DATE_WORDS.iter().map(|w| w.0)));
                return Err(format!(
                    "'{part}' is not known for dates; possible are {known} and a format such as \
                     'format \"www DD.MM.YYYY hh:mm\"'"
                ));
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        if none != (date.is_none() && time.is_none()) {
            return Err("the parts of the date or time are missing, as in 'year month day'".into());
        }
        if out[3] & 0x01 != 0 {
            out[7] = 0x10;
        }
        out[3] |= if date.is_some() { SHOWS_DATE } else { 0 };
        out[3] |= if time.is_some() { SHOWS_TIME } else { 0 };
        (out[19], out[21]) = (date.unwrap_or(0), time.unwrap_or(0));
        if let Some(format) = format {
            put_date_format(&mut out, format)?;
        }
        let old_date = match (out[19], out[20] & 0x0A) {
            (7, 0) | (1, _) => 0,
            (7, _) => 4,
            (2 | 9, _) => 3,
            _ => 2,
        };
        let old_time = u8::from([1, 2].contains(&out[21]));
        let shows = match (date, time) {
            (_, None) => 0,
            (None, _) => 1,
            _ => 2,
        };
        self.column[DATES..DATES + 4].copy_from_slice(&[old_date, old_time, out[22], shows]);
        self.dates = out;
        self.about[FLAGS_3] |= HAS_DATES;
        self.column[DATA_TYPE..DATA_TYPE + 2].copy_from_slice(&[1, 0]);
        Ok(())
    }
}

/// The signs for decimals, for thousands and for the currency.
fn number_signs(numbers: &[u8]) -> Option<[String; 3]> {
    let size = |at: usize| usize::from(numbers[at]);
    let mut at = NUMBERS_SIZE;
    let mut next = |size: usize| {
        let text = numbers.get(at..at + size)?;
        at += size;
        let text = text.split(|b| *b == 0).next().unwrap_or_default();
        Some(decode_lmbcs(text))
    };
    Some([next(size(8))?, next(size(12))?, next(size(33))?])
}

/// The names of the parts that a byte of the format stands for.
fn date_names(at: usize) -> &'static [&'static str] {
    match at {
        11 => &WEEKDAYS,
        12 => &YEARS,
        13 => &MONTHS,
        _ => &DAYS,
    }
}

/// Such as `www DD.MM.YYYY hh:mm`. `None` if this cannot show it.
fn date_format(dates: &[u8]) -> Option<String> {
    let order = DATE_ORDERS.get(usize::from(dates[ORDER]).checked_sub(1)?)?;
    let mut at = DATES_SIZE;
    let mut separators = Vec::new();
    for i in 0..4 {
        let size = usize::from(dates[SEPARATORS + i]);
        separators.push(decode_lmbcs(dates.get(at..at + size)?));
        at += size;
    }
    let mut out = String::new();
    for (i, at) in order.iter().enumerate() {
        out += date_names(*at).get(usize::from(dates[*at]).checked_sub(1)?)?;
        out += separators.get(i).filter(|_| i < 3).map_or("", |s| s);
    }
    out += &format!(" hh{}mm", separators[3]);
    // Only if it can be read again.
    let mut same = dates.to_vec();
    put_date_format(&mut same, &out).ok()?;
    (same == dates && !out.contains('"')).then_some(out)
}

fn put_date_format(dates: &mut Vec<u8>, format: &str) -> Result<(), String> {
    let wrong = || {
        format!(
            "'{format}' is no format of dates; it has all parts and the signs between them, as in \
             'www DD.MM.YYYY hh:mm', 'www MM/DD/YYYY hh:mm' or 'YYYY-MM-DD www hh:mm'"
        )
    };
    let (date, time) = format.rsplit_once(" hh").ok_or_else(wrong)?;
    let time_separator = time.strip_suffix("mm").ok_or_else(wrong)?;
    let parsed = DATE_ORDERS.iter().enumerate().find_map(|(i, order)| {
        let mut rest = date;
        let mut found = Vec::new();
        let mut separators = Vec::new();
        for (n, at) in order.iter().enumerate() {
            if n > 0 {
                let end = date_names(*at)
                    .iter()
                    .filter_map(|name| rest.find(name))
                    .min()?;
                separators.push(&rest[..end]);
                rest = &rest[end..];
            }
            // The longest name that fits.
            let names = date_names(*at).iter().enumerate();
            let name = names.filter(|(_, name)| rest.starts_with(**name));
            let (value, name) = name.max_by_key(|(_, name)| name.len())?;
            found.push((*at, value as u8 + 1));
            rest = &rest[name.len()..];
        }
        rest.is_empty().then_some((i as u8 + 1, found, separators))
    });
    let (order, found, mut separators) = parsed.ok_or_else(wrong)?;
    separators.push(time_separator);
    dates[2] = 1;
    dates[ORDER] = order;
    for (at, value) in found {
        dates[at] = value;
    }
    dates[23] = 1;
    dates.truncate(DATES_SIZE);
    for (i, separator) in separators.into_iter().enumerate() {
        let separator = encode_lmbcs(separator);
        let size = u8::try_from(separator.len()).ok().filter(|s| *s <= 20);
        dates[SEPARATORS + i] = size.ok_or("a separator of the format is too long")?;
        dates.extend(separator);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> ColumnLook {
        ColumnLook {
            column: vec![0; 32],
            about: vec![0; 46],
            ..ColumnLook::default()
        }
    }

    #[test]
    fn words_are_set_and_removed() {
        let mut look = look();
        look.set_dates("").unwrap();
        let before = look.clone();
        for (group, words) in ColumnLook::groups().enumerate() {
            for word in words {
                assert_eq!(ColumnLook::find(word), Some((group, word)));
                look.set(group, Some(word)).unwrap();
                assert_eq!(look.words().collect::<Vec<_>>(), [word]);
            }
            look.set(group, None).unwrap();
            assert_eq!(look.words().count(), 0, "group {group}");
        }
        assert_eq!((&look.column, look.about[24]), (&before.column, 0));
        assert_eq!(look.more[LINE_NUMBER], 1);
        assert!(look.set(0, Some("icons")).is_err() && look.set(99, None).is_err());
        assert!(ColumnLook::default().set(0, None).is_err());

        // Notes 5 sees a hidden column.
        let group = ColumnLook::find(HIDDEN_IN_5).unwrap().0;
        look.about[HIDE_SIZE] = 9;
        look.about[FLAGS_3] = HIDE_FORMULA;
        look.set(group, Some(HIDDEN_IN_5)).unwrap();
        assert_eq!(look.column[2], HIDDEN);
        look.set(group, None).unwrap();
        assert_eq!((look.column[2], look.about[FLAGS_3]), (0, HIDE_FORMULA));
    }

    #[test]
    fn numbers_have_a_format() {
        let mut look = look();
        assert_eq!(look.numbers_text(), None);
        for text in [
            "general, percent",
            "fixed, 2 decimals, thousands separators",
            "scientific, any decimals",
            "currency, 0 decimals, negative in parentheses, currency \"\u{20ac}\", currency behind",
            "currency, 2 decimals, decimal sign \",\", thousands sign \".\", currency \"EUR\", \
             currency with space",
        ] {
            look.set_numbers(text).unwrap();
            assert_eq!(look.numbers_text().unwrap(), text);
        }
        for (text, reason) in [
            ("round", "no format of numbers"),
            ("fixed", "how many decimals"),
            ("fixed, 16 decimals", "0 to 15"),
            ("general, 2 decimals", "only with another format"),
            ("fixed, 2 decimals, any decimals", "does not fit"),
            ("fixed, 2 decimals, percent, percent", "does not fit"),
            ("fixed, 2 decimals, red", "not known for numbers"),
            ("fixed, 2 decimals, decimal sign ,", "not known for numbers"),
        ] {
            let error = look.set_numbers(text).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
        look.set_numbers("").unwrap();
        assert_eq!((look.numbers_text(), look.about[FLAGS_3]), (None, 0));
    }

    #[test]
    fn dates_have_a_format() {
        let mut look = look();
        look.set_dates("").unwrap();
        assert_eq!(look.dates_text(), None);
        for text in [
            "date",
            "time, time zone",
            "none, 24 hours",
            "year month day, hours minutes, time zone if needed, today as a word",
            "weekday month day, four-digit years if needed, other years only",
            "year month day, Hijri calendar",
            "date, format \"www DD.MM.YYYY hh:mm\"",
            "date, format \"wwww, MMMM D, YY hh.mm\"",
            "date, format \"YYYY-MM-DD (www) hh:mm\"",
        ] {
            look.set_dates(text).unwrap();
            assert_eq!(look.dates_text().unwrap(), text);
        }
        for (text, reason) in [
            ("tomorrow", "not known for dates"),
            ("24 hours", "are missing"),
            ("day, none", "are missing"),
            ("day, month", "does not fit"),
            ("day, time zone, time zone if needed", "does not fit"),
            ("day, format \"DD.MM.YYYY\"", "is no format of dates"),
            (
                "day, format \"DD.YYYY.MM www hh:mm\"",
                "is no format of dates",
            ),
        ] {
            let error = look.set_dates(text).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }

        // What versions before 6 stored.
        look.set_dates("").unwrap();
        look.column[DATES..DATES + 4].copy_from_slice(&[4, 1, 2, 2]);
        let old = "year month day, hours minutes, time zone, four-digit years";
        assert_eq!(look.dates_text().unwrap(), old);
    }
}

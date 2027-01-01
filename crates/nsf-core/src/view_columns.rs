//! How a column of a view looks and behaves, besides its sorting and width: what
//! Designer has in the other tabs of the properties of a column.

use std::collections::HashMap;

use crate::value_formats::{
    dates_text, numbers_text, parse_dates, parse_numbers, LEFT_TO_THE_USER,
};
use crate::view_links::{computed_image_record, image_record, image_text};
use crate::{decode_lmbcs, encode_lmbcs, FontStyle, ViewOptions};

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
    /// The record with the image for the twisties; empty if the column has the usual ones.
    pub image: Vec<u8>,
    /// How names of people look; empty if this was never set.
    pub names: Vec<u8>,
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
const HAS_IMAGE: u8 = 0x10;
const IMAGE_SIZE: usize = 28;
/// In the second byte of the flags.
const HAS_NAMES: u8 = 0x08;
/// The part about names: signature, size, flags, length of the name of a column, and that
/// of an alias of a shared column, which is always 0. The name follows.
const NAMES_MARK: [u8; 2] = [0x60, 0x43];
const NAME_FLAGS: usize = 4;
const NAME_LENGTH: usize = 8;
const ALIAS_LENGTH: usize = 10;
const NAMES_HEAD: usize = 28;
/// Words with their bits; only one of the last three is possible.
const NAME_WORDS: [(&str, u8); 5] = [
    ("a name", 0x01),
    ("online status", 0x02),
    ("at the top", 0x04),
    ("in the middle", 0x08),
    ("at the bottom", 0x10),
];
const PLACES: u8 = 0x1C;
const NAME_FROM: &str = "name from ";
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
        let number = font.number_in_view()?;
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
        let basic = self.column.get(NUMBERS..NUMBERS + 4)?.try_into().ok()?;
        numbers_text(basic, self.has_flag(HAS_NUMBERS).then_some(&self.numbers))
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
        let (basic, own) = parse_numbers(text)?;
        self.numbers = own;
        self.column[NUMBERS..NUMBERS + 4].copy_from_slice(&basic);
        self.about[FLAGS_3] |= HAS_NUMBERS;
        self.column[DATA_TYPE..DATA_TYPE + 2].fill(0);
        Ok(())
    }

    /// The image for the twisties, if it is an own one: its name between quotes, or the lines
    /// of a formula behind an empty one.
    pub fn twistie_image(&self) -> Option<String> {
        (!self.image.is_empty()).then(|| image_text(&self.image))
    }

    /// Change the image for the twisties. An empty text stands for the usual ones.
    pub fn set_twistie_image(&mut self, name: &str) -> Result<(), String> {
        self.put_image(image_record(name)?)
    }

    /// The same with a compiled formula.
    pub fn set_twistie_formula(&mut self, formula: &[u8]) -> Result<(), String> {
        self.put_image(computed_image_record(formula)?)
    }

    fn put_image(&mut self, image: Vec<u8>) -> Result<(), String> {
        self.has_all_parts()?;
        let size = u16::try_from(image.len()).map_err(|_| "the image is too long")?;
        self.about[IMAGE_SIZE..IMAGE_SIZE + 2].copy_from_slice(&size.to_le_bytes());
        let flag = if size > 0 { HAS_IMAGE } else { 0 };
        self.about[FLAGS_3] = self.about[FLAGS_3] & !HAS_IMAGE | flag;
        self.image = image;
        Ok(())
    }

    /// What the column tells about names of people, if something is set.
    pub fn names_text(&self) -> Option<String> {
        if self.names.is_empty() {
            return None;
        }
        let word = |at: usize| {
            let bytes = self.names.get(at..at + 2)?;
            Some(u16::from_le_bytes([bytes[0], bytes[1]]))
        };
        let read = || {
            let flags = word(NAME_FLAGS)?;
            let more = word(NAME_FLAGS + 2)? | word(ALIAS_LENGTH)?;
            let bits = u8::try_from(flags).ok().filter(|_| more == 0)?;
            let is_place = (bits & PLACES).count_ones() < 2;
            let all = NAME_WORDS.iter().fold(0, |all, w| all | w.1);
            if bits & !all != 0 || !is_place {
                return None;
            }
            let words = NAME_WORDS.iter().filter(|w| bits & w.1 != 0);
            let mut out: Vec<String> = words.map(|w| w.0.to_owned()).collect();
            let end = NAMES_HEAD + usize::from(word(NAME_LENGTH)?);
            let name = decode_lmbcs(self.names.get(NAMES_HEAD..end)?);
            if name.contains(char::is_control) || name.trim() != name {
                return None;
            }
            if !name.is_empty() {
                out.push(format!("{NAME_FROM}{name}"));
            }
            Some(out.join(", "))
        };
        let text = read().unwrap_or_else(|| ViewOptions::UNKNOWN.to_owned());
        (!text.is_empty()).then_some(text)
    }

    /// Change what the column tells about names. An empty text stands for nothing.
    pub fn set_names(&mut self, text: &str) -> Result<(), String> {
        self.has_all_parts()?;
        if text.is_empty() {
            self.names.clear();
            self.about[FLAGS_3 + 1] &= !HAS_NAMES;
            return Ok(());
        }
        let (mut bits, mut name, mut rest) = (0u8, "", text.trim());
        while !rest.is_empty() {
            // The name can contain anything, and is the last one.
            if let Some(column) = rest.strip_prefix(NAME_FROM) {
                (name, rest) = (column.trim(), "");
                if name.is_empty() {
                    return Err("the name of the column is missing".into());
                }
                continue;
            }
            let (word, more) = rest.split_once(',').unwrap_or((rest, ""));
            let word = word.trim();
            rest = more.trim();
            let found = NAME_WORDS.iter().find(|w| w.0 == word);
            let (_, bit) = found.ok_or_else(|| {
                let words = NAME_WORDS.map(|w| w.0).join(", ");
                format!("'{word}' is not known here; possible are: {words}, {NAME_FROM}Column")
            })?;
            if bits & bit != 0 || bit & PLACES != 0 && bits & PLACES != 0 {
                return Err(format!("'{word}' does not fit the others"));
            }
            bits |= bit;
        }
        let name = encode_lmbcs(name);
        let size = (NAMES_HEAD + name.len()).next_multiple_of(2);
        let too_long = |_| "the name of the column is too long";
        let stored = u16::try_from(size).map_err(too_long)?;
        let mut names = vec![0; NAMES_HEAD];
        names[..2].copy_from_slice(&NAMES_MARK);
        names[2..4].copy_from_slice(&stored.to_le_bytes());
        names[NAME_FLAGS] = bits;
        names[NAME_LENGTH..NAME_LENGTH + 2].copy_from_slice(&(name.len() as u16).to_le_bytes());
        names.extend(name);
        names.resize(size, 0);
        self.names = names;
        self.about[FLAGS_3 + 1] |= HAS_NAMES;
        Ok(())
    }

    /// How dates and times look, if this is not left to the settings of the user.
    pub fn dates_text(&self) -> Option<String> {
        let basic = self.column.get(DATES..DATES + 4)?.try_into().ok()?;
        dates_text(basic, self.has_flag(HAS_DATES).then_some(&self.dates))
    }

    /// Change how dates and times look. An empty text leaves it to the user.
    pub fn set_dates(&mut self, text: &str) -> Result<(), String> {
        self.has_all_parts()?;
        if text.is_empty() {
            self.column[DATES..DATES + 4].copy_from_slice(&LEFT_TO_THE_USER);
            self.dates.clear();
            self.about[FLAGS_3] &= !HAS_DATES;
            return Ok(());
        }
        let (basic, own) = parse_dates(text)?;
        self.column[DATES..DATES + 4].copy_from_slice(&basic);
        self.dates = own;
        self.about[FLAGS_3] |= HAS_DATES;
        self.column[DATA_TYPE..DATA_TYPE + 2].copy_from_slice(&[1, 0]);
        Ok(())
    }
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
    fn names_and_twisties_are_set() {
        let mut look = look();
        // The flags, and the names as Notes stores them.
        for (text, flags, name) in [
            ("a name", 0x01, ""),
            ("online status, at the top, name from B", 0x06, "B"),
            ("a name, online status, in the middle", 0x0B, ""),
            ("at the bottom, name from Some, One", 0x10, "Some, One"),
        ] {
            look.set_names(text).unwrap();
            assert_eq!(look.names_text().as_deref(), Some(text));
            assert_eq!(look.names[..3], [0x60, 0x43, look.names.len() as u8]);
            assert_eq!(look.names[4..9], [flags, 0, 0, 0, name.len() as u8]);
            assert!(look.names[28..].starts_with(name.as_bytes()));
            assert_eq!(look.about[25], HAS_NAMES);
        }
        for wrong in ["a person", "a name, a name", "at the top, in the middle"] {
            assert!(look.set_names(wrong).is_err(), "{wrong}");
        }
        look.names[4] = 0x0C;
        assert_eq!(look.names_text().as_deref(), Some("unknown"));
        look.set_names("").unwrap();
        assert_eq!((look.names_text(), look.about[25]), (None, 0));

        look.set_twistie_image("\"a.gif\"").unwrap();
        assert_eq!(look.twistie_image().as_deref(), Some("\"a.gif\""));
        assert_eq!((look.about[24], look.about[28]), (HAS_IMAGE, 40));
        look.set_twistie_image("").unwrap();
        assert_eq!((look.about[24], look.about[28]), (0, 0));
        assert!(ColumnLook::default().set_twistie_image("").is_err());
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
        // Notes only uses the currency if the format is an own one, also without signs.
        for (text, is_own) in [
            ("currency, 2 decimals, currency \"EUR\"", 1),
            ("currency, 2 decimals, currency behind", 1),
            ("currency, 2 decimals, thousands sign \".\"", 1),
            ("currency, 2 decimals, thousands separators", 0),
        ] {
            let (_, own) = parse_numbers(text).unwrap();
            assert_eq!([own[6], own[30], own[41]], [is_own; 3], "{text}");
        }
        for (text, reason) in [
            ("round", "no format of numbers"),
            ("fixed", "how many decimals"),
            ("currency, , thousands separators", "how many decimals"),
            ("fixed, 2 decimals, ", "a comma without anything"),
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

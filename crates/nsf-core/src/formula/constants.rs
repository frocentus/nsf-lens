//! Date constants such as `[24.12.2024 18:00]`, `[1.2]` or `[Today - 3.2]`.
//!
//! Notes reads them from left to right and ignores everything after the first
//! word that it does not know. `@TextToTime` has other rules.

use super::locale::{civil_from_julian, valid_day, Local, Locale, Zone, TICKS_PER_DAY};
use super::{DateOrder, SummerTime};
use crate::{TimeEntry, Timedate};

pub(super) struct Constant {
    pub time: TimeEntry,
    /// It would be another time if it was read on another day.
    pub relative: bool,
}

/// Days by their distance from today.
const DAYS: [(&str, i64); 6] = [
    ("today", 0),
    ("yesterday", -1),
    ("tomorrow", 1),
    ("heute", 0),
    ("gestern", -1),
    ("morgen", 1),
];

/// Hours, minutes, seconds and hundredths have to be smaller.
const CLOCK: [u32; 4] = [24, 60, 61, 100];

const HOUR: i64 = 360_000;

#[derive(Debug, Clone, Copy)]
struct Moment {
    day: Option<i64>,
    ticks: Option<i64>,
    /// `None` for the local one.
    zone: Option<Zone>,
}

struct Reader<'a> {
    locale: &'a Locale,
    today: i64,
    rest: &'a str,
    relative: bool,
}

impl Locale {
    /// The content of a constant without its brackets.
    pub(super) fn parse_constant(&self, text: &str, now: Timedate) -> Option<Constant> {
        let mut reader = Reader {
            locale: self,
            today: Local::new(now, self.zone).day?,
            rest: text,
            relative: false,
        };
        let from = reader.moment()?;
        let time = match reader.rest.strip_prefix('-') {
            Some(rest) => {
                reader.rest = rest;
                let to = reader.moment()?;
                self.range(from, to)?
            }
            None => TimeEntry::One(self.timedate(from)),
        };
        Some(Constant {
            time,
            relative: reader.relative,
        })
    }

    fn timedate(&self, moment: Moment) -> Timedate {
        let (day, ticks) = (moment.day, moment.ticks);
        Local { day, ticks }.timedate(moment.zone.unwrap_or(self.zone))
    }

    /// If only one side has a day and a time, the other one takes over what it
    /// lacks. The earlier moment comes first.
    fn range(&self, from: Moment, to: Moment) -> Option<TimeEntry> {
        let is_complete = |m: Moment| m.day.is_some() && m.ticks.is_some();
        let (from, to) = match (is_complete(from), is_complete(to)) {
            (true, false) => (from, self.completed(to, from)),
            (false, true) => (self.completed(from, to), to),
            (false, false) if from.day.is_some() != to.day.is_some() => return None,
            _ => (from, to),
        };
        let (from, to) = (self.timedate(from), self.timedate(to));
        let position = |time: Timedate| (time.inner_1 & 0x00FF_FFFF, time.inner_0);
        let has_days = time_has_day(from);
        Some(match has_days && position(from) > position(to) {
            true => TimeEntry::Range(to, from),
            false => TimeEntry::Range(from, to),
        })
    }

    fn completed(&self, part: Moment, other: Moment) -> Moment {
        let mut zone = other.zone.unwrap_or(self.zone);
        // Notes only remembers whether the other moment is in summer time.
        if !zone.is_summer(self.timedate(other)) {
            zone.summer_time = SummerTime::Never;
        }
        Moment {
            day: part.day.or(other.day),
            ticks: part.ticks.or(other.ticks),
            zone: Some(zone),
        }
    }
}

fn time_has_day(time: Timedate) -> bool {
    time.inner_1 & 0x00FF_FFFF != 0x00FF_FFFF
}

impl<'a> Reader<'a> {
    /// Reads up to a hyphen, or everything.
    fn moment(&mut self) -> Option<Moment> {
        let mut moment = Moment {
            day: None,
            ticks: None,
            zone: None,
        };
        let mut afternoon = None;
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.is_empty() || self.rest.starts_with('-') {
                break;
            }
            if let (None, Some(half)) = (afternoon, half_of_day(self.rest)) {
                afternoon = Some(half);
                self.rest = &self.rest[2..];
                continue;
            }
            if let (None, Some((zone, length))) = (moment.zone, self.zone()) {
                moment.zone = Some(zone);
                self.rest = &self.rest[length..];
                continue;
            }
            if let (None, Some((distance, length))) = (moment.day, day_word(self.rest)) {
                moment.day = Some(self.today + distance);
                self.relative = true;
                self.rest = &self.rest[length..];
                continue;
            }
            // The character after the next word says what it is.
            let after = self.rest.trim_start_matches(char::is_alphanumeric);
            match after.chars().next() {
                Some(c) if c == self.locale.time_separator && moment.ticks.is_none() => {
                    moment.ticks = Some(self.clock()?);
                }
                Some(c) if self.separates_dates(c) && moment.day.is_none() => {
                    moment.day = Some(self.date()?);
                }
                _ => {
                    self.rest = "";
                    break;
                }
            }
        }
        if let Some(afternoon) = afternoon {
            let ticks = moment.ticks?;
            moment.ticks = Some(match (ticks / HOUR, afternoon) {
                (13.., _) | (0, true) => return None,
                (12, false) => ticks - 12 * HOUR,
                (1..=11, true) => ticks + 12 * HOUR,
                _ => ticks,
            });
        }
        if moment.day.is_none() && moment.ticks.is_some() {
            if let Some(zone) = moment.zone.take() {
                // Without a day the time is a local one, as it is today.
                let day = Some(self.today);
                let time = Local {
                    day,
                    ..moment.local()
                }
                .timedate(zone);
                moment.ticks = Local::new(time, self.locale.zone).ticks;
                self.relative = true;
            }
        }
        (moment.day.is_some() || moment.ticks.is_some()).then_some(moment)
    }

    fn separates_dates(&self, c: char) -> bool {
        matches!(c, '.' | '/' | '-') || c == self.locale.date_separator
    }

    /// The part of the rest with digits and a separator. It must not go on
    /// with a letter.
    fn numbers(&mut self, separator: char) -> Option<Vec<&'a str>> {
        let is_other = |c: char| !c.is_ascii_digit() && c != separator;
        let end = self.rest.find(is_other).unwrap_or(self.rest.len());
        let (numbers, rest) = self.rest.split_at(end);
        self.rest = rest;
        let has_end = !rest.starts_with(char::is_alphanumeric) || half_of_day(rest).is_some();
        has_end.then(|| numbers.split(separator).collect())
    }

    fn clock(&mut self) -> Option<i64> {
        let parts = self.numbers(self.locale.time_separator)?;
        let mut numbers = [0; 4];
        if !(2..=numbers.len()).contains(&parts.len()) {
            return None;
        }
        for ((number, part), limit) in numbers.iter_mut().zip(&parts).zip(CLOCK) {
            *number = part.parse().ok().filter(|n| *n < limit)?;
        }
        let [hour, minute, second, hundredths] = numbers.map(i64::from);
        let ticks = ((hour * 60 + minute) * 60 + second) * 100 + hundredths;
        (ticks < TICKS_PER_DAY).then_some(ticks)
    }

    fn date(&mut self) -> Option<i64> {
        let separator = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let separator = separator.chars().next()?;
        // Whether Notes knows the period in other regions is not known.
        if separator == '.' && self.locale.date_separator != '.' || separator.is_alphabetic() {
            return None;
        }
        let parts = self.numbers(separator)?;
        if half_of_day(self.rest).is_some() {
            return None;
        }
        let numbers = parts.iter().map(|part| part.parse().ok());
        let numbers = numbers.collect::<Option<Vec<u32>>>()?;
        let order = self.locale.date_order;
        let (year, first, second) = match (numbers[..].len(), order) {
            (3, DateOrder::YearMonthDay) => (Some(0), numbers[1], numbers[2]),
            (3, _) => (Some(2), numbers[0], numbers[1]),
            // With four numbers Notes takes the first two.
            (2 | 4, _) => (None, numbers[0], numbers[1]),
            _ => return None,
        };
        let (month, day) = match order {
            DateOrder::DayMonthYear => (second, first),
            _ => (first, second),
        };
        let year = match year {
            Some(index) => match (parts[index].len(), i64::from(numbers[index])) {
                (1 | 2, year @ 0..=49) => 2000 + year,
                (1 | 2, year) => 1900 + year,
                (_, year @ 1..=9999) => year,
                _ => return None,
            },
            None => {
                self.relative = true;
                civil_from_julian(self.today).0
            }
        };
        valid_day(year, month.into(), day.into())
    }

    /// A time zone at the start of the rest, and the length of its name.
    fn zone(&self) -> Option<(Zone, usize)> {
        let is_letter = |c: char| c.is_ascii_alphanumeric();
        let end = self.rest.find(|c| !is_letter(c)).unwrap_or(self.rest.len());
        // The name of a day may follow at once.
        let day = |end: &usize| day_word(&self.rest[*end..]).is_some();
        let end = (1..end).find(day).unwrap_or(end);
        let after = &self.rest[end..];
        let ends = !after.starts_with(|c: char| c == '.' || c.is_alphanumeric());
        let zone = self.locale.zone_of_constant(&self.rest[..end])?;
        (ends || day_word(after).is_some()).then_some((zone, end))
    }
}

impl Moment {
    fn local(self) -> Local {
        let (day, ticks) = (self.day, self.ticks);
        Local { day, ticks }
    }
}

/// `AM` or `PM` at the start of a text. Is it PM?
fn half_of_day(text: &str) -> Option<bool> {
    let word = text.get(..2)?;
    let is_afternoon = word.eq_ignore_ascii_case("pm");
    (is_afternoon || word.eq_ignore_ascii_case("am")).then_some(is_afternoon)
}

/// The name of a day at the start of a text: its distance from today, and the
/// length of the name.
fn day_word(text: &str) -> Option<(i64, usize)> {
    let is_start = |name: &str| {
        let word = text.get(..name.len());
        word.is_some_and(|word| word.eq_ignore_ascii_case(name))
    };
    let found = DAYS.iter().find(|(name, _)| is_start(name))?;
    Some((found.1, found.0.len()))
}

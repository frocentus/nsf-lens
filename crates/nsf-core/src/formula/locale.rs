//! Regional settings: how numbers and dates look in formulas and texts.

use crate::time::{civil_from_days, days_from_civil};
use crate::{TimeEntry, Timedate};

/// Regional settings of the computer Notes would run on. Formulas depend on
/// them: the constant `1.5` is written `1,5` with German settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locale {
    pub decimal: char,
    /// Between groups of three digits, for the format `,` of `@Text`.
    pub thousands: char,
    pub date_order: DateOrder,
    pub date_separator: char,
    pub time_separator: char,
    /// `14:30` instead of `02:30 PM`.
    pub clock_24: bool,
    /// Currency sign with the space next to it, such as `$` or `€ `.
    pub currency: String,
    /// What the format `S3` of `@Text` calls yesterday, today and tomorrow.
    pub near_days: [String; 3],
    /// The local time zone. Moments are shown in it.
    pub zone: Zone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    MonthDayYear,
    DayMonthYear,
    YearMonthDay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone {
    /// Minutes that standard time is ahead of UTC, in steps of 15.
    pub minutes_east: i32,
    pub summer_time: SummerTime,
}

/// When clocks are one hour ahead of standard time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummerTime {
    Never,
    /// From the last Sunday in March to the last Sunday in October.
    Europe,
    /// From the second Sunday in March to the first Sunday in November.
    NorthAmerica,
}

impl Locale {
    /// Settings for the United States, with times in UTC.
    pub fn us() -> Self {
        Self {
            decimal: '.',
            thousands: ',',
            date_order: DateOrder::MonthDayYear,
            date_separator: '/',
            time_separator: ':',
            clock_24: false,
            currency: "$".into(),
            near_days: ["Yesterday", "Today", "Tomorrow"].map(String::from),
            zone: Zone::UTC,
        }
    }

    /// Settings for Germany, with Central European Time.
    pub fn german() -> Self {
        Self {
            decimal: ',',
            thousands: '.',
            date_order: DateOrder::DayMonthYear,
            date_separator: '.',
            time_separator: ':',
            clock_24: true,
            currency: "€ ".into(),
            near_days: ["Gestern", "Heute", "Morgen"].map(String::from),
            zone: Zone::CENTRAL_EUROPE,
        }
    }

    /// A number as Notes writes it without a format: up to 15 digits, large
    /// and very small ones with an exponent.
    pub(super) fn number(&self, value: f64) -> String {
        if !value.is_finite() {
            return "@ERROR".into();
        }
        let size = value.abs();
        if size != 0.0 && !(1.000001e-13..1e15).contains(&size) {
            return self.scientific(value, 10);
        }
        let digits = format!("{size:.14e}");
        let exponent = digits.split_once('e').and_then(|d| d.1.parse().ok());
        let decimals = (14 - exponent.unwrap_or(0i32)).clamp(0, 15);
        let mut text = format!("{value:.*}", decimals as usize);
        if text.contains('.') {
            text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
        }
        match text.as_str() {
            "-0" => "0".into(),
            _ => text.replace('.', &self.decimal.to_string()),
        }
    }

    /// A date value the way it is written in a constant or by `@Text`.
    pub(super) fn time(&self, time: Timedate) -> String {
        let local = Local::new(time, self.zone);
        let day = local.day.map(|day| self.date(day));
        let ticks = local.ticks.map(|ticks| self.clock(ticks, true));
        let parts: Vec<String> = day.into_iter().chain(ticks).collect();
        parts.join(" ")
    }

    pub(super) fn entry(&self, entry: TimeEntry) -> String {
        match entry {
            TimeEntry::One(time) => self.time(time),
            TimeEntry::Range(from, to) => format!("{} - {}", self.time(from), self.time(to)),
        }
    }

    pub(super) fn date(&self, day: i64) -> String {
        let (y, m, d) = civil_from_julian(day);
        let s = self.date_separator;
        match self.date_order {
            DateOrder::MonthDayYear => format!("{m:02}{s}{d:02}{s}{y:04}"),
            DateOrder::DayMonthYear => format!("{d:02}{s}{m:02}{s}{y:04}"),
            DateOrder::YearMonthDay => format!("{y:04}{s}{m:02}{s}{d:02}"),
        }
    }

    pub(super) fn clock(&self, ticks: i64, seconds: bool) -> String {
        let s = self.time_separator;
        let (hour, minute, second) = (ticks / 360_000, ticks / 6000 % 60, ticks / 100 % 60);
        let shown = match self.clock_24 {
            true => hour,
            false => (hour + 11) % 12 + 1,
        };
        let mut text = format!("{shown:02}{s}{minute:02}");
        if seconds {
            text += &format!("{s}{second:02}");
        }
        if !self.clock_24 {
            text += if hour < 12 { " AM" } else { " PM" };
        }
        text
    }

    /// The day without its year or without its day of the month.
    pub(super) fn date_parts(&self, day: i64, with_day: bool, with_year: bool) -> String {
        let (y, m, d) = civil_from_julian(day);
        let day = with_day.then(|| format!("{d:02}"));
        let year = with_year.then(|| format!("{y:04}"));
        let month = Some(format!("{m:02}"));
        let parts = match self.date_order {
            DateOrder::MonthDayYear => [month, day, year],
            DateOrder::DayMonthYear => [day, month, year],
            DateOrder::YearMonthDay => [year, month, day],
        };
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        parts.join(&self.date_separator.to_string())
    }

    /// `1.50E+03`, with at least two digits in the exponent.
    pub(super) fn scientific(&self, value: f64, decimals: usize) -> String {
        let (digits, exponent) = significant(value);
        let exponent = if value == 0.0 { 0 } else { exponent };
        let mantissa = round_digits(&digits, 1, decimals);
        // Notes writes no digit before the decimal sign of 0.
        let mantissa = match value == 0.0 {
            true => mantissa.replacen('0', "", 1),
            false => mantissa,
        };
        let mark = if value == 0.0 && decimals == 0 {
            "."
        } else {
            ""
        };
        let mantissa = (mantissa + mark).replace('.', &self.decimal.to_string());
        let minus = if value < 0.0 { "-" } else { "" };
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{minus}{mantissa}E{sign}{:02}", exponent.abs())
    }

    /// A number with a fixed number of decimals.
    pub(super) fn fixed(&self, value: f64, decimals: usize) -> String {
        let (digits, exponent) = significant(value);
        let text = round_digits(&digits, i64::from(exponent) + 1, decimals);
        let zero = !text.contains(|c: char| ('1'..='9').contains(&c));
        let minus = if value < 0.0 && !zero { "-" } else { "" };
        format!("{minus}{}", text.replace('.', &self.decimal.to_string()))
    }
}

/// The first 15 digits of a number, which is all that Notes shows, and the
/// exponent of the first one.
fn significant(value: f64) -> (String, i32) {
    let text = format!("{:.14e}", value.abs());
    let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    (digits.replace('.', ""), exponent.parse().unwrap_or(0))
}

/// Writes digits with the decimal point behind the first `whole` of them and
/// rounds half up.
fn round_digits(digits: &str, whole: i64, decimals: usize) -> String {
    let digit = |index: i64| {
        let index = usize::try_from(index).ok();
        let digit = index.and_then(|i| digits.as_bytes().get(i));
        digit.map_or(0, |d| d - b'0')
    };
    let first = whole.min(1) - 1;
    let end = whole + decimals as i64;
    // From the last digit to the first one.
    let mut carry = digit(end) >= 5;
    let mut result = Vec::new();
    for index in (first.min(whole - 1)..end).rev() {
        let value = digit(index) + u8::from(carry);
        carry = value == 10;
        if index == whole - 1 && decimals > 0 {
            result.push('.');
        }
        result.push(char::from(b'0' + value % 10));
    }
    if carry {
        result.push('1');
    }
    result.into_iter().rev().collect()
}

/// Julian day of 1 January 1970.
const UNIX_EPOCH_DAY: i64 = 2_440_588;

/// Julian day of 14 September 1752, from which on Notes uses the Gregorian
/// calendar. Dates before it are written in the Julian one.
const GREGORIAN_FROM: i64 = 2_361_222;

/// Julian day of 1 March of the year 0 in the Julian calendar.
const JULIAN_CALENDAR_START: i64 = 1_721_118;

pub(super) fn civil_from_julian(day: i64) -> (i64, u32, u32) {
    if day >= GREGORIAN_FROM {
        return civil_from_days(day - UNIX_EPOCH_DAY);
    }
    // Years start in March here, so that the leap day is the last one.
    let day = day - JULIAN_CALENDAR_START;
    let year = (4 * day + 3).div_euclid(1461);
    let day_of_year = day - (1461 * year).div_euclid(4);
    let month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month + 2) / 5 + 1) as u32;
    let month = if month < 10 { month + 3 } else { month - 9 } as u32;
    (year + i64::from(month <= 2), month, day)
}

/// The day may lie outside the month, it is counted on from its first day.
pub(super) fn julian_from_civil(year: i64, month: u32, day: u32) -> i64 {
    if (year, month, day) >= (1752, 9, 14) {
        return days_from_civil(year, month, day) + UNIX_EPOCH_DAY;
    }
    let years = year - i64::from(month <= 2);
    let day_of_year = i64::from((153 * ((month + 9) % 12) + 2) / 5 + day) - 1;
    JULIAN_CALENDAR_START + years * 365 + years.div_euclid(4) + day_of_year
}

/// The day of a date that exists.
pub(super) fn valid_day(year: i64, month: i64, day: i64) -> Option<i64> {
    let month = u32::try_from(month).ok().filter(|m| (1..=12).contains(m))?;
    let day = u32::try_from(day).ok().filter(|d| (1..=31).contains(d))?;
    let year = Some(year).filter(|y| (1..=32_767).contains(y))?;
    let julian = julian_from_civil(year, month, day);
    (civil_from_julian(julian) == (year, month, day)).then_some(julian)
}

/// A TIMEDATE taken apart: the day and the hundredths of a second since
/// midnight, both in local time. Either part may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Local {
    /// Julian day number.
    pub day: Option<i64>,
    pub ticks: Option<i64>,
}

const NO_DAY: u32 = 0x00FF_FFFF;
pub(super) const TICKS_PER_DAY: i64 = 8_640_000;

impl Local {
    pub const EMPTY: Self = Self {
        day: None,
        ticks: None,
    };

    pub fn new(time: Timedate, zone: Zone) -> Self {
        let day = i64::from(time.inner_1 & NO_DAY);
        let ticks = i64::from(time.inner_0);
        let day = (day != i64::from(NO_DAY)).then_some(day);
        let ticks = (ticks < TICKS_PER_DAY).then_some(ticks);
        let (Some(utc_day), Some(utc_ticks)) = (day, ticks) else {
            return Self { day, ticks };
        };
        let moment = utc_day * TICKS_PER_DAY + utc_ticks;
        let local = moment + zone.offset(moment, false);
        Self {
            day: Some(local.div_euclid(TICKS_PER_DAY)),
            ticks: Some(local.rem_euclid(TICKS_PER_DAY)),
        }
    }

    pub fn timedate(self, zone: Zone) -> Timedate {
        let bits = |day: i64| u32::try_from(day).unwrap_or(NO_DAY) & NO_DAY;
        let (day, ticks) = match (self.day, self.ticks) {
            (Some(day), Some(ticks)) => {
                let local = day * TICKS_PER_DAY + ticks;
                let moment = local - zone.offset(local, true);
                let day = bits(moment.div_euclid(TICKS_PER_DAY));
                return Timedate {
                    inner_0: moment.rem_euclid(TICKS_PER_DAY) as u32,
                    inner_1: day | zone.bits(),
                };
            }
            parts => parts,
        };
        Timedate {
            inner_0: ticks.map_or(u32::MAX, |t| t as u32),
            inner_1: day.map_or(u32::MAX, bits),
        }
    }
}

impl Zone {
    /// Is it summer time at a moment?
    pub(super) fn is_summer(self, time: Timedate) -> bool {
        let moment = i64::from(time.inner_1 & NO_DAY) * TICKS_PER_DAY + i64::from(time.inner_0);
        self.offset(moment, false) != i64::from(self.minutes_east) * 6000
    }

    /// Hundredths of a second that local time is ahead of UTC at a moment,
    /// which is given in local time or in UTC.
    fn offset(self, moment: i64, local: bool) -> i64 {
        const HOUR: i64 = 360_000;
        let standard = i64::from(self.minutes_east) * 6000;
        let (year, ..) = civil_from_julian(moment.div_euclid(TICKS_PER_DAY));
        // Sunday of a month as a day: the first one from day `from`.
        let sunday = |month, from| {
            let day = julian_from_civil(year, month, from);
            day + (6 - day.rem_euclid(7)).rem_euclid(7)
        };
        // Both changes in local standard time.
        let (start, end) = match self.summer_time {
            SummerTime::Never => return standard,
            SummerTime::Europe => (
                sunday(3, 25) * TICKS_PER_DAY + HOUR + standard,
                sunday(10, 25) * TICKS_PER_DAY + HOUR + standard,
            ),
            SummerTime::NorthAmerica => (
                sunday(3, 8) * TICKS_PER_DAY + 2 * HOUR,
                sunday(11, 1) * TICKS_PER_DAY + HOUR,
            ),
        };
        let moment = if local { moment } else { moment + standard };
        match (start..end).contains(&moment) {
            true => standard + HOUR,
            false => standard,
        }
    }

    /// How a TIMEDATE names its zone.
    fn bits(self) -> u32 {
        let minutes = self.minutes_east.unsigned_abs();
        let summer = self.summer_time != SummerTime::Never;
        ((minutes / 60) & 0xF) << 24
            | (minutes % 60 / 15) << 28
            | u32::from(self.minutes_east > 0) << 30
            | u32::from(summer) << 31
    }

    pub const UTC: Self = Self {
        minutes_east: 0,
        summer_time: SummerTime::Never,
    };
    pub const CENTRAL_EUROPE: Self = Self {
        minutes_east: 60,
        summer_time: SummerTime::Europe,
    };
}

impl Locale {
    /// The content of a date constant such as `[24.12.2024 18:00]`.
    pub(super) fn parse_constant(&self, text: &str) -> Option<TimeEntry> {
        if let Some((from, to)) = text.split_once(" - ") {
            let part = |text: &str| self.parse_moment(text.trim());
            return Some(TimeEntry::Range(part(from)?, part(to)?));
        }
        self.parse_moment(text).map(TimeEntry::One)
    }

    fn parse_moment(&self, text: &str) -> Option<Timedate> {
        let mut local = Local::EMPTY;
        let mut afternoon = None;
        let mut zone = self.zone;
        for part in text.split_whitespace() {
            match part.to_ascii_uppercase().as_str() {
                "AM" => afternoon = Some(false),
                "PM" => afternoon = Some(true),
                name if self.zone_named(name).is_some() => zone = self.zone_named(name)?,
                _ if part.contains(self.time_separator) && local.ticks.is_none() => {
                    local.ticks = Some(self.parse_clock(part)?);
                }
                _ if local.day.is_none() => local.day = Some(self.parse_date(part)?),
                _ => return None,
            }
        }
        if let Some(afternoon) = afternoon {
            local.ticks = Some(with_half_of_day(local.ticks?, afternoon));
        }
        let complete = local.day.is_some() && local.ticks.is_some();
        // A time without a day has no zone.
        let valid = complete || local != Local::EMPTY && zone == self.zone;
        valid.then(|| local.timedate(zone))
    }

    fn parse_clock(&self, text: &str) -> Option<i64> {
        // Notes ignores fractions of a second.
        let text = text.split(self.decimal).next()?;
        let mut parts = text.split(self.time_separator);
        let hour = number_below(parts.next()?, 24)?;
        let minute = number_below(parts.next()?, 60)?;
        let second = parts
            .next()
            .map_or(Some(0), |text| number_below(text, 60))?;
        let seconds = i64::from((hour * 60 + minute) * 60 + second);
        parts.next().is_none().then_some(seconds * 100)
    }

    /// The time zone with a name such as `EDT` or `ZE3B`. Summer time follows
    /// the rules of the local zone, as in Notes.
    fn zone_named(&self, name: &str) -> Option<Zone> {
        let is = |other: &str| name.eq_ignore_ascii_case(other);
        let zone = |minutes_east, summer: bool| Zone {
            minutes_east,
            summer_time: match summer {
                true => self.zone.summer_time,
                false => SummerTime::Never,
            },
        };
        if let Some((minutes, winter, _)) = ZONES.iter().find(|z| is(z.1) || is(z.2)) {
            return Some(zone(*minutes, !is(winter)));
        }
        let name = name.to_ascii_uppercase();
        let (sign, rest) = match (name.strip_prefix("ZE"), name.strip_prefix("ZW")) {
            (Some(rest), _) => (1, rest),
            (_, Some(rest)) => (-1, rest),
            _ => return None,
        };
        let (hours, half) = match rest.strip_suffix('B') {
            Some(hours) => (hours, 30),
            None => (rest, 0),
        };
        let minutes = sign * (number_below(hours, 15)? as i32 * 60 + half);
        Some(match minutes == self.zone.minutes_east {
            true => self.zone,
            false => zone(minutes, false),
        })
    }

    fn parse_date(&self, text: &str) -> Option<i64> {
        let parts: Vec<&str> = text.split(self.date_separator).collect();
        let [a, b, c] = parts[..] else {
            return None;
        };
        let (year, month, day) = match self.date_order {
            DateOrder::MonthDayYear => (c, a, b),
            DateOrder::DayMonthYear => (c, b, a),
            DateOrder::YearMonthDay => (a, b, c),
        };
        let digits = year.len();
        let year = match (digits, number_below(year, 10_000)?) {
            (1 | 2, year @ 0..=49) => 2000 + year,
            (1 | 2, year) => 1900 + year,
            (3 | 4, year) => year,
            _ => return None,
        };
        let month = number_below(month, 13)?;
        let day = number_below(day, 32)?;
        valid_day(year.into(), month.into(), day.into())
    }
}

fn number_below(text: &str, limit: u32) -> Option<u32> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let number: u32 = digits.then(|| text.parse().ok())??;
    (number < limit).then_some(number)
}

/// Names of the months in English and German; three letters are enough.
const MONTHS: [[&str; 12]; 2] = [
    [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ],
    [
        "januar",
        "februar",
        "märz",
        "april",
        "mai",
        "juni",
        "juli",
        "august",
        "september",
        "oktober",
        "november",
        "dezember",
    ],
];

impl Locale {
    /// A number at the start of a text. What follows it does not matter, but
    /// `%` divides by 100.
    pub(super) fn parse_number(&self, text: &str) -> Option<f64> {
        self.read_number(text).map(|(value, _)| value)
    }

    /// The number that a text consists of.
    pub(crate) fn parse_whole_number(&self, text: &str) -> Option<f64> {
        let (value, rest) = self.read_number(text)?;
        rest.trim().is_empty().then_some(value)
    }

    /// The number at the start of a text and the rest of the text.
    fn read_number(&self, text: &str) -> Option<(f64, String)> {
        let text = text.trim_start();
        let mut number = String::new();
        let mut rest = text.chars().peekable();
        if let Some(sign @ ('-' | '+')) = rest.peek().copied() {
            rest.next();
            number.push(sign);
        }
        let whole = take_digits(&mut rest, &mut number);
        // Groups of three digits belong together.
        let is_group = |c: char| c == self.thousands || c == ' ' && self.thousands == '\u{a0}';
        while whole && rest.peek().copied().is_some_and(is_group) {
            let (mut after, mut group) = (rest.clone(), String::new());
            after.next();
            if !take_digits(&mut after, &mut group) || group.len() != 3 {
                break;
            }
            number += &group;
            rest = after;
        }
        let mut decimals = false;
        if rest.peek() == Some(&self.decimal) {
            rest.next();
            number.push('.');
            decimals = take_digits(&mut rest, &mut number);
        }
        if !whole && !decimals {
            return None;
        }
        let mut after = rest.clone();
        if matches!(after.next(), Some('e' | 'E')) {
            let mut exponent = String::from("e");
            if let Some(sign @ ('-' | '+')) = after.peek().copied() {
                after.next();
                exponent.push(sign);
            }
            if take_digits(&mut after, &mut exponent) {
                number += &exponent;
                rest = after;
            }
        }
        let value: f64 = number.parse().ok()?;
        let value = match rest.next_if_eq(&'%') {
            Some(_) => value / 100.0,
            None => value,
        };
        value.is_finite().then(|| (value, rest.collect()))
    }

    /// A date, a time or both somewhere in a text, or a range of them. Notes
    /// looks for numbers and names of months and ignores everything else.
    pub(super) fn parse_time(&self, text: &str, now: Timedate) -> Result<TimeEntry, NoTime> {
        let is_part = |text: &str| text.contains(['.', '/', ':']);
        let range = text.split_once(" - ").or_else(|| {
            let parts = text.split_once('-')?;
            (is_part(parts.0) && is_part(parts.1)).then_some(parts)
        });
        let (from, to) = match range {
            Some((from, to)) if !to.trim().is_empty() => {
                (self.find_time(from, now)?, self.find_time(to, now)?)
            }
            _ => {
                return Ok(TimeEntry::One(
                    self.find_time(text, now)?.timedate(self.zone),
                ))
            }
        };
        // `1.2.2020 10:00 - 11:00` means the same day.
        let day = to.day.or(from.day.filter(|_| from.ticks.is_some()));
        let to = Local { day, ..to };
        Ok(TimeEntry::Range(
            from.timedate(self.zone),
            to.timedate(self.zone),
        ))
    }

    fn find_time(&self, text: &str, now: Timedate) -> Result<Local, NoTime> {
        let today = Local::new(now, self.zone).day.ok_or(NoTime::Invalid)?;
        let mut found = Parts::default();
        let characters: Vec<char> = text.chars().collect();
        let mut place = 0;
        while let Some(&c) = characters.get(place) {
            let rest = &characters[place..];
            let size = if c.is_ascii_digit() {
                self.read_numbers(rest, &mut found)?
            } else if c.is_alphabetic() {
                let word: String = rest.iter().take_while(|c| c.is_alphabetic()).collect();
                // Names of time zones may end with a number.
                let name = rest.iter().take_while(|c| c.is_alphanumeric());
                match self.zone_named(&name.collect::<String>()) {
                    Some(zone) => found.zone = Some(zone),
                    None => found.read_word(&word.to_lowercase(), today)?,
                }
                match found.zone {
                    Some(_) => rest.iter().take_while(|c| c.is_alphanumeric()).count(),
                    None => word.chars().count(),
                }
            } else {
                1
            };
            place += size;
        }
        let zone = found.zone.unwrap_or(self.zone);
        let local = found.resolve(self, today)?;
        match (local.day, local.ticks) {
            (Some(_), Some(_)) => Ok(Local::new(local.timedate(zone), self.zone)),
            _ if zone == self.zone => Ok(local),
            _ => Err(NoTime::Unknown),
        }
    }

    /// Reads a clock time such as `10:30:15`, or else a single number.
    /// Returns how many characters that took.
    fn read_numbers(&self, text: &[char], found: &mut Parts) -> Result<usize, NoTime> {
        let is_clock = |c: &&char| c.is_ascii_digit() || **c == self.time_separator;
        let clock: String = text.iter().take_while(is_clock).collect();
        let after = text.get(clock.len());
        let fields: Vec<&str> = clock.split(self.time_separator).collect();
        if fields.len() > 1 && found.clock.is_none() && after != Some(&'.') {
            let bounds = [24, 60, 61, 100];
            let fields = fields.iter().enumerate();
            let fields = fields.map(|(i, text)| number_below(text, *bounds.get(i)?));
            if let Some(fields) = fields.collect::<Option<Vec<u32>>>() {
                let field = |index: usize| i64::from(fields.get(index).copied().unwrap_or(0));
                let seconds = (field(0) * 60 + field(1)) * 60 + field(2);
                found.clock = Some(seconds * 100 + field(3));
                return Ok(clock.len());
            }
        }
        let number: String = text.iter().take_while(|c| c.is_ascii_digit()).collect();
        let value = number_below(&number, 10_000).ok_or(NoTime::Invalid)?;
        found.numbers.push((value, number.len()));
        Ok(number.len())
    }
}

/// Why there is no time in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoTime {
    /// Notes does not find one either.
    Invalid,
    /// Notes may find one, but how is not known.
    Unknown,
}

/// What was found in a text that names a time.
#[derive(Debug, Default)]
struct Parts {
    /// Values and numbers of digits
    numbers: Vec<(u32, usize)>,
    month: Option<u32>,
    /// `today` and its neighbours
    day: Option<i64>,
    clock: Option<i64>,
    afternoon: Option<bool>,
    zone: Option<Zone>,
}

impl Parts {
    fn read_word(&mut self, word: &str, today: i64) -> Result<(), NoTime> {
        match word {
            "today" | "heute" => self.day = Some(today),
            "yesterday" | "gestern" => self.day = Some(today - 1),
            "tomorrow" | "morgen" => self.day = Some(today + 1),
            "am" => self.afternoon = Some(false),
            "pm" => self.afternoon = Some(true),
            _ => {
                let mut names = MONTHS.iter().flat_map(|names| names.iter().enumerate());
                let month = names.find(|(_, name)| name.starts_with(word));
                match (month, word.chars().count()) {
                    (Some((month, _)), 3..) => self.month = Some(month as u32 + 1),
                    // Notes takes some of these for a month and others not.
                    (Some(_), _) => return Err(NoTime::Unknown),
                    _ if word.starts_with("jänner") => self.month = Some(1),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn resolve(mut self, locale: &Locale, today: i64) -> Result<Local, NoTime> {
        // Three numbers are a date, a fourth one is the hour.
        let dated = self.day.is_some();
        let most = match (dated, self.month) {
            (true, _) => 0,
            (_, Some(_)) => 2,
            _ => 3,
        };
        let hour = self.numbers.len() == most + 1 || self.numbers.len() == 1 && !dated;
        if self.clock.is_none() && hour && (self.afternoon.is_some() || self.numbers.len() > 1) {
            let hour = self.numbers.pop().filter(|n| n.0 < 24);
            self.clock = Some(i64::from(hour.ok_or(NoTime::Invalid)?.0) * 360_000);
        }
        if let Some((clock, afternoon)) = self.clock.zip(self.afternoon) {
            self.clock = Some(with_half_of_day(clock, afternoon));
        }
        if self.numbers.len() > most {
            return Err(NoTime::Invalid);
        }
        let day = match (self.day, self.numbers.is_empty() && self.month.is_none()) {
            (Some(day), _) => Some(day),
            (None, true) => None,
            (None, false) => Some(self.find_day(locale, today)?),
        };
        match day.is_none() && self.clock.is_none() {
            true => Err(NoTime::Invalid),
            false => Ok(Local {
                day,
                ticks: self.clock,
            }),
        }
    }

    /// Decides which number is the day, the month and the year.
    fn find_day(&self, locale: &Locale, today: i64) -> Result<i64, NoTime> {
        let (this_year, this_month, _) = civil_from_julian(today);
        let is_day = |n: (u32, usize)| (1..=31).contains(&n.0);
        let is_month = |n: (u32, usize)| (1..=12).contains(&n.0);
        let year = |n: (u32, usize)| match n {
            (year @ 0..=49, 1 | 2) => Ok(2000 + i64::from(year)),
            (year, 1 | 2) => Ok(1900 + i64::from(year)),
            // Notes takes 100 for 2000 in some places.
            (100..=199, 3) => Err(NoTime::Unknown),
            (year, _) => Ok(i64::from(year)),
        };
        let day_first = locale.date_order == DateOrder::DayMonthYear;
        let (year, month, day) = match (self.month, &self.numbers[..]) {
            (Some(month), []) => (this_year, month, 1),
            (Some(month), [n]) if is_day(*n) => (this_year, month, n.0),
            (Some(month), [n]) => (year(*n)?, month, 1),
            (Some(month), [a, b]) if is_day(*a) => (year(*b)?, month, a.0),
            (Some(month), [a, b]) => (year(*a)?, month, b.0),
            (None, [n]) if is_day(*n) => (this_year, this_month, n.0),
            (None, [n]) => (year(*n)?, this_month, 1),
            (None, [a, b]) => {
                let (day, month) = if day_first { (*a, *b) } else { (*b, *a) };
                match (is_day(day), is_month(month)) {
                    (true, true) => (this_year, month.0, day.0),
                    _ if is_day(*a) => (year(*b)?, this_month, a.0),
                    _ => (year(*a)?, this_month, b.0),
                }
            }
            (None, &[a, b, c]) if !is_day(a) => {
                // The other two keep their usual order.
                let (day, month) = if day_first { (b, c) } else { (c, b) };
                match is_month(month) {
                    true => (year(a)?, month.0, day.0),
                    false => (year(a)?, day.0, month.0),
                }
            }
            (None, &[a, b, c]) => {
                // Orders by preference: day, month and year.
                let mut orders = [(a, b, c), (a, c, b), (c, a, b), (b, a, c)];
                if !day_first {
                    orders = [(b, a, c), (c, a, b), (a, c, b), (a, b, c)];
                }
                let mut orders = orders.into_iter();
                let order = orders.find(|(day, month, _)| is_day(*day) && is_month(*month));
                let (day, month, last) = order.ok_or(NoTime::Invalid)?;
                (year(last)?, month.0, day.0)
            }
            _ => return Err(NoTime::Invalid),
        };
        valid_day(year, month.into(), day.into()).ok_or(NoTime::Invalid)
    }
}

/// Names of time zones by their minutes to the east of Greenwich, in winter
/// and in summer. All others are called `ZE2`, `ZW1` or `ZE3B`.
const ZONES: [(i32, &str, &str); 11] = [
    (0, "GMT", ""),
    (60, "CET", "CEDT"),
    (-210, "NST", "NDT"),
    (-240, "AST", "ADT"),
    (-300, "EST", "EDT"),
    (-360, "CST", "CDT"),
    (-420, "MST", "MDT"),
    (-480, "PST", "PDT"),
    (-540, "YST", "YDT"),
    (-600, "HST", "HDT"),
    (-660, "BST", "BDT"),
];

/// The name Notes gives a time zone.
pub(super) fn zone_name(minutes_east: i32, summer: bool) -> Option<String> {
    if let Some((_, winter_name, summer_name)) = ZONES.iter().find(|z| z.0 == minutes_east) {
        let name = if summer { summer_name } else { winter_name };
        return (!name.is_empty()).then(|| name.to_string());
    }
    let half = match minutes_east % 60 {
        0 => "",
        30 | -30 => "B",
        _ => return None,
    };
    let side = if minutes_east > 0 { 'E' } else { 'W' };
    let name = format!("Z{side}{}{half}", minutes_east.abs() / 60);
    (!summer).then_some(name)
}

/// Moves the digits that come next to `number`; were there any?
fn take_digits(rest: &mut std::iter::Peekable<std::str::Chars<'_>>, number: &mut String) -> bool {
    let before = number.len();
    while let Some(digit) = rest.next_if(char::is_ascii_digit) {
        number.push(digit);
    }
    number.len() > before
}

/// 12 AM is midnight. PM changes nothing after noon.
fn with_half_of_day(ticks: i64, afternoon: bool) -> i64 {
    let half = TICKS_PER_DAY / 2;
    match (ticks < half, afternoon) {
        (true, true) => ticks + half,
        (false, false) if ticks < half + 360_000 => ticks - half,
        _ => ticks,
    }
}

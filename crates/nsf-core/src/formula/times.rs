//! Functions for dates and times, and `@Text`.

use super::functions::Call;
use super::locale::{
    civil_from_julian, julian_from_civil, valid_day, zone_name, Local, Locale, NoTime, SummerTime,
    Zone, TICKS_PER_DAY,
};
use super::value::{pairs, FormulaError, Outcome, Problem, Value, MAX_SIZE};
use crate::{FieldKind, TimeEntry, Timedate};

const TICKS_PER_SECOND: i64 = 100;

/// Sunday is 1. Julian day 0 was a Monday.
fn weekday(day: i64) -> i64 {
    (day + 1).rem_euclid(7) + 1
}

fn clock_ticks(hour: i64, minute: i64, second: i64) -> Option<i64> {
    // Second 60 is the next minute.
    let valid = (0..24).contains(&hour) && (0..60).contains(&minute) && (0..=60).contains(&second);
    valid.then_some(((hour * 60 + minute) * 60 + second) * TICKS_PER_SECOND)
}

impl Call<'_> {
    fn locale(&self) -> &Locale {
        &self.settings.locale
    }

    fn local(&self, time: Timedate) -> Local {
        Local::new(time, self.locale().zone)
    }

    fn timedate(&self, local: Local) -> TimeEntry {
        TimeEntry::One(local.timedate(self.locale().zone))
    }

    pub(super) fn time(&self) -> Outcome {
        let zone = self.locale().zone;
        let today = |distance: i64| {
            let now = self.local(self.settings.now);
            let day = Local {
                day: now.day.map(|day| day + distance),
                ticks: None,
            };
            Ok(Value::Time(vec![self.timedate(day)]))
        };
        // A part of each time; -1 if the time does not have it.
        let part = |f: &dyn Fn(Local) -> Option<i64>| {
            let times = self.values[0].times()?.into_iter();
            let parts = times.map(|time| f(self.local(time)).unwrap_or(-1) as f64);
            Ok(Value::Number(parts.collect()))
        };
        match (self.name, self.values) {
            ("Now", []) if self.keywords.is_empty() => Ok(Value::time(self.settings.now)),
            ("Today", []) => today(0),
            ("Yesterday", []) => today(-1),
            ("Tomorrow", []) => today(1),
            ("Year", [_]) => part(&|t| t.day.map(|d| civil_from_julian(d).0)),
            ("Month", [_]) => part(&|t| t.day.map(|d| civil_from_julian(d).1.into())),
            ("Day", [_]) => part(&|t| t.day.map(|d| civil_from_julian(d).2.into())),
            ("Weekday", [_]) => part(&|t| t.day.map(weekday)),
            ("Hour", [_]) => part(&|t| t.ticks.map(|t| t / 360_000)),
            ("Minute", [_]) => part(&|t| t.ticks.map(|t| t / 6000 % 60)),
            ("Second", [_]) => part(&|t| t.ticks.map(|t| t / 100 % 60)),
            ("Date" | "Time", [times]) => {
                if self.name == "Time" && matches!(times, Value::Time(t) if has_range(t)) {
                    return Err(FormulaError::TIME_LIST.into());
                }
                let reduce = |time: Timedate| {
                    let local = self.local(time);
                    let reduced = match self.name {
                        "Date" => Local {
                            ticks: None,
                            ..local
                        },
                        _ => Local { day: None, ..local },
                    };
                    reduced.timedate(zone)
                };
                let Value::Time(entries) = times else {
                    return Err(FormulaError::TIME_EXPECTED.into());
                };
                let reduced = entries.iter().map(|entry| match entry {
                    TimeEntry::One(time) => TimeEntry::One(reduce(*time)),
                    TimeEntry::Range(from, to) => TimeEntry::Range(reduce(*from), reduce(*to)),
                });
                Ok(Value::Time(reduced.collect()))
            }
            ("Date" | "Time", [_, _, _] | [_, _, _, _, _, _]) => {
                let mut n = Vec::new();
                for value in self.values {
                    n.push(value.count()?);
                }
                let local = match (&n[..], self.name) {
                    ([hour, minute, second], "Time") => Local {
                        day: None,
                        ticks: clock_ticks(*hour, *minute, *second),
                    },
                    ([year, month, day], _) => Local {
                        day: valid_day(*year, *month, *day),
                        ticks: None,
                    },
                    _ => {
                        let day = valid_day(n[0], n[1], n[2]);
                        match day.zip(clock_ticks(n[3], n[4], n[5])) {
                            Some((day, ticks)) => Local {
                                day: Some(day),
                                ticks: Some(ticks),
                            },
                            None => Local::EMPTY,
                        }
                    }
                };
                Ok(Value::Time(vec![self.timedate(local)]))
            }
            ("TimeMerge", [days, times]) => {
                let (days, times) = (days.times()?, times.times()?);
                let merged = pairs(&days, &times).take(days.len()).map(|(day, time)| {
                    self.timedate(Local {
                        day: self.local(*day).day,
                        ticks: self.local(*time).ticks,
                    })
                });
                Ok(Value::Time(merged.collect()))
            }
            ("Zone", []) => {
                let summer = zone.summer_time != SummerTime::Never;
                Ok(Value::number(zone_number(zone.minutes_east, summer)))
            }
            ("Zone", [times]) => {
                let number = |time: Timedate| match time.is_date_only() || time.is_time_only() {
                    true => 0.0,
                    false => zone_number(zone_minutes(time), self.own_zone(time).is_summer(time)),
                };
                let times = times.times()?.into_iter();
                Ok(Value::Number(times.map(number).collect()))
            }
            ("GetCurrentTimeZone", []) => {
                let known = KNOWN_ZONES.iter().find(|known| known.zone == zone);
                let known = known.ok_or(Problem::Unsupported)?;
                Ok(Value::text(known.text()))
            }
            // Other formats return a name in the language of Notes.
            ("TimeZoneToText", [zones, format]) if format.first_text()?.starts_with(['S', 's']) => {
                let short = |text: &String| {
                    let known = KNOWN_ZONES.iter().find(|known| known.is_text(text));
                    Ok(known.ok_or(Problem::Unsupported)?.short())
                };
                let short: Result<_, Problem> = zones.texts()?.iter().map(short).collect();
                Ok(Value::Text(short?))
            }
            ("Adjust", [times, changes @ ..]) if changes.len() == 6 => {
                let mut n = [0; 6];
                for (n, value) in n.iter_mut().zip(changes) {
                    *n = value.count()?.clamp(-1_000_000_000, 1_000_000_000);
                }
                let times = times.times()?.into_iter();
                let adjusted = times.map(|time| self.adjust(self.local(time), n));
                Ok(Value::Time(adjusted.collect()))
            }
            ("BusinessDays", [from, to, rest @ ..]) if rest.len() < 3 => {
                let free = match rest.first() {
                    Some(days) => days.numbers()?.iter().map(|n| *n as i64).collect(),
                    None => Vec::new(),
                };
                let mut holidays: Vec<i64> = match rest.get(1) {
                    Some(days) => {
                        let days = days.times()?.into_iter();
                        days.filter_map(|time| self.local(time).day).collect()
                    }
                    None => Vec::new(),
                };
                holidays.sort_unstable();
                holidays.dedup();
                let (from, to) = (from.times()?, to.times()?);
                let counts = pairs(&from, &to).map(|(from, to)| {
                    let days = self.local(*from).day.zip(self.local(*to).day);
                    match days.filter(|(from, to)| from <= to) {
                        Some((from, to)) => business_days(from, to, &free, &holidays) as f64,
                        None => -1.0,
                    }
                });
                Ok(Value::Number(counts.collect()))
            }
            ("TextToTime" | "ToTime", [value]) => {
                let texts = match (value, self.name) {
                    (Value::Time(_), "ToTime") => return Ok(value.clone()),
                    (Value::Number(_), "ToTime") => {
                        return Err(FormulaError::NO_CONVERSION_TO_TIME.into())
                    }
                    _ => value.texts()?,
                };
                let mut times = Vec::new();
                for text in texts {
                    times.push(match self.locale().parse_time(text, self.settings.now) {
                        Ok(time) => time,
                        Err(NoTime::Unknown) => return Err(Problem::Unsupported),
                        Err(NoTime::Invalid) if self.name == "ToTime" => {
                            return Err(FormulaError::NOT_A_TIME.into())
                        }
                        Err(NoTime::Invalid) => TimeEntry::One(Timedate::EMPTY),
                    });
                }
                Ok(Value::Time(times))
            }
            ("TextToNumber" | "ToNumber", [value]) => {
                let texts = match (value, self.name) {
                    (Value::Number(_), "ToNumber") => return Ok(value.clone()),
                    (Value::Time(_), "ToNumber") => {
                        return Err(FormulaError::NO_CONVERSION_TO_NUMBER.into())
                    }
                    _ => value.texts()?,
                };
                let mut numbers = Vec::new();
                for text in texts {
                    numbers.push(match self.locale().parse_number(text) {
                        Some(number) => number,
                        None if self.name == "TextToNumber" => f64::INFINITY,
                        None if text.is_empty() => 0.0,
                        None => return Err(FormulaError::NOT_A_NUMBER.into()),
                    });
                }
                Ok(Value::Number(numbers))
            }
            _ => Err(Problem::Unsupported),
        }
    }

    /// Adds years, months, days, hours, minutes and seconds.
    fn adjust(&self, time: Local, by: [i64; 6]) -> TimeEntry {
        let [years, months, days, hours, minutes, seconds] = by;
        let ticks = ((hours * 60 + minutes) * 60 + seconds) * TICKS_PER_SECOND;
        let zone = self.locale().zone;
        // Days and hours come first, then months, which are counted locally.
        let moved = match (time.day, time.ticks) {
            (Some(_), Some(_)) => {
                // An hour later is another moment, or another wall clock time.
                let zone = if self.has("InLocalTime") {
                    Zone::UTC
                } else {
                    zone
                };
                let moved = add_ticks(time.timedate(zone), days * TICKS_PER_DAY + ticks);
                Local::new(moved, zone)
            }
            (Some(day), None) => Local {
                day: Some(day + days + ticks / TICKS_PER_DAY),
                ticks: None,
            },
            (None, Some(old)) => Local {
                day: None,
                ticks: Some((old + ticks).rem_euclid(TICKS_PER_DAY)),
            },
            (None, None) => Local::EMPTY,
        };
        let add_months = |day: i64| {
            let (year, month, day) = civil_from_julian(day);
            let month = i64::from(month) - 1 + months;
            let year = year + years + month.div_euclid(12);
            let month = month.rem_euclid(12) as u32 + 1;
            // The 31st becomes the last day of a shorter month.
            let next = julian_from_civil(year + i64::from(month == 12), month % 12 + 1, 1);
            julian_from_civil(year, month, day).min(next - 1)
        };
        self.timedate(Local {
            day: moved.day.map(add_months),
            ..moved
        })
    }

    /// `@Explode` of dates: every day of each range.
    pub(super) fn explode_days(&self, entries: &[TimeEntry]) -> Outcome {
        let mut days = Vec::new();
        for entry in entries {
            let (from, to) = match entry {
                TimeEntry::One(time) => (*time, *time),
                TimeEntry::Range(from, to) => (*from, *to),
            };
            let Some((from, to)) = self.local(from).day.zip(self.local(to).day) else {
                continue;
            };
            if to - from > (MAX_SIZE / 100) as i64 {
                return Err(Problem::TooExpensive);
            }
            days.extend((from..=to).map(|day| self.locale().date(day)));
        }
        Ok(Value::Text(days).settle())
    }

    /// `@Text`
    pub(super) fn format(&self) -> Outcome {
        let format = match self.values.get(1) {
            Some(format) => format.first_text()?.to_ascii_uppercase(),
            None => String::new(),
        };
        let locale = self.locale();
        Ok(Value::Text(match &self.values[0] {
            Value::Text(list) => list.clone(),
            Value::Number(list) => {
                let format = NumberFormat::read(&format)?;
                list.iter().map(|n| format.write(*n, locale)).collect()
            }
            Value::Other(FieldKind::NoteRefList, ids) if ids.len() == 18 => {
                let half = |at: usize| Timedate::from_bytes(&ids[at..at + 8]).ok();
                let id = half(2).zip(half(10));
                id.map(|(a, b)| a.notes_hex_id() + &b.notes_hex_id())
                    .into_iter()
                    .collect()
            }
            Value::Time(list) => {
                if format == "*" {
                    let internal =
                        |time: &Timedate| format!("{:08X}:{:08X}", time.inner_1, time.inner_0);
                    let list = list.iter().map(|entry| match entry {
                        TimeEntry::One(time) => internal(time),
                        range => locale.entry(*range),
                    });
                    return Ok(Value::Text(list.collect()));
                }
                let format = TimeFormat::read(&format)?;
                let mut texts = Vec::new();
                for entry in list {
                    texts.push(match entry {
                        TimeEntry::One(time) => self.write_time(*time, &format)?,
                        TimeEntry::Range(from, to) => {
                            let from = self.write_time(*from, &format)?;
                            let to = self.write_time(*to, &format)?;
                            match from.is_empty() && to.is_empty() {
                                true => from,
                                false => format!("{from} - {to}"),
                            }
                        }
                    });
                }
                texts
            }
            _ => return Err(Problem::Unsupported),
        }))
    }

    /// The time zone a TIMEDATE names. Notes applies the local rules for summer
    /// time to all zones that have it.
    fn own_zone(&self, time: Timedate) -> Zone {
        Zone {
            minutes_east: zone_minutes(time),
            summer_time: match time.inner_1 >> 31 {
                1 => self.locale().zone.summer_time,
                _ => SummerTime::Never,
            },
        }
    }

    fn write_time(&self, time: Timedate, format: &TimeFormat) -> Result<String, Problem> {
        let locale = self.locale();
        let is_moment = !time.is_date_only() && !time.is_time_only();
        // The time zone a moment is shown in: the local one or its own.
        let (zone, summer) = match format.zone {
            0 => (locale.zone, locale.zone.is_summer(time)),
            _ => {
                let own = self.own_zone(time);
                (own, own.is_summer(time))
            }
        };
        let local = Local::new(time, zone);
        let today = self.local(self.settings.now).day;
        let mut day = None;
        let mut near_day = None;
        if let Some(date) = local.day.filter(|_| format.parts != 1) {
            let distance = today.map_or(i64::MAX, |today| date - today);
            let this_year = || {
                let year = |day| civil_from_julian(day).0;
                today.is_some_and(|today| year(today) == year(date))
            };
            match (format.date, distance) {
                (_, -1..=1) if format.parts == 3 => {
                    near_day = locale.near_days.get((distance + 1) as usize).cloned();
                }
                (2, _) => day = Some(locale.date_parts(date, true, false)),
                (3, _) => day = Some(locale.date_parts(date, false, true)),
                (1, _) if this_year() => day = Some(locale.date_parts(date, true, false)),
                _ => day = Some(locale.date(date)),
            }
        }
        let clock = local.ticks.filter(|_| format.parts != 0);
        let mut name = None;
        if clock.is_some() && is_moment && format.zone != 0 {
            let minutes = zone_minutes(time);
            if format.zone == 2 || minutes != locale.zone.minutes_east {
                name = Some(zone_name(minutes, summer).ok_or(Problem::Unsupported)?);
            }
        }
        let clock = clock.map(|ticks| locale.clock(ticks, format.time == 0));
        let parts = [day, clock, name, near_day];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        Ok(parts.join(" "))
    }
}

fn has_range(entries: &[TimeEntry]) -> bool {
    let mut entries = entries.iter();
    entries.any(|entry| matches!(entry, TimeEntry::Range(..)))
}

fn add_ticks(time: Timedate, ticks: i64) -> Timedate {
    const DAY: u32 = 0x00FF_FFFF;
    let moment = i64::from(time.inner_1 & DAY) * TICKS_PER_DAY + i64::from(time.inner_0) + ticks;
    let day = u32::try_from(moment.div_euclid(TICKS_PER_DAY)).unwrap_or(DAY);
    Timedate {
        inner_0: moment.rem_euclid(TICKS_PER_DAY) as u32,
        inner_1: day & DAY | time.inner_1 & !DAY,
    }
}

/// Minutes to the east of Greenwich that a TIMEDATE names.
fn zone_minutes(time: Timedate) -> i32 {
    let hours = (time.inner_1 >> 24 & 0xF) as i32;
    let quarters = (time.inner_1 >> 28 & 3) as i32;
    let minutes = hours * 60 + quarters * 15;
    match time.inner_1 >> 30 & 1 {
        1 => minutes,
        _ => -minutes,
    }
}

/// Days from `from` to `to`, without some weekdays and holidays.
fn business_days(from: i64, to: i64, free: &[i64], holidays: &[i64]) -> i64 {
    let works = |day: i64| !free.contains(&weekday(day));
    let per_week = (0..7).filter(|day| works(from + day)).count() as i64;
    let days = to - from + 1;
    let rest = (0..days % 7).filter(|day| works(from + day)).count() as i64;
    let holidays = holidays.iter().filter(|day| (from..=to).contains(day));
    let holidays = holidays.filter(|day| works(**day)).count() as i64;
    days / 7 * per_week + rest - holidays
}

/// `@Zone` counts hours to the west: -1 for Central Europe. Summer time adds a
/// tenth and minutes count hundredfold, so half past five is 3005.
fn zone_number(minutes_east: i32, summer: bool) -> f64 {
    let minutes = minutes_east.abs();
    let number = f64::from(minutes / 60 + minutes % 60 * 100) + if summer { 0.1 } else { 0.0 };
    match minutes_east > 0 {
        true => -number,
        false => number,
    }
}

/// A time zone in the list of Windows.
struct KnownZone {
    zone: Zone,
    /// The rule for summer time in the text that Notes uses for a zone.
    rule: &'static str,
    /// Position in the list of Windows 11. Other versions have other lists.
    number: u16,
    name: &'static str,
}

/// Several zones of Windows can have the same times. For Central European Time,
/// this is the one of Germany and Austria.
const KNOWN_ZONES: [KnownZone; 2] = [
    KnownZone {
        zone: Zone::UTC,
        rule: "Z=0$DO=0",
        number: 125,
        name: "UTC",
    },
    KnownZone {
        zone: Zone::CENTRAL_EUROPE,
        rule: "Z=-1$DO=1$DL=3 -1 1 10 -1 1",
        number: 137,
        name: "W. Europe",
    },
];

impl KnownZone {
    fn text(&self) -> String {
        format!("{}$ZX={}$ZN={}", self.rule, self.number, self.name)
    }

    /// Does a text mean this zone? The number depends on the computer.
    fn is_text(&self, text: &str) -> bool {
        let rest = text.strip_prefix(self.rule);
        let rest = rest.and_then(|rest| rest.strip_prefix("$ZX="));
        let parts = rest.and_then(|rest| rest.split_once("$ZN="));
        parts.is_some_and(|(number, name)| number.parse::<u16>().is_ok() && name == self.name)
    }

    /// Standard time, even in summer.
    fn short(&self) -> String {
        let minutes = self.zone.minutes_east;
        let sign = if minutes > 0 { '+' } else { '-' };
        let minutes = minutes.abs();
        format!("GMT{sign}{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

/// The format of a number for `@Text`, such as `C,2`.
struct NumberFormat {
    kind: char,
    decimals: usize,
    percent: bool,
    grouped: bool,
    /// Negative numbers in parentheses.
    parentheses: bool,
}

impl NumberFormat {
    fn read(text: &str) -> Result<Self, FormulaError> {
        let mut format = Self {
            kind: 'G',
            decimals: 2,
            percent: false,
            grouped: false,
            parentheses: false,
        };
        let mut digits = String::new();
        for c in text.chars() {
            match c {
                'G' | 'F' | 'S' | 'C' => format.kind = c,
                '%' => format.percent = true,
                ',' => format.grouped = true,
                '(' | ')' => format.parentheses = true,
                c if c.is_ascii_digit() => digits.push(c),
                _ => return Err(FormulaError::NUMBER_FORMAT),
            }
        }
        if !digits.is_empty() {
            let decimals = digits.parse::<usize>().ok().filter(|d| *d <= 15);
            format.decimals = decimals.ok_or(FormulaError::NUMBER_FORMAT)?;
        }
        Ok(format)
    }

    fn write(&self, number: f64, locale: &Locale) -> String {
        if !number.is_finite() {
            return "@ERROR".into();
        }
        let number = if self.percent { number * 100.0 } else { number };
        let text = match self.kind {
            'S' if !self.percent => locale.scientific(number, self.decimals),
            'F' | 'C' if !self.percent => locale.fixed(number, self.decimals),
            _ => locale.number(number),
        };
        let mut text = match self.grouped && !text.contains('E') {
            true => group(&text, locale),
            false => text,
        };
        if self.parentheses {
            if let Some(size) = text.strip_prefix('-') {
                text = format!("({size})");
            }
        }
        if self.percent {
            text.push('%');
        }
        match self.kind {
            'C' if !self.percent => format!("{}{text}", locale.currency),
            _ => text,
        }
    }
}

/// Separates groups of three digits before the decimal sign.
fn group(text: &str, locale: &Locale) -> String {
    let end = text.find(locale.decimal).unwrap_or(text.len());
    let mut result = String::new();
    for (index, c) in text.char_indices() {
        let left = end.saturating_sub(index);
        let inside = index > 0 && !result.ends_with('-');
        if inside && left > 0 && left % 3 == 0 {
            result.push(locale.thousands);
        }
        result.push(c);
    }
    result
}

/// The format of a time for `@Text`, such as `D0S1`.
#[derive(Default)]
struct TimeFormat {
    /// 0 whole date, 1 without this year, 2 without year, 3 without day
    date: u32,
    /// 0 with seconds, 1 without
    time: u32,
    /// 0 in the local time zone, 1 and 2 in the one the time came from, 1 with
    /// its name if it is another zone and 2 always
    zone: u32,
    /// 0 date, 1 time, 2 both, 3 both with words for today and near days
    parts: u32,
}

impl TimeFormat {
    fn read(text: &str) -> Result<Self, FormulaError> {
        let mut format = Self {
            parts: 2,
            ..Self::default()
        };
        let characters: Vec<char> = text.chars().collect();
        // Notes ignores a single character at the end, whatever it is.
        for pair in characters.chunks_exact(2) {
            let digit = pair[1].to_digit(10).ok_or(FormulaError::TIME_FORMAT)?;
            let (field, largest) = match pair[0] {
                'D' => (&mut format.date, 3),
                'T' => (&mut format.time, 1),
                'Z' => (&mut format.zone, 2),
                'S' => (&mut format.parts, 3),
                _ => return Err(FormulaError::TIME_FORMAT),
            };
            if digit > largest {
                return Err(FormulaError::TIME_STRUCTURE);
            }
            *field = digit;
        }
        Ok(format)
    }
}

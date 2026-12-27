//! How numbers, dates and times look, in the columns of views and in fields.

use crate::{decode_lmbcs, encode_lmbcs};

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
pub(crate) const DATES_SIZE: usize = 30;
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
pub(crate) const NUMBERS_SIZE: usize = 52;

pub(crate) fn choices<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<String> = names.map(|n| format!("'{n}'")).collect();
    names.join(", ")
}

/// Splits at commas that are not in quotation marks.
pub(crate) fn split(text: &str) -> Vec<&str> {
    let mut quoted = false;
    let is_end = |c: char| {
        quoted ^= c == '"';
        c == ',' && !quoted
    };
    text.split(is_end).map(str::trim).collect()
}

/// The text in the quotation marks behind a word.
pub(crate) fn quoted<'a>(part: &'a str, word: &str) -> Option<&'a str> {
    let text = part.strip_prefix(word)?.trim();
    let text = text.strip_prefix('"')?.strip_suffix('"')?;
    (!text.contains(['"', '\u{FFFD}'])).then_some(text)
}

/// The bytes that all versions know, if the user decides about dates and times.
pub(crate) const LEFT_TO_THE_USER: [u8; 4] = [0, 0, 0, 2];

/// How numbers look, if this is something special: from the bytes that all versions
/// know and from the block of the newer ones.
pub(crate) fn numbers_text(basic: [u8; 4], own: Option<&[u8]>) -> Option<String> {
    let own = own.filter(|n| n.len() >= NUMBERS_SIZE);
    let basic = own.map_or(&basic[..], |own| &own[2..]);
    let [digits, format, flags, ..] = *basic else {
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

/// The bytes for how numbers look: those that all versions know and a block with more.
pub(crate) fn parse_numbers(text: &str) -> Result<([u8; 4], Vec<u8>), String> {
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
    let mut has_gap = false;
    let (mut flags, mut position) = (0, 0);
    let (mut decimal, mut thousands, mut currency) = (None, None, None);
    for part in &parts[1..] {
        if part.is_empty() {
            has_gap = true;
            continue;
        }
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
            let detail = "how many decimals? One of them is expected, as in 'fixed, 2 decimals'";
            return Err(detail.into());
        }
        (_, Some(None)) => 0,
        (_, Some(Some(digits))) => digits,
    };
    if has_gap {
        return Err("there is a comma without anything behind it".into());
    }
    if matches!(decimals, Some(None)) || format == 0 {
        flags |= ANY_DECIMALS;
    }
    // Notes only uses the currency and its place if the format is an own one. Signs that
    // are missing there are those of the user.
    let is_own = [decimal, thousands, currency].iter().any(Option::is_some) || position != 0;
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
    Ok(([digits, format as u8, flags, 0], out))
}

/// How dates and times look, if this is not left to the settings of the user.
pub(crate) fn dates_text(basic: [u8; 4], own: Option<&[u8]>) -> Option<String> {
    let unknown = || Some("unknown".to_owned());
    let Some(own) = own.filter(|n| n.len() >= DATES_SIZE) else {
        return old_dates_text(basic);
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
fn old_dates_text(basic: [u8; 4]) -> Option<String> {
    if basic == LEFT_TO_THE_USER {
        return None;
    }
    let [date, time, zone, shows] = basic;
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

/// The bytes for how dates and times look: those that all versions know and a block with
/// more.
pub(crate) fn parse_dates(text: &str) -> Result<([u8; 4], Vec<u8>), String> {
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
    Ok(([old_date, old_time, out[22], shows], out))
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

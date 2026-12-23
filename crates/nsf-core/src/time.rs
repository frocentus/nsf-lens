//! Notes TIMEDATE: two little-endian u32 "innards".

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize)]
pub struct Timedate {
    pub inner_0: u32,
    pub inner_1: u32,
}

/// 14 September 1752, the first day Notes counts in the Gregorian calendar.
const FIRST_GREGORIAN_DAY: u32 = 2_361_222;
/// 31 December 9999.
const LAST_DAY: u32 = 5_373_484;
const TICKS_PER_DAY: u32 = 8_640_000;
const NO_DAY: u32 = 0x00FF_FFFF;
/// Julian day of 1 January 1970.
const UNIX_EPOCH_DAY: i64 = 2_440_588;

/// An entry of a date list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeEntry {
    One(Timedate),
    Range(Timedate, Timedate),
}

impl TimeEntry {
    /// Reads a value like [`Timedate::from_iso8601`], or two with `/` between
    /// them as a range.
    pub fn from_iso8601(text: &str) -> Option<Self> {
        Some(match text.split_once('/') {
            Some((start, end)) => {
                Self::Range(Timedate::from_iso8601(start)?, Timedate::from_iso8601(end)?)
            }
            None => Self::One(Timedate::from_iso8601(text)?),
        })
    }
}

impl Timedate {
    /// A date value that contains neither a date nor a time.
    pub const EMPTY: Self = Self {
        inner_0: u32::MAX,
        inner_1: u32::MAX,
    };

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 8 {
            return Err(crate::Error::TooShort {
                structure: "TIMEDATE",
                offset: 0,
                needed: 8,
                available: bytes.len(),
            });
        }
        Ok(Self {
            inner_0: u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            inner_1: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
        })
    }

    /// The on-disk byte order as uppercase hex, used for opaque IDs (DBID/UNID).
    pub fn hex_id(&self) -> String {
        let a = self.inner_0.to_le_bytes();
        let b = self.inner_1.to_le_bytes();
        let mut s = String::with_capacity(16);
        for byte in a.iter().chain(b.iter()) {
            use std::fmt::Write as _;
            let _ = write!(s, "{byte:02X}");
        }
        s
    }

    /// Order Notes uses when displaying a TIMEDATE-shaped identifier in the
    /// client/COM API: the eight on-disk bytes are reversed as one group.
    /// Verified for the two halves of a UniversalID against `NotesDocument.
    /// UniversalID` via COM.
    pub fn notes_hex_id(&self) -> String {
        let a = self.inner_0.to_le_bytes();
        let b = self.inner_1.to_le_bytes();
        let mut raw = [0u8; 8];
        raw[..4].copy_from_slice(&a);
        raw[4..].copy_from_slice(&b);
        raw.reverse();
        let mut s = String::with_capacity(16);
        for byte in raw {
            use std::fmt::Write as _;
            let _ = write!(s, "{byte:02X}");
        }
        s
    }

    /// True for TIMEDATEs whose Julian day and time-of-day are in a plausible
    /// clock range. Opaque identifiers often fail this test.
    pub fn as_clock(&self) -> Option<DecodedTimedate> {
        self.clock_between(2_400_000, 2_550_000)
    }

    fn clock_between(&self, first: u32, last: u32) -> Option<DecodedTimedate> {
        let jdn = self.inner_1 & NO_DAY;
        if !(first..=last).contains(&jdn) || self.inner_0 >= TICKS_PER_DAY {
            return None;
        }
        let east = self.inner_1 & 0x4000_0000 != 0;
        let quarter_hours = ((self.inner_1 >> 28) & 0x3) as i32;
        let hours = ((self.inner_1 >> 24) & 0xF) as i32;
        let abs_minutes = hours * 60 + quarter_hours * 15;
        let tz_offset_minutes = if east { abs_minutes } else { -abs_minutes };
        let unix_seconds_utc =
            (i64::from(jdn) - UNIX_EPOCH_DAY) * 86_400 + i64::from(self.inner_0 / 100);
        Some(DecodedTimedate {
            unix_seconds_utc,
            centiseconds: (self.inner_0 % 100) as u8,
            tz_offset_minutes,
            dst: self.inner_1 & 0x8000_0000 != 0,
        })
    }

    /// A date without a time of day.
    pub fn is_date_only(&self) -> bool {
        self.inner_0 == u32::MAX
            && (FIRST_GREGORIAN_DAY..=LAST_DAY).contains(&(self.inner_1 & NO_DAY))
    }

    /// A time of day without a date. It has no time zone.
    pub fn is_time_only(&self) -> bool {
        self.inner_0 < TICKS_PER_DAY && self.inner_1 & NO_DAY == NO_DAY
    }

    /// The value of a date field: `2024-07-15`, `14:30:05.00`, a moment with
    /// its offset, or nothing for [`Self::EMPTY`].
    ///
    /// `None` for other contents and for days before 14 September 1752, which
    /// Notes counts in the Julian calendar.
    pub fn iso8601(&self) -> Option<String> {
        if *self == Self::EMPTY {
            return Some(String::new());
        }
        if self.is_date_only() {
            let days = i64::from(self.inner_1 & NO_DAY) - UNIX_EPOCH_DAY;
            let (year, month, day) = civil_from_days(days);
            return Some(format!("{year:04}-{month:02}-{day:02}"));
        }
        if self.is_time_only() {
            let secs = self.inner_0 / 100;
            return Some(format!(
                "{:02}:{:02}:{:02}.{:02}",
                secs / 3600,
                secs / 60 % 60,
                secs % 60,
                self.inner_0 % 100
            ));
        }
        self.clock_between(FIRST_GREGORIAN_DAY, LAST_DAY)
            .map(|c| c.iso8601())
    }

    /// A moment from the seconds since 1970, in UTC.
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        let day = seconds.div_euclid(86_400).checked_add(UNIX_EPOCH_DAY)?;
        let day = u32::try_from(day).ok()?;
        (FIRST_GREGORIAN_DAY..=LAST_DAY)
            .contains(&day)
            .then_some(Self {
                inner_0: seconds.rem_euclid(86_400) as u32 * 100,
                inner_1: day,
            })
    }

    /// Reads `2024-07-15`, `14:30`, `14:30:05.12` or a moment such as
    /// `2024-07-15T14:30:05+02:00`, with `Z` for UTC.
    ///
    /// A moment needs its offset from UTC, in steps of a quarter of an hour as
    /// Notes stores it. Years run from 1753 to 9999.
    pub fn from_iso8601(text: &str) -> Option<Self> {
        let Some((date, rest)) = text.split_once('T') else {
            return match text.contains(':') {
                true => Some(Self {
                    inner_0: parse_ticks(text)?,
                    inner_1: u32::MAX,
                }),
                false => Some(Self {
                    inner_0: u32::MAX,
                    inner_1: parse_day(text)?,
                }),
            };
        };
        let (time, zone, offset_minutes) = match rest.strip_suffix('Z') {
            Some(time) => (time, 0, 0),
            None => {
                let (time, offset) = rest.split_at(rest.rfind(['+', '-'])?);
                let (hours, minutes) = offset[1..].split_once(':')?;
                let (hours, minutes) = (digits(hours, 2)?, digits(minutes, 2)?);
                if hours > 14 || minutes > 45 || minutes % 15 != 0 {
                    return None;
                }
                let east = offset.starts_with('+') && hours + minutes > 0;
                let zone = hours << 24 | (minutes / 15) << 28 | u32::from(east) << 30;
                let minutes = i64::from(hours * 60 + minutes);
                (time, zone, if east { minutes } else { -minutes })
            }
        };
        let per_day = i64::from(TICKS_PER_DAY);
        let ticks = i64::from(parse_day(date)?) * per_day + i64::from(parse_ticks(time)?)
            - offset_minutes * 6000;
        let day = u32::try_from(ticks / per_day).ok()?;
        (FIRST_GREGORIAN_DAY..=LAST_DAY)
            .contains(&day)
            .then_some(Self {
                inner_0: (ticks % per_day) as u32,
                inner_1: day | zone,
            })
    }

    /// Monotonic key for fresh-superblock selection (JDN, then time-of-day).
    pub fn sort_key(&self) -> (u32, u32) {
        (self.inner_1 & 0x00FF_FFFF, self.inner_0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct DecodedTimedate {
    pub unix_seconds_utc: i64,
    pub centiseconds: u8,
    pub tz_offset_minutes: i32,
    pub dst: bool,
}

impl DecodedTimedate {
    pub fn iso8601(&self) -> String {
        let local = self.unix_seconds_utc + i64::from(self.tz_offset_minutes) * 60;
        let (year, month, day) = civil_from_days(local.div_euclid(86_400));
        let secs = local.rem_euclid(86_400);
        let sign = if self.tz_offset_minutes >= 0 {
            '+'
        } else {
            '-'
        };
        let abs = self.tz_offset_minutes.unsigned_abs();
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:02}{sign}{:02}:{:02}",
            secs / 3600,
            (secs % 3600) / 60,
            secs % 60,
            self.centiseconds,
            abs / 60,
            abs % 60
        )
    }
}

/// A number of exactly `len` decimal digits.
fn digits(text: &str, len: usize) -> Option<u32> {
    let valid = text.len() == len && text.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| text.parse().ok())?
}

/// The Julian day of `2024-07-15`.
fn parse_day(text: &str) -> Option<u32> {
    let mut parts = text.splitn(3, '-');
    let year = digits(parts.next()?, 4)?;
    let month = digits(parts.next()?, 2)?;
    let day = digits(parts.next()?, 2)?;
    if year < 1753 || !(1..=12).contains(&month) {
        return None;
    }
    let days = days_from_civil(i64::from(year), month, day);
    // A day the month does not have would come back as another date.
    (civil_from_days(days) == (i64::from(year), month, day))
        .then(|| u32::try_from(days + UNIX_EPOCH_DAY).ok())?
}

/// Hundredths of a second since midnight of `14:30`, `14:30:05` or `14:30:05.12`.
fn parse_ticks(text: &str) -> Option<u32> {
    let (text, hundredths) = match text.split_once('.') {
        Some((text, h)) if text.len() == 8 => (text, digits(h, 2)?),
        Some(_) => return None,
        None => (text, 0),
    };
    let mut parts = text.splitn(3, ':');
    let hours = digits(parts.next()?, 2)?;
    let minutes = digits(parts.next()?, 2)?;
    let seconds = parts.next().map_or(Some(0), |s| digits(s, 2))?;
    (hours < 24 && minutes < 60 && seconds < 60)
        .then_some(((hours * 60 + minutes) * 60 + seconds) * 100 + hundredths)
}

/// Days since 1 January 1970 in the Gregorian calendar.
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let years = year - i64::from(month <= 2);
    let day_of_year = i64::from((153 * ((month + 9) % 12) + 2) / 5 + day) - 1;
    let leap_days = years.div_euclid(4) - years.div_euclid(100) + years.div_euclid(400);
    years * 365 + leap_days + day_of_year - 719_468
}

/// Howard Hinnant's civil-from-days algorithm, proleptic Gregorian calendar.
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_notes_timedate() {
        // Lotus C API example: 1996-12-10 14:49:04.00 EST.
        let t = Timedate::from_bytes(&[0xC0, 0xDC, 0x6C, 0, 0xFC, 0x63, 0x25, 0x85]).unwrap();
        let c = t.as_clock().unwrap();
        assert_eq!(c.tz_offset_minutes, -300);
        assert!(c.dst);
        assert!(c.iso8601().starts_with("1996-12-10T14:49:04.00-05:00"));
    }

    #[test]
    fn unix_epoch() {
        let t = Timedate {
            inner_0: 0,
            inner_1: 2_440_588 | 0x4000_0000,
        };
        assert!(t.as_clock().unwrap().iso8601().starts_with("1970-01-01"));
    }

    #[test]
    fn date_values_are_the_ones_notes_stores() {
        // Written by Notes for the same values.
        for (iso, bytes) in [
            ("2024-07-15", [0xFF, 0xFF, 0xFF, 0xFF, 0x5B, 0x8B, 0x25, 0]),
            ("2000-02-29", [0xFF, 0xFF, 0xFF, 0xFF, 0x94, 0x68, 0x25, 0]),
            ("1858-01-01", [0xFF, 0xFF, 0xFF, 0xFF, 0xC1, 0x9D, 0x24, 0]),
            ("9999-12-31", [0xFF, 0xFF, 0xFF, 0xFF, 0x2C, 0xFE, 0x51, 0]),
            ("14:30:05.00", [0x94, 0xA8, 0x4F, 0, 0xFF, 0xFF, 0xFF, 0xFF]),
            (
                "2024-07-15T12:30:05.00+00:00",
                [0x14, 0xAC, 0x44, 0, 0x5B, 0x8B, 0x25, 0],
            ),
            (
                "2024-07-15T07:30:05.00-05:00",
                [0x14, 0xAC, 0x44, 0, 0x5B, 0x8B, 0x25, 0x05],
            ),
            (
                "2024-07-15T18:00:05.00+05:30",
                [0x14, 0xAC, 0x44, 0, 0x5B, 0x8B, 0x25, 0x65],
            ),
            (
                "2999-12-31T23:59:59.00+01:00",
                [0x5C, 0x57, 0x7E, 0, 0x13, 0xFB, 0x2A, 0x41],
            ),
        ] {
            let time = Timedate::from_bytes(&bytes).unwrap();
            assert_eq!(time.iso8601().as_deref(), Some(iso));
            assert_eq!(Timedate::from_iso8601(iso), Some(time), "{iso}");
        }
        assert_eq!(Timedate::EMPTY.iso8601().as_deref(), Some(""));
        // 1 March 1700 in the Julian calendar.
        let old = Timedate::from_bytes(&[0xFF, 0xFF, 0xFF, 0xFF, 0x9B, 0xBC, 0x23, 0]).unwrap();
        assert_eq!(old.iso8601(), None);
    }

    #[test]
    fn every_day_survives_the_conversion() {
        for day in FIRST_GREGORIAN_DAY + 109..=LAST_DAY {
            let date = Timedate {
                inner_0: u32::MAX,
                inner_1: day,
            };
            let iso = date.iso8601().unwrap();
            assert_eq!(Timedate::from_iso8601(&iso), Some(date), "{iso}");
        }
    }

    #[test]
    fn unclear_dates_are_refused() {
        for text in [
            "",
            "2024-02-30",
            "2023-02-29",
            "2024-13-01",
            "2024-00-10",
            "2024-01-00",
            "1752-12-31",
            "24-01-01",
            "+024-01-01",
            "15.07.2024",
            "24:00",
            "14:60",
            "14:30.5",
            "14:30:05.1",
            "2024-07-15T14:30:05",
            "2024-07-15T14:30:05+02",
            "2024-07-15T14:30:05+15:00",
            "2024-07-15T14:30:05+02:10",
            "2024-07-15 14:30:05Z",
            "9999-12-31T23:00:00-02:00",
            "ä:ö",
        ] {
            assert_eq!(Timedate::from_iso8601(text), None, "{text}");
        }
    }

    #[test]
    fn notes_client_identifier_order_reverses_each_eight_byte_half() {
        // Raw note-header first half: 39 90 DE EF 5D 2B 2F 06
        let t = Timedate {
            inner_0: u32::from_le_bytes([0x39, 0x90, 0xDE, 0xEF]),
            inner_1: u32::from_le_bytes([0x5D, 0x2B, 0x2F, 0x06]),
        };
        assert_eq!(t.hex_id(), "3990DEEF5D2B2F06");
        assert_eq!(t.notes_hex_id(), "062F2B5DEFDE9039");
    }
}

//! Notes TIMEDATE: two little-endian u32 "innards".

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize)]
pub struct Timedate {
    pub inner_0: u32,
    pub inner_1: u32,
}

impl Timedate {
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
        let jdn = self.inner_1 & 0x00FF_FFFF;
        if !(2_400_000..=2_550_000).contains(&jdn) || self.inner_0 >= 8_640_000 {
            return None;
        }
        let east = self.inner_1 & 0x4000_0000 != 0;
        let quarter_hours = ((self.inner_1 >> 28) & 0x3) as i32;
        let hours = ((self.inner_1 >> 24) & 0xF) as i32;
        let abs_minutes = hours * 60 + quarter_hours * 15;
        let tz_offset_minutes = if east { abs_minutes } else { -abs_minutes };
        let unix_seconds_utc =
            (i64::from(jdn) - 2_440_588) * 86_400 + i64::from(self.inner_0 / 100);
        Some(DecodedTimedate {
            unix_seconds_utc,
            centiseconds: (self.inner_0 % 100) as u8,
            tz_offset_minutes,
            dst: self.inner_1 & 0x8000_0000 != 0,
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

/// Howard Hinnant's civil-from-days algorithm, proleptic Gregorian calendar.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_097) / 365;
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

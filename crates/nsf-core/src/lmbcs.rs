//! LMBCS (Lotus Multi-Byte Character Set) decoding.
//!
//! Notes stores text with optimization group 1: a byte `>= 0x80` without a
//! prefix is CP850. Other characters carry a group prefix below `0x20`.
//! The rules and the single-byte tables were measured against Notes' own
//! `OSTranslate` (see `docs/validation.md`), not taken from a description.

use crate::lmbcs_tables::*;

const REPLACEMENT: u16 = UNDEFINED;
const GROUP_CONTROL: u8 = 0x0F;
const GROUP_UNICODE: u8 = 0x14;
/// Follows `0x14` when the low byte of the UTF-16 unit is zero.
const UNICODE_ZERO_LOW: u8 = 0xF6;

fn single_byte_table(group: u8) -> Option<&'static [u16; 256]> {
    Some(match group {
        0x01 => &GROUP_01,
        0x02 => &GROUP_02,
        0x03 => &GROUP_03,
        0x04 => &GROUP_04,
        0x05 => &GROUP_05,
        0x06 => &GROUP_06,
        0x08 => &GROUP_08,
        0x0B => &GROUP_0B,
        _ => return None,
    })
}

fn double_byte_encoding(group: u8) -> Option<&'static encoding_rs::Encoding> {
    Some(match group {
        0x10 => encoding_rs::SHIFT_JIS,
        0x11 => encoding_rs::EUC_KR,
        0x12 => encoding_rs::BIG5,
        0x13 => encoding_rs::GBK,
        _ => return None,
    })
}

/// A doubled CJK prefix (`10 10 xx`) introduces a one-byte character.
fn doubled_group_unit(group: u8, byte: u8) -> u16 {
    match (group, byte) {
        (_, 0x20..=0x7E) => u16::from(byte),
        (0x10, 0xA1..=0xDF) => 0xFF61 + u16::from(byte - 0xA1),
        (0x13, 0x80) => 0x20AC,
        _ => REPLACEMENT,
    }
}

/// CP950 user-defined rows, which Notes maps linearly to the private use area.
/// The WHATWG Big5 table assigns other characters to them.
fn big5_user_defined(lead: u8, trail: u8) -> Option<u16> {
    let column = match trail {
        0x40..=0x7E => u16::from(trail - 0x40),
        0xA1..=0xFE => u16::from(trail - 0xA1) + 63,
        _ => return None,
    };
    let (base, first_lead) = match lead {
        0xFA..=0xFE => (0xE000, 0xFA),
        0x8E..=0xA0 => (0xE311, 0x8E),
        0x81..=0x8D => (0xEEB8, 0x81),
        // This block starts in the second half of row C6.
        0xC6..=0xC8 if lead > 0xC6 || trail >= 0xA1 => (0xF6B1 - 63, 0xC6),
        _ => return None,
    };
    Some(base + u16::from(lead - first_lead) * 157 + column)
}

/// Decode LMBCS into UTF-16 units. The flag is false if any sequence was
/// undefined or truncated; such sequences become U+FFFD.
fn decode_units(bytes: &[u8]) -> (Vec<u16>, bool) {
    let mut out = Vec::with_capacity(bytes.len());
    let mut valid = true;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        // NUL is a line break inside Notes text; 0x19 is a system prefix that
        // Notes passes through unchanged.
        if b >= 0x20 || matches!(b, 0 | b'\t' | b'\n' | b'\r' | 0x19) {
            out.push(if b < 0x80 {
                u16::from(b)
            } else {
                GROUP_01[usize::from(b)]
            });
            i += 1;
            continue;
        }
        let rest = &bytes[i + 1..];
        let (unit, used) = if let Some(table) = single_byte_table(b) {
            match rest {
                [c, ..] => (table[usize::from(*c)], 2),
                _ => (REPLACEMENT, 1),
            }
        } else if let Some(encoding) = double_byte_encoding(b) {
            match rest {
                [p, c, ..] if *p == b => (doubled_group_unit(b, *c), 3),
                [lead, trail, ..] if b == 0x12 && big5_user_defined(*lead, *trail).is_some() => {
                    (big5_user_defined(*lead, *trail).unwrap_or(REPLACEMENT), 3)
                }
                [lead, trail, ..] => {
                    let pair = [*lead, *trail];
                    let decoded =
                        encoding.decode_without_bom_handling_and_without_replacement(&pair);
                    let units: Vec<u16> = decoded.iter().flat_map(|s| s.encode_utf16()).collect();
                    match units.split_last() {
                        // A few Big5 pairs map to a base plus combining mark.
                        Some((last, head)) => {
                            out.extend_from_slice(head);
                            (*last, 3)
                        }
                        None => (REPLACEMENT, 3),
                    }
                }
                _ => (REPLACEMENT, 1 + rest.len()),
            }
        } else {
            match (b, rest) {
                (GROUP_CONTROL, [c @ 0x21..=0x7F, ..]) => (u16::from(c - 0x20), 2),
                (GROUP_CONTROL, [c @ 0x80..=0xFF, ..]) => (u16::from(*c), 2),
                (GROUP_CONTROL, [_, ..]) => (REPLACEMENT, 2),
                (GROUP_UNICODE, [UNICODE_ZERO_LOW, hi, ..]) => (u16::from(*hi) << 8, 3),
                (GROUP_UNICODE, [hi, lo, ..]) => (u16::from_be_bytes([*hi, *lo]), 3),
                (GROUP_UNICODE, _) => (REPLACEMENT, 1 + rest.len()),
                _ => (REPLACEMENT, 1),
            }
        };
        valid &= unit != REPLACEMENT;
        out.push(unit);
        i += used;
    }
    (out, valid)
}

/// Decode LMBCS, replacing undefined or truncated sequences with U+FFFD.
/// Embedded NUL bytes (Notes line breaks) are kept as `'\0'`.
pub fn decode_lmbcs(bytes: &[u8]) -> String {
    String::from_utf16_lossy(&decode_units(bytes).0)
}

/// Decode LMBCS only if every sequence is defined.
pub fn try_decode_lmbcs(bytes: &[u8]) -> Option<String> {
    let (units, valid) = decode_units(bytes);
    if !valid {
        return None;
    }
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unprefixed_high_bytes_are_cp850() {
        assert_eq!(
            decode_lmbcs(b"Gr\x81\xE1e \x84\x94\x81 \x8E\x99\x9A"),
            "Grüße äöü ÄÖÜ"
        );
    }

    #[test]
    fn group_prefixes_match_notes() {
        // Byte sequences as written by Notes 14.5 (`OSTranslate`).
        assert_eq!(decode_lmbcs(b"\x03\x80"), "€");
        assert_eq!(decode_lmbcs(b"\x06\x2E\x06\xA7"), "Āž");
        assert_eq!(decode_lmbcs(b"\x05\xA8"), "Ё");
        assert_eq!(decode_lmbcs(b"\x10\x88\xEA\x11\xB0\xA1"), "一가");
        assert_eq!(decode_lmbcs(b"\x10\x10\xA1"), "｡");
        assert_eq!(
            decode_lmbcs(b"\x12\x94\xFB\x12\xC8\xFE"),
            "\u{E758}\u{F848}"
        );
        assert_eq!(decode_lmbcs(b"\x14\xF6\x04"), "\u{0400}");
        assert_eq!(decode_lmbcs(b"\x14\xD8\x3D\x14\xDE\x00"), "😀");
        assert_eq!(decode_lmbcs(b"\x0F\x21\x0F\x9F"), "\u{1}\u{9F}");
    }

    #[test]
    fn line_breaks_survive_and_truncation_is_reported() {
        assert_eq!(try_decode_lmbcs(b"a\0b\tc").as_deref(), Some("a\0b\tc"));
        for cut in [
            &b"x\x03"[..],
            b"x\x10\x88",
            b"x\x14\x04",
            b"x\x14",
            b"x\x07",
        ] {
            assert_eq!(try_decode_lmbcs(cut), None);
            assert_eq!(decode_lmbcs(cut), "x\u{FFFD}");
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic() {
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for tail in [&[][..], &[0x00], &[0x40], &[0xFF, 0x14]] {
                    let mut v = vec![a, b];
                    v.extend_from_slice(tail);
                    let _ = decode_lmbcs(&v);
                }
            }
        }
    }
}

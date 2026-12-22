//! LMBCS (Lotus Multi-Byte Character Set) decoding and encoding.
//!
//! Notes stores text with optimization group 1: a byte `>= 0x80` without a
//! prefix is CP850. Other characters carry a group prefix below `0x20`.
//! The rules and the single-byte tables were measured against Notes' own
//! `OSTranslate` (see `docs/validation.md`), not taken from a description.

use std::collections::HashMap;
use std::sync::OnceLock;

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
                [lead, trail, ..] if notes_double_byte(b, *lead, *trail).is_some() => (
                    notes_double_byte(b, *lead, *trail).unwrap_or(REPLACEMENT),
                    3,
                ),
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

/// Double-byte codes for which Notes differs from the WHATWG tables: the user
/// defined rows of KS X 1001 and GBK codes Notes maps to private use characters.
fn notes_double_byte(group: u8, lead: u8, trail: u8) -> Option<u16> {
    let t = u16::from(trail);
    Some(match (group, lead, trail) {
        (0x11, 0xC9, 0xA1..=0xFE) => 0xE000 + t - 0xA1,
        (0x11, 0xFE, 0xA1..=0xFE) => 0xE05E + t - 0xA1,
        (0x12, 0xA3, 0xC0..=0xE0) => REPLACEMENT,
        (0x12, 0xF9, 0xFE) => 0x2593,
        (0x13, 0xA2, 0xE3) => 0xE76C,
        (0x13, 0xA3, 0xA0) => 0xE5E5,
        (0x13, 0xA6, 0xD9..=0xDF) => 0xE78D + t - 0xD9,
        (0x13, 0xA6, 0xEC | 0xED) => 0xE794 + t - 0xEC,
        (0x13, 0xA6, 0xF3) => 0xE796,
        (0x13, 0xA8, 0xBC) => 0xE7C7,
        (0x13, 0xA8, 0xBF) => 0xE7C8,
        (0x13, 0xA9, 0x89..=0x95) => 0xE7E7 + t - 0x89,
        (0x13, 0xFE, 0x50 | 0x54..=0x6B | 0x6D..=0x75 | 0x77..=0x7E) => 0xE815 + t - 0x50,
        (0x13, 0xFE, 0x80..=0x90 | 0x92..=0xA0) => 0xE844 + t - 0x80,
        _ => return None,
    })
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

/// Prefix groups in the order in which Notes prefers them.
const GROUPS: [u8; 12] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x08, 0x0B, 0x10, 0x11, 0x12, 0x13,
];

/// The code of every character in every group, inverted from the decoder.
fn group_codes() -> &'static HashMap<(u8, u16), [u8; 2]> {
    static CODES: OnceLock<HashMap<(u8, u16), [u8; 2]>> = OnceLock::new();
    CODES.get_or_init(|| {
        let mut codes = HashMap::new();
        for group in GROUPS {
            let double = group >= 0x10;
            for code in 0..=0xFFFFu16 {
                let [a, b] = code.to_be_bytes();
                if !double && a != 0 {
                    break;
                }
                // Of several codes Notes takes the first, except for these.
                if group == 0x10 && matches!(a, 0xED | 0xEE)
                    || group == 0x12 && matches!(code, 0xA2CC | 0xA2CE)
                {
                    continue;
                }
                let (units, valid) = if double {
                    decode_units(&[group, a, b])
                } else {
                    decode_units(&[group, b])
                };
                if let ([unit], true) = (&units[..], valid) {
                    codes.entry((group, *unit)).or_insert([a, b]);
                }
            }
        }
        codes
    })
}

/// Characters Notes stores as UTF-16 although a group contains them.
fn prefers_unicode(unit: u16) -> bool {
    matches!(
        unit,
        0x01CE | 0x01D0 | 0x01D2 | 0x01D4 | 0x01D6 | 0x01D8 | 0x01DA | 0x01DC | 0x0251 | 0x0261
            | 0x037A | 0x05F3 | 0x05F4 | 0x06BA | 0x06BE | 0x06C1 | 0x06D2 | 0x203E | 0x2044
            | 0x224C | 0x2504 | 0x2505 | 0x2667..=0x2669 | 0x266C | 0xF8F5 | 0xF8F7 | 0xF8F8
            | 0xFE30..=0xFE67 | 0xFE69..=0xFE6B
    )
}

/// Symbols of group 2 for which Notes prefers group 0x10.
fn skips_greek_group(unit: u16) -> bool {
    matches!(
        unit,
        0x2015
            | 0x2032
            | 0x2033
            | 0x21D2
            | 0x21D4
            | 0x2200
            | 0x2202
            | 0x2203
            | 0x2207
            | 0x2208
            | 0x220B
            | 0x221A
            | 0x221D
            | 0x221E
            | 0x2220
            | 0x2229..=0x222B | 0x2260 | 0x2261 | 0x2282 | 0x2283 | 0x2286 | 0x2287
    )
}

/// Does a character of group `own` use the group of an earlier character?
fn follows_group(unit: u16, own: u8, last: u8) -> bool {
    match own {
        0x02 => last >= 0x10 && matches!(unit, 0x0391..=0x03C9) && unit != 0x03C6,
        0x03 => last < 0x10,
        0x05 => last >= 0x10 && matches!(unit, 0x0401 | 0x0410..=0x0431 | 0x044F | 0x0451),
        0x06 => last == 0x08,
        0x10.. => last >= 0x10,
        _ => false,
    }
}

/// Encode text the way Notes does (`OSTranslate`).
///
/// Notes cannot represent U+F601 to U+F6FF where they are stored as UTF-16;
/// callers that must not lose text compare with [`decode_lmbcs`].
pub fn encode_lmbcs(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    // Group of the last character with a group prefix. A CP850 byte resets it.
    let mut last = 0u8;
    for unit in text.encode_utf16() {
        let low = unit as u8;
        match unit {
            0 | 0x09 | 0x0A | 0x0D | 0x19 | 0x20..=0x7F => {
                out.push(low);
                continue;
            }
            0x01..=0x1F => {
                out.extend([GROUP_CONTROL, low + 0x20]);
                continue;
            }
            0x80..=0x9F => {
                out.extend([GROUP_CONTROL, low]);
                continue;
            }
            _ => {}
        }
        if let Some(byte) = (0x80..=0xFFu8).find(|&b| GROUP_01[usize::from(b)] == unit) {
            out.push(byte);
            last = 0;
            continue;
        }
        let codes = group_codes();
        let own = GROUPS
            .into_iter()
            .find(|&g| codes.contains_key(&(g, unit)) && !(g == 0x02 && skips_greek_group(unit)));
        let Some(own) = own.filter(|_| !prefers_unicode(unit)) else {
            let [high, low] = unit.to_be_bytes();
            out.extend(match low {
                0 => [GROUP_UNICODE, UNICODE_ZERO_LOW, high],
                _ => [GROUP_UNICODE, high, low],
            });
            continue;
        };
        if own != last && !(codes.contains_key(&(last, unit)) && follows_group(unit, own, last)) {
            last = own;
        }
        let [a, b] = codes[&(last, unit)];
        out.push(last);
        if last >= 0x10 {
            out.push(a);
        }
        out.push(b);
    }
    out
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
    fn encoding_matches_notes() {
        // Byte sequences as written by Notes 14.5 (`OSTranslate`).
        assert_eq!(encode_lmbcs("Grüße\0Ä\tß"), b"Gr\x81\xE1e\0\x8E\t\xE1");
        assert_eq!(
            encode_lmbcs("€–łΩЖ"),
            b"\x03\x80\x01\x29\x06\x88\x02\xD5\x05\xC6"
        );
        assert_eq!(encode_lmbcs("\u{1}\u{9F}"), b"\x0F\x21\x0F\x9F");
        assert_eq!(
            encode_lmbcs("\u{400}😀"),
            b"\x14\xF6\x04\x14\xD8\x3D\x14\xF6\xDE"
        );
        // A Chinese character keeps its group for the next one, "ü" ends that.
        assert_eq!(encode_lmbcs("丂一"), b"\x13\x81\x40\x13\xD2\xBB");
        assert_eq!(encode_lmbcs("丂ü一"), b"\x13\x81\x40\x81\x10\x88\xEA");
    }

    #[test]
    fn encoded_text_decodes_to_itself() {
        for c in ('\0'..='\u{1FFFF}').filter(|c| !matches!(c, '\u{F600}'..='\u{F6FF}' | '\u{FFFD}'))
        {
            for text in [format!("{c}"), format!("丂{c}か{c}ü")] {
                assert_eq!(try_decode_lmbcs(&encode_lmbcs(&text)), Some(text));
            }
        }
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

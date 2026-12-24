//! The order of texts in Notes.
//!
//! Notes compares character by character with a fixed table, in which case and
//! accents already count: `a`, `ä`, `A`, `b`. The table was measured with
//! German settings.

use super::unicode;
use std::cmp::Ordering;

/// Characters in ascending order. All others follow by code point.
const ORDER: &str =
    "'-\u{ad} \u{a0}01¹2²3³456789aAªáÁàÀâÂåÅãÃæÆbBcCçÇdDðÐeEéÉèÈêÊëËfFgGhHiIíÍìÌîÎïÏı\
jJkKlLmMnNñÑoOºóÓòÒôÔõÕøØpPqQrRsStTþÞuUúÚùÙûÛvVwWxXyYýÝÿzZ!\"#$%&()*+,./:;<=>?@[\\]^_`{|}~\
£×¿®¬½¼¡«»©¢¥¤¦µ¯´±¾¶§÷¸°¨·";

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Collation {
    pub ignore_case: bool,
    pub ignore_accents: bool,
    /// By the rules of Unicode instead of the table.
    pub unicode: bool,
}

/// The letter without its accent. `ä`, `ö`, `ü` and `ß` count as two letters
/// and do not appear here.
pub(super) fn base_letter(c: char) -> char {
    let base = match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'å' | 'ã' | 'æ' | 'ª' => 'a',
        'ç' => 'c',
        'ð' => 'd',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ı' => 'i',
        'ñ' => 'n',
        'ó' | 'ò' | 'ô' | 'õ' | 'ø' | 'º' => 'o',
        'ú' | 'ù' | 'û' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => return c,
    };
    match c.is_uppercase() {
        true => base.to_ascii_uppercase(),
        false => base,
    }
}

impl Collation {
    /// A sort key. The empty text has to be sorted separately.
    pub(crate) fn key(self, text: &str) -> Vec<u32> {
        if !self.unicode {
            return self.weights(text).collect();
        }
        // If the case counts, accents always do.
        let levels = match (self.ignore_case, self.ignore_accents) {
            (false, _) => 3,
            (true, false) => 2,
            (true, true) => 1,
        };
        unicode::key(text, levels)
    }

    fn weights(self, text: &str) -> impl Iterator<Item = u32> + '_ {
        let expanded = text.chars().flat_map(|c| {
            let (first, second) = match c {
                'ä' => ('a', Some('e')),
                'ö' => ('o', Some('e')),
                'ü' => ('u', Some('e')),
                'ß' => ('s', Some('s')),
                'Ä' => ('A', Some('E')),
                'Ö' => ('O', Some('E')),
                'Ü' => ('U', Some('E')),
                c => (c, None),
            };
            std::iter::once(first).chain(second)
        });
        expanded.map(move |c| {
            let c = if self.ignore_accents {
                base_letter(c)
            } else {
                c
            };
            let c = match self.ignore_case {
                true => single_case(c, char::to_lowercase),
                false => c,
            };
            let place = ORDER.chars().position(|o| o == c);
            place.map_or(0x1000 + c as u32, |p| p as u32)
        })
    }

    pub fn compare(self, a: &str, b: &str) -> Ordering {
        // The empty text comes last.
        match (a.is_empty(), b.is_empty()) {
            (false, false) => self.weights(a).cmp(self.weights(b)),
            (a, b) => a.cmp(&b),
        }
    }
}

/// Changes the case of a character unless that takes several characters.
pub(super) fn single_case<I: Iterator<Item = char>>(c: char, change: fn(char) -> I) -> char {
    let mut changed = change(c);
    match (changed.next(), changed.next()) {
        (Some(changed), None) => changed,
        _ => c,
    }
}

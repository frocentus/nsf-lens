//! The order of texts in Notes.
//!
//! Notes compares character by character. Western characters have a fixed
//! order, in which case and accents already count: `a`, `ä`, `A`, `b`. All
//! others follow in the order of their codes in LMBCS. The order was measured
//! with German settings.

use super::unicode;
use crate::lmbcs::encode_lmbcs;
use std::cmp::Ordering;
use std::sync::OnceLock;

/// Letters, digits and what comes before them, in ascending order. Characters
/// without `|` between them are equal. The four texts are for sorting by case
/// and accents, without case, without accents, and without both.
#[rustfmt::skip]
const LETTERS: [&str; 4] = [
    "'‘’|-–—|\u{ad}| |\u{a0}|0|1|¹|2|²|3|³|4|5|6|7|8|9|a|A|ª|á|Á|à|À|â|Â|å|Å|ã|Ã|æ|Æ|b|B|c|C|ç\
     |Ç|d|D|ð|Ð|e|E|é|É|è|È|ê|Ê|ë|Ë|f|F|ƒﬁﬂ|g|G|h|H|ħ|Ħ|i|I|í|Í|ì|Ì|î|Î|ï|Ï|ıĳ|Ĳ|j|J|k|K|ĸ|l|L\
     |ŀ|Ŀ|m|M|n|N|ñ|Ñ|ŉŋ|Ŋ|o|O|º|ó|Ó|ò|Ò|ô|Ô|õ|Õ|ø|Ø|œ|Œ|p|P|q|Q|r|R|s|S|š|Š|t|T|ŧ|Ŧ|þ|Þ|u|U|ú\
     |Ú|ù|Ù|û|Û|v|V|w|W|x|X|y|Y|ý|Ý|ÿ|Ÿ|z|Z",
    "'‘’|-–—|\u{ad}| |\u{a0}|0|1|¹|2|²|3|³|4|5|6|7|8|9|Aa|ª|Áá|Àà|Ââ|Åå|Ãã|Ææ|Bb|Cc|Çç|Dd|Ðð|E\
     e|Éé|Èè|Êê|Ëë|Ff|ƒﬁﬂ|Gg|Hh|Ħħ|Ii|Íí|Ìì|Îî|Ïï|ıĲĳ|Jj|Kk|ĸ|Ll|Ŀŀ|Mm|Nn|Ññ|ŉŊŋ|Oo|º|Óó|Òò|Ôô\
     |Õõ|Øø|Œœ|Pp|Qq|Rr|Ss|Šš|Tt|Ŧŧ|Þþ|Uu|Úú|Ùù|Ûû|Vv|Ww|Xx|Yy|Ýý|ÿŸ|Zz",
    "'‘’|-–—|\u{ad}| |\u{a0}|0|1¹|2²|3³|4|5|6|7|8|9|ª|aàáâãåæ|AÀÁÂÃÅÆ|b|B|cç|CÇ|d|D|ð|Ð|eèéêë|\
     EÈÉÊË|fƒﬁﬂ|F|g|G|hħ|HĦ|iìíîïıĳ|IÌÍÎÏĲ|j|J|kĸ|K|lŀ|LĿ|m|M|nñŉŋ|NÑŊ|º|oòóôõøœ|OÒÓÔÕØŒ|p|P|q\
     |Q|r|R|sš|SŠ|tŧ|TŦ|þ|Þ|uùúû|UÙÚÛ|v|V|w|W|x|X|yýÿ|YÝŸ|z|Z",
    "'‘’|-–—|\u{ad}| |\u{a0}|0|1¹|2²|3³|4|5|6|7|8|9|AaªÀÁÂÃÅÆàáâãåæ|Bb|CcÇç|Dd|Ðð|EeÈÉÊËèéêë|F\
     fƒﬁﬂ|Gg|HhĦħ|IiÌÍÎÏìíîïıĲĳ|Jj|Kkĸ|LlĿŀ|Mm|NnÑñŉŊŋ|OoºÒÓÔÕØòóôõøŒœ|Pp|Qq|Rr|SsŠš|TtŦŧ|Þþ|U\
     uÙÚÛùúû|Vv|Ww|Xx|YyÝýÿŸ|Zz",
];

/// Western symbols in ascending order. They follow the letters.
#[rustfmt::skip]
const SYMBOLS: &str =
    "\t\r\u{19}!\"#$%&()*+,./:;<=>?@[\\]^_`{|}~\u{7f}☺☻♥♦♣♠•◘○◙♂♀♪♫☼►◄↕‼▬↨↑↓→←∟↔▲▼˚“…‹›„‚”˙╞╟▌\
     ▐◊⌘╨╤╥╙╘╒╓╫╪╡╢╖╕╜╛╧˘˝˛ˇ†‡™ℓ⌐₤₧£×¿®¬½¼¡«»░▒▓│┤©╣║╗╝¢¥┐└┴┬├─┼╚╔╩╦╠═╬¤┘┌█▄¦▀µ¯´±‗¾¶§÷¸°¨·■";

/// The rank of a character that is behind all others.
const LAST: u32 = 0x4000_0000;
/// Codes in LMBCS that start with this byte belong to western characters.
const GROUP_WESTERN: u8 = 0x01;
/// The same for Central European characters. Only `š` and `Š` are sorted like
/// western ones.
const GROUP_CENTRAL: u8 = 0x06;
const CARONS: [u8; 2] = [0xE6, 0xE7];
/// From here on, two bytes follow.
const GROUP_DOUBLE: u8 = 0x10;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Collation {
    pub ignore_case: bool,
    pub ignore_accents: bool,
    /// By the rules of Unicode instead of the table.
    pub unicode: bool,
}

/// The ranks of the western characters by their codes in LMBCS.
struct Ranks {
    /// Characters of one byte.
    plain: [u32; 256],
    /// Those with [`GROUP_WESTERN`] in front.
    western: [u32; 256],
    carons: [u32; 2],
}

impl Ranks {
    fn new(letters: &str) -> Self {
        let mut ranks = Self {
            plain: [LAST; 256],
            western: [LAST; 256],
            carons: [LAST; 2],
        };
        let symbols = SYMBOLS.chars().map(String::from);
        let classes = letters.split('|').map(String::from).chain(symbols);
        for (class, rank) in classes.zip(0..) {
            for c in class.chars() {
                match encode_lmbcs(c.encode_utf8(&mut [0; 4]))[..] {
                    [code] => ranks.plain[usize::from(code)] = rank,
                    [GROUP_WESTERN, code] => ranks.western[usize::from(code)] = rank,
                    [GROUP_CENTRAL, code] => ranks.carons[usize::from(code - CARONS[0])] = rank,
                    _ => {}
                }
            }
        }
        ranks
    }

    fn of(collation: Collation) -> &'static Self {
        static RANKS: [OnceLock<Ranks>; 4] = [
            OnceLock::new(),
            OnceLock::new(),
            OnceLock::new(),
            OnceLock::new(),
        ];
        let index = usize::from(collation.ignore_case) + 2 * usize::from(collation.ignore_accents);
        RANKS[index].get_or_init(|| Self::new(LETTERS[index]))
    }
}

/// `ä`, `ö`, `ü` and `ß` count as two letters.
fn two_letters(code: u8) -> Option<[u8; 2]> {
    Some(match code {
        0x84 => *b"ae",
        0x94 => *b"oe",
        0x81 => *b"ue",
        0x8E => *b"AE",
        0x99 => *b"OE",
        0x9A => *b"UE",
        0xE1 => *b"ss",
        _ => return None,
    })
}

impl Collation {
    /// A sort key. The empty text has to be sorted separately.
    pub(crate) fn key(self, text: &str) -> Vec<u32> {
        if !self.unicode {
            return self.ranks(text);
        }
        // If the case counts, accents always do.
        let levels = match (self.ignore_case, self.ignore_accents) {
            (false, _) => 3,
            (true, false) => 2,
            (true, true) => 1,
        };
        unicode::key(text, levels)
    }

    fn ranks(self, text: &str) -> Vec<u32> {
        let ranks = Ranks::of(self);
        // Only the first line counts.
        let line = text.split('\n').next().unwrap_or_default();
        let bytes = encode_lmbcs(line);
        let mut bytes = bytes.iter().copied();
        let mut key = Vec::with_capacity(line.len());
        // Behind a character of another script, the case of letters always
        // counts, up to the next `c`, `l` or character that is not in ASCII.
        let mut exact = false;
        while let Some(first) = bytes.next() {
            let is_plain = first >= 0x20 || matches!(first, b'\t' | b'\r' | 0x19);
            if is_plain {
                exact &=
                    matches!(first, 0x20..=0x7F) && !matches!(first, b'c' | b'C' | b'l' | b'L');
                if let Some(letters) = two_letters(first) {
                    key.extend(letters.map(|b| 2 * ranks.plain[usize::from(b)]));
                    continue;
                }
                let capital = exact && self.ignore_case && first.is_ascii_uppercase();
                key.push(2 * ranks.plain[usize::from(first)] + u32::from(capital));
                continue;
            }
            let code = bytes.next().unwrap_or_default();
            let rank = match first {
                GROUP_WESTERN => ranks.western[usize::from(code)],
                GROUP_CENTRAL if CARONS.contains(&code) => {
                    ranks.carons[usize::from(code - CARONS[0])]
                }
                _ => LAST,
            };
            exact = rank == LAST;
            key.push(match first {
                _ if !exact => 2 * rank,
                GROUP_WESTERN => LAST,
                GROUP_DOUBLE.. => {
                    u32::from_be_bytes([0, first, code, bytes.next().unwrap_or_default()])
                }
                _ => u32::from_be_bytes([0, first, 0, code]),
            });
        }
        key
    }

    pub fn compare(self, a: &str, b: &str) -> Ordering {
        // The empty text comes last.
        match (a.is_empty(), b.is_empty()) {
            (false, false) => self.key(a).cmp(&self.key(b)),
            (a, b) => a.cmp(&b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collation(ignore_case: bool, ignore_accents: bool) -> Collation {
        Collation {
            ignore_case,
            ignore_accents,
            unicode: false,
        }
    }

    #[test]
    fn characters_have_the_order_of_notes() {
        let sorted = "'-0¹²aäAªáœsßSšzZ!~☺•™£½¤■ΑΩαω€אבبЖжłčąğกあア①ḁЀ";
        let sorted: Vec<String> = sorted.chars().map(String::from).collect();
        for pair in sorted.windows(2) {
            let order = Collation::default().compare(&pair[0], &pair[1]);
            assert_eq!(order, Ordering::Less, "{pair:?}");
        }
    }

    #[test]
    fn every_western_character_has_a_rank() {
        for letters in LETTERS {
            for c in letters.chars().chain(SYMBOLS.chars()) {
                let key = Collation::default().key(c.encode_utf8(&mut [0; 4]));
                assert!(key.iter().all(|rank| *rank < 1000), "{c:?}");
            }
        }
    }

    #[test]
    fn case_and_accents_can_be_ignored() {
        let equal = |case, accents, a, b| collation(case, accents).compare(a, b).is_eq();
        assert!(equal(true, false, "Šárka", "šÁRKA") && !equal(true, false, "Šárka", "Sarka"));
        assert!(equal(false, true, "Šárka", "Sarka") && !equal(false, true, "Šárka", "sarka"));
        assert!(equal(true, true, "Œ", "o") && !equal(true, true, "ä", "a"));
        // Other scripts and most Central European letters have no pairs.
        assert!(!equal(true, true, "Ж", "ж") && !equal(true, true, "ł", "l"));
    }

    #[test]
    fn case_counts_behind_other_scripts() {
        let equal = |a, b| collation(true, false).compare(a, b).is_eq();
        assert!(equal("bЖ1", "BЖ1") && !equal("Жb", "ЖB") && !equal("Ж b", "Ж B"));
        // Not from `c`, `l` or a character outside of ASCII on.
        assert!(equal("Жcb", "ЖCB") && equal("Жlb", "ЖLB") && equal("Žçb", "ŽÇB"));
        assert!(equal("Ж²b", "Ж²B") && equal("Ж\tb", "Ж\tB"));
    }

    #[test]
    fn only_the_first_line_counts() {
        let compare = |a, b| Collation::default().compare(a, b);
        assert!(compare("a\nb", "a").is_eq() && compare("a\nb", "a\na").is_eq());
        assert!(compare("a\nb", "a!").is_lt() && compare("\nb", "a").is_lt());
        assert!(compare("\n", "").is_lt());
    }
}

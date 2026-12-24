//! The order of texts in views with "Unicode standard sorting".
//!
//! Notes follows the Unicode Collation Algorithm with the table of Unicode 6.1.
//! It compares all letters first, then all accents, then upper and lower case.
//! Punctuation and spaces count like letters.

use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE: &str = include_str!("unicode.txt");

/// Letters without a weight in the table come after all others, by number.
const HAN: u32 = 0x1_0000;
const RARE_HAN: u32 = 0x2_0000;
const UNWEIGHTED: u32 = 0x3_0000;

/// Rank of the letter, the accent and the case. 0 does not count.
type Weights = [u32; 3];

/// One character or two that belong together.
type Characters = (char, Option<char>);

struct Table {
    weights: HashMap<Characters, Vec<Weights>>,
}

fn table() -> &'static Table {
    static LOADED: OnceLock<Table> = OnceLock::new();
    LOADED.get_or_init(|| {
        let lines = TABLE.lines().filter(|line| !line.starts_with('#'));
        let weights = lines.filter_map(entry).collect();
        Table { weights }
    })
}

fn entry(line: &str) -> Option<(Characters, Vec<Weights>)> {
    let mut parts = line.split(' ');
    let mut characters = parts.next()?.split('+');
    let mut character = || char::from_u32(u32::from_str_radix(characters.next()?, 16).ok()?);
    let (first, second) = (character()?, character());
    let element = |text: &str| {
        if text == "*" {
            return Some([UNWEIGHTED + u32::from(first), 1, 1]);
        }
        let mut ranks = text.split('.');
        let mut rank = |missing| match ranks.next() {
            None | Some("") => Some(missing),
            Some(rank) => u32::from_str_radix(rank, 36).ok(),
        };
        Some([rank(0)?, rank(1)?, rank(1)?])
    };
    let elements = parts.map(element).collect::<Option<_>>()?;
    Some(((first, second), elements))
}

impl Table {
    /// Adds the weights of a character, and says if they are known.
    fn add(&self, c: char, weights: &mut Vec<Weights>) -> bool {
        let number = u32::from(c);
        match c {
            '\u{4E00}'..='\u{9FCC}' => weights.push([HAN + number, 1, 1]),
            '\u{3400}'..='\u{4DB5}' => weights.push([RARE_HAN + number, 1, 1]),
            // A Korean syllable consists of two or three letters.
            '\u{AC00}'..='\u{D7A3}' => {
                let syllable = number - 0xAC00;
                let last = syllable % 28;
                let letters = [
                    0x1100 + syllable / 588,
                    0x1161 + syllable % 588 / 28,
                    0x11A7 + last,
                ];
                let count = if last == 0 { 2 } else { 3 };
                let mut letters = letters[..count].iter().filter_map(|n| char::from_u32(*n));
                return letters.all(|letter| self.add(letter, weights));
            }
            _ => match self.weights.get(&(c, None)) {
                Some(found) => weights.extend(found),
                None => return false,
            },
        }
        true
    }

    /// The weights of a text, or the first character whose order is not known.
    fn of(&self, text: &str) -> Result<Vec<Weights>, char> {
        let mut weights = Vec::new();
        // A line break does not count.
        let mut rest = text.chars().filter(|c| *c != '\n').peekable();
        while let Some(c) = rest.next() {
            let pair = rest.peek().map(|next| (c, Some(*next)));
            if let Some(found) = pair.and_then(|pair| self.weights.get(&pair)) {
                weights.extend(found);
                rest.next();
            } else if !self.add(c, &mut weights) {
                return Err(c);
            }
        }
        Ok(weights)
    }
}

/// The first character whose place in the order is not known.
pub(crate) fn unknown_character(text: &str) -> Option<char> {
    table().of(text).err()
}

/// A key with the order of the text: the ranks of all letters, 0, those of all
/// accents, 0 and those of all cases. `levels` says how many of them count.
/// Unknown characters are left out, see [`unknown_character`].
pub(super) fn key(text: &str, levels: usize) -> Vec<u32> {
    let mut weights = Vec::new();
    match table().of(text) {
        Ok(found) => weights = found,
        Err(_) => text.chars().for_each(|c| {
            table().add(c, &mut weights);
        }),
    }
    let mut key = Vec::with_capacity(weights.len() * levels + 2);
    for level in 0..levels {
        if level > 0 {
            key.push(0);
        }
        key.extend(weights.iter().map(|w| w[level]).filter(|rank| *rank != 0));
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the order of Notes 14.5, where accents and cases count.
    const SORTED: &[&str] = &[
        "_",
        "-",
        ",",
        ";",
        "!",
        "?",
        ".",
        "(",
        "\\",
        "&",
        "#",
        "%",
        "°",
        "©",
        "+",
        "=",
        "€",
        "0",
        "001",
        "1",
        "1/2",
        "½",
        "2",
        "²",
        "a",
        "A",
        "á",
        "Á",
        "å",
        "ä",
        "Ä",
        "a10",
        "æ",
        "Aepfel",
        "apfel",
        "Apfel",
        "Äpfel",
        "b",
        "black bird",
        "c",
        "co op",
        "co-op",
        "CO-OP",
        "coop",
        "cote",
        "Cote",
        "coté",
        "côte",
        "côté",
        "CÔTÉ",
        "đ",
        "ð",
        "de luge",
        "de Luge",
        "de-luge",
        "deluge",
        "deLuge",
        "demark",
        "mueller",
        "Muller",
        "müller",
        "Müller",
        "Mullerx",
        "ñ",
        "o",
        "ö",
        "ø",
        "œ",
        "s",
        "ss",
        "ß",
        "strasse",
        "Strasse",
        "straße",
        "strasz",
        "z",
        "Z",
        "þ",
        "α",
        "ά",
        "Ω",
        "а",
        "ӑ",
        "д",
        "ѓ",
        "е",
        "ё",
        "ӗ",
        "и",
        "й",
        "가",
        "あ",
        "ア",
        "一",
        "中",
        "日",
        "龍",
        "Ⅳ",
    ];

    #[test]
    fn texts_have_the_order_of_notes() {
        for pair in SORTED.windows(2) {
            assert!(key(pair[0], 3) < key(pair[1], 3), "{pair:?}");
        }
    }

    #[test]
    fn accents_and_cases_can_be_ignored() {
        let same = |a, b, levels| key(a, levels) == key(b, levels);
        assert!(same("C\u{f4}t\u{e9}", "cote", 1));
        assert!(!same("C\u{f4}t\u{e9}", "cote", 2));
        assert!(same("COTE", "cote", 2) && !same("COTE", "cote", 3));
        assert!(same("ss", "\u{df}", 1) && !same("ss", "\u{df}", 2));
        // The same letter in two ways, and characters without a meaning.
        assert!(same("a\u{301}", "\u{e1}", 3) && same("a\u{ad}b", "ab", 3));
        assert!(same("\u{438}\u{306}", "\u{439}", 3));
        assert!(same("a\nb", "ab", 3));
    }

    #[test]
    fn unknown_characters_are_found() {
        assert_eq!(unknown_character("a \u{1F600} b"), Some('\u{1F600}'));
        assert_eq!(unknown_character("\u{9FCD}"), Some('\u{9FCD}'));
        assert_eq!(
            unknown_character("Stra\u{df}e \u{AC01}\u{4E2D}\u{2122}"),
            None
        );
        assert_eq!(key("a\u{1F600}b", 3), key("ab", 3));
    }

    #[test]
    fn the_table_is_complete() {
        let lines = TABLE.lines().filter(|line| !line.starts_with('#'));
        assert_eq!(lines.count(), table().weights.len());
        for weights in table().weights.values().flatten() {
            assert!(weights[1] > 0 && weights[2] > 0);
        }
    }
}

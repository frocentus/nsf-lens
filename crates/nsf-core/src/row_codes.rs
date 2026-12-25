//! Codes in the columns of a view for functions about the place of a row, such
//! as `@DocNumber`. Notes stores them and replaces them when it shows the row.

use std::collections::HashMap;

use crate::lmbcs::encode_lmbcs;
use crate::reader::u16_at;
use crate::view::{ViewColumn, ViewEntry, ViewRow, ViewValue};

const START: u8 = 0x7f;
const TEXT: [u8; 2] = 0x0500u16.to_le_bytes();
const TEXT_LIST: [u8; 2] = 0x0501u16.to_le_bytes();

/// Replace the codes for `@DocNumber`, `@DocChildren` and similar functions by
/// the texts that Notes shows, with all rows expanded.
///
/// `rows` must be all rows of one sorting. The text for `@WhichFolders` is empty,
/// as in Notes for local databases, even if the document is in folders.
pub fn replace_row_codes(rows: &mut [ViewRow]) {
    let has_code = |v: &ViewValue| v.as_bytes().contains(&START);
    if !rows.iter().any(|r| r.values.iter().flatten().any(has_code)) {
        return;
    }
    let mut children: HashMap<Vec<u32>, usize> = HashMap::new();
    let mut descendants: HashMap<Vec<u32>, usize> = HashMap::new();
    for row in rows.iter() {
        let Some((_, parent)) = row.position.split_last() else {
            continue;
        };
        *children.entry(parent.to_vec()).or_default() += 1;
        if matches!(row.entry, ViewEntry::Document { .. }) {
            for depth in 0..row.position.len() {
                let above = row.position[..depth].to_vec();
                *descendants.entry(above).or_default() += 1;
            }
        }
    }
    let count = |of: &HashMap<_, usize>, at: &[u32]| of.get(at).copied().unwrap_or(0);
    for row in rows {
        let is_category = match row.entry {
            ViewEntry::Document { .. } => false,
            ViewEntry::Category => true,
            _ => continue,
        };
        let Some((_, parent)) = row.position.split_last() else {
            continue;
        };
        let place = Place {
            position: &row.position,
            is_category,
            siblings: count(&children, parent),
            children: count(&children, &row.position),
            descendants: count(&descendants, &row.position),
        };
        for value in row.values.iter_mut().flatten() {
            if has_code(value) {
                if let Some(shown) = place.value(value.as_bytes()) {
                    *value = ViewValue(shown);
                }
            }
        }
    }
}

/// Notes shows such codes also in the row of a category, in the columns to the left
/// of its own one, if the value of the column is the same for all documents.
pub(crate) fn add_category_codes(
    columns: &[ViewColumn],
    own: usize,
    values: &mut [Option<ViewValue>],
) {
    for (column, value) in columns.iter().zip(values).take(own) {
        let constant = column.constant.as_ref();
        let code = constant.filter(|c| value.is_none() && c.as_bytes().contains(&START));
        if code.is_some() {
            *value = code.cloned();
        }
    }
}

struct Place<'a> {
    position: &'a [u32],
    is_category: bool,
    /// With the row itself.
    siblings: usize,
    children: usize,
    descendants: usize,
}

impl Place<'_> {
    /// The value with its type, or `None` if it is no text.
    fn value(&self, value: &[u8]) -> Option<Vec<u8>> {
        let kind: [u8; 2] = value.get(..2)?.try_into().ok()?;
        let data = &value[2..];
        match kind {
            TEXT => Some([&kind[..], &self.text(data)].concat()),
            TEXT_LIST => {
                let count = usize::from(u16_at(data.get(..2)?, 0));
                let lengths = data.get(2..2 + 2 * count)?;
                let mut rest = &data[2 + 2 * count..];
                let mut out = [&kind[..], &data[..2]].concat();
                let mut texts = Vec::new();
                for i in 0..count {
                    let length = usize::from(u16_at(lengths, 2 * i));
                    let text = self.text(rest.get(..length)?);
                    rest = &rest[length..];
                    out.extend(u16::try_from(text.len()).ok()?.to_le_bytes());
                    texts.extend(text);
                }
                out.extend(texts);
                Some(out)
            }
            _ => None,
        }
    }

    fn text(&self, mut text: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(at) = text.iter().position(|b| *b == START) {
            out.extend(&text[..at]);
            text = &text[at..];
            let shown = read_code(text).and_then(|(code, arguments, length)| {
                Some((self.shown(code, &arguments)?, length))
            });
            let length = match shown {
                Some((shown, length)) => {
                    out.extend(shown);
                    length
                }
                None => {
                    out.push(START);
                    1
                }
            };
            text = &text[length..];
        }
        out.extend(text);
        out
    }

    fn shown(&self, code: u8, arguments: &[&[u8]]) -> Option<Vec<u8>> {
        match (code, arguments) {
            (b'$', []) => Some(Vec::new()),
            (b'A', _) => number(self.position, arguments),
            (b'B', []) => Some(self.siblings.to_string().into()),
            (b'C', _) => amount(self.children, arguments),
            (b'D', _) => amount(self.descendants, arguments),
            // No row can be expanded if all are.
            (b'G', []) => Some(b"-".to_vec()),
            (b'G', [_]) => Some(Vec::new()),
            (b'G', [_, no]) => Some(no.to_vec()),
            (b'I', []) if self.is_category => Some(b"*".to_vec()),
            (b'I', [yes] | [yes, _]) if self.is_category => Some(yes.to_vec()),
            (b'I', [] | [_]) => Some(Vec::new()),
            (b'I', [_, no]) => Some(no.to_vec()),
            (b'H', []) => Some(self.position.len().to_string().into()),
            (b'J', _) => match self.position.split_last()? {
                (_, []) => Some(Vec::new()),
                (_, parent) => number(parent, arguments),
            },
            _ => None,
        }
    }
}

/// The position with this separator. If it is empty, only the last number.
fn number(position: &[u32], arguments: &[&[u8]]) -> Option<Vec<u8>> {
    let separator: &[u8] = match arguments {
        [] => b".",
        [[]] => return Some(position.last()?.to_string().into()),
        [separator] => separator,
        _ => return None,
    };
    let numbers: Vec<_> = position.iter().map(u32::to_string).collect();
    let numbers: Vec<_> = numbers.iter().map(String::as_bytes).collect();
    Some(numbers.join(separator))
}

/// The arguments are the texts for none, one, two and so on. The last one is also
/// for all larger numbers.
fn amount(count: usize, arguments: &[&[u8]]) -> Option<Vec<u8>> {
    let count_text = count.to_string();
    let text = match arguments {
        [] => return Some(count_text.into()),
        _ => arguments[count.min(arguments.len() - 1)],
    };
    let parts: Vec<_> = text.split(|b| *b == b'%').collect();
    Some(parts.join(count_text.as_bytes()))
}

/// Letter, arguments and length of the code at the start of the text.
fn read_code(text: &[u8]) -> Option<(u8, Vec<&[u8]>, usize)> {
    let (code, digit) = (*text.get(1)?, *text.get(2)?);
    let count = digit.is_ascii_digit().then(|| digit - b'0')?;
    let mut at = 3;
    let mut arguments = Vec::new();
    for _ in 0..count {
        if *text.get(at)? != b';' {
            return None;
        }
        at += 1;
        let digits = text[at..].iter().position(|b| *b == b'=')?;
        let length = std::str::from_utf8(&text[at..at + digits]).ok()?;
        let length: usize = length.parse().ok()?;
        at += digits + 1;
        let end = at.checked_add(length)?;
        arguments.push(text.get(at..end)?);
        at = end;
    }
    let end = encode_lmbcs("\u{a0}");
    text[at..].starts_with(&end).then_some(())?;
    Some((code, arguments, at + end.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(position: &[u32], is_document: bool, texts: &[&str]) -> ViewRow {
        let value = |text: &&str| Some(ViewValue([&TEXT[..], &encode_lmbcs(text)].concat()));
        ViewRow {
            position: position.to_vec(),
            entry: match is_document {
                true => ViewEntry::Document {
                    note_id: 0,
                    unid: String::new(),
                },
                false => ViewEntry::Category,
            },
            values: texts.iter().map(value).collect(),
        }
    }

    /// What a category at 2, a document at 2.1 with one response, and one at 2.1.1
    /// with two show.
    fn shown(text: &str) -> [String; 3] {
        let mut rows = [
            row(&[2], false, &[text]),
            row(&[2, 1], true, &[text]),
            row(&[2, 1, 1], true, &[text]),
            row(&[2, 1, 1, 1], true, &[]),
            row(&[2, 1, 1, 2], true, &[]),
            row(&[2, 2], true, &[]),
        ];
        replace_row_codes(&mut rows);
        [0, 1, 2].map(|i| rows[i].values[0].as_ref().unwrap().item().as_text())
    }

    #[test]
    fn codes_become_the_place_of_the_row() {
        for (text, expected) in [
            ("\u{7f}A0\u{a0}", ["2", "2.1", "2.1.1"]),
            ("\u{7f}A1;0=\u{a0}", ["2", "1", "1"]),
            ("\u{7f}A1;1=-\u{a0}", ["2", "2-1", "2-1-1"]),
            ("\u{7f}J0\u{a0}", ["", "2", "2.1"]),
            ("\u{7f}J1;0=\u{a0}", ["", "2", "1"]),
            ("\u{7f}H0\u{a0}", ["1", "2", "3"]),
            ("\u{7f}C0\u{a0}", ["2", "1", "2"]),
            ("\u{7f}D0\u{a0}", ["5", "3", "2"]),
            ("\u{7f}C1;4=none\u{a0}", ["none", "none", "none"]),
            ("\u{7f}C2;4=none;3=one\u{a0}", ["one", "one", "one"]),
            ("\u{7f}D3;1=-;1=1;3=%/%\u{a0}", ["5/5", "3/3", "2/2"]),
            ("\u{7f}C4;1=a;1=b;1=c;1=d\u{a0}", ["c", "b", "c"]),
            ("\u{7f}I0\u{a0}", ["*", "", ""]),
            ("[\u{7f}$0\u{a0}]", ["[]", "[]", "[]"]),
            ("\u{7f}G0\u{a0}", ["-", "-", "-"]),
            ("\u{7f}G1;3=yes\u{a0}", ["", "", ""]),
            ("\u{7f}I2;3=yes;2=no\u{a0}", ["yes", "no", "no"]),
            (
                "Nr. \u{7f}A0\u{a0} of \u{7f}B0\u{a0}!",
                ["Nr. 2 of 1!", "Nr. 2.1 of 2!", "Nr. 2.1.1 of 1!"],
            ),
        ] {
            assert_eq!(shown(text), expected, "{text:?}");
        }
    }

    #[test]
    fn everything_else_stays() {
        for text in [
            "\u{7f}",
            "\u{7f}A",
            "\u{7f}A0",
            "\u{7f}A1;9=-\u{a0}",
            "\u{7f}A1;99999999999999999999=-\u{a0}",
            "\u{7f}$1;1=x\u{a0}",
            "\u{7f}G3;0=;0=;0=\u{a0}",
        ] {
            assert_eq!(shown(text), [text; 3]);
        }
    }

    #[test]
    fn categories_have_the_codes_to_their_left() {
        let value = |text| row(&[1], false, &[text]).values.remove(0);
        let columns = ["\u{7f}A0\u{a0}", "x", "", "\u{7f}A0\u{a0}"].map(|constant| ViewColumn {
            name: String::new(),
            title: String::new(),
            hidden: false,
            sort: None,
            responses_only: false,
            total: None,
            constant: value(constant).filter(|_| !constant.is_empty()),
            shared: None,
            position: None,
            formula: Vec::new(),
            hide_formula: Vec::new(),
        });
        let mut values = vec![None, None, value("Category"), None];
        add_category_codes(&columns, 2, &mut values);
        let expected = [value("\u{7f}A0\u{a0}"), None, value("Category"), None];
        assert_eq!(values, expected);
    }

    #[test]
    fn codes_in_lists_are_replaced() {
        let mut rows = [row(&[3], true, &["\u{7f}A0\u{a0}"])];
        let code = encode_lmbcs("\u{7f}A0\u{a0}");
        let lengths = [code.len() as u8, 0, 1, 0];
        let list = [&TEXT_LIST[..], &[2, 0], &lengths, &code, b"x"].concat();
        rows[0].values[0] = Some(ViewValue(list));
        replace_row_codes(&mut rows);
        let value = rows[0].values[0].as_ref().unwrap();
        assert_eq!(value.item().as_text_list().unwrap(), ["3", "x"]);
    }
}

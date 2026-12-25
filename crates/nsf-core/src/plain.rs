//! Documents as plain values: texts, numbers and times, without what only Notes
//! can use.

use crate::cd::walk_cd;
use crate::item::ITEM_SEALED;
use crate::{
    Database, FieldKind, FormulaDocument, NameKind, ResolvedNote, TimeEntry, Timedate, Value,
};
use crate::{ITEM_COMPRESSED, ITEM_PLACEHOLDER, ITEM_SUMMARY};

/// Low bytes of the signatures of paragraphs, their format and text.
const TEXT_RECORDS: [u8; 5] = [0x81, 0x82, 0x83, 0x85, 0x9B];

/// The value of a field without its form in the database.
#[derive(Debug, Clone, PartialEq)]
pub enum PlainValue {
    /// A text, number or time, or a list of them.
    Value(Value),
    /// The names of users and groups.
    Names(NameKind, Vec<String>),
    /// A text that is not stored with the other values, because it can be long.
    LongText(String),
    RichText {
        text: String,
        /// Is there nothing else but text, such as pictures, tables or links?
        /// Fonts and the format of paragraphs do not count.
        is_complete: bool,
    },
    /// A value that cannot be written as one of the others: MIME parts, errors,
    /// encrypted or damaged values and times out of range.
    Other,
}

impl Database {
    /// The fields of a document by name, in the order of the note and without
    /// those of Notes itself, whose names start with `$`. If there are several
    /// with one name, this is the first, except for rich text.
    pub fn plain_fields(&self, note: &ResolvedNote) -> Vec<(String, PlainValue)> {
        let Some(names) = self.cached_bdb() else {
            return Vec::new();
        };
        let document = self.formula_document(note);
        let rich_text = self.rich_text(note);
        let mut fields: Vec<(String, PlainValue)> = Vec::new();
        for item in self.note_items(note) {
            let Some(name) = names.name(item.name_id) else {
                continue;
            };
            let kind = item.effective_kind(names.field_kind(item.name_id));
            if let Some((_, old)) = fields.iter_mut().find(|f| f.0.eq_ignore_ascii_case(name)) {
                if let (PlainValue::RichText { is_complete, .. }, FieldKind::RichText) = (old, kind)
                {
                    *is_complete &= is_text(item.data());
                }
                continue;
            }
            if name.starts_with('$') || kind == FieldKind::Object {
                continue;
            }
            let hidden = ITEM_SEALED | ITEM_PLACEHOLDER;
            let value = match kind {
                _ if item.type_flags & hidden != 0 || item.is_damaged() => PlainValue::Other,
                FieldKind::RichText => {
                    let mut found = rich_text.iter().filter(|r| r.item_name == name);
                    match found.next() {
                        Some(r) => PlainValue::RichText {
                            text: r.text.clone(),
                            is_complete: r.unread_bytes == 0
                                && item.type_flags & ITEM_COMPRESSED == 0
                                && is_text(item.data()),
                        },
                        None => PlainValue::Other,
                    }
                }
                _ => match document.item(name) {
                    Some(Value::Text(list)) if NameKind::of(item.type_flags).is_some() => {
                        let kind = NameKind::of(item.type_flags).unwrap_or(NameKind::Names);
                        PlainValue::Names(kind, list)
                    }
                    Some(Value::Text(mut list))
                        if list.len() == 1 && item.type_flags & ITEM_SUMMARY == 0 =>
                    {
                        PlainValue::LongText(list.remove(0))
                    }
                    Some(value) => plain(value).map_or(PlainValue::Other, PlainValue::Value),
                    None => PlainValue::Other,
                },
            };
            fields.push((name.to_owned(), value));
        }
        fields
    }
}

fn is_text(value: &[u8]) -> bool {
    let walk = walk_cd(value);
    let is_text = |signature: u16| TEXT_RECORDS.contains(&(signature as u8));
    walk.unread == 0 && walk.records.iter().all(|r| is_text(r.signature))
}

/// The value if it can be written as text and read again. Times lose the mark
/// for daylight saving time, which does not change the moment.
fn plain(value: Value) -> Option<Value> {
    let time = |t: Timedate| match t {
        Timedate::EMPTY => Some(t),
        _ => Timedate::from_iso8601(&t.iso8601()?).filter(|new| new.sort_key() == t.sort_key()),
    };
    match value {
        Value::Text(_) => Some(value),
        Value::Number(ref list) => {
            let is_plain = !list.is_empty() && list.iter().all(|n| n.is_finite());
            is_plain.then_some(value)
        }
        Value::Time(list) => {
            let is_single = list.len() == 1;
            let entries = list.into_iter().map(|entry| match entry {
                TimeEntry::One(t) if t != Timedate::EMPTY || is_single => {
                    Some(TimeEntry::One(time(t)?))
                }
                TimeEntry::Range(start, end) if start != Timedate::EMPTY => {
                    Some(TimeEntry::Range(time(start)?, time(end)?))
                }
                _ => None,
            });
            Some(Value::Time(entries.collect::<Option<_>>()?))
        }
        _ => None,
    }
}

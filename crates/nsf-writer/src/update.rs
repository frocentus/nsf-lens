//! Change many documents with a formula.

use std::collections::HashMap;

use nsf_core::{Database, Error, FieldKind, Formula, Result, Settings, TimeEntry, Timedate, Value};

use crate::author::{check_user, enter, limits};
use crate::edit::{
    check_version, encode_value, next_time, refuse, store_in, Encoded, FieldValue, Image,
};
use crate::names::{fold, type_word};
use crate::record::Record;
use crate::reencode_nibble_layer;

/// The result of [`update_documents`].
#[derive(Debug)]
pub struct Updated {
    /// The new database.
    pub bytes: Vec<u8>,
    /// How many documents the formula selects.
    pub selected: usize,
    /// The note IDs of those that got other values.
    pub changed: Vec<u32>,
}

/// Change the fields of all documents that a formula selects, with its `FIELD`
/// statements and `@SetField`, for example
/// `SELECT Form = "Invoice" & Total > 100; FIELD Status := "large"`.
///
/// The result is the same as if an agent of Notes ran the formula: documents that
/// have the values already are not changed, a field can get another type, and it
/// keeps who may read or change the document. With `user`, the documents record
/// the change as with [`crate::record_author`]. See [`Database::updates`] for the
/// formulas that can be used.
///
/// Returns an error, and never a partial result, if the formula cannot be
/// calculated for a document, if a value is an error, or if a field is encrypted,
/// signed, a MIME message or one of Notes itself (with `$`). Only ODS 55 can be
/// written.
pub fn update_documents(
    db: &Database,
    formula: &Formula,
    settings: &Settings,
    user: Option<&str>,
    changed: Timedate,
) -> Result<Updated> {
    check_version(db, "document")?;
    if let Some(user) = user {
        check_user(user)?;
    }
    let mut updates = db.updates(formula, settings)?;
    let selected = updates.len();
    updates.retain(|u| !u.fields.is_empty());
    if updates.is_empty() {
        let bytes = reencode_nibble_layer(db, None)?;
        return Ok(Updated {
            bytes,
            selected,
            changed: Vec::new(),
        });
    }

    let mut new = Vec::new();
    for update in &updates {
        let id = update.note.rrv_identifier;
        let values = update.fields.iter().map(|(name, value)| {
            if name.starts_with('$') {
                return Err(refuse(name, "is reserved for Notes"));
            }
            Ok((name.as_str(), encode(name, value)?))
        });
        new.push(values.collect::<Result<Vec<_>>>().map_err(|e| of(id, e))?);
    }
    let mut image = Image::new(db, Some(next_time(db, changed)?))?;
    // All names at once, as each call reads the whole table of names.
    let mut names: Vec<(&str, FieldKind)> = Vec::new();
    let mut known = HashMap::new();
    for (field, value) in new.iter().flatten() {
        let Some(value) = value else { continue };
        known
            .entry((fold(field), type_word(value.kind)))
            .or_insert_with(|| {
                names.push((field, value.kind));
                names.len() - 1
            });
    }
    let numbers = image.name_numbers(&names)?;

    let limits = limits(db)?;
    for (n, (update, values)) in updates.iter().zip(new).enumerate() {
        if n > 0 {
            image.tick();
        }
        let note = &update.note;
        let change = || {
            let mut record = Record::read(db, note, "document")?;
            record.check_not_in_trash("document")?;
            record.touch(image.modified);
            for (field, value) in values {
                let value = value.map(|v| (numbers[known[&(fold(field), type_word(v.kind))]], v));
                record.assign(field, value)?;
            }
            if let Some(user) = user {
                let time = Some(note.header.sequence_time);
                enter(db, note, &mut image, &mut record, user, limits, time)?;
            }
            store_in(&mut image, note, record)
        };
        change().map_err(|e| of(note.rrv_identifier, e))?;
    }
    Ok(Updated {
        bytes: image.finish()?,
        selected,
        changed: updates.iter().map(|u| u.note.rrv_identifier).collect(),
    })
}

/// The error with the note it is about.
fn of(id: u32, error: Error) -> Error {
    match error {
        Error::Unsupported { what, detail } => Error::Unsupported {
            what,
            detail: format!("note 0x{id:X}: {detail}"),
        },
        other => other,
    }
}

/// `None` removes the field.
fn encode(field: &str, value: &Value) -> Result<Option<Encoded>> {
    let texts: Vec<&str>;
    let value = match value {
        Value::Unavailable => return Ok(None),
        Value::Text(list) => match &list[..] {
            [] => FieldValue::Text(""),
            [text] => FieldValue::Text(text),
            list => {
                texts = list.iter().map(String::as_str).collect();
                FieldValue::TextList(&texts)
            }
        },
        Value::Number(list) => match list[..] {
            [number] => FieldValue::Number(number),
            _ => FieldValue::NumberList(list),
        },
        Value::Time(list) => match list[..] {
            [TimeEntry::One(time)] => FieldValue::Time(time),
            _ => FieldValue::TimeList(list),
        },
        Value::Error(error) => {
            return Err(refuse(field, format!("the value is an error: {error}")))
        }
        Value::Nothing => return Err(refuse(field, "has no value")),
        Value::Other(kind, _) => {
            let kind = kind.label();
            return Err(refuse(
                field,
                format!("a value of type {kind} cannot be copied"),
            ));
        }
    };
    encode_value(field, value).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_document, record_author};
    use nsf_core::Locale;

    const JANE: &str = "CN=Jane Doe/O=Acme";

    fn time(minute: u32) -> Timedate {
        Timedate {
            inner_0: 6_000_000 + 6000 * minute,
            inner_1: 2_470_000,
        }
    }

    /// Documents with the totals 1, 5 and 9, and their note IDs.
    fn seed() -> (Vec<u8>, Vec<u32>) {
        let mut image = create_database("Test", time(0)).unwrap();
        let mut ids = Vec::new();
        for total in [1.0, 5.0, 9.0] {
            let fields = [
                ("Total", FieldValue::Number(total)),
                ("Status", FieldValue::Text("old")),
                ("Body", FieldValue::LongText("long")),
            ];
            let db = Database::open(&image).unwrap();
            let new = create_document(&db, &fields, time(1)).unwrap();
            ids.push(new.note_id);
            let db = Database::open(&new.image).unwrap();
            image = record_author(&db, new.note_id, JANE, None).unwrap();
        }
        (image, ids)
    }

    fn update(image: &[u8], formula: &str) -> Result<Updated> {
        let db = Database::open(image).unwrap();
        let settings = Settings {
            locale: Locale::us(),
            now: time(5),
            user_name: JANE.into(),
        };
        let formula = Formula::parse(formula, &settings.locale).unwrap();
        update_documents(&db, &formula, &settings, Some(JANE), time(5))
    }

    fn values(image: &[u8], id: u32, name: &str) -> Option<Value> {
        use nsf_core::FormulaDocument as _;
        let db = Database::open(image).unwrap();
        let note = crate::edit::find_note(&db, id, name).unwrap();
        db.formula_document(&note).item(name)
    }

    #[test]
    fn changes_selected_documents_in_one_go() {
        let (image, ids) = seed();
        let formula = "SELECT Total > 3; FIELD status := \"new\"; FIELD Total := Total * 2; \
                       FIELD Sizes := 1 : 2.5; FIELD Body := @DeleteField";
        let new = update(&image, formula).unwrap();
        assert_eq!((new.selected, &new.changed[..]), (2, &ids[1..]));
        let value = |n: usize, name| values(&new.bytes, ids[n], name);
        assert_eq!(value(0, "Status"), Some(Value::text("old")));
        assert_eq!(value(0, "Sizes"), None);
        assert_eq!(value(1, "Status"), Some(Value::text("new")));
        assert_eq!(value(1, "Total"), Some(Value::number(10.0)));
        assert_eq!(value(2, "Total"), Some(Value::number(18.0)));
        assert_eq!(value(2, "Sizes"), Some(Value::Number(vec![1.0, 2.5])));
        assert_eq!(value(2, "Body"), None);
        assert!(value(2, "$Revisions").is_some());
        assert!(value(0, "$Revisions").is_none());

        // Each document gets a time of its own.
        let db = Database::open(&new.bytes).unwrap();
        let notes = ids.iter().map(|&id| crate::edit::find_note(&db, id, ""));
        let times: Vec<_> = notes
            .map(|n| n.unwrap().header.sequence_time.sort_key())
            .collect();
        assert!(times[0] < times[1] && times[1] < times[2]);
    }

    #[test]
    fn values_can_get_another_type() {
        let (image, ids) = seed();
        let formula = "FIELD Total := \"a\" : \"b\"; FIELD Body := 7; SELECT @All";
        let new = update(&image, formula).unwrap().bytes;
        let list = Value::Text(vec!["a".into(), "b".into()]);
        assert_eq!(values(&new, ids[0], "Total"), Some(list));
        assert_eq!(values(&new, ids[0], "Body"), Some(Value::number(7.0)));
    }

    #[test]
    fn documents_with_the_same_values_stay() {
        let (image, _) = seed();
        let formula = "SELECT @All; FIELD Status := \"old\"; FIELD None := @Unavailable";
        let new = update(&image, formula).unwrap();
        assert_eq!((new.selected, new.changed.len()), (3, 0));
        let db = Database::open(&image).unwrap();
        assert_eq!(Database::open(&new.bytes).unwrap().bytes(), db.bytes());
    }

    #[test]
    fn unclear_formulas_and_values_are_refused() {
        let (image, _) = seed();
        for formula in [
            "FIELD Status := \"a\"; SELECT Total > 3",
            "FIELD Status := \"a\"; Total > 3",
            "SELECT @AllChildren; FIELD Status := \"a\"",
            "SELECT @All; FIELD Status := 1 / 0",
            "SELECT @All; FIELD Status := @Error",
            "SELECT @All; FIELD $UpdatedBy := \"a\"",
        ] {
            assert!(update(&image, formula).is_err(), "{formula}");
        }
    }
}

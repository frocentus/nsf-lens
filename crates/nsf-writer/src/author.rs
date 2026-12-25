//! Record who changed a document and when, in the fields of Notes for it.

use nsf_core::{
    try_decode_lmbcs, Database, FieldKind, NoteItem, ResolvedNote, Result, TimeEntry, Timedate,
    ITEM_COMPRESSED, ITEM_PLACEHOLDER, ITEM_SEALED,
};

use crate::edit::{
    check_version, encode_value, find_note, refuse, store, u32_of, FieldValue, Image,
};
use crate::record::Record;

const AUTHORS: &str = "$UpdatedBy";
const REVISIONS: &str = "$Revisions";
/// The names of users are those of the database, for example for replication.
const ITEM_NAMES: u16 = 0x0040;
const HEADER_ICON_NOTE: usize = 0x158;
/// Without a limit of the database Notes keeps this many times (4000 bytes).
const MAX_REVISIONS: usize = 499;
/// Fields of the note with the icon that limit the number of entries.
const LIMITS: [&str; 2] = ["$UpdatedByLimit", "$RevisionsLimit"];

/// Enter a user in the fields `$UpdatedBy` and `$Revisions` of a note, as Notes
/// does when it saves a document.
///
/// Call it after the last change of a note, or after creating it. `before` is
/// the database before the first of these changes; `None` stands for a new note.
/// `user` is the full name, such as `CN=Jane Doe/O=Acme`. This does not count as
/// another change of the note.
///
/// Returns an error, and never a partial result, if the note is not newer than
/// in `before`, or if one of the fields is encrypted, signed or unknown.
pub fn record_author(
    db: &Database,
    note_id: u32,
    user: &str,
    before: Option<&Database>,
) -> Result<Vec<u8>> {
    check_version(db, "author of a change")?;
    check_user(user)?;
    let note = find_note(db, note_id, AUTHORS)?;
    let mut record = Record::read(db, &note, AUTHORS)?;
    record.check_not_in_trash(AUTHORS)?;
    record.continue_change();
    let limits = limits(db)?;
    let mut image = Image::new(db, None)?;
    let time = match before {
        Some(before) => {
            let old = find_note(before, note_id, REVISIONS)?;
            let same = old.header.unid_hex() == note.header.unid_hex();
            let time = old.header.sequence_time;
            if !same || time.sort_key() >= note.header.sequence_time.sort_key() {
                return Err(refuse(REVISIONS, "the note is not newer than before"));
            }
            Some(time)
        }
        None => None,
    };
    enter(db, &note, &mut image, &mut record, user, limits, time)?;
    store(image, &note, record)
}

pub(crate) fn check_user(user: &str) -> Result<()> {
    if user.trim() != user || user.is_empty() || user.chars().any(char::is_control) {
        return Err(refuse(AUTHORS, format!("'{user}' is no name of a user")));
    }
    Ok(())
}

/// Enter the user in a note that is being changed. `note` still has both fields
/// as they were, `limits` are those of [`limits`], and `time` is when the note
/// was last changed before.
pub(crate) fn enter(
    db: &Database,
    note: &ResolvedNote,
    image: &mut Image<'_>,
    record: &mut Record,
    user: &str,
    limits: [usize; 2],
    time: Option<Timedate>,
) -> Result<()> {
    let mut authors = match item(db, note, record, AUTHORS)? {
        Some((item, kind)) => {
            texts(&item, kind).ok_or_else(|| refuse(AUTHORS, "has unknown contents"))?
        }
        None => Vec::new(),
    };
    if authors.last().map_or(true, |last| last != user) {
        authors.push(user.into());
        keep_last(&mut authors, limits[0]);
        let authors: Vec<&str> = authors.iter().map(String::as_str).collect();
        replace(image, record, AUTHORS, FieldValue::TextList(&authors))?;
        record.add_flags_to_last(ITEM_NAMES);
    } else {
        // Notes always puts both fields at the end.
        record.move_to_end(AUTHORS);
    }

    if let Some(time) = time {
        let mut times = match item(db, note, record, REVISIONS)? {
            Some((item, kind)) => {
                entries(&item, kind).ok_or_else(|| refuse(REVISIONS, "has unknown contents"))?
            }
            None => Vec::new(),
        };
        times.push(TimeEntry::One(time));
        keep_last(&mut times, limits[1]);
        let value = match times[..] {
            [TimeEntry::One(time)] => FieldValue::Time(time),
            _ => FieldValue::TimeList(&times),
        };
        replace(image, record, REVISIONS, value)?;
    }
    Ok(())
}

/// Enter the user in a new note.
pub(crate) fn enter_first(image: &mut Image<'_>, record: &mut Record, user: &str) -> Result<()> {
    replace(image, record, AUTHORS, FieldValue::TextList(&[user]))?;
    record.add_flags_to_last(ITEM_NAMES);
    Ok(())
}

fn keep_last<T>(entries: &mut Vec<T>, limit: usize) {
    entries.drain(..entries.len().saturating_sub(limit));
}

/// The only item of this name and its type, if it can be replaced.
fn item<'a>(
    db: &'a Database,
    note: &ResolvedNote,
    record: &Record,
    field: &str,
) -> Result<Option<(NoteItem<'a>, FieldKind)>> {
    let names = db.bucket_descriptor_block()?;
    let named = |i: &NoteItem| names.as_ref().and_then(|n| n.name(i.name_id)) == Some(field);
    let mut found = db.note_items(note).into_iter().filter(named);
    let first = found.next();
    if found.next().is_some() {
        return Err(refuse(field, "occurs several times in this note"));
    }
    if let Some(item) = &first {
        if item.type_flags & (ITEM_SEALED | ITEM_COMPRESSED | ITEM_PLACEHOLDER) != 0 {
            return Err(refuse(field, "is encrypted, compressed or a placeholder"));
        }
        if item.type_flags & 1 != 0 && record.has(|name| name == "$Signature") {
            return Err(refuse(
                field,
                "is signed; a new value would break the signature",
            ));
        }
    }
    Ok(first.map(|item| {
        let implied = names.map_or(FieldKind::Unknown, |n| n.field_kind(item.name_id));
        let kind = item.effective_kind(implied);
        (item, kind)
    }))
}

fn texts(item: &NoteItem, kind: FieldKind) -> Option<Vec<String>> {
    let data = item.data();
    let word = |i: usize| {
        Some(usize::from(u16::from_le_bytes([
            *data.get(i)?,
            *data.get(i + 1)?,
        ])))
    };
    match kind {
        FieldKind::Text => {
            let text = try_decode_lmbcs(data)?;
            Some(if text.is_empty() { vec![] } else { vec![text] })
        }
        FieldKind::TextList => {
            let count = word(0)?;
            let mut at = 2 + 2 * count;
            let mut out = Vec::new();
            for i in 0..count {
                let len = word(2 + 2 * i)?;
                out.push(try_decode_lmbcs(data.get(at..at + len)?)?);
                at += len;
            }
            (at == data.len()).then_some(out)
        }
        _ => None,
    }
}

fn entries(item: &NoteItem, kind: FieldKind) -> Option<Vec<TimeEntry>> {
    match kind {
        FieldKind::Time => Some(vec![TimeEntry::One(item.as_timestamp()?)]),
        FieldKind::TimeRange => item.as_time_list(),
        _ => None,
    }
}

/// How many entries the database keeps in both fields.
pub(crate) fn limits(db: &Database) -> Result<[usize; 2]> {
    let mut limits = [usize::MAX, MAX_REVISIONS];
    let icon = u32_of(db.bytes(), HEADER_ICON_NOTE);
    if icon == 0 {
        return Ok(limits);
    }
    let note = find_note(db, icon, LIMITS[0])?;
    let names = db.bucket_descriptor_block()?;
    for item in db.note_items(&note) {
        let name = names.as_ref().and_then(|n| n.name(item.name_id));
        if let Some(i) = LIMITS.iter().position(|l| name == Some(l)) {
            let value = item.data().get(..8).and_then(|b| b.try_into().ok());
            let value = value.map(f64::from_le_bytes).unwrap_or_default();
            if value >= 1.0 {
                limits[i] = value as usize;
            }
        }
    }
    Ok(limits)
}

fn replace(
    image: &mut Image<'_>,
    record: &mut Record,
    field: &str,
    value: FieldValue<'_>,
) -> Result<()> {
    let value = encode_value(field, value)?;
    let (name, same_type) = image.all_name_numbers(&[(field, value.kind)])?[0];
    record.take_items(&[field]);
    record.add_value(field, name, same_type, value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create::create_document;
    use crate::design::insert_own_note;
    use crate::edit::{put_u32, set_field};
    use crate::{add_field, create_database};
    use nsf_core::{Timedate, ITEM_SUMMARY};

    const JANE: &str = "CN=Jane Doe/O=Acme";
    const JOHN: &str = "CN=John Doe/O=Acme";

    fn time(minute: u32) -> Timedate {
        Timedate {
            inner_0: 6_000_000 + 6000 * minute,
            inner_1: 2_470_000,
        }
    }

    fn open(image: &[u8]) -> Database {
        Database::open(image).unwrap()
    }

    /// A database with one document by Jane, and its note ID.
    fn seed(limits: Option<[f64; 2]>) -> (Vec<u8>, u32) {
        let mut image = create_database("Test", time(0)).unwrap();
        if let Some(limits) = limits {
            let db = open(&image);
            let mut new = Image::new(&db, Some(time(0))).unwrap();
            let items = [0, 1].map(|i| {
                let value = limits[i].to_le_bytes().to_vec();
                (LIMITS[i], 0x0300, ITEM_SUMMARY, value)
            });
            let note = insert_own_note(&mut new, 0x8010, &items, time(0)).unwrap();
            put_u32(&mut new.bytes, HEADER_ICON_NOTE, note);
            image = new.finish().unwrap();
        }
        let fields = [("Name", FieldValue::Text("a"))];
        let new = create_document(&open(&image), &fields, time(1)).unwrap();
        let image = record_author(&open(&new.image), new.note_id, JANE, None).unwrap();
        (image, new.note_id)
    }

    fn change(image: &[u8], id: u32, user: &str, minute: u32) -> Vec<u8> {
        let db = open(image);
        let value = FieldValue::Text("b");
        let new = set_field(&db, id, "Name", value, Some(time(minute))).unwrap();
        record_author(&open(&new), id, user, Some(&db)).unwrap()
    }

    /// Names, minutes of the changes, and sequence numbers of the items.
    fn read(image: &[u8], id: u32) -> (Vec<String>, Vec<u32>, Vec<(String, u8)>) {
        let db = open(image);
        let note = find_note(&db, id, "*").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let record = Record::read(&db, &note, "*").unwrap();
        let get = |field| item(&db, &note, &record, field).unwrap();
        let authors = get(AUTHORS).map_or(vec![], |(i, k)| texts(&i, k).unwrap());
        let times = get(REVISIONS).map_or(vec![], |(i, k)| entries(&i, k).unwrap());
        let minutes = times.iter().map(|t| match t {
            TimeEntry::One(t) => (t.inner_0 - 6_000_000) / 6000,
            TimeEntry::Range(..) => panic!("a range"),
        });
        let start = note.header.header_len as usize;
        let bytes = db.note_record(&note).unwrap();
        let items = db.note_items(&note).into_iter().enumerate().map(|(k, i)| {
            let name = names.name(i.name_id).unwrap().to_string();
            (name, bytes[start + 8 * k + 7])
        });
        (authors, minutes.collect(), items.collect())
    }

    #[test]
    fn names_and_times_are_added_as_in_notes() {
        let (image, id) = seed(None);
        let (authors, times, _) = read(&image, id);
        assert_eq!((authors, times), (vec![JANE.to_string()], vec![]));

        let image = change(&image, id, JANE, 2);
        let (authors, times, items) = read(&image, id);
        assert_eq!((authors, times), (vec![JANE.to_string()], vec![1]));
        let expected = [("Name", 2), (AUTHORS, 1), (REVISIONS, 2)];
        assert_eq!(items, expected.map(|(n, s)| (n.to_string(), s)));

        // Only the last name counts. Case matters.
        let image = change(&image, id, JOHN, 3);
        let image = change(&image, id, JANE, 4);
        let image = change(&image, id, &JANE.to_lowercase(), 5);
        let (authors, times, _) = read(&image, id);
        assert_eq!(authors, [JANE, JOHN, JANE, &JANE.to_lowercase()]);
        assert_eq!(times, [1, 2, 3, 4]);
    }

    #[test]
    fn both_fields_stay_at_the_end() {
        let (image, id) = seed(None);
        let image = change(&image, id, JANE, 2);
        let db = open(&image);
        let new = add_field(&db, id, "More", FieldValue::Number(1.0), Some(time(3))).unwrap();
        let image = record_author(&open(&new), id, JANE, Some(&db)).unwrap();
        let expected = [("Name", 2), ("More", 3), (AUTHORS, 1), (REVISIONS, 3)];
        assert_eq!(read(&image, id).2, expected.map(|(n, s)| (n.into(), s)));
    }

    #[test]
    fn a_change_marks_the_numbers_of_the_items_as_valid() {
        let flags = |image: &[u8], id| {
            find_note(&open(image), id, "*")
                .unwrap()
                .header
                .status_flags
        };
        let (image, id) = seed(None);
        assert_eq!(flags(&image, id), 0);
        let mut image = change(&image, id, JANE, 2);
        assert_eq!(flags(&image, id), 0x22);

        // Without this flag the numbers of the items are not known.
        let at = find_note(&open(&image), id, "*").unwrap().file_offset as usize;
        image[at + 38] = 0;
        let image = change(&image, id, JANE, 3);
        assert_eq!(flags(&image, id), 0x22);
        let expected = [("Name", 3), (AUTHORS, 2), (REVISIONS, 3)];
        assert_eq!(read(&image, id).2, expected.map(|(n, s)| (n.into(), s)));
    }

    #[test]
    fn limits_of_the_database_drop_the_oldest_entries() {
        for (limits, names, count) in [([2.0, 3.0], 2, 3), ([0.0, 0.0], 6, 5)] {
            let (mut image, id) = seed(Some(limits));
            for minute in 2..7 {
                let user = if minute % 2 == 0 { JOHN } else { JANE };
                image = change(&image, id, user, minute);
            }
            let (authors, times, _) = read(&image, id);
            assert_eq!(authors.len(), names);
            assert_eq!(authors.last().unwrap(), JOHN);
            assert_eq!(times, (6 - count..6).collect::<Vec<u32>>());
        }
    }

    #[test]
    fn impossible_entries_are_refused() {
        let (image, id) = seed(None);
        let db = open(&image);
        for user in ["", " ", " CN=A", "CN=A\n"] {
            assert!(record_author(&db, id, user, None).is_err(), "{user:?}");
        }
        assert!(record_author(&db, id + 4, JANE, None).is_err());
        // Nothing changed since then.
        assert!(record_author(&db, id, JANE, Some(&db)).is_err());
    }
}

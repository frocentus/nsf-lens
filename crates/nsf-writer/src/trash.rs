//! Move documents to the trash (soft deletion) and restore them.
//!
//! A document in the trash keeps all its contents and its place among the
//! responses of another one. Other replicas treat it as deleted. A list at the
//! end of the superblock says what is in the trash.

use nsf_core::{
    Database, Error, NoteClass, Result, SuperblockLayout, Timedate, TRASH_ENTRY_LEN,
    TRASH_HEADER_LEN,
};

use crate::create::is_in_id_table;
use crate::edit::{
    advance_time, check_version, find_note, put_u32, u32_of, with_zone, Image, HEADER_DOCUMENT_TIME,
};
use crate::index::IdIndex;
use crate::record::Record;

/// Options of the database; [`SOFT_DELETION`] is one of them.
const HEADER_OPTIONS: usize = 0x2CA;
const SOFT_DELETION: u8 = 0x02;
/// The second byte tells it from a document that was deleted for good.
const LOG_MOVED_TO_TRASH: u16 = 0x0101;
const LOG_RESTORED: u16 = 0x0082;
/// Place of the note ID in an entry of the trash, after the time of deletion.
const TRASH_NOTE: usize = 8;
/// For more, Notes divides the list into blocks.
const MAX_ENTRIES: u32 = 1700;

fn refuse(id: u32, detail: &str) -> Error {
    Error::Unsupported {
        what: "trash",
        detail: format!("note {id:X} {detail}"),
    }
}

/// Move a document to the trash of the database.
///
/// The document keeps its contents, and [`restore_document`] brings it back.
/// Responses to it stay where they are, as in Notes. Notes deletes documents in
/// the trash for good after the time set in the database.
///
/// Returns an error, and never a partial result, if soft deletion is not
/// allowed in the database, if the document already is in the trash, and for
/// anything that is not a document in the list of documents. Only ODS 55 is
/// supported.
pub fn move_to_trash(db: &Database, note_id: u32, deleted: Timedate) -> Result<Vec<u8>> {
    check_version(db, "trash")?;
    if db.bytes()[HEADER_OPTIONS] & SOFT_DELETION == 0 {
        return Err(Error::Unsupported {
            what: "trash",
            detail: "the database does not allow soft deletion".into(),
        });
    }
    change(db, note_id, deleted, true)
}

/// Bring a document back from the trash of the database.
///
/// Returns an error, and never a partial result, if the document is not in the
/// trash. Only ODS 55 is supported.
pub fn restore_document(db: &Database, note_id: u32, restored: Timedate) -> Result<Vec<u8>> {
    check_version(db, "trash")?;
    change(db, note_id, restored, false)
}

fn change(db: &Database, id: u32, time: Timedate, to_trash: bool) -> Result<Vec<u8>> {
    let time = with_zone(db, time);
    let note = find_note(db, id, "*")?;
    if note.header.note_class != NoteClass(1) {
        return Err(refuse(id, "is not a document"));
    }
    let mut record = Record::read(db, &note, "*")?;
    if record.is_deleted() {
        return Err(refuse(id, "is deleted for good"));
    }
    match (record.is_in_trash(), to_trash) {
        (true, true) => return Err(refuse(id, "is already in the trash")),
        (false, false) => return Err(refuse(id, "is not in the trash")),
        _ => {}
    }
    let mut image = Image::new(db, Some(time))?;
    if !is_in_id_table(&image, id)? {
        return Err(refuse(
            id,
            "is not in the list of documents (profile documents are not)",
        ));
    }
    record.set_in_trash(to_trash, time)?;
    let parent = record.reference();
    let record = record.write(&mut image)?;
    image.store_record(id, &record)?;
    let index = IdIndex::locate(&image)?;
    let kind = if to_trash {
        add_to_trash(&mut image, &record)?;
        index.mark_deleted(&mut image, &record[10..38], id)?;
        LOG_MOVED_TO_TRASH
    } else {
        remove_from_trash(&mut image, id)?;
        index.mark_restored(&mut image, &record[10..38], id)?;
        LOG_RESTORED
    };
    image.log(&record, kind, parent.as_ref())?;
    advance_time(&mut image.bytes, HEADER_DOCUMENT_TIME, time)?;
    image.finish()
}

/// Has the list one block, as described in its header?
fn known(list: &[u8], count: u32) -> bool {
    list.len() >= TRASH_HEADER_LEN && [0, 4, 8].map(|at| u32_of(list, at)) == [1, count, 0]
}

/// Append a note to the list of notes in the trash.
fn add_to_trash(image: &mut Image<'_>, record: &[u8]) -> Result<()> {
    let list = image.layout.trash.clone();
    let count = image.superblock.header.soft_deleted_entries;
    if count >= MAX_ENTRIES {
        return Err(Error::Unsupported {
            what: "trash",
            detail: format!("it has {count} documents, more than {MAX_ENTRIES} are not supported"),
        });
    }
    if list.end != image.body.len() || count != 0 && !known(&image.body[list.clone()], count) {
        let id = u32_of(record, 6);
        return Err(refuse(id, "cannot be added, the list has an unknown form"));
    }
    if count == 0 {
        image.body.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    image.body.extend(&record[42..50]); // modification time
    image.body.extend(&record[6..10]); // note ID
    image.body.extend(&record[30..38]); // time of the sequence number
    image.body.extend(&record[26..30]); // sequence number
    set_count(image, list.start, count + 1)
}

/// Take a note off the list of notes in the trash.
pub(crate) fn remove_from_trash(image: &mut Image<'_>, id: u32) -> Result<()> {
    let list = image.layout.trash.clone();
    let count = image.superblock.header.soft_deleted_entries;
    let unknown = || {
        refuse(
            id,
            "is in the trash, whose list has several blocks or an unknown form",
        )
    };
    let trash = &image.body[list.clone()];
    if count == 0 || !known(trash, count) {
        return Err(unknown());
    }
    let mut entries = trash[TRASH_HEADER_LEN..].chunks_exact(TRASH_ENTRY_LEN);
    let at = entries.position(|e| u32_of(e, TRASH_NOTE) == id);
    let at = list.start + TRASH_HEADER_LEN + at.ok_or_else(unknown)? * TRASH_ENTRY_LEN;
    image.body.drain(at..at + TRASH_ENTRY_LEN);
    if count == 1 {
        image.body.truncate(list.start);
    }
    set_count(image, list.start, count - 1)
}

/// Enter the new number of notes in the trash whose list begins at `start`.
fn set_count(image: &mut Image<'_>, start: usize, count: u32) -> Result<()> {
    if count != 0 {
        put_u32(&mut image.body, start + 4, count);
    }
    let header = &mut image.superblock.header;
    header.soft_deleted_entries = count;
    header.uncompressed_size = image.body.len() as u32;
    image.layout = SuperblockLayout::new(header, image.body.len())?;
    image.body_changed = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;
    use crate::{create_document, create_response, delete_document, set_field, FieldValue};
    use nsf_core::ResolvedNote;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const LATER: Timedate = Timedate {
        inner_0: 7_000_000,
        inner_1: 2_470_000,
    };

    fn open(image: &[u8]) -> Database {
        Database::open(image).unwrap()
    }

    fn note(db: &Database, id: u32) -> ResolvedNote {
        find_note(db, id, "*").unwrap()
    }

    fn record(db: &Database, id: u32) -> Vec<u8> {
        db.note_record(&note(db, id)).unwrap().to_vec()
    }

    /// A document, its response, and another document.
    fn seed() -> (Vec<u8>, [u32; 3]) {
        let fields = [("Form", FieldValue::Text("Test"))];
        let mut image = embedded_seed_bytes().unwrap();
        image[HEADER_OPTIONS] |= SOFT_DELETION;
        let one = create_document(&open(&image), &fields, TIME).unwrap();
        let two = create_response(&open(&one.image), one.note_id, &fields, TIME).unwrap();
        let three = create_document(&open(&two.image), &fields, TIME).unwrap();
        (three.image, [one.note_id, two.note_id, three.note_id])
    }

    fn list(db: &Database) -> Vec<u8> {
        let image = Image::new(db, None).unwrap();
        image.body[image.layout.trash].to_vec()
    }

    /// The entry of the log that was written last.
    fn logged(db: &Database) -> Vec<u8> {
        let image = Image::new(db, None).unwrap();
        let log = &image.body[image.layout.modified_note_log.clone()];
        let next = u32_of(log, 4) as usize;
        log[12 + 94 * (next - 1)..][..94].to_vec()
    }

    #[test]
    fn a_restored_document_is_the_same_but_for_its_version() {
        let (image, ids) = seed();
        let start = open(&image);
        for id in ids {
            let trash = open(&move_to_trash(&start, id, TIME).unwrap());
            let (old, new) = (record(&start, id), record(&trash, id));
            assert!(note(&trash, id).in_trash);
            assert_eq!(u32_of(&new, 26), u32_of(&old, 26) + 1);
            assert_eq!([new[38], new[39]], [old[38] | 0x01, old[39] | 0x80]);
            assert_eq!(new[64..72], new[30..38]);
            assert_eq!((&new[72..], &new[..26]), (&old[72..], &old[..26]));

            let entry = [&new[42..50], &new[6..10], &new[30..38], &new[26..30]].concat();
            let expected = [&[1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0], &entry[..]].concat();
            assert_eq!(list(&trash), expected);
            let entry = logged(&trash);
            assert_eq!((&entry[8..12], &entry[12..14]), (&new[6..10], &[1, 1][..]));
            let parent = if id == ids[1] {
                record(&start, ids[0])[10..26].to_vec()
            } else {
                vec![0; 16]
            };
            assert_eq!(entry[46..62], parent);

            let back = open(&restore_document(&trash, id, LATER).unwrap());
            let after = record(&back, id);
            assert!(!note(&back, id).in_trash);
            assert_eq!(u32_of(&after, 26), u32_of(&old, 26) + 2);
            assert_eq!(after[38..42], old[38..42]);
            assert_eq!(after[72..], old[72..]);
            assert_eq!(
                (list(&back), &logged(&back)[12..14]),
                (vec![], &[0x82, 0][..])
            );
            for other in ids.into_iter().filter(|&other| other != id) {
                assert_eq!(record(&back, other), record(&start, other));
            }
            // The index knows it again as an existing document.
            let value = FieldValue::Text("neu");
            assert!(set_field(&back, id, "Form", value, Some(LATER)).is_ok());
        }
    }

    #[test]
    fn documents_come_back_in_any_order() {
        let (mut image, ids) = seed();
        for id in ids {
            image = move_to_trash(&open(&image), id, TIME).unwrap();
        }
        let listed = |image: &[u8]| -> Vec<u32> {
            let list = list(&open(image));
            let entries = list.get(TRASH_HEADER_LEN..).unwrap_or_default();
            let entries = entries.chunks_exact(TRASH_ENTRY_LEN);
            entries.map(|e| u32_of(e, TRASH_NOTE)).collect()
        };
        assert_eq!(listed(&image), ids);
        image = restore_document(&open(&image), ids[1], LATER).unwrap();
        assert_eq!(listed(&image), [ids[0], ids[2]]);
        // Its parent document is deleted for good.
        image = delete_document(&open(&image), ids[0], LATER).unwrap();
        assert_eq!(listed(&image), [ids[2]]);
        image = move_to_trash(&open(&image), ids[1], LATER).unwrap();
        assert_eq!(listed(&image), [ids[2], ids[1]]);
        image = restore_document(&open(&image), ids[2], LATER).unwrap();
        image = restore_document(&open(&image), ids[1], LATER).unwrap();
        assert_eq!(listed(&image), [0; 0]);
    }

    #[test]
    fn unsuitable_notes_and_databases_are_refused() {
        let (image, ids) = seed();
        let db = open(&image);
        for n in db.enumerate_notes().unwrap().notes {
            let id = n.rrv_identifier;
            let document = n.header.note_class == NoteClass(1);
            assert_eq!(move_to_trash(&db, id, TIME).is_ok(), document);
            assert!(restore_document(&db, id, TIME).is_err());
        }
        assert!(move_to_trash(&db, 0xFFFC, TIME).is_err());
        let trash = open(&move_to_trash(&db, ids[2], TIME).unwrap());
        assert!(move_to_trash(&trash, ids[2], TIME).is_err());
        let deleted = open(&delete_document(&db, ids[2], TIME).unwrap());
        assert!(move_to_trash(&deleted, ids[2], TIME).is_err());
        assert!(restore_document(&deleted, ids[2], TIME).is_err());

        let mut without = image.clone();
        without[HEADER_OPTIONS] &= !SOFT_DELETION;
        assert!(move_to_trash(&open(&without), ids[2], TIME).is_err());
    }

    #[test]
    fn long_lists_are_divided_and_have_a_limit() {
        let (image, ids) = seed();
        let db = open(&image);
        let mut full = Image::new(&db, None).unwrap();
        let start = full.layout.trash.start;
        let entries = MAX_ENTRIES - 1;
        full.body.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for id in 0..entries {
            let mut entry = [0; TRASH_ENTRY_LEN];
            put_u32(&mut entry, TRASH_NOTE, 0x10_0000 + 4 * id);
            full.body.extend(entry);
        }
        set_count(&mut full, start, entries).unwrap();
        let full = full.finish().unwrap();

        // The entries are in a segment of their own.
        let db = open(&move_to_trash(&open(&full), ids[0], TIME).unwrap());
        let copy = db.freshest_superblock().unwrap().unwrap();
        let block = &db.bytes()[copy.file_offset as usize..];
        let first = 104 + u32_of(block, 100) as usize;
        let second = first + 4 + u32_of(block, first) as usize;
        assert_eq!(second + 12, copy.header.declared_size as usize);
        let body = db.superblock_body(&copy).unwrap();
        let split = start + TRASH_HEADER_LEN;
        let one = nsf_core::decompress_cx(&block[104..first], body.len()).unwrap();
        let two = nsf_core::decompress_cx(&block[first + 4..second], body.len()).unwrap();
        assert_eq!((&one[..], &two[..]), body.split_at(split));
        let sum = |bytes: &[u8]| {
            let words = bytes.chunks(4).map(|c| {
                let mut word = [0; 4];
                word[..c.len()].copy_from_slice(c);
                u32::from_le_bytes(word)
            });
            words.fold(0, |a, b| a ^ b)
        };
        let expected = sum(&block[100..first]) ^ sum(&block[first..second]);
        assert_eq!(u32_of(block, second + 8), expected);
        assert!(note(&db, ids[0]).in_trash);

        assert!(move_to_trash(&db, ids[1], TIME).is_err());
        let less = open(&restore_document(&db, ids[0], LATER).unwrap());
        assert!(move_to_trash(&less, ids[1], TIME).is_ok());
    }

    #[test]
    fn damaged_databases_cause_errors_at_most() {
        let (image, ids) = seed();
        let image = move_to_trash(&open(&image), ids[2], TIME).unwrap();
        let db = open(&image);
        let block = db.freshest_superblock().unwrap().unwrap().file_offset as usize;
        let start = note(&db, ids[2]).file_offset as usize;
        for i in 0..240 {
            let mut raw = image.clone();
            raw[[0x10, start, block][i % 3] + i / 3] ^= 1 << (i % 8) | 0x80;
            if let Ok(db) = Database::open(&raw) {
                let _ = restore_document(&db, ids[2], TIME);
                let _ = move_to_trash(&db, ids[0], TIME);
            }
        }
    }
}

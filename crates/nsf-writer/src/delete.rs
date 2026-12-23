//! Delete documents.
//!
//! What remains of a document is a deletion stub: its universal ID with a new
//! sequence number and the time. Replication compares it with other replicas
//! and deletes the document there as well. Notes removes stubs when they are
//! older than the cutoff interval of the database.

use nsf_core::{
    Bdb, Database, Error, FieldKind, NoteClass, ResolvedNote, Result, SuperblockLayout, Timedate,
    TRASH_ENTRY_LEN, TRASH_HEADER_LEN,
};

use crate::create::remove_from_id_table;
use crate::edit::{
    advance_time, check_version, damaged, put_u32, u32_of, with_zone, Image, HEADER_DOCUMENT_TIME,
};
use crate::index::{view_pages, IdIndex};
use crate::pages::PAGE;
use crate::record::Record;

/// Unused RRV entry whose ID was in use before.
const FREED_ENTRY: (u32, u32) = (0x7FFF_FFFF, 0);
const OBJECT_SIGNATURE: [u8; 2] = [0x1B, 0x00];
pub(crate) const LOG_DELETED: u8 = 0x01;
const LOG_HAS_RESPONSES: u8 = 0x08;
const LOG_FROM_TRASH: u8 = 0x80;
/// Place of the note ID in an entry of the trash, after the time of deletion.
const TRASH_NOTE: usize = 8;

fn refuse(id: u32, detail: &str) -> Error {
    Error::Unsupported {
        what: "deletion",
        detail: format!("note {id:X} {detail}"),
    }
}

/// Delete a document and leave a deletion stub for replication.
///
/// Long values and attached files are removed with it, and their space can be
/// used again. Responses stay, as in Notes: the stub keeps the list of them
/// until the last one is deleted as well.
///
/// The document never goes to the trash (soft deletion), and one that is there
/// is deleted for good.
///
/// The contents are not erased everywhere: older copies of the record may stay
/// in unused parts of the file until Notes compacts it.
///
/// Returns an error, and never a partial result, for anything that is not a
/// document in the list of documents, which excludes design elements, profile
/// documents and stubs. Only ODS 55 is supported.
pub fn delete_document(db: &Database, note_id: u32, deleted: Timedate) -> Result<Vec<u8>> {
    check_version(db, "deletion")?;
    let deleted = with_zone(db, deleted);
    let notes = db.enumerate_notes()?.notes;
    let find = |id: u32| notes.iter().find(|n| n.rrv_identifier == id);
    let note = find(note_id).ok_or_else(|| refuse(note_id, "does not exist"))?;
    if note.header.note_class != NoteClass(1) {
        return Err(refuse(note_id, "is not a document"));
    }
    let mut record = Record::read(db, note, "*")?;
    if record.is_deleted() {
        return Err(refuse(note_id, "is already deleted"));
    }
    let mut image = Image::new(db, Some(deleted))?;
    if !remove_from_id_table(&mut image, note_id)? {
        return Err(refuse(
            note_id,
            "is not in the list of documents (profile documents are not)",
        ));
    }

    let from_trash = if record.is_in_trash() {
        remove_from_trash(&mut image, note_id)?;
        LOG_FROM_TRASH
    } else {
        0
    };
    let files = record.files()?;
    if !files.is_empty() && shares_files(db, &notes, note_id, &files)? {
        return Err(refuse(note_id, "shares an attached file with another note"));
    }
    for id in files {
        release_file(&mut image, id)?;
    }
    record.delete(&mut image, deleted)?;
    let mut parent = record.parent().filter(|_| !record.has_responses());
    let kind = LOG_DELETED
        | from_trash
        | if record.has_responses() {
            LOG_HAS_RESPONSES
        } else {
            0
        };
    let stub = record.stub()?;
    image.store_record(note_id, &stub)?;
    image.log(&stub, kind, None)?;
    IdIndex::locate(&image)?.mark_deleted(&mut image, &stub[10..38], note_id)?;
    advance_time(&mut image.bytes, HEADER_DOCUMENT_TIME, deleted)?;

    // Without responses it is no longer listed by its parent. If that is a stub
    // as well and has no other response, the same applies to it.
    let mut child = note_id;
    while let Some(id) = parent {
        let note = find(id).ok_or_else(|| refuse(child, "responds to a missing note"))?;
        let mut record = Record::read(db, note, "*")?;
        if !record.remove_response(child) {
            return Err(refuse(child, "is not listed by the note it responds to"));
        }
        let ended = record.is_deleted() && !record.has_responses();
        parent = record.parent().filter(|_| ended);
        let bytes = if record.is_deleted() {
            record.stub()?
        } else {
            record.count_change()?;
            record.write(&mut image)?
        };
        image.store_record(id, &bytes)?;
        child = id;
    }
    image.finish()
}

/// Take a note off the list of notes in the trash.
fn remove_from_trash(image: &mut Image<'_>, id: u32) -> Result<()> {
    let list = image.layout.trash.clone();
    let count = image.superblock.header.soft_deleted_entries;
    let unknown = || {
        refuse(
            id,
            "is in the trash, and the list of these notes is unknown",
        )
    };
    let trash = &image.body[list.clone()];
    if count == 0 || [0, 4, 8].map(|at| u32_of(trash, at)) != [1, count, 0] {
        return Err(unknown());
    }
    let mut entries = trash[TRASH_HEADER_LEN..].chunks_exact(TRASH_ENTRY_LEN);
    let at = entries.position(|e| u32_of(e, TRASH_NOTE) == id);
    let at = list.start + TRASH_HEADER_LEN + at.ok_or_else(unknown)? * TRASH_ENTRY_LEN;
    put_u32(&mut image.body, list.start + 4, count - 1);
    image.body.drain(at..at + TRASH_ENTRY_LEN);
    if count == 1 {
        image.body.truncate(list.start);
    }
    let header = &mut image.superblock.header;
    header.soft_deleted_entries -= 1;
    header.uncompressed_size = image.body.len() as u32;
    image.layout = SuperblockLayout::new(header, image.body.len())?;
    image.body_changed = true;
    Ok(())
}

pub(crate) fn shares_files(
    db: &Database,
    notes: &[ResolvedNote],
    owner: u32,
    files: &[u32],
) -> Result<bool> {
    let names = db.bucket_descriptor_block()?;
    let mut others = notes.iter().filter(|n| n.rrv_identifier != owner);
    Ok(others.any(|n| {
        let ids = object_ids(db, names.as_ref(), n);
        ids.iter().any(|id| files.contains(id))
    }))
}

/// IDs of all objects that the items of a note refer to.
pub(crate) fn object_ids(db: &Database, names: Option<&Bdb>, note: &ResolvedNote) -> Vec<u32> {
    let kind = |name| names.map_or(FieldKind::Unknown, |n| n.field_kind(name));
    let items = db.note_items_walk(note).items;
    let objects = items.iter().filter_map(|i| {
        let data = i.data();
        let object = i.effective_kind(kind(i.name_id)) == FieldKind::Object && data.len() >= 6;
        object.then(|| u32_of(data, 2))
    });
    objects.collect()
}

/// Give back the space of the index of a view, and then the object that lists
/// its pages.
pub(crate) fn release_container(image: &mut Image<'_>, id: u32) -> Result<()> {
    let mut position = 0;
    image.change_rrv_entry(id, |entry, low| {
        position = entry as usize;
        (entry < FREED_ENTRY.0 && low == 0).then_some((entry, low))
    })?;
    let table = position * PAGE;
    let pages = view_pages(&image.bytes, table)
        .ok_or_else(|| damaged(table, "index of a view", "unknown layout"))?;
    for (start, size) in pages {
        image.release(start, size)?;
    }
    release_file(image, id)
}

/// Give back the space and the ID of an attached file.
pub(crate) fn release_file(image: &mut Image<'_>, id: u32) -> Result<()> {
    let mut position = None;
    image.change_rrv_entry(id, |entry, low| {
        position = (entry != 0 && entry < FREED_ENTRY.0 && low == 0).then_some(entry as usize);
        position.map(|_| FREED_ENTRY)
    })?;
    let start = position.unwrap_or_default() * PAGE;
    let head = image.bytes.get(start..start + 6);
    let size = head
        .filter(|h| h[..2] == OBJECT_SIGNATURE)
        .map(|h| u32_of(h, 2) as usize)
        .filter(|&size| size != 0)
        .ok_or_else(|| damaged(start, "attached file", "has no object"))?;
    image.release_object(start, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{put_u16, put_u32, u16_of, Encoded};
    use crate::template::embedded_seed_bytes;
    use crate::{add_field, create_document, set_field, FieldValue};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn open(image: &[u8]) -> Database {
        Database::open(image).unwrap()
    }

    fn note(db: &Database, id: u32) -> ResolvedNote {
        let notes = db.enumerate_notes().unwrap().notes;
        *notes.iter().find(|n| n.rrv_identifier == id).unwrap()
    }

    fn record(db: &Database, id: u32) -> Vec<u8> {
        db.note_record(&note(db, id)).unwrap().to_vec()
    }

    /// The seed with `count` more documents, and their IDs.
    fn seed(count: usize) -> (Vec<u8>, Vec<u32>) {
        let mut image = embedded_seed_bytes().unwrap();
        let ids = (0..count).map(|i| {
            let long = "lang ".repeat(400 * i);
            let fields = [
                ("Form", FieldValue::Text("Test")),
                ("Lang", FieldValue::LongText(&long)),
            ];
            let new = create_document(&open(&image), &fields, TIME).unwrap();
            image = new.image;
            new.note_id
        });
        let ids = ids.collect();
        (image, ids)
    }

    fn free_pages(db: &Database) -> u32 {
        let map = db.allocation_map().unwrap().unwrap();
        map.as_bytes().iter().map(|b| b.count_ones()).sum()
    }

    fn listed(image: &[u8], id: u32) -> bool {
        let db = open(image);
        remove_from_id_table(&mut Image::new(&db, None).unwrap(), id).unwrap()
    }

    /// Store `parent` and `responses` in a note, as Notes does for responses.
    fn relate(image: &[u8], id: u32, parent: u32, responses: &[u32]) -> Vec<u8> {
        let db = open(image);
        let mut copy = Image::new(&db, None).unwrap();
        let mut record = Record::read(&db, &note(&db, id), "*").unwrap();
        record.relate(parent, responses);
        let bytes = record.write(&mut copy).unwrap();
        copy.store_record(id, &bytes).unwrap();
        copy.finish().unwrap()
    }

    #[test]
    fn a_stub_remains_and_all_other_notes_are_unchanged() {
        let (image, ids) = seed(5);
        let start = open(&image);
        // Middle, last and first of a run of IDs, then all others.
        let mut before = image.clone();
        for (n, i) in [2, 4, 0, 1, 3].into_iter().enumerate() {
            let old = open(&before);
            let header = note(&old, ids[i]).header;
            let after = delete_document(&old, ids[i], TIME).unwrap();
            let db = open(&after);
            let stub = record(&db, ids[i]);
            let new = note(&db, ids[i]).header;
            assert_eq!(stub.len(), 64);
            assert_eq!(stub[38..42], [3, 0, 1, 0]);
            assert_eq!(new.unid_hex(), header.unid_hex());
            assert_eq!(new.sequence_number, header.sequence_number + 1);
            assert!(new.is_likely_deletion_stub());
            assert!(!listed(&after, ids[i]) && listed(&before, ids[i]));
            for o in start.enumerate_notes().unwrap().notes {
                let id = o.rrv_identifier;
                if id != ids[i] {
                    assert_eq!(record(&old, id), record(&db, id));
                }
            }
            let released = header.non_summary_data_size.div_ceil(256);
            let released = if i == 0 { 0 } else { released };
            assert_eq!(free_pages(&db), free_pages(&old) + released);
            let notes = db.enumerate_notes().unwrap().notes;
            let stubs = notes.iter().filter(|n| n.header.is_likely_deletion_stub());
            assert_eq!(stubs.count(), n + 1);
            // Neither of these may bring it back.
            assert!(delete_document(&db, ids[i], TIME).is_err());
            let text = FieldValue::Text("x");
            assert!(set_field(&db, ids[i], "Form", text, None).is_err());
            assert!(add_field(&db, ids[i], "TextE", text, Some(TIME)).is_err());
            before = after;
        }
        // IDs are not used again.
        let new = create_document(&open(&before), &[], TIME).unwrap();
        assert_eq!(new.note_id, ids[4] + 4);
        assert!(listed(&new.image, new.note_id));
    }

    #[test]
    fn stubs_keep_the_list_of_responses_until_the_last_is_deleted() {
        let (image, ids) = seed(4);
        let [top, middle, leaf, other] = ids[..] else {
            panic!()
        };
        let image = relate(&image, top, 0, &[middle, other]);
        let image = relate(&image, middle, top, &[leaf]);
        let image = relate(&image, leaf, middle, &[]);
        let image = relate(&image, other, top, &[]);
        let live = image.clone();
        let responses = |image: &[u8], id| {
            let record = record(&open(image), id);
            assert!(note(&open(image), id).header.is_likely_deletion_stub());
            let list = record.get(100..).unwrap_or_default().chunks_exact(4);
            let list: Vec<u32> = list.map(|b| u32_of(b, 0)).collect();
            assert_eq!(record[38], if list.is_empty() { 0x03 } else { 0x43 });
            assert_eq!(u16_of(&record, 54), list.len());
            list
        };
        let image = delete_document(&open(&image), top, TIME).unwrap();
        assert_eq!(responses(&image, top), [middle, other]);
        let image = delete_document(&open(&image), middle, TIME).unwrap();
        assert_eq!(responses(&image, top), [middle, other]);
        assert_eq!(responses(&image, middle), [leaf]);
        let first = delete_document(&open(&image), other, TIME).unwrap();
        assert_eq!(responses(&first, top), [middle]);
        let all = delete_document(&open(&first), leaf, TIME).unwrap();
        for id in ids {
            assert_eq!(responses(&all, id), []);
        }
        // The change is counted in a parent that is not deleted.
        let after = delete_document(&open(&live), leaf, TIME).unwrap();
        let version = |image: &[u8]| record(&open(image), middle)[84];
        assert_eq!(version(&after), version(&live) + 1);
        // A parent that does not list its response is not understood.
        let (image, ids) = seed(2);
        let image = relate(&image, ids[1], ids[0], &[]);
        assert!(delete_document(&open(&image), ids[1], TIME).is_err());
        assert!(delete_document(&open(&image), ids[0], TIME).is_ok());
    }

    /// A note gets an object of the given size as its attached file.
    fn attach(image: &[u8], id: u32, object: u32, kind: u8, size: usize) -> Vec<u8> {
        let db = open(image);
        let mut copy = Image::new(&db, None).unwrap();
        let mut record = Record::read(&db, &note(&db, id), "*").unwrap();
        if size != 0 {
            let start = copy.allocate_object(size).unwrap();
            copy.bytes[start..start + 2].copy_from_slice(&OBJECT_SIGNATURE);
            put_u32(&mut copy.bytes, start + 2, size as u32);
            let entry = ((start / PAGE) as u32, 0);
            copy.change_rrv_entry(object, |old, _| {
                (old & 0x7FFF_FFFF == 0x7FFF_FFFF).then_some(entry)
            })
            .unwrap();
        }
        let mut value = vec![0u8; 40];
        value[0] = kind;
        put_u32(&mut value, 2, object);
        put_u16(&mut value, 6, 1, "name").unwrap();
        value[36] = b'a';
        let value = Encoded {
            kind: FieldKind::Object,
            summary: None,
            values: vec![value],
        };
        let names = db.bucket_descriptor_block().unwrap().unwrap().unk_names;
        let name = names.iter().position(|n| n == "TextE").unwrap() as u16;
        record.add_value("TextE", name, false, value).unwrap();
        let bytes = record.write(&mut copy).unwrap();
        copy.store_record(id, &bytes).unwrap();
        copy.finish().unwrap()
    }

    #[test]
    fn attached_files_are_released() {
        let (image, ids) = seed(2);
        let db = open(&image);
        // An entry that was never used, in the table for data.
        let (offset, bucket) = db.rrv_buckets().unwrap().into_iter().next().unwrap();
        let free = |at: &usize| u32_of(&bucket, *at) & 0x7FFF_FFFF == 0x7FFF_FFFF;
        let at = (nsf_core::RRV_HEADER_LEN..bucket.len())
            .step_by(8)
            .find(free)
            .unwrap();
        let first = nsf_core::RrvBucketHeader::parse(&bucket, offset).unwrap();
        let object =
            first.initial_rrv_identifier + 4 * ((at - nsf_core::RRV_HEADER_LEN) / 8) as u32;

        let one = attach(&image, ids[0], object, 0, 3000);
        assert_eq!(free_pages(&open(&one)), free_pages(&db) - 12);
        let deleted = delete_document(&open(&one), ids[0], TIME).unwrap();
        assert_eq!(free_pages(&open(&deleted)), free_pages(&db));
        let entry = |image: &[u8]| {
            let db = open(image);
            let first = db.rrv_buckets().unwrap().into_iter().next().unwrap();
            u32_of(&first.1, at)
        };
        assert!(entry(&one) < FREED_ENTRY.0);
        assert_eq!(entry(&deleted), FREED_ENTRY.0);

        // Unknown kinds, shared files and missing objects are refused.
        let shared = attach(&one, ids[1], object, 0, 0);
        assert!(delete_document(&open(&shared), ids[0], TIME).is_err());
        let unknown = attach(&image, ids[0], object, 12, 300);
        assert!(delete_document(&open(&unknown), ids[0], TIME).is_err());
        let missing = attach(&image, ids[0], object, 0, 0);
        assert!(delete_document(&open(&missing), ids[0], TIME).is_err());

        // Damaged objects and records cause errors at most.
        let start = entry(&one) as usize * PAGE;
        let record = note(&open(&one), ids[0]).file_offset as usize;
        for i in 0..200 {
            let mut raw = one.clone();
            raw[[start, record][i % 2] + i / 2] ^= 1 << (i % 8) | 0x80;
            if let Ok(db) = Database::open(&raw) {
                let _ = delete_document(&db, ids[0], TIME);
            }
        }
    }

    /// Move a document to the trash, as Notes does.
    fn to_trash(image: &[u8], id: u32) -> Vec<u8> {
        let db = open(image);
        let mut copy = Image::new(&db, None).unwrap();
        let mut bytes = record(&db, id);
        bytes[38] |= 0x01;
        bytes[39] |= 0x80;
        copy.store_record(id, &bytes).unwrap();
        let start = copy.layout.trash.start;
        let header = &mut copy.superblock.header;
        header.soft_deleted_entries += 1;
        if header.soft_deleted_entries == 1 {
            copy.body.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        put_u32(&mut copy.body, start + 4, header.soft_deleted_entries);
        copy.body.extend(&bytes[42..50]);
        copy.body.extend(id.to_le_bytes());
        copy.body.extend(&bytes[30..38]);
        copy.body.extend(&bytes[26..30]);
        header.uncompressed_size = copy.body.len() as u32;
        copy.layout = SuperblockLayout::new(header, copy.body.len()).unwrap();
        copy.body_changed = true;
        copy.finish().unwrap()
    }

    /// The IDs in the trash.
    fn trash(image: &[u8]) -> Vec<u32> {
        let db = open(image);
        let image = Image::new(&db, None).unwrap();
        let list = &image.body[image.layout.trash.clone()];
        if list.is_empty() {
            return Vec::new();
        }
        let entries = list[TRASH_HEADER_LEN..].chunks_exact(TRASH_ENTRY_LEN);
        assert_eq!(u32_of(list, 4) as usize, entries.len());
        entries.map(|e| u32_of(e, 8)).collect()
    }

    #[test]
    fn documents_in_the_trash_can_only_be_deleted_for_good() {
        let (image, ids) = seed(4);
        let image = ids[..3].iter().fold(image, |i, &id| to_trash(&i, id));
        assert_eq!(trash(&image), ids[..3]);
        let db = open(&image);
        assert!(note(&db, ids[0]).in_trash && !note(&db, ids[3]).in_trash);
        // Notes can lose the flag when it compacts. The list still counts.
        let mut copy = Image::new(&db, None).unwrap();
        let mut bytes = record(&db, ids[0]);
        bytes[38] &= !0x01;
        bytes[39] &= !0x80;
        copy.store_record(ids[0], &bytes).unwrap();
        let image = copy.finish().unwrap();
        let db = open(&image);
        assert!(note(&db, ids[0]).in_trash);

        // Other documents can be changed and added.
        let value = FieldValue::Text("neu");
        let changed = set_field(&db, ids[3], "Form", value, Some(TIME)).unwrap();
        assert_eq!(trash(&changed), ids[..3]);
        let new = create_document(&db, &[("Form", value)], TIME).unwrap();
        assert_eq!(trash(&new.image), ids[..3]);
        assert_eq!(record(&open(&new.image), ids[1]), record(&db, ids[1]));

        let file = crate::NewFile {
            name: "a.txt",
            data: b"a",
            created: TIME,
            modified: TIME,
        };
        assert!(set_field(&db, ids[0], "Form", value, Some(TIME)).is_err());
        assert!(add_field(&db, ids[0], "Neu", value, Some(TIME)).is_err());
        assert!(crate::attach_file(&db, ids[0], file, None, Some(TIME)).is_err());
        assert!(crate::create_response(&db, ids[0], &[("Form", value)], TIME).is_err());

        // Middle, last and only one.
        let mut image = image;
        for (id, left) in [(1, vec![0, 2]), (2, vec![0]), (0, vec![])] {
            image = delete_document(&open(&image), ids[id], TIME).unwrap();
            let left: Vec<u32> = left.into_iter().map(|i: usize| ids[i]).collect();
            assert_eq!(trash(&image), left);
            let stub = note(&open(&image), ids[id]);
            assert!(stub.header.is_likely_deletion_stub() && !stub.in_trash);
            assert!(!listed(&image, ids[id]));
            assert!(delete_document(&open(&image), ids[id], TIME).is_err());
        }
        let db = open(&image);
        assert!(Image::new(&db, None).unwrap().layout.trash.is_empty());
    }

    #[test]
    fn an_unknown_list_of_the_trash_is_refused() {
        let (image, ids) = seed(2);
        let image = to_trash(&image, ids[0]);
        let db = open(&image);
        for (at, value) in [(0, 2), (4, 0), (8, 1), (TRASH_HEADER_LEN + 8, ids[1])] {
            let mut copy = Image::new(&db, None).unwrap();
            let start = copy.layout.trash.start;
            remove_from_trash(&mut copy, ids[1]).unwrap_err();
            put_u32(&mut copy.body, start + at, value);
            remove_from_trash(&mut copy, ids[0]).unwrap_err();
        }
    }

    #[test]
    fn only_documents_can_be_deleted() {
        let db = open(&embedded_seed_bytes().unwrap());
        for n in db.enumerate_notes().unwrap().notes {
            let result = delete_document(&db, n.rrv_identifier, TIME);
            assert_eq!(result.is_ok(), n.header.note_class == NoteClass(1));
        }
        assert!(delete_document(&db, 0x7FF2, TIME).is_err());
    }
}

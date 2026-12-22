//! Create documents in an existing database.
//!
//! A document takes the next free note ID and is stored in a summary bucket
//! that has room. Besides the bucket this changes the RRV table, the list of
//! document IDs, the log of changed notes, the universal ID index and the
//! counters in the file header, all as Notes does it. No page is allocated.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use nsf_core::{
    Database, Error, FieldKind, Result, Timedate, ITEM_NO_TYPE_WORD, ITEM_SUMMARY, RRV_HEADER_LEN,
};

use crate::edit::{
    advance_time, check_version, damaged, encode_value, put_time, put_u16, put_u32, refuse, u16_of,
    u32_of, with_zone, Image, HEADER_DOCUMENT_TIME,
};
use crate::index::IdIndex;
use crate::FieldValue;

const NOTE_HEADER: usize = 100;
/// ID that the next document gets, and the number of unused IDs from there to
/// the end of its RRV bucket.
const HEADER_NEXT_ID: usize = 0x46;
const HEADER_FREE_IDS: usize = 0x4A;
/// Number of RRV entries in use.
const HEADER_USED_IDS: usize = 0x68;
/// Meaning unknown. Unless it is zero, Notes counts it up with every new
/// document and down with every deleted one.
const HEADER_COUNTER: usize = 0x336;

const ID_TABLE_HEADER: usize = 18;
const ID_TABLE_RUN: usize = 5;
/// Longest run of consecutive IDs, less one.
const ID_TABLE_LONGEST: u8 = 0xFE;

/// A database with one more document.
#[derive(Debug, Clone)]
pub struct Created {
    pub image: Vec<u8>,
    pub note_id: u32,
    /// 32 hexadecimal digits, as Notes shows them.
    pub universal_id: String,
}

/// Create a document with the given fields.
///
/// Field names must already be in use in the database; upper and lower case do
/// not matter. Names starting with `$` are reserved for Notes and refused.
///
/// Returns an error, and never a partial result, if a value cannot be stored,
/// if no summary bucket has room, or if the current page of note IDs or of the
/// universal ID index is full. Only ODS 55 is supported, and the database must
/// already have contained a document.
pub fn create_document(
    db: &Database,
    fields: &[(&str, FieldValue<'_>)],
    created: Timedate,
) -> Result<Created> {
    check_version(db, "new document")?;
    let created = with_zone(db, created);
    let mut image = Image::new(db, Some(created))?;
    let index = IdIndex::locate(&image.bytes)?;
    let id = u32_of(&image.bytes, HEADER_NEXT_ID);

    let mut unid = [0u8; 16];
    put_time(&mut unid, 8, created);
    loop {
        // Different for every call, without being derived from this computer.
        let random = RandomState::new().build_hasher().finish();
        unid[..8].copy_from_slice(&random.to_le_bytes());
        if random != 0 && !index.contains(&image.bytes, &unid)? {
            break;
        }
    }
    let record = build_record(db, fields, id, &unid, created)?;

    take_note_id(db, &mut image, id)?;
    let (bucket, slot) = image.insert_record(&record, None)?;
    image.set_rrv_entry(id, None, bucket, slot)?;
    add_to_id_table(&mut image, id)?;
    image.log_change(&record, true)?;
    index.insert(&mut image.bytes, &record[10..38], id)?;
    advance_time(&mut image.bytes, HEADER_DOCUMENT_TIME, created)?;
    Ok(Created {
        universal_id: nsf_core::NoteHeader::parse_modern(&record)?.unid_hex(),
        image: image.finish()?,
        note_id: id,
    })
}

fn build_record(
    db: &Database,
    fields: &[(&str, FieldValue<'_>)],
    id: u32,
    unid: &[u8; 16],
    created: Timedate,
) -> Result<Vec<u8>> {
    let bdb = db.bucket_descriptor_block()?.ok_or(Error::Unsupported {
        what: "new document",
        detail: "database has no field name table".into(),
    })?;
    let mut used = Vec::new();
    let mut values = Vec::new();
    let mut new = vec![0u8; NOTE_HEADER];
    for &(field, value) in fields {
        if field.starts_with('$') {
            return Err(refuse(field, "is reserved for Notes"));
        }
        let names = || bdb.unk_names.iter();
        let name = names()
            .position(|n| n == field)
            .or_else(|| names().position(|n| n.eq_ignore_ascii_case(field)))
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(|| refuse(field, "is not used in this database yet"))?;
        if used.contains(&name) {
            return Err(refuse(field, "is given twice"));
        }
        used.push(name);

        let (kind, data) = encode_value(field, value)?;
        let start = values.len();
        let mut flags = ITEM_SUMMARY;
        if bdb.field_kind(name) == kind {
            flags |= ITEM_NO_TYPE_WORD;
        } else {
            let word: u16 = match kind {
                FieldKind::Number => 0x0300,
                FieldKind::TextList => 0x0501,
                _ => 0x0500,
            };
            values.extend_from_slice(&word.to_le_bytes());
        }
        values.extend_from_slice(&data);
        let mut item = [0u8; 8];
        put_u16(&mut item, 0, usize::from(name), "item name")?;
        put_u16(&mut item, 2, usize::from(flags), "item flags")?;
        put_u16(&mut item, 4, values.len() - start, "item size")
            .map_err(|_| refuse(field, "value is too long"))?;
        item[7] = 1; // sequence number of the note when the item was changed
        new.extend_from_slice(&item);
    }
    new.extend_from_slice(&values);
    new.resize((new.len() + 8).next_multiple_of(4), 0);

    let size = new.len() as u32;
    new[0] = 0x04;
    put_u32(&mut new, 2, size);
    put_u32(&mut new, 6, id);
    new[10..26].copy_from_slice(unid);
    put_u32(&mut new, 26, 1); // sequence number
    put_u16(&mut new, 40, 1, "note class")?;
    put_u16(&mut new, 50, fields.len(), "number of items")?;
    // Sequence, modification, access and creation time.
    for at in [30, 42, 64, 72] {
        put_time(&mut new, at, created);
    }
    new[84] = 2; // the value every new document gets
    Ok(new)
}

/// Mark the note ID as used in the file header.
fn take_note_id(db: &Database, image: &mut Image<'_>, id: u32) -> Result<()> {
    let unsupported = |detail: String| Error::Unsupported {
        what: "new document",
        detail,
    };
    if id == 0 {
        return Err(unsupported("the database never had a document".into()));
    }
    let free = u16_of(&image.bytes, HEADER_FREE_IDS);
    let mut consistent = false;
    for (offset, bucket) in db.rrv_buckets()? {
        let first = nsf_core::RrvBucketHeader::parse(&bucket, offset)?.initial_rrv_identifier;
        let entries = (bucket.len() - RRV_HEADER_LEN) / 8;
        consistent |= u64::from(first) + 4 * entries as u64 == u64::from(id) + 4 * free as u64
            && free <= entries;
    }
    if !consistent {
        return Err(damaged(HEADER_NEXT_ID, "next note ID", "has no RRV entry"));
    }
    // What Notes enters after the last ID was not observed.
    if free < 2 {
        return Err(unsupported("the page of note IDs is full".into()));
    }
    let bytes = &mut image.bytes;
    put_u32(bytes, HEADER_NEXT_ID, id + 4);
    put_u16(bytes, HEADER_FREE_IDS, free - 1, "free note IDs")?;
    let used = u32_of(bytes, HEADER_USED_IDS);
    put_u32(bytes, HEADER_USED_IDS, used + 1);
    match u32_of(bytes, HEADER_COUNTER) {
        0 => {}
        n => put_u32(bytes, HEADER_COUNTER, n.wrapping_add(1)),
    }
    Ok(())
}

/// Add an ID to the list of documents in the superblock. The new ID must be
/// larger than all others.
fn add_to_id_table(image: &mut Image<'_>, id: u32) -> Result<()> {
    let range = image.layout.bitmap.end..image.layout.modified_note_log.start;
    let table = &image.body[range.clone()];
    let unknown = |detail: &str| Error::Unsupported {
        what: "list of document IDs",
        detail: detail.into(),
    };
    if table.len() < ID_TABLE_HEADER || u32_of(table, 0) != 4 || table[8] != 0x41 {
        return Err(unknown("unknown layout"));
    }
    let (count, runs) = (u16_of(table, 4), u16_of(table, 6));
    let lists = &table[ID_TABLE_HEADER..];
    if table.len() != ID_TABLE_HEADER + ID_TABLE_RUN * runs {
        return Err(unknown("unknown size"));
    }
    // Every run is its length less one and the first ID.
    let run = |i: usize| {
        let at = i * ID_TABLE_RUN;
        (lists[at], u32_of(lists, at + 1))
    };
    let (mut total, mut last) = (0, 0);
    for i in 0..runs {
        let (more, first) = run(i);
        if first <= last || more > ID_TABLE_LONGEST {
            return Err(unknown("not in order"));
        }
        last = first + 4 * u32::from(more);
        total += usize::from(more) + 1;
    }
    if total != count || id <= last || count >= usize::from(u16::MAX) {
        return Err(unknown("does not match its number of entries"));
    }
    let extend = runs > 0 && id == last + 4 && run(runs - 1).0 < ID_TABLE_LONGEST;
    let end = range.start + ID_TABLE_HEADER + ID_TABLE_RUN * runs;
    if extend {
        image.body[end - ID_TABLE_RUN] += 1;
    } else {
        let mut run = [0u8; ID_TABLE_RUN];
        put_u32(&mut run, 1, id);
        image.body.splice(end..end, run);
        put_u16(&mut image.body, range.start + 6, runs + 1, "ID runs")?;
        let header = &mut image.superblock.header;
        header.data_note_identifier_table_size += ID_TABLE_RUN as u32;
        header.uncompressed_size += ID_TABLE_RUN as u32;
        image.layout = nsf_core::SuperblockLayout::new(header, image.body.len())?;
    }
    put_u16(&mut image.body, range.start + 4, count + 1, "ID count")?;
    image.body_changed = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;
    use nsf_core::NoteClass;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn table(db: &Database) -> Vec<u8> {
        let image = Image::new(db, None).unwrap();
        image.body[image.layout.bitmap.end..image.layout.modified_note_log.start].to_vec()
    }

    #[test]
    fn new_documents_are_complete_and_change_no_other_note() {
        let mut raw = embedded_seed_bytes().unwrap();
        let before = Database::open(&raw).unwrap();
        let old = before.enumerate_notes().unwrap().notes;
        let list = ["eins", "", "drei – 漢字"];
        let first = u32_of(before.bytes(), HEADER_NEXT_ID);
        for n in 0..3u32 {
            let fields = [
                // Another type than in the name table, and another spelling.
                ("numbera", FieldValue::TextList(&list)),
                ("TextA", FieldValue::Text("Größe\nzwei")),
                ("TextE", FieldValue::Number(f64::from(n))),
            ];
            let db = Database::open(&raw).unwrap();
            let new = create_document(&db, &fields, TIME).unwrap();
            assert_eq!(new.note_id, first + 4 * n);
            raw = new.image;

            let db = Database::open(&raw).unwrap();
            let bdb = db.bucket_descriptor_block().unwrap().unwrap();
            let notes = db.enumerate_notes().unwrap().notes;
            assert_eq!(notes.len(), old.len() + n as usize + 1);
            let note = notes
                .iter()
                .find(|x| x.rrv_identifier == new.note_id)
                .unwrap();
            assert_eq!(note.header.unid_hex(), new.universal_id);
            assert_eq!(note.header.note_class, NoteClass(1));
            assert_eq!(note.header.sequence_number, 1);
            let walk = db.note_items_walk(note);
            assert_eq!(walk.stop, nsf_core::ItemWalkStop::Complete);
            assert!(walk.unreached.is_empty());
            let kind =
                |i: usize| walk.items[i].effective_kind(bdb.field_kind(walk.items[i].name_id));
            assert_eq!(bdb.name(walk.items[0].name_id), Some("NumberA"));
            assert_eq!(kind(0), FieldKind::TextList);
            assert_eq!(walk.items[0].as_text_list().unwrap(), list);
            assert_eq!(kind(1), FieldKind::Text);
            let text = nsf_core::try_decode_lmbcs(walk.items[1].data());
            assert_eq!(text.unwrap(), "Größe\0zwei");
            assert_eq!(kind(2), FieldKind::Number);
            assert_eq!(walk.items[2].data(), f64::from(n).to_le_bytes());

            for o in &old {
                let same = notes.iter().find(|x| x.rrv_identifier == o.rrv_identifier);
                assert_eq!(before.note_record(o), db.note_record(same.unwrap()));
            }
            let record = db.note_record(note).unwrap();
            let index = IdIndex::locate(&raw).unwrap();
            index
                .update(&mut raw.clone(), &record[10..38], new.note_id)
                .unwrap();
            let documents = notes.iter().filter(|x| x.header.note_class == NoteClass(1));
            assert_eq!(u16_of(&table(&db), 4), documents.count());
            assert_eq!(
                db.allocation_map().unwrap(),
                before.allocation_map().unwrap()
            );
        }
    }

    #[test]
    fn a_gap_starts_a_new_run_of_ids() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, None).unwrap();
        let len = image.body.len();
        let log = image.body[image.layout.modified_note_log.clone()].to_vec();
        for id in [0x2000, 0x2004, 0x2010] {
            add_to_id_table(&mut image, id).unwrap();
        }
        assert_eq!(image.body.len(), len + 2 * ID_TABLE_RUN);
        assert_eq!(image.body[image.layout.modified_note_log.clone()], log);
        let end = image.layout.modified_note_log.start;
        assert_eq!(
            image.body[end - 10..end],
            [1, 0, 0x20, 0, 0, 0, 0x10, 0x20, 0, 0]
        );
        assert!(add_to_id_table(&mut image, 0x2010).is_err());
        for i in 1..=255 {
            add_to_id_table(&mut image, 0x2010 + 4 * i).unwrap();
        }
        let end = image.layout.modified_note_log.start;
        assert_eq!(
            image.body[end - 10..end],
            [0xFE, 0x10, 0x20, 0, 0, 0, 0x0C, 0x24, 0, 0]
        );
    }

    #[test]
    fn impossible_documents_are_refused() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let long = "x".repeat(70_000);
        let a = ("TextA", FieldValue::Text("a"));
        for fields in [
            &[("NoSuchField", FieldValue::Text("x"))][..],
            &[("$UpdatedBy", FieldValue::Text("x"))],
            &[a, ("texta", FieldValue::Text("b"))],
            &[("TextA", FieldValue::Text(&long))],
            &[("TextA", FieldValue::Text(&long[..40_000]))],
            &[("NumberA", FieldValue::Number(f64::INFINITY))],
        ] {
            assert!(create_document(&db, fields, TIME).is_err());
        }
        assert!(create_document(&db, &[a], TIME).is_ok());
    }

    #[test]
    fn damaged_files_cause_errors_and_no_panics() {
        let seed = embedded_seed_bytes().unwrap();
        let index = seed
            .windows(8)
            .step_by(256)
            .position(|w| w == [0, 0, 0, 0xFF, 0, 0x10, 0, 0])
            .unwrap()
            * 256;
        let bucket = Database::open(&seed)
            .unwrap()
            .summary_bucket_offsets()
            .unwrap()[0] as usize;
        let mut state = 0x9E37_79B9u32;
        let mut accepted = 0;
        for round in 0..90 {
            let mut raw = seed.clone();
            let (start, len) = [(0, 0x400), (index, 0x4000), (bucket, 0x100)][round % 3];
            for _ in 0..1 + round % 7 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                raw[start + (state >> 8) as usize % len] = (state >> 3) as u8;
            }
            let Ok(db) = Database::open(&raw) else {
                continue;
            };
            let value = FieldValue::Text("a longer text than before");
            accepted += u32::from(create_document(&db, &[("TextA", value)], TIME).is_ok());
            let _ = crate::set_field(&db, 0x8F6, "TextA", value, Some(TIME));
        }
        assert!(accepted > 0);
    }
}

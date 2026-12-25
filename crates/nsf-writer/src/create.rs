//! Create documents in an existing database.
//!
//! A document takes the next free note ID and is stored in a summary bucket
//! that has room, or in a new one. Besides the bucket this changes the RRV
//! table, the list of document IDs, the log of changed notes, the universal ID
//! index and the counters in the file header, all as Notes does it.

use std::collections::hash_map::RandomState;
use std::collections::{btree_map::Entry, BTreeMap, HashMap};
use std::hash::{BuildHasher, Hasher};

use nsf_core::{
    Database, Error, FieldKind, NoteClass, ResolvedNote, Result, Timedate, RRV_HEADER_LEN,
};

use crate::edit::{
    check_version, damaged, encode_value, mark_time, next_time, put_time, put_u16, put_u32, refuse,
    u16_of, u32_of, with_zone, Encoded, Image, HEADER_DOCUMENT_TIME,
};
use crate::index::{invalidate_names, IdIndex};
use crate::record::{Record, REFERENCE_FIELD};
use crate::FieldValue;

/// ID that the next document gets, and the number of unused IDs from there to
/// the end of its RRV bucket.
const HEADER_NEXT_ID: usize = 0x46;
const HEADER_FREE_IDS: usize = 0x4A;
/// The same for objects and other data.
const HEADER_NEXT_DATA_ID: usize = 0x18;
const HEADER_FREE_DATA_IDS: usize = 0x1C;
/// Number of RRV entries in use.
const HEADER_USED_IDS: usize = 0x68;
/// Options of the database.
const HEADER_OPTIONS: usize = 0x2C8;
/// Documents do not list their responses. Set by Notes when it compacts the
/// database after the option was chosen.
const NO_RESPONSE_LISTS: u8 = 0x40;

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
/// Field names that the database does not have yet are added to it; upper and
/// lower case do not matter. New names may consist of letters of Western
/// languages, digits and punctuation. Names starting with `$` are reserved for
/// Notes and refused.
///
/// `created` is the time of creation. It can be in the past, but the times that
/// belong to changes are never before those that the database already has.
///
/// Returns an error, and never a partial result, if a value cannot be stored or
/// if the document is too large. Only ODS 55 is supported.
pub fn create_document(
    db: &Database,
    fields: &[(&str, FieldValue<'_>)],
    created: Timedate,
) -> Result<Created> {
    create(db, fields, Vec::new(), None, created)
}

/// Create a response to a document, which may be a response itself.
///
/// Fields and errors are those of [`create_document`]. The response gets the
/// field `$REF` besides, and the other document lists it. That does not count
/// as a change of the other document, which keeps its time and signature.
///
/// Some databases are set up not to keep lists of responses. There `$REF` is
/// all that connects the two.
pub fn create_response(
    db: &Database,
    parent: u32,
    fields: &[(&str, FieldValue<'_>)],
    created: Timedate,
) -> Result<Created> {
    create(db, fields, Vec::new(), Some(parent), created)
}

/// The documents that get responses in an image.
pub(crate) struct Parents<'a> {
    db: &'a Database,
    notes: HashMap<u32, ResolvedNote>,
    /// The list of document IDs.
    listed: Vec<(u8, u32)>,
    /// The records with their new responses, by ID.
    records: BTreeMap<u32, Record>,
}

impl<'a> Parents<'a> {
    pub(crate) fn new(db: &'a Database) -> Result<Self> {
        let notes = db.enumerate_notes()?.notes;
        Ok(Self {
            db,
            notes: notes.into_iter().map(|n| (n.rrv_identifier, n)).collect(),
            listed: read_id_table(&Image::new(db, None)?)?,
            records: BTreeMap::new(),
        })
    }

    /// The document `id`, which is to get a response.
    fn read(&mut self, id: u32) -> Result<&mut Record> {
        let refuse = |detail: &str| Error::Unsupported {
            what: "response",
            detail: format!("note {id:X} {detail}"),
        };
        let note = self.notes.get(&id);
        let note = note.ok_or_else(|| refuse("does not exist"))?;
        if note.header.note_class != NoteClass(1) {
            return Err(refuse("is not a document"));
        }
        if let Entry::Vacant(place) = self.records.entry(id) {
            let record = Record::read(self.db, note, "*")?;
            if record.is_deleted() || note.header.is_likely_deletion_stub() {
                return Err(refuse("is deleted"));
            }
            if record.is_in_trash() {
                return Err(refuse("is in the trash"));
            }
            let mut runs = self.listed.iter();
            if !runs.any(|&(more, first)| (first..=first + 4 * u32::from(more)).contains(&id)) {
                return Err(refuse(
                    "is not in the list of documents (profile documents are not)",
                ));
            }
            place.insert(record);
        }
        let record = self.records.get_mut(&id);
        record.ok_or_else(|| refuse("does not exist"))
    }

    /// Store the lists of responses.
    pub(crate) fn finish(self, image: &mut Image<'_>) -> Result<()> {
        // The database may not keep them.
        if self.db.bytes()[HEADER_OPTIONS] & NO_RESPONSE_LISTS != 0 {
            return Ok(());
        }
        for (id, record) in self.records {
            let bytes = record.write(image)?;
            image.store_record(id, &bytes)?;
        }
        Ok(())
    }
}

/// Where a new document belongs.
#[derive(Default)]
pub(crate) struct Place {
    /// `None` for a new one.
    pub(crate) universal_id: Option<[u8; 16]>,
    /// Note ID of the document this is a response to.
    pub(crate) parent: Option<u32>,
    /// Is it a profile document? `fill` adds its name.
    pub(crate) is_profile: bool,
    /// Number of the field [`REFERENCE_FIELD`], and whether it implies the type;
    /// for responses only.
    pub(crate) reference: (u16, bool),
}

/// Store a new document with the time of the image. `fill` adds the fields.
/// Returns the note ID and the universal ID.
pub(crate) fn store_new<'a>(
    image: &mut Image<'a>,
    index: &mut IdIndex,
    parents: &mut Parents<'_>,
    place: Place,
    fill: impl FnOnce(&mut Record, &mut Image<'a>) -> Result<()>,
) -> Result<(u32, String)> {
    let created = image.modified.unwrap_or(Timedate::EMPTY);
    let unid = match place.universal_id {
        Some(unid) if index.contains(&image.bytes, &unid)? => {
            return Err(refuse("*", "the universal ID is in use already"))
        }
        Some(unid) => unid,
        None => new_universal_id(image, index, created)?,
    };
    let id = take_note_id(image)?;
    let mut record = Record::new(id, &unid, created)?;
    if place.is_profile {
        record.set_profile();
    }
    fill(&mut record, image)?;
    let lists = parents.db.bytes()[HEADER_OPTIONS] & NO_RESPONSE_LISTS == 0;
    let mut reference = None;
    if let Some(parent) = place.parent {
        let of = parents.read(parent)?;
        let unid = of.universal_id();
        if lists {
            of.add_response(id);
            record.set_parent(parent);
        }
        let value = Encoded {
            flags: 0,
            kind: FieldKind::NoteRefList,
            summary: None,
            values: vec![[&[1, 0], &unid[..]].concat()],
            files: Vec::new(),
        };
        let (name, same_type) = place.reference;
        record.add_value(REFERENCE_FIELD, name, same_type, value)?;
        reference = Some(unid);
    }
    let record = record.write(image)?;

    let (bucket, slot) = image.insert_record(&record, None)?;
    image.count_record(0, record.len());
    image.set_rrv_entry(id, None, bucket, slot)?;
    image.log_change(&record, true, reference.as_ref())?;
    if place.is_profile {
        index.insert_profile(image, &record[10..38], id)?;
        // Notes finds it by its name.
        invalidate_names(image)?;
    } else {
        add_to_id_table(image, id)?;
        index.insert(image, &record[10..38], id)?;
    }
    mark_time(&mut image.bytes, HEADER_DOCUMENT_TIME, created)?;
    Ok((id, nsf_core::NoteHeader::parse_modern(&record)?.unid_hex()))
}

/// `more` has further fields as they are stored, also with names of Notes. The
/// files of their parts are attached.
pub(crate) fn create(
    db: &Database,
    fields: &[(&str, FieldValue<'_>)],
    more: Vec<(String, Encoded)>,
    parent: Option<u32>,
    created: Timedate,
) -> Result<Created> {
    check_version(db, "new document")?;
    // The time of creation is as given, also for documents from elsewhere.
    let universal = with_zone(db, created);
    let created = next_time(db, created)?;
    let mut image = Image::new(db, Some(created))?;
    let mut index = IdIndex::locate(&image)?;
    let mut parents = Parents::new(db)?;
    let place = Place {
        universal_id: Some(new_universal_id(&image, &index, universal)?),
        parent,
        is_profile: false,
        reference: match parent {
            Some(_) => image.all_name_numbers(&[(REFERENCE_FIELD, FieldKind::NoteRefList)])?[0],
            None => (0, false),
        },
    };
    let fill = |record: &mut Record, image: &mut Image<'_>| {
        add_fields(record, image, fields)?;
        let kinds: Vec<_> = more.iter().map(|(f, e)| (f.as_str(), e.kind)).collect();
        let names = image.all_name_numbers(&kinds)?;
        for ((field, mut value), (name, same_type)) in more.into_iter().zip(names) {
            let files = std::mem::take(&mut value.files);
            record.add_value(&field, name, same_type, value)?;
            crate::mime::attach_parts(image, record, files)?;
        }
        Ok(())
    };
    let (note_id, universal_id) = store_new(&mut image, &mut index, &mut parents, place, fill)?;
    parents.finish(&mut image)?;
    Ok(Created {
        image: image.finish()?,
        note_id,
        universal_id,
    })
}

/// A universal ID that the database does not have yet.
pub(crate) fn new_universal_id(
    image: &Image<'_>,
    index: &IdIndex,
    created: Timedate,
) -> Result<[u8; 16]> {
    let mut unid = [0u8; 16];
    put_time(&mut unid, 8, created);
    loop {
        // Different for every call, without being derived from this computer.
        let random = RandomState::new().build_hasher().finish();
        unid[..8].copy_from_slice(&random.to_le_bytes());
        if random != 0 && !index.contains(&image.bytes, &unid)? {
            return Ok(unid);
        }
    }
}

fn add_fields(
    record: &mut Record,
    image: &mut Image<'_>,
    fields: &[(&str, FieldValue<'_>)],
) -> Result<()> {
    let encoded = fields
        .iter()
        .map(|&(field, value)| encode_value(field, value))
        .collect::<Result<Vec<_>>>()?;
    let kinds: Vec<_> = fields
        .iter()
        .zip(&encoded)
        .map(|(f, e)| (f.0, e.kind))
        .collect();
    let names = image.name_numbers(&kinds)?;
    let mut files = None;
    for (i, (&(field, _), mut value)) in fields.iter().zip(encoded).enumerate() {
        let (name, same_type) = names[i];
        if names[..i].iter().any(|n| n.0 == name) {
            return Err(refuse(field, "is given twice"));
        }
        if value.kind == FieldKind::MimePart {
            files.get_or_insert_with(Vec::new).append(&mut value.files);
        }
        record.add_value(field, name, same_type, value)?;
    }
    match files {
        Some(files) => crate::mime::complete(image, record, files),
        None => Ok(()),
    }
}

/// Take the next note ID and mark it as used in the file header.
fn take_note_id(image: &mut Image<'_>) -> Result<u32> {
    take_id(image, HEADER_NEXT_ID, HEADER_FREE_IDS, |i| {
        i.add_id_bucket()
    })
}

/// Take the next ID for an object, and mark it as used in the file header.
pub(crate) fn take_data_id(image: &mut Image<'_>) -> Result<u32> {
    take_id(image, HEADER_NEXT_DATA_ID, HEADER_FREE_DATA_IDS, |i| {
        i.add_data_id_bucket()
    })
}

/// `next` and `left` are the places of the next ID and of the number of unused
/// ones in the file header.
fn take_id(
    image: &mut Image<'_>,
    next: usize,
    left: usize,
    add_bucket: fn(&mut Image<'_>) -> Result<u32>,
) -> Result<u32> {
    let consistent = |image: &Image<'_>, id: u32, free: usize| {
        let mut buckets = image.rrv.values().filter(|b| b.len() > RRV_HEADER_LEN);
        buckets.any(|bucket| {
            let entries = (bucket.len() - RRV_HEADER_LEN) / 8;
            u64::from(u32_of(bucket, 6)) + 4 * entries as u64 == u64::from(id) + 4 * free as u64
                && free <= entries
        })
    };
    let mut id = u32_of(&image.bytes, next);
    let mut free = u16_of(&image.bytes, left);
    // Both are zero as long as the database had no document.
    if (id, free) != (0, 0) && !consistent(image, id, free) {
        return Err(damaged(next, "next note ID", "has no RRV entry"));
    }
    if free == 0 {
        id = add_bucket(image)?;
        free = image
            .rrv
            .values()
            .find(|b| u32_of(b, 6) == id)
            .map_or(0, |b| (b.len() - RRV_HEADER_LEN) / 8);
    }
    let bytes = &mut image.bytes;
    put_u32(bytes, next, id + 4);
    put_u16(bytes, left, free - 1, "free note IDs")?;
    let used = u32_of(bytes, HEADER_USED_IDS);
    put_u32(bytes, HEADER_USED_IDS, used + 1);
    Ok(id)
}

/// The list of document IDs in the superblock: runs of consecutive IDs, each
/// with its length less one and its first ID.
fn read_id_table(image: &Image<'_>) -> Result<Vec<(u8, u32)>> {
    let table = &image.body[image.layout.bitmap.end..image.layout.modified_note_log.start];
    let unknown = |detail: &str| Error::Unsupported {
        what: "list of document IDs",
        detail: detail.into(),
    };
    if table.len() < ID_TABLE_HEADER || u32_of(table, 0) != 4 || table[8] != 0x41 {
        return Err(unknown("unknown layout"));
    }
    let lists = &table[ID_TABLE_HEADER..];
    if lists.len() != ID_TABLE_RUN * u16_of(table, 6) {
        return Err(unknown("unknown size"));
    }
    let runs: Vec<_> = lists
        .chunks_exact(ID_TABLE_RUN)
        .map(|run| (run[0], u32_of(run, 1)))
        .collect();
    let (mut total, mut last) = (0, 0);
    for &(more, first) in &runs {
        let end = first.checked_add(4 * u32::from(more));
        last = end
            .filter(|_| first > last && more <= ID_TABLE_LONGEST)
            .ok_or_else(|| unknown("not in order"))?;
        total += usize::from(more) + 1;
    }
    if total != u16_of(table, 4) {
        return Err(unknown("does not match its number of entries"));
    }
    Ok(runs)
}

fn write_id_table(image: &mut Image<'_>, runs: &[(u8, u32)]) -> Result<()> {
    let range = image.layout.bitmap.end..image.layout.modified_note_log.start;
    let count = runs.iter().map(|run| usize::from(run.0) + 1).sum();
    let mut table = image.body[range.start..range.start + ID_TABLE_HEADER].to_vec();
    put_u16(&mut table, 4, count, "ID count")?;
    put_u16(&mut table, 6, runs.len(), "ID runs")?;
    for (more, first) in runs {
        table.push(*more);
        table.extend(first.to_le_bytes());
    }
    let (old, new) = (range.len() as u32, table.len() as u32);
    image.body.splice(range, table);
    let header = &mut image.superblock.header;
    header.data_note_identifier_table_size = header.data_note_identifier_table_size - old + new;
    header.uncompressed_size = header.uncompressed_size - old + new;
    image.layout = nsf_core::SuperblockLayout::new(header, image.body.len())?;
    image.body_changed = true;
    Ok(())
}

/// Add an ID, which must be larger than all others.
fn add_to_id_table(image: &mut Image<'_>, id: u32) -> Result<()> {
    let mut runs = read_id_table(image)?;
    let next = |&(more, first): &(u8, u32)| first + 4 * (u32::from(more) + 1);
    match runs.last_mut() {
        Some(last) if id < next(last) => {
            return Err(damaged(HEADER_NEXT_ID, "next note ID", "is already in use"))
        }
        Some(last) if id == next(last) && last.0 < ID_TABLE_LONGEST => last.0 += 1,
        _ => runs.push((0, id)),
    }
    write_id_table(image, &runs)
}

/// Remove an ID and return whether it was there.
pub(crate) fn is_in_id_table(image: &Image<'_>, id: u32) -> Result<bool> {
    let listed = |&(more, first): &(u8, u32)| {
        let after = id.checked_sub(first);
        after.is_some_and(|d| d % 4 == 0 && d / 4 <= u32::from(more))
    };
    Ok(read_id_table(image)?.iter().any(listed))
}

pub(crate) fn remove_from_id_table(image: &mut Image<'_>, id: u32) -> Result<bool> {
    let mut runs = read_id_table(image)?;
    let place = runs.iter().enumerate().find_map(|(i, &(more, first))| {
        let d = id.checked_sub(first)?;
        (d % 4 == 0 && d / 4 <= u32::from(more)).then_some((i, (d / 4) as u8))
    });
    let Some((i, before)) = place else {
        return Ok(false);
    };
    let (more, first) = runs[i];
    let mut rest = Vec::new();
    if before > 0 {
        rest.push((before - 1, first));
    }
    if before < more {
        rest.push((more - before - 1, id + 4));
    }
    runs.splice(i..=i, rest);
    write_id_table(image, &runs)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn table(db: &Database) -> Vec<u8> {
        let image = Image::new(db, None).unwrap();
        image.body[image.layout.bitmap.end..image.layout.modified_note_log.start].to_vec()
    }

    #[test]
    fn an_empty_database_can_get_its_first_document() {
        let db = Database::open(&crate::template::empty_seed_bytes().unwrap()).unwrap();
        let others = db.enumerate_notes().unwrap().notes.len();
        assert_eq!(u32_of(db.bytes(), HEADER_NEXT_ID), 0);
        let fields = [("Form", FieldValue::Text("Erstes"))];
        let first = create_document(&db, &fields, TIME).unwrap();
        // The ID Notes gives to the first document as well.
        assert_eq!(first.note_id, 0x8F6);
        let db = Database::open(&first.image).unwrap();
        assert_eq!(crate::pages::check_descriptor_blocks(db.bytes()), 2);
        assert_eq!(
            table(&db),
            [4, 0, 0, 0, 1, 0, 1, 0, 0x41, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xF6, 8, 0, 0]
        );
        let mut image = first.image;
        for i in 1..600 {
            let new = create_document(&Database::open(&image).unwrap(), &fields, TIME).unwrap();
            assert_eq!(new.note_id, 0x8F6 + 4 * i);
            image = new.image;
        }
        let db = Database::open(&image).unwrap();
        assert_eq!(db.enumerate_notes().unwrap().notes.len(), others + 600);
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
            let mut image = Image::new(&db, None).unwrap();
            let index = IdIndex::locate(&image).unwrap();
            index
                .update(&mut image, &record[10..38], new.note_id)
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
    fn a_new_document_may_bring_new_field_names() {
        let before = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let old = before.bucket_descriptor_block().unwrap().unwrap().unk_names;
        let fields = [
            ("Straße", FieldValue::Text("eins")),
            ("TextA", FieldValue::Text("zwei")),
            ("Menge", FieldValue::Number(3.0)),
        ];
        let new = create_document(&before, &fields, TIME).unwrap();
        let after = Database::open(&new.image).unwrap();
        let bdb = after.bucket_descriptor_block().unwrap().unwrap();
        assert_eq!(bdb.unk_names[..old.len()], old);
        assert_eq!(bdb.unk_names[old.len()..], ["Straße", "Menge"]);
        let notes = after.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == new.note_id);
        let walk = after.note_items_walk(note.unwrap());
        let names: Vec<_> = walk.items.iter().map(|i| bdb.name(i.name_id)).collect();
        assert_eq!(names, [Some("Straße"), Some("TextA"), Some("Menge")]);
        assert_eq!(walk.items[2].data(), 3f64.to_le_bytes());
        // Known names leave the table alone.
        let again = create_document(&after, &fields, TIME).unwrap();
        let again = Database::open(&again.image).unwrap();
        let same = again.bucket_descriptor_block().unwrap().unwrap();
        assert_eq!(
            (same.write_count, same.unk_names),
            (bdb.write_count, bdb.unk_names)
        );
    }

    fn note(db: &Database, id: u32) -> ResolvedNote {
        let notes = db.enumerate_notes().unwrap().notes;
        *notes.iter().find(|n| n.rrv_identifier == id).unwrap()
    }

    fn record(db: &Database, id: u32) -> Vec<u8> {
        db.note_record(&note(db, id)).unwrap().to_vec()
    }

    /// IDs of the responses a note lists. They follow the summary values.
    fn responses(db: &Database, id: u32) -> Vec<u32> {
        let mut parents = Parents::new(db).unwrap();
        parents.read(id).unwrap().responses()
    }

    /// Entry of the log for the last change.
    fn last_logged(db: &Database) -> Vec<u8> {
        let image = Image::new(db, None).unwrap();
        let log = &image.body[image.layout.modified_note_log.clone()];
        log[12 + 94 * (u32_of(log, 4) as usize - 1)..][..94].to_vec()
    }

    const ANSWER: [(&str, FieldValue<'_>); 1] = [("Form", FieldValue::Text("Antwort"))];

    #[test]
    fn a_response_and_its_parent_refer_to_each_other() {
        let start = create_document(
            &Database::open(&embedded_seed_bytes().unwrap()).unwrap(),
            &[("Form", FieldValue::Text("Thema"))],
            TIME,
        )
        .unwrap();
        let top = start.note_id;
        let before = Database::open(&start.image).unwrap();
        let mut image = start.image.clone();
        let mut expected = Vec::new();
        for n in 1..=20 {
            let db = Database::open(&image).unwrap();
            let new = create_response(&db, top, &ANSWER, TIME).unwrap();
            image = new.image;
            expected.push(new.note_id);
            let db = Database::open(&image).unwrap();
            assert_eq!(responses(&db, top), expected);
            let (old, parent) = (record(&before, top), record(&db, top));
            // Neither the version nor the times or values of the parent change.
            assert_eq!(parent[6..54], old[6..54]);
            let used = old.len() - 11;
            assert_eq!(parent[56..used], old[56..used]);
            assert_eq!(
                parent.len(),
                old.len() + if n <= 2 { 0 } else { 12 * ((n - 3) / 3 + 1) }
            );

            let response = record(&db, new.note_id);
            assert_eq!(u32_of(&response, 80), top);
            let note = note(&db, new.note_id);
            let walk = db.note_items_walk(&note);
            let item = walk.items.last().unwrap();
            let bdb = db.bucket_descriptor_block().unwrap().unwrap();
            assert_eq!(bdb.name(item.name_id), Some("$REF"));
            assert_eq!(
                item.effective_kind(bdb.field_kind(item.name_id)),
                FieldKind::NoteRefList
            );
            assert_eq!(item.data(), [&[1, 0], &parent[10..26]].concat());
            assert_eq!(last_logged(&db)[8..12], new.note_id.to_le_bytes());
            assert_eq!(last_logged(&db)[46..62], parent[10..26]);
        }
        // A later change of a response names the parent as well, one of the parent does not.
        let db = Database::open(&image).unwrap();
        let text = FieldValue::Text("neu");
        let changed = crate::set_field(&db, expected[3], "Form", text, Some(TIME)).unwrap();
        let changed = Database::open(&changed).unwrap();
        assert_eq!(last_logged(&changed)[46..62], record(&db, top)[10..26]);
        let changed = crate::set_field(&db, top, "Form", text, Some(TIME)).unwrap();
        let changed = Database::open(&changed).unwrap();
        assert_eq!(last_logged(&changed)[46..62], [0; 16]);
        assert_eq!(responses(&changed, top), expected);
    }

    #[test]
    fn a_search_finds_documents_and_their_responses() {
        let mut image = embedded_seed_bytes().unwrap();
        let mut ids: Vec<u32> = Vec::new();
        for (form, parent) in [("a", None), ("b", Some(0)), ("c", Some(1)), ("b", None)] {
            let fields = [("Form", FieldValue::Text(form))];
            let db = Database::open(&image).unwrap();
            let new = match parent {
                Some(parent) => create_response(&db, ids[parent], &fields, TIME),
                None => create_document(&db, &fields, TIME),
            };
            let new = new.unwrap();
            ids.push(new.note_id);
            image = new.image;
        }
        let db = Database::open(&image).unwrap();
        let settings = nsf_core::Settings {
            locale: nsf_core::Locale::us(),
            now: TIME,
            user_name: String::new(),
        };
        let found = |formula: &str| -> Vec<usize> {
            let formula = nsf_core::Formula::parse(formula, &settings.locale).unwrap();
            let notes = db.search(&formula, &settings).unwrap();
            let at = |n: &ResolvedNote| ids.iter().position(|id| *id == n.rrv_identifier);
            notes.iter().filter_map(at).collect()
        };
        assert_eq!(found("Form = \"b\""), [1, 3]);
        assert_eq!(found("SELECT Form = \"a\" | @AllChildren"), [0, 1]);
        assert_eq!(found("SELECT Form = \"a\" | @AllDescendants"), [0, 1, 2]);
        assert_eq!(found("@AllDescendants"), [0; 0]);
        let formula = nsf_core::Formula::parse("@DocNumber", &settings.locale).unwrap();
        assert!(db.search(&formula, &settings).is_err());
    }

    #[test]
    fn responses_can_have_responses_and_be_deleted() {
        let mut raw = crate::template::empty_seed_bytes().unwrap();
        let mut ids = vec![];
        for level in 0..35 {
            let db = Database::open(&raw).unwrap();
            let new = match ids.last() {
                None => create_document(&db, &ANSWER, TIME),
                Some(&last) => create_response(&db, last, &ANSWER, TIME),
            };
            let new = new.unwrap();
            assert_eq!(ids.len(), level);
            ids.push(new.note_id);
            raw = new.image;
        }
        let db = Database::open(&raw).unwrap();
        for pair in ids.windows(2) {
            assert_eq!(responses(&db, pair[0]), [pair[1]]);
        }
        let deleted = crate::delete_document(&db, ids[34], TIME).unwrap();
        let db = Database::open(&deleted).unwrap();
        assert!(responses(&db, ids[33]).is_empty());
        let middle = crate::delete_document(&db, ids[10], TIME).unwrap();
        let db = Database::open(&middle).unwrap();
        assert_eq!(responses(&db, ids[9]), [ids[10]]);
        assert!(create_response(&db, ids[10], &ANSWER, TIME).is_err());
        assert!(create_response(&db, ids[11], &ANSWER, TIME).is_ok());
    }

    #[test]
    fn a_document_can_have_as_many_responses_as_fit_into_a_bucket() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let top = create_document(&db, &ANSWER, TIME).unwrap();
        let db = Database::open(&top.image).unwrap();
        let with = |count: u32| {
            let mut image = Image::new(&db, None).unwrap();
            let mut parents = Parents::new(&db).unwrap();
            let parent = parents.read(top.note_id).unwrap();
            (0..count).for_each(|n| parent.add_response(0x10_0002 + 4 * n));
            parents.finish(&mut image)?;
            image.finish()
        };
        let full = Database::open(&with(15_800).unwrap()).unwrap();
        let listed = responses(&full, top.note_id);
        assert_eq!(listed.len(), 15_800);
        assert_eq!(listed[15_799], 0x10_0002 + 4 * 15_799);
        assert!(with(16_000).is_err());

        // Notes then keeps the list elsewhere, which is not supported.
        let mut outside = top.image.clone();
        outside[note(&db, top.note_id).file_offset as usize + 38] |= 0x80;
        let db = Database::open(&outside).unwrap();
        let error = create_response(&db, top.note_id, &ANSWER, TIME).unwrap_err();
        assert!(error.to_string().contains("too many responses"), "{error}");
    }

    #[test]
    fn a_database_without_lists_of_responses_gets_none() {
        let mut raw = embedded_seed_bytes().unwrap();
        raw[HEADER_OPTIONS] |= NO_RESPONSE_LISTS;
        let db = Database::open(&raw).unwrap();
        let top = create_document(&db, &ANSWER, TIME).unwrap();
        let db = Database::open(&top.image).unwrap();
        let new = create_response(&db, top.note_id, &ANSWER, TIME).unwrap();
        let after = Database::open(&new.image).unwrap();
        assert_eq!(record(&db, top.note_id), record(&after, top.note_id));
        assert_eq!(u32_of(&record(&after, new.note_id), 80), 0);
        let last = last_logged(&after);
        assert_eq!(last[46..62], record(&db, top.note_id)[10..26]);
    }

    #[test]
    fn only_documents_can_get_responses() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let table = read_id_table(&Image::new(&db, None).unwrap()).unwrap();
        for n in db.enumerate_notes().unwrap().notes {
            let id = n.rrv_identifier;
            let listed = table
                .iter()
                .any(|r| r.1 <= id && id <= r.1 + 4 * u32::from(r.0));
            let result = create_response(&db, id, &ANSWER, TIME);
            assert_eq!(
                result.is_ok(),
                listed && n.header.note_class == NoteClass(1)
            );
        }
        assert!(create_response(&db, 0x7FF2, &ANSWER, TIME).is_err());
        let own = [("$REF", FieldValue::Text("x"))];
        let document = table[0].1;
        assert!(create_response(&db, document, &own, TIME).is_err());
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
        let long = "x".repeat(0x7FFD);
        let too_long = "x".repeat(0x7FFE);
        let a = ("TextA", FieldValue::Text("a"));
        for fields in [
            &[("$UpdatedBy", FieldValue::Text("x"))][..],
            &[("$New", FieldValue::Text("x"))],
            &[
                ("New", FieldValue::Text("x")),
                ("NEW", FieldValue::Text("x")),
            ],
            &[a, ("texta", FieldValue::Text("b"))],
            &[("TextA", FieldValue::Text(&too_long))],
            // Each value is allowed, both together are not.
            &[
                ("TextA", FieldValue::Text(&long)),
                ("TextE", FieldValue::Text(&long)),
            ],
            &[("NumberA", FieldValue::Number(f64::INFINITY))],
        ] {
            assert!(create_document(&db, fields, TIME).is_err());
        }
        assert!(create_document(&db, &[a], TIME).is_ok());
        let large = [
            ("TextA", FieldValue::Text(&long)),
            ("NumberA", FieldValue::Number(1.0)),
        ];
        assert!(create_document(&db, &large, TIME).is_ok());
    }

    #[test]
    fn damaged_files_cause_errors_and_no_panics_1() {
        change_damaged_files(0);
    }

    #[test]
    fn damaged_files_cause_errors_and_no_panics_2() {
        change_damaged_files(1);
    }

    #[test]
    fn damaged_files_cause_errors_and_no_panics_3() {
        change_damaged_files(2);
    }

    /// One third of the damaged files, so that the tests run side by side.
    fn change_damaged_files(part: usize) {
        let long = "ß".repeat(1000);
        let long = FieldValue::LongText(&long);
        let plain = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let seed = crate::add_field(&plain, 0x8F6, "Long", long, None).unwrap();
        let index = seed
            .windows(8)
            .step_by(256)
            .position(|w| w == [0, 0, 0, 0xFF, 0, 0x10, 0, 0])
            .unwrap()
            * 256;
        let intact = Database::open(&seed).unwrap();
        let bucket = intact.summary_bucket_offsets().unwrap()[0] as usize;
        let block = intact.info2().unwrap().bdbs[0].position_pages as usize * 256;
        let notes = intact.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == 0x8F6).unwrap();
        let object = note.header.non_summary_data_identifier as usize * 256;
        let record = note.file_offset as usize;
        let table = seed
            .windows(6)
            .step_by(256)
            .position(|w| w[..2] == [0x1B, 0] && w[3..6] == [1, 0, 0])
            .unwrap()
            * 256;
        let mut state = 0x9E37_79B9u32;
        let mut accepted = 0;
        for round in 0..210 {
            let mut raw = seed.clone();
            let (start, len) = [
                (0, 0x400),
                (index, 0x4000),
                (bucket, 0x100),
                (block, 0x2000),
                (table, 0x180),
                (record, 0x100),
                (object, 68),
            ][round % 7];
            for _ in 0..1 + round % 6 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                raw[start + (state >> 8) as usize % len] = (state >> 3) as u8;
            }
            if round % 3 != part {
                continue;
            }
            let Ok(db) = Database::open(&raw) else {
                continue;
            };
            let _ = crate::delete_document(&db, 0x8F6, TIME);
            let value = FieldValue::Text("a longer text than before");
            accepted += u32::from(create_document(&db, &[("TextA", value)], TIME).is_ok());
            let _ = crate::set_field(&db, 0x8F6, "TextA", value, Some(TIME));
            let _ = crate::add_field(&db, 0x8F6, "New name", value, Some(TIME));
            let _ = crate::set_field(&db, 0x8F6, "Long", value, Some(TIME));
            let _ = crate::add_field(&db, 0x8F6, "More", long, Some(TIME));
            // Everything that makes room.
            if let Ok(mut image) = Image::new(&db, Some(TIME)) {
                let _ = image.add_id_bucket();
                let _ = image.add_bucket(9000);
                if let Ok(mut index) = IdIndex::locate(&image) {
                    for i in 0..150u8 {
                        let mut oid = [i; 28];
                        oid[..4].copy_from_slice(&(u32::from(i) << 9).to_le_bytes());
                        let _ = index.insert(&mut image, &oid, 0x9000 + u32::from(i));
                    }
                }
                let _ = image.finish();
            }
        }
        assert!(accepted > 0);
    }
}

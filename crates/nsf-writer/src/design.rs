//! Take over design elements from another database: forms, views and what
//! belongs to them.
//!
//! Design elements are notes like documents, but take their IDs from the range
//! of the objects and are not in the list of documents. Notes copies them with
//! their version and signature. In a replica they keep their universal ID;
//! elsewhere its first half becomes the ID of the database, also where one
//! element refers to another. The index of a view and the documents in a folder
//! are not part of the copy; Notes creates the index when the view is opened.

use std::collections::HashSet;
use std::ops::Range;

use nsf_core::{
    Bdb, Database, FieldKind, FileObject, ItemWalkStop, NoteClass, NoteItem, ResolvedNote, Result,
    Timedate, ITEM_COMPRESSED, ITEM_NO_TYPE_WORD, ITEM_PLACEHOLDER, ITEM_SEALED,
};

use crate::attach::{put_object, store_object, OBJECT_CLASS};
use crate::create::{new_universal_id, take_data_id};
use crate::edit::{
    advance_time, check_version, put_time, put_u16, put_u32, refuse, u16_of, u32_of, with_zone,
    Image,
};
use crate::index::IdIndex;
use crate::names::type_word;
use crate::record::{Record, ORIGINATOR, ORIGINATOR_LEN};

/// Newest modification of a design element, in two places.
const HEADER_DESIGN_TIMES: [usize; 2] = [0xAC, 0x342];
/// IDs of the default elements, one for every note class from 2 on.
const HEADER_DEFAULTS: usize = 0x14C;
const HEADER_DATABASE_ID: Range<usize> = 0x0A..0x12;
const HEADER_REPLICA_ID: Range<usize> = 0xB4..0xBC;
const CLASS_DEFAULT: u16 = 0x8000;
/// What a copy keeps of the note flags. `0x0004` stands for attached files.
const KEPT_FLAGS: u16 = 0x4204;

const FLAG_DELETED: u16 = 0x0001;

const TITLE: &str = "$TITLE";
const FLAGS: &str = "$Flags";
/// Objects that belong to one database: the index of a view and the documents
/// in a folder. Notes creates them when they are needed, together with the
/// entry of the folder in the superblock.
const LOCAL_OBJECTS: [&str; 4] = [
    "$Collection",
    "$ViewContainer",
    "$FolderObject",
    "$FolderIDTable",
];

/// A design element that [`copy_design`] can take over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignElement {
    pub note_id: u32,
    pub class: NoteClass,
    /// Name and aliases as they are stored, separated by `|`.
    pub title: String,
    /// `$Flags`; for instance `F` marks a folder and `U` a subform.
    pub flags: String,
}

impl DesignElement {
    /// Is this the name or an alias of the element? Upper and lower case do not
    /// matter.
    pub fn is_named(&self, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        self.title.to_lowercase() == name
            || self
                .title
                .split('|')
                .any(|t| t.trim().to_lowercase() == name)
    }
}

/// The design elements of a database that can be copied: forms, views and
/// everything stored as such (subforms, pages, folders, images, outlines, ...),
/// shared fields and script libraries. Agents, the access control list, the
/// database icon and the help documents are not among them.
pub fn design_elements(db: &Database) -> Result<Vec<DesignElement>> {
    let Some(bdb) = db.bucket_descriptor_block()? else {
        return Ok(Vec::new());
    };
    let notes = db.enumerate_notes()?.notes;
    let elements = notes.iter().filter_map(|note| element(db, &bdb, note));
    Ok(elements.collect())
}

fn element(db: &Database, bdb: &Bdb, note: &ResolvedNote) -> Option<DesignElement> {
    let class = note.header.note_class;
    let base = class.0 & !CLASS_DEFAULT;
    let known = [
        NoteClass::FORM,
        NoteClass::VIEW,
        NoteClass::FIELD,
        NoteClass::FILTER,
    ];
    if note.header.status_flags & FLAG_DELETED != 0 || !known.contains(&base) {
        return None;
    }
    let items = db.note_items(note);
    let text = |name: &str| {
        let named = |i: &&NoteItem<'_>| bdb.name(i.name_id) == Some(name);
        let item = items.iter().find(named)?;
        Some(match item.effective_kind(bdb.field_kind(item.name_id)) {
            FieldKind::TextList => item.as_text_list()?.join("|"),
            _ => item.as_text(),
        })
    };
    let flags = text(FLAGS).unwrap_or_default();
    if base == NoteClass::FILTER && !flags.contains(['s', 'h']) {
        return None;
    }
    Some(DesignElement {
        note_id: note.rrv_identifier,
        class,
        title: text(TITLE).unwrap_or_default(),
        flags,
    })
}

/// Copy design elements, given by their note IDs in `source`, into `db`.
///
/// The source may have an older format. Elements that they need, such as
/// subforms, have to be in the list as well. Folders are empty in the copy. If
/// `db` already has a default form or view, it stays the default.
///
/// Returns an error, and never a partial result, if an element is not one of
/// [`design_elements`] or cannot be read completely, or if `db` has it already
/// or has one of the same class and title. Only ODS 55 can be written.
pub fn copy_design(
    db: &Database,
    source: &Database,
    elements: &[u32],
    copied: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let copied = with_zone(db, copied);
    let names = source
        .bucket_descriptor_block()?
        .ok_or_else(|| refuse(TITLE, "the source has no field names"))?;
    let class = |e: &DesignElement| e.class.0 & !CLASS_DEFAULT;
    let mut present = HashSet::new();
    for e in design_elements(db)? {
        present.insert((class(&e), e.flags, e.title.to_lowercase()));
    }
    let notes = source.enumerate_notes()?.notes;
    let mut seen = HashSet::new();
    let mut copies = Vec::new();
    for &id in elements {
        let note = notes.iter().find(|n| n.rrv_identifier == id);
        let found = note.and_then(|n| Some((n, element(source, &names, n)?)));
        let (note, e) = found
            .ok_or_else(|| refuse(TITLE, format!("note {id:X} is no design element to copy")))?;
        if !seen.insert(id) {
            return Err(refuse(&e.title, "is given twice"));
        }
        if present.contains(&(class(&e), e.flags.clone(), e.title.to_lowercase())) {
            return Err(refuse(
                &e.title,
                "the database has a design element of this name",
            ));
        }
        copies.push(Copy::read(source, &names, note, e.title)?);
    }

    let mut image = Image::new(db, Some(copied))?;
    let mut index = IdIndex::locate(&image)?;
    // All names at once, because the table of names is compressed.
    let fields: Vec<(&str, u16)> = copies
        .iter()
        .flat_map(|c| c.items.iter().map(|i| (i.name, i.word)))
        .collect();
    let mut numbers = image.typed_name_numbers(&fields)?.into_iter();
    let replica = db.bytes()[HEADER_REPLICA_ID] == source.bytes()[HEADER_REPLICA_ID];
    for copy in &copies {
        let mut originator = copy.originator;
        if !replica {
            originator[..8].copy_from_slice(&db.bytes()[HEADER_DATABASE_ID]);
        }
        if index.contains(&image.bytes, &originator[..16])? {
            if replica {
                return Err(refuse(&copy.title, "the database has this design element"));
            }
            originator[..16].copy_from_slice(&new_universal_id(&image, &index, copied)?);
        }
        let mut class = copy.class;
        let id = take_data_id(&mut image)?;
        if class & CLASS_DEFAULT != 0 {
            let place = (class & !CLASS_DEFAULT).trailing_zeros() as usize - 1;
            let place = HEADER_DEFAULTS + 4 * place;
            if u32_of(&image.bytes, place) == 0 {
                put_u32(&mut image.bytes, place, id);
            } else {
                class &= !CLASS_DEFAULT;
            }
        }
        let mut record = Record::copy(id, &originator, class, copy.flags, copied)?;
        for (item, (name, same_type)) in copy.items.iter().zip(&mut numbers) {
            let mut data = item.data.clone();
            if let Some(file) = &item.file {
                let (object, kept) = copy_file(&mut image, source, file, copy.class)
                    .map_err(|e| refuse(&copy.title, format!("file '{}': {e}", file.name)))?;
                put_u32(&mut data, 2, object);
                if !kept {
                    let encoding = u16_of(&data, 10) & !0x000F;
                    put_u16(&mut data, 10, encoding, "file")?;
                }
            }
            if !replica && item.word == type_word(FieldKind::NoteRefList) {
                // A number of entries and as many universal IDs.
                for unid in data.get_mut(2..).unwrap_or_default().chunks_exact_mut(16) {
                    unid[..8].copy_from_slice(&db.bytes()[HEADER_DATABASE_ID]);
                }
            }
            // Objects always have their type in the value.
            let (value, flag) = if same_type && item.word != type_word(FieldKind::Object) {
                (data, ITEM_NO_TYPE_WORD)
            } else {
                ([&item.word.to_le_bytes()[..], &data].concat(), 0)
            };
            record
                .add_raw(
                    name,
                    item.flags | flag,
                    item.duplicate,
                    item.sequence,
                    value,
                )
                .ok_or_else(|| refuse(&copy.title, format!("'{}' is too long", item.name)))?;
        }
        insert(&mut image, &mut index, id, &originator, record)?;
    }
    if !copies.is_empty() {
        for place in HEADER_DESIGN_TIMES {
            advance_time(&mut image.bytes, place, copied)?;
        }
    }
    image.finish()
}

/// Add a design note that is made here. The items have a name, a type, flags
/// and a value.
pub(crate) fn insert_own_note(
    image: &mut Image<'_>,
    class: u16,
    items: &[(&str, u16, u16, Vec<u8>)],
    created: Timedate,
) -> Result<u32> {
    let mut index = IdIndex::locate(image)?;
    let mut originator = [0; ORIGINATOR_LEN];
    originator[..16].copy_from_slice(&new_universal_id(image, &index, created)?);
    put_u32(&mut originator, 16, 1);
    put_time(&mut originator, 20, created);
    let fields: Vec<_> = items.iter().map(|i| (i.0, i.1)).collect();
    // The table of names stays as it is if there are no new ones.
    let numbers = if fields.is_empty() {
        Vec::new()
    } else {
        image.typed_name_numbers(&fields)?
    };
    let id = take_data_id(image)?;
    let mut record = Record::copy(id, &originator, class, 0, created)?;
    for ((name, word, flags, data), (number, same_type)) in items.iter().zip(numbers) {
        let (value, flag) = if same_type {
            (data.clone(), ITEM_NO_TYPE_WORD)
        } else {
            ([&word.to_le_bytes()[..], data].concat(), 0)
        };
        record
            .add_raw(number, flags | flag, 0, 1, value)
            .ok_or_else(|| refuse(name, "is too long"))?;
    }
    insert(image, &mut index, id, &originator, record)?;
    Ok(id)
}

fn insert(
    image: &mut Image<'_>,
    index: &mut IdIndex,
    id: u32,
    originator: &[u8],
    record: Record,
) -> Result<()> {
    let record = record.write(image)?;
    let (bucket, slot) = image.insert_record(&record, None)?;
    image.count_record(0, record.len());
    image.set_rrv_entry(id, None, bucket, slot)?;
    image.log_change(&record, true, None)?;
    index.insert(image, originator, id)
}

/// Copy an attached file. Also returns whether it still has the encoding of the
/// source; files of older databases are stored without compression.
fn copy_file(
    image: &mut Image<'_>,
    source: &Database,
    file: &FileObject,
    class: u16,
) -> Result<(u32, bool)> {
    let class = class & !CLASS_DEFAULT;
    // Reading it checks that it is complete.
    let contents = source.read_file_object(file);
    let contents = contents.map_err(|e| refuse("$FILE", e.to_string()))?;
    if let Some(record) = source.object_record(file.object_identifier) {
        let mut header = record.to_vec();
        header[OBJECT_CLASS..OBJECT_CLASS + 2].copy_from_slice(&class.to_le_bytes());
        return Ok((put_object(image, &header, &[])?, true));
    }
    Ok((store_object(image, class, &contents)?, false))
}

/// What is taken over from a note.
struct Copy<'a> {
    title: String,
    class: u16,
    flags: u16,
    originator: [u8; ORIGINATOR_LEN],
    items: Vec<CopiedItem<'a>>,
}

struct CopiedItem<'a> {
    name: &'a str,
    /// Type of the value.
    word: u16,
    /// Without the flag that depends on the table of names.
    flags: u16,
    duplicate: u8,
    sequence: u8,
    /// Without the type.
    data: Vec<u8>,
    file: Option<FileObject>,
}

impl<'a> Copy<'a> {
    fn read(db: &Database, names: &'a Bdb, note: &ResolvedNote, title: String) -> Result<Self> {
        let refuse = |detail: String| refuse(&title, detail);
        let walk = db.note_items_walk(note);
        let record = db.note_record(note).unwrap_or_default();
        if walk.stop != ItemWalkStop::Complete
            || !walk.unreached.is_empty()
            || walk.header_count_adjusted
        {
            return Err(refuse("is not completely readable".into()));
        }
        let header = &note.header;
        let mut originator = [0; ORIGINATOR_LEN];
        // At the same place in all versions.
        let stored = record.get(ORIGINATOR..ORIGINATOR + ORIGINATOR_LEN);
        originator.copy_from_slice(stored.ok_or_else(|| refuse("is damaged".into()))?);
        let mut items = Vec::new();
        for (i, item) in walk.items.iter().enumerate() {
            let name = names.name(item.name_id);
            let name = name.ok_or_else(|| refuse("has a field without a name".into()))?;
            let descriptor = usize::from(header.header_len) + 8 * i;
            let descriptor = record.get(descriptor..descriptor + 8);
            let descriptor = descriptor.ok_or_else(|| refuse("is damaged".into()))?;
            if item.type_flags & ITEM_SEALED != 0 {
                return Err(refuse(format!("'{name}' is encrypted")));
            }
            if item.is_damaged() {
                return Err(refuse(format!("'{name}' is damaged")));
            }
            let id = usize::from(item.name_id);
            let of_name = names
                .unk_class_bytes
                .get(id)
                .zip(names.unk_type_bytes.get(id));
            let word = if item.type_flags & ITEM_NO_TYPE_WORD != 0 {
                of_name.map(|(&class, &kind)| u16::from_be_bytes([class, kind]))
            } else if item.value.is_empty() && item.type_flags & ITEM_PLACEHOLDER != 0 {
                Some(0)
            } else {
                item.type_word()
            };
            let word = word.ok_or_else(|| refuse(format!("'{name}' is of unknown type")))?;
            let data = item.data().to_vec();
            let mut file = None;
            if word == type_word(FieldKind::Object) {
                if LOCAL_OBJECTS.contains(&name) {
                    continue;
                }
                let value = [&word.to_le_bytes()[..], &data].concat();
                file = FileObject::parse(&value, false)
                    .filter(|f| f.object_type == 0 && data.len() >= 12);
                if file.is_none() {
                    return Err(refuse(format!("'{name}' is an object of unknown type")));
                }
            }
            // Older databases may have the same number twice.
            let count = items
                .iter()
                .filter(|i: &&CopiedItem<'_>| i.name == name)
                .count();
            let duplicate =
                u8::try_from(count).map_err(|_| refuse(format!("'{name}' occurs too often")))?;
            items.push(CopiedItem {
                name,
                word,
                flags: item.type_flags & !(ITEM_COMPRESSED | ITEM_NO_TYPE_WORD),
                duplicate,
                sequence: descriptor[7],
                data,
                file,
            });
        }
        Ok(Self {
            class: header.note_class.0,
            flags: header.status_flags & KEPT_FLAGS,
            title,
            originator,
            items,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_document, FieldValue};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const LATER: Timedate = Timedate {
        inner_0: 6_100_000,
        inner_1: 2_470_000,
    };
    const SUMMARY: u16 = nsf_core::ITEM_SUMMARY;

    type Items = Vec<(&'static str, FieldKind, Vec<u8>)>;

    /// A new database with these design notes, given by class and items. The
    /// last eight bytes of their universal IDs are their number.
    fn database(notes: &[(u16, Items)]) -> Database {
        let raw = create_database("Design", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut index = IdIndex::locate(&image).unwrap();
        for (number, (class, items)) in notes.iter().enumerate() {
            let fields: Vec<_> = items.iter().map(|i| (i.0, type_word(i.1))).collect();
            let names = image.typed_name_numbers(&fields).unwrap();
            let id = take_data_id(&mut image).unwrap();
            let mut originator = [0x5A; ORIGINATOR_LEN];
            originator[8..16].copy_from_slice(&(number as u64 + 1).to_le_bytes());
            originator[16..20].copy_from_slice(&3u32.to_le_bytes());
            let mut record = Record::copy(id, &originator, *class, 0x4000, TIME).unwrap();
            for ((_, kind, data), (name, _)) in items.iter().zip(names) {
                let mut data = data.clone();
                if data == FILE_NOTE {
                    let object = store_object(&mut image, *class, b"contents").unwrap();
                    put_u32(&mut data, 2, object);
                }
                let value = [&type_word(*kind).to_le_bytes()[..], &data].concat();
                record.add_raw(name, SUMMARY, 0, 3, value).unwrap();
            }
            insert(&mut image, &mut index, id, &originator, record).unwrap();
        }
        Database::open(&image.finish().unwrap()).unwrap()
    }

    /// The descriptor of an attached file of eight bytes, "a.txt".
    const FILE_NOTE: [u8; 42] = {
        let mut out = [0; 42];
        out[6] = 5;
        out[16] = 8;
        let name = *b"a.txt";
        let mut i = 0;
        while i < 5 {
            out[36 + i] = name[i];
            i += 1;
        }
        out
    };

    fn text(name: &'static str, value: &str) -> (&'static str, FieldKind, Vec<u8>) {
        (name, FieldKind::Text, value.as_bytes().to_vec())
    }

    fn view(title: &str, flags: &str) -> Items {
        vec![text("$TITLE", title), text("$Flags", flags)]
    }

    fn source() -> Database {
        let mut form = view("Kunde", "");
        let reference = [&[1, 0][..], &[0x5A; 8], &2u64.to_le_bytes()].concat();
        form.push(("$Verweis", FieldKind::NoteRefList, reference));
        form.push(("$FILE", FieldKind::Object, FILE_NOTE.to_vec()));
        let mut folder = view("Ablage|Kurz", "FY");
        // Objects that stay behind. Their contents do not matter.
        for name in ["$Collection", "$FolderObject", "$FolderIDTable"] {
            folder.push((name, FieldKind::Object, vec![9, 0, 1, 1, 0, 0]));
        }
        database(&[
            (NoteClass::FORM, form),
            (NoteClass::VIEW | CLASS_DEFAULT, view("Alle", "Y")),
            (NoteClass::VIEW, folder),
            (NoteClass::FILTER, view("Agent", "f")),
            (NoteClass::FILTER, view("Bibliothek", "s")),
        ])
    }

    fn ids(db: &Database) -> Vec<u32> {
        let elements = design_elements(db).unwrap();
        elements.iter().map(|e| e.note_id).collect()
    }

    fn item_names(db: &Database, id: u32) -> Vec<String> {
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        let items = db.note_items(note);
        let name = |i: &NoteItem<'_>| names.name(i.name_id).unwrap().to_owned();
        items.iter().map(name).collect()
    }

    #[test]
    fn forms_and_views_get_a_copy() {
        let source = source();
        let found = design_elements(&source).unwrap();
        let titles: Vec<_> = found.iter().map(|e| &e.title[..]).collect();
        assert_eq!(titles, ["Kunde", "Alle", "Ablage|Kurz", "Bibliothek"]);

        let raw = create_database("Ziel", LATER).unwrap();
        let empty = Database::open(&raw).unwrap();
        let fields = [("Form", FieldValue::Text("Kunde"))];
        let with_document = create_document(&empty, &fields, LATER).unwrap().image;
        let target = Database::open(&with_document).unwrap();
        let raw = copy_design(&target, &source, &ids(&source), LATER).unwrap();
        let db = Database::open(&raw).unwrap();

        let copies = design_elements(&db).unwrap();
        let of = |e: &DesignElement| (e.title.clone(), e.flags.clone(), e.class);
        assert_eq!(
            copies.iter().map(of).collect::<Vec<_>>(),
            found.iter().map(of).collect::<Vec<_>>()
        );
        // The view is the default one, and known as such in the file header.
        assert_eq!(u32_of(&raw, HEADER_DEFAULTS + 8), copies[1].note_id);
        assert_eq!(
            item_names(&db, copies[2].note_id),
            ["$TITLE", "$Flags"],
            "a folder without its documents"
        );

        // In another database the first half of the universal ID changes, also
        // where one element refers to another. The version stays.
        let notes = db.enumerate_notes().unwrap().notes;
        let form = notes.iter().find(|n| n.rrv_identifier == copies[0].note_id);
        let form = form.unwrap();
        let record = db.note_record(form).unwrap();
        let unid = &record[ORIGINATOR..ORIGINATOR + 16];
        assert_eq!(unid[..8], raw[HEADER_DATABASE_ID]);
        assert_eq!(unid[8..], 1u64.to_le_bytes());
        assert_eq!(form.header.sequence_number, 3);
        let items = db.note_items(form);
        let reference = items[2].data();
        assert_eq!(reference[2..10], raw[HEADER_DATABASE_ID]);
        assert_eq!(reference[10..18], 2u64.to_le_bytes());

        let files = db.file_objects(form);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "a.txt");
        assert_eq!(db.read_file_object(&files[0]).unwrap(), b"contents");
        assert_eq!(notes.len(), 5, "the document is still there");
    }

    #[test]
    fn a_replica_keeps_the_universal_ids() {
        let source = source();
        let mut raw = create_database("Ziel", LATER).unwrap();
        raw[HEADER_REPLICA_ID].copy_from_slice(&source.bytes()[HEADER_REPLICA_ID]);
        let target = Database::open(&raw).unwrap();
        let raw = copy_design(&target, &source, &ids(&source)[..1], LATER).unwrap();
        let db = Database::open(&raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let record = db.note_record(&notes[0]).unwrap();
        assert_eq!(record[ORIGINATOR..ORIGINATOR + 8], [0x5A; 8]);
    }

    #[test]
    fn a_default_view_stays_the_default() {
        let own = (NoteClass::VIEW | CLASS_DEFAULT, view("Eigene", "Y"));
        let source = source();
        let target = Database::open(&create_database("Ziel", LATER).unwrap()).unwrap();
        let first = database(&[own]);
        let raw = copy_design(&target, &first, &ids(&first), LATER).unwrap();
        let place = u32_of(&raw, HEADER_DEFAULTS + 8);
        assert_ne!(place, 0);
        let target = Database::open(&raw).unwrap();
        let raw = copy_design(&target, &source, &ids(&source), LATER).unwrap();
        assert_eq!(u32_of(&raw, HEADER_DEFAULTS + 8), place);
        let db = Database::open(&raw).unwrap();
        let default = |e: &&DesignElement| e.class.0 & CLASS_DEFAULT != 0;
        let elements = design_elements(&db).unwrap();
        assert_eq!(elements.iter().filter(default).count(), 1);
    }

    #[test]
    fn unsuitable_elements_are_refused() {
        let source = source();
        let target = Database::open(&create_database("Ziel", LATER).unwrap()).unwrap();
        let all = ids(&source);
        let copy = |db: &Database, ids: &[u32]| copy_design(db, &source, ids, LATER);
        assert!(copy(&target, &[all[0], all[0]]).is_err(), "given twice");
        assert!(copy(&target, &[0x8F6]).is_err(), "no such note");
        let notes = source.enumerate_notes().unwrap().notes;
        let agent = notes.iter().find(|n| !all.contains(&n.rrv_identifier));
        assert!(copy(&target, &[agent.unwrap().rrv_identifier]).is_err());

        let once = Database::open(&copy(&target, &all).unwrap()).unwrap();
        assert!(copy(&once, &all[..1]).is_err(), "the same title");

        let unknown = vec![text("$TITLE", "X"), ("$Neu", FieldKind::Object, vec![7; 6])];
        let unknown = database(&[(NoteClass::FORM, unknown)]);
        let error = copy_design(&target, &unknown, &ids(&unknown), LATER).unwrap_err();
        assert!(error.to_string().contains("$Neu"), "{error}");
    }

    #[test]
    fn a_damaged_source_does_not_panic() {
        let source = source();
        let target = Database::open(&create_database("Ziel", LATER).unwrap()).unwrap();
        let notes = source.enumerate_notes().unwrap().notes;
        let bytes = source.bytes();
        let records: Vec<usize> = notes
            .iter()
            .map(|n| source.note_record(n).unwrap().as_ptr() as usize - bytes.as_ptr() as usize)
            .collect();
        let mut state = 1u32;
        let mut next = |limit: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as usize % limit
        };
        let mut copied = 0;
        for round in 0..50 {
            let mut raw = bytes.to_vec();
            for _ in 0..1 + round % 4 {
                let at = records[next(records.len())] + next(400);
                raw[at] ^= 1 << next(8);
            }
            let Ok(db) = Database::open(&raw) else {
                continue;
            };
            let Ok(elements) = design_elements(&db) else {
                continue;
            };
            for e in elements {
                if let Ok(raw) = copy_design(&target, &db, &[e.note_id], LATER) {
                    let copy = Database::open(&raw).unwrap();
                    assert_eq!(design_elements(&copy).unwrap().len(), 1);
                    copied += 1;
                }
            }
        }
        assert!(copied > 20, "{copied}");
    }
}

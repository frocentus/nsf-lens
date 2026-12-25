//! Attach files to documents, and remove them.
//!
//! The bytes of a file are an object with pages and an ID of its own. The note
//! refers to it with a `$FILE` item, and its rich text may name the file where
//! readers should find it. Files are compressed with LZ1 if that makes them
//! smaller.

use sha1::{Digest, Sha1};

use nsf_core::{
    compress_lz1, Database, Error, FieldKind, NoteClass, ResolvedNote, Result, Timedate,
};

use crate::create::take_data_id;
use crate::delete::{release_file, shares_files};
use crate::edit::{
    check_version, encode_text, find_note, next_time, put_time, put_u16, put_u32, refuse, store,
    with_zone, Encoded, Image,
};
use crate::pages::PAGE;
use crate::record::{same_name, Record};
use crate::richtext::file_reference;

const FILE: &str = "$FILE";
const DESCRIPTOR: usize = 36;
/// Compression type in the descriptor.
const LZ1: usize = 2;
const MAX_NAME: usize = 255;
/// The object and its size have to fit into 31 bits.
const MAX_FILE: usize = 0x7FFF_0000;

pub(crate) const OBJECT_HEADER: usize = 115;
pub(crate) const OBJECT_CLASS: usize = 6;
pub(crate) const OBJECT_KIND: usize = 10;
/// In the kind of an object: its data is compressed with LZ1.
const OBJECT_LZ1: u8 = 0x10;
const OBJECT_SEVERAL_PAGES: usize = 22;
/// 40 hexadecimal digits SHA-1 and 8 of the length.
const OBJECT_DIGEST: usize = 24;
const OBJECT_DIGEST_FLAG: usize = 97;

/// A file to attach. The times are those of the file itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NewFile<'a> {
    /// Without a folder.
    pub name: &'a str,
    pub data: &'a [u8],
    pub created: Timedate,
    pub modified: Timedate,
}

/// Attach a file to a document.
///
/// With `rich_text` the name of the file is appended to that field as a new
/// paragraph, and is a link to the file. The field is created if the document does not
/// have it. Without it Notes shows the file below the document, like the ones
/// of mails from the Internet. `modified` works as in [`crate::set_field`].
///
/// Returns an error, and never a partial result, if the document already has a
/// file of this name, if it is encrypted, or if the rich text field cannot be
/// changed. Only ODS 55 is supported.
pub fn attach_file(
    db: &Database,
    note_id: u32,
    file: NewFile<'_>,
    rich_text: Option<&str>,
    modified: Option<Timedate>,
) -> Result<Vec<u8>> {
    check_version(db, "attachment")?;
    let name = encode_file_name(file.name)?;
    if file.data.len() > MAX_FILE {
        return Err(refuse(FILE, "the file is larger than 2 GB"));
    }
    let modified = modified.map(|t| next_time(db, t)).transpose()?;
    let (note, mut record) = read_document(db, note_id)?;
    if record.file_names().iter().any(|n| same_name(n, &name)) {
        return Err(refuse(FILE, "the document has a file of this name"));
    }

    let mut image = Image::new(db, modified)?;
    record.touch(modified);
    let packed = compress_lz1(file.data);
    let (object, compression) = if packed.len() < file.data.len() {
        let class = NoteClass::DOCUMENT;
        let object = store_compressed(&mut image, class, &packed, file.data.len())?;
        (object, LZ1)
    } else {
        (store_object(&mut image, NoteClass::DOCUMENT, file.data)?, 0)
    };
    let times = [file.created, file.modified].map(|t| with_zone(db, t));
    let mut descriptor = file_descriptor(&name, file.data.len(), object, times)?;
    put_u16(&mut descriptor, 10, compression, "compression")?;
    let (number, _) = image.all_name_numbers(&[(FILE, FieldKind::Object)])?[0];
    record.add_file(number, &descriptor)?;

    if let Some(field) = rich_text {
        let reference = file_reference(&name);
        if record.has(|name| name == field) {
            record.append_rich_text(field, &reference)?;
        } else {
            let value = Encoded {
                flags: 0,
                kind: FieldKind::RichText,
                summary: Some(false),
                values: vec![reference],
                files: Vec::new(),
            };
            let (number, same_type) = image.name_numbers(&[(field, value.kind)])?[0];
            record.add_value(field, number, same_type, value)?;
        }
    }
    store(image, &note, record)
}

/// Remove an attached file from a document, with its links in rich text.
///
/// Upper and lower case do not matter in `name`. As in Notes, a rich text field
/// that contains nothing but the link is removed as well. In a MIME message, the
/// part with the file is removed. `modified` works as in [`crate::set_field`]. The contents of the file may stay in unused parts of
/// the database until Notes compacts it.
///
/// Returns an error, and never a partial result, if the document has no file or
/// several files of this name, if it is encrypted, if its rich text or MIME parts
/// cannot be read completely, or if the file is the text of a MIME message or
/// belongs to a signed one. Only ODS 55 is supported.
pub fn remove_file(
    db: &Database,
    note_id: u32,
    name: &str,
    modified: Option<Timedate>,
) -> Result<Vec<u8>> {
    check_version(db, "attachment")?;
    let name = encode_text(FILE, name)?;
    let modified = modified.map(|t| next_time(db, t)).transpose()?;
    let (note, mut record) = read_document(db, note_id)?;
    record.touch(modified);
    let object = record.remove_file(&name)?;
    record.remove_links(&name)?;
    if shares_files(db, &db.enumerate_notes()?.notes, note_id, &[object])? {
        return Err(refuse(FILE, "the file belongs to another note as well"));
    }
    let mut image = Image::new(db, modified)?;
    release_file(&mut image, object)?;
    store(image, &note, record)
}

/// A document whose files can be changed.
fn read_document(db: &Database, note_id: u32) -> Result<(ResolvedNote, Record)> {
    let note = find_note(db, note_id, FILE)?;
    if note.header.note_class != NoteClass(1) || note.header.is_likely_deletion_stub() {
        return Err(refuse(FILE, format!("note {note_id:X} is not a document")));
    }
    let record = Record::read(db, &note, FILE)?;
    record.check_not_in_trash(FILE)?;
    if record.has(|name| name == "$Seal") {
        return Err(refuse(FILE, "the document is encrypted"));
    }
    Ok((note, record))
}

/// The value of a `$FILE` item, without its type word. The times are those of
/// creation and last change.
pub(crate) fn file_descriptor(
    name: &[u8],
    size: usize,
    object: u32,
    times: [Timedate; 2],
) -> Result<Vec<u8>> {
    let mut descriptor = vec![0u8; DESCRIPTOR];
    put_u32(&mut descriptor, 2, object);
    put_u16(&mut descriptor, 6, name.len(), "file name")?;
    put_u32(&mut descriptor, 16, size as u32);
    put_time(&mut descriptor, 20, times[0]);
    put_time(&mut descriptor, 28, times[1]);
    descriptor.extend_from_slice(name);
    descriptor.push(0);
    Ok(descriptor)
}

pub(crate) fn encode_file_name(name: &str) -> Result<Vec<u8>> {
    let forbidden = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
    if name.is_empty() || name.trim() != name || name.ends_with('.') || name.contains(forbidden) {
        return Err(refuse(FILE, "this is not a valid file name"));
    }
    let bytes = encode_text(FILE, name)?;
    if bytes.len() > MAX_NAME {
        return Err(refuse(FILE, "the file name is too long"));
    }
    Ok(bytes)
}

/// Store the bytes of a file, which belongs to a note of this class, and return
/// the ID of the object.
pub(crate) fn store_object(image: &mut Image<'_>, class: u16, data: &[u8]) -> Result<u32> {
    store_data(image, class, 0, data, data.len())
}

/// The same for bytes that are compressed with LZ1. `original` is the size of
/// the file.
fn store_compressed(
    image: &mut Image<'_>,
    class: u16,
    data: &[u8],
    original: usize,
) -> Result<u32> {
    store_data(image, class, OBJECT_LZ1, data, original)
}

fn store_data(
    image: &mut Image<'_>,
    class: u16,
    kind: u8,
    data: &[u8],
    original: usize,
) -> Result<u32> {
    let mut object = object_header(class, OBJECT_HEADER + data.len());
    object[OBJECT_KIND] = 0x80 | kind;
    if !data.is_empty() {
        object[OBJECT_KIND] |= 0x01;
        object[OBJECT_SEVERAL_PAGES] = u8::from(OBJECT_HEADER + original > PAGE);
        let digest = format!("{:X}{:08X}", Sha1::digest(data), data.len());
        object[OBJECT_DIGEST..OBJECT_DIGEST + 48].copy_from_slice(digest.as_bytes());
        object[OBJECT_DIGEST_FLAG] = 0x08;
    }
    put_object(image, &object, data)
}

pub(crate) fn object_header(class: u16, size: usize) -> [u8; OBJECT_HEADER] {
    let mut header = [0; OBJECT_HEADER];
    header[0] = 0x1B;
    put_u32(&mut header, 2, size as u32);
    header[OBJECT_CLASS..OBJECT_CLASS + 2].copy_from_slice(&class.to_le_bytes());
    header[99..101].fill(0xFF);
    header
}

/// Store an object whose header is complete, and return its ID.
pub(crate) fn put_object(image: &mut Image<'_>, header: &[u8], data: &[u8]) -> Result<u32> {
    let id = take_data_id(image)?;
    put_object_at(image, id, (u32::MAX, u32::MAX), header, data)?;
    Ok(id)
}

/// Store an object with an ID whose entry has these unused contents.
pub(crate) fn put_object_at(
    image: &mut Image<'_>,
    id: u32,
    unused: (u32, u32),
    header: &[u8],
    data: &[u8],
) -> Result<()> {
    let size = header.len() + data.len();
    let start = image.allocate_object(size)?;
    image.bytes[start..start + header.len()].copy_from_slice(header);
    image.bytes[start + header.len()..start + size].copy_from_slice(data);
    let entry = ((start / PAGE) as u32, 0);
    image
        .change_rrv_entry(id, |old, low| ((old, low) == unused).then_some(entry))
        .map_err(|_| Error::Unsupported {
            what: "attachment",
            detail: format!("the ID {id:X} for its data is in use"),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::u32_of;
    use crate::template::{embedded_seed_bytes, empty_seed_bytes};
    use crate::{add_field, create_document, delete_document, set_field, FieldValue};
    use nsf_core::FileCompression;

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

    fn file<'a>(name: &'a str, data: &'a [u8]) -> NewFile<'a> {
        NewFile {
            name,
            data,
            created: TIME,
            modified: TIME,
        }
    }

    fn with_document(image: &[u8]) -> (Vec<u8>, u32) {
        let fields = [("Form", FieldValue::Text("Test"))];
        let new = create_document(&open(image), &fields, TIME).unwrap();
        (new.image, new.note_id)
    }

    fn free_pages(db: &Database) -> u32 {
        let map = db.allocation_map().unwrap().unwrap();
        map.as_bytes().iter().map(|b| b.count_ones()).sum()
    }

    /// Names and contents of the attached files.
    fn files(db: &Database, id: u32) -> Vec<(String, Vec<u8>)> {
        let files = db.file_objects(&note(db, id)).into_iter();
        files
            .map(|f| (f.name.clone(), db.read_file_object(&f).unwrap()))
            .collect()
    }

    fn text(db: &Database, id: u32) -> String {
        let fields = db.rich_text(&note(db, id));
        fields.into_iter().map(|f| f.text).collect()
    }

    #[test]
    fn removed_values_outside_the_record_leave_no_trace_in_its_header() {
        let raw = empty_seed_bytes().unwrap();
        let db = open(&raw);
        let [kept, gone] = ["a".repeat(3000), "b".repeat(5000)];
        let fields = [
            ("Kept", FieldValue::LongText(&kept)),
            ("Gone", FieldValue::LongText(&gone)),
        ];
        let new = create_document(&db, &fields, TIME).unwrap();
        let db = open(&new.image);
        let sizes = [&["Gone"][..], &["Kept", "Gone"]].map(|names| {
            let (old, mut record) = read_document(&db, new.note_id).unwrap();
            record.take_items(names);
            let image = store(Image::new(&db, None).unwrap(), &old, record).unwrap();
            let db = open(&image);
            let left = db.note_items(&note(&db, new.note_id)).len();
            (left, note(&db, new.note_id).header.non_summary_data_size)
        });
        assert_eq!(sizes[1], (0, 0));
        assert_eq!(sizes[0].0, 1);
        assert!((3000..3200).contains(&sizes[0].1), "{sizes:?}");
    }

    #[test]
    fn files_of_all_sizes_are_read_back_and_other_notes_stay() {
        let (mut image, id) = with_document(&embedded_seed_bytes().unwrap());
        let start = open(&image);
        let mut expected = Vec::new();
        for size in [0, 1, 141, 142, 5000, 70_000] {
            let data: Vec<u8> = (0..size)
                .map(|n: u32| (n.wrapping_mul(n) / 7) as u8)
                .collect();
            let name = format!("Größe {size} €.bin");
            let field = (size % 2 == 0).then_some("Body");
            let db = open(&image);
            image = attach_file(&db, id, file(&name, &data), field, Some(TIME)).unwrap();
            let after = open(&image);
            let info = after.file_objects(&note(&after, id)).pop().unwrap();
            let object = after.object_record(info.object_identifier).unwrap();
            let pages = object.len().div_ceil(PAGE) as u32;
            // The rich text gets pages of its own once it is too long for the note.
            let long = |db: &Database| {
                let note = note(db, id);
                let inside = db.note_record(&note).unwrap()[39] & 0x20 != 0;
                let size = note.header.non_summary_data_size;
                if inside {
                    0
                } else {
                    size.div_ceil(256)
                }
            };
            assert_eq!(
                free_pages(&db) + long(&db),
                free_pages(&after) + long(&after) + pages
            );
            assert_eq!((info.size, info.host_type), (size, 0));
            assert_eq!(
                (info.created.inner_0, info.modified.inner_0),
                (6_000_000, 6_000_000)
            );
            expected.push((name, data));
        }
        let db = open(&image);
        assert_eq!(files(&db, id), expected);
        let linked = expected.iter().filter(|f| f.1.len() % 2 == 0);
        let linked: Vec<_> = linked.map(|f| f.0.as_str()).collect();
        assert_eq!(text(&db, id), linked.join("\n"));
        assert_eq!(note(&db, id).header.sequence_number, 7);
        for old in start.enumerate_notes().unwrap().notes {
            if old.rrv_identifier != id {
                let new = note(&db, old.rrv_identifier);
                assert_eq!(start.note_record(&old), db.note_record(&new));
            }
        }
        // Deleting the document releases everything.
        let deleted = delete_document(&db, id, TIME).unwrap();
        assert_eq!(free_pages(&open(&deleted)), free_pages(&start));
    }

    #[test]
    fn a_link_is_appended_to_the_rich_text() {
        let (image, id) = with_document(&embedded_seed_bytes().unwrap());
        for length in [0, 5, 6, 30_850] {
            let long = "x".repeat(length);
            let runs = [long.as_str().into()];
            let value = FieldValue::RichText(&runs);
            let image = add_field(&open(&image), id, "Body", value, None).unwrap();
            let one = file("a.txt", b"eins");
            let image = attach_file(&open(&image), id, one, Some("Body"), None).unwrap();
            let db = open(&image);
            assert_eq!(
                text(&db, id),
                match length {
                    0 => "a.txt".to_owned(),
                    _ => format!("{long}\na.txt"),
                }
            );
            assert_eq!(files(&db, id), [("a.txt".to_owned(), b"eins".to_vec())]);
            // A new text does not remove the file.
            let image = set_field(&db, id, "Body", FieldValue::RichText(&[]), None).unwrap();
            assert_eq!(files(&open(&image), id).len(), 1);
        }
    }

    #[test]
    fn files_go_well_with_links_pictures_and_tables() {
        use crate::{Link, LinkTarget, Picture, RichTextPart, Table};
        let (image, id) = with_document(&embedded_seed_bytes().unwrap());
        let mut data = include_bytes!("../templates/attachment.gif").to_vec();
        data.resize(100_000, 1);
        let picture = RichTextPart::Picture(Picture {
            data: &data,
            size: None,
            description: "",
        });
        let link = RichTextPart::Link(Link {
            target: LinkTarget::Url("https://example.com/"),
            text: "Link",
        });
        let cells: [&[RichTextPart]; 2] = [&[link], &[picture]];
        let rows = &[&cells[..], &cells[..]];
        let table = RichTextPart::Table(Table {
            rows,
            ..Table::default()
        });
        let parts = [link, picture, table];
        let value = FieldValue::RichText(&parts);
        let image = add_field(&open(&image), id, "Body", value, Some(TIME)).unwrap();
        let before = open(&image);
        let pictures = |db: &Database| {
            let fields = db.rich_text(&note(db, id));
            let found = fields.into_iter().flat_map(|f| f.attachments);
            let images = found.filter(|a| a.kind == nsf_core::AttachmentKind::Image);
            images.filter(|a| a.complete && a.data == data).count()
        };
        assert_eq!(pictures(&before), 3);
        assert_eq!(text(&before, id), "Link\nLink\t\nLink\t\n");

        let new = file("a.txt", b"eins");
        let image = attach_file(&before, id, new, Some("Body"), Some(TIME)).unwrap();
        let with_file = open(&image);
        assert_eq!(text(&with_file, id), "Link\nLink\t\nLink\t\n\na.txt");
        let image = remove_file(&with_file, id, "a.txt", Some(TIME)).unwrap();
        let after = open(&image);
        assert_eq!(pictures(&after), 3);
        assert_eq!(text(&after, id), "Link\nLink\t\nLink\t\n\n");
        assert!(files(&after, id).is_empty());
    }

    #[test]
    fn a_removed_file_leaves_no_link_and_no_pages() {
        let (image, id) = with_document(&embedded_seed_bytes().unwrap());
        let start = open(&image);
        let value = FieldValue::RichText(&["vorher".into()]);
        let mut image = add_field(&start, id, "Body", value, Some(TIME)).unwrap();
        let empty = open(&image);
        for (name, field) in [("a.txt", "Body"), ("ba.txt", "Body"), ("c.txt", "TextE")] {
            let new = file(name, name.as_bytes());
            image = attach_file(&open(&image), id, new, Some(field), Some(TIME)).unwrap();
        }
        let db = open(&image);
        let numbers = |db: &Database| -> Vec<u8> {
            let record = db.note_record(&note(db, id)).unwrap().to_vec();
            let items = db.note_items(&note(db, id)).len();
            let descriptors = record[100..].chunks_exact(8).take(items);
            // Only files are both summary and object, 47 or 48 bytes long.
            let files = descriptors.filter(|d| d[2] == 7 && d[4] >= 43 && d[5] == 0);
            files.map(|d| d[6]).collect()
        };
        assert_eq!(numbers(&db), [0, 1, 2]);

        // The case of the name does not matter, and similar names stay.
        let one = open(&remove_file(&db, id, "A.TXT", Some(TIME)).unwrap());
        assert_eq!(text(&one, id), "vorher\n\nba.txtc.txt");
        let left =
            |db: &Database| -> Vec<String> { files(db, id).into_iter().map(|f| f.0).collect() };
        assert_eq!(left(&one), ["ba.txt", "c.txt"]);
        assert_eq!(note(&one, id).header.status_flags & 4, 4);
        assert!(remove_file(&one, id, "a.txt", Some(TIME)).is_err());
        // New files get a new number.
        let new = file("d.txt", b"d");
        let more = attach_file(&one, id, new, None, Some(TIME)).unwrap();
        assert_eq!(numbers(&open(&more)), [1, 2, 3]);

        // A field with nothing but the link goes with it.
        let two = open(&remove_file(&one, id, "c.txt", Some(TIME)).unwrap());
        assert_eq!(db.rich_text(&note(&db, id)).len(), 2);
        assert_eq!(two.rich_text(&note(&two, id)).len(), 1);
        let none = open(&remove_file(&two, id, "ba.txt", Some(TIME)).unwrap());
        assert_eq!(left(&none), [""; 0]);
        assert_eq!(note(&none, id).header.status_flags & 4, 0);
        assert_eq!(text(&none, id), "vorher\n\n");
        // The text stays on the page of its own that it got with the links.
        assert_eq!(free_pages(&none) + 1, free_pages(&empty));
        let deleted = delete_document(&none, id, TIME).unwrap();
        assert_eq!(free_pages(&open(&deleted)), free_pages(&start));
    }

    #[test]
    fn a_link_can_continue_in_the_next_item() {
        let (image, id) = with_document(&embedded_seed_bytes().unwrap());
        let link = file_reference(b"a.txt");
        let first = walk_length(&link);
        let long = [&link[..], &file_reference(b"b.txt")].concat();
        let cases = [
            (vec![&link[..first], &link[first..]], Some("")),
            (vec![&long[..first], &long[first..]], Some("b.txt")),
            (vec![&link[..first]], None),
            (vec![&link[..first + 3]], None),
        ];
        for (parts, expected) in cases {
            let new = attach_file(&open(&image), id, file("a.txt", b"a"), None, None).unwrap();
            let db = open(&new);
            let mut copy = Image::new(&db, None).unwrap();
            let mut record = Record::read(&db, &note(&db, id), FILE).unwrap();
            let value = Encoded {
                flags: 0,
                kind: FieldKind::RichText,
                summary: Some(false),
                values: parts.iter().map(|p| p.to_vec()).collect(),
                files: Vec::new(),
            };
            let (number, same) = copy.name_numbers(&[("Body", value.kind)]).unwrap()[0];
            record.add_value("Body", number, same, value).unwrap();
            let bytes = record.write(&mut copy).unwrap();
            copy.store_record(id, &bytes).unwrap();
            let db = open(&copy.finish().unwrap());
            let after = remove_file(&db, id, "a.txt", Some(TIME));
            let after = after.ok().map(|raw| text(&open(&raw), id));
            assert_eq!(after.as_deref(), expected);
        }
    }

    /// Length of the first record.
    fn walk_length(records: &[u8]) -> usize {
        nsf_core::walk_cd(records).records[0].bytes.len()
    }

    #[test]
    fn an_empty_database_and_full_pages_of_ids_work() {
        let (mut image, id) = with_document(&empty_seed_bytes().unwrap());
        // Objects without a note, until few IDs of the page are left.
        let db = open(&image);
        let mut full = Image::new(&db, None).unwrap();
        let mut objects = std::collections::BTreeSet::new();
        while objects.is_empty() || crate::edit::u16_of(&full.bytes, 0x1C) > 10 {
            assert!(objects.insert(store_object(&mut full, NoteClass::DOCUMENT, b"").unwrap()));
        }
        assert!(objects.len() > 400);
        image = full.finish().unwrap();
        let pages = |image: &[u8]| open(image).rrv_buckets().unwrap().len();
        let before = pages(&image);
        for i in 0..30u32 {
            let (name, data) = (format!("{i}.txt"), i.to_le_bytes());
            image = attach_file(&open(&image), id, file(&name, &data), None, None).unwrap();
            assert_eq!(pages(&image), before + usize::from(i >= 10));
        }
        let db = open(&image);
        // Notes takes the new page for a damaged one if its kind is wrong.
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let new = names.rrv_buckets.last().unwrap();
        assert_eq!(new.kind, nsf_core::RrvBucketKind::NonData);
        for (i, (name, data)) in (0..).zip(files(&db, id)) {
            assert_eq!((name, u32_of(&data, 0)), (format!("{i}.txt"), i));
        }
        for file in db.file_objects(&note(&db, id)) {
            assert!(objects.insert(file.object_identifier));
        }
        // Documents still take their IDs from their own page.
        let (image, next) = with_document(&image);
        assert_eq!(next, id + 4);
        assert_eq!(files(&open(&image), id).len(), 30);
    }

    #[test]
    fn a_file_may_be_larger_than_one_bitmap() {
        let (image, id) = with_document(&embedded_seed_bytes().unwrap());
        // Bytes that cannot be compressed.
        let mut state = 1u32;
        let mut random = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) as u8
        };
        let data: Vec<u8> = (0..17_000_000).map(|_| random()).collect();
        let image = attach_file(&open(&image), id, file("groß", &data), None, None).unwrap();
        let small = file("klein", b"danach");
        let image = attach_file(&open(&image), id, small, None, None).unwrap();
        let found = files(&open(&image), id);
        assert!(found[0].1 == data);
        assert_eq!(found[1].1, b"danach");
    }

    #[test]
    fn files_are_compressed_if_that_saves_space() {
        let (mut image, id) = with_document(&embedded_seed_bytes().unwrap());
        let text = b"All work and no play. ".repeat(1000);
        let packed = compress_lz1(&text);
        assert!(packed.len() < 500);
        let same = [b'a'; 100];
        for (name, data) in [("t", &text[..]), ("s", &same), ("r", b"q\x07-"), ("e", b"")] {
            image = attach_file(&open(&image), id, file(name, data), None, None).unwrap();
        }
        let db = open(&image);
        let found = db.file_objects(&note(&db, id));
        let kinds: Vec<_> = found.iter().map(|f| f.compression).collect();
        let (lz1, none) = (FileCompression::Lz1, FileCompression::None);
        assert_eq!(kinds, [lz1, lz1, none, none]);
        assert_eq!(found[0].size as usize, text.len());
        let record = |at: usize| db.object_record(found[at].object_identifier).unwrap();
        assert_eq!(record(0)[OBJECT_HEADER..], packed);
        // Size, class, kind and the mark for several pages, as in files of Notes.
        let size = u32_of(record(0), 2) as usize;
        assert_eq!(size, OBJECT_HEADER + packed.len());
        for (at, kind, several) in [(0, 0x91, 1), (1, 0x91, 0), (2, 0x81, 0), (3, 0x80, 0)] {
            let header = record(at);
            assert_eq!((header[6], header[10], header[22]), (1, kind, several));
        }
        let image = remove_file(&db, id, "t", None).unwrap();
        let names: Vec<_> = files(&open(&image), id).into_iter().map(|f| f.0).collect();
        assert_eq!(names, ["s", "r", "e"]);
    }

    /// A document with these files and a message, in which `!name` is a part
    /// with this file, `(type` and `)` are the ends of a container, and anything
    /// else is a text.
    fn message(files: &[&str], parts: &[&str]) -> (Vec<u8>, u32) {
        let (mut image, id) = with_document(&embedded_seed_bytes().unwrap());
        for name in files {
            let new = file(name, name.as_bytes());
            image = attach_file(&open(&image), id, new, None, Some(TIME)).unwrap();
        }
        let part = |text: &&str| {
            let (kind, flags, boundary, headers, data) = match text.split_at(1) {
                ("(", kind) => (
                    1,
                    3,
                    "--b\r\n",
                    format!("Content-Type: {kind}; boundary=b"),
                    "",
                ),
                (")", _) => (3, 1, "\r\n--b--", String::new(), "\r\n"),
                ("&", _) => (5, 3, "--b\r\n", "Content-Type: message/rfc822".into(), ""),
                ("!", name) => {
                    let headers = "Content-Type: x/y\r\nContent-Disposition: attachment";
                    (2, 15, "\r\n--b\r\n", headers.into(), name)
                }
                ("~", name) => (2, 15, "", "Content-Type: text/html".into(), name),
                _ => (
                    2,
                    3,
                    "\r\n--b\r\n",
                    "Content-Type: text/plain".into(),
                    *text,
                ),
            };
            let end = if kind == 3 { "" } else { "\r\n\r\n" };
            let mut value = [0; 20];
            (value[0], value[2], value[6]) = (2, flags, kind);
            value[8] = (boundary.len() + headers.len() + end.len() + data.len()) as u8;
            (value[10], value[12]) = (boundary.len() as u8, (headers.len() + end.len()) as u8);
            [&value[..], boundary.as_bytes(), headers.as_bytes()]
                .concat()
                .into_iter()
                .chain(end.bytes().chain(data.bytes()))
                .collect()
        };
        let db = open(&image);
        let (note, mut record) = read_document(&db, id).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let kind = FieldKind::MimePart;
        let (number, same) = image.name_numbers(&[("Body", kind)]).unwrap()[0];
        let value = Encoded {
            flags: 0,
            kind,
            summary: Some(false),
            values: parts.iter().map(part).collect(),
            files: Vec::new(),
        };
        record.add_value("Body", number, same, value).unwrap();
        (store(image, &note, record).unwrap(), id)
    }

    #[test]
    fn a_file_is_removed_with_its_mime_part() {
        // Type, depth and contents of all parts.
        let parts = |image: &[u8], id| -> Vec<String> {
            let db = open(image);
            let content = db.mime_content(&note(&db, id));
            assert!(content.unreadable.is_empty());
            let entities = content.entities.iter();
            entities
                .map(|e| {
                    let data = db.read_mime_entity(e).unwrap_or_default();
                    let data = String::from_utf8(data).unwrap();
                    format!("{} {} {data}", e.depth, e.content_type)
                })
                .collect()
        };
        let mixed = "(multipart/mixed";
        let names = ["a.bin", "b.bin"];
        let (image, id) = message(&names, &[mixed, "text", "!a.bin", "!b.bin", ")"]);
        assert_eq!(
            parts(&image, id),
            [
                "0 multipart/mixed ",
                "1 text/plain text",
                "1 x/y a.bin",
                "1 x/y b.bin"
            ]
        );
        let image = remove_file(&open(&image), id, "A.BIN", Some(TIME)).unwrap();
        assert_eq!(
            parts(&image, id),
            ["0 multipart/mixed ", "1 text/plain text", "1 x/y b.bin"]
        );
        assert_eq!(files(&open(&image), id).len(), 1);
        let image = remove_file(&open(&image), id, "b.bin", Some(TIME)).unwrap();
        assert_eq!(
            parts(&image, id),
            ["0 multipart/mixed ", "1 text/plain text"]
        );

        // The only part of a container leaves an empty line.
        let inner = [mixed, "one", mixed, "!a.bin", ")", "two", ")"];
        let (image, id) = message(&names[..1], &inner);
        let image = remove_file(&open(&image), id, "a.bin", None).unwrap();
        assert_eq!(
            parts(&image, id),
            [
                "0 multipart/mixed ",
                "1 text/plain one",
                "1 multipart/mixed ",
                "2 text/plain \r\n",
                "1 text/plain two"
            ]
        );

        // A message that is the file, and a file that is no part of the message.
        for (all, left) in [(&["!a.bin"][..], 0), (&["text"], 1)] {
            let (image, id) = message(&names[..1], all);
            let image = remove_file(&open(&image), id, "a.bin", None).unwrap();
            assert_eq!(parts(&image, id).len(), left);
        }
        for refused in [
            &["~a.bin"][..],
            &["(multipart/signed", "!a.bin", "text", ")"],
            &[mixed, "&", "!a.bin", "text", ")"],
            &[mixed, "!a.bin", "!a.bin", ")"],
        ] {
            let (image, id) = message(&names[..1], refused);
            assert!(
                remove_file(&open(&image), id, "a.bin", None).is_err(),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn unsuitable_files_and_targets_are_refused() {
        let (image, id) = with_document(&embedded_seed_bytes().unwrap());
        let image = attach_file(&open(&image), id, file("Ä.txt", b"1"), None, None).unwrap();
        let db = open(&image);
        let long = "n".repeat(256);
        for name in ["", " a", "a.", "a/b", "c:\\d", "a\n", "ä.TXT", &long] {
            assert!(
                attach_file(&db, id, file(name, b""), None, None).is_err(),
                "{name}"
            );
        }
        for field in ["Form", "$FILE", "", "$Neu"] {
            assert!(attach_file(&db, id, file("b", b""), Some(field), None).is_err());
        }
        for name in ["", "b", "Ä", "Ä.txt\0"] {
            assert!(remove_file(&db, id, name, None).is_err(), "{name}");
        }
        for n in db.enumerate_notes().unwrap().notes {
            let result = remove_file(&db, n.rrv_identifier, "ä.txt", None);
            assert_eq!(result.is_ok(), n.rrv_identifier == id);
            let result = attach_file(&db, n.rrv_identifier, file("b", b""), None, None);
            assert_eq!(result.is_ok(), n.header.note_class == NoteClass(1));
        }
        let deleted = delete_document(&db, id, TIME).unwrap();
        assert!(attach_file(&open(&deleted), id, file("b", b""), None, None).is_err());
    }

    #[test]
    fn damaged_databases_cause_errors_at_most() {
        let (image, id) = with_document(&embedded_seed_bytes().unwrap());
        let image = attach_file(&open(&image), id, file("a", b"1"), Some("Body"), None).unwrap();
        let start = note(&open(&image), id).file_offset as usize;
        for i in 0..240 {
            let mut raw = image.clone();
            // The file header, the note, and the table of data IDs.
            let table = u32_of(&raw, 0x14) as usize * PAGE;
            raw[[0x10, start, table][i % 3] + i / 3] ^= 1 << (i % 8) | 0x80;
            if let Ok(db) = Database::open(&raw) {
                let _ = attach_file(&db, id, file("b", b"2"), Some("Body"), None);
                let _ = remove_file(&db, id, "a", None);
            }
        }
    }
}

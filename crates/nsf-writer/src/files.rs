//! Replace the contents of design elements that Notes stores as files: images,
//! style sheets, themes and other files.

use std::collections::HashSet;

use nsf_core::{Database, DesignKind, NoteItem, ResolvedNote, Result, Timedate, ITEM_SUMMARY};

use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{check_version, next_time, refuse, store_in, Image};
use crate::record::Record;
use crate::reencode_nibble_layer;
use crate::richtext::encode_image_resource;

const FILE_DATA: &str = "$FileData";
const FILE_SIZE: &str = "$FileSize";
const FILE_TIME: &str = "$FileModDT";
const IMAGE_DATA: &str = "$ImageData";
const IMAGE_TYPE: &str = "$MimeType";
/// Paths of compiled Java classes, which belong to the source in the same note.
const CLASSES: &str = "$ClassIndexItem";
/// What describes the contents, and the signature that covers it.
const REPLACED: [&str; 4] = [FILE_DATA, FILE_SIZE, FILE_TIME, "$Signature"];

const TYPE_RICH_TEXT: u16 = 0x0001;
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_TIME: u16 = 0x0400;
const TYPE_TEXT: u16 = 0x0500;
const ITEM_SIGN: u16 = 0x0001;

/// The signature of a record, followed by its length.
const HEADER: [u8; 2] = [0x61, 0];
const HEADER_LEN: usize = 24;
const SEGMENT: [u8; 2] = [0x60, 0];
const SEGMENT_LEN: usize = 18;
/// Notes stores this much in a segment, and two segments in an item.
const SEGMENT_DATA: usize = 10_240;
const SEGMENTS: usize = 2;
const MAX_ITEMS: usize = 255;

/// Give design elements new contents: images, style sheets, themes and other
/// files, each with its note ID.
///
/// An element that has these contents already stays as it is. The others keep
/// their name and all properties and get a new version. Their signature is
/// removed, as it no longer fits. An image has to be a GIF, JPEG or PNG picture;
/// other contents are not checked.
///
/// Returns an error, and never a partial result, if one of the elements is of
/// another kind. XPages, custom controls and Java files are among these, because
/// their compiled classes would no longer fit the source. Only ODS 55 can be
/// written.
pub fn replace_design_files(
    db: &Database,
    files: &[(u32, &[u8])],
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    let notes = db.enumerate_notes()?.notes;
    for &(id, contents) in files {
        let note = notes.iter().find(|n| n.rrv_identifier == id);
        let note = note.ok_or_else(|| refuse(FILE_DATA, format!("no note {id:X}")))?;
        let element = check(db, note)?;
        if !seen.insert(id) {
            return Err(refuse(&element.title, "is given twice"));
        }
        if element.contents != contents {
            changes.push((note, element.title, element.is_image, contents));
        }
    }
    if changes.is_empty() {
        return reencode_nibble_layer(db, None);
    }

    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let names = db.bucket_descriptor_block()?;
    for (n, (note, title, is_image, contents)) in changes.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let items = db.note_items(note);
        let item = |name: &str| -> Option<&NoteItem<'_>> {
            let named = |i: &&NoteItem<'_>| {
                names.as_ref().and_then(|names| names.name(i.name_id)) == Some(name)
            };
            items.iter().find(named)
        };
        let signed = ITEM_SUMMARY | ITEM_SIGN;
        let size = (contents.len() as f64).to_le_bytes().to_vec();
        let mut new: Vec<OwnItem<'_>> = vec![(FILE_SIZE, TYPE_NUMBER, signed, size)];
        if item(FILE_TIME).is_some() {
            let time = [changed.inner_0, changed.inner_1].map(u32::to_le_bytes);
            new.push((FILE_TIME, TYPE_TIME, signed, time.concat()));
        }
        let (name, data) = if *is_image {
            let (data, kind) = encode_image_resource(title, contents)?;
            new.push((IMAGE_TYPE, TYPE_TEXT, signed, kind.into()));
            (IMAGE_DATA, data)
        } else {
            let old = item(FILE_DATA).map(NoteItem::data).unwrap_or_default();
            (FILE_DATA, encode_file(title, contents, extension(old))?)
        };
        new.extend(
            data.into_iter()
                .map(|d| (name, TYPE_RICH_TEXT, ITEM_SIGN, d)),
        );

        let mut record = Record::read(db, note, title)?;
        record.take_items(&REPLACED);
        if *is_image {
            // For browsers, a picture with several states can also be there in
            // parts: `$ImageData0000` and so on. Notes removes them as well.
            let names = names.as_ref();
            let names = items.iter().filter_map(|i| names?.name(i.name_id));
            let mut old: Vec<&str> = names.filter(|n| n.starts_with(IMAGE_DATA)).collect();
            old.push(IMAGE_TYPE);
            record.take_items(&old);
        }
        record.count_version(changed);
        let sequence = record.sequence_number();
        add_own_items(&mut image, &mut record, &new, sequence)?;
        store_in(&mut image, note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

struct Element {
    title: String,
    is_image: bool,
    contents: Vec<u8>,
}

/// Read an element whose contents can be replaced.
fn check(db: &Database, note: &ResolvedNote) -> Result<Element> {
    let no_file = || {
        let detail = format!("note {:X} is no design element", note.rrv_identifier);
        refuse(FILE_DATA, detail)
    };
    if note.in_trash || note.header.is_likely_deletion_stub() {
        return Err(no_file());
    }
    let mut source = db.design_source(note).ok_or_else(no_file)?;
    let title = source.title;
    let record = Record::read(db, note, &title)?;
    let is_image = match source.kind {
        DesignKind::Image => true,
        DesignKind::StyleSheet | DesignKind::Theme | DesignKind::File => false,
        DesignKind::XPage | DesignKind::CustomControl | DesignKind::Java => {
            let detail = "its compiled classes would no longer fit the source";
            return Err(refuse(&title, detail));
        }
        _ => {
            return Err(refuse(
                &title,
                "this kind of element is not stored as a file",
            ))
        }
    };
    if record.has(|name| name == CLASSES) {
        return Err(refuse(&title, "has compiled classes"));
    }
    let contents = match source.files.pop() {
        Some((_, contents)) if source.files.is_empty() && source.problems.is_empty() => contents,
        _ => return Err(refuse(&title, "its present contents cannot be read")),
    };
    Ok(Element {
        title,
        is_image,
        contents,
    })
}

/// The file extension that some files have in their header.
fn extension(data: &[u8]) -> &[u8] {
    let len = data
        .get(6..8)
        .map(|b| usize::from(b[0]) | usize::from(b[1]) << 8);
    let end = len.map_or(0, |len| HEADER_LEN.saturating_add(len));
    match data.get(HEADER_LEN..end) {
        Some(extension) if data.starts_with(&HEADER) => extension,
        _ => &[],
    }
}

/// The contents of a file, in items.
fn encode_file(title: &str, data: &[u8], extension: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut segments: Vec<&[u8]> = data.chunks(SEGMENT_DATA).collect();
    if segments.is_empty() {
        // An empty file has an empty segment.
        segments.push(&[]);
    }
    let mut items: Vec<Vec<u8>> = segments
        .chunks(SEGMENTS)
        .map(|s| s.iter().flat_map(|s| segment(s)).collect())
        .collect();
    if items.len() > MAX_ITEMS {
        return Err(refuse(title, "the file is too long (about 5 MB)"));
    }
    let mut header = HEADER.to_vec();
    // Here the length counts the byte that fills up the extension.
    let len = HEADER_LEN + extension.len().next_multiple_of(2);
    header.extend((len as u32).to_le_bytes());
    header.extend((extension.len() as u16).to_le_bytes());
    header.extend((data.len() as u32).to_le_bytes());
    header.extend((segments.len() as u32).to_le_bytes());
    header.resize(HEADER_LEN, 0);
    header.extend(extension);
    header.resize(len, 0);
    items[0].splice(..0, header);
    Ok(items)
}

/// The length of the record does not count the byte that fills it up.
fn segment(data: &[u8]) -> Vec<u8> {
    let filled = data.len().next_multiple_of(2);
    let mut out = SEGMENT.to_vec();
    out.extend(((SEGMENT_LEN + data.len()) as u32).to_le_bytes());
    out.extend((data.len() as u16).to_le_bytes());
    out.extend((filled as u16).to_le_bytes());
    out.resize(SEGMENT_LEN, 0);
    out.extend(data);
    out.resize(SEGMENT_LEN + filled, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_database;
    use crate::design::insert_own_note;
    use nsf_core::NoteClass;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    /// A database with one design element that has these items.
    fn database(flags: &str, items: Vec<OwnItem<'_>>) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut all: Vec<OwnItem<'_>> = vec![
            ("$TITLE", TYPE_TEXT, ITEM_SUMMARY, b"a.css".to_vec()),
            ("$Flags", TYPE_TEXT, ITEM_SUMMARY, flags.into()),
        ];
        all.extend(items);
        let id = insert_own_note(&mut image, NoteClass::FORM, &all, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    fn file(data: &[u8], extension: &[u8]) -> Vec<OwnItem<'static>> {
        let size = (data.len() as f64).to_le_bytes().to_vec();
        let mut items = vec![
            (FILE_SIZE, TYPE_NUMBER, ITEM_SUMMARY, size),
            (
                FILE_TIME,
                TYPE_TIME,
                ITEM_SUMMARY,
                vec![1, 0, 0, 0, 0, 0, 0x25, 0],
            ),
            ("$Signature", TYPE_TEXT, ITEM_SUMMARY, b"x".to_vec()),
        ];
        let data = encode_file("", data, extension).unwrap().into_iter();
        items.extend(data.map(|d| (FILE_DATA, TYPE_RICH_TEXT, ITEM_SIGN, d)));
        items
    }

    /// Version, and the items with their names.
    fn read(raw: &[u8], id: u32) -> (u32, Vec<(String, Vec<u8>)>) {
        let db = Database::open(raw).unwrap();
        let note = crate::edit::find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note).into_iter();
        let items = items.map(|i| (names.name(i.name_id).unwrap().into(), i.data().to_vec()));
        (note.header.sequence_number, items.collect())
    }

    #[test]
    fn a_file_gets_new_contents() {
        let (raw, id) = database("34C=Q", file(b"body {}", b"css"));
        let db = Database::open(&raw).unwrap();
        // The same contents change nothing.
        assert_eq!(
            replace_design_files(&db, &[(id, b"body {}")], TIME).unwrap(),
            raw
        );
        for len in [0usize, 1, 10_240, 20_481, 35_001] {
            let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let new = replace_design_files(&db, &[(id, &data)], TIME).unwrap();
            let changed = Database::open(&new).unwrap();
            let note = crate::edit::find_note(&changed, id, "").unwrap();
            let source = changed.design_source(&note).unwrap();
            assert_eq!(source.files, [("a.css".to_owned(), data)]);
            assert!(source.problems.is_empty());
            let (version, items) = read(&new, id);
            assert_eq!(version, 2);
            let value = |name: &str| items.iter().find(|i| i.0 == name).map(|i| &i.1[..]);
            assert_eq!(value(FILE_SIZE), Some(&(len as f64).to_le_bytes()[..]));
            assert_ne!(value(FILE_TIME), Some(&[1, 0, 0, 0, 0, 0, 0x25, 0][..]));
            assert_eq!(value("$Signature"), None);
            // As Notes writes it: 24 bytes and the extension, then the segments.
            let mut header = vec![0x61, 0, 28, 0, 0, 0, 3, 0];
            header.extend((len as u32).to_le_bytes());
            header.extend((len.div_ceil(10_240).max(1) as u32).to_le_bytes());
            header.extend(*b"\0\0\0\0\0\0\0\0css\0");
            assert!(value(FILE_DATA).unwrap().starts_with(&header));
            let parts = items.iter().filter(|i| i.0 == FILE_DATA).count();
            assert_eq!(parts, len.div_ceil(20_480).max(1));
        }
    }

    #[test]
    fn an_image_gets_new_contents() {
        let gif = |len: usize| {
            let mut data = b"GIF89a\x40\0\x40\0".to_vec();
            data.resize(len, 7);
            data
        };
        let mut items = Vec::new();
        for name in [IMAGE_DATA, "$ImageData0000", "$ImageData0001"] {
            let data = encode_image_resource("", &gif(100)).unwrap().0.remove(0);
            items.push((name, TYPE_RICH_TEXT, ITEM_SIGN, data));
        }
        items.push(("$ImageNames", TYPE_TEXT, ITEM_SUMMARY, b"a.gif".to_vec()));
        let (raw, id) = database("34CiQv", items);
        let db = Database::open(&raw).unwrap();
        assert!(replace_design_files(&db, &[(id, b"text")], TIME).is_err());
        let new = replace_design_files(&db, &[(id, &gif(31_001))], TIME).unwrap();
        let changed = Database::open(&new).unwrap();
        let note = crate::edit::find_note(&changed, id, "").unwrap();
        let source = changed.design_source(&note).unwrap();
        assert_eq!(source.files[0].1, gif(31_001));
        let items = read(&new, id).1;
        let names: Vec<&str> = items.iter().map(|i| &i.0[..]).collect();
        let kept = ["$TITLE", "$Flags", "$ImageNames"];
        let added = [FILE_SIZE, IMAGE_TYPE, IMAGE_DATA, IMAGE_DATA];
        assert_eq!(names, [&kept[..], &added].concat());
    }

    #[test]
    fn other_elements_are_refused() {
        for flags in ["gC~4K", "gC~4;", "34567Cg~[", "34CiQ", "W"] {
            let (raw, id) = database(flags, file(b"a", b""));
            let db = Database::open(&raw).unwrap();
            assert!(replace_design_files(&db, &[(id, b"b")], TIME).is_err());
        }
        let mut items = file(b"a", b"");
        items.push((CLASSES, TYPE_TEXT, ITEM_SUMMARY, b"A.class".to_vec()));
        let (raw, id) = database("34CgQ", items);
        let db = Database::open(&raw).unwrap();
        assert!(replace_design_files(&db, &[(id, b"b")], TIME).is_err());
        let (raw, id) = database("34CgQ", file(b"a", b""));
        let db = Database::open(&raw).unwrap();
        let twice: [(u32, &[u8]); 2] = [(id, b"b"), (id, b"c")];
        assert!(replace_design_files(&db, &twice, TIME).is_err());
        assert!(replace_design_files(&db, &[(id + 0x1000, b"b")], TIME).is_err());
        assert!(replace_design_files(&db, &twice[..1], TIME).is_ok());
    }
}

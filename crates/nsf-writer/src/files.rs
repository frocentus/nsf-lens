//! Replace the contents of design elements that Notes stores as files: images,
//! style sheets, themes and other files, and XPages and Java files together with
//! their compiled classes.

use std::borrow::Cow;
use std::collections::HashSet;

use nsf_core::{Database, DesignKind, NoteItem, ResolvedNote, Result, Timedate, ITEM_SUMMARY};

use crate::build::TEXTS;
use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{
    check_version, encode_value, find_note, next_time, refuse, store_in, FieldValue, Image,
};
use crate::record::Record;
use crate::reencode_nibble_layer;
use crate::richtext::encode_image_resource;

pub(crate) const FILE_DATA: &str = "$FileData";
pub(crate) const FILE_SIZE: &str = "$FileSize";
pub(crate) const FILE_TIME: &str = "$FileModDT";
pub(crate) const IMAGE_DATA: &str = "$ImageData";
pub(crate) const IMAGE_TYPE: &str = "$MimeType";
/// Paths of compiled Java classes, which belong to the source in the same note.
/// `$ClassData0` and `$ClassSize0` belong to the first path, and so on.
const CLASSES: &str = "$ClassIndexItem";
const CLASS_DATA: &str = "$ClassData";
const CLASS_SIZE: &str = "$ClassSize";
/// The beginnings of the names of all items with classes.
pub(crate) const CLASS_ITEMS: [&str; 3] = [CLASSES, CLASS_DATA, CLASS_SIZE];
/// The properties of a custom control.
pub(crate) const CONFIG_DATA: &str = "$ConfigData";
pub(crate) const CONFIG_SIZE: &str = "$ConfigSize";
/// What describes the contents, and the signature that covers it.
const REPLACED: [&str; 4] = [FILE_DATA, FILE_SIZE, FILE_TIME, "$Signature"];

const TYPE_RICH_TEXT: u16 = 0x0001;
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_TIME: u16 = 0x0400;
const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
pub(crate) const ITEM_SIGN: u16 = 0x0001;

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
    let files: Vec<_> = files.iter().map(|&(id, c)| (id, New::File(c))).collect();
    replace(db, &files, changed)
}

/// An XPage, a custom control or a Java file with what was compiled from it.
#[derive(Debug, Clone, Copy)]
pub struct CompiledSource<'a> {
    pub source: &'a [u8],
    /// The properties of a custom control (`.xsp-config`).
    pub config: Option<&'a [u8]>,
    /// All classes with their paths, such as `WEB-INF/classes/xsp/Home.class`.
    pub classes: &'a [(String, Vec<u8>)],
}

/// Like [`replace_design_files`], for XPages, custom controls and Java files.
///
/// It is not checked whether the classes belong to the source. The server and
/// the client only run the classes, Designer shows the source. The classes that
/// the element had before are removed. Files with the texts of a language get escapes.
pub fn replace_compiled_source(
    db: &Database,
    elements: &[(u32, CompiledSource<'_>)],
    changed: Timedate,
) -> Result<Vec<u8>> {
    let mut sources = Vec::new();
    for (id, new) in elements {
        let mut source = Cow::Borrowed(new.source);
        if !source.is_ascii() {
            let title = db.design_source(&find_note(db, *id, FILE_DATA)?);
            if title.is_some_and(|s| s.title.ends_with(TEXTS)) {
                source = with_escapes(new.source);
            }
        }
        sources.push(source);
    }
    let elements: Vec<_> = elements
        .iter()
        .zip(&sources)
        .map(|(&(id, new), source)| (id, New::Compiled(CompiledSource { source, ..new })))
        .collect();
    replace(db, &elements, changed)
}

#[derive(Clone, Copy)]
enum New<'a> {
    File(&'a [u8]),
    Compiled(CompiledSource<'a>),
}

fn replace(db: &Database, files: &[(u32, New<'_>)], changed: Timedate) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    let notes = db.enumerate_notes()?.notes;
    for &(id, new) in files {
        let note = notes.iter().find(|n| n.rrv_identifier == id);
        let note = note.ok_or_else(|| refuse(FILE_DATA, format!("no note {id:X}")))?;
        let element = check(db, note, matches!(new, New::Compiled(_)))?;
        if !seen.insert(id) {
            return Err(refuse(&element.title, "is given twice"));
        }
        let same = match new {
            New::File(contents) => element.contents == contents,
            New::Compiled(new) => {
                let same = element.contents == new.source && element.classes == new.classes;
                if element.config.is_some() != new.config.is_some() {
                    let detail = "only custom controls have properties, and they need them";
                    return Err(refuse(&element.title, detail));
                }
                same && element.config.as_deref() == new.config
            }
        };
        if !same {
            changes.push((note, element.title, element.is_image, new));
        }
    }
    if changes.is_empty() {
        return reencode_nibble_layer(db, None);
    }

    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let names = db.bucket_descriptor_block()?;
    for (n, (note, title, is_image, change)) in changes.iter().enumerate() {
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
        let (contents, more) = match change {
            New::File(contents) => (*contents, Vec::new()),
            New::Compiled(new) => (new.source, compiled_items(title, new)?),
        };
        let mut new: Vec<OwnItem<'_>> = vec![size(FILE_SIZE, contents)];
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
        new.extend(more.iter().map(|(n, w, f, d)| (&n[..], *w, *f, d.clone())));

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
        if matches!(change, New::Compiled(_)) {
            let names = names.as_ref();
            let names = items.iter().filter_map(|i| names?.name(i.name_id));
            let config = [CONFIG_DATA, CONFIG_SIZE];
            let old: Vec<&str> = names
                .filter(|n| CLASS_ITEMS.iter().chain(&config).any(|r| n.starts_with(r)))
                .collect();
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

/// Java reads files with the texts of a page as Latin-1. Editors write UTF-8, so other
/// letters get the form `\u00E4`.
pub(crate) fn with_escapes(contents: &[u8]) -> Cow<'_, [u8]> {
    let text = match std::str::from_utf8(contents) {
        Ok(text) if !contents.is_ascii() => text.trim_start_matches('\u{FEFF}'),
        _ => return Cow::Borrowed(contents),
    };
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0; 2];
            let units = c.encode_utf16(&mut units).iter();
            out.extend(units.map(|unit| format!("\\u{unit:04X}")));
        }
    }
    Cow::Owned(out.into_bytes())
}

pub(crate) fn size<'a>(name: &'a str, contents: &[u8]) -> OwnItem<'a> {
    let size = (contents.len() as f64).to_le_bytes().to_vec();
    (name, TYPE_NUMBER, ITEM_SUMMARY | ITEM_SIGN, size)
}

/// Name, type, flags and value of an item.
type NamedItem = (String, u16, u16, Vec<u8>);

/// The items for the properties and the classes.
fn compiled_items(title: &str, new: &CompiledSource<'_>) -> Result<Vec<NamedItem>> {
    let mut out = Vec::new();
    let mut add = |size_name: String, data_name: String, data: &[u8]| -> Result<()> {
        let (_, word, flags, value) = size("", data);
        out.push((size_name, word, flags, value));
        for data in encode_file(title, data, &[])? {
            out.push((data_name.clone(), TYPE_RICH_TEXT, ITEM_SIGN, data));
        }
        Ok(())
    };
    if let Some(config) = new.config {
        add(CONFIG_SIZE.into(), CONFIG_DATA.into(), config)?;
    }
    for (i, (_, class)) in new.classes.iter().enumerate() {
        add(
            format!("{CLASS_SIZE}{i}"),
            format!("{CLASS_DATA}{i}"),
            class,
        )?;
    }
    let paths: Vec<&str> = new.classes.iter().map(|c| &c.0[..]).collect();
    let (word, value) = match paths[..] {
        [] => return Ok(out),
        [path] => (TYPE_TEXT, encode_value(CLASSES, FieldValue::Text(path))?),
        _ => (
            TYPE_TEXT_LIST,
            encode_value(CLASSES, FieldValue::TextList(&paths))?,
        ),
    };
    out.push((
        CLASSES.into(),
        word,
        ITEM_SUMMARY | ITEM_SIGN,
        value.values.concat(),
    ));
    Ok(out)
}

struct Element {
    title: String,
    is_image: bool,
    contents: Vec<u8>,
    config: Option<Vec<u8>>,
    classes: Vec<(String, Vec<u8>)>,
}

/// Read an element whose contents can be replaced.
fn check(db: &Database, note: &ResolvedNote, compiled: bool) -> Result<Element> {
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
        DesignKind::XPage | DesignKind::CustomControl | DesignKind::Java if compiled => false,
        _ if compiled => return Err(refuse(&title, "this kind of element is not compiled")),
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
    if !compiled && record.has(|name| name == CLASSES) {
        return Err(refuse(&title, "has compiled classes"));
    }
    let is_control = source.kind == DesignKind::CustomControl && source.files.len() == 2;
    let config = is_control.then(|| source.files.pop()).flatten();
    let contents = match source.files.pop() {
        Some((_, contents)) if source.files.is_empty() && source.problems.is_empty() => contents,
        _ => return Err(refuse(&title, "its present contents cannot be read")),
    };
    Ok(Element {
        title,
        is_image,
        contents,
        config: config.map(|c| c.1),
        classes: source.classes,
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
pub(crate) fn encode_file(title: &str, data: &[u8], extension: &[u8]) -> Result<Vec<Vec<u8>>> {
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

    #[test]
    fn other_letters_are_escaped() {
        let escaped = |text: &str| String::from_utf8(with_escapes(text.as_bytes()).into()).unwrap();
        assert_eq!(escaped("a=\u{e4}\u{1F600}\n"), "a=\\u00E4\\uD83D\\uDE00\n");
        assert_eq!(escaped("a=\\u00E4"), "a=\\u00E4");
        assert_eq!(*with_escapes(b"a=\xE4"), *b"a=\xE4");
    }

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
    fn a_source_gets_new_classes() {
        let class = |name: &str, len: usize| {
            let mut data = b"\xCA\xFE\xBA\xBE".to_vec();
            data.resize(len, 9);
            (format!("WEB-INF/classes/{name}.class"), data)
        };
        let write = |raw: &[u8], id, source: &[u8], config: Option<&[u8]>, classes: &[_]| {
            let new = CompiledSource {
                source,
                config,
                classes,
            };
            replace_compiled_source(&Database::open(raw).unwrap(), &[(id, new)], TIME)
        };
        let (raw, id) = database("34567Cg~[", file(b"class A {}", b""));
        assert!(write(&raw, id, b"class A {}", Some(b"<a/>"), &[]).is_err());
        assert_eq!(write(&raw, id, b"class A {}", None, &[]).unwrap(), raw);

        let mut last = raw;
        // The number of classes can grow and shrink.
        for count in [2usize, 12, 1, 0] {
            let classes: Vec<_> = (0..count)
                .map(|i| class(&format!("A${i}"), 50 + i * 20_000))
                .collect();
            last = write(&last, id, b"class A { }", None, &classes).unwrap();
            let db = Database::open(&last).unwrap();
            let note = crate::edit::find_note(&db, id, "").unwrap();
            let source = db.design_source(&note).unwrap();
            assert_eq!(source.classes, classes);
            assert_eq!(source.files[0].1, b"class A { }");
            assert!(source.problems.is_empty());
            let items = read(&last, id).1;
            let sizes = items.iter().filter(|i| i.0.starts_with(CLASS_SIZE)).count();
            assert_eq!(sizes, count);
            assert!(!items.iter().any(|i| i.0 == "$Signature"));
        }
        // Style sheets are not compiled.
        let (raw, id) = database("34C=Q", file(b"a", b"css"));
        assert!(write(&raw, id, b"b", None, &[]).is_err());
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

//! Write the icon of a database.
//!
//! The classic icon has 32 x 32 pixels in 16 colors, some of which can be
//! transparent. It is a field of a note of its own, together with the title.
//! Newer versions of Notes prefer an image resource with the name `$DBIcon`.

use nsf_core::{Database, NoteClass, Result, Timedate, ITEM_SUMMARY};

use crate::design::{add_own_items, design_changed, design_elements, insert_own_note, OwnItem};
use crate::edit::{
    check_version, find_note, mark_time, next_time, put_u32, refuse, store, store_in, u32_of, Image,
};
use crate::new::{HEADER_TITLE, HEADER_TITLE_LEN};
use crate::record::Record;
use crate::richtext::encode_image_resource;

pub(crate) const HEADER_NOTE: usize = 0x158;
pub(crate) const HEADER_DESIGN_TIME: usize = 0xAC;
pub(crate) const NOTE_CLASS: u16 = 0x8010;
const ICON: &str = "IconBitmap";
const TYPE_TEXT: u16 = 0x0500;
const TYPE_ICON: u16 = 0x0006;
const SIZE: usize = 32;

const LARGE_ICON: &str = "$DBIcon";
const IMAGE_DATA: &str = "$ImageData";
/// What describes the picture itself.
const IMAGE_ITEMS: [&str; 6] = [
    IMAGE_DATA,
    "$FileSize",
    "$MimeType",
    "$FileModDT",
    "$ImageNames",
    "$Signature",
];
/// Hidden from old versions, an image (`i`), and not shown in lists: the flags
/// that the icons in the templates of Notes have.
const IMAGE_FLAGS: &str = "34Ci~Q";
/// The version of Designer that the icons in those templates name.
const DESIGNER_VERSION: &str = "8.5.3";
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_RICH_TEXT: u16 = 0x0001;
const ITEM_SIGN: u16 = 0x0001;

/// The colors a pixel can have, as red, green and blue, in the order of Notes.
/// It is not the order of Windows.
pub const ICON_COLORS: [[u8; 3]; 16] = [
    [0, 0, 0],
    [255, 255, 255],
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
    [255, 0, 255],
    [255, 255, 0],
    [0, 255, 255],
    [128, 0, 0],
    [0, 128, 0],
    [0, 0, 128],
    [128, 0, 128],
    [128, 128, 0],
    [0, 128, 128],
    [128, 128, 128],
    [192, 192, 192],
];

/// A database icon: rows from top to bottom with pixels from left to right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    /// Red, green and blue, or `None` for a transparent pixel. Every color is
    /// stored as the nearest one of [`ICON_COLORS`].
    pub pixels: [[Option<[u8; 3]>; SIZE]; SIZE],
}

/// Give a database this icon instead of the one that it has.
///
/// The larger icon that newer versions of Notes can have as well stays as it is.
/// The signature of the note with the icon is removed. Only ODS 55 can be
/// written.
pub fn set_icon(db: &Database, icon: &Icon, created: Timedate) -> Result<Vec<u8>> {
    check_version(db, "database icon")?;
    // With the categories and template names that follow the title.
    let title = &db.bytes()[HEADER_TITLE..HEADER_TITLE + HEADER_TITLE_LEN];
    let title = title.split(|&b| b == 0).next().unwrap_or_default();
    let created = next_time(db, created)?;
    let mut image = Image::new(db, Some(created))?;
    mark_time(&mut image.bytes, HEADER_DESIGN_TIME, created)?;
    let id = u32_of(db.bytes(), HEADER_NOTE);
    if id != 0 {
        let note = find_note(db, id, ICON)?;
        let mut record = Record::read(db, &note, ICON)?;
        record.take_items(&["$Signature"]);
        record.count_version(created);
        record.replace_data(ICON, |old| {
            let mut new = encode(icon);
            // What the last bytes of the header mean is not known.
            let known = old.len() == new.len() && old[..3] == new[..3];
            new[3..6].copy_from_slice(old.get(3..6)?);
            known.then_some(new)
        })?;
        return store(image, &note, record);
    }
    let items = [
        ("$TITLE", TYPE_TEXT, ITEM_SUMMARY, title.to_vec()),
        (ICON, TYPE_ICON, ITEM_SUMMARY, encode(icon)),
    ];
    let note = insert_own_note(&mut image, NOTE_CLASS, &items, created)?;
    put_u32(&mut image.bytes, HEADER_NOTE, note);
    image.finish()
}

/// Give a database a larger icon, instead of the one that it may have.
///
/// `picture` is the contents of a PNG, GIF or JPEG file. Notes shows it from
/// version 12.0.1 on, best with 64 x 64 pixels. Older versions show the one
/// of [`set_icon`], which stays as it is.
///
/// Returns an error, and never a partial result, if this is no such picture or
/// if the database has several larger icons. Only ODS 55 can be written.
pub fn set_large_icon(db: &Database, picture: &[u8], created: Timedate) -> Result<Vec<u8>> {
    check_version(db, "database icon")?;
    let (data, kind) = encode_image_resource(LARGE_ICON, picture)?;
    let signed = ITEM_SUMMARY | ITEM_SIGN;
    let number = |n: f64| n.to_le_bytes().to_vec();
    let size = number(picture.len() as f64);
    let mut items: Vec<OwnItem<'_>> = vec![("$FileSize", TYPE_NUMBER, signed, size)];
    items.extend(
        data.into_iter()
            .map(|d| (IMAGE_DATA, TYPE_RICH_TEXT, ITEM_SIGN, d)),
    );
    items.push(("$MimeType", TYPE_TEXT, signed, kind.into()));

    let created = next_time(db, created)?;
    let mut image = Image::new(db, Some(created))?;
    let mut present = design_elements(db)?.into_iter().filter(|e| {
        e.class == NoteClass(NoteClass::FORM) && e.flags.contains('i') && e.is_named(LARGE_ICON)
    });
    match (present.next(), present.next()) {
        (Some(_), Some(_)) => return Err(refuse(LARGE_ICON, "several images have this name")),
        (Some(old), None) => {
            let note = find_note(db, old.note_id, LARGE_ICON)?;
            let mut record = Record::read(db, &note, LARGE_ICON)?;
            record.take_items(&IMAGE_ITEMS);
            record.count_version(created);
            let sequence = record.sequence_number();
            add_own_items(&mut image, &mut record, &items, sequence)?;
            store_in(&mut image, &note, record)?;
        }
        _ => {
            let mut all: Vec<OwnItem<'_>> = vec![
                ("$TITLE", TYPE_TEXT, ITEM_SUMMARY, LARGE_ICON.into()),
                ("$Flags", TYPE_TEXT, ITEM_SUMMARY, IMAGE_FLAGS.into()),
                // One picture, not several for the states of a button.
                ("$ImagesWide", TYPE_NUMBER, signed, number(1.0)),
                ("$ImagesHigh", TYPE_NUMBER, signed, number(1.0)),
                ("$ImagesColorize", TYPE_NUMBER, signed, number(0.0)),
                (
                    "$DesignerVersion",
                    TYPE_TEXT,
                    signed,
                    DESIGNER_VERSION.into(),
                ),
            ];
            all.extend(items);
            insert_own_note(&mut image, NoteClass::FORM, &all, created)?;
        }
    }
    design_changed(&mut image, created)?;
    image.finish()
}

/// The icon that new databases of Notes have.
pub(crate) fn blank_icon() -> OwnItem<'static> {
    let icon = Icon {
        pixels: [[None; SIZE]; SIZE],
    };
    (ICON, TYPE_ICON, ITEM_SUMMARY, encode(&icon))
}

fn encode(icon: &Icon) -> Vec<u8> {
    let mut mask = Vec::with_capacity(SIZE * SIZE / 8);
    let mut colors = Vec::with_capacity(SIZE * SIZE / 2);
    for row in icon.pixels.iter().rev() {
        for pixels in row.chunks(8) {
            let bits = pixels.iter().fold(0, |b, p| b << 1 | u8::from(p.is_none()));
            mask.push(bits);
        }
        for pair in row.chunks(2) {
            colors.push(pair.iter().fold(0, |b, &p| b << 4 | nearest(p)));
        }
    }
    // Version, width, height, and a number without a known meaning.
    let mut out = vec![2, SIZE as u8, SIZE as u8, 1, 0, 0];
    out.extend(mask);
    out.extend(colors);
    out
}

/// Number of the most similar color; transparent pixels are black.
fn nearest(pixel: Option<[u8; 3]>) -> u8 {
    let Some(pixel) = pixel else { return 0 };
    let distance = |color: &[u8; 3]| -> u32 {
        let differences = color
            .iter()
            .zip(pixel)
            .map(|(&a, b)| u32::from(a.abs_diff(b)));
        differences.map(|d| d * d).sum()
    };
    (0..16u8)
        .min_by_key(|&i| distance(&ICON_COLORS[usize::from(i)]))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_database;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    #[test]
    fn pixels_are_stored_from_bottom_to_top() {
        let mut icon = Icon {
            pixels: [[None; SIZE]; SIZE],
        };
        icon.pixels[0][0] = Some([255, 255, 255]);
        icon.pixels[0][31] = Some([10, 120, 5]);
        icon.pixels[31][1] = Some([200, 190, 190]);
        let data = encode(&icon);
        assert_eq!(data.len(), 646);
        let (mask, colors) = data[6..].split_at(128);
        assert_eq!(mask[124..], [0x7F, 0xFF, 0xFF, 0xFE]);
        assert_eq!(mask[..4], [0xBF, 0xFF, 0xFF, 0xFF]);
        assert_eq!((colors[496], colors[511], colors[0]), (0x10, 0x09, 0x0F));
        assert_eq!(colors.iter().filter(|&&c| c != 0).count(), 3);
    }

    #[test]
    fn colors_have_the_numbers_of_notes() {
        // Seen in the Notes client: number of the color and what it looked like.
        for (number, color) in [
            (2, [255, 0, 0]),
            (9, [0, 128, 0]),
            (12, [128, 128, 0]),
            (14, [128, 128, 128]),
        ] {
            assert_eq!(nearest(Some(color)), number);
        }
    }

    /// The beginning of a picture with 64 x 64 pixels, filled up to a length.
    fn picture(start: &[u8], len: usize) -> Vec<u8> {
        let mut data = start.to_vec();
        data.resize(len, 7);
        data
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR\0\0\0\x40\0\0\0\x40";
    const GIF: &[u8] = b"GIF89a\x40\0\x40\0";

    /// The larger icon: note ID, version, and items with their names.
    fn large(db: &Database) -> (u32, u32, Vec<(String, Vec<u8>)>) {
        let elements = design_elements(db).unwrap();
        let mut found = elements.iter().filter(|e| e.is_named(LARGE_ICON));
        let element = found.next().unwrap();
        assert!(found.next().is_none());
        let note = find_note(db, element.note_id, "*").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note).into_iter();
        let items = items.map(|i| {
            let name = names.name(i.name_id).unwrap().to_string();
            (name, i.data().to_vec())
        });
        (
            element.note_id,
            note.header.sequence_number,
            items.collect(),
        )
    }

    #[test]
    fn a_database_gets_a_larger_icon_and_another_one() {
        let raw = create_database("Test", TIME).unwrap();
        let first = picture(PNG, 35_001);
        let raw = set_large_icon(&Database::open(&raw).unwrap(), &first, TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let (id, version, items) = large(&db);
        assert_eq!(version, 1);
        let value = |name: &str| &items.iter().find(|i| i.0 == name).unwrap().1;
        assert_eq!(value("$Flags"), b"34Ci~Q");
        assert_eq!(value("$MimeType"), b"image/png");
        assert_eq!(value("$FileSize")[..], 35_001f64.to_le_bytes());
        let data: Vec<_> = items.iter().filter(|i| i.0 == IMAGE_DATA).collect();
        assert_eq!(data.len(), 2);
        // As Notes writes it: version 2, declared as JPEG without a size, a flag.
        let mut start = vec![0x99, 0, 28, 0, 0, 0];
        start.extend([0; 18]);
        start.extend([2, 0, 0, 0, 0x7D, 0, 28, 0, 0, 0, 2, 0, 0, 0, 0, 0]);
        start.extend(35_001u32.to_le_bytes());
        start.extend([4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        start.extend([0x7C, 0, 0x0A, 0x28, 0, 0, 0, 0x28, 0, 0x28]);
        assert_eq!(data[0].1[..start.len()], start);
        assert_eq!(data[0].1.len(), 56 + 3 * 10_250);
        assert_eq!(data[1].1.len(), 10 + 35_001 - 3 * 10_240 + 1);
        // The length of the record leaves out the byte that fills it up.
        assert_eq!(data[1].1[2..6], (10 + 35_001u32 - 3 * 10_240).to_le_bytes());

        let raw = set_large_icon(&db, &picture(GIF, 100), TIME).unwrap();
        let (same, version, items) = large(&Database::open(&raw).unwrap());
        assert_eq!((same, version), (id, 2));
        let data: Vec<_> = items.iter().filter(|i| i.0 == IMAGE_DATA).collect();
        assert_eq!(data.len(), 1);
        assert_eq!((data[0].1[34], data[0].1[48]), (1, 0));
        assert!(items.iter().any(|i| i.1 == b"image/gif"));
        assert_eq!(items.len(), 9);
    }

    #[test]
    fn other_files_are_no_larger_icon() {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        for data in [&b""[..], b"BM", &PNG[..20], b"GIF89a\0\0\0\0"] {
            assert!(set_large_icon(&db, data, TIME).is_err());
        }
    }

    #[test]
    fn a_database_gets_an_icon_and_another_one() {
        let raw = create_database("Mit Symbol", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let icon = Icon {
            pixels: [[Some([0, 128, 0]); SIZE]; SIZE],
        };
        let raw = set_icon(&db, &icon, TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.header.note_class.0 == NOTE_CLASS);
        let note = note.unwrap();
        assert_eq!(note.rrv_identifier, u32_of(&raw, HEADER_NOTE));
        let items = db.note_items(note);
        assert_eq!(items[0].as_text(), "Mit Symbol");
        assert_eq!(items[1].data(), encode(&icon));
        let other = Icon {
            pixels: [[None; SIZE]; SIZE],
        };
        let raw = set_icon(&db, &other, TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let mut icons = notes.iter().filter(|n| n.header.note_class.0 == NOTE_CLASS);
        let items = db.note_items(icons.next().unwrap());
        assert_eq!(items[1].data(), encode(&other));
        assert!(icons.next().is_none());
    }
}

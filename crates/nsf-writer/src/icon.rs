//! Write the icon of a database.
//!
//! The classic icon has 32 x 32 pixels in 16 colors, some of which can be
//! transparent. It is a field of a note of its own, together with the title.

use nsf_core::{Database, Result, Timedate, ITEM_SUMMARY};

use crate::design::insert_own_note;
use crate::edit::{
    advance_time, check_version, find_note, put_u32, store, u32_of, with_zone, Image,
};
use crate::new::{HEADER_TITLE, MAX_TITLE};
use crate::record::Record;

const HEADER_NOTE: usize = 0x158;
const HEADER_DESIGN_TIME: usize = 0xAC;
const NOTE_CLASS: u16 = 0x8010;
const ICON: &str = "IconBitmap";
const TYPE_TEXT: u16 = 0x0500;
const TYPE_ICON: u16 = 0x0006;
const SIZE: usize = 32;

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
    let title = &db.bytes()[HEADER_TITLE..HEADER_TITLE + MAX_TITLE];
    let title = title.split(|&b| b == 0).next().unwrap_or_default();
    let created = with_zone(db, created);
    let mut image = Image::new(db, Some(created))?;
    advance_time(&mut image.bytes, HEADER_DESIGN_TIME, created)?;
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

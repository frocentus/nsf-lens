//! The note with the index of all design elements, the design collection.
//!
//! The Notes client makes it when it opens a database without one. The web server does not, and
//! then finds neither XPages nor other elements by their names. So a database gets this note with
//! its first change of the design. Notes fills the index itself.

use crate::create::new_universal_id;
use crate::design::{insert_known_note, OwnItem};
use crate::edit::{check_version, next_time, refuse, u32_of, Image};
use crate::index::IdIndex;
use nsf_core::{Database, Formula, Locale, NoteClass, Result, Timedate};

/// The place of the note ID in the file header.
const HEADER_NOTE: usize = 0x15C;
const TYPE_TEXT: u16 = 0x0500;
const TYPE_FORMULA: u16 = 0x0600;
const TYPE_SORTING: u16 = 0x0002;
const ITEM_SUMMARY: u16 = 0x0004;
const ITEM_PROTECTED: u16 = 0x0008;

/// The fields that the index has for every element, in the order of Notes.
const FIELDS: [&str; 23] = [
    "$TITLE",
    "$FormPrivs",
    "$FormUsers",
    "$Body",
    "$Flags",
    "$Class",
    "$Modified",
    "$Comment",
    "$AssistTrigger",
    "$AssistType",
    "$AssistFlags",
    "$AssistFlags2",
    "$UpdatedBy",
    "$$FormScript_O",
    "$LANGUAGE",
    "$Writers",
    "$PWriters",
    "$FlagsExt",
    "$FileSize",
    "$MimeType",
    "$DesignerVersion",
    "$XPageAlt",
    "$ClassIndexItem",
];
const SELECTION: &str = "DEFAULT $Modified := @Modified; SELECT !($Flags = \"X\")";
/// The elements in the index: all but those that only single users see.
const CLASSES: &str = "20108";
/// By the title, as Notes stores it.
const SORTING: &[u8] = b"\x13\0\x01\0\0\x44\0\x66\0\0\0\x06\0\x24TITLE";

/// The database with an index of its design elements, or nothing if it has one already. Without
/// it, the web server of Notes finds no element by its name.
///
/// Databases of other versions than ODS 55 stay as they are, too.
pub fn add_design_index(db: &Database, created: Timedate) -> Result<Option<Vec<u8>>> {
    if u32_of(db.bytes(), HEADER_NOTE) != 0 || check_version(db, "design index").is_err() {
        return Ok(None);
    }
    let created = next_time(db, created)?;
    let mut image = Image::new(db, Some(created))?;
    add_missing(&mut image, created)?;
    image.finish().map(Some)
}

/// Give the database the note with the index, if it has none.
pub(crate) fn add_missing(image: &mut Image<'_>, created: Timedate) -> Result<()> {
    if u32_of(&image.bytes, HEADER_NOTE) != 0 {
        return Ok(());
    }
    let own = ITEM_SUMMARY | ITEM_PROTECTED;
    let items: [OwnItem<'_>; 5] = [
        ("$DesignVersion", TYPE_TEXT, own, b"4".to_vec()),
        ("$Version", TYPE_TEXT, own, b"J".to_vec()),
        ("$Formula", TYPE_FORMULA, own, selection(created)?),
        ("$FormulaClass", TYPE_TEXT, own, CLASSES.into()),
        ("$Collation", TYPE_SORTING, own, SORTING.to_vec()),
    ];
    let unid = new_universal_id(image, &IdIndex::locate(image)?, created)?;
    insert_known_note(image, (NoteClass::DESIGN, true), &items, created, &unid)?;
    Ok(())
}

/// The selection formula. Before it are the names of the fields in the index.
fn selection(created: Timedate) -> Result<Vec<u8>> {
    let locale = Locale::us();
    let formula =
        Formula::parse(SELECTION, &locale).map_err(|e| refuse("$Formula", e.to_string()))?;
    let code = formula.compile(&locale, created)?;
    let number = |n: usize| (n as u16).to_le_bytes();
    let sizes: Vec<u8> = FIELDS.iter().flat_map(|f| number(f.len())).collect();
    let mut fields = [
        &number(FIELDS.len())[..],
        &sizes,
        FIELDS.concat().as_bytes(),
    ]
    .concat();
    fields.splice(..0, number(fields.len() + 2));
    if fields.len() % 2 == 1 {
        fields.push(0);
    }
    let fields = [
        &[5, 0][..],
        &number(fields.len() + 4),
        &fields,
        &[4, 0, 4, 0],
    ]
    .concat();
    Ok([
        &number(2 + fields.len() + code.len() - 2)[..],
        &fields,
        &code[2..],
    ]
    .concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: Timedate = Timedate {
        inner_0: 0x0032_0000,
        inner_1: 0xC125_8ED0,
    };

    #[test]
    fn a_new_database_gets_an_index_with_its_first_element() {
        let empty = crate::create_database("Index", TIME).unwrap();
        let db = Database::open(&empty).unwrap();
        assert_eq!(u32_of(&empty, HEADER_NOTE), 0);
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        crate::design::design_changed(&mut image, TIME).unwrap();
        crate::design::design_changed(&mut image, TIME).unwrap();
        let bytes = image.finish().unwrap();
        let db = Database::open(&bytes).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].header.note_class.0, 0x8000 | NoteClass::DESIGN);
        assert_eq!(notes[0].rrv_identifier, u32_of(&bytes, HEADER_NOTE));
    }

    /// The bytes that Notes writes, by their length and both ends.
    #[test]
    fn the_formula_is_the_one_of_notes() {
        let formula = selection(TIME).unwrap();
        assert_eq!(formula.len(), 366);
        let start = b"\x6e\x01\x05\0\x1a\x01\x15\x01\x17\0\x06\0\x0a\0";
        assert_eq!(&formula[..14], start);
        let end = b"\x07\0\x10\0\x0a\0\x090SL1S4S5S";
        assert!(formula.ends_with(end), "{:x?}", &formula[280..]);
    }
}

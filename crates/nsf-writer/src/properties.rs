//! Write the properties of a database: into the note with its icon, and into the header of
//! the file.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, Database, DatabaseProperties, DesignKind, DesignSource, ResolvedNote, Result,
    Timedate,
};

use crate::design::{add_own_items, insert_own_note, OwnItem};
use crate::edit::{
    check_version, find_note, mark_time, next_time, put_u32, refuse, store, u32_of, Image,
};
use crate::icon::{blank_icon, HEADER_DESIGN_TIME, HEADER_NOTE, NOTE_CLASS};
use crate::links::Outcome;
use crate::new::{HEADER_TITLE, HEADER_TITLE_LEN};
use crate::record::Record;

const TYPE_TEXT: u16 = 0x0500;
const TYPE_NUMBER: u16 = 0x0300;
/// For the summary, and one more bit that Notes sets here.
const ITEM_FLAGS: u16 = 0x000C;
const ELEMENT: &str = DatabaseProperties::NAME;

/// The properties that an edited text describes. Those that it does not have are the usual
/// ones.
pub(crate) fn parse_properties(
    old: &DatabaseProperties,
    text: &str,
) -> Outcome<DatabaseProperties> {
    let mut new = old.clone();
    let mut seen = HashSet::new();
    let mut is_inside = false;
    let heading = format!("---- {} ----", DatabaseProperties::HEADING);
    let mut given = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let (number, line) = (i + 1, line.trim_end());
        if line.is_empty() {
            continue;
        }
        if line == heading {
            if std::mem::replace(&mut is_inside, true) {
                return Err(format!("line {number}: this section is there twice"));
            }
            continue;
        }
        if !is_inside {
            return Err(format!(
                "line {number}: the line '{heading}' has to be first"
            ));
        }
        let named = line.split_once(':');
        let (name, value) = named.ok_or_else(|| format!("line {number}: a ':' is missing"))?;
        let value = value.trim_start();
        if new.get(name).is_none() {
            return Err(format!("line {number}: there is no property '{name}'"));
        }
        if !seen.insert(name) {
            return Err(format!("line {number}: '{name}' is given twice"));
        }
        given.push((number, name, value));
    }
    if !is_inside {
        return Err(format!("the line '{heading}' is missing"));
    }
    for (name, usual) in DatabaseProperties::defaults() {
        if !seen.contains(name) && name != DatabaseProperties::MORE_FIELDS {
            if name == "title" {
                return Err("the line with the title is missing".into());
            }
            new.set(name, usual).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    for (number, name, value) in given {
        let set = new.set(name, value);
        set.map_err(|e| format!("line {number}: {name}: {e}"))?;
    }
    if new != *old {
        new.check()?;
    }
    Ok(new)
}

/// Give a database the properties in this text, as [`DesignSource::text`] returns it for an
/// element of the kind [`DesignKind::Properties`]. Properties that are not in it get their
/// usual values.
///
/// Also returns what has to be known about them, such as elements that are opened, but
/// missing. The bytes are `None` if nothing is different. The signature of the note is
/// removed.
///
/// Returns an error, and never a partial result, if something in the text cannot be
/// written. Only ODS 55 can be written.
pub fn change_properties(
    db: &Database,
    text: &str,
    changed: Timedate,
) -> Result<(Option<Vec<u8>>, Vec<String>)> {
    check_version(db, "database properties")?;
    let error = |detail: String| refuse(ELEMENT, detail);
    let id = u32_of(db.bytes(), HEADER_NOTE);
    if id == 0 {
        return Err(refuse(ELEMENT, "the database has no note for them yet"));
    }
    let note = find_note(db, id, ELEMENT)?;
    let source = db.design_source(&note);
    let old = source.and_then(|s| s.database);
    let old = old.ok_or_else(|| refuse(ELEMENT, "the note with them cannot be read"))?;
    let new = parse_properties(&old, text).map_err(error)?;
    if new == old {
        return Ok((None, Vec::new()));
    }
    let notes = db.enumerate_notes()?.notes;
    check_trash(&old, &new, &notes)?;
    let changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let mut record = Record::read(db, &note, ELEMENT)?;
    record.take_items(&["$Signature"]);
    record.count_version(changed);
    let mut added: Vec<OwnItem<'_>> = Vec::new();
    for ((name, before), (_, now)) in old.text_items().into_iter().zip(new.text_items()) {
        if before != now {
            record.take_items(&[name]);
            added.extend(now.map(|text| text_item(name, &text)));
        }
    }
    for ((name, before), (_, now)) in old.number_items().into_iter().zip(new.number_items()) {
        if before != now {
            record.take_items(&[name]);
            added.extend((now != 0).then(|| number_item(name, now)));
        }
    }
    let sequence = record.sequence_number();
    add_own_items(&mut image, &mut record, &added, sequence)?;
    write_header(&mut image, &new, changed)?;
    let bytes = store(image, &note, record)?;
    Ok((Some(bytes), missing_elements(db, &new, &notes)))
}

/// The same for a database without a note for the properties. It gets one, with a blank
/// icon, whose note ID is returned as well.
pub(crate) fn create_properties(
    db: &Database,
    text: &str,
    created: Timedate,
) -> Result<(Vec<u8>, u32)> {
    check_version(db, "database properties")?;
    if u32_of(db.bytes(), HEADER_NOTE) != 0 {
        return Err(refuse(ELEMENT, "there is such an element already"));
    }
    let old = DatabaseProperties::of_database_without_icon(db.bytes());
    let new = parse_properties(&old, text).map_err(|detail| refuse(ELEMENT, detail))?;
    check_trash(&old, &new, &db.enumerate_notes()?.notes)?;
    let created = next_time(db, created)?;
    let mut image = Image::new(db, Some(created))?;
    let texts = new.text_items().into_iter();
    let texts = texts.filter_map(|(name, text)| Some(text_item(name, &text?)));
    let numbers = new.number_items().into_iter().filter(|n| n.1 != 0);
    let mut items: Vec<OwnItem<'_>> = texts.collect();
    items.extend(numbers.map(|(name, number)| number_item(name, number)));
    items.push(blank_icon());
    let id = insert_own_note(&mut image, NOTE_CLASS, &items, created)?;
    put_u32(&mut image.bytes, HEADER_NOTE, id);
    write_header(&mut image, &new, created)?;
    Ok((image.finish()?, id))
}

fn text_item(name: &'static str, text: &str) -> OwnItem<'static> {
    (name, TYPE_TEXT, ITEM_FLAGS, encode_lmbcs(text))
}

fn number_item(name: &'static str, number: u16) -> OwnItem<'static> {
    let data = f64::from(number).to_le_bytes().to_vec();
    (name, TYPE_NUMBER, ITEM_FLAGS, data)
}

fn write_header(image: &mut Image<'_>, new: &DatabaseProperties, time: Timedate) -> Result<()> {
    for (at, bytes) in new.header_bytes() {
        image.bytes[at..at + bytes.len()].copy_from_slice(&bytes);
    }
    let title = &mut image.bytes[HEADER_TITLE..HEADER_TITLE + HEADER_TITLE_LEN];
    let stored = encode_lmbcs(&new.info());
    // The rest is not always empty, but nothing reads it.
    title.fill(0);
    title[..stored.len()].copy_from_slice(&stored);
    mark_time(&mut image.bytes, HEADER_DESIGN_TIME, time)
}

/// Notes deletes what is in the trash when soft deletions are switched off.
fn check_trash(
    old: &DatabaseProperties,
    new: &DatabaseProperties,
    notes: &[ResolvedNote],
) -> Result<()> {
    let name = DatabaseProperties::SOFT_DELETIONS;
    let is_on = |p: &DatabaseProperties| p.get(name).as_deref() == Some("yes");
    let count = notes.iter().filter(|n| n.in_trash).count();
    match is_on(old) && !is_on(new) && count > 0 {
        false => Ok(()),
        true => Err(refuse(
            ELEMENT,
            format!(
                "{name}: {count} document(s) in the trash would be lost; restore or delete them \
                 before"
            ),
        )),
    }
}

/// Elements that are opened with the database, but are not there.
fn missing_elements(
    db: &Database,
    new: &DatabaseProperties,
    notes: &[ResolvedNote],
) -> Vec<String> {
    let names = [DatabaseProperties::NOTES, DatabaseProperties::BROWSERS];
    let opened = names.into_iter().filter_map(|n| new.opened_element(n));
    let kinds = |what: &str| -> &[DesignKind] {
        match what {
            "frameset" => &[DesignKind::Frameset],
            "page" => &[DesignKind::Page],
            "XPage" => &[DesignKind::XPage],
            "first document in view" => &[DesignKind::View, DesignKind::Folder],
            _ => &[],
        }
    };
    let opened: Vec<_> = opened.filter(|(what, _)| !kinds(what).is_empty()).collect();
    if opened.is_empty() {
        return Vec::new();
    }
    let live = notes.iter();
    let live = live.filter(|n| !n.in_trash && !n.header.is_likely_deletion_stub());
    let elements: Vec<DesignSource> = live.filter_map(|n| db.design_source(n)).collect();
    let is_there = |(what, name): &(String, String)| {
        elements.iter().any(|e| {
            let mut names = std::iter::once(&e.title).chain(&e.aliases);
            // The names of XPages can have their extension.
            kinds(what).contains(&e.kind)
                && names.any(|n| n.eq_ignore_ascii_case(name) || *n == format!("{name}.xsp"))
        })
    };
    let missing = opened.iter().filter(|o| !is_there(o));
    let text = |(what, name): &(String, String)| {
        let what = what.replace("first document in ", "");
        format!("there is no {what} \"{name}\", which the database opens")
    };
    missing.map(text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_design, replace_element_file, NewDesign, NewKind};
    use nsf_core::Locale;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const FEW: &str = "---- properties ----\ntitle: Test\n";

    fn with_properties(text: &str) -> Vec<u8> {
        let raw = create_database("Test", TIME).unwrap();
        let new = NewDesign {
            kind: NewKind::Properties,
            title: "Properties",
            contents: text.as_bytes(),
        };
        let db = Database::open(&raw).unwrap();
        let (raw, ids) = create_design(&db, &[new], &Locale::us(), TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        assert_eq!(ids, [u32_of(db.bytes(), HEADER_NOTE)]);
        raw
    }

    fn properties(raw: &[u8]) -> DesignSource {
        let db = Database::open(raw).unwrap();
        let id = u32_of(db.bytes(), HEADER_NOTE);
        db.design_source(&find_note(&db, id, "").unwrap()).unwrap()
    }

    fn change(raw: &[u8], lines: &str) -> Result<Vec<u8>> {
        let text = format!("---- properties ----\n{lines}");
        let new = change_properties(&Database::open(raw).unwrap(), &text, TIME)?;
        Ok(new.0.expect("nothing is different"))
    }

    #[test]
    fn a_database_gets_its_properties() {
        let raw = with_properties(FEW);
        let text = "---- properties ----\ntitle: Test\nopen in Notes: last view\n\
                    open in browsers: as in Notes\n";
        let source = properties(&raw);
        assert_eq!(source.text(None), text);
        assert_eq!(source.kind, DesignKind::Properties);
        // There can only be one.
        let db = Database::open(&raw).unwrap();
        assert!(create_properties(&db, FEW, TIME).is_err());
        assert_eq!(change_properties(&db, FEW, TIME).unwrap().0, None);
    }

    #[test]
    fn every_property_can_be_changed_and_put_back() {
        let raw = with_properties(FEW);
        let before = properties(&raw).database.unwrap();
        let values = [
            ("categories", "Office, Test"),
            ("template name", "Tmpl"),
            ("inherits from template", "Other"),
            ("type", "library"),
            ("type", "subscriptions"),
            ("open in Notes", "about document"),
            ("open in Notes", "frameset \"A \"\"B\"\"\""),
            ("open in Notes", "page \"P\""),
            ("open in Notes", "navigator \"N\" in a window of its own"),
            ("open in Notes", "XPage \"x.xsp\""),
            ("open in Notes", "first attachment of the about document"),
            ("open in browsers", "about document"),
            ("open in browsers", "page \"P\""),
            ("open in browsers", "first document in view \"V\""),
            ("open in browsers", "first link of the about document"),
            ("about document", "when changed"),
            ("about document", "never"),
            ("preview pane", "right"),
            ("preview pane", "bottom right"),
            ("Domino data service", "views"),
            ("Domino data service", "views and documents"),
            ("theme for XPages", "oneui"),
            ("default language", "de-AT"),
            ("default sort order", "de"),
            ("replicate unread marks", "clustered servers"),
            ("replicate unread marks", "all servers"),
            ("undelete within", "12 hours"),
            ("entries in $Revisions", "10"),
            ("entries in $UpdatedBy", "7"),
        ];
        let switches = DatabaseProperties::defaults().filter_map(|(name, usual)| match usual {
            "yes" => Some((name, "no")),
            "no" => Some((name, "yes")),
            _ => None,
        });
        let switches = switches.filter(|s| s.0 != DatabaseProperties::MORE_FIELDS);
        for (name, value) in values.into_iter().chain(switches) {
            let new = change(&raw, &format!("title: Test\n{name}: {value}\n"));
            let new = new.unwrap_or_else(|e| panic!("{name}: {e}"));
            let after = properties(&new).database.unwrap();
            assert_eq!(after.get(name).as_deref(), Some(value), "{name}");
            for (other, _) in DatabaseProperties::defaults().filter(|d| d.0 != name) {
                assert_eq!(
                    after.get(other),
                    before.get(other),
                    "{name} changes {other}"
                );
            }
            let same = properties(&change(&new, "title: Test\n").unwrap());
            let same = same.database.unwrap();
            for (name, _) in DatabaseProperties::defaults() {
                assert_eq!(same.get(name), before.get(name), "{name} is put back");
            }
            assert_eq!(same.header_bytes(), before.header_bytes(), "{name}");
        }
    }

    #[test]
    fn header_and_note_have_the_same() {
        let raw = with_properties(FEW);
        let new = change(
            &raw,
            "title: Neu\ncategories: K\ntemplate name: T\ninherits from template: V\n\
             design locking: yes\nsoft deletions: yes\nundelete within: 24 hours\n\
             list in catalog: no\nentries in $Revisions: 5\n",
        )
        .unwrap();
        let db = Database::open(&new).unwrap();
        let bytes = db.bytes();
        assert_eq!(&bytes[0xC8..0xC8 + 14], b"Neu\nK\n#1T\n#2V\0");
        assert_eq!((bytes[0x2C7] & 0x80, bytes[0x2CA] & 2), (0x80, 2));
        assert_eq!(
            (bytes[0x328], bytes[0x320], bytes[0xBC] & 0x40),
            (24, 5, 0x40)
        );
        let flags = properties(&new).flags;
        assert!(flags.contains('6') && flags.contains('4'), "{flags}");
        assert_eq!(db.title(), "Neu");
    }

    #[test]
    fn wrong_lines_are_named() {
        let raw = with_properties(FEW);
        let long = format!("title: {}\n", "x".repeat(97));
        let both = format!(
            "title: {}\ntemplate name: {}\n",
            "x".repeat(90),
            "y".repeat(40)
        );
        for (lines, error) in [
            ("categories: a\n", "the line with the title is missing"),
            ("title: a\nSSL: yes\n", "line 3: there is no property 'SSL'"),
            ("title: a\ntitle: b\n", "line 3: 'title' is given twice"),
            ("title: a\nx\n", "line 3: a ':' is missing"),
            ("title: a\nSSL required: maybe\n", "line 3: SSL required: "),
            ("title: a\ntype: proxy\n", "line 3: type: this is one of: "),
            (
                "title: a\npreview pane: usual\n",
                "one of: bottom, bottom right, right",
            ),
            ("title: a\nmore fields: no\n", "more fields: only Notes"),
            ("title: a\nopen in Notes: page\n", "one of: last view, page"),
            ("title: a\nopen in browsers: x\n", "one of: as in Notes, "),
            (
                "title: a\nopen in Notes: page \"\"\n",
                "line 3: open in Notes",
            ),
            ("title: a\nundelete within: 2 days\n", "such as 48 hours"),
            ("title: a\ncategories: #1x\n", "cannot begin with '#'"),
            (&long, "longer than 96 bytes"),
            (&both, "longer than 127 bytes together"),
        ] {
            let found = change(&raw, lines).expect_err(lines).to_string();
            assert!(found.contains(error), "{lines}: {found}");
        }
        let db = Database::open(&raw).unwrap();
        for text in ["", "title: a\n", "---- view ----\n"] {
            assert!(change_properties(&db, text, TIME).is_err());
        }
    }

    #[test]
    fn missing_elements_are_named() {
        let raw = with_properties(FEW);
        let db = Database::open(&raw).unwrap();
        let id = u32_of(db.bytes(), HEADER_NOTE);
        let text = format!("{FEW}open in Notes: frameset \"Main\"\n");
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME).unwrap();
        assert_eq!(
            new.notes,
            ["there is no frameset \"Main\", which the database opens"]
        );
        let bytes = new.bytes.unwrap();
        let icon = crate::Icon {
            pixels: [[None; 32]; 32],
        };
        // The note also takes an icon.
        let db = Database::open(&bytes).unwrap();
        crate::set_icon(&db, &icon, TIME).unwrap();
    }

    #[test]
    fn documents_in_the_trash_keep_soft_deletions_on() {
        let raw = with_properties(&format!("{FEW}soft deletions: yes\n"));
        let db = Database::open(&raw).unwrap();
        let new = crate::create_document(&db, &[], TIME).unwrap();
        let db = Database::open(&new.image).unwrap();
        let raw = crate::move_to_trash(&db, new.note_id, TIME).unwrap();
        let error = change(&raw, "title: Test\n").unwrap_err().to_string();
        assert!(error.contains("1 document(s) in the trash"), "{error}");
        change(&raw, "title: Other\nsoft deletions: yes\n").unwrap();
    }
}

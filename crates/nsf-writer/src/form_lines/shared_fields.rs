//! New shared fields: a field that has a note of its own, and forms that use it.

use nsf_core::{Database, DesignKind, DesignSource, Locale, Result, Timedate, ITEM_SUMMARY};

use super::compare::new_shared_field;
use super::{long, new_look, new_parts, plan, same_field, short, usual_format};
use super::{FieldLook, FieldType, FormChanges, LinePart, NewField, FIELD_PARTS};
use super::{PARAGRAPH, STYLE, TEXT};
use crate::design::OwnItem;
use crate::edit::{encode_value, refuse, FieldValue};
use crate::files::ITEM_SIGN;

const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
const TYPE_RICH_TEXT: u16 = 0x0001;

const STYLE_DEFINITION: u16 = 0xFF82;
/// The usual paragraph: at the left, with margins of an inch.
const STYLE_SIZE: usize = 78;
const USUAL_STYLE: [(usize, u16); 5] = [(0, 1), (10, 1440), (14, 1440), (58, 0x100), (64, 0x794)];
/// Sans serif, 10 points, black.
const USUAL_FONT: [u8; 4] = [1, 0, 0, 10];
/// `$Info`, as Notes writes it: no form of a kind, on white.
const INFO: [u8; 24] = [
    0x86, 0x18, 1, 0, 0x80, 0, 0, 0, 0, 0x80, 0, 0, 1, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 0x10, 0, 0, 0,
];
/// The flags of a field that is only the name of a shared one.
const IS_SHARED: u16 = 0x0800;

/// The shared field in a text, as `nsf-lens design` writes it.
pub(crate) fn parse_shared_field(name: &str, text: &str) -> Result<NewField> {
    new_shared_field(name, text).map_err(|detail| refuse(name, detail))
}

/// The items of the note of a shared field.
pub(crate) fn shared_field_items(
    field: &NewField,
    locale: &Locale,
    created: Timedate,
) -> Result<Vec<OwnItem<'static>>> {
    let name = &field.name;
    let mut look = new_look(field.data_type, field.editing);
    look.head[14..18].copy_from_slice(&USUAL_FONT);
    let set = look.set_all(&field.look);
    set.map_err(|e| refuse(name, format!("field {name}: {e}")))?;
    let parts = new_parts(name, field, locale, created)?;
    let mut style = vec![0; STYLE_SIZE];
    for (at, value) in USUAL_STYLE {
        style[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    let body = [
        short(PARAGRAPH, &[]),
        long(name, STYLE_DEFINITION, &style)?,
        short(STYLE, &[1, 0]),
        long(name, TEXT, &USUAL_FONT)?,
        plan::FieldRecord::new(look, parts).enclosed(name)?,
    ];
    let encoded = |value| Ok::<_, nsf_core::Error>(encode_value(name, value)?.values.concat());
    let flags = ITEM_SUMMARY | ITEM_SIGN;
    Ok(vec![
        ("$TITLE", TYPE_TEXT, flags, encoded(FieldValue::Text(name))?),
        ("$Info", TYPE_RICH_TEXT, ITEM_SIGN, INFO.to_vec()),
        ("$Body", TYPE_RICH_TEXT, flags, body.concat()),
        ("$Flags", TYPE_TEXT, ITEM_SUMMARY, Vec::new()),
        (
            "$Fields",
            TYPE_TEXT_LIST,
            flags,
            encoded(FieldValue::TextList(&[name]))?,
        ),
    ])
}

/// How a form has a shared field: only its name counts.
pub(super) fn reference() -> FieldLook {
    let mut look = FieldLook {
        head: vec![0; FIELD_PARTS],
        format: usual_format(FieldType::Text),
        ..FieldLook::default()
    };
    look.head[..2].copy_from_slice(&IS_SHARED.to_le_bytes());
    look
}

/// Whether the database has the shared fields that forms get.
pub(super) fn check_shared(db: &Database, forms: &[(u32, FormChanges)]) -> Result<()> {
    let is_shared = |part: &&LinePart| matches!(part, LinePart::Field(f) if f.is_shared);
    let parts = forms.iter().flat_map(|(_, changes)| changes.parts());
    let wanted: Vec<_> = parts.filter(is_shared).collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let notes = db.enumerate_notes()?.notes;
    let notes = notes
        .iter()
        .filter(|n| !n.in_trash && !n.header.is_likely_deletion_stub());
    let sources = notes.filter_map(|n| db.design_source(n));
    let shared: Vec<DesignSource> = sources
        .filter(|s| s.kind == DesignKind::SharedField)
        .collect();
    for part in wanted {
        let LinePart::Field(field) = part else {
            continue;
        };
        let name = &field.name;
        if !shared.iter().any(|s| s.title == *name) {
            let other = shared.iter().find(|s| same_field(&s.title, name));
            let detail = match other {
                Some(other) => format!("the shared field is called {}", other.title),
                None => "the database has no such shared field".to_owned(),
            };
            return Err(refuse(name, detail));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{form, source, FORM, TIME};
    use super::*;
    use crate::{create_design, replace_element_file, NewDesign, NewKind};

    const COUNTRY: &str = "title: Country\n\n---- text ----\n[Country]\n\n---- fields ----\n\
        Country: choices, editable\n    description: Where?\n    shown as: radio buttons\n\
        \x20   choice: Austria | A\n    choice: Italy\n\n\
        ---- field Country, default value (formula) ----\n\"A\"\n";

    fn create(raw: &[u8], title: &str, text: &str) -> Result<(Vec<u8>, u32)> {
        let new = NewDesign {
            kind: NewKind::SharedField,
            title,
            contents: text.as_bytes(),
        };
        let db = Database::open(raw).unwrap();
        let (raw, ids) = create_design(&db, &[new], &Locale::us(), TIME)?;
        Ok((raw, ids[0]))
    }

    fn write(raw: &[u8], id: u32, text: &str) -> Result<Vec<u8>> {
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes.unwrap_or_else(|| raw.to_vec()))
    }

    #[test]
    fn shared_fields_are_created_and_changed() {
        let (raw, _) = form(b"", &["A", "B", "C"]);
        let (raw, id) = create(&raw, "Country", COUNTRY).unwrap();
        assert_eq!(source(&raw, id).kind, DesignKind::SharedField);
        assert_eq!(source(&raw, id).text(None), COUNTRY);
        assert!(create(&raw, "Country", COUNTRY).is_err());

        // Another type, other properties and formulas.
        let other = "title: Country\n\n---- text ----\n[Country]\n\n---- fields ----\n\
            Country: number, computed\n    numbers: fixed, 2 decimals\n\n\
            ---- field Country, default value (formula) ----\n1 + 1\n";
        let new = write(&raw, id, other).unwrap();
        assert_eq!(source(&new, id).text(None), other);
        let input = "\n---- field Country, input validation (formula) ----\n@Success\n";
        let new = write(&raw, id, &format!("{COUNTRY}{input}")).unwrap();
        assert_eq!(source(&new, id).codes.len(), 2);
        assert_eq!(write(&new, id, COUNTRY).unwrap().len(), new.len());

        for (from, to, message) in [
            ("[Country]", "Land: [Country]", "only its name"),
            (
                "Country: choices",
                "Land: choices",
                "cannot get another name",
            ),
            (
                "\nCountry: ch",
                "\nA: text, editable\nCountry: ch",
                "always one field",
            ),
            (
                "---- field Country",
                "---- buttons ----\nOK:\n\n---- field Country",
                "buttons",
            ),
            ("choices, editable", "choices, shared", "shared"),
        ] {
            assert!(COUNTRY.contains(from));
            let text = COUNTRY.replacen(from, to, 1);
            let error = write(&raw, id, &text).unwrap_err().to_string();
            assert!(error.contains(message), "{to}: {error}");
        }
    }

    #[test]
    fn new_shared_fields_have_to_be_complete() {
        let (raw, _) = form(b"", &["A", "B", "C"]);
        // The title and the text say nothing new.
        let short = "---- fields ----\nX: text, editable\n";
        let (new, id) = create(&raw, "X", short).unwrap();
        let text = "title: X\n\n---- text ----\n[X]\n\n---- fields ----\nX: text, editable\n";
        assert_eq!(source(&new, id).text(None), text);
        for (text, message) in [
            ("", "has no code"),
            ("---- text ----\n[X]\n", "needs a section"),
            ("---- fields ----\nY: text, editable\n", "is called Y"),
            ("title: Y\n---- fields ----\nX: text, editable\n", "the title is 'Y'"),
            ("---- fields ----\nX: shared\n", "needs a type"),
            ("---- fields ----\nX: text, computed\n", "needs a formula"),
            ("---- fields ----\nX: choices, editable\n", "has no choices"),
            ("---- text ----\nA [X]\n---- fields ----\nX: text, editable\n", "only its name"),
            ("form: X\n---- fields ----\nX: text, editable\n", "is not understood"),
            (
                "---- fields ----\nX: text, editable\n---- field Y, default value (formula) ----\n1",
                "another field than X",
            ),
            (
                "---- fields ----\nX: text, editable\n---- field X, default value (formula) ----\n1 +",
                "field X, default value",
            ),
        ] {
            let error = create(&raw, "X", text).unwrap_err().to_string();
            assert!(error.contains(message), "{text}: {error}");
        }
    }

    #[test]
    fn forms_can_use_shared_fields() {
        let (raw, form) = form(b"", &["A", "B", "C"]);
        let text = FORM
            .replace("Title\n", "Title [Country]\n")
            .replace("\nB: ", "\nCountry: shared\nB: ");
        let error = write(&raw, form, &text).unwrap_err().to_string();
        assert!(error.contains("no such shared field"), "{error}");
        let (raw, _) = create(&raw, "Country", COUNTRY).unwrap();
        let new = write(&raw, form, &text).unwrap();
        let country = source(&new, form).fields.into_iter();
        let country: Vec<_> = country.filter(|f| f.name == "Country").collect();
        assert!(country.len() == 1 && country[0].is_shared);
        // Written once more, it is the same.
        let again = source(&new, form).text(None);
        assert!(again.contains("\nCountry: shared\n"));
        assert_eq!(write(&new, form, &again).unwrap(), new);

        let lower = text.replace("Country", "country");
        let error = write(&raw, form, &lower).unwrap_err().to_string();
        assert!(error.contains("is called Country"), "{error}");
        let more = text.replace("Country: shared", "Country: shared\n    hint: x");
        let error = write(&raw, form, &more).unwrap_err().to_string();
        assert!(error.contains("alone"), "{error}");
        let error = write(
            &raw,
            form,
            &FORM.replace("\nB: text, editable", "\nB: shared"),
        );
        assert!(error.unwrap_err().to_string().contains("single step"));
    }
}

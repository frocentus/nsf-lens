//! Change the lines with text and fields of forms, and add and remove some.

use std::collections::BTreeMap;

use nsf_core::{
    decode_lmbcs, walk_cd, CdNesting, CodeLanguage, Database, DesignCode, DesignSource, FieldKind,
    FieldLook, FontStyle, Formula, Locale, NoteItem, Result, TextPlace, Timedate, ITEM_PLACEHOLDER,
    ITEM_SUMMARY,
};

use crate::codes::{compiled_items, compiled_scripts, rich_text};
use crate::design::{add_own_items, design_changed};
use crate::edit::{
    check_version, encode_text, encode_value, find_note, next_time, refuse, store_in, u16_of,
    FieldValue, Image,
};
use crate::files::ITEM_SIGN;
use crate::record::Record;

mod buttons;
mod compare;
mod embedded;
mod grid;
mod header;
mod hotspots;
mod images;
mod pieces;
mod plan;
mod reshape;
mod sections;
mod shared_fields;
mod styles;
mod tables;

pub use buttons::{ButtonChange, ButtonProperties, NewButton};
pub(crate) use compare::{
    can_be_new, compare, has_field_line, take_new_sections, take_scripts_of_new_fields, NewSection,
};
pub use embedded::{EmbeddedChange, EmbeddedProperties};
pub use grid::has_other_tables;
pub use header::HeaderEnd;
pub(crate) use header::{check_header, header_look, is_same_end, take_header};
use header::{header_size, place_header};
pub use hotspots::{HotspotChange, HotspotProperties};
pub use images::{ImageChange, ImageProperties};
pub(crate) use pieces::is_code_of_piece;
pub use pieces::{NewPiece, PieceKind};
use plan::Plan;
pub(crate) use reshape::change_with_tables;
use reshape::{flat, flat_mut, TablePlace};
pub use reshape::{NewCell, NewTable};
pub use sections::{SectionChange, SectionProperties};
pub(crate) use shared_fields::{parse_shared_field, shared_field_items};
pub(crate) use styles::{can_have_styles, font_family, take_hide_formulas, take_styles};
pub use styles::{change_styles, StyleChanges, StyledLine};
use styles::{Faces, FONTS};
pub(crate) use tables::begins_table;
pub(crate) use tables::take_tables;
pub use tables::{change_tables, TableChange};

/// What is changed in a form, as [`design_text_changes`](crate::design_text_changes)
/// finds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormChanges {
    pub lines: Vec<NewLine>,
    /// The numbers of lines of [`DesignSource::text`] with their new contents.
    pub edited_lines: Vec<(usize, Vec<LinePart>)>,
    pub removed_lines: Vec<usize>,
    pub removed_fields: Vec<String>,
    pub removed_buttons: Vec<String>,
    /// Computed texts, subforms and so on, such as `computed: c1`.
    pub removed_pieces: Vec<String>,
    /// Computed texts with another name.
    pub renamed_pieces: Vec<(String, String)>,
    /// The old and the new name. All others in here are the old ones.
    pub renamed: Vec<(String, String)>,
    pub fields: Vec<FieldChange>,
    pub buttons: Vec<ButtonChange>,
    pub images: Vec<ImageChange>,
    /// Embedded views and outlines.
    pub embedded: Vec<EmbeddedChange>,
    /// Action hotspots, pop-ups and links.
    pub hotspots: Vec<HotspotChange>,
    pub sections: Vec<SectionChange>,
    /// Formulas for fields that the form has, but that have no such formula.
    pub formulas: Vec<(String, FieldFormula, String)>,
    pub removed_formulas: Vec<(String, FieldFormula)>,
    /// Where the header area ends.
    pub header: HeaderEnd,
}

impl FormChanges {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The pieces of all new and changed lines.
    fn parts(&self) -> Vec<&LinePart> {
        let edited = self.edited_lines.iter().map(|l| &l.1);
        flat(self.lines.iter().map(|l| &l.parts).chain(edited).flatten())
    }

    /// Whether a new button or action hotspot has LotusScript.
    fn adds_script(&self) -> bool {
        let new = self.parts().into_iter().filter_map(|p| match p {
            LinePart::Button(button) => button.click.as_ref(),
            LinePart::Piece(piece) => piece.hotspot.click.as_ref(),
            _ => None,
        });
        let changed = self.hotspots.iter();
        let changed = changed.filter_map(|h| h.properties.click.as_ref());
        { new }
            .chain(changed)
            .any(|c| c.0 == CodeLanguage::LotusScript)
    }

    /// The fonts of new and changed buttons and outlines, and of the captions of images.
    fn fonts(&self) -> Vec<FontStyle> {
        let new = self.parts().into_iter().filter_map(|p| match p {
            LinePart::Button(button) => Some(&button.properties.others),
            LinePart::Piece(piece) if piece.kind.is_image() => Some(&piece.image.others),
            LinePart::Piece(piece) if piece.kind == PieceKind::SectionBegin => {
                Some(&piece.section.others)
            }
            LinePart::Piece(piece) => Some(&piece.embedded.others),
            _ => None,
        });
        let buttons = self.buttons.iter().map(|b| &b.properties.others);
        let images = self.images.iter().map(|i| &i.properties.others);
        let embedded = self.embedded.iter().map(|e| &e.properties.others);
        let sections = self.sections.iter().map(|s| &s.properties.others);
        let changed = buttons.chain(images).chain(embedded).chain(sections);
        let all = new.chain(changed).flatten();
        let fonts = all.filter(|p| p.0.ends_with("font"));
        fonts.filter_map(|p| FontStyle::parse(&p.1).ok()).collect()
    }

    /// What the user should know about these changes.
    pub fn notes(&self) -> Vec<String> {
        let renamed = self.renamed.iter().map(|(old, new)| {
            format!(
                "the field {old} is now {new}; documents, views and other formulas and scripts \
                 still use the old name"
            )
        });
        renamed.collect()
    }
}

/// What is different in a field that stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldChange {
    pub name: String,
    /// The old type and kind, and the new ones.
    pub kind: Option<((FieldType, FieldEditing), (FieldType, FieldEditing))>,
    pub description: Option<String>,
    pub choices: Option<Vec<String>>,
    /// Other properties with their new values, for [`FieldLook::set_all`].
    pub look: Vec<(String, String)>,
}

/// A new paragraph. It looks like the one before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLine {
    /// How many lines of [`DesignSource::text`] come before it.
    pub after: usize,
    pub parts: Vec<LinePart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinePart {
    Text(String),
    Field(NewField),
    Button(NewButton),
    /// A computed text, a subform, an image or an embedded view or outline.
    Piece(Box<NewPiece>),
    /// A horizontal rule, as it is in the brackets.
    Rule(String),
    /// It is alone in its line.
    Table(NewTable),
    /// A field, button or piece that the form has, here or at another place.
    Present(String),
    /// Something else that the line has, such as a subform or a link, with its
    /// number among them.
    Other(usize),
}

/// A field to add to a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewField {
    pub name: String,
    /// Whether a shared field of the database has all the rest.
    pub is_shared: bool,
    pub data_type: FieldType,
    pub editing: FieldEditing,
    pub description: String,
    pub choices: Vec<String>,
    /// Other properties, for [`FieldLook::set_all`].
    pub look: Vec<(String, String)>,
    pub formulas: Vec<(FieldFormula, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Text,
    Number,
    /// It shows the date, in the format of the user.
    Time,
    Names,
    Authors,
    Readers,
    RichText,
    /// One or more of a list.
    Choices,
    Password,
    Color,
    TimeZone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldEditing {
    Editable,
    Computed,
    ComputedForDisplay,
    ComputedWhenComposed,
}

/// The formulas of a field, in the order in which they are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FieldFormula {
    /// Also the value of a computed field.
    DefaultValue,
    InputTranslation,
    InputValidation,
    /// Calculates the list of a field with choices.
    Choices,
}

impl FieldFormula {
    /// The number of the part of the record in which it is stored.
    fn part(self) -> usize {
        match self {
            Self::DefaultValue => 0,
            Self::InputTranslation => 1,
            Self::InputValidation => 2,
            Self::Choices => CHOICES,
        }
    }
}

const TYPES: [(&str, FieldType); 11] = [
    ("text", FieldType::Text),
    ("number", FieldType::Number),
    ("date/time", FieldType::Time),
    ("names", FieldType::Names),
    ("authors", FieldType::Authors),
    ("readers", FieldType::Readers),
    ("rich text", FieldType::RichText),
    ("choices", FieldType::Choices),
    ("password", FieldType::Password),
    ("color", FieldType::Color),
    ("time zone", FieldType::TimeZone),
];
const EDITING: [(&str, FieldEditing); 4] = [
    ("editable", FieldEditing::Editable),
    ("computed", FieldEditing::Computed),
    ("computed for display", FieldEditing::ComputedForDisplay),
    ("computed when composed", FieldEditing::ComputedWhenComposed),
];
const FORMULAS: [(&str, FieldFormula); 4] = [
    ("default value", FieldFormula::DefaultValue),
    ("input translation", FieldFormula::InputTranslation),
    ("input validation", FieldFormula::InputValidation),
    ("choices", FieldFormula::Choices),
];

const PARAGRAPH: u16 = 0x81;
/// Around the header area, and around the rest of the form.
const HEADER_BEGIN: u16 = 0xFFE6;
const HEADER_FINISH: u16 = 0xFFE7;
/// How many paragraphs belong to the header.
const HEADER_SIZE: &str = "$HeaderArea";
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_TEXT: u16 = 0x0500;
/// In front of the name of a field, this is the item with its LotusScript.
const FIELD_SCRIPT: &str = "$$";
const STYLE: u16 = 0x83;
const BEGIN: u16 = 0xDD;
const END: u16 = 0xDE;
const COLOR: u16 = 0xD2;
const TEXT: u16 = 0xFF85;
const FIELD: u16 = 0xFF8A;
const FIELD_EXTENSION: u16 = 0xFFFE;
const FIELD_MORE: u16 = 0xFFB0;
const CONTROL: u16 = 0xFFF7;
const PARAGRAPH_BORDER: u16 = 0xFFFC;
const HINT: u16 = 0xFFE9;
const HTML: u16 = 0xFF7A;
/// Records that begin a table, a hotspot, a section and so on.
const BEGINS: [u16; 8] = [
    0xA3,
    0xCF,
    0xFFA9,
    0xFFAD,
    0xFF7E,
    0xFFCC,
    HEADER_BEGIN,
    0xB7,
];

/// Where a field has the sizes of its parts, in the order of the parts.
const FIELD_SIZES: [usize; 6] = [18, 20, 24, 26, 28, 30];
const FIELD_PARTS: usize = 32;
const NAME_SIZE: usize = 26;
const FIELD_FONT: std::ops::Range<usize> = 14..18;
/// The part with the choices.
const CHOICES: usize = 5;
/// Flags of a field: those of its type and kind, and those that are only shown.
const KIND_FLAGS: u16 = 0x011F;
const SHOWN_ONLY: (usize, usize) = (0x108, 0x100);

/// The size of the record with more about a field, and of the format at its end.
const EXTENSION: usize = 76;
const FORMAT: usize = 32;
/// More about a field: only the date, in the format of the user.
const TIME_FORMAT: [u8; 36] = [
    8, 0x80, 2, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, b' ', b'/', b'/', b':',
];

fn same_field(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn known<T: Copy>(list: &[(&str, T)], name: &str) -> Option<T> {
    list.iter().find(|e| e.0 == name).map(|e| e.1)
}

fn name_of<T: PartialEq>(list: &[(&'static str, T)], value: &T) -> &'static str {
    list.iter().find(|e| e.1 == *value).map_or("", |e| e.0)
}

/// Change the lines with text and fields of forms, subforms and pages, given by
/// their note IDs.
///
/// A new line has the paragraph style, font and color of the one before it. So
/// it is hidden with it, if the style has a formula for that. A changed line keeps
/// its look. Fields that get another name keep it in all other places, such as
/// formulas and views. The signature is removed, and compiled LotusScript if a
/// field with LotusScript is removed.
///
/// Returns an error, and never a partial result, if a new line is in a hotspot
/// or a formula cannot be compiled. Only ODS 55 can be written.
pub fn change_forms(
    db: &Database,
    forms: &[(u32, FormChanges)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "form")?;
    shared_fields::check_shared(db, forms)?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let forms = forms.iter().filter(|f| !f.1.is_empty());
    for (n, (id, changes)) in forms.enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "form")?;
        let source = db.design_source(&note);
        let source = source.ok_or_else(|| refuse("form", "is no design element"))?;
        let title = &source.title;
        let names = db.bucket_descriptor_block()?;
        let items = db.note_items(&note);
        let name_of = |i: &NoteItem<'_>| names.as_ref().and_then(|n| n.name(i.name_id));
        let named = |i: &NoteItem<'_>, wanted: &str| {
            name_of(i).is_some_and(|n| n.eq_ignore_ascii_case(wanted))
        };
        let bodies = items.iter().enumerate().filter(|i| named(i.1, "$Body"));
        let bodies: Vec<(usize, &[u8])> = bodies.map(|(i, item)| (i, item.data())).collect();
        let body = Body::read(title, &bodies)?;
        let mut faces = Faces::read(&body, items.iter().find(|i| named(i, FONTS)));
        for font in changes.fonts() {
            faces.number(title, &font)?;
        }
        let new_parts = NewParts {
            title,
            locale,
            changed,
            faces: &faces,
            moved: BTreeMap::new(),
        };
        let mut plan = Plan::new(title, &body);
        plan.find_pieces(&source);
        change_fields(&mut plan, title, changes, locale, changed)?;
        for change in &changes.buttons {
            plan.change_button(change, &new_parts)?;
        }
        for change in &changes.images {
            plan.change_image(change, &mut |f| faces.face(f))?;
        }
        for change in &changes.embedded {
            plan.change_embedded(change, &mut |f| faces.face(f), locale, changed)?;
        }
        for change in &changes.hotspots {
            plan.change_hotspot(change, &new_parts)?;
        }
        for change in &changes.sections {
            plan.change_section(change, &new_parts)?;
        }
        for (old, new) in &changes.renamed_pieces {
            plan.rename_piece(old, new)?;
        }
        body.change_lines(&mut plan, &source, changes, new_parts)?;
        let mut new_bodies = plan.finish(&bodies);
        put_texts_before_controls(title, &mut new_bodies)?;
        let new_bodies = place_header(title, new_bodies, changes.header)?;

        // The last one first, so that the numbers still fit.
        let mut new: BTreeMap<usize, Vec<Vec<u8>>> = BTreeMap::new();
        for ((item, old), (_, data)) in bodies.iter().zip(&new_bodies) {
            if data.is_empty() {
                return Err(refuse(
                    title,
                    "this change is not possible in Notes data of this form",
                ));
            }
            if old != data {
                // It is split if it is too long for one item.
                new.insert(*item, rich_text(title, data, &[])?);
            }
        }
        let new_bodies: Vec<_> = new_bodies.iter().map(|(i, d)| (*i, &d[..])).collect();
        let new_body = Body::read(title, &new_bodies)?;
        let mut record = Record::read(db, &note, title)?;
        let mut list = None;
        let mut is_list = false;
        if let Some(item) = items.iter().find(|i| named(i, "$Fields")) {
            let kind = names.as_ref();
            let kind = kind.map_or(FieldKind::Unknown, |n| n.field_kind(item.name_id));
            let listed = match item.effective_kind(kind) {
                FieldKind::TextList => {
                    is_list = true;
                    Some(list_of(item.data()))
                }
                FieldKind::Text => Some(vec![decode_lmbcs(item.data())]),
                _ => None,
            };
            if let Some(listed) = listed {
                let order = body.list_order(&listed);
                let name = name_of(item).unwrap_or("$Fields").to_owned();
                list = new_body
                    .new_list(title, listed, order, changes)?
                    .map(|l| (name, l));
            }
        }
        record.count_version(changed);
        for (item, parts) in new.into_iter().rev() {
            record.replace_at(item, title, parts)?;
        }
        // Now the numbers of the items no longer matter.
        let old_bodies: Vec<&[u8]> = bodies.iter().map(|b| b.1).collect();
        let new_parts: Vec<&[u8]> = new_bodies.iter().map(|b| b.1).collect();
        let sizes = (header_size(db, &old_bodies), header_size(db, &new_parts));
        let stored = items.iter().find(|i| named(i, HEADER_SIZE));
        match stored.map(|item| name_of(item).unwrap_or(HEADER_SIZE)) {
            Some(name) if sizes.1 == 0 && sizes.0 != 0 => {
                record.take_items(&[name]);
            }
            Some(name) if sizes.0 != sizes.1 => {
                record.replace_data(name, |data| {
                    let size = f64::from_le_bytes(data.try_into().ok()?);
                    let new = size + sizes.1 as f64 - sizes.0 as f64;
                    Some(new.max(0.0).to_le_bytes().to_vec())
                })?;
            }
            None if sizes.1 > 0 => {
                let size = (sizes.1 as f64).to_le_bytes().to_vec();
                let sequence = record.sequence_number();
                let item = (HEADER_SIZE, TYPE_NUMBER, 0, size);
                add_own_items(&mut image, &mut record, &[item], sequence)?;
            }
            _ => {}
        }
        faces.store(&mut record, &mut image, title)?;
        if let Some((name, list)) = list {
            let texts: Vec<&str> = list.iter().map(String::as_str).collect();
            let new = encode_value(&name, FieldValue::TextList(&texts))?;
            let at = record.position(&name);
            match at.filter(|_| is_list) {
                Some(at) => record.replace_at(at, title, new.values)?,
                None => {
                    // A single name can be stored as text.
                    let number = image.all_name_numbers(&[(&name, new.kind)])?;
                    let old = items.iter().find(|i| named(i, &name));
                    let flags = old.map_or(0, |i| i.type_flags & ITEM_SIGN);
                    record.take_items(&[&name]);
                    record.add_value(&name, number[0].0, number[0].1, new)?;
                    record.add_flags_to_last(flags);
                    record.move_last_to(at);
                }
            }
        }
        let mut without = vec!["$Signature".to_owned()];
        without.extend(marks(&items, &name_of, changes));
        let scripts = renamed_scripts(&items, &name_of, changes);
        let has_renamed = !scripts.is_empty();
        rename_scripts(&mut image, &mut record, scripts)?;
        let scripts = changes.removed_fields.iter().map(|f| format!("field {f}"));
        let scripts: Vec<String> = scripts.collect();
        let codes = source.codes.iter().enumerate();
        let codes = codes
            .filter(|(_, c)| c.language == CodeLanguage::LotusScript && scripts.contains(&c.place));
        let codes: Vec<(usize, String)> = codes.map(|(i, _)| (i, String::new())).collect();
        for (i, _) in &codes {
            let item = source.codes[*i].location.and_then(|l| items.get(l.item));
            // Others are in the body, with the records of the field.
            let name = item
                .and_then(name_of)
                .filter(|n| !n.eq_ignore_ascii_case("$Body"));
            without.extend(name.map(str::to_owned));
        }
        // Notes compiles all scripts of an element, or none.
        without.extend(match changes.adds_script() || has_renamed {
            true => compiled_items(db, &note)?,
            false => compiled_scripts(db, &note, &source, &codes)?,
        });
        let without: Vec<&str> = without.iter().map(String::as_str).collect();
        record.take_items(&without);
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// Put an empty text in front of fields with a control that would be the first thing in
/// their paragraph, as Notes and Designer always do. In a cell of a table, Notes does not
/// open the form without it.
fn put_texts_before_controls(title: &str, bodies: &mut [(usize, Vec<u8>)]) -> Result<()> {
    let mut is_first = false;
    for (_, data) in bodies {
        let mut places = Vec::new();
        let records = walk_cd(data).records;
        for (i, record) in records.iter().enumerate() {
            let is_control =
                record.signature == BEGIN && record.body.ends_with(&CONTROL.to_le_bytes());
            if is_control && is_first {
                let mut behind = records[i..].iter();
                let font = behind.find(|r| r.signature == FIELD);
                let font = font.and_then(|f| f.body.get(FIELD_FONT)).unwrap_or(&[0; 4]);
                let start = record.bytes.as_ptr() as usize - data.as_ptr() as usize;
                places.push((start, long(title, TEXT, font)?));
            }
            // Formulas and the border of the paragraph can be between its style and the field.
            let is_own = plan::DEFINITIONS.contains(&record.signature)
                || record.signature == PARAGRAPH_BORDER;
            is_first = [PARAGRAPH, STYLE].contains(&record.signature) || is_first && is_own;
        }
        for (start, text) in places.into_iter().rev() {
            data.splice(start..start, text);
        }
    }
    Ok(())
}

/// Designer stores an item for each stored field, with its name and type but no
/// value. Those of fields that are gone or have another type are not needed.
fn marks<'n>(
    items: &[NoteItem<'_>],
    name_of: &dyn Fn(&NoteItem<'_>) -> Option<&'n str>,
    changes: &FormChanges,
) -> Vec<String> {
    let kinds = changes.fields.iter();
    let kinds = kinds.filter(|f| f.kind.is_some_and(|(old, new)| old.0 != new.0));
    let gone = changes.removed_fields.iter();
    let gone = gone.chain(changes.renamed.iter().map(|r| &r.0));
    let gone = gone.chain(kinds.map(|f| &f.name));
    let is_mark = |i: &&NoteItem<'_>| {
        i.type_flags & ITEM_PLACEHOLDER != 0 && i.data().is_empty()
            || i.type_flags & ITEM_SUMMARY == 0 && i.data().len() == 8
    };
    let mut found: Vec<String> = Vec::new();
    for field in gone {
        // Their case can be another one.
        let named = |i: &&NoteItem<'_>| name_of(i).is_some_and(|n| same_field(n, field));
        let same = items.iter().filter(named);
        if same.clone().all(|i| is_mark(&i)) {
            found.extend(same.filter_map(name_of).map(str::to_owned));
        }
    }
    found
}

/// The items with LotusScript of fields that get another name, with their new names.
fn renamed_scripts<'n>(
    items: &[NoteItem<'_>],
    name_of: &dyn Fn(&NoteItem<'_>) -> Option<&'n str>,
    changes: &FormChanges,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for name in items.iter().filter_map(name_of) {
        let Some(field) = name.strip_prefix(FIELD_SCRIPT) else {
            continue;
        };
        // Their case can be another one.
        let renamed = changes.renamed.iter();
        let renamed = { renamed }.find(|(old, _)| same_field(old, field));
        if let Some((_, new)) = renamed {
            out.insert(name.to_owned(), format!("{FIELD_SCRIPT}{new}"));
        }
    }
    out
}

fn rename_scripts(
    image: &mut Image<'_>,
    record: &mut Record,
    scripts: BTreeMap<String, String>,
) -> Result<()> {
    // Scripts of fields that were deleted can still be there.
    for new in scripts.values().filter(|n| !scripts.contains_key(*n)) {
        record.take_items(&[new]);
    }
    let names: Vec<(&str, FieldKind)> = (scripts.values())
        .map(|new| (&new[..], FieldKind::Text))
        .collect();
    let numbers = image.all_name_numbers(&names)?;
    let renames = scripts.into_keys().zip(numbers).collect();
    record.rename_items(&renames, TYPE_TEXT);
    Ok(())
}

/// Give the fields that stay their new properties.
fn change_fields(
    plan: &mut Plan<'_, '_>,
    title: &str,
    changes: &FormChanges,
    locale: &Locale,
    changed: Timedate,
) -> Result<()> {
    let mut names: Vec<&String> = changes.renamed.iter().map(|r| &r.0).collect();
    names.extend(changes.fields.iter().map(|f| &f.name));
    names.extend(changes.formulas.iter().map(|f| &f.0));
    names.extend(changes.removed_formulas.iter().map(|f| &f.0));
    names.sort();
    names.dedup();
    for name in names {
        plan.change_field(name, |field| {
            for (_, event) in changes.removed_formulas.iter().filter(|f| f.0 == *name) {
                field.set_formula(*event, Vec::new());
            }
            for (_, event, text) in changes.formulas.iter().filter(|f| f.0 == *name) {
                if field.has_formula(*event) {
                    let event = name_of(&FORMULAS, event);
                    let detail = format!("field {name}: its {event} is there, but not readable");
                    return Err(refuse(title, detail));
                }
                field.set_formula(*event, compile(title, name, *event, text, locale, changed)?);
            }
            if let Some(change) = changes.fields.iter().find(|f| f.name == *name) {
                let changed = change_look(&mut field.look, change);
                changed.map_err(|e| refuse(title, format!("field {name}: {e}")))?;
                if change.kind.is_some_and(|(old, new)| {
                    old.0 == FieldType::Choices && new.0 != FieldType::Choices
                }) {
                    field.set_choices(Vec::new());
                }
                if let Some(text) = &change.description {
                    field.set_description(match text.is_empty() {
                        true => Vec::new(),
                        false => encode_text(title, text)?,
                    });
                }
                let mut formulas = changes.formulas.iter();
                let is_calculated = formulas.any(|f| f.0 == *name && f.1 == FieldFormula::Choices);
                match &change.choices {
                    Some(choices) if !choices.is_empty() => {
                        field.set_choices(choices_list(title, choices)?);
                    }
                    Some(_) if !is_calculated => field.set_choices(Vec::new()),
                    _ => {}
                }
            }
            if let Some((_, new)) = changes.renamed.iter().find(|r| r.0 == *name) {
                field.set_name(encode_text(title, new)?);
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn choices_list(title: &str, choices: &[String]) -> Result<Vec<u8>> {
    let list: Vec<&str> = choices.iter().map(String::as_str).collect();
    let list = encode_value(title, FieldValue::TextList(&list))?;
    let mut list = list.values.concat();
    list.resize(list.len().next_multiple_of(2), 0);
    Ok(list)
}

/// Give a field that stays its new type and properties.
fn change_look(look: &mut FieldLook, change: &FieldChange) -> std::result::Result<(), String> {
    if let Some((old, new)) = change.kind {
        set_kind(look, old, new)?;
    }
    look.set_all(&change.look)
}

/// Change the type or the kind. What the user has set for the old one, and what still
/// makes sense, stays.
fn set_kind(
    look: &mut FieldLook,
    old: (FieldType, FieldEditing),
    new: (FieldType, FieldEditing),
) -> std::result::Result<(), String> {
    if old.0 != new.0 {
        let lengths = [41, 72, 74].map(|at| look.format.get(at..at + 2));
        if look.format.len() < EXTENSION || lengths.iter().any(|l| *l != Some(&[0, 0])) {
            return Err("its type can only be changed in Designer, as it has more formulas".into());
        }
    }
    let is_multiple = look.is_multiple();
    if old.0 != new.0 && old.0 == FieldType::Choices {
        look.forget_choices();
    }
    let word = |at: usize| u16_of(&look.head, at) as u16;
    let (flags, kind, separators) = (word(0), word(2), word(4));
    let (_, _, old_default) = field_head(old.0, old.1);
    let (new_flags, new_kind, new_default) = field_head(new.0, new.1);
    // Notes marks authors in this way if they have several values.
    let is_marked = old.0 == new.0 && new.0 == FieldType::Authors;
    let marks = if is_marked { flags & 1 } else { 0 };
    let flags = flags & !KIND_FLAGS | new_flags | marks;
    let new_kind = if old.0 == new.0 { kind } else { new_kind };
    let separators = match separators == old_default || new.0 == FieldType::RichText {
        true => new_default,
        false => separators,
    };
    for (at, value) in [(0, flags), (2, new_kind), (4, separators)] {
        look.head[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    if old.0 != new.0 {
        look.set_special_type(name_of(&TYPES, &new.0));
        // The format of numbers and dates, and the width in characters, which is set
        // again with the other properties.
        look.head[6..14].fill(0);
        look.format = usual_format(new.0);
        if is_multiple && !look.is_multiple() {
            // Not all can have several values.
            let _ = look.set_multiple(true);
        }
    }
    Ok(())
}

fn list_of(data: &[u8]) -> Vec<String> {
    let count = data.get(..2).map_or(0, |d| u16_of(d, 0));
    let sizes = data.get(2..2 + 2 * count).unwrap_or_default();
    let mut at = 2 + 2 * count;
    let texts = sizes.chunks_exact(2).map(|size| {
        let text = data.get(at..at + u16_of(size, 0)).unwrap_or_default();
        at += u16_of(size, 0);
        decode_lmbcs(text)
    });
    texts.collect()
}

/// The flags of a cell that belongs to a merged one, whose contents are in another cell.
const COVERED: u8 = 4 | 8;

struct Part<'a> {
    item: usize,
    start: usize,
    signature: u16,
    bytes: &'a [u8],
    body: &'a [u8],
    /// The record with the byte that fills it up.
    raw: &'a [u8],
    /// Whether it is outside of tables and hotspots. It can be in a section.
    is_outside: bool,
}

/// How the text or the fields of a paragraph look.
#[derive(Clone)]
struct Look {
    font: [u8; 4],
    /// Records with other colors.
    colors: Vec<u8>,
}

fn has_font(part: &Part<'_>) -> bool {
    match part.signature {
        TEXT => part.body.len() > 4,
        FIELD => part.body.len() >= FIELD_PARTS,
        _ => false,
    }
}

struct Body<'a> {
    parts: Vec<Part<'a>>,
}

/// Whether a new line is that with the beginning or end of a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Begin,
    End,
}

impl Mark {
    fn of(line: &NewLine) -> Self {
        match &line.parts[..] {
            [LinePart::Piece(piece)] if piece.kind == PieceKind::SectionBegin => Self::Begin,
            [LinePart::Piece(piece)] if piece.kind == PieceKind::SectionEnd => Self::End,
            [LinePart::Present(name)] if sections::name_of(name).is_some() => Self::Begin,
            [LinePart::Present(name)] if sections::ended(name).is_some() => Self::End,
            _ => Self::None,
        }
    }
}

const NO_PLACE: &str = "everything is in a table or a hotspot";

/// A record with a length of 8 bits.
fn short(signature: u16, body: &[u8]) -> Vec<u8> {
    [&[signature as u8, body.len() as u8 + 2], body].concat()
}

/// A record with a length of 16 bits, filled up to an even one.
fn long(title: &str, signature: u16, body: &[u8]) -> Result<Vec<u8>> {
    let len = u16::try_from(body.len() + 4).map_err(|_| refuse(title, "a line is too long"))?;
    let mut out = [&signature.to_le_bytes(), &len.to_le_bytes(), body].concat();
    out.resize(out.len().next_multiple_of(2), 0);
    Ok(out)
}

/// Around a record with more about it.
fn enclosed(signature: u16, records: &[&[u8]]) -> Vec<u8> {
    let [low, high] = signature.to_le_bytes();
    let of = [0, 0, low, high];
    [&short(BEGIN, &of)[..], &records.concat(), &short(END, &of)].concat()
}

impl<'a> Body<'a> {
    fn read(title: &str, items: &[(usize, &'a [u8])]) -> Result<Self> {
        let mut nesting = CdNesting::default();
        let mut parts = Vec::new();
        for (item, data) in items {
            let walk = walk_cd(data);
            if walk.unread > 0 {
                return Err(refuse(title, "has contents that are not readable"));
            }
            for record in &walk.records {
                nesting.read(record);
                let start = record.bytes.as_ptr() as usize - data.as_ptr() as usize;
                let end = (start + record.bytes.len()).next_multiple_of(2);
                parts.push(Part {
                    item: *item,
                    start,
                    raw: &data[start..end.min(data.len())],
                    signature: record.signature,
                    bytes: record.bytes,
                    body: record.body,
                    is_outside: nesting.is_outside_or_in_section(),
                });
            }
        }
        Ok(Self { parts })
    }

    /// Change, remove and add lines, in this order.
    fn change_lines(
        &self,
        plan: &mut Plan<'_, 'a>,
        source: &DesignSource,
        changes: &FormChanges,
        mut new_parts: NewParts<'_>,
    ) -> Result<()> {
        for name in plan.moved(source, changes)? {
            plan.check_access(&name)?;
            let records = plan.take(&name)?;
            new_parts.moved.insert(name, records);
        }
        for name in changes
            .removed_fields
            .iter()
            .chain(&changes.removed_buttons)
            .chain(&changes.removed_pieces)
        {
            plan.take(name)?;
        }
        for (line, parts) in &changes.edited_lines {
            plan.edit_line(source, *line, parts, &mut |at, part| {
                let (label, field) = self.looks_in_line(at);
                new_parts.records(part, &label, &field)
            })?;
        }
        for line in &changes.removed_lines {
            plan.remove_line(source, *line)?;
        }
        plan.write_texts()?;
        plan.remove_paragraphs(source, &changes.removed_lines);
        self.new_lines(plan, source, &changes.lines, &new_parts)
    }

    fn new_lines(
        &self,
        plan: &mut Plan<'_, 'a>,
        source: &DesignSource,
        lines: &[NewLine],
        new_parts: &NewParts<'_>,
    ) -> Result<()> {
        let title = &source.title;
        let total = source.text.lines().count();
        for (i, first) in lines.iter().enumerate() {
            let after = first.after;
            if i > 0 && lines[i - 1].after == after {
                continue;
            }
            let texts = || source.text.lines().map(str::trim_end);
            let fail = |detail: &str| {
                let place = match after.checked_sub(1).and_then(|n| texts().nth(n)) {
                    Some(line) => format!("after the line '{line}'"),
                    None => "at the beginning".to_owned(),
                };
                refuse(title, format!("no line can be added {place}: {detail}"))
            };
            // Lines that only have spaces can follow the last one.
            let fits = |lines: usize| lines == after || after == total && lines > total;
            let mut places = source.places.iter().filter(|p| fits(p.lines));
            // Behind the header area if it ends here: it is moved later if they belong to it.
            let is_at_header = source.header_lines == Some(after);
            let header_end = self.parts.iter().find(|p| p.signature == HEADER_FINISH);
            let header_end = header_end.filter(|_| is_at_header);
            let is_behind = |p: &&TextPlace| {
                header_end.map_or(true, |end| (p.item, p.start) > (end.item, end.start))
            };
            let place = places.clone().find(is_behind).or_else(|| places.next());
            let place = place.ok_or_else(|| fail("the place is in a hotspot or a paragraph"))?;
            let is_before = |p: &Part<'_>| (p.item, p.start) < (place.item, place.start);
            let at = self.parts.partition_point(is_before);
            let (before, behind) = self.parts.split_at(at);
            let is_style = |p: &&Part<'_>| p.is_outside && p.signature == STYLE;
            let cell = self.cell_of(at);
            let flags = cell.and_then(|c| self.parts[c].body.get(9));
            if flags.is_some_and(|f| f & COVERED != 0) {
                return Err(fail(
                    "this cell belongs to a merged one, whose contents are in its last cell",
                ));
            }
            let (label, field) = match cell {
                Some(cell) => self.looks_in_cell(cell, at),
                None => self.looks(at),
            };
            // The style that a new paragraph gets.
            let style = match cell {
                Some(cell) => {
                    let own = self.in_cell(cell, at).into_iter();
                    let style = { own }.rfind(|i| self.parts[*i].signature == STYLE);
                    let style = style.ok_or_else(|| fail("the cell has no paragraph"))?;
                    Some(&self.parts[style])
                }
                None => before.iter().rfind(is_style),
            };

            let first = behind.iter().find(is_style);
            let table_place = style
                .or(first)
                .map(|s| TablePlace::new(self, s.bytes, cell));
            let mut contents = Vec::new();
            for line in lines.iter().filter(|l| l.after == after) {
                let mut content = Vec::new();
                for part in &line.parts {
                    let mut records = |part: &LinePart| new_parts.records(part, &label, &field);
                    content.extend(match (part, &table_place) {
                        (LinePart::Table(table), Some(place)) => {
                            table.records(title, place, &mut records)?
                        }
                        (LinePart::Table(_), None) => return Err(fail(NO_PLACE)),
                        (part, _) => records(part)?,
                    });
                }
                contents.push((content, Mark::of(line)));
            }
            let paragraph = short(PARAGRAPH, &[]);
            // Something has to follow a table.
            let is_table = |l: &NewLine| matches!(l.parts[..], [LinePart::Table(_)]);
            let mut own = lines.iter().filter(|l| l.after == after);
            let next = behind.first().map(|p| p.signature);
            if own.next_back().is_some_and(is_table) && next != Some(PARAGRAPH) {
                contents.push((Vec::new(), Mark::None));
            }
            let empty = long(title, TEXT, &label.font)?;
            for (content, mark) in &mut contents {
                // As in Notes, it is between two empty texts.
                if *mark == Mark::Begin {
                    *content = [&empty[..], content, &empty].concat();
                } else if *mark == Mark::End {
                    content.extend(&empty);
                }
            }
            match style {
                Some(style) => {
                    for (content, mark) in &contents {
                        let is_same = *mark == Mark::End
                            && !sections::needs_paragraph(&plan.last_paragraph(at));
                        match is_same {
                            true => plan.insert(at, content),
                            false => {
                                let more = if *mark == Mark::End { &empty[..] } else { &[] };
                                let new = [&paragraph[..], style.bytes, more, content];
                                plan.insert(at, &new.concat());
                            }
                        }
                    }
                }
                None => {
                    // The first paragraph has the definitions of the styles in front of its own.
                    let number = behind.iter().position(|p| is_style(&p));
                    let number = number.ok_or_else(|| fail(NO_PLACE))?;
                    let style = behind[number].bytes;
                    // The end of a section belongs to the paragraph in front of it.
                    let mut joined: Vec<Vec<u8>> = Vec::new();
                    for (content, mark) in contents {
                        let last = joined.last_mut().filter(|_| mark == Mark::End);
                        let Some(last) = last else {
                            if mark == Mark::End {
                                let detail = "the end of a section needs something in front";
                                return Err(fail(detail));
                            }
                            joined.push(content);
                            continue;
                        };
                        let records = walk_cd(last).records;
                        let own: Vec<u16> = records.iter().map(|r| r.signature).collect();
                        match sections::needs_paragraph(&own) {
                            true => joined.push([empty.clone(), content].concat()),
                            false => last.extend(content),
                        }
                    }
                    for content in &joined {
                        plan.insert(
                            at + number,
                            &match plan.is_removed(at + number) {
                                true => [&paragraph[..], style, content].concat(),
                                false => [style, content, &paragraph].concat(),
                            },
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// The record of the cell that a place is in.
    fn cell_of(&self, at: usize) -> Option<usize> {
        let mut depth = 0;
        for (i, part) in self.parts[..at].iter().enumerate().rev() {
            match part.signature {
                s if tables::TABLE_ENDS.contains(&s) => depth += 1,
                s if tables::TABLES.contains(&s) => depth = usize::checked_sub(depth, 1)?,
                s if plan::CELLS.contains(&s) && depth == 0 => return Some(i),
                _ => {}
            }
        }
        None
    }

    /// The records of a cell up to a place, without those of tables in it.
    fn in_cell(&self, cell: usize, end: usize) -> Vec<usize> {
        let mut depth = 0;
        let mut out = Vec::new();
        for (i, part) in self.parts[..end].iter().enumerate().skip(cell + 1) {
            match part.signature {
                s if tables::TABLES.contains(&s) => depth += 1,
                s if tables::TABLE_ENDS.contains(&s) => depth -= 1,
                _ if depth == 0 => out.push(i),
                _ => {}
            }
        }
        out
    }

    /// The same as `looks` for a place in a cell.
    fn looks_in_cell(&self, cell: usize, at: usize) -> (Look, Look) {
        let own = self.in_cell(cell, at);
        let find = |signature: u16| {
            let has =
                |i: &&usize| self.parts[**i].signature == signature && has_font(&self.parts[**i]);
            let last = own.iter().rposition(|i| has(&i))?;
            // The first one of its paragraph.
            let is_paragraph = |i: &usize| self.parts[*i].signature == PARAGRAPH;
            let start = own[..last].iter().rposition(is_paragraph).unwrap_or(0);
            self.look_of(*own[start..].iter().find(has)?)
        };
        let (label, field) = (find(TEXT), find(FIELD));
        let other = self.looks(at);
        (
            label.clone().or(field.clone()).unwrap_or(other.0),
            field.or(label).unwrap_or(other.1),
        )
    }

    /// How new texts and fields look at a place.
    fn looks(&self, at: usize) -> (Look, Look) {
        let label = self.look(at, TEXT);
        let field = self.look(at, FIELD);
        let default = Look {
            font: [1, 0, 0, 10],
            colors: Vec::new(),
        };
        let label = label.or(field.clone()).unwrap_or(default);
        let field = field.unwrap_or(label.clone());
        (label, field)
    }

    /// The same for a paragraph that is there, also in a table.
    fn looks_in_line(&self, at: usize) -> (Look, Look) {
        let is_paragraph = |p: &Part<'_>| p.signature == PARAGRAPH;
        let start = self.parts[..at].iter().rposition(is_paragraph);
        let start = start.unwrap_or(0);
        let rest = self.parts[at..].iter().position(is_paragraph);
        let end = rest.map_or(self.parts.len(), |n| at + n);
        let find = |signature: u16| {
            let mut parts = self.parts[start..end].iter();
            let found = parts.position(|p| p.signature == signature && has_font(p))?;
            self.look_of(start + found)
        };
        let (label, field) = (find(TEXT), find(FIELD));
        let other = self.looks(at);
        (
            label.clone().or(field.clone()).unwrap_or(other.0),
            field.or(label).unwrap_or(other.1),
        )
    }

    /// How the text or fields look in the paragraph before this place, or else in
    /// the nearest one that has some, those before the place first.
    fn look(&self, at: usize, signature: u16) -> Option<Look> {
        let is_paragraph = |p: &Part<'_>| p.is_outside && p.signature == PARAGRAPH;
        let has = |p: &Part<'_>| p.is_outside && p.signature == signature && has_font(p);
        let found = self.parts[..at].iter().rposition(has).map(|last| {
            // The first one of its paragraph.
            let start = self.parts[..last].iter().rposition(is_paragraph);
            let start = start.unwrap_or(0);
            start + self.parts[start..].iter().position(has).unwrap_or(0)
        });
        let after = || Some(at + self.parts[at..].iter().position(has)?);
        self.look_of(found.or_else(after)?)
    }

    /// How a text or field looks.
    fn look_of(&self, found: usize) -> Option<Look> {
        let body = self.parts[found].body;
        let font = match self.parts[found].signature {
            TEXT => &body[..4],
            _ => &body[14..18],
        };
        let colors = self.parts[found + 1..].iter();
        let colors = colors.take_while(|p| p.signature != END && p.signature != PARAGRAPH);
        let is_enclosed = self.parts[..found]
            .iter()
            .rfind(|p| [BEGIN, END, PARAGRAPH].contains(&p.signature))
            .is_some_and(|p| p.signature == BEGIN);
        let colors = colors.filter(|p| is_enclosed && p.signature == COLOR);
        // The second one of a field is the background of its control.
        let colors = colors.take(match self.parts[found].signature {
            FIELD => 1,
            _ => usize::MAX,
        });
        Some(Look {
            font: font.try_into().ok()?,
            colors: colors.flat_map(|p| p.bytes.iter().copied()).collect(),
        })
    }

    /// The list of the names of the fields without the removed ones and with the
    /// new ones, if it is another one.
    ///
    /// Designer lists the fields that are stored, the last one of the form first.
    /// The import of DXL lists all in the order of the form.
    ///
    /// The form has the new fields already.
    fn new_list(
        &self,
        title: &str,
        listed: Vec<String>,
        order: ListOrder,
        changes: &FormChanges,
    ) -> Result<Option<Vec<String>>> {
        let renamed = |name: &str| {
            let new = changes.renamed.iter().find(|r| r.0 == name);
            new.map_or(name, |r| &r.1).to_owned()
        };
        let mut new: Vec<String> = Vec::new();
        // Those that move are listed again, at their new place.
        let mut again: Vec<String> = Vec::new();
        let fields = self.fields();
        // A button can have the name of a field in a subform.
        let is_field = |name: &String| {
            let new = renamed(name);
            listed.contains(name) && fields.iter().any(|f| f.0 == new)
        };
        for part in changes.parts() {
            match part {
                // Notes does not list them.
                LinePart::Field(field) if field.is_shared => {}
                LinePart::Field(field) => new.push(field.name.clone()),
                LinePart::Present(name) if is_field(name) => again.push(renamed(name)),
                _ => {}
            }
        }
        // Another kind can be stored now, or no longer.
        let kinds = changes.fields.iter().filter(|f| f.kind.is_some());
        again.extend(kinds.map(|f| renamed(&f.name)));
        let old = listed
            .iter()
            .filter(|l| !changes.removed_fields.contains(l));
        let mut list: Vec<String> = old.map(|l| renamed(l)).collect();
        for (at, name) in list.iter().enumerate() {
            let is_twice = |other: &String| same_field(name, other);
            if new.iter().any(is_twice) || list[..at].iter().any(is_twice) {
                let detail = format!("the form has a field {name} already, in a subform");
                return Err(refuse(title, detail));
            }
        }
        list.retain(|name| !again.contains(name));
        new.extend(again);
        for (i, (name, is_shown_only)) in fields.iter().enumerate() {
            if !new.contains(name) || *is_shown_only && order.without_shown {
                continue;
            }
            let place = |name: &str| list.iter().position(|l| l == name);
            let before = fields[..i].iter().rev().find_map(|f| place(&f.0));
            let at = match (before, order.is_reversed) {
                (Some(before), true) => before,
                (Some(before), false) => before + 1,
                (None, true) => list.len(),
                (None, false) => 0,
            };
            list.insert(at, name.clone());
        }
        Ok((list != listed).then_some(list))
    }

    /// The names of the fields, and whether they are only shown.
    fn fields(&self) -> Vec<(String, bool)> {
        let fields = self.parts.iter().filter(|p| p.signature == FIELD);
        let fields = fields.filter_map(|p| {
            let is_shown_only = u16_of(p.body, 0) & SHOWN_ONLY.0 == SHOWN_ONLY.1;
            Some((field_name(p.body)?, is_shown_only))
        });
        fields.collect()
    }

    fn list_order(&self, listed: &[String]) -> ListOrder {
        let fields = self.fields();
        let place = |name: &str| listed.iter().position(|l| l == name);
        let places = fields.iter().filter_map(|f| place(&f.0));
        let places: Vec<usize> = places.collect();
        let is_reversed = places.first() > places.last();
        let is_omitted = |f: &(String, bool)| f.1 && place(&f.0).is_none();
        ListOrder {
            is_reversed,
            without_shown: is_reversed || fields.iter().any(is_omitted),
        }
    }
}

/// How the fields of a form are listed.
#[derive(Clone, Copy)]
struct ListOrder {
    is_reversed: bool,
    /// Without those that are only shown.
    without_shown: bool,
}

pub(crate) fn field_name(body: &[u8]) -> Option<String> {
    let sizes = body.get(..FIELD_PARTS)?;
    let start: usize = FIELD_SIZES[..3].iter().map(|s| u16_of(sizes, *s)).sum();
    let start = FIELD_PARTS + start;
    Some(decode_lmbcs(
        body.get(start..start + u16_of(sizes, NAME_SIZE))?,
    ))
}

fn put_size(title: &str, body: &mut [u8], number: usize, size: usize) -> Result<()> {
    let size = u16::try_from(size).map_err(|_| refuse(title, "a formula is too long"))?;
    body[FIELD_SIZES[number]..][..2].copy_from_slice(&size.to_le_bytes());
    Ok(())
}

pub(crate) fn compile_text(
    text: &str,
    locale: &Locale,
    changed: Timedate,
) -> std::result::Result<Vec<u8>, String> {
    let formula = Formula::parse(text, locale).map_err(|e| e.to_string())?;
    formula.compile(locale, changed).map_err(|e| e.to_string())
}

fn compile(
    title: &str,
    name: &str,
    event: FieldFormula,
    text: &str,
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    let formula = compile_text(text, locale, changed);
    let event_name = name_of(&FORMULAS, &event);
    let formula =
        formula.map_err(|e| refuse(title, format!("field {name}, {event_name} (formula): {e}")))?;
    // A list would have the number of its texts here.
    let start = if event == FieldFormula::Choices {
        &[0, 0][..]
    } else {
        &[]
    };
    Ok([start, &formula].concat())
}

/// What is needed to make records.
struct NewParts<'c> {
    title: &'c str,
    locale: &'c Locale,
    changed: Timedate,
    /// They have the fonts of all changes already.
    faces: &'c Faces,
    /// The records of fields and buttons that move.
    moved: BTreeMap<String, Vec<u8>>,
}

impl NewParts<'_> {
    /// The records of a piece of a line.
    fn records(&self, part: &LinePart, label: &Look, field: &Look) -> Result<Vec<u8>> {
        let (title, locale, changed) = (self.title, self.locale, self.changed);
        let unknown = || refuse(title, "a line has an unknown part");
        Ok(match part {
            LinePart::Text(text) => {
                let body = [&label.font[..], &encode_text(title, text)?].concat();
                let text = long(title, TEXT, &body)?;
                match label.colors.is_empty() {
                    true => text,
                    false => enclosed(TEXT, &[&text, &label.colors]),
                }
            }
            LinePart::Field(new) => {
                let mut look = match new.is_shared {
                    true => shared_fields::reference(),
                    false => new_look(new.data_type, new.editing),
                };
                look.head[FIELD_FONT].copy_from_slice(&field.font);
                let colors = walk_cd(&field.colors).records;
                look.colors = colors.iter().map(|c| c.body.to_vec()).collect();
                let set = look.set_all(&new.look);
                set.map_err(|e| refuse(title, format!("field {}: {e}", new.name)))?;
                let parts = new_parts(title, new, locale, changed)?;
                let record = plan::FieldRecord::new(look, parts);
                record.enclosed(title)?
            }
            LinePart::Button(new) => {
                new.records(title, &mut |f| self.faces.face(f), locale, changed)?
            }
            LinePart::Piece(new) => {
                new.records(title, label, &mut |f| self.faces.face(f), locale, changed)?
            }
            LinePart::Rule(text) => images::rule(title, text)?,
            LinePart::Present(name) => self.moved.get(name).ok_or_else(unknown)?.clone(),
            LinePart::Table(_) | LinePart::Other(_) => return Err(unknown()),
        })
    }
}

/// The flags, the type and the separators of a field, as Notes sets them.
fn field_head(data_type: FieldType, editing: FieldEditing) -> (u16, u16, u16) {
    use FieldEditing::*;
    use FieldType::*;
    let is_rich = data_type == RichText;
    let editing_flags = match editing {
        Editable if is_rich => 0x02,
        _ if is_rich => 0,
        Editable => 0x0A,
        Computed => 0x108,
        ComputedForDisplay => 0x100,
        ComputedWhenComposed => 0,
    };
    let (kind, flags) = match data_type {
        Text => (0x500, 0),
        Number => (0x300, 0),
        Time => (0x400, 0),
        Names => (0x500, 4),
        Authors => (0x700, 4),
        Readers => (0x500, 0x14),
        RichText => (1, 0),
        Choices => (0x500, 0x200),
        Password => (0x500, 0x2000),
        Color | TimeZone => (0x500, 0),
    };
    let separators = match data_type {
        RichText => 0,
        Number | Time | Authors => 0x3000,
        Choices => 0x2000,
        Password | Color | TimeZone => 0,
        _ if editing == Editable => 0x3000,
        _ => 0,
    };
    (editing_flags | flags, kind, separators)
}

/// How a field shows numbers and dates.
fn usual_format(data_type: FieldType) -> Vec<u8> {
    let mut format = vec![0; EXTENSION];
    if data_type == FieldType::Time {
        format.truncate(EXTENSION - FORMAT);
        format.extend(TIME_FORMAT);
    }
    format
}

/// The usual properties of a new field.
fn new_look(data_type: FieldType, editing: FieldEditing) -> FieldLook {
    let (flags, kind, separators) = field_head(data_type, editing);
    let mut look = FieldLook {
        head: vec![0; FIELD_PARTS],
        format: usual_format(data_type),
        ..FieldLook::default()
    };
    for (at, value) in [(0, 0x80 | flags), (2, kind), (4, separators)] {
        look.head[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    look.set_special_type(name_of(&TYPES, &data_type));
    look
}

/// The formulas, the name, the description and the choices of a new field.
fn new_parts(
    title: &str,
    field: &NewField,
    locale: &Locale,
    changed: Timedate,
) -> Result<[Vec<u8>; 6]> {
    let mut parts: [Vec<u8>; 6] = Default::default();
    if !field.choices.is_empty() {
        parts[CHOICES] = choices_list(title, &field.choices)?;
    }
    for (event, text) in &field.formulas {
        parts[event.part()] = compile(title, &field.name, *event, text, locale, changed)?;
    }
    for (number, text) in [(3, &field.name), (4, &field.description)] {
        if !text.is_empty() {
            parts[number] = encode_text(title, text)?;
        }
    }
    Ok(parts)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::design::insert_own_note;
    use crate::{create_database, design_text_changes};
    use nsf_core::{NoteClass, ITEM_SUMMARY};

    pub(crate) const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn field(name: &str, editing: FieldEditing) -> Vec<u8> {
        let new = NewField {
            name: name.to_owned(),
            is_shared: false,
            data_type: FieldType::Text,
            editing,
            description: String::new(),
            choices: Vec::new(),
            look: Vec::new(),
            formulas: Vec::new(),
        };
        let mut look = new_look(new.data_type, new.editing);
        look.head[14..18].copy_from_slice(&[1, 0, 0, 9]);
        let parts = new_parts("", &new, &Locale::us(), TIME).unwrap();
        plan::FieldRecord::new(look, parts).enclosed("").unwrap()
    }

    const INFO: [u8; 24] = [
        0x86, 24, 1, 0, 0x80, 0, 0, 0, 0, 0x80, 0, 0, 1, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0,
    ];

    #[test]
    fn links_that_designer_has_saved_keep_their_ids_in_a_field() {
        use super::tables::tests::{text_of, write};

        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let text =
            |text: &str| long("", TEXT, &[&[5, 1, 0, 10], text.as_bytes()].concat()).unwrap();
        let numbered = |number: u8, comment: &[u8]| {
            let body = [&[number, 0][..], comment, &[0; 3]].concat();
            enclosed(0xFF91, &[&long("", 0xFF91, &body).unwrap()])
        };
        let mut link = vec![0; 24];
        (link[4], link[6]) = (2, 1);
        let hotspot = [
            short(BEGIN, &[0, 0, 0xAD, 0xFF]),
            long("", 0xFF7E, &[32, 0, 8, 0, 0, 0, 0, 0]).unwrap(),
            long("", 0xFFF6, &link).unwrap(),
            long("", 0xFFAD, &[11, 0, 8, 0, 0, 0, 0, 0]).unwrap(),
            numbered(0, b""),
            text("there"),
            short(0xAE, &[]),
            short(END, &[0, 0, 0xAE, 0]),
        ];
        let body = [
            short(PARAGRAPH, &[]),
            text("See "),
            numbered(1, b"Note"),
            text(" and "),
            hotspot.concat(),
        ];
        let ids =
            |view: u8, document: u8| [[1; 8].as_slice(), &[view; 16], &[document; 16]].concat();
        let links = [&[2, 0][..], &ids(0, 2), &ids(3, 0)].concat();
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, b"C".to_vec()),
            ("$Body", 1, 0, body.concat()),
            ("$FormLinks", 4, 0, links),
            ("$Info", 1, 0, INFO.to_vec()),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        let raw = image.finish().unwrap();
        let old = text_of(&raw, id);
        let (document, view) = ("02".repeat(16), "03".repeat(16));
        let database = "in database 01010101:01010101";
        let icon = format!("link icon l1: view \"{view}\" {database}\n");
        let hotspot = format!("h1: link to document \"{document}\" {database}");
        assert!(old.contains(&icon) && old.contains(&hotspot), "{old}");
        // They can lead to other things.
        let new = old.replace(&document, &"04".repeat(16));
        let new = new.replace(&view, &"05".repeat(16));
        let raw = write(&raw, id, &new).unwrap().unwrap();
        assert_eq!(text_of(&raw, id), new);
    }

    /// A form with a title, a field in a table and two fields after it.
    pub(crate) fn form(kind: &[u8], list: &[&str]) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let text = |font: u8, text: &str| {
            let body = [&[font, 1, 0, 12], text.as_bytes()].concat();
            long("", TEXT, &body).unwrap()
        };
        let paragraph = |style: u8| [short(PARAGRAPH, &[]), short(STYLE, &[style, 0])].concat();
        let color = short(COLOR, &[1, 0, 0, 0, 128, 0]);
        let body = [
            short(PARAGRAPH, &[]),
            long("", 0xFF82, &[1; 82]).unwrap(),
            short(STYLE, &[1, 0]),
            enclosed(TEXT, &[&text(3, "Title"), &color]),
            paragraph(2),
            short(0xA3, &[0; 8]),
            // The end of the subform does not end the table.
            long("", 0xFF7E, &[14, 0, 0, 0, 0, 0, 1, 0, b'S', 0]).unwrap(),
            short(0x7F, &[]),
            short(0xA4, &[0; 8]),
            paragraph(3),
            text(4, "Cell "),
            field("A", FieldEditing::Editable),
            short(0xA5, &[]),
            paragraph(2),
            text(5, "B: "),
            field("B", FieldEditing::Editable),
            text(6, " "),
            field("C", FieldEditing::ComputedForDisplay),
        ];
        let list = encode_value("", FieldValue::TextList(list)).unwrap();
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, kind.to_vec()),
            ("$Signature", 0x500, ITEM_SUMMARY, b"x".to_vec()),
            ("$Body", 1, 0, body.concat()),
            ("$Fields", 0x501, ITEM_SUMMARY, list.values[0].clone()),
            ("$Info", 1, 0, INFO.to_vec()),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    /// The same with one more form that has nothing but a title.
    pub(crate) fn add_form(raw: &[u8], title: &str) -> (Vec<u8>, u32) {
        let db = Database::open(raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, title.as_bytes().to_vec()),
            ("$Info", 1, 0, INFO.to_vec()),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    pub(crate) fn source(raw: &[u8], id: u32) -> DesignSource {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        db.design_source(&note).unwrap()
    }

    /// The text without styles and options, as it was before there were some.
    pub(crate) fn plain(source: &DesignSource) -> String {
        let source = DesignSource {
            styles: Vec::new(),
            options: None,
            ..source.clone()
        };
        source.text(None)
    }

    fn listed(raw: &[u8], id: u32) -> Vec<String> {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        assert!(!items
            .iter()
            .any(|i| names.name(i.name_id) == Some("$Signature")));
        let list = items
            .iter()
            .find(|i| names.name(i.name_id) == Some("$Fields"));
        list_of(list.unwrap().data())
    }

    pub(crate) fn change(raw: &[u8], id: u32, text: &str) -> Result<Vec<u8>> {
        let changes = design_text_changes(&source(raw, id), None, text)?;
        assert!(changes.codes.is_empty());
        let db = Database::open(raw).unwrap();
        change_forms(&db, &[(id, changes.form)], &Locale::us(), TIME)
    }

    pub(crate) const FORM: &str =
        "title: Form\n\n---- text ----\nTitle\n[table t1]\n[subform: S]\n\
        || Cell [A]\n[end of table]\nB: [B] [C]\n\n---- fields ----\nA: text, editable\n\
        B: text, editable\nC: text, computed for display\n\n---- tables ----\n\
        t1: fixed width\n    columns: 0cm\n";

    #[test]
    fn lines_and_fields_are_added() {
        let (raw, id) = form(b"C", &["B", "A"]);
        assert_eq!(plain(&source(&raw, id)), FORM);
        let unchanged = change(&raw, id, &FORM.replace('\n', "\r\n")).unwrap();
        assert_eq!(plain(&source(&unchanged, id)), FORM);

        let edited = "title: Form\n\n---- text ----\nTop\nSecond\nTitle\nDate: [D] to [Größe]!\n\
            [table t1]\n[subform: S]\n|| Cell [A]\n[end of table]\nAfter\nB: [B] [C]\nEnd: [Who]\n\n---- fields ----\n\
            D: date/time, editable\nGröße: number, computed\n    description: how big\n\
            A: text, editable\nB: text, editable\nC: text, computed for display\n\
            Who: names, computed for display\n\n\
            ---- field Größe, default value (formula) ----\n1 + 1\n\n\
            ---- field A, default value (formula) ----\n\"a\"\n\n\
            ---- field A, input validation (formula) ----\n@Success\n\n\
            ---- field Who, default value (formula) ----\n@UserName\n";
        let tables = &FORM[FORM.find("\n---- tables").unwrap()..];
        let edited = &edited.replacen("\n---- field G", &format!("{tables}\n---- field G"), 1);
        let new = change(&raw, id, edited).unwrap();
        let text = plain(&source(&new, id));
        let (head, codes) = text.split_once("\n---- field D").unwrap_or((&text, ""));
        assert_eq!(codes, "");
        // The fields are now in the order of the text.
        let expected = [
            "\nTop\nSecond\nTitle\nDate: [D] to [Größe]!\n[table t1]\n[subform: S]\n|| Cell [A]\n[end of table]\nAfter\nB: [B] [C]\nEnd: [Who]\n",
            "\nD: date/time, editable\nGröße: number, computed\n    description: how big\nA: text",
            "\nWho: names, computed for display\n",
            "\n---- field Größe, default value (formula) ----\n1 + 1\n",
            "\n---- field A, default value (formula) ----\n\"a\"\n",
            "\n---- field A, input validation (formula) ----\n@Success\n",
        ];
        for part in expected {
            assert!(head.contains(part), "{part}\n{head}");
        }
        // As Designer lists them: the last one first, and only those that are stored.
        assert_eq!(listed(&new, id), ["B", "A", "Größe", "D"]);
        // The same text has nothing more to add.
        assert!(design_text_changes(&source(&new, id), None, &text)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn new_lines_look_like_the_ones_before() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        let edited = FORM
            .replace("Title\n", "Title\nx [X]\n")
            .replace("[C]\n", "[C]\ny [Y]\n")
            .replace("\nA:", "\nX: text, editable\nY: text, editable\nA:");
        let new = change(&raw, id, &edited).unwrap();
        assert_eq!(listed(&new, id), ["X", "A", "B", "C", "Y"]);
        let db = Database::open(&new).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        let body = items
            .iter()
            .find(|i| names.name(i.name_id) == Some("$Body"));
        let records = walk_cd(body.unwrap().data()).records;
        let looks = |text: &str| {
            let at = records
                .iter()
                .position(|r| r.signature == TEXT && r.body[4..] == *text.as_bytes());
            let at = at.unwrap();
            let style = records[..at]
                .iter()
                .rfind(|r| r.signature == STYLE)
                .unwrap();
            let is_colored = records[at + 1].signature == COLOR;
            (style.body[0], records[at].body[0], is_colored)
        };
        assert_eq!(looks("x "), (1, 3, true));
        assert_eq!(looks("y "), (2, 5, false));
    }

    /// The text of the form after this change of its text.
    fn changed(raw: &[u8], id: u32, from: &[(&str, &str)]) -> (Vec<u8>, String) {
        let mut edited = plain(&source(raw, id));
        for (from, to) in from {
            assert_eq!(edited.matches(from).count(), 1, "{from}\n{edited}");
            edited = edited.replace(from, to);
        }
        let new = change(raw, id, &edited).unwrap();
        let text = plain(&source(&new, id));
        // Nothing is left to change.
        let rest = design_text_changes(&source(&new, id), None, &text);
        assert!(rest.unwrap().is_empty());
        (new, text)
    }

    /// The records of the body: their signatures and, for texts, the font and text.
    fn records(raw: &[u8], id: u32) -> Vec<String> {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        let body = items
            .iter()
            .find(|i| names.name(i.name_id) == Some("$Body"));
        let walk = walk_cd(body.unwrap().data());
        assert_eq!(walk.unread, 0);
        let records = walk.records.iter().map(|r| match r.signature {
            TEXT => format!("{}{}", r.body[0], decode_lmbcs(&r.body[4..])),
            FIELD => format!("[{}]", field_name(r.body).unwrap()),
            STYLE => format!("s{}", r.body[0]),
            other => format!("{other:X}"),
        });
        records.collect()
    }

    #[test]
    fn texts_are_changed() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let changes = [
            ("Title\n", "A new title: [N]!\n"),
            // Also in a table, where no lines can be added.
            ("Cell [A]", "Cells: [A] (all)"),
            ("B: [B] [C]", "B = [B][C]"),
            (
                "\nA: text, editable",
                "\nN: number, editable\nA: text, editable",
            ),
        ];
        let (new, text) = changed(&raw, id, &changes);
        assert!(text.contains("\nA new title: [N]!\n[table t1]\n[subform: S]\n|| Cells: [A] (all)\n[end of table]\nB = [B][C]\n"));
        assert_eq!(listed(&new, id), ["B", "A", "N"]);
        let expected = "81 FF82 s1 DD 3A new title:  D2 DE DD FFFE [N] D2 DE DD 3! D2 DE \
                        81 s2 A3 FF7E 7F A4 81 s3 4Cells:  [A] 4 (all) A5 81 s2 5B =  [B] [C]";
        let plain = |name: &str| format!("DD FFFE [{name}] DE");
        let (_, small) = form(b"C", &[]);
        assert_eq!(small, id);
        let found = records(&new, id).join(" ");
        let found = ["A", "B", "C"].iter().fold(found, |found, name| {
            found.replace(&plain(name), &format!("[{name}]"))
        });
        assert_eq!(found, expected);
    }

    #[test]
    fn lines_are_removed() {
        let (raw, id) = form(b"C", &["B", "A"]);
        // The definition of the style goes to the next paragraph.
        let (new, text) = changed(&raw, id, &[("Title\n", "")]);
        assert!(text.contains("---- text ----\n[table t1]\n[subform: S]\n"));
        assert!(records(&new, id).join(" ").starts_with("81 FF82 s2 A3"));
        // A cell keeps a paragraph, and so does the place after a table.
        let changes = [
            ("|| Cell [A]\n", "||\n"),
            ("B: [B] [C]\n", ""),
            ("A: text, editable\n", ""),
            ("B: text, editable\n", ""),
            ("C: text, computed for display\n", ""),
        ];
        let (new, text) = changed(&raw, id, &changes);
        assert!(!text.contains("fields"));
        assert!(
            text.contains("\nTitle\n[table t1]\n[subform: S]\n|| \n[end of table]\n\n----"),
            "{text}"
        );
        let found = records(&new, id).join(" ");
        assert!(found.ends_with("A4 81 s3 A5 81 s2"), "{found}");
        assert!(listed(&new, id).is_empty());
    }

    #[test]
    fn fields_are_changed_moved_and_removed() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let formulas = "\n---- field A, default value (formula) ----\n\"a\"\n\n\
                        ---- field A, input validation (formula) ----\n@Success\n";
        let end = "C: text, computed for display\n";
        let (raw, text) = changed(&raw, id, &[(end, &format!("{end}{formulas}"))]);
        assert!(text.ends_with(formulas));

        // A new name, also in the headings or not. The formulas stay.
        let names = [("[A]", "[New]"), ("\nA: text", "\nNew: text")];
        let headings = [
            ("field A, default", "field New, default"),
            ("field A, input", "field New, input"),
        ];
        let expected = text
            .replace("[A]", "[New]")
            .replace("\nA: ", "\nNew: ")
            .replace("field A,", "field New,");
        let (new, found) = changed(&raw, id, &names);
        assert_eq!(found, expected);
        assert_eq!(listed(&new, id), ["B", "New"]);
        assert_eq!(changed(&raw, id, &[names, headings].concat()).1, expected);
        // With another formula at the same time.
        let edited = expected.replace("\"a\"", "\"b\"");
        let changes = design_text_changes(&source(&raw, id), None, &edited).unwrap();
        assert_eq!(changes.codes, [(0, "\"b\"".to_owned())]);
        assert_eq!(changes.form.renamed, [("A".to_owned(), "New".to_owned())]);
        let notes = changes.form.notes();
        assert!(notes.len() == 1 && notes[0].starts_with("the field A is now New;"));

        // Another type and kind, a description, and a formula less.
        let kind = "\nA: number, computed\n    description: how many\n";
        let changes = [
            ("\nA: text, editable\n", kind),
            (
                "\n---- field A, input validation (formula) ----\n@Success\n",
                "",
            ),
        ];
        let (new, found) = changed(&raw, id, &changes);
        assert!(found.contains(kind) && !found.contains("validation"));
        assert_eq!(listed(&new, id), ["B", "A"]);

        // To another line, with a field that is removed and one that is added.
        let changes = [
            ("Title\n", "Title [A]\n"),
            ("Cell [A]\n", "Cell\n"),
            ("B: [B] [C]", "B: [X] [C]"),
            ("\nB: text, editable\n", "\nX: names, editable\n"),
        ];
        let (new, found) = changed(&raw, id, &changes);
        assert!(found.contains(
            "\nTitle [A]\n[table t1]\n[subform: S]\n|| Cell\n[end of table]\nB: [X] [C]\n"
        ));
        assert!(found.ends_with(formulas));
        assert_eq!(listed(&new, id), ["X", "A"]);
    }

    #[test]
    fn properties_of_fields_are_changed() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let old = "\nA: text, editable\n";
        let new = "\nA: text, editable\n    hint: Please enter\n    options: several values, no brackets, only for \
                   editors\n    control: 5cm wide, grows, no border, background white\n    \
                   typed separators: new line\n    shown separator: new line\n    tab order: 3\n    \
                   HTML class: big\n";
        let (all, found) = changed(&raw, id, &[(old, new)]);
        assert!(found.contains(new), "{found}");
        let expected = "dd fff7 fffe ffb0 ff8a ff7a ffe9 d2 d2 de";
        assert_eq!(field_records(&all, id, "A"), expected);
        // Back to how it was, together with another place.
        let (back, found) = changed(&all, id, &[(new, old)]);
        assert!(found.contains(old), "{found}");
        assert_eq!(field_records(&back, id, "A"), "dd fffe ffb0 ff8a de");
        let places = [("Title\n", "Title [A]\n"), ("Cell [A]\n", "Cell\n")];
        let (moved, found) = changed(&raw, id, &[&places[..], &[(old, new)]].concat());
        assert!(
            found.contains("\nTitle [A]\n") && found.contains(new),
            "{found}"
        );
        assert_eq!(field_records(&moved, id, "A"), expected);

        // Lists and formulas with choices.
        let list =
            "\nA: choices, editable\n    options: new values, refresh on change\n    shown as: \
                    combo box\n    choice: Open\n    choice: Done | 2\n";
        // Without a control, Notes would show check boxes.
        let combo = "    shown as: combo box\n";
        let control = "    control: 2.54cm wide, 0.635cm high\n";
        let with_control = list.replace(combo, &format!("{combo}{control}"));
        let with_control = with_control.as_str();
        let (raw, found) = changed(&raw, id, &[(old, list)]);
        assert!(found.contains(with_control), "{found}");
        let expected = "dd fff7 fffe ffb0 ff8a d2 d2 de";
        assert_eq!(field_records(&raw, id, "A"), expected);
        // The usual one comes back if its line is removed.
        let (same, found) = changed(&raw, id, &[(control, "")]);
        assert!(found.contains(with_control), "{found}");
        assert_eq!(field_records(&same, id, "A"), expected);
        let boxes = "\nA: choices, editable\n    shown as: check boxes, 3 columns, no border\n";
        let end = "C: text, computed for display\n";
        let formula = "\n---- field A, choices (formula) ----\n\"a\" : \"b\"\n";
        let with_formula = format!("{end}{formula}");
        let (raw, found) = changed(&raw, id, &[(with_control, boxes), (end, &with_formula)]);
        assert!(found.contains(boxes) && found.contains(formula), "{found}");
        let (new, found) = changed(&raw, id, &[(boxes, list), (formula, "")]);
        assert!(
            found.contains(with_control) && !found.contains("formula"),
            "{found}"
        );
        let (new, found) = changed(&new, id, &[(with_control, old)]);
        assert!(found.contains(old), "{found}");
        assert_eq!(field_records(&new, id, "A"), "dd fffe ffb0 ff8a de");

        // New fields can have all of this at once.
        let added = format!("\nX: date/time, editable\n    dates: month day, time zone{boxes}")
            .replace("\nA: ", "\nY: ");
        let changes = [
            ("Title\n", "Title [X] [Y]\n"),
            (boxes, &format!("{added}    choice: One\n{}", &boxes[1..])),
        ];
        let (_, found) = changed(&raw, id, &changes);
        assert!(found.contains(&added), "{found}");
        let new = "\nX: choices, editable\n    shown as: list box\n";
        let changes = [
            ("Title\n", "Title [X]\n"),
            (boxes, &format!("{new}    choice: One\n{}", &boxes[1..])),
        ];
        let (new_list, found) = changed(&raw, id, &changes);
        assert!(found.contains(&format!("{new}{control}")), "{found}");
        assert_eq!(field_records(&new_list, id, "X"), expected);
    }

    #[test]
    fn color_and_time_zone_fields_get_a_control() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let text = "\nA: text, editable\n";
        let control = "    control: 2.54cm wide, 0.508cm high, several lines\n";
        let expected = "dd fff7 fffe ffb0 ff8a d2 d2 de";
        for kind in ["color", "time zone"] {
            // A field that becomes one, and a new one.
            let field = format!("\nA: {kind}, editable\n");
            let field = field.as_str();
            let (all, found) = changed(&raw, id, &[(text, field)]);
            assert!(found.contains(&format!("{field}{control}")), "{found}");
            assert_eq!(field_records(&all, id, "A"), expected);
            let changes = [
                ("Title\n", "Title [X]\n"),
                (text, &format!("\nX: {kind}, editable{text}")),
            ];
            let (new, found) = changed(&raw, id, &changes);
            let added = format!("\nX: {kind}, editable\n{control}");
            assert!(found.contains(&added), "{found}");
            assert_eq!(field_records(&new, id, "X"), expected);
            // Its own size stays.
            let wide = "    control: 5cm wide\n";
            let (_, found) = changed(&all, id, &[(control, wide)]);
            assert!(found.contains(&format!("{field}{wide}")), "{found}");
        }
    }

    #[test]
    fn a_control_is_never_the_first_in_its_paragraph() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let text = "\nA: text, editable\n";
        let combo = "choices, editable\n    shown as: combo box\n    choice: Open";
        let list = "choices, editable\n    shown as: list box\n    choice: Open";
        let sized = "text, editable\n    control: 5cm wide, 0.635cm high";
        // An empty text in the font of the field.
        let found = |raw: &[u8], name: &str| {
            let all = records(raw, id);
            let at = all.iter().position(|r| *r == format!("[{name}]")).unwrap();
            let begin = all[..at].iter().rposition(|r| r == "DD").unwrap();
            all[begin - 2..=begin + 1].join(" ")
        };
        let count = |raw: &[u8]| records(raw, id).iter().filter(|r| r.len() == 1).count();
        for kind in [combo, list, sized, "color, editable", "time zone, editable"] {
            let field = format!("\nA: {kind}\n");
            // A text in front of it is enough.
            let (labeled, _) = changed(&raw, id, &[(text, &field)]);
            assert_eq!(found(&labeled, "A"), "s3 4Cell  DD FFF7", "{kind}");
            assert_eq!(count(&labeled), 0, "{kind}");
            // In a cell of a table: without its text, and a new one.
            let (alone, shown) = changed(&labeled, id, &[("|| Cell [A]", "|| [A]")]);
            assert_eq!(found(&alone, "A"), "s3 1 DD FFF7", "{kind}");
            assert!(shown.contains("|| [A]\n"), "{shown}");
            let new = format!("\nX: {kind}{text}");
            let places = [("|| Cell [A]", "|| [X] [A]"), (text, &new)];
            let (new_line, shown) = changed(&raw, id, &places);
            assert_eq!(found(&new_line, "X"), "s3 1 DD FFF7", "{kind}");
            assert!(shown.contains("|| [X] [A]\n"), "{shown}");
            // A field that is there gets a control.
            let (plain, _) = changed(&raw, id, &[("|| Cell [A]", "|| [A]")]);
            assert_eq!(count(&plain), 0, "{kind}");
            let (all, _) = changed(&plain, id, &[(text, &field)]);
            assert_eq!(found(&all, "A"), "s3 1 DD FFF7", "{kind}");
            // Another change does not add a second one.
            let (again, _) = changed(&all, id, &[("Title\n", "Titles\n")]);
            assert_eq!(count(&again), 1, "{kind}");
            // Outside of tables.
            let (outside, _) = changed(&raw, id, &[("Title\n", "[X]\n"), (text, &new)]);
            assert!(found(&outside, "X").ends_with(" DD FFF7"), "{kind}");
            assert_eq!(count(&outside), 1, "{kind}");
        }
    }

    #[test]
    fn what_belongs_to_the_paragraph_is_no_text_in_front_of_a_control() {
        let field = enclosed(CONTROL, &[&long("", CONTROL, &[0; 32]).unwrap()]);
        let text = long("", TEXT, &[0; 4]).unwrap();
        let formula = short(plan::SHARED_FORMULA, &[2, 0, 3, 0]);
        let border = long("", PARAGRAPH_BORDER, &[0; 54]).unwrap();
        let paragraph = [short(PARAGRAPH, &[]), short(STYLE, &[3, 0])].concat();
        for own in [
            &[][..],
            &formula,
            &border,
            &[&formula[..], &border].concat(),
        ] {
            let start = [&paragraph[..], own].concat();
            // Also if the body is divided there.
            let mut bodies = [(0, start.clone()), (1, field.clone())];
            put_texts_before_controls("", &mut bodies).unwrap();
            assert_eq!(bodies[0].1, start);
            assert_eq!(bodies[1].1, [&text[..], &field].concat());
            // It is there only once, and another field needs none.
            let whole = [&start[..], &bodies[1].1, &field].concat();
            let mut bodies = [(0, whole.clone())];
            put_texts_before_controls("", &mut bodies).unwrap();
            assert_eq!(bodies[0].1, whole);
        }
    }

    /// The records of a field.
    fn field_records(raw: &[u8], id: u32, name: &str) -> String {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "form").unwrap();
        let items = db.note_items(&note);
        let bodies = items.iter().filter(|i| i.data().first() == Some(&0x81));
        let data: Vec<u8> = bodies.flat_map(|i| i.data().iter().copied()).collect();
        let records = walk_cd(&data).records;
        let is_field = |r: &&nsf_core::CdRecord| {
            r.signature == FIELD && field_name(r.body).as_deref() == Some(name)
        };
        let at = records.iter().position(|r| is_field(&r)).unwrap();
        let start = records[..at].iter().rposition(|r| r.signature == BEGIN);
        let end = at
            + records[at..]
                .iter()
                .position(|r| r.signature == END)
                .unwrap();
        let found = records[start.unwrap()..=end].iter();
        let found: Vec<String> = found.map(|r| format!("{:x}", r.signature)).collect();
        found.join(" ")
    }

    #[test]
    fn shared_fields_can_only_be_moved_and_removed() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let formula = "\n---- field B, default value (formula) ----\n1\n";
        let raw = change(&raw, id, &format!("{FORM}{formula}")).unwrap();
        let mut source = source(&raw, id);
        source.fields[1].is_shared = true;
        let text = plain(&source);
        let line = "\nB: text, editable, shared\n";
        assert!(text.contains(line) && text.ends_with(formula));
        let changes = |edits: &[(&str, &str)]| {
            let edited = edits.iter().fold(text.clone(), |text, (from, to)| {
                assert_eq!(text.matches(from).count(), 1, "{from}");
                text.replace(from, to)
            });
            design_text_changes(&source, None, &edited)
        };
        for edits in [
            &[(formula, "\n---- field B, default value (formula) ----\n2\n")][..],
            &[(formula, "")],
            &[(line, "\nB: number, editable, shared\n")],
            &[(line, "\nB: text, editable\n")],
            &[(line, "\nX: text, editable, shared\n"), ("[B]", "[X]")],
            &[(
                "1\n",
                "1\n\n---- field B, input validation (formula) ----\n1\n",
            )],
        ] {
            let message = changes(edits).unwrap_err().to_string();
            assert!(message.contains("B is a shared field"), "{message}");
        }
        let moved = changes(&[("B: [B] [C]", "B: [C]"), ("Title\n", "Title [B]\n")]);
        assert_eq!(moved.unwrap().form.edited_lines.len(), 2);
        let removed = changes(&[("B: [B] [C]", "B: [C]"), (line, "\n"), (formula, "")]);
        let removed = removed.unwrap().form;
        assert_eq!(removed.removed_fields, ["B"]);
        assert!(removed.notes().is_empty());
    }

    #[test]
    fn the_header_knows_its_size() {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let line = |line: &str| {
            let text = [&[1, 0, 0, 10], line.as_bytes()].concat();
            let text = long("", TEXT, &text).unwrap();
            [short(PARAGRAPH, &[]), short(STYLE, &[1, 0]), text].concat()
        };
        let begin =
            |n: u8| long("", 0xFFE6, &[&[0, 0, 1, 0, n, 0][..], &[0; 36]].concat()).unwrap();
        let end = |n: u8| long("", HEADER_FINISH, &[&[n, 0][..], &[0; 36]].concat()).unwrap();
        let body = [
            begin(1),
            line("One"),
            line("Two"),
            end(1),
            begin(2),
            line("Three"),
            line("Four"),
            end(2),
        ];
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Body", 1, 0, body.concat()),
            // As if one of them was a subform with two paragraphs.
            (HEADER_SIZE, 0x300, 0, 3f64.to_le_bytes().to_vec()),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        let raw = image.finish().unwrap();
        let text = plain(&source(&raw, id));
        // Without any line, an empty one stays.
        for (removed, expected) in [("Two\n", 2.0), ("Four\n", 3.0), ("One\nTwo\n", 2.0)] {
            assert_eq!(text.matches(removed).count(), 1, "{text}");
            let new = change(&raw, id, &text.replace(removed, "")).unwrap();
            let db = Database::open(&new).unwrap();
            let note = find_note(&db, id, "").unwrap();
            let names = db.bucket_descriptor_block().unwrap().unwrap();
            let items = db.note_items(&note);
            let size = items
                .iter()
                .find(|i| names.name(i.name_id) == Some(HEADER_SIZE));
            assert_eq!(
                size.unwrap().data(),
                f64::to_le_bytes(expected),
                "{removed}"
            );
        }
        for (at, new) in [("Two\n", "Two\nNew\n"), ("One\n", "New\nOne\n")] {
            let edited = text.replace(at, new);
            let new = change(&raw, id, &edited).unwrap();
            assert_eq!(plain(&source(&new, id)), edited);
        }
    }

    #[test]
    fn breaks_stay_in_a_text() {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let body = [
            short(PARAGRAPH, &[]),
            short(STYLE, &[1, 0]),
            long("", TEXT, b"\x01\0\0\x0a One\0Two  \0Three").unwrap(),
        ];
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Body", 1, 0, body.concat()),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        let raw = image.finish().unwrap();
        for (from, to, expected) in [
            ("Two", "2", "1 One\n2  \nThree"),
            ("One\n", "", "1Two  \nThree"),
            ("Two\n", "", "1 One\nThree"),
            ("Two\nThree", "3", "1 One\n3"),
        ] {
            let edited = plain(&source(&raw, id)).replace("Two  \n", "Two\n");
            let edited = edited.replace(from, to);
            let new = change(&raw, id, &edited).unwrap();
            let found = records(&new, id).join(" ").replace(['\0', '\r'], "\n");
            assert_eq!(found, format!("81 s1 {expected}"));
        }
    }

    #[test]
    fn other_changes_are_refused() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        let error = |changes: &[(&str, &str)]| {
            let mut edited = FORM.to_owned();
            for (from, to) in changes {
                assert!(edited.contains(from), "{from}");
                edited = edited.replace(from, to);
            }
            change(&raw, id, &edited).unwrap_err().to_string()
        };
        let one = |from: &str, to: &str| error(&[(from, to)]);
        let fields = |line: &str| one("\nA: text", &format!("\n{line}\nA: text"));
        let placed = |line: &str| {
            let list = format!("\n{line}\nA: text");
            error(&[("Title\n", "Title [X]\n"), ("\nA: text", &list)])
        };
        for (message, expected) in [
            (one("title: Form", "title: X|Y"), "is no name"),
            (
                one("---- fields ----\n", ""),
                "'---- fields ----' is missing",
            ),
            (
                one("Title\n", "Title\n[X]\n"),
                "[X]: brackets are for fields",
            ),
            (one("Title\n", "Title\n[B]\n"), "[B] is there twice"),
            (
                one("Title\n", "Title\n| x\n"),
                "this line belongs to no table",
            ),
            (
                one("[subform: S]\n", ""),
                "[subform: S] is stored in an unknown way",
            ),
            (
                one("[subform: S]", "[subform: T]"),
                "[subform: S] is stored in an unknown way",
            ),
            (one("Cell [A]", "Cell"), "the field A has no place"),
            (
                one("B: text, editable\n", ""),
                "[B]: the section 'fields' has no line",
            ),
            (fields("X: text, editable"), "the field X has no place"),
            (fields("a: text, editable"), "the field a is there twice"),
            (placed("X: colour, editable"), "a field can get the types"),
            (placed("X: choices, editable"), "has no choices: add lines"),
            (
                placed("X: rich text, editable\n    options: several values"),
                "field X: this type of field cannot have 'several values'",
            ),
            (placed("X: text"), "after the type and a comma"),
            (
                placed("X: rich text, computed for display"),
                "rich text can only be",
            ),
            (placed("X: text, computed"), "needs a formula"),
            (
                error(&[
                    ("Title\n", "Title [1X]\n"),
                    ("\nA: text", "\n1X: text, editable\nA: text"),
                ]),
                "cannot be the name of a field",
            ),
            (fields("X"), "'X' is no field"),
            (fields("    choice: a"), "'choice: a' belongs to no field"),
            (
                one("\nA: text, editable\n", "\nA: text, computed\n"),
                "the field A is computed and needs a formula",
            ),
            (
                one("\nA: text, editable\n", "\nA: choices, editable\n"),
                "has no choices: add lines",
            ),
            (
                one(
                    "\nA: text, editable\n",
                    "\nA: text, editable\n    numbers: fixed, 2 decimals\n",
                ),
                "field A: 'numbers' is only for fields with numbers",
            ),
            (
                one(
                    "\nA: text, editable\n",
                    "\nA: text, editable\n    hint: a\n    hint: b\n",
                ),
                "the field A has two lines with 'hint'",
            ),
            (
                one("\nA: text, editable\n", "\nA: text, editable\n    x: y\n"),
                "'x: y' cannot be added",
            ),
            (
                one(
                    "\nA: text, editable\n",
                    "\nA: text, editable\n    choice: y\n",
                ),
                "only fields with the type 'choices'",
            ),
        ] {
            assert!(message.contains(expected), "{message}\n{expected}");
        }
        for (heading, code, expected) in [
            ("X, default value", "1", "has no line for this field"),
            ("A, default value", "", "the code is missing"),
            (
                "A, default value",
                "1 +",
                "field A, default value (formula)",
            ),
            ("C, input translation", "C", "only editable fields"),
            ("A, choices", "\"a\"", "only the type 'choices' can have"),
        ] {
            let text = format!("{FORM}\n---- field {heading} (formula) ----\n{code}\n");
            let message = change(&raw, id, &text).unwrap_err().to_string();
            assert!(message.contains(expected), "{message}\n{expected}");
        }
    }

    #[test]
    fn lines_are_added_to_cells() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        let places: Vec<usize> = source(&raw, id).places.iter().map(|p| p.lines).collect();
        assert_eq!(places, [0, 1, 4, 5, 6]);
        let edited = FORM.replace("Cell [A]\n", "Cell [A]\nMore [D]\nand more\n");
        let edited = edited.replace("\nB: text", "\nD: number, editable\nB: text");
        let new = change(&raw, id, &edited).unwrap();
        assert_eq!(plain(&source(&new, id)), edited);
        // They look like the line before them, and not like those outside.
        let db = Database::open(&new).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let bodies = db.note_items(&note);
        let body = bodies
            .iter()
            .map(|i| i.data())
            .find(|d| d.starts_with(&[0x81, 2]));
        let walk = walk_cd(body.unwrap());
        let mut styles = Vec::new();
        let mut fonts = Vec::new();
        for record in &walk.records {
            match record.signature {
                STYLE => styles.push(record.body[0]),
                TEXT => fonts.push(record.body[0]),
                _ => {}
            }
        }
        assert_eq!(styles, [1, 2, 3, 3, 3, 2]);
        assert_eq!(fonts, [3, 4, 4, 4, 5, 6]);

        let removed = change(&new, id, FORM).unwrap();
        assert_eq!(plain(&source(&removed, id)), FORM);
    }
}

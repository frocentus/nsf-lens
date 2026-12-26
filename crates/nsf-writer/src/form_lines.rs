//! Add lines with text and fields to forms, and formulas to their fields.

use std::collections::BTreeMap;

use nsf_core::{
    decode_lmbcs, walk_cd, CdNesting, Database, DesignKind, DesignSource, FieldKind, Formula,
    Locale, NoteItem, Result, Timedate,
};

use crate::codes::{rich_text, same_text};
use crate::design::design_changed;
use crate::edit::{
    check_version, encode_text, encode_value, find_note, next_time, refuse, store_in, u16_of,
    FieldValue, Image,
};
use crate::record::Record;

/// What is added to a form, as [`design_text_changes`](crate::design_text_changes)
/// finds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormChanges {
    pub lines: Vec<NewLine>,
    /// Formulas for fields that the form has, but that have no such formula.
    pub formulas: Vec<(String, FieldFormula, String)>,
}

impl FormChanges {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.formulas.is_empty()
    }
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
}

/// A field to add to a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewField {
    pub name: String,
    pub data_type: FieldType,
    pub editing: FieldEditing,
    pub description: String,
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
}

const TYPES: [(&str, FieldType); 7] = [
    ("text", FieldType::Text),
    ("number", FieldType::Number),
    ("date/time", FieldType::Time),
    ("names", FieldType::Names),
    ("authors", FieldType::Authors),
    ("readers", FieldType::Readers),
    ("rich text", FieldType::RichText),
];
const EDITING: [(&str, FieldEditing); 4] = [
    ("editable", FieldEditing::Editable),
    ("computed", FieldEditing::Computed),
    ("computed for display", FieldEditing::ComputedForDisplay),
    ("computed when composed", FieldEditing::ComputedWhenComposed),
];
const FORMULAS: [(&str, FieldFormula); 3] = [
    ("default value", FieldFormula::DefaultValue),
    ("input translation", FieldFormula::InputTranslation),
    ("input validation", FieldFormula::InputValidation),
];

const TEXT_HEADING: &str = "---- text ----";
const FIELDS_HEADING: &str = "---- fields ----";
/// Designer does not allow longer names.
const MAX_NAME: usize = 32;

const PARAGRAPH: u16 = 0x81;
const STYLE: u16 = 0x83;
const BEGIN: u16 = 0xDD;
const END: u16 = 0xDE;
const COLOR: u16 = 0xD2;
const TEXT: u16 = 0xFF85;
const FIELD: u16 = 0xFF8A;
const FIELD_EXTENSION: u16 = 0xFFFE;

/// Where a field has the sizes of its parts, in the order of the parts.
const FIELD_SIZES: [usize; 6] = [18, 20, 24, 26, 28, 30];
const FIELD_PARTS: usize = 32;
const NAME_SIZE: usize = 26;
/// Flags of a field.
const SHOWN_ONLY: (usize, usize) = (0x108, 0x100);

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

/// The formulas of fields that a text has in sections of their own, and the text
/// without those that are new.
pub(crate) type NewSections = Vec<(String, FieldFormula, String)>;

pub(crate) fn take_new_formulas(
    source: &DesignSource,
    text: &str,
) -> std::result::Result<(String, NewSections), String> {
    let mut found = NewSections::new();
    if !matches!(source.kind, DesignKind::Form | DesignKind::Subform) {
        return Ok((text.to_owned(), found));
    }
    let present: Vec<String> = source.codes.iter().map(|c| c.heading()).collect();
    let mut rest = String::new();
    let mut is_new = false;
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("---- ");
        let heading = heading.and_then(|h| h.strip_suffix(" ----"));
        if let Some(heading) = heading {
            let code = heading.strip_prefix("field ");
            let code = code.and_then(|h| h.strip_suffix(" (formula)"));
            let code = code.and_then(|h| h.rsplit_once(", "));
            let code = code.and_then(|(name, event)| Some((name, known(&FORMULAS, event)?)));
            let code = code.filter(|_| !present.iter().any(|p| p == heading));
            is_new = code.is_some();
            if let Some((name, event)) = code {
                if found.iter().any(|f| same_field(&f.0, name) && f.1 == event) {
                    return Err(format!("the section '{heading}' is there twice"));
                }
                found.push((name.to_owned(), event, String::new()));
                continue;
            }
        }
        match found.last_mut().filter(|_| is_new) {
            Some(section) => section.2 += line,
            None => rest += line,
        }
    }
    for (name, event, text) in &mut found {
        *text = text.trim_end().to_owned();
        if text.trim().is_empty() {
            let event = name_of(&FORMULAS, event);
            return Err(format!("field {name}, {event}: the formula is missing"));
        }
    }
    Ok((rest, found))
}

/// The head of a text, its lines of text and those of the fields.
struct Sections<'a> {
    head: String,
    text: Option<Vec<&'a str>>,
    fields: Option<Vec<&'a str>>,
}

fn sections(text: &str) -> Sections<'_> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let text = lines.iter().position(|l| *l == TEXT_HEADING);
    let fields = lines.iter().rposition(|l| *l == FIELDS_HEADING);
    let fields = fields.filter(|f| text.map_or(true, |t| t < *f));
    let head = text.or(fields).unwrap_or(lines.len());
    Sections {
        head: lines[..head].join("\n"),
        text: text.map(|t| lines[t + 1..fields.unwrap_or(lines.len())].to_vec()),
        fields: fields.map(|f| lines[f + 1..].to_vec()),
    }
}

/// The lines that were added, each with the number of present ones before it.
/// Empty lines do not count.
fn added<'a>(old: &[&str], new: &[&'a str]) -> std::result::Result<Vec<(usize, &'a str)>, String> {
    let mut at = 0;
    let mut out = Vec::new();
    for line in new {
        let filled = old[at..].iter().position(|l| !l.is_empty());
        if old.get(at) == Some(line) {
            at += 1;
        } else if let Some(empty) = filled.filter(|n| old[at + n] == *line) {
            at += empty + 1;
        } else if !line.trim().is_empty() {
            out.push((at, *line));
        }
    }
    let mut missing = old[at..].iter().filter(|l| !l.trim().is_empty());
    match missing.next() {
        Some(line) => Err(format!(
            "the line '{line}' is missing or was changed; lines can only be added"
        )),
        None => Ok(out),
    }
}

/// Compares the texts of a form without its formulas and scripts, and finds what
/// was added.
pub(crate) fn compare(
    source: &DesignSource,
    old: &str,
    new: &str,
    formulas: NewSections,
) -> std::result::Result<FormChanges, String> {
    let is_same = same_text(old, new);
    if is_same && formulas.is_empty() {
        return Ok(FormChanges::default());
    }
    let has_fields = matches!(source.kind, DesignKind::Form | DesignKind::Subform);
    let (old, new) = (sections(old), sections(new));
    if !has_fields && source.kind != DesignKind::Page || !same_text(&old.head, &new.head) {
        return Err(match has_fields {
            true => {
                "only formulas and scripts can be changed, and lines and fields added, in \
                     their sections"
            }
            false => "only formulas and scripts can be changed, in their sections",
        }
        .into());
    }
    for (heading, old, new) in [
        (TEXT_HEADING, &old.text, &new.text),
        (FIELDS_HEADING, &old.fields, &new.fields),
    ] {
        if old.is_some() && new.is_none() {
            return Err(format!("the line '{heading}' is missing"));
        }
    }
    let lines = |section: Option<Vec<_>>| section.unwrap_or_default();
    let new_fields = added(&lines(old.fields), &lines(new.fields))?;
    if !has_fields && !new_fields.is_empty() {
        return Err("a page cannot have fields".into());
    }
    let mut fields = Vec::new();
    let mut after = None;
    for (at, line) in new_fields {
        if line.starts_with(' ') {
            let last = fields.last_mut().filter(|_| after == Some(at));
            let detail = line.trim_start().strip_prefix("description: ");
            let (Some(field), Some(text)) = (last, detail) else {
                return Err(format!(
                    "'{}' cannot be added; a new field can only have a line with 'description: '",
                    line.trim()
                ));
            };
            let field: &mut NewField = field;
            field.description = text.trim().to_owned();
            continue;
        }
        after = Some(at);
        let field = new_field(line)?;
        let names = source.fields.iter().map(|f| &f.name);
        let mut names = names.chain(fields.iter().map(|f| &f.name));
        if names.any(|n| same_field(n, &field.name)) {
            return Err(format!("the field {} is there twice", field.name));
        }
        fields.push(field);
    }

    let mut others = Vec::new();
    for (name, event, text) in formulas {
        let heading = format!("field {name}, {}", name_of(&FORMULAS, &event));
        let (data_type, editing) = match fields.iter().find(|f| f.name == name) {
            Some(field) => (
                name_of(&TYPES, &field.data_type),
                name_of(&EDITING, &field.editing),
            ),
            None => {
                let field = source.fields.iter().find(|f| f.name == name);
                let field = field.ok_or_else(|| {
                    format!("{heading}: the section 'fields' has no line for this field")
                })?;
                (field.data_type, field.editing)
            }
        };
        if event != FieldFormula::DefaultValue
            && (editing != "editable" || data_type == "rich text")
        {
            return Err(format!(
                "{heading}: only editable fields can have it, and not those with rich text"
            ));
        }
        match fields.iter_mut().find(|f| f.name == name) {
            Some(field) => field.formulas.push((event, text)),
            None => others.push((name, event, text)),
        }
    }
    for field in &mut fields {
        field.formulas.sort_by_key(|f| f.0);
        let has_value = field.formulas.first().map(|f| f.0) == Some(FieldFormula::DefaultValue);
        if field.editing != FieldEditing::Editable && !has_value {
            return Err(format!(
                "the field {0} is computed and needs a formula, in a section with the line \
                 '---- field {0}, default value (formula) ----'",
                field.name
            ));
        }
    }

    let mut out = Vec::new();
    for (after, line) in added(&lines(old.text), &lines(new.text))? {
        out.push(NewLine {
            after: after.min(source.text.lines().count()),
            parts: parts_of(line, source, &mut fields)?,
        });
    }
    if let Some(field) = fields.first() {
        return Err(format!(
            "the field {0} has no place: add a line with [{0}] in the section 'text'",
            field.name
        ));
    }
    Ok(FormChanges {
        lines: out,
        formulas: others,
    })
}

/// A line such as `Total: number, computed`.
fn new_field(line: &str) -> std::result::Result<NewField, String> {
    let Some((name, rest)) = line.split_once(": ") else {
        return Err(format!(
            "'{line}' is no field; a line such as 'Total: number, editable' is expected"
        ));
    };
    let is_letter = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let starts = name.starts_with(|c: char| is_letter(c) && !c.is_numeric());
    let size = encode_text(name, name).map_or(usize::MAX, |n| n.len());
    if !starts || !name.chars().all(|c| is_letter(c) || c == '.') || size > MAX_NAME {
        return Err(format!(
            "'{name}' cannot be the name of a field: at most {MAX_NAME} letters, digits, _ and $"
        ));
    }
    let (data_type, editing) = rest.split_once(", ").unwrap_or((rest, ""));
    let data_type = known(&TYPES, data_type.trim()).ok_or_else(|| {
        let types = TYPES.map(|t| t.0).join(", ");
        format!("field {name}: a new field can have the types {types}")
    })?;
    let editing = known(&EDITING, editing.trim()).ok_or_else(|| {
        let kinds = EDITING.map(|t| t.0).join(", ");
        format!("field {name}: after the type and a comma, one of these is expected: {kinds}")
    })?;
    use FieldEditing::{Computed, Editable};
    if data_type == FieldType::RichText && ![Editable, Computed].contains(&editing) {
        return Err(format!(
            "field {name}: rich text can only be editable or computed"
        ));
    }
    Ok(NewField {
        name: name.to_owned(),
        data_type,
        editing,
        description: String::new(),
        formulas: Vec::new(),
    })
}

/// Takes the fields that the line has out of the list.
fn parts_of(
    line: &str,
    source: &DesignSource,
    fields: &mut Vec<NewField>,
) -> std::result::Result<Vec<LinePart>, String> {
    if line.starts_with("| ") {
        return Err(format!("'{line}': tables cannot get new cells"));
    }
    let mut out = Vec::new();
    let mut rest = line;
    while let Some((before, name, after)) = rest.split_once('[').and_then(|(before, rest)| {
        let (name, after) = rest.split_once(']')?;
        Some((before, name, after))
    }) {
        let Some(at) = fields.iter().position(|f| f.name == name) else {
            let is_present = source.fields.iter().any(|f| same_field(&f.name, name));
            return Err(match is_present {
                true => format!("[{name}]: the form has this field already"),
                false => format!(
                    "[{name}]: brackets are for new fields, and the section 'fields' has no \
                     other line '{name}: text, editable' or similar"
                ),
            });
        };
        if !before.is_empty() {
            out.push(LinePart::Text(before.to_owned()));
        }
        out.push(LinePart::Field(fields.remove(at)));
        rest = after;
    }
    if !rest.is_empty() {
        out.push(LinePart::Text(rest.to_owned()));
    }
    Ok(out)
}

/// Add lines with text and fields to forms, subforms and pages, given by their
/// note IDs, and formulas to fields that have none.
///
/// A new line has the paragraph style, font and color of the one before it. So
/// it is hidden with it, if the style has a formula for that. The signature is removed.
///
/// Returns an error, and never a partial result, if a place is in a table, section
/// or hotspot or a formula cannot be compiled. Only ODS 55 can be written.
pub fn change_forms(
    db: &Database,
    forms: &[(u32, FormChanges)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "form")?;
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
        let names = db.bucket_descriptor_block()?;
        let items = db.note_items(&note);
        let named = |i: &NoteItem<'_>, wanted: &str| {
            let name = names.as_ref().and_then(|n| n.name(i.name_id));
            name.is_some_and(|n| n.eq_ignore_ascii_case(wanted))
        };
        let bodies = items.iter().enumerate().filter(|i| named(i.1, "$Body"));
        let bodies: Vec<(usize, &[u8])> = bodies.map(|(i, item)| (i, item.data())).collect();
        let body = Body::read(&source.title, &bodies)?;
        let mut edits = body.new_lines(&source, &changes.lines, locale, changed)?;
        let mut formulas: BTreeMap<&str, Vec<(FieldFormula, &str)>> = BTreeMap::new();
        for (name, event, text) in &changes.formulas {
            formulas.entry(name).or_default().push((*event, text));
        }
        for (name, formulas) in &formulas {
            edits.push(body.new_formulas(&source.title, name, formulas, locale, changed)?);
        }

        // The last one first, so that the numbers and places still fit.
        let mut new: BTreeMap<usize, Vec<Vec<u8>>> = BTreeMap::new();
        for (item, data) in &bodies {
            let mut edits: Vec<&Edit> = edits.iter().filter(|e| e.item == *item).collect();
            if edits.is_empty() {
                continue;
            }
            edits.sort_by_key(|e| e.start);
            let mut data = data.to_vec();
            for edit in edits.iter().rev() {
                data.resize(data.len().max(edit.start), 0);
                data.splice(edit.start..edit.start + edit.len, edit.data.clone());
            }
            // It is split if it is too long for one item.
            new.insert(*item, rich_text(&source.title, &data, &[])?);
        }
        let bodies: Vec<(usize, Vec<u8>)> = bodies
            .iter()
            .map(|(i, data)| (*i, new.get(i).map_or(data.to_vec(), |n| n.concat())))
            .collect();
        let bodies: Vec<(usize, &[u8])> = bodies.iter().map(|(i, d)| (*i, &d[..])).collect();
        let body = Body::read(&source.title, &bodies)?;
        if let Some(at) = items.iter().position(|i| named(i, "$Fields")) {
            let kind = names.as_ref();
            let kind = kind.map_or(FieldKind::Unknown, |n| n.field_kind(items[at].name_id));
            if items[at].effective_kind(kind) == FieldKind::TextList {
                let listed = list_of(items[at].data());
                if let Some(list) = body.new_list(&source.title, listed, &changes.lines)? {
                    let list: Vec<&str> = list.iter().map(String::as_str).collect();
                    let list = encode_value("$Fields", FieldValue::TextList(&list))?;
                    new.insert(at, list.values);
                }
            }
        }
        let mut record = Record::read(db, &note, &source.title)?;
        record.count_version(changed);
        for (item, parts) in new.into_iter().rev() {
            record.replace_at(item, &source.title, parts)?;
        }
        record.take_items(&["$Signature"]);
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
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

/// New data for a place in an item.
struct Edit {
    item: usize,
    start: usize,
    len: usize,
    data: Vec<u8>,
}

struct Part<'a> {
    item: usize,
    start: usize,
    signature: u16,
    bytes: &'a [u8],
    body: &'a [u8],
    /// The length with the byte that fills it up.
    len: usize,
    /// Whether it is outside of tables, sections and hotspots.
    is_outside: bool,
}

/// How the text or the fields of a paragraph look.
#[derive(Clone)]
struct Look {
    font: [u8; 4],
    /// Records with other colors.
    colors: Vec<u8>,
}

struct Body<'a> {
    parts: Vec<Part<'a>>,
}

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
                    len: end.min(data.len()) - start,
                    signature: record.signature,
                    bytes: record.bytes,
                    body: record.body,
                    is_outside: nesting.is_outside(),
                });
            }
        }
        Ok(Self { parts })
    }

    fn new_lines(
        &self,
        source: &DesignSource,
        lines: &[NewLine],
        locale: &Locale,
        changed: Timedate,
    ) -> Result<Vec<Edit>> {
        let title = &source.title;
        let total = source.text.lines().count();
        let mut out = Vec::new();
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
            let place = source.places.iter().find(|p| fits(p.lines));
            let place = place.ok_or_else(|| {
                fail("the place is in a table, a section, a hotspot or a paragraph")
            })?;
            let is_before = |p: &Part<'_>| (p.item, p.start) < (place.item, place.start);
            let at = self.parts.partition_point(is_before);
            let (before, behind) = self.parts.split_at(at);
            let is_style = |p: &&Part<'_>| p.is_outside && p.signature == STYLE;
            let label = self.look(at, TEXT);
            let field = self.look(at, FIELD);
            let default = Look {
                font: [1, 0, 0, 10],
                colors: Vec::new(),
            };
            let label = label.or(field.clone()).unwrap_or(default);
            let field = field.unwrap_or(label.clone());

            let mut contents = Vec::new();
            for line in lines.iter().filter(|l| l.after == after) {
                contents.push(new_contents(title, line, &label, &field, locale, changed)?);
            }
            let paragraph = short(PARAGRAPH, &[]);
            let (item, start, data) = match before.iter().rfind(is_style) {
                Some(style) => {
                    let new = |c: &Vec<u8>| [&paragraph[..], style.bytes, c].concat();
                    let data: Vec<_> = contents.iter().map(new).collect();
                    // The last record may not be filled up.
                    (place.item, place.start.next_multiple_of(2), data)
                }
                None => {
                    // The first paragraph has the definitions of the styles in front of its own.
                    let style = behind.iter().find(is_style);
                    let style = style
                        .ok_or_else(|| fail("everything is in a table, a section or a hotspot"))?;
                    let new = |c: &Vec<u8>| [style.bytes, c, &paragraph].concat();
                    (style.item, style.start, contents.iter().map(new).collect())
                }
            };
            out.push(Edit {
                item,
                start,
                len: 0,
                data: data.concat(),
            });
        }
        Ok(out)
    }

    /// How the text or fields look in the paragraph before this place, or else in
    /// the nearest one that has some, those before the place first.
    fn look(&self, at: usize, signature: u16) -> Option<Look> {
        let is_paragraph = |p: &Part<'_>| p.is_outside && p.signature == PARAGRAPH;
        let has = |p: &Part<'_>| {
            let has_font = match p.signature {
                TEXT => p.body.len() > 4,
                FIELD => p.body.len() >= FIELD_PARTS,
                _ => false,
            };
            p.is_outside && p.signature == signature && has_font
        };
        let found = self.parts[..at].iter().rposition(has).map(|last| {
            // The first one of its paragraph.
            let start = self.parts[..last].iter().rposition(is_paragraph);
            let start = start.unwrap_or(0);
            start + self.parts[start..].iter().position(has).unwrap_or(0)
        });
        let after = || Some(at + self.parts[at..].iter().position(has)?);
        let found = found.or_else(after)?;
        let body = self.parts[found].body;
        let font = match signature {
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
        Some(Look {
            font: font.try_into().ok()?,
            colors: colors.flat_map(|p| p.bytes.iter().copied()).collect(),
        })
    }

    /// Give a field formulas that it does not have.
    fn new_formulas(
        &self,
        title: &str,
        name: &str,
        formulas: &[(FieldFormula, &str)],
        locale: &Locale,
        changed: Timedate,
    ) -> Result<Edit> {
        let fields = self.parts.iter().filter(|p| p.signature == FIELD);
        let mut fields = fields.filter(|p| field_name(p.body).as_deref() == Some(name));
        let (Some(field), None) = (fields.next(), fields.next()) else {
            let detail = format!("the field {name} is not there exactly once");
            return Err(refuse(title, detail));
        };
        let mut body = field.body.to_vec();
        for (event, text) in formulas {
            let formula = compile(title, name, *event, text, locale, changed)?;
            let number = *event as usize;
            let sizes = FIELD_SIZES[..number].iter();
            let start = FIELD_PARTS + sizes.map(|s| u16_of(&body, *s)).sum::<usize>();
            if u16_of(&body, FIELD_SIZES[number]) != 0 || start > body.len() {
                let event = name_of(&FORMULAS, event);
                let detail = format!("field {name}: its {event} is there, but not readable");
                return Err(refuse(title, detail));
            }
            put_size(title, &mut body, number, formula.len())?;
            body.splice(start..start, formula);
        }
        Ok(Edit {
            item: field.item,
            start: field.start,
            len: field.len,
            data: long(title, FIELD, &body)?,
        })
    }

    /// The list of the names of the fields with the new ones, if there are some.
    ///
    /// Designer lists the fields that are stored, the last one of the form first.
    /// The import of DXL lists all in the order of the form.
    ///
    /// The form has the new fields already.
    fn new_list(
        &self,
        title: &str,
        mut list: Vec<String>,
        lines: &[NewLine],
    ) -> Result<Option<Vec<String>>> {
        let new = lines.iter().flat_map(|l| &l.parts).filter_map(|p| match p {
            LinePart::Field(field) => Some(field),
            LinePart::Text(_) => None,
        });
        let new: Vec<&NewField> = new.collect();
        if let Some(field) = new
            .iter()
            .find(|f| list.iter().any(|l| same_field(l, &f.name)))
        {
            let detail = format!("the form has a field {} already, in a subform", field.name);
            return Err(refuse(title, detail));
        }
        let fields = self.parts.iter().filter(|p| p.signature == FIELD);
        let fields = fields.filter_map(|p| Some((field_name(p.body)?, u16_of(p.body, 0))));
        let fields: Vec<(String, usize)> = fields.collect();
        let place = |list: &[String], name: &str| list.iter().position(|l| l == name);
        let places = fields.iter().filter_map(|f| place(&list, &f.0));
        let places: Vec<usize> = places.collect();
        let is_reversed = places.first() > places.last();
        let is_new = |name: &str| new.iter().any(|f| f.name == name);
        let is_shown_only = |flags: usize| flags & SHOWN_ONLY.0 == SHOWN_ONLY.1;
        let is_omitted = |f: &(String, usize)| {
            is_shown_only(f.1) && !is_new(&f.0) && place(&list, &f.0).is_none()
        };
        let without_shown = is_reversed || fields.iter().any(is_omitted);
        let old = list.len();
        for (i, (name, flags)) in fields.iter().enumerate() {
            if !is_new(name) || is_shown_only(*flags) && without_shown {
                continue;
            }
            let before = fields[..i].iter().rev();
            let before = before.filter_map(|f| place(&list, &f.0)).next();
            let at = match (before, is_reversed) {
                (Some(before), true) => before,
                (Some(before), false) => before + 1,
                (None, true) => list.len(),
                (None, false) => 0,
            };
            list.insert(at, name.clone());
        }
        Ok((list.len() > old).then_some(list))
    }
}

fn field_name(body: &[u8]) -> Option<String> {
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

fn compile(
    title: &str,
    name: &str,
    event: FieldFormula,
    text: &str,
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    let formula = Formula::parse(text, locale).map_err(|e| e.to_string());
    let formula = formula.and_then(|f| f.compile(locale, changed).map_err(|e| e.to_string()));
    let event = name_of(&FORMULAS, &event);
    formula.map_err(|e| refuse(title, format!("field {name}, {event} (formula): {e}")))
}

/// The records of a line after its style.
fn new_contents(
    title: &str,
    line: &NewLine,
    label: &Look,
    field: &Look,
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for part in &line.parts {
        match part {
            LinePart::Text(text) => {
                let body = [&label.font[..], &encode_text(title, text)?].concat();
                let text = long(title, TEXT, &body)?;
                out.extend(match label.colors.is_empty() {
                    true => text,
                    false => enclosed(TEXT, &[&text, &label.colors]),
                });
            }
            LinePart::Field(new) => {
                let mut more = vec![0; 76];
                if new.data_type == FieldType::Time {
                    more.truncate(44);
                    more.extend(TIME_FORMAT);
                }
                let more = long(title, FIELD_EXTENSION, &more)?;
                let record = new_record(title, new, &field.font, locale, changed)?;
                out.extend(enclosed(FIELD, &[&more, &record, &field.colors]));
            }
        }
    }
    Ok(out)
}

fn new_record(
    title: &str,
    field: &NewField,
    font: &[u8; 4],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    use FieldEditing::*;
    use FieldType::*;
    let is_rich = field.data_type == RichText;
    let editing = match field.editing {
        Editable if is_rich => 0x02,
        _ if is_rich => 0,
        Editable => 0x0A,
        Computed => 0x108,
        ComputedForDisplay => 0x100,
        ComputedWhenComposed => 0,
    };
    let (kind, flags) = match field.data_type {
        Text => (0x500, 0),
        Number => (0x300, 0),
        Time => (0x400, 0),
        Names => (0x500, 4),
        Authors => (0x700, 4),
        Readers => (0x500, 0x14),
        RichText => (1, 0),
    };
    let separators: u16 = match field.data_type {
        RichText => 0,
        Number | Time | Authors => 0x3000,
        _ if field.editing == Editable => 0x3000,
        _ => 0,
    };
    let mut body = vec![0; FIELD_PARTS];
    for (at, value) in [(0, 0x80 | editing | flags), (2, kind), (4, separators)] {
        body[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    body[14..18].copy_from_slice(font);
    for (event, text) in &field.formulas {
        let formula = compile(title, &field.name, *event, text, locale, changed)?;
        put_size(title, &mut body, *event as usize, formula.len())?;
        body.extend(formula);
    }
    for (number, text) in [(3, &field.name), (4, &field.description)] {
        let text = match text.is_empty() {
            true => Vec::new(),
            false => encode_text(title, text)?,
        };
        put_size(title, &mut body, number, text.len())?;
        body.extend(text);
    }
    long(title, FIELD, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::insert_own_note;
    use crate::{create_database, design_text_changes};
    use nsf_core::{NoteClass, ITEM_SUMMARY};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn field(name: &str, editing: FieldEditing) -> Vec<u8> {
        let new = NewField {
            name: name.into(),
            data_type: FieldType::Text,
            editing,
            description: String::new(),
            formulas: Vec::new(),
        };
        new_record("", &new, &[1, 0, 0, 9], &Locale::us(), TIME).unwrap()
    }

    /// A form with a title, a field in a table and two fields after it.
    fn form(kind: &[u8], list: &[&str]) -> (Vec<u8>, u32) {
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
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    fn source(raw: &[u8], id: u32) -> DesignSource {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        db.design_source(&note).unwrap()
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

    fn change(raw: &[u8], id: u32, text: &str) -> Result<Vec<u8>> {
        let changes = design_text_changes(&source(raw, id), None, text)?;
        assert!(changes.codes.is_empty());
        let db = Database::open(raw).unwrap();
        change_forms(&db, &[(id, changes.form)], &Locale::us(), TIME)
    }

    const FORM: &str = "title: Form\n\n---- text ----\nTitle\n[subform: S]\nCell [A]\n\
        B: [B] [C]\n\n---- fields ----\nA: text, editable\nB: text, editable\nC: text, computed for display\n";

    #[test]
    fn lines_and_fields_are_added() {
        let (raw, id) = form(b"C", &["B", "A"]);
        assert_eq!(source(&raw, id).text(None), FORM);
        let unchanged = change(&raw, id, &FORM.replace('\n', "\r\n")).unwrap();
        assert_eq!(source(&unchanged, id).text(None), FORM);

        let edited = "title: Form\n\n---- text ----\nTop\nSecond\nTitle\nDate: [D] to [Größe]!\n\
            [subform: S]\nCell [A]\nAfter\nB: [B] [C]\nEnd: [Who]\n\n---- fields ----\n\
            D: date/time, editable\nGröße: number, computed\n    description: how big\n\
            A: text, editable\nB: text, editable\nC: text, computed for display\n\
            Who: names, computed for display\n\n\
            ---- field Größe, default value (formula) ----\n1 + 1\n\n\
            ---- field A, default value (formula) ----\n\"a\"\n\n\
            ---- field A, input validation (formula) ----\n@Success\n\n\
            ---- field Who, default value (formula) ----\n@UserName\n";
        let new = change(&raw, id, edited).unwrap();
        let text = source(&new, id).text(None);
        let (head, codes) = text.split_once("\n---- field D").unwrap_or((&text, ""));
        assert_eq!(codes, "");
        // The fields are now in the order of the text.
        let expected = [
            "\nTop\nSecond\nTitle\nDate: [D] to [Größe]!\n[subform: S]\nCell [A]\nAfter\nB: [B] [C]\nEnd: [Who]\n",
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

    #[test]
    fn other_changes_are_refused() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        let error = |from: &str, to: &str| {
            let edited = FORM.replace(from, to);
            assert_ne!(edited, FORM);
            change(&raw, id, &edited).unwrap_err().to_string()
        };
        let fields = |line: &str| error("\nA: text", &format!("\n{line}\nA: text"));
        for (message, expected) in [
            (
                error("title: Form", "title: X"),
                "only formulas and scripts",
            ),
            (error("Title\n", "Other\n"), "the line 'Title' is missing"),
            (
                error("B: text, editable\n", ""),
                "the line 'B: text, editable' is missing",
            ),
            (
                error("---- fields ----\n", ""),
                "'---- fields ----' is missing",
            ),
            (
                error("Title\n", "Title\n[X]\n"),
                "[X]: brackets are for new fields",
            ),
            (
                error("Title\n", "Title\n[b]\n"),
                "[b]: the form has this field already",
            ),
            (
                error("Title\n", "Title\n| x\n"),
                "tables cannot get new cells",
            ),
            (fields("X: text, editable"), "the field X has no place"),
            (fields("a: text, editable"), "the field a is there twice"),
            (
                fields("X: color, editable"),
                "a new field can have the types",
            ),
            (fields("X: text"), "after the type and a comma"),
            (
                fields("X: rich text, computed for display"),
                "rich text can only be",
            ),
            (fields("X: text, computed"), "needs a formula"),
            (
                fields("1X: text, editable"),
                "cannot be the name of a field",
            ),
            (fields("X"), "'X' is no field"),
            (fields("    choice: a"), "'choice: a' cannot be added"),
            (
                error(
                    "\nA: text, editable\n",
                    "\nA: text, editable\n    description: x\n",
                ),
                "'description: x' cannot be added",
            ),
        ] {
            assert!(message.contains(expected), "{message}\n{expected}");
        }
        for (heading, code, expected) in [
            ("X, default value", "1", "has no line for this field"),
            ("A, default value", "", "the formula is missing"),
            (
                "A, default value",
                "1 +",
                "field A, default value (formula)",
            ),
            ("C, input translation", "C", "only editable fields"),
        ] {
            let text = format!("{FORM}\n---- field {heading} (formula) ----\n{code}\n");
            let message = change(&raw, id, &text).unwrap_err().to_string();
            assert!(message.contains(expected), "{message}\n{expected}");
        }
    }

    #[test]
    fn places_in_tables_are_refused() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        let mut db_source = source(&raw, id);
        let lines: Vec<usize> = db_source.places.iter().map(|p| p.lines).collect();
        assert_eq!(lines, [0, 1, 3, 4]);
        db_source.places.remove(2);
        let edited = FORM.replace("Cell [A]\n", "Cell [A]\nx\n");
        let changes = design_text_changes(&db_source, None, &edited).unwrap();
        let db = Database::open(&raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let bodies = db.note_items(&note);
        let body = Body::read("", &[(3, bodies[3].data())]).unwrap();
        let edits = body.new_lines(&db_source, &changes.form.lines, &Locale::us(), TIME);
        let message = edits.err().unwrap().to_string();
        assert!(message.contains("after the line 'Cell [A]'"), "{message}");
    }
}

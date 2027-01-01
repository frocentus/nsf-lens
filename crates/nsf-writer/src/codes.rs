//! Change the formulas and scripts of forms, pages, views and other design
//! elements, where they are stored.

use std::collections::{BTreeMap, HashSet};

use nsf_core::{
    decode_lmbcs, encode_lmbcs, walk_cd, ActionBar, CdRecord, CodeLanguage, Database, DesignCode,
    DesignHead, DesignKind, DesignSource, FieldKind, Formula, Locale, NoteItem, ResolvedNote,
    Result, Timedate, ViewDesign,
};

use crate::action_lines::{can_have_actions, take_actions, ActionChanges};
use crate::agents::check_agent_text;
use crate::design::design_changed;
use crate::edit::{check_version, next_time, put_u32, refuse, store_in, u16_of, Image};
use crate::element::own_script;
use crate::events::{take_new_events, NewEvent};
use crate::form_lines::{
    check_header, compare, has_field_line, header_look, is_code_of_piece, is_same_end, take_header,
    take_hide_formulas, take_new_sections, take_scripts_of_new_fields, take_styles, take_tables,
    FormChanges, NewSection, StyleChanges, TableChange,
};
use crate::form_options::{
    check_image_formula, take_image_formula, take_options, NewOptions, IMAGE_FORMULA,
};
use crate::frames::{take_frames, FrameChanges};
use crate::head::Taken;
use crate::item_codes::{
    check_events, check_headings, is_item, object_of, take_item_codes, ItemCodes,
};
use crate::links::{replace_formulas, stored_formulas, with_own_database};
use crate::lotusscript::designer_source_of;
use crate::outline::{replace_formula, take_entries, EntryChanges};
use crate::properties::parse_properties;
use crate::record::Record;
use crate::reencode_nibble_layer;
use crate::scripts::{encode_lotusscript, script_parts};
use crate::simple_actions;
use crate::view_formulas::ViewFormulas;

// Records with formulas.
const FIELD: u16 = 0xFF8A;
const FIELD_EXTENSION: u16 = 0xFFFE;
const HTML_ATTRIBUTES: u16 = 0xFFB0;
const STYLE_FORMULA: u16 = 0xFFBB;
/// The name of what an embedded element shows.
const ELEMENT_LINK: u16 = 0xFF71;
pub(crate) const HOTSPOTS: [u16; 2] = [0xFFA9, 0xFFAD];
pub(crate) const COMPILED_SCRIPT: u16 = 0xFFB1;
const LINK: u16 = 0xFF7E;
const RESOURCES: [u16; 3] = [0xFFF6, 0xFF71, 0xFF78];
const TARGET_FRAME: u16 = 0xFFF2;
const EMBEDDED_VIEW: u16 = 0xFFED;
const FRAME: u16 = 0xFFF1;
pub(crate) const ACTION: u16 = 0xFFBE;
const ACTION_EXTENSION: u16 = 0xFF5E;
pub(crate) const EVENT: u16 = 0xFFF9;
pub(crate) const CLIENT_EVENT: u16 = 0xFF66;
/// The records with the script of such an event.
pub(crate) const EVENT_DATA: u16 = 0xFFDC;
pub(crate) const CLIENT_EVENT_DATA: u16 = 0xFF65;

const HOTSPOT_SIGNED: usize = 0x1_0000;
const HOTSPOT_FLAGS: usize = 2;
const HOTSPOT_SIZE: usize = 6;
const HOTSPOT_DATA: usize = 8;

const ACTION_TITLE_SIZE: usize = 10;
const ACTION_HIDE_SIZE: usize = 12;
const ACTION_TITLE: usize = 18;

const EVENT_SIZE: usize = 8;
const EVENT_LEN: usize = 28;

/// Notes has at most 64 KB in an item.
const MAX_VALUE: usize = 64_000;

/// The actions of an element, and the same for older clients.
pub(crate) const ACTIONS: &str = "$V5ACTIONS";
const OLD_ACTIONS: &str = "$ACTIONS";
/// The entries of an outline.
const ENTRIES: &str = "$SiteMapList";

/// What is different in the edited text of a design element.
#[derive(Debug, Clone, Default)]
pub struct TextChanges {
    /// The formulas and columns of a view.
    pub view: ViewFormulas,
    /// The numbers of the codes in [`DesignSource::codes`] with their new text.
    pub codes: Vec<(usize, String)>,
    /// What was changed in the text and the fields of a form.
    pub form: FormChanges,
    /// How the text of a form should look after that, if it is different.
    pub styles: Option<StyleChanges>,
    /// Tables with other properties.
    pub tables: Vec<TableChange>,
    /// Properties of a form, subform or page with their new values.
    pub options: NewOptions,
    /// The actions that the element should have after that, if they are different.
    pub actions: Option<ActionChanges>,
    /// The frames that a frameset should have after that, if they are different.
    pub frames: Option<FrameChanges>,
    /// The entries that an outline should have after that, if they are different.
    pub entries: Option<EntryChanges>,
    /// The text of an agent, if its options, conditions or simple actions are different.
    pub agent: Option<String>,
    /// The text of the properties of the database, if they are different.
    pub properties: Option<String>,
    /// JavaScript for events that have none yet.
    pub events: Vec<NewEvent>,
    /// Formulas and scripts that are items and that are new or gone.
    pub items: ItemCodes,
    /// Names, comment, access and protection, if they are different.
    pub head: Option<DesignHead>,
}

impl TextChanges {
    pub fn is_empty(&self) -> bool {
        self.view.is_empty()
            && self.codes.is_empty()
            && self.form.is_empty()
            && self.styles.is_none()
            && self.tables.is_empty()
            && self.options.is_empty()
            && self.actions.is_none()
            && self.frames.is_none()
            && self.entries.is_none()
            && self.agent.is_none()
            && self.properties.is_none()
            && self.events.is_empty()
            && self.items.is_empty()
            && self.head.is_none()
    }
}

/// The text with the sections of the present formulas and scripts in their usual order. It is
/// another one if the numbers of hotspots and sections change.
fn in_order(source: &DesignSource, text: String) -> String {
    let headings = source
        .codes
        .iter()
        .map(|c| format!("---- {} ----", c.heading()));
    let headings: Vec<String> = headings.collect();
    let mut head = String::new();
    let mut found: Vec<(usize, String)> = Vec::new();
    for line in text.split_inclusive('\n') {
        if let Some(i) = headings.iter().position(|h| h == line.trim_end()) {
            found.push((i, String::new()));
        }
        found
            .last_mut()
            .map_or(&mut head, |f| &mut f.1)
            .push_str(line);
    }
    let numbers: Vec<usize> = found.iter().map(|f| f.0).collect();
    let is_unique = (1..headings.len()).all(|i| !headings[..i].contains(&headings[i]));
    if !is_unique || numbers.windows(2).all(|n| n[0] < n[1]) {
        return text;
    }
    let mut sorted = numbers.clone();
    sorted.sort_unstable();
    if sorted.windows(2).any(|n| n[0] == n[1]) {
        return text;
    }
    for (_, section) in &mut found {
        if !section.ends_with('\n') {
            section.push('\n');
        }
    }
    found.sort_by_key(|f| f.0);
    head + &found.into_iter().map(|f| f.1).collect::<String>()
}

/// Compares the text of a design element, as [`DesignSource::text`] returns it,
/// with an edited one.
///
/// Returns an error if something else was edited, and for tables with other rows or columns
/// (see [`has_other_tables`](crate::has_other_tables)).
pub fn design_text_changes(
    source: &DesignSource,
    view: Option<&ViewDesign>,
    edited: &str,
) -> Result<TextChanges> {
    let old = || source.text(view);
    let edited = &with_own_database(edited, old, source.replica_id.as_deref());
    let taken = Taken::read(source, edited)?;
    let changes = changes_below_head(source, view, &taken.text);
    Ok(TextChanges {
        head: taken.head.clone(),
        ..changes.map_err(|e| taken.fix(e))?
    })
}

fn changes_below_head(
    source: &DesignSource,
    view: Option<&ViewDesign>,
    edited: &str,
) -> Result<TextChanges> {
    let error = |detail: String| refuse(&source.title, detail);
    let fail = |detail: String| Err(error(detail));
    if matches!(source.kind, DesignKind::Frameset | DesignKind::Outline) {
        let edited = edited.replace("\r\n", "\n");
        let mut out = TextChanges::default();
        match source.kind {
            DesignKind::Frameset => out.frames = take_frames(source, &edited).map_err(error)?,
            _ => out.entries = take_entries(source, &edited).map_err(error)?,
        }
        return Ok(out);
    }
    if let Some(old) = &source.database {
        let new = parse_properties(old, edited).map_err(error)?;
        return Ok(TextChanges {
            properties: (new != *old).then(|| edited.to_owned()),
            ..TextChanges::default()
        });
    }
    if source.kind == DesignKind::Agent {
        let edited = edited.replace("\r\n", "\n");
        let is_changed = check_agent_text(source, &edited).map_err(error)?;
        return Ok(TextChanges {
            agent: is_changed.then_some(edited),
            ..TextChanges::default()
        });
    }
    let without_codes = DesignSource {
        codes: Vec::new(),
        styles: Vec::new(),
        tables: Vec::new(),
        actions: None,
        options: None,
        header_lines: None,
        ..source.clone()
    };
    let head = without_codes.text(view);
    let edited = edited.replace("\r\n", "\n");
    let (edited, header_end) = take_header(source, &edited).map_err(error)?;
    let (edited, hidden) = take_hide_formulas(source, &edited).map_err(error)?;
    let (edited, image_formula) = take_image_formula(source, &edited).map_err(error)?;
    let of_new_fields = take_scripts_of_new_fields(source, &edited).map_err(error)?;
    let (edited, of_new_fields) = of_new_fields;
    let (edited, events) = take_new_events(source, &edited).map_err(error)?;
    let (edited, mut items) = take_item_codes(source, &edited).map_err(error)?;
    let (edited, mut sections) = take_new_sections(source, &edited).map_err(error)?;
    sections.extend(of_new_fields);
    if let Some(name) = late_section(&edited) {
        if late_section(&source.text(view)).is_none() {
            return fail(format!(
                "the section '{name}' has to be in front of all sections with formulas and \
                 scripts, such as right behind the section 'text'"
            ));
        }
    }
    let actions = take_actions(source, &edited).map_err(error)?;
    let edited = actions.rest;
    if let Some(script) = own_script(source) {
        let heading = format!("---- {} ----", source.codes[script].heading());
        if edited.lines().any(|l| l.trim_end() == heading) {
            return fail("LotusScript: it is in a file of its own already".into());
        }
    }
    check_headings(source, &edited).map_err(error)?;
    let edited = in_order(source, edited);
    let is_done = |i: usize| {
        own_script(source) == Some(i)
            || can_have_actions(source)
                && source.action_codes.iter().any(|codes| codes.contains(&i))
    };
    let mut rest = &edited[..];
    let mut head_end = None;
    let mut parts: Vec<Option<&str>> = Vec::new();
    for (i, code) in source.codes.iter().enumerate() {
        if is_done(i) {
            parts.push(None);
            continue;
        }
        let heading = format!("---- {} ----", code.heading());
        let mut at = 0;
        let found = rest.split_inclusive('\n').find_map(|line| {
            at += line.len();
            (line.trim_end() == heading).then_some((at - line.len(), at))
        });
        let Some((start, end)) = found else {
            // That of a field, button or computed text can be removed.
            let is_piece = is_code_of_piece(&code.place);
            let mut kinds = ["field ", "button "].iter();
            let can_be_removed = is_piece
                || kinds.any(|p| code.place.starts_with(p))
                || code.heading() == IMAGE_FORMULA;
            // The formula for an image of the bar with the actions is checked there.
            let is_of_bar = code.place == ActionBar::PLACE;
            let is_needed = view.is_some() || !can_be_removed;
            if !is_item(source, code) && !is_of_bar && is_needed {
                return fail(format!("the line '{heading}' is missing"));
            }
            parts.push(None);
            continue;
        };
        match parts.iter_mut().flatten().last() {
            Some(last) => *last = &rest[..start],
            None => head_end = Some(start),
        }
        rest = &rest[end..];
        parts.push(Some(rest));
    }
    let new_head = &edited[..head_end.unwrap_or(edited.len())];
    let (new_head, tables) = take_tables(source, new_head).map_err(error)?;
    let (new_head, styles) = take_styles(source, &new_head, &hidden).map_err(error)?;
    let options = take_options(source, &new_head, image_formula.as_deref());
    let look = header_look(source, &new_head);
    let (new_head, mut options) = options.map_err(error)?;
    let header = check_header(source, &mut options, look, header_end);
    let header = header.map_err(error)?;
    let of_image = source.codes.iter().map(|c| c.heading() == IMAGE_FORMULA);
    let of_image: Vec<bool> = of_image.collect();
    let mut present = of_image.iter().zip(&parts);
    let has_formula = image_formula.is_some() || present.any(|(is, text)| *is && text.is_some());
    check_image_formula(source, &options, has_formula).map_err(error)?;
    let new_head = &new_head[..];
    // The script of a field that is gone is removed with it.
    let has_field = |code: &DesignCode| match code.place.strip_prefix("field ") {
        Some(field) => has_field_line(new_head, field),
        None => true,
    };
    let mut is_removed = vec![false; source.codes.len()];
    for (i, (code, text)) in source.codes.iter().zip(&parts).enumerate() {
        if text.is_none() && !is_done(i) && is_item(source, code) && has_field(code) {
            is_removed[i] = true;
            items.remove(source, code);
        }
    }
    check_events(source, &items).map_err(error)?;

    let mut out = TextChanges {
        styles,
        tables,
        options,
        actions: actions.changes,
        events,
        items,
        ..TextChanges::default()
    };
    if view.is_some() {
        out.view = ViewFormulas::from_text(&head, new_head)?;
    } else {
        let codes = source.codes.iter().zip(&parts).enumerate();
        let missing = codes
            .clone()
            .filter(|(i, (_, text))| text.is_none() && !is_done(*i) && !of_image[*i])
            .filter(|(i, (code, _))| !is_removed[*i] && code.place != ActionBar::PLACE);
        let missing: Vec<usize> = missing.map(|(i, _)| i).collect();
        let changed = codes
            .filter(|(_, (code, text))| text.is_some_and(|text| !same_text(&code.source, text)));
        let changed: Vec<usize> = changed.map(|(i, _)| i).collect();
        let changes = compare(source, &head, new_head, sections, &missing, &changed);
        let scripts;
        (out.form, out.codes, scripts) = changes.map_err(error)?;
        if !scripts.is_empty() {
            let scripts: String = scripts.iter().map(NewSection::lines).collect();
            let text = format!("{new_head}\n{scripts}");
            let (text, events) = take_new_events(source, &text).map_err(error)?;
            let (_, items) = take_item_codes(source, &text).map_err(error)?;
            out.events.extend(events);
            out.items.extend(items);
        }
        if !out.form.is_empty() || !is_same_end(source, header) {
            out.form.header = header;
        }
    }
    for (i, (code, text)) in source.codes.iter().zip(&parts).enumerate() {
        let Some(text) = text.filter(|text| !same_text(&code.source, text)) else {
            continue;
        };
        if text.trim().is_empty() {
            let heading = code.heading();
            return fail(format!("{heading}: the code is missing"));
        }
        out.codes.push((i, text.trim_end().to_owned()));
    }
    out.codes.extend(actions.codes);
    Ok(out)
}

/// A section with a list that is behind a formula or script, and would be a part of it.
fn late_section(text: &str) -> Option<&str> {
    let mut names = text.lines().filter_map(|line| {
        let name = line.trim_end().strip_prefix("---- ")?;
        name.strip_suffix(" ----")
    });
    names.find(|n| n.ends_with(" (formula)") || n.ends_with(" (LotusScript)"))?;
    let lists = [
        "styles",
        "text",
        "fields",
        "buttons",
        "images",
        "embedded elements",
        "hotspots",
        "sections",
        "tables",
    ];
    names.find(|n| lists.contains(n))
}

/// Some editors remove white space at the end of lines.
pub(crate) fn same_text(a: &str, b: &str) -> bool {
    let lines = |text: &str| -> Vec<String> {
        let lines = text.trim_end().lines();
        lines.map(|l| l.trim_end().to_owned()).collect()
    };
    lines(a) == lines(b)
}

/// Give design elements new formulas and scripts. Each has its note ID and
/// the numbers of the codes in [`DesignSource::codes`], with their new text.
///
/// Numbers and dates in the formulas follow `locale`, and JavaScript is not
/// checked. LotusScript is not compiled: [`compile_scripts`](crate::compile_scripts)
/// does that after all changes. The compiled code of the element is removed. The signature of the element is removed, as it no longer fits, and
/// that of a changed button.
///
/// Returns an error, and never a partial result, if a formula cannot be compiled
/// or a code is not of a kind that can be written. Only ODS 55 can be written.
pub fn replace_design_codes(
    db: &Database,
    elements: &[(u32, Vec<(usize, String)>)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let notes = db.enumerate_notes()?.notes;
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for (id, codes) in elements {
        let note = notes.iter().find(|n| n.rrv_identifier == *id);
        let note = note.filter(|n| !n.in_trash && !n.header.is_likely_deletion_stub());
        let source = note.and_then(|n| Some((n, db.design_source(n)?)));
        let (note, source) =
            source.ok_or_else(|| refuse("code", format!("note {id:X} is no design element")))?;
        if !seen.insert(id) {
            return Err(refuse(&source.title, "is given twice"));
        }
        if !codes.is_empty() {
            found.push((note, source, codes));
        }
    }
    if found.is_empty() {
        return reencode_nibble_layer(db, None);
    }

    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (note, source, codes)) in found.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let mut record = Record::read(db, note, &source.title)?;
        record.count_version(changed);
        for (item, parts) in new_items(db, note, source, codes, locale, changed)? {
            record.replace_at(item, &source.title, parts)?;
        }
        // Now the numbers of the items no longer matter.
        record.take_items(&["$Signature"]);
        let compiled = compiled_scripts(db, note, source, codes)?;
        let names: Vec<&str> = compiled.iter().map(|n| &n[..]).collect();
        record.take_items(&names);
        store_in(&mut image, note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// The names of the items with compiled LotusScript that no longer fit when
/// these codes change.
pub(crate) fn compiled_scripts(
    db: &Database,
    note: &ResolvedNote,
    source: &DesignSource,
    codes: &[(usize, String)],
) -> Result<Vec<String>> {
    let changed = codes.iter().filter_map(|c| source.codes.get(c.0));
    let mut changed = changed.filter(|c| c.language == CodeLanguage::LotusScript);
    let names = db.bucket_descriptor_block()?;
    let items = db.note_items(note);
    // Each shared action has compiled code of its own, with the number of the
    // action. Some cannot be compiled again without the form that has them.
    if source.kind == DesignKind::SharedActions {
        let named = |i: &NoteItem<'_>| names.as_ref()?.name(i.name_id).map(str::to_owned);
        let mut starts = Vec::new();
        for (i, item) in items.iter().enumerate() {
            if named(item).as_deref() == Some(ACTIONS) {
                let records = walk_cd(item.data()).records;
                let actions = records.iter().filter(|r| r.signature == ACTION);
                starts.extend(actions.map(|r| (i, offset(item.data(), r))));
            }
        }
        let places = changed.filter_map(|c| c.location);
        let numbers = places.map(|p| starts.partition_point(|s| *s <= (p.item, p.start)));
        return Ok(numbers.map(|n| format!("$SCRIPTOBJ_{}", n - 1)).collect());
    }
    match changed.next() {
        Some(_) => compiled_items(db, note),
        None => Ok(Vec::new()),
    }
}

/// The names of all items with compiled LotusScript.
pub(crate) fn compiled_items(db: &Database, note: &ResolvedNote) -> Result<Vec<String>> {
    let names = db.bucket_descriptor_block()?;
    let items = db.note_items(note);
    let named = items.iter().filter_map(|i| {
        let names = names.as_ref()?;
        let name = names.name(i.name_id)?;
        let kind = i.effective_kind(names.field_kind(i.name_id));
        let is_compiled =
            name.starts_with("$SCRIPTOBJ_") || name.starts_with('$') && name.ends_with("_O");
        (is_compiled && kind == FieldKind::Unknown).then(|| name.to_owned())
    });
    Ok(named.collect())
}

/// A piece of new data for a place in an item.
pub(crate) struct Change<'a> {
    code: &'a DesignCode,
    start: usize,
    len: usize,
    data: New,
}

#[derive(Clone)]
enum New {
    Formula(Vec<u8>),
    LotusScript(String),
    SimpleActions(Vec<u8>),
    /// The JavaScript of an event, which has several records.
    Event(String),
}

/// The items that change, the last one first, with their new data. That of rich
/// text can need more than one item.
fn new_items(
    db: &Database,
    note: &ResolvedNote,
    source: &DesignSource,
    codes: &[(usize, String)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<(usize, Vec<Vec<u8>>)>> {
    let names = db.bucket_descriptor_block()?;
    let items = db.note_items(note);
    let name = |i: &NoteItem<'_>| Some(names.as_ref()?.name(i.name_id)?.to_owned());
    let mut changes: BTreeMap<usize, Vec<Change<'_>>> = BTreeMap::new();
    for (index, text) in codes {
        let code = source.codes.get(*index);
        let code = code.ok_or_else(|| refuse(&source.title, format!("has no code {index}")))?;
        let fail = |detail: String| refuse(&source.title, format!("{}: {detail}", code.heading()));
        let Some(place) = code.location else {
            return Err(fail("this code cannot be written yet".into()));
        };
        let item = &items[place.item];
        let data = match code.language {
            CodeLanguage::SimpleAction => {
                let old = item.data().get(place.start..place.start + place.len);
                let new = simple_actions::encode(old.unwrap_or_default(), text, locale, changed);
                New::SimpleActions(new.map_err(fail)?)
            }
            CodeLanguage::Formula => {
                let formula = Formula::parse(text, locale).map_err(|e| fail(e.to_string()))?;
                let formula = formula.compile(locale, changed);
                New::Formula(formula.map_err(|e| fail(e.to_string()))?)
            }
            CodeLanguage::JavaScript if source.kind != DesignKind::ScriptLibrary => {
                New::Event(text.replace("\r\n", "\n"))
            }
            CodeLanguage::LotusScript => {
                let text = text.replace("\r\n", "\n");
                // That of an image belongs to its event, and not to the form.
                let object = object_of(source.kind, &code.place);
                let object = object.filter(|_| code.event.is_empty());
                New::LotusScript(designer_source_of(&text, object).map_err(fail)?)
            }
            _ => return Err(fail("this code cannot be written yet".into())),
        };
        // Older clients have a copy of the actions.
        if name(item).as_deref() == Some(ACTIONS) {
            let old = items.iter().enumerate();
            for (i, old) in old.filter(|i| name(i.1).as_deref() == Some(OLD_ACTIONS)) {
                if let Some(start) = same_place(item.data(), old.data(), place.start, place.len) {
                    changes.entry(i).or_default().push(Change {
                        code,
                        start,
                        len: place.len,
                        data: data.clone(),
                    });
                }
            }
        }
        changes.entry(place.item).or_default().push(Change {
            code,
            start: place.start,
            len: place.len,
            data,
        });
    }

    let mut out = Vec::new();
    for (index, mut changes) in changes.into_iter().rev() {
        changes.sort_by_key(|c| c.start);
        let item = &items[index];
        let kind = names
            .as_ref()
            .map_or(FieldKind::Unknown, |n| n.field_kind(item.name_id));
        let parts = match (item.effective_kind(kind), &changes[..]) {
            (kind, [change]) if change.len == item.data().len() => match (kind, &change.data) {
                (FieldKind::Formula, New::Formula(formula)) => vec![formula.clone()],
                (FieldKind::Text, New::LotusScript(text)) => encode_lotusscript(text),
                _ => Vec::new(),
            },
            (FieldKind::RichText, _) => rich_text(&source.title, item.data(), &changes)?,
            _ if name(item).as_deref() == Some(ENTRIES) => {
                let is_entries = |i: &NoteItem<'_>| name(i).as_deref() == Some(ENTRIES);
                let is_first = items.iter().position(is_entries) == Some(index);
                outline_item(&source.title, item.data(), is_first, &changes)?
            }
            _ => Vec::new(),
        };
        if parts.is_empty() {
            let heading = changes[0].code.heading();
            let detail = format!("{heading}: this code cannot be written yet");
            return Err(refuse(&source.title, detail));
        }
        out.push((index, parts));
    }
    Ok(out)
}

/// The entries of an outline with other formulas.
fn outline_item(
    title: &str,
    data: &[u8],
    is_first: bool,
    changes: &[Change<'_>],
) -> Result<Vec<Vec<u8>>> {
    let mut out = data.to_vec();
    for change in changes.iter().rev() {
        let heading = change.code.heading();
        let New::Formula(formula) = &change.data else {
            return Ok(Vec::new());
        };
        replace_formula(&mut out, is_first, change.start, change.len, formula)
            .ok_or_else(|| refuse(title, format!("{heading}: is stored in an unknown way")))?;
    }
    if out.len() > MAX_VALUE.max(data.len()) {
        return Err(refuse(title, "the entries need too much space"));
    }
    Ok(vec![out])
}

pub(crate) fn offset(data: &[u8], record: &CdRecord<'_>) -> usize {
    record.bytes.as_ptr() as usize - data.as_ptr() as usize
}

/// Where a formula of an action is in the actions for older clients.
fn same_place(data: &[u8], old: &[u8], start: usize, len: usize) -> Option<usize> {
    let title = |r: &CdRecord<'_>| {
        let size = u16_of(r.body.get(..ACTION_TITLE)?, ACTION_TITLE_SIZE);
        Some(r.body.get(ACTION_TITLE..ACTION_TITLE + size)?.to_vec())
    };
    let records = walk_cd(data).records;
    let mut actions = records.iter().filter(|r| r.signature == ACTION);
    let holds = |r: &&CdRecord<'_>| {
        let at = offset(data, r);
        (at..at + r.bytes.len()).contains(&start)
    };
    let action = actions.clone().find(holds)?;
    // Several actions can have the same title.
    let before = actions.by_ref().take_while(|r| !holds(r));
    let before = before.filter(|r| title(r) == title(action)).count();
    let from_end = offset(data, action) + action.bytes.len() - start;
    let formula = &data[start..start + len];
    let records = walk_cd(old).records;
    let same = records.iter().filter(|r| r.signature == ACTION);
    let mut same = same.filter(|r| title(r).is_some() && title(r) == title(action));
    let same = same.nth(before)?;
    let place = (offset(old, same) + same.bytes.len()).checked_sub(from_end)?;
    (old.get(place..place + len) == Some(formula)).then_some(place)
}

/// The records of an item with new code, for one or more items.
pub(crate) fn rich_text(title: &str, data: &[u8], changes: &[Change<'_>]) -> Result<Vec<Vec<u8>>> {
    let walk = walk_cd(data);
    if walk.unread > 0 {
        return Err(refuse(title, "has contents that are not readable"));
    }
    let mut left = changes.iter().peekable();
    // Records that belong together, such as an event and its script.
    let mut groups: Vec<Vec<Vec<u8>>> = Vec::new();
    // Up to here, the old records are replaced.
    let mut done = 0;
    let mut has_new_script = false;
    let mut before: Option<&CdRecord<'_>> = None;
    for record in &walk.records {
        let start = offset(data, record);
        let end = start + record.bytes.len();
        if start < done {
            continue;
        }
        // The compiled code of a button follows its script.
        if std::mem::take(&mut has_new_script) && record.signature == COMPILED_SCRIPT {
            continue;
        }
        let mut new = Vec::new();
        while let Some(change) = left.next_if(|c| c.start < end) {
            new.push(change);
        }
        has_new_script = HOTSPOTS.contains(&record.signature)
            && (new.iter()).any(|c| matches!(c.data, New::LotusScript(_)));
        let mut records = match &new[..] {
            // With the byte that fills it up.
            [] => vec![data[start..data.len().min(end.next_multiple_of(2))].to_vec()],
            [change] if matches!(change.data, New::Event(_)) => {
                done = change.start + change.len;
                new_event(change, record, &data[start..done])?
            }
            _ => vec![new_record(title, record, start, &new)?],
        };
        for record in &mut records {
            record.resize(record.len().next_multiple_of(2), 0);
        }
        let continues = [EVENT_DATA, CLIENT_EVENT_DATA].contains(&record.signature);
        match groups.last_mut().filter(|_| continues) {
            Some(group) => group.append(&mut records),
            None => {
                // Some embedded elements have the formula for their name twice.
                let twin = before.and_then(|b| new_twin(b, record, start, &new));
                if let (Some(twin), Some(group)) = (twin, groups.last_mut()) {
                    *group = vec![record_of(title, before.map_or(0, |b| b.signature), &twin)?];
                }
                groups.push(records);
            }
        }
        before = Some(record);
    }
    // Whether the last record is filled up is left as it was.
    Ok(divide_records(groups, data.len() % 2 == 1))
}

/// The body of the record in front of an embedded element with the same new formula, if it has
/// the old one.
fn new_twin(
    before: &CdRecord<'_>,
    record: &CdRecord<'_>,
    start: usize,
    changes: &[&Change<'_>],
) -> Option<Vec<u8>> {
    let [change] = changes else {
        return None;
    };
    let New::Formula(formula) = &change.data else {
        return None;
    };
    let is_element = before.signature == ELEMENT_LINK && HOTSPOTS.contains(&record.signature);
    let at = change.start.checked_sub(start)?;
    let old = record.bytes.get(at..at + change.len)?;
    let [stored, _] = stored_formulas(before.body);
    (is_element && stored == old).then(|| replace_formulas(before.body, formula))?
}

/// A record with a length of 16 bits, filled up to an even one.
fn record_of(title: &str, signature: u16, body: &[u8]) -> Result<Vec<u8>> {
    let len = u16::try_from(4 + body.len());
    let len = len.map_err(|_| refuse(title, "a formula is too long"))?;
    let mut out = signature.to_le_bytes().to_vec();
    out.extend(len.to_le_bytes());
    out.extend(body);
    out.resize(out.len().next_multiple_of(2), 0);
    Ok(out)
}

/// Divides records into items, with those that belong together in one of them if
/// possible. Without the last byte if the length should be odd.
pub(crate) fn divide_records(groups: Vec<Vec<Vec<u8>>>, is_odd: bool) -> Vec<Vec<u8>> {
    // One item, if there is enough space.
    let size = |records: &[Vec<u8>]| records.iter().map(Vec::len).sum::<usize>();
    let mut out = vec![Vec::new()];
    for group in groups {
        let pieces = match size(&group) {
            0..=MAX_VALUE => vec![group.concat()],
            _ => group,
        };
        for piece in pieces {
            match out.last_mut() {
                Some(last) if last.len() + piece.len() <= MAX_VALUE => last.extend(piece),
                _ => out.push(piece),
            }
        }
    }
    if let (true, Some(last)) = (is_odd, out.last_mut()) {
        last.pop();
    }
    out
}

/// A record with other formulas.
fn new_record(
    title: &str,
    record: &CdRecord<'_>,
    start: usize,
    changes: &[&Change<'_>],
) -> Result<Vec<u8>> {
    let head = record.body.as_ptr() as usize - record.bytes.as_ptr() as usize;
    // Only these records have a length of 16 bits.
    if record.signature & 0xFF00 != 0xFF00 || head != 4 {
        return Err(refuse(title, "a formula is in an unknown record"));
    }
    let mut body = record.body.to_vec();
    for change in changes.iter().rev() {
        let heading = change.code.heading();
        let unknown = || refuse(title, format!("{heading}: is stored in an unknown way"));
        let mut new = match &change.data {
            New::Formula(data) | New::SimpleActions(data) => data.clone(),
            New::LotusScript(text) => [&encode_lmbcs(text)[..], &[0]].concat(),
            New::Event(_) => return Err(unknown()),
        };
        // The formula that hides an action comes after its script.
        if record.signature == ACTION {
            new.resize(new.len().next_multiple_of(2), 0);
        }
        let at = (change.start.checked_sub(start + head)).ok_or_else(unknown)?;
        let size = size_field(record.signature, &body, at, change).ok_or_else(unknown)?;
        if let Some((size, extra)) = size {
            if u16_of(&body, size) != change.len + extra {
                return Err(unknown());
            }
            let new = u16::try_from(new.len() + extra).ok();
            let new = new.ok_or_else(|| refuse(title, format!("{heading}: is too long")))?;
            body[size..size + 2].copy_from_slice(&new.to_le_bytes());
        }
        if HOTSPOTS.contains(&record.signature) {
            // Without the signature behind the formula.
            let flags = u16_of(&body, HOTSPOT_FLAGS + 2) & !(HOTSPOT_SIGNED >> 16);
            body[HOTSPOT_FLAGS + 2..][..2].copy_from_slice(&(flags as u16).to_le_bytes());
            body.truncate(at + change.len);
        }
        body.splice(at..at + change.len, new);
    }
    let len = u16::try_from(head + body.len());
    let len = len.map_err(|_| refuse(title, "a formula is too long"))?;
    let mut out = record.signature.to_le_bytes().to_vec();
    out.extend(len.to_le_bytes());
    out.extend(body);
    Ok(out)
}

/// Where the body of a record has the size of the formula at `at`: `Some(None)`
/// if it has none, `None` if the record is not known.
///
/// The second number is what the size counts in addition.
#[allow(clippy::option_option)]
fn size_field(
    signature: u16,
    body: &[u8],
    at: usize,
    change: &Change<'_>,
) -> Option<Option<(usize, usize)>> {
    let size = match signature {
        STYLE_FORMULA | nsf_core::SECTION_TITLE => return Some(None),
        FIELD => {
            // These sizes are in the order of the contents. The list of choices has
            // a word in front of its formula.
            let mut start = 32;
            for size in [18, 20, 24, 26, 28, 30] {
                let len = u16_of(body, size);
                let extra = if size == 30 { 2 } else { 0 };
                if at == start + extra && len == change.len + extra {
                    return Some(Some((size, extra)));
                }
                start += len;
            }
            return None;
        }
        FIELD_EXTENSION => match &change.code.event[..] {
            "group label" => 74,
            "online name" => 41,
            "input enabled" => 72,
            _ => return None,
        },
        HTML_ATTRIBUTES => 16,
        LINK => HOTSPOT_SIZE,
        s if HOTSPOTS.contains(&s) && at == HOTSPOT_DATA => HOTSPOT_SIZE,
        // The size counts the formulas for the name and for the kind.
        s if RESOURCES.contains(&s) => {
            return Some(Some((8, u16_of(body, 8).checked_sub(change.len)?)));
        }
        TARGET_FRAME => 0,
        EMBEDDED_VIEW => 8,
        FRAME => at.checked_sub(2)?,
        ACTION if change.code.event == "hide when" => ACTION_HIDE_SIZE,
        ACTION => return Some(None),
        ACTION_EXTENSION => match &change.code.event[..] {
            "value" => 6,
            "label" => 8,
            "parent label" => 10,
            _ => return None,
        },
        EVENT | CLIENT_EVENT => EVENT_SIZE,
        _ => return None,
    };
    Some(Some((size, 0)))
}

/// The records of an event with another script.
fn new_event(change: &Change<'_>, record: &CdRecord<'_>, old: &[u8]) -> Result<Vec<Vec<u8>>> {
    let unknown = || refuse(&change.code.heading(), "is stored in an unknown way");
    let New::Event(text) = &change.data else {
        return Err(unknown());
    };
    let data = match record.signature {
        EVENT => EVENT_DATA,
        CLIENT_EVENT => CLIENT_EVENT_DATA,
        _ => return Err(unknown()),
    };
    if record.body.len() != EVENT_LEN {
        return Err(unknown());
    }
    // The script in the stored form tells how its lines end.
    let has = |text: &str| decode_lmbcs(old).contains(text);
    let line_end = if has("\r\n") { "\r\n" } else { "\r" };
    let (len, parts) = script_parts(text, line_end, record.signature, data);
    let mut event = record.bytes.to_vec();
    put_u32(&mut event, 4 + EVENT_SIZE, len as u32);
    Ok([vec![event], parts].concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_database;
    use crate::design::insert_own_note;
    use nsf_core::{NoteClass, ITEM_SUMMARY};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn formula(text: &str) -> Vec<u8> {
        let formula = Formula::parse(text, &Locale::us()).unwrap();
        formula.compile(&Locale::us(), TIME).unwrap()
    }

    /// A record from its body: sizes at places, then the contents behind `len`.
    fn record(signature: u16, len: usize, sizes: &[(usize, usize)], data: &[&[u8]]) -> Vec<u8> {
        let mut body = vec![0; len];
        for &(at, size) in sizes {
            body[at..at + 2].copy_from_slice(&(size as u16).to_le_bytes());
        }
        body.extend(data.concat());
        let mut out = signature.to_le_bytes().to_vec();
        out.extend((4 + body.len() as u16).to_le_bytes());
        out.extend(body);
        // Notes fills up with any byte.
        out.resize(out.len().next_multiple_of(2), 0xDD);
        out
    }

    fn action(title: &str, click: &str, hide: &str) -> Vec<u8> {
        let (click, hide) = (formula(click), formula(hide));
        let title = title.as_bytes();
        let sizes = [(2, 1), (10, title.len()), (12, hide.len())];
        let fill = &[0][..title.len() % 2];
        record(ACTION, 18, &sizes, &[title, fill, &click, &hide])
    }

    /// A form with a field, a signed button, an event and actions.
    fn form() -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let (value, choices) = (formula("\"a\""), formula("\"x\" : \"y\""));
        let sizes = [
            (0, 0x200 | 2),
            (2, 0x500),
            (18, value.len()),
            (26, 1),
            (30, choices.len() + 2),
        ];
        let field = record(FIELD, 32, &sizes, &[&value, b"F", &[0, 0], &choices]);
        let sizes = [(0, 3), (2, 0x10), (4, 1), (6, value.len())];
        let button = record(HOTSPOTS[0], 8, &sizes, &[&value, &[4, 0, 1, 2, 3, 4]]);
        let (len, script) = script_parts("a();\nb();", "\r", CLIENT_EVENT, CLIENT_EVENT_DATA);
        let event = record(CLIENT_EVENT, 28, &[(4, 1), (6, 4), (8, len)], &[]);
        let body = [field, button, event, script.concat(), vec![0xAA, 2]].concat();
        let actions = [action("A", "1", "2"), action("A", "3", "4")].concat();
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, b"C".to_vec()),
            ("$Signature", 0x500, ITEM_SUMMARY, b"x".to_vec()),
            ("$WINDOWTITLE", 0x600, 0, formula("\"Title\"")),
            ("$Body", 1, 0, body),
            ("$V5ACTIONS", 1, 0, actions.clone()),
            ("$ACTIONS", 1, 0, actions),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    fn note(db: &Database, id: u32) -> ResolvedNote {
        crate::edit::find_note(db, id, "").unwrap()
    }

    fn source(raw: &[u8], id: u32) -> DesignSource {
        let db = Database::open(raw).unwrap();
        db.design_source(&note(&db, id)).unwrap()
    }

    fn change(raw: &[u8], id: u32, codes: Vec<(usize, String)>) -> Result<Vec<u8>> {
        let db = Database::open(raw).unwrap();
        replace_design_codes(&db, &[(id, codes)], &Locale::us(), TIME)
    }

    #[test]
    fn codes_are_replaced_where_they_are() {
        let (raw, id) = form();
        let before = source(&raw, id);
        assert_eq!(before.problems, [""; 0]);
        let headings: Vec<String> = before.codes.iter().map(DesignCode::heading).collect();
        let expected = [
            "window title (formula)",
            "field F, default value (formula)",
            "field F, choices (formula)",
            "button, click (formula)",
            "button, onClick (client) (JavaScript)",
            "action A, click (formula)",
            "action A, hide when (formula)",
            "action A, click (formula)",
            "action A, hide when (formula)",
        ];
        assert_eq!(headings, expected);

        // Each one alone, and all of them.
        let new = |i: usize| match before.codes[i].language {
            CodeLanguage::Formula => format!("\"longer than before {i}\""),
            _ => "c();\nd(\"ä\");\n".repeat(4000).trim_end().to_owned(),
        };
        let count = expected.len();
        let mut wanted: Vec<Vec<usize>> = (0..count).map(|i| vec![i]).collect();
        wanted.push((0..count).collect());
        for wanted in wanted {
            let codes = wanted.iter().map(|&i| (i, new(i))).collect();
            let changed = change(&raw, id, codes).unwrap();
            let after = source(&changed, id);
            for (i, code) in after.codes.iter().enumerate() {
                match wanted.contains(&i) {
                    true => assert_eq!(code.source, new(i)),
                    false => assert_eq!(code.source, before.codes[i].source),
                }
            }
            assert_eq!((&after.fields, &after.text), (&before.fields, &before.text));
            assert_eq!(after.problems, before.problems);
            // The same actions for older clients, and no signature.
            let db = Database::open(&changed).unwrap();
            let names = db.bucket_descriptor_block().unwrap().unwrap();
            let note = note(&db, id);
            let items = db.note_items(&note);
            let item = |name: &str| items.iter().find(|i| names.name(i.name_id) == Some(name));
            let data = |name: &str| item(name).unwrap().data();
            assert_eq!(data(ACTIONS), data(OLD_ACTIONS));
            assert!(item("$Signature").is_none());
        }
        assert!(change(&raw, id, vec![(0, "@If(1".into())]).is_err());
        assert!(change(&raw, id, vec![(count, "1".into())]).is_err());
        assert_eq!(change(&raw, id, Vec::new()).unwrap(), raw);
    }

    /// More than fits in one item.
    #[test]
    fn long_contents_get_more_items() {
        let (raw, id) = form();
        let long = "e();\n".repeat(11_000);
        let codes = vec![(1, "\"a\"".into()), (4, long.clone())];
        let changed = change(&raw, id, codes).unwrap();
        let text = "1".repeat(9_000);
        let codes = vec![(1, format!("\"{text}\"")), (3, format!("\"{text}\""))];
        let changed = change(&changed, id, codes).unwrap();
        let after = source(&changed, id);
        assert!(after.codes[4].source == long.trim_end());
        assert_eq!(after.codes[1].source.len(), 9_002);
        // It can be changed again.
        let changed = change(&changed, id, vec![(4, "e();".into())]).unwrap();
        assert_eq!(source(&changed, id).codes[4].source, "e();");
    }

    const BUTTON_SCRIPT: &str = "Private Sub BindEvents(Byval Objectname_ As String)\n\
        \tStatic Source As BUTTON\n\tSet Source = Bind(Objectname_)\n\
        \tOn Event Click From Source Call Click\nEnd Sub\n\n\
        Sub Click(Source As Button)\nEnd Sub";

    /// An element with scripts in an item, a button and actions, and their
    /// compiled code.
    fn scripts(shared: bool) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        // Notes ends a script with a zero byte, and fills up with any byte.
        let mut script = crate::lotusscript::designer_source(BUTTON_SCRIPT)
            .unwrap()
            .into_bytes();
        script.push(0);
        let sizes = [(0, 3), (2, 0x100), (6, script.len())];
        let button = record(HOTSPOTS[0], 8, &sizes, &[&script]);
        if script.len() % 2 == 1 {
            script.push(b'K');
        }
        let hide = formula("1");
        let sizes = [(2, 2), (10, 2), (12, hide.len())];
        let scripted = record(ACTION, 18, &sizes, &[b"LS", &script, &hide]);
        let actions = [action("A", "1", "2"), scripted.clone(), scripted].concat();
        let title: &[u8] = if shared { b"$ACTIONS" } else { b"Form" };
        let flags: &[u8] = if shared { b"y" } else { b"C" };
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, title.to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, flags.to_vec()),
            ("$Script", 0x500, 0, b"Dim a As String\0".to_vec()),
            ("$Body", 1, 0, button),
            ("$V5ACTIONS", 1, 0, actions),
            ("$$Script_O", 0, 0, vec![1; 4]),
            ("$SCRIPTOBJ_1", 0, 0, vec![1; 4]),
            ("$SCRIPTOBJ_2", 0, 0, vec![1; 4]),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    /// The names of the items with compiled code.
    fn compiled(raw: &[u8], id: u32) -> Vec<String> {
        let db = Database::open(raw).unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let note = note(&db, id);
        let items = db.note_items(&note);
        let items = items.iter().filter_map(|i| names.name(i.name_id));
        let found = items.filter(|n| n.starts_with("$SCRIPTOBJ") || n.ends_with("_O"));
        found.map(str::to_owned).collect()
    }

    #[test]
    fn scripts_are_replaced() {
        let (raw, id) = scripts(false);
        let before = source(&raw, id);
        let is_script = |c: &&DesignCode| c.language == CodeLanguage::LotusScript;
        let found: Vec<_> = before.codes.iter().filter(is_script).collect();
        let sources: Vec<&str> = found.iter().map(|c| &c.source[..]).collect();
        let button = BUTTON_SCRIPT;
        assert_eq!(sources, ["Dim a As String", button, button, button]);
        let new = |i: usize| format!("Dim b{i} As String\n\n{button}");
        for (i, code) in before.codes.iter().enumerate() {
            if !is_script(&code) {
                let changed = change(&raw, id, vec![(i, "3".into())]).unwrap();
                assert_eq!(compiled(&changed, id).len(), 3);
                continue;
            }
            let changed = change(&raw, id, vec![(i, new(i))]).unwrap();
            let after = source(&changed, id);
            assert_eq!(after.problems, before.problems);
            for (j, code) in after.codes.iter().enumerate() {
                let expected = if i == j {
                    new(i)
                } else {
                    before.codes[j].source.clone()
                };
                assert_eq!(code.source, expected);
            }
            assert_eq!(compiled(&changed, id), [""; 0]);
            let error = change(&raw, id, vec![(i, "Sub A\n".into())]).unwrap_err();
            assert!(error.to_string().contains("LotusScript"), "{error}");
        }
    }

    /// The compiled code of the other actions stays.
    #[test]
    fn scripts_of_shared_actions() {
        let (raw, id) = scripts(true);
        let before = source(&raw, id);
        assert_eq!(before.kind, DesignKind::SharedActions);
        let mut last = before.codes.iter().enumerate().filter(|(_, c)| {
            c.language == CodeLanguage::LotusScript && c.place.starts_with("action")
        });
        let (last, _) = last.next_back().unwrap();
        let changed = change(&raw, id, vec![(last, "Dim a As String".into())]).unwrap();
        assert_eq!(compiled(&changed, id), ["$$Script_O", "$SCRIPTOBJ_1"]);
        assert_eq!(source(&changed, id).codes[last].source, "Dim a As String");
    }

    #[test]
    fn edited_text() {
        let (raw, id) = form();
        let source = source(&raw, id);
        let text = source.text(None);
        let changes = |text: &str| design_text_changes(&source, None, text);
        assert!(changes(&text).unwrap().is_empty());
        let edited = text.replace("\"Title\"", "\"Title\" + \n \"b\"  \n");
        let expected = vec![(0, "\"Title\" + \n \"b\"".to_owned())];
        assert_eq!(changes(&edited).unwrap().codes, expected);
        assert_eq!(
            changes(&edited.replace('\n', "\r\n")).unwrap().codes,
            expected
        );
        for (from, to) in [
            ("title: Form", "title: A|B"),
            ("\"Title\"", ""),
            ("---- window title", "---- title"),
        ] {
            assert!(changes(&text.replace(from, to)).is_err(), "{from}");
        }
    }
}

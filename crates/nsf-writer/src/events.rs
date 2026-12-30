//! JavaScript for events that have none yet: of forms, subforms, pages and fields,
//! and further events of buttons and actions that have JavaScript already.

use nsf_core::{
    walk_cd, CodeLanguage, Database, DesignCode, DesignKind, DesignSource, FieldKind, NoteItem,
    ResolvedNote, Result, Timedate,
};

use crate::codes::{divide_records, CLIENT_EVENT, CLIENT_EVENT_DATA, EVENT, EVENT_DATA};
use crate::design::design_changed;
use crate::edit::{check_version, find_note, next_time, refuse, store_in, u16_of, Encoded, Image};
use crate::form_lines::field_name;
use crate::record::Record;
use crate::scripts::script_parts;

const FIELD: u16 = 0xFF8A;
const HOTSPOTS: [u16; 2] = [0xFFA9, 0xFFAD];
const HOTSPOT_END: u16 = 0x00AE;
const HTML_ATTRIBUTES: u16 = 0xFF7A;
const TARGET_FRAME: u16 = 0xFFF2;
/// The language that Designer shows for an event.
const EVENT_LANGUAGE: u16 = 0xFF5F;

const EVENT_LEN: usize = 32;
const JAVASCRIPT: u16 = 4;
/// The numbers of such a language: JavaScript, and the same for browsers and client.
const LANGUAGES: [usize; 2] = [7, 8];

const BODY: &str = "$Body";
const HTML_CODE: &str = "$HTMLCode";

type Changed = (usize, Vec<Vec<Vec<u8>>>, bool);

const UNREADABLE: &str = "the element has contents that are not readable";

/// The names of events with their numbers in browsers and, if the Notes client has
/// them too, in the client.
const EVENTS: [(&str, u16, Option<u16>); 21] = [
    ("onClick", 1, Some(0xD5)),
    ("onDblClick", 2, None),
    ("onMouseDown", 3, None),
    ("onMouseUp", 4, None),
    ("onMouseOver", 5, None),
    ("onMouseMove", 6, None),
    ("onMouseOut", 7, None),
    ("onKeyPress", 8, None),
    ("onKeyDown", 9, None),
    ("onKeyUp", 10, None),
    ("onFocus", 11, Some(0x12D)),
    ("onBlur", 12, Some(0x12C)),
    ("onLoad", 13, Some(0xFE)),
    ("onUnload", 14, Some(0xC0)),
    ("JS header", 15, Some(0xFD)),
    ("onSubmit", 16, Some(0xFF)),
    ("onReset", 17, None),
    ("onChange", 18, Some(0xEC)),
    ("onError", 19, None),
    ("onHelp", 20, Some(0xF4)),
    ("onSelect", 21, None),
];

// The events that Notes accepts for each kind of element: in browsers, in the client.
type Possible = (&'static [u16], &'static [u16]);
const OF_FORM: Possible = (
    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 13, 14, 15, 16, 17, 20],
    &[13, 14, 15, 16, 20],
);
const OF_SUBFORM: Possible = (&[13, 14, 15, 20], &[13, 14, 15, 20]);
const OF_PAGE: Possible = (
    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 13, 14, 15, 20],
    &[13, 14, 15, 20],
);
const OF_FIELD: Possible = (
    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 18, 21],
    &[11, 12, 18],
);
const OF_BUTTON: Possible = (&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 20], &[1]);

/// The JavaScript of an event that has none yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEvent {
    /// As in [`DesignCode::place`], such as `field Name`; empty for the form itself.
    place: String,
    number: u16,
    /// The number of the event in the Notes client, if it is for the client.
    client: Option<u16>,
    code: String,
}

impl NewEvent {
    fn heading(&self) -> String {
        let name = EVENTS[usize::from(self.number) - 1].0;
        let client = self.client.map_or("", |_| " (client)");
        let place = match &self.place[..] {
            "" => String::new(),
            place => format!("{place}, "),
        };
        format!("{place}{name}{client} (JavaScript)")
    }
}

/// The sections of an edited text with JavaScript for events that have none, and the
/// text without them.
pub(crate) fn take_new_events(
    source: &DesignSource,
    text: &str,
) -> std::result::Result<(String, Vec<NewEvent>), String> {
    let mut rest = String::new();
    let mut found: Vec<NewEvent> = Vec::new();
    let mut is_new = false;
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("---- ");
        if let Some(heading) = heading.and_then(|h| h.strip_suffix(" ----")) {
            let event = new_event(source, text, heading)?;
            is_new = event.is_some();
            if let Some(event) = event {
                if found.iter().any(|f| f.heading() == event.heading()) {
                    return Err(format!("the section '{heading}' is there twice"));
                }
                found.push(event);
                continue;
            }
        }
        match found.last_mut().filter(|_| is_new) {
            Some(event) => event.code += line,
            None => rest += line,
        }
    }
    for event in &mut found {
        event.code.truncate(event.code.trim_end().len());
        if event.code.is_empty() {
            return Err(format!("{}: the code is missing", event.heading()));
        }
    }
    Ok((rest, found))
}

fn new_event(
    source: &DesignSource,
    text: &str,
    heading: &str,
) -> std::result::Result<Option<NewEvent>, String> {
    use DesignKind::{Form, Page, SharedField, Subform};
    let Some(place) = heading.strip_suffix(" (JavaScript)") else {
        return Ok(None);
    };
    if source.codes.iter().any(|c| c.heading() == heading) {
        return Ok(None);
    }
    let (place, name) = place.rsplit_once(", ").unwrap_or(("", place));
    let (of, possible) = match (source.kind, place) {
        (Form, "") => ("a form", OF_FORM),
        (Subform, "") => ("a subform", OF_SUBFORM),
        (Page, "") => ("a page", OF_PAGE),
        (Form | Subform | SharedField, field) if field.starts_with("field ") => {
            ("a field", OF_FIELD)
        }
        // Something else can be done with a click.
        (_, place) if source.codes.iter().any(|c| is_event_of(c, place)) => {
            ("a button or an action", OF_BUTTON)
        }
        // They would become a part of the script in front of them.
        (_, "") if EVENTS.iter().any(|e| Some(e.0) == name.split(" (").next()) => {
            return Err(format!(
                "{heading}: this element has no events with JavaScript"
            ));
        }
        (_, place) if place.starts_with("hotspot ") && is_button_event(name) => {
            return Err(format!(
                "{heading}: only hotspots that have JavaScript already can get more of it"
            ));
        }
        _ => return Ok(None),
    };
    let event = find_event(heading, place, name, (of, possible))?;
    if let Some(field) = place.strip_prefix("field ") {
        let is_known = source.fields.iter().any(|f| f.name == field)
            || text.lines().any(|l| {
                l.strip_prefix(field)
                    .is_some_and(|rest| rest.starts_with(": "))
            });
        if !is_known {
            return Err(format!("{heading}: there is no field {field}"));
        }
    }
    if let Some(other) = other_code(source, &event) {
        return Err(format!(
            "{heading}: this event has {other} already, and Notes only runs one of them"
        ));
    }
    Ok(Some(event))
}

fn find_event(
    heading: &str,
    place: &str,
    name: &str,
    (of, possible): (&str, Possible),
) -> std::result::Result<NewEvent, String> {
    let client = name.strip_suffix(" (client)");
    let numbers = client.map_or(possible.0, |_| possible.1);
    let event = EVENTS.iter().find(|e| e.0 == client.unwrap_or(name));
    let Some(event) = event.filter(|e| numbers.contains(&e.1)) else {
        let names = EVENTS.iter().filter(|e| numbers.contains(&e.1));
        let names: Vec<&str> = names.map(|e| e.0).collect();
        let program = client.map_or("in browsers", |_| "in the Notes client");
        return Err(format!(
            "{heading}: {of} has no such event {program}, but {}",
            names.join(", ")
        ));
    };
    Ok(NewEvent {
        place: place.to_owned(),
        number: event.1,
        client: event.2.filter(|_| client.is_some()),
        code: String::new(),
    })
}

/// Whether a button can have an event with this name, such as `onClick (client)`.
pub(crate) fn is_button_event(name: &str) -> bool {
    event_of_new("", "", name, String::new()).is_ok()
}

/// An event of a new button or action. `name` is as in its heading, such as `onClick`.
pub(crate) fn event_of_new(
    heading: &str,
    place: &str,
    name: &str,
    code: String,
) -> std::result::Result<NewEvent, String> {
    let of = ("a button or an action", OF_BUTTON);
    let event = find_event(heading, place, name, of)?;
    Ok(NewEvent { code, ..event })
}

/// The records of the events of a new button or action, and those with their languages.
pub(crate) fn event_records(events: &[NewEvent]) -> [Vec<u8>; 2] {
    let mut parts = Vec::new();
    for event in events {
        let end = parts.len();
        let event = NewEvent {
            // Here, the languages follow at once.
            place: String::new(),
            ..event.clone()
        };
        insert(&mut parts, 0, end, &event);
    }
    let (events, languages): (Vec<Part>, Vec<Part>) = parts.into_iter().partition(Part::is_event);
    [events, languages].map(|parts| parts.into_iter().flat_map(|p| p.data).collect())
}

fn is_event_of(code: &DesignCode, place: &str) -> bool {
    code.language == CodeLanguage::JavaScript && !place.is_empty() && code.place == place
}

/// What the client runs for an event in another language.
fn other_code(source: &DesignSource, event: &NewEvent) -> Option<&'static str> {
    event.client?;
    let name = EVENTS[usize::from(event.number) - 1].0;
    let is_own = |c: &&DesignCode| match &event.place[..] {
        "" => ["field ", "button ", "action ", "hotspot"]
            .iter()
            .all(|p| !c.place.starts_with(p)),
        place => c.place == place,
    };
    let start = format!("sub {}(", name.to_lowercase());
    source.codes.iter().filter(is_own).find_map(|c| {
        let has_procedure = || {
            let mut lines = c
                .source
                .lines()
                .map(|l| l.to_lowercase().replace(" (", "("));
            lines.any(|l| l.trim_start().starts_with(&start))
        };
        match c.language {
            CodeLanguage::Formula if name == "onHelp" && c.event == "help request" => {
                Some("a formula")
            }
            CodeLanguage::LotusScript if has_procedure() => Some("LotusScript"),
            _ => None,
        }
    })
}

/// Give events of design elements JavaScript. Each element has its note ID.
///
/// The signature of the element is removed, as it no longer fits.
///
/// Returns an error, and never a partial result, if a field does not exist or an
/// event has code in the meantime. Only ODS 55 can be written.
pub fn add_events(
    db: &Database,
    elements: &[(u32, Vec<NewEvent>)],
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let elements = elements.iter().filter(|e| !e.1.is_empty());
    for (n, (id, events)) in elements.enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "design element")?;
        let source = db.design_source(&note);
        let source = source.ok_or_else(|| refuse("events", "this is no design element"))?;
        let mut record = Record::read(db, &note, &source.title)?;
        record.count_version(changed);
        let mut items = Items::read(db, &note)?;
        for event in events {
            items.add(&source, event)?;
        }
        for (index, records, is_odd) in items.changed() {
            record.replace_at(index, &source.title, divide_records(records, is_odd))?;
        }
        if !items.new.is_empty() {
            let number = image.all_name_numbers(&[(HTML_CODE, FieldKind::RichText)])?;
            let groups = groups(std::mem::take(&mut items.new));
            let new = Encoded {
                flags: 0,
                kind: FieldKind::RichText,
                summary: Some(false),
                values: divide_records(groups, false),
                files: Vec::new(),
            };
            record.add_value(HTML_CODE, number[0].0, number[0].1, new)?;
            record.unseal(HTML_CODE);
        }
        // Now the numbers of the items no longer matter.
        record.take_items(&["$Signature"]);
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// A record with the byte that fills it up.
struct Part {
    signature: u16,
    data: Vec<u8>,
    /// Where it was in the item, for the old ones.
    start: Option<usize>,
}

impl Part {
    fn is_event(&self) -> bool {
        [EVENT, EVENT_DATA, CLIENT_EVENT, CLIENT_EVENT_DATA].contains(&self.signature)
    }
}

/// Records that have to stay together: an event and its script.
fn groups(parts: Vec<Part>) -> Vec<Vec<Vec<u8>>> {
    let mut out: Vec<Vec<Vec<u8>>> = Vec::new();
    for part in parts {
        let continues = [EVENT_DATA, CLIENT_EVENT_DATA].contains(&part.signature);
        match out.last_mut().filter(|_| continues) {
            Some(group) => group.push(part.data),
            None => out.push(vec![part.data]),
        }
    }
    out
}

struct TextItem {
    index: usize,
    name: String,
    parts: Vec<Part>,
    is_readable: bool,
    is_odd: bool,
    is_changed: bool,
}

/// The rich text of a design element.
struct Items {
    items: Vec<TextItem>,
    /// Of the events of a form that had none.
    new: Vec<Part>,
}

impl Items {
    fn read(db: &Database, note: &ResolvedNote) -> Result<Self> {
        let names = db.bucket_descriptor_block()?;
        let named = |i: &NoteItem<'_>| Some(names.as_ref()?.name(i.name_id)?.to_owned());
        let mut out = Vec::new();
        for (index, item) in db.note_items(note).iter().enumerate() {
            let Some(name) = named(item) else { continue };
            let kind = names.as_ref().map(|n| n.field_kind(item.name_id));
            let kind = item.effective_kind(kind.unwrap_or(FieldKind::Unknown));
            if kind != FieldKind::RichText {
                continue;
            }
            let data = item.data();
            let walk = walk_cd(data);
            let parts = walk.records.iter().map(|r| {
                let start = r.bytes.as_ptr() as usize - data.as_ptr() as usize;
                let end = (start + r.bytes.len()).next_multiple_of(2);
                let mut new = data[start..end.min(data.len())].to_vec();
                new.resize(end - start, 0);
                Part {
                    signature: r.signature,
                    data: new,
                    start: Some(start),
                }
            });
            out.push(TextItem {
                index,
                name,
                parts: parts.collect(),
                is_readable: walk.unread == 0,
                is_odd: data.len() % 2 == 1,
                is_changed: false,
            });
        }
        Ok(Self {
            items: out,
            new: Vec::new(),
        })
    }

    /// The number, the new records and [`TextItem::is_odd`] of each changed item, last one first.
    fn changed(&mut self) -> Vec<Changed> {
        let changed = self.items.iter_mut().filter(|i| i.is_changed).rev();
        let changed = changed.map(|i| (i.index, groups(std::mem::take(&mut i.parts)), i.is_odd));
        changed.collect()
    }

    fn add(&mut self, source: &DesignSource, event: &NewEvent) -> Result<()> {
        let fail = |detail: &str| {
            let detail = format!("{}: {detail}", event.heading());
            Err(refuse(&source.title, detail))
        };
        if source.codes.iter().any(|c| c.heading() == event.heading()) {
            return fail("this event has code already");
        }
        if event.place.is_empty() {
            let html = |i: &&mut TextItem| i.name.eq_ignore_ascii_case(HTML_CODE);
            match self.items.iter_mut().find(html) {
                Some(item) if !item.is_readable => return fail(UNREADABLE),
                Some(item) => {
                    item.is_changed = true;
                    let end = item.parts.len();
                    insert(&mut item.parts, 0, end, event);
                }
                None => {
                    let end = self.new.len();
                    insert(&mut self.new, 0, end, event);
                }
            }
            return Ok(());
        }
        let mut places = Vec::new();
        if let Some(field) = event.place.strip_prefix("field ") {
            for (i, item) in self.items.iter().enumerate() {
                if item.name.eq_ignore_ascii_case(BODY) {
                    let parts = item.parts.iter().enumerate();
                    let own = parts.filter(|(_, p)| {
                        p.signature == FIELD && field_name(&p.data[4..]).as_deref() == Some(field)
                    });
                    places.extend(own.map(|(n, _)| (i, n + 1)));
                }
            }
        } else {
            let mut own = source.codes.iter().filter(|c| is_event_of(c, &event.place));
            let mut headings: Vec<String> = own.clone().map(DesignCode::heading).collect();
            headings.sort();
            headings.dedup();
            if headings.len() < own.clone().count() {
                return fail("there are several with this name");
            }
            if let Some(place) = own.find_map(|c| c.location) {
                let item = self.items.iter().position(|i| i.index == place.item);
                let found = item.and_then(|i| {
                    let mut parts = self.items[i].parts.iter();
                    Some((i, parts.position(|p| p.start == Some(place.start))?))
                });
                places.extend(found);
            }
        }
        let [(item, start)] = places[..] else {
            return fail(match places.is_empty() {
                true => "its place in the element was not found",
                false => "there are several with this name",
            });
        };
        let item = &mut self.items[item];
        if !item.is_readable {
            return fail(UNREADABLE);
        }
        item.is_changed = true;
        let is_field = event.place.starts_with("field ");
        let own = item.parts[start..].iter().take_while(|p| {
            p.is_event()
                || p.signature == EVENT_LANGUAGE
                || is_field && p.signature == HTML_ATTRIBUTES
        });
        let end = start + own.count();
        insert(&mut item.parts, start, end, event);
        Ok(())
    }
}

/// Insert an event, whose element has the records from `start` to `end`, behind those
/// that are there.
fn insert(parts: &mut Vec<Part>, start: usize, end: usize, event: &NewEvent) {
    let (signature, data) = match event.client {
        Some(_) => (CLIENT_EVENT, CLIENT_EVENT_DATA),
        None => (EVENT, EVENT_DATA),
    };
    let (len, scripts) = script_parts(&event.code, "\r", signature, data);
    let mut head = vec![0; EVENT_LEN];
    head[..2].copy_from_slice(&signature.to_le_bytes());
    head[2..4].copy_from_slice(&(EVENT_LEN as u16).to_le_bytes());
    head[8..10].copy_from_slice(&event.number.to_le_bytes());
    head[10..12].copy_from_slice(&JAVASCRIPT.to_le_bytes());
    head[12..16].copy_from_slice(&(len as u32).to_le_bytes());
    let head = Part {
        signature,
        data: head,
        start: None,
    };
    let scripts = scripts.into_iter().map(|bytes| Part {
        signature: data,
        data: bytes,
        start: None,
    });
    let new: Vec<Part> = std::iter::once(head).chain(scripts).collect();
    let added = new.len();
    let last = parts[start..end].iter().rposition(Part::is_event);
    let at = last.map_or(start, |i| start + i + 1);
    parts.splice(at..at, new);
    let (at, end) = (at + added, end + added);
    remember_language(parts, start, at, end, event);
}

/// Designer shows an event in the language that is listed for it.
fn remember_language(parts: &mut Vec<Part>, start: usize, at: usize, end: usize, event: &NewEvent) {
    // That of a button is behind its text.
    let place = &event.place;
    let is_direct = place.is_empty() || place.starts_with("field ") || place.starts_with("action ");
    let (start, end) = match is_direct {
        true => (start, end),
        false => {
            let own = parts[at..].iter();
            let mut own =
                own.take_while(|p| p.signature != FIELD && !HOTSPOTS.contains(&p.signature));
            let Some(text_end) = own.position(|p| p.signature == HOTSPOT_END) else {
                return;
            };
            let start = at + text_end + 1;
            let listed = parts[start..].iter();
            let listed = listed.take_while(|p| p.signature == EVENT_LANGUAGE);
            (start, start + listed.count())
        }
    };
    let (target, number) = match event.client {
        Some(number) => (1_u16, number),
        None => (2, event.number),
    };
    let is_listed = |p: &Part| {
        p.signature == EVENT_LANGUAGE
            && p.data.len() >= 10
            && u16_of(&p.data, 4) == usize::from(target)
            && u16_of(&p.data, 6) == usize::from(number)
    };
    if let Some(listed) = parts[start..end].iter_mut().find(|p| is_listed(p)) {
        if !LANGUAGES.contains(&u16_of(&listed.data, 8)) {
            listed.data[8..10].copy_from_slice(&(LANGUAGES[0] as u16).to_le_bytes());
        }
        return;
    }
    let mut data = vec![0; 16];
    data[..2].copy_from_slice(&EVENT_LANGUAGE.to_le_bytes());
    data[2] = 16;
    data[4..6].copy_from_slice(&target.to_le_bytes());
    data[6..8].copy_from_slice(&number.to_le_bytes());
    data[8] = LANGUAGES[0] as u8;
    let behind = [EVENT_LANGUAGE, HTML_ATTRIBUTES, TARGET_FRAME];
    let own = parts[start..end].iter();
    let last = own
        .rev()
        .position(|p| p.is_event() || behind.contains(&p.signature));
    let at = last.map_or(start, |i| end - i);
    let entry = Part {
        signature: EVENT_LANGUAGE,
        data,
        start: None,
    };
    parts.insert(at, entry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::insert_own_note;
    use crate::{create_database, replace_element_file};
    use nsf_core::{Formula, Locale, NoteClass, ITEM_SUMMARY};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn record(signature: u16, body: &[u8]) -> Vec<u8> {
        let mut out = signature.to_le_bytes().to_vec();
        out.extend((4 + body.len() as u16).to_le_bytes());
        out.extend(body);
        out.resize(out.len().next_multiple_of(2), 0);
        out
    }

    fn field(name: &str) -> Vec<u8> {
        let mut body = vec![0; 32];
        body[..4].copy_from_slice(&[2, 2, 0, 5]);
        body[26] = name.len() as u8;
        body.extend(name.as_bytes());
        [record(FIELD, &body), vec![0xDE, 6, 0, 0, 0x8A, 0xFF]].concat()
    }

    fn language(target: u16, number: u16, language: u16) -> Vec<u8> {
        let words = [target, number, language, 0, 0, 0];
        record(EVENT_LANGUAGE, &words.map(u16::to_le_bytes).concat())
    }

    fn event(code: &str) -> Vec<u8> {
        let mut head = vec![0; 28];
        let (len, script) = script_parts(code, "\r", EVENT, EVENT_DATA);
        head[4] = 1;
        head[6] = 4;
        head[8] = len as u8;
        [record(EVENT, &head), script.concat()].concat()
    }

    /// An element with fields, a button with JavaScript and one with a formula.
    fn element(flags: &str, html: Option<Vec<u8>>) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let button = |code: &[u8], script: Vec<u8>, name: &str| {
            let mut head = vec![3, 0, 0, 0, 0, 0, code.len() as u8, 0];
            head.extend(code);
            let mut text = vec![0, 0x40, 0x0B, 0, 0, 5, 0, 1, 0, 0, 10, 10, 10];
            text.extend(name.as_bytes());
            let start = vec![0xDD, 6, 0, 0, 0xAD, 0xFF];
            let (look, end) = (record(0xFFAB, &text), vec![0xAE, 2]);
            [start, record(0xFFAD, &head), script, look, end].concat()
        };
        let formula = Formula::parse("1", &Locale::us()).unwrap();
        let formula = formula.compile(&Locale::us(), TIME).unwrap();
        let body = [
            field("A"),
            field("B"),
            button(&[], event("go();"), "Go"),
            language(2, 1, 7),
            button(&formula, Vec::new(), "F"),
        ];
        let mut items = vec![
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Test".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, flags.as_bytes().to_vec()),
            ("$Signature", 0x500, ITEM_SUMMARY, b"x".to_vec()),
            ("$Body", 1, 0, body.concat()),
        ];
        items.extend(html.map(|html| (HTML_CODE, 1, 0, html)));
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    fn source(raw: &[u8], id: u32) -> DesignSource {
        let db = Database::open(raw).unwrap();
        db.design_source(&find_note(&db, id, "").unwrap()).unwrap()
    }

    fn edit(raw: &[u8], id: u32, sections: &[(&str, &str)]) -> Result<Vec<u8>> {
        let mut text = source(raw, id).text(None).trim_end().to_owned();
        for (heading, code) in sections {
            text += &format!("\n\n---- {heading} ----\n{code}\n");
        }
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes.unwrap())
    }

    fn refused(flags: &str, sections: &[(&str, &str)]) -> String {
        let (raw, id) = element(flags, None);
        edit(&raw, id, sections).unwrap_err().to_string()
    }

    /// The records of an item: events with their number, languages, others with their signature.
    fn records(raw: &[u8], id: u32, name: &str) -> String {
        let db = Database::open(raw).unwrap();
        let items = Items::read(&db, &find_note(&db, id, "").unwrap()).unwrap();
        let item = items.items.iter().find(|i| i.name == name).unwrap();
        let word = |p: &Part, at| u16_of(&p.data, at);
        let shown = item.parts.iter().filter_map(|p| match p.signature {
            EVENT => Some(format!("web{}", word(p, 8))),
            CLIENT_EVENT => Some(format!("client{}", word(p, 8))),
            EVENT_DATA | CLIENT_EVENT_DATA => None,
            EVENT_LANGUAGE => Some(format!("{}:{:X}={}", word(p, 4), word(p, 6), word(p, 8))),
            s => Some(format!("{s:X}")),
        });
        shown.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn events_get_their_place() {
        // As in new forms of Notes.
        let (raw, id) = element("C", Some(language(2, 15, 7)));
        let sections = [
            ("onLoad (JavaScript)", "a();\n\n// \u{e4}\nb();"),
            ("JS header (JavaScript)", "var a;"),
            ("onLoad (client) (JavaScript)", "c();"),
            ("field B, onChange (JavaScript)", "d();"),
            ("field B, onBlur (client) (JavaScript)", "e();"),
            ("button Go, onFocus (JavaScript)", "f();"),
            ("button Go, onClick (client) (JavaScript)", "g();"),
        ];
        let new = edit(&raw, id, &sections).unwrap();
        assert_eq!(
            records(&new, id, HTML_CODE),
            "web13 web15 client13 2:F=7 2:D=7 1:FE=7"
        );
        assert_eq!(
            records(&new, id, BODY),
            "FF8A DE FF8A web18 client12 2:12=7 1:12C=7 DE \
             DD FFAD web1 web11 client1 FFAB AE 2:1=7 2:B=7 1:D5=7 DD FFAD FFAB AE"
        );
        let (old, new) = (source(&raw, id), source(&new, id));
        for (heading, code) in sections {
            let found = new.codes.iter().find(|c| c.heading() == heading);
            assert_eq!(found.map(|c| &c.source[..]), Some(code), "{heading}");
        }
        assert_eq!(new.codes.len(), old.codes.len() + sections.len());
        assert_eq!((&new.text, &new.fields), (&old.text, &old.fields));
    }

    #[test]
    fn elements_without_events() {
        for html in [None, Some(Vec::new())] {
            let (raw, id) = element("C", html);
            let new = edit(&raw, id, &[("onSubmit (JavaScript)", "a();")]).unwrap();
            assert_eq!(records(&new, id, HTML_CODE), "web16 2:10=7");
            assert_eq!(records(&new, id, BODY), records(&raw, id, BODY));
            // And another one later.
            let new = edit(&new, id, &[("onHelp (client) (JavaScript)", "b();")]).unwrap();
            assert_eq!(records(&new, id, HTML_CODE), "web16 client20 2:10=7 1:F4=7");
        }
    }

    #[test]
    fn languages_that_are_listed() {
        let html = [language(1, 0xFE, 1), language(2, 14, 8)].concat();
        let (raw, id) = element("C", Some(html));
        let sections = [
            ("onLoad (client) (JavaScript)", "a();"),
            ("onUnload (JavaScript)", "b();"),
        ];
        let new = edit(&raw, id, &sections).unwrap();
        assert_eq!(records(&new, id, HTML_CODE), "client13 web14 1:FE=7 2:E=8");
    }

    #[test]
    fn long_scripts() {
        let (raw, id) = element("C", None);
        let code = "text('\u{e4}');\n".repeat(9_000);
        let sections = [
            ("onLoad (JavaScript)", code.trim_end()),
            ("field A, onChange (JavaScript)", code.trim_end()),
        ];
        let new = source(&edit(&raw, id, &sections).unwrap(), id);
        let long = new.codes.iter().filter(|c| c.source == code.trim_end());
        assert_eq!(long.count(), 2);
    }

    #[test]
    fn long_scripts_in_shared_fields() {
        // Their contents are summary items, which have to be short.
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"A".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, Vec::new()),
            ("$Body", 1, ITEM_SUMMARY, field("A")),
        ];
        let id = insert_own_note(&mut image, NoteClass::FIELD, &items, TIME).unwrap();
        let raw = image.finish().unwrap();
        let sizes = |raw: &[u8]| {
            let db = Database::open(raw).unwrap();
            let note = find_note(&db, id, "").unwrap();
            let items = db.note_items(&note);
            let long = items.iter().filter(|i| i.type_flags & ITEM_SUMMARY != 0);
            long.map(|i| i.data().len()).collect::<Vec<_>>()
        };
        for (size, items) in [(10_000, 3), (40_000, 4), (60_000, 5)] {
            let code = "a = 1;\n".repeat(size / 7) + "b();";
            let new = edit(&raw, id, &[("field A, onChange (JavaScript)", &code)]).unwrap();
            assert_eq!(source(&new, id).codes[0].source, code);
            assert_eq!(sizes(&new).len(), items, "{size}");
            assert!(sizes(&new).iter().all(|s| *s <= 32_000));
        }
        let code = "a = 1;\n".repeat(10_000) + "b();";
        let new = edit(&raw, id, &[("field A, onChange (JavaScript)", &code)]);
        assert!(new.unwrap_err().to_string().contains("is too large"));
    }

    #[test]
    fn events_that_are_not_possible() {
        let message = refused("C", &[("onChange (JavaScript)", "a();")]);
        assert!(
            message.contains("a form has no such event in browsers"),
            "{message}"
        );
        let message = refused("C", &[("onClick (client) (JavaScript)", "a();")]);
        assert!(
            message.contains("in the Notes client, but onLoad"),
            "{message}"
        );
        let message = refused("CU", &[("onSubmit (JavaScript)", "a();")]);
        assert!(message.contains("a subform has no such event"), "{message}");
        let message = refused("C", &[("field A, onLoad (JavaScript)", "a();")]);
        assert!(message.contains("a field has no such event"), "{message}");
        let message = refused("C", &[("field C, onChange (JavaScript)", "a();")]);
        assert!(message.contains("there is no field C"), "{message}");
        let message = refused("C", &[("onLoad (JavaScript)", "")]);
        assert!(message.contains("the code is missing"), "{message}");
        let twice = [
            ("onLoad (JavaScript)", "a();"),
            ("onLoad (JavaScript)", "b();"),
        ];
        assert!(refused("C", &twice).contains("is there twice"));
        let message = refused("C", &[("hotspot X, onClick (JavaScript)", "a();")]);
        assert!(message.contains("only hotspots that have"), "{message}");
        let message = refused("C", &[("action X, onClick (JavaScript)", "a();")]);
        assert!(message.contains("belongs to no action"), "{message}");
        // A button with a formula cannot have a script, too.
        assert!(!refused("C", &[("button F, onFocus (JavaScript)", "a();")]).is_empty());
    }
}

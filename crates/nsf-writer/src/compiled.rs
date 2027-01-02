//! Compile the LotusScript of design elements after a change, without Notes.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use nsf_core::{
    decode_lmbcs, walk_cd, CodeLanguage, Database, DesignCode, DesignKind, DesignSource, Locale,
    NoteClass, NoteItem, ResolvedNote, Result, Timedate,
};

use crate::codes::{
    compiled_items, divide_records, offset, ACTION, ACTIONS, COMPILED_SCRIPT, HOTSPOTS,
};
use crate::design::{add_own_items, design_changed};
use crate::edit::{check_version, find_note, next_time, refuse, store_in, u16_of, u32_of, Image};
use crate::record::Record;
use crate::script_compiler::{
    compile_script, upper_text, CompileError, ElementCompiler, ElementPart, References,
    AGENT_MODULE,
};
use crate::scripts::{
    ACTION as AGENT_ACTION, ACTION_COMPILED, ACTION_SCRIPT, ACTION_START, SCRIPT_DATA,
    SCRIPT_LIBRARY, SCRIPT_LIBRARY_COMPILED, TYPE_ACTION_COMPILED as TYPE_COMPILED,
};

/// Longer lines are cut in messages.
const MAX_LINE: usize = 60;
const ITEM_SIGN: u16 = 0x0001;
/// Begins each part of a script that Designer has stored.
const SCRIPT_MARK: &str = "'++LotusScript Development Environment:";
const FORWARD: &str = ":(Forward):";

const BODY: &str = "$Body";
/// The kind of a hotspot, its flags and the size of its script are in front of it.
const HOTSPOT_FLAGS: usize = 2;
const HOTSPOT_SIZE: usize = 6;
const HOTSPOT_DATA: usize = 8;
const HOTSPOT_SCRIPT: u32 = 0x100;
/// The size of the record of a button without its object.
const COMPILED_SCRIPT_LEN: usize = 12;

const ACTION_KIND: usize = 2;
const LOTUSSCRIPT_ACTION: usize = 2;
const ACTION_FLAGS: usize = 6;
const ACTION_NUMBER: usize = 14;
const SHARED_ACTION: u32 = 0x0001_0000;
const ACTION_TITLE_SIZE: usize = 10;
const ACTION_HIDE_SIZE: usize = 12;
const ACTION_TITLE: usize = 18;

/// Notes gives an agent this much compiled code in one item. It stores more
/// than that in another way.
const AGENT_DATA: usize = 65_380;

/// The result of [`compile_scripts`].
#[derive(Debug, Clone)]
pub struct CompiledScripts {
    /// The new database, or `None` if nothing was compiled.
    pub bytes: Option<Vec<u8>>,
    /// The titles of the elements that have all of their compiled code now.
    pub compiled: Vec<String>,
    /// What still has to be compiled by Notes. Most of these scripts are right,
    /// but use something that this compiler does not know.
    pub refused: Vec<RefusedScript>,
}

/// A script that was not compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedScript {
    pub note_id: u32,
    pub title: String,
    /// The part of the element, such as `action Send`; empty for the element
    /// itself.
    pub place: String,
    /// The line in the text of the script as `nsf-lens design` writes it. The
    /// first one is 1. Lines that Designer adds itself are not in it. A `BindEvents` that was
    /// added while writing counts, although it was not in the text before.
    pub line: Option<usize>,
    /// This line itself, without the spaces around it.
    pub text: String,
    pub message: String,
}

impl std::fmt::Display for RefusedScript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.title)?;
        if !self.place.is_empty() {
            write!(f, ", {}", self.place)?;
        }
        if let Some(line) = self.line {
            write!(f, ", line {line}")?;
            if !self.text.is_empty() {
                write!(f, " ({})", self.text)?;
            }
        }
        write!(f, ": {}", self.message)
    }
}

/// Compile the LotusScript that was changed since `before`, which is the
/// database before the first of these changes.
///
/// The other functions of this crate remove the compiled code of a script that
/// they change. This one adds the new code, as Notes would make it, as long as
/// it knows everything in the script. It is all or nothing for each element,
/// except for shared actions, which are independent. What is refused has to be
/// compiled by Notes before it runs.
///
/// Other elements that use a changed library are not compiled again. If one of
/// them has no compiled code and no signature, because the library was missing,
/// it gets its code now, too, with `changed` as the time of this change. For the
/// others, this is no further change. All of them have to be signed after that.
///
/// `include` returns the contents of a file for `%INCLUDE`, such as
/// [`IncludeFolders::read`](crate::IncludeFolders::read).
pub fn compile_scripts(
    db: &Database,
    before: &Database,
    include: &dyn Fn(&str) -> Option<Vec<u8>>,
    changed: Timedate,
) -> Result<CompiledScripts> {
    check_version(db, "LotusScript")?;
    let notes = db.enumerate_notes()?.notes;
    let (wanted, others) = uncompiled(db, &notes, before)?;
    let mut out = CompiledScripts {
        bytes: None,
        compiled: Vec::new(),
        refused: Vec::new(),
    };
    if wanted.is_empty() {
        return Ok(out);
    }
    let compiler = Compiler::new(db, &notes, &wanted, include)?;
    let mut new = compiler.compile_all(wanted);
    for (_, outcome) in &mut new {
        out.refused.append(&mut outcome.refused);
    }
    let late = compiler.compile_late(others, &new);

    new.retain(|n| !n.1.objects.is_empty());
    let all = new.iter().chain(&late).filter(|n| n.1.is_complete);
    out.compiled = all.map(|n| n.0.source.title.clone()).collect();
    if !new.is_empty() {
        let mut image = Image::new(db, None)?;
        for (element, outcome) in &new {
            element.store(db, &mut image, &outcome.objects, None)?;
        }
        out.bytes = Some(image.finish()?);
    }
    if let (Some(bytes), false) = (&out.bytes, late.is_empty()) {
        let db = Database::open(bytes)?;
        let mut changed = next_time(&db, changed)?;
        let mut image = Image::new(&db, Some(changed))?;
        for (n, (element, outcome)) in late.iter().enumerate() {
            if n > 0 {
                changed = image.tick().unwrap_or(changed);
            }
            element.store(&db, &mut image, &outcome.objects, Some(changed))?;
        }
        design_changed(&mut image, changed)?;
        out.bytes = Some(image.finish()?);
    }
    Ok(out)
}

/// The elements with scripts that have no compiled code: those that lost it or
/// are new since `before`, and those that had none and are not signed.
fn uncompiled(
    db: &Database,
    notes: &[ResolvedNote],
    before: &Database,
) -> Result<(Vec<Element>, Vec<Element>)> {
    let old: HashMap<u32, ResolvedNote> = (before.enumerate_notes()?.notes.into_iter())
        .filter(is_design)
        .map(|n| (n.rrv_identifier, n))
        .collect();
    let mut changed = Vec::new();
    let mut others = Vec::new();
    for note in notes.iter().filter(|n| is_design(n)) {
        let Some(element) = Element::read(db, note)? else {
            continue;
        };
        if element.is_compiled() {
            continue;
        }
        let old = old.get(&note.rrv_identifier);
        let old = old.filter(|o| o.header.unid_hex() == note.header.unid_hex());
        let version = |n: &ResolvedNote| (n.header.sequence_number, n.header.sequence_time);
        let is_changed = match old {
            Some(old) if version(old) == version(note) => false,
            Some(old) => element.is_changed(Element::read(before, old)?.as_ref()),
            None => true,
        };
        if is_changed {
            changed.push(element);
        } else if !element.is_signed {
            others.push(element);
        }
    }
    Ok((changed, others))
}

/// Has a design element compiled code for all of its LotusScript? This is also
/// the case if it has none.
pub fn has_compiled_scripts(db: &Database, note: &ResolvedNote) -> Result<bool> {
    let element = Element::read(db, note)?;
    Ok(element.map_or(true, |e| e.is_compiled()))
}

fn is_design(note: &ResolvedNote) -> bool {
    let class = note.header.note_class.of_element();
    let is_design = [
        NoteClass::FORM,
        NoteClass::VIEW,
        NoteClass::FILTER,
        NoteClass::FIELD,
    ]
    .contains(&class);
    is_design && !note.in_trash && !note.header.is_likely_deletion_stub()
}

/// Where the compiled code of a script belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Library,
    Agent,
    /// An item of its own.
    Item(String),
    /// Behind the record at this place in an item `$Body`.
    Button {
        item: usize,
        start: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// A library or an agent.
    Alone,
    Globals,
    Form,
    View,
    Database,
    Action,
    /// A shared action or a copy of it, with its number. It cannot use the globals.
    SharedAction(u16),
    Field,
    Button,
}

struct Script {
    part: Part,
    place: Place,
    /// As it is stored, with `\n` at the end of the lines.
    source: String,
    /// The part of the element for messages, and the name of a field.
    name: String,
    has_code: bool,
}

/// A design element with LotusScript.
struct Element {
    note: ResolvedNote,
    source: DesignSource,
    /// In the order in which Notes compiles them.
    scripts: Vec<Script>,
    /// Why the scripts cannot be compiled.
    problem: Option<&'static str>,
    is_signed: bool,
    /// The name of the module: the last one of the element, or all in a view.
    name: String,
}

/// What became of an element.
#[derive(Default)]
struct Outcome {
    objects: Vec<(Place, Vec<u8>)>,
    refused: Vec<RefusedScript>,
    is_complete: bool,
}

impl Element {
    /// `None` if it is no element with LotusScript.
    fn read(db: &Database, note: &ResolvedNote) -> Result<Option<Self>> {
        let Some(source) = db.design_source(note) else {
            return Ok(None);
        };
        let is_script = |c: &&DesignCode| c.language == CodeLanguage::LotusScript;
        let codes: Vec<&DesignCode> = source.codes.iter().filter(is_script).collect();
        if codes.is_empty() {
            return Ok(None);
        }
        let names = db.bucket_descriptor_block()?;
        let items = db.note_items(note);
        let items: Vec<(&str, &NoteItem<'_>)> = items
            .iter()
            .map(|i| {
                let name = names.as_ref().and_then(|n| n.name(i.name_id));
                (name.unwrap_or_default(), i)
            })
            .collect();
        let has = |name: &str| {
            let mut named = items.iter().filter(|i| i.0.eq_ignore_ascii_case(name));
            // Without compiled code, that of an agent has only its beginning.
            named.any(|i| i.1.data().len() > 2)
        };
        let scripts = read_scripts(&source, &codes, &items, &has);
        let mut problem = None;
        let has_text = |s: &&Script| shown_parts(&s.source).any(|p| !p.1.is_empty());
        if scripts.iter().filter(has_text).count() != codes.len() {
            problem =
                Some("one of its scripts is in a place that is not known, such as an image map");
        } else if !scripts.iter().all(|s| s.source.starts_with(SCRIPT_MARK)) {
            problem = Some("the script has none of the lines with which Designer divides it");
        }
        let title = items.iter().find(|i| i.0.eq_ignore_ascii_case("$TITLE"));
        let title = title.map_or(String::new(), |(_, item)| match item.as_text_list() {
            Some(names) => names.join("|"),
            None => item.as_text().replace('\n', "|"),
        });
        let name = match source.kind {
            DesignKind::View | DesignKind::Folder => title,
            _ => title.rsplit('|').next().unwrap_or_default().to_owned(),
        };
        Ok(Some(Self {
            note: *note,
            source,
            scripts,
            problem,
            is_signed: items.iter().any(|i| i.0 == "$Signature"),
            name,
        }))
    }

    fn is_compiled(&self) -> bool {
        self.problem.is_none() && self.scripts.iter().all(|s| s.has_code)
    }

    /// Is there a new script, or is compiled code gone?
    fn is_changed(&self, old: Option<&Self>) -> bool {
        let Some(old) = old else {
            return true;
        };
        let count = |e: &Self| e.scripts.iter().filter(|s| s.has_code).count();
        let same = |(a, b): (&Script, &Script)| a.source == b.source && a.name == b.name;
        self.scripts.len() != old.scripts.len()
            || !self.scripts.iter().zip(&old.scripts).all(same)
            || count(self) < count(old)
    }

    fn refusal(&self, script: Option<&Script>, message: impl Into<String>) -> RefusedScript {
        RefusedScript {
            note_id: self.note.rrv_identifier,
            title: self.source.title.clone(),
            place: script.map_or(String::new(), |s| s.name.clone()),
            line: None,
            text: String::new(),
            message: message.into(),
        }
    }

    /// Give the element its compiled code, as a change of its own if there is a
    /// time for it.
    fn store(
        &self,
        db: &Database,
        image: &mut Image<'_>,
        objects: &[(Place, Vec<u8>)],
        changed: Option<Timedate>,
    ) -> Result<()> {
        let title = &self.source.title;
        let note = find_note(db, self.note.rrv_identifier, title)?;
        let mut record = Record::read(db, &note, title)?;
        match changed {
            Some(changed) => record.count_version(changed),
            None => record.continue_change(),
        }
        // The numbers of the items stay as long as none is added or removed, so
        // the last button comes first.
        let mut buttons: HashMap<usize, Vec<(usize, &[u8])>> = HashMap::new();
        for (place, object) in objects {
            if let Place::Button { item, start } = place {
                buttons.entry(*item).or_default().push((*start, object));
            }
        }
        let mut buttons: Vec<_> = buttons.into_iter().collect();
        buttons.sort_by_key(|b| std::cmp::Reverse(b.0));
        let items = db.note_items(&note);
        for (item, objects) in buttons {
            let data = with_objects(title, items[item].data(), &objects)?;
            record.replace_at(item, title, data)?;
        }
        if self.source.kind != DesignKind::SharedActions {
            let old = compiled_items(db, &note)?;
            record.take_items(&old.iter().map(|n| &n[..]).collect::<Vec<_>>());
        }
        record.take_items(&["$Signature"]);
        let mut new = Vec::new();
        for (place, object) in objects {
            let mut add = |name, data| new.push((name, TYPE_COMPILED, ITEM_SIGN, data));
            match place {
                Place::Library => {
                    for part in object.chunks(SCRIPT_DATA) {
                        add(SCRIPT_LIBRARY_COMPILED, part.to_vec());
                    }
                }
                Place::Agent => {
                    let data = agent_code(object);
                    record.replace_data(ACTION_COMPILED, |_| Some(data))?;
                }
                Place::Item(name) => add(name, even(object)),
                Place::Button { .. } => {}
            }
        }
        let sequence = record.sequence_number();
        add_own_items(image, &mut record, &new, sequence)?;
        store_in(image, &note, record)
    }
}

/// The scripts of an element that are in known places.
fn read_scripts(
    source: &DesignSource,
    codes: &[&DesignCode],
    items: &[(&str, &NoteItem<'_>)],
    has: &dyn Fn(&str) -> bool,
) -> Vec<Script> {
    let mut out = Vec::new();
    // A long script can be in several items.
    let text = |name: &str| {
        let parts = items.iter().filter(|i| i.0.eq_ignore_ascii_case(name));
        let all: Vec<u8> = parts.flat_map(|i| i.1.data().to_vec()).collect();
        (!all.is_empty()).then(|| stored_text(&all))
    };
    match source.kind {
        DesignKind::ScriptLibrary => {
            out.extend(text(SCRIPT_LIBRARY).map(|source| Script {
                part: Part::Alone,
                place: Place::Library,
                source,
                name: String::new(),
                has_code: has(SCRIPT_LIBRARY_COMPILED),
            }));
            return out;
        }
        DesignKind::Agent => {
            let mut actions = items.iter().filter(|i| i.0 == AGENT_ACTION);
            out.extend(
                actions
                    .find_map(|i| agent_source(i.1.data()))
                    .map(|source| Script {
                        part: Part::Alone,
                        place: Place::Agent,
                        source,
                        name: String::new(),
                        has_code: has(ACTION_COMPILED),
                    }),
            );
            return out;
        }
        _ => {}
    }
    let mut item = |part, name: &str, compiled: &str, place: String| {
        out.extend(text(name).map(|source| Script {
            part,
            place: Place::Item(compiled.to_owned()),
            source,
            name: place,
            has_code: has(compiled),
        }));
    };
    let globals = || "globals".to_owned();
    item(Part::Globals, "$Script", "$$Script_O", globals());
    let view_globals = "$ViewGlobalScript";
    item(
        Part::Globals,
        view_globals,
        "$ViewGlobalScript_O",
        globals(),
    );
    item(Part::Form, "$$FormScript", "$$$FormScript_O", String::new());
    item(Part::View, "$ViewScript", "$ViewScript_O", String::new());
    item(Part::Database, "$DBScript", "$DBScript_O", String::new());

    // The name of a part, as in the text of the element.
    let place_of = |item: usize, start: usize| {
        let is_it = |c: &&&DesignCode| {
            c.location
                .is_some_and(|l| l.item == item && l.start == start)
        };
        codes.iter().find(is_it).map(|c| c.place.clone())
    };
    let actions = items
        .iter()
        .enumerate()
        .filter(|i| i.1 .0.eq_ignore_ascii_case(ACTIONS));
    let mut number = 0;
    for (index, (_, item)) in actions {
        let data = item.data();
        for record in walk_cd(data)
            .records
            .iter()
            .filter(|r| r.signature == ACTION)
        {
            let compiled = format!("$SCRIPTOBJ_{number}");
            number += 1;
            let Some((at, script)) = action_script(record.body) else {
                continue;
            };
            let head = record.bytes.len() - record.body.len();
            let start = offset(data, record) + head + at;
            let part = match u32_of(record.body, ACTION_FLAGS) & SHARED_ACTION {
                0 => Part::Action,
                _ => Part::SharedAction(u16_of(record.body, ACTION_NUMBER) as u16),
            };
            out.extend(place_of(index, start).map(|name| Script {
                part,
                has_code: has(&compiled),
                place: Place::Item(compiled),
                source: stored_text(script),
                name,
            }));
        }
    }

    for (index, (name, item)) in items.iter().enumerate() {
        let Some(place) = place_of(index, 0) else {
            continue;
        };
        if let Some(field) = name
            .strip_prefix("$$")
            .filter(|_| place.starts_with("field "))
        {
            let compiled = format!("${field}_O");
            out.push(Script {
                part: Part::Field,
                has_code: has(&compiled),
                place: Place::Item(compiled),
                source: stored_text(item.data()),
                name: format!("field {field}"),
            });
        }
    }

    for (index, (_, item)) in items
        .iter()
        .enumerate()
        .filter(|i| i.1 .0.eq_ignore_ascii_case(BODY))
    {
        let data = item.data();
        let records = walk_cd(data).records;
        for (n, record) in records.iter().enumerate() {
            let Some(script) = button_script(record.signature, record.body) else {
                continue;
            };
            let start = offset(data, record);
            let head = record.bytes.len() - record.body.len();
            let next = records.get(n + 1);
            out.extend(
                place_of(index, start + head + HOTSPOT_DATA).map(|name| Script {
                    part: Part::Button,
                    place: Place::Button { item: index, start },
                    source: stored_text(script),
                    name,
                    has_code: next.is_some_and(|r| r.signature == COMPILED_SCRIPT),
                }),
            );
        }
    }
    out
}

/// The text up to its zero byte.
fn stored_text(data: &[u8]) -> String {
    let end = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    decode_lmbcs(&data[..end])
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

fn agent_source(data: &[u8]) -> Option<String> {
    let records = walk_cd(data).records;
    let record = records.iter().find(|r| r.signature == ACTION_SCRIPT)?;
    let size = (record.body.len() >= 8).then(|| u32_of(record.body, 4) as usize)?;
    Some(stored_text(record.body.get(8..size.checked_add(8)?)?))
}

/// The script of an action and where it is in the record.
fn action_script(body: &[u8]) -> Option<(usize, &[u8])> {
    let is_script = body.len() > ACTION_TITLE && u16_of(body, ACTION_KIND) == LOTUSSCRIPT_ACTION;
    let sizes = is_script.then(|| [ACTION_TITLE_SIZE, ACTION_HIDE_SIZE].map(|at| u16_of(body, at)));
    let [title, hide] = sizes?;
    let start = ACTION_TITLE + title.next_multiple_of(2);
    let end = body.len().checked_sub(hide)?;
    Some((start, body.get(start..end)?))
}

fn button_script(signature: u16, body: &[u8]) -> Option<&[u8]> {
    let is_script = HOTSPOTS.contains(&signature)
        && body.len() > HOTSPOT_DATA
        && u32_of(body, HOTSPOT_FLAGS) & HOTSPOT_SCRIPT != 0;
    let size = is_script.then(|| u16_of(body, HOTSPOT_SIZE))?;
    body.get(HOTSPOT_DATA..HOTSPOT_DATA + size)
}

/// Notes fills up an object with a byte of any value.
fn even(object: &[u8]) -> Vec<u8> {
    let mut out = object.to_vec();
    out.resize(object.len().next_multiple_of(2), 0);
    out
}

fn agent_code(object: &[u8]) -> Vec<u8> {
    let object = even(object);
    let mut out = ACTION_START.to_vec();
    out.extend(ACTION_SCRIPT.to_le_bytes());
    out.extend(((object.len() + 12) as u16).to_le_bytes());
    out.extend([0; 4]);
    out.extend((object.len() as u32).to_le_bytes());
    out.extend(object);
    out
}

/// The records of rich text with the objects behind the buttons at these places.
fn with_objects(title: &str, data: &[u8], objects: &[(usize, &[u8])]) -> Result<Vec<Vec<u8>>> {
    let walk = walk_cd(data);
    if walk.unread > 0 {
        return Err(refuse(title, "has contents that are not readable"));
    }
    let mut groups: Vec<Vec<Vec<u8>>> = Vec::new();
    let mut has_new = false;
    for record in &walk.records {
        // The old object.
        if std::mem::take(&mut has_new) && record.signature == COMPILED_SCRIPT {
            continue;
        }
        let start = offset(data, record);
        let end = (start + record.bytes.len()).next_multiple_of(2);
        groups.push(vec![data[start..data.len().min(end)].to_vec()]);
        if let Some((_, object)) = objects.iter().find(|o| o.0 == start) {
            let object = even(object);
            let len = u16::try_from(COMPILED_SCRIPT_LEN + object.len());
            let len =
                len.map_err(|_| refuse(title, "the compiled code of a button is too long"))?;
            let mut new = COMPILED_SCRIPT.to_le_bytes().to_vec();
            new.extend(len.to_le_bytes());
            new.extend((object.len() as u32).to_le_bytes());
            new.extend([0; 4]);
            new.extend(object);
            groups.push(vec![new]);
            has_new = true;
        }
    }
    Ok(divide_records(groups, data.len() % 2 == 1))
}

/// A script library of the database.
struct Library {
    id: u32,
    /// In lower case.
    names: Vec<String>,
    object: Option<Vec<u8>>,
    /// Its classes are found when a script runs.
    is_java: bool,
}

/// Is in `$Flags` of script libraries with Java code.
const JAVA_LIBRARY: char = 'j';

struct Compiler<'a> {
    include: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    /// How letters beyond ASCII in included files are read.
    letters: Cell<Letters>,
    /// Whether an included file has such letters.
    has_letters: Cell<bool>,
    libraries: RefCell<Vec<Library>>,
    /// The scripts of the shared actions by their numbers.
    shared_actions: HashMap<u16, String>,
    /// The elements that are not compiled yet.
    waiting: RefCell<Vec<u32>>,
    /// A library that has to be compiled first.
    needed: RefCell<Option<u32>>,
    /// Why a library cannot be used.
    problem: RefCell<Option<String>>,
}

/// Notes reads included files in the character set of Windows, which is not known
/// here. So such letters are read in two ways, none of them right. If the
/// result is the same, they make no difference, as in remarks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Letters {
    Latin,
    Cyrillic,
}

impl Letters {
    fn read(self, bytes: &[u8]) -> String {
        let letter = |byte: &u8| match (byte.is_ascii(), self) {
            (true, _) => char::from(*byte),
            (_, Self::Latin) => char::from_u32(0x80 + u32::from(*byte)).unwrap_or_default(),
            (_, Self::Cyrillic) => {
                char::from_u32(0x410 + u32::from(*byte & 0x3F)).unwrap_or_default()
            }
        };
        bytes.iter().map(letter).collect()
    }
}

impl<'a> Compiler<'a> {
    fn new(
        db: &Database,
        notes: &[ResolvedNote],
        waiting: &[Element],
        include: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<Self> {
        let names = db.bucket_descriptor_block()?;
        let mut shared_actions: HashMap<u16, String> = HashMap::new();
        // Variants in several languages can have different scripts with one number.
        let mut unclear = HashSet::new();
        let is_form =
            |n: &&ResolvedNote| is_design(n) && n.header.note_class.of_element() == NoteClass::FORM;
        for note in notes.iter().filter(is_form) {
            let element = Element::read(db, note)?;
            let element = element.filter(|e| e.source.kind == DesignKind::SharedActions);
            for script in element.into_iter().flat_map(|e| e.scripts) {
                if let Part::SharedAction(number) = script.part {
                    let old = shared_actions.insert(number, script.source.clone());
                    if old.is_some_and(|old| old != script.source) {
                        unclear.insert(number);
                    }
                }
            }
        }
        shared_actions.retain(|number, _| !unclear.contains(number));
        let mut libraries = Vec::new();
        let is_script = |n: &&ResolvedNote| {
            is_design(n) && n.header.note_class.of_element() == NoteClass::FILTER
        };
        for note in notes.iter().filter(is_script) {
            let source = db.design_source(note);
            let source = source.filter(|s| {
                let is_script = |c: &DesignCode| c.language == CodeLanguage::LotusScript;
                s.kind == DesignKind::ScriptLibrary
                    && (s.codes.iter().any(is_script) || s.flags.contains(JAVA_LIBRARY))
            });
            let Some(source) = source else {
                continue;
            };
            let items = db.note_items(note);
            let compiled = |i: &&NoteItem<'_>| {
                let name = names.as_ref().and_then(|n| n.name(i.name_id));
                name == Some(SCRIPT_LIBRARY_COMPILED)
            };
            let parts = items.iter().filter(compiled);
            let object: Vec<u8> = parts.flat_map(|i| i.data().to_vec()).collect();
            let is_java = source.flags.contains(JAVA_LIBRARY);
            let all = std::iter::once(source.title).chain(source.aliases);
            libraries.push(Library {
                id: note.rrv_identifier,
                names: all.map(|n| n.trim().to_lowercase()).collect(),
                object: (!object.is_empty()).then_some(object),
                is_java,
            });
        }
        Ok(Self {
            include,
            letters: Cell::new(Letters::Latin),
            has_letters: Cell::default(),
            libraries: RefCell::new(libraries),
            shared_actions,
            waiting: RefCell::new(waiting.iter().map(|e| e.note.rrv_identifier).collect()),
            needed: RefCell::default(),
            problem: RefCell::default(),
        })
    }

    /// Whether a script library has Java code. Two with the same name are left
    /// to [`Self::library`].
    fn is_java(&self, name: &str) -> bool {
        let libraries = self.libraries.borrow();
        let wanted = name.trim().to_lowercase();
        let mut found = libraries.iter().filter(|l| l.names.contains(&wanted));
        found.next().is_some_and(|l| l.is_java) && found.next().is_none()
    }

    fn library(&self, name: &str) -> Option<Vec<u8>> {
        let fail = |message: String| {
            self.problem.borrow_mut().get_or_insert(message);
            None
        };
        let libraries = self.libraries.borrow();
        let wanted = name.trim().to_lowercase();
        let mut found = libraries.iter().filter(|l| l.names.contains(&wanted));
        let (first, second) = (found.next(), found.next());
        let Some(library) = first else {
            return fail(format!(
                "there is no script library \"{name}\" in the database"
            ));
        };
        if second.is_some() {
            return fail(format!("there are several script libraries \"{name}\""));
        }
        if self.waiting.borrow().contains(&library.id) {
            self.needed.borrow_mut().get_or_insert(library.id);
            return fail(format!(
                "the script library \"{name}\" uses this one itself"
            ));
        }
        match &library.object {
            None => fail(format!("the script library \"{name}\" is not compiled")),
            object => object.clone(),
        }
    }

    /// Compile elements, with the libraries that they use before them.
    fn compile_all(&self, elements: Vec<Element>) -> Vec<(Element, Outcome)> {
        let mut done: HashMap<u32, Outcome> = HashMap::new();
        for element in &elements {
            let mut open = vec![element];
            while let Some(&element) = open.last() {
                let id = element.note.rrv_identifier;
                if done.contains_key(&id) {
                    open.pop();
                    continue;
                }
                self.needed.take();
                let outcome = self.compile(element);
                let needed = self.needed.take();
                let is_open = |id| open.iter().any(|o| o.note.rrv_identifier == id);
                let needed = needed.filter(|id| !is_open(*id));
                let needed = elements
                    .iter()
                    .find(|e| Some(e.note.rrv_identifier) == needed);
                if let Some(needed) = needed {
                    open.push(needed);
                    continue;
                }
                self.finish(element, &outcome);
                done.insert(id, outcome);
                open.pop();
            }
        }
        let elements = elements.into_iter();
        let all = elements.map(|e| (done.remove(&e.note.rrv_identifier), e));
        all.map(|(outcome, e)| (e, outcome.unwrap_or_default()))
            .collect()
    }

    /// Compile those that use a library that has just been compiled.
    fn compile_late(
        &self,
        mut elements: Vec<Element>,
        new: &[(Element, Outcome)],
    ) -> Vec<(Element, Outcome)> {
        let names = |element: &Element, outcome: &Outcome| {
            let is_library = element.source.kind == DesignKind::ScriptLibrary;
            let source = (is_library && outcome.is_complete).then_some(&element.source);
            let names = source.map(|s| std::iter::once(&s.title).chain(&s.aliases));
            let names = names.into_iter().flatten().map(|n| n.trim().to_lowercase());
            names.collect::<Vec<_>>()
        };
        let mut known: Vec<String> = new.iter().flat_map(|n| names(&n.0, &n.1)).collect();
        let mut out = Vec::new();
        // Some need another library, too, which can come later.
        let mut refused = Vec::new();
        loop {
            let uses = |e: &Element| e.scripts.iter().any(|s| uses_one_of(&s.source, &known));
            let Some(at) = elements.iter().position(uses) else {
                return out;
            };
            let element = elements.remove(at);
            let outcome = self.compile(&element);
            if !outcome.objects.is_empty() {
                self.finish(&element, &outcome);
                known.extend(names(&element, &outcome));
                out.push((element, outcome));
                elements.append(&mut refused);
            } else {
                refused.push(element);
            }
        }
    }

    /// This element is ready, and others can use it if it was compiled.
    fn finish(&self, element: &Element, outcome: &Outcome) {
        let id = element.note.rrv_identifier;
        self.waiting.borrow_mut().retain(|w| *w != id);
        let mut libraries = self.libraries.borrow_mut();
        if let Some(library) = libraries.iter_mut().find(|l| l.id == id) {
            library.object = outcome.objects.first().map(|o| o.1.clone());
        }
    }

    /// The text of a file for `%INCLUDE`.
    fn included(&self, name: &str) -> Option<String> {
        let bytes = (self.include)(name)?;
        if !bytes.is_ascii() {
            self.has_letters.set(true);
        }
        if bytes.contains(&0) {
            let message = format!("the file \"{name}\" for %INCLUDE is no text");
            self.problem.borrow_mut().get_or_insert(message);
            return None;
        }
        Some(self.letters.get().read(&bytes))
    }

    fn compile(&self, element: &Element) -> Outcome {
        self.letters.set(Letters::Latin);
        self.has_letters.set(false);
        let mut out = self.compile_once(element);
        if self.has_letters.get() && !out.objects.is_empty() {
            self.letters.set(Letters::Cyrillic);
            if self.compile_once(element).objects != out.objects {
                let message = "an included file has letters beyond ASCII, which computers can \
                               read in different ways";
                out = Outcome::default();
                out.refused.push(element.refusal(None, message));
            }
        }
        out
    }

    fn compile_once(&self, element: &Element) -> Outcome {
        let mut out = Outcome::default();
        if let Some(problem) = element.problem {
            out.refused.push(element.refusal(None, problem));
            return out;
        }
        let library = |name: &str| self.library(name);
        let references = References {
            library: &library,
            java: &|name| self.is_java(name),
            include: &|name| self.included(name),
            formula: &compile_formula,
        };
        let is_shared = element.source.kind == DesignKind::SharedActions;
        let mut compiler = ElementCompiler::new(&element.name, references);
        for script in &element.scripts {
            if is_shared && script.has_code {
                continue;
            }
            self.problem.take();
            let source = &script.source;
            let object = match script.part {
                Part::Alone if script.place == Place::Agent => {
                    compile_script(source, AGENT_MODULE, &references)
                }
                Part::Alone => {
                    let module = upper_text(&element.name);
                    compile_script(source, &module, &references)
                }
                Part::SharedAction(number) if !is_shared => {
                    // Copies can be older than the action. Notes takes the new one.
                    let source = self.shared_actions.get(&number).unwrap_or(source);
                    // Notes counts the libraries as if it were one of the others.
                    let _ = compiler.compile(ElementPart::Action, source);
                    self.problem.take();
                    let mut alone = ElementCompiler::new(&element.name, references);
                    alone.compile(ElementPart::Action, source)
                }
                part => {
                    let part = match part {
                        Part::Globals => ElementPart::Globals,
                        Part::Form => ElementPart::Form,
                        Part::View => ElementPart::View,
                        Part::Database => ElementPart::Database,
                        Part::Action | Part::SharedAction(_) => ElementPart::Action,
                        Part::Button => ElementPart::Button,
                        _ => ElementPart::Field(script.name.trim_start_matches("field ")),
                    };
                    compiler.compile(part, source)
                }
            };
            let refused = match object {
                Err(error) => self.refusal(element, script, &error),
                Ok(object) => match too_large(script, &object) {
                    Some(message) => element.refusal(Some(script), message),
                    None => {
                        out.objects.push((script.place.clone(), object));
                        continue;
                    }
                },
            };
            out.refused.push(refused);
            if !is_shared {
                // The others depend on it.
                out.objects.clear();
                return out;
            }
        }
        out.is_complete = out.refused.is_empty();
        out
    }

    fn refusal(&self, element: &Element, script: &Script, error: &CompileError) -> RefusedScript {
        let problem = self.problem.take();
        let mut message = problem.unwrap_or_else(|| error.message.clone());
        if let Some((file, line)) = &error.included {
            message = format!("{file}, line {line}: {message}");
        }
        let line = shown_line(&script.source, error.line);
        let text = script.source.lines().nth(error.line.saturating_sub(1));
        let text = text.filter(|_| line.is_some()).unwrap_or_default();
        RefusedScript {
            line,
            text: text.trim().chars().take(MAX_LINE).collect(),
            ..element.refusal(Some(script), message)
        }
    }
}

/// Is there a line such as `Use "Tools"` with one of these names?
fn uses_one_of(source: &str, names: &[String]) -> bool {
    source.lines().any(|line| {
        let line = line.trim_start().to_lowercase();
        let rest = line
            .strip_prefix("use")
            .filter(|r| !r.starts_with(char::is_alphanumeric));
        let name = rest.and_then(|r| r.split(['"', '|', '{']).nth(1));
        let name = name.map(|n| n.trim_end_matches('}').trim());
        name.is_some_and(|name| names.iter().any(|n| n == name))
    })
}

/// Notes stores larger ones in ways that are not known, or not known enough.
fn too_large(script: &Script, object: &[u8]) -> Option<&'static str> {
    let limit = match script.place {
        Place::Library => return None,
        Place::Agent => AGENT_DATA,
        _ => SCRIPT_DATA,
    };
    (object.len() > limit).then_some("the compiled code is too large for one item")
}

/// The formula of an `Evaluate`. Notes reads numbers and dates in it as the
/// computer writes them, which is not known here.
fn compile_formula(text: &str) -> std::result::Result<Vec<u8>, String> {
    let now = Timedate {
        inner_0: 0,
        inner_1: 0,
    };
    let compile = |locale: &Locale| {
        let formula = nsf_core::Formula::parse(text, locale).map_err(|e| e.to_string())?;
        formula.compile(locale, now).map_err(|e| e.to_string())
    };
    let formula = compile(&Locale::us())?;
    match compile(&Locale::german()) {
        Ok(other) if other == formula => Ok(formula),
        _ => Err("it has a number or date that computers can read in different ways".into()),
    }
}

/// The parts of a stored script: the number of its first line with text,
/// from 0, and its lines without empty ones around them. Those that Designer makes
/// itself have none.
fn shown_parts(source: &str) -> impl Iterator<Item = (usize, Vec<&str>)> {
    let lines: Vec<&str> = source.lines().collect();
    let mut start = 0;
    std::iter::from_fn(move || {
        let mark = lines.get(start)?;
        let first = start + 1;
        let is_mark = |l: &&str| l.starts_with(SCRIPT_MARK);
        let rest = &lines[first..];
        let len = rest.iter().position(is_mark).unwrap_or(rest.len());
        start = first + len;
        let part = &rest[..len];
        let leading = part.iter().take_while(|l| l.is_empty()).count();
        let end = part.iter().rposition(|l| !l.trim().is_empty());
        let shown = match end {
            Some(end) if !mark.contains(FORWARD) => part[leading..=end].to_vec(),
            _ => Vec::new(),
        };
        Some((first + leading, shown))
    })
}

/// The line of a stored script in its text without the lines of Designer, which
/// has one empty line between the parts.
fn shown_line(source: &str, line: usize) -> Option<usize> {
    let line = line.checked_sub(1)?;
    let mut before = 0;
    for (first, shown) in shown_parts(source) {
        if (first..first + shown.len()).contains(&line) {
            return Some(before + line - first + 1);
        }
        if !shown.is_empty() {
            before += shown.len() + 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::insert_own_note;
    use crate::lotusscript::designer_source;
    use crate::{create_database, create_design, replace_element_file, NewDesign, NewKind};
    use nsf_core::{Action, ActionBar, ActionClick, ITEM_SUMMARY};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const LATER: Timedate = Timedate {
        inner_0: 6_100_000,
        inner_1: 2_470_000,
    };
    const AREA: &str = "Option Public\nFunction Area(a As Long, b As Long) As Long\n\
                        Area = a * b\nEnd Function\n";

    fn open(raw: &[u8]) -> Database {
        Database::open(raw).unwrap()
    }

    fn agent(uses: &str) -> String {
        format!("Use \"{uses}\"\nSub Initialize\nPrint Area(2, 3)\nEnd Sub\n")
    }

    /// Adds agents, and libraries for names that begin with `L`.
    fn add(raw: &[u8], elements: &[(&str, &str)]) -> (Vec<u8>, Vec<u32>) {
        let new = elements.iter().map(|(title, contents)| NewDesign {
            kind: match title.starts_with('L') {
                true => NewKind::LotusScriptLibrary,
                false => NewKind::LotusScriptAgent,
            },
            title,
            contents: contents.as_bytes(),
        });
        let new: Vec<_> = new.collect();
        create_design(&open(raw), &new, &Locale::us(), TIME).unwrap()
    }

    fn change(raw: &[u8], id: u32, text: &str) -> Vec<u8> {
        let new = replace_element_file(&open(raw), id, 0, text.as_bytes(), &Locale::us(), TIME);
        new.unwrap().bytes.unwrap()
    }

    fn compile(raw: &[u8], before: &[u8]) -> CompiledScripts {
        compile_scripts(&open(raw), &open(before), &|_| None, LATER).unwrap()
    }

    /// The contents of an item, which can be divided.
    fn item(raw: &[u8], id: u32, name: &str) -> Vec<u8> {
        let db = open(raw);
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let note = find_note(&db, id, "").unwrap();
        let items = db.note_items(&note);
        let items = items.iter().filter(|i| names.name(i.name_id) == Some(name));
        items.flat_map(|i| i.data().to_vec()).collect()
    }

    fn version(raw: &[u8], id: u32) -> (u16, Timedate) {
        let note = find_note(&open(raw), id, "").unwrap();
        let header = note.header;
        (header.sequence_number as u16, header.sequence_time)
    }

    fn is_compiled(raw: &[u8], id: u32) -> bool {
        let db = open(raw);
        has_compiled_scripts(&db, &find_note(&db, id, "").unwrap()).unwrap()
    }

    fn messages(new: &CompiledScripts) -> Vec<String> {
        new.refused.iter().map(|r| r.to_string()).collect()
    }

    #[test]
    fn libraries_are_compiled_before_those_that_use_them() {
        let empty = create_database("Test", TIME).unwrap();
        let second = AREA.replace("Option Public", "Option Public\nUse \"L1\"");
        let second = second
            .replace("Area", "Twice")
            .replace("a * b", "Area(a, b) * 2");
        let elements = [("Run", &agent("l1")[..]), ("L2", &second), ("L1", AREA)];
        let (raw, ids) = add(&empty, &elements);
        assert!(!ids.iter().any(|id| is_compiled(&raw, *id)));
        let new = compile(&raw, &empty);
        assert_eq!((new.compiled.len(), new.refused.len()), (3, 0));
        let bytes = new.bytes.unwrap();
        assert!(ids.iter().all(|id| is_compiled(&bytes, *id)));
        // This is no further change.
        assert!(ids
            .iter()
            .all(|id| version(&bytes, *id) == version(&raw, *id)));

        let library = item(&bytes, ids[2], SCRIPT_LIBRARY_COMPILED);
        let source = designer_source(AREA).unwrap();
        let object = compile_script(&source, "L1", &References::NONE).unwrap();
        assert_eq!(library, object);
        let find = |name: &str| (name == "l1").then(|| object.clone());
        let references = References {
            library: &find,
            ..References::NONE
        };
        let source = designer_source(&agent("l1")).unwrap();
        let object = compile_script(&source, AGENT_MODULE, &references).unwrap();
        assert_eq!(item(&bytes, ids[0], ACTION_COMPILED), agent_code(&object));

        // Only what was changed is compiled again.
        assert!(compile(&bytes, &bytes).bytes.is_none());
        let changed = change(&bytes, ids[2], &AREA.replace("a * b", "a + b"));
        let new = compile(&changed, &bytes);
        assert_eq!(new.compiled, ["L1"]);
        let bytes = new.bytes.unwrap();
        assert_ne!(item(&bytes, ids[2], SCRIPT_LIBRARY_COMPILED), library);
        assert_eq!(item(&bytes, ids[0], ACTION_COMPILED), agent_code(&object));
    }

    /// The flags of the design note say that a library has Java code.
    #[test]
    fn libraries_with_java_are_not_needed_compiled() {
        let empty = create_database("Test", TIME).unwrap();
        let script = "Use \"L1\"\nSub Initialize\nDim s As New JavaSession\nEnd Sub\n";
        let (raw, ids) = add(&empty, &[("Run", script), ("L1", AREA)]);
        assert_eq!(compile(&raw, &empty).compiled, ["L1"]);

        let db = open(&raw);
        let note = find_note(&db, ids[1], "").unwrap();
        let mut record = Record::read(&db, &note, "").unwrap();
        record.take_items(&["$ScriptLib"]);
        record
            .replace_data("$Flags", |_| Some(b"sj34Q".to_vec()))
            .unwrap();
        let mut image = Image::new(&db, None).unwrap();
        store_in(&mut image, &note, record).unwrap();
        let raw = image.finish().unwrap();
        let new = compile(&raw, &empty);
        assert_eq!(new.compiled, ["Run"], "{:?}", messages(&new));
        assert!(is_compiled(&new.bytes.unwrap(), ids[0]));
    }

    #[test]
    fn what_cannot_be_compiled_is_named() {
        let empty = create_database("Test", TIME).unwrap();
        let wrong = "Dim n As Integer\n\nSub Initialize\nn = 1\nPrint n +\nEnd Sub\n";
        let circle = |name: &str| format!("Use \"{name}\"\n{AREA}");
        let elements = [
            ("A1", wrong),
            ("A2", &agent("L9")[..]),
            ("A3", "Sub Initialize\nPrint 1\nEnd Sub\n"),
            ("A4", &agent("L1")),
            ("L1", &circle("L2")),
            ("L2", &circle("L1")),
        ];
        let (raw, ids) = add(&empty, &elements);
        let new = compile(&raw, &empty);
        assert_eq!(new.compiled, ["A3"]);
        let messages = messages(&new);
        assert!(
            messages[0].starts_with("A1, line 5 (Print n +): "),
            "{messages:?}"
        );
        let library = |name: &str| format!("the script library \"{name}\"");
        for (message, end) in messages[1..].iter().zip([
            "there is no script library \"L9\" in the database".to_owned(),
            library("L1") + " is not compiled",
            library("L2") + " is not compiled",
            library("L1") + " uses this one itself",
        ]) {
            assert!(message.ends_with(&end), "{message}");
        }
        let bytes = new.bytes.unwrap();
        let compiled = ids.iter().map(|id| is_compiled(&bytes, *id));
        assert_eq!(
            compiled.collect::<Vec<_>>(),
            [false, false, true, false, false, false]
        );
    }

    #[test]
    fn included_files_are_read() {
        let empty = create_database("Test", TIME).unwrap();
        let script = "%INCLUDE \"names\"\nSub Initialize\nPrint NUMBER\nEnd Sub\n";
        let (raw, ids) = add(&empty, &[("Run", script)]);
        let compile = |file: &'static [u8]| {
            let include = |name: &str| (name == "names").then(|| file.to_vec());
            compile_scripts(&open(&raw), &open(&empty), &include, LATER).unwrap()
        };
        let new = compile(b"Const NUMBER = 5\r\n");
        assert!(is_compiled(&new.bytes.unwrap(), ids[0]));
        // Letters of an unknown character set are possible in remarks only.
        let new = compile(b"' \xE4\nConst NUMBER = 5\r\n");
        assert_eq!(new.compiled, ["Run"]);
        for (file, end) in [
            (&b"Const NUMBER = \"\xE4\"\n"[..], "read in different ways"),
            (
                b"Const NUMBER = 5\nConst GR\xD6SSE = 1",
                "read in different ways",
            ),
            (b"Const NUMBER = 5\0", "for %INCLUDE is no text"),
        ] {
            let messages = messages(&compile(file));
            assert!(messages[0].ends_with(end), "{messages:?}");
        }
        let new = super::tests::compile(&raw, &empty);
        let message =
            "Run, line 1 (%INCLUDE \"names\"): the file \"names\" for %INCLUDE is missing";
        assert_eq!(messages(&new), [message]);
    }

    /// An agent gets its code when its library is there.
    #[test]
    fn a_library_can_come_later() {
        let empty = create_database("Test", TIME).unwrap();
        let (first, agents) = add(&empty, &[("Run", &agent("L1"))]);
        assert!(compile(&first, &empty).bytes.is_none());
        let (second, _) = add(&first, &[("L1", AREA)]);
        let new = compile(&second, &first);
        assert_eq!(new.compiled, ["L1", "Run"]);
        let bytes = new.bytes.unwrap();
        assert!(is_compiled(&bytes, agents[0]));
        // This is a change of an element that nobody has edited.
        let (old, new) = (version(&first, agents[0]), version(&bytes, agents[0]));
        assert_eq!(old.0 + 1, new.0);
    }

    const FORM: &str = "\
        title: Order\n\n\
        ---- text ----\n\
        Amount: [Amount]\n\
        [Check]\n\n\
        ---- fields ----\n\
        Amount: number, editable\n\n\
        ---- buttons ----\n\
        Check: at most 5.08cm wide, 1 line\n\n\
        ---- actions ----\n\
        action 1: \"Shared\" (shared action 7)\n\
        action 2: \"Send\"\n\n";

    fn script(name: &str, statement: &str) -> String {
        format!(
            "---- {name} (LotusScript) ----\n\
             Sub Click(Source As Button)\n{statement}\nEnd Sub\n\n"
        )
    }

    fn stored(source: &str) -> Vec<u8> {
        let source = designer_source(source).unwrap();
        crate::scripts::encode_lotusscript(&source).concat()
    }

    /// A form with globals, a button and actions, and the shared action that it uses.
    fn form(statement: &str) -> (Vec<u8>, Vec<u8>, u32) {
        let empty = create_database("Test", TIME).unwrap();
        let db = open(&empty);
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let source = "Sub Click(Source As Button)\nPrint \"new\"\nEnd Sub\n";
        let click = ActionClick::LotusScript(stored(source));
        let mut bar = ActionBar::plain();
        bar.actions.push(Action::new("Shared", "", click).unwrap());
        let mut bar = bar.pieces().concat();
        let records = walk_cd(&bar).records;
        let action = records.iter().find(|r| r.signature == ACTION).unwrap();
        let action = offset(&bar, action) + action.bytes.len() - action.body.len();
        // Both numbers of a shared action.
        bar[action + 4] |= 1;
        bar[action + ACTION_FLAGS + 2] |= 1;
        bar[action + ACTION_NUMBER] = 7;
        let text = 0x500;
        let items = [
            ("$TITLE", text, ITEM_SUMMARY, b"$ACTIONS".to_vec()),
            ("$Flags", text, ITEM_SUMMARY, b"34yQC".to_vec()),
            (ACTIONS, 1, ITEM_SIGN, bar),
        ];
        insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        let globals = stored("Public opened As Integer\n");
        let events = "Sub Postopen(Source As Notesuidocument)\nopened = 1\nEnd Sub\n";
        let items = [
            ("$TITLE", text, ITEM_SUMMARY, b"Order".to_vec()),
            ("$Flags", text, ITEM_SUMMARY, b"C".to_vec()),
            ("$Script", text, ITEM_SIGN, globals),
            ("$$FormScript", text, ITEM_SIGN, stored(events)),
            ("$Body", 1, 0, vec![0x81, 2, 0x83, 4, 1, 0]),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        let before = image.finish().unwrap();
        let db = open(&before);
        let present = db.design_source(&find_note(&db, id, "").unwrap()).unwrap();
        let present = present.text(None);
        let scripts = &present[present.find("---- globals").unwrap()..];
        let text = FORM.to_owned()
            + scripts.trim_end()
            + "\n\n"
            + &script("button Check", statement)
            + &script("action Send", "Print opened + 1");
        (change(&before, id, &text), empty, id)
    }
    #[test]
    fn all_scripts_of_a_form_are_compiled() {
        let (raw, before, id) = form("Print opened");
        let new = compile(&raw, &before);
        assert_eq!(messages(&new), [""; 0]);
        assert_eq!(new.compiled, ["$ACTIONS", "Order"]);
        let bytes = new.bytes.unwrap();
        assert!(is_compiled(&bytes, id));
        for name in [
            "$$Script_O",
            "$$$FormScript_O",
            "$SCRIPTOBJ_0",
            "$SCRIPTOBJ_1",
        ] {
            let object = item(&bytes, id, name);
            assert!(object[4..].starts_with(b"LSOB"), "{name}");
            assert_eq!(object.len() % 2, 0);
        }
        // The object of the button follows its record, and the text stays.
        let body = item(&bytes, id, BODY);
        let records = walk_cd(&body).records;
        let at = records.iter().position(|r| r.signature == COMPILED_SCRIPT);
        let at = at.unwrap();
        assert!(button_script(records[at - 1].signature, records[at - 1].body).is_some());
        assert_eq!(&records[at].body[12..16], b"LSOB");
        let old = item(&raw, id, BODY);
        let rest = records.iter().filter(|r| r.signature != COMPILED_SCRIPT);
        let rest: Vec<_> = rest.map(|r| r.bytes).collect();
        let old: Vec<_> = walk_cd(&old)
            .records
            .iter()
            .map(|r| r.bytes.to_vec())
            .collect();
        assert_eq!(rest, old);
        assert!(compile(&bytes, &bytes).bytes.is_none());
    }

    /// Either all scripts of a form are compiled or none.
    #[test]
    fn a_form_is_compiled_as_a_whole() {
        let (raw, before, id) = form("Print 1 +");
        let new = compile(&raw, &before);
        assert_eq!(new.compiled, ["$ACTIONS"]);
        let messages = messages(&new);
        assert_eq!(messages.len(), 1);
        let start = "Order, button Check, line 8 (Print 1 +): ";
        assert!(messages[0].starts_with(start), "{messages:?}");
        let bytes = new.bytes.unwrap();
        assert!(!is_compiled(&bytes, id));
        assert!(item(&bytes, id, "$$Script_O").is_empty());
    }

    #[test]
    fn lines_are_those_of_the_shown_text() {
        let shown = "Option Public\n\nDim a\n\nSub Initialize\nPrint a\nEnd Sub\n";
        let source = designer_source(shown).unwrap();
        for (n, line) in shown.lines().enumerate().filter(|l| !l.1.is_empty()) {
            let at = source.lines().position(|l| l == line).unwrap();
            assert_eq!(shown_line(&source, at + 1), Some(n + 1), "{line}");
        }
        assert_eq!(shown_line(&source, 1), None);
        let names = ["tools".to_owned()];
        assert!(uses_one_of("x\n use  \"Tools\"\n", &names));
        assert!(uses_one_of("Use|tools|", &names) && uses_one_of("Use {tools}", &names));
        assert!(!uses_one_of("User \"Tools\"\nUse \"Tool\"", &names));
    }
}

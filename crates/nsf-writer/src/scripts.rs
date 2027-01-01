//! Give script libraries and agents new code.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, walk_cd, CodeLanguage, Database, DesignKind, Formula, Locale, NoteClass, Result,
    Timedate,
};

use crate::agents;
use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{check_version, next_time, put_u32, refuse, store_in, Image};
use crate::lotusscript::designer_source;
use crate::record::Record;
use crate::reencode_nibble_layer;

pub(crate) const CLIENT_LIBRARY: &str = "$JavaScriptLibrary";
pub(crate) const SERVER_LIBRARY: &str = "$ServerJavaScriptLibrary";
/// LotusScript, and what the compiler of Notes makes of it.
pub(crate) const SCRIPT_LIBRARY: &str = "$ScriptLib";
pub(crate) const SCRIPT_LIBRARY_COMPILED: &str = "$ScriptLib_O";
pub(crate) const ACTION: &str = "$AssistAction";
pub(crate) const ACTION_COMPILED: &str = "$AssistAction_Ex";
/// The DXL import of Notes gives agents with formulas this name instead, and
/// then no signature of them is valid.
pub(crate) const ACTION_COMPILED_WRONG: &str = "$AssistAction_Ex\0";
const TYPE_RICH_TEXT: u16 = 0x0001;
pub(crate) const TYPE_ACTION: u16 = 0x0010;
pub(crate) const TYPE_ACTION_COMPILED: u16 = 0x0014;
const TYPE_TEXT: u16 = 0x0500;
const ITEM_SIGN: u16 = 0x0001;

/// The record in front of a script, for the event "library" in JavaScript.
/// The size of the script follows at `EVENT_SIZE`.
const EVENT: [u8; 12] = [0xF9, 0xFF, 32, 0, 0, 0, 0, 0, 0x16, 0, 4, 0];
const EVENT_SIZE: usize = 12;
const EVENT_LEN: usize = 32;
/// A part of the script.
const PART: u16 = 0xFFDC;
const PART_LEN: usize = 18;
/// Notes stores up to this much in a part. An item gets two of them here.
const PART_DATA: usize = 20_000;
const PARTS: usize = 2;
const MAX_ITEMS: usize = 255;
/// Notes stores this much LotusScript in an item.
pub(crate) const SCRIPT_DATA: usize = 61_310;

/// The records of an agent: its start, then a formula or script with its size.
pub(crate) const ACTION_START: [u8; 2] = [0x81, 2];
const ACTION_FORMULA: u16 = 0xFF84;
pub(crate) const ACTION_SCRIPT: u16 = 0xFF85;
const ACTION_FORMULA_LEN: usize = 10;
const ACTION_SCRIPT_LEN: usize = 12;

/// Give script libraries (LotusScript, or JavaScript for the client or the
/// server) and agents (LotusScript or a formula) new code, each with its note
/// ID.
///
/// An element that has this code already stays as it is. The signature of the
/// others is removed: agents have to be signed again before they run. Numbers
/// and dates in formulas follow `locale`. JavaScript is not checked. LotusScript
/// is not compiled: [`compile_scripts`](crate::compile_scripts) does that after
/// all changes.
///
/// Returns an error, and never a partial result, if an element is of another
/// kind or a formula cannot be compiled. Only ODS 55 can be written.
pub fn replace_code(
    db: &Database,
    codes: &[(u32, &str)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let notes = db.enumerate_notes()?.notes;
    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    for &(id, code) in codes {
        let note = notes.iter().find(|n| n.rrv_identifier == id);
        let note = note.filter(|n| !n.in_trash && !n.header.is_likely_deletion_stub());
        let source = note.and_then(|n| Some((n, db.design_source(n)?)));
        let (note, source) =
            source.ok_or_else(|| refuse("code", format!("note {id:X} is no design element")))?;
        let title = &source.title;
        if !seen.insert(id) {
            return Err(refuse(title, "is given twice"));
        }
        let is_library = source.kind == DesignKind::ScriptLibrary;
        let language = match &source.codes[..] {
            [code] if source.problems.is_empty() => code.language,
            [] if is_library && source.flags.contains('.') => CodeLanguage::ServerJavaScript,
            [] if is_library && source.flags.contains('h') => CodeLanguage::JavaScript,
            [] if is_library && source.flags.contains('s') => CodeLanguage::LotusScript,
            _ => return Err(refuse(title, "has no code of a kind that can be written")),
        };
        let name = match (source.kind, language) {
            (DesignKind::ScriptLibrary, CodeLanguage::JavaScript) => CLIENT_LIBRARY,
            (DesignKind::ScriptLibrary, CodeLanguage::ServerJavaScript) => SERVER_LIBRARY,
            (DesignKind::ScriptLibrary, CodeLanguage::LotusScript) => SCRIPT_LIBRARY,
            (DesignKind::Agent, CodeLanguage::Formula | CodeLanguage::LotusScript) => ACTION,
            _ => return Err(refuse(title, "has no code of a kind that can be written")),
        };
        let code = code.replace("\r\n", "\n");
        let mut code = code.trim_end().to_owned();
        let present = source.codes.first().map_or("", |c| c.source.trim_end());
        if present == code {
            continue;
        }
        if language == CodeLanguage::LotusScript {
            code = designer_source(&code).map_err(|e| refuse(title, e))?;
            if designer_source(present).is_ok_and(|old| old == code) {
                continue;
            }
        }
        changes.push((note, source.title, name, language, code));
    }
    if changes.is_empty() {
        return reencode_nibble_layer(db, None);
    }

    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (note, title, name, language, code)) in changes.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let mut record = Record::read(db, note, title)?;
        record.take_items(&["$Signature"]);
        record.count_version(changed);
        let sequence = record.sequence_number();
        if *name == ACTION {
            if record.has(|name| name == agents::VERSION) {
                record.replace_data(agents::VERSION, |_| Some(agents::version_data(changed)))?;
            }
            let (kind, action) = if *language == CodeLanguage::Formula {
                let formula = Formula::parse(code, locale);
                let formula = formula.map_err(|e| refuse(title, e.to_string()))?;
                let formula = formula.compile(locale, changed)?;
                (ACTION_FORMULA, agent_formula(title, &formula)?)
            } else {
                // No compiled code.
                record.replace_data(ACTION_COMPILED, |_| Some(ACTION_START.to_vec()))?;
                (ACTION_SCRIPT, agent_script(title, code)?)
            };
            let is_known = |old: &[u8]| {
                let records = walk_cd(old).records;
                let is_known = old.starts_with(&ACTION_START)
                    && records.len() == 2
                    && records[1].signature == kind;
                is_known.then_some(action)
            };
            record.replace_data(ACTION, is_known)?;
            if !record.take_items(&[ACTION_COMPILED_WRONG]).is_empty() {
                let item = (
                    ACTION_COMPILED,
                    TYPE_ACTION_COMPILED,
                    ITEM_SIGN,
                    ACTION_START.to_vec(),
                );
                add_own_items(&mut image, &mut record, &[item], sequence)?;
            }
        } else {
            let old = record.take_items(&[name, SCRIPT_LIBRARY_COMPILED]);
            let old: Vec<Vec<u8>> = old.iter().map(|item| item.data()).collect();
            let (kind, items) = match language {
                CodeLanguage::LotusScript => (TYPE_TEXT, encode_lotusscript(code)),
                _ => (TYPE_RICH_TEXT, encode_script(code, line_end(&old))),
            };
            if items.len() > MAX_ITEMS {
                return Err(refuse(title, "the script is too long (about 10 MB)"));
            }
            let new: Vec<OwnItem<'_>> = (items.into_iter())
                .map(|data| (*name, kind, ITEM_SIGN, data))
                .collect();
            add_own_items(&mut image, &mut record, &new, sequence)?;
        }
        store_in(&mut image, note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// Give the item with the compiled code of agents its right name.
///
/// When Notes imports an agent from DXL, it adds a zero byte to the name of this
/// item. It then finds no signature of the agent valid, not even its own. This
/// removes the signatures of these agents, so sign them again.
///
/// Returns the new database and the note IDs of the agents, if there are any.
pub fn repair_imported_agents(
    db: &Database,
    changed: Timedate,
) -> Result<Option<(Vec<u8>, Vec<u32>)>> {
    check_version(db, "agent")?;
    let mut notes = db.enumerate_notes()?.notes;
    notes.retain(|note| {
        let is_wrong = |name: &str| name == ACTION_COMPILED_WRONG;
        note.header.note_class.of_element() == NoteClass::FILTER
            && !note.in_trash
            && !note.header.is_likely_deletion_stub()
            && Record::read(db, note, ACTION).is_ok_and(|r| r.has(is_wrong))
    });
    if notes.is_empty() {
        return Ok(None);
    }
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, note) in notes.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let mut record = Record::read(db, note, ACTION)?;
        record.take_items(&["$Signature"]);
        record.count_version(changed);
        let sequence = record.sequence_number();
        let old = record.take_items(&[ACTION_COMPILED_WRONG]);
        if !record.has(|name| name == ACTION_COMPILED) {
            let items: Vec<OwnItem<'_>> = (old.iter())
                .map(|item| {
                    (
                        ACTION_COMPILED,
                        TYPE_ACTION_COMPILED,
                        ITEM_SIGN,
                        item.data(),
                    )
                })
                .collect();
            add_own_items(&mut image, &mut record, &items, sequence)?;
        }
        store_in(&mut image, note, record)?;
    }
    design_changed(&mut image, changed)?;
    let ids = notes.iter().map(|n| n.rrv_identifier).collect();
    Ok(Some((image.finish()?, ids)))
}

/// The action of an agent that runs a formula.
pub(crate) fn agent_formula(title: &str, formula: &[u8]) -> Result<Vec<u8>> {
    let size = (formula.len() as u16).to_le_bytes();
    agent_action(title, ACTION_FORMULA, ACTION_FORMULA_LEN, &size, formula)
}

/// The action of an agent with LotusScript in the form of the designer.
pub(crate) fn agent_script(title: &str, code: &str) -> Result<Vec<u8>> {
    let mut text = encode_lmbcs(code);
    text.push(0);
    let size = (text.len() as u32).to_le_bytes();
    agent_action(title, ACTION_SCRIPT, ACTION_SCRIPT_LEN, &size, &text)
}

fn agent_action(title: &str, kind: u16, len: usize, size: &[u8], code: &[u8]) -> Result<Vec<u8>> {
    let record = u16::try_from(len + code.len());
    let record =
        record.map_err(|_| refuse(title, "an agent can only have 65,000 bytes of code"))?;
    let mut out = ACTION_START.to_vec();
    out.extend(kind.to_le_bytes());
    out.extend(record.to_le_bytes());
    out.extend([0; 4]);
    out.extend(size);
    out.extend(code);
    out.resize(out.len().next_multiple_of(2), 0);
    Ok(out)
}

/// The items of a library. The text ends with a zero byte.
pub(crate) fn encode_lotusscript(code: &str) -> Vec<Vec<u8>> {
    let mut text = encode_lmbcs(code);
    text.push(0);
    text.chunks(SCRIPT_DATA).map(<[u8]>::to_vec).collect()
}

/// How the lines of a new script end, as in Designer today.
pub(crate) const LINE_END: &str = "\r\n";

/// How the lines end in the stored items of a script. Older versions of Designer
/// wrote only a carriage return, as in the events of forms.
fn line_end(items: &[Vec<u8>]) -> &'static str {
    let records = items.iter().flat_map(|item| walk_cd(item).records);
    let parts = records.filter(|r| r.signature == PART);
    let text: Vec<u8> = parts.flat_map(|r| r.body.to_vec()).collect();
    match text.contains(&b'\r') && !text.windows(2).any(|w| w == b"\r\n") {
        true => "\r",
        false => LINE_END,
    }
}

/// The items of a script.
pub(crate) fn encode_script(code: &str, line_end: &str) -> Vec<Vec<u8>> {
    let owner = u16::from_le_bytes([EVENT[0], EVENT[1]]);
    let (len, parts) = script_parts(code, line_end, owner, PART);
    let mut event = EVENT.to_vec();
    event.resize(EVENT_LEN, 0);
    put_u32(&mut event, EVENT_SIZE, len as u32);
    let mut items: Vec<Vec<u8>> = parts.chunks(PARTS).map(|p| p.concat()).collect();
    items[0].splice(..0, event);
    items
}

/// The size of a script, which ends with a zero byte, and the records with its
/// parts. `owner` is the signature of the record in front of them.
pub(crate) fn script_parts(
    code: &str,
    line_end: &str,
    owner: u16,
    signature: u16,
) -> (usize, Vec<Vec<u8>>) {
    let code = code.replace('\n', line_end);
    let part = |data: &[u8]| part(data, owner, signature);
    let mut text = Vec::new();
    let mut parts = Vec::new();
    // Where the current part starts, and the last place where it can end.
    let (mut start, mut end) = (0, 0);
    let mut last = ' ';
    for c in code.chars() {
        let encoded = encode_lmbcs(c.encode_utf8(&mut [0; 4]));
        // Only the last part can have an odd length. Notes takes a line break
        // that is divided between two parts for two.
        if (text.len() - start) % 2 == 0 && last != '\r' {
            end = text.len();
        }
        // One byte for the end of the text.
        if text.len() + encoded.len() + 1 - start > PART_DATA {
            parts.push(part(&text[start..end]));
            start = end;
        }
        text.extend(encoded);
        last = c;
    }
    text.push(0);
    parts.push(part(&text[start..]));
    (text.len(), parts)
}

/// The sizes count the byte that fills up the last part.
fn part(data: &[u8], owner: u16, signature: u16) -> Vec<u8> {
    let filled = data.len().next_multiple_of(2);
    let mut out = signature.to_le_bytes().to_vec();
    out.extend(((PART_LEN + filled) as u16).to_le_bytes());
    out.extend(owner.to_le_bytes());
    out.extend((filled as u16).to_le_bytes());
    out.extend((PART_DATA as u16).to_le_bytes());
    out.resize(PART_LEN, 0);
    out.extend(data);
    out.resize(PART_LEN + filled, 0);
    out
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

    fn database(flags: &str, code: Vec<OwnItem<'_>>) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut items: Vec<OwnItem<'_>> = vec![
            ("$TITLE", TYPE_TEXT, ITEM_SUMMARY, b"Code".to_vec()),
            ("$Flags", TYPE_TEXT, ITEM_SUMMARY, flags.into()),
            ("$Signature", TYPE_TEXT, ITEM_SUMMARY, b"x".to_vec()),
        ];
        items.extend(code);
        let id = insert_own_note(&mut image, NoteClass::FILTER, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    /// The code, and the names of the items.
    fn read(raw: &[u8], id: u32) -> (String, Vec<String>) {
        let db = Database::open(raw).unwrap();
        let note = crate::edit::find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note).into_iter();
        let items = items.map(|i| names.name(i.name_id).unwrap().to_owned());
        let source = db.design_source(&note).unwrap();
        assert_eq!(source.problems, [""; 0]);
        (source.codes[0].source.clone(), items.collect())
    }

    fn change(raw: &[u8], id: u32, code: &str) -> Result<Vec<u8>> {
        let db = Database::open(raw).unwrap();
        replace_code(&db, &[(id, code)], &Locale::us(), TIME)
    }

    fn library(code: &str) -> Vec<OwnItem<'static>> {
        let items = encode_script(code, LINE_END).into_iter();
        let items = items.map(|data| (CLIENT_LIBRARY, TYPE_RICH_TEXT, ITEM_SIGN, data));
        items.collect()
    }

    #[test]
    fn a_library_gets_new_code() {
        let (raw, id) = database("h34Q", library("a();"));
        assert_eq!(change(&raw, id, "a();\r\n").unwrap(), raw);
        // Several items with several parts each.
        let long: String = (0..9000).map(|i| format!("f({i}); // ä\n")).collect();
        let changed = change(&raw, id, &long).unwrap();
        let (code, items) = read(&changed, id);
        assert_eq!(code, long.trim_end());
        let count = |name: &str| items.iter().filter(|i| *i == name).count();
        assert_eq!((count(CLIENT_LIBRARY), count("$Signature")), (4, 0));
        assert_eq!(read(&change(&changed, id, "b()").unwrap(), id).0, "b()");
    }

    /// The lines end as before, so that only what was edited changes.
    #[test]
    fn a_library_keeps_its_line_ends() {
        for (flags, name) in [("h34Q", CLIENT_LIBRARY), (".5834Q", SERVER_LIBRARY)] {
            for end in ["\r", "\r\n"] {
                let items = encode_script("a();\nb();", end).into_iter();
                let items = items.map(|data| (name, TYPE_RICH_TEXT, ITEM_SIGN, data));
                let (raw, id) = database(flags, items.collect());
                let changed = change(&raw, id, "a();\nc();\n").unwrap();
                assert_eq!(read(&changed, id).0, "a();\nc();");
                let db = Database::open(&changed).unwrap();
                let note = crate::edit::find_note(&db, id, "").unwrap();
                let names = db.bucket_descriptor_block().unwrap().unwrap();
                let items = db.note_items(&note);
                let mut items = items.iter().filter(|i| names.name(i.name_id) == Some(name));
                let expected = encode_script("a();\nc();", end);
                assert_eq!(items.next().unwrap().data(), expected[0], "{end:?}");
            }
        }
    }

    /// Neither a line break nor a character is divided.
    #[test]
    fn parts_end_between_characters() {
        for code in ["\n".repeat(30_000), format!("x{}", "ä€\n".repeat(20_000))] {
            let parts: Vec<Vec<u8>> = encode_script(&code, LINE_END)
                .iter()
                .flat_map(|item| walk_cd(item).records.into_iter())
                .filter(|r| r.signature == PART)
                .map(|r| r.body[14..].to_vec())
                .collect();
            assert!(parts.len() > 2);
            for (i, part) in parts.iter().enumerate() {
                assert!(part.len() <= PART_DATA && part.len() % 2 == 0);
                assert!(!part.starts_with(b"\n"));
                assert_eq!(part.contains(&0), i + 1 == parts.len());
            }
            let text = nsf_core::decode_lmbcs(&parts.concat());
            let text = text.trim_end_matches('\0');
            assert_eq!(text.replace("\r\n", "\n"), code);
        }
    }

    #[test]
    fn an_agent_gets_a_new_formula() {
        let formula = Formula::parse("SELECT @All", &Locale::us()).unwrap();
        let formula = formula.compile(&Locale::us(), TIME).unwrap();
        let action = agent_formula("", &formula).unwrap();
        let compiled = ACTION_START.to_vec();
        let items = vec![
            (ACTION, TYPE_ACTION, ITEM_SIGN, action),
            (ACTION_COMPILED_WRONG, TYPE_ACTION, ITEM_SIGN, compiled),
        ];
        let (raw, id) = database("f3", items);
        let new = "FIELD A := \"b\";\nSELECT Form = \"T\"";
        let changed = change(&raw, id, new).unwrap();
        let (code, items) = read(&changed, id);
        assert_eq!(code, new);
        assert!(!items.contains(&"$Signature".to_owned()));
        assert!(items.contains(&ACTION_COMPILED.to_owned()));
        assert!(!items.contains(&ACTION_COMPILED_WRONG.to_owned()));
        let repair = |raw: &[u8]| {
            let db = Database::open(raw).unwrap();
            repair_imported_agents(&db, TIME).unwrap()
        };
        let (repaired, ids) = repair(&raw).unwrap();
        assert_eq!(ids, [id]);
        let (code, items) = read(&repaired, id);
        assert_eq!(code, read(&raw, id).0);
        assert!(items.contains(&ACTION_COMPILED.to_owned()));
        assert!(!items.contains(&ACTION_COMPILED_WRONG.to_owned()));
        assert!(repair(&repaired).is_none());
        assert!(change(&raw, id, "@If(1").is_err());
        let long = format!("\"{}\" + \"{}\"", "a".repeat(40_000), "b".repeat(30_000));
        assert!(change(&raw, id, &long).is_err());
    }

    #[test]
    fn lotusscript_loses_the_compiled_code() {
        let source = "Option Public\n\nDim a As String\n\nSub Initialize\n\tPrint a\nEnd Sub";
        let old = encode_lotusscript(&designer_source(source).unwrap());
        let items = vec![
            (SCRIPT_LIBRARY, TYPE_TEXT, ITEM_SIGN, old[0].clone()),
            (SCRIPT_LIBRARY_COMPILED, TYPE_TEXT, ITEM_SIGN, vec![1, 2]),
        ];
        let (raw, id) = database("s34Q", items);
        assert_eq!(read(&raw, id).0, source);
        // Only other blank lines between the parts.
        let same = source.replace("String\n\n", "String\n\n\n");
        assert_eq!(change(&raw, id, &same).unwrap(), raw);
        let new = source.replace("Print a", &"Print a + \"ä\"\n".repeat(9000));
        let (code, items) = read(&change(&raw, id, &new).unwrap(), id);
        assert_eq!(code, new);
        let count = |name: &str| items.iter().filter(|i| *i == name).count();
        assert_eq!(
            (count(SCRIPT_LIBRARY), count(SCRIPT_LIBRARY_COMPILED)),
            (3, 0)
        );
        assert!(change(&raw, id, "Sub A").is_err());

        let action = agent_script("", &designer_source(source).unwrap()).unwrap();
        let compiled = [&ACTION_START[..], &[1; 40]].concat();
        let items = vec![
            (ACTION, TYPE_ACTION, ITEM_SIGN, action),
            (ACTION_COMPILED, TYPE_ACTION, ITEM_SIGN, compiled),
        ];
        let (raw, id) = database("f3", items);
        assert_eq!(read(&raw, id).0, source);
        let changed = change(&raw, id, &source.replace("Print a", "Print 2")).unwrap();
        let db = Database::open(&changed).unwrap();
        let note = crate::edit::find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let compiled = (db.note_items(&note).into_iter())
            .find(|i| names.name(i.name_id) == Some(ACTION_COMPILED));
        assert_eq!(compiled.unwrap().data(), ACTION_START);
        assert!(change(&raw, id, &new).is_err());
    }

    #[test]
    fn other_elements_are_refused() {
        // An agent without code, and no element at all.
        let (raw, id) = database("f3", Vec::new());
        assert!(change(&raw, id, "x").is_err());
        assert!(change(&raw, id + 4, "x").is_err());
        let db = Database::open(&raw).unwrap();
        let twice = replace_code(&db, &[(id, "x"), (id, "y")], &Locale::us(), TIME);
        assert!(twice.is_err());
    }
}

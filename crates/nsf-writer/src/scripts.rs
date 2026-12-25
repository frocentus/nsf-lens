//! Give script libraries in JavaScript and agents with formulas new code.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, walk_cd, CodeLanguage, Database, DesignKind, Formula, Locale, Result, Timedate,
};

use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{check_version, next_time, put_u32, refuse, store_in, Image};
use crate::record::Record;
use crate::reencode_nibble_layer;

const CLIENT_LIBRARY: &str = "$JavaScriptLibrary";
const SERVER_LIBRARY: &str = "$ServerJavaScriptLibrary";
const ACTION: &str = "$AssistAction";
const TYPE_RICH_TEXT: u16 = 0x0001;
const ITEM_SIGN: u16 = 0x0001;

/// The record in front of a script, for the event "library" in JavaScript.
/// The size of the script follows at `EVENT_SIZE`.
const EVENT: [u8; 12] = [0xF9, 0xFF, 32, 0, 0, 0, 0, 0, 0x16, 0, 4, 0];
const EVENT_SIZE: usize = 12;
const EVENT_LEN: usize = 32;
/// A part of the script.
const PART: [u8; 2] = [0xDC, 0xFF];
const PART_LEN: usize = 18;
/// Notes stores up to this much in a part. An item gets two of them here.
const PART_DATA: usize = 20_000;
const PARTS: usize = 2;
const MAX_ITEMS: usize = 255;

/// The records of an agent: its start, then a formula with its size.
const ACTION_START: [u8; 2] = [0x81, 2];
const ACTION_FORMULA: u16 = 0xFF84;
const ACTION_LEN: usize = 10;

/// Give script libraries in JavaScript (for the client or the server) and agents
/// that run a formula new code, each with its note ID.
///
/// An element that has this code already stays as it is. The signature of the
/// others is removed: agents have to be signed again before they run. Numbers
/// and dates in formulas follow `locale`. JavaScript is not checked.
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
        let language = match &source.codes[..] {
            [code] if source.problems.is_empty() => code.language,
            [] if source.kind == DesignKind::ScriptLibrary && source.flags.contains('.') => {
                CodeLanguage::ServerJavaScript
            }
            [] if source.kind == DesignKind::ScriptLibrary && source.flags.contains('h') => {
                CodeLanguage::JavaScript
            }
            _ => return Err(refuse(title, "has no code of a kind that can be written")),
        };
        let name = match (source.kind, language) {
            (DesignKind::ScriptLibrary, CodeLanguage::JavaScript) => CLIENT_LIBRARY,
            (DesignKind::ScriptLibrary, CodeLanguage::ServerJavaScript) => SERVER_LIBRARY,
            (DesignKind::Agent, CodeLanguage::Formula) => ACTION,
            _ => return Err(refuse(title, "has no code of a kind that can be written")),
        };
        let code = code.replace("\r\n", "\n");
        let code = code.trim_end();
        let present = source.codes.first().map_or("", |c| c.source.trim_end());
        if present != code {
            changes.push((note, source.title, name, code.to_owned()));
        }
    }
    if changes.is_empty() {
        return reencode_nibble_layer(db, None);
    }

    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (note, title, name, code)) in changes.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let mut record = Record::read(db, note, title)?;
        record.take_items(&["$Signature"]);
        record.count_version(changed);
        let sequence = record.sequence_number();
        if *name == ACTION {
            let formula = Formula::parse(code, locale).map_err(|e| refuse(title, e.to_string()))?;
            let formula = formula.compile(locale, changed)?;
            let action = agent_formula(title, &formula)?;
            let is_known = |old: &[u8]| {
                let records = walk_cd(old).records;
                let is_known = old.starts_with(&ACTION_START)
                    && records.len() == 2
                    && records[1].signature == ACTION_FORMULA;
                is_known.then_some(action)
            };
            record.replace_data(ACTION, is_known)?;
        } else {
            record.take_items(&[name]);
            let new: Vec<OwnItem<'_>> = encode_script(title, code)?
                .into_iter()
                .map(|data| (*name, TYPE_RICH_TEXT, ITEM_SIGN, data))
                .collect();
            add_own_items(&mut image, &mut record, &new, sequence)?;
        }
        store_in(&mut image, note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// The action of an agent.
fn agent_formula(title: &str, formula: &[u8]) -> Result<Vec<u8>> {
    let size = u16::try_from(ACTION_LEN + formula.len());
    let size = size.map_err(|_| refuse(title, "the formula is too long"))?;
    let mut out = ACTION_START.to_vec();
    out.extend(ACTION_FORMULA.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend([0; 4]);
    out.extend((formula.len() as u16).to_le_bytes());
    out.extend(formula);
    out.resize(out.len().next_multiple_of(2), 0);
    Ok(out)
}

/// The items of a script. It ends with a zero byte.
fn encode_script(title: &str, code: &str) -> Result<Vec<Vec<u8>>> {
    let code = code.replace('\n', "\r\n");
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
    let mut event = EVENT.to_vec();
    event.resize(EVENT_LEN, 0);
    put_u32(&mut event, EVENT_SIZE, text.len() as u32);
    let mut items: Vec<Vec<u8>> = parts.chunks(PARTS).map(|p| p.concat()).collect();
    if items.len() > MAX_ITEMS {
        return Err(refuse(title, "the script is too long (about 10 MB)"));
    }
    items[0].splice(..0, event);
    Ok(items)
}

/// The sizes count the byte that fills up the last part.
fn part(data: &[u8]) -> Vec<u8> {
    let filled = data.len().next_multiple_of(2);
    let mut out = PART.to_vec();
    out.extend(((PART_LEN + filled) as u16).to_le_bytes());
    out.extend([0xF9, 0xFF]);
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
    const TYPE_TEXT: u16 = 0x0500;
    const TYPE_ACTION: u16 = 0x0010;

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
        let items = encode_script("", code).unwrap().into_iter();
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

    /// Neither a line break nor a character is divided.
    #[test]
    fn parts_end_between_characters() {
        for code in ["\n".repeat(30_000), format!("x{}", "ä€\n".repeat(20_000))] {
            let parts: Vec<Vec<u8>> = encode_script("", &code)
                .unwrap()
                .iter()
                .flat_map(|item| walk_cd(item).records.into_iter())
                .filter(|r| r.signature == u16::from_le_bytes(PART))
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
        let (raw, id) = database("f3", vec![(ACTION, TYPE_ACTION, ITEM_SIGN, action)]);
        let new = "FIELD A := \"b\";\nSELECT Form = \"T\"";
        let changed = change(&raw, id, new).unwrap();
        let (code, items) = read(&changed, id);
        assert_eq!(code, new);
        assert!(!items.contains(&"$Signature".to_owned()));
        assert!(change(&raw, id, "@If(1").is_err());
        let long = format!("\"{}\" + \"{}\"", "a".repeat(40_000), "b".repeat(30_000));
        assert!(change(&raw, id, &long).is_err());
    }

    #[test]
    fn other_elements_are_refused() {
        // A library in LotusScript, a view, and no element at all.
        let (raw, id) = database("s34Q", Vec::new());
        assert!(change(&raw, id, "x").is_err());
        assert!(change(&raw, id + 4, "x").is_err());
        let db = Database::open(&raw).unwrap();
        let twice = replace_code(&db, &[(id, "x"), (id, "y")], &Locale::us(), TIME);
        assert!(twice.is_err());
    }
}

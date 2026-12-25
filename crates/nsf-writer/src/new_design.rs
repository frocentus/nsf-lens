//! Add design elements that are files or scripts: images, style sheets, themes
//! and other files, script libraries and agents.

use std::collections::HashSet;

use nsf_core::{Database, DesignKind, Formula, Locale, NoteClass, Result, Timedate, ITEM_SUMMARY};

use crate::attach::{object_header, put_object, OBJECT_HEADER, OBJECT_KIND};
use crate::design::{design_changed, insert_own_note, OwnItem};
use crate::edit::{check_version, next_time, refuse, Image};
use crate::files::{encode_file, size, FILE_DATA, FILE_SIZE, FILE_TIME, IMAGE_DATA, IMAGE_TYPE};
use crate::lotusscript::designer_source;
use crate::reencode_nibble_layer;
use crate::richtext::encode_image_resource;
use crate::scripts::{
    agent_formula, agent_script, encode_lotusscript, encode_script, ACTION, ACTION_COMPILED,
    ACTION_START, CLIENT_LIBRARY, SCRIPT_LIBRARY, SERVER_LIBRARY, TYPE_ACTION,
    TYPE_ACTION_COMPILED,
};

const TYPE_RICH_TEXT: u16 = 0x0001;
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_OBJECT: u16 = 0x0003;
const TYPE_TIME: u16 = 0x0400;
const TYPE_TEXT: u16 = 0x0500;
const TYPE_AGENT_QUERY: u16 = 0x000F;
const TYPE_AGENT_INFO: u16 = 0x0011;
const ITEM_SIGN: u16 = 0x0001;

/// The data of the last run is an object, which Notes needs to run an agent.
const RUN_INFO: usize = OBJECT_HEADER + 16;
const RUN_INFO_VERSION: usize = OBJECT_HEADER + 4;
const OBJECT_RUN_INFO: u8 = 8;

const AGENT_FORMULA: f64 = 65_426.0;
const AGENT_SCRIPT: f64 = 65_413.0;
/// What starts an agent, and the documents that it gets.
const STARTED_BY_USER: u8 = 4;
const SELECTED_DOCUMENTS: u8 = 4;
const NO_DOCUMENTS: u8 = 8;

/// What a new design element is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewKind {
    Image,
    StyleSheet,
    Theme,
    File,
    LotusScriptLibrary,
    JavaScriptLibrary,
    ServerJavaScriptLibrary,
    /// The user starts it in the menu "Actions", without documents.
    LotusScriptAgent,
    /// The user starts it in the menu "Actions", for the selected documents.
    FormulaAgent,
}

impl NewKind {
    fn design_kind(self) -> DesignKind {
        match self {
            NewKind::Image => DesignKind::Image,
            NewKind::StyleSheet => DesignKind::StyleSheet,
            NewKind::Theme => DesignKind::Theme,
            NewKind::File => DesignKind::File,
            NewKind::LotusScriptLibrary
            | NewKind::JavaScriptLibrary
            | NewKind::ServerJavaScriptLibrary => DesignKind::ScriptLibrary,
            NewKind::LotusScriptAgent | NewKind::FormulaAgent => DesignKind::Agent,
        }
    }

    /// `$Flags`, as Designer writes them.
    fn flags(self) -> &'static str {
        match self {
            NewKind::Image => "34CiQ",
            NewKind::StyleSheet => "34C=Q",
            NewKind::Theme => "34567Cg~`",
            NewKind::File => "345CgQ",
            NewKind::LotusScriptLibrary => "s34Q",
            NewKind::JavaScriptLibrary => "h534Q",
            NewKind::ServerJavaScriptLibrary => ".5834Q",
            NewKind::LotusScriptAgent => "fL3",
            NewKind::FormulaAgent => "f3",
        }
    }
}

/// A new design element with its contents: a file, or the source of a script.
#[derive(Debug, Clone, Copy)]
pub struct NewDesign<'a> {
    pub kind: NewKind,
    /// For files, images and themes with the extension.
    pub title: &'a str,
    pub contents: &'a [u8],
}

/// Add design elements. Also returns their note IDs.
///
/// Numbers and dates in formulas follow `locale`. LotusScript is not compiled:
/// only Notes can do that, and it has to before the code runs. The elements are
/// not signed.
///
/// Returns an error, and never a partial result, if there is already an element
/// of this kind and name, or if the contents do not fit the kind. Only ODS 55 can
/// be written.
pub fn create_design(
    db: &Database,
    elements: &[NewDesign<'_>],
    locale: &Locale,
    created: Timedate,
) -> Result<(Vec<u8>, Vec<u32>)> {
    check_version(db, "design element")?;
    let notes = db.enumerate_notes()?.notes;
    let mut names = HashSet::new();
    for note in &notes {
        if note.in_trash || note.header.is_likely_deletion_stub() {
            continue;
        }
        if let Some(source) = db.design_source(note) {
            let all = std::iter::once(source.title).chain(source.aliases);
            names.extend(all.map(|name| (source.kind, name.to_lowercase())));
        }
    }
    for element in elements {
        if element.title.trim().is_empty() || element.title.contains(['|', '\n', '\r', '\0']) {
            return Err(refuse(element.title, "is no name for a design element"));
        }
        let name = (element.kind.design_kind(), element.title.to_lowercase());
        if !names.insert(name) {
            return Err(refuse(element.title, "there is such an element already"));
        }
    }
    if elements.is_empty() {
        return Ok((reencode_nibble_layer(db, None)?, Vec::new()));
    }

    let mut created = next_time(db, created)?;
    let mut image = Image::new(db, Some(created))?;
    let mut ids = Vec::new();
    for (n, element) in elements.iter().enumerate() {
        if n > 0 {
            created = image.tick().unwrap_or(created);
        }
        let class = match element.kind.design_kind() {
            DesignKind::ScriptLibrary | DesignKind::Agent => NoteClass::FILTER,
            _ => NoteClass::FORM,
        };
        let mut items = items(element, locale, created)?;
        if element.kind.design_kind() == DesignKind::Agent {
            let object = run_info(&mut image)?;
            let mut value = vec![OBJECT_RUN_INFO, 0];
            value.extend(object.to_le_bytes());
            value.extend([0; 2]);
            items.push(("$AssistRunInfo", TYPE_OBJECT, ITEM_SUMMARY, value));
        }
        ids.push(insert_own_note(&mut image, class, &items, created)?);
    }
    design_changed(&mut image, created)?;
    Ok((image.finish()?, ids))
}

/// Store the data of an agent that never ran, as Notes does.
fn run_info(image: &mut Image<'_>) -> Result<u32> {
    let mut object = object_header(NoteClass::FILTER, RUN_INFO).to_vec();
    object[OBJECT_KIND] = 1;
    object.resize(RUN_INFO, 0);
    object[RUN_INFO_VERSION] = 1;
    put_object(image, &object, &[])
}

fn items<'a>(
    element: &NewDesign<'a>,
    locale: &Locale,
    created: Timedate,
) -> Result<Vec<OwnItem<'a>>> {
    let NewDesign {
        kind,
        title,
        contents,
    } = *element;
    let signed = ITEM_SUMMARY | ITEM_SIGN;
    let text = |name, value: &str| (name, TYPE_TEXT, signed, nsf_core::encode_lmbcs(value));
    let number = |name, value: f64| (name, TYPE_NUMBER, signed, value.to_le_bytes().to_vec());
    let mut out = vec![text("$TITLE", title), text("$Flags", kind.flags())];
    let mut add = |name, word, parts: Vec<Vec<u8>>| {
        out.extend(parts.into_iter().map(|part| (name, word, ITEM_SIGN, part)));
    };
    let source = || {
        let text = std::str::from_utf8(contents);
        let text = text.map_err(|_| refuse(title, "is no text in UTF-8"))?;
        let text = text.trim_start_matches('\u{FEFF}').replace("\r\n", "\n");
        match text.trim().is_empty() {
            true => Err(refuse(title, "has no code")),
            false => Ok(text.trim_end().to_owned()),
        }
    };
    let script = || designer_source(&source()?).map_err(|e| refuse(title, e));
    match kind {
        NewKind::Image => {
            let (data, picture) = encode_image_resource(title, contents)?;
            add(IMAGE_DATA, TYPE_RICH_TEXT, data);
            out.push(text(IMAGE_TYPE, picture));
            out.push(text("$ImageNames", title));
            // One state, which is not colored.
            out.push(number("$ImagesWide", 1.0));
            out.push(number("$ImagesHigh", 1.0));
            out.push(number("$ImagesColorize", 0.0));
        }
        NewKind::StyleSheet | NewKind::Theme | NewKind::File => {
            add(
                FILE_DATA,
                TYPE_RICH_TEXT,
                encode_file(title, contents, &[])?,
            );
            out.push(text("$FileNames", title));
            if kind == NewKind::StyleSheet {
                out.push(text(IMAGE_TYPE, "text/css"));
                out.push(text("$MimeCharSet", "UTF-8"));
            }
        }
        NewKind::LotusScriptLibrary => {
            add(SCRIPT_LIBRARY, TYPE_TEXT, encode_lotusscript(&script()?));
        }
        NewKind::JavaScriptLibrary => {
            add(CLIENT_LIBRARY, TYPE_RICH_TEXT, encode_script(&source()?));
        }
        NewKind::ServerJavaScriptLibrary => {
            add(SERVER_LIBRARY, TYPE_RICH_TEXT, encode_script(&source()?));
        }
        NewKind::LotusScriptAgent | NewKind::FormulaAgent => {
            let (number_of_kind, documents, action) = if kind == NewKind::FormulaAgent {
                let formula = Formula::parse(&source()?, locale);
                let formula = formula.map_err(|e| refuse(title, e.to_string()))?;
                let action = agent_formula(title, &formula.compile(locale, created)?)?;
                (AGENT_FORMULA, SELECTED_DOCUMENTS, action)
            } else {
                (AGENT_SCRIPT, NO_DOCUMENTS, agent_script(title, &script()?)?)
            };
            let mut info = vec![0; 102];
            info[..6].copy_from_slice(&[1, 0, STARTED_BY_USER, 0, documents, 0]);
            // A search without conditions.
            let query = vec![0x81, 0x06, 0, 0, 0, 0];
            add(ACTION, TYPE_ACTION, vec![action]);
            add(
                ACTION_COMPILED,
                TYPE_ACTION_COMPILED,
                vec![ACTION_START.to_vec()],
            );
            add("$AssistInfo", TYPE_AGENT_INFO, vec![info]);
            add("$AssistQuery", TYPE_AGENT_QUERY, vec![query]);
            let time = [created.inner_0, created.inner_1].map(u32::to_le_bytes);
            out.push(("$AssistVersion", TYPE_TIME, signed, time.concat()));
            out.push(("$AssistLastRun", TYPE_TIME, ITEM_SUMMARY, vec![0; 8]));
            out.push(text("$AssistTrigger", &STARTED_BY_USER.to_string()));
            // Switched on.
            out.push(text("$AssistFlags", "sE"));
            out.push(number("$AssistType", number_of_kind));
            out.push(number("$AssistDocCount", 0.0));
            out.push(number("$Restricted", 1.0));
            out.push(text("$FlagsExt", ""));
        }
    }
    match kind.design_kind() {
        DesignKind::Agent => {}
        // Users with little access can use it, too.
        DesignKind::ScriptLibrary => out.push(text("$PublicAccess", "1")),
        _ => {
            let time = [created.inner_0, created.inner_1].map(u32::to_le_bytes);
            out.push((FILE_TIME, TYPE_TIME, signed, time.concat()));
            out.push(size(FILE_SIZE, contents));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_database;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0;";

    fn new<'a>(kind: NewKind, title: &'a str, contents: &'a [u8]) -> NewDesign<'a> {
        NewDesign {
            kind,
            title,
            contents,
        }
    }

    fn create(elements: &[NewDesign<'_>]) -> Result<(Vec<u8>, Vec<u32>)> {
        let empty = create_database("Test", TIME).unwrap();
        create_design(
            &Database::open(&empty).unwrap(),
            elements,
            &Locale::us(),
            TIME,
        )
    }

    #[test]
    fn new_elements_can_be_read() {
        let script = b"Sub Initialize\n\tPrint \"\xC3\xA4\"\nEnd Sub";
        let elements = [
            new(NewKind::Image, "a.gif", GIF),
            new(NewKind::StyleSheet, "a.css", b"p {}"),
            new(NewKind::Theme, "a.theme", b"<theme/>"),
            new(NewKind::File, "a/b.txt", b""),
            new(NewKind::LotusScriptLibrary, "a", script),
            new(NewKind::JavaScriptLibrary, "b", b"go();\r\n"),
            new(NewKind::ServerJavaScriptLibrary, "c", b"go();"),
            // Agents have names of their own.
            new(NewKind::LotusScriptAgent, "a", script),
            new(NewKind::FormulaAgent, "b", b"SELECT 1.5 = 1.5"),
        ];
        let (image, ids) = create(&elements).unwrap();
        let db = Database::open(&image).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        for (element, id) in elements.iter().zip(ids) {
            let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
            let source = db.design_source(note).unwrap();
            assert_eq!(source.kind, element.kind.design_kind());
            assert_eq!(source.title, element.title);
            assert_eq!(source.problems, [""; 0]);
            match &source.codes[..] {
                [] => assert_eq!(source.files[0].1, element.contents),
                [code] => {
                    let old = std::str::from_utf8(element.contents).unwrap().trim_end();
                    assert!(code.source.contains(old), "{}", code.source);
                }
                _ => panic!("{} has several codes", source.title),
            }
            if let Some(agent) = source.agent {
                assert!(agent.enabled);
                assert_eq!(agent.trigger, Some("action menu selection"));
            }
        }
    }

    #[test]
    fn unusable_elements_are_refused() {
        let refused = |elements: &[NewDesign<'_>], reason: &str| {
            let error = create(elements).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        };
        let css = new(NewKind::StyleSheet, "a.css", b"");
        refused(
            &[
                css,
                NewDesign {
                    title: "A.css",
                    ..css
                },
            ],
            "already",
        );
        refused(&[NewDesign { title: " ", ..css }], "no name");
        refused(
            &[NewDesign {
                title: "a|b",
                ..css
            }],
            "no name",
        );
        refused(&[new(NewKind::Image, "a", b"text")], "not a GIF");
        refused(&[new(NewKind::JavaScriptLibrary, "a", b" \n")], "no code");
        refused(&[new(NewKind::JavaScriptLibrary, "a", b"\xFF")], "UTF-8");
        refused(&[new(NewKind::FormulaAgent, "a", b"1 +")], "'a'");
        assert!(create(&[]).unwrap().1.is_empty());
    }
}

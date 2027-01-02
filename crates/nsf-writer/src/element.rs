//! Change a design element through one of the files in which `nsf-lens design`
//! writes it.

use nsf_core::{
    CodeLanguage, Database, DatabaseProperties, DesignCode, DesignHead, DesignKind, DesignSource,
    FormOptions, Locale, NoteClass, Result, Timedate, ViewOptions,
};

use crate::action_lines::change_actions;
use crate::agents::change_agents;
use crate::build::TEXTS;
use crate::codes::{design_text_changes, replace_design_codes};
use crate::design::has_default;
use crate::edit::{find_note, refuse};
use crate::events::add_events;
use crate::files::{replace_compiled_source, replace_design_files, with_escapes, CompiledSource};
use crate::form_lines::{change_forms, change_styles, change_tables, change_with_tables};
use crate::form_options::change_form_options;
use crate::frames::change_framesets;
use crate::head::{change_heads, Taken};
use crate::item_codes::change_item_codes;
use crate::new_design::{NewKind, SHARED_ACTIONS};
use crate::outline::change_outlines;
use crate::properties::change_properties;
use crate::scripts::replace_code;
use crate::view_formulas::{replace_view_formulas, views_with_shared_column};

/// The result of [`replace_element_file`].
#[derive(Debug, Clone)]
pub struct ReplacedFile {
    /// The new database, or `None` if the element has these contents already.
    pub bytes: Option<Vec<u8>>,
    /// What still has to be done, or what else was changed.
    pub notes: Vec<String>,
}

/// The name of its file.
const DATABASE_SCRIPT: &str = "Database Script";
const SIGN: &str = "an agent has to be signed again before it runs";
const BUILD: &str = "the compiled classes are still the old ones until the next build";
const NO_CLASSES: &str = "it has no compiled classes yet; the next build makes them";

/// Give an element new contents for one of its files. `number` is the place of the
/// file among the files of the element: those in [`DesignSource::files`] come
/// first, then the text or the only script. An agent with a script or formula has a text
/// with its options after that, and the database script one with its formulas after its
/// LotusScript.
///
/// Texts of forms, views and similar elements can have other formulas and
/// scripts. Views can also have other columns, and forms other lines, fields and
/// properties. XPages, custom controls and Java files keep their compiled classes.
/// Changed LotusScript loses its compiled code;
/// [`compile_scripts`](crate::compile_scripts) makes it anew.
///
/// Returns an error if the file cannot be written. Only ODS 55 can be written.
pub fn replace_element_file(
    db: &Database,
    note_id: u32,
    number: usize,
    contents: &[u8],
    locale: &Locale,
    changed: Timedate,
) -> Result<ReplacedFile> {
    use DesignKind::*;
    let note = find_note(db, note_id, "design")?;
    let source = db
        .design_source(&note)
        .ok_or_else(|| refuse("design", format!("note {note_id:X} is no design element")))?;
    let fail = |detail: &str| Err(refuse(&source.title, detail));
    let done = |bytes, notes: &[&str]| {
        Ok(ReplacedFile {
            bytes: Some(bytes),
            notes: notes.iter().map(|n| (*n).to_owned()).collect(),
        })
    };
    let same = Ok(ReplacedFile {
        bytes: None,
        notes: Vec::new(),
    });
    if let Some((_, old)) = source.files.get(number) {
        if old == contents {
            return same;
        }
        return match source.kind {
            Image | StyleSheet | Theme | File if number == 0 => {
                let new = replace_design_files(db, &[(note_id, contents)], changed)?;
                done(new, &[])
            }
            XPage | CustomControl | Java => {
                let texts;
                let mut contents = contents;
                if source.title.ends_with(TEXTS) {
                    texts = with_escapes(contents);
                    contents = &texts;
                    if old == contents {
                        return same;
                    }
                }
                let mut files: Vec<&[u8]> = source.files.iter().map(|f| &f.1[..]).collect();
                files[number] = contents;
                let new = CompiledSource {
                    source: files[0],
                    config: files.get(1).copied(),
                    classes: &source.classes,
                };
                done(
                    replace_compiled_source(db, &[(note_id, new)], changed)?,
                    &[BUILD],
                )
            }
            _ => fail("this file cannot be written yet"),
        };
    }
    let is_settings = is_settings(&source, number);
    if number != source.files.len() && !is_settings {
        return fail("attached files cannot be written here");
    }
    if source.kind == ScriptLibrary && source.codes.is_empty() {
        return fail("this file cannot be written yet");
    }
    let Ok(text) = std::str::from_utf8(contents) else {
        return fail("the text is not in UTF-8");
    };
    let text = text.trim_start_matches('\u{FEFF}');
    match (source.kind, &source.codes[..]) {
        (Agent, _) if is_settings => {
            let changes = design_text_changes(&source, None, text)?;
            let new = match changes.agent {
                None => same,
                Some(text) => done(change_agents(db, &[(note_id, text)], locale, changed)?, &[]),
            };
            let mut new = with_head(db, note_id, new?, changes.head, changed)?;
            if new.bytes.is_some() {
                new.notes.push(SIGN.to_owned());
            }
            Ok(new)
        }
        (DatabaseScript, codes) if !is_settings => {
            let at = own_script(&source).unwrap_or_default();
            let text = text.replace("\r\n", "\n");
            if codes[at].source.trim_end() == text.trim_end() {
                return same;
            }
            if text.trim().is_empty() {
                return fail("LotusScript: the code is missing");
            }
            let new = [(note_id, vec![(at, text)])];
            done(replace_design_codes(db, &new, locale, changed)?, &[])
        }
        (Properties, _) => {
            let (bytes, notes) = change_properties(db, text, changed)?;
            Ok(ReplacedFile { bytes, notes })
        }
        (Agent | ScriptLibrary, [code]) => {
            if !source.files.is_empty() {
                return fail("this file cannot be written yet");
            }
            if code.source.trim_end() == text.replace("\r\n", "\n").trim_end() {
                return same;
            }
            let new = replace_code(db, &[(note_id, text)], locale, changed)?;
            done(new, if source.kind == Agent { &[SIGN] } else { &[] })
        }
        (
            Form | Subform | Page | Frameset | Outline | SharedField | SharedActions | View
            | Folder | SharedColumn | Help | DatabaseScript,
            _,
        ) => {
            let taken = Taken::read(&source, text)?;
            let new = replace_text(db, note_id, &source, &taken.text, locale, changed);
            let new = new.map_err(|e| taken.fix(e))?;
            with_head(db, note_id, new, taken.head, changed)
        }
        _ => fail("this file cannot be written yet"),
    }
}

/// The same with other names, access and so on.
fn with_head(
    db: &Database,
    note_id: u32,
    new: ReplacedFile,
    head: Option<DesignHead>,
    changed: Timedate,
) -> Result<ReplacedFile> {
    let Some(head) = head else {
        return Ok(new);
    };
    let heads = [(note_id, head)];
    let (bytes, found) = match &new.bytes {
        Some(bytes) => change_heads(&Database::open(bytes)?, &heads, changed)?,
        None => change_heads(db, &heads, changed)?,
    };
    let mut notes = new.notes;
    notes.extend(found.into_iter().map(|n| n.1));
    Ok(ReplacedFile {
        bytes: Some(bytes),
        notes,
    })
}

/// Whether this file has the options of an agent, or the formulas of the database script.
/// It comes after the one with the code.
pub(crate) fn is_settings(source: &DesignSource, number: usize) -> bool {
    let has_code = match source.kind {
        DesignKind::Agent => source.codes.len() == 1,
        DesignKind::DatabaseScript => own_script(source).is_some(),
        _ => return false,
    };
    number == source.files.len() + usize::from(has_code)
}

/// The number of the LotusScript of the database script, which has a file of its own.
pub(crate) fn own_script(source: &DesignSource) -> Option<usize> {
    let is_script = |c: &DesignCode| c.language == CodeLanguage::LotusScript;
    let mut codes = source.codes.iter();
    codes
        .position(is_script)
        .filter(|_| source.kind == DesignKind::DatabaseScript)
}

/// The formulas and scripts in the text of an element.
fn replace_text(
    db: &Database,
    note_id: u32,
    source: &DesignSource,
    text: &str,
    locale: &Locale,
    changed: Timedate,
) -> Result<ReplacedFile> {
    // Tables with other rows and columns are changed in several steps.
    let write = &mut |db: &Database, source: &DesignSource, text: &str| {
        let new = replace_same_tables(db, note_id, source, text, locale, changed)?;
        Ok((new.bytes, new.notes))
    };
    let new = change_with_tables(db, note_id, source, text, changed, write)?;
    if let Some((bytes, found)) = new {
        let mut notes: Vec<String> = Vec::new();
        for note in found.into_iter().flatten() {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        return Ok(ReplacedFile {
            bytes: Some(bytes),
            notes,
        });
    }
    replace_same_tables(db, note_id, source, text, locale, changed)
}

/// The same for a text with the same tables, or with new ones that have names of their own.
fn replace_same_tables(
    db: &Database,
    note_id: u32,
    source: &DesignSource,
    text: &str,
    locale: &Locale,
    changed: Timedate,
) -> Result<ReplacedFile> {
    use DesignKind::*;
    let note = find_note(db, note_id, "design")?;
    let view = match source.kind {
        View | Folder | SharedColumn => db.view_design(&note)?,
        _ => None,
    };
    let changes = design_text_changes(source, view.as_ref(), text)?;
    let (formulas, codes) = (changes.view, changes.codes);
    let mut notes = changes.form.notes();
    notes.extend(former_default(
        db,
        note_id,
        &changes.options,
        &formulas.options,
    ));
    let mut bytes = None;
    if !formulas.is_empty() {
        // A new title is nothing for those that only use the formula.
        let has_formula = !formulas.columns.is_empty();
        let new = replace_view_formulas(db, &[(note_id, formulas)], locale, changed)?;
        let views = views_with_shared_column(db, note_id)?.into_iter();
        let views = views.filter(|u| has_formula || !u.formula_only).count();
        if views > 0 {
            notes.push(format!(
                "{views} column(s) with this shared column were changed too"
            ));
        }
        bytes = Some(new);
    }
    if !codes.is_empty() {
        let new = match &bytes {
            Some(bytes) => {
                let db = Database::open(bytes)?;
                replace_design_codes(&db, &[(note_id, codes)], locale, changed)?
            }
            None => replace_design_codes(db, &[(note_id, codes)], locale, changed)?,
        };
        bytes = Some(new);
    }
    if !changes.form.is_empty() {
        let form = [(note_id, changes.form)];
        let new = match &bytes {
            Some(bytes) => change_forms(&Database::open(bytes)?, &form, locale, changed)?,
            None => change_forms(db, &form, locale, changed)?,
        };
        bytes = Some(new);
    }
    if let Some(styles) = changes.styles {
        let form = [(note_id, styles)];
        let new = match &bytes {
            Some(bytes) => change_styles(&Database::open(bytes)?, &form, locale, changed)?,
            None => change_styles(db, &form, locale, changed)?,
        };
        bytes = new.or(bytes);
    }
    if !changes.tables.is_empty() {
        let form = [(note_id, changes.tables)];
        let new = match &bytes {
            Some(bytes) => change_tables(&Database::open(bytes)?, &form, changed)?,
            None => change_tables(db, &form, changed)?,
        };
        bytes = new.or(bytes);
    }
    if !changes.options.is_empty() {
        let form = [(note_id, changes.options)];
        let new = match &bytes {
            Some(bytes) => change_form_options(&Database::open(bytes)?, &form, locale, changed)?,
            None => change_form_options(db, &form, locale, changed)?,
        };
        bytes = Some(new);
    }
    if let Some(actions) = changes.actions {
        let actions = [(note_id, actions)];
        let new = match &bytes {
            Some(bytes) => change_actions(&Database::open(bytes)?, &actions, locale, changed)?,
            None => change_actions(db, &actions, locale, changed)?,
        };
        bytes = Some(new);
    }
    if !changes.events.is_empty() {
        let events = [(note_id, changes.events)];
        bytes = Some(match &bytes {
            Some(bytes) => add_events(&Database::open(bytes)?, &events, changed)?,
            None => add_events(db, &events, changed)?,
        });
    }
    if !changes.items.is_empty() {
        let items = [(note_id, changes.items)];
        bytes = Some(match &bytes {
            Some(bytes) => change_item_codes(&Database::open(bytes)?, &items, locale, changed)?,
            None => change_item_codes(db, &items, locale, changed)?,
        });
    }
    if let Some(frames) = changes.frames {
        bytes = Some(change_framesets(db, &[(note_id, frames)], locale, changed)?);
    }
    if let Some(entries) = changes.entries {
        bytes = Some(change_outlines(db, &[(note_id, entries)], locale, changed)?);
    }
    Ok(ReplacedFile { bytes, notes })
}

/// Tells which form or view is no longer the default one, if this one becomes it.
fn former_default(
    db: &Database,
    note_id: u32,
    form: &[(String, String)],
    view: &[(String, String)],
) -> Option<String> {
    let (class, what) = match () {
        () if has_default(FormOptions::DEFAULT, form) => (NoteClass::FORM, "form"),
        () if has_default(ViewOptions::DEFAULT, view) => (NoteClass::VIEW, "view"),
        () => return None,
    };
    let notes = db.enumerate_notes().ok()?.notes;
    let mut notes = notes.iter().filter(|n| !n.in_trash && db.is_default(n));
    let former = notes.find(|n| n.header.note_class.0 & 0x7FFF == class)?;
    let former = Some(former).filter(|n| n.rrv_identifier != note_id)?;
    let title = db.design_source(former)?.title;
    Some(format!("{title} is no longer the default {what}"))
}

/// The name of a file without the number that it gets if there are several, such as `A (2)`.
/// There is one for each language, although the element always has the same name.
fn without_number(name: &str) -> &str {
    let number = name.strip_suffix(')').and_then(|n| n.rsplit_once(" ("));
    match number {
        Some((name, n)) if n.parse::<u32>().is_ok() => name,
        _ => name,
    }
}

impl NewKind {
    /// What a new file becomes, and the name of the element. `path` is where
    /// `nsf-lens design` would write it, such as `agents/Clean up.lss`.
    pub fn of_file(path: &str) -> Option<(Self, String)> {
        let (folder, name) = path.split_once('/')?;
        let kind = match folder {
            // A database has them only once.
            "database" => {
                let name = name.strip_suffix(".txt")?;
                let is_known = name == DatabaseProperties::NAME;
                return is_known.then(|| (NewKind::Properties, name.to_owned()));
            }
            "help" => {
                let kind = match name {
                    "About.txt" => NewKind::AboutDocument,
                    "Using.txt" => NewKind::UsingDocument,
                    _ => return None,
                };
                return Some((kind, name.trim_end_matches(".txt").to_owned()));
            }
            "database-script" => {
                let kind = match name {
                    "Database Script.lss" => NewKind::DatabaseScript,
                    _ if without_number(name.strip_suffix(".txt")?) == DATABASE_SCRIPT => {
                        NewKind::DatabaseFormulas
                    }
                    _ => return None,
                };
                return Some((kind, DATABASE_SCRIPT.to_owned()));
            }
            "images" => NewKind::Image,
            "style-sheets" => NewKind::StyleSheet,
            "themes" => NewKind::Theme,
            "files" => NewKind::File,
            "xpages" if name.ends_with(".xsp") => NewKind::XPage,
            "xpages" if name.ends_with(TEXTS) => NewKind::XPageTexts,
            "custom-controls" if name.ends_with(TEXTS) => NewKind::CustomControlTexts,
            "custom-controls" if name.ends_with(".xsp") => NewKind::CustomControl,
            "java" if name.ends_with(".java") => NewKind::Java,
            "forms" | "subforms" | "pages" | "views" | "folders" | "shared-columns"
            | "shared-fields" | "shared-actions" | "framesets" | "outlines"
                if !name.contains('/') =>
            {
                let kind = match folder {
                    "forms" => NewKind::Form,
                    "subforms" => NewKind::Subform,
                    "pages" => NewKind::Page,
                    "views" => NewKind::View,
                    "shared-columns" => NewKind::SharedColumn,
                    "shared-fields" => NewKind::SharedField,
                    "shared-actions" => NewKind::SharedActions,
                    "framesets" => NewKind::Frameset,
                    "outlines" => NewKind::Outline,
                    _ => NewKind::Folder,
                };
                let name = name.strip_suffix(".txt")?;
                let name = match without_number(name) {
                    SHARED_ACTIONS => SHARED_ACTIONS,
                    _ => name,
                };
                return Some((kind, name.to_owned()));
            }
            // Their names have no extension, and no folders.
            "agents" | "script-libraries" if !name.contains('/') => {
                let (name, extension) = name.rsplit_once('.')?;
                let kind = match (folder, extension) {
                    ("agents", "lss") => NewKind::LotusScriptAgent,
                    ("agents", "formula") => NewKind::FormulaAgent,
                    ("agents", "txt") => NewKind::SimpleAgent,
                    ("script-libraries", "lss") => NewKind::LotusScriptLibrary,
                    ("script-libraries", "js") => NewKind::JavaScriptLibrary,
                    ("script-libraries", "jss") => NewKind::ServerJavaScriptLibrary,
                    _ => return None,
                };
                return Some((kind, name.to_owned()));
            }
            _ => return None,
        };
        Some((kind, name.to_owned()))
    }

    /// What still has to be done with a new element of this kind, apart from
    /// [`compile_scripts`](crate::compile_scripts).
    pub fn next_steps(self) -> &'static [&'static str] {
        match self {
            NewKind::LotusScriptAgent | NewKind::FormulaAgent | NewKind::SimpleAgent => &[SIGN],
            NewKind::XPage | NewKind::CustomControl | NewKind::Java => &[NO_CLASSES],
            NewKind::XPageTexts | NewKind::CustomControlTexts => &[BUILD],
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_design, NewDesign};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    #[test]
    fn files_are_replaced_one_by_one() {
        let us = Locale::us();
        let new = [
            (NewKind::StyleSheet, "a.css", &b"a {}"[..]),
            (NewKind::FormulaAgent, "Run", b"@All"),
            (NewKind::JavaScriptLibrary, "Lib", b"a();"),
            (
                NewKind::View,
                "All",
                b"---- columns ----\nselection:\n    SELECT @All\ncolumn 1: A \"A\" (width 9)\n",
            ),
        ];
        let new = new.map(|(kind, title, contents)| NewDesign {
            kind,
            title,
            contents,
        });
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let (raw, ids) = create_design(&db, &new, &us, TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let replace = |id: u32, number: usize, text: &str| {
            replace_element_file(&db, id, number, text.as_bytes(), &us, TIME)
        };
        let source = |raw: &[u8], id: u32| {
            let db = Database::open(raw).unwrap();
            let note = find_note(&db, id, "").unwrap();
            let view = db.view_design(&note).unwrap();
            let source = db.design_source(&note).unwrap();
            let text = source.text(view.as_ref());
            (source, text)
        };

        let css = replace(ids[0], 0, "b {}").unwrap();
        assert_eq!(source(&css.bytes.unwrap(), ids[0]).0.files[0].1, b"b {}");
        assert!(replace(ids[0], 0, "a {}").unwrap().bytes.is_none());
        assert!(replace(ids[0], 1, "b {}").is_err());

        let agent = replace(ids[1], 0, "SELECT @All; FIELD A := 1").unwrap();
        assert_eq!(agent.notes, [SIGN]);
        let text = &source(&agent.bytes.unwrap(), ids[1]).0.codes[0].source;
        assert!(text.contains("FIELD A := 1"), "{text}");
        assert!(replace(ids[1], 0, "@Al(").is_err());

        let library = replace(ids[2], 0, "b();\r\n").unwrap();
        assert!(library.notes.is_empty());
        assert_eq!(
            source(&library.bytes.unwrap(), ids[2]).0.codes[0].source,
            "b();"
        );
        assert!(replace(ids[2], 0, "a();\n").unwrap().bytes.is_none());

        let (_, before) = source(&raw, ids[3]);
        assert!(replace(ids[3], 0, &before).unwrap().bytes.is_none());
        let edited = before.replace("@All", "Form = \"A\"");
        assert_ne!(edited, before);
        let view = replace(ids[3], 0, &edited).unwrap();
        assert_eq!(source(&view.bytes.unwrap(), ids[3]).1, edited);
        assert!(replace(ids[3], 0, "something else").is_err());
        assert!(replace(1, 0, "").is_err());
    }

    #[test]
    fn new_files_have_a_kind() {
        let kind = |path: &str| NewKind::of_file(path);
        let agent = Some((NewKind::LotusScriptAgent, "a.b".to_owned()));
        assert_eq!(kind("agents/a.b.lss"), agent);
        let field = Some((NewKind::SharedField, "A".to_owned()));
        assert_eq!(kind("shared-fields/A.txt"), field);
        let properties = Some((NewKind::Properties, "Properties".to_owned()));
        assert_eq!(kind("database/Properties.txt"), properties);
        let form = Some((NewKind::Form, "a".to_owned()));
        assert_eq!(kind("forms/a.txt"), form);
        // The names that several files of one name get.
        let form = Some((NewKind::Form, "a (2)".to_owned()));
        assert_eq!(kind("forms/a (2).txt"), form);
        let actions = Some((NewKind::SharedActions, "$ACTIONS".to_owned()));
        assert_eq!(kind("shared-actions/$ACTIONS (2).txt"), actions);
        let script = Some((NewKind::DatabaseFormulas, "Database Script".to_owned()));
        assert_eq!(kind("database-script/Database Script (2).txt"), script);
        let using = Some((NewKind::UsingDocument, "Using".to_owned()));
        assert_eq!(kind("help/Using.txt"), using);
        let file = Some((NewKind::File, "a/b.txt".to_owned()));
        assert_eq!(kind("files/a/b.txt"), file);
        let java = Some((NewKind::Java, "a/B.java".to_owned()));
        assert_eq!(kind("java/a/B.java"), java);
        let page = Some((NewKind::XPage, "a.xsp".to_owned()));
        assert_eq!(kind("xpages/a.xsp"), page);
        for wrong in [
            "custom-controls/a.xsp-config",
            "java/a.class",
            "a.lss",
            "agents/a.js",
            "agents/a/b.lss",
            "forms/a/b.txt",
            "help/Other.txt",
            "database-script/a.txt",
            "views/a",
            "database/a.txt",
        ] {
            assert_eq!(kind(wrong), None, "{wrong}");
        }
    }
}

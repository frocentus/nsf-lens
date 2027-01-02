//! `nsf-lens design`: forms, views, agents and so on as files.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use nsf_core::{CodeLanguage, Database, DesignKind, DesignSource, ResolvedNote, TEXT_FORMAT};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::attachments;

/// What was written.
#[derive(Debug, Default)]
pub struct Summary {
    /// Number of elements by the name of their directory.
    pub elements: BTreeMap<&'static str, usize>,
    /// Elements of which this version cannot write all, by the same name.
    pub partial: BTreeMap<&'static str, usize>,
    /// Elements of which something could not be read.
    pub incomplete: usize,
}

/// All design elements, by kind and title.
pub fn elements(db: &Database) -> Result<Vec<(ResolvedNote, DesignSource)>, String> {
    elements_of(db, |_| true)
}

/// The elements in notes of some classes.
pub fn elements_of(
    db: &Database,
    is_wanted: impl Fn(u16) -> bool,
) -> Result<Vec<(ResolvedNote, DesignSource)>, String> {
    let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
    let live = notes
        .into_iter()
        .filter(|n| !n.header.is_likely_deletion_stub() && !n.in_trash)
        .filter(|n| is_wanted(n.header.note_class.0));
    let mut elements: Vec<_> = live
        .filter_map(|note| Some((note, db.design_source(&note)?)))
        .collect();
    // The order must not depend on where the notes are in the database.
    elements.sort_by_cached_key(|(note, element)| {
        let title = element.title.to_lowercase();
        let language = element.language.to_lowercase();
        (
            directory(element.kind),
            title,
            language,
            note.header.unid_hex(),
        )
    });
    Ok(elements)
}

/// Gives the files of all elements paths that are valid and different, also where
/// upper and lower case do not count.
#[derive(Debug, Default)]
pub struct FilePaths(HashSet<String>);

impl FilePaths {
    /// The path below the directory of the kind; the names can be any text.
    pub fn next(&mut self, kind: &str, names: &[String]) -> Vec<String> {
        let mut path = attachments::safe_path(names);
        let name = path.pop().unwrap_or_default();
        let mut number = 1;
        loop {
            path.push(match number {
                1 => name.clone(),
                _ => attachments::numbered(&name, number),
            });
            let key = format!("{kind}/{}", path.join("/")).to_lowercase();
            if self.0.insert(key) {
                return path;
            }
            path.pop();
            number += 1;
        }
    }
}

/// Write all design elements to a new or empty directory.
pub fn write_design(db: &Database, dir: &Path, classes: bool) -> Result<Summary, String> {
    attachments::prepare_target(dir)?;
    let elements = elements(db)?;
    let mut paths = FilePaths::default();
    let mut summary = Summary::default();
    let mut index = Vec::new();
    for (note, element) in &elements {
        let kind = directory(element.kind);
        let mut problems = element.problems.clone();
        let mut files = element_files(db, note, element, &mut problems);
        if classes {
            files.extend(element.classes.iter().map(with_path));
        }
        *summary.elements.entry(kind).or_default() += 1;
        let missing = missing(element.kind, files.is_empty());
        let files = write_files(&files, dir, kind, &mut paths, &mut problems);
        if missing.is_some() {
            *summary.partial.entry(kind).or_default() += 1;
        }
        summary.incomplete += usize::from(!problems.is_empty());
        for problem in &problems {
            let problem = attachments::printable(&format!("{}: {problem}", element.title));
            eprintln!("0x{:X}: {problem}", note.rrv_identifier);
        }
        index.push(json!({
            "kind": kind,
            "title": element.title,
            "aliases": element.aliases,
            "comment": element.comment,
            "language": element.language,
            "flags": element.flags,
            "note_id": format!("{:X}", note.rrv_identifier),
            "unid": note.header.unid_hex(),
            "classes": element.classes.iter().map(|c| &c.0).collect::<Vec<_>>(),
            "files": files.iter().map(|f| format!("{kind}/{}", f.0)).collect::<Vec<_>>(),
            "text_format": TEXT_FORMAT,
            // With these, a program can tell which files were edited later on.
            "sha256": files.iter().map(|f| &f.1).collect::<Vec<_>>(),
            "agent": element.agent.as_ref().map(|agent| json!({
                "enabled": agent.is_enabled(),
                "trigger": agent.trigger(),
                "documents": agent.documents(),
            })),
            "not_written": missing,
            "problems": problems,
        }));
    }
    let index = serde_json::to_vec_pretty(&Value::Array(index)).map_err(|e| e.to_string())?;
    attachments::save(dir, "index.json", &index)?;
    Ok(summary)
}

pub fn directory(kind: DesignKind) -> &'static str {
    match kind {
        DesignKind::Form => "forms",
        DesignKind::Subform => "subforms",
        DesignKind::Page => "pages",
        DesignKind::View => "views",
        DesignKind::Folder => "folders",
        DesignKind::SharedColumn => "shared-columns",
        DesignKind::SharedField => "shared-fields",
        DesignKind::SharedActions => "shared-actions",
        DesignKind::Agent => "agents",
        DesignKind::ScriptLibrary => "script-libraries",
        DesignKind::DatabaseScript => "database-script",
        DesignKind::Frameset => "framesets",
        DesignKind::Outline => "outlines",
        DesignKind::Image => "images",
        DesignKind::StyleSheet => "style-sheets",
        DesignKind::File => "files",
        DesignKind::Applet => "applets",
        DesignKind::XPage => "xpages",
        DesignKind::Java => "java",
        DesignKind::Theme => "themes",
        DesignKind::CustomControl => "custom-controls",
        DesignKind::CompositeApplication => "composite-applications",
        DesignKind::Help => "help",
        DesignKind::Properties => "database",
        DesignKind::Other => "other",
    }
}

/// What this version never writes.
fn missing(kind: DesignKind, no_files: bool) -> Option<&'static str> {
    match kind {
        DesignKind::Agent | DesignKind::ScriptLibrary if no_files => {
            Some("source, which is empty or was removed")
        }
        _ if no_files => Some("contents"),
        _ => None,
    }
}

/// The directories and the name of a file, and its contents.
pub type ElementFile = (Vec<String>, Vec<u8>);

/// A name can have a path, such as `WEB-INF/classes/A.class`.
fn with_path((name, data): &(String, Vec<u8>)) -> ElementFile {
    let parts = name.split(['/', '\\']).filter(|p| !p.is_empty());
    let mut parts: Vec<String> = parts.map(str::to_owned).collect();
    if parts.is_empty() {
        parts.push("untitled".into());
    }
    (parts, data.clone())
}

/// Returns the paths of the files below the directory of the kind, and their
/// hashes. Those that cannot be written are added to the problems.
fn write_files(
    files: &[ElementFile],
    dir: &Path,
    kind: &str,
    paths: &mut FilePaths,
    problems: &mut Vec<String>,
) -> Vec<(String, String)> {
    let dir = &dir.join(kind);
    let save = |(names, data): &ElementFile| {
        let path = paths.next(kind, names);
        let mut parts: Vec<&str> = path.iter().map(String::as_str).collect();
        let name = parts.pop().unwrap_or("untitled");
        match attachments::save_below(dir, &parts, name, data) {
            Ok(path) => Some((path, format!("{:x}", Sha256::digest(data)))),
            Err(e) => {
                problems.push(e);
                None
            }
        }
    };
    files.iter().filter_map(save).collect()
}

/// The files of a design element except for compiled classes.
pub fn element_files(
    db: &Database,
    note: &ResolvedNote,
    element: &DesignSource,
    problems: &mut Vec<String>,
) -> Vec<ElementFile> {
    let title = match element.title.as_str() {
        "" => "untitled",
        title => title,
    };
    let mut files: Vec<_> = element.files.iter().map(with_path).collect();
    let is_view = matches!(
        element.kind,
        DesignKind::View | DesignKind::Folder | DesignKind::SharedColumn
    );
    let columns = match is_view {
        true => db.view_design(note).unwrap_or_else(|e| {
            problems.push(format!("columns: {e}"));
            None
        }),
        false => None,
    };
    let is_script = matches!(element.kind, DesignKind::Agent | DesignKind::ScriptLibrary);
    if element.kind == DesignKind::DatabaseScript {
        let mut codes = element.codes.iter();
        if let Some(code) = codes.find(|c| c.language == CodeLanguage::LotusScript) {
            let source = format!("{}\n", code.source);
            files.push((vec![format!("{title}.lss")], source.into_bytes()));
        }
        let text = element.text(None).into_bytes();
        files.push((vec![format!("{title}.txt")], text));
        return files;
    }
    match element.codes.as_slice() {
        [code] if is_script => {
            let name = format!("{title}.{}", extension(code.language));
            let source = format!("{}\n", code.source);
            files.push((vec![name], source.into_bytes()));
            if element.agent.is_some() {
                let name = format!("{title}.txt");
                files.push((vec![name], element.text(None).into_bytes()));
            }
        }
        codes => {
            let text = element.text(columns.as_ref());
            let is_text = matches!(
                element.kind,
                DesignKind::Form | DesignKind::Subform | DesignKind::Page | DesignKind::Help
            );
            let has_text = element.frames.is_some()
                || !element.entries.is_empty()
                || !codes.is_empty()
                || !element.fields.is_empty()
                || element.agent.is_some()
                || element.database.is_some()
                || is_text;
            if has_text || columns.is_some() || !element.text.is_empty() {
                let name = format!("{title}.txt");
                files.push((vec![name], text.into_bytes()));
            }
        }
    }
    for file in db.file_objects(note) {
        match db.read_file_object(&file) {
            Ok(data) => {
                files.push((vec![title.to_owned(), file.name.clone()], data));
            }
            Err(e) => problems.push(format!("file {}: {e}", file.name)),
        }
    }
    files
}

fn extension(language: CodeLanguage) -> &'static str {
    match language {
        CodeLanguage::Formula => "formula",
        CodeLanguage::LotusScript => "lss",
        CodeLanguage::JavaScript => "js",
        CodeLanguage::ServerJavaScript => "jss",
        CodeLanguage::SimpleAction => "txt",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_core::{Locale, Timedate};
    use nsf_writer::{create_database, create_design, NewDesign, NewKind};

    #[test]
    fn a_file_that_cannot_be_written_does_not_stop_the_others() {
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let raw = create_database("Test", now).unwrap();
        // The first one takes the place of the directory for the second.
        let new = ["a.css", "a.css/b.css", "c.css"].map(|title| NewDesign {
            kind: NewKind::StyleSheet,
            title,
            contents: b"a {}",
        });
        let db = Database::open(&raw).unwrap();
        let (raw, _) = create_design(&db, &new, &Locale::us(), now).unwrap();
        let exe = std::env::current_exe().unwrap();
        let dir = exe.with_file_name(format!("nsf-lens-design-{}", std::process::id()));
        let summary = write_design(&Database::open(&raw).unwrap(), &dir, false);
        let index = std::fs::read(dir.join("index.json"));
        let last = std::fs::read(dir.join("style-sheets/c.css"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(summary.unwrap().incomplete, 1);
        assert_eq!(last.unwrap(), b"a {}");
        let index: Vec<Value> = serde_json::from_slice(&index.unwrap()).unwrap();
        let failed = index.iter().find(|e| e["title"] == "a.css/b.css").unwrap();
        assert_eq!(failed["files"], json!([]));
        assert!(index.iter().all(|e| e["text_format"] == TEXT_FORMAT));
        assert_eq!(failed["not_written"], Value::Null);
        let problem = failed["problems"][0].as_str().unwrap();
        assert!(problem.starts_with("cannot write "), "{problem}");
    }
}

//! `nsf-lens design`: forms, views, agents and so on as files.

use std::collections::BTreeMap;
use std::path::Path;

use nsf_core::{CodeLanguage, Database, DesignKind, DesignSource, ResolvedNote};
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

/// Write all design elements to a new or empty directory.
pub fn write_design(db: &Database, dir: &Path, classes: bool) -> Result<Summary, String> {
    let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
    attachments::prepare_target(dir)?;
    let live = notes
        .iter()
        .filter(|n| !n.header.is_likely_deletion_stub() && !n.in_trash);
    let mut elements: Vec<(&ResolvedNote, DesignSource)> = live
        .filter_map(|note| Some((note, db.design_source(note)?)))
        .collect();
    // The order must not depend on where the notes are in the database.
    elements.sort_by_cached_key(|(note, element)| {
        let title = element.title.to_lowercase();
        (directory(element.kind), title, note.header.unid_hex())
    });
    let mut summary = Summary::default();
    let mut index = Vec::new();
    for (note, element) in &elements {
        let kind = directory(element.kind);
        let mut problems = element.problems.clone();
        let mut files = write_element(db, note, element, &dir.join(kind), &mut problems)?;
        if classes {
            files.extend(write_files(&element.classes, &dir.join(kind))?);
        }
        *summary.elements.entry(kind).or_default() += 1;
        let missing = missing(element.kind, files.is_empty());
        if missing.is_some() {
            *summary.partial.entry(kind).or_default() += 1;
        }
        summary.incomplete += usize::from(!problems.is_empty());
        for problem in &problems {
            let problem = attachments::printable(&format!("{}: {problem}", element.title));
            eprintln!("0x{:X}: {problem}", note.rrv_identifier);
        }
        // With these, a program can tell which files were edited later on.
        let mut hashes = Vec::new();
        for file in &files {
            let data = std::fs::read(dir.join(kind).join(file)).map_err(|e| e.to_string())?;
            hashes.push(format!("{:x}", Sha256::digest(data)));
        }
        index.push(json!({
            "kind": kind,
            "title": element.title,
            "aliases": element.aliases,
            "comment": element.comment,
            "flags": element.flags,
            "note_id": format!("{:X}", note.rrv_identifier),
            "unid": note.header.unid_hex(),
            "classes": element.classes.iter().map(|c| &c.0).collect::<Vec<_>>(),
            "files": files.iter().map(|f| format!("{kind}/{f}")).collect::<Vec<_>>(),
            "sha256": hashes,
            "agent": element.agent.as_ref().map(|agent| json!({
                "enabled": agent.enabled,
                "trigger": agent.trigger,
                "documents": agent.documents,
            })),
            "not_written": missing,
            "problems": problems,
        }));
    }
    let index = serde_json::to_vec_pretty(&Value::Array(index)).map_err(|e| e.to_string())?;
    attachments::save(dir, "index.json", &index)?;
    Ok(summary)
}

fn directory(kind: DesignKind) -> &'static str {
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
        DesignKind::Other => "other",
    }
}

/// What this version never writes.
fn missing(kind: DesignKind, no_files: bool) -> Option<&'static str> {
    match kind {
        DesignKind::Frameset => Some("size and contents of the frames"),
        DesignKind::Outline => Some("entries"),
        DesignKind::Agent | DesignKind::ScriptLibrary | DesignKind::DatabaseScript if no_files => {
            Some("source, which is empty or was removed")
        }
        _ if no_files => Some("contents"),
        _ => None,
    }
}

/// Write files whose names can have a path, such as `WEB-INF/classes/A.class`.
fn write_files(files: &[(String, Vec<u8>)], dir: &Path) -> Result<Vec<String>, String> {
    let save = |(name, data): &(String, Vec<u8>)| {
        let mut parts: Vec<&str> = name.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let name = parts.pop().unwrap_or("untitled");
        attachments::save_below(dir, &parts, name, data)
    };
    files.iter().map(save).collect()
}

/// Returns the paths of the files below `dir`.
fn write_element(
    db: &Database,
    note: &ResolvedNote,
    element: &DesignSource,
    dir: &Path,
    problems: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let title = match element.title.as_str() {
        "" => "untitled",
        title => title,
    };
    let mut written = write_files(&element.files, dir)?;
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
    let is_script = matches!(
        element.kind,
        DesignKind::Agent | DesignKind::ScriptLibrary | DesignKind::DatabaseScript
    );
    match element.codes.as_slice() {
        [code] if is_script => {
            let name = format!("{title}.{}", extension(code.language));
            let source = format!("{}\n", code.source);
            written.push(attachments::save(dir, &name, source.as_bytes())?);
        }
        codes => {
            let text = element.text(columns.as_ref());
            let is_text = matches!(
                element.kind,
                DesignKind::Form | DesignKind::Subform | DesignKind::Page | DesignKind::Help
            );
            let has_text = !codes.is_empty() || !element.fields.is_empty() || is_text;
            if has_text || columns.is_some() || !element.text.is_empty() {
                let name = format!("{title}.txt");
                written.push(attachments::save(dir, &name, text.as_bytes())?);
            }
        }
    }
    for file in db.file_objects(note) {
        match db.read_file_object(&file) {
            Ok(data) => {
                written.push(attachments::save_below(dir, &[title], &file.name, &data)?);
            }
            Err(e) => problems.push(format!("file {}: {e}", file.name)),
        }
    }
    Ok(written)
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

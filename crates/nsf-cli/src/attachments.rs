//! `nsf-lens attachments` and `nsf-lens mime`: list files and MIME parts of
//! notes, or write them out.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use nsf_core::{
    AttachmentKind, Database, FileCompression, FileObject, MimeEntity, MimeKind, MimeSource,
    ResolvedNote,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub struct Outcome {
    pub rows: Vec<Value>,
    pub failed: usize,
}

impl Outcome {
    /// Finish one row: record the hash and the written file, or the failure.
    fn add(
        &mut self,
        mut row: Value,
        note: &ResolvedNote,
        name: &str,
        data: Result<Vec<u8>, String>,
        target: Option<&Path>,
    ) {
        row["note_id"] = json!(format!("{:08X}", note.rrv_identifier));
        row["unid"] = json!(note.header.unid_hex());
        match data {
            Ok(data) => {
                row["size"] = json!(data.len());
                row["sha256"] = json!(format!("{:x}", Sha256::digest(&data)));
                if let Some(dir) = target {
                    let dir = dir.join(format!("{:08X}", note.rrv_identifier));
                    match write_new(&dir, &safe_name(name), &data) {
                        Ok(path) => row["written_to"] = json!(path.display().to_string()),
                        Err(e) => {
                            self.failed += 1;
                            row["error"] = json!(e);
                        }
                    }
                }
            }
            Err(e) => {
                self.failed += 1;
                row["error"] = json!(e);
            }
        }
        self.rows.push(row);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// `$FILE` objects, and files kept inside MIME parts.
    Files,
    /// Every MIME part.
    MimeParts,
    /// Images embedded in rich text.
    Images,
}

/// Read the selected content of the selected notes. With `target` it is written
/// to `target/<note id>/<name>`; existing files are never replaced. What cannot be
/// read or written has an `error` in its row, and `sha256` only if it was read.
pub fn run(
    db: &Database,
    selection: Selection,
    note: Option<u32>,
    documents_only: bool,
    target: Option<&Path>,
) -> Result<Outcome, String> {
    let en = db.enumerate_notes().map_err(|e| e.to_string())?;
    if let Some(id) = note {
        if !en.notes.iter().any(|n| n.rrv_identifier == id) {
            return Err(format!(
                "no identity-verified note with RRV identifier 0x{id:08X}"
            ));
        }
    }
    if let Some(dir) = target {
        prepare_target(dir)?;
    }
    let mut out = Outcome {
        rows: Vec::new(),
        failed: 0,
    };
    for n in &en.notes {
        if note.is_some_and(|id| id != n.rrv_identifier)
            || (documents_only && !n.header.note_class.is_document())
        {
            continue;
        }
        if selection == Selection::Files {
            for file in db.file_objects(n) {
                let data = db.read_file_object(&file).map_err(|e| e.to_string());
                out.add(describe(&file), n, &file.name, data, target);
            }
        }
        if selection == Selection::Images {
            for field in db.rich_text(n) {
                let images = field
                    .attachments
                    .into_iter()
                    .filter(|a| a.kind == AttachmentKind::Image);
                for image in images {
                    let name = format!("{}_{}", field.item_name, image.name);
                    let row =
                        json!({ "name": name, "source": "rich_text", "item": field.item_name });
                    let data = match image.complete {
                        true => Ok(image.data),
                        false => Err("image data is incomplete".to_string()),
                    };
                    out.add(row, n, &name, data, target);
                }
            }
            continue;
        }
        let mime = db.mime_content(n);
        for (number, entity) in mime.entities.iter().enumerate() {
            let name = part_name(entity, number + 1);
            let mut row = describe_mime(entity);
            row["name"] = json!(name);
            if entity.kind != MimeKind::Body {
                if selection == Selection::MimeParts {
                    row["note_id"] = json!(format!("{:08X}", n.rrv_identifier));
                    row["unid"] = json!(n.header.unid_hex());
                    out.rows.push(row);
                }
                continue;
            }
            // Files in objects were listed above.
            let inline = matches!(entity.source, MimeSource::Inline(_));
            if selection == Selection::Files && !(inline && entity.is_attachment()) {
                continue;
            }
            let data = db.read_mime_entity(entity).map_err(|e| e.to_string());
            out.add(row, n, &name, data, target);
        }
        for (item, error) in &mime.unreadable {
            let name = format!("(MIME part in {item})");
            let row = json!({ "name": name, "source": "mime_part", "item": item });
            out.add(row, n, &name, Err(error.to_string()), None);
        }
    }
    Ok(out)
}

/// The file name of a part, or one made from its position and type.
pub fn part_name(entity: &MimeEntity, number: usize) -> String {
    entity.file_name.clone().unwrap_or_else(|| {
        let extension = match entity.content_type.as_str() {
            "text/plain" => "txt",
            "text/html" => "html",
            _ => "bin",
        };
        format!("part{number}.{extension}")
    })
}

/// A MIME part without its content.
pub fn describe_mime(entity: &MimeEntity) -> Value {
    let mut row = json!(entity);
    row["source"] = json!(match entity.source {
        MimeSource::Inline(_) => "mime_part",
        MimeSource::File(_) | MimeSource::MissingFile(_) => "file_object",
    });
    row["headers"] = json!(entity.headers);
    row
}

/// The MIME parts of a note with the text of its `text/*` parts.
pub fn mime_json(db: &Database, note: &ResolvedNote) -> Value {
    let mime = db.mime_content(note);
    let parts: Vec<Value> = mime
        .entities
        .iter()
        .map(|entity| {
            let mut row = describe_mime(entity);
            if entity.content_type.starts_with("text/") && entity.kind == MimeKind::Body {
                match db.read_mime_entity(entity) {
                    Ok(data) => row["text"] = json!(entity.text(&data)),
                    Err(e) => row["error"] = json!(e.to_string()),
                }
            }
            row
        })
        .collect();
    json!({ "parts": parts, "unreadable": mime.unreadable })
}

/// The message text of a MIME note: its first readable plain text part, else its
/// first HTML part, as `(content type, text)`.
pub fn message_text(db: &Database, entities: &[MimeEntity]) -> Option<(String, String)> {
    ["text/plain", "text/html"].iter().find_map(|wanted| {
        entities
            .iter()
            .filter(|e| {
                e.kind == MimeKind::Body
                    && e.content_type == *wanted
                    && e.disposition.as_deref() != Some("attachment")
            })
            .find_map(|e| {
                Some((
                    e.content_type.clone(),
                    e.text(&db.read_mime_entity(e).ok()?)?,
                ))
            })
    })
}

/// The descriptor of an attached file, without reading the file.
pub fn describe(file: &FileObject) -> Value {
    json!({
        "source": "file_object",
        "name": file.name,
        "size": file.size,
        "object_id": format!("{:08X}", file.object_identifier),
        "object_type": file.object_type,
        "host_type": file.host_type,
        "compression": file.compression,
        "sealed": file.sealed,
        "created": file.created.as_clock().map(|c| c.iso8601()),
        "modified": file.modified.as_clock().map(|c| c.iso8601()),
    })
}

pub fn compression_label(c: FileCompression) -> String {
    match c {
        FileCompression::None => "none".into(),
        FileCompression::Huffman => "huffman".into(),
        FileCompression::Lz1 => "lz1".into(),
        FileCompression::Other(n) => format!("type {n}"),
    }
}

/// Control characters, and those that hide text or change its order, with which
/// `exe.pdf` can be shown for `fdp.exe`.
fn is_deceptive(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// Names come from the database and may hold control characters.
pub fn printable(name: &str) -> String {
    name.chars()
        .map(|c| if is_deceptive(c) { '\u{FFFD}' } else { c })
        .collect()
}

/// The same for texts with several lines: line breaks and tabs stay.
pub fn printable_text(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    text.chars()
        .map(|c| match c {
            '\n' | '\t' => c,
            c if is_deceptive(c) => '\u{FFFD}',
            c => c,
        })
        .collect()
}

pub fn prepare_target(dir: &Path) -> Result<(), String> {
    let error = |e| format!("cannot use {}: {e}", dir.display());
    fs::create_dir_all(dir).map_err(error)?;
    if fs::read_dir(dir).map_err(error)?.next().is_some() {
        return Err(format!("{} is not empty", dir.display()));
    }
    Ok(())
}

/// A single file name that Windows and Unix accept. The name in the database is
/// untrusted: it must not lead out of the target directory.
fn safe_name(name: &str) -> String {
    const MAX_CHARS: usize = 120;
    // Linux allows 255. The rest is for a number, see `numbered`.
    const MAX_BYTES: usize = 240;
    let mut out: String = name
        .chars()
        .map(|c| {
            if is_deceptive(c) || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Keep the end, which has the extension.
    let ends = out.char_indices().rev().take(MAX_CHARS).map(|(at, _)| at);
    let start = ends.take_while(|at| out.len() - at <= MAX_BYTES).last();
    out.drain(..start.unwrap_or(0));
    out.truncate(out.trim_end_matches(['.', ' ']).len());
    let stem = out.split('.').next().unwrap_or("").trim_end();
    let upper = stem.to_uppercase();
    let device = matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
        .is_some_and(|rest| {
            matches!(
                rest,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    if out.is_empty() || device {
        out.insert(0, '_');
    }
    out
}

/// Save the contents of `name` in a directory; returns the name of the file.
pub fn save(dir: &Path, name: &str, data: &[u8]) -> Result<String, String> {
    let path = write_new(dir, &safe_name(name), data)?;
    let name = path.file_name().unwrap_or_default();
    Ok(name.to_string_lossy().into_owned())
}

/// The names of directories and a file, each as Windows and Unix accept it.
pub fn safe_path(names: &[String]) -> Vec<String> {
    names.iter().map(|n| safe_name(n)).collect()
}

/// The name of another file with the same name, such as `a (2).txt`.
pub fn numbered(name: &str, number: u32) -> String {
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    format!("{stem} ({number}){extension}")
}

fn safe_parents(parents: &[&str]) -> Vec<String> {
    parents.iter().map(|p| safe_name(p)).collect()
}

/// Save a file in a directory below `dir`; returns its path there with `/`. The
/// names can come from the database.
pub fn save_below(dir: &Path, parents: &[&str], name: &str, data: &[u8]) -> Result<String, String> {
    let mut path = safe_parents(parents);
    let dir = path.iter().fold(dir.to_owned(), |dir, p| dir.join(p));
    path.push(save(&dir, name, data)?);
    Ok(path.join("/"))
}

/// Create a new file; a note can hold several files of the same name.
fn write_new(dir: &Path, name: &str, data: &[u8]) -> Result<PathBuf, String> {
    let error = |path: &Path, e| format!("cannot write {}: {e}", path.display());
    fs::create_dir_all(dir).map_err(|e| error(dir, e))?;
    let mut path = dir.join(name);
    let mut number = 2u32;
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let written = file.write_all(data);
                drop(file);
                return match written {
                    Ok(()) => Ok(path),
                    Err(e) => {
                        // Nobody should take a part of it for the file.
                        let _ = fs::remove_file(&path);
                        Err(error(&path, e))
                    }
                };
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                path = dir.join(numbered(name, number));
                number += 1;
            }
            Err(e) => return Err(error(&path, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directories_stay_below_the_target() {
        let parents = safe_parents(&["..", ".", "", "C:", "a/../b", "NUL", "WEB-INF"]);
        assert_eq!(parents, ["_", "_", "_", "C_", "a_.._b", "_NUL", "WEB-INF"]);
    }

    #[test]
    fn names_cannot_leave_the_target_directory() {
        for (name, want) in [
            ("Prüfung 1.pdf", "Prüfung 1.pdf"),
            ("..\\..\\x.exe", ".._.._x.exe"),
            ("/etc/passwd", "_etc_passwd"),
            ("C:x", "C_x"),
            ("a.txt:stream", "a.txt_stream"),
            ("..", "_"),
            ("", "_"),
            ("a. . ", "a"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("common.txt", "common.txt"),
            ("a\0b\n", "a_b_"),
        ] {
            assert_eq!(safe_name(name), want, "{name:?}");
        }
        let long = safe_name(&format!("{}.pdf", "ü".repeat(500)));
        assert_eq!(long.chars().count(), 120);
        assert!(long.ends_with(".pdf"));
        let long = safe_name(&format!("{}.pdf", "漢".repeat(200)));
        assert_eq!(long, format!("{}.pdf", "漢".repeat(78)));
        assert!(numbered(&long, u32::MAX).len() <= 255);
    }

    #[test]
    fn names_cannot_look_like_others() {
        let name = "a\u{202E}fdp.exe\u{2066}\u{200B}\u{200F}\u{FEFF}\u{1B}";
        assert_eq!(safe_name(name), "a_fdp.exe_____");
        let shown = "a\u{FFFD}fdp.exe\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}";
        assert_eq!(printable(name), shown);
        assert_eq!(printable("Größe – 漢字"), "Größe – 漢字");
        let text = "a\tb\r\nc\u{1B}[2J\u{9B}2J\rd\u{202E}\n";
        assert_eq!(
            printable_text(text),
            "a\tb\nc\u{FFFD}[2J\u{FFFD}2J\u{FFFD}d\u{FFFD}\n"
        );
    }

    #[test]
    fn a_file_that_cannot_be_written_does_not_stop_the_others() {
        let now = nsf_core::Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let raw = nsf_writer::create_database("Test", now).unwrap();
        let raw = nsf_writer::create_document(&Database::open(&raw).unwrap(), &[], now);
        let db = Database::open(&raw.unwrap().image).unwrap();
        let note = db.enumerate_notes().unwrap().notes.remove(0);
        let exe = std::env::current_exe().unwrap();
        let dir = exe.with_file_name(format!("nsf-lens-blocked-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // There cannot be a directory with the name of this file.
        let blocked = dir.join("file");
        fs::write(&blocked, b"").unwrap();
        let mut out = Outcome {
            rows: Vec::new(),
            failed: 0,
        };
        for target in [&blocked, &dir] {
            out.add(json!({}), &note, "a.txt", Ok(b"1".to_vec()), Some(target));
        }
        assert_eq!((out.failed, out.rows.len()), (1, 2));
        let error = out.rows[0]["error"].as_str().unwrap();
        assert!(error.starts_with("cannot write "), "{error}");
        assert!(out.rows[0]["written_to"].is_null());
        let written = out.rows[1]["written_to"].as_str().unwrap();
        assert_eq!(fs::read(written).unwrap(), b"1");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn files_are_never_replaced() {
        // Next to the test program: security software may keep it out of %TEMP%.
        let exe = std::env::current_exe().unwrap();
        let dir = exe.with_file_name(format!("nsf-lens-test-{}", std::process::id()));
        let a = write_new(&dir, "a.txt", b"1").unwrap();
        let b = write_new(&dir, "a.txt", b"2").unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"1");
        assert_eq!(fs::read(&b).unwrap(), b"2");
        assert_eq!(b.file_name().unwrap(), "a (2).txt");
        assert!(prepare_target(&dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}

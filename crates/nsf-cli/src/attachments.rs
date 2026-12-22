//! `nsf-lens attachments`: list the files attached to notes, or write them out.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use nsf_core::{Database, FileCompression, FileObject};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub struct Outcome {
    pub rows: Vec<Value>,
    pub failed: usize,
}

/// Read every attached file of the selected notes. With `target` the files are
/// written to `target/<note id>/<name>`; existing files are never replaced.
pub fn run(
    db: &Database,
    note: Option<u32>,
    documents_only: bool,
    target: Option<&Path>,
) -> Result<Outcome, String> {
    let en = db
        .enumerate_notes()
        .map_err(|e| format!("enumeration: {e}"))?;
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
        for file in db.file_objects(n) {
            let mut row = describe(&file);
            row["note_id"] = json!(format!("{:08X}", n.rrv_identifier));
            row["unid"] = json!(n.header.unid_hex());
            match db.read_file_object(&file) {
                Ok(data) => {
                    row["sha256"] = json!(format!("{:x}", Sha256::digest(&data)));
                    if let Some(dir) = target {
                        let dir = dir.join(format!("{:08X}", n.rrv_identifier));
                        let path = write_new(&dir, &safe_name(&file.name), &data)?;
                        row["written_to"] = json!(path.display().to_string());
                    }
                }
                Err(e) => {
                    out.failed += 1;
                    row["error"] = json!(e.to_string());
                }
            }
            out.rows.push(row);
        }
    }
    Ok(out)
}

/// The descriptor of an attached file, without reading the file.
pub fn describe(file: &FileObject) -> Value {
    json!({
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

/// Names come from the database and may hold control characters.
pub fn printable(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect()
}

fn prepare_target(dir: &Path) -> Result<(), String> {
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
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let count = out.chars().count();
    if count > MAX_CHARS {
        // Keep the end, which has the extension.
        out = out.chars().skip(count - MAX_CHARS).collect();
    }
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

/// Create a new file; a note can hold several files of the same name.
fn write_new(dir: &Path, name: &str, data: &[u8]) -> Result<PathBuf, String> {
    let error = |path: &Path, e| format!("cannot write {}: {e}", path.display());
    fs::create_dir_all(dir).map_err(|e| error(dir, e))?;
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    let mut path = dir.join(name);
    let mut number = 2u32;
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(data).map_err(|e| error(&path, e))?;
                return Ok(path);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                path = dir.join(format!("{stem} ({number}){extension}"));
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

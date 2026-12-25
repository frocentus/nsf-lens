//! Writes edited design files into a copy of a database: images, style sheets,
//! themes and other files from a folder that `nsf-lens design` has written.
//!
//! `write_design <source.nsf> <new.nsf> <folder> [by=<user>] [<file>]...`
//!
//! Without files, all that were edited since the export are written. Nothing is
//! written if one of them cannot be, or if the element was changed in the
//! database in the meantime. Files that are given by name, such as
//! `style-sheets/main.css`, replace the element in any case. The source is only
//! read and an existing output file is never overwritten.

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Component, Path};

use nsf_core::{Database, DesignKind, ResolvedNote};
use nsf_writer::{edit::now, record_author, replace_design_files};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Folders with the files that can be written.
const FOLDERS: [&str; 4] = ["files", "images", "style-sheets", "themes"];

/// A file of the index.
struct Entry {
    file: String,
    hash: String,
    folder: String,
    title: String,
    unid: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let user = args.iter().position(|a| a.starts_with("by="));
    let user = user.map(|at| args.remove(at)["by=".len()..].to_owned());
    let [source, output, folder, names @ ..] = &args[..] else {
        return Err(
            "usage: write_design <source> <new file> <folder> [by=<user>] [<file>]...".into(),
        );
    };
    let folder = Path::new(folder);
    let names: Vec<String> = names.iter().map(|n| n.replace('\\', "/")).collect();
    let entries = read_index(folder)?;
    for name in &names {
        if !entries.iter().any(|e| e.file == *name) {
            return Err(format!("index.json has no file '{name}'").into());
        }
    }
    let db = Database::open(&std::fs::read(source)?)?;
    let notes = db.enumerate_notes()?.notes;

    let mut changes: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut refused = 0;
    for entry in &entries {
        let named = names.contains(&entry.file);
        if !names.is_empty() && !named {
            continue;
        }
        let path = folder.join(&entry.file);
        if !path.exists() && !named {
            println!("is missing, the element stays: {}", entry.file);
            continue;
        }
        let new = std::fs::read(&path).map_err(|e| format!("{}: {e}", entry.file))?;
        if !named && hash(&new) == entry.hash {
            continue;
        }
        match find(&db, &notes, entry, &new, named) {
            Ok(Some(id)) => {
                println!("{id:X} {}", entry.file);
                changes.push((id, new));
            }
            Ok(None) => println!("is in the database already: {}", entry.file),
            Err(reason) => {
                eprintln!("{}: {reason}", entry.file);
                refused += 1;
            }
        }
    }
    let known: HashSet<&str> = entries.iter().map(|e| &e.file[..]).collect();
    for kind in FOLDERS {
        report_new(folder, kind, &known)?;
    }
    if refused > 0 {
        return Err(format!("{refused} file(s) cannot be written, so nothing was written").into());
    }
    if changes.is_empty() {
        println!("nothing to write");
        return Ok(());
    }

    let files: Vec<(u32, &[u8])> = changes.iter().map(|(id, new)| (*id, &new[..])).collect();
    let mut image = replace_design_files(&db, &files, now()?)?;
    if let Some(user) = user {
        for (id, _) in &files {
            image = record_author(&Database::open(&image)?, *id, &user, Some(&db))?;
        }
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} file(s) written to {output}", files.len());
    Ok(())
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn read_index(folder: &Path) -> Result<Vec<Entry>, Box<dyn std::error::Error>> {
    let index: Value = serde_json::from_slice(&std::fs::read(folder.join("index.json"))?)?;
    let mut entries = Vec::new();
    for element in index.as_array().ok_or("index.json is no list")? {
        let text = |name: &str| element[name].as_str().unwrap_or_default().to_owned();
        let list = |name: &str| element[name].as_array().cloned().unwrap_or_default();
        let (files, hashes) = (list("files"), list("sha256"));
        if files.len() != hashes.len() {
            return Err("index.json is from an older version; export the design again".into());
        }
        for (file, hash) in files.iter().zip(&hashes) {
            let file = file.as_str().unwrap_or_default();
            let normal = |c| matches!(c, Component::Normal(_));
            if file.is_empty() || !Path::new(file).components().all(normal) {
                return Err(format!("index.json has the wrong path '{file}'").into());
            }
            entries.push(Entry {
                file: file.to_owned(),
                hash: hash.as_str().unwrap_or_default().to_owned(),
                folder: text("kind"),
                title: text("title"),
                unid: text("unid"),
            });
        }
    }
    Ok(entries)
}

/// The element for a file, or `None` if it has these contents already.
fn find(
    db: &Database,
    notes: &[ResolvedNote],
    entry: &Entry,
    new: &[u8],
    named: bool,
) -> Result<Option<u32>, String> {
    if !FOLDERS.contains(&entry.folder.as_str()) {
        return Err(format!("{} cannot be written yet", entry.folder));
    }
    let live = |n: &&ResolvedNote| !n.header.is_likely_deletion_stub() && !n.in_trash;
    let mut found = notes
        .iter()
        .filter(live)
        .filter(|n| n.header.unid_hex() == entry.unid);
    let note = found
        .next()
        .ok_or("the database does not have the element")?;
    let element = db.design_source(note);
    let element = element.ok_or("the element is of another kind in the database")?;
    let folder = match element.kind {
        DesignKind::File => "files",
        DesignKind::Image => "images",
        DesignKind::StyleSheet => "style-sheets",
        DesignKind::Theme => "themes",
        _ => "",
    };
    if (folder, &element.title) != (&entry.folder, &entry.title) {
        return Err("the element has another name or kind in the database".into());
    }
    let present = element.files.first().map(|f| &f.1[..]).unwrap_or_default();
    if present == new {
        return Ok(None);
    }
    if !named && hash(present) != entry.hash {
        return Err("the element was changed in the database after the export".into());
    }
    Ok(Some(note.rrv_identifier))
}

/// Name the files that the index does not have.
fn report_new(folder: &Path, below: &str, known: &HashSet<&str>) -> std::io::Result<()> {
    let dir = folder.join(below);
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = format!("{below}/{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            report_new(folder, &path, known)?;
        } else if !known.contains(path.as_str()) {
            println!("is new, but elements cannot be added: {path}");
        }
    }
    Ok(())
}

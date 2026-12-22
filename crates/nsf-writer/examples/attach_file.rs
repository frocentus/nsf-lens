//! Attaches files to a document in a copy of a database.
//!
//! `attach_file <source.nsf> <new.nsf> <note-id-hex> <rich text field or -> <file>...`
//! With a rich text field, for instance `Body`, the names of the files are
//! appended there. The source is only read and an existing output file is never
//! overwritten.

use std::io::Write as _;
use std::path::Path;

use nsf_writer::{
    attach_file,
    edit::{now, time_of},
    NewFile,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, note, field, files @ ..] = &args[..] else {
        return Err(
            "usage: attach_file <source> <new file> <note id> <field or -> <file>...".into(),
        );
    };
    if files.is_empty() {
        return Err("no file given".into());
    }
    let note = u32::from_str_radix(note.trim_start_matches("0x"), 16)?;
    let field = Some(field.as_str()).filter(|f| *f != "-");
    let mut image = std::fs::read(source)?;
    for path in files {
        let name = Path::new(path).file_name().and_then(|n| n.to_str());
        let meta = std::fs::metadata(path)?;
        let modified = meta.modified()?;
        let file = NewFile {
            name: name.ok_or("the file has no usable name")?,
            data: &std::fs::read(path)?,
            created: time_of(meta.created().unwrap_or(modified))?,
            modified: time_of(modified)?,
        };
        let db = nsf_core::Database::open(&image)?;
        image = attach_file(&db, note, file, field, Some(now()?))?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} files attached, written to {output}", files.len());
    Ok(())
}

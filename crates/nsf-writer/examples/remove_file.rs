//! Removes attached files from a document in a copy of a database.
//!
//! `remove_file <source.nsf> <new.nsf> <note-id-hex> <file name>...`
//! The links to the files in rich text are removed as well. The source is only
//! read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{edit::now, remove_file};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, note, names @ ..] = &args[..] else {
        return Err("usage: remove_file <source> <new file> <note id> <file name>...".into());
    };
    if names.is_empty() {
        return Err("no file name given".into());
    }
    let note = u32::from_str_radix(note.trim_start_matches("0x"), 16)?;
    let mut image = std::fs::read(source)?;
    for name in names {
        let db = nsf_core::Database::open(&image)?;
        image = remove_file(&db, note, name, Some(now()?))?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} files removed, written to {output}", names.len());
    Ok(())
}

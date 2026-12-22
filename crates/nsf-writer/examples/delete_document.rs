//! Deletes documents in a copy of a database and leaves deletion stubs.
//!
//! `delete_document <source.nsf> <new.nsf> <note-id-hex>...`
//! The source is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{delete_document, edit::now};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, ids @ ..] = &args[..] else {
        return Err("usage: delete_document <source> <new file> <note id>...".into());
    };
    if ids.is_empty() {
        return Err("no note ID given".into());
    }
    let mut image = std::fs::read(source)?;
    for id in ids {
        let note = u32::from_str_radix(id.trim_start_matches("0x"), 16)?;
        image = delete_document(&nsf_core::Database::open(&image)?, note, now()?)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} documents deleted, written to {output}", ids.len());
    Ok(())
}

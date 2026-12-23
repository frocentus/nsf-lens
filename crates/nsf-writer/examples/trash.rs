//! Moves documents to the trash, or restores them, in a copy of a database.
//!
//! `trash <move or restore> <source.nsf> <new.nsf> <note-id-hex>...`
//! The source is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{edit::now, move_to_trash, restore_document};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: trash <move or restore> <source> <new file> <note id>...";
    let [action, source, output, ids @ ..] = &args[..] else {
        return Err(usage.into());
    };
    let change = match action.as_str() {
        "move" => move_to_trash,
        "restore" => restore_document,
        _ => return Err(usage.into()),
    };
    if ids.is_empty() {
        return Err("no note ID given".into());
    }
    let mut image = std::fs::read(source)?;
    for id in ids {
        let note = u32::from_str_radix(id.trim_start_matches("0x"), 16)?;
        image = change(&nsf_core::Database::open(&image)?, note, now()?)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} documents changed, written to {output}", ids.len());
    Ok(())
}

//! Creates an empty database without Notes.
//!
//! `create_database <new.nsf> [title]`
//! An existing file is never overwritten. The database has neither forms nor
//! views; `create_document` adds documents.

use std::io::Write as _;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.len() > 2 {
        return Err("usage: create_database <new file> [title]".into());
    }
    let title = args.get(1).map_or("", String::as_str);
    let image = nsf_writer::create_database(title, nsf_writer::edit::now()?)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[0])?;
    file.write_all(&image)?;
    println!("created {}, {} bytes", args[0], image.len());
    Ok(())
}

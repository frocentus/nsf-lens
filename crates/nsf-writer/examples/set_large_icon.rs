//! Writes the larger icon of newer versions of Notes into a copy of a database.
//!
//! `set_large_icon <source.nsf> <new.nsf> <picture>`
//! The picture is a PNG, GIF or JPEG file, best with 64 x 64 pixels. The source
//! is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_core::Database;
use nsf_writer::{edit::now, set_large_icon};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, picture] = &args[..] else {
        return Err("usage: set_large_icon <source> <new file> <picture>".into());
    };
    let db = Database::open(&std::fs::read(source)?)?;
    let image = set_large_icon(&db, &std::fs::read(picture)?, now()?)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("written to {output}");
    Ok(())
}

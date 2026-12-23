//! Copies forms, views and other design elements into a copy of a database.
//!
//! `copy_design <source.nsf> <new.nsf> <design.nsf> [name]...`
//! Takes the elements with these names or aliases from `design.nsf`, which may
//! be a template, or all of them if no name is given. Both databases are only
//! read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_core::Database;
use nsf_writer::{copy_design, design_elements, edit::now};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, design, names @ ..] = &args[..] else {
        return Err("usage: copy_design <source> <new file> <design database> [name]...".into());
    };
    let db = Database::open(&std::fs::read(source)?)?;
    let design = Database::open(&std::fs::read(design)?)?;
    let all = design_elements(&design)?;
    for name in names {
        if !all.iter().any(|e| e.is_named(name)) {
            return Err(format!("there is no design element '{name}'").into());
        }
    }
    let wanted = all
        .iter()
        .filter(|e| names.is_empty() || names.iter().any(|name| e.is_named(name)));
    let ids: Vec<u32> = wanted.map(|e| e.note_id).collect();
    let image = copy_design(&db, &design, &ids, now()?)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} design elements copied, written to {output}", ids.len());
    Ok(())
}

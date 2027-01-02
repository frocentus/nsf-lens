//! Deletes forms, views, agents and other design elements in a copy of a
//! database.
//!
//! `delete_design <source.nsf> <new.nsf> <name>...`
//! Takes the elements with these names or aliases. If a name fits several, such
//! as a form and a view, the program lists them; `0x` and the note ID then tell
//! which one is meant. The source is only read and an existing output file is
//! never overwritten.

use std::io::Write as _;

use nsf_core::Database;
use nsf_writer::{delete_design, design_elements, edit::now};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, names @ ..] = &args[..] else {
        return Err("usage: delete_design <source> <new file> <name>...".into());
    };
    if names.is_empty() {
        return Err("no name given".into());
    }
    let db = Database::open(&std::fs::read(source)?)?;
    let all = design_elements(&db)?;
    let mut ids = Vec::new();
    for name in names {
        let id = name.strip_prefix("0x");
        let id = id.and_then(|id| u32::from_str_radix(id, 16).ok());
        let fits = |e: &&_| {
            let e: &nsf_writer::DesignElement = e;
            id.map_or_else(|| e.is_named(name), |id| e.note_id == id)
        };
        let found: Vec<_> = all.iter().filter(fits).collect();
        match found[..] {
            [] => return Err(format!("there is no design element '{name}'").into()),
            [e] if ids.contains(&e.note_id) => {}
            [e] => ids.push(e.note_id),
            _ => {
                for e in &found {
                    let (id, class) = (e.note_id, e.class);
                    println!("0x{id:X}  {}  {}  {}", class.name(), e.title, e.language);
                }
                return Err(format!("several design elements are named '{name}'").into());
            }
        }
    }
    let image = delete_design(&db, &ids, now()?)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} design elements deleted, written to {output}", ids.len());
    Ok(())
}

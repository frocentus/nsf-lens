//! Copies forms, views, agents and other design elements into a copy of a database.
//!
//! `copy_design [--replace] <source.nsf> <new.nsf> <design.nsf> [name]...`
//! Takes the elements with these names or aliases from `design.nsf`, which may
//! be a template, or all of them if no name is given. With `--replace` they take
//! the place of those that `source.nsf` has already; without a name, protected
//! elements stay. Both databases are only read and an existing output file is
//! never overwritten.

use std::io::Write as _;

use nsf_core::Database;
use nsf_writer::{copy_design, design_elements, edit::now, update_design, DesignAction};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let replace = args.first().is_some_and(|a| a == "--replace");
    if replace {
        args.remove(0);
    }
    let [source, output, design, names @ ..] = &args[..] else {
        return Err(
            "usage: copy_design [--replace] <source> <new file> <design database> [name]...".into(),
        );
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
    let (image, report) = if replace {
        let update = update_design(&db, &design, &ids, names.is_empty(), now()?)?;
        let count = |action| update.elements.iter().filter(|e| e.1 == action).count();
        let report = format!(
            "{} design elements added, {} replaced, {} unchanged, {} protected",
            count(DesignAction::Added),
            count(DesignAction::Replaced),
            count(DesignAction::Unchanged),
            count(DesignAction::Kept)
        );
        (update.image, report)
    } else {
        let image = copy_design(&db, &design, &ids, now()?)?;
        (image, format!("{} design elements copied", ids.len()))
    };
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{report}, written to {output}");
    Ok(())
}

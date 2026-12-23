//! Copies forms, views, agents and other design elements into a copy of a database.
//!
//! `copy_design [--replace|--refresh] <source.nsf> <new.nsf> <design.nsf> [name]...`
//! Takes the elements with these names or aliases from `design.nsf`, which may
//! be a template, or all of them if no name is given. With `--replace` they take
//! the place of those that `source.nsf` has already; without a name, protected
//! elements stay. `--refresh` also removes what `design.nsf` does not have,
//! except for protected elements and those of single users. Both databases are
//! only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_core::Database;
use nsf_writer::{copy_design, delete_design, design_elements, obsolete_design, update_design};
use nsf_writer::{edit::now, DesignAction};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let refresh = args.first().is_some_and(|a| a == "--refresh");
    let replace = refresh || args.first().is_some_and(|a| a == "--replace");
    if replace {
        args.remove(0);
    }
    let [source, output, design, names @ ..] = &args[..] else {
        return Err(
            "usage: copy_design [--replace|--refresh] <source> <new file> <design database> [name]..."
                .into(),
        );
    };
    if refresh && !names.is_empty() {
        return Err("--refresh is for the whole design and takes no names".into());
    }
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
        let mut removed = Vec::new();
        let mut db = db;
        if refresh {
            // Before the update, so that a new default view can take over.
            for e in obsolete_design(&db, &design)? {
                println!("removed: {}", e.title);
                removed.push(e.note_id);
            }
            db = Database::open(&delete_design(&db, &removed, now()?)?)?;
        }
        let update = update_design(&db, &design, &ids, names.is_empty(), now()?)?;
        let count = |action| update.elements.iter().filter(|e| e.1 == action).count();
        let mut report = format!(
            "{} design elements added, {} replaced, {} unchanged, {} protected",
            count(DesignAction::Added),
            count(DesignAction::Replaced),
            count(DesignAction::Unchanged),
            count(DesignAction::Kept)
        );
        if refresh {
            report += &format!(", {} removed", removed.len());
        }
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

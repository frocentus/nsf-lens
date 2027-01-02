//! Copies forms, views, agents and other design elements into a copy of a database.
//!
//! `copy_design [--replace|--refresh] [--index] <source.nsf> <new.nsf> <design.nsf> [name]...`
//! Takes the elements with these names or aliases from `design.nsf`, which may
//! be a template, or all of them if no name is given. With `--replace` they take
//! the place of those that `source.nsf` has already; without a name, protected
//! elements stay. `--refresh` also removes what `design.nsf` does not have,
//! except for protected elements and those of single users. With `--index`, all
//! views without an index get one, calculated with the regional settings of the
//! United States. Both databases are only read and an existing output file is
//! never overwritten.

use std::io::Write as _;

use nsf_core::{Database, Locale, Settings};
use nsf_writer::{copy_design, delete_design, design_elements, obsolete_design, update_design};
use nsf_writer::{create_view_indexes, edit::now, DesignAction};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let (mut refresh, mut replace, mut index) = (false, false, false);
    while let Some(option) = args.first().filter(|a| a.starts_with("--")) {
        match option.as_str() {
            "--refresh" => refresh = true,
            "--replace" => replace = true,
            "--index" => index = true,
            _ => return Err(format!("unknown option {option}").into()),
        }
        args.remove(0);
    }
    let replace = refresh || replace;
    let [source, output, design, names @ ..] = &args[..] else {
        return Err(
            "usage: copy_design [--replace|--refresh] [--index] <source> <new file> <design database> [name]..."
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
    let (mut image, mut report) = if replace {
        let mut removed = Vec::new();
        let mut db = db;
        if refresh {
            // Before the update, so that a new default view can take over.
            for e in obsolete_design(&db, &design)? {
                let language = match &e.language[..] {
                    "" => String::new(),
                    language => format!(" ({language})"),
                };
                println!("removed: {}{language}", e.title);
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
    if index {
        let settings = Settings {
            locale: Locale::us(),
            now: now()?,
            user_name: String::new(),
        };
        let indexed = create_view_indexes(&Database::open(&image)?, &settings, settings.now)?;
        image = indexed.image;
        let elements = design_elements(&Database::open(&image)?)?;
        for (view, error) in &indexed.refused {
            let title = elements.iter().find(|e| e.note_id == *view);
            let title = title.map_or("", |e| &e.title);
            println!("no index for view {view:X} '{title}': {error}");
        }
        report += &format!(", {} indexes created", indexed.created.len());
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{report}, written to {output}");
    Ok(())
}

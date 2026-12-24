//! Writes the access control list into a copy of a database.
//!
//! `set_access <source.nsf> <new.nsf> <default level> [name:level[:kind]]...`
//! Levels: none, depositor, reader, author, editor, designer, manager. Kinds:
//! person, server, mixed, persons, servers. If the database has a list, all
//! other entries stay; `name:remove` removes one, and `keep` as the default
//! level leaves it as it is. The source is only read and an existing output file
//! is never overwritten.

use std::io::Write as _;

use nsf_core::{AccessControlList, AccessLevel, AclEntry, Database, EntryKind};
use nsf_writer::{edit::now, set_access_control_list};

fn level(text: &str) -> Result<AccessLevel, String> {
    AccessLevel::from_label(text).ok_or_else(|| format!("unknown level '{text}'"))
}

/// Change, add or remove one entry.
fn apply(list: &mut AccessControlList, text: &str) -> Result<(), String> {
    let parts: Vec<&str> = text.split(':').collect();
    let (name, access, kind) = match parts[..] {
        [name, access] => (name, access, None),
        [name, access, kind] => {
            let known = EntryKind::from_label(kind);
            let kind = known.ok_or_else(|| format!("unknown kind '{kind}'"))?;
            (name, access, Some(kind))
        }
        _ => return Err(format!("'{text}' is not name:level[:kind]")),
    };
    let same = |entry: &AclEntry| entry.name.to_lowercase() == name.to_lowercase();
    let place = list.entries.iter().position(same);
    match (place, access) {
        (Some(place), "remove") => {
            list.entries.remove(place);
        }
        (None, "remove") => return Err(format!("there is no entry '{name}'")),
        (Some(place), _) => {
            let entry = &mut list.entries[place];
            entry.level = level(access)?;
            entry.kind = kind.unwrap_or(entry.kind);
        }
        (None, _) => {
            let kind = kind.unwrap_or(EntryKind::Unspecified);
            let entry = AclEntry::new(name, level(access)?, kind);
            list.entries.push(entry);
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, default, entries @ ..] = &args[..] else {
        return Err(
            "usage: set_access <source> <new file> <default level> [name:level[:kind]]...".into(),
        );
    };
    let db = Database::open(&std::fs::read(source)?)?;
    let present = db.access_control_list()?;
    let mut list = match (default.as_str(), present) {
        ("keep", None) => return Err("there is no default to keep".into()),
        ("keep", Some(list)) => list,
        (default, None) => AccessControlList::new(level(default)?),
        (default, Some(mut list)) => {
            list.default.level = level(default)?;
            list
        }
    };
    for entry in entries {
        apply(&mut list, entry)?;
    }
    let image = set_access_control_list(&db, &list, now()?)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("written to {output}");
    Ok(())
}

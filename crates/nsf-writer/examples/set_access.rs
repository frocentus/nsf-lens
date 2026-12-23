//! Writes the access control list into a copy of a database that has none.
//!
//! `set_access <source.nsf> <new.nsf> <default level> [name:level[:kind]]...`
//! Levels: none, depositor, reader, author, editor, designer, manager. Kinds:
//! person, server, mixed, persons, servers. The source is only read and an
//! existing output file is never overwritten.

use std::io::Write as _;

use nsf_core::Database;
use nsf_writer::{
    edit::now, set_access_control_list, AccessControlList, AccessLevel, AclEntry, EntryKind,
};

fn level(text: &str) -> Result<AccessLevel, String> {
    Ok(match text {
        "none" => AccessLevel::None,
        "depositor" => AccessLevel::Depositor,
        "reader" => AccessLevel::Reader,
        "author" => AccessLevel::Author,
        "editor" => AccessLevel::Editor,
        "designer" => AccessLevel::Designer,
        "manager" => AccessLevel::Manager,
        _ => return Err(format!("unknown level '{text}'")),
    })
}

fn entry(text: &str) -> Result<AclEntry, String> {
    let parts: Vec<&str> = text.split(':').collect();
    let (name, access, kind) = match parts[..] {
        [name, access] => (name, access, EntryKind::Unspecified),
        [name, access, kind] => {
            let kind = match kind {
                "person" => EntryKind::Person,
                "server" => EntryKind::Server,
                "mixed" => EntryKind::MixedGroup,
                "persons" => EntryKind::PersonGroup,
                "servers" => EntryKind::ServerGroup,
                _ => return Err(format!("unknown kind '{kind}'")),
            };
            (name, access, kind)
        }
        _ => return Err(format!("'{text}' is not name:level[:kind]")),
    };
    Ok(AclEntry::new(name, level(access)?, kind))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, default, entries @ ..] = &args[..] else {
        return Err(
            "usage: set_access <source> <new file> <default level> [name:level[:kind]]...".into(),
        );
    };
    let list = AccessControlList {
        default: level(default)?,
        entries: entries.iter().map(|e| entry(e)).collect::<Result<_, _>>()?,
        roles: Vec::new(),
        uniform: false,
    };
    let db = Database::open(&std::fs::read(source)?)?;
    let image = set_access_control_list(&db, &list, now()?)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("written to {output}");
    Ok(())
}

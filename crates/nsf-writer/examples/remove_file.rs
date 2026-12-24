//! Removes attached files from a document in a copy of a database.
//!
//! `remove_file [by=<user name>] <source.nsf> <new.nsf> <note-id-hex> <file name>...`
//! With `by=` the document records that this user changed it, for example
//! `by=CN=Jane Doe/O=Acme`.
//! The links to the files in rich text are removed as well. The source is only
//! read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{edit::now, record_author, remove_file};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let user = args.first().and_then(|a| a.strip_prefix("by="));
    let user = user.map(String::from);
    if user.is_some() {
        args.remove(0);
    }
    let [source, output, note, names @ ..] = &args[..] else {
        return Err(
            "usage: remove_file [by=<user name>] <source> <new file> <note id> <file name>..."
                .into(),
        );
    };
    if names.is_empty() {
        return Err("no file name given".into());
    }
    let note = u32::from_str_radix(note.trim_start_matches("0x"), 16)?;
    let mut image = std::fs::read(source)?;
    for name in names {
        let db = nsf_core::Database::open(&image)?;
        image = remove_file(&db, note, name, Some(now()?))?;
    }
    if let Some(user) = user {
        let before = nsf_core::Database::open(&std::fs::read(source)?)?;
        let changed = nsf_core::Database::open(&image)?;
        image = record_author(&changed, note, &user, Some(&before))?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} files removed, written to {output}", names.len());
    Ok(())
}

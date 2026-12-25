//! Changes the fields of many documents with a formula, in a copy of a database.
//!
//! `update_documents [by=<user name>] [region=german] <source.nsf> <new.nsf> <formula>`
//! For example `SELECT Form = "Invoice"; FIELD Status := "open"`. The formula works as
//! in an agent of Notes. `@<file>` instead of a formula reads it from a UTF-8 text file.
//! With `by=` the documents record that this user changed them, for example
//! `by=CN=Jane Doe/O=Acme`; it is also the user that `@UserName` returns.
//! The source is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_core::{Database, Formula, Locale, Settings};
use nsf_writer::update_documents;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut user = None;
    let mut locale = Locale::us();
    let mut args = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.split_once('=') {
            Some(("by", name)) if args.len() < 2 => user = Some(name.to_owned()),
            Some(("region", "german")) if args.len() < 2 => locale = Locale::german(),
            _ => args.push(arg),
        }
    }
    let [source, output, formula] = &args[..] else {
        return Err(
            "usage: update_documents [by=<user name>] [region=german] <source> <new file> <formula>"
                .into(),
        );
    };
    let formula = match formula.strip_prefix('@') {
        Some(file) if std::path::Path::new(file).is_file() => std::fs::read_to_string(file)?,
        _ => formula.clone(),
    };
    let formula = formula.trim_start_matches('\u{FEFF}');
    let formula = Formula::parse(formula, &locale)?;
    let raw = std::fs::read(source)?;
    let db = Database::open(&raw)?;
    let now = nsf_writer::edit::now()?;
    let settings = Settings {
        locale,
        now,
        user_name: user.clone().unwrap_or_default(),
    };
    let updated = update_documents(&db, &formula, &settings, user.as_deref(), now)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&updated.bytes)?;
    println!(
        "{} document(s) selected, {} changed: {output}",
        updated.selected,
        updated.changed.len()
    );
    Ok(())
}

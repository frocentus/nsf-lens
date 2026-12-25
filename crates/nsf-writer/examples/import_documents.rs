//! Creates and changes many documents from a JSON file, in a copy of a database.
//!
//! `import_documents [new=add] [by=<user name>] <source.nsf> <new.nsf> <documents.json>`
//! The file has the form that `nsf-lens export --plain` writes; see
//! `documents_from_json`. Documents with a universal ID (`@unid`) are changed, those
//! without are new. With `new=add` a document whose universal ID the database does not
//! have is created with it. With `by=` the documents record that this user changed
//! them, for example `by=CN=Jane Doe/O=Acme`.
//! The source is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{documents_from_json, import_documents, ImportState};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut user = None;
    let mut create_missing = false;
    let mut args = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.split_once('=') {
            Some(("by", name)) if args.is_empty() => user = Some(name.to_owned()),
            Some(("new", "add")) if args.is_empty() => create_missing = true,
            _ => args.push(arg),
        }
    }
    let [source, output, json] = &args[..] else {
        return Err(
            "usage: import_documents [new=add] [by=<user name>] <source> <new file> <documents.json>"
                .into(),
        );
    };
    let text = std::fs::read_to_string(json).map_err(|e| format!("{json}: {e}"))?;
    let documents = documents_from_json(&text)?;
    let raw = std::fs::read(source)?;
    let db = nsf_core::Database::open(&raw)?;
    let now = nsf_writer::edit::now()?;
    let imported = import_documents(&db, &documents, user.as_deref(), create_missing, now)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&imported.bytes)?;

    let count = |state| {
        let mut documents = imported.documents.iter();
        documents.by_ref().filter(|d| d.state == state).count()
    };
    println!(
        "{} document(s) created, {} changed, {} the same: {output}",
        count(ImportState::Created),
        count(ImportState::Changed),
        count(ImportState::Same)
    );
    let mut missing = std::collections::BTreeMap::new();
    for (input, document) in documents.iter().zip(&imported.documents) {
        for field in input.omitted.iter() {
            if document.state == ImportState::Created {
                *missing.entry(field.as_str()).or_insert(0) += 1;
            }
        }
    }
    for (field, count) in missing {
        match field {
            "@files" => println!("not in the file: attached files of {count} new document(s)"),
            _ => println!("not complete in the file: field '{field}' of {count} new document(s)"),
        }
    }
    Ok(())
}

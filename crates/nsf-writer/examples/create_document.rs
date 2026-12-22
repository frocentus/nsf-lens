//! Creates one document in a copy of a database.
//!
//! `create_document <source.nsf> <new.nsf> <field> <text|number|list> <value> ...`
//! The entries of a list are separated by `|`. The source is only read and an
//! existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{create_document, FieldValue};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 5 || args.len() % 3 != 2 {
        return Err(
            "usage: create_document <source> <new file> <field> <text|number|list> <value> ..."
                .into(),
        );
    }
    let lists: Vec<Vec<&str>> = args[2..]
        .chunks(3)
        .map(|f| f[2].split('|').collect())
        .collect();
    let mut fields = Vec::new();
    for (field, list) in args[2..].chunks(3).zip(&lists) {
        let value = match field[1].as_str() {
            "text" => FieldValue::Text(&field[2]),
            "number" => FieldValue::Number(field[2].parse()?),
            "list" => FieldValue::TextList(list),
            other => return Err(format!("unknown type {other}").into()),
        };
        fields.push((field[0].as_str(), value));
    }
    let db = nsf_core::Database::open(&std::fs::read(&args[0])?)?;
    let created = create_document(&db, &fields, nsf_writer::edit::now()?)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[1])?;
    file.write_all(&created.image)?;
    println!(
        "created note {:X}, universal ID {}",
        created.note_id, created.universal_id
    );
    Ok(())
}

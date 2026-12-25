//! Creates one document in a copy of a database.
//!
//! `create_document [--response-to <note-id-hex>] [by=<user name>] <source.nsf> <new.nsf> <field> <type> <value> ...`
//! With `--response-to` it is a response to that document.
//! With `by=` the document names this user as its author, for example
//! `by=CN=Jane Doe/O=Acme`.
//! The entries of a list are separated by `|`. Types and dates
//! are those of `set_field`. The source is only read and an
//! existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{
    create_document, create_response, record_author, FieldValue, NameKind, TimeEntry, Timedate,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut parent = None;
    if args.len() > 2 && args[0] == "--response-to" {
        parent = Some(u32::from_str_radix(args[1].trim_start_matches("0x"), 16)?);
        args.drain(..2);
    }
    let user = args.first().and_then(|a| a.strip_prefix("by="));
    let user = user.map(String::from);
    if user.is_some() {
        args.remove(0);
    }
    if args.len() < 5 || args.len() % 3 != 2 {
        return Err("usage: create_document [--response-to <note id>] [by=<user name>] <source> <new file> <field> <type> <value> ...".into());
    }
    let lists: Vec<Vec<&str>> = args[2..]
        .chunks(3)
        .map(|f| f[2].split('|').collect())
        .collect();
    let dates: Vec<Option<Vec<_>>> = lists
        .iter()
        .map(|list| list.iter().map(|v| TimeEntry::from_iso8601(v)).collect())
        .collect();
    let numbers: Vec<Result<Vec<f64>, _>> = lists
        .iter()
        .map(|list| list.iter().map(|v| v.parse()).collect())
        .collect();
    let no_date = "expected a date such as 2024-07-15 or 2024-07-15T14:30:05+02:00";
    let files = args[2..]
        .chunks(3)
        .map(|f| match f[1].as_str() {
            "richtextfile" => std::fs::read_to_string(&f[2]),
            _ => Ok(f[2].clone()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let runs: Vec<_> = files.iter().map(|t| [t.as_str().into()]).collect();
    let mut fields = Vec::new();
    let values = args[2..].chunks(3).zip(&lists).zip(&dates);
    for (((field, list), dates), (runs, numbers)) in values.zip(runs.iter().zip(&numbers)) {
        let value = match field[1].as_str() {
            "text" => FieldValue::Text(&field[2]),
            "number" => FieldValue::Number(field[2].parse()?),
            "list" => FieldValue::TextList(list),
            "numbers" => FieldValue::NumberList(numbers.as_ref().map_err(|e| e.clone())?),
            "names" => FieldValue::Names(NameKind::Names, list),
            "readers" => FieldValue::Names(NameKind::Readers, list),
            "authors" => FieldValue::Names(NameKind::Authors, list),
            "date" => FieldValue::Time(Timedate::from_iso8601(&field[2]).ok_or(no_date)?),
            "longtext" => FieldValue::LongText(&field[2]),
            "richtext" | "richtextfile" => FieldValue::RichText(runs),
            "dates" => FieldValue::TimeList(dates.as_ref().ok_or(no_date)?),
            other => return Err(format!("unknown type {other}").into()),
        };
        fields.push((field[0].as_str(), value));
    }
    let db = nsf_core::Database::open(&std::fs::read(&args[0])?)?;
    let now = nsf_writer::edit::now()?;
    let mut created = match parent {
        Some(parent) => create_response(&db, parent, &fields, now)?,
        None => create_document(&db, &fields, now)?,
    };
    if let Some(user) = user {
        let new = nsf_core::Database::open(&created.image)?;
        created.image = record_author(&new, created.note_id, &user, None)?;
    }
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

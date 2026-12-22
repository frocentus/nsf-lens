//! Changes one field in a copy of a database; the length may differ.
//!
//! `set_field [--add] <source.nsf> <new.nsf> <note-id-hex> <field> <text|number|list|date|dates> <value>...`
//! With `--add` the note gets a new field instead, whose name may be new as well.
//! Dates are written as `2024-07-15`, `14:30` or `2024-07-15T14:30:05+02:00`, ranges
//! in `dates` with a `/` between start and end.
//! The source is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{add_field, set_field, FieldValue, TimeEntry, Timedate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let add = args.first().is_some_and(|a| a == "--add");
    if add {
        args.remove(0);
    }
    let [source, output, note, field, kind, values @ ..] = &args[..] else {
        return Err(
            "usage: set_field [--add] <source> <new file> <note id> <field> <text|number|list|date|dates> <value>..."
                .into(),
        );
    };
    let note = u32::from_str_radix(note.trim_start_matches("0x"), 16)?;
    let list: Vec<&str> = values.iter().map(String::as_str).collect();
    let dates: Option<Vec<_>> = list.iter().map(|v| TimeEntry::from_iso8601(v)).collect();
    let no_date = "expected a date such as 2024-07-15 or 2024-07-15T14:30:05+02:00";
    let value = match (kind.as_str(), &list[..]) {
        ("text", [v]) => FieldValue::Text(v),
        ("number", [v]) => FieldValue::Number(v.parse()?),
        ("list", _) => FieldValue::TextList(&list),
        ("date", [v]) => FieldValue::Time(Timedate::from_iso8601(v).ok_or(no_date)?),
        ("dates", _) => FieldValue::TimeList(dates.as_ref().ok_or(no_date)?),
        _ => return Err("unknown type or wrong number of values".into()),
    };
    let raw = std::fs::read(source)?;
    let db = nsf_core::Database::open(&raw)?;
    let now = nsf_writer::edit::now()?;
    let change = if add { add_field } else { set_field };
    let edited = change(&db, note, field, value, Some(now))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&edited)?;
    println!("wrote {} bytes to {output}", edited.len());
    Ok(())
}

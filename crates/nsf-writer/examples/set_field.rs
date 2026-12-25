//! Changes one field in a copy of a database; the length may differ.
//!
//! `set_field [--add] [by=<user name>] <source.nsf> <new.nsf> <note-id-hex> <field> <type> <value>...`
//! With `by=` the document records that this user changed it, for example
//! `by=CN=Jane Doe/O=Acme`.
//! With `--add` the note gets a new field instead, whose name may be new as well.
//! Types: `text`, `number`, `list`, `numbers`, `date`, `dates`, `names`, `readers`,
//! `authors`, `longtext` (stored outside the
//! note record), `richtext` and `richtextfile` (rich text from a UTF-8 text file).
//! Dates are written as `2024-07-15`, `14:30` or `2024-07-15T14:30:05+02:00`, ranges
//! in `dates` with a `/` between start and end.
//! The source is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{add_field, record_author, set_field, FieldValue, NameKind, TimeEntry, Timedate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let add = args.first().is_some_and(|a| a == "--add");
    if add {
        args.remove(0);
    }
    let user = args.first().and_then(|a| a.strip_prefix("by="));
    let user = user.map(String::from);
    if user.is_some() {
        args.remove(0);
    }
    let [source, output, note, field, kind, values @ ..] = &args[..] else {
        return Err(
            "usage: set_field [--add] [by=<user name>] <source> <new file> <note id> <field> <type> <value>..."
                .into(),
        );
    };
    let note = u32::from_str_radix(note.trim_start_matches("0x"), 16)?;
    let list: Vec<&str> = values.iter().map(String::as_str).collect();
    let dates: Option<Vec<_>> = list.iter().map(|v| TimeEntry::from_iso8601(v)).collect();
    let numbers: Result<Vec<f64>, _> = list.iter().map(|v| v.parse()).collect();
    let no_date = "expected a date such as 2024-07-15 or 2024-07-15T14:30:05+02:00";
    let file = match (kind.as_str(), &list[..]) {
        ("richtextfile", [path]) => std::fs::read_to_string(path)?,
        _ => String::new(),
    };
    let runs = [list.first().copied().unwrap_or_default().into()];
    let file_runs = [file.as_str().into()];
    let value = match (kind.as_str(), &list[..]) {
        ("text", [v]) => FieldValue::Text(v),
        ("number", [v]) => FieldValue::Number(v.parse()?),
        ("list", _) => FieldValue::TextList(&list),
        ("numbers", _) => FieldValue::NumberList(numbers.as_ref().map_err(|e| e.clone())?),
        ("names", _) => FieldValue::Names(NameKind::Names, &list),
        ("readers", _) => FieldValue::Names(NameKind::Readers, &list),
        ("authors", _) => FieldValue::Names(NameKind::Authors, &list),
        ("date", [v]) => FieldValue::Time(Timedate::from_iso8601(v).ok_or(no_date)?),
        ("longtext", [v]) => FieldValue::LongText(v),
        ("richtext", [_]) => FieldValue::RichText(&runs),
        ("richtextfile", [_]) => FieldValue::RichText(&file_runs),
        ("dates", _) => FieldValue::TimeList(dates.as_ref().ok_or(no_date)?),
        _ => return Err("unknown type or wrong number of values".into()),
    };
    let raw = std::fs::read(source)?;
    let db = nsf_core::Database::open(&raw)?;
    let now = nsf_writer::edit::now()?;
    let change = if add { add_field } else { set_field };
    let mut edited = change(&db, note, field, value, Some(now))?;
    if let Some(user) = user {
        let changed = nsf_core::Database::open(&edited)?;
        edited = record_author(&changed, note, &user, Some(&db))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&edited)?;
    println!("wrote {} bytes to {output}", edited.len());
    Ok(())
}

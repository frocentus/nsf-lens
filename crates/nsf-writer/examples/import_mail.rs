//! Imports mails (`.eml` files) as documents into a copy of a database.
//!
//! `import_mail <source.nsf> <new.nsf> <mail or folder> [<field>=<text>]...`
//!
//! Of a folder, all `.eml` files are imported in the order of their names. The
//! form is `Memo` unless `Form=<name>` is given. The source is only read and an
//! existing output file is never overwritten.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use nsf_writer::{import_mail, FieldValue};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, mails, fields @ ..] = &args[..] else {
        return Err(
            "usage: import_mail <source> <new file> <mail or folder> [<field>=<text>]".into(),
        );
    };
    let mut values = Vec::new();
    for field in fields {
        let (name, text) = field
            .split_once('=')
            .ok_or("a field looks like name=text")?;
        values.push((name, FieldValue::Text(text)));
    }
    if !values
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("Form"))
    {
        values.push(("Form", FieldValue::Text("Memo")));
    }

    let mut paths: Vec<PathBuf> = vec![mails.into()];
    if Path::new(mails).is_dir() {
        let files = std::fs::read_dir(mails)?.collect::<Result<Vec<_>, _>>()?;
        let is_mail = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("eml"));
        paths = files.iter().map(|f| f.path()).filter(is_mail).collect();
        paths.sort();
    }

    let mut image = std::fs::read(source)?;
    let mut count = 0;
    for path in &paths {
        let db = nsf_core::Database::open(&image)?;
        let mail = std::fs::read(path)?;
        let now = nsf_writer::edit::now()?;
        match import_mail(&db, &mail, &values, now) {
            Ok(created) => {
                println!("{:X} {}", created.note_id, path.display());
                image = created.image;
                count += 1;
            }
            Err(error) => eprintln!("{} is left out: {error}", path.display()),
        }
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&image)?;
    println!("imported {count} of {} mails into {output}", paths.len());
    match count == paths.len() {
        true => Ok(()),
        false => Err("some mails were left out".into()),
    }
}

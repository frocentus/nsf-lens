//! Writes text, links, pictures, tables and sections into a rich text field of a copy.
//!
//! `rich_text <source.nsf> <new.nsf> <note-id-hex> <field> <part>...`
//! Parts, which follow each other in the field:
//! - `text=...`: text; a line break in it starts a new paragraph.
//! - `color=<RRGGBB>|<text>`: text in a color.
//! - `section=<title>|<text>`: a section that is closed at first.
//! - `url=<address>|<text>`: link to an address.
//! - `doc=<note-id-hex>|<text>`: link to a document of the same database.
//! - `picture=<file>`: a GIF, JPEG or PNG file. `picture=<width>x<height>|<file>`
//!   shows it in this size, in pixels.
//! - `table=a|b;c|d`: a table; `;` separates rows and `|` cells.
//!
//! The field is replaced if the document has it, and added if not. The source is
//! only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_writer::{
    add_field, set_field, FieldValue, Link, LinkTarget, Picture, RichTextPart, Section, Table,
    TextRun, TextStyle,
};

/// A part with everything that has to be read or looked up for it.
enum Part {
    Text(String),
    Color([u8; 3], String),
    Section(String, [RichTextPart<'static>; 1]),
    Url(String, String),
    Document(String, String),
    Picture(Vec<u8>, Option<(u16, u16)>),
    Table(Vec<Vec<Vec<RichTextPart<'static>>>>),
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, note, field, parts @ ..] = &args[..] else {
        return Err("usage: rich_text <source> <new file> <note id> <field> <part>...".into());
    };
    let id = |text: &str| u32::from_str_radix(text.trim_start_matches("0x"), 16);
    let raw = std::fs::read(source)?;
    let db = nsf_core::Database::open(&raw)?;
    let notes = db.enumerate_notes()?.notes;
    let database = db.header().database_id.notes_hex_id();

    let mut read = Vec::new();
    for part in parts {
        let (kind, value) = part.split_once('=').ok_or("a part looks like text=...")?;
        let pair = value.split_once('|');
        read.push(match (kind, pair) {
            ("text", _) => Part::Text(value.to_owned()),
            ("color", Some((color, text))) if color.len() == 6 => {
                let [_, rgb @ ..] = u32::from_str_radix(color, 16)?.to_be_bytes();
                Part::Color(rgb, text.to_owned())
            }
            ("section", Some((title, text))) => {
                // The program ends right after using the text.
                let text: &'static str = Box::leak(text.to_owned().into_boxed_str());
                Part::Section(title.to_owned(), [text.into()])
            }
            ("url", Some((url, text))) => Part::Url(url.to_owned(), text.to_owned()),
            ("doc", Some((target, text))) => {
                let target = id(target)?;
                let found = notes.iter().find(|n| n.rrv_identifier == target);
                let unid = found.ok_or("no such document")?.header.unid_hex();
                Part::Document(unid, text.to_owned())
            }
            ("picture", Some((size, path))) => {
                let (width, height) = size.split_once('x').ok_or("a size looks like 80x60")?;
                Part::Picture(
                    std::fs::read(path)?,
                    Some((width.parse()?, height.parse()?)),
                )
            }
            ("picture", None) => Part::Picture(std::fs::read(value)?, None),
            ("table", _) => {
                // The program ends right after using the texts.
                let value: &'static str = Box::leak(value.to_owned().into_boxed_str());
                let cells = |row: &'static str| row.split('|').map(|c| vec![c.into()]).collect();
                Part::Table(value.split(';').map(cells).collect())
            }
            _ => return Err(format!("unknown part {part}").into()),
        });
    }
    // Tables are slices of slices, which need an owner on each level.
    let rows: Vec<Vec<Vec<&[RichTextPart]>>> = read
        .iter()
        .map(|part| match part {
            Part::Table(rows) => rows
                .iter()
                .map(|row| row.iter().map(Vec::as_slice).collect())
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    let rows: Vec<Vec<&[&[RichTextPart]]>> = rows
        .iter()
        .map(|table| table.iter().map(Vec::as_slice).collect())
        .collect();
    let parts: Vec<RichTextPart> = read
        .iter()
        .zip(&rows)
        .map(|(part, rows)| match part {
            Part::Text(text) => text.as_str().into(),
            Part::Color(color, text) => RichTextPart::Text(TextRun {
                text,
                style: TextStyle {
                    color: Some(*color),
                    ..TextStyle::default()
                },
            }),
            Part::Section(title, parts) => RichTextPart::Section(Section {
                title: title.as_str().into(),
                color: None,
                expanded: false,
                parts,
            }),
            Part::Url(url, text) => RichTextPart::Link(Link {
                target: LinkTarget::Url(url),
                text,
            }),
            Part::Document(document, text) => RichTextPart::Link(Link {
                target: LinkTarget::Document {
                    database: &database,
                    view: None,
                    document,
                },
                text,
            }),
            Part::Picture(data, size) => RichTextPart::Picture(Picture {
                data,
                size: *size,
                description: "",
            }),
            Part::Table(_) => RichTextPart::Table(Table {
                rows,
                ..Table::default()
            }),
        })
        .collect();

    let note = id(note)?;
    let found = notes.iter().find(|n| n.rrv_identifier == note);
    let names = db.bucket_descriptor_block()?.ok_or("no field names")?;
    let has = found.is_some_and(|n| {
        let items = db.note_items(n);
        items.iter().any(|i| names.name(i.name_id) == Some(field))
    });
    let change = if has { set_field } else { add_field };
    let now = nsf_writer::edit::now()?;
    let edited = change(&db, note, field, FieldValue::RichText(&parts), Some(now))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&edited)?;
    println!("wrote {} bytes to {output}", edited.len());
    Ok(())
}

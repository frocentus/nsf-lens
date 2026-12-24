//! Writes a MIME message, like that of a mail, into a field of a copy.
//!
//! `mime_message <source.nsf> <new.nsf> <note-id-hex> <field> <part>...`
//! Parts:
//! - `text=<text>` or `textfile=<file>`: the message as text.
//! - `html=<HTML>` or `htmlfile=<file>`: the message as HTML.
//! - `image=<content id>|<file>`: a GIF, JPEG or PNG picture that the HTML shows
//!   with `<img src="cid:<content id>">`.
//! - `file=<file>`: an attached file.
//!
//! The field is replaced if the document has it, and added if not. The source is
//! only read and an existing output file is never overwritten.

use std::io::Write as _;
use std::path::Path;

use nsf_writer::{add_field, set_field, FieldValue, MimeImage, MimeMessage, NewFile};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, note, field, parts @ ..] = &args[..] else {
        return Err("usage: mime_message <source> <new file> <note id> <field> <part>...".into());
    };
    let note = u32::from_str_radix(note.trim_start_matches("0x"), 16)?;
    let raw = std::fs::read(source)?;
    let db = nsf_core::Database::open(&raw)?;

    let (mut text, mut html) = (None, None);
    let (mut pictures, mut contents) = (Vec::new(), Vec::new());
    for part in parts {
        let (kind, value) = part.split_once('=').ok_or("a part looks like text=...")?;
        match kind {
            "text" => text = Some(value.to_owned()),
            "textfile" => text = Some(std::fs::read_to_string(value)?),
            "html" => html = Some(value.to_owned()),
            "htmlfile" => html = Some(std::fs::read_to_string(value)?),
            "image" => {
                let (id, path) = value.split_once('|').ok_or("image=<content id>|<file>")?;
                pictures.push((id, std::fs::read(path)?));
            }
            "file" => {
                let path = Path::new(value);
                let name = path.file_name().and_then(|n| n.to_str());
                let info = std::fs::metadata(path)?;
                let modified = nsf_writer::edit::time_of(info.modified()?)?;
                let created = info.created().map(nsf_writer::edit::time_of);
                contents.push((
                    name.ok_or("the file has no usable name")?,
                    std::fs::read(path)?,
                    created.unwrap_or(Ok(modified))?,
                    modified,
                ));
            }
            _ => return Err(format!("unknown part {part}").into()),
        }
    }

    let images: Vec<_> = pictures
        .iter()
        .map(|(content_id, data)| MimeImage { content_id, data })
        .collect();
    let files: Vec<_> = contents
        .iter()
        .map(|(name, data, created, modified)| NewFile {
            name,
            data,
            created: *created,
            modified: *modified,
        })
        .collect();
    let message = MimeMessage {
        text: text.as_deref(),
        html: html.as_deref(),
        images: &images,
        files: &files,
    };

    let found = db.enumerate_notes()?.notes;
    let found = found.iter().find(|n| n.rrv_identifier == note);
    let names = db.bucket_descriptor_block()?.ok_or("no field names")?;
    let has = found.is_some_and(|n| {
        let items = db.note_items(n);
        items.iter().any(|i| names.name(i.name_id) == Some(field))
    });
    let change = if has { set_field } else { add_field };
    let now = nsf_writer::edit::now()?;
    let edited = change(&db, note, field, FieldValue::Mime(&message), Some(now))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&edited)?;
    println!("wrote {} bytes to {output}", edited.len());
    Ok(())
}

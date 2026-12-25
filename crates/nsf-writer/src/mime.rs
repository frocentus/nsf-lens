//! MIME messages as the value of a field, like those of mails from the
//! Internet: text, HTML with pictures, and attached files.
//!
//! Each header of a container, each part and each end is an item of its own.
//! Files and long parts are attached files, and their item has only the name.

use std::fmt::Write as _;

use nsf_core::{FieldKind, NoteClass, Result, Timedate};

use crate::attach::{encode_file_name, file_descriptor, store_object, NewFile};
use crate::edit::{put_u16, refuse, with_zone, Encoded, Image};
use crate::record::{same_name, Record};
use crate::richtext::{picture_name, MAX_ITEMS};

const PART_HEADER: usize = 20;
const HAS_BOUNDARY: u32 = 1;
const HAS_HEADERS: u32 = 2;
/// Notes always sets both if the contents are in a file.
pub(crate) const IN_FILE: u32 = 4 | 8;
pub(crate) const PROLOG: u8 = 1;
pub(crate) const BODY: u8 = 2;
pub(crate) const EPILOG: u8 = 3;

/// From this size on, Notes keeps a part with its headers in a file.
pub(crate) const MAX_PART: usize = 40_960;
/// Where a file comes from, if it is not one that a user has attached.
pub(crate) const HOST_STREAM: usize = 0x0900;
const DESCRIPTOR_HOST: usize = 8;
const DESCRIPTOR_FLAGS: usize = 14;
/// The file belongs to the contents of the document.
pub(crate) const FILE_IN_DOCUMENT: usize = 2;
/// Longest line of encoded text.
const LINE: usize = 76;
const MAX_CONTENT_ID: usize = 200;

/// A message as in mails from the Internet.
///
/// It needs a text or HTML. With both, programs show the one that they can
/// show best, usually the HTML.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MimeMessage<'a> {
    pub text: Option<&'a str>,
    pub html: Option<&'a str>,
    /// Pictures in the HTML.
    pub images: &'a [MimeImage<'a>],
    /// Files of different names, which the document does not have yet.
    pub files: &'a [NewFile<'a>],
}

/// A picture that the HTML shows with `<img src="cid:...">`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MimeImage<'a> {
    /// What follows `cid:` in the HTML, for example `logo@example`: letters,
    /// digits and `.`, `_`, `-`, `+`, `@`.
    pub content_id: &'a str,
    /// The contents of a GIF, JPEG or PNG file.
    pub data: &'a [u8],
}

/// A file with the contents of a part.
pub(crate) struct PartFile {
    /// As it is stored.
    pub(crate) name: Vec<u8>,
    pub(crate) data: Vec<u8>,
    pub(crate) host: usize,
    pub(crate) flags: usize,
    /// Creation and last change, if known.
    pub(crate) times: Option<(Timedate, Timedate)>,
}

/// A part of the message, or a container with parts.
enum Node {
    Container(&'static str, Vec<Node>),
    Part {
        /// After the transfer encoding and without an empty line at the end.
        headers: String,
        contents: Contents,
    },
}

enum Contents {
    /// UTF-8 with the line ends of mails, and the name if it becomes a file.
    Text(String, String),
    /// Also with a name.
    Image(Vec<u8>, String),
    File(PartFile),
}

pub(crate) fn encode_mime(field: &str, message: &MimeMessage<'_>) -> Result<Encoded> {
    let root = structure(field, message)?;
    let texts = [message.text, message.html];
    // Encoded text never has `=_`, but a long one is not encoded.
    let mut number = 0;
    let mark = loop {
        let mark = format!("=_nsf-lens-{number}-");
        if !texts.iter().flatten().any(|t| t.contains(&mark)) {
            break mark;
        }
        number += 1;
    };
    let mut out = Parts {
        field,
        mark,
        containers: 0,
        items: Vec::new(),
        files: Vec::new(),
    };
    out.node(root, String::new())?;
    encoded(field, out.items, out.files)
}

/// The value of a field with these parts.
pub(crate) fn encoded(field: &str, items: Vec<Vec<u8>>, files: Vec<PartFile>) -> Result<Encoded> {
    if items.len() > MAX_ITEMS {
        return Err(refuse(field, "the message has too many parts"));
    }
    Ok(Encoded {
        flags: 0,
        kind: FieldKind::MimePart,
        summary: Some(false),
        values: items,
        files,
    })
}

fn structure(field: &str, message: &MimeMessage<'_>) -> Result<Node> {
    // Names that no attached file has.
    let is_free = |name: &String| {
        let same = |f: &NewFile<'_>| f.name.to_lowercase() == *name;
        !message.files.iter().any(same)
    };
    // Like in Notes.
    let unused = |ending| {
        let numbered = (2..).map(|n| format!("mime.{n:03}.{ending}"));
        let mut names = std::iter::once(format!("mime.{ending}")).chain(numbered);
        names.find(is_free).unwrap_or_default()
    };
    let text = |text: &str, kind: &str, ending| {
        if text.contains('\0') {
            return Err(refuse(field, "text contains a NUL character"));
        }
        let mut lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
        if lines.is_empty() {
            // Notes cannot show a message without anything in it.
            lines.push_str("\r\n");
        }
        Ok(Node::Part {
            headers: format!("Content-Type: text/{kind}; charset=UTF-8\r\n"),
            contents: Contents::Text(lines, unused(ending)),
        })
    };
    let plain = message.text.map(|t| text(t, "plain", "txt")).transpose()?;
    let mut html = message.html.map(|t| text(t, "html", "htm")).transpose()?;
    if !message.images.is_empty() {
        let (Some(source), Some(node)) = (message.html, html.take()) else {
            return Err(refuse(field, "pictures need HTML that shows them"));
        };
        let mut parts = vec![node];
        // Notes calls all pictures without a name `C.png`.
        let mut numbers = 1..;
        for (i, image) in message.images.iter().enumerate() {
            let earlier = &message.images[..i];
            if earlier.iter().any(|e| e.content_id == image.content_id) {
                return Err(refuse(field, "two pictures have the same content ID"));
            }
            let mut name = |ending: &str| {
                let mut names = numbers.by_ref().map(|n| format!("image{n:03}.{ending}"));
                names.find(is_free).unwrap_or_default()
            };
            parts.push(picture(field, image, source, &mut name)?);
        }
        html = Some(Node::Container("related", parts));
    }
    let body = match (plain, html) {
        (Some(plain), Some(html)) => Node::Container("alternative", vec![plain, html]),
        (Some(part), None) | (None, Some(part)) => part,
        (None, None) => return Err(refuse(field, "the message needs a text or HTML")),
    };
    if message.files.is_empty() {
        return Ok(body);
    }
    let files = message.files.iter().map(attachment);
    let parts = std::iter::once(Ok(body))
        .chain(files)
        .collect::<Result<_>>()?;
    Ok(Node::Container("mixed", parts))
}

fn picture(
    field: &str,
    image: &MimeImage<'_>,
    html: &str,
    name: &mut dyn FnMut(&str) -> String,
) -> Result<Node> {
    let id = image.content_id;
    let allowed = |c: char| c.is_ascii_alphanumeric() || "._-+@".contains(c);
    if id.is_empty() || id.len() > MAX_CONTENT_ID || !id.chars().all(allowed) {
        return Err(refuse(field, "this is not a valid content ID"));
    }
    // Programs show a picture that is not in the HTML like an attached file.
    let shown = html.match_indices("cid:").any(|(at, start)| {
        let rest = html[at + start.len()..].strip_prefix(id);
        rest.is_some_and(|r| !r.starts_with(allowed))
    });
    if !shown {
        return Err(refuse(field, format!("the HTML does not show cid:{id}")));
    }
    let Some(kind) = picture_name(image.data) else {
        return Err(refuse(field, "this is not a GIF, JPEG or PNG picture"));
    };
    let name = name(match kind {
        "image/jpeg" => "jpg",
        kind => kind.trim_start_matches("image/"),
    });
    Ok(Node::Part {
        headers: format!(
            "Content-Type: {kind}\r\n\
            Content-Disposition: inline; filename=\"{name}\"\r\n\
            Content-ID: <{id}>\r\n"
        ),
        contents: Contents::Image(image.data.to_vec(), name),
    })
}

fn attachment(file: &NewFile<'_>) -> Result<Node> {
    let name = encode_file_name(file.name)?;
    let mut headers = "Content-Type: application/octet-stream\r\n".to_owned();
    headers.push_str("Content-Disposition: attachment; filename");
    if file.name.is_ascii() {
        // Quotation marks and backslashes are not allowed in names.
        let _ = write!(headers, "=\"{}\"", file.name);
    } else {
        headers.push_str("*=UTF-8''");
        for byte in file.name.bytes() {
            match byte.is_ascii_alphanumeric() || b"._-".contains(&byte) {
                true => headers.push(byte.into()),
                false => drop(write!(headers, "%{byte:02X}")),
            }
        }
    }
    headers.push_str("\r\n");
    Ok(Node::Part {
        headers,
        contents: Contents::File(PartFile {
            name,
            data: file.data.to_vec(),
            host: 0,
            flags: FILE_IN_DOCUMENT,
            times: Some((file.created, file.modified)),
        }),
    })
}

/// Collects the items and files.
struct Parts<'a> {
    field: &'a str,
    /// Start of all boundaries.
    mark: String,
    containers: usize,
    items: Vec<Vec<u8>>,
    files: Vec<PartFile>,
}

impl Parts<'_> {
    /// `line` is the boundary line before the part.
    fn node(&mut self, node: Node, line: String) -> Result<()> {
        match node {
            Node::Container(kind, parts) => {
                self.containers += 1;
                let boundary = format!("{}{}", self.mark, self.containers);
                let headers =
                    format!("Content-Type: multipart/{kind}; boundary=\"{boundary}\"\r\n\r\n");
                self.item(PROLOG, 0, &line, &headers, &[])?;
                for (i, part) in parts.into_iter().enumerate() {
                    // The end of the line before belongs to the boundary.
                    let start = if i == 0 { "" } else { "\r\n" };
                    self.node(part, format!("{start}--{boundary}\r\n"))?;
                }
                // Here, Notes does not count the line end as part of the boundary.
                self.item(EPILOG, 0, &format!("\r\n--{boundary}--"), "", b"\r\n")
            }
            Node::Part { headers, contents } => self.part(&line, &headers, contents),
        }
    }

    fn part(&mut self, line: &str, headers: &str, contents: Contents) -> Result<()> {
        let encoded = |encoding| format!("Content-Transfer-Encoding: {encoding}\r\n{headers}\r\n");
        let (outside, data, name) = match contents {
            Contents::File(file) => {
                let name = file.name.clone();
                self.add_file(file)?;
                return self.item(BODY, IN_FILE, line, &encoded("binary"), &name);
            }
            Contents::Text(text, name) => {
                let inside = quoted_printable(&text);
                let headers = encoded("quoted-printable");
                if line.len() + headers.len() + inside.len() < MAX_PART {
                    return self.item(BODY, 0, line, &headers, inside.as_bytes());
                }
                (encoded("8bit"), text.into_bytes(), name.into_bytes())
            }
            Contents::Image(data, name) => {
                let headers = encoded("binary");
                if line.len() + headers.len() + data.len() < MAX_PART {
                    return self.item(BODY, 0, line, &headers, &data);
                }
                (headers, data, name.into_bytes())
            }
        };
        self.add_file(PartFile {
            name: name.clone(),
            data,
            host: HOST_STREAM,
            flags: FILE_IN_DOCUMENT,
            times: None,
        })?;
        self.item(BODY, IN_FILE, line, &outside, &name)
    }

    fn add_file(&mut self, file: PartFile) -> Result<()> {
        if self.files.iter().any(|f| same_name(&f.name, &file.name)) {
            return Err(refuse(self.field, "two files have the same name"));
        }
        self.files.push(file);
        Ok(())
    }

    fn item(&mut self, kind: u8, flags: u32, line: &str, headers: &str, data: &[u8]) -> Result<()> {
        let item = part_item(kind, flags, line.as_bytes(), headers.as_bytes(), data)?;
        self.items.push(item);
        Ok(())
    }
}

/// The value of an item: a line with the boundary, headers with an empty line
/// at the end, and data.
pub(crate) fn part_item(
    kind: u8,
    flags: u32,
    line: &[u8],
    headers: &[u8],
    data: &[u8],
) -> Result<Vec<u8>> {
    let flag = |text: &[u8], flag| if text.is_empty() { 0 } else { flag };
    let flags = flags | flag(line, HAS_BOUNDARY) | flag(headers, HAS_HEADERS);
    let mut item = vec![0; PART_HEADER];
    item[0] = 2; // version
    item[2..6].copy_from_slice(&flags.to_le_bytes());
    item[6] = kind;
    let size = line.len() + headers.len() + data.len();
    put_u16(&mut item, 8, size, "MIME part")?;
    put_u16(&mut item, 10, line.len(), "MIME boundary")?;
    put_u16(&mut item, 12, headers.len(), "MIME headers")?;
    for bytes in [line, headers, data] {
        item.extend_from_slice(bytes);
    }
    Ok(item)
}

/// `text` has the line ends of mails.
fn quoted_printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for (i, line) in text.split("\r\n").enumerate() {
        if i > 0 {
            out.push_str("\r\n");
        }
        let mut width = 0;
        let last = line.len().saturating_sub(1);
        for (at, byte) in line.bytes().enumerate() {
            // Spaces at the end of a line can get lost on the way.
            let plain = match byte {
                b'=' => false,
                b' ' | b'\t' => at != last,
                _ => byte.is_ascii_graphic(),
            };
            let size = if plain { 1 } else { 3 };
            // One more for the `=` of a break.
            if width + size > LINE - 1 {
                out.push_str("=\r\n");
                width = 0;
            }
            width += size;
            match plain {
                true => out.push(byte.into()),
                false => drop(write!(out, "={byte:02X}")),
            }
        }
    }
    out
}

/// Attach the files of the parts, and mark the document as one with a message.
pub(crate) fn complete(
    image: &mut Image<'_>,
    record: &mut Record,
    files: Vec<PartFile>,
) -> Result<()> {
    attach_parts(image, record, files)?;
    for (field, value) in [("$NoteHasNativeMIME", "1"), ("MIME_Version", "1.0")] {
        if record.has(|name| name.eq_ignore_ascii_case(field)) {
            continue;
        }
        let (number, same_type) = image.all_name_numbers(&[(field, FieldKind::Text)])?[0];
        record.add_value(field, number, same_type, text_value(value))?;
    }
    Ok(())
}

pub(crate) fn text_value(text: &str) -> Encoded {
    Encoded {
        flags: 0,
        kind: FieldKind::Text,
        summary: None,
        values: vec![text.into()],
        files: Vec::new(),
    }
}

/// Attach the files of the parts.
pub(crate) fn attach_parts(
    image: &mut Image<'_>,
    record: &mut Record,
    files: Vec<PartFile>,
) -> Result<()> {
    for file in files {
        if record.file_names().iter().any(|n| same_name(n, &file.name)) {
            return Err(refuse("$FILE", "the document has a file of this name"));
        }
        let now = image.modified.map_or_else(crate::edit::now, Ok)?;
        let times = file.times.unwrap_or((now, now));
        let times = [times.0, times.1].map(|t| with_zone(image.db, t));
        let object = store_object(image, NoteClass::DOCUMENT, &file.data)?;
        let mut descriptor = file_descriptor(&file.name, file.data.len(), object, times)?;
        put_u16(&mut descriptor, DESCRIPTOR_HOST, file.host, "file")?;
        put_u16(&mut descriptor, DESCRIPTOR_FLAGS, file.flags, "file")?;
        // Notes ends the name with a zero byte only for files in rich text.
        descriptor.pop();
        let (number, _) = image.all_name_numbers(&[("$FILE", FieldKind::Object)])?[0];
        record.add_file(number, &descriptor)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::empty_seed_bytes;
    use crate::{add_field, create_document, delete_document, remove_file, set_field, FieldValue};
    use nsf_core::{Database, MimeEntity, MimeKind, ResolvedNote};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR\0\0\0\x01\0\0\0\x01";
    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn file<'a>(name: &'a str, data: &'a [u8]) -> NewFile<'a> {
        NewFile {
            name,
            data,
            created: TIME,
            modified: TIME,
        }
    }

    fn image<'a>(content_id: &'a str, data: &'a [u8]) -> MimeImage<'a> {
        MimeImage { content_id, data }
    }

    fn items(message: &MimeMessage<'_>) -> Vec<String> {
        let values = encode_mime("Body", message).unwrap().values;
        let show = |v: Vec<u8>| format!("{} {} {}", v[2], v[6], String::from_utf8_lossy(&v[20..]));
        values.into_iter().map(show).collect()
    }

    fn note(db: &Database, id: u32) -> ResolvedNote {
        let notes = db.enumerate_notes().unwrap().notes;
        *notes.iter().find(|n| n.rrv_identifier == id).unwrap()
    }

    fn create(message: &MimeMessage<'_>) -> (Vec<u8>, u32) {
        let db = Database::open(&empty_seed_bytes().unwrap()).unwrap();
        let fields = [
            ("Form", FieldValue::Text("Memo")),
            ("Body", FieldValue::Mime(message)),
        ];
        let new = create_document(&db, &fields, TIME).unwrap();
        (new.image, new.note_id)
    }

    /// Depth, type, name and contents of all parts.
    fn read(image: &[u8], id: u32) -> Vec<(usize, String, Option<String>, Vec<u8>)> {
        let db = Database::open(image).unwrap();
        let content = db.mime_content(&note(&db, id));
        assert_eq!(content.unreadable, []);
        let part = |e: MimeEntity| {
            let data = match e.kind {
                MimeKind::Body => db.read_mime_entity(&e).unwrap(),
                _ => Vec::new(),
            };
            (e.depth, e.content_type, e.file_name, data)
        };
        content.entities.into_iter().map(part).collect()
    }

    fn free_pages(image: &[u8]) -> u32 {
        let db = Database::open(image).unwrap();
        let map = db.allocation_map().unwrap().unwrap();
        map.as_bytes().iter().map(|b| b.count_ones()).sum()
    }

    #[test]
    fn parts_are_the_ones_notes_writes() {
        let text = MimeMessage {
            text: Some("Grüße\n"),
            ..MimeMessage::default()
        };
        let plain = "Content-Transfer-Encoding: quoted-printable\r\n\
            Content-Type: text/plain; charset=UTF-8\r\n\r\nGr=C3=BC=C3=9Fe\r\n";
        assert_eq!(items(&text), [format!("2 2 {plain}")]);
        let files = [file("a.bin", b"abc")];
        let mixed = MimeMessage {
            html: Some("<p>\n"),
            files: &files,
            ..text
        };
        let b = "=_nsf-lens-0-";
        assert_eq!(
            items(&mixed),
            [
                format!("2 1 Content-Type: multipart/mixed; boundary=\"{b}1\"\r\n\r\n"),
                format!(
                    "3 1 --{b}1\r\nContent-Type: multipart/alternative; boundary=\"{b}2\"\r\n\r\n"
                ),
                format!("3 2 --{b}2\r\n{plain}"),
                format!(
                    "3 2 \r\n--{b}2\r\nContent-Transfer-Encoding: quoted-printable\r\n\
                    Content-Type: text/html; charset=UTF-8\r\n\r\n<p>\r\n"
                ),
                format!("1 3 \r\n--{b}2--\r\n"),
                format!(
                    "15 2 \r\n--{b}1\r\nContent-Transfer-Encoding: binary\r\n\
                    Content-Type: application/octet-stream\r\n\
                    Content-Disposition: attachment; filename=\"a.bin\"\r\n\r\na.bin"
                ),
                format!("1 3 \r\n--{b}1--\r\n"),
            ]
        );
    }

    #[test]
    fn the_last_line_end_of_a_container_is_its_data() {
        let message = MimeMessage {
            text: Some("a"),
            html: Some("b"),
            ..MimeMessage::default()
        };
        let values = encode_mime("Body", &message).unwrap().values;
        // Size of everything, of the boundary line and of the headers.
        assert_eq!(values[3][8..14], [22, 0, 20, 0, 0, 0]);
    }

    #[test]
    fn long_lines_are_broken_and_no_space_is_last() {
        assert_eq!(
            quoted_printable("a = b \r\n\tx\t\r\n"),
            "a =3D b=20\r\n\tx=09\r\n"
        );
        let text = "ü".repeat(200) + &"x".repeat(300);
        let encoded = quoted_printable(&text);
        let mut whole = String::new();
        for line in encoded.split("\r\n") {
            assert!(line.len() <= LINE, "{}", line.len());
            whole.push_str(line.strip_suffix('=').unwrap_or(line));
        }
        assert_eq!(whole, "=C3=BC".repeat(200) + &"x".repeat(300));
    }

    #[test]
    fn messages_are_read_back() {
        let long = "Größer – € \n".repeat(6000);
        let big = [PNG, &[7; 50_000]].concat();
        let html = format!("<img src=\"cid:a@b\"><img src='cid:big'>{long}");
        let message = MimeMessage {
            text: Some(&long),
            html: Some(&html),
            images: &[image("a@b", PNG), image("big", &big)],
            files: &[file("Größe €.txt", b"x"), file("leer.bin", b"")],
        };
        let (new, id) = create(&message);
        let lines = |text: &str| text.replace('\n', "\r\n").into_bytes();
        let part = |depth, kind: &str, name: Option<&str>, data: &[u8]| {
            (depth, kind.to_owned(), name.map(String::from), data.into())
        };
        let binary = "application/octet-stream";
        let expected = [
            part(0, "multipart/mixed", None, b""),
            part(1, "multipart/alternative", None, b""),
            part(2, "text/plain", None, &lines(&long)),
            part(2, "multipart/related", None, b""),
            part(3, "text/html", None, &lines(&html)),
            part(3, "image/png", Some("image001.png"), PNG),
            part(3, "image/png", Some("image002.png"), &big),
            part(1, binary, Some("Größe €.txt"), b"x"),
            part(1, binary, Some("leer.bin"), b""),
        ];
        assert_eq!(read(&new, id), expected);
        let db = Database::open(&new).unwrap();
        let files = db.file_objects(&note(&db, id)).into_iter();
        let files: Vec<_> = files.map(|f| f.name).collect();
        let names = [
            "mime.txt",
            "mime.htm",
            "image002.png",
            "Größe €.txt",
            "leer.bin",
        ];
        assert_eq!(files, names);

        // A file is removed with its part.
        let less = remove_file(&db, id, "leer.bin", Some(TIME)).unwrap();
        assert_eq!(read(&less, id), expected[..8]);
    }

    #[test]
    fn the_size_decides_whether_a_part_gets_a_file() {
        const HEADERS: usize = 88;
        for (size, count) in [(MAX_PART - 1, 0), (MAX_PART, 1)] {
            // Ten bytes per line, as the line ends get longer.
            let (lines, rest) = ((size - HEADERS) / 10, (size - HEADERS) % 10);
            let text = "12345678\n".repeat(lines) + &"x".repeat(rest);
            let message = MimeMessage {
                text: Some(&text),
                ..MimeMessage::default()
            };
            let encoded = encode_mime("Body", &message).unwrap();
            assert_eq!(encoded.files.len(), count);
            if count == 0 {
                assert_eq!(encoded.values[0].len(), PART_HEADER + size);
            }
        }
    }

    #[test]
    fn names_of_attached_files_are_not_used_for_parts() {
        let long = "<img src=cid:a><img src=cid:b>\n".repeat(3000);
        let gif = b"GIF89a\x01\0\x01\0";
        let message = MimeMessage {
            html: Some(&long),
            images: &[image("a", PNG), image("b", gif)],
            files: &[file("Mime.htm", b"1"), file("Image001.png", b"2")],
            ..MimeMessage::default()
        };
        let (new, id) = create(&message);
        let names = read(&new, id).into_iter().filter_map(|part| part.2);
        let expected = ["image002.png", "image003.gif", "Mime.htm", "Image001.png"];
        assert_eq!(names.collect::<Vec<_>>(), expected);
        let db = Database::open(&new).unwrap();
        assert_eq!(db.file_objects(&note(&db, id))[0].name, "mime.002.htm");
    }

    #[test]
    fn a_message_is_replaced_with_its_files() {
        let long = "x\n".repeat(30_000);
        let files = [file("a.txt", b"a")];
        let old = MimeMessage {
            text: Some(&long),
            files: &files,
            ..MimeMessage::default()
        };
        let (first, id) = create(&old);
        let db = Database::open(&first).unwrap();
        let short = MimeMessage {
            text: Some("kurz"),
            ..MimeMessage::default()
        };
        let value = FieldValue::Mime(&short);
        let second = set_field(&db, id, "Body", value, Some(TIME)).unwrap();
        let expected = (0, "text/plain".to_owned(), None, b"kurz".to_vec());
        assert_eq!(read(&second, id), [expected]);
        assert!(free_pages(&second) > free_pages(&first));
        let db = Database::open(&second).unwrap();
        assert!(db.file_objects(&note(&db, id)).is_empty());
        // The same names can be used again.
        let third = set_field(&db, id, "Body", FieldValue::Mime(&old), Some(TIME)).unwrap();
        assert_eq!(read(&third, id), read(&first, id));
        let db = Database::open(&third).unwrap();
        let fourth = set_field(&db, id, "Body", FieldValue::Mime(&old), Some(TIME)).unwrap();
        assert_eq!(read(&fourth, id), read(&first, id));
        assert_eq!(free_pages(&fourth), free_pages(&third));

        // Another field cannot have files of the same names.
        assert!(add_field(&db, id, "Other", FieldValue::Mime(&old), None).is_err());
        let both = add_field(&db, id, "Other", value, None).unwrap();
        assert_eq!(read(&both, id).len(), 4);
        // A field keeps its type.
        for (field, value) in [("Form", value), ("Body", FieldValue::Text("x"))] {
            assert!(set_field(&db, id, field, value, None).is_err());
        }
        let deleted = delete_document(&db, id, TIME).unwrap();
        // As much is free as after a document without files.
        let (plain, id) = create(&short);
        let plain = delete_document(&Database::open(&plain).unwrap(), id, TIME).unwrap();
        assert_eq!(free_pages(&deleted), free_pages(&plain));
    }

    #[test]
    fn messages_that_programs_could_not_show_are_refused() {
        let ok = MimeMessage {
            html: Some("<img src=\"cid:a\">"),
            images: &[image("a", PNG)],
            ..MimeMessage::default()
        };
        assert!(encode_mime("Body", &ok).is_ok());
        let bad = [
            MimeMessage::default(),
            MimeMessage { html: None, ..ok },
            MimeMessage {
                html: Some("<img src=\"cid:ab\">"),
                ..ok
            },
            MimeMessage {
                html: None,
                text: Some("cid:a"),
                ..ok
            },
            MimeMessage {
                images: &[image("a", PNG), image("a", PNG)],
                ..ok
            },
            MimeMessage {
                images: &[image("a", b"x")],
                ..ok
            },
            MimeMessage {
                images: &[image("", PNG)],
                ..ok
            },
            MimeMessage {
                text: Some("\0"),
                ..ok
            },
            MimeMessage {
                files: &[file("a/b", b"")],
                ..ok
            },
            MimeMessage {
                files: &[file("a", b""), file("A", b"")],
                ..ok
            },
        ];
        for (i, message) in bad.iter().enumerate() {
            assert!(encode_mime("Body", message).is_err(), "{i}");
        }
        // The boundary must not be in the text.
        let text = MimeMessage {
            text: Some("=_nsf-lens-0-1"),
            html: Some("x"),
            ..MimeMessage::default()
        };
        assert!(items(&text)[0].contains("=_nsf-lens-1-1"));
    }
}

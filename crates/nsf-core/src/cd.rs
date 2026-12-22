//! Composite Data (CD): the records of a rich text item, their text, images and
//! file references.
//!
//! A record starts with a signature byte followed by `0xFF` and a `u16` length,
//! by `0x00` and a `u32` length, or by a `u8` length. The length includes this
//! header; records are padded to an even length. Large rich text is stored in
//! several items of the same name, each holding whole records.

use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};

const SIG_PARAGRAPH: u8 = 0x81;
const SIG_TEXT: u8 = 0x85;
const SIG_IMAGE_HEADER: u8 = 0x7D;
const SIG_IMAGE_SEGMENT: u8 = 0x7C;
const SIG_HOTSPOT_BEGIN: u8 = 0xA9;
const SIG_TABLE_BEGIN: u8 = 0xA3;
const SIG_TABLE_CELL: u8 = 0xA4;
const HOTSPOT_TYPE_FILE: u16 = 4;

/// One record of a rich text item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CdRecord<'a> {
    /// The signature word as Notes reports it: the length marker is kept, a
    /// byte length is replaced by zero.
    pub signature: u16,
    /// The record including its signature and length.
    pub bytes: &'a [u8],
    /// The part after signature and length.
    pub body: &'a [u8],
}

/// The records of one item.
#[derive(Debug, Clone, Default)]
pub struct CdWalk<'a> {
    pub records: Vec<CdRecord<'a>>,
    /// Bytes at the end that are not a valid record; 0 for an intact item.
    pub unread: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Image,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Attachment {
    pub name: String,
    pub kind: AttachmentKind,
    /// Does an image have the size and number of segments its header declares?
    pub complete: bool,
    /// Image bytes. Always empty for a file hotspot, which only names the file;
    /// see [`crate::Database::file_objects`] for its contents.
    #[serde(skip)]
    pub data: Vec<u8>,
}

/// One rich text field: all items of one name.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct RichText {
    pub item_name: String,
    pub text: String,
    pub record_count: usize,
    pub attachments: Vec<Attachment>,
    /// Bytes that are not valid records; the field is incomplete if not 0.
    pub unread_bytes: usize,
}

/// Split the value of a rich text item (without type word) into its records.
pub fn walk_cd(value: &[u8]) -> CdWalk<'_> {
    let mut records = Vec::new();
    let mut rest = value;
    while rest.len() >= 2 {
        let (header, total) = match rest[1] {
            0xFF if rest.len() >= 4 => (4, usize::from(u16_at(rest, 2))),
            0x00 if rest.len() >= 6 => (6, u32_at(rest, 2) as usize),
            0xFF | 0x00 => break,
            n => (2, usize::from(n)),
        };
        if total < header || total > rest.len() {
            break;
        }
        records.push(CdRecord {
            signature: match header {
                4 => u16_at(rest, 0),
                _ => u16::from(rest[0]),
            },
            bytes: &rest[..total],
            body: &rest[header..total],
        });
        rest = &rest[(total + total % 2).min(rest.len())..];
    }
    CdWalk {
        records,
        unread: rest.len(),
    }
}

/// Read the items of one rich text field, given in order without type words.
pub fn parse_rich_text(item_name: &str, values: &[&[u8]]) -> RichText {
    let mut out = RichText {
        item_name: item_name.into(),
        ..Default::default()
    };
    let mut image: Option<ImageRun> = None;
    // What the next paragraph is separated by; none before the first text.
    let mut separator = "\n";
    let mut table_begins = false;
    for value in values {
        let walk = walk_cd(value);
        out.unread_bytes += walk.unread;
        out.record_count += walk.records.len();
        for r in &walk.records {
            match r.signature as u8 {
                SIG_TEXT => {
                    let text = decode_lmbcs(r.body.get(4..).unwrap_or_default());
                    // NUL is a line break inside Notes text.
                    out.text.push_str(&text.replace('\0', "\n"));
                }
                SIG_PARAGRAPH => {
                    if !out.text.is_empty() {
                        out.text.push_str(separator);
                    }
                    separator = "\n";
                }
                SIG_TABLE_BEGIN => table_begins = true,
                SIG_TABLE_CELL => {
                    let column = r.body.get(1).copied().unwrap_or(0);
                    separator = match column {
                        // The paragraph that holds the table has begun a line.
                        0 if table_begins && out.text.ends_with('\n') => "",
                        0 => "\n",
                        _ => "\t",
                    };
                    table_begins = false;
                }
                SIG_IMAGE_HEADER => {
                    finish_image(&mut out, image.take());
                    image = r.body.get(..14).map(|b| ImageRun {
                        declared_type: u16_at(b, 0),
                        size: u32_at(b, 6) as usize,
                        segments: u32_at(b, 10) as usize,
                        segments_read: 0,
                        data: Vec::new(),
                    });
                }
                SIG_IMAGE_SEGMENT => {
                    if let (Some(run), Some(size)) = (image.as_mut(), r.body.get(..2)) {
                        let end = 4 + usize::from(u16_at(size, 0));
                        run.data.extend(r.body.get(4..end).unwrap_or_default());
                        run.segments_read += 1;
                    }
                }
                SIG_HOTSPOT_BEGIN => {
                    if let Some(name) = hotspot_file_name(r.body) {
                        out.attachments.push(Attachment {
                            name,
                            kind: AttachmentKind::File,
                            complete: true,
                            data: Vec::new(),
                        });
                    }
                }
                _ => {}
            }
        }
    }
    finish_image(&mut out, image);
    out
}

/// An image header and the segments read so far.
struct ImageRun {
    declared_type: u16,
    /// Declared size and number of segments; 0 if the header leaves them open.
    size: usize,
    segments: usize,
    segments_read: usize,
    data: Vec<u8>,
}

fn finish_image(out: &mut RichText, image: Option<ImageRun>) {
    // A header without data and size refers to an image resource.
    let Some(image) = image.filter(|i| i.size != 0 || !i.data.is_empty()) else {
        return;
    };
    let complete = (image.segments == 0 || image.segments == image.segments_read)
        && (image.size == 0 || image.size == image.data.len());
    let data = image.data;
    let images = out.attachments.iter();
    let number = 1 + images.filter(|a| a.kind == AttachmentKind::Image).count();
    out.attachments.push(Attachment {
        name: format!("image_{number}.{}", image_ext(image.declared_type, &data)),
        kind: AttachmentKind::Image,
        complete,
        data,
    });
}

fn hotspot_file_name(body: &[u8]) -> Option<String> {
    if body.len() < 8 || u16_at(body, 0) != HOTSPOT_TYPE_FILE {
        return None;
    }
    let len = usize::from(u16_at(body, 6));
    let data = body.get(8..8usize.checked_add(len)?)?;
    let unique = data.split(|&b| b == 0).next()?;
    (!unique.is_empty()).then(|| decode_lmbcs(unique))
}

fn image_ext(declared: u16, data: &[u8]) -> &'static str {
    const SIGS: &[(&[u8], &str)] = &[
        (&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A], "png"),
        (&[0xFF, 0xD8, 0xFF], "jpg"),
        (b"GIF87a", "gif"),
        (b"GIF89a", "gif"),
        (b"BM", "bmp"),
        (&[0x49, 0x49, 0x2A, 0x00], "tif"),
        (&[0x4D, 0x4D, 0x00, 0x2A], "tif"),
    ];
    for (sig, ext) in SIGS {
        if data.starts_with(sig) {
            return ext;
        }
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return "webp";
    }
    match declared {
        1 => "gif",
        2 => "jpg",
        3 => "bmp",
        4 => "png",
        _ => "img",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with `u16` length, padded to an even size.
    fn word(sig: u8, body: &[u8]) -> Vec<u8> {
        let mut v = vec![sig, 0xFF];
        v.extend(((body.len() + 4) as u16).to_le_bytes());
        v.extend(body);
        v.resize(v.len() + v.len() % 2, 0);
        v
    }

    /// A record with `u32` length, padded to an even size.
    fn long(sig: u8, body: &[u8]) -> Vec<u8> {
        let mut v = vec![sig, 0];
        v.extend(((body.len() + 6) as u32).to_le_bytes());
        v.extend(body);
        v.resize(v.len() + v.len() % 2, 0);
        v
    }

    fn text(t: &[u8]) -> Vec<u8> {
        word(SIG_TEXT, &[&[0; 4], t].concat())
    }

    fn paragraph() -> Vec<u8> {
        vec![SIG_PARAGRAPH, 2]
    }

    fn cell(row: u8, column: u8) -> Vec<u8> {
        vec![SIG_TABLE_CELL, 4, row, column]
    }

    fn image(size: u32, segments: u32, data: &[&[u8]]) -> Vec<u8> {
        let mut header = vec![1, 0, 9, 0, 9, 0];
        header.extend(size.to_le_bytes());
        header.extend(segments.to_le_bytes());
        header.extend([0; 8]);
        let mut v = long(SIG_IMAGE_HEADER, &header);
        for d in data {
            let n = (d.len() as u16).to_le_bytes();
            v.extend(long(SIG_IMAGE_SEGMENT, &[&n, &n, *d].concat()));
        }
        v
    }

    #[test]
    fn runs_of_a_paragraph_stay_together() {
        let first = [paragraph(), text(b"Fetter"), text(b" Text"), paragraph()].concat();
        let second = [text(b"zweite\0Zeile"), paragraph(), text(b"Ende")].concat();
        let field = parse_rich_text("Body", &[&first, &second]);
        assert_eq!(field.text, "Fetter Text\nzweite\nZeile\nEnde");
        assert_eq!((field.record_count, field.unread_bytes), (7, 0));
    }

    #[test]
    fn table_cells_are_separated_by_tabs_and_lines() {
        let mut v = [text(b"Tabelle"), paragraph(), vec![SIG_TABLE_BEGIN, 2]].concat();
        for (row, column, t) in [(0, 0, b"a"), (0, 1, b"b"), (1, 0, b"c"), (1, 1, b"d")] {
            v.extend([cell(row, column), paragraph(), text(t)].concat());
        }
        assert_eq!(parse_rich_text("Body", &[&v]).text, "Tabelle\na\tb\nc\td");
    }

    #[test]
    fn images_are_checked_against_their_header() {
        let check = |size, segments, data: &[&[u8]]| {
            let v = image(size, segments, data);
            let found = parse_rich_text("Body", &[&v]).attachments;
            found.first().map(|a| (a.data.clone(), a.complete))
        };
        assert_eq!(
            check(6, 2, &[b"GIF", b"89a"]),
            Some((b"GIF89a".to_vec(), true))
        );
        assert_eq!(check(0, 0, &[b"GIF89a"]), Some((b"GIF89a".to_vec(), true)));
        assert_eq!(check(6, 2, &[b"GIF"]), Some((b"GIF".to_vec(), false)));
        assert_eq!(check(6, 1, &[]), Some((Vec::new(), false)));
        // Only a reference to an image resource.
        assert_eq!(check(0, 0, &[]), None);
    }

    #[test]
    fn damaged_streams_are_reported() {
        let mut v = text(b"ok");
        v.extend([SIG_TEXT, 0xFF, 200, 0, 1]);
        let field = parse_rich_text("Body", &[&v]);
        assert_eq!((field.text.as_str(), field.unread_bytes), ("ok", 5));
        let mut state = 1u32;
        for _ in 0..20_000 {
            let mut v = [text(b"abc"), image(6, 2, &[b"GIF", b"89a"]), cell(0, 1)].concat();
            for _ in 0..3 {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let at = (state >> 8) as usize % v.len();
                v[at] = (state >> 24) as u8;
            }
            let _ = parse_rich_text("Body", &[&v]);
        }
    }
}

//! Composite Data (CD) stream: rich-text runs and embedded images.
//!
//! Records start at offset `0x44` in a modern non-summary object. Framing:
//! `[sig:u8][0xFF][u16 len]` (4), `[sig:u8][0x00][u32 len]` (6), or
//! `[sig:u8][len:u8]` (2). `len` includes the header; records are word padded.

use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};

pub const CD_STREAM_START: usize = 0x44;
const SIG_TEXT: u8 = 0x85;
const SIG_PARAGRAPH: u8 = 0x6D;
const SIG_IMAGE_HEADER: u8 = 0x7D;
const SIG_IMAGE_SEGMENT: u8 = 0x7C;
const SIG_HOTSPOT_BEGIN: u8 = 0xA9;
const HOTSPOT_TYPE_FILE: u16 = 4;

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct CdRecord<'a> {
    pub offset: u64,
    pub sig: u8,
    #[serde(skip)]
    pub body: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Image,
    File,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Attachment {
    pub name: String,
    pub kind: AttachmentKind,
    /// Image bytes. Always empty for a file hotspot, which only names the file;
    /// see [`crate::Database::file_objects`] for its contents.
    #[serde(skip)]
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct NoteContent {
    pub body_text: String,
    pub cd_record_count: usize,
    pub attachments: Vec<Attachment>,
}

impl NoteContent {
    pub fn is_empty(&self) -> bool {
        self.body_text.trim().is_empty() && self.attachments.is_empty()
    }
}

pub fn walk_cd(object: &[u8]) -> Vec<CdRecord<'_>> {
    walk_cd_from(object, CD_STREAM_START, 0)
}

fn walk_cd_from(object: &[u8], start: usize, base_file_offset: u64) -> Vec<CdRecord<'_>> {
    let mut out = Vec::new();
    let mut i = start;
    while i + 2 <= object.len() {
        let sig = object[i];
        let (header_len, total) = match object[i + 1] {
            0xFF => {
                if i + 4 > object.len() {
                    break;
                }
                (4usize, usize::from(u16_at(object, i + 2)))
            }
            0x00 => {
                if i + 6 > object.len() {
                    break;
                }
                (6usize, u32_at(object, i + 2) as usize)
            }
            n => (2usize, usize::from(n)),
        };
        if total < header_len || total > object.len() - i {
            break;
        }
        out.push(CdRecord {
            offset: base_file_offset + i as u64,
            sig,
            body: &object[i + header_len..i + total],
        });
        let advance = total + (total & 1);
        if advance == 0 {
            break;
        }
        i += advance;
    }
    out
}

/// Parse a modern non-summary object. Text is decoded from the LMBCS bytes of the
/// CDTEXT runs; control characters other than tab and line breaks are dropped.
pub fn parse_cd(object: &[u8], object_file_offset: u64) -> NoteContent {
    let records = walk_cd_from(object, CD_STREAM_START, object_file_offset);
    let mut content = NoteContent {
        cd_record_count: records.len(),
        ..Default::default()
    };

    for r in &records {
        if r.sig == SIG_TEXT {
            let text = r.body.get(4..).unwrap_or(&[]);
            content.body_text.extend(
                decode_lmbcs(text)
                    .chars()
                    .filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')),
            );
            content.body_text.push('\n');
        } else if r.sig == SIG_PARAGRAPH {
            content.body_text.push('\n');
        }
    }
    while content.body_text.ends_with('\n') {
        content.body_text.pop();
    }

    let mut image: Option<(u16, Vec<u8>)> = None;
    let mut image_no = 0usize;
    let mut file: Option<String> = None;
    let finish_image =
        |content: &mut NoteContent, image: &mut Option<(u16, Vec<u8>)>, image_no: &mut usize| {
            if let Some((ty, data)) = image.take() {
                if !data.is_empty() {
                    *image_no += 1;
                    content.attachments.push(Attachment {
                        name: format!("image_{image_no}.{}", image_ext(ty, &data)),
                        kind: AttachmentKind::Image,
                        data,
                    });
                }
            }
        };
    let finish_file = |content: &mut NoteContent, file: &mut Option<String>| {
        if let Some(name) = file.take() {
            content.attachments.push(Attachment {
                name,
                kind: AttachmentKind::File,
                data: Vec::new(),
            });
        }
    };
    for r in &records {
        match r.sig {
            SIG_IMAGE_HEADER => {
                finish_image(&mut content, &mut image, &mut image_no);
                finish_file(&mut content, &mut file);
                image = Some((
                    r.body.get(..2).map(|b| u16_at(b, 0)).unwrap_or(0),
                    Vec::new(),
                ));
            }
            SIG_IMAGE_SEGMENT => {
                if let Some((_, data)) = image.as_mut() {
                    if r.body.len() >= 4 {
                        let n = usize::from(u16_at(r.body, 0));
                        let end = 4usize.saturating_add(n).min(r.body.len());
                        data.extend_from_slice(&r.body[4..end]);
                    }
                }
            }
            SIG_HOTSPOT_BEGIN => {
                if let Some(name) = hotspot_file_name(r.body) {
                    finish_image(&mut content, &mut image, &mut image_no);
                    finish_file(&mut content, &mut file);
                    file = Some(name);
                }
            }
            _ => {}
        }
    }
    finish_image(&mut content, &mut image, &mut image_no);
    finish_file(&mut content, &mut file);
    content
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

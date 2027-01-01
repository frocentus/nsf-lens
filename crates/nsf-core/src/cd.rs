//! Composite Data (CD): the records of a rich text item, their text, images,
//! links and file references.
//!
//! A record starts with a signature byte followed by `0xFF` and a `u16` length,
//! by `0x00` and a `u32` length, or by a `u8` length. The length includes this
//! header; records are padded to an even length. Large rich text is stored in
//! several items of the same name, each holding whole records.

use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};
use crate::sections::begins_section;
use crate::Timedate;

const SIG_PARAGRAPH: u8 = 0x81;
const SIG_TEXT: u8 = 0x85;
const SIG_IMAGE_HEADER: u8 = 0x7D;
const SIG_IMAGE_SEGMENT: u8 = 0x7C;
const SIG_HOTSPOT_BEGIN: u8 = 0xA9;
const SIG_TABLE_BEGIN: u8 = 0xA3;
const SIG_TABLE_CELL: u8 = 0xA4;
const HOTSPOT_TYPE_FILE: u16 = 4;
/// Hotspots of all kinds but files and pop-ups, and their end.
const SIG_V4_HOTSPOT_BEGIN: u8 = 0xAD;
const SIG_V4_HOTSPOT_END: u8 = 0xAE;
const HOTSPOT_TYPE_LINK: u16 = 11;
/// The data is an address, unless it is a formula that computes one.
const HOTSPOT_ADDRESS: u32 = 0x1000;
const HOTSPOT_FORMULA: u32 = 0x0004_0010;
/// Link to a note by its number in the field `$Links`, or with its IDs.
const SIG_LINK_NUMBER: u16 = 0xFF91;
const SIG_LINK_IDS: u16 = 0xFF92;
/// In front of a hotspot: its target once more. Notes prefers this one if they
/// differ. Other records can be between the two.
const SIG_HREF: u16 = 0xFFF6;
const SIG_TARGET: u16 = 0xFFF2;
const SIG_V5_HOTSPOT_BEGIN: u16 = 0xFF7E;
const HREF_HEADER_LEN: usize = 22;
/// Replica ID and the universal IDs of view and document.
const LINK_IDS_LEN: usize = 40;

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

/// Something that can have several paragraphs. The header area of a form is none of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    Table,
    NestedTable,
    /// A hotspot, a link, a subform and so on.
    Hotspot,
    Section,
    Html,
    Layout,
}

impl Container {
    fn begun_by(record: &CdRecord<'_>) -> Option<Self> {
        Some(match record.signature {
            0xA3 => Self::Table,
            0xCF => Self::NestedTable,
            _ if begins_section(record.signature, record.body) => Self::Section,
            0xFFA9 | 0xFFAD | 0xFF7E => Self::Hotspot,
            0xFFCC => Self::Html,
            0xB7 => Self::Layout,
            _ => return None,
        })
    }

    /// Whether a record with this signature ends it.
    fn is_ended_by(self, signature: u16) -> bool {
        match self {
            Self::Table => signature == 0xA5,
            Self::NestedTable => signature == 0xD1,
            Self::Hotspot => [0xAA, 0xAE, 0x7F].contains(&signature),
            Self::Section => signature == 0xAE,
            Self::Html => signature == 0xFFCD,
            Self::Layout => signature == 0xB9,
        }
    }
}

/// Tells whether a record of rich text is in a table, section or hotspot.
#[derive(Debug, Clone, Default)]
pub struct CdNesting {
    /// Those that are open, the innermost one last.
    begun: Vec<Container>,
    has_problem: bool,
    /// Whether one ended in another one that is still open.
    is_mixed: bool,
    /// Whether only the first records of a link were there until now.
    is_new_link: bool,
}

impl CdNesting {
    /// Goes on to the next record.
    pub fn read(&mut self, record: &CdRecord<'_>) {
        let signature = record.signature;
        // A link can have its address in a record of its own, which has no end.
        let is_address = self.is_new_link && signature == 0xFFAD;
        self.is_new_link &= [0xFFF6, 0xFFF2].contains(&signature);
        self.is_new_link |= signature == 0xFF7E;
        if is_address && record.body.starts_with(&HOTSPOT_TYPE_LINK.to_le_bytes()) {
            return;
        }
        if let Some(container) = Container::begun_by(record) {
            self.begun.push(container);
            return;
        }
        let is_end = [0xA5, 0xD1, 0xAA, 0xAE, 0x7F, 0xFFCD, 0xB9].contains(&signature);
        if !is_end {
            return;
        }
        match self.begun.iter().rposition(|b| b.is_ended_by(signature)) {
            Some(at) => {
                self.is_mixed |= at + 1 != self.begun.len();
                self.begun.remove(at);
            }
            None => self.has_problem = true,
        }
    }

    /// Whether the place after the last record is in none of them. This is never
    /// said if something ended that had not begun.
    pub fn is_outside(&self) -> bool {
        !self.has_problem && self.begun.is_empty()
    }

    /// The same, but it can be in a section.
    pub fn is_outside_or_in_section(&self) -> bool {
        !self.has_problem && self.begun.iter().all(|b| *b == Container::Section)
    }

    /// Whether this place is in a section, and in nothing else that is in it.
    pub fn is_in_section(&self) -> bool {
        !self.has_problem && !self.is_mixed && self.begun.last() == Some(&Container::Section)
    }

    /// Whether this place is in a cell of a table, and in nothing else that is in the cell
    /// except for sections.
    pub fn is_in_cell(&self) -> bool {
        let mut around = self
            .begun
            .iter()
            .rev()
            .filter(|b| **b != Container::Section);
        let is_table = |b: &Container| [Container::Table, Container::NestedTable].contains(b);
        !self.has_problem && !self.is_mixed && around.next().is_some_and(is_table)
    }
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

/// What a link leads to. IDs are written as Notes shows them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkTarget {
    Url {
        url: String,
    },
    /// A document, or a view or database if the IDs behind are missing.
    Notes {
        /// Replica ID, 16 digits.
        database: Option<String>,
        /// Universal ID, 32 digits.
        view: Option<String>,
        /// Universal ID, 32 digits.
        document: Option<String>,
    },
    /// The target is computed, or missing in the note.
    Unknown,
}

impl LinkTarget {
    fn from_ids(ids: &[u8]) -> Self {
        let id = |range: std::ops::Range<usize>| {
            let bytes = ids.get(range)?;
            let halves = bytes.chunks_exact(8).map(Timedate::from_bytes);
            let id = halves.map(|t| t.ok().map(|t| t.notes_hex_id()));
            id.collect::<Option<String>>()
                .filter(|_| bytes.iter().any(|&b| b != 0))
        };
        match (id(0..8), id(8..24), id(24..40)) {
            (None, None, None) => Self::Unknown,
            (database, view, document) => Self::Notes {
                database,
                view,
                document,
            },
        }
    }
}

/// A link in rich text.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Link {
    /// The text to click on; empty if the link is an icon or a picture.
    pub text: String,
    /// What Notes shows about a link to a note, often the title of the database.
    pub description: String,
    #[serde(flatten)]
    pub target: LinkTarget,
}

/// The targets in the value of a `$Links` item, without type word.
pub fn parse_link_list(value: &[u8]) -> Vec<LinkTarget> {
    if value.len() < 2 {
        return Vec::new();
    }
    let entries = value[2..].chunks_exact(LINK_IDS_LEN);
    let count = usize::from(u16_at(value, 0));
    entries.take(count).map(LinkTarget::from_ids).collect()
}

/// One rich text field: all items of one name.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct RichText {
    pub item_name: String,
    pub text: String,
    pub record_count: usize,
    pub attachments: Vec<Attachment>,
    /// The links in the order of their ends.
    pub links: Vec<Link>,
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
///
/// Links that refer to the field `$Links` have an unknown target here;
/// [`crate::Database::rich_text`] looks them up.
pub fn parse_rich_text(item_name: &str, values: &[&[u8]]) -> RichText {
    parse_with_links(item_name, values, &[])
}

/// Like [`parse_rich_text`], with the targets from [`parse_link_list`].
pub(crate) fn parse_with_links(
    item_name: &str,
    values: &[&[u8]],
    targets: &[LinkTarget],
) -> RichText {
    let mut out = RichText {
        item_name: item_name.into(),
        ..Default::default()
    };
    let mut image: Option<ImageRun> = None;
    // What the next paragraph is separated by; none before the first text.
    let mut separator = "\n";
    let mut table_begins = false;
    let mut open: Vec<Hotspot> = Vec::new();
    let mut href: Option<LinkTarget> = None;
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
                SIG_V4_HOTSPOT_BEGIN => open.push(Hotspot {
                    start: out.text.len(),
                    link: begin_link(r.body, href.take()),
                    has_note_link: false,
                }),
                SIG_V4_HOTSPOT_END => {
                    if let Some(hotspot) = open.pop() {
                        hotspot.finish(&mut out);
                    }
                }
                _ => {
                    if let Some(found) = note_link(r, targets) {
                        match open.last_mut() {
                            Some(hotspot) => out.links.extend(hotspot.add(found)),
                            None => out.links.push(found),
                        }
                    }
                }
            }
            match r.signature {
                SIG_HREF => href = href_target(r.body, targets),
                SIG_TARGET | SIG_V5_HOTSPOT_BEGIN => {}
                _ => href = None,
            }
        }
    }
    // Damaged: these have no end.
    while let Some(hotspot) = open.pop() {
        hotspot.finish(&mut out);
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

/// A hotspot that has begun.
struct Hotspot {
    /// Where its text starts.
    start: usize,
    /// Still without text; `None` for other kinds of hotspots.
    link: Option<Link>,
    /// Was a link to a note taken over from inside?
    has_note_link: bool,
}

impl Hotspot {
    /// Take over a link to a note, unless it is one of its own.
    fn add(&mut self, found: Link) -> Option<Link> {
        match &mut self.link {
            Some(link) if !self.has_note_link && !matches!(link.target, LinkTarget::Url { .. }) => {
                if link.target == LinkTarget::Unknown {
                    link.target = found.target;
                }
                link.description = found.description;
                self.has_note_link = true;
                None
            }
            _ => Some(found),
        }
    }

    fn finish(self, out: &mut RichText) {
        if let Some(mut link) = self.link {
            link.text = out.text[self.start..].to_owned();
            out.links.push(link);
        }
    }
}

/// The formula that computes the address of a link, if it has one.
pub(crate) fn href_formula(body: &[u8]) -> Option<&[u8]> {
    if body.len() < HREF_HEADER_LEN || u16_at(body, 0) != 1 || u16_at(body, 4) != 1 {
        return None;
    }
    body.get(HREF_HEADER_LEN..HREF_HEADER_LEN + usize::from(u16_at(body, 8)))
}

/// The target in the record in front of a hotspot.
pub(crate) fn href_target(body: &[u8], targets: &[LinkTarget]) -> Option<LinkTarget> {
    // Formulas and embedded IDs have flags.
    if body.len() < HREF_HEADER_LEN || u16_at(body, 0) != 0 {
        return None;
    }
    let data = &body[HREF_HEADER_LEN..];
    match u16_at(body, 4) {
        1 => {
            let url = until_nul(data.get(..usize::from(u16_at(body, 8)))?);
            (!url.is_empty()).then_some(LinkTarget::Url { url })
        }
        // A description, then the number in `$Links`.
        2 => {
            let number = data.get(usize::from(u16_at(body, 12))..)?;
            let number = (number.len() == 2).then(|| u16_at(number, 0))?;
            targets.get(usize::from(number)).cloned()
        }
        _ => None,
    }
}

/// The link that starts with this hotspot, still without text.
pub(crate) fn begin_link(body: &[u8], href: Option<LinkTarget>) -> Option<Link> {
    if body.len() < 8 || u16_at(body, 0) != HOTSPOT_TYPE_LINK {
        return None;
    }
    let (flags, len) = (u32_at(body, 2), usize::from(u16_at(body, 6)));
    let address = flags & HOTSPOT_ADDRESS != 0 && flags & HOTSPOT_FORMULA == 0;
    let data = body.get(8..8 + len).filter(|d| address && !d.is_empty());
    Some(Link {
        text: String::new(),
        description: String::new(),
        target: match (href, data) {
            (Some(href), _) => href,
            (None, Some(data)) => LinkTarget::Url {
                url: until_nul(data),
            },
            (None, None) => LinkTarget::Unknown,
        },
    })
}

/// A record that links to a note, a view or a database.
pub(crate) fn note_link(record: &CdRecord<'_>, targets: &[LinkTarget]) -> Option<Link> {
    let (target, rest) = match record.signature {
        SIG_LINK_NUMBER if record.body.len() >= 2 => {
            let target = targets.get(usize::from(u16_at(record.body, 0)));
            (target.cloned(), &record.body[2..])
        }
        SIG_LINK_IDS if record.body.len() >= LINK_IDS_LEN => {
            let (ids, rest) = record.body.split_at(LINK_IDS_LEN);
            (Some(LinkTarget::from_ids(ids)), rest)
        }
        SIG_LINK_NUMBER | SIG_LINK_IDS => (None, &[][..]),
        _ => return None,
    };
    Some(Link {
        text: String::new(),
        description: until_nul(rest),
        target: target.unwrap_or(LinkTarget::Unknown),
    })
}

/// LMBCS text up to its zero byte.
fn until_nul(data: &[u8]) -> String {
    decode_lmbcs(data.split(|&b| b == 0).next().unwrap_or_default())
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

pub(crate) fn image_ext(declared: u16, data: &[u8]) -> &'static str {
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

    fn hotspot(kind: u16, flags: u32, data: &[u8]) -> Vec<u8> {
        let mut body = kind.to_le_bytes().to_vec();
        body.extend(flags.to_le_bytes());
        body.extend((data.len() as u16).to_le_bytes());
        body.extend(data);
        word(SIG_V4_HOTSPOT_BEGIN, &body)
    }

    const LINK_END: [u8; 2] = [SIG_V4_HOTSPOT_END, 2];

    /// The IDs of a link and how they are shown.
    fn ids(view: bool, document: bool) -> (Vec<u8>, LinkTarget) {
        let mut bytes: Vec<u8> = (1..=8).collect();
        for (used, first) in [(view, 0x11), (document, 0x31)] {
            bytes.extend((first..first + 16).map(|b| if used { b } else { 0 }));
        }
        let shown = |used: bool, id: &str| used.then(|| id.to_owned());
        let target = LinkTarget::Notes {
            database: shown(true, "0807060504030201"),
            view: shown(view, "1817161514131211201F1E1D1C1B1A19"),
            document: shown(document, "3837363534333231403F3E3D3C3B3A39"),
        };
        (bytes, target)
    }

    #[test]
    fn links_have_their_text_and_target() {
        let ((full, document), (partial, view)) = (ids(true, true), ids(true, false));
        let list = parse_link_list(&[&[2, 0], &full[..], &partial].concat());
        assert_eq!(list, [document.clone(), view.clone()]);
        // More entries announced than there are, and none at all.
        assert_eq!(parse_link_list(&[&[9, 0], &full[..]].concat()).len(), 1);
        assert!(parse_link_list(&[]).is_empty());

        let url = |url: &str| LinkTarget::Url { url: url.into() };
        let expect = |parts: &[Vec<u8>], expected: &[(&str, &str, LinkTarget)]| {
            // The items may be split anywhere between two records.
            for at in 0..=parts.len() {
                let (first, second) = (parts[..at].concat(), parts[at..].concat());
                let read = parse_with_links("Body", &[&first, &second], &list);
                let links = read.links.iter();
                let links = links.map(|l| (&l.text[..], &l.description[..], l.target.clone()));
                assert_eq!(links.collect::<Vec<_>>(), expected);
            }
        };
        let number = |n: u8, text: &[u8]| word(0x91, &[&[n, 0], text, &[0, 0, 0]].concat());
        let end = LINK_END.to_vec();
        expect(
            &[
                text(b"vor "),
                hotspot(11, 0x1008, b"https://example.com/"),
                text(b"Bei"),
                text(b"spiel"),
                end.clone(),
                text(b" nach"),
            ],
            &[("Beispiel", "", url("https://example.com/"))],
        );
        // The number of a target, an icon without text, and an unknown number.
        expect(
            &[
                hotspot(11, 8, b""),
                number(0, b"DB"),
                text(b"Dokument"),
                end.clone(),
                number(1, b"Ansicht"),
                number(7, b""),
            ],
            &[
                ("Dokument", "DB", document.clone()),
                ("", "Ansicht", view),
                ("", "", LinkTarget::Unknown),
            ],
        );
        // The record in front of a link counts, but only for the next one.
        let href = |kind: u8, at: usize, len: u8, data: &[u8]| {
            let mut body = vec![0; HREF_HEADER_LEN];
            (body[4], body[at]) = (kind, len);
            body.extend(data);
            word(0xF6, &body)
        };
        expect(
            &[
                href(1, 8, 10, b"https://b\0"),
                word(0xF2, &[0; 8]),
                hotspot(11, 0x1008, b"https://a"),
                text(b"a"),
                end.clone(),
                hotspot(11, 0x1008, b"https://a"),
                text(b"b"),
                end.clone(),
                href(2, 12, 2, b"DB\0\0"),
                hotspot(11, 8, b""),
                number(1, b"DB"),
                number(1, b"weitere"),
                text(b"c"),
                end.clone(),
                href(2, 12, 2, b"DB\x09\0"),
                hotspot(11, 8, b""),
                number(1, b""),
                text(b"d"),
                end.clone(),
            ],
            &[
                ("a", "", url("https://b")),
                ("b", "", url("https://a")),
                ("", "weitere", ids(true, false).1),
                ("c", "DB", document.clone()),
                ("d", "", ids(true, false).1),
            ],
        );
        // The IDs themselves, inside of a button with a link after it.
        expect(
            &[
                hotspot(2, 0x1C, b"x"),
                hotspot(11, 1, b""),
                word(0x92, &[&full[..], b"DB\0"].concat()),
                text(b"a"),
                end.clone(),
                text(b"b"),
                end.clone(),
                hotspot(11, 0x1018, b"formula"),
                text(b"c"),
            ],
            &[("a", "DB", document), ("c", "", LinkTarget::Unknown)],
        );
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
            v.extend(hotspot(11, 0x1008, b"https://a"));
            v.extend(
                [
                    word(0x92, &ids(true, true).0),
                    text(b"\x81"),
                    LINK_END.to_vec(),
                ]
                .concat(),
            );
            for _ in 0..3 {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let at = (state >> 8) as usize % v.len();
                v[at] = (state >> 24) as u8;
            }
            let _ = parse_rich_text("Body", &[&v]);
        }
    }

    fn after(records: &[(u16, &[u8])]) -> CdNesting {
        let mut nesting = CdNesting::default();
        for (signature, body) in records {
            nesting.read(&CdRecord {
                bytes: body,
                signature: *signature,
                body,
            });
        }
        nesting
    }

    #[test]
    fn links_with_an_address_end_like_others() {
        // The address is in a record that looks like one that begins something.
        let link = [
            (0xFF7E, &[0x20, 0, 8, 0][..]),
            (0xFFAD, &[11, 0, 8, 0x10, 0, 0, 1, 0, b'x', 0]),
            (0xFF85, &[1, 0, 0, 10, b'x']),
        ];
        assert!(!after(&link).is_outside());
        let whole = [&link[..], &[(0xAE, &[])]].concat();
        assert!(after(&whole).is_outside());
    }

    #[test]
    fn places_in_sections_are_known() {
        let section = (0xFFAD, &[12, 0, 8, 0, 0, 0, 0, 0][..]);
        let inside = after(&[section]);
        assert!(!inside.is_outside() && inside.is_outside_or_in_section());
        assert!(inside.is_in_section() && !inside.is_in_cell());
        let in_table = after(&[(0xA3, &[0; 8]), (0xA4, &[0; 8]), section]);
        assert!(in_table.is_in_section() && in_table.is_in_cell());
        assert!(!in_table.is_outside_or_in_section());
        let behind = after(&[section, (0xAE, &[])]);
        assert!(behind.is_outside() && !behind.is_in_section());
    }
}

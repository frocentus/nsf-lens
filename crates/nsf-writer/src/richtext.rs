//! Rich text as Notes stores it: a sequence of text records with a font each
//! and paragraph marks between them, spread over items of at most 32 KB. Links,
//! pictures and tables are further records in this sequence.

use nsf_core::Result;

use crate::edit::{encode_text, refuse};

const TEXT: [u8; 2] = [0x85, 0xFF];
pub(crate) const PARAGRAPH: [u8; 2] = [0x81, 0x02];
const HOTSPOT: [u8; 2] = [0xA9, 0xFF];
const HOTSPOT_END: [u8; 2] = [0xAA, 0x02];
/// `HOTSPOTREC_TYPE_FILE` of the C API.
const HOTSPOT_FILE: u16 = 4;
/// Begin of a run, no border.
const HOTSPOT_FLAGS: u32 = 0x0009;
const GRAPHIC: [u8; 2] = [0x99, 0x00];
const IMAGE_HEADER: [u8; 2] = [0x7D, 0x00];
const IMAGE_SEGMENT: [u8; 2] = [0x7C, 0x00];
const IMAGE_GIF: u16 = 1;
const IMAGE_JPEG: u16 = 2;
/// Notes declares PNG pictures as bitmaps and adds a record with the real type.
const IMAGE_BMP: u16 = 3;
const IMAGE_PNG: u16 = 4;
const IMAGE_REAL_TYPE: [u8; 2] = [0x52, 20];
/// Bytes of a picture in one segment.
const SEGMENT: usize = 10_240;
const ALT_TEXT: [u8; 2] = [0xCA, 0xFF];
/// Notes measures lengths in 1/1440 inch and takes 96 pixels for an inch.
const TWIPS_PER_PIXEL: u16 = 15;

/// Links other than those to files. Notes wraps them into begin and end records.
const LINK: [u8; 2] = [0xAD, 0xFF];
const LINK_END: [u8; 2] = [0xAE, 0x02];
const LINK_TYPE: u16 = 11;
/// No border; for an address also the flag that marks one.
const LINK_FLAGS: u32 = 0x0008;
const LINK_ADDRESS: u32 = 0x1000;
const BEGIN: [u8; 2] = [0xDD, 6];
const END: [u8; 2] = [0xDE, 6];
const HREF: [u8; 2] = [0xF6, 0xFF];
const DOCUMENT_LINK: [u8; 2] = [0x92, 0xFF];
/// Blue and underlined, 10 points.
const LINK_FONT: [u8; 4] = [1, 4, 4, 10];
/// The exact color of the text before it, here blue.
const LINK_COLOR: [u8; 8] = [0xD2, 8, 1, 0, 0, 0, 0xFF, 0];
/// Longest address of a link, in bytes.
const MAX_ADDRESS: usize = 2000;

const PARAGRAPH_STYLE: [u8; 2] = [0x82, 0xFF];
const PARAGRAPH_REFERENCE: [u8; 2] = [0x83, 4];
const TABLE_PREFIX: [u8; 2] = [0xFB, 0xFF];
const TABLE: [u8; 2] = [0xA3, 14];
const TABLE_CELL: [u8; 2] = [0xA4, 18];
const TABLE_END: [u8; 6] = [0xA5, 6, 0, 0, 0, 0];
/// Limits of Notes.
const MAX_ROWS: usize = 255;
const MAX_COLUMNS: usize = 64;
/// Left edge and width of a table as stored. Notes fits it to the window.
const TABLE_LEFT: u32 = 1440;
const TABLE_WIDTH: u32 = 8640;
/// The width of a table in the unit for the shares of its columns.
const TABLE_SHARES: u32 = 28_800;
/// Space between the edges of a cell and its text.
const CELL_LEFT: u16 = 15;
const CELL_RIGHT: u16 = 20;
/// The icon in links to files, drawn for this project.
const ICON: &[u8] = include_bytes!("../templates/attachment.gif");
const ICON_SIDE: u16 = 32;
/// UTF-16 units in one text record. Notes limits a record to 16,128 bytes, and
/// no unit takes more than three.
const RECORD_UNITS: usize = 5000;
/// Longest value of an item, room for three segments of a picture. Notes itself
/// was seen to go up to 30,908 bytes.
pub(crate) const ITEM: usize = 30_900;
/// Items are numbered with one byte.
pub(crate) const MAX_ITEMS: usize = 255;

/// The look of a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// Font size in points, from 1 to 250.
    pub size: u8,
}

impl Default for TextStyle {
    /// The default of Notes: 10 points without attributes.
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            size: 10,
        }
    }
}

/// Text in one style. `\n` starts a new paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRun<'a> {
    pub text: &'a str,
    pub style: TextStyle,
}

impl<'a> From<&'a str> for TextRun<'a> {
    fn from(text: &'a str) -> Self {
        let style = TextStyle::default();
        Self { text, style }
    }
}

/// What a link leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkTarget<'a> {
    /// An address such as `https://example.com/`.
    Url(&'a str),
    /// A document in this or another database. IDs are written as Notes shows
    /// them, in hexadecimal digits.
    Document {
        /// Replica ID of the database, 16 digits.
        database: &'a str,
        /// Universal ID of the view to open the document from, 32 digits.
        view: Option<&'a str>,
        /// Universal ID of the document, 32 digits.
        document: &'a str,
    },
}

/// A link with its text, shown blue and underlined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link<'a> {
    pub target: LinkTarget<'a>,
    /// One line of up to 5,000 characters.
    pub text: &'a str,
}

/// A picture in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picture<'a> {
    /// The contents of a GIF, JPEG or PNG file, up to about 7 MB.
    pub data: &'a [u8],
    /// Width and height to show it in, if not its own, in pixels up to 4,369.
    pub size: Option<(u16, u16)>,
    /// Text to show instead of the picture; may be empty.
    pub description: &'a str,
}

/// A table with simple borders that is as wide as the window. It starts a new
/// paragraph, and so does what follows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Table<'a> {
    /// Relative widths of the columns, one number each. Empty for equal ones.
    pub widths: &'a [u16],
    /// The cells of each row, all rows with the same number of them. A cell can
    /// have anything but another table.
    pub rows: &'a [&'a [&'a [RichTextPart<'a>]]],
}

/// A piece of rich text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RichTextPart<'a> {
    Text(TextRun<'a>),
    Link(Link<'a>),
    Picture(Picture<'a>),
    Table(Table<'a>),
}

impl<'a> From<TextRun<'a>> for RichTextPart<'a> {
    fn from(run: TextRun<'a>) -> Self {
        Self::Text(run)
    }
}

impl<'a> From<&'a str> for RichTextPart<'a> {
    fn from(text: &'a str) -> Self {
        Self::Text(text.into())
    }
}

/// The values of the items of a rich text field.
pub(crate) fn encode_rich_text(field: &str, parts: &[RichTextPart<'_>]) -> Result<Vec<Vec<u8>>> {
    let mut out = Records {
        field,
        items: vec![Vec::new()],
        styles: 0,
    };
    for part in parts {
        match part {
            RichTextPart::Table(table) => out.table(table)?,
            part => out.inline(part)?,
        }
    }
    if out.items.len() > MAX_ITEMS {
        return Err(refuse(field, "rich text is too long (about 7 MB)"));
    }
    Ok(out.items)
}

/// The records of a field, in items.
struct Records<'a> {
    field: &'a str,
    items: Vec<Vec<u8>>,
    /// Number of paragraph styles defined so far; they are numbered from 1.
    styles: u16,
}

impl Records<'_> {
    /// Add records that have to stay in one item.
    fn push(&mut self, records: &[&[u8]]) {
        let len: usize = records.iter().map(|r| r.len().next_multiple_of(2)).sum();
        let last = self.items.len() - 1;
        if self.items[last].len() + len > ITEM {
            self.items.push(Vec::new());
        }
        let item = self.items.last_mut().expect("there is an item");
        for record in records {
            item.extend_from_slice(record);
            item.resize(item.len().next_multiple_of(2), 0);
        }
    }

    /// Anything but a table.
    fn inline(&mut self, part: &RichTextPart<'_>) -> Result<()> {
        match part {
            RichTextPart::Text(run) => self.text(run),
            RichTextPart::Link(link) => self.link(link),
            RichTextPart::Picture(picture) => self.picture(picture),
            RichTextPart::Table(_) => Err(refuse(self.field, "a table inside a table")),
        }
    }

    fn text(&mut self, run: &TextRun<'_>) -> Result<()> {
        let TextStyle { size, .. } = run.style;
        if !(1..=250).contains(&size) {
            let detail = format!("font size {size} is not supported");
            return Err(refuse(self.field, detail));
        }
        let attributes = u8::from(run.style.bold)
            | u8::from(run.style.italic) << 1
            | u8::from(run.style.underline) << 2
            | u8::from(run.style.strikethrough) << 3;
        let text = run.text.replace("\r\n", "\n");
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.push(&[&PARAGRAPH]);
            }
            for piece in pieces(line) {
                let font = [1, attributes, 0, size]; // Helvetica, black
                let text = encode_text(self.field, piece)?;
                self.push(&[&text_record(font, &text)]);
            }
        }
        Ok(())
    }

    fn link(&mut self, link: &Link<'_>) -> Result<()> {
        let line = |s: &str| !s.is_empty() && !s.contains(char::is_control);
        if !line(link.text) || pieces(link.text).len() > 1 {
            let detail = "the text of a link has to be one line of up to 5,000 characters";
            return Err(refuse(self.field, detail));
        }
        let text = encode_text(self.field, link.text)?;
        let shown = text_record(LINK_FONT, &text);
        match link.target {
            LinkTarget::Url(url) => {
                if !line(url) || url.contains(' ') {
                    return Err(refuse(self.field, "this is not an address for a link"));
                }
                let url = encode_text(self.field, url)?;
                if url.len() > MAX_ADDRESS {
                    return Err(refuse(self.field, "the address of a link is too long"));
                }
                let len = url.len() as u16;
                let mut href = [&[0; 4][..], &1u32.to_le_bytes()].concat();
                href.extend((len + 1).to_le_bytes());
                href.extend([0; 12]);
                href.extend(&url);
                href.push(0);
                let mut begin = LINK_TYPE.to_le_bytes().to_vec();
                begin.extend((LINK_FLAGS | LINK_ADDRESS).to_le_bytes());
                begin.extend(len.to_le_bytes());
                begin.extend(&url);
                begin.push(0);
                self.push(&[
                    &mark(BEGIN, LINK),
                    &[0x7E, 0xFF, 12, 0, 0x20, 0, 8, 0, 0, 0, 0, 0],
                    &word_record(HREF, &href),
                    &word_record([0xF2, 0xFF], &[0; 8]),
                    &word_record(LINK, &begin),
                    &mark(BEGIN, TEXT),
                    &shown,
                    &LINK_COLOR,
                    &mark(END, TEXT),
                    &LINK_END,
                    // Notes names only the first byte of the signature here.
                    &mark(END, [LINK_END[0], 0]),
                ]);
            }
            LinkTarget::Document {
                database,
                view,
                document,
            } => {
                let id = |text: &str, digits: usize| {
                    let bytes = stored_id(text, digits);
                    bytes.ok_or_else(|| {
                        let detail = format!("'{text}' is not an ID of {digits} digits");
                        refuse(self.field, detail)
                    })
                };
                let mut body = id(database, 16)?;
                body.extend(match view {
                    Some(view) => id(view, 32)?,
                    None => vec![0; 16],
                });
                body.extend(id(document, 32)?);
                body.push(0); // no comment
                let mut begin = LINK_TYPE.to_le_bytes().to_vec();
                begin.extend(LINK_FLAGS.to_le_bytes());
                begin.extend([0; 2]);
                self.push(&[
                    &word_record(LINK, &begin),
                    &no_text(),
                    &word_record(DOCUMENT_LINK, &body),
                    &shown,
                    &LINK_END,
                ]);
            }
        }
        Ok(())
    }

    fn picture(&mut self, picture: &Picture<'_>) -> Result<()> {
        let data = picture.data;
        let Some((kind, width, height)) = picture_kind(data) else {
            return Err(refuse(self.field, "this is not a GIF, JPEG or PNG picture"));
        };
        if data.len() > SEGMENT * 3 * MAX_ITEMS {
            return Err(refuse(self.field, "the picture is too long (about 7 MB)"));
        }
        let shown = match picture.size {
            None => None,
            Some((w, h)) => {
                let twips = |n: u16| n.checked_mul(TWIPS_PER_PIXEL).filter(|&n| n > 0);
                let size = twips(w).zip(twips(h));
                Some(size.ok_or_else(|| refuse(self.field, "size of a picture out of range"))?)
            }
        };
        let segments: Vec<Vec<u8>> = data.chunks(SEGMENT).map(segment_record).collect();
        let header = image_header(kind, width, height, data.len(), segments.len());
        let mut first = vec![no_text(), graphic(shown), header];
        if kind == IMAGE_BMP {
            let mut real = IMAGE_REAL_TYPE.to_vec();
            real.extend(IMAGE_PNG.to_le_bytes());
            real.extend((data.len() as u32).to_le_bytes());
            real.extend((segments.len() as u32).to_le_bytes());
            real.extend([0; 8]);
            first.push(real);
        }
        // The first segment stays with its header.
        first.push(segments[0].clone());
        let first: Vec<&[u8]> = first.iter().map(Vec::as_slice).collect();
        self.push(&first);
        for segment in &segments[1..] {
            self.push(&[segment]);
        }
        if !picture.description.is_empty() {
            let text = encode_text(self.field, picture.description)?;
            if text.len() > MAX_ADDRESS {
                return Err(refuse(self.field, "description of a picture is too long"));
            }
            let mut body = (text.len() as u16).to_le_bytes().to_vec();
            body.extend([0; 6]);
            body.extend(text);
            self.push(&[&word_record(ALT_TEXT, &body)]);
        }
        self.push(&[&no_text()]);
        Ok(())
    }

    fn table(&mut self, table: &Table<'_>) -> Result<()> {
        let columns = table.rows.first().map_or(0, |row| row.len());
        let rows = table.rows.len();
        if !(1..=MAX_COLUMNS).contains(&columns) || rows > MAX_ROWS {
            let detail = "a table has 1 to 255 rows and 1 to 64 columns";
            return Err(refuse(self.field, detail));
        }
        if table.rows.iter().any(|row| row.len() != columns) {
            return Err(refuse(self.field, "rows of a table differ in length"));
        }
        let equal = vec![1; columns];
        let widths = match table.widths {
            [] => &equal[..],
            widths => widths,
        };
        let total: u32 = widths.iter().map(|&w| u32::from(w)).sum();
        if widths.len() != columns || widths.iter().any(|&w| w == 0 || u32::from(w) * 100 < total) {
            let detail = "a table needs a width for each column, at least 1% of all";
            return Err(refuse(self.field, detail));
        }
        let mut edges = vec![TABLE_LEFT as u16];
        let mut sum = 0;
        for &w in widths {
            sum += u32::from(w);
            // Fits: `sum` is at most 64 times a 16-bit number.
            let offset = u64::from(TABLE_WIDTH) * u64::from(sum) / u64::from(total);
            edges.push(TABLE_LEFT as u16 + offset as u16);
        }
        let first_style = self.styles + 1;
        let new = self.styles.checked_add(1 + columns as u16);
        self.styles = new.ok_or_else(|| refuse(self.field, "too many tables"))?;

        let margins = (TABLE_LEFT as u16, 0);
        let mut style = paragraph_style(first_style, margins, 0x0100);
        // Further flags and margins, as in the tables that Notes creates.
        style.truncate(64);
        style.extend([0x14, 4, 0xA0, 5, 0, 0, 0xA0, 5, 0, 0, 0, 0, 0x64, 0]);
        let mut prefix = 1u32.to_le_bytes().to_vec(); // width by columns
        prefix.extend([rows as u8, columns as u8]);
        prefix.extend([0; 14]);
        prefix.extend([0xC0, 0xC0, 0xC0, 0, 0x80, 0x80, 0x80, 0, 1]);
        prefix.resize(40, 0);
        let mut begin = TABLE.to_vec();
        for value in [TABLE_LEFT as u16, 20, 20, 0, 0, 3] {
            begin.extend(value.to_le_bytes());
        }
        self.push(&[
            &PARAGRAPH,
            &word_record(PARAGRAPH_STYLE, &style),
            &style_reference(first_style),
            &word_record(TABLE_PREFIX, &prefix),
            &begin,
        ]);
        for (r, row) in table.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let (left, right) = (edges[c], edges[c + 1]);
                let share = u64::from(TABLE_SHARES) * u64::from(widths[c]) / u64::from(total);
                let mut record = TABLE_CELL.to_vec();
                record.extend([r as u8, c as u8]);
                for value in [left, right, share as u16] {
                    record.extend(value.to_le_bytes());
                }
                // Single lines on all sides, one row high and one column wide.
                record.extend([0x55, 2, 0x11, 0x11, 1, 1, 0, 0]);
                let style = first_style + 1 + c as u16;
                let mut definition = Vec::new();
                if r == 0 {
                    let margins = (left + CELL_LEFT, right - CELL_RIGHT);
                    let body = paragraph_style(style, margins, 0x0106);
                    definition = word_record(PARAGRAPH_STYLE, &body);
                }
                self.push(&[&record, &PARAGRAPH, &definition, &style_reference(style)]);
                let blank =
                    |p: &RichTextPart| matches!(p, RichTextPart::Text(t) if t.text.is_empty());
                if cell.iter().all(blank) {
                    self.push(&[&no_text()]);
                }
                for part in *cell {
                    self.inline(part)?;
                }
            }
        }
        self.push(&[&TABLE_END, &PARAGRAPH, &style_reference(0)]);
        Ok(())
    }
}

/// A record with a 16-bit length.
fn word_record(signature: [u8; 2], body: &[u8]) -> Vec<u8> {
    let len = (4 + body.len()) as u16;
    [&signature[..], &len.to_le_bytes(), body].concat()
}

/// `text` is in its stored form.
fn text_record(font: [u8; 4], text: &[u8]) -> Vec<u8> {
    word_record(TEXT, &[&font, text].concat())
}

/// The empty text that Notes puts around pictures and links.
fn no_text() -> Vec<u8> {
    text_record([1, 0, 0, TextStyle::default().size], &[])
}

/// Begin or end of a group of records.
fn mark(signature: [u8; 2], of: [u8; 2]) -> [u8; 6] {
    [signature[0], signature[1], 0, 0, of[0], of[1]]
}

fn style_reference(style: u16) -> Vec<u8> {
    [PARAGRAPH_REFERENCE, style.to_le_bytes()].concat()
}

/// Margins are measured from the left edge of the page; 0 on the right stands
/// for the edge of the window.
fn paragraph_style(number: u16, (left, right): (u16, u16), flags: u16) -> Vec<u8> {
    let mut out = Vec::new();
    // Number, alignment, spacing of lines, before and after; the first line
    // starts where the others do.
    for value in [number, 0, 0, 0, 0, left, right, left] {
        out.extend(value.to_le_bytes());
    }
    out.extend([0; 42]); // tab stops
    out.extend(flags.to_le_bytes());
    out.resize(out.len() + 6, 0);
    out
}

/// The stored form of a replica ID or universal ID.
fn stored_id(text: &str, digits: usize) -> Option<Vec<u8>> {
    if text.len() != digits || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let half = |part: &str| u64::from_str_radix(part, 16).ok().map(u64::to_le_bytes);
    let halves: Option<Vec<_>> = (0..digits / 16)
        .map(|i| half(&text[16 * i..16 * (i + 1)]))
        .collect();
    halves.map(|h| h.concat())
}

/// Type as declared in the header, width and height.
fn picture_kind(data: &[u8]) -> Option<(u16, u16, u16)> {
    let little = |at| Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
    let big = |at| Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]));
    let (kind, width, height) = if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        (IMAGE_GIF, little(6)?, little(8)?)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR") {
        if (big(16)?, big(20)?) != (0, 0) {
            return None;
        }
        (IMAGE_BMP, big(18)?, big(22)?)
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        let mut at = 2;
        loop {
            match (*data.get(at)?, *data.get(at + 1)?) {
                (0xFF, 0xFF) => at += 1,
                // The frame headers; the others in this range are tables.
                (0xFF, 0xC0..=0xCF) if !matches!(data[at + 1], 0xC4 | 0xC8 | 0xCC) => break,
                (0xFF, 0xD9 | 0xDA) => return None,
                (0xFF, _) => at += 2 + usize::from(big(at + 2)?),
                _ => return None,
            }
        }
        (IMAGE_JPEG, big(at + 7)?, big(at + 5)?)
    } else {
        return None;
    };
    (width > 0 && height > 0).then_some((kind, width, height))
}

/// A link that leads to an attached file: an icon and the name of the file.
/// `name` is the stored form of the name.
///
/// The Notes client takes a link without a graphic for damaged: it reports a
/// corrupted attachment and adds an icon of its own.
pub(crate) fn file_reference(name: &[u8]) -> Vec<u8> {
    // The name in the item, and the one to show.
    let names = [name, &[0], name, &[0]].concat();
    let mut hotspot = [&HOTSPOT[..], &((12 + names.len()) as u16).to_le_bytes()].concat();
    hotspot.extend(HOTSPOT_FILE.to_le_bytes());
    hotspot.extend(HOTSPOT_FLAGS.to_le_bytes());
    hotspot.extend((names.len() as u16).to_le_bytes());
    hotspot.extend(names);
    let mut text = [&TEXT[..], &((8 + name.len()) as u16).to_le_bytes()].concat();
    text.extend([1, 0, 0, TextStyle::default().size]);
    text.extend(name);
    let mut out = Vec::new();
    for record in [&hotspot[..], &icon(), &text, &HOTSPOT_END] {
        out.extend_from_slice(record);
        out.resize(out.len().next_multiple_of(2), 0);
    }
    out
}

/// The records of the icon, in the form in which Notes stores GIF pictures.
fn icon() -> Vec<u8> {
    let header = image_header(IMAGE_GIF, ICON_SIDE, ICON_SIDE, ICON.len(), 1);
    [graphic(None), header, segment_record(ICON)].concat()
}

/// The record in front of a picture, with the size to show it in, if not its own.
fn graphic(shown: Option<(u16, u16)>) -> Vec<u8> {
    let (width, height) = shown.unwrap_or_default();
    let mut out = [&GRAPHIC[..], &28u32.to_le_bytes()].concat();
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend([0; 12]);
    out.extend(u16::from(shown.is_some()).to_le_bytes());
    out.extend([1, 0, 0, 0]);
    out
}

fn image_header(kind: u16, width: u16, height: u16, size: usize, segments: usize) -> Vec<u8> {
    let mut out = [&IMAGE_HEADER[..], &28u32.to_le_bytes()].concat();
    for value in [kind, width, height] {
        out.extend(value.to_le_bytes());
    }
    out.extend((size as u32).to_le_bytes());
    out.extend((segments as u32).to_le_bytes());
    out.extend([0; 8]);
    out
}

fn segment_record(data: &[u8]) -> Vec<u8> {
    let filled = data.len().next_multiple_of(2);
    let mut out = [&IMAGE_SEGMENT[..], &((10 + filled) as u32).to_le_bytes()].concat();
    out.extend((data.len() as u16).to_le_bytes());
    out.extend((filled as u16).to_le_bytes());
    out.extend(data);
    out.resize(10 + filled, 0);
    out
}

/// Parts of a line that each fit into one record.
fn pieces(line: &str) -> Vec<&str> {
    let (mut out, mut start, mut units) = (Vec::new(), 0, 0);
    for (at, c) in line.char_indices() {
        units += c.len_utf16();
        if units > RECORD_UNITS {
            out.push(&line[start..at]);
            (start, units) = (at, c.len_utf16());
        }
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_core::parse_rich_text;

    #[test]
    fn records_are_the_ones_notes_writes() {
        let style = |bold, size| TextStyle {
            bold,
            size,
            ..Default::default()
        };
        let runs = [
            "zwei\tdrei\nf\n\ng".into(),
            RichTextPart::Text(TextRun {
                text: "Bold",
                style: style(true, 10),
            }),
            RichTextPart::Text(TextRun {
                text: "size18",
                style: style(false, 18),
            }),
        ];
        let expected = [
            &[0x85, 0xFF, 17, 0, 1, 0, 0, 10][..],
            b"zwei\tdrei\0",
            &[0x81, 2, 0x85, 0xFF, 9, 0, 1, 0, 0, 10, b'f', 0],
            &[0x81, 2, 0x81, 2, 0x85, 0xFF, 9, 0, 1, 0, 0, 10, b'g', 0],
            &[0x85, 0xFF, 12, 0, 1, 1, 0, 10],
            b"Bold",
            &[0x85, 0xFF, 14, 0, 1, 0, 0, 18],
            b"size18",
        ];
        let items = encode_rich_text("Body", &runs).unwrap();
        assert_eq!(items, [expected.concat()]);
        // An empty field has one item without contents.
        assert_eq!(encode_rich_text("Body", &[]).unwrap(), [vec![]]);
        assert_eq!(
            encode_rich_text("Body", &["".into()]).unwrap(),
            [Vec::<u8>::new()]
        );
    }

    #[test]
    fn links_to_files_contain_a_graphic() {
        assert_eq!(ICON[..10], *b"GIF89a\x20\0\x20\0");
        assert_eq!(ICON.len() % 2, 0);
        for name in ["a.txt", "ab.txt"] {
            let link = file_reference(name.as_bytes());
            let walk = nsf_core::walk_cd(&link);
            let kinds: Vec<u8> = walk.records.iter().map(|r| r.bytes[0]).collect();
            assert_eq!(kinds, [0xA9, 0x99, 0x7D, 0x7C, 0x85, 0xAA]);
            let lengths: Vec<usize> = walk.records.iter().map(|r| r.bytes.len()).collect();
            assert_eq!(lengths[1..4], [28, 28, 10 + ICON.len()]);
            let read = parse_rich_text("Body", &[&link]);
            assert_eq!((read.unread_bytes, read.text.as_str()), (0, name));
        }
    }

    #[test]
    fn long_text_is_split_at_characters() {
        let line = "aß漢😀Ж€".repeat(9000);
        let text = format!("{line}\n{line}");
        let items = encode_rich_text("Body", &[text.as_str().into()]).unwrap();
        assert!(items.len() > 3);
        assert!(items.iter().all(|i| i.len() <= ITEM && i.len() % 2 == 0));
        for record in items.iter().flat_map(|i| nsf_core::walk_cd(i).records) {
            assert!(record.bytes.len() <= 16_128);
        }
        let values: Vec<&[u8]> = items.iter().map(Vec::as_slice).collect();
        let read = parse_rich_text("Body", &values);
        assert_eq!((read.unread_bytes, read.text), (0, text));
    }

    #[test]
    fn what_cannot_be_stored_is_refused() {
        assert!(encode_rich_text("Body", &["a\0b".into()]).is_err());
        let style = TextStyle {
            size: 0,
            ..Default::default()
        };
        assert!(encode_rich_text("Body", &[TextRun { text: "a", style }.into()]).is_err());
        let long = "x".repeat(8_000_000);
        assert!(encode_rich_text("Body", &[long.as_str().into()]).is_err());
    }

    fn encode(part: RichTextPart<'_>) -> Vec<u8> {
        let items = encode_rich_text("Body", &[part]).unwrap();
        assert_eq!(items.len(), 1);
        items.concat()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    const DATABASE: &str = "00258ED60055F63A";
    const DOCUMENT: &str = "87A4DE08A8D83F9400258ED60055F63F";

    #[test]
    fn links_are_the_ones_notes_writes() {
        // Even and odd length of the address.
        let address = |url, text| {
            let target = LinkTarget::Url(url);
            hex(&encode(RichTextPart::Link(Link { target, text })))
        };
        assert_eq!(
            address("https://example.com/a?b=1", "Beispiel"),
            "dd060000adff7eff0c002000080000000000\
             f6ff340000000000010000001a00000000000000000000000000\
             68747470733a2f2f6578616d706c652e636f6d2f613f623d3100\
             f2ff0c000000000000000000\
             adff26000b0008100000190068747470733a2f2f6578616d706c652e636f6d2f613f623d3100\
             dd06000085ff85ff10000104040a426569737069656c\
             d20801000000ff00de06000085ffae02de060000ae00"
        );
        assert_eq!(
            address("https://example.com/ab?b=1", "X"),
            "dd060000adff7eff0c002000080000000000\
             f6ff350000000000010000001b00000000000000000000000000\
             68747470733a2f2f6578616d706c652e636f6d2f61623f623d310000\
             f2ff0c000000000000000000\
             adff27000b00081000001a0068747470733a2f2f6578616d706c652e636f6d2f61623f623d310000\
             dd06000085ff85ff09000104040a5800\
             d20801000000ff00de06000085ffae02de060000ae00"
        );
        let target = LinkTarget::Document {
            database: DATABASE,
            view: Some("c18ed60055f676b1eaf3700d6f684b00"),
            document: DOCUMENT,
        };
        let text = "Hotspot";
        assert_eq!(
            hex(&encode(RichTextPart::Link(Link { target, text }))),
            "adff0c000b000800000000 0085ff08000100000a\
             92ff2d003af65500d68e2500b176f65500d68ec1004b686f0d70f3ea\
             943fd8a808dea4873ff65500d68e25000000\
             85ff0f000104040a486f7473706f7400ae02"
                .replace(' ', "")
        );
    }

    #[test]
    fn pictures_are_recognized_and_split() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR\0\0\0\x78\0\0\0\x3C\x08\x02".to_vec();
        png.resize(100_001, 7);
        // A comment in front of the frame header.
        let mut jpeg = b"\xFF\xD8\xFF\xFE\0\x05abc\xFF\xC2\0\x11\x08\0\x3C\0\x78".to_vec();
        jpeg.resize(SEGMENT, 7);
        for (data, declared, segments) in [
            (ICON, (IMAGE_GIF, 32, 32), 1),
            (&png, (IMAGE_BMP, 120, 60), 10),
            (&jpeg, (IMAGE_JPEG, 120, 60), 1),
        ] {
            assert_eq!(picture_kind(data), Some(declared));
            let picture = |size, description| {
                RichTextPart::Picture(Picture {
                    data,
                    size,
                    description,
                })
            };
            let parts = [
                "vor".into(),
                picture(Some((96, 48)), "Größe"),
                "nach".into(),
            ];
            let items = encode_rich_text("Body", &parts).unwrap();
            assert!(items.iter().all(|i| i.len() <= ITEM));
            let values: Vec<&[u8]> = items.iter().map(Vec::as_slice).collect();
            let read = parse_rich_text("Body", &values);
            assert_eq!((read.unread_bytes, read.text.as_str()), (0, "vornach"));
            assert!(read.attachments[0].complete && read.attachments[0].data == data);
            let walk = nsf_core::walk_cd(&items[0]);
            let body = |sig| {
                walk.records
                    .iter()
                    .find(|r| r.signature == sig)
                    .unwrap()
                    .body
            };
            // As Notes writes them for one by half an inch.
            assert_eq!(
                hex(body(0x99)),
                "a005d002000000000000000000000000010001000000"
            );
            assert_eq!(body(0x7D)[10..14], [segments, 0, 0, 0]);
            let real = walk.records.iter().any(|r| r.signature == 0x52);
            assert_eq!(real, declared.0 == IMAGE_BMP);
            // Each size on its own is refused.
            for size in [(0, 1), (1, 0), (4370, 1)] {
                assert!(encode_rich_text("Body", &[picture(Some(size), "")]).is_err());
            }
        }
        for bad in [
            &b""[..],
            b"BM",
            b"GIF89a",
            &png[..20],
            &jpeg[..14],
            b"GIF89a\0\0\x01\0",
        ] {
            assert_eq!(picture_kind(bad), None);
        }
        let mut long = ICON.to_vec();
        long.resize(8_000_000, 0);
        let picture = Picture {
            data: &long,
            size: None,
            description: "",
        };
        assert!(encode_rich_text("Body", &[RichTextPart::Picture(picture)]).is_err());
    }

    #[test]
    fn tables_are_the_ones_notes_writes() {
        let cells: [&[RichTextPart]; 6] = [
            &["a".into(), "b\nc".into()],
            &[],
            &["".into()],
            &["d".into()],
            &["e".into()],
            &["f".into()],
        ];
        let rows = [&cells[..3], &cells[3..]];
        let table = |widths| {
            RichTextPart::Table(Table {
                widths,
                rows: &rows,
            })
        };
        let parts = ["vor".into(), table(&[]), "nach".into(), table(&[1, 2, 1])];
        let items = encode_rich_text("Body", &parts).unwrap();
        let read = parse_rich_text("Body", &[&items[0]]);
        assert_eq!(read.unread_bytes, 0);
        assert_eq!(
            read.text,
            "vor\nab\nc\t\t\nd\te\tf\nnach\nab\nc\t\t\nd\te\tf\n"
        );
        let walk = nsf_core::walk_cd(&items[0]);
        let bodies = |signature| {
            let records = walk
                .records
                .iter()
                .filter(move |r| r.signature == signature);
            records.map(|r| hex(r.body)).collect::<Vec<_>>()
        };
        let styles = bodies(0xFF82);
        let zeros = |n| "00".repeat(n);
        assert_eq!(
            styles[0],
            format!(
                "01000000000000000000a0050000a005{}0001000000001404a0050000a005000000006400",
                zeros(42)
            )
        );
        assert_eq!(
            styles[1],
            format!(
                "02000000000000000000af05cc10af05{}0601000000000000",
                zeros(42)
            )
        );
        // Every style has a number of its own, also in the second table.
        let numbers: Vec<_> = styles.iter().map(|s| &s[..4]).collect();
        assert_eq!(numbers[3..5], ["0400", "0500"]);
        assert_eq!(numbers.len(), 8);
        assert_eq!(
            bodies(0xFFFB)[0],
            format!("010000000203{}c0c0c0008080800001{}", zeros(14), zeros(11))
        );
        assert_eq!(bodies(0xA3)[0], "a00514001400000000000300");
        let cells = bodies(0xA4);
        assert_eq!(cells[0], "0000a005e01080255502111101010000");
        assert_eq!(cells[5], "0102201c602780255502111101010000");
        // Columns of a quarter, a half and a quarter.
        assert_eq!(cells[6], "0000a005100e201c5502111101010000");
        assert_eq!(cells[7], "0001100ef01e40385502111101010000");
        assert_eq!(bodies(0xA5), ["00000000", "00000000"]);
    }

    #[test]
    fn large_tables_go_on_in_the_next_item() {
        let text = "Zelle ".repeat(20);
        let cell: &[RichTextPart] = &[text.as_str().into()];
        let row = [cell; 5];
        let rows = vec![&row[..]; MAX_ROWS];
        let table = |rows| RichTextPart::Table(Table { widths: &[], rows });
        let items = encode_rich_text("Body", &[table(&rows)]).unwrap();
        assert!(items.len() > 5 && items.iter().all(|i| i.len() <= ITEM));
        let values: Vec<&[u8]> = items.iter().map(Vec::as_slice).collect();
        let read = parse_rich_text("Body", &values);
        assert_eq!(read.unread_bytes, 0);
        let line = format!("{}\n", [text.as_str(); 5].join("\t"));
        assert_eq!(read.text, line.repeat(MAX_ROWS));

        let nested = [table(&rows[..1])];
        let wide = [cell; 65];
        for bad in [
            &[][..],
            &[&[][..]],
            &[&row[..], &row[..4]],
            &[&[&nested[..]][..]],
            &[&wide[..]],
            &vec![&row[..]; 256],
        ] {
            assert!(encode_rich_text("Body", &[table(bad)]).is_err());
        }
        for widths in [&[1, 1][..], &[1, 1, 1, 1, 400], &[0; 5]] {
            let rows = &rows[..1];
            let table = RichTextPart::Table(Table { widths, rows });
            assert!(encode_rich_text("Body", &[table]).is_err());
        }
    }

    #[test]
    fn links_are_read_with_their_targets() {
        let view = "C18ED60055F676B1EAF3700D6F684B00";
        let link = |target, text| RichTextPart::Link(Link { target, text });
        let document = |view| LinkTarget::Document {
            database: DATABASE,
            view,
            document: DOCUMENT,
        };
        let cell = [link(document(None), "ohne Ansicht")];
        let parts = [
            "vor ".into(),
            link(LinkTarget::Url("https://example.com/ü"), "Größe"),
            link(document(Some(view)), "Dokument"),
            RichTextPart::Table(Table {
                widths: &[],
                rows: &[&[&cell[..]]],
            }),
        ];
        let items = encode_rich_text("Body", &parts).unwrap();
        let read = parse_rich_text("Body", &[&items[0]]).links;
        let notes = |view: Option<&str>| nsf_core::LinkTarget::Notes {
            database: Some(DATABASE.to_owned()),
            view: view.map(str::to_owned),
            document: Some(DOCUMENT.to_owned()),
        };
        let url = "https://example.com/ü".to_owned();
        let expected = [
            ("Größe", nsf_core::LinkTarget::Url { url }),
            ("Dokument", notes(Some(view))),
            ("ohne Ansicht", notes(None)),
        ];
        let read = read.iter().map(|l| (l.text.as_str(), l.target.clone()));
        assert_eq!(read.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn invalid_links_are_refused() {
        let long = "x".repeat(MAX_ADDRESS + 1);
        let url = LinkTarget::Url;
        let document = |database, view, document| LinkTarget::Document {
            database,
            view,
            document,
        };
        for (target, text) in [
            (url(""), "a"),
            (url("https://example.com/a b"), "a"),
            (url("https://example.com/\n"), "a"),
            (url(&long), "a"),
            (url("https://example.com/"), ""),
            (url("https://example.com/"), "a\nb"),
            (document(DOCUMENT, None, DOCUMENT), "a"),
            (document(DATABASE, None, DATABASE), "a"),
            (document(DATABASE, Some(""), DOCUMENT), "a"),
            (document("+0258ED60055F63A", None, DOCUMENT), "a"),
        ] {
            let link = RichTextPart::Link(Link { target, text });
            assert!(encode_rich_text("Body", &[link]).is_err(), "{link:?}");
        }
    }
}

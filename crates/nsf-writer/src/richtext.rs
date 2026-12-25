//! Rich text as Notes stores it: a sequence of text records with a font each
//! and paragraph marks between them, spread over items of at most 32 KB. Links,
//! pictures, tables and sections are further records in this sequence.

use nsf_core::{nearest_color, Result};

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
/// Position of the version: 1 in rich text, 2 in image resources.
const GRAPHIC_VERSION: usize = 24;
const IMAGE_HEADER: [u8; 2] = [0x7D, 0x00];
const IMAGE_SEGMENT: [u8; 2] = [0x7C, 0x00];
/// Position of the flags in the header.
const IMAGE_FLAGS: usize = 20;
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
const COLOR: [u8; 2] = [0xD2, 8];
const CELL_COLOR: [u8; 2] = [0xD3, 8];
/// In a color: it is given, or left to the system.
const COLOR_GIVEN: u16 = 1;
/// A second color follows.
const COLOR_GRADIENT: u16 = 0x10;
const COLOR_DEFAULT: u16 = 9;
/// Longest address of a link, in bytes.
const MAX_ADDRESS: usize = 2000;

const SECTION_TYPE: u16 = 12;
const SECTION_TITLE: [u8; 2] = [0xAC, 0xFF];
/// A single line as the border, and the number of its color.
const SECTION_FLAGS: u32 = 0x1400_0000;
const SECTION_EXPANDED: u32 = 2;
/// The color that Notes takes if none is given.
const SECTION_COLOR: [u8; 3] = [0, 0x80, 0x80];
/// Sections inside of sections.
const MAX_SECTIONS: usize = 20;

const PARAGRAPH_STYLE: [u8; 2] = [0x82, 0xFF];
const PARAGRAPH_REFERENCE: [u8; 2] = [0x83, 4];
const TABLE_PREFIX: [u8; 2] = [0xFB, 0xFF];
/// The lines between the cells have a color.
const COLORED_LINES: u32 = 0x20;
/// The frame around a table, and what encloses it with the prefix.
const TABLE_FRAME: [u8; 2] = [0xFC, 0xFF];
const PROPERTIES_BEGIN: [u8; 6] = [0xDD, 6, 1, 0, 0xFB, 0xFF];
const PROPERTIES_END: [u8; 6] = [0xDE, 6, 1, 0, 0xFB, 0xFF];
/// Width of a shadow that Notes writes if there is none.
const NO_SHADOW: u16 = 12;
/// Begin, cell and end of a table, and of one inside of another.
const TABLE: [[u8; 2]; 3] = [[0xA3, 14], [0xA4, 18], [0xA5, 6]];
const INNER_TABLE: [[u8; 2]; 3] = [[0xCF, 14], [0xD0, 18], [0xD1, 6]];
/// In a cell that another one covers, which goes on to the right or below.
const COVERED_RIGHT: u8 = 4;
const COVERED_BELOW: u8 = 8;
const CELL_COLORED: u8 = 1;
const CELL_GRADIENT: u8 = 0x10;
const CELL_GRADIENT_RIGHT: u8 = 0x40;
/// Widest line around a cell in pixels.
const MAX_BORDER: u8 = 10;
/// Tables inside of each other. Seven were seen in templates of Notes.
const MAX_TABLES: usize = 8;
/// Limits of Notes.
const MAX_ROWS: usize = 255;
const MAX_COLUMNS: usize = 64;
/// Left edge and width of a table as stored. Notes fits it to the window.
const TABLE_LEFT: u32 = 1440;
const TABLE_WIDTH: u32 = 8640;
/// The width of a table in the unit for the shares of its columns.
const TABLE_SHARES: u32 = 28_800;
/// Space between the cells, horizontally and vertically. With 20 in both
/// directions, the client shows merged cells as separate ones.
const CELL_SPACE: [u16; 2] = [40, 60];
/// Space between the edges of a cell and its text.
const CELL_LEFT: u16 = 15;
const CELL_RIGHT: u16 = 20;
const MIN_COLUMN: u16 = 80;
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
    /// Red, green and blue; black if not given.
    pub color: Option<[u8; 3]>,
    pub highlight: Option<Highlight>,
}

/// The colors that Notes has to mark text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Highlight {
    Yellow,
    Pink,
    Blue,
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
            color: None,
            highlight: None,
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
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Table<'a> {
    /// Relative widths of the columns, one number each. Empty for equal ones.
    pub widths: &'a [u16],
    /// The cells of each row, all rows with the same number of them. A cell can
    /// have anything, up to 8 tables inside of each other.
    pub rows: &'a [&'a [&'a [RichTextPart<'a>]]],
    /// The background of each cell as red, green and blue, in rows like the
    /// cells. Empty if no cell has one.
    pub colors: &'a [&'a [Option<CellColor>]],
    /// Cells that are merged into one.
    pub merged: &'a [MergedCells],
    /// Single lines around all cells if not given.
    pub borders: TableBorders<'a>,
    /// Color of the lines around the cells as red, green and blue.
    pub line_color: Option<[u8; 3]>,
    /// A frame around the whole table, outside of the lines of its cells.
    pub frame: Option<TableFrame>,
}

/// A frame around a table. All sizes are in pixels and apply to all sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableFrame {
    pub style: FrameStyle,
    /// 0 for no line, only a shadow.
    pub width: u8,
    /// Red, green and blue.
    pub color: [u8; 3],
    /// Distance between the frame and the table.
    pub inside: u8,
    /// Distance between the frame and what is around it.
    pub outside: u8,
    /// Width of the shadow at the right and at the bottom; 0 for none.
    pub shadow: u8,
}

impl Default for TableFrame {
    /// A black line of one pixel.
    fn default() -> Self {
        Self {
            style: FrameStyle::Solid,
            width: 1,
            color: [0; 3],
            inside: 0,
            outside: 0,
            shadow: 0,
        }
    }
}

/// The line of a frame around a table.
///
/// The client draws dotted and dashed ones as a thin line next to the cells. A
/// larger width only gives them more space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameStyle {
    Solid = 1,
    Double,
    Inset,
    Outset,
    Ridge,
    Groove,
    Dotted,
    Dashed,
}

/// The background of a cell, as red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellColor {
    Solid([u8; 3]),
    /// Changes evenly from one color to the other.
    Gradient {
        from: [u8; 3],
        to: [u8; 3],
        direction: GradientDirection,
    },
}

/// Where a gradient goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientDirection {
    /// From top to bottom.
    Down,
    /// From left to right.
    Right,
}

impl From<[u8; 3]> for CellColor {
    fn from(color: [u8; 3]) -> Self {
        Self::Solid(color)
    }
}

/// How wide the lines around a cell are, in pixels from 0 (no line) to 10.
/// Neighbors share the line between them: the wider one of both applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Borders {
    pub left: u8,
    pub right: u8,
    pub top: u8,
    pub bottom: u8,
}

impl Borders {
    pub const NONE: Self = Self::all(0);
    pub const SINGLE: Self = Self::all(1);

    /// The same width on all sides.
    #[must_use]
    pub const fn all(width: u8) -> Self {
        Self {
            left: width,
            right: width,
            top: width,
            bottom: width,
        }
    }

    fn sides(self) -> [u8; 4] {
        [self.left, self.right, self.top, self.bottom]
    }
}

/// The lines of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableBorders<'a> {
    /// The same for all cells.
    All(Borders),
    /// For each cell, in the order of the rows. Merged cells have those of the
    /// first one.
    Cells(&'a [&'a [Borders]]),
}

impl Default for TableBorders<'_> {
    fn default() -> Self {
        Self::All(Borders::SINGLE)
    }
}

/// A rectangle of cells in a table that are one cell. Contents and color are
/// those of its first cell, at the top left; the others have to be empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergedCells {
    /// Row and column of the first cell, counted from 0.
    pub row: usize,
    pub column: usize,
    /// How many rows and columns the cell covers.
    pub rows: usize,
    pub columns: usize,
}

impl MergedCells {
    fn contains(&self, row: usize, column: usize) -> bool {
        (self.row..self.row + self.rows).contains(&row)
            && (self.column..self.column + self.columns).contains(&column)
    }
}

/// A part of the text that the reader can open and close. It starts a new
/// paragraph, and so does what follows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section<'a> {
    /// One line of up to 5,000 characters, without a highlight. Notes knows 240
    /// colors for it and takes the most similar one.
    pub title: TextRun<'a>,
    /// Color of the line at the title as red, green and blue.
    pub color: Option<[u8; 3]>,
    /// Is it open when the document is opened?
    pub expanded: bool,
    /// Anything, up to 20 sections inside of each other.
    pub parts: &'a [RichTextPart<'a>],
}

/// A piece of rich text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RichTextPart<'a> {
    Text(TextRun<'a>),
    Link(Link<'a>),
    Picture(Picture<'a>),
    Table(Table<'a>),
    Section(Section<'a>),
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
        style: 0,
        sections: 0,
        tables: 0,
        room: (TABLE_LEFT as u16, (TABLE_LEFT + TABLE_WIDTH) as u16),
    };
    for part in parts {
        out.part(part)?;
    }
    if out.items.len() > MAX_ITEMS {
        return Err(refuse(field, "rich text is too long (about 7 MB)"));
    }
    Ok(out.items)
}

/// The contents of an image resource, in items, and the type of the picture.
///
/// Unlike in rich text, Notes declares a PNG picture as JPEG here, with a flag
/// and no further record, and gives no size. The length of a segment does not
/// count the byte that fills it up.
pub(crate) fn encode_image_resource(
    field: &str,
    data: &[u8],
) -> Result<(Vec<Vec<u8>>, &'static str)> {
    let Some(name) = picture_name(data) else {
        return Err(refuse(field, "this is not a GIF, JPEG or PNG picture"));
    };
    let (kind, flags) = match name {
        "image/gif" => (IMAGE_GIF, 0),
        "image/jpeg" => (IMAGE_JPEG, 0),
        _ => (IMAGE_JPEG, 1),
    };
    let segment = |data: &[u8]| {
        let mut out = segment_record(data);
        out[2..6].copy_from_slice(&((10 + data.len()) as u32).to_le_bytes());
        out
    };
    let segments: Vec<Vec<u8>> = data.chunks(SEGMENT).map(segment).collect();
    let mut header = image_header(kind, 0, 0, data.len(), segments.len());
    header[IMAGE_FLAGS] = flags;
    let mut items: Vec<Vec<u8>> = segments.chunks(3).map(|s| s.concat()).collect();
    if items.len() > MAX_ITEMS {
        return Err(refuse(field, "the picture is too long (about 7 MB)"));
    }
    let mut graphic = graphic(None);
    graphic[GRAPHIC_VERSION] = 2;
    items[0].splice(..0, [graphic, header].concat());
    Ok((items, name))
}

/// The records of a field, in items.
struct Records<'a> {
    field: &'a str,
    items: Vec<Vec<u8>>,
    /// Number of paragraph styles defined so far; they are numbered from 1.
    styles: u16,
    /// The style of the current paragraph.
    style: u16,
    /// Sections around the current place.
    sections: usize,
    /// Tables around the current place, and the edges for the next one.
    tables: usize,
    room: (u16, u16),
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

    fn part(&mut self, part: &RichTextPart<'_>) -> Result<()> {
        match part {
            RichTextPart::Text(run) => self.text(run),
            RichTextPart::Link(link) => self.link(link),
            RichTextPart::Picture(picture) => self.picture(picture),
            RichTextPart::Table(table) => self.table(table),
            RichTextPart::Section(section) => self.section(section),
        }
    }

    /// The font of a text: Helvetica, attributes, number of the color, size.
    fn font(&self, style: &TextStyle) -> Result<[u8; 4]> {
        let size = style.size;
        if !(1..=250).contains(&size) {
            let detail = format!("font size {size} is not supported");
            return Err(refuse(self.field, detail));
        }
        let attributes = u8::from(style.bold)
            | u8::from(style.italic) << 1
            | u8::from(style.underline) << 2
            | u8::from(style.strikethrough) << 3;
        Ok([1, attributes, style.color.map_or(0, nearest_color), size])
    }

    fn text(&mut self, run: &TextRun<'_>) -> Result<()> {
        let font = self.font(&run.style)?;
        let highlight = match run.style.highlight {
            None => 0,
            Some(Highlight::Yellow) => 0x8000,
            Some(Highlight::Pink) => 0x4000,
            Some(Highlight::Blue) => 0x2000,
        };
        let color = match (run.style.color, highlight) {
            (None, 0) => None,
            (None, _) => Some(color_record(COLOR, COLOR_DEFAULT | highlight, [0; 3])),
            (Some(rgb), _) => Some(color_record(COLOR, COLOR_GIVEN | highlight, rgb)),
        };
        let text = run.text.replace("\r\n", "\n");
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.push(&[&PARAGRAPH]);
            }
            for piece in pieces(line) {
                let text = text_record(font, &encode_text(self.field, piece)?);
                match &color {
                    None => self.push(&[&text]),
                    Some(color) => {
                        self.push(&[&mark(BEGIN, TEXT), &text, color, &mark(END, TEXT)]);
                    }
                }
            }
        }
        Ok(())
    }

    fn section(&mut self, section: &Section<'_>) -> Result<()> {
        let title = section.title.text;
        let line = !title.is_empty() && !title.contains(char::is_control);
        if !line || pieces(title).len() > 1 || section.title.style.highlight.is_some() {
            let detail = "the title of a section has to be one line of up to 5,000 characters \
                          without a highlight";
            return Err(refuse(self.field, detail));
        }
        if self.sections == MAX_SECTIONS {
            return Err(refuse(self.field, "too many sections inside of each other"));
        }
        let color = section.color.unwrap_or(SECTION_COLOR);
        let expanded = if section.expanded {
            SECTION_EXPANDED
        } else {
            0
        };
        let mut begin = SECTION_TYPE.to_le_bytes().to_vec();
        begin.extend(LINK_FLAGS.to_le_bytes());
        begin.extend([0; 2]);
        let mut bar = (SECTION_FLAGS | expanded).to_le_bytes().to_vec();
        bar.extend(self.font(&section.title.style)?);
        bar.extend(u16::from(nearest_color(color)).to_le_bytes());
        bar.extend(encode_text(self.field, title)?);
        bar.push(0);
        let paragraph = style_reference(self.style);
        self.push(&[
            &PARAGRAPH,
            &paragraph,
            &no_text(),
            &mark(BEGIN, LINK),
            &word_record(LINK, &begin),
            &mark(BEGIN, SECTION_TITLE),
            &word_record(SECTION_TITLE, &bar),
            &color_record(COLOR, COLOR_GIVEN, color),
            &mark(END, SECTION_TITLE),
            &no_text(),
            &PARAGRAPH,
            &paragraph,
        ]);
        self.sections += 1;
        for part in section.parts {
            self.part(part)?;
        }
        self.sections -= 1;
        self.push(&[
            &LINK_END,
            &mark(END, [LINK_END[0], 0]),
            &no_text(),
            &PARAGRAPH,
            &paragraph,
        ]);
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
        if self.tables == MAX_TABLES {
            return Err(refuse(self.field, "too many tables inside of each other"));
        }
        let colors = table.colors;
        let fits = colors.len() == rows && colors.iter().all(|row| row.len() == columns);
        if !colors.is_empty() && !fits {
            let detail = "a table needs an entry for the color of each cell, or none";
            return Err(refuse(self.field, detail));
        }
        self.check_merged(table, rows, columns)?;
        let lines = self.lines(table, rows, columns)?;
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
        let (left, right) = self.room;
        let mut edges = vec![left];
        let mut sum = 0;
        for &w in widths {
            sum += u32::from(w);
            // Fits: `sum` is at most 64 times a 16-bit number.
            let offset = u64::from(right - left) * u64::from(sum) / u64::from(total);
            edges.push(left + offset as u16);
        }
        if edges.windows(2).any(|e| e[1] - e[0] < MIN_COLUMN) {
            let detail = "a table inside of another one has too many columns for its cell";
            return Err(refuse(self.field, detail));
        }
        // One style for the table, one for each column, and one for each cell
        // that covers several columns.
        let wide = table.merged.iter().filter(|m| m.columns > 1).count();
        let first_style = self.styles.checked_add(1);
        let new = self.styles.checked_add((1 + columns + wide) as u16);
        let (Some(first_style), Some(new)) = (first_style, new) else {
            return Err(refuse(self.field, "too many tables"));
        };
        self.styles = new;
        let mut wide_style = first_style + columns as u16;

        let inside = self.tables > 0;
        let [begin, cell_record, end] = if inside { INNER_TABLE } else { TABLE };
        let around = (self.style, self.room);
        let style = if inside {
            // As in the templates of Notes, there is text before the table.
            self.fill_paragraph();
            let mut style = paragraph_style(first_style, self.room, 0x0186);
            // Most inner tables in the templates of Notes have these flags.
            // Without them Notes takes the right edge for a margin.
            style.truncate(64);
            style.extend([0x54, 0x85]);
            style.resize(78, 0);
            style.extend([1, 0, 0, 0, 4, 0, 0, 0]);
            style
        } else {
            let mut style = paragraph_style(first_style, (left, 0), 0x0100);
            // Further flags and margins, as in the tables that Notes creates.
            style.truncate(64);
            style.extend([0x14, 4, 0xA0, 5, 0, 0, 0xA0, 5, 0, 0, 0, 0, 0x64, 0]);
            style
        };
        let mut flags = 1; // width by columns
        if table.line_color.is_some() {
            flags |= COLORED_LINES;
        }
        let mut prefix = flags.to_le_bytes().to_vec();
        prefix.extend([rows as u8, columns as u8]);
        prefix.extend([0; 14]);
        prefix.extend([0xC0, 0xC0, 0xC0, 0, 0x80, 0x80, 0x80, 0, 1, 0]);
        prefix.extend(table.line_color.unwrap_or_default());
        prefix.resize(40, 0);
        let mut prefix = word_record(TABLE_PREFIX, &prefix);
        if let Some(frame) = &table.frame {
            prefix = [
                &PROPERTIES_BEGIN[..],
                &prefix,
                &frame_record(frame),
                &PROPERTIES_END,
            ]
            .concat();
        }
        let mut begin = begin.to_vec();
        for value in [left, CELL_SPACE[0], CELL_SPACE[1], 0, 0, 3] {
            begin.extend(value.to_le_bytes());
        }
        self.push(&[
            &PARAGRAPH,
            &word_record(PARAGRAPH_STYLE, &style),
            &style_reference(first_style),
            &prefix,
            &begin,
        ]);
        self.tables += 1;
        let mut defined = vec![false; columns];
        for r in 0..rows {
            for c in 0..columns {
                let merged = table.merged.iter().find(|m| m.contains(r, c));
                // Notes keeps the contents of merged cells in the last one.
                let first = merged.map_or((r, c), |m| (m.row, m.column));
                let goes_right = merged.is_some_and(|m| c + 1 < m.column + m.columns);
                let goes_below = merged.is_some_and(|m| r + 1 < m.row + m.rows);
                let shown = merged.filter(|_| !goes_right && !goes_below);
                let left = edges[shown.map_or(c, |m| m.column)];
                let right = edges[c + 1];
                let share = u64::from(TABLE_SHARES) * u64::from(widths[c]) / u64::from(total);
                let mut record = cell_record.to_vec();
                record.extend([r as u8, c as u8]);
                for value in [left, right, share as u16] {
                    record.extend(value.to_le_bytes());
                }
                let color = colors.get(first.0).and_then(|row| row[first.1]);
                let (number, colored) = match color {
                    None => (0, 0),
                    Some(CellColor::Solid(color)) => (nearest_color(color), CELL_COLORED),
                    Some(CellColor::Gradient {
                        from, direction, ..
                    }) => {
                        let direction = match direction {
                            GradientDirection::Down => 0,
                            GradientDirection::Right => CELL_GRADIENT_RIGHT,
                        };
                        (
                            nearest_color(from),
                            CELL_COLORED | CELL_GRADIENT | direction,
                        )
                    }
                };
                let mut flags = 2 | colored;
                if goes_below {
                    flags |= COVERED_BELOW;
                } else if goes_right {
                    flags |= COVERED_RIGHT;
                }
                let sides = lines[first.0 * columns + first.1];
                // Older versions know no lines wider than two pixels.
                let old = (0..4).map(|i| sides[i].min(2) << (2 * i)).sum();
                let [left_right, top_bottom] = [0, 2].map(|i| sides[i] | sides[i + 1] << 4);
                record.extend([old, flags, left_right, top_bottom]);
                let (high, broad) = shown.map_or((1, 1), |m| (m.rows, m.columns));
                record.extend([high as u8, broad as u8, number, 0]);
                // A table in the cell goes up to its right edge.
                self.room = (left + CELL_LEFT, right);
                let define = if broad > 1 {
                    wide_style += 1;
                    self.style = wide_style;
                    true
                } else {
                    self.style = first_style + 1 + c as u16;
                    !std::mem::replace(&mut defined[c], true)
                };
                let mut definition = Vec::new();
                if define {
                    let margins = (left + CELL_LEFT, right - CELL_RIGHT);
                    let body = paragraph_style(self.style, margins, 0x0106);
                    definition = word_record(PARAGRAPH_STYLE, &body);
                }
                let reference = style_reference(self.style);
                self.push(&[&record, &PARAGRAPH, &definition, &reference]);
                let cell = match goes_right || goes_below {
                    true => &[],
                    false => table.rows[first.0][first.1],
                };
                for part in cell {
                    self.part(part)?;
                }
                // The last paragraph has text, if only an empty one.
                self.fill_paragraph();
                if let Some(color) = color {
                    self.push(&[&cell_color_record(color)]);
                }
            }
        }
        self.tables -= 1;
        (self.style, self.room) = around;
        let end = [&end[..], &[0; 4]].concat();
        self.push(&[&end, &PARAGRAPH, &style_reference(self.style)]);
        Ok(())
    }

    /// Add an empty text if a paragraph has only begun.
    fn fill_paragraph(&mut self) {
        let last = self.items.last().expect("there is an item");
        if last.ends_with(&style_reference(self.style)) {
            self.push(&[&no_text()]);
        }
    }

    /// The widths of the lines on the left, right, top and bottom of each cell,
    /// for merged cells at the first one. Like in Notes, both cells next to a
    /// line get its width: the client does not show a line that only the left
    /// or upper cell has.
    fn lines(&self, table: &Table<'_>, rows: usize, columns: usize) -> Result<Vec<[u8; 4]>> {
        const LEFT: usize = 0;
        const RIGHT: usize = 1;
        const TOP: usize = 2;
        const BOTTOM: usize = 3;
        let given = match table.borders {
            TableBorders::All(borders) => vec![borders.sides(); rows * columns],
            TableBorders::Cells(cells) => {
                if cells.len() != rows || cells.iter().any(|row| row.len() != columns) {
                    let detail = "a table needs an entry for the borders of each cell";
                    return Err(refuse(self.field, detail));
                }
                let cells = cells.iter().flat_map(|row| row.iter());
                cells.map(|borders| borders.sides()).collect()
            }
        };
        if given.iter().flatten().any(|&width| width > MAX_BORDER) {
            return Err(refuse(self.field, "a border has at most 10 pixels"));
        }
        let mut first: Vec<usize> = (0..rows * columns).collect();
        for m in table.merged {
            for r in m.row..m.row + m.rows {
                for c in m.column..m.column + m.columns {
                    first[r * columns + c] = m.row * columns + m.column;
                }
            }
        }
        let mut lines = given.clone();
        let mut share = |(a, side): (usize, usize), (b, other): (usize, usize)| {
            if a != b {
                let width = given[a][side].max(given[b][other]);
                lines[a][side] = lines[a][side].max(width);
                lines[b][other] = lines[b][other].max(width);
            }
        };
        for (cell, &here) in first.iter().enumerate() {
            if (cell + 1) % columns != 0 {
                share((here, RIGHT), (first[cell + 1], LEFT));
            }
            if let Some(&below) = first.get(cell + columns) {
                share((here, BOTTOM), (below, TOP));
            }
        }
        Ok(lines)
    }

    fn check_merged(&self, table: &Table<'_>, rows: usize, columns: usize) -> Result<()> {
        let mut covered = vec![false; rows * columns];
        for m in table.merged {
            let fits = |start: usize, count: usize, all: usize| {
                count > 0 && start.checked_add(count).is_some_and(|end| end <= all)
            };
            let inside = fits(m.row, m.rows, rows) && fits(m.column, m.columns, columns);
            if !inside || m.rows * m.columns < 2 {
                let detail = "merged cells have to be at least two, all of them in the table";
                return Err(refuse(self.field, detail));
            }
            for r in m.row..m.row + m.rows {
                for c in m.column..m.column + m.columns {
                    if std::mem::replace(&mut covered[r * columns + c], true) {
                        return Err(refuse(self.field, "a cell is merged twice"));
                    }
                    if (r, c) != (m.row, m.column) && !is_blank(table.rows[r][c]) {
                        let detail = "of merged cells, only the first one can have contents";
                        return Err(refuse(self.field, detail));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Is there nothing to see in a cell?
fn is_blank(cell: &[RichTextPart<'_>]) -> bool {
    let empty = |p: &RichTextPart<'_>| matches!(p, RichTextPart::Text(t) if t.text.is_empty());
    cell.iter().all(empty)
}

/// A record with a 16-bit length.
fn frame_record(frame: &TableFrame) -> Vec<u8> {
    let (style, color) = match frame.width {
        0 => (0, [0; 6]),
        _ => {
            let [r, g, b] = frame.color;
            (frame.style as u16, [1, 0, r, g, b, 0])
        }
    };
    let (has_shadow, shadow) = match frame.shadow {
        0 => (0, NO_SHADOW),
        width => (1, width.into()),
    };
    let mut words = vec![0, 0, style];
    words.extend([u16::from(frame.width); 4]);
    words.extend([0, 0, has_shadow, shadow]);
    words.extend([u16::from(frame.inside); 4]);
    words.extend([u16::from(frame.outside); 4]);
    let mut body: Vec<u8> = words.into_iter().flat_map(u16::to_le_bytes).collect();
    body.extend(color);
    body.resize(54, 0);
    word_record(TABLE_FRAME, &body)
}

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

fn cell_color_record(color: CellColor) -> Vec<u8> {
    match color {
        CellColor::Solid(color) => color_record(CELL_COLOR, COLOR_GIVEN, color),
        CellColor::Gradient { from, to, .. } => {
            let mut record = color_record(CELL_COLOR, COLOR_GIVEN | COLOR_GRADIENT, from);
            record.extend(&color_record(CELL_COLOR, COLOR_GIVEN, to)[2..]);
            record[1] = record.len() as u8;
            record
        }
    }
}

fn color_record(signature: [u8; 2], flags: u16, [red, green, blue]: [u8; 3]) -> Vec<u8> {
    let [low, high] = flags.to_le_bytes();
    [&signature[..], &[low, high, red, green, blue, 0]].concat()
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

/// The MIME type of a GIF, JPEG or PNG picture.
pub(crate) fn picture_name(data: &[u8]) -> Option<&'static str> {
    picture_kind(data).map(|(kind, ..)| match kind {
        IMAGE_GIF => "image/gif",
        IMAGE_JPEG => "image/jpeg",
        _ => "image/png",
    })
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
        let empty: [Vec<u8>; 1] = [vec![]];
        assert_eq!(encode_rich_text("Body", &[]).unwrap(), empty);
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
                ..Table::default()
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
        assert_eq!(bodies(0xA3)[0], "a00528003c00000000000300");
        let cells = bodies(0xA4);
        assert_eq!(cells[0], "0000a005e01080255502111101010000");
        assert_eq!(cells[5], "0102201c602780255502111101010000");
        // Columns of a quarter, a half and a quarter.
        assert_eq!(cells[6], "0000a005100e201c5502111101010000");
        assert_eq!(cells[7], "0001100ef01e40385502111101010000");
        assert_eq!(bodies(0xA5), ["00000000", "00000000"]);
    }

    fn run(text: &str, style: TextStyle) -> RichTextPart<'_> {
        TextRun { text, style }.into()
    }

    #[test]
    fn colors_are_the_ones_notes_writes() {
        let style = |color, highlight| TextStyle {
            color,
            highlight,
            ..Default::default()
        };
        let group = |font: &str, text: &str, color: &str| {
            format!("dd06000085ff85ff0900{font}{text}00d208{color}de06000085ff")
        };
        let orange = Some([0xFF, 0x80, 0]);
        assert_eq!(
            hex(&encode(run("a", style(orange, None)))),
            group("0100720a", "61", "0100ff800000")
        );
        assert_eq!(
            hex(&encode(run("a", style(orange, Some(Highlight::Pink))))),
            group("0100720a", "61", "0140ff800000")
        );
        assert_eq!(
            hex(&encode(run("a", style(None, Some(Highlight::Yellow))))),
            group("0100000a", "61", "098000000000")
        );

        let cell: &[RichTextPart] = &["c".into()];
        let row = [cell, cell];
        let rows = [&row[..]];
        let table = |colors| Table {
            rows: &rows,
            colors,
            ..Table::default()
        };
        let colors = [&[orange.map(CellColor::Solid), None][..]];
        let bytes = encode(RichTextPart::Table(table(&colors)));
        let records = nsf_core::walk_cd(&bytes).records;
        let bodies = |signature| {
            let records = records.iter().filter(move |r| r.signature == signature);
            records.map(|r| hex(r.body)).collect::<Vec<_>>()
        };
        assert!(bodies(0xA4)[0].ends_with("5503111101017200"));
        assert!(bodies(0xA4)[1].ends_with("5502111101010000"));
        assert_eq!(bodies(0xD3), ["0100ff800000"]);
        for wrong in [
            &[&[orange.map(CellColor::Solid)][..]][..],
            &[&[None, None], &[None, None]],
        ] {
            let table = [RichTextPart::Table(table(wrong))];
            assert!(encode_rich_text("Body", &table).is_err());
        }
    }

    #[test]
    fn sections_are_the_ones_notes_writes() {
        let section = |text, parts, expanded| Section {
            title: TextRun {
                text,
                style: TextStyle::default(),
            },
            color: None,
            expanded,
            parts,
        };
        let parts = ["in".into()];
        let bytes = encode(RichTextPart::Section(section("Plain", &parts, false)));
        // The same as the DXL import creates, but for the style.
        let empty = "85ff08000100000a";
        let paragraph = "810283040000";
        assert_eq!(
            hex(&bytes),
            [
                paragraph,
                empty,
                "dd060000adffadff0c000c00080000000000dd060000acff",
                "acff1400000000140100000a0d00506c61696e00d2080100008080 00de060000acff",
                empty,
                paragraph,
                "85ff0a000100000a696e",
                "ae02de060000ae00",
                empty,
                paragraph,
            ]
            .concat()
            .replace(' ', "")
        );

        // Text after a section in a cell keeps the style of the cell.
        let table = Table {
            rows: &[&[&[RichTextPart::Section(section("s", &parts, true))]]],
            ..Table::default()
        };
        let inside = [RichTextPart::Table(table)];
        let outer = [RichTextPart::Section(section("o", &inside, true))];
        let items = encode_rich_text("Body", &outer).unwrap();
        let records = nsf_core::walk_cd(&items[0]).records;
        let styles = records.iter().filter(|r| r.signature == 0x83);
        let styles: Vec<u8> = styles.map(|r| r.body[0]).collect();
        assert_eq!(styles, [0, 0, 1, 2, 2, 2, 2, 0, 0]);
        let read = parse_rich_text("Body", &[&items[0]]);
        assert_eq!(read.unread_bytes, 0);

        // A table in a section in a cell is an inner one.
        let table = Table {
            rows: &[&[&outer]],
            ..Table::default()
        };
        let items = encode_rich_text("Body", &[RichTextPart::Table(table)]).unwrap();
        assert_eq!(count(&items[0], 0xCF), 1);
        for title in ["", "a\nb"] {
            let section = RichTextPart::Section(section(title, &[], true));
            assert!(encode_rich_text("Body", &[section]).is_err());
        }
        fn nested(depth: usize, parts: &[RichTextPart<'_>]) -> bool {
            if depth == 0 {
                return encode_rich_text("Body", parts).is_ok();
            }
            let section = Section {
                title: "x".into(),
                color: None,
                expanded: false,
                parts,
            };
            nested(depth - 1, &[RichTextPart::Section(section)])
        }
        assert!(nested(MAX_SECTIONS, &[]));
        assert!(!nested(MAX_SECTIONS + 1, &[]));
    }

    /// The bodies of the records with this signature.
    fn records(bytes: &[u8], signature: u16) -> Vec<String> {
        let walk = nsf_core::walk_cd(bytes);
        let all = walk.records.iter().filter(|r| r.signature == signature);
        all.map(|r| hex(r.body)).collect()
    }

    fn count(bytes: &[u8], signature: u16) -> usize {
        records(bytes, signature).len()
    }

    #[test]
    fn merged_cells_are_the_ones_notes_writes() {
        let merged = |row, column, rows, columns| MergedCells {
            row,
            column,
            rows,
            columns,
        };
        let [a, b, c]: [[RichTextPart; 1]; 3] = [["a".into()], ["b".into()], ["c".into()]];
        let rows: &[&[&[RichTextPart]]] = &[&[&a, &b, &c], &[&a, &c, &[]], &[&b, &[], &[]]];
        let table = |merged| {
            let table = Table {
                rows,
                merged,
                ..Table::default()
            };
            encode_rich_text("Body", &[RichTextPart::Table(table)])
        };
        let block = [merged(1, 1, 2, 2)];
        let items = table(&block).unwrap();
        let cells = records(&items[0], 0xA4);
        assert_eq!(cells[4], "0101e010201c8025550a111101010000");
        assert_eq!(cells[5], "0102201c60278025550a111101010000");
        assert_eq!(cells[7], "0201e010201c80255506111101010000");
        // The last one has the contents and reaches from the first column on.
        assert_eq!(cells[8], "0202e010602780255502111102020000");
        let read = parse_rich_text("Body", &[&items[0]]);
        assert_eq!(read.unread_bytes, 0);
        assert_eq!(read.text, "a\tb\tc\na\t\t\nb\t\tc\n");
        // It has a style of its own with the margins of all its columns.
        let styles = records(&items[0], 0xFF82);
        assert_eq!(styles.len(), 5);
        assert!(styles[4].starts_with("05000000000000000000ef104c27ef10"));

        for bad in [
            &[merged(1, 1, 2, 3)][..],
            &[merged(1, 1, 1, 1)],
            &[merged(1, 1, 0, 2)],
            &[merged(usize::MAX, 1, 2, 2)],
            // Contents in a cell that is not the first one.
            &[merged(0, 0, 1, 2)],
            &[merged(1, 1, 2, 2), merged(1, 2, 2, 1)],
        ] {
            assert!(table(bad).is_err());
        }

        // All the cells have the color of the first one.
        let table = Table {
            rows: &[&[&a, &[]]],
            colors: &[&[Some([255, 128, 0].into()), None]],
            merged: &[merged(0, 0, 1, 2)],
            ..Table::default()
        };
        let items = encode_rich_text("Body", &[RichTextPart::Table(table)]).unwrap();
        assert_eq!(records(&items[0], 0xD3), ["0100ff800000"; 2]);
    }

    #[test]
    fn borders_and_gradients_are_the_ones_notes_writes() {
        fn encode(colors: &[&[Option<CellColor>]], borders: TableBorders<'_>) -> Result<Vec<u8>> {
            let table = Table {
                rows: &[&[&["a".into()], &["b".into()]]],
                colors,
                borders,
                ..Table::default()
            };
            Ok(encode_rich_text("Body", &[RichTextPart::Table(table)])?.remove(0))
        }
        // Borders, flags, borders again.
        let looks = |bytes: &[u8]| -> Vec<String> {
            let cells = records(bytes, 0xA4);
            cells.iter().map(|c| c[16..24].to_owned()).collect()
        };
        let all = |width| encode(&[], TableBorders::All(Borders::all(width)));
        assert_eq!(looks(&all(0).unwrap()), ["00020000"; 2]);
        assert_eq!(looks(&all(1).unwrap()), ["55021111"; 2]);
        assert_eq!(looks(&all(3).unwrap()), ["aa023333"; 2]);
        assert_eq!(looks(&all(10).unwrap()), ["aa02aaaa"; 2]);
        assert!(all(11).is_err());
        let sides = Borders {
            left: 4,
            right: 2,
            top: 1,
            bottom: 3,
        };
        let below = Borders {
            bottom: 1,
            ..Borders::NONE
        };
        let cells = [&[sides, below][..]];
        let bytes = encode(&[], TableBorders::Cells(&cells)).unwrap();
        // The line between them has the two pixels of the first one.
        assert_eq!(looks(&bytes), ["9a022431", "42020210"]);
        for bad in [&[][..], &[&[sides][..]], &[cells[0], cells[0]]] {
            assert!(encode(&[], TableBorders::Cells(bad)).is_err());
        }

        let gradient = |direction| CellColor::Gradient {
            from: [255, 128, 0],
            to: [0, 128, 255],
            direction,
        };
        let [down, right] = [GradientDirection::Down, GradientDirection::Right].map(gradient);
        let colors = [&[Some(down), Some(right)][..]];
        let bytes = encode(&colors, TableBorders::default()).unwrap();
        assert_eq!(looks(&bytes), ["55131111", "55531111"]);
        assert_eq!(records(&bytes, 0xD3), ["1100ff80000001000080ff00"; 2]);
        let read = parse_rich_text("Body", &[&bytes]);
        assert_eq!((read.unread_bytes, read.text.as_str()), (0, "a\tb\n"));
    }

    #[test]
    fn frames_are_the_ones_notes_writes() {
        let encode = |line_color, frame| {
            let table = Table {
                rows: &[&[&["a".into()], &["b".into()]]],
                line_color,
                frame,
                ..Table::default()
            };
            let items = encode_rich_text("Body", &[RichTextPart::Table(table)]);
            items.unwrap().remove(0)
        };
        let plain = encode(None, None);
        assert_eq!(records(&plain, 0xFFFC), [""; 0]);
        assert_eq!(records(&plain, 0xDD), [""; 0]);
        let bytes = encode(Some([0, 128, 255]), None);
        let prefix = &records(&bytes, 0xFFFB)[0];
        assert_eq!(
            (&prefix[..8], &prefix[56..68]),
            ("21000000", "01000080ff00")
        );

        let frame = TableFrame {
            style: FrameStyle::Dashed,
            width: 3,
            color: [255, 128, 0],
            ..TableFrame::default()
        };
        let bytes = encode(None, Some(frame));
        assert_eq!(records(&bytes, 0xDD), ["0100fbff"]);
        assert_eq!(records(&bytes, 0xDE), ["0100fbff"]);
        let none = "0".repeat(32);
        let expected = format!(
            "0000000008000300030003000300{}00000c00{none}0100ff800000{}",
            "0".repeat(8),
            "0".repeat(20)
        );
        assert_eq!(records(&bytes, 0xFFFC), [expected]);
        let read = parse_rich_text("Body", &[&bytes]);
        assert_eq!((read.unread_bytes, read.text.as_str()), (0, "a\tb\n"));

        // Only a shadow, and distances.
        let frame = TableFrame {
            width: 0,
            shadow: 7,
            inside: 4,
            outside: 5,
            ..TableFrame::default()
        };
        let bytes = encode(None, Some(frame));
        let expected = format!(
            "{}01000700{}{}{}",
            "0".repeat(36),
            "0400".repeat(4),
            "0500".repeat(4),
            "0".repeat(32)
        );
        assert_eq!(records(&bytes, 0xFFFC), [expected]);
    }

    #[test]
    fn neighbors_share_the_wider_line() {
        let empty: &[RichTextPart] = &[];
        let row = [empty; 2];
        let left = |left| Borders {
            left,
            ..Borders::NONE
        };
        let below = Borders {
            bottom: 3,
            ..Borders::NONE
        };
        // The first column is one cell; to its right, only the lower cell has
        // a line on the left, and the upper one a line below.
        let table = Table {
            rows: &[&row, &row],
            borders: TableBorders::Cells(&[&[left(1), below], &[left(9), left(2)]]),
            merged: &[MergedCells {
                row: 0,
                column: 0,
                rows: 2,
                columns: 1,
            }],
            ..Table::default()
        };
        let items = encode_rich_text("Body", &[RichTextPart::Table(table)]).unwrap();
        let cells = records(&items[0], 0xA4);
        // Left, right, top, bottom.
        let sides = |cell: &String| -> Vec<u8> {
            let digits = [21, 20, 23, 22].map(|i| cell.as_bytes()[i] - b'0');
            digits.to_vec()
        };
        let sides: Vec<_> = cells.iter().map(sides).collect();
        assert_eq!(sides[0], [1, 2, 0, 0]);
        assert_eq!(sides[1], [0, 0, 0, 3]);
        assert_eq!(sides[2], [1, 2, 0, 0]);
        assert_eq!(sides[3], [2, 0, 3, 0]);
    }

    #[test]
    fn inner_tables_are_the_ones_notes_writes() {
        fn table<'a>(rows: &'a [&'a [&'a [RichTextPart<'a>]]]) -> RichTextPart<'a> {
            RichTextPart::Table(Table {
                rows,
                ..Table::default()
            })
        }
        let [i1, i2, a]: [[RichTextPart; 1]; 3] = [["i1".into()], ["i2".into()], ["a".into()]];
        let inner: &[&[&[RichTextPart]]] = &[&[&i1, &i2]];
        let cell = ["vor".into(), table(inner), "nach".into()];
        let items = encode_rich_text("Body", &[table(&[&[&a, &cell]])]).unwrap();
        let bytes = &items[0];
        assert_eq!(count(bytes, 0xA3), 1);
        // From 15 twips inside the cell up to its right edge.
        assert_eq!(records(bytes, 0xCF), ["8f1628003c00000000000300"]);
        assert_eq!(
            records(bytes, 0xD0),
            [
                "00008f16f71e40385502111101010000",
                "0001f71e602740385502111101010000"
            ]
        );
        assert_eq!(records(bytes, 0xD1), ["00000000"]);
        // The text after it has the style of the cell again.
        let styles = records(bytes, 0x83).concat();
        assert_eq!(styles, "01000200030004000500060003000000");
        let read = parse_rich_text("Body", &[bytes]);
        assert_eq!(read.unread_bytes, 0);

        // A cell with only a table begins and ends with an empty text.
        let only = [table(inner)];
        let items = encode_rich_text("Body", &[table(&[&[&only]])]).unwrap();
        assert_eq!(count(&items[0], 0xFF85), 4);

        fn deep(depth: usize, part: RichTextPart<'_>) -> bool {
            if depth == 0 {
                return encode_rich_text("Body", &[part]).is_ok();
            }
            let cell = [part];
            let table = Table {
                rows: &[&[&cell]],
                ..Table::default()
            };
            deep(depth - 1, RichTextPart::Table(table))
        }
        assert!(deep(MAX_TABLES, "x".into()));
        assert!(!deep(MAX_TABLES + 1, "x".into()));

        // 64 columns do not fit into a cell of a table with 64 columns.
        let wide = [&a[..]; MAX_COLUMNS];
        let wide_rows = [&wide[..]];
        let wide = [table(&wide_rows)];
        assert!(encode_rich_text("Body", &wide).is_ok());
        let mut row = [&a[..]; MAX_COLUMNS];
        row[0] = &wide;
        assert!(encode_rich_text("Body", &[table(&[&row])]).is_err());
    }

    #[test]
    fn large_tables_go_on_in_the_next_item() {
        let text = "Zelle ".repeat(20);
        let cell: &[RichTextPart] = &[text.as_str().into()];
        let row = [cell; 5];
        let rows = vec![&row[..]; MAX_ROWS];
        let table = |rows| {
            RichTextPart::Table(Table {
                rows,
                ..Table::default()
            })
        };
        let items = encode_rich_text("Body", &[table(&rows)]).unwrap();
        assert!(items.len() > 5 && items.iter().all(|i| i.len() <= ITEM));
        let values: Vec<&[u8]> = items.iter().map(Vec::as_slice).collect();
        let read = parse_rich_text("Body", &values);
        assert_eq!(read.unread_bytes, 0);
        let line = format!("{}\n", [text.as_str(); 5].join("\t"));
        assert_eq!(read.text, line.repeat(MAX_ROWS));

        let wide = [cell; 65];
        for bad in [
            &[][..],
            &[&[][..]],
            &[&row[..], &row[..4]],
            &[&wide[..]],
            &vec![&row[..]; 256],
        ] {
            assert!(encode_rich_text("Body", &[table(bad)]).is_err());
        }
        for widths in [&[1, 1][..], &[1, 1, 1, 1, 400], &[0; 5]] {
            let rows = &rows[..1];
            let table = RichTextPart::Table(Table {
                widths,
                rows,
                ..Table::default()
            });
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
                rows: &[&[&cell[..]]],
                ..Table::default()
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

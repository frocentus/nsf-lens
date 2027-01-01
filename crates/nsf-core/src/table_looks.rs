//! The tables in forms and pages: what Designer has in their properties, and the
//! look of their cells.

use std::collections::HashMap;
use std::fmt;

use crate::colors::color_by_number;
use crate::text_styles::{
    color_number, color_text, parse_color, parse_twips, twips_text, FontStyle,
};
use crate::{decode_lmbcs, encode_lmbcs};

/// The records in front of a table: the table, more about it, its frame, the image of the
/// frame, and attributes for HTML.
pub const PREFIX: u16 = 0xFFFB;
pub const MORE: u16 = 0xFF5C;
pub const FRAME: u16 = 0xFFFC;
pub const FRAME_IMAGE: u16 = 0xFF5B;
pub const TABLE_HTML: u16 = 0xFF7A;
/// Behind the beginning of the table, or in a cell.
pub const TIMER: u16 = 0xE1;
pub const HEIGHT: u16 = 0xE2;
/// Behind the contents of a cell: the names of its row, and its look.
pub const ROW_TEXTS: u16 = 0xFFE3;
pub const CELL_COLOR: u16 = 0xD3;
pub const CELL_IMAGE: u16 = 0xFF78;
pub const IMAGE_REPEAT: u16 = 0xFFEE;
pub const CELL_HEADER: u16 = 0x57;
pub const TRANSITION: u16 = 0xFFE8;
pub const CELL_HTML: u16 = 0xFF7B;

/// All that come behind the contents of a cell.
pub const CELL_LOOKS: [u16; 8] = [
    HEIGHT,
    ROW_TEXTS,
    TRANSITION,
    CELL_COLOR,
    CELL_IMAGE,
    IMAGE_REPEAT,
    CELL_HEADER,
    CELL_HTML,
];

// In the record `PREFIX`.
const FLAGS: usize = 0;
const FIXED_COLUMNS: usize = 6;
const DISPLAY: usize = 14;
const MIN_HEIGHT: usize = 16;
const COLORS: [usize; 2] = [20, 24];
const LINE_COLOR: usize = 28;
const ID_SIZE: usize = 34;
const PREFIX_SIZE: usize = 40;
// In the record that begins the table.
const LEFT: usize = 0;
const SPACES: [usize; 2] = [2, 4];
const OWN_SPACES: [usize; 2] = [6, 8];
const TABLE_FLAGS: usize = 10;
const BEGIN_SIZE: usize = 12;
/// The space between columns and rows, if none is set.
const USUAL_SPACES: [u16; 2] = [40, 60];
const SHARES: u16 = 1;
const PATTERN: u16 = 0x6F80;
const ONE_ROW: u16 = 0x40;
const FLOWS: u16 = 0x8000;
// In the record `MORE`.
const EQUAL_TABS: usize = 8;
const FIRST_TAB: usize = 10;
const TAB_FONT_SIZE: usize = 36;
const TAB_FONT: usize = 44;
const TAB_RGB: usize = 48;
const TAB_COLOR: usize = 52;
const MORE_SIZE: usize = 58;
// In the record `FRAME`.
const FRAME_STYLE: usize = 4;
const FRAME_WIDTHS: usize = 6;
const SHADOW: usize = 18;
const SHADOW_WIDTH: usize = 20;
const INSIDE: usize = 22;
const OUTSIDE: usize = 30;
const FRAME_COLOR: usize = 38;
const FRAME_SIZE: usize = 54;
const USUAL_SHADOW: u16 = 12;

/// All shares of the columns together.
pub const WHOLE: u32 = 28_800;

/// Bits in the flags of `PREFIX` and of the table.
const WIDTHS: [(&str, u32, u16); 5] = [
    ("fixed width", 0, 0),
    ("fixed width at the center", 0, 0x1000),
    ("fixed width at the right", 0, 0x20),
    ("between the margins", 1, 0),
    ("as wide as the window", 0x41, 0),
];
const WIDTH_BITS: (u32, u16) = (0x41, 0x1020);
/// How rows are shown: a number, and bits in the flags of `PREFIX`.
const DISPLAYS: [(&str, u16, u32); 11] = [
    ("tabs", 4, 0),
    ("tabs at the left", 4, 0x100),
    ("tabs at the bottom", 4, 0x200),
    ("tabs at the right", 4, 0x400),
    ("tabs by a field", 5, 0x88),
    ("captions", 8, 0),
    ("row by a field", 5, 8),
    ("next row by a click", 1, 0),
    ("next row by time", 2, 0),
    ("next row by time once", 3, 0),
    ("next row by a click with transition", 6, 0),
];
const DISPLAY_BITS: u32 = 0x788;
const EQUAL: &str = "tabs of equal width";
const OTHERS: [(&str, u32); 2] = [("text around it", 2), ("spacing of Notes 4", 0x10)];
const TEXT_FLOWS: &str = "text goes on in the next cell";
/// Which cells have the first of the two colors.
const PATTERNS: [(&str, u16); 8] = [
    ("every second row", 0x0800),
    ("every second column", 0x0400),
    ("left column and top row", 0x0080),
    ("left column", 0x0200),
    ("right column and top row", 0x2000),
    ("right column", 0x4000),
    ("top row", 0x0100),
    ("", 0x6F80),
];
const LINE_STYLES: [(&str, u16); 2] = [("ridge", 8), ("groove", 4)];
const FRAME_STYLES: [&str; 9] = [
    "none", "solid", "double", "inset", "outset", "ridge", "groove", "dotted", "dashed",
];
/// The name of a table for HTML, and for the field with the row that it shows.
pub const HTML_ID: &str = "HTML id";
pub(crate) const HTML_KEYS: [&str; 5] = [
    HTML_ID,
    "HTML class",
    "HTML style",
    "HTML title",
    "HTML attributes",
];
const HTML_SIZE: usize = 22;
/// The text of a row, and which one it is.
const ROW_TEXT: usize = 128;
const ROW_KIND: usize = 134;

fn word(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn put_word(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

/// Widths in twips.
fn size(text: &str) -> Result<u16, String> {
    let twips = text.trim().strip_suffix("cm").and_then(parse_twips);
    twips.ok_or_else(|| format!("'{text}' is no size; an example is '0.5cm'"))
}

/// One to four numbers of pixels, from the top clockwise, as in HTML. The records have
/// them as top, left, bottom, right.
fn sides_text(sides: [u16; 4]) -> String {
    let [top, right, bottom, left] = sides;
    let shown = match () {
        () if top == right && right == bottom && bottom == left => &sides[..1],
        () if top == bottom && right == left => &sides[..2],
        () if right == left => &sides[..3],
        () => &sides[..],
    };
    let shown = shown.iter().map(|n| format!("{n}px"));
    shown.collect::<Vec<_>>().join(" ")
}

fn parse_sides(text: &str, most: u16) -> Option<[u16; 4]> {
    let sides = text.split(' ').filter(|p| !p.is_empty());
    let sides = sides.map(|p| p.strip_suffix("px").unwrap_or(p).parse().ok());
    let sides: Vec<u16> = sides.collect::<Option<_>>()?;
    let sides = match *sides.as_slice() {
        [all] => [all; 4],
        [top, right] => [top, right, top, right],
        [top, right, bottom] => [top, right, bottom, right],
        [top, right, bottom, left] => [top, right, bottom, left],
        _ => return None,
    };
    sides.iter().all(|s| *s <= most).then_some(sides)
}

fn read_sides(data: &[u8], at: usize) -> [u16; 4] {
    [0, 6, 4, 2].map(|i| word(data, at + i))
}

fn put_sides(data: &mut [u8], at: usize, sides: [u16; 4]) {
    for (i, side) in [0, 6, 4, 2].into_iter().zip(sides) {
        put_word(data, at + i, side);
    }
}

/// `01 00 red green blue 00`.
fn exact(color: [u8; 3]) -> [u8; 6] {
    [1, 0, color[0], color[1], color[2], 0]
}

fn exact_color(data: &[u8]) -> Option<[u8; 3]> {
    match *data {
        [flags, _, red, green, blue, ..] if flags & 1 != 0 => Some([red, green, blue]),
        _ => None,
    }
}

fn color(text: &str) -> Result<[u8; 3], String> {
    parse_color(text).flatten().ok_or_else(|| {
        format!("'{text}' is no color; use a name such as 'light gray', or '#f0f0f0'")
    })
}

/// A column of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableColumn {
    /// In twips, when the table was last shown.
    pub width: u16,
    /// Its part of the table, of [`WHOLE`], if it is not always the same width.
    pub share: Option<u16>,
    /// Whether it is as wide as its contents.
    pub fits: bool,
}

impl fmt::Display for TableColumn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.fits {
            write!(f, "fitted ")?;
        }
        match self.share {
            Some(share) => {
                let percent = f64::from(share) * 100.0 / f64::from(WHOLE);
                write!(f, "{}%", (percent * 1000.0).round() / 1000.0)
            }
            None => write!(f, "{}", twips_text(self.width)),
        }
    }
}

impl TableColumn {
    fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (fits, width) = match text.strip_prefix("fitted ") {
            Some(width) => (true, width.trim()),
            None => (false, text),
        };
        let wrong = || format!("'{text}' is no width of a column; examples are '3cm' and '25%'");
        Ok(match width.strip_suffix('%') {
            Some(percent) => {
                let percent: f64 = percent.trim().parse().map_err(|_| wrong())?;
                if !(0.0..=100.0).contains(&percent) {
                    return Err(wrong());
                }
                Self {
                    width: 0,
                    share: Some((percent * f64::from(WHOLE) / 100.0).round() as u16),
                    fits,
                }
            }
            None => Self {
                width: size(width).map_err(|_| wrong())?,
                share: None,
                fits,
            },
        })
    }

    pub fn parse_all(text: &str) -> Result<Vec<Self>, String> {
        text.split(',').map(Self::parse).collect()
    }
}

/// What a row can have for a text of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowText {
    /// The one that a field has to show this row.
    Name,
    /// The text of its tab.
    Label,
}

impl RowText {
    pub const ALL: [(&'static str, Self); 2] = [("name", Self::Name), ("label", Self::Label)];

    /// Reads the record with the text.
    pub fn read(body: &[u8]) -> Option<(Self, String)> {
        let kind = match word(body, ROW_KIND) {
            1 => Self::Name,
            2 => Self::Label,
            _ => return None,
        };
        let name = &body[..ROW_KIND];
        let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
        Some((kind, decode_lmbcs(&name[..end.min(ROW_TEXT)])))
    }

    pub fn write(self, text: &str) -> Result<Vec<u8>, String> {
        let mut out = encode_lmbcs(text);
        if out.len() >= ROW_TEXT {
            return Err(format!("'{text}' is too long for a row"));
        }
        out.resize(ROW_KIND, 0);
        out.extend(match self {
            Self::Name => [1, 0],
            Self::Label => [2, 0],
        });
        Ok(out)
    }
}

/// A table in the text of a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignTable {
    /// Its ID for HTML, or `table` with its number.
    pub name: String,
    pub look: TableLook,
    pub columns: Vec<TableColumn>,
    /// The names and labels of rows, such as those of tabs, with the number of the row.
    pub rows: Vec<(u8, RowText, String)>,
    /// The attributes of cells for HTML, with the numbers of the row and the column.
    pub cells: Vec<([u8; 2], &'static str, String)>,
    pub tab_font: Option<FontStyle>,
}

impl DesignTable {
    /// The properties that are not the usual ones, with their values, except
    /// [`TableLook::words`].
    pub fn lines(&self) -> Vec<(String, String)> {
        let columns = self.columns.iter().map(TableColumn::to_string);
        let columns = columns.collect::<Vec<_>>().join(", ");
        let mut out = vec![("columns".to_owned(), columns)];
        let lines = self.look.lines();
        let font = self.tab_font.as_ref().map(|f| f.to_string());
        let font = font.filter(|f| f != "sans-serif 10");
        for (key, value) in lines {
            if key.starts_with("HTML") {
                continue;
            }
            out.push((key.to_owned(), value));
        }
        out.extend(font.map(|f| ("tab font".to_owned(), f)));
        for (row, kind, text) in &self.rows {
            let kind = RowText::ALL.iter().find(|k| k.1 == *kind);
            let kind = kind.map_or("", |k| k.0);
            out.push((format!("row {} {kind}", row + 1), text.clone()));
        }
        for ([row, column], key, text) in &self.cells {
            let cell = format!("cell {},{} {key}", row + 1, column + 1);
            out.push((cell, text.clone()));
        }
        let html = self.look.lines().into_iter();
        let is_name = |l: &(&str, String)| l.0 == HTML_ID && l.1 == self.name;
        let html = html.filter(|l| l.0.starts_with("HTML") && !is_name(l));
        out.extend(html.map(|(key, value)| (key.to_owned(), value)));
        out
    }
}

/// The look of a table, as Notes stores it. All are the contents of records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableLook {
    pub prefix: Vec<u8>,
    pub more: Vec<u8>,
    pub frame: Vec<u8>,
    /// Whether the frame consists of an image.
    pub has_frame_image: bool,
    pub html: Vec<u8>,
    pub begin: Vec<u8>,
    pub timer: Vec<u8>,
}

impl TableLook {
    /// The names of the lines below a table that [`TableLook::set`] knows.
    pub fn keys() -> impl Iterator<Item = &'static str> {
        const KEYS: [&str; 8] = [
            "row height",
            "row spacing",
            "column spacing",
            "lines",
            "background",
            "frame",
            "row time",
            "first tab",
        ];
        KEYS.into_iter().chain(HTML_KEYS)
    }

    /// Whether the records have all parts that are needed.
    pub fn is_complete(&self) -> bool {
        self.prefix.len() >= PREFIX_SIZE && self.begin.len() >= BEGIN_SIZE
    }

    fn flags(&self) -> u32 {
        u32::from(word(&self.prefix, FLAGS)) | u32::from(word(&self.prefix, FLAGS + 2)) << 16
    }

    fn table_flags(&self) -> u16 {
        word(&self.begin, TABLE_FLAGS)
    }

    fn put_flags(&mut self, mask: u32, value: u32) {
        let flags = self.flags() & !mask | value;
        self.prefix[FLAGS..FLAGS + 4].copy_from_slice(&flags.to_le_bytes());
    }

    fn put_table_flags(&mut self, mask: u16, value: u16) {
        let flags = self.table_flags() & !mask | value;
        put_word(&mut self.begin, TABLE_FLAGS, flags);
    }

    /// The columns, as the cells of the first row have them.
    pub fn columns(&self, cells: &[Vec<u8>]) -> Vec<TableColumn> {
        let has_bit = |data: &[u8], column: usize| {
            let bits = data.get(column / 8);
            bits.is_some_and(|b| column < 64 && b >> (column % 8) & 1 != 0)
        };
        let fixed = self.prefix.get(FIXED_COLUMNS..).unwrap_or_default();
        let is_fixed = self.is_fixed();
        let mut end = 0;
        let columns = cells.iter().enumerate().map(|(i, cell)| {
            // If the table is not fixed, a merged one begins with the first column that it covers.
            let is_wide = cell.get(SPAN).is_some_and(|n| *n > 1);
            let left = word(cell, 2).max(if is_wide { end } else { 0 });
            end = word(cell, 4);
            TableColumn {
                width: end.saturating_sub(left),
                share: (!is_fixed && !has_bit(fixed, i)).then(|| word(cell, 6)),
                fits: has_bit(&self.more, i),
            }
        });
        columns.collect()
    }

    /// The name of the table for HTML.
    pub fn id(&self) -> String {
        self.value(HTML_ID).unwrap_or_default()
    }

    /// Notes which columns have a fixed width, and which are as wide as their contents.
    pub fn set_columns(&mut self, columns: &[TableColumn]) -> Result<(), String> {
        let has_shares = columns.iter().any(|c| c.share.is_some());
        let is_fixed = self.is_fixed();
        if has_shares && is_fixed {
            return Err("columns in percent need a table 'between the margins' or \
                        'as wide as the window'"
                .into());
        }
        let shares = columns.iter().filter_map(|c| c.share).map(u32::from);
        let sum: u32 = shares.sum();
        // Shares are rounded.
        if has_shares && sum.abs_diff(WHOLE) > WHOLE / 100 {
            return Err(format!(
                "the columns in percent have {}% together and not 100%",
                (f64::from(sum) * 1000.0 / f64::from(WHOLE)).round() / 10.0
            ));
        }
        let bits = |has: &dyn Fn(&TableColumn) -> bool| {
            let set = columns.iter().take(64).enumerate().filter(|c| has(c.1));
            set.fold(0_u64, |bits, (i, _)| bits | 1 << i).to_le_bytes()
        };
        let fixed = bits(&|c| !is_fixed && c.share.is_none());
        self.prefix[FIXED_COLUMNS..FIXED_COLUMNS + 8].copy_from_slice(&fixed);
        let all_have = columns.iter().all(|c| c.share.is_some());
        self.put_table_flags(SHARES, u16::from(all_have));
        if columns.iter().any(|c| c.fits) || !self.more.is_empty() {
            self.need_more();
            self.more[..8].copy_from_slice(&bits(&|c| c.fits));
        }
        Ok(())
    }

    /// Whether the table is as wide as its columns.
    pub fn is_fixed(&self) -> bool {
        self.flags() & WIDTH_BITS.0 == 0
    }

    /// The left edge of the first column.
    pub fn left(&self) -> u16 {
        word(&self.begin, LEFT)
    }

    /// The space at the left and right side of a column, beyond the usual one.
    pub fn column_space(&self) -> u16 {
        word(&self.begin, OWN_SPACES[0])
    }

    /// The least height of the rows, or 0.
    pub fn row_height(&self) -> u16 {
        word(&self.prefix, MIN_HEIGHT)
    }

    /// The font of the tabs.
    pub(crate) fn tab_font(&self, faces: &HashMap<u8, String>) -> Option<FontStyle> {
        let font = self.more.get(TAB_FONT..TAB_FONT + 4)?;
        let mut font = FontStyle::read([font[0], font[1], font[2], font[3]], faces);
        if let Some(color) = self.more.get(TAB_COLOR..TAB_COLOR + 6) {
            font.read_color(color);
        }
        Some(font)
    }

    /// `face` is the number of the typeface in the element.
    pub fn set_tab_font(&mut self, font: &FontStyle, face: u8) -> Result<(), String> {
        self.need_more();
        if self.more.len() < MORE_SIZE {
            self.more.resize(MORE_SIZE, 0);
            put_word(&mut self.more, TAB_FONT_SIZE, (MORE_SIZE - TAB_FONT) as u16);
        }
        let number = font.color.map_or(0, |c| color_number(c).0);
        let own = [face, font.attributes, number, font.size];
        self.more[TAB_FONT..TAB_FONT + 4].copy_from_slice(&own);
        let [red, green, blue] = font.color.unwrap_or_default();
        self.more[TAB_RGB..TAB_RGB + 4].copy_from_slice(&[red, green, blue, 0]);
        let color = font.color.map_or(Fill::System, Fill::Color);
        self.more[TAB_COLOR..TAB_COLOR + 6].copy_from_slice(&color.bytes());
        Ok(())
    }

    fn need_more(&mut self) {
        if self.more.len() < TAB_FONT {
            self.more.resize(TAB_FONT, 0);
        }
    }

    /// The width and the options, in one line.
    pub fn words(&self) -> String {
        let (flags, own) = (self.flags(), self.table_flags());
        let width = (flags & WIDTH_BITS.0, own & WIDTH_BITS.1);
        let mut widths = WIDTHS.iter();
        let found = widths.find(|(_, a, b)| (*a, *b) == width || *a != 0 && *a == width.0);
        let mut out = vec![found.map_or("unknown width", |w| w.0)];
        if own & ONE_ROW != 0 {
            let display = (word(&self.prefix, DISPLAY), flags & DISPLAY_BITS);
            let found = DISPLAYS.iter().find(|d| (d.1, d.2) == display);
            let found = found.or_else(|| DISPLAYS.iter().find(|d| d.1 == display.0));
            out.push(found.map_or("rows in an unknown way", |d| d.0));
        }
        if self.more.get(EQUAL_TABS).is_some_and(|b| b & 1 != 0) {
            out.push(EQUAL);
        }
        for (name, bit) in OTHERS {
            if flags & bit != 0 {
                out.push(name);
            }
        }
        if own & FLOWS != 0 {
            out.push(TEXT_FLOWS);
        }
        out.join(", ")
    }

    pub fn set_words(&mut self, text: &str) -> Result<(), String> {
        if text == self.words() {
            return Ok(());
        }
        let (mut width, mut display, mut equal, mut others) = (None, None, false, 0);
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let is_new = if let Some(found) = WIDTHS.iter().find(|w| w.0 == part) {
                width.replace(found).is_none()
            } else if let Some(found) = DISPLAYS.iter().find(|d| d.0 == part) {
                display.replace(found).is_none()
            } else if part == EQUAL {
                !std::mem::replace(&mut equal, true)
            } else if let Some((_, bit)) = OTHERS.iter().find(|o| o.0 == part) {
                let is_new = others & bit == 0;
                others |= bit;
                is_new
            } else if part == TEXT_FLOWS {
                if self.table_flags() & FLOWS == 0 {
                    return Err(format!("'{TEXT_FLOWS}' can only be set in Designer"));
                }
                true
            } else {
                return Err(format!(
                    "'{part}' is not known for a table; an example is 'between the margins, tabs'"
                ));
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        if self.table_flags() & FLOWS != 0 && !text.contains(TEXT_FLOWS) {
            return Err(format!("'{TEXT_FLOWS}' cannot be removed yet"));
        }
        let (_, flags, own) = width.unwrap_or(&WIDTHS[0]);
        if (
            self.flags() & WIDTH_BITS.0,
            self.table_flags() & WIDTH_BITS.1,
        ) != (*flags, *own)
        {
            self.put_flags(WIDTH_BITS.0, *flags);
            self.put_table_flags(WIDTH_BITS.1, *own);
        }
        let (number, bits) = display.map_or((0, 0), |d| (d.1, d.2));
        if equal && ![4, 5].contains(&number) {
            return Err(format!("'{EQUAL}' needs tabs"));
        }
        put_word(&mut self.prefix, DISPLAY, number);
        self.put_flags(DISPLAY_BITS, bits);
        self.put_table_flags(ONE_ROW, if number == 0 { 0 } else { ONE_ROW });
        if equal || !self.more.is_empty() {
            self.need_more();
            self.more[EQUAL_TABS] = self.more[EQUAL_TABS] & !1 | u8::from(equal);
        }
        let known = OTHERS.iter().fold(0, |bits, o| bits | o.1);
        self.put_flags(known, others);
        let is_timed = [2, 3, 6].contains(&number);
        if is_timed && self.timer.is_empty() {
            self.timer = vec![0; 12];
            put_word(&mut self.timer, 0, 2000);
        } else if !is_timed {
            self.timer.clear();
        }
        Ok(())
    }

    /// The properties that are not the usual ones, with their values.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        for key in Self::keys() {
            let value = self.value(key);
            out.extend(value.map(|value| (key, value)));
        }
        out
    }

    fn value(&self, key: &str) -> Option<String> {
        let is_set = |twips: u16| (twips != 0).then(|| twips_text(twips));
        match key {
            "row height" => is_set(self.row_height()),
            "row spacing" => is_set(word(&self.begin, OWN_SPACES[1])),
            "column spacing" => is_set(self.column_space()),
            "lines" => {
                let color = match self.flags() & 0x20 {
                    0 => None,
                    _ => exact_color(self.prefix.get(LINE_COLOR..)?),
                };
                let style = self.table_flags() & 0xC;
                let style = LINE_STYLES.iter().find(|s| s.1 & style != 0);
                let parts = color.map(|c| color_text(Some(c)));
                let parts = parts.into_iter().chain(style.map(|s| s.0.to_owned()));
                let parts: Vec<String> = parts.collect();
                (!parts.is_empty()).then(|| parts.join(", "))
            }
            "background" => {
                let own = self.table_flags() & PATTERN;
                let pattern = PATTERNS.iter().find(|p| p.1 == own)?;
                let [first, second] = COLORS.map(|at| {
                    let color = self.prefix.get(at..at + 3).unwrap_or(&[0; 3]);
                    color_text(Some([color[0], color[1], color[2]]))
                });
                Some(match pattern.0 {
                    "" => first,
                    name => format!("{name} {first}, others {second}"),
                })
            }
            "frame" => self.frame_text(),
            "row time" => (!self.timer.is_empty()).then(|| {
                let [low, high] = [0, 2].map(|at| u32::from(word(&self.timer, at)));
                format!("{}s", f64::from(low | high << 16) / 1000.0)
            }),
            "first tab" => match word(&self.more, FIRST_TAB) {
                0 => None,
                pixels => Some(format!("{pixels}px")),
            },
            _ => {
                let mut lines = html_lines(&self.html).into_iter();
                lines.find(|l| l.0 == key).map(|l| l.1)
            }
        }
    }

    fn frame_text(&self) -> Option<String> {
        if self.frame.len() < FRAME_SIZE {
            return None;
        }
        let style = usize::from(word(&self.frame, FRAME_STYLE));
        let widths = read_sides(&self.frame, FRAME_WIDTHS);
        let sides = |at: usize| Some(read_sides(&self.frame, at)).filter(|s| *s != [0; 4]);
        let mut out = vec![match self.has_frame_image {
            true => "image".to_owned(),
            false => (*FRAME_STYLES.get(style).unwrap_or(&"unknown")).to_owned(),
        }];
        if widths != [0; 4] {
            out[0] += &format!(" {}", sides_text(widths));
        }
        out.extend(self.frame_color().map(|c| c.to_string()));
        if word(&self.frame, SHADOW) & 1 != 0 {
            out.push(format!("shadow {}px", word(&self.frame, SHADOW_WIDTH)));
        }
        out.extend(sides(INSIDE).map(|s| format!("inside {}", sides_text(s))));
        out.extend(sides(OUTSIDE).map(|s| format!("outside {}", sides_text(s))));
        (out != ["none"]).then(|| out.join(", "))
    }

    /// The color of the frame if it is not black.
    fn frame_color(&self) -> Option<Fill> {
        let color = self.frame.get(FRAME_COLOR..)?;
        let color = Fill::read(color).filter(|_| color[0] != 0);
        color.filter(|c| *c != Fill::Color([0; 3]))
    }

    fn set_frame(&mut self, text: &str) -> Result<(), String> {
        if self.has_frame_image || text.starts_with("image") {
            return Err("a frame that is an image cannot be changed yet".into());
        }
        if text.is_empty() {
            self.frame.clear();
            return Ok(());
        }
        let mut frame = match self.frame.len() {
            FRAME_SIZE.. => self.frame.clone(),
            _ => vec![0; FRAME_SIZE],
        };
        frame[FRAME_STYLE..FRAME_COLOR].fill(0);
        let mut frame_color = None;
        put_word(&mut frame, SHADOW_WIDTH, USUAL_SHADOW);
        let wrong = |part: &str| {
            format!(
                "'{part}' is not possible for a frame; an example is 'solid 1px, gray, shadow 12px, \
                 inside 5px'"
            )
        };
        let mut parts = text.split(',').map(str::trim);
        let first = parts.next().unwrap_or_default();
        let (style, widths) = first.split_once(' ').unwrap_or((first, ""));
        let number = FRAME_STYLES.iter().position(|s| *s == style);
        put_word(
            &mut frame,
            FRAME_STYLE,
            number.ok_or_else(|| wrong(first))? as u16,
        );
        if !widths.is_empty() {
            let widths = parse_sides(widths, 100).ok_or_else(|| wrong(first))?;
            put_sides(&mut frame, FRAME_WIDTHS, widths);
        }
        for part in parts {
            let (name, value) = part.split_once(' ').unwrap_or((part, ""));
            match name {
                "shadow" => {
                    let [width, ..] = parse_sides(value, 100).ok_or_else(|| wrong(part))?;
                    put_word(&mut frame, SHADOW, 1);
                    put_word(&mut frame, SHADOW_WIDTH, width);
                }
                "inside" | "outside" => {
                    let at = if name == "inside" { INSIDE } else { OUTSIDE };
                    let sides = parse_sides(value, 1000).ok_or_else(|| wrong(part))?;
                    put_sides(&mut frame, at, sides);
                }
                _ => {
                    let color = Fill::parse(part).map_err(|_| wrong(part))?;
                    if frame_color.replace(color).is_some() {
                        return Err(format!("'{part}' is a second color"));
                    }
                }
            }
        }
        let frame_color = frame_color.filter(|c| *c != Fill::Color([0; 3]));
        if frame_color != self.frame_color() {
            let color = frame_color.map_or([0; 6], Fill::bytes);
            frame[FRAME_COLOR..FRAME_COLOR + 6].copy_from_slice(&color);
        }
        self.frame = frame;
        Ok(())
    }

    fn set_background(&mut self, text: &str) -> Result<(), String> {
        let read = |text: &str| -> Result<[u8; 4], String> {
            let [red, green, blue] = color(text)?;
            Ok([red, green, blue, 0])
        };
        let mut colors = [[0; 4]; 2];
        let mut flags = 0;
        if !text.is_empty() {
            let named = PATTERNS.iter().filter(|p| !p.0.is_empty());
            let mut named =
                named.filter_map(|p| Some((p.1, text.strip_prefix(p.0)?.strip_prefix(' ')?)));
            // A longer name can begin with a shorter one.
            let found = named.find(|(_, rest)| !rest.starts_with("and "));
            colors[0] = match found {
                Some((pattern, rest)) => {
                    flags = pattern;
                    let (first, second) = rest.split_once(", others ").ok_or_else(|| {
                        format!(
                            "'{text}': the color of the other cells is missing, such as \
                             'every second row #f0f0f0, others white'"
                        )
                    })?;
                    colors[1] = read(second.trim())?;
                    read(first.trim())?
                }
                None => {
                    flags = PATTERN;
                    read(text)?
                }
            };
        }
        for (at, color) in COLORS.into_iter().zip(colors) {
            self.prefix[at..at + 4].copy_from_slice(&color);
        }
        self.put_table_flags(PATTERN, flags);
        Ok(())
    }

    fn set_lines(&mut self, text: &str) -> Result<(), String> {
        let (mut style, mut line_color) = (0, None);
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match LINE_STYLES.iter().find(|s| s.0 == part) {
                Some(found) => style |= found.1,
                None => line_color = Some(color(part)?),
            }
        }
        self.put_table_flags(0xC, style);
        self.put_flags(0x20, if line_color.is_some() { 0x20 } else { 0 });
        let color = exact(line_color.unwrap_or_default());
        self.prefix[LINE_COLOR..LINE_COLOR + 6].copy_from_slice(&color);
        Ok(())
    }

    /// An empty value is the usual one.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        if self.value(key).unwrap_or_default() == value {
            return Ok(());
        }
        let twips = |value: &str| match value {
            "" => Ok(0),
            value => size(value),
        };
        match key {
            "row height" => put_word(&mut self.prefix, MIN_HEIGHT, twips(value)?),
            "row spacing" | "column spacing" => {
                let i = usize::from(key == "row spacing");
                let own = twips(value)?;
                put_word(&mut self.begin, OWN_SPACES[i], own);
                let space = if own == 0 { USUAL_SPACES[i] } else { own };
                put_word(&mut self.begin, SPACES[i], space);
            }
            "lines" => self.set_lines(value)?,
            "background" => self.set_background(value)?,
            "frame" => self.set_frame(value)?,
            "row time" => {
                if self.timer.len() < 4 {
                    return Err("'row time' needs a table whose rows change by time".into());
                }
                let seconds = value.strip_suffix('s').and_then(|v| v.trim().parse().ok());
                let seconds = seconds.filter(|s: &f64| (0.1..=86_400.0).contains(s));
                let seconds = match value {
                    "" => 2.0,
                    _ => seconds
                        .ok_or_else(|| format!("'{value}' is no time; an example is '2s'"))?,
                };
                let milliseconds = (seconds * 1000.0).round() as u32;
                self.timer[..4].copy_from_slice(&milliseconds.to_le_bytes());
            }
            "first tab" => {
                let pixels = value.strip_suffix("px").and_then(|v| v.trim().parse().ok());
                let pixels = match value {
                    "" => 0,
                    _ => pixels
                        .filter(|p| *p <= 1000)
                        .ok_or_else(|| format!("'{value}' is no distance; an example is '10px'"))?,
                };
                self.need_more();
                put_word(&mut self.more, FIRST_TAB, pixels);
            }
            _ => {
                set_html(&mut self.html, key, value)?;
                if key == HTML_ID {
                    // The table itself has the name, too.
                    let id = encode_lmbcs(value);
                    self.prefix.truncate(PREFIX_SIZE);
                    put_word(&mut self.prefix, ID_SIZE, id.len() as u16);
                    self.prefix.extend(id);
                }
            }
        }
        Ok(())
    }
}

/// The attributes in a record for HTML with their names.
pub fn html_lines(html: &[u8]) -> Vec<(&'static str, String)> {
    let texts = html_texts(html).map_or([&[][..]; 6], |t| t.0);
    let texts = texts.map(|t| decode_lmbcs(t).replace('\0', ""));
    let lines = HTML_KEYS.into_iter().zip(texts);
    lines.filter(|l| !l.1.is_empty()).collect()
}

/// Change one of the attributes for HTML. Without any, there is no record.
pub fn set_html(html: &mut Vec<u8>, key: &str, value: &str) -> Result<(), String> {
    let index = HTML_KEYS.iter().position(|k| *k == key);
    let index = index.ok_or_else(|| format!("'{key}' is not known for a table"))?;
    let old = match html.is_empty() {
        true => vec![0; HTML_SIZE],
        false => html.clone(),
    };
    let texts = html_texts(&old);
    let (mut texts, rest) = texts.ok_or("the HTML attributes are not readable")?;
    let new = encode_lmbcs(value);
    texts[index] = &new;
    let mut out = old[..HTML_SIZE].to_vec();
    for (i, text) in texts.iter().enumerate() {
        let size = u16::try_from(text.len()).map_err(|_| "this text is too long")?;
        put_word(&mut out, 2 * i, size);
    }
    out.extend(texts.concat());
    out.extend(rest);
    if out.iter().all(|b| *b == 0) {
        out.clear();
    }
    *html = out;
    Ok(())
}

fn html_texts(html: &[u8]) -> Option<([&[u8]; 6], &[u8])> {
    let mut at = HTML_SIZE;
    let mut out: [&[u8]; 6] = [&[]; 6];
    for (i, text) in out.iter_mut().enumerate() {
        let end = at + usize::from(word(html, 2 * i));
        *text = html.get(at..end)?;
        at = end;
    }
    Some((out, &html[at..]))
}

/// The color or colors behind a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CellColor {
    /// That of the table.
    #[default]
    None,
    One(Fill),
    /// From the top to the bottom, or from the left to the right.
    Gradient(Fill, Fill, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fill {
    Color([u8; 3]),
    System,
    Transparent,
}

impl Fill {
    pub(crate) fn read(body: &[u8]) -> Option<Self> {
        let [flags, _, red, green, blue, ..] = *body else {
            return None;
        };
        Some(match flags {
            f if f & 8 != 0 => Self::System,
            f if f & 4 != 0 => Self::Transparent,
            _ => Self::Color([red, green, blue]),
        })
    }

    pub(crate) fn bytes(self) -> [u8; 6] {
        match self {
            Self::Color(color) => exact(color),
            Self::System => [9, 0, 0, 0, 0, 0],
            Self::Transparent => [5, 0, 255, 255, 255, 0],
        }
    }

    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        Ok(match (text, parse_color(text)) {
            ("transparent", _) => Self::Transparent,
            (_, Some(None)) => Self::System,
            _ => Self::Color(color(text)?),
        })
    }
}

impl fmt::Display for Fill {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Color(color) => write!(f, "{}", color_text(Some(*color))),
            Self::System => write!(f, "{}", color_text(None)),
            Self::Transparent => write!(f, "transparent"),
        }
    }
}

/// The image behind a cell.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CellImage {
    Named(String),
    /// A formula has its name.
    Formula,
}

/// How a cell of a table looks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CellStyle {
    pub color: CellColor,
    /// In pixels, from the top clockwise.
    pub borders: [u8; 4],
    /// 0 for the top, 1 for the center and 2 for the bottom.
    pub align: u8,
    pub image: Option<CellImage>,
    /// How the image is repeated, or 0.
    pub repeat: u8,
    /// 1 = heading of a column, 2 = heading of a row.
    pub header: u8,
    /// How the row appears if the rows change.
    pub transition: u8,
}

impl Default for CellStyle {
    fn default() -> Self {
        Self {
            color: CellColor::None,
            borders: [1; 4],
            align: 0,
            image: None,
            repeat: 0,
            header: 0,
            transition: 0,
        }
    }
}

const ALIGNS: [(&str, u8, u8); 2] = [("centered vertically", 1, 0x20), ("bottom", 2, 0x80)];
const REPEATS: [&str; 6] = [
    "once",
    "tiled vertically",
    "tiled horizontally",
    "tiled",
    "resized",
    "centered",
];
const HEADERS: [(&str, u8); 2] = [("column header", 1), ("row header", 2)];
const TRANSITIONS: [&str; 7] = [
    "left to right",
    "rolling",
    "top to bottom",
    "wipe",
    "boxes",
    "explode",
    "dissolve",
];
/// How many columns a cell covers.
const SPAN: usize = 13;
const COLORED: u8 = 1;
const WIDE_BORDERS: u8 = 2;
/// The cell belongs to the one at its right or below it.
const COVERED: u8 = 0x0C;
const GRADIENT: u8 = 0x10;
const TO_RIGHT: u8 = 0x40;
const ALIGN_BITS: u8 = 0xA0;
const CELL_SIZE: usize = 16;
const IMAGE_NAME: usize = 30;

/// The contents of the records of a cell that have its look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellParts {
    pub cell: Vec<u8>,
    pub color: Vec<u8>,
    pub image: Vec<u8>,
    pub repeat: Vec<u8>,
    pub header: Vec<u8>,
    pub transition: Vec<u8>,
}

impl CellParts {
    /// Whether another cell shows its contents.
    pub fn is_covered(&self) -> bool {
        !self.merged().is_empty()
    }

    /// Where a merged cell goes on: `>` for the right, and `v` for below.
    pub fn merged(&self) -> &'static str {
        match self.cell.get(9).map_or(0, |flags| flags & COVERED) {
            0 => "",
            4 => ">",
            _ => "v",
        }
    }

    /// The part for a record, if it belongs to the look of a cell.
    pub fn part(&mut self, signature: u16) -> Option<&mut Vec<u8>> {
        Some(match signature {
            CELL_COLOR => &mut self.color,
            CELL_IMAGE => &mut self.image,
            IMAGE_REPEAT => &mut self.repeat,
            CELL_HEADER => &mut self.header,
            TRANSITION => &mut self.transition,
            _ => return None,
        })
    }

    pub fn style(&self) -> CellStyle {
        let cell = &self.cell;
        let flags = cell.get(9).copied().unwrap_or(0);
        let borders = match flags & WIDE_BORDERS {
            0 => {
                let bits = cell.get(8).copied().unwrap_or(0);
                [4, 2, 6, 0].map(|at| bits >> at & 3)
            }
            _ => {
                let bits = word(cell, 10);
                [8, 4, 12, 0].map(|at| (bits >> at & 15) as u8)
            }
        };
        let first = Fill::read(&self.color);
        let numbered = || {
            let color = color_by_number(word(cell, 14)).filter(|_| flags & COLORED != 0);
            color.map(Fill::Color)
        };
        let second = self.color.get(6..).and_then(Fill::read);
        let color = match (first.or_else(numbered), second) {
            (Some(first), Some(second)) if self.color[0] & GRADIENT != 0 => {
                CellColor::Gradient(first, second, flags & TO_RIGHT != 0)
            }
            (Some(first), _) => CellColor::One(first),
            _ => CellColor::None,
        };
        let image = match self.image.len() >= IMAGE_NAME {
            false => None,
            _ if word(&self.image, 0) & 1 != 0 => Some(CellImage::Formula),
            _ => {
                let end = IMAGE_NAME + usize::from(word(&self.image, 8));
                let name = self.image.get(IMAGE_NAME..end).unwrap_or_default();
                let name = decode_lmbcs(name).replace('\0', "");
                (!name.is_empty()).then_some(CellImage::Named(name))
            }
        };
        CellStyle {
            color,
            borders,
            align: match flags & ALIGN_BITS {
                0 => 0,
                0x20 => 1,
                _ => 2,
            },
            repeat: match image {
                Some(_) => word(&self.repeat, 0).min(6) as u8,
                None => 0,
            },
            image,
            header: word(&self.header, 8) as u8 & 3,
            transition: word(&self.transition, 0).min(7) as u8,
        }
    }

    pub fn set_style(&mut self, new: &CellStyle) -> Result<(), String> {
        let old = self.style();
        if old == *new {
            return Ok(());
        }
        if self.cell.len() < CELL_SIZE {
            return Err("the look of an old cell cannot be changed".into());
        }
        if old.borders != new.borders {
            let [top, right, bottom, left] = new.borders;
            let small = [left, right, top, bottom].map(|b| b.min(2));
            self.cell[8] = (0..4).fold(0, |bits, i| bits | small[i] << (2 * i));
            self.cell[10] = left | right << 4;
            self.cell[11] = top | bottom << 4;
            self.cell[9] |= WIDE_BORDERS;
        }
        if old.align != new.align {
            let bits = ALIGNS.iter().find(|a| a.1 == new.align).map_or(0, |a| a.2);
            self.cell[9] = self.cell[9] & !ALIGN_BITS | bits;
        }
        if old.color != new.color {
            let mut flags = self.cell[9] & !(COLORED | GRADIENT | TO_RIGHT);
            let (first, second) = match new.color {
                CellColor::None => (None, None),
                CellColor::One(color) => (Some(color), None),
                CellColor::Gradient(first, second, to_right) => {
                    flags |= GRADIENT | if to_right { TO_RIGHT } else { 0 };
                    (Some(first), Some(second))
                }
            };
            self.color = first.map_or(Vec::new(), |f| f.bytes().to_vec());
            if let Some(second) = second {
                self.color[0] |= GRADIENT;
                self.color.extend(second.bytes());
            }
            let number = match first {
                None | Some(Fill::System) => 0,
                Some(Fill::Transparent) => 1,
                Some(Fill::Color(color)) => color_number(color).0,
            };
            flags |= if first.is_some() { COLORED } else { 0 };
            self.cell[9] = flags;
            put_word(&mut self.cell, 14, number.into());
        }
        if old.image != new.image {
            self.image = match &new.image {
                None => Vec::new(),
                Some(CellImage::Named(name)) => {
                    let name = encode_lmbcs(name);
                    let mut image = vec![0; IMAGE_NAME];
                    put_word(&mut image, 4, 3);
                    put_word(&mut image, 6, 0x13);
                    let size = u16::try_from(name.len()).map_err(|_| "the name is too long")?;
                    put_word(&mut image, 8, size);
                    image.extend(name);
                    image
                }
                Some(_) => {
                    return Err("only an image with its name can be added, such as \
                                'image \"back.gif\"'"
                        .into())
                }
            };
        }
        if (old.repeat, old.image.is_some()) != (new.repeat, new.image.is_some()) {
            self.repeat = match new.repeat {
                0 => Vec::new(),
                n => vec![n, 0, 0, 0, 0, 0],
            };
        }
        if old.header != new.header {
            let own = || vec![2, 0, 0x83, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            if self.header.len() < 10 {
                self.header = own();
            }
            self.header[8] = self.header[8] & !3 | new.header;
            if self.header == own() {
                self.header.clear();
            }
        }
        if old.transition != new.transition {
            self.transition = match new.transition {
                0 => Vec::new(),
                n => vec![n, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            };
        }
        Ok(())
    }
}

impl CellStyle {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self::default();
        let mut seen: Vec<&str> = Vec::new();
        for part in split(text) {
            let kind = if let Some(colors) = part.strip_prefix("background ") {
                let (colors, to_right) = match colors.strip_suffix(" from the left") {
                    Some(colors) => (colors, true),
                    None => (colors, false),
                };
                out.color = match colors.split_once(" to ") {
                    Some((first, second)) => CellColor::Gradient(
                        Fill::parse(first.trim())?,
                        Fill::parse(second.trim())?,
                        to_right,
                    ),
                    None if to_right => return Err(format!("'{part}' needs a second color")),
                    None => CellColor::One(Fill::parse(colors.trim())?),
                };
                "background"
            } else if part == "no lines" {
                out.borders = [0; 4];
                "lines"
            } else if let Some(sides) = part.strip_prefix("lines ") {
                let sides = parse_sides(sides, 10);
                let sides = sides.ok_or_else(|| {
                    format!("'{part}': one to four widths from 0px to 10px are possible")
                })?;
                out.borders = sides.map(|s| s as u8);
                "lines"
            } else if let Some(found) = ALIGNS.iter().find(|a| a.0 == part) {
                out.align = found.1;
                "place"
            } else if let Some(image) = part.strip_prefix("image ") {
                let name = image.strip_prefix('"').and_then(|n| n.rsplit_once('"'));
                let (image, repeat) = match name {
                    Some((name, rest)) if !name.is_empty() => {
                        (CellImage::Named(name.to_owned()), rest)
                    }
                    Some(_) => return Err(format!("'{part}' has no name")),
                    None => (
                        CellImage::Formula,
                        image.strip_prefix("by a formula").ok_or_else(|| {
                            format!("'{part}': an example is 'image \"back.gif\" once'")
                        })?,
                    ),
                };
                out.image = Some(image);
                out.repeat = match repeat.trim() {
                    "" => 0,
                    repeat => {
                        let found = REPEATS.iter().position(|r| *r == repeat);
                        let found = found
                            .ok_or_else(|| format!("'{repeat}' is not possible for an image"))?;
                        found as u8 + 1
                    }
                };
                "image"
            } else if let Some(found) = HEADERS.iter().find(|h| h.0 == part) {
                out.header |= found.1;
                found.0
            } else if let Some(name) = part.strip_prefix("transition ") {
                let found = TRANSITIONS.iter().position(|t| *t == name);
                out.transition = found.ok_or_else(|| format!("'{part}' is not known"))? as u8 + 1;
                "transition"
            } else if part == "plain" {
                "plain"
            } else {
                return Err(format!(
                    "'{part}' is not known for a cell; an example is 'background light gray, lines 0px, \
                     centered vertically'"
                ));
            };
            if seen.contains(&kind) {
                return Err(format!("'{part}' does not fit the others"));
            }
            seen.push(kind);
        }
        Ok(out)
    }
}

/// Commas in quotation marks do not count.
fn split(text: &str) -> Vec<&str> {
    let mut is_quoted = false;
    let parts = text.split(|c| {
        is_quoted ^= c == '"';
        c == ',' && !is_quoted
    });
    parts.map(str::trim).filter(|p| !p.is_empty()).collect()
}

impl fmt::Display for CellStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = Vec::new();
        match self.color {
            CellColor::None => {}
            CellColor::One(color) => out.push(format!("background {color}")),
            CellColor::Gradient(first, second, to_right) => {
                let direction = if to_right { " from the left" } else { "" };
                out.push(format!("background {first} to {second}{direction}"));
            }
        }
        match self.borders {
            [1, 1, 1, 1] => {}
            [0, 0, 0, 0] => out.push("no lines".into()),
            sides => out.push(format!("lines {}", sides_text(sides.map(u16::from)))),
        }
        out.extend((ALIGNS.iter().find(|a| a.1 == self.align)).map(|a| a.0.to_owned()));
        if let Some(image) = &self.image {
            let image = match image {
                CellImage::Named(name) => format!("\"{name}\""),
                CellImage::Formula => "by a formula".into(),
            };
            let repeat = usize::from(self.repeat).checked_sub(1);
            let repeat = repeat.and_then(|n| REPEATS.get(n));
            let repeat = repeat.map_or(String::new(), |r| format!(" {r}"));
            out.push(format!("image {image}{repeat}"));
        }
        let headers = HEADERS.iter().filter(|h| self.header & h.1 != 0);
        out.extend(headers.map(|h| h.0.to_owned()));
        let transition = usize::from(self.transition).checked_sub(1);
        let transition = transition.and_then(|n| TRANSITIONS.get(n));
        out.extend(transition.map(|t| format!("transition {t}")));
        match out.is_empty() {
            true => write!(f, "plain"),
            false => write!(f, "{}", out.join(", ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> TableLook {
        let mut prefix = vec![0; PREFIX_SIZE];
        prefix[LINE_COLOR] = 1;
        TableLook {
            prefix,
            begin: vec![0, 0, 40, 0, 60, 0, 0, 0, 0, 0, 2, 0],
            ..TableLook::default()
        }
    }

    #[test]
    fn properties_are_read_as_written() {
        let mut table = look();
        assert_eq!(table.words(), "fixed width");
        assert!(table.lines().is_empty());
        for words in [
            "between the margins, tabs at the left, tabs of equal width",
            "as wide as the window, next row by time, text around it",
            "fixed width at the center, row by a field, spacing of Notes 4",
            "fixed width at the right, captions",
            "fixed width",
        ] {
            table.set_words(words).unwrap();
            assert_eq!(table.words(), words);
            let has_time = table.lines().contains(&("row time", "2s".into()));
            assert_eq!(has_time, words.contains("by time"));
        }
        let lines = [
            ("row height", "1cm"),
            ("row spacing", "0.2cm"),
            ("column spacing", "0.3cm"),
            ("lines", "red, ridge"),
            ("background", "left column and top row red, others #e5e5e5"),
            (
                "frame",
                "solid 1px 2px, #123456, shadow 5px, inside 3px, outside 1px 2px 3px 4px",
            ),
            ("first tab", "10px"),
            ("HTML id", "Main"),
            ("HTML style", "a: b; c: d"),
        ];
        for (key, value) in lines {
            table.set(key, value).unwrap();
        }
        assert_eq!(table.id(), "Main");
        assert_eq!(table.lines(), lines.map(|(k, v)| (k, v.to_owned())));
        table.set("background", "white").unwrap();
        assert!(table.lines().contains(&("background", "white".into())));
        for (key, _) in lines {
            table.set(key, "").unwrap();
        }
        assert!(table.lines().is_empty());
        assert_eq!(
            (table.prefix, table.begin),
            (look().prefix, look().begin.clone())
        );
    }

    #[test]
    fn wrong_properties_are_refused() {
        let mut table = look();
        for (words, expected) in [
            ("fixed width, tabs, captions", "does not fit the others"),
            ("fixed width, tabs of equal width", "needs tabs"),
            ("wide", "'wide' is not known"),
            (
                "fixed width, text goes on in the next cell",
                "only be set in Designer",
            ),
        ] {
            let error = table.set_words(words).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
        for (key, value, expected) in [
            ("row height", "high", "high"),
            ("row time", "2s", "change by time"),
            ("first tab", "3cm", "no distance"),
            (
                "background",
                "every second row red",
                "the color of the other cells",
            ),
            ("background", "rod", "rod"),
            ("frame", "solid 1px, red, blue", "a second color"),
            ("frame", "thick", "'thick' is not possible"),
            ("lines", "wide", "wide"),
        ] {
            let error = table.set(key, value).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn columns_have_widths_or_shares() {
        let mut table = look();
        let text = "2cm, fitted 3cm, 25%, 75%";
        let columns = TableColumn::parse_all(text).unwrap();
        let shown = columns.iter().map(TableColumn::to_string);
        assert_eq!(shown.collect::<Vec<_>>().join(", "), text);
        assert!(table.set_columns(&columns).is_err());
        table.set_words("between the margins").unwrap();
        table.set_columns(&columns).unwrap();
        let cells: Vec<Vec<u8>> = columns
            .iter()
            .map(|c| {
                let share = c.share.unwrap_or(0).to_le_bytes();
                [&[0, 0, 0, 0][..], &c.width.to_le_bytes(), &share].concat()
            })
            .collect();
        assert_eq!(table.columns(&cells), columns);
        let edges = |left: u16, right: u16, count| {
            let mut cell = vec![0; 16];
            put_word(&mut cell, 2, left);
            put_word(&mut cell, 4, right);
            cell[SPAN] = count;
            cell
        };
        // The second one covers the first.
        let merged = table.columns(&[edges(100, 300, 1), edges(100, 900, 2)]);
        assert_eq!([merged[0].width, merged[1].width], [200, 600]);
        let error = table.set_columns(&TableColumn::parse_all("50%, 20%").unwrap());
        assert!(error.unwrap_err().contains("70% together"));
        assert!(TableColumn::parse_all("wide").is_err());
    }

    #[test]
    fn cells_are_read_as_written() {
        let plain = CellParts {
            cell: vec![0, 0, 0, 0, 0, 0, 0, 0, 0x55, 0, 0x11, 0x11, 1, 1, 0, 0],
            ..CellParts::default()
        };
        assert_eq!(plain.style().to_string(), "plain");
        for text in [
            "background red",
            "background system color, no lines",
            "background red to #123456 from the left, lines 1px 2px 3px 4px",
            "lines 10px, centered vertically",
            "bottom, image \"a, b.gif\" centered, column header, row header",
            "background transparent, transition rolling",
            // Quotation marks can be a part of the name.
            "image \"\"\"\" centered",
        ] {
            let style = CellStyle::parse(text).unwrap();
            assert_eq!(style.to_string(), text);
            let mut cell = plain.clone();
            cell.set_style(&style).unwrap();
            assert_eq!(cell.style(), style);
            cell.set_style(&plain.style()).unwrap();
            assert_eq!(cell.style(), plain.style());
        }
        for (text, expected) in [
            ("bottom, centered vertically", "does not fit the others"),
            ("back red", "back red"),
            ("lines 20px", "20px"),
            ("image \"\" once", "has no name"),
        ] {
            let error = CellStyle::parse(text).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
}

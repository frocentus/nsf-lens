//! Rich text as HTML: fonts, colors, paragraphs, lists, tables, sections,
//! pictures and links, as far as HTML has something similar.
//!
//! All text and every attribute is escaped, and links are only active for
//! schemes that cannot run scripts, because the contents are untrusted.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::bitmap::{read_bitmap, BitmapError};
use crate::cd::{
    begin_link, href_formula, href_target, image_ext, note_link, walk_cd, CdRecord, LinkTarget,
};
use crate::colors::color_by_number;
use crate::formula::{Function, Value};
use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};
use crate::{Formula, FormulaDocument, Settings};

const PARAGRAPH: u16 = 0x81;
const STYLE_REFERENCE: u16 = 0x83;
const STYLE_DEFINITION: u16 = 0xFF82;
/// The formula that hides the paragraphs of a style.
const STYLE_FORMULA: u16 = 0xFFBB;
/// The number of a style with a formula, and that of another one that has it too.
const SHARED_FORMULA: u16 = 0xBC;
const TEXT: u16 = 0xFF85;
const FONT_TABLE: u16 = 0xFF8B;
/// A shadow for the text that follows.
const TEXT_EFFECT: u16 = 0xFFC3;
const COLOR: u16 = 0xD2;
const CELL_COLOR: u16 = 0xD3;
const TABLE_PREFIX: u16 = 0xFFFB;
const BORDER: u16 = 0xFFFC;
const PROPERTY_END: u16 = 0xDE;
const ROW_LABEL: u16 = 0xFFE3;
const RULE: u16 = 0xFFC9;
const ANCHOR: u16 = 0xFFCB;
const BUTTON: u16 = 0xFFAB;
const SECTION_TITLE: u16 = 0xFFAC;
/// Hotspots and their ends; the second pair is for files, pop-ups and buttons.
const HOTSPOT: u16 = 0xFFAD;
const HOTSPOT_END: u16 = 0xAE;
const OLD_HOTSPOT: u16 = 0xFFA9;
const OLD_HOTSPOT_END: u16 = 0xAA;
/// Links to an address, which have no hotspot if a formula computes it.
const LINK: u16 = 0xFF7E;
const LINK_END: u16 = 0x7F;
const NOTE_LINK: u16 = 0xFF91;
const NOTE_LINK_IDS: u16 = 0xFF92;
const HREF: u16 = 0xFFF6;
const GRAPHIC: u16 = 0x99;
const BITMAP: u16 = 0x95;
/// Parts of drawings for other systems, which can come before a bitmap.
const DRAWING_FIRST: u16 = 0x9A;
const DRAWING_LAST: u16 = 0xA0;
const IMAGE_HEADER: u16 = 0x7D;
const IMAGE_REAL_TYPE: u16 = 0x52;
const IMAGE_SEGMENT: u16 = 0x7C;
const ALT_TEXT: u16 = 0xFFCA;

/// Notes measures in 1/1440 inch; a point is 1/72 inch, a pixel 1/96.
const TWIPS_PER_POINT: f32 = 20.0;
const TWIPS_PER_PIXEL: f32 = 15.0;
/// What Notes takes if the width of a shadow is not given.
const TABLE_SHADOW: u16 = 12;
/// The left margin that stands for no indentation.
const PAGE_LEFT: u16 = 1440;
/// Smaller distances are only the space between border and text of a cell.
const SMALLEST_INDENT: u16 = 100;
/// Deeper tables and sections are not nested any more.
const MAX_DEPTH: usize = 40;
/// Notes does not nest links; more open ones come from damaged data.
const MAX_WRAPS: usize = 4;

/// The style sheet that goes with the output of [`crate::Database::rich_text_html`].
pub const RICH_TEXT_CSS: &str = "\
.rt{font:10pt Helvetica,Arial,sans-serif;color:#000}\
.rt div,.rt li{white-space:pre-wrap;min-height:1.2em;tab-size:36pt}\
.rt .nowrap{white-space:pre}\
.rt ul,.rt ol{margin:0;padding-left:1.5em}\
.rt table{border-collapse:collapse;border-color:#000}\
.rt td{border:1px solid;border-color:inherit;padding:2px 4px;vertical-align:top}\
.rt summary{cursor:pointer}\
.rt details>*:not(summary){margin-left:1em}\
.rt img{vertical-align:bottom}\
.rt .label{font-weight:bold}\
.rt .popup{border-bottom:1px dotted}\
.rt .button{border:1px solid #808080;border-radius:3px;padding:0 .5em;background:#e8e8e8}\
.rt .missing{color:#808080;font-style:italic}\
.rt [hidden]{display:none}";

/// Something in a rich text that can lead to an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reference<'a> {
    Link(&'a LinkTarget),
    /// An attached file, by the name of its [`crate::FileObject`].
    File(&'a str),
}

/// One rich text field as HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichTextHtml {
    pub item_name: String,
    /// Elements for the body of a page, without a frame around them.
    pub html: String,
    /// Bytes that are not valid records; the field is incomplete if not 0.
    pub unread_bytes: usize,
    /// Why formulas could not be calculated, each reason once. Paragraphs that
    /// they may hide are shown, and a remark stands for a computed text.
    pub uncalculated: Vec<String>,
}

/// Escape text for HTML, also inside of quoted attributes. Characters that HTML
/// does not allow are left out.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\t' | '\n' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Where a link may lead: schemes that cannot run a script in the page.
fn safe_url(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some(name) = url.strip_prefix('#') {
        return (!name.is_empty()).then(|| format!("#{}", anchor_id(name)));
    }
    let (scheme, _) = url.split_once(':')?;
    let known = ["http", "https", "mailto", "ftp", "ftps", "tel", "notes"];
    let known = known.iter().any(|k| scheme.eq_ignore_ascii_case(k));
    (known && !url.contains(char::is_control)).then(|| url.to_owned())
}

/// The address under which Notes opens a note, a view or a database.
fn notes_url(database: Option<&str>, view: Option<&str>, document: Option<&str>) -> Option<String> {
    let mut out = format!("notes:///{}", database?);
    if view.is_some() || document.is_some() {
        write!(out, "/{}", view.unwrap_or("0")).ok()?;
    }
    if let Some(document) = document {
        write!(out, "/{document}").ok()?;
    }
    Some(out)
}

fn anchor_id(name: &str) -> String {
    let allowed = |c: char| c.is_alphanumeric() || "-_.".contains(c);
    let name = name.chars().map(|c| if allowed(c) { c } else { '_' });
    std::iter::once('a')
        .chain(std::iter::once('-'))
        .chain(name)
        .collect()
}

/// The names from the field `$Fonts` by number, as CSS font families.
pub(crate) fn font_names(value: &[u8]) -> HashMap<u8, String> {
    const ENTRY: usize = 34;
    let mut out = HashMap::new();
    for record in walk_cd(value).records {
        if record.signature != FONT_TABLE || record.body.len() < 2 {
            continue;
        }
        for entry in record.body[2..].chunks_exact(ENTRY) {
            let name = decode_lmbcs(entry[2..].split(|&b| b == 0).next().unwrap_or_default());
            let allowed = |c: char| c.is_alphanumeric() || " -_".contains(c);
            if name.is_empty() || !name.chars().all(allowed) {
                continue;
            }
            // Pitch in the low bits, family above, as in Windows.
            let fallback = match (entry[1] & 3, entry[1] >> 4) {
                (1, _) => "monospace",
                (_, 1) => "serif",
                _ => "sans-serif",
            };
            out.insert(entry[0], format!("'{name}',{fallback}"));
        }
    }
    out
}

/// What the renderer needs besides the records.
pub(crate) struct Context<'a> {
    pub targets: &'a [LinkTarget],
    pub fonts: &'a HashMap<u8, String>,
    /// The address to use instead of the usual one, if there is one.
    pub resolve: &'a dyn Fn(Reference<'_>) -> Option<String>,
    /// Without it, formulas are not calculated.
    pub formulas: Option<Formulas<'a>>,
}

/// The document that the formulas are calculated for.
#[derive(Clone, Copy)]
pub(crate) struct Formulas<'a> {
    pub document: &'a dyn FormulaDocument,
    pub settings: &'a Settings,
}

impl Formulas<'_> {
    fn value(&self, compiled: &[u8]) -> Result<Value, String> {
        let formula = Formula::from_compiled(compiled);
        let formula = formula.map_err(|_| "a formula cannot be read".to_owned())?;
        let result = formula.evaluate(self, self.settings);
        Ok(result.map_err(|e| e.to_string())?.value)
    }

    fn text(&self, compiled: &[u8]) -> Result<String, String> {
        Ok(self.value(compiled)?.displayed(&self.settings.locale))
    }
}

/// The pages show what readers see in the Notes client.
impl FormulaDocument for Formulas<'_> {
    fn item(&self, name: &str) -> Option<Value> {
        self.document.item(name)
    }

    fn function(&self, function: Function, arguments: &[Value]) -> Option<Value> {
        match (function.name()?, arguments) {
            ("ClientType", []) => Some(Value::text("Notes")),
            _ => self.document.function(function, arguments),
        }
    }
}

/// The items of one field as HTML.
pub(crate) fn render(name: &str, values: &[&[u8]], context: &Context<'_>) -> RichTextHtml {
    let walks: Vec<_> = values.iter().map(|value| walk_cd(value)).collect();
    let unread = walks.iter().map(|w| w.unread).sum();
    let records: Vec<_> = walks.into_iter().flat_map(|w| w.records).collect();
    let mut renderer = Renderer {
        records: &records,
        context,
        styles: HashMap::new(),
        conditions: HashMap::new(),
        calculated: HashSet::new(),
        style: Style::default(),
        stack: vec![Container::new(Kind::Root)],
        paragraph: None,
        wraps: Vec::new(),
        hotspots: Vec::new(),
        effect: 0,
        uncalculated: Vec::new(),
    };
    let mut at = 0;
    while at < records.len() {
        at = renderer.record(at);
    }
    let uncalculated = std::mem::take(&mut renderer.uncalculated);
    RichTextHtml {
        item_name: name.to_owned(),
        html: renderer.finish(),
        unread_bytes: unread,
        uncalculated,
    }
}

/// A paragraph style.
#[derive(Debug, Clone, Default)]
struct Style {
    alignment: u16,
    line_spacing: u16,
    before: u16,
    after: u16,
    left: u16,
    first_line: u16,
    /// Positions of the tab stops, from the same edge as the margins.
    tabs: Vec<u16>,
    flags: u16,
    flags2: u16,
    /// The result of the formula that hides it.
    hidden_by_formula: bool,
}

impl Style {
    fn parse(body: &[u8]) -> Self {
        let at = |i| {
            body.get(i..i + 2)
                .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
        };
        Self {
            alignment: at(2),
            line_spacing: at(4),
            before: at(6),
            after: at(8),
            left: at(10),
            first_line: at(14),
            // Decimal tabs are negative.
            tabs: (0..usize::from(at(16)).min(20))
                .map(|i| (at(18 + 2 * i) as i16).unsigned_abs())
                .collect(),
            flags: at(58),
            flags2: at(64),
            hidden_by_formula: false,
        }
    }

    /// Where a tab in a line ends, counted from the left margin, if there are
    /// enough tab stops.
    fn tab_stop(&self, first_line: bool, number: usize) -> Option<u16> {
        // A margin in percent has no fixed value.
        if self.flags2 & 0x0008 != 0 {
            return None;
        }
        let start = if first_line {
            self.first_line
        } else {
            self.left
        };
        let stop = self.tabs.iter().filter(|t| **t > start).nth(number)?;
        Some(stop.saturating_sub(self.left))
    }

    fn list(&self) -> Option<List> {
        let (numbers, bullets) = (self.flags & 0x1000 != 0, self.flags & 0x0400 != 0);
        let kind = self.flags2 & 0x3802;
        match (numbers, bullets) {
            (true, _) => Some(match kind {
                0x1800 => List::Numbers("upper-alpha"),
                0x1802 => List::Numbers("lower-alpha"),
                0x0802 => List::Numbers("upper-roman"),
                0x1002 => List::Numbers("lower-roman"),
                _ => List::Numbers("decimal"),
            }),
            (_, true) => Some(match kind {
                0x0002 => List::Marks("'\u{2611} '"),
                0x2000 => List::Marks("'\u{2610} '"),
                0x0800 => List::Marks("circle"),
                0x1000 => List::Marks("square"),
                _ => List::Marks("disc"),
            }),
            _ => None,
        }
    }

    /// Hidden from readers or from the Notes client.
    fn hidden(&self) -> bool {
        self.flags & 0x8010 != 0 || self.hidden_by_formula
    }

    fn has_formula(&self) -> bool {
        self.flags & 0x0800 != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Numbers(&'static str),
    Marks(&'static str),
}

#[derive(Debug)]
struct Cell {
    row: usize,
    column: usize,
    left: u16,
    right: u16,
    share: u16,
    /// Widths in pixels: left, right, top, bottom.
    borders: [u8; 4],
    flags: u8,
    rows: usize,
    columns: usize,
    color: Option<String>,
    label: Option<String>,
    html: String,
    /// It has only hidden contents.
    hidden: bool,
}

impl Cell {
    fn parse(body: &[u8]) -> Option<Self> {
        if body.len() < 10 {
            return None;
        }
        let word = |i: usize| (body.len() >= i + 2).then(|| u16_at(body, i));
        let side = |bits: u16, width: u16, i: u16| (bits >> (width * i) & ((1 << width) - 1)) as u8;
        let flags = body[9];
        let borders = match word(10) {
            Some(bits) if flags & 2 != 0 => [0, 1, 2, 3].map(|i| side(bits, 4, i)),
            _ => [0, 1, 2, 3].map(|i| side(u16::from(body[8]), 2, i)),
        };
        let span = |i: usize| usize::from(body.get(i).copied().unwrap_or(1).max(1));
        let number = word(14).filter(|_| flags & 1 != 0).unwrap_or(0xFFFF);
        Some(Self {
            row: body[0].into(),
            column: body[1].into(),
            left: u16_at(body, 2),
            right: u16_at(body, 4),
            share: u16_at(body, 6),
            borders,
            flags,
            rows: span(12),
            columns: span(13),
            color: numbered_color(number),
            label: None,
            html: String::new(),
            hidden: false,
        })
    }

    /// Covered by a merged cell, whose contents are in its last cell.
    fn is_covered(&self) -> bool {
        self.flags & 0x0C != 0
    }
}

#[derive(Debug, Default)]
struct Table {
    /// The columns have shares of the width of the window.
    fits: bool,
    border_color: Option<String>,
    /// Properties for the frame and the shadow around it.
    frame: Vec<String>,
    /// Which cells have the first of the two colors, and which the second.
    pattern: u16,
    colors: [Option<String>; 2],
    /// The number of columns that the table should have.
    columns: usize,
    cells: Vec<Cell>,
}

#[derive(Debug)]
enum Kind {
    Root,
    /// The element that starts it, with the title.
    Section(String),
    Table(Table),
    Cell(Cell),
}

/// Something that paragraphs are put into.
#[derive(Debug)]
struct Container {
    kind: Kind,
    html: String,
    /// Does it have contents that are visible, and some that are hidden?
    visible: bool,
    hidden: bool,
    /// The list that has begun, and its indentation.
    list: Option<(List, u16)>,
    /// Last number of the numbered lists by indentation.
    numbers: Vec<(u16, u32)>,
}

impl Container {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            html: String::new(),
            visible: false,
            hidden: false,
            list: None,
            numbers: Vec::new(),
        }
    }

    fn end_list(&mut self) {
        match self.list.take() {
            Some((List::Numbers(_), _)) => self.html.push_str("</ol>"),
            Some((List::Marks(_), _)) => self.html.push_str("</ul>"),
            None => {}
        }
    }

    fn next_number(&mut self, indent: u16) -> u32 {
        self.numbers.retain(|n| n.0 <= indent);
        match self.numbers.iter_mut().find(|n| n.0 == indent) {
            Some((_, number)) => {
                *number += 1;
                *number
            }
            None => {
                self.numbers.push((indent, 1));
                1
            }
        }
    }
}

#[derive(Debug, Default)]
struct Paragraph {
    html: String,
    has_content: bool,
    /// Tabs of the current line, and whether it is not the first one.
    tabs: usize,
    next_line: bool,
}

/// An element around text that can go on over several paragraphs.
#[derive(Debug, Clone)]
struct Wrap {
    begin: String,
    end: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
enum Hotspot {
    /// Has an element in `wraps`.
    Wrapped,
    /// A file; its graphics are only an icon. `true` if it has an element in
    /// `wraps`.
    File(bool),
    /// `true` as soon as its title was found.
    Section(bool),
    /// A computed text; the text inside of it only has the font.
    Computed,
    /// A link that ends with a record of its own. `true` if it has an element
    /// in `wraps`.
    Link(bool),
    Other,
}

struct Renderer<'a> {
    records: &'a [CdRecord<'a>],
    context: &'a Context<'a>,
    styles: HashMap<u16, Style>,
    /// The formulas that hide the paragraphs of a style.
    conditions: HashMap<u16, &'a [u8]>,
    /// The styles whose formulas are calculated.
    calculated: HashSet<u16>,
    style: Style,
    stack: Vec<Container>,
    paragraph: Option<Paragraph>,
    wraps: Vec<Wrap>,
    hotspots: Vec<Hotspot>,
    /// The attributes of the last text effect until its text comes.
    effect: u8,
    uncalculated: Vec<String>,
}

impl Renderer<'_> {
    /// Handle the record at `at` and return the position to go on from.
    fn record(&mut self, at: usize) -> usize {
        let record = self.records[at];
        let body = record.body;
        match record.signature {
            PARAGRAPH => {
                self.end_paragraph(true);
                self.begin_paragraph();
            }
            STYLE_DEFINITION if body.len() >= 2 => {
                self.calculated.remove(&u16_at(body, 0));
                self.styles.insert(u16_at(body, 0), Style::parse(body));
            }
            STYLE_REFERENCE if body.len() >= 2 => {
                let number = u16_at(body, 0);
                self.calculate_style(number);
                let style = self.styles.get(&number);
                self.style = style.cloned().unwrap_or_default();
            }
            // The number of the style, 8 bytes, and the formula.
            STYLE_FORMULA if body.len() > 10 => {
                self.calculated.remove(&u16_at(body, 0));
                self.conditions.insert(u16_at(body, 0), &body[10..]);
            }
            TEXT if self.hotspots.last() == Some(&Hotspot::Computed) => {}
            TEXT if body.len() >= 4 => {
                let text = decode_lmbcs(&body[4..]);
                if !text.is_empty() {
                    let color = self.color_after(at, 1);
                    let html = self.styled(&text, &body[..4], color);
                    let shadow = match std::mem::take(&mut self.effect) & 0xB0 {
                        0x80 => "2px 2px 2px #808080",
                        0x90 => "-1px -1px #fff,1px 1px #808080",
                        0xA0 => "-1px -1px #808080,1px 1px #fff",
                        _ => "",
                    };
                    let html = match shadow {
                        "" => html,
                        _ => format!("<span style=\"text-shadow:{shadow}\">{html}</span>"),
                    };
                    self.text_with_tabs(&html);
                }
            }
            TEXT_EFFECT if body.len() >= 2 => self.effect = body[1],
            RULE => self.rule(at),
            ANCHOR if body.len() > 6 => {
                let name = decode_lmbcs(until_nul(&body[6..]));
                let html = format!("<a id=\"{}\"></a>", escape_html(&anchor_id(&name)));
                self.inline(&html);
            }
            BUTTON if body.len() > 12 => {
                let label = escape_html(&decode_lmbcs(until_nul(&body[12..])));
                self.inline(&format!("<span class=\"button\">{label}</span>"));
            }
            HOTSPOT | OLD_HOTSPOT => self.begin_hotspot(at),
            HOTSPOT_END | OLD_HOTSPOT_END => self.end_hotspot(),
            LINK => self.begin_computed_link(at),
            LINK_END => {
                if let Some(Hotspot::Link(_)) = self.hotspots.last() {
                    self.end_hotspot();
                }
            }
            SECTION_TITLE => self.section_title(at),
            NOTE_LINK | NOTE_LINK_IDS if !self.belongs_to_hotspot(at) => {
                if let Some(link) = note_link(&record, self.context.targets) {
                    let text = match link.description.trim() {
                        "" => "Link",
                        text => text,
                    };
                    let begin = self.link_element(&link.target);
                    let html = format!("{begin}\u{1F4C4} {}</a>", escape_html(text));
                    self.inline(&html);
                }
            }
            GRAPHIC | IMAGE_HEADER => return self.picture(at),
            // Nested tables have signatures of their own.
            0xA3 | 0xCF => self.begin_table(at),
            0xA4 | 0xD0 => {
                if let Some(cell) = Cell::parse(body) {
                    self.begin_cell(cell);
                }
            }
            0xA5 | 0xD1 => self.end_table(),
            CELL_COLOR => {
                let to_right = self.cell_ref().is_some_and(|c| c.flags & 0x40 != 0);
                let color = fill(body, if to_right { "to right," } else { "" });
                if let Some(cell) = self.cell().filter(|_| color.is_some()) {
                    cell.color = color;
                }
            }
            ROW_LABEL => {
                let label = decode_lmbcs(until_nul(body.get(..128).unwrap_or(body)));
                if let Some(cell) = self.cell().filter(|_| !label.is_empty()) {
                    cell.label = Some(label);
                }
            }
            _ => {}
        }
        at + 1
    }

    /// Calculate the formula of a style when it is used for the first time.
    fn calculate_style(&mut self, number: u16) {
        let style = self.styles.get(&number).filter(|s| s.has_formula());
        let (Some(_), Some(formulas)) = (style, self.context.formulas) else {
            return;
        };
        // The record with the other style comes later than its first use.
        let mut shared = self.records.iter().filter(|r| {
            r.signature == SHARED_FORMULA && r.body.len() >= 4 && u16_at(r.body, 2) == number
        });
        let condition = self.conditions.get(&number).or_else(|| {
            let from = shared.next()?;
            self.conditions.get(&u16_at(from.body, 0))
        });
        let Some(condition) = condition
            .copied()
            .filter(|_| self.calculated.insert(number))
        else {
            return;
        };
        let hidden = formulas.value(condition).map(|value| value.is_true());
        let hidden = self.calculated(hidden).unwrap_or(false);
        if let Some(style) = self.styles.get_mut(&number) {
            style.hidden_by_formula = hidden;
        }
    }

    /// Keep the reason why there is no result.
    fn calculated<T>(&mut self, result: Result<T, String>) -> Option<T> {
        result
            .map_err(|reason| {
                if !self.uncalculated.contains(&reason) {
                    self.uncalculated.push(reason);
                }
            })
            .ok()
    }

    /// The text that a formula computes, if formulas are calculated.
    fn computed(&mut self, formula: &[u8]) -> Option<String> {
        let formulas = self.context.formulas?;
        self.calculated(formulas.text(formula))
    }

    /// The color record that follows a record within `distance` records.
    fn color_after(&self, at: usize, distance: usize) -> Option<&[u8]> {
        let next = self.records.get(at + 1..)?.iter().take(distance);
        let mut next = next.skip_while(|r| r.signature == TEXT && r.body.len() <= 4);
        next.next().filter(|r| r.signature == COLOR).map(|r| r.body)
    }

    /// Text in its font. `font` has four bytes.
    fn styled(&self, text: &str, font: &[u8], color: Option<&[u8]>) -> String {
        // NUL is a line break inside Notes text.
        let text = escape_html(&text.replace('\0', "\n")).replace('\n', "<br>");
        let mut css = String::new();
        let mut property = |name: &str, value: &str| {
            let _ = write!(css, "{name}:{value};");
        };
        match font[0] {
            1..=3 => {}
            0 => property("font-family", "'Times New Roman',serif"),
            4 => property("font-family", "'Courier New',monospace"),
            face => {
                if let Some(name) = self.context.fonts.get(&face) {
                    property("font-family", name);
                }
            }
        }
        let has = |bit: u8| font[1] & bit != 0;
        if has(1) {
            property("font-weight", "bold");
        }
        if has(2) {
            property("font-style", "italic");
        }
        match (has(4), has(8)) {
            (true, true) => property("text-decoration", "underline line-through"),
            (true, false) => property("text-decoration", "underline"),
            (false, true) => property("text-decoration", "line-through"),
            _ => {}
        }
        if !matches!(font[3], 0 | 10) {
            property("font-size", &format!("{}pt", font[3]));
        }
        let number = numbered_color(font[2].into()).filter(|_| font[2] != 0);
        let exact = color.and_then(rgb);
        if let Some(color) = exact.or(number) {
            property("color", &color);
        }
        // Text can be marked with one of three colors.
        match color.filter(|c| c.len() >= 2).map_or(0, |c| u16_at(c, 0)) & 0xE000 {
            0x8000 => property("background", "#ffff00"),
            0x4000 => property("background", "#ffc0cb"),
            0x2000 => property("background", "#00ffff"),
            _ => {}
        }
        let text = match (font[1] & 0x10 != 0, font[1] & 0x20 != 0) {
            (true, _) => format!("<sup>{text}</sup>"),
            (_, true) => format!("<sub>{text}</sub>"),
            _ => text,
        };
        match css.is_empty() {
            true => text,
            false => format!(
                "<span style=\"{}\">{text}</span>",
                css.trim_end_matches(';')
            ),
        }
    }

    fn begin_paragraph(&mut self) {
        let html = self.wraps.iter().map(|w| w.begin.as_str()).collect();
        self.paragraph = Some(Paragraph {
            html,
            has_content: false,
            ..Paragraph::default()
        });
    }

    /// Add text. A tab goes to the next multiple of its size, counted from the
    /// left margin, so each one gets the position of its stop as the size.
    fn text_with_tabs(&mut self, html: &str) {
        if !html.contains('\t') && !html.contains("<br>") {
            return self.inline(html);
        }
        if self.paragraph.is_none() {
            self.begin_paragraph();
        }
        let (mut tabs, mut next_line) = match &self.paragraph {
            Some(p) => (p.tabs, p.next_line),
            None => (0, false),
        };
        let mut out = String::with_capacity(html.len());
        for (i, line) in html.split("<br>").enumerate() {
            if i > 0 {
                out.push_str("<br>");
                (tabs, next_line) = (0, true);
            }
            for (i, part) in line.split('\t').enumerate() {
                if i > 0 {
                    let hanging = self.style.left.saturating_sub(self.style.first_line);
                    match self.style.tab_stop(!next_line, tabs) {
                        // To the margin itself, from the left of it.
                        Some(0) => {
                            let size = points(i32::from(hanging));
                            let _ = write!(out, "<span style=\"tab-size:{size}\">\t</span>");
                        }
                        Some(stop) => {
                            let size = points(i32::from(stop));
                            let _ = write!(out, "<span style=\"tab-size:{size}\">\t</span>");
                        }
                        None => out.push('\t'),
                    }
                    tabs += 1;
                }
                out.push_str(part);
            }
        }
        self.inline(&out);
        if let Some(paragraph) = &mut self.paragraph {
            (paragraph.tabs, paragraph.next_line) = (tabs, next_line);
        }
    }

    /// Add content to the paragraph; it begins one if necessary.
    fn inline(&mut self, html: &str) {
        if self.paragraph.is_none() {
            self.begin_paragraph();
        }
        if let Some(paragraph) = &mut self.paragraph {
            paragraph.html.push_str(html);
            paragraph.has_content = true;
        }
    }

    /// Put the paragraph into its container; an empty one only if wanted.
    fn end_paragraph(&mut self, keep_empty: bool) {
        let Some(mut paragraph) = self.paragraph.take() else {
            return;
        };
        if !paragraph.has_content && !keep_empty {
            return;
        }
        for wrap in self.wraps.iter().rev() {
            paragraph.html.push_str(wrap.end);
        }
        let hidden = self.style.hidden();
        let style = &self.style;
        let base = match self.cell_ref() {
            Some(cell) => cell.left,
            None => PAGE_LEFT,
        };
        // A margin in percent has no fixed value.
        let left = if style.flags2 & 0x0008 != 0 {
            0
        } else {
            style.left
        };
        let indent = match left.saturating_sub(base) {
            n if n < SMALLEST_INDENT => 0,
            n => n,
        };
        let list = style.list();
        let mut css = String::new();
        let mut property = |name: &str, value: &str| {
            let _ = write!(css, "{name}:{value};");
        };
        match style.alignment {
            1 => property("text-align", "right"),
            2 => property("text-align", "justify"),
            3 => property("text-align", "center"),
            _ => {}
        }
        match style.line_spacing {
            1 => property("line-height", "1.8"),
            2 => property("line-height", "2.4"),
            _ => {}
        }
        let half_lines = |n: u16| format!("{}em", f32::from(n.min(20)) * 0.6);
        if style.before > 0 {
            property("margin-top", &half_lines(style.before));
        }
        if style.after > 0 {
            property("margin-bottom", &half_lines(style.after));
        }
        if list.is_none() {
            if indent > 0 {
                property("margin-left", &points(i32::from(indent)));
            }
            let first = i32::from(style.first_line) - i32::from(style.left);
            if left > 0 && style.flags2 & 0x0020 == 0 && first.abs() >= 20 {
                property("text-indent", &points(first));
            }
        }
        if style.flags & 0x0001 != 0 {
            property("break-before", "page");
        }
        let mut attributes = String::new();
        if style.alignment == 4 {
            attributes.push_str(" class=\"nowrap\"");
        }
        if style.flags2 & 0x4000 != 0 {
            attributes.push_str(" dir=\"rtl\"");
        }
        if hidden {
            attributes.push_str(" hidden");
        }
        if !css.is_empty() {
            let _ = write!(attributes, " style=\"{}\"", css.trim_end_matches(';'));
        }
        let container = self.stack.last_mut().expect("the root stays");
        if hidden {
            // It does not count, and a list goes on after it.
            container.hidden = true;
            let tag = container.list.map_or("div", |_| "li");
            let html = &paragraph.html;
            let _ = writeln!(container.html, "<{tag}{attributes}>{html}</{tag}>");
            return;
        }
        container.visible = true;
        match list {
            Some(list) => {
                if container.list != Some((list, indent)) {
                    container.end_list();
                    let (tag, kind) = match list {
                        List::Numbers(kind) => ("ol", kind),
                        List::Marks(kind) => ("ul", kind),
                    };
                    let mut css = format!("list-style-type:{kind}");
                    if indent > 0 {
                        let _ = write!(css, ";margin-left:{}", points(i32::from(indent)));
                    }
                    let _ = write!(container.html, "<{tag} style=\"{css}\">");
                    container.list = Some((list, indent));
                }
                let number = match list {
                    // Lists that are nested or interrupted go on counting.
                    List::Numbers(_) => format!(" value=\"{}\"", container.next_number(indent)),
                    List::Marks(_) => {
                        container.numbers.retain(|n| n.0 < indent);
                        String::new()
                    }
                };
                let html = &paragraph.html;
                let _ = write!(container.html, "<li{number}{attributes}>{html}</li>");
            }
            None => {
                container.end_list();
                container.numbers.retain(|n| n.0 < indent);
                let html = &paragraph.html;
                let _ = writeln!(container.html, "<div{attributes}>{html}</div>");
            }
        }
    }

    fn rule(&mut self, at: usize) {
        let body = self.records[at].body;
        if body.len() < 8 {
            return;
        }
        let (flags, width, height) = (u32_at(body, 0), u16_at(body, 4), u16_at(body, 6));
        let width = match flags & 4 != 0 {
            true => format!("{}%", width.min(100)),
            false => points(i32::from(width)),
        };
        let color = self.color_after(at, 2).and_then(|value| fill(value, ""));
        let color = color.unwrap_or_else(|| "#808080".to_owned());
        let height = (f32::from(height) / TWIPS_PER_PIXEL).round().max(1.0);
        let css = format!("width:{width};height:{height}px;background:{color};border:0;margin:0");
        self.inline(&format!("<hr style=\"{css}\">"));
    }

    /// The link that starts at a hotspot record, or `None`.
    fn hotspot_link(&self, at: usize) -> Option<LinkTarget> {
        let before = self.records[..at].iter().rev();
        let mut before = before.skip_while(|r| matches!(r.signature, 0xFFF2 | 0xFF7E));
        let href = before.next().filter(|r| r.signature == HREF);
        let href = href.and_then(|r| href_target(r.body, self.context.targets));
        let link = begin_link(self.records[at].body, href)?;
        if link.target != LinkTarget::Unknown {
            return Some(link.target);
        }
        let inner = self.first_note_link(at);
        let inner = inner.and_then(|i| note_link(&self.records[i], self.context.targets));
        Some(inner.map_or(LinkTarget::Unknown, |l| l.target))
    }

    /// The link to a note inside of the hotspot at `at`.
    fn first_note_link(&self, at: usize) -> Option<usize> {
        let ends = [HOTSPOT, OLD_HOTSPOT, HOTSPOT_END, OLD_HOTSPOT_END];
        let range = at + 1..self.records.len();
        let mut range = range.take_while(|&i| !ends.contains(&self.records[i].signature));
        range.find(|&i| matches!(self.records[i].signature, NOTE_LINK | NOTE_LINK_IDS))
    }

    /// Is this link to a note the target of the hotspot around it?
    fn belongs_to_hotspot(&self, at: usize) -> bool {
        let ends = [OLD_HOTSPOT, HOTSPOT_END, OLD_HOTSPOT_END];
        for i in (0..at).rev() {
            let record = &self.records[i];
            match record.signature {
                HOTSPOT => return record.body.starts_with(&[11, 0]),
                NOTE_LINK | NOTE_LINK_IDS => return false,
                signature if ends.contains(&signature) => return false,
                _ => {}
            }
        }
        false
    }

    fn link_element(&self, target: &LinkTarget) -> String {
        let address = (self.context.resolve)(Reference::Link(target)).or_else(|| match target {
            LinkTarget::Url { url } => safe_url(url),
            LinkTarget::Notes {
                database,
                view,
                document,
            } => notes_url(database.as_deref(), view.as_deref(), document.as_deref()),
            LinkTarget::Unknown => None,
        });
        match (address, target) {
            (Some(address), _) => format!("<a href=\"{}\">", escape_html(&address)),
            // Not active, but it can still be seen.
            (None, LinkTarget::Url { url }) => format!("<a title=\"{}\">", escape_html(url)),
            _ => "<a>".to_owned(),
        }
    }

    fn begin_hotspot(&mut self, at: usize) {
        let body = self.records[at].body;
        if body.len() < 8 {
            self.hotspots.push(Hotspot::Other);
            return;
        }
        let (kind, flags) = (u16_at(body, 0), u32_at(body, 2));
        let data = body.get(8..8 + usize::from(u16_at(body, 6)));
        let is_formula = flags & 0x0004_0010 != 0;
        if self.wraps.len() >= MAX_WRAPS {
            self.hotspots.push(Hotspot::Other);
            return;
        }
        if let Some(target) = self.hotspot_link(at) {
            let begin = self.link_element(&target);
            self.begin_wrap(begin, "</a>");
            self.hotspots.push(Hotspot::Wrapped);
            return;
        }
        let hotspot = match kind {
            1 | 22 if !is_formula => {
                let text = decode_lmbcs(until_nul(data.unwrap_or_default()));
                self.begin_pop_up(&text)
            }
            1 if flags & 0x0004_0000 != 0 => match self.computed(data.unwrap_or_default()) {
                Some(text) => {
                    let (font, color) = self.font_inside(at);
                    if !text.is_empty() {
                        let html = self.styled(&text, &font, color);
                        self.inline(&html);
                    }
                    Hotspot::Computed
                }
                None => {
                    self.missing("computed text");
                    Hotspot::Other
                }
            },
            1 | 22 => match self.computed(data.unwrap_or_default()) {
                Some(text) => self.begin_pop_up(&text),
                None => Hotspot::Other,
            },
            4 => {
                let name = decode_lmbcs(until_nul(data.unwrap_or_default()));
                let address = (self.context.resolve)(Reference::File(&name));
                if let Some(address) = &address {
                    let begin = format!("<a href=\"{}\">", escape_html(address));
                    self.begin_wrap(begin, "</a>");
                }
                self.inline("\u{1F4CE} ");
                Hotspot::File(address.is_some())
            }
            7 | 12 | 13 => Hotspot::Section(false),
            _ => Hotspot::Other,
        };
        self.hotspots.push(hotspot);
    }

    fn begin_pop_up(&mut self, text: &str) -> Hotspot {
        let begin = format!("<span class=\"popup\" title=\"{}\">", escape_html(text));
        self.begin_wrap(begin, "</span>");
        Hotspot::Wrapped
    }

    /// The font and color of the first text inside of a hotspot.
    fn font_inside(&self, at: usize) -> ([u8; 4], Option<&[u8]>) {
        let ends = [HOTSPOT, OLD_HOTSPOT, HOTSPOT_END, OLD_HOTSPOT_END];
        let range = at + 1..self.records.len();
        let mut range = range.take_while(|&i| !ends.contains(&self.records[i].signature));
        let text = range.find_map(|i| {
            let record = &self.records[i];
            let font = record.body.get(..4).filter(|_| record.signature == TEXT)?;
            Some(([font[0], font[1], font[2], font[3]], self.color_after(i, 1)))
        });
        text.unwrap_or(([1, 0, 0, 10], None))
    }

    /// A link with a formula for its address. Other links have a hotspot too,
    /// which begins them.
    fn begin_computed_link(&mut self, at: usize) {
        let href = self.records.get(at + 1).filter(|r| r.signature == HREF);
        let Some(formula) = href.and_then(|r| href_formula(r.body)) else {
            return;
        };
        let url = self.computed(formula).filter(|url| !url.trim().is_empty());
        let url = url.filter(|_| self.wraps.len() < MAX_WRAPS);
        if let Some(url) = &url {
            let begin = self.link_element(&LinkTarget::Url { url: url.clone() });
            self.begin_wrap(begin, "</a>");
        }
        self.hotspots.push(Hotspot::Link(url.is_some()));
    }

    fn end_hotspot(&mut self) {
        match self.hotspots.pop() {
            Some(Hotspot::Wrapped | Hotspot::File(true) | Hotspot::Link(true)) => {
                if let (Some(wrap), Some(paragraph)) = (self.wraps.pop(), &mut self.paragraph) {
                    paragraph.html.push_str(wrap.end);
                }
            }
            Some(Hotspot::Section(true)) => {
                self.end_paragraph(false);
                let top = self.stack.last().map(|c| &c.kind);
                if matches!(top, Some(Kind::Section(_))) {
                    self.end_container();
                }
            }
            _ => {}
        }
    }

    fn begin_wrap(&mut self, begin: String, end: &'static str) {
        if let Some(paragraph) = &mut self.paragraph {
            paragraph.html.push_str(&begin);
        }
        self.wraps.push(Wrap { begin, end });
    }

    fn section_title(&mut self, at: usize) {
        let body = self.records[at].body;
        let Some(Hotspot::Section(titled @ false)) = self.hotspots.last_mut() else {
            return;
        };
        if body.len() < 8 || self.stack.len() >= MAX_DEPTH {
            return;
        }
        // Notes shows the contents of a section with a hidden title without it.
        let hidden = self.style.hidden();
        *titled = !hidden;
        let flags = u32_at(body, 0);
        let start = if flags & 0x0400_0000 != 0 { 10 } else { 8 };
        let title = body.get(start..).unwrap_or_default();
        let title = match flags & 0x2000 != 0 {
            false => decode_lmbcs(until_nul(title)),
            true => self
                .computed(title)
                .unwrap_or_else(|| "[computed title]".to_owned()),
        };
        let title = self.styled(&title, &body[4..8], self.color_after(at, 1));
        if hidden {
            self.inline(&title);
            return;
        }
        // Expanded as it was saved, or always when reading.
        let open = if flags & 0x12 != 0 { " open" } else { "" };
        self.end_paragraph(false);
        let begin = format!("<details{open}><summary>{title}</summary>");
        self.stack.push(Container::new(Kind::Section(begin)));
    }

    /// Something that cannot be shown.
    fn missing(&mut self, what: &str) {
        self.inline(&format!("<span class=\"missing\">[{what}]</span>"));
    }

    /// A picture and all records that belong to it.
    fn picture(&mut self, at: usize) -> usize {
        let record = |i: usize| self.records.get(i);
        let mut size = None;
        let mut next = at;
        if let Some(graphic) = record(at).filter(|r| r.signature == GRAPHIC) {
            let body = graphic.body;
            if body.len() >= 18 && u16_at(body, 16) != 0 {
                size = Some((u16_at(body, 0), u16_at(body, 2)));
            }
            next += 1;
        }
        let drawing = next;
        let is_drawing = |r: &CdRecord| (DRAWING_FIRST..=DRAWING_LAST).contains(&r.signature);
        while record(next).is_some_and(is_drawing) {
            next += 1;
        }
        let drawing = next > drawing;
        let is_icon = self.hotspots.iter().any(|h| matches!(h, Hotspot::File(_)));
        if record(next).is_some_and(|r| r.signature == BITMAP) {
            let (bitmap, used) = read_bitmap(&self.records[next..]);
            next += used;
            let description = self.picture_description(&mut next);
            match bitmap {
                _ if is_icon => {}
                Ok(bitmap) => {
                    let own = (bitmap.width.into(), bitmap.height.into());
                    self.show_picture(&bitmap.to_png(), size, own, &description);
                }
                Err(BitmapError::Unsupported) => self.missing("picture in an old format"),
                Err(BitmapError::Damaged) => self.missing("incomplete picture"),
            }
            return next;
        }
        let Some(header) = record(next).filter(|r| r.signature == IMAGE_HEADER) else {
            // A graphic without a picture is only a frame.
            if drawing && !is_icon {
                self.missing("drawing in a format that browsers cannot show");
            }
            return next;
        };
        next += 1;
        let mut data = Vec::new();
        let mut segments = 0;
        while let Some(r) =
            record(next).filter(|r| matches!(r.signature, IMAGE_REAL_TYPE | IMAGE_SEGMENT))
        {
            if r.signature == IMAGE_SEGMENT && r.body.len() >= 4 {
                let end = 4 + usize::from(u16_at(r.body, 0));
                data.extend_from_slice(r.body.get(4..end).unwrap_or_default());
                segments += 1;
            }
            next += 1;
        }
        let description = self.picture_description(&mut next);
        if is_icon {
            return next;
        }
        let header = header.body;
        if header.len() < 14 {
            return next;
        }
        let (length, count) = (u32_at(header, 6) as usize, u32_at(header, 10) as usize);
        if data.is_empty() && length == 0 {
            self.missing("picture from the design");
            return next;
        }
        if (length != 0 && length != data.len()) || (count != 0 && count != segments) {
            self.missing("incomplete picture");
            return next;
        }
        let own = (u16_at(header, 2).into(), u16_at(header, 4).into());
        self.show_picture(&data, size, own, &description);
        next
    }

    /// The description that can follow a picture.
    fn picture_description(&self, next: &mut usize) -> String {
        let record = self.records.get(*next);
        let Some(record) = record.filter(|r| r.signature == ALT_TEXT) else {
            return String::new();
        };
        *next += 1;
        decode_lmbcs(record.body.get(8..).unwrap_or_default())
    }

    /// A picture with the size that was set for it, in twips, or its own size
    /// in pixels.
    fn show_picture(
        &mut self,
        data: &[u8],
        size: Option<(u16, u16)>,
        own: (u32, u32),
        description: &str,
    ) {
        let Some(url) = picture_url(data) else {
            self.missing("picture in a format that browsers cannot show");
            return;
        };
        let pixels = |twips: u16| (f32::from(twips) / TWIPS_PER_PIXEL).round() as u32;
        let (width, height) = match size {
            Some((w, h)) if w > 0 && h > 0 => (pixels(w), pixels(h)),
            _ => own,
        };
        let mut html = format!("<img src=\"{url}\"");
        if width > 0 && height > 0 {
            let _ = write!(html, " width=\"{width}\" height=\"{height}\"");
        }
        let _ = write!(html, " alt=\"{}\">", escape_html(description));
        self.inline(&html);
    }

    fn cell(&mut self) -> Option<&mut Cell> {
        let mut containers = self.stack.iter_mut().rev();
        containers.find_map(|c| match &mut c.kind {
            Kind::Cell(cell) => Some(cell),
            _ => None,
        })
    }

    fn cell_ref(&self) -> Option<&Cell> {
        self.stack.iter().rev().find_map(|c| match &c.kind {
            Kind::Cell(cell) => Some(cell),
            _ => None,
        })
    }

    fn begin_table(&mut self, at: usize) {
        if self.stack.len() + 1 >= MAX_DEPTH {
            return;
        }
        self.end_paragraph(false);
        let body = self.records[at].body;
        // Frame and color can come between the table and what belongs to it.
        let is_property = |r: &CdRecord| matches!(r.signature, BORDER | COLOR | PROPERTY_END);
        let before = self.records[..at].iter().rev();
        let border = before.clone().take_while(|r| is_property(r));
        let border = border.filter(|r| r.signature == BORDER).last();
        let prefix = before.clone().find(|r| !is_property(r));
        let prefix = prefix.filter(|r| r.signature == TABLE_PREFIX);
        let prefix = prefix.map_or(&[][..], |r| r.body);
        let flags = if prefix.len() >= 4 {
            u32_at(prefix, 0)
        } else {
            0
        };
        let table = Table {
            fits: flags & 0x40 != 0 || (body.len() >= 12 && u16_at(body, 10) & 1 != 0),
            border_color: prefix
                .get(28..34)
                .filter(|_| flags & 0x20 != 0)
                .and_then(rgb),
            frame: frame(border.map_or(&[][..], |r| r.body), flags & 4 != 0),
            pattern: body.get(10..12).map_or(0, |b| u16_at(b, 0)) & 0x6F80,
            colors: [20, 24].map(|i| {
                let color = prefix.get(i..i + 3)?;
                Some(hex_color(color))
            }),
            columns: prefix.get(5).copied().unwrap_or(0).into(),
            cells: Vec::new(),
        };
        self.stack.push(Container::new(Kind::Table(table)));
    }

    /// Close what is open inside of the innermost table. `false` without one.
    fn close_to_table(&mut self) -> bool {
        if !self.stack.iter().any(|c| matches!(c.kind, Kind::Table(_))) {
            return false;
        }
        self.end_paragraph(true);
        while !matches!(self.stack.last().map(|c| &c.kind), Some(Kind::Table(_))) {
            self.end_container();
        }
        true
    }

    fn begin_cell(&mut self, cell: Cell) {
        if self.close_to_table() {
            self.stack.push(Container::new(Kind::Cell(cell)));
        }
    }

    fn end_table(&mut self) {
        if self.close_to_table() {
            self.end_container();
        }
    }

    /// Put the innermost container into the one around it.
    fn end_container(&mut self) {
        if self.stack.len() < 2 {
            return;
        }
        let mut ended = self.stack.pop().expect("checked above");
        ended.end_list();
        let parent = self.stack.last_mut().expect("checked above");
        match (ended.kind, &mut parent.kind) {
            (Kind::Cell(mut cell), Kind::Table(table)) => {
                cell.html = ended.html;
                cell.hidden = ended.hidden && !ended.visible;
                table.cells.push(cell);
            }
            (Kind::Table(table), _) => {
                parent.end_list();
                match table.is_hidden() {
                    true => parent.hidden = true,
                    false => parent.visible = true,
                }
                parent.html.push_str(&table.render());
            }
            (Kind::Section(begin), _) => {
                parent.end_list();
                parent.visible = true;
                let _ = writeln!(parent.html, "{begin}{}</details>", ended.html);
            }
            _ => parent.html.push_str(&ended.html),
        }
    }

    fn finish(mut self) -> String {
        self.end_paragraph(true);
        while self.stack.len() > 1 {
            self.end_container();
        }
        let mut root = self.stack.pop().expect("the root stays");
        root.end_list();
        root.html
    }
}

impl Table {
    /// Notes does not show a row if there is nothing to see in any of its cells.
    fn hides_row(&self, row: usize) -> bool {
        let mut cells = self.cells.iter().filter(|c| c.row == row).peekable();
        cells.peek().is_some() && cells.all(|c| c.hidden)
    }

    fn is_hidden(&self) -> bool {
        !self.cells.is_empty() && self.cells.iter().all(|c| c.hidden)
    }

    /// The color that the pattern of the table gives to a cell.
    fn color(&self, cell: &Cell) -> Option<&str> {
        let (left, top) = (cell.column == 0, cell.row == 0);
        let right = cell.column + 1 == self.columns;
        let first = match self.pattern {
            0x6F80 => true,
            0x0800 => cell.row % 2 == 1,
            0x0400 => cell.column % 2 == 1,
            0x0080 => left || top,
            0x0200 => left,
            0x2000 => right || top,
            0x4000 => right,
            0x0100 => top,
            _ => return None,
        };
        self.colors[usize::from(!first)].as_deref()
    }

    fn render(&self) -> String {
        let columns = self.cells.iter().map(|c| c.column + 1).max().unwrap_or(0);
        let rows = self.cells.iter().map(|c| c.row + 1).max().unwrap_or(0);
        let mut css = Vec::new();
        if self.fits {
            css.push("width:100%".to_owned());
        }
        if let Some(color) = &self.border_color {
            css.push(format!("border-color:{color}"));
        }
        css.extend(self.frame.iter().cloned());
        let hidden = if self.is_hidden() { " hidden" } else { "" };
        let mut out = match css.is_empty() {
            true => format!("<table{hidden}>"),
            false => format!("<table{hidden} style=\"{}\">", css.join(";")),
        };
        out.push_str("<colgroup>");
        for column in 0..columns {
            let width = self.cells.iter().find(|c| c.column == column).map(|c| {
                match (self.fits, c.share) {
                    (true, 1..) => format!("{:.2}%", f32::from(c.share) / 288.0),
                    _ => points(i32::from(c.right.saturating_sub(c.left))),
                }
            });
            match width {
                Some(width) => {
                    let _ = write!(out, "<col style=\"width:{width}\">");
                }
                None => out.push_str("<col>"),
            }
        }
        out.push_str("</colgroup>\n");

        // By the first of the cells that each one covers.
        let mut shown = HashMap::new();
        let mut taken = HashSet::new();
        let mut checks: usize = 1 << 20;
        for cell in self.cells.iter().filter(|c| !c.is_covered()) {
            let row = cell.row.saturating_sub(cell.rows - 1);
            let column = cell.column.saturating_sub(cell.columns - 1);
            // Damaged tables could have cells that cover each other.
            let area = (row..=cell.row).flat_map(|r| (column..=cell.column).map(move |c| (r, c)));
            checks = checks.saturating_sub(cell.rows * cell.columns);
            if checks > 0 && !area.clone().any(|place| taken.contains(&place)) {
                taken.extend(area);
                shown.insert((row, column), cell);
            }
        }
        for row in 0..rows {
            out.push_str(match self.hides_row(row) {
                true => "<tr hidden>",
                false => "<tr>",
            });
            for column in 0..columns {
                if let Some(cell) = shown.get(&(row, column)) {
                    let (rows, columns) = (cell.row + 1 - row, cell.column + 1 - column);
                    cell.render(rows, columns, self.color(cell), &mut out);
                }
            }
            out.push_str("</tr>\n");
        }
        out.push_str("</table>\n");
        out
    }
}

impl Cell {
    fn render(&self, rows: usize, columns: usize, color: Option<&str>, out: &mut String) {
        out.push_str("<td");
        if rows > 1 {
            let _ = write!(out, " rowspan=\"{rows}\"");
        }
        if columns > 1 {
            let _ = write!(out, " colspan=\"{columns}\"");
        }
        let mut css = Vec::new();
        if self.borders != [1; 4] {
            let [left, right, top, bottom] = self.borders;
            css.push(format!(
                "border-width:{top}px {right}px {bottom}px {left}px"
            ));
        }
        if self.flags & 0x20 != 0 {
            css.push("vertical-align:middle".to_owned());
        } else if self.flags & 0x80 != 0 {
            css.push("vertical-align:bottom".to_owned());
        }
        if let Some(color) = self.color.as_deref().or(color) {
            css.push(format!("background:{color}"));
        }
        if !css.is_empty() {
            let _ = write!(out, " style=\"{}\"", css.join(";"));
        }
        out.push('>');
        if let Some(label) = &self.label {
            let _ = write!(out, "<div class=\"label\">{}</div>", escape_html(label));
        }
        out.push_str(&self.html);
        out.push_str("</td>");
    }
}

/// The color in a color value: flags, red, green, blue. `None` if it is left to
/// the system or there is none.
fn rgb(value: &[u8]) -> Option<String> {
    let value = value.get(..5)?;
    let flags = u16_at(value, 0);
    let exact = flags & 0x0001 != 0 && flags & 0x000C == 0;
    exact.then(|| hex_color(&value[2..5]))
}

fn numbered_color(number: u16) -> Option<String> {
    color_by_number(number).map(|rgb| hex_color(&rgb))
}

fn hex_color(rgb: &[u8]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// The color in a color record, or its gradient if it has a second color.
fn fill(value: &[u8], direction: &str) -> Option<String> {
    let first = rgb(value)?;
    let second = match u16_at(value, 0) & 0x0010 != 0 {
        true => value.get(6..).and_then(rgb),
        false => None,
    };
    Some(match second {
        Some(second) => format!("linear-gradient({direction}{first},{second})"),
        None => first,
    })
}

/// The frame and the shadow around a table, as properties.
fn frame(border: &[u8], shadow: bool) -> Vec<String> {
    let word = |i: usize| border.get(i..i + 2).map_or(0, |b| u16_at(b, 0));
    let mut css = Vec::new();
    let styles = [
        "solid", "double", "inset", "outset", "ridge", "groove", "dotted", "dashed",
    ];
    let style = usize::from(word(4)).checked_sub(1);
    let (width, inside, outside) = (word(6), word(22), word(30));
    let mut distance = 0;
    if let Some(style) = style.and_then(|s| styles.get(s)).filter(|_| width > 0) {
        let color = border.get(38..).and_then(rgb);
        let color = color.unwrap_or_else(|| "#000000".to_owned());
        css.push(format!("outline:{width}px {style} {color}"));
        css.push(format!("outline-offset:{inside}px"));
        distance = u32::from(width) + u32::from(inside);
    }
    let has_shadow = shadow || word(18) & 1 != 0;
    let shadow = match word(20) {
        0 => TABLE_SHADOW,
        width => width,
    };
    let shadow = u32::from(if has_shadow { shadow } else { 0 });
    if shadow > 0 {
        css.push(format!(
            "box-shadow:{shadow}px {shadow}px 0 {distance}px #808080"
        ));
    }
    if !css.is_empty() {
        let margin = distance + u32::from(outside);
        let after = margin + shadow;
        css.push(format!("margin:{margin}px {after}px {after}px {margin}px"));
    }
    css
}

fn points(twips: i32) -> String {
    format!("{}pt", twips as f32 / TWIPS_PER_POINT)
}

fn until_nul(data: &[u8]) -> &[u8] {
    data.split(|&b| b == 0).next().unwrap_or_default()
}

/// A picture as an address that contains it. `None` if browsers cannot show it.
pub fn picture_url(data: &[u8]) -> Option<String> {
    let kind = match image_ext(0, data) {
        "jpg" => "jpeg",
        kind @ ("gif" | "png" | "bmp" | "webp") => kind,
        _ => return None,
    };
    Some(format!("data:image/{kind};base64,{}", base64(data)))
}

/// Base64 with padding (RFC 4648).
pub fn base64(data: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            match i <= chunk.len() {
                true => out.push(DIGITS[(bits >> (18 - 6 * i) & 63) as usize].into()),
                false => out.push('='),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with `u16` length, padded to an even size.
    fn word(sig: u16, body: &[u8]) -> Vec<u8> {
        let mut v = sig.to_le_bytes().to_vec();
        v.extend(((body.len() + 4) as u16).to_le_bytes());
        v.extend(body);
        v.resize(v.len() + v.len() % 2, 0);
        v
    }

    /// A record with `u8` length, padded to an even size.
    fn byte(sig: u8, body: &[u8]) -> Vec<u8> {
        let mut v = vec![sig, (body.len() + 2) as u8];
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

    /// Text with face, attributes, color and size.
    fn text(font: [u8; 4], text: &str) -> Vec<u8> {
        word(TEXT, &[&font, text.as_bytes()].concat())
    }

    fn plain(value: &str) -> Vec<u8> {
        text([1, 0, 0, 10], value)
    }

    fn paragraph() -> Vec<u8> {
        byte(0x81, &[])
    }

    fn style(id: u8) -> Vec<u8> {
        byte(0x83, &[id, 0])
    }

    /// The definition of a style with the given words at their offsets.
    fn define(id: u8, words: &[(usize, u16)]) -> Vec<u8> {
        let mut body = vec![0; 86];
        body[0] = id;
        for (at, value) in [(10, PAGE_LEFT), (14, PAGE_LEFT)].iter().chain(words) {
            body[*at..at + 2].copy_from_slice(&value.to_le_bytes());
        }
        word(STYLE_DEFINITION, &body)
    }

    fn cell(row: u8, column: u8, flags: u8, rows: u8, columns: u8) -> Vec<u8> {
        let mut body = vec![row, column, 0, 0, 0xA0, 5, 0, 0, 0x55, flags];
        body.extend([0x11, 0x11, rows, columns, 6, 0]);
        byte(0xA4, &body)
    }

    fn hotspot(kind: u16, flags: u32, data: &[u8]) -> Vec<u8> {
        let mut body = kind.to_le_bytes().to_vec();
        body.extend(flags.to_le_bytes());
        body.extend((data.len() as u16).to_le_bytes());
        body.extend(data);
        word(if kind == 22 { OLD_HOTSPOT } else { HOTSPOT }, &body)
    }

    /// A formula in its compiled form.
    fn number(value: f64) -> Vec<u8> {
        let expression = [&[0, 0][..], &value.to_le_bytes(), &[3, 0]].concat();
        let mut formula = vec![18, 0, 0, 0, 16, 0];
        formula.extend(expression);
        formula
    }

    /// The definition of a paragraph style that a formula hides.
    fn hide(id: u8, flags: u16, formula: &[u8]) -> Vec<u8> {
        let condition = [&[id, 0, 0, 0, 0, 0, 0, 0, 0, 0], formula].concat();
        [define(id, &[(58, flags)]), word(STYLE_FORMULA, &condition)].concat()
    }

    /// With the formulas calculated for a document without items.
    fn calculated(records: &[Vec<u8>]) -> RichTextHtml {
        let settings = Settings {
            locale: crate::Locale::us(),
            now: crate::Timedate::EMPTY,
            user_name: String::new(),
        };
        let context = Context {
            targets: &[],
            fonts: &HashMap::new(),
            resolve: &|_| None,
            formulas: Some(Formulas {
                document: &(),
                settings: &settings,
            }),
        };
        let mut out = render("Body", &[&records.concat()], &context);
        out.html = out.html.replace('\n', "");
        out
    }

    fn html_with(records: &[Vec<u8>], targets: &[LinkTarget]) -> String {
        let fonts = HashMap::from([(5, "'Verdana',sans-serif".to_owned())]);
        let context = Context {
            targets,
            fonts: &fonts,
            resolve: &|reference| match reference {
                Reference::Link(LinkTarget::Notes { document, .. }) => {
                    document.as_ref().map(|d| format!("{d}.html"))
                }
                Reference::File(name) => (name == "a\"b.txt").then(|| format!("files/{name}")),
                _ => None,
            },
            formulas: None,
        };
        render("Body", &[&records.concat()], &context).html
    }

    fn html(records: &[Vec<u8>]) -> String {
        html_with(records, &[]).replace('\n', "")
    }

    #[test]
    fn text_is_escaped_and_styled() {
        let records = [
            paragraph(),
            plain("a<b>&\"'\0c"),
            text([5, 0x0F, 2, 14], "x"),
            text([4, 0x10, 0, 10], "y"),
        ];
        assert_eq!(
            html(&records),
            "<div>a&lt;b&gt;&amp;&quot;&#39;<br>c\
             <span style=\"font-family:'Verdana',sans-serif;font-weight:bold;font-style:italic;\
             text-decoration:underline line-through;font-size:14pt;color:#ff0000\">x</span>\
             <span style=\"font-family:'Courier New',monospace\"><sup>y</sup></span></div>"
        );
    }

    #[test]
    fn exact_colors_belong_to_the_text_before() {
        let color = |flags: u16| {
            let flags = flags.to_le_bytes();
            byte(0xD2, &[flags[0], flags[1], 0x12, 0x34, 0x56, 0])
        };
        let records = [paragraph(), plain("a"), color(0x8001), plain("b"), color(9)];
        assert_eq!(
            html(&records),
            "<div><span style=\"color:#123456;background:#ffff00\">a</span>b</div>"
        );
    }

    #[test]
    fn paragraphs_have_alignment_indent_and_visibility() {
        let records = [
            define(1, &[(2, 3), (6, 1), (58, 0x0101)]),
            define(2, &[(10, 2880), (14, 2160)]),
            define(3, &[(58, 0x0110)]),
            paragraph(),
            style(1),
            plain("a"),
            paragraph(),
            style(2),
            plain("b"),
            paragraph(),
            style(3),
            plain("c"),
            paragraph(),
            style(0),
        ];
        assert_eq!(
            html(&records),
            "<div style=\"text-align:center;margin-top:0.6em;break-before:page\">a</div>\
             <div style=\"margin-left:72pt;text-indent:-36pt\">b</div>\
             <div hidden>c</div><div></div>"
        );
    }

    /// Notes counts the same way in its own HTML.
    #[test]
    fn lists_are_numbered_like_in_notes() {
        let mut records = vec![
            define(1, &[(10, 1800), (58, 0x1100)]),
            define(2, &[(10, 2160), (58, 0x1100)]),
            define(3, &[(10, 1800), (58, 0x1100), (64, 0x1800)]),
            define(4, &[(10, 2160), (58, 0x0500)]),
            define(5, &[(10, 1800), (58, 0x0500), (64, 0x0002)]),
            define(6, &[(10, 2160)]),
        ];
        for id in [1, 4, 1, 2, 2, 1, 2, 6, 1, 3, 1, 5, 1, 0, 1] {
            records.extend([paragraph(), style(id), plain("x")]);
        }
        let html = html(&records);
        let numbers = html.split("<li").skip(1).map(|li| {
            let number = li
                .strip_prefix(" value=\"")
                .and_then(|n| n.split('"').next());
            number.unwrap_or("-")
        });
        let numbers: Vec<_> = numbers.collect();
        assert_eq!(numbers.join(" "), "1 - 2 1 2 3 1 4 5 6 - 1 1");
        for kind in ["decimal;", "upper-alpha;", "disc;", "'\u{2611} ';"] {
            assert!(html.contains(&format!("list-style-type:{kind}")), "{kind}");
        }
        assert_eq!(html.matches("<ol").count(), html.matches("</ol>").count());
        assert_eq!(html.matches("<ul").count(), html.matches("</ul>").count());
    }

    #[test]
    fn formulas_hide_paragraphs() {
        let list = 0x1000;
        let records = [
            define(1, &[(58, list)]),
            hide(2, list | 0x0800, &number(2.0)),
            hide(3, 0x0800, &number(0.0)),
            // The formula of a style without the flag has no effect.
            hide(4, 0, &number(1.0)),
            hide(5, 0x0800, &[1]),
        ];
        let mut all = records.to_vec();
        for (id, content) in [(1, "a"), (2, "b"), (1, "c"), (3, "d"), (4, "e"), (5, "f")] {
            all.extend([paragraph(), style(id), plain(content)]);
        }
        // Hidden paragraphs do not count.
        let out = calculated(&all);
        assert_eq!(
            out.html,
            "<ol style=\"list-style-type:decimal\"><li value=\"1\">a</li><li hidden>b</li>\
             <li value=\"2\">c</li></ol><div>d</div><div>e</div><div>f</div>"
        );
        assert_eq!(out.uncalculated, ["a formula cannot be read"]);
        assert!(!html(&all).contains("hidden"));
        // One style uses the formula of another one.
        let mut all = vec![
            define(1, &[]),
            hide(2, 0x0800, &number(1.0)),
            define(3, &[(58, 0x0800)]),
        ];
        let shared = byte(SHARED_FORMULA as u8, &[2, 0, 3, 0]);
        all.extend([paragraph(), style(3), shared, plain("a")]);
        for (id, content) in [(1, "b"), (2, "c"), (3, "d")] {
            all.extend([paragraph(), style(id), plain(content)]);
        }
        assert_eq!(
            calculated(&all).html,
            "<div hidden>a</div><div>b</div><div hidden>c</div><div hidden>d</div>"
        );
    }

    #[test]
    fn rows_without_visible_contents_are_hidden() {
        let mut records = vec![
            define(1, &[]),
            hide(2, 0x0800, &number(1.0)),
            byte(0xA3, &[0; 14]),
        ];
        for (row, column, id) in [(0, 0, 1), (0, 1, 2), (1, 0, 2), (1, 1, 2)] {
            records.push(cell(row, column, 0, 1, 1));
            records.extend([paragraph(), style(id), plain("x")]);
        }
        records.push(byte(0xA5, &[]));
        let html = calculated(&records).html;
        let html = html.replace(" style=\"margin-left:72pt\"", "");
        assert!(html.contains(
            "<tr><td><div>x</div></td><td><div hidden>x</div></td></tr>\
             <tr hidden><td><div hidden>x</div></td><td><div hidden>x</div></td></tr>"
        ));
        assert!(html.contains("<table>"));
        // The first cell is the only one with something to see.
        records[5] = style(2);
        assert!(calculated(&records).html.contains("<table hidden>"));
    }

    #[test]
    fn texts_titles_and_addresses_are_computed() {
        let computed = |formula: &[u8]| {
            let mut body = vec![1, 0, 0x18, 0, 4, 0, formula.len() as u8, 0];
            body.extend(formula);
            word(OLD_HOTSPOT, &body)
        };
        let records = [
            paragraph(),
            plain("a "),
            computed(&number(1.5)),
            text([1, 1, 2, 10], "placeholder"),
            byte(0xAA, &[]),
            plain(" b"),
        ];
        assert_eq!(
            calculated(&records).html,
            "<div>a <span style=\"font-weight:bold;color:#ff0000\">1.5</span> b</div>"
        );
        assert!(html(&records).contains("[computed text]"));

        let mut title = 0x0400_2000u32.to_le_bytes().to_vec();
        title.extend([1, 0, 0, 10, 0, 0]);
        title.extend(number(7.0));
        let records = [
            hotspot(12, 0, b""),
            word(SECTION_TITLE, &title),
            plain("x"),
            byte(0xAE, &[]),
        ];
        assert_eq!(
            calculated(&records).html,
            "<details><summary>7</summary><div>x</div></details>"
        );
        // With a hidden title, only the contents are left.
        let hidden = [
            &[hide(1, 0x0800, &number(1.0)), paragraph(), style(1)][..],
            &records[..2],
            &[paragraph(), style(0)],
            &records[2..],
        ];
        assert_eq!(
            calculated(&hidden.concat()).html,
            "<div hidden>7</div><div>x</div>"
        );

        let formula = b"\x16\0\0\0\x14\0\x01\0\x09\0http://a/\0\x03\0";
        let mut href = vec![1, 0, 0, 0, 1, 0, 0, 0, formula.len() as u8];
        href.resize(22, 0);
        href.extend(formula);
        let records = [
            paragraph(),
            word(LINK, &[0; 8]),
            word(HREF, &href),
            plain("link"),
            byte(LINK_END as u8, &[]),
            plain("after"),
        ];
        assert_eq!(
            calculated(&records).html,
            "<div><a href=\"http://a/\">link</a>after</div>"
        );
        assert_eq!(html(&records), "<div>linkafter</div>");
    }

    #[test]
    fn merged_cells_are_placed_at_their_first_cell() {
        // The last of the merged cells has the contents.
        let mut records = vec![plain("before"), byte(0xA3, &[0; 14])];
        for (row, column, flags, rows, columns, content) in [
            (0, 0, 4, 1, 1, ""),
            (0, 1, 1, 1, 2, "wide"),
            (1, 0, 0, 1, 1, "a"),
            (1, 1, 0x22, 1, 1, "b"),
        ] {
            records.push(cell(row, column, flags, rows, columns));
            records.extend([paragraph(), plain(content)]);
        }
        records.extend([byte(0xA5, &[]), paragraph(), plain("after")]);
        assert_eq!(
            html(&records),
            "<div>before</div><table><colgroup><col style=\"width:72pt\">\
             <col style=\"width:72pt\"></colgroup>\
             <tr><td colspan=\"2\" style=\"background:#ffff00\"><div>wide</div></td></tr>\
             <tr><td><div>a</div></td><td style=\"vertical-align:middle\"><div>b</div></td></tr>\
             </table><div>after</div>"
        );
    }

    #[test]
    fn sections_can_be_nested() {
        let title = |flags: u32, title: &str| {
            let mut body = flags.to_le_bytes().to_vec();
            body.extend([1, 1, 0, 10]);
            body.extend(title.as_bytes());
            body.push(0);
            word(SECTION_TITLE, &body)
        };
        let end = || byte(0xAE, &[]);
        let records = [
            hotspot(12, 0, b""),
            title(0, "One"),
            paragraph(),
            plain("a"),
            hotspot(12, 0, b""),
            title(2, "Two"),
            plain("b"),
            end(),
            end(),
            paragraph(),
            plain("c"),
        ];
        let bold =
            |t: &str| format!("<summary><span style=\"font-weight:bold\">{t}</span></summary>");
        assert_eq!(
            html(&records),
            format!(
                "<details>{}<div>a</div><details open>{}<div>b</div></details></details><div>c</div>",
                bold("One"),
                bold("Two")
            )
        );
    }

    #[test]
    fn links_never_run_scripts() {
        for bad in [
            "javascript:alert(1)",
            " JavaScript:alert(1)",
            "java\nscript:x",
            "data:text/html,x",
            "vbscript:x",
            "file:///c:/x",
            "relative",
        ] {
            assert_eq!(safe_url(bad), None, "{bad}");
        }
        assert_eq!(safe_url("HTTPS://a/?b").as_deref(), Some("HTTPS://a/?b"));
        assert_eq!(safe_url("#a b").as_deref(), Some("#a-a_b"));

        let targets = [
            LinkTarget::Url {
                url: "javascript:alert(\"1\")".into(),
            },
            LinkTarget::Notes {
                database: None,
                view: None,
                document: Some("0A".into()),
            },
        ];
        // The number of the target in `$Links` is inside of the link.
        let link = |number: u8| {
            let records = [
                paragraph(),
                hotspot(11, 0, b""),
                word(NOTE_LINK, &[number, 0, 0]),
                plain("t"),
                byte(0xAE, &[]),
                plain("u"),
            ];
            html_with(&records, &targets).replace('\n', "")
        };
        assert_eq!(
            link(0),
            "<div><a title=\"javascript:alert(&quot;1&quot;)\">t</a>u</div>"
        );
        assert_eq!(link(1), "<div><a href=\"0A.html\">t</a>u</div>");
        assert_eq!(link(2), "<div><a>t</a>u</div>");
    }

    #[test]
    fn a_pop_up_is_a_title() {
        let records = [
            paragraph(),
            hotspot(22, 0, b"more \"text\"\0"),
            plain("word"),
            byte(0xAA, &[]),
        ];
        assert_eq!(
            html(&records),
            "<div><span class=\"popup\" title=\"more &quot;text&quot;\">word</span></div>"
        );
    }

    #[test]
    fn a_file_is_a_link_if_it_has_an_address() {
        let file = |name: &[u8]| {
            let mut data = vec![4, 0, 9, 0, 0, 0, name.len() as u8, 0];
            data.extend(name);
            let records = [
                paragraph(),
                word(OLD_HOTSPOT, &data),
                plain("text"),
                byte(0xAA, &[]),
                plain("after"),
            ];
            html(&records)
        };
        assert_eq!(
            file(b"a\"b.txt\0shown\0"),
            "<div><a href=\"files/a&quot;b.txt\">\u{1F4CE} text</a>after</div>"
        );
        assert_eq!(file(b"other\0"), "<div>\u{1F4CE} textafter</div>");
    }

    #[test]
    fn a_picture_is_part_of_the_page() {
        let picture = |length: u32| {
            let mut graphic = vec![0; 28];
            graphic[..4].copy_from_slice(&[150, 0, 45, 0]);
            graphic[16] = 1;
            let mut header = vec![1, 0, 4, 0, 4, 0];
            header.extend(length.to_le_bytes());
            header.extend(1u32.to_le_bytes());
            header.extend([0; 8]);
            let data = b"GIF89a!";
            let segment = [&[7, 0, 8, 0][..], data, &[0]].concat();
            let records = [
                long(0x99, &graphic),
                long(0x7D, &header),
                long(0x7C, &segment),
            ];
            html(&records)
        };
        assert_eq!(
            picture(7),
            "<div><img src=\"data:image/gif;base64,R0lGODlhIQ==\" \
             width=\"10\" height=\"3\" alt=\"\"></div>"
        );
        assert!(picture(8).contains("[incomplete picture]"));
    }

    #[test]
    fn old_pictures_are_converted() {
        let mut header = vec![0; 16];
        let words: [u16; 8] = [2, 1, 8, 1, 8, 1, 2, 0];
        words.iter().for_each(|w| header.extend(w.to_le_bytes()));
        let segment = [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 3, 0, 2, 0, 1];
        let graphic = long(0x99, &[0; 22]);
        let mut records = vec![
            graphic.clone(),
            long(0x9F, &[0; 20]),
            long(0x9B, &[0; 8]),
            long(0x95, &header),
            long(0x96, &segment),
            long(0x97, &[0, 0, 0, 255, 0, 0]),
            word(0xFFCA, b"\x01\0\0\0\0\0\0\0a"),
            plain("x"),
        ];
        let html_of = |records: &[Vec<u8>]| html(records);
        let page = html_of(&records);
        assert!(page.starts_with("<div><img src=\"data:image/png;base64,iVBORw0KGgo"));
        assert!(page.ends_with(" width=\"2\" height=\"1\" alt=\"a\">x</div>"));

        header[20] = 16;
        records[3] = long(0x95, &header);
        assert_eq!(
            html_of(&records),
            "<div><span class=\"missing\">[picture in an old format]</span>x</div>"
        );
        let drawing = [graphic, long(0x9F, &[0; 20]), plain("x")];
        assert!(html_of(&drawing).contains("[drawing in a format that browsers cannot show]"));
    }

    const TWO_COLORS: [u8; 12] = [0x11, 0, 255, 128, 0, 0, 1, 0, 0, 128, 255, 0];

    #[test]
    fn gradients_have_two_colors() {
        let mut rule = vec![0x0B, 0, 0, 0, 0xE0, 0x10, 0x20, 1];
        rule.extend([0; 4]);
        let records = [word(RULE, &rule), byte(0xD2, &TWO_COLORS)];
        assert!(html(&records).contains("background:linear-gradient(#ff8000,#0080ff);"));

        let table = |flags: u8| {
            let records = [
                byte(0xA3, &[0; 12]),
                cell(0, 0, flags, 1, 1),
                byte(0xD3, &TWO_COLORS),
                byte(0xA5, &[0; 4]),
            ];
            html(&records)
        };
        assert!(table(0x13).contains("background:linear-gradient(#ff8000,#0080ff)"));
        assert!(table(0x53).contains("background:linear-gradient(to right,#ff8000,#0080ff)"));
    }

    #[test]
    fn an_effect_belongs_to_the_next_text() {
        let effect = |style: u8| word(TEXT_EFFECT, &[1, style, 0, 10]);
        let page = html(&[
            effect(0x81),
            plain("a"),
            plain("b"),
            effect(0xA0),
            plain("c"),
        ]);
        assert_eq!(
            page,
            "<div><span style=\"text-shadow:2px 2px 2px #808080\">a</span>b\
             <span style=\"text-shadow:-1px -1px #808080,1px 1px #fff\">c</span></div>"
        );
    }

    #[test]
    fn tabs_go_to_their_stops() {
        let records = [
            // Stops at 1.5 and 3 inches, the second one a decimal tab.
            define(1, &[(16, 2), (18, 2160), (20, (-4320i16) as u16)]),
            define(2, &[(10, 2160), (14, 1440), (16, 1), (18, 2160)]),
            paragraph(),
            style(1),
            plain("a\tb"),
            plain("\tc\td\0\te"),
            paragraph(),
            style(2),
            plain("1\tx\0\ty"),
        ];
        let tab = |size: &str| format!("<span style=\"tab-size:{size}\">\t</span>");
        let expected = format!(
            "<div>a{0}b{1}c\td<br>{0}e</div>\
             <div style=\"margin-left:36pt;text-indent:-36pt\">1{0}x<br>\ty</div>",
            tab("36pt"),
            tab("144pt"),
        );
        assert_eq!(html(&records), expected);
    }

    #[test]
    fn tables_can_have_colors_and_a_frame() {
        let table = |pattern: u16, border: &[u8]| {
            let mut prefix = vec![0; 40];
            prefix[4..6].copy_from_slice(&[2, 2]);
            prefix[20..23].copy_from_slice(&[1, 1, 1]);
            prefix[24..27].copy_from_slice(&[2, 2, 2]);
            let mut begin = vec![0; 12];
            begin[10..].copy_from_slice(&pattern.to_le_bytes());
            let mut records = vec![word(TABLE_PREFIX, &prefix)];
            if !border.is_empty() {
                records.push(word(BORDER, border));
                records.push(byte(0xDE, &[1, 0, 0xFB, 0xFF]));
            }
            records.push(byte(0xA3, &begin));
            for (row, column) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                records.push(cell(row, column, 2, 1, 1));
            }
            records.push(byte(0xA5, &[0; 4]));
            html(&records)
        };
        let colors = |pattern: u16| -> String {
            let page = table(pattern, &[]);
            let cells = page.split("<td").skip(1);
            let color = |c: &str| match (c.contains("#010101"), c.contains("#020202")) {
                (true, _) => '1',
                (_, true) => '2',
                _ => '-',
            };
            cells.map(color).collect()
        };
        let patterns = [
            (0, "----"),
            (0x6F80, "1111"),
            (0x0800, "2211"),
            (0x0400, "2121"),
            (0x0080, "1112"),
            (0x0200, "1212"),
            (0x2000, "1121"),
            (0x4000, "2121"),
            (0x0100, "1122"),
        ];
        for (pattern, expected) in patterns {
            assert_eq!(colors(pattern), expected, "{pattern:X}");
        }

        let mut border = vec![0; 54];
        for (at, value) in [(4, 1), (6, 2), (18, 1), (20, 7), (22, 3), (30, 4)] {
            border[at] = value;
        }
        border[38..43].copy_from_slice(&[1, 0, 255, 128, 0]);
        assert!(table(0, &border).starts_with(
            "<table style=\"outline:2px solid #ff8000;outline-offset:3px;\
             box-shadow:7px 7px 0 5px #808080;margin:9px 16px 16px 9px\">"
        ));
    }

    #[test]
    fn damaged_tables_and_sections_are_closed() {
        let end = || byte(0xA5, &[]);
        let begin = || byte(0xA3, &[0; 14]);
        // An end without a beginning, and cells that cover each other.
        let records = [
            end(),
            cell(0, 0, 0, 1, 1),
            begin(),
            cell(0, 0, 0, 1, 1),
            cell(0, 0, 0, 1, 1),
            cell(3, 3, 0, 255, 255),
            plain("x"),
            begin(),
            cell(200, 200, 0, 1, 1),
        ];
        let html = html(&records);
        for tag in ["table", "tr", "td", "div"] {
            let begins = html.matches(&format!("<{tag}>")).count()
                + html.matches(&format!("<{tag} ")).count();
            assert_eq!(begins, html.matches(&format!("</{tag}>")).count(), "{tag}");
        }
        // Many links that do not end must not multiply the output.
        let mut records = vec![hotspot(22, 0, &[b'a'; 100]); 1000];
        records.extend(vec![paragraph(); 1000]);
        assert!(html_with(&records, &[]).len() < 1_000_000);
    }

    #[test]
    fn font_table_names_are_checked() {
        let entry = |face: u8, name: &[u8]| {
            let mut entry = vec![face, 0x22];
            entry.extend(name);
            entry.resize(34, 0);
            entry
        };
        let entries = [entry(5, b"Verdana"), entry(6, b"x';background:url(a)")];
        let table = word(FONT_TABLE, &[&[2, 0][..], &entries.concat()].concat());
        let names = font_names(&table);
        assert_eq!(names.len(), 1);
        assert_eq!(names[&5], "'Verdana',sans-serif");
    }

    #[test]
    fn base64_has_padding() {
        for (data, encoded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v")] {
            assert_eq!(base64(data.as_bytes()), encoded);
        }
    }
}

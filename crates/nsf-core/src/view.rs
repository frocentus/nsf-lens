//! The stored index of a view: the rows that Notes showed when it last updated
//! the view, with their column values. No formula is evaluated.
//!
//! An index consists of pages. One of 32 KB has values that several rows share,
//! the others of 8 KB have B-trees: one per sorting, and below a row with
//! categories or responses one for each group. See `docs/format-notes.md`.

use std::collections::{BTreeSet, HashMap};

use crate::reader::{slice, u16_at, u32_at};
use crate::row_codes::add_category_codes;
use crate::text_styles::name_column_fonts;
use crate::{
    decode_lmbcs, Calendar, ColumnLook, Database, Error, FieldKind, Formula, NoteItem,
    ResolvedNote, Result, TextStyle, Timedate, ViewOptions, STYLE_NAMES,
};

/// In the table of pages (object of `$ViewContainer`), behind the object header.
const TABLE_COUNT: usize = 0x98;
const TABLE_ENTRIES: usize = 0xA0;
const TABLE_ENTRY: usize = 12;
const FILE_PAGE: u64 = 256;

const PAGE_HEADER: usize = 0x20;
const SECTOR: usize = 512;
/// Page with the shared values, and where the values start in it.
const VALUE_PAGE: usize = 1;
const VALUES: usize = 0x58;
const VALUE_PAGE_SIGNATURE: [u8; 2] = [0xAA, 0xAD];

/// In the object of `$Collection`, behind the object header.
const COLLECTION_MARK: usize = 0;
const COLLECTION_VERSION: u16 = 0x0372;
const COLLECTION_SORTINGS: usize = 0x08;
const COLLECTION_FORMULA_SIZE: usize = 0x0C;
const COLLECTION_UPDATED: usize = 0x2C;
const COLLECTION_VIEW_CHANGED: usize = 0xA8;
const COLLECTION_FORMULA: usize = 0xE0;
/// The part of the formula that lists the names of the columns.
const FORMULA_NAMES: u16 = 5;
/// Behind the formula, for each sorting: size, 1 and the reference to its tree.
const SORTING_HEAD: usize = 16;

/// In the file header: time of the newest document.
const NEWEST_DOCUMENT: u64 = 0x88;

const ROOT_SIGNATURE: [u8; 2] = [0xEB, 0xBB];
const ROOT_LEN: usize = 0x2C;
const NODE_HEADER: usize = 0x10;
const NODE_ENTRY: usize = 28;
const NOWHERE: u32 = u32::MAX;
const CATEGORY: u32 = 0x8000_0000;
/// Columns with a bit in the mask of a record. Later ones always have a size.
const MASKED_COLUMNS: usize = 24;

/// Notes allows 32 levels of rows.
pub(crate) const MAX_LEVELS: usize = 32;
const MAX_HEIGHT: u8 = 16;
/// Rows of damaged files could refer to the same data again and again.
const MAX_ROW_BYTES: usize = 256 << 20;
const ROW_OVERHEAD: usize = 64;
const MAX_PARTS: usize = 256;

const VIEW_FORMAT_HEADER: usize = 10;
const COLUMN_FORMAT: usize = 32;
/// Size and signature of what later versions added to each column.
/// Flags in `VIEW_COLUMN_FORMAT2`.
const COLUMN_FLAGS3: usize = 24;
const COLUMN_HAS_TIME: usize = 0x0040;
const COLUMN_HAS_NUMBER: usize = 0x0080;
/// The universal ID of the view that a click opens.
const COLUMN_OPENED: std::ops::Range<usize> = 6..22;
const COLUMN_HAS_NAMES: usize = 0x0800;
const COLUMN_TITLE_HIDDEN: usize = 0x1000;
const COLUMN_SHARED: usize = 0x2000;
/// Only the formula comes from the shared column.
const COLUMN_SHARED_FORMULA: usize = 0x4000;
const COLUMN_HAS_MORE: usize = 0x8000;
/// Only Notes 5 hides the column.
const COLUMN_HIDDEN_IN_5: usize = 0x0400;
/// Names that belong to columns, such as those of people for awareness.
const NAMES_SIGNATURE: usize = 0x4360;
const IMAGE_RECORD: usize = 0xFFF6;
const COLUMN_FORMAT2: usize = 46;
const COLUMN_SIGNATURE2: u16 = 0x4357;
const COLUMN_SIGNATURE: u16 = 0x4356;
const FLAG_FLAT_INDEX: u16 = 0x0002;
/// In `$Collation`: each key is in the view only once.
const UNIQUE_KEYS: u8 = 0x01;
const CALENDAR_FORMAT: &str = "$CalendarFormat";
/// In `$Flags`.
const SHARED_COLUMN: char = '^';
/// In the second word with flags.
const FLAG_PARTIAL_HIERARCHY: u16 = 0x0020;
const COLUMN_SORTED: u16 = 0x0001;
const COLUMN_CATEGORY: u16 = 0x0002;
const COLUMN_DESCENDING: u16 = 0x0004;
const COLUMN_HIDDEN: u16 = 0x0008;
const COLUMN_RESPONSES: u16 = 0x0010;
const COLUMN_CLICK_ASCENDING: u16 = 0x0100;
const COLUMN_CLICK_DESCENDING: u16 = 0x0200;
/// A click on the title opens another view.
const COLUMN_OPENS_VIEW: u16 = 0x0800;
const COLUMN_HAS_SECOND: u16 = 0x1000;
const COLUMN_SECOND_DESCENDING: u16 = 0x2000;
/// The number of the second column in `VIEW_COLUMN_FORMAT2`.
const COLUMN_SECOND: usize = 22;
/// In the second word with flags of a column.
const COLUMN_ALIGNMENT: u16 = 0x0003;
const COLUMN_SEPARATE: u16 = 0x0100;

/// How the total of a column is calculated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewTotal {
    Sum,
    AveragePerChild,
    PercentOfAll,
    PercentOfParent,
    AveragePerDocument,
}

/// Where the values of a column are in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnAlignment {
    #[default]
    Left,
    Right,
    Center,
}

/// The order of the rows by the values of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnSort {
    pub descending: bool,
    /// Does every value get a row of its own above its documents?
    pub category: bool,
}

/// The shared column that a column of a view was made from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SharedUse {
    /// Its title or alias.
    pub name: String,
    /// The view has its own title, width and look for the column.
    pub formula_only: bool,
}

impl SharedUse {
    const START: &'static str = "shared column ";
    const FORMULA_START: &'static str = "formula of shared column ";

    /// Reads it as it is shown, such as `shared column Total` or `formula of shared
    /// column Total`. The name can contain anything.
    pub fn parse(text: &str) -> Option<Self> {
        let (name, formula_only) = match text.strip_prefix(Self::START) {
            Some(name) => (name, false),
            None => (text.strip_prefix(Self::FORMULA_START)?, true),
        };
        Some(Self {
            name: name.to_owned(),
            formula_only,
        })
    }
}

impl std::fmt::Display for SharedUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let start = match self.formula_only {
            true => Self::FORMULA_START,
            false => Self::START,
        };
        write!(f, "{start}{}", self.name)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ViewColumn {
    /// Field name, or a name such as `$3` for a formula.
    pub name: String,
    pub title: String,
    pub hidden: bool,
    /// How the view is sorted by this column at first.
    #[serde(skip)]
    pub sort: Option<ColumnSort>,
    /// Does it only show values of responses?
    #[serde(skip)]
    pub responses_only: bool,
    /// In eighths of the width of a character.
    #[serde(skip)]
    pub width: u16,
    #[serde(skip)]
    pub alignment: ColumnAlignment,
    /// Can the user sort by it, by a click on the title?
    #[serde(skip)]
    pub click_ascending: bool,
    #[serde(skip)]
    pub click_descending: bool,
    /// Does each of several values get a row?
    #[serde(skip)]
    pub separate_values: bool,
    pub total: Option<ViewTotal>,
    /// The value of a column that is the same for all documents.
    #[serde(skip)]
    pub constant: Option<ViewValue>,
    /// The shared column that it was made from.
    #[serde(skip)]
    pub shared: Option<SharedUse>,
    /// Its look, and how numbers and dates are shown.
    #[serde(skip)]
    pub look: ColumnLook,
    /// Another column, by its number from 0, that also sorts the view after a click
    /// on the title, and whether this is descending.
    #[serde(skip)]
    pub second: Option<(usize, bool)>,
    /// The view that a click on the title opens: its title, or its universal ID if it is not
    /// there or others have the same title.
    #[serde(skip)]
    pub opens: Option<String>,
    /// Position in the records of the index.
    #[serde(skip)]
    pub(crate) position: Option<usize>,
    /// The compiled formula; without one, the column shows the field `name`.
    #[serde(skip)]
    pub(crate) formula: Vec<u8>,
    /// The compiled formula that hides the column, or nothing.
    #[serde(skip)]
    pub(crate) hide_formula: Vec<u8>,
}

impl ViewColumn {
    /// The formula of the column. `None` if it shows a field.
    pub fn formula(&self) -> Option<Result<Formula>> {
        (!self.formula.is_empty()).then(|| Formula::from_compiled(&self.formula))
    }

    /// The formula that decides whether the column is hidden, if it has one.
    pub fn hide_formula(&self) -> Option<Result<Formula>> {
        (!self.hide_formula.is_empty()).then(|| Formula::from_compiled(&self.hide_formula))
    }
}

#[cfg(test)]
impl ViewColumn {
    pub(crate) fn new(name: &str, total: Option<ViewTotal>) -> Self {
        Self {
            name: name.into(),
            title: String::new(),
            hidden: false,
            sort: None,
            responses_only: false,
            width: 0,
            alignment: ColumnAlignment::Left,
            click_ascending: false,
            click_descending: false,
            separate_values: false,
            total,
            constant: None,
            shared: None,
            look: ColumnLook::default(),
            second: None,
            opens: None,
            position: None,
            formula: Vec::new(),
            hide_formula: Vec::new(),
        }
    }
}

/// High byte of the type of numbers and lists of numbers.
const NUMBER_CLASS: u8 = 3;

/// The value of a column as it is stored, with its type.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewValue(pub(crate) Vec<u8>);

impl ViewValue {
    pub fn item(&self) -> NoteItem<'_> {
        NoteItem::new(0, 0, &self.0)
    }

    /// The value with its type as it is in the index.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Did the formula of the column fail for this document?
    pub fn is_error(&self) -> bool {
        self.type_class() == Some(1)
    }

    /// Notes calculates such a value only when it shows the view.
    pub fn is_unavailable(&self) -> bool {
        self.type_class() == Some(2)
    }

    /// The value as text, for example for people.
    pub fn text(&self) -> String {
        if self.is_error() {
            return "(error)".into();
        }
        if self.is_unavailable() {
            return String::new();
        }
        let text = self.item().render(FieldKind::Unknown);
        // Notes stores an infinite number, alone or in a list, for some impossible
        // calculations, and shows an error.
        if text == "inf" && self.0.get(1) == Some(&NUMBER_CLASS) {
            return "(error)".into();
        }
        text
    }

    fn type_class(&self) -> Option<u16> {
        (self.0.len() >= 2).then(|| u16_at(&self.0, 0) >> 8)
    }

    fn number(value: f64) -> Self {
        let mut bytes = 0x0300u16.to_le_bytes().to_vec();
        bytes.extend(value.to_le_bytes());
        Self(bytes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewEntry {
    Document {
        note_id: u32,
        unid: String,
    },
    Category,
    /// Stands for the parent of the responses below it, which was deleted or is
    /// not in this database. Only views with a partial hierarchy have such rows.
    /// Notes counts them, but does not show them.
    MissingParent {
        /// Of the deletion stub, or of an empty note that Notes keeps instead.
        note_id: u32,
        unid: String,
    },
    /// The last row of a view with totals.
    Total,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewRow {
    /// Position as Notes counts it, for example 2.1 as `[2, 1]`.
    pub position: Vec<u32>,
    pub entry: ViewEntry,
    /// One per column of the view.
    pub values: Vec<Option<ViewValue>>,
}

/// The stored index of a view or folder.
#[derive(Debug, Clone)]
pub struct ViewIndex {
    pub columns: Vec<ViewColumn>,
    /// Are responses below the document they belong to? This is the property
    /// "Show response documents in a hierarchy".
    pub hierarchical: bool,
    /// The first sorting is the one of the design, the others are those that
    /// users can choose by clicking a column title.
    pub sortings: u16,
    /// The trees of the sortings. `None` if Notes has not built one yet.
    trees: Vec<Option<u32>>,
    pub updated: Timedate,
    /// Was a document or the view itself changed after the last update?
    pub outdated: bool,
    /// Does a formula of the view use the current date or time? Notes then
    /// builds the rows anew each time it opens the view.
    pub uses_time: bool,
    /// Can there be rows for parents that are not in the database?
    partial: bool,
    /// Names of the columns in the records, with those that Notes adds.
    stored_columns: Vec<String>,
    pages: Vec<Vec<u8>>,
}

fn bad(field: &'static str, detail: String) -> Error {
    Error::BadField {
        structure: "view index",
        offset: 0,
        field,
        detail,
    }
}

fn part(bytes: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    slice(bytes, at as u64, len, "view index")
}

fn u16_of(bytes: &[u8], at: usize) -> Result<u16> {
    part(bytes, at, 2).map(|b| u16_at(b, 0))
}

fn u32_of(bytes: &[u8], at: usize) -> Result<u32> {
    part(bytes, at, 4).map(|b| u32_at(b, 0))
}

/// What a view or folder shows, without its rows.
#[derive(Debug, Clone)]
pub struct ViewDesign {
    /// The formula that selects the documents. A folder has none.
    pub selection: Option<Result<Formula>>,
    pub columns: Vec<ViewColumn>,
    /// Are responses below the document they belong to?
    pub hierarchical: bool,
    /// Its look and behavior. A shared column has none.
    pub options: Option<ViewOptions>,
    /// The fonts of the columns, with names.
    pub styles: Vec<TextStyle>,
    /// Which of them the values and the title of each column have.
    pub fonts: Vec<(usize, usize)>,
    /// If the view shows its documents in a calendar, how it does.
    pub calendar: Option<Calendar>,
    /// Which of the styles the parts of the calendar have.
    pub calendar_fonts: Vec<usize>,
}

impl Database {
    /// The design of a view or folder. `None` if the note has none.
    pub fn view_design(&self, note: &ResolvedNote) -> Result<Option<ViewDesign>> {
        let bdb = self.bucket_descriptor_block()?;
        let items = self.note_items(note);
        let item = |name: &str| {
            let named = |i: &&NoteItem| {
                let known = bdb.as_ref().and_then(|bdb| bdb.name(i.name_id));
                known.is_some_and(|n| n.eq_ignore_ascii_case(name))
            };
            items.iter().find(named)
        };
        let Some(format) = item("$ViewFormat") else {
            return Ok(None);
        };
        let text = |name: &str| item(name).map_or(String::new(), |i| decode_lmbcs(i.data()));
        let flags = text("$Flags");
        let options = (!flags.contains(SHARED_COLUMN)).then(|| {
            let [head, view, more, even_more, image] = view_parts(format.data());
            let unique = |i: &NoteItem<'_>| i.data().get(4).is_some_and(|b| b & UNIQUE_KEYS != 0);
            ViewOptions {
                head,
                view,
                more,
                even_more,
                image,
                frame: item("$FrameInfo")
                    .and_then(|i| i.as_text_list())
                    .unwrap_or_default(),
                index: text("$Index"),
                flags,
                unique_keys: item("$Collation").is_some_and(unique),
                logs_updates: text("$LogViewUpdates") == "1",
                public_access: text("$PublicAccess") == "1",
                is_default: self.is_default(note),
            }
        });
        let mut format = view_format(format.data())?;
        self.name_views(
            format
                .columns
                .iter_mut()
                .flat_map(|c| &mut c.opens)
                .collect(),
        )?;
        // For each typeface its number, its family and its name; not as in forms.
        let faces = item("$Fonts").and_then(|i| i.as_text_list());
        let faces = faces.unwrap_or_default();
        let faces = faces.chunks_exact(3);
        let faces = faces.filter_map(|f| Some((f[0].parse().ok()?, f[2].clone())));
        let faces: HashMap<u8, String> = faces.collect();
        let names = item(STYLE_NAMES).and_then(|i| i.as_text_list());
        let fonts = |title: bool| {
            let looks = format.columns.iter().map(|c| c.look.font(title, &faces));
            looks.collect::<Vec<_>>()
        };
        let calendar = item(CALENDAR_FORMAT).filter(|_| {
            // Views that are lists again still have it.
            options.as_ref().is_some_and(ViewOptions::is_calendar)
        });
        let calendar = calendar
            .zip(options.as_ref())
            .map(|(item, options)| Calendar {
                format: item.data().to_vec(),
                headings: options.calendar_headings(),
            });
        let parts = calendar.as_ref().map(|c| c.fonts(&faces));
        let (styles, fonts, calendar_fonts) = name_column_fonts(
            &fonts(false),
            &fonts(true),
            parts.as_ref().map_or(&[], |p| &p[..]),
            &names.unwrap_or_default(),
        );
        Ok(Some(ViewDesign {
            styles,
            fonts,
            calendar,
            calendar_fonts,
            options,
            selection: item("$Formula").map(|i| Formula::from_compiled(i.data())),
            columns: format.columns,
            hierarchical: format.hierarchical,
        }))
    }

    /// The stored index of a view or folder. `None` if there is none, for
    /// example because the view was never opened.
    pub fn view_index(&self, note: &ResolvedNote) -> Result<Option<ViewIndex>> {
        let Some(bdb) = self.bucket_descriptor_block()? else {
            return Ok(None);
        };
        let items = self.note_items(note);
        let item = |name: &str| {
            let mut items = items.iter();
            items.find(|i| {
                bdb.name(i.name_id)
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        };
        let (Some(collection), Some(container)) = (item("$Collection"), item("$ViewContainer"))
        else {
            return Ok(None);
        };
        // Type of the object and its ID; 0 if the index was removed.
        let object = |item: &NoteItem<'_>| -> Result<Option<&[u8]>> {
            let id = u32_of(item.data(), 2)?;
            if id == 0 {
                return Ok(None);
            }
            let content = self.object_content(id);
            content
                .map(Some)
                .ok_or_else(|| bad("object", format!("0x{id:X} cannot be read")))
        };
        let (Some(collection), Some(table)) = (object(collection)?, object(container)?) else {
            return Ok(None);
        };

        let version = u16_of(collection, COLLECTION_MARK + 2)?;
        if u16_of(collection, COLLECTION_MARK)? != 0xCCCC || version != COLLECTION_VERSION {
            return Err(Error::Unsupported {
                what: "view index",
                detail: format!("format version 0x{version:04X}"),
            });
        }
        let names = column_names(collection)?;
        let format = item("$ViewFormat").map(|i| i.data().to_vec());
        let design = format.map(|f| view_format(&f)).transpose()?;
        let (mut columns, hierarchical, partial) = match design {
            Some(design) => (design.columns, design.hierarchical, design.partial),
            None => (Vec::new(), names.iter().any(|n| n == "$REF"), false),
        };
        // Without a design of its own, the columns are those of the index.
        if columns.is_empty() {
            let added = |n: &&String| matches!(n.as_str(), "$Conflict" | "$REF" | "$C1$");
            let names = names.iter().filter(|n| !added(n));
            columns.extend(names.map(|name| ViewColumn {
                name: name.clone(),
                title: String::new(),
                hidden: false,
                sort: None,
                responses_only: false,
                width: 0,
                alignment: ColumnAlignment::Left,
                click_ascending: false,
                click_descending: false,
                separate_values: false,
                total: None,
                constant: None,
                shared: None,
                look: ColumnLook::default(),
                second: None,
                opens: None,
                position: None,
                formula: Vec::new(),
                hide_formula: Vec::new(),
            }));
        }
        // Same order, but columns with a constant are not stored.
        let mut next = 0;
        for column in &mut columns {
            let found = names[next..].iter().position(|n| *n == column.name);
            column.position = found.map(|at| next + at);
            next = column.position.map_or(next, |at| at + 1);
        }

        let updated = Timedate::from_bytes(part(collection, COLLECTION_UPDATED, 8)?)?;
        let newest = slice(self.bytes(), NEWEST_DOCUMENT, 8, "file header")?;
        let newest = Timedate::from_bytes(newest)?;
        let view = Timedate::from_bytes(part(collection, COLLECTION_VIEW_CHANGED, 8)?)?;
        let view_changed = view.sort_key() != note.header.modification_time.sort_key();
        Ok(Some(ViewIndex {
            columns,
            hierarchical,
            partial,
            sortings: u16_of(collection, COLLECTION_SORTINGS)?,
            trees: trees(collection)?,
            updated,
            outdated: view_changed || updated.sort_key() < newest.sort_key(),
            uses_time: item("$FormulaTV").is_some(),
            stored_columns: names,
            pages: read_pages(self.bytes(), table)?,
        }))
    }
}

/// References to the trees of all sortings.
fn trees(collection: &[u8]) -> Result<Vec<Option<u32>>> {
    let start = COLLECTION_FORMULA + usize::from(u16_of(collection, COLLECTION_FORMULA_SIZE)?);
    let tree = |sorting: u16| {
        let reference = u32_of(collection, start + SORTING_HEAD * usize::from(sorting) + 4)?;
        Ok((reference != NOWHERE).then_some(reference))
    };
    (0..u16_of(collection, COLLECTION_SORTINGS)?)
        .map(tree)
        .collect()
}

/// The names of the stored columns, from the formula that selects documents and
/// calculates the columns: parts with type and size.
fn column_names(collection: &[u8]) -> Result<Vec<String>> {
    let mut at = COLLECTION_FORMULA + 2;
    loop {
        let size = usize::from(u16_of(collection, at + 2)?);
        if u16_of(collection, at)? == FORMULA_NAMES {
            break;
        }
        if size < 4 {
            return Err(bad("formula", format!("part of {size} bytes")));
        }
        at += size;
    }
    let count = usize::from(u16_of(collection, at + 6)?);
    let mut name_at = at + 8 + 2 * count;
    (0..count)
        .map(|i| {
            let size = usize::from(u16_of(collection, at + 8 + 2 * i)?);
            let name = decode_lmbcs(part(collection, name_at, size)?);
            name_at += size;
            Ok(name)
        })
        .collect()
}

pub(crate) struct ViewFormat {
    pub columns: Vec<ViewColumn>,
    pub hierarchical: bool,
    /// Only parts of the hierarchy are kept in the index.
    pub partial: bool,
}

/// Reads `$ViewFormat` (`VIEW_TABLE_FORMAT` in the C API).
pub(crate) fn view_format(format: &[u8]) -> Result<ViewFormat> {
    let count = usize::from(u16_of(format, 2)?);
    let mut text_at = VIEW_FORMAT_HEADER + count * COLUMN_FORMAT;
    let mut columns = Vec::new();
    for i in 0..count {
        let column = part(
            format,
            VIEW_FORMAT_HEADER + i * COLUMN_FORMAT,
            COLUMN_FORMAT,
        )?;
        if u16_at(column, 0) != COLUMN_SIGNATURE {
            return Err(bad("column", format!("number {} has no signature", i + 1)));
        }
        // Name, title, formula and constant.
        let mut texts = [&[][..]; 4];
        for (k, text) in texts.iter_mut().enumerate() {
            let size = usize::from(u16_at(column, 4 + 2 * k));
            *text = part(format, text_at, size)?;
            text_at += size;
        }
        let flags = u16_at(column, 2);
        let total = match (u16_at(column, 18) >> 2) & 0xF {
            0 => None,
            1 => Some(ViewTotal::Sum),
            2 => Some(ViewTotal::AveragePerChild),
            3 => Some(ViewTotal::PercentOfAll),
            4 => Some(ViewTotal::PercentOfParent),
            5 => Some(ViewTotal::AveragePerDocument),
            other => {
                return Err(Error::Unsupported {
                    what: "total of a view",
                    detail: format!("kind {other}"),
                })
            }
        };
        columns.push(ViewColumn {
            name: decode_lmbcs(texts[0]),
            title: decode_lmbcs(texts[1]),
            hidden: flags & COLUMN_HIDDEN != 0,
            sort: (flags & COLUMN_SORTED != 0).then_some(ColumnSort {
                descending: flags & COLUMN_DESCENDING != 0,
                category: flags & COLUMN_CATEGORY != 0,
            }),
            responses_only: flags & COLUMN_RESPONSES != 0,
            width: u16_at(column, 12),
            alignment: match u16_at(column, 18) & COLUMN_ALIGNMENT {
                1 => ColumnAlignment::Right,
                2 => ColumnAlignment::Center,
                _ => ColumnAlignment::Left,
            },
            click_ascending: flags & COLUMN_CLICK_ASCENDING != 0,
            click_descending: flags & COLUMN_CLICK_DESCENDING != 0,
            separate_values: u16_at(column, 18) & COLUMN_SEPARATE != 0,
            total,
            constant: (!texts[3].is_empty()).then(|| ViewValue(texts[3].to_vec())),
            shared: None,
            look: ColumnLook {
                column: column.to_vec(),
                ..ColumnLook::default()
            },
            second: None,
            opens: None,
            position: None,
            formula: texts[2].to_vec(),
            hide_formula: Vec::new(),
        });
    }
    if let Some(formulas) = hide_formulas(format, text_at, count) {
        for (column, formula) in columns.iter_mut().zip(formulas) {
            column.hide_formula = formula.to_vec();
        }
        // Without them, the look is not known and has only its first part.
        let parts = column_parts(format, text_at, count).unwrap_or_default();
        for (column, parts) in columns.iter_mut().zip(parts) {
            let word = |at: usize| usize::from(u16_at(parts.about, at));
            let flags = word(COLUMN_FLAGS3);
            column.hidden &= flags & COLUMN_HIDDEN_IN_5 == 0;
            if let Some(title) = parts.title {
                column.title = decode_lmbcs(title);
            }
            column.shared = parts.shared.map(|name| SharedUse {
                name: decode_lmbcs(name),
                formula_only: flags & COLUMN_SHARED_FORMULA != 0,
            });
            let first = u16_at(&column.look.column, 2);
            if first & COLUMN_HAS_SECOND != 0 && word(COLUMN_SECOND) < count {
                let descending = first & COLUMN_SECOND_DESCENDING != 0;
                column.second = Some((word(COLUMN_SECOND), descending));
            }
            column.look = ColumnLook {
                column: std::mem::take(&mut column.look.column),
                about: parts.about.to_vec(),
                dates: parts.dates.to_vec(),
                numbers: parts.numbers.to_vec(),
                more: parts.more.to_vec(),
                image: parts.image.to_vec(),
                names: parts.names.to_vec(),
            };
            if first & COLUMN_OPENS_VIEW != 0 {
                column.opens = Some(unid(&parts.about[COLUMN_OPENED])?);
            }
        }
    }
    Ok(ViewFormat {
        columns,
        hierarchical: u16_of(format, 6)? & FLAG_FLAT_INDEX == 0,
        partial: u16_of(format, 8)? & FLAG_PARTIAL_HIERARCHY != 0,
    })
}

/// What `$ViewFormat` has about the whole view: its start, a part behind the texts of the
/// columns, one behind the data of the columns, another one behind the formulas that hide
/// them, and the image in the background. Old views do not have all of them; the others
/// are empty.
fn view_parts(format: &[u8]) -> [Vec<u8>; 5] {
    let size_at = |at: usize| u16_of(format, at).map_or(0, usize::from);
    let part = |at: usize, size: usize| format.get(at..at + size).unwrap_or_default().to_vec();
    let count = size_at(2);
    let sizes = (0..count).flat_map(|i| (0..4).map(move |k| (i, 4 + 2 * k)));
    let texts: usize = sizes
        .map(|(i, at)| size_at(VIEW_FORMAT_HEADER + i * COLUMN_FORMAT + at))
        .sum();
    let view_at = VIEW_FORMAT_HEADER + count * COLUMN_FORMAT + texts;
    let view = part(view_at, size_at(view_at));
    let columns_at = view_at + view.len();
    let is_known = |i| size_at(columns_at + i * COLUMN_FORMAT2) == usize::from(COLUMN_SIGNATURE2);
    let more_at = columns_at + count * COLUMN_FORMAT2;
    let more = match (0..count).all(is_known) {
        true => part(more_at, size_at(more_at)),
        false => Vec::new(),
    };
    // The formulas that hide the columns, and the images for their twisties.
    let hides = (0..count).map(|i| columns_at + i * COLUMN_FORMAT2);
    let hides: usize = hides.map(|at| size_at(at + 26) + size_at(at + 28)).sum();
    let even_more_at = more_at + more.len() + hides;
    let even_more = match more.is_empty() {
        true => Vec::new(),
        false => part(even_more_at, size_at(even_more_at)),
    };
    let image_at = even_more_at + even_more.len();
    let image = match even_more.is_empty() || size_at(image_at) != IMAGE_RECORD {
        true => Vec::new(),
        false => part(image_at, size_at(image_at + 2).next_multiple_of(2)),
    };
    [part(0, VIEW_FORMAT_HEADER), view, more, even_more, image]
}

/// The formulas that hide columns. They are behind the texts of the columns, in
/// a part that old views do not have.
fn hide_formulas(format: &[u8], at: usize, count: usize) -> Option<Vec<&[u8]>> {
    let size_at = |at: usize| u16_of(format, at).ok().map(usize::from);
    // More about the view (`VIEW_TABLE_FORMAT2`), then about each column.
    let columns_at = at + size_at(at)?;
    // More about the view (`VIEW_TABLE_FORMAT3`), then the data of each column.
    let table_at = columns_at + count * COLUMN_FORMAT2;
    let mut data_at = table_at + size_at(table_at)?;
    let mut formulas = Vec::new();
    for i in 0..count {
        let column = columns_at + i * COLUMN_FORMAT2;
        if u16_of(format, column).ok()? != COLUMN_SIGNATURE2 {
            return None;
        }
        let size = size_at(column + 26)?;
        formulas.push(format.get(data_at..data_at + size)?);
        // The image for categories comes next.
        data_at += size + size_at(column + 28)?;
    }
    Some(formulas)
}

/// What `$ViewFormat` has behind the texts about one column.
#[derive(Default)]
struct ColumnParts<'a> {
    about: &'a [u8],
    dates: &'a [u8],
    numbers: &'a [u8],
    names: &'a [u8],
    /// The image for its twisties, with its record.
    image: &'a [u8],
    /// The title, if the view does not show it.
    title: Option<&'a [u8]>,
    /// The name of the shared column.
    shared: Option<&'a [u8]>,
    more: &'a [u8],
}

/// The parts are behind each other: the formats for dates of all columns that have
/// one, then those for numbers, and so on.
fn column_parts(format: &[u8], at: usize, count: usize) -> Option<Vec<ColumnParts<'_>>> {
    let size_at = |at: usize| u16_of(format, at).ok().map(usize::from);
    let sum = |at: std::ops::Range<usize>| -> Option<usize> {
        Some(format.get(at)?.iter().map(|b| usize::from(*b)).sum())
    };
    let columns_at = at + size_at(at)?;
    let table_at = columns_at + count * COLUMN_FORMAT2;
    // Old views have nothing more.
    let mut at = table_at + size_at(table_at).unwrap_or(0);
    let mut all = Vec::new();
    for i in 0..count {
        let column = columns_at + i * COLUMN_FORMAT2;
        // The formula that hides it, and the image for its twisties.
        let image_at = at + size_at(column + 26)?;
        at = image_at + size_at(column + 28)?;
        all.push(ColumnParts {
            about: format.get(column..column + COLUMN_FORMAT2)?,
            image: format.get(image_at..at)?,
            ..Default::default()
        });
    }
    at += size_at(at).unwrap_or(0);
    if size_at(at) == Some(IMAGE_RECORD) {
        // The image in the background.
        at += size_at(at + 2)?.next_multiple_of(2);
    }
    let mut take = |size: usize| {
        let part = format.get(at..at + size)?;
        at += size;
        Some((part, at))
    };
    let mut start = take(0)?.1;
    let has = |parts: &ColumnParts<'_>, flag: usize| {
        usize::from(u16_at(parts.about, COLUMN_FLAGS3)) & flag != 0
    };
    for parts in all.iter_mut().filter(|p| has(p, COLUMN_HAS_TIME)) {
        // Four separators with their lengths.
        (parts.dates, start) = take(30 + sum(start + 15..start + 19)?)?;
    }
    for parts in all.iter_mut().filter(|p| has(p, COLUMN_HAS_NUMBER)) {
        // The signs for decimals and thousands and the currency.
        let signs = size_at(start + 8)? + size_at(start + 12)? + sum(start + 33..start + 34)?;
        (parts.numbers, start) = take(52 + signs)?;
    }
    for parts in all.iter_mut().filter(|p| has(p, COLUMN_HAS_NAMES)) {
        let size = (size_at(start)? == NAMES_SIGNATURE).then(|| size_at(start + 2))??;
        (parts.names, start) = take(size)?;
    }
    for parts in all.iter_mut().filter(|p| has(p, COLUMN_TITLE_HIDDEN)) {
        let part = take(2 + size_at(start)?)?;
        (parts.title, start) = (Some(&part.0[2..]), part.1);
    }
    for parts in all.iter_mut().filter(|p| has(p, COLUMN_SHARED)) {
        let part = take(2 + size_at(start)?)?;
        (parts.shared, start) = (Some(&part.0[2..]), part.1);
    }
    for parts in all.iter_mut().filter(|p| has(p, COLUMN_HAS_MORE)) {
        (parts.more, start) = take(size_at(start + 2)?)?;
    }
    Some(all)
}

fn read_pages(file: &[u8], table: &[u8]) -> Result<Vec<Vec<u8>>> {
    let count = u32_of(table, TABLE_COUNT)? as usize;
    let mut pages = Vec::new();
    for number in 0..count {
        let position = u32_of(table, TABLE_ENTRIES + number * TABLE_ENTRY)?;
        if position == 0 {
            pages.push(Vec::new());
            continue;
        }
        let at = u64::from(position) * FILE_PAGE;
        let header = slice(file, at, PAGE_HEADER, "page of a view index")?;
        let size = usize::from(u16_at(header, 4));
        let known = u32_at(header, 0) as usize == 0xFF00_0000 | number;
        if !known || !size.is_power_of_two() || size < 8 * SECTOR {
            return Err(bad("page", format!("{number} is not at 0x{at:X}")));
        }
        let mut page = slice(file, at, size, "page of a view index")?.to_vec();
        restore_sectors(&mut page, number)?;
        pages.push(page);
    }
    Ok(pages)
}

/// The low half of the first byte of each sector is replaced by a counter, to
/// notice incomplete writes. Counter and original halves are in the header.
fn restore_sectors(page: &mut [u8], number: usize) -> Result<()> {
    let half = |page: &[u8], i: usize| match i % 2 {
        0 => page[0x18 + i / 2] >> 4,
        _ => page[0x18 + i / 2] & 0xF,
    };
    let counter = half(page, 0);
    for sector in 1..page.len() / SECTOR {
        let first = page[sector * SECTOR];
        if first & 0xF != counter {
            let detail = format!("{number} was not written completely");
            return Err(bad("page", detail));
        }
        page[sector * SECTOR] = first & 0xF0 | half(page, sector);
    }
    Ok(())
}

/// The totals of a tree, in the order of the columns that have one.
#[derive(Clone)]
pub(crate) struct Totals {
    pub children: f64,
    /// For an average per document, the number of documents follows the sum.
    pub sums: Vec<f64>,
}

/// Adds the totals of a group to the values of its row.
pub(crate) fn show_totals(
    columns: &[ViewColumn],
    [own, parent, all]: [&Totals; 3],
    values: &mut [Option<ViewValue>],
) {
    let mut at = 0;
    for (column, value) in columns.iter().zip(values) {
        let Some(kind) = column.total else { continue };
        let sum = own.sums[at];
        // Notes shows 0 where the calculation would divide by 0.
        let part_of = |whole: f64| if whole == 0.0 { 0.0 } else { sum / whole };
        let total = match kind {
            ViewTotal::Sum => sum,
            ViewTotal::AveragePerChild => part_of(own.children),
            ViewTotal::PercentOfAll => part_of(all.sums[at]),
            ViewTotal::PercentOfParent => part_of(parent.sums[at]),
            ViewTotal::AveragePerDocument => {
                at += 1;
                part_of(own.sums[at])
            }
        };
        at += 1;
        *value = Some(ViewValue::number(total));
    }
}

struct Walk {
    row_bytes: usize,
    all: Totals,
    rows: Vec<ViewRow>,
}

impl Walk {
    /// Counts a node or row. Several rows can share what is below them, so that
    /// damaged files could otherwise take very long.
    fn count(&mut self, bytes: usize) -> Result<()> {
        self.row_bytes += bytes + ROW_OVERHEAD;
        (self.row_bytes <= MAX_ROW_BYTES)
            .then_some(())
            .ok_or_else(|| bad("row", "all rows together are too large".into()))
    }
}

struct Leaf {
    below: u32,
    key: Vec<u8>,
    data: Vec<u8>,
}

pub(crate) fn unid(id: &[u8]) -> Result<String> {
    let half = |at| Timedate::from_bytes(&id[at..at + 8]).map(|t| t.notes_hex_id());
    Ok(half(0)? + &half(8)?)
}

/// Is it a row for a parent that is not there? It has nothing or an empty text in
/// each column, and at least 16 columns even if the view has fewer. The column
/// `$REF` of a document has another type.
fn is_missing_parent(leaf: &Leaf, stored_columns: usize) -> bool {
    // The number of columns, and how many of them the mask has.
    let empty_columns = |record: &[u8]| -> Option<(usize, usize)> {
        let size = usize::from(u16_of(record, 0).ok()?);
        let columns = usize::from(u16_of(record, 2).ok()?);
        let masked = (u32_of(record, 4).ok()? & 0xFF_FFFF).count_ones() as usize;
        let count = masked + columns.saturating_sub(MASKED_COLUMNS);
        let mut sizes = record.get(8..8 + 2 * count)?.chunks_exact(2);
        let mut values = record.get(8 + 2 * count..size)?.chunks_exact(2);
        let empty = sizes.all(|s| matches!(s, [0 | 2, 0])) && values.all(|v| v == [0, 5]);
        empty.then_some((columns, masked))
    };
    let key = empty_columns(leaf.key.get(4..).unwrap_or_default());
    let Some(((_, key), (columns, data))) = key.zip(empty_columns(&leaf.data)) else {
        return false;
    };
    // The first number if the parent was deleted when it was in the view.
    let expected = [stored_columns, stored_columns.saturating_sub(1).max(16)];
    expected.contains(&columns) && key + data == columns.min(MASKED_COLUMNS)
}

impl ViewIndex {
    /// The names of the columns in the records of the index, in their order. For
    /// each one, its place in [`ViewIndex::columns`], or `None` if Notes added it.
    pub fn stored_columns(&self) -> impl Iterator<Item = (&str, Option<usize>)> {
        let names = self.stored_columns.iter().enumerate();
        names.map(|(at, name)| {
            let column = self.columns.iter().position(|c| c.position == Some(at));
            (&name[..], column)
        })
    }

    /// Is this sorting in the index? Notes builds some of them only when they are
    /// used for the first time ("Defer index creation until first use").
    pub fn is_built(&self, sorting: u16) -> bool {
        matches!(self.trees.get(usize::from(sorting)), Some(Some(_)))
    }

    /// All rows in the order of the view. `sorting` counts from 0. Returns an
    /// error if the sorting is not [built](Self::is_built).
    pub fn rows(&self, sorting: u16) -> Result<Vec<ViewRow>> {
        if sorting >= self.sortings {
            return Err(Error::Unsupported {
                what: "sorting",
                detail: format!("the view has {}, counted from 0", self.sortings),
            });
        }
        let tree = self.trees.get(usize::from(sorting)).copied().flatten();
        let root = tree.ok_or_else(|| Error::Unsupported {
            what: "sorting",
            detail: format!("Notes has not built number {sorting} yet"),
        })?;
        let all = self.totals(self.object(root)?)?;
        let mut walk = Walk {
            row_bytes: 0,
            all: all.clone(),
            rows: Vec::new(),
        };
        self.tree(root, &[], &mut walk)?;
        if !all.sums.is_empty() {
            let mut values = vec![None; self.columns.len()];
            show_totals(&self.columns, [&all; 3], &mut values);
            walk.rows.push(ViewRow {
                position: vec![all.children as u32 + 1],
                entry: ViewEntry::Total,
                values,
            });
        }
        Ok(walk.rows)
    }

    /// A reference has the page in its lower 24 bits and the slot in the upper 8.
    fn object(&self, reference: u32) -> Result<&[u8]> {
        let (number, slot) = (reference & 0xFF_FFFF, (reference >> 24) as usize);
        let page = self.pages.get(number as usize).filter(|p| !p.is_empty());
        let page = page.ok_or_else(|| bad("reference", format!("0x{reference:X}")))?;
        let slots = usize::from(u16_at(page, 0x0C));
        // Without slots, the page is one large node.
        if slots == 0 {
            return Ok(&page[PAGE_HEADER..]);
        }
        let entry = (slot < slots).then(|| page.len() - 4 * (slot + 1));
        let entry = entry.ok_or_else(|| bad("reference", format!("0x{reference:X}")))?;
        let (at, size) = (u16_of(page, entry)?, u16_of(page, entry + 2)?);
        if at == 0 {
            return Err(bad("reference", format!("0x{reference:X} is not in use")));
        }
        part(page, at.into(), size.into())
    }

    fn totals(&self, root: &[u8]) -> Result<Totals> {
        if part(root, 0, ROOT_LEN)?[..2] != ROOT_SIGNATURE {
            return Err(bad("tree", "no signature".into()));
        }
        let kinds = self.columns.iter().filter_map(|c| c.total);
        // The number of documents is stored for the average, too.
        let expected: usize = kinds
            .map(|kind| match kind {
                ViewTotal::AveragePerDocument => 2,
                _ => 1,
            })
            .sum();
        let size = usize::from(u16_at(root, 0x16));
        if size != expected * 8 {
            return Err(bad(
                "totals",
                format!("{size} bytes for {expected} numbers"),
            ));
        }
        let numbers = part(root, ROOT_LEN, size)?.chunks_exact(8);
        Ok(Totals {
            children: u32_at(root, 0x1C).into(),
            sums: numbers
                .map(|n| f64::from_le_bytes(n.try_into().expect("8 bytes")))
                .collect(),
        })
    }

    fn tree(&self, root: u32, above: &[u32], walk: &mut Walk) -> Result<()> {
        if above.len() >= MAX_LEVELS {
            return Err(bad("tree", format!("more than {MAX_LEVELS} levels")));
        }
        let record = self.object(root)?;
        let own = self.totals(record)?;
        let mut leaves = Vec::new();
        let mut seen = BTreeSet::new();
        self.leaves(u32_at(record, 8), None, &mut seen, walk, &mut leaves)?;
        if leaves.len() as f64 != own.children {
            let detail = format!("{} rows instead of {}", leaves.len(), own.children);
            return Err(bad("tree", detail));
        }
        for (number, leaf) in (1u32..).zip(leaves) {
            let mut position = above.to_vec();
            position.push(number);
            let row = self.row(&leaf, position.clone())?;
            let at = walk.rows.len();
            let is_category = row.entry == ViewEntry::Category;
            walk.rows.push(row);
            if leaf.below == NOWHERE {
                continue;
            }
            if is_category && !own.sums.is_empty() {
                let below = self.totals(self.object(leaf.below)?)?;
                let values = &mut walk.rows[at].values;
                show_totals(&self.columns, [&below, &own, &walk.all], values);
            }
            self.tree(leaf.below, &position, walk)?;
        }
        Ok(())
    }

    fn leaves(
        &self,
        reference: u32,
        expected_height: Option<u8>,
        seen: &mut BTreeSet<u32>,
        walk: &mut Walk,
        out: &mut Vec<Leaf>,
    ) -> Result<()> {
        // In a tree, each node is there once. This also ends circles.
        if !seen.insert(reference) {
            return Err(bad("node", format!("0x{reference:X} is there twice")));
        }
        walk.count(0)?;
        let node = self.object(reference)?;
        let header = part(node, 0, NODE_HEADER)?;
        // Leaves have the height 0, the nodes above them 1 and so on.
        let (height, kind) = (header[0], header[1]);
        let fits = expected_height.map_or(height <= MAX_HEIGHT, |h| h == height);
        if !fits || kind != 1 {
            let detail = format!("0x{reference:X} has height {height} and type {kind}");
            return Err(bad("node", detail));
        }
        for i in 0..usize::from(u16_at(header, 4)) {
            // The last entry of a leaf is only an end mark and shorter.
            let entry = part(node, NODE_HEADER + i * NODE_ENTRY, 18)?;
            let (below, last) = (u32_at(entry, 4), u32_at(entry, 8) & 1 != 0);
            if height > 0 {
                self.leaves(below, Some(height - 1), seen, walk, out)?;
            } else if !last {
                let [at, key, size] = [12, 14, 16].map(|o| usize::from(u16_at(entry, o)));
                let record = part(node, at, size)?;
                walk.count(size)?;
                if key > size {
                    return Err(bad("row", format!("key of {key} in {size} bytes")));
                }
                let separate = u32_of(node, NODE_HEADER + i * NODE_ENTRY + 18)?;
                let mut leaf = Leaf {
                    below,
                    key: record[..key].to_vec(),
                    data: record[key..].to_vec(),
                };
                if separate != NOWHERE {
                    let mut parts = self.separate(separate, walk)?.into_iter();
                    if key == 0 {
                        leaf.key = parts.next().unwrap_or_default();
                    }
                    leaf.data = parts.flatten().collect();
                }
                out.push(leaf);
            }
            if last {
                break;
            }
        }
        Ok(())
    }

    /// Data that is not in the node, because it is large or belongs to a document
    /// that is in several categories.
    fn separate(&self, mut reference: u32, walk: &mut Walk) -> Result<Vec<Vec<u8>>> {
        let mut parts = Vec::new();
        while reference != NOWHERE {
            let head = self.object(reference)?;
            // Data that are larger than a page are in several pieces. Older
            // indexes do not store the total size.
            let pieces = usize::from(u16_of(head, 0)?);
            let at = head.len().saturating_sub(6 * pieces);
            if pieces == 0 || !matches!(at, 12 | 16) {
                return Err(bad("separate data", format!("0x{reference:X}")));
            }
            let mut data = Vec::new();
            for piece in head[at..].chunks_exact(6) {
                let size = usize::from(u16_at(piece, 4));
                walk.count(size)?;
                data.extend_from_slice(part(self.object(u32_at(piece, 0))?, 0, size)?);
            }
            parts.push(data);
            if parts.len() > MAX_PARTS {
                return Err(bad("separate data", "too many parts".into()));
            }
            reference = u32_at(head, 4);
        }
        Ok(parts)
    }

    fn row(&self, leaf: &Leaf, position: Vec<u32>) -> Result<ViewRow> {
        let note_id = u32_of(&leaf.key, 0)?;
        if self.partial && is_missing_parent(leaf, self.stored_columns.len()) {
            let id = part(&leaf.data, u16_of(&leaf.data, 0)?.into(), 16)?;
            return Ok(ViewRow {
                position,
                entry: ViewEntry::MissingParent {
                    note_id,
                    unid: unid(id)?,
                },
                values: vec![None; self.columns.len()],
            });
        }
        let mut stored = vec![None; self.stored_columns.len()];
        let data_size = self.record(&leaf.data, &mut stored)?;
        self.record(&leaf.key[4..], &mut stored)?;
        let id = part(&leaf.data, data_size, 16)?;
        let is_document = note_id & CATEGORY == 0;
        let entry = match is_document {
            true => ViewEntry::Document {
                note_id,
                unid: unid(id)?,
            },
            false => ViewEntry::Category,
        };
        let value = |column: &ViewColumn| match column.position {
            Some(at) => stored[at].clone(),
            None => column.constant.clone().filter(|_| is_document),
        };
        let mut values: Vec<_> = self.columns.iter().map(value).collect();
        if !is_document {
            // The key has the columns up to that of the category.
            let last = usize::from(u16_of(&leaf.key, 6)?).checked_sub(1);
            let own = self
                .columns
                .iter()
                .position(|c| c.position.is_some() && c.position == last);
            add_category_codes(&self.columns, own.unwrap_or(0), &mut values);
        }
        Ok(ViewRow {
            position,
            entry,
            values,
        })
    }

    /// Values of some columns: size, number of columns, a mask of those that are
    /// there and their sizes, then the values. Returns the size.
    fn record(&self, record: &[u8], out: &mut [Option<ViewValue>]) -> Result<usize> {
        let size = usize::from(u16_of(record, 0)?);
        let columns = usize::from(u16_of(record, 2)?);
        let record = part(record, 0, size)?;
        if size <= 4 {
            return Ok(size);
        }
        // The key of a category has only the columns up to its own.
        if columns > out.len() {
            let detail = format!("{columns} columns instead of {}", out.len());
            return Err(bad("row", detail));
        }
        let mask = u32_of(record, 4)?;
        let masked = (0..columns.min(MASKED_COLUMNS)).filter(|i| mask >> i & 1 != 0);
        let present: Vec<usize> = masked.chain(MASKED_COLUMNS..columns).collect();
        let mut value_at = 8 + 2 * present.len();
        for (i, column) in present.into_iter().enumerate() {
            let stored = u16_of(record, 8 + 2 * i)?;
            let value = if stored & 0x8000 != 0 {
                self.shared_value(usize::from(stored & 0x7FFF))?
            } else {
                let value = part(record, value_at, stored.into())?;
                value_at += value.len();
                value
            };
            if !value.is_empty() {
                out[column] = Some(ViewValue(value.to_vec()));
            }
        }
        Ok(size)
    }

    fn shared_value(&self, at: usize) -> Result<&[u8]> {
        let page = self.pages.get(VALUE_PAGE).map_or(&[][..], |p| p);
        let at = VALUES + at;
        if part(page, VALUES, 2)? != VALUE_PAGE_SIGNATURE {
            return Err(bad("page", "with the values has no signature".into()));
        }
        let size = part(page, at, 1)?[0];
        part(page, at + 1, size.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_that_hide_columns() {
        let words = |len: usize, words: &[(usize, u16)]| {
            let mut data = vec![0; len];
            for &(at, value) in words {
                data[at..at + 2].copy_from_slice(&value.to_le_bytes());
            }
            data
        };
        let column = |hide, image| {
            words(
                COLUMN_FORMAT2,
                &[(0, COLUMN_SIGNATURE2), (26, hide), (28, image)],
            )
        };
        let format = [
            b"texts".to_vec(),
            words(38, &[(0, 38)]),
            column(3, 2),
            column(0, 0),
            column(2, 0),
            words(66, &[(0, 66)]),
            b"one__xy".to_vec(),
        ]
        .concat();
        let expected: [&[u8]; 3] = [b"one", b"", b"xy"];
        assert_eq!(hide_formulas(&format, 5, 3).unwrap(), expected);
        // Old views end behind the texts.
        assert_eq!(hide_formulas(b"texts", 5, 3), None);
        for end in 0..format.len() {
            assert_eq!(hide_formulas(&format[..end], 5, 3), None);
        }
    }

    const TEXT: &[u8] = &[0x00, 0x05];

    fn text(value: &str) -> Vec<u8> {
        [TEXT, value.as_bytes()].concat()
    }

    fn number(value: f64) -> Vec<u8> {
        ViewValue::number(value).0
    }

    /// A page with slots, as in the file after its sectors are restored.
    fn page(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut page = vec![0u8; 8192];
        page[0x0C..0x0E].copy_from_slice(&(objects.len() as u16).to_le_bytes());
        let mut at = PAGE_HEADER;
        for (slot, object) in objects.iter().enumerate() {
            let entry = page.len() - 4 * (slot + 1);
            page[at..at + object.len()].copy_from_slice(object);
            page[entry..entry + 2].copy_from_slice(&(at as u16).to_le_bytes());
            page[entry + 2..entry + 4].copy_from_slice(&(object.len() as u16).to_le_bytes());
            at += object.len();
        }
        page
    }

    fn value_page(values: &[u8]) -> Vec<u8> {
        let mut page = vec![0u8; 32768];
        page[VALUES..VALUES + 2].copy_from_slice(&VALUE_PAGE_SIGNATURE);
        page[VALUES + 0x17] = values.len() as u8;
        page[VALUES + 0x18..][..values.len()].copy_from_slice(values);
        page
    }

    fn root(node: u32, children: u32, sums: &[f64]) -> Vec<u8> {
        let mut root = vec![0u8; ROOT_LEN];
        root[..2].copy_from_slice(&ROOT_SIGNATURE);
        root[8..12].copy_from_slice(&node.to_le_bytes());
        root[0x16..0x18].copy_from_slice(&(sums.len() as u16 * 8).to_le_bytes());
        root[0x1C..0x20].copy_from_slice(&children.to_le_bytes());
        root.extend(sums.iter().flat_map(|s| s.to_le_bytes()));
        root
    }

    /// Entries: what is below, key, data, reference to separate data.
    fn leaf(entries: &[(u32, Vec<u8>, Vec<u8>, u32)]) -> Vec<u8> {
        let mut node = vec![0, 1, 0, 0];
        node.extend((entries.len() as u32 + 1).to_le_bytes());
        node.resize(NODE_HEADER, 0);
        let mut at = NODE_HEADER + entries.len() * NODE_ENTRY + 20;
        let mut heap = Vec::new();
        for (below, key, data, separate) in entries {
            let size = key.len() + data.len();
            node.extend([0; 4]);
            node.extend(below.to_le_bytes());
            node.extend([0; 4]);
            for n in [at, key.len(), size] {
                node.extend((n as u16).to_le_bytes());
            }
            node.extend(separate.to_le_bytes());
            node.extend([0; 6]);
            heap.extend([&key[..], data].concat());
            at += size;
        }
        node.extend([0; 4]);
        node.extend(NOWHERE.to_le_bytes());
        node.extend(1u32.to_le_bytes());
        node.extend([0; 8]);
        node.extend(heap);
        node
    }

    fn inner(height: u8, children: &[u32]) -> Vec<u8> {
        let mut node = vec![height, 1, 0, 0];
        node.extend((children.len() as u32).to_le_bytes());
        node.resize(NODE_HEADER, 0);
        for (i, child) in children.iter().enumerate() {
            node.extend([0; 4]);
            node.extend(child.to_le_bytes());
            node.extend(u32::from(i + 1 == children.len()).to_le_bytes());
            node.extend([0; 16]);
        }
        node
    }

    /// Values by column; `Err` refers to the page with the shared values.
    fn record(columns: usize, values: &[(usize, std::result::Result<Vec<u8>, u16>)]) -> Vec<u8> {
        let mask = values.iter().map(|(column, _)| 1u32 << column).sum::<u32>();
        let mut head = (mask | (values.len() as u32) << 24).to_le_bytes().to_vec();
        let mut data: Vec<u8> = Vec::new();
        for (_, value) in values {
            match value {
                Ok(value) => {
                    head.extend((value.len() as u16).to_le_bytes());
                    data.extend(value);
                }
                Err(at) => head.extend((0x8000 | at).to_le_bytes()),
            }
        }
        head.extend(data);
        if head.len() % 2 != 0 {
            head.push(0);
        }
        let size = head.len() as u16 + 4;
        [
            &size.to_le_bytes()[..],
            &(columns as u16).to_le_bytes(),
            &head,
        ]
        .concat()
    }

    fn key(note_id: u32, record: Vec<u8>) -> Vec<u8> {
        [&note_id.to_le_bytes()[..], &record].concat()
    }

    fn data(record: Vec<u8>, id: u8) -> Vec<u8> {
        [&record[..], &[id; 16], &1u32.to_le_bytes()].concat()
    }

    fn column(name: &str, position: usize, total: Option<ViewTotal>) -> ViewColumn {
        ViewColumn {
            name: name.into(),
            title: String::new(),
            hidden: false,
            sort: None,
            responses_only: false,
            width: 0,
            alignment: ColumnAlignment::Left,
            click_ascending: false,
            click_descending: false,
            separate_values: false,
            total,
            constant: None,
            shared: None,
            look: ColumnLook::default(),
            second: None,
            opens: None,
            position: Some(position),
            formula: Vec::new(),
            hide_formula: Vec::new(),
        }
    }

    fn index(columns: Vec<ViewColumn>, objects: &[Vec<u8>], shared: &[u8]) -> ViewIndex {
        ViewIndex {
            stored_columns: columns.iter().map(|c| c.name.clone()).collect(),
            columns,
            hierarchical: true,
            partial: false,
            sortings: 1,
            trees: vec![Some(0)],
            updated: Timedate::default(),
            outdated: false,
            uses_time: false,
            pages: vec![page(objects), value_page(shared)],
        }
    }

    #[test]
    fn sortings_have_their_own_trees() {
        // Without a formula, the heads of the sortings come first.
        let mut collection = vec![0; COLLECTION_FORMULA + 2 * SORTING_HEAD];
        collection[COLLECTION_SORTINGS] = 2;
        collection[COLLECTION_FORMULA + 7] = 4;
        let second = COLLECTION_FORMULA + SORTING_HEAD + 4;
        collection[second..second + 4].fill(0xFF);
        let found = trees(&collection).unwrap();
        assert_eq!(found, [Some(4 << 24), None]);
        assert!(trees(&collection[..second]).is_err());

        let mut index = index(Vec::new(), &[], &[]);
        index.sortings = 2;
        index.trees = found;
        assert!(index.is_built(0) && !index.is_built(1) && !index.is_built(2));
        assert!(matches!(index.rows(1), Err(Error::Unsupported { .. })));
        assert!(matches!(index.rows(2), Err(Error::Unsupported { .. })));
    }

    fn slot(number: u32) -> u32 {
        number << 24
    }

    fn lines(index: &ViewIndex) -> Vec<String> {
        let line = |row: ViewRow| {
            let position: Vec<_> = row.position.iter().map(u32::to_string).collect();
            let entry = match row.entry {
                ViewEntry::Document { note_id, unid } => format!("{note_id:X} {}", &unid[..2]),
                ViewEntry::Category => "category".into(),
                ViewEntry::MissingParent { note_id, .. } => format!("{note_id:X} missing"),
                ViewEntry::Total => "total".into(),
            };
            let value = |v: &Option<ViewValue>| {
                let value = v.as_ref();
                value.map_or("-".into(), |v| v.item().render(crate::FieldKind::Unknown))
            };
            let values: Vec<_> = row.values.iter().map(value).collect();
            format!("{} {entry} {}", position.join("."), values.join("|"))
        };
        index.rows(0).unwrap().into_iter().map(line).collect()
    }

    #[test]
    fn a_document_in_two_categories_has_its_responses_in_both() {
        let row = |id: u32, name: &str| {
            let key = key(id, record(2, &[(1, Ok(text(name)))]));
            (key, data(record(2, &[]), 0))
        };
        let category = |id: u32, name: &str| {
            let key = key(CATEGORY | id, record(1, &[(0, Ok(text(name)))]));
            (key, data(record(2, &[]), 0))
        };
        let with = |below, (key, data)| leaf(&[(below, key, data, NOWHERE)]);
        let ((a, a_data), (b, b_data)) = (category(4, "a"), category(8, "b"));
        let objects = [
            root(slot(1), 2, &[]),
            leaf(&[(slot(2), a, a_data, NOWHERE), (slot(4), b, b_data, NOWHERE)]),
            root(slot(3), 1, &[]),
            with(slot(6), row(0x11, "main")),
            root(slot(5), 1, &[]),
            with(slot(6), row(0x11, "main")),
            root(slot(7), 1, &[]),
            with(NOWHERE, row(0x12, "response")),
        ];
        let columns = vec![column("Cat", 0, None), column("Subject", 1, None)];
        let rows = lines(&index(columns, &objects, &[]));
        assert_eq!(
            rows,
            [
                "1 category a|-",
                "1.1 11 00 -|main",
                "1.1.1 12 00 -|response",
                "2 category b|-",
                "2.1 11 00 -|main",
                "2.1.1 12 00 -|response",
            ]
        );
    }

    #[test]
    fn missing_parents_are_recognized() {
        let empty = || Ok(vec![0, 5]);
        let missing = |stored: usize| {
            let columns = (stored - 1).max(16);
            let mut data_columns: Vec<_> = (1..columns).map(|i| (i, empty())).collect();
            data_columns[columns - 3].1 = Ok(Vec::new());
            Leaf {
                below: NOWHERE,
                key: key(0x11, record(16, &[(0, empty())])),
                data: data(record(columns, &data_columns), 0),
            }
        };
        for stored in [5, 16, 17, 20, 24] {
            assert!(is_missing_parent(&missing(stored), stored), "{stored}");
        }
        assert!(is_missing_parent(&missing(20), 19));
        let mut document = missing(16);
        let at = document.data.len() - 22;
        document.data[at] = 2;
        assert!(!is_missing_parent(&document, 16));
        assert!(!is_missing_parent(&missing(20), 22));

        let row = missing(5);
        let objects = [
            root(slot(1), 1, &[]),
            leaf(&[(NOWHERE, row.key, row.data, NOWHERE)]),
        ];
        let mut index = index(vec![column("Subject", 0, None)], &objects, &[]);
        assert!(index.rows(0).is_err());
        index.partial = true;
        assert_eq!(lines(&index), ["1 11 missing -"]);
    }

    #[test]
    fn categories_responses_and_totals_are_read() {
        let row = |id: u32, name: &str, amount: f64| {
            (
                key(id, record(3, &[(1, Ok(text(name)))])),
                data(
                    record(3, &[(0, Err(0x17)), (2, Ok(number(amount)))]),
                    id as u8,
                ),
            )
        };
        let (first, first_data) = row(0x11, "a", 1.5);
        let (second, second_data) = row(0x12, "b", 3.0);
        let (answer, answer_data) = row(0x13, "c", 0.0);
        let category = |id: u32, value| {
            (
                key(CATEGORY | id, record(1, &[(0, Ok(text(value)))])),
                data(record(1, &[]), 0),
            )
        };
        let (north, north_data) = category(4, "North");
        let (south, south_data) = category(8, "South");
        let objects = [
            root(slot(1), 2, &[4.5]),
            leaf(&[
                (slot(2), north, north_data, NOWHERE),
                (slot(6), south, south_data, NOWHERE),
            ]),
            root(slot(3), 2, &[4.5]),
            // A large tree has inner nodes.
            inner(2, &[slot(10), slot(11)]),
            leaf(&[(slot(8), first, first_data, NOWHERE)]),
            leaf(&[(NOWHERE, second, second_data, NOWHERE)]),
            root(slot(7), 0, &[0.0]),
            leaf(&[]),
            root(slot(9), 1, &[0.0]),
            leaf(&[(NOWHERE, answer, answer_data, NOWHERE)]),
            inner(1, &[slot(4)]),
            inner(1, &[slot(5)]),
        ];
        let columns = vec![
            column("Region", 0, None),
            column("Name", 1, None),
            column("Amount", 2, Some(ViewTotal::Sum)),
        ];
        let mut index = index(columns, &objects, &text("North"));
        assert_eq!(
            lines(&index),
            [
                "1 category North|-|4.5",
                "1.1 11 11 North|a|1.5",
                "1.1.1 13 13 North|c|0",
                "1.2 12 12 North|b|3",
                "2 category South|-|0",
                "3 total -|-|4.5",
            ]
        );
        index.columns[2].total = Some(ViewTotal::AveragePerChild);
        assert_eq!(lines(&index)[0], "1 category North|-|2.25");
        assert_eq!(lines(&index)[4], "2 category South|-|0");
        index.columns[2].total = Some(ViewTotal::PercentOfAll);
        assert_eq!(lines(&index)[0], "1 category North|-|1");
        index.columns[2].total = Some(ViewTotal::PercentOfParent);
        assert_eq!(lines(&index)[0], "1 category North|-|1");
        // This one needs two numbers, but one is stored.
        index.columns[2].total = Some(ViewTotal::AveragePerDocument);
        assert_eq!(index.rows(0).unwrap_err().code(), "bad_field");
        assert_eq!(index.rows(1).unwrap_err().code(), "unsupported");
    }

    #[test]
    fn separate_data_and_many_columns_are_read() {
        let part = |total: Option<u32>, next: u32, at: u32, size: usize| {
            let mut part = vec![1, 0, 0, 0];
            part.extend(next.to_le_bytes());
            part.extend(1u32.to_le_bytes());
            part.extend(total.iter().flat_map(|t| t.to_le_bytes()));
            part.extend(at.to_le_bytes());
            part.extend((size as u16).to_le_bytes());
            part
        };
        // From column 25 on, there is always a size.
        let mut wide = record(26, &[(0, Ok(text("x")))]);
        wide.truncate(10);
        wide.extend(0u16.to_le_bytes());
        wide.extend(3u16.to_le_bytes());
        wide.extend(text("x"));
        wide.extend(text("y"));
        wide[0] = wide.len() as u8;
        let data = data(wide, 0x22);
        let (start, end) = data.split_at(9);
        let own = key(0x11, record(2, &[(1, Ok(text("k")))]));
        let objects = [
            root(slot(1), 2, &[]),
            leaf(&[
                (NOWHERE, own.clone(), Vec::new(), slot(2)),
                // The key is separate, too.
                (NOWHERE, Vec::new(), Vec::new(), slot(6)),
            ]),
            part(None, slot(3), slot(4), start.len()),
            part(None, NOWHERE, slot(5), end.len()),
            start.to_vec(),
            end.to_vec(),
            part(Some(9), slot(7), slot(8), own.len()),
            part(Some(9), NOWHERE, slot(9), data.len()),
            own,
            data.clone(),
        ];
        let columns = vec![
            column("A", 0, None),
            column("B", 1, None),
            column("Z", 25, None),
        ];
        let mut index = index(columns, &objects, &[]);
        index.stored_columns = vec![String::new(); 26];
        assert_eq!(lines(&index), ["1 11 22 x|k|y", "2 11 22 x|k|y"]);
    }

    #[test]
    fn damaged_trees_end_with_an_error() {
        let columns = || vec![column("A", 0, None)];
        let code = |objects: &[Vec<u8>]| {
            let rows = index(columns(), objects, &[]).rows(0);
            rows.unwrap_err().code()
        };
        // A node below itself, one that is there twice, a tree below its own row, a
        // wrong number of rows.
        let twice = [root(slot(1), 0, &[]), inner(1, &[slot(2); 2]), leaf(&[])];
        assert_eq!(code(&twice), "bad_field");
        assert_eq!(
            code(&[root(slot(1), 1, &[]), inner(1, &[slot(1)])]),
            "bad_field"
        );
        let own = key(CATEGORY | 4, record(1, &[(0, Ok(text("x")))]));
        let row = leaf(&[(0, own, data(record(1, &[]), 0), NOWHERE)]);
        assert_eq!(code(&[root(slot(1), 1, &[]), row.clone()]), "bad_field");
        assert_eq!(code(&[root(slot(1), 2, &[]), leaf(&[])]), "bad_field");
        assert_eq!(code(&[root(slot(7), 1, &[]), row]), "bad_field");
        assert_eq!(code(&[vec![0; ROOT_LEN]]), "bad_field");
        assert_eq!(
            code(&[root(slot(1), 1, &[]), vec![0, 1, 0, 0]]),
            "out_of_bounds"
        );
    }

    #[test]
    fn sectors_are_restored_and_checked() {
        let mut page = vec![0u8; 8192];
        page[0x18] = 0x3A;
        page[0x19] = 0xB0;
        for sector in 1..16 {
            page[sector * SECTOR] = 0x53;
        }
        let mut restored = page.clone();
        restore_sectors(&mut restored, 0).unwrap();
        assert_eq!(restored[SECTOR], 0x5A);
        assert_eq!(restored[2 * SECTOR], 0x5B);
        assert_eq!(restored[3 * SECTOR], 0x50);
        page[4 * SECTOR] = 0x54;
        assert!(restore_sectors(&mut page, 0).is_err());
    }

    #[test]
    fn columns_come_from_the_formula_and_the_design() {
        let mut collection = vec![0u8; COLLECTION_FORMULA + 2];
        // Another part comes first.
        collection.extend([2, 0, 6, 0, 0xFF, 0xFF]);
        collection.extend([5, 0, 20, 0, 0, 0, 2, 0, 3, 0, 4, 0]);
        collection.extend(b"Cat$REF");
        assert_eq!(column_names(&collection).unwrap(), ["Cat", "$REF"]);
        collection.truncate(collection.len() - 1);
        assert!(column_names(&collection).is_err());

        let mut format = vec![1, 0, 2, 0, 0, 0, 0x0A, 0x02, 0, 0];
        let constant = number(7.0);
        for (flags, sizes, total) in [
            (COLUMN_HIDDEN, [3, 5, 0, 0], 1u16),
            (0, [2, 0, 4, constant.len() as u16], 0),
        ] {
            let mut column = [COLUMN_SIGNATURE, flags].map(u16::to_le_bytes).concat();
            column.extend(sizes.map(u16::to_le_bytes).concat());
            column.resize(18, 0);
            column.extend((total << 2).to_le_bytes());
            column.resize(COLUMN_FORMAT, 0);
            format.extend(column);
        }
        format.extend(b"CatTitle$2form");
        format.extend(&constant);
        let design = view_format(&format).unwrap();
        assert!(!design.hierarchical && !design.partial);
        let columns = design.columns;
        assert_eq!((&*columns[0].name, &*columns[0].title), ("Cat", "Title"));
        assert!(columns[0].hidden && columns[0].constant.is_none());
        assert_eq!(columns[0].total, Some(ViewTotal::Sum));
        assert_eq!((&*columns[1].name, columns[1].hidden), ("$2", false));
        assert_eq!(columns[1].constant, Some(ViewValue(constant)));
        assert!(view_format(&format[..format.len() - 1]).is_err());
    }
}

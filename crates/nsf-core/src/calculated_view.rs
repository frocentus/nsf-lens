//! Rows of a view that are calculated from its design and the documents, as
//! Notes does when it builds the index.
//!
//! The rules are in `docs/format-notes.md`. In short: the selection formula
//! chooses documents, each sorted column adds a part to their sort key, and a
//! document with several values can be there several times. Categories are
//! groups of documents with the same start of the key. In a hierarchy, responses
//! are below their parents instead of having a place of their own.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::formula::{evaluate_columns, unknown_character, Collation, Column};
use crate::note::HIDDEN;
use crate::reader::u16_at;
use crate::row_codes::add_category_codes;
use crate::view::{show_totals, view_format, Totals, ViewFormat, MAX_LEVELS};
use crate::{
    decode_lmbcs, encode_lmbcs, Database, Error, EvaluationError, FieldKind, Formula,
    FormulaDocument, Function, Locale, NoteClass, NoteDocument, ResolvedNote, Result, Settings,
    TimeEntry, Timedate, Value, ViewColumn, ViewEntry, ViewRow, ViewTotal, ViewValue,
};

const COLLATION_HEADER: usize = 6;
const COLLATION_SIGNATURE: u8 = 0x44;
/// In the flags of the header: documents have unique keys.
const UNIQUE: u8 = 0x01;
const UNIQUE_RESPONSES: &str = "it has unique keys and a hierarchy with responses";
const DESCRIPTOR: usize = 7;
const DESCRIPTOR_SIGNATURE: u8 = 0x66;

const KEY: u8 = 0;
const BY_NOTE_ID: u8 = 3;
const CATEGORY: u8 = 7;

// The flag 0x02 (ignore prefixes) changes nothing unless Notes has a list of
// prefixes, and 0x04 is obsolete.
const DESCENDING: u8 = 0x01;
const PERMUTED: u8 = 0x08;
const PAIRED: u8 = 0x10;
/// Values are separate entries without categories.
const FLAT_CATEGORY: u8 = 0x20;
const CASE_SENSITIVE: u8 = 0x40;
const ACCENT_SENSITIVE: u8 = 0x80;

/// `$FormulaClass` of views that show documents.
const DOCUMENTS: &str = "1";

/// Documents with several values and shared responses multiply rows.
const MAX_ROWS: usize = 4_000_000;

/// The rows of a view, calculated from its design and the documents.
#[derive(Debug, Clone)]
pub struct CalculatedView {
    pub columns: Vec<ViewColumn>,
    /// See [`crate::ViewIndex::hierarchical`].
    pub hierarchical: bool,
    /// See [`crate::ViewIndex::sortings`].
    pub sortings: u16,
    pub rows: Vec<ViewRow>,
    /// Columns that have no values for some documents, because this library
    /// cannot calculate their formula, by position.
    pub incomplete: Vec<(usize, EvaluationError)>,
}

/// Column of the view and value. A missing value is not stored.
pub type IndexValues = Vec<(usize, Option<ViewValue>)>;

/// What Notes stores in the index of a view, calculated from its design and the
/// documents: the same as [`CalculatedView`] for all sortings together, and in
/// the groups in which the index keeps the rows.
#[derive(Debug, Clone)]
pub struct ViewContents {
    /// All documents that the view selects, by note ID. Responses without their
    /// parent are there, although the view does not show them.
    pub documents: Vec<IndexDocument>,
    pub sortings: Vec<IndexSorting>,
    /// The responses to each document in a view with a hierarchy, by the
    /// universal ID of their parent as it is in the file.
    pub responses: Vec<([u8; 16], IndexGroup)>,
}

#[derive(Debug, Clone)]
pub struct IndexDocument {
    pub note_id: u32,
    /// As it is in the file.
    pub unid: [u8; 16],
    /// The complete values of all columns except constants.
    pub values: Vec<Option<ViewValue>>,
    /// The value of `$Conflict`, which marks replication and save conflicts.
    pub conflict: Option<ViewValue>,
    /// The document it responds to, as in [`ViewContents::responses`].
    pub parent: Option<[u8; 16]>,
}

#[derive(Debug, Clone)]
pub struct IndexSorting {
    /// The columns that sort the documents within their category.
    pub key: Vec<usize>,
    /// All columns that decide about the order.
    pub sorted: Vec<usize>,
    /// The first one is the whole view, the others are categories.
    pub groups: Vec<IndexGroup>,
}

/// Rows next to each other, in their order.
#[derive(Debug, Clone, Default)]
pub struct IndexGroup {
    pub rows: Vec<IndexRow>,
    /// Totals of the columns. For the average per document, the number of
    /// documents follows the sum.
    pub sums: Vec<f64>,
}

#[derive(Debug, Clone)]
pub enum IndexRow {
    Document {
        /// Place in [`ViewContents::documents`].
        document: usize,
        /// Values that differ from those of the document: one element of a list.
        shown: IndexValues,
    },
    Category(IndexCategory),
}

#[derive(Debug, Clone)]
pub struct IndexCategory {
    /// Place in [`IndexSorting::groups`].
    pub group: usize,
    /// 1 for `B` in the category `A\\B`.
    pub level: u8,
    /// The last one is the title.
    pub values: IndexValues,
}

fn unsupported(detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "calculation of the view",
        detail: detail.into(),
    }
}

/// One of the columns that decide about the order.
#[derive(Debug, Clone, Copy)]
struct Sorted {
    column: usize,
    category: bool,
    /// Is it a column of categories that has no rows for them?
    flat: bool,
    /// Does each value of a list have its own row?
    separate: bool,
    /// Are the values of a list combined with those of the separate column
    /// before it at the same place, instead of with all of them?
    paired: bool,
    descending: bool,
    /// Is the next category a constant?
    before_constant: bool,
    collation: Collation,
}

/// What `$Collation` says about the order.
#[derive(Default)]
struct Sorting {
    columns: Vec<Sorted>,
    /// Is only the first of several documents with the same key shown?
    unique: bool,
}

fn sorting_of(collation: &[u8], columns: &[ViewColumn], unicode: bool) -> Result<Sorting> {
    let damaged = || unsupported("its sorting is damaged");
    let header = collation.get(..COLLATION_HEADER).ok_or_else(damaged)?;
    if header[5] != COLLATION_SIGNATURE {
        return Err(damaged());
    }
    let count = usize::from(u16_at(header, 2));
    let texts = COLLATION_HEADER + count * DESCRIPTOR;
    let mut sorted: Vec<Sorted> = Vec::new();
    for i in 0..count {
        let at = COLLATION_HEADER + i * DESCRIPTOR;
        let entry = collation.get(at..at + DESCRIPTOR).ok_or_else(damaged)?;
        let (flags, kind) = (entry[0], entry[2]);
        if entry[1] != DESCRIPTOR_SIGNATURE {
            return Err(damaged());
        }
        if kind == BY_NOTE_ID {
            break;
        }
        if !matches!(kind, KEY | CATEGORY) {
            let detail = format!("sorting of type {kind} with flags 0x{flags:02X}");
            return Err(unsupported(detail));
        }
        let name_at = texts + usize::from(u16_at(entry, 3));
        let name = collation.get(name_at..name_at + usize::from(u16_at(entry, 5)));
        let name = decode_lmbcs(name.ok_or_else(damaged)?);
        let column = columns.iter().position(|c| c.name == name);
        let flat = flags & FLAT_CATEGORY != 0;
        sorted.push(Sorted {
            column: column.ok_or_else(|| unsupported(format!("there is no column {name}")))?,
            category: kind == CATEGORY && !flat,
            flat,
            separate: kind == CATEGORY || flat || flags & PERMUTED != 0,
            paired: flags & PAIRED != 0,
            descending: flags & DESCENDING != 0,
            before_constant: false,
            collation: Collation {
                ignore_case: flags & CASE_SENSITIVE == 0,
                ignore_accents: flags & ACCENT_SENSITIVE == 0,
                unicode,
            },
        });
    }
    let mut constant = false;
    for s in sorted.iter_mut().rev().filter(|s| s.category) {
        s.before_constant = constant;
        constant = columns[s.column].constant.is_some();
    }
    let unique = header[4] & UNIQUE != 0;
    Ok(Sorting {
        columns: sorted,
        unique,
    })
}

/// Fails if the order of a text by the rules of Unicode is not known.
fn check_texts(documents: &[Document], columns: &[ViewColumn], sorted: &[Sorted]) -> Result<()> {
    for s in sorted.iter().filter(|s| s.collation.unicode) {
        for document in documents {
            let Some(Value::Text(list)) = &document.values[s.column] else {
                continue;
            };
            if let Some(c) = list.iter().find_map(|text| unknown_character(text)) {
                let (name, number) = (&columns[s.column].name, u32::from(c));
                let detail = format!("column {name}: the order of U+{number:04X} is not known");
                return Err(unsupported(detail));
            }
        }
    }
    Ok(())
}

/// A value in the order of Notes: IDs, errors, numbers, times, texts. Lists are
/// compared element by element.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Key {
    Id(Vec<u8>),
    Error,
    Number(Vec<i64>),
    Time(Vec<[u32; 4]>),
    /// The empty text is the last one.
    Text(Vec<(bool, Vec<u32>)>),
}

impl Key {
    fn new(value: Option<&Value>, collation: Collation) -> Self {
        let text = |text: &String| (text.is_empty(), collation.key(text));
        match value {
            Some(Value::Other(FieldKind::NoteRefList, id)) => Self::Id(id.clone()),
            Some(Value::Error(_)) => Self::Error,
            Some(Value::Number(list)) => {
                Self::Number(list.iter().map(|n| number_key(*n)).collect())
            }
            Some(Value::Time(list)) => Self::Time(list.iter().map(time_key).collect()),
            Some(Value::Text(list)) => Self::Text(list.iter().map(text).collect()),
            _ => Self::Text(vec![(true, Vec::new())]),
        }
    }
}

/// An integer with the same order as the number.
fn number_key(number: f64) -> i64 {
    // There is only one zero.
    let bits = (number + 0.0).to_bits() as i64;
    bits ^ ((bits >> 63) as u64 >> 1) as i64
}

/// Notes compares the stored numbers: times in UTC, a date without time after
/// all times of the day, and a time without date after all dates.
fn time_key(entry: &TimeEntry) -> [u32; 4] {
    let parts = |time: Timedate| [time.inner_1 & 0xFF_FFFF, time.inner_0];
    match entry {
        TimeEntry::One(time) => {
            let [day, ticks] = parts(*time);
            [day, ticks, 0, 0]
        }
        TimeEntry::Range(from, to) => {
            let ([day, ticks], [last, end]) = (parts(*from), parts(*to));
            [day, ticks, last, end]
        }
    }
}

/// One value of a list, with its place in the list.
type Element = (usize, Key, Option<Value>);

fn elements(value: Option<&Value>, collation: Collation) -> Vec<Element> {
    let list: Vec<Option<Value>> = match value {
        Some(value) => value.clone().elements().into_iter().map(Some).collect(),
        None => vec![None],
    };
    let keyed = |(at, value): (usize, Option<Value>)| {
        let key = Key::new(value.as_ref(), collation);
        (at, key, value)
    };
    list.into_iter().enumerate().map(keyed).collect()
}

/// What a sorted column adds to the sort key of a row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Part {
    /// One key, or the levels of a separate value, whose texts are compared
    /// like categories.
    Keys(Vec<Key>),
    /// `A\B` is the category B within A.
    Category(Vec<Key>),
}

/// The order of two rows by one column.
fn compare(a: &Part, b: &Part, descending: bool) -> Ordering {
    let directed = |order: Ordering| match descending {
        true => order.reverse(),
        false => order,
    };
    match (a, b) {
        (Part::Keys(a), Part::Keys(b)) => directed(a.cmp(b)),
        (Part::Category(a), Part::Category(b)) => {
            let common = a.len().min(b.len());
            // Documents come before the categories within their own one.
            directed(a[..common].cmp(&b[..common])).then(a.len().cmp(&b.len()))
        }
        // The same column has the same kind in all rows.
        _ => Ordering::Equal,
    }
}

/// A document at one place of the view.
#[derive(Clone)]
struct Line {
    document: usize,
    parts: Vec<Part>,
    /// The place in the last list whose values are separate.
    place: usize,
    /// Values that differ from those of the document: one element of a list.
    shown: Vec<(usize, Option<Value>)>,
    /// The elements that belong to this place, for each separate column.
    own: Vec<(usize, Option<Value>)>,
    /// The texts of the categories, one list per column with categories.
    titles: Vec<Vec<Option<Value>>>,
}

struct Document {
    /// Position among all documents of the database.
    at: usize,
    /// Is it only the place of a parent that is not in the database?
    missing: bool,
    note_id: u32,
    unid: String,
    values: Vec<Option<Value>>,
}

/// A row that is not a response, or the whole view.
struct Group {
    /// The place in the list of lines for a document, or else a category.
    line: Option<usize>,
    /// The first line of a category.
    first: Option<usize>,
    /// The values of a category.
    values: Vec<(usize, Option<Value>)>,
    below: Vec<usize>,
    sums: Vec<f64>,
}

/// A document as the formulas of a view see it.
struct ViewDocument<'a> {
    document: NoteDocument<'a>,
    /// The name of the view and its aliases.
    title: &'a [String],
}

impl FormulaDocument for ViewDocument<'_> {
    fn item(&self, name: &str) -> Option<Value> {
        self.document.item(name)
    }

    fn function(&self, function: Function, arguments: &[Value]) -> Option<Value> {
        let name = function.name()?;
        Some(match (name, arguments) {
            // That the selection uses them is what adds responses.
            (ALL_CHILDREN | ALL_DESCENDANTS | "Responses", []) => Value::number(0.0),
            ("ViewTitle", []) => Value::Text(self.title.to_vec()),
            // Views do not read profile documents.
            ("GetProfileField", _) => Value::text(""),
            _ => match PLACEHOLDERS.iter().find(|p| p.0 == name) {
                Some((_, code)) => placeholder(code, arguments)?,
                None => self.document.function(function, arguments)?,
            },
        })
    }
}

/// Functions whose result depends on the place of the row. The value of the
/// column has a code in their place, which Notes replaces when it shows the row.
const PLACEHOLDERS: [(&str, &str); 9] = [
    ("DocNumber", "A"),
    ("DocSiblings", "B"),
    ("DocChildren", "C"),
    ("DocDescendants", "D"),
    ("IsExpandable", "G"),
    ("DocLevel", "H"),
    ("IsCategory", "I"),
    ("DocParentNumber", "J"),
    ("WhichFolders", "$"),
];

fn placeholder(code: &str, arguments: &[Value]) -> Option<Value> {
    let mut text = format!("\u{7f}{code}{}", arguments.len());
    for argument in arguments {
        let Value::Text(argument) = argument else {
            return None;
        };
        let argument = argument.first()?;
        let length = encode_lmbcs(argument).len();
        text += &format!(";{length}={argument}");
    }
    Some(Value::text(text + "\u{a0}"))
}

pub(crate) const ALL_CHILDREN: &str = "AllChildren";
pub(crate) const ALL_DESCENDANTS: &str = "AllDescendants";

/// The items of a view note that matter here.
struct Design {
    /// The name of the view and its aliases.
    title: Vec<String>,
    /// Does it show the documents in the trash instead of the others?
    trash: bool,
    /// Does it show the documents that are in no folder?
    unfiled: bool,
    format: ViewFormat,
    selection: Formula,
    /// Design and additional sortings.
    collations: Vec<Vec<u8>>,
    /// Is the view sorted by the Unicode collation algorithm?
    unicode: bool,
}

/// What the selection of a view gives.
struct Selected {
    documents: Vec<Document>,
    /// Of all visible notes, if the view needs them.
    parents: Vec<Parent>,
    incomplete: Vec<(usize, EvaluationError)>,
}

/// Calculates the columns of one document after the other.
struct ColumnValues<'a> {
    columns: &'a [ViewColumn],
    formulas: Vec<Option<Formula>>,
    settings: &'a Settings,
    /// Columns with a function that is not supported, and the first error.
    incomplete: Vec<(usize, EvaluationError)>,
}

impl<'a> ColumnValues<'a> {
    fn new(columns: &'a [ViewColumn], settings: &'a Settings) -> Result<Self> {
        let formulas = columns.iter().map(|c| match &c.formula[..] {
            [] => Ok(None),
            // A constant is in the design, and Notes does not sort by it.
            _ if c.constant.is_some() => Ok(None),
            formula => Formula::from_compiled(formula).map(Some),
        });
        Ok(Self {
            columns,
            formulas: formulas.collect::<Result<_>>()?,
            settings,
            incomplete: Vec::new(),
        })
    }

    fn of(&mut self, document: &ViewDocument) -> Vec<Option<Value>> {
        let list = self.columns.iter().zip(&self.formulas);
        let list: Vec<Column> = list.map(|(c, f)| (&c.name[..], f.as_ref())).collect();
        let values = evaluate_columns(&list, document, self.settings);
        let mut known = Vec::new();
        for (i, value) in values.into_iter().enumerate() {
            known.push(match value {
                _ if self.columns[i].constant.is_some() => None,
                Ok(value) => value,
                Err(error) => {
                    if self.incomplete.iter().all(|known| known.0 != i) {
                        self.incomplete.push((i, error));
                    }
                    None
                }
            });
        }
        known
    }
}

/// The documents that are not selected themselves, but as responses to those
/// that are, or as all of their descendants.
pub(crate) fn responses_of(selected: &[bool], parents: &[Parent], descendants: bool) -> Vec<usize> {
    let mut children = vec![Vec::new(); parents.len()];
    for (i, parent) in parents.iter().enumerate() {
        if let Parent::Known(parent) = parent {
            children[*parent].push(i);
        }
    }
    let mut known = selected.to_vec();
    let mut added = Vec::new();
    let mut open: Vec<usize> = (0..known.len()).filter(|i| known[*i]).collect();
    while let Some(parent) = open.pop() {
        for &child in &children[parent] {
            if std::mem::replace(&mut known[child], true) {
                continue;
            }
            added.push(child);
            if descendants {
                open.push(child);
            }
        }
    }
    added
}

/// Can the note be in a view?
pub(crate) fn is_visible(note: &ResolvedNote, trash: bool) -> bool {
    note.header.note_class.is_document()
        && !note.header.is_likely_deletion_stub()
        && note.in_trash == trash
        && note.header.status_flags & HIDDEN == 0
}

/// What is known about the parent of a document.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Parent {
    /// The document is not a response.
    None,
    Missing,
    /// Position in the list of documents.
    Known(usize),
}

/// The two halves of a universal ID as they are in the file.
fn stored_id(note: &ResolvedNote) -> [u8; 16] {
    let mut id = [0; 16];
    let halves = [note.header.file_identifier, note.header.note_identifier];
    for (part, half) in id.chunks_exact_mut(8).zip(halves) {
        part[..4].copy_from_slice(&half.inner_0.to_le_bytes());
        part[4..].copy_from_slice(&half.inner_1.to_le_bytes());
    }
    id
}

impl Database {
    /// Calculates everything that the index of a view contains. Fails under the
    /// same conditions as [`Database::calculate_view`], and also if a column has
    /// a formula that cannot be calculated.
    pub fn calculate_index(
        &self,
        view: &ResolvedNote,
        settings: &Settings,
    ) -> Result<ViewContents> {
        let design = self.calculable_design(view)?;
        let columns = &design.format.columns;
        let mut sortings = Vec::new();
        for collation in &design.collations {
            sortings.push(sorting_of(collation, columns, design.unicode)?);
        }
        if sortings.is_empty() {
            sortings.push(Sorting::default());
        }
        let notes = self.enumerate_notes()?.notes;
        let visible: Vec<&ResolvedNote> = notes
            .iter()
            .filter(|n| is_visible(n, design.trash))
            .collect();
        let Selected {
            mut documents,
            parents,
            incomplete,
        } = self.selected(visible.iter().copied(), &design, settings)?;
        if let Some((column, error)) = incomplete.first() {
            let name = &columns[*column].name;
            return Err(unsupported(format!("column {name}: {error}")));
        }
        if documents.iter().any(|d| d.missing) {
            let detail = "it has rows for parents that are not in the database";
            return Err(unsupported(detail));
        }
        for sorting in &sortings {
            check_texts(&documents, columns, &sorting.columns)?;
        }
        documents.sort_by_key(|d| d.note_id);
        let notes: HashMap<u32, &ResolvedNote> =
            visible.iter().map(|n| (n.rrv_identifier, *n)).collect();

        fn builder<'a>(
            columns: &'a [ViewColumn],
            sorting: &'a Sorting,
            settings: &'a Settings,
            documents: &'a [Document],
        ) -> Builder<'a> {
            Builder {
                columns,
                sorted: &sorting.columns,
                incomplete: &[],
                locale: &settings.locale,
                documents,
                responses: HashMap::new(),
                rows: Vec::new(),
            }
        }
        if sortings[0].unique {
            let is_response = |d: &Document| parents[d.at] != Parent::None;
            if design.format.hierarchical && documents.iter().any(is_response) {
                return Err(unsupported(UNIQUE_RESPONSES));
            }
            // The others are not in the index at all.
            let mut shown: Vec<usize> = (0..documents.len()).collect();
            builder(columns, &sortings[0], settings, &documents).keep_unique(&mut shown)?;
            let shown: HashSet<u32> = shown.iter().map(|&i| documents[i].note_id).collect();
            documents.retain(|d| shown.contains(&d.note_id));
        }
        let mut builder = builder(columns, &sortings[0], settings, &documents);
        let mut main: Vec<usize> = (0..documents.len()).collect();
        let mut responses = Vec::new();
        if design.format.hierarchical {
            main.retain(|&i| parents[documents[i].at] == Parent::None);
            // Responses to documents that are not in the view count here, too.
            let mut lists: HashMap<[u8; 16], Vec<usize>> = HashMap::new();
            for (i, document) in documents.iter().enumerate() {
                if parents[document.at] == Parent::None {
                    continue;
                }
                let parent = self.parent_id(notes[&document.note_id]);
                let parent = parent.ok_or_else(|| unsupported("a response has no parent"))?;
                lists.entry(parent).or_default().push(i);
            }
            responses = lists.into_iter().collect();
            responses.sort_by_key(|(parent, _)| parent.iter().rev().copied().collect::<Vec<_>>());
            responses
                .iter_mut()
                .for_each(|(_, list)| builder.sort_responses(list));
        }
        let responses = responses.into_iter().map(|(parent, list)| {
            let mut sums = vec![0.0; builder.sums()];
            for &i in &list {
                let numbers = builder.numbers(&Line::new(i));
                sums.iter_mut().zip(numbers).for_each(|(sum, n)| *sum += n);
            }
            let row = |document| IndexRow::Document {
                document,
                shown: Vec::new(),
            };
            let rows = list.into_iter().map(row).collect();
            (parent, IndexGroup { rows, sums })
        });
        let responses = responses.collect();
        let names = self.bucket_descriptor_block()?;
        let stored_documents = documents.iter().map(|d| {
            let note = notes[&d.note_id];
            // Fields can be lists with a single value.
            let items = self.note_items(note);
            let is_list = |column: &ViewColumn| {
                let is_wanted =
                    |id| Some(names.as_ref()?.name(id)?.eq_ignore_ascii_case(&column.name));
                let item = items.iter().find(|i| is_wanted(i.name_id) == Some(true));
                column.formula.is_empty() && item.is_some_and(|i| i.value.first() == Some(&1))
            };
            let values = d.values.iter().zip(columns);
            let values = values.map(|(value, column)| match value {
                Some(value) if is_list(column) => stored_as(value, true),
                value => value.as_ref().and_then(stored),
            });
            let conflict = self.formula_document(note).item("$Conflict");
            IndexDocument {
                note_id: d.note_id,
                unid: stored_id(note),
                values: values.collect(),
                conflict: conflict.as_ref().and_then(stored),
                parent: self.parent_id(note),
            }
        });
        let stored_documents: Vec<IndexDocument> = stored_documents.collect();
        let mut trees = Vec::new();
        for sorting in &sortings {
            builder.sorted = &sorting.columns;
            trees.push(builder.index_groups(&main, &stored_documents)?);
        }
        Ok(ViewContents {
            documents: stored_documents,
            sortings: trees,
            responses,
        })
    }

    /// Calculates the rows of a view, whether Notes stored them or not.
    /// `sorting` counts from 0, as in [`crate::ViewIndex::rows`].
    ///
    /// Fails if the view needs something this library cannot calculate, and for
    /// folders, whose documents are not chosen by a formula.
    pub fn calculate_view(
        &self,
        view: &ResolvedNote,
        sorting: u16,
        settings: &Settings,
    ) -> Result<CalculatedView> {
        let design = self.calculable_design(view)?;
        let sortings = design.collations.len().max(1) as u16;
        if sorting >= sortings {
            return Err(Error::Unsupported {
                what: "sorting",
                detail: format!("the view has {sortings}, counted from 0"),
            });
        }
        let columns = &design.format.columns;
        let hierarchical = design.format.hierarchical;
        let sorting_of = |number: u16| match design.collations.get(usize::from(number)) {
            Some(collation) => sorting_of(collation, columns, design.unicode),
            None => Ok(Sorting::default()),
        };
        let sorted = sorting_of(sorting)?.columns;
        // The other sortings have the same documents as the first one.
        let first = sorting_of(0)?;

        let notes = self.enumerate_notes()?.notes;
        let notes = notes.iter().filter(|n| is_visible(n, design.trash));
        let Selected {
            documents,
            parents,
            incomplete,
        } = self.selected(notes, &design, settings)?;
        let missing = |s: &Sorted| incomplete.iter().find(|(column, _)| *column == s.column);
        // The first sorting also decides about the order of responses.
        let mut needed = sorted.iter().chain(&first.columns);
        if let Some((column, error)) = needed.find_map(missing) {
            let name = &columns[*column].name;
            return Err(unsupported(format!("column {name}: {error}")));
        }
        check_texts(&documents, columns, &sorted)?;
        check_texts(&documents, columns, &first.columns)?;

        let mut builder = Builder {
            columns,
            sorted: &sorted,
            incomplete: &incomplete,
            locale: &settings.locale,
            documents: &documents,
            responses: HashMap::new(),
            rows: Vec::new(),
        };
        let mut main: Vec<usize> = (0..documents.len()).collect();
        if hierarchical {
            main.retain(|&i| parents[documents[i].at] == Parent::None);
            builder.sorted = &first.columns;
            builder.add_responses(&parents);
            builder.sorted = &sorted;
        }
        if first.unique {
            builder.sorted = &first.columns;
            builder.keep_unique(&mut main)?;
            builder.sorted = &sorted;
        }
        builder.build(&main)?;
        let rows = builder.rows;
        Ok(CalculatedView {
            columns: design.format.columns,
            hierarchical,
            sortings,
            rows,
            incomplete,
        })
    }

    fn calculable_design(&self, view: &ResolvedNote) -> Result<Design> {
        let bdb = self.bucket_descriptor_block()?;
        let items = self.note_items(view);
        let item = |name: &str| {
            let is_wanted = |id| bdb.as_ref()?.name(id).map(|n| n.eq_ignore_ascii_case(name));
            let item = items.iter().find(|i| is_wanted(i.name_id) == Some(true));
            item.map(|i| i.data().to_vec())
        };
        let text = |name: &str| item(name).map(|t| decode_lmbcs(&t)).unwrap_or_default();
        let flags = text("$Flags");
        if flags.contains('F') {
            return Err(unsupported(
                "it is a folder, whose documents are not calculated",
            ));
        }
        if text("$FormulaClass") != DOCUMENTS {
            return Err(unsupported("it does not show documents"));
        }
        let (Some(format), Some(selection)) = (item("$ViewFormat"), item("$Formula")) else {
            return Err(unsupported("it has no complete design"));
        };
        let format = view_format(&format)?;
        let names = (0..).map(|n| match n {
            0 => "$Collation".to_string(),
            n => format!("$Collation{n}"),
        });
        let title = text("$TITLE");
        let unicode = match text("$CollationType").as_str() {
            "@UCA" => true,
            other if other.starts_with('@') => {
                return Err(unsupported(format!("it is sorted by the rules {other}")));
            }
            _ => false,
        };
        Ok(Design {
            title: title.split('|').map(String::from).collect(),
            trash: flags.contains('l'),
            unfiled: flags.contains('a'),
            format,
            selection: Formula::from_compiled(&selection)?,
            collations: names.map_while(|name| item(&name)).collect(),
            unicode,
        })
    }

    /// The note IDs of the documents that are in a folder.
    fn filed_documents(&self) -> Result<HashSet<u32>> {
        let bdb = self.bucket_descriptor_block()?;
        let mut filed = HashSet::new();
        for note in &self.enumerate_notes()?.notes {
            if note.header.note_class.0 & NoteClass::VIEW == 0 {
                continue;
            }
            let items = self.note_items(note);
            let is_flags = |id| {
                bdb.as_ref()?
                    .name(id)
                    .map(|n| n.eq_ignore_ascii_case("$Flags"))
            };
            let flags = items.iter().find(|i| is_flags(i.name_id) == Some(true));
            if !flags.is_some_and(|i| i.data().contains(&b'F')) {
                continue;
            }
            // A folder without an index never had a document.
            let Some(index) = self.view_index(note)? else {
                continue;
            };
            let document = |row: ViewRow| match row.entry {
                ViewEntry::Document { note_id, .. } => Some(note_id),
                _ => None,
            };
            filed.extend(index.rows(0)?.into_iter().filter_map(document));
        }
        Ok(filed)
    }

    pub(crate) fn parents(&self, notes: &[&ResolvedNote]) -> Vec<Parent> {
        let ids = notes.iter().enumerate();
        let ids: HashMap<String, usize> = ids.map(|(i, n)| (n.header.unid_hex(), i)).collect();
        let parent = |note: &&ResolvedNote| match self.parent_unid(note) {
            None => Parent::None,
            Some(id) => ids.get(&id).map_or(Parent::Missing, |i| Parent::Known(*i)),
        };
        notes.iter().map(parent).collect()
    }

    /// Which documents does the formula select?
    /// The documents of the view with the values of their columns. The items of
    /// a note are read once and not kept, because they can be large.
    fn selected<'a>(
        &'a self,
        notes: impl Iterator<Item = &'a ResolvedNote>,
        design: &Design,
        settings: &Settings,
    ) -> Result<Selected> {
        let selection = &design.selection;
        let filed = match design.unfiled {
            true => Some(self.filed_documents()?),
            false => None,
        };
        let mut columns = ColumnValues::new(&design.format.columns, settings)?;
        let mut visible = Vec::new();
        let mut values = Vec::new();
        for note in notes {
            let document = ViewDocument {
                document: self.formula_document(note),
                title: &design.title,
            };
            // Notes does not show a note without any fields.
            if document.document.is_empty() {
                continue;
            }
            let selected = match &filed {
                // Notes does not use the formula.
                Some(filed) => !filed.contains(&note.rrv_identifier),
                None => {
                    let result = selection.evaluate(&document, settings);
                    let result = result.map_err(|e| unsupported(format!("its selection: {e}")))?;
                    result.value.is_true()
                }
            };
            values.push(selected.then(|| columns.of(&document)));
            visible.push(note);
        }

        let calls_descendants = selection.calls(ALL_DESCENDANTS);
        let calls_responses = calls_descendants || selection.calls(ALL_CHILDREN);
        let unfiled_hierarchy = filed.is_some() && design.format.hierarchical;
        let descendants = calls_descendants || unfiled_hierarchy;
        let responses = calls_responses || unfiled_hierarchy;
        let mut parents = match design.format.hierarchical || responses {
            true => self.parents(&visible),
            false => Vec::new(),
        };
        if responses {
            if filed.is_some() {
                let orphans = parents.contains(&Parent::Missing);
                if orphans && design.format.partial && !calls_responses {
                    let detail = "it shows documents in no folder and a partial hierarchy";
                    return Err(unsupported(detail));
                }
                // Responses are there with their parents, and only then.
                let responses = parents.iter().zip(&mut values);
                let responses = responses.filter(|(parent, _)| **parent != Parent::None);
                responses.for_each(|(_, values)| *values = None);
            }
            let selected: Vec<bool> = values.iter().map(Option::is_some).collect();
            for at in responses_of(&selected, &parents, descendants) {
                let document = ViewDocument {
                    document: self.formula_document(visible[at]),
                    title: &design.title,
                };
                values[at] = Some(columns.of(&document));
            }
        }

        let documents = visible.iter().zip(values).enumerate();
        let documents = documents.filter_map(|(at, (note, values))| {
            Some(Document {
                at,
                missing: false,
                note_id: note.rrv_identifier,
                unid: note.header.unid_hex(),
                values: values?,
            })
        });
        let mut documents: Vec<Document> = documents.collect();
        if design.format.hierarchical && design.format.partial {
            self.add_missing_parents(&visible, &mut parents, &mut documents)?;
        }
        let mut incomplete = columns.incomplete;
        incomplete.sort_by_key(|(column, _)| *column);
        Ok(Selected {
            documents,
            parents,
            incomplete,
        })
    }
}

impl Database {
    /// In a partial hierarchy, responses whose parent is not in the database are
    /// below a row for it. Those whose parent is only not selected are missing.
    fn add_missing_parents(
        &self,
        visible: &[&ResolvedNote],
        parents: &mut Vec<Parent>,
        documents: &mut Vec<Document>,
    ) -> Result<()> {
        let is_orphan = |d: &&Document| parents[d.at] == Parent::Missing;
        let orphans: Vec<usize> = documents.iter().filter(is_orphan).map(|d| d.at).collect();
        if orphans.is_empty() {
            return Ok(());
        }
        // Whether Notes shows responses to such responses depends on the order in
        // which it processes the documents.
        let below = |d: &Document| matches!(parents[d.at], Parent::Known(p) if parents[p] == Parent::Missing);
        if documents.iter().any(below) {
            return Err(unsupported(
                "it has responses to responses whose parent is not in the database",
            ));
        }
        let all = self.enumerate_notes()?.notes;
        // Notes keeps an empty note in place of a parent that never was there.
        let all = all.iter().filter(|n| !self.note_items(n).is_empty());
        let all: HashSet<String> = all.map(|n| n.header.unid_hex()).collect();
        let mut added: HashMap<String, usize> = HashMap::new();
        let columns = documents[0].values.len();
        for at in orphans {
            let unid = self.parent_unid(visible[at]).unwrap_or_default();
            if let Some(parent) = added.get(&unid) {
                parents[at] = Parent::Known(*parent);
                continue;
            }
            let note_id = visible[at].header.parent_note_identifier.unwrap_or(0);
            if note_id == 0 || all.contains(&unid) {
                return Err(unsupported(
                    "it has responses to documents that are not in views",
                ));
            }
            let parent = parents.len();
            parents.push(Parent::None);
            parents[at] = Parent::Known(parent);
            added.insert(unid.clone(), parent);
            documents.push(Document {
                at: parent,
                missing: true,
                note_id,
                unid,
                values: vec![Some(Value::text("")); columns],
            });
        }
        Ok(())
    }
}

struct Builder<'a> {
    columns: &'a [ViewColumn],
    sorted: &'a [Sorted],
    incomplete: &'a [(usize, EvaluationError)],
    locale: &'a Locale,
    documents: &'a [Document],
    /// The responses to a document in their order.
    responses: HashMap<usize, Vec<usize>>,
    rows: Vec<ViewRow>,
}

impl Line {
    /// The document where it is not divided.
    fn new(document: usize) -> Self {
        Self {
            document,
            parts: Vec::new(),
            place: 0,
            shown: Vec::new(),
            own: Vec::new(),
            titles: Vec::new(),
        }
    }
}

impl Builder<'_> {
    /// The rows of the current sorting, without responses.
    fn index_groups(&self, main: &[usize], documents: &[IndexDocument]) -> Result<IndexSorting> {
        let lines = self.sorted_lines(main)?;
        let groups = self.groups(&lines);
        // An element of a list is stored as a list, too.
        let stored_element = |line: &Line, column: usize, value: &Option<Value>| {
            let whole = documents[line.document].values[column].as_ref();
            let is_list = whole.is_some_and(|v| v.as_bytes().first() == Some(&1));
            stored_as(value.as_ref()?, is_list)
        };
        // Column and level of each category.
        let mut place = vec![None; groups.len()];
        let mut result = Vec::with_capacity(groups.len());
        for (at, group) in groups.iter().enumerate() {
            let mut rows = Vec::with_capacity(group.below.len());
            if group.line.is_some() {
                result.push(IndexGroup::default());
                continue;
            }
            for &below in &group.below {
                if let Some(line) = groups[below].line {
                    let line = &lines[line];
                    let shown = line.shown.iter();
                    let shown = shown.map(|(c, v)| (*c, stored_element(line, *c, v)));
                    rows.push(IndexRow::Document {
                        document: line.document,
                        shown: shown.collect(),
                    });
                    continue;
                }
                let values = &groups[below].values;
                let column = values.last().map(|(column, _)| *column);
                let level = match place[at] {
                    Some((above, level)) if Some(above) == column => level + 1,
                    _ => 0,
                };
                if usize::from(level) >= MAX_LEVELS {
                    return Err(too_deep());
                }
                place[below] = column.map(|column| (column, level));
                let first = groups[below].first.map(|first| &lines[first]);
                let values = values.iter().map(|(c, v)| {
                    // The texts of categories were divided into levels.
                    let is_title = Some(*c) == column && matches!(v, Some(Value::Text(_)));
                    let stored = match first {
                        Some(line) if !is_title => stored_element(line, *c, v),
                        _ => v.as_ref().and_then(stored),
                    };
                    (*c, stored)
                });
                rows.push(IndexRow::Category(IndexCategory {
                    group: below,
                    level,
                    values: values.collect(),
                }));
            }
            result.push(IndexGroup {
                rows,
                sums: group.sums.clone(),
            });
        }
        let last = self.sorted.rsplit(|s| s.category).next();
        let columns = |list: &[Sorted]| list.iter().map(|s| s.column).collect();
        Ok(IndexSorting {
            key: columns(last.unwrap_or_default()),
            sorted: columns(self.sorted),
            groups: result,
        })
    }

    fn sorted_lines(&self, main: &[usize]) -> Result<Vec<Line>> {
        let mut lines = Vec::new();
        let mut main = main.to_vec();
        main.sort_by_key(|i| self.documents[*i].note_id);
        for document in main {
            self.lines(document, &mut lines)?;
        }
        lines.sort_by(|a, b| self.compare_lines(a, b));
        Ok(lines)
    }

    /// The number of totals of a group.
    fn sums(&self) -> usize {
        let count = |kind: Option<ViewTotal>| match kind {
            Some(ViewTotal::AveragePerDocument) => 2,
            Some(_) => 1,
            None => 0,
        };
        self.columns.iter().map(|c| count(c.total)).sum()
    }

    fn add_responses(&mut self, parents: &[Parent]) {
        let places = self.documents.iter().enumerate();
        let places: HashMap<usize, usize> = places.map(|(i, d)| (d.at, i)).collect();
        for (i, document) in self.documents.iter().enumerate() {
            if let Parent::Known(parent) = parents[document.at] {
                if let Some(parent) = places.get(&parent) {
                    self.responses.entry(*parent).or_default().push(i);
                }
            }
        }
        let mut responses = std::mem::take(&mut self.responses);
        responses
            .values_mut()
            .for_each(|list| self.sort_responses(list));
        self.responses = responses;
    }

    /// Responses are sorted by the columns after the last one with categories,
    /// and by the first value where a column shows separate values. All sortings
    /// of the view share the order of the first one.
    fn sort_responses(&self, list: &mut Vec<usize>) {
        let columns = self
            .sorted
            .rsplit(|s| s.category)
            .next()
            .unwrap_or_default();
        let key = |i: usize| -> Vec<Part> {
            let part = |s: &Sorted| {
                let value = self.documents[i].values[s.column].as_ref();
                Part::Keys(match s.separate {
                    true => levels(&elements(value, s.collation).swap_remove(0).2, s.collation),
                    false => vec![Key::new(value, s.collation)],
                })
            };
            columns.iter().map(part).collect()
        };
        list.sort_by_cached_key(|i| self.documents[*i].note_id);
        let mut keyed: Vec<_> = list.iter().map(|i| (key(*i), *i)).collect();
        keyed.sort_by(|(a, _), (b, _)| {
            let parts = a.iter().zip(b).zip(columns);
            let order = parts.map(|((a, b), s)| compare(a, b, s.descending));
            order.fold(Ordering::Equal, Ordering::then)
        });
        *list = keyed.into_iter().map(|(_, i)| i).collect();
    }

    /// The places of a document that is not a response: one for each
    /// combination of its separate values.
    fn lines(&self, document: usize, lines: &mut Vec<Line>) -> Result<()> {
        let values = &self.documents[document].values;
        let is_list = |s: &Sorted| values[s.column].as_ref().is_some_and(|v| v.len() > 1);
        // The columns up to the last one with categories have the same values in
        // all rows: one element, or the whole list if the last list is one of
        // categories.
        let last_category = self.sorted.iter().rposition(|s| s.category);
        let upper = &self.sorted[..last_category.map_or(0, |last| last + 1)];
        let same = upper.iter().filter(|s| s.separate).count();
        let last_list = self.sorted.iter().rfind(|s| s.separate && is_list(s));
        let single = last_list.is_some_and(|s| !s.category);
        let paired = self.sorted.iter().any(|s| s.paired);
        let mut own = vec![Line::new(document)];
        for s in self.sorted {
            let value = values[s.column].as_ref();
            if !s.separate {
                let key = Part::Keys(vec![Key::new(value, s.collation)]);
                own.iter_mut().for_each(|line| line.parts.push(key.clone()));
                continue;
            }
            let part = |value: &Option<Value>| match s.category {
                true => Part::Category(levels(value, s.collation)),
                false => Part::Keys(levels(value, s.collation)),
            };
            let mut list = elements(value, s.collation);
            if !paired {
                // Repeated values make no difference.
                let mut seen = HashSet::new();
                list.retain(|(_, key, _)| seen.insert(key.clone()));
            }
            if lines.len() + own.len() * list.len() > MAX_ROWS {
                return Err(unsupported(format!("it has more than {MAX_ROWS} rows")));
            }
            // Of equal elements, the last one names the category.
            let all = value.map_or(Vec::new(), |v| v.clone().elements());
            let spelling = |key: &Key, value: &Option<Value>| {
                let mut same = all.iter().rev();
                let same = same.find(|v| Key::new(Some(v), s.collation) == *key);
                same.cloned().or_else(|| value.clone())
            };
            let pairs = s.paired && is_list(s);
            let nested = |(.., value): &Element| levels(value, s.collation).len() > 1;
            if s.flat && own[0].own.len() < same && list.iter().any(nested) {
                let detail = "it has categories below a column with subcategories without rows";
                return Err(unsupported(detail));
            }
            if s.before_constant && list.iter().any(nested) {
                let detail = "it has subcategories followed by a constant category";
                return Err(unsupported(detail));
            }
            if pairs && s.category {
                return Err(unsupported("it has categories that are paired with a list"));
            }
            let nothing = (0, Key::new(None, s.collation), None);
            let extended = own.iter().flat_map(|line| {
                let list = match pairs {
                    true => std::slice::from_ref(list.get(line.place).unwrap_or(&nothing)),
                    false => &list[..],
                };
                list.iter().map(|(place, key, value)| {
                    let mut line = line.clone();
                    if is_list(s) && !pairs {
                        line.place = *place;
                    }
                    line.parts.push(part(value));
                    if s.category {
                        line.titles.push(categories(spelling(key, value)));
                    }
                    line.own.push((s.column, value.clone()));
                    line
                })
            });
            own = extended.collect();
        }
        if paired {
            let mut seen = HashSet::new();
            own.retain(|line| seen.insert(line.parts.clone()));
        }
        let shared = own.iter().min_by(|a, b| self.compare_lines(a, b));
        let shared = shared.map_or(Vec::new(), |line| line.own[..same].to_vec());
        for line in &mut own {
            line.shown.extend_from_slice(&line.own[same..]);
            if single {
                line.shown.extend_from_slice(&shared);
            }
        }
        lines.extend(own);
        Ok(())
    }

    /// Leaves only the document with the lowest note ID for each key.
    fn keep_unique(&self, main: &mut Vec<usize>) -> Result<()> {
        if !self.responses.is_empty() {
            return Err(unsupported(UNIQUE_RESPONSES));
        }
        main.sort_by_key(|i| self.documents[*i].note_id);
        let mut keys = HashSet::new();
        let mut unique = Vec::new();
        let mut lines = Vec::new();
        for &i in main.iter() {
            lines.clear();
            self.lines(i, &mut lines)?;
            let [line] = &mut lines[..] else {
                let detail = "it has unique keys and documents with several of them";
                return Err(unsupported(detail));
            };
            if keys.insert(std::mem::take(&mut line.parts)) {
                unique.push(i);
            }
        }
        *main = unique;
        Ok(())
    }

    fn compare_lines(&self, a: &Line, b: &Line) -> Ordering {
        let parts = a.parts.iter().zip(&b.parts).zip(self.sorted);
        let order = parts.map(|((a, b), s)| compare(a, b, s.descending));
        let note_id = |line: &Line| self.documents[line.document].note_id;
        order
            .fold(Ordering::Equal, Ordering::then)
            .then_with(|| note_id(a).cmp(&note_id(b)))
    }

    /// Creates all rows. `main` are the documents that are not responses.
    fn build(&mut self, main: &[usize]) -> Result<()> {
        let lines = self.sorted_lines(main)?;
        let groups = self.groups(&lines);
        let all = totals(&groups[0]);
        // Groups that are still to be shown, with the place of their parent.
        let mut open: Vec<(usize, usize, Vec<u32>)> = Vec::new();
        let add = |open: &mut Vec<_>, parent: usize, position: &[u32]| {
            let below = below(position, &groups[parent].below);
            open.extend(below.map(|(group, position)| (group, parent, position)));
        };
        add(&mut open, 0, &[]);
        while let Some((at, parent, position)) = open.pop() {
            let group = &groups[at];
            if position.len() > MAX_LEVELS {
                return Err(too_deep());
            }
            if let Some(line) = group.line {
                self.document_rows(&lines[line], position)?;
                continue;
            }
            let mut values = vec![None; self.columns.len()];
            for (column, value) in &group.values {
                values[*column] = value.as_ref().and_then(stored);
            }
            let own = group.values.last().map_or(0, |(column, _)| *column);
            add_category_codes(self.columns, own, &mut values);
            let totals = [&totals(group), &totals(&groups[parent]), &all];
            self.show_totals(totals, &mut values);
            add(&mut open, at, &position);
            self.push(position, ViewEntry::Category, values)?;
        }
        if self.columns.iter().any(|c| c.total.is_some()) {
            let mut values = vec![None; self.columns.len()];
            self.show_totals([&all; 3], &mut values);
            let position = vec![groups[0].below.len() as u32 + 1];
            self.push(position, ViewEntry::Total, values)?;
        }
        Ok(())
    }

    fn show_totals(&self, totals: [&Totals; 3], values: &mut [Option<ViewValue>]) {
        show_totals(self.columns, totals, values);
        for (column, _) in self.incomplete {
            if self.columns[*column].total.is_some() {
                values[*column] = None;
            }
        }
    }

    fn push(
        &mut self,
        position: Vec<u32>,
        entry: ViewEntry,
        values: Vec<Option<ViewValue>>,
    ) -> Result<()> {
        if self.rows.len() >= MAX_ROWS {
            return Err(unsupported(format!("it has more than {MAX_ROWS} rows")));
        }
        self.rows.push(ViewRow {
            position,
            entry,
            values,
        });
        Ok(())
    }

    /// The row of a document and those of its responses.
    fn document_rows(&mut self, line: &Line, position: Vec<u32>) -> Result<()> {
        let mut open = vec![(line.document, position)];
        while let Some((at, position)) = open.pop() {
            if position.len() > MAX_LEVELS {
                return Err(too_deep());
            }
            let document = &self.documents[at];
            let mut values = document.values.clone();
            if open.is_empty() && at == line.document {
                for (column, value) in &line.shown {
                    values[*column] = value.clone();
                }
            }
            let shown = values.iter().zip(self.columns);
            let shown = shown.map(|(value, column)| match &column.constant {
                Some(constant) => Some(constant.clone()),
                None => value.as_ref().and_then(stored),
            });
            let mut shown: Vec<Option<ViewValue>> = shown.collect();
            let (note_id, unid) = (document.note_id, document.unid.clone());
            let entry = match document.missing {
                true => {
                    shown.fill(None);
                    ViewEntry::MissingParent { note_id, unid }
                }
                false => ViewEntry::Document { note_id, unid },
            };
            let responses = self.responses.get(&at).map_or(&[][..], |r| r);
            open.extend(below(&position, responses));
            self.push(position, entry, shown)?;
        }
        Ok(())
    }

    /// The documents in their categories. The first group is the whole view.
    fn groups(&self, lines: &[Line]) -> Vec<Group> {
        let sums = self.sums();
        let group = |line| Group {
            line,
            first: None,
            values: Vec::new(),
            below: Vec::new(),
            sums: vec![0.0; sums],
        };
        let mut groups = vec![group(None)];
        // The categories around the current line, from the outside.
        let mut open: Vec<usize> = Vec::new();
        for (at, line) in lines.iter().enumerate() {
            let common = match at {
                0 => 0,
                _ => common_categories(&lines[at - 1], line),
            };
            open.truncate(common);
            let is_same = |(depth, group): (usize, &usize)| {
                let first = groups[*group].first;
                first.map_or(true, |first| {
                    self.is_same_category(&lines[first], line, depth)
                })
            };
            let same = open.iter().enumerate().take_while(|group| is_same(*group));
            open.truncate(same.count());
            let titles = self.titles(line);
            // A category looks as in its first row with a document.
            for values in titles.into_iter().skip(open.len()) {
                let new = groups.len();
                groups.push(group(None));
                groups[new].values = values;
                groups[new].first = Some(at);
                groups[open.last().copied().unwrap_or(0)].below.push(new);
                open.push(new);
            }
            let new = groups.len();
            groups.push(group(Some(at)));
            groups[open.last().copied().unwrap_or(0)].below.push(new);
            let numbers = self.numbers(line);
            for group in open.iter().chain([&0]) {
                let sums = groups[*group].sums.iter_mut().zip(&numbers);
                sums.for_each(|(sum, number)| *sum += number);
            }
        }
        groups
    }

    /// Can the line be in the category at this depth, whose first line is given?
    /// A missing value in front of a category is not the same as an empty text,
    /// unless the category is a constant or the first line has no values at all
    /// up to there.
    fn is_same_category(&self, first: &Line, line: &Line, depth: usize) -> bool {
        let (mut levels, mut other, mut any) = (0, false, false);
        for (s, part) in self.sorted.iter().zip(&first.parts) {
            let value = self.value(first, s.column);
            let varies = self.columns[s.column].constant.is_none();
            any |= value.is_some() && varies;
            if let Part::Category(keys) = part {
                levels += keys.len();
                if levels > depth {
                    return !(other && any && varies);
                }
            } else {
                other |= value.is_none() && self.value(line, s.column).is_some();
            }
        }
        true
    }

    /// What each category around the line shows: its own title, and the sorted
    /// columns in front of it since the last category.
    fn titles(&self, line: &Line) -> Vec<Vec<(usize, Option<Value>)>> {
        let mut all = Vec::new();
        let mut before = Vec::new();
        let mut titles = line.titles.iter();
        for s in self.sorted {
            if !s.category {
                before.push((s.column, self.value(line, s.column).clone()));
                continue;
            }
            for title in titles.next().into_iter().flatten() {
                let mut values = std::mem::take(&mut before);
                values.push((s.column, title.clone()));
                all.push(values);
            }
        }
        all
    }

    /// The value of the column that belongs to this place.
    fn value<'a>(&'a self, line: &'a Line, column: usize) -> &'a Option<Value> {
        let own = line.own.iter().find(|(own, _)| *own == column);
        let all = &self.documents[line.document].values[column];
        own.map_or(all, |(_, value)| value)
    }

    /// What the document adds to the totals.
    fn numbers(&self, line: &Line) -> Vec<f64> {
        let mut numbers = Vec::new();
        for (column, kind) in self.columns.iter().enumerate() {
            let Some(kind) = kind.total else { continue };
            // Only the first value of a list counts.
            let number = match self.value(line, column) {
                Some(Value::Number(list)) => list.first().copied(),
                Some(Value::Text(list)) => {
                    let text = list.first();
                    text.and_then(|t| self.locale.parse_whole_number(t))
                }
                _ => None,
            };
            numbers.push(number.unwrap_or(0.0));
            if kind == ViewTotal::AveragePerDocument {
                numbers.push(f64::from(u8::from(number.is_some())));
            }
        }
        numbers
    }
}

/// The rows below another one with their positions, the last one first.
fn below<'a>(
    position: &'a [u32],
    list: &'a [usize],
) -> impl Iterator<Item = (usize, Vec<u32>)> + 'a {
    let numbered = list.iter().enumerate().rev();
    numbered.map(move |(n, at)| (*at, [position, &[n as u32 + 1]].concat()))
}

fn too_deep() -> Error {
    unsupported(format!("it has more than {MAX_LEVELS} levels"))
}

fn totals(group: &Group) -> Totals {
    Totals {
        children: group.below.len() as f64,
        sums: group.sums.clone(),
    }
}

/// The levels of a category.
fn categories(value: Option<Value>) -> Vec<Option<Value>> {
    match value {
        Some(Value::Text(list)) => {
            let text = list.first().map_or("", |t| t);
            text.split('\\').map(|t| Some(Value::text(t))).collect()
        }
        value => vec![value],
    }
}

fn levels(value: &Option<Value>, collation: Collation) -> Vec<Key> {
    let levels = categories(value.clone());
    let keys = levels.iter().map(|v| Key::new(v.as_ref(), collation));
    keys.collect()
}

/// The number of categories that two neighbouring lines share.
fn common_categories(a: &Line, b: &Line) -> usize {
    let mut common = 0;
    // Counted only if the columns in front are equal, too.
    for (a, b) in a.parts.iter().zip(&b.parts) {
        match (a, b) {
            (Part::Category(a), Part::Category(b)) => {
                let equal = a.iter().zip(b).take_while(|(a, b)| a == b).count();
                common += equal;
                if equal < a.len().max(b.len()) {
                    break;
                }
            }
            (Part::Keys(a), Part::Keys(b)) if a == b => {}
            _ => break,
        }
    }
    common
}

/// A text as Notes stores it, with a zero byte between two lines.
fn stored_text(text: &str) -> Vec<u8> {
    let lines: Vec<Vec<u8>> = text.split('\n').map(encode_lmbcs).collect();
    lines.join(&0)
}

/// The value as Notes stores it in the index.
pub(crate) fn stored(value: &Value) -> Option<ViewValue> {
    let is_list = !matches!(value, Value::Text(t) if t.len() == 1)
        && !matches!(value, Value::Number(n) if n.len() == 1)
        && !matches!(value, Value::Time(t) if matches!(t[..], [TimeEntry::One(_)]));
    stored_as(value, is_list)
}

/// The same, where even a single value can be a list, such as one that was
/// taken from a list.
fn stored_as(value: &Value, is_list: bool) -> Option<ViewValue> {
    let list = |kind: u16, count: usize, ranges: usize, data: Vec<u8>| {
        let count = u16::try_from(count).ok()?.to_le_bytes();
        let ranges = u16::try_from(ranges).ok()?.to_le_bytes();
        Some([&kind.to_le_bytes()[..], &count, &ranges, &data].concat())
    };
    let time = |t: &Timedate| [t.inner_0.to_le_bytes(), t.inner_1.to_le_bytes()].concat();
    Some(ViewValue(match value {
        Value::Text(texts) => match &texts[..] {
            [text] if !is_list => [&[0x00, 0x05][..], &stored_text(text)].concat(),
            texts => {
                let texts: Vec<_> = texts.iter().map(|t| stored_text(t)).collect();
                let count = u16::try_from(texts.len()).ok()?;
                let mut data = [&[0x01, 0x05][..], &count.to_le_bytes()].concat();
                for text in &texts {
                    data.extend(u16::try_from(text.len()).ok()?.to_le_bytes());
                }
                data.extend(texts.concat());
                data
            }
        },
        Value::Number(numbers) => {
            let data: Vec<_> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
            match numbers.len() {
                1 if !is_list => [&[0x00, 0x03][..], &data].concat(),
                count => list(0x0301, count, 0, data)?,
            }
        }
        Value::Time(times) => match &times[..] {
            [TimeEntry::One(one)] if !is_list => [&[0x00, 0x04][..], &time(one)].concat(),
            times => {
                // Notes stores single times before the ranges.
                let (mut single, mut ranges) = (Vec::new(), Vec::new());
                for entry in times {
                    match entry {
                        TimeEntry::One(one) => single.extend(time(one)),
                        TimeEntry::Range(from, to) => {
                            ranges.extend([time(from), time(to)].concat());
                        }
                    }
                }
                let counts = (single.len() / 8, ranges.len() / 16);
                list(0x0401, counts.0, counts.1, [single, ranges].concat())?
            }
        },
        Value::Error(error) => {
            let number = error.0.to_le_bytes();
            vec![0x00, 0x01, number[0], number[1]]
        }
        Value::Unavailable | Value::Nothing => vec![0x00, 0x02],
        Value::Other(FieldKind::NoteRefList, id) => [&[0x04, 0x00][..], id].concat(),
        Value::Other(FieldKind::RichText, data) => [&[0x01, 0x00][..], data].concat(),
        Value::Other(..) => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FormulaError;

    const TEXT_ORDER: u8 = CASE_SENSITIVE | ACCENT_SENSITIVE;

    fn column(name: &str, total: Option<ViewTotal>) -> ViewColumn {
        ViewColumn::new(name, total)
    }

    /// `$Collation` with entries of type, flags and column name.
    fn collation(entries: &[(u8, u8, &str)]) -> Vec<u8> {
        let mut bytes = vec![0, 0, entries.len() as u8, 0, 0, COLLATION_SIGNATURE];
        let mut names: Vec<u8> = Vec::new();
        for (kind, flags, name) in entries {
            bytes.extend([*flags, DESCRIPTOR_SIGNATURE, *kind]);
            bytes.extend((names.len() as u16).to_le_bytes());
            bytes.extend((name.len() as u16).to_le_bytes());
            names.extend(name.as_bytes());
        }
        bytes.extend(names);
        bytes
    }

    fn texts(list: &[&str]) -> Value {
        Value::Text(list.iter().map(|t| t.to_string()).collect())
    }

    fn time(text: &str) -> Value {
        Value::time(Timedate::from_iso8601(text).unwrap())
    }

    #[test]
    fn places_of_rows_are_codes() {
        let code = |code, arguments: &[Value]| placeholder(code, arguments).unwrap();
        assert_eq!(code("A", &[]), Value::text("\u{7f}A0\u{a0}"));
        let arguments = [texts(&["none"]), texts(&["ö"])];
        assert_eq!(
            code("D", &arguments),
            Value::text("\u{7f}D2;4=none;1=ö\u{a0}")
        );
        assert_eq!(placeholder("A", &[Value::number(1.0)]), None);
    }

    /// The rows of a view, as position, note ID and values. The documents get
    /// the note IDs 1, 2, …; `parents` counts from 0.
    fn rows(
        columns: &[ViewColumn],
        sorting: &[(u8, u8, &str)],
        documents: Vec<Vec<Value>>,
        parents: &[Parent],
    ) -> Vec<String> {
        let documents = documents.into_iter();
        let documents = documents.map(|v| v.into_iter().map(Some).collect());
        rows_of(columns, &collation(sorting), documents.collect(), parents).unwrap()
    }

    fn rows_of(
        columns: &[ViewColumn],
        collation: &[u8],
        documents: Vec<Vec<Option<Value>>>,
        parents: &[Parent],
    ) -> Result<Vec<String>> {
        let sorting = sorting_of(collation, columns, false)?;
        let documents: Vec<Document> = documents
            .into_iter()
            .enumerate()
            .map(|(at, values)| Document {
                at,
                missing: false,
                note_id: at as u32 + 1,
                unid: String::new(),
                values,
            })
            .collect();
        let mut builder = Builder {
            columns,
            sorted: &sorting.columns,
            incomplete: &[],
            locale: &Locale::german(),
            documents: &documents,
            responses: HashMap::new(),
            rows: Vec::new(),
        };
        let mut main: Vec<usize> = (0..documents.len()).collect();
        if !parents.is_empty() {
            main.retain(|i| parents[*i] == Parent::None);
            builder.add_responses(parents);
        }
        if sorting.unique {
            builder.keep_unique(&mut main)?;
        }
        builder.build(&main)?;
        let line = |row: &ViewRow| {
            let position: Vec<_> = row.position.iter().map(u32::to_string).collect();
            let entry = match row.entry {
                ViewEntry::Document { note_id, .. } => note_id.to_string(),
                ViewEntry::Category => "category".into(),
                ViewEntry::MissingParent { .. } => "missing".into(),
                ViewEntry::Total => "total".into(),
            };
            let value = |value: &Option<ViewValue>| match value {
                None => "-".to_string(),
                Some(value) if value.is_error() => "error".into(),
                Some(value) => value.item().render(FieldKind::Unknown),
            };
            let values: Vec<_> = row.values.iter().map(value).collect();
            format!("{} {entry} {}", position.join("."), values.join("|"))
        };
        Ok(builder.rows.iter().map(line).collect())
    }

    /// The note IDs in the order of a view with one sorted column.
    fn order(kind: u8, flags: u8, values: Vec<Value>) -> Vec<u32> {
        let columns = [column("A", None)];
        let documents = values.into_iter().map(|v| vec![v]).collect();
        let rows = rows(&columns, &[(kind, flags, "A")], documents, &[]);
        let ids = rows
            .iter()
            .filter_map(|r| r.split(' ').nth(1)?.parse().ok());
        ids.collect()
    }

    #[test]
    fn values_are_sorted_by_type_and_content() {
        let values = || {
            vec![
                Value::text(""),
                Value::text("b"),
                Value::text("B"),
                Value::text("a"),
                time("10:00"),
                time("2024-01-05"),
                time("2024-01-05T12:00:00Z"),
                time("2024-01-05T00:30:00+01:00"),
                Value::number(-5.0),
                Value::Number(vec![2.0, 1.0]),
                Value::number(2.0),
                Value::Error(FormulaError::NUMBER_EXPECTED),
                Value::text("b"),
                Value::universal_id("0123456789ABCDEF0123456789ABCDEF").unwrap(),
            ]
        };
        // The day starts in UTC, and is itself after all of its times.
        let ascending = [14, 12, 9, 11, 10, 8, 7, 6, 5, 4, 2, 13, 3, 1];
        assert_eq!(order(KEY, TEXT_ORDER, values()), ascending);
        // Equal values stay in the order of their note IDs.
        let descending = [1, 3, 2, 13, 4, 5, 6, 7, 8, 10, 11, 9, 12, 14];
        assert_eq!(order(KEY, TEXT_ORDER | DESCENDING, values()), descending);
        let ignored = [14, 12, 9, 11, 10, 8, 7, 6, 5, 4, 2, 3, 13, 1];
        assert_eq!(order(KEY, 0, values()), ignored);
    }

    #[test]
    fn categories_have_levels_and_totals() {
        let columns = [
            column("Cat", None),
            column("N", Some(ViewTotal::Sum)),
            column("P", Some(ViewTotal::AveragePerDocument)),
        ];
        let document = |cat: Value, n: Value| vec![cat, n.clone(), n];
        let documents = vec![
            document(Value::text("b\\x"), Value::number(1.0)),
            document(Value::text("b"), Value::text("2,5")),
            document(texts(&["b", "a", "b"]), Value::text("7 pieces")),
            document(Value::text("B"), Value::Number(vec![4.0, 9.0])),
        ];
        assert_eq!(
            rows(&columns, &[(CATEGORY, 0, "Cat")], documents, &[]),
            [
                "1 category a|0|0",
                "1.1 3 b; a; b|7 pieces|7 pieces",
                "2 category b|7.5|2.5",
                "2.1 2 b|2,5|2,5",
                "2.2 3 b; a; b|7 pieces|7 pieces",
                "2.3 4 B|4; 9|4; 9",
                "2.4 category x|1|1",
                "2.4.1 1 b\\x|1|1",
                "3 total -|7.5|2.5",
            ]
        );
    }

    #[test]
    fn a_category_is_written_as_in_its_first_row() {
        let columns = ["Cat", "S"].map(|name| column(name, None));
        let documents = vec![
            vec![texts(&["ABC\\x"]), Value::text("1")],
            vec![texts(&["Abc"]), Value::text("3")],
            vec![texts(&["aBC", "abc"]), Value::text("2")],
        ];
        let sorting = [(CATEGORY, 0, "Cat"), (KEY, 0, "S")];
        assert_eq!(
            rows(&columns, &sorting, documents, &[]),
            [
                "1 category abc|-",
                "1.1 3 aBC; abc|2",
                "1.2 2 Abc|3",
                "1.3 category x|-",
                "1.3.1 1 ABC\\x|1",
            ]
        );
    }

    #[test]
    fn separate_values_have_their_own_rows() {
        let columns = ["Cat", "L", "S"].map(|name| column(name, None));
        let documents = || {
            vec![
                vec![texts(&["y", "x"]), texts(&["b", "a"]), Value::text("one")],
                vec![texts(&["y", "x"]), Value::text("a"), Value::text("two")],
            ]
        };
        let sorting = [
            (CATEGORY, TEXT_ORDER, "Cat"),
            (KEY, TEXT_ORDER | PERMUTED, "L"),
        ];
        assert_eq!(
            rows(&columns, &sorting, documents(), &[]),
            [
                "1 category x|-|-",
                "1.1 1 x|a|one",
                "1.2 2 y; x|a|two",
                "1.3 1 x|b|one",
                "2 category y|-|-",
                "2.1 1 x|a|one",
                "2.2 2 y; x|a|two",
                "2.3 1 x|b|one",
            ]
        );
        let flat = [(CATEGORY, TEXT_ORDER | FLAT_CATEGORY, "Cat")];
        assert_eq!(
            rows(&columns, &flat, documents(), &[]),
            [
                "1 1 x|b; a|one",
                "2 2 x|a|two",
                "3 1 y|b; a|one",
                "4 2 y|a|two"
            ]
        );
    }

    #[test]
    fn responses_are_below_their_parents() {
        let columns = [
            column("Cat", None),
            column("S", None),
            column("N", Some(ViewTotal::Sum)),
        ];
        let document = |cat: Value, s: &str| vec![cat, Value::text(s), Value::number(1.0)];
        let documents = vec![
            document(texts(&["x", "y"]), "main"),
            document(Value::text("a"), "b"),
            document(Value::text("z"), "a"),
            document(Value::text("x"), "deep"),
            document(Value::text("x"), "without parent"),
            document(Value::text("x"), "circle"),
        ];
        let known = Parent::Known;
        let parents = [
            Parent::None,
            known(0),
            known(0),
            known(1),
            Parent::Missing,
            known(5),
        ];
        let sorting = [(CATEGORY, 0, "Cat"), (KEY, 0, "S")];
        // The category of a response does not matter, and totals leave it out.
        assert_eq!(
            rows(&columns, &sorting, documents, &parents),
            [
                "1 category x|-|1",
                "1.1 1 x; y|main|1",
                "1.1.1 3 z|a|1",
                "1.1.2 2 a|b|1",
                "1.1.2.1 4 x|deep|1",
                "2 category y|-|1",
                "2.1 1 x; y|main|1",
                "2.1.1 3 z|a|1",
                "2.1.2 2 a|b|1",
                "2.1.2.1 4 x|deep|1",
                "3 total -|-|2",
            ]
        );
    }

    #[test]
    fn lists_are_combined_in_pairs() {
        let columns = ["A", "B", "N"].map(|name| column(name, None));
        let document = |a: Value, b: Value| vec![a, b, Value::Number(vec![2.0, 1.0])];
        let documents = || {
            vec![
                document(texts(&["b", "a", "c"]), texts(&["x", "y"])),
                document(texts(&["d", "e"]), Value::text("z")),
                document(texts(&["f", "f"]), texts(&["g", "g"])),
            ]
        };
        let pairs = [(KEY, PERMUTED, "A"), (KEY, PERMUTED | PAIRED, "B")];
        // The third value of A has no partner, a single value is there for all.
        assert_eq!(
            rows(&columns, &pairs, documents(), &[]),
            [
                "1 1 a|y|2; 1",
                "2 1 b|x|2; 1",
                "3 1 c|-|2; 1",
                "4 2 d|z|2; 1",
                "5 2 e|z|2; 1",
                "6 3 f|g|2; 1",
            ]
        );
        // Without a list before them, only the first values are there.
        let alone = [(KEY, PERMUTED | PAIRED, "A"), (KEY, PERMUTED, "N")];
        let only_first = rows(&columns, &alone, documents(), &[]);
        assert_eq!(only_first[..2], ["1 1 b|x; y|1", "2 1 b|x; y|2"]);
        let categories = [(KEY, PERMUTED, "A"), (CATEGORY, PAIRED, "B")];
        let documents = documents().into_iter();
        let documents = documents.map(|v| v.into_iter().map(Some).collect());
        assert!(rows_of(&columns, &collation(&categories), documents.collect(), &[]).is_err());
    }

    #[test]
    fn columns_up_to_the_last_category_look_the_same_in_all_rows() {
        let columns = ["A", "Cat", "B"].map(|name| column(name, None));
        let sorting = [
            (KEY, PERMUTED, "A"),
            (CATEGORY, 0, "Cat"),
            (KEY, PERMUTED, "B"),
        ];
        let documents = |b: Value| vec![vec![texts(&["n", "m"]), texts(&["x", "w"]), b]];
        let last = |list: Vec<String>| list.last().unwrap().clone();
        // The last list is the one of the categories.
        let whole = rows(&columns, &sorting, documents(Value::text("b")), &[]);
        assert_eq!(whole[..2], ["1 category m|w|-", "1.1 1 n; m|x; w|b"]);
        assert_eq!(last(whole), "4.1 1 n; m|x; w|b");
        let single = rows(&columns, &sorting, documents(texts(&["b", "c"])), &[]);
        assert_eq!(last(single), "4.2 1 m|w|c");
    }

    #[test]
    fn a_missing_value_before_a_category_is_not_an_empty_text() {
        let columns = ["A", "Cat"].map(|name| column(name, None));
        let missing = |cat: &str| vec![None, Some(Value::text(cat))];
        let empty = |cat: &str| vec![Some(Value::text("")), Some(Value::text(cat))];
        let documents = vec![
            missing("x"),
            empty("x"),
            missing("x"),
            empty("y"),
            missing("y"),
        ];
        let sorting = collation(&[(KEY, 0, "A"), (CATEGORY, 0, "Cat")]);
        assert_eq!(
            rows_of(&columns, &sorting, documents, &[]).unwrap(),
            [
                "1 category -|x",
                "1.1 1 -|x",
                "2 category |x",
                "2.1 2 |x",
                "2.2 3 -|x",
                "3 category |y",
                "3.1 4 |y",
                "3.2 5 -|y",
            ]
        );
    }

    #[test]
    fn unique_keys_leave_the_first_document() {
        let columns = ["A", "N"].map(|name| column(name, None));
        let document = |a: Value, n: f64| vec![Some(a), Some(Value::number(n))];
        let documents = || {
            let texts = ["b", "a", "B", "a", ""].map(Value::text);
            texts.into_iter().zip([1.0, 2.0, 3.0, 4.0, 5.0])
        };
        let documents = || documents().map(|(a, n)| document(a, n)).collect::<Vec<_>>();
        let mut sorting = collation(&[(KEY, 0, "A")]);
        sorting[4] = UNIQUE;
        assert_eq!(
            rows_of(&columns, &sorting, documents(), &[]).unwrap(),
            ["1 2 a|2", "2 1 b|1", "3 5 |5"]
        );
        // Which responses Notes leaves out depends on the history of the index.
        let mut parents = vec![Parent::None; 5];
        assert!(rows_of(&columns, &sorting, documents(), &parents).is_ok());
        parents[4] = Parent::Known(0);
        assert!(rows_of(&columns, &sorting, documents(), &parents).is_err());
        let mut separate = collation(&[(KEY, PERMUTED, "A")]);
        separate[4] = UNIQUE;
        let list = vec![document(texts(&["a", "b"]), 1.0)];
        assert!(rows_of(&columns, &separate, list, &[]).is_err());
    }

    #[test]
    fn responses_are_added_to_selected_documents() {
        let known = Parent::Known;
        // 0 - 1 - 2 - 3, 4 - 5, and two documents that respond to each other.
        let parents = [
            Parent::None,
            known(0),
            known(1),
            known(2),
            Parent::Missing,
            known(4),
            known(7),
            known(6),
        ];
        let added = |selected: &[usize], descendants| {
            let selected: Vec<bool> = (0..8).map(|i| selected.contains(&i)).collect();
            let mut added = responses_of(&selected, &parents, descendants);
            added.sort_unstable();
            added
        };
        assert_eq!(added(&[0], false), [1]);
        assert_eq!(added(&[0], true), [1, 2, 3]);
        assert_eq!(added(&[0, 2, 4], false), [1, 3, 5]);
        assert_eq!(added(&[6], true), [7]);
        assert_eq!(added(&[], true), [0; 0]);
    }

    #[test]
    fn unknown_sortings_are_refused() {
        let columns = [column("A", None)];
        let refused = |entries: &[(u8, u8, &str)]| {
            let result = sorting_of(&collation(entries), &columns, false);
            matches!(result, Err(Error::Unsupported { .. }))
        };
        assert!(refused(&[(KEY, 0, "B")]));
        assert!(refused(&[(6, 0, "A")]));
        assert!(!refused(&[(KEY, 0x02, "A")]));
        assert!(!refused(&[(BY_NOTE_ID, 0, "")]));
        let sorting = collation(&[(KEY, 0, "A")]);
        assert!(sorting_of(&sorting[..sorting.len() - 1], &columns, false).is_err());
    }

    #[test]
    fn too_many_rows_are_refused() {
        let columns = ["A", "B", "C", "D"].map(|name| column(name, None));
        let list = || Value::Number((0..100).map(f64::from).collect());
        let values = vec![Some(list()), Some(list()), Some(list()), Some(list())];
        let sorting = ["A", "B", "C", "D"].map(|name| (KEY, PERMUTED, name));
        let builder = Builder {
            columns: &columns,
            sorted: &sorting_of(&collation(&sorting), &columns, false)
                .unwrap()
                .columns,
            incomplete: &[],
            locale: &Locale::us(),
            documents: &[Document {
                at: 0,
                missing: false,
                note_id: 1,
                unid: String::new(),
                values,
            }],
            responses: HashMap::new(),
            rows: Vec::new(),
        };
        assert!(builder.lines(0, &mut Vec::new()).is_err());
    }
}

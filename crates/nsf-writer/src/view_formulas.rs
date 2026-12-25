//! Change the formulas of views, folders and shared columns: the selection, the
//! columns, and what hides columns.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, Database, DesignKind, DesignSource, Expr, Formula, Locale, NoteItem,
    ResolvedNote, Result, Statement, StatementKind, Timedate, ITEM_SUMMARY,
};

use crate::design::{add_own_items, design_changed};
use crate::edit::{check_version, next_time, put_u16, refuse, store_in, u16_of, Image};
use crate::record::Record;
use crate::reencode_nibble_layer;

const VIEW_FORMAT: &str = "$ViewFormat";
const FORMULA: &str = "$Formula";
/// An empty item of views whose rows change with the time.
const USES_TIME: &str = "$FormulaTV";
const TIME_FUNCTIONS: [&str; 5] = ["Now", "Today", "Yesterday", "Tomorrow", "Accessed"];
/// Notes calculates these when it shows the row. The column then has a code as
/// its constant value.
const ROW_FUNCTIONS: [&str; 9] = [
    "DocNumber",
    "DocChildren",
    "DocDescendants",
    "DocSiblings",
    "DocParentNumber",
    "DocLevel",
    "IsCategory",
    "IsExpandable",
    "WhichFolders",
];

/// Statements of a compiled formula.
const REMARK: u16 = 7;
const END_OF_COLUMNS: u16 = 4;
const NAMES: u16 = 5;

/// Sizes in `$ViewFormat`, and places in the data of a column.
const HEAD: usize = 10;
const COLUMN: usize = 32;
const COLUMN_SIZES: usize = 4;
const COLUMN_FLAGS_2: usize = 18;
const TOTAL: usize = 0xF << 2;
/// Several values in a column get a row each.
const SEPARATE_VALUES: usize = 0x100;
/// More about each column.
const COLUMN_2: usize = 46;
const COLUMN_2_SIGNATURE: usize = 0x4357;
const FLAGS_3: usize = 24;
/// The color of the row, which each person can change. Notes calculates it only
/// when it shows the row.
const OWN_COLOR: usize = 0x200;
const SHARED: usize = 0x2000;
const HIDE_SIZE: usize = 26;
const IMAGE_SIZE: usize = 28;

/// Sizes in `$Collation`, and places in the data of a column.
const SORTING_HEAD: usize = 6;
const SORTING_COLUMN: usize = 7;

/// New formulas for a view, as text. Columns count from 0. What is not given
/// stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewFormulas {
    pub selection: Option<String>,
    pub columns: Vec<(usize, String)>,
    /// Formulas that hide columns. Only columns that have one can get another.
    pub hidden: Vec<(usize, String)>,
}

/// Which formula of the text a part belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Selection,
    Column(usize),
    Hidden(usize),
}

impl ViewFormulas {
    /// Compares the text of a view, as [`nsf_core::DesignSource::text`] returns it,
    /// with an edited one. Returns an error if something else than these formulas
    /// was edited.
    pub fn from_text(present: &str, edited: &str) -> Result<Self> {
        let (old, new) = (parts(present), parts(edited));
        for (i, part) in new.iter().enumerate() {
            if old.get(i).map(|o| (&o.line, o.place)) != Some((&part.line, part.place)) {
                let detail = format!(
                    "line {}: only formulas can be changed, and each of their lines \
                     starts with 4 spaces",
                    part.number
                );
                return Err(refuse("view", detail));
            }
        }
        if old.len() != new.len() {
            return Err(refuse("view", "the end of the text is missing"));
        }
        let mut formulas = Self::default();
        for (old, new) in old.iter().zip(new) {
            // Some editors remove white space at the end of lines.
            let same =
                (old.text.lines().map(str::trim_end)).eq(new.text.lines().map(str::trim_end));
            let Some(place) = new.place.filter(|_| !same) else {
                continue;
            };
            if new.text.is_empty() {
                let detail = format!("line {}: a formula is missing", new.number);
                return Err(refuse("view", detail));
            }
            if new.text.contains('\u{FFFD}') {
                let detail = "the formula has a character that the text cannot show";
                return Err(refuse("view", detail));
            }
            match place {
                Place::Selection => formulas.selection = Some(new.text),
                Place::Column(column) => formulas.columns.push((column, new.text)),
                Place::Hidden(column) => formulas.hidden.push((column, new.text)),
            }
        }
        Ok(formulas)
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A line of the text of a view, and the formula below it.
struct Part {
    number: usize,
    line: String,
    place: Option<Place>,
    text: String,
}

fn parts(text: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut in_columns = false;
    let mut column = 0;
    for (i, line) in text.lines().enumerate() {
        if line.starts_with("---- ") {
            in_columns = line.trim_end() == "---- columns ----";
        }
        let below = parts.last_mut().filter(|p| p.place.is_some());
        if let Some(part) = below.filter(|_| line.trim().is_empty() || line.starts_with("    ")) {
            part.text += line.get(4..).unwrap_or_default();
            part.text.push('\n');
            continue;
        }
        let line = line.trim_end();
        let number = |rest: &str| {
            rest.split_once(':')?
                .0
                .parse::<usize>()
                .ok()?
                .checked_sub(1)
        };
        let place = match line {
            _ if !in_columns => None,
            "selection:" => Some(Place::Selection),
            "  hidden when:" => Some(Place::Hidden(column)),
            _ => line.strip_prefix("column ").and_then(number).map(|n| {
                column = n;
                Place::Column(n)
            }),
        };
        parts.push(Part {
            number: i + 1,
            line: line.to_owned(),
            place,
            text: String::new(),
        });
    }
    for part in &mut parts {
        part.text.truncate(part.text.trim_end().len());
    }
    // Empty lines at the end mean nothing.
    while parts.last().is_some_and(|p| p.line.is_empty()) {
        parts.pop();
    }
    parts
}

/// Give views and folders new formulas, each with its note ID.
///
/// Numbers and dates in the formulas follow `locale`. The columns keep their
/// names, except those that showed a field: with a formula, they get a name such
/// as `$5`, and with another field its name. The sortings by such a column are
/// changed as well. The signature is removed, as it no longer fits. A stored
/// index is then out of date, and Notes builds it anew.
///
/// If a shared column gets other formulas, all views and folders that use it get
/// them as well, as each has a copy. [`views_with_shared_column`] lists them.
///
/// Returns an error, and never a partial result, if one of the formulas cannot
/// be compiled or a view has contents that are not understood. Only ODS 55 can be
/// written.
pub fn replace_view_formulas(
    db: &Database,
    views: &[(u32, ViewFormulas)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "view")?;
    let notes = db.enumerate_notes()?.notes;
    let mut seen = HashSet::new();
    let mut found: Vec<(&ResolvedNote, ViewFormulas, Vec<usize>)> = Vec::new();
    for (id, formulas) in views {
        let note = notes.iter().find(|n| n.rrv_identifier == *id);
        let note = note.filter(|n| !n.in_trash && !n.header.is_likely_deletion_stub());
        let note = note.ok_or_else(|| refuse(FORMULA, format!("no note {id:X}")))?;
        if !seen.insert(id) {
            return Err(refuse(FORMULA, format!("note {id:X} is given twice")));
        }
        if !formulas.is_empty() {
            found.push((note, formulas.clone(), Vec::new()));
        }
    }
    if found.is_empty() {
        return reencode_nibble_layer(db, None);
    }
    let given: Vec<_> = found.iter().map(|f| (f.0, f.1.clone())).collect();
    for (note, formulas) in given {
        let source = db.design_source(note);
        let Some(source) = source.filter(|s| s.kind == DesignKind::SharedColumn) else {
            continue;
        };
        let hides = |note: &ResolvedNote, column: usize| -> Result<String> {
            let design = db.view_design(note)?;
            let formula = design.and_then(|d| d.columns.get(column)?.hide_formula());
            let formula = formula.transpose()?;
            Ok(formula.map_or(String::new(), |f| f.source(locale)))
        };
        for (id, column) in uses_of(db, &notes, &source)? {
            let at = match found.iter().position(|f| f.0.rrv_identifier == id) {
                Some(at) => at,
                None => {
                    let view = notes.iter().find(|n| n.rrv_identifier == id && !n.in_trash);
                    let view = view.ok_or_else(|| refuse(FORMULA, format!("no note {id:X}")))?;
                    found.push((view, ViewFormulas::default(), Vec::new()));
                    found.len() - 1
                }
            };
            // A view can hide the column in its own way.
            let hidden = match hides(note, 0)? == hides(found[at].0, column)? {
                true => &formulas.hidden[..],
                false => &[],
            };
            let new = &mut found[at];
            let texts = formulas
                .columns
                .iter()
                .map(|(_, text)| (column, text.clone()));
            new.1.columns.extend(texts);
            let texts = hidden.iter().map(|(_, text)| (column, text.clone()));
            new.1.hidden.extend(texts);
            new.2.push(column);
        }
    }
    found.retain(|f| !f.1.is_empty());

    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (note, formulas, shared)) in found.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        replace(db, &mut image, note, formulas, shared, locale, changed)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// The views and folders that use a shared column, with the numbers of these
/// columns, from 0. Returns nothing if the note is no shared column.
pub fn views_with_shared_column(db: &Database, note_id: u32) -> Result<Vec<(u32, usize)>> {
    let notes = db.enumerate_notes()?.notes;
    let note = (notes.iter()).find(|n| n.rrv_identifier == note_id && !n.in_trash);
    let source = note.and_then(|n| db.design_source(n));
    match source.filter(|s| s.kind == DesignKind::SharedColumn) {
        Some(source) => uses_of(db, &notes, &source),
        None => Ok(Vec::new()),
    }
}

fn uses_of(
    db: &Database,
    notes: &[ResolvedNote],
    column: &DesignSource,
) -> Result<Vec<(u32, usize)>> {
    let is_name = |name: &String| *name == column.title || column.aliases.contains(name);
    let mut uses = Vec::new();
    for note in notes {
        let is_view = (db.design_source(note))
            .is_some_and(|s| matches!(s.kind, DesignKind::View | DesignKind::Folder));
        if !is_view || note.in_trash || note.header.is_likely_deletion_stub() {
            continue;
        }
        let columns = db.view_design(note)?.map_or(Vec::new(), |d| d.columns);
        let columns = columns.iter().enumerate();
        let shared = columns.filter(|(_, c)| c.shared.as_ref().is_some_and(is_name));
        uses.extend(shared.map(|(i, _)| (note.rrv_identifier, i)));
    }
    Ok(uses)
}

/// `shared` are the columns that change because a shared column does.
fn replace(
    db: &Database,
    image: &mut Image<'_>,
    note: &ResolvedNote,
    formulas: &ViewFormulas,
    shared: &[usize],
    locale: &Locale,
    changed: Timedate,
) -> Result<()> {
    let source = db.design_source(note);
    let kinds = [
        DesignKind::View,
        DesignKind::Folder,
        DesignKind::SharedColumn,
    ];
    let source = source.filter(|s| kinds.contains(&s.kind));
    let source = source.ok_or_else(|| {
        let detail = format!("note {:X} is no view or folder", note.rrv_identifier);
        refuse(FORMULA, detail)
    })?;
    let title = &source.title[..];
    let fail = |detail: String| refuse(title, detail);
    let unknown = |what: &str| refuse(title, format!("{what} has an unknown layout"));

    let names = db.bucket_descriptor_block()?;
    let items = db.note_items(note);
    let name = |i: &NoteItem<'_>| names.as_ref()?.name(i.name_id);
    // The names of the items can be in capitals, as Notes 14 writes some.
    let item = |wanted: &str| {
        let mut items = items.iter();
        items.find(|i| name(i).is_some_and(|n| n.eq_ignore_ascii_case(wanted)))
    };
    let (Some(format_item), Some(formula_item)) = (item(VIEW_FORMAT), item(FORMULA)) else {
        return Err(unknown("the view"));
    };
    let mut format = Format::read(format_item.data()).ok_or_else(|| unknown(VIEW_FORMAT))?;
    let old = Combined::read(formula_item.data()).ok_or_else(|| unknown(FORMULA))?;
    let added = old.added(&format).ok_or_else(|| {
        fail("the formulas of the columns do not fit those of the selection".into())
    })?;

    let parse = |place: &str, text: &str| {
        Formula::parse(text, locale).map_err(|e| fail(format!("{place}: {e}")))
    };
    let compiled =
        |place: &str, result: Result<Vec<u8>>| result.map_err(|e| fail(format!("{place}: {e}")));
    let mut selection = old.selection.clone();
    if let Some(text) = &formulas.selection {
        if source.kind != DesignKind::View {
            return Err(fail("a folder or shared column has no selection".into()));
        }
        let formula = parse("selection", text)?;
        selection = compiled("selection", formula.compile(locale, changed))?[2..].to_vec();
    }
    let mut renamed = Vec::new();
    let mut given = HashSet::new();
    for (index, text) in &formulas.columns {
        let place = format!("column {}", index + 1);
        let formula = parse(&place, text)?;
        if let Some(function) = ROW_FUNCTIONS.iter().find(|f| formula.calls(f)) {
            return Err(fail(format!("{place}: @{function} is not supported")));
        }
        let new_name = format.new_name();
        if *index >= format.columns.len() {
            return Err(fail(format!("there is no {place}")));
        }
        let flags = format.flags_3(*index).ok_or_else(|| unknown(VIEW_FORMAT))?;
        let is_copy = !shared.contains(index) && flags & SHARED != 0;
        if is_copy || !given.insert(index) {
            let detail = "is a shared column, which has to be changed itself";
            return Err(fail(format!("{place} {detail}")));
        }
        let column = &mut format.columns[*index];
        let old_name = column.name.clone();
        column.constant = constant(&formula)
            .filter(|_| column.can_be_constant())
            .unwrap_or_default();
        let unnamed = old_name.is_empty() && column.constant.is_empty();
        if unnamed || !old_name.is_empty() && column.shows_field() {
            column.name = match field(&formula) {
                // Names of fields do not depend on the case.
                Some(field) if same_name(&old_name, field) => old_name.clone(),
                Some(field) => encode_lmbcs(field),
                None => new_name,
            };
            if !old_name.is_empty() && column.name != old_name {
                renamed.push((old_name, column.name.clone()));
            }
        }
        let item = nsf_core::decode_lmbcs(&column.name);
        column.formula = compiled(&place, formula.compile_column(&item, locale, changed))?;
    }
    for (index, text) in &formulas.hidden {
        let place = format!("column {}, hidden when", index + 1);
        let formula = parse(&place, text)?;
        let formula = compiled(&place, formula.compile(locale, changed))?;
        format
            .hide(*index, &formula)
            .ok_or_else(|| fail(format!("{place}: there is no such formula")))?;
    }

    let mut record = Record::read(db, note, title)?;
    record.take_items(&["$Signature"]);
    record.count_version(changed);
    let sequence = record.sequence_number();
    let combined = old.write(&format, &selection, &added)?;
    let new_format = format.write()?;
    let uses_time = uses_time(&combined, &format)?;
    for item in &items {
        let Some(name) = name(item) else { continue };
        let is = |wanted: &str| name.eq_ignore_ascii_case(wanted);
        if is(VIEW_FORMAT) {
            record.replace_data(name, |_| Some(new_format.clone()))?;
        } else if is(FORMULA) {
            record.replace_data(name, |_| Some(combined.clone()))?;
        } else if is(USES_TIME) && !uses_time {
            record.take_items(&[name]);
        } else if is_sorting(name) {
            for (old, new) in &renamed {
                record.replace_data(name, |data| rename(data, old, new))?;
            }
        }
    }
    for (old, _) in &renamed {
        let sorts = |i: &NoteItem<'_>| {
            name(i).is_some_and(is_sorting)
                && sorting_names(i.data()).is_some_and(|names| names.contains(&&old[..]))
        };
        if format.columns.iter().any(|c| c.name == *old) && items.iter().any(sorts) {
            let detail = format!(
                "another column has the name {} too, and it is not clear by which of them \
                 the view is sorted",
                nsf_core::decode_lmbcs(old)
            );
            return Err(fail(detail));
        }
    }
    if uses_time && item(USES_TIME).is_none() {
        let new = (USES_TIME, TYPE_TEXT, ITEM_SUMMARY, Vec::new());
        add_own_items(image, &mut record, &[new], sequence)?;
    }
    store_in(image, note, record)
}

const TYPE_TEXT: u16 = 0x0500;

/// The field that the formula shows, if it does nothing else.
fn field(formula: &Formula) -> Option<&str> {
    match only_value(formula)? {
        Expr::Variable(name) => Some(name),
        _ => None,
    }
}

fn same_name(stored: &[u8], name: &str) -> bool {
    nsf_core::decode_lmbcs(stored).to_lowercase() == name.to_lowercase()
}

fn only_value(formula: &Formula) -> Option<&Expr> {
    let is_remark = |s: &&Statement| matches!(s.kind, StatementKind::Remark(_));
    let mut statements = formula.statements.iter().filter(|s| !is_remark(s));
    match (&statements.next()?.kind, statements.next()) {
        (StatementKind::Main { value, .. }, None) => Some(value),
        _ => None,
    }
}

/// The value of a column that is the same for all documents, as a list with one
/// element. Notes does not store it in the index.
fn constant(formula: &Formula) -> Option<Vec<u8>> {
    match only_value(formula)? {
        Expr::Text(text) => {
            let text = encode_lmbcs(&text.replace('\n', "\0"));
            let size = u16::try_from(text.len()).ok()?;
            Some([&[1, 5, 1, 0][..], &size.to_le_bytes(), &text].concat())
        }
        Expr::Number(number) => Some([&[1, 3, 1, 0, 0, 0][..], &number.to_le_bytes()].concat()),
        _ => None,
    }
}

/// Do the rows change with the time, although no document changes?
fn uses_time(combined: &[u8], format: &Format) -> Result<bool> {
    let selection = Formula::from_compiled(combined)?;
    let mut found = TIME_FUNCTIONS.iter().any(|f| selection.calls(f));
    for column in &format.columns {
        if column.constant.is_empty() && !column.formula.is_empty() {
            let formula = Formula::from_compiled(&column.formula)?;
            found |= TIME_FUNCTIONS.iter().any(|f| formula.calls(f));
        }
    }
    Ok(found)
}

/// The statements of a compiled formula with their kind, behind the size.
fn statements(formula: &[u8]) -> Option<Vec<(u16, &[u8])>> {
    let mut all = Vec::new();
    let mut rest = formula.get(2..)?;
    if formula.len() != u16_of(formula, 0) {
        return None;
    }
    while !rest.is_empty() {
        let size = rest.get(2..4).map(|s| u16_of(s, 0))?;
        let statement = rest.get(..size.max(4))?;
        all.push((u16_of(rest, 0) as u16, statement));
        rest = &rest[size.max(4)..];
    }
    Some(all)
}

/// The item `$Formula`: the formulas of all columns, the names of what is stored,
/// and the selection.
struct Combined {
    /// Without comments and layout, which Notes often leaves out here.
    columns: Vec<Vec<u8>>,
    names: Vec<Vec<u8>>,
    names_last: bool,
    selection: Vec<u8>,
}

impl Combined {
    fn read(formula: &[u8]) -> Option<Self> {
        let all = statements(formula)?;
        let first = all
            .iter()
            .position(|s| [NAMES, END_OF_COLUMNS].contains(&s.0))?;
        let (columns, rest) = all.split_at(first);
        let (names, names_last) = match rest {
            [(NAMES, names), (END_OF_COLUMNS, _), ..] => (names, false),
            [(END_OF_COLUMNS, _), (NAMES, names), ..] => (names, true),
            _ => return None,
        };
        let count = names.get(6..8).map(|c| u16_of(c, 0))?;
        let sizes = names.get(8..8 + 2 * count)?;
        let mut text = &names[8 + 2 * count..];
        let mut list = Vec::new();
        for size in sizes.chunks(2) {
            let (name, rest) = (text.get(..u16_of(size, 0))?, text.get(u16_of(size, 0)..)?);
            list.push(name.to_vec());
            text = rest;
        }
        Some(Self {
            columns: without_remarks(columns),
            names: list,
            names_last,
            selection: rest[2..].iter().flat_map(|s| s.1).copied().collect(),
        })
    }

    /// The names that Notes has added to those of the columns, such as `$REF`.
    /// `None` if the columns are not those of the view.
    fn added(&self, format: &Format) -> Option<Vec<Vec<u8>>> {
        let names = format.stored_names();
        let same = self.names.starts_with(&names) && self.columns == format.formulas()?;
        same.then(|| self.names[names.len()..].to_vec())
    }

    fn write(&self, format: &Format, selection: &[u8], added: &[Vec<u8>]) -> Result<Vec<u8>> {
        const WHAT: &str = "the formulas of the view";
        let unknown = || refuse(VIEW_FORMAT, "has a damaged formula");
        let mut names = format.stored_names();
        names.extend_from_slice(added);
        let mut list = [5, 0, 0, 0, 0, 0, 0, 0].to_vec();
        put_u16(&mut list, 6, names.len(), WHAT)?;
        for name in &names {
            list.extend((name.len() as u16).to_le_bytes());
        }
        list.extend(names.concat());
        // The first size does not count the byte that fills up the names.
        let size = list.len() - 4;
        put_u16(&mut list, 4, size, WHAT)?;
        list.resize(list.len().next_multiple_of(2), 0);
        let size = list.len();
        put_u16(&mut list, 2, size, WHAT)?;
        let end = [4, 0, 4, 0].to_vec();

        let mut out = vec![0; 2];
        out.extend(format.formulas().ok_or_else(unknown)?.concat());
        let middle = if self.names_last {
            [end, list]
        } else {
            [list, end]
        };
        out.extend(middle.concat());
        out.extend(selection);
        let size = out.len();
        put_u16(&mut out, 0, size, WHAT)?;
        Ok(out)
    }
}

fn without_remarks(statements: &[(u16, &[u8])]) -> Vec<Vec<u8>> {
    let kept = statements.iter().filter(|s| s.0 != REMARK);
    kept.map(|s| s.1.to_vec()).collect()
}

/// A column in `$ViewFormat`.
#[derive(Debug, PartialEq)]
struct Column {
    /// The sizes of the texts in it are set when it is written.
    data: Vec<u8>,
    name: Vec<u8>,
    title: Vec<u8>,
    formula: Vec<u8>,
    constant: Vec<u8>,
}

impl Column {
    /// Does it show the field with its name?
    fn shows_field(&self) -> bool {
        let Ok(formula) = Formula::from_compiled(&self.formula) else {
            return self.formula.is_empty();
        };
        self.formula.is_empty() || field(&formula).is_some_and(|f| same_name(&self.name, f))
    }

    /// Can its value be stored in the design, if it is the same for all documents?
    fn can_be_constant(&self) -> bool {
        u16_of(&self.data, COLUMN_FLAGS_2) & (TOTAL | SEPARATE_VALUES) == 0
    }
}

/// The item `$ViewFormat`.
#[derive(Debug, PartialEq)]
struct Format {
    head: Vec<u8>,
    columns: Vec<Column>,
    /// More about the view and its columns.
    rest: Vec<u8>,
}

impl Format {
    fn read(data: &[u8]) -> Option<Self> {
        let head = data.get(..HEAD)?;
        let count = u16_of(head, 2);
        let mut rest = data.get(HEAD + COLUMN * count..)?;
        let mut columns = Vec::new();
        for column in data[HEAD..].chunks_exact(COLUMN).take(count) {
            let mut text = |i: usize| {
                let size = u16_of(column, COLUMN_SIZES + 2 * i);
                let text = rest.get(..size)?.to_vec();
                rest = &rest[size..];
                Some(text)
            };
            columns.push(Column {
                data: column.to_vec(),
                name: text(0)?,
                title: text(1)?,
                formula: text(2)?,
                constant: text(3)?,
            });
        }
        Some(Self {
            head: head.to_vec(),
            columns,
            rest: rest.to_vec(),
        })
    }

    fn write(&self) -> Result<Vec<u8>> {
        let mut out = self.head.clone();
        let mut texts: Vec<u8> = Vec::new();
        for column in &self.columns {
            let mut data = column.data.clone();
            let all = [
                &column.name,
                &column.title,
                &column.formula,
                &column.constant,
            ];
            for (i, text) in all.into_iter().enumerate() {
                put_u16(
                    &mut data,
                    COLUMN_SIZES + 2 * i,
                    text.len(),
                    "text of a column",
                )?;
                texts.extend(text);
            }
            out.extend(data);
        }
        out.extend(texts);
        out.extend(&self.rest);
        Ok(out)
    }

    /// `None` if the format has no such part, as in views of old versions.
    fn flags_3(&self, column: usize) -> Option<usize> {
        let word = |at: usize| self.rest.get(at..at + 2).map(|s| u16_of(s, 0));
        let at = word(0)? + COLUMN_2 * column;
        word(at)
            .filter(|s| *s == COLUMN_2_SIGNATURE)
            .and_then(|_| word(at + FLAGS_3))
    }

    /// The names of the columns whose values are stored.
    fn stored_names(&self) -> Vec<Vec<u8>> {
        let stored = self.columns.iter().filter(|c| c.constant.is_empty());
        stored.map(|c| c.name.clone()).collect()
    }

    /// The statements that calculate the columns.
    fn formulas(&self) -> Option<Vec<Vec<u8>>> {
        let mut all = Vec::new();
        for (i, column) in self.columns.iter().enumerate() {
            let own_color = self.flags_3(i)? & OWN_COLOR != 0;
            if column.constant.is_empty() && !column.formula.is_empty() && !own_color {
                all.extend(without_remarks(&statements(&column.formula)?));
            }
        }
        Some(all)
    }

    /// The next free name such as `$5`.
    fn new_name(&self) -> Vec<u8> {
        let number = |c: &Column| {
            let digits = std::str::from_utf8(c.name.strip_prefix(b"$")?).ok()?;
            digits.parse::<u32>().ok()
        };
        let last = self.columns.iter().filter_map(number).max().unwrap_or(0);
        format!("${}", last.saturating_add(1)).into_bytes()
    }

    /// Replace the formula that hides a column. `None` if it has none.
    fn hide(&mut self, index: usize, formula: &[u8]) -> Option<()> {
        let count = self.columns.len();
        let size_at = |rest: &[u8], at: usize| rest.get(at..at + 2).map(|s| u16_of(s, 0));
        let columns = size_at(&self.rest, 0)?;
        let table = columns + COLUMN_2 * count;
        let mut at = table + size_at(&self.rest, table)?;
        for i in 0..count.min(index + 1) {
            let column = columns + COLUMN_2 * i;
            let old = size_at(&self.rest, column + HIDE_SIZE)?;
            if i == index {
                self.rest.get(at..at + old).filter(|f| !f.is_empty())?;
                self.rest.splice(at..at + old, formula.iter().copied());
                let size = column + HIDE_SIZE;
                return put_u16(&mut self.rest, size, formula.len(), "formula").ok();
            }
            at += old + size_at(&self.rest, column + IMAGE_SIZE)?;
        }
        None
    }
}

/// Is it the item of a sorting: `$Collation`, `$Collation1` and so on?
fn is_sorting(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let number = name.strip_prefix("$collation");
    number.is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
}

/// The names of the columns by which a view is sorted.
fn sorting_names(data: &[u8]) -> Option<Vec<&[u8]>> {
    let names = SORTING_HEAD + SORTING_COLUMN * u16_of(data.get(..SORTING_HEAD)?, 2);
    let columns = data.get(SORTING_HEAD..names)?.chunks(SORTING_COLUMN);
    let name = |c: &[u8]| {
        let start = names + u16_of(c, 3);
        data.get(start..start + u16_of(c, 5))
    };
    columns.map(name).collect()
}

/// The sorting with another name for a column.
fn rename(data: &[u8], old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    let mut names = sorting_names(data)?;
    if !names.contains(&old) {
        return Some(data.to_vec());
    }
    for name in names.iter_mut().filter(|n| **n == old) {
        *name = new;
    }
    let start = SORTING_HEAD + SORTING_COLUMN * names.len();
    let mut out = data[..start].to_vec();
    for (i, name) in names.into_iter().enumerate() {
        let column = SORTING_HEAD + SORTING_COLUMN * i;
        let at = out.len() - start;
        put_u16(&mut out, column + 3, at, "sorting").ok()?;
        put_u16(&mut out, column + 5, name.len(), "sorting").ok()?;
        out.extend(name);
    }
    if u16_of(data, 0) == data.len() {
        let size = out.len();
        put_u16(&mut out, 0, size, "sorting").ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_database;
    use crate::design::insert_own_note;
    use nsf_core::{NoteClass, ViewDesign};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const TYPE_FORMAT: u16 = 0x0401;
    const TYPE_SORTING: u16 = 0x0402;
    const TYPE_FORMULA: u16 = 0x0600;

    fn formula(text: &str) -> Vec<u8> {
        let formula = Formula::parse(text, &Locale::us()).unwrap();
        formula.compile(&Locale::us(), TIME).unwrap()
    }

    fn column(name: &str, text: &str, flags_2: u8) -> Column {
        let mut data = vec![0; COLUMN];
        data[..2].copy_from_slice(b"VC");
        data[COLUMN_FLAGS_2] = flags_2;
        let parsed = Formula::parse(text, &Locale::us()).unwrap();
        let compiled = || parsed.compile_column(name, &Locale::us(), TIME).unwrap();
        Column {
            data,
            name: name.into(),
            title: b"Title".to_vec(),
            formula: if text == name { Vec::new() } else { compiled() },
            constant: constant(&parsed).unwrap_or_default(),
        }
    }

    /// A view with a field by which it is sorted, a formula with a variable, a
    /// constant, and a sum. The second column is hidden by a formula.
    fn format(flags_3: usize) -> Format {
        let columns = vec![
            column("Status", "Status", 0),
            column("$1", "x := Num; x + 1", 0),
            column("$2", "\"a\"", 0),
            column("Num", "Num", 1 << 2),
        ];
        let hidden = formula("Num = 1");
        let mut rest = vec![0; 50 + COLUMN_2 * columns.len()];
        rest[0] = 50;
        for column in rest[50..].chunks_mut(COLUMN_2) {
            column[..2].copy_from_slice(b"WC");
        }
        put_u16(&mut rest, 50 + FLAGS_3, flags_3, "").unwrap();
        put_u16(&mut rest, 50 + COLUMN_2 + HIDE_SIZE, hidden.len(), "").unwrap();
        // Another part, with nothing but its size.
        rest.extend([2, 0]);
        rest.extend(hidden);
        rest.extend(b"end");
        let mut head = vec![0; HEAD];
        head[0] = 1;
        head[2] = columns.len() as u8;
        Format {
            head,
            columns,
            rest,
        }
    }

    fn combined(format: &Format) -> Vec<u8> {
        let empty = Combined {
            columns: Vec::new(),
            names: Vec::new(),
            names_last: false,
            selection: Vec::new(),
        };
        let selection = formula("SELECT Form = \"T\"");
        let added = [b"$Conflict".to_vec()];
        empty.write(format, &selection[2..], &added).unwrap()
    }

    /// A database with this view, and its note ID.
    fn database(flags: &str, format: &Format) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        add(&raw, "View", flags, format)
    }

    /// Add a view, folder or shared column.
    fn add(raw: &[u8], title: &str, flags: &str, format: &Format) -> (Vec<u8>, u32) {
        let db = Database::open(raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let sorting = b"\x13\0\x01\0\0\x44\0\x66\0\0\0\x06\0Status";
        let items = [
            ("$TITLE", TYPE_TEXT, ITEM_SUMMARY, title.into()),
            ("$Flags", TYPE_TEXT, ITEM_SUMMARY, flags.into()),
            (FORMULA, TYPE_FORMULA, ITEM_SUMMARY, combined(format)),
            (
                VIEW_FORMAT,
                TYPE_FORMAT,
                ITEM_SUMMARY,
                format.write().unwrap(),
            ),
            ("$Collation", TYPE_SORTING, ITEM_SUMMARY, sorting.to_vec()),
            ("$Signature", TYPE_TEXT, ITEM_SUMMARY, b"x".to_vec()),
        ];
        let id = insert_own_note(&mut image, NoteClass::VIEW, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    fn items(raw: &[u8], id: u32) -> (Vec<(String, Vec<u8>)>, ViewDesign) {
        let db = Database::open(raw).unwrap();
        let note = crate::edit::find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note).into_iter();
        let items = items.map(|i| (names.name(i.name_id).unwrap().into(), i.data().to_vec()));
        (items.collect(), db.view_design(&note).unwrap().unwrap())
    }

    fn change(raw: &[u8], id: u32, formulas: ViewFormulas) -> Result<Vec<u8>> {
        let db = Database::open(raw).unwrap();
        replace_view_formulas(&db, &[(id, formulas)], &Locale::us(), TIME)
    }

    fn columns(columns: &[(usize, &str)]) -> ViewFormulas {
        ViewFormulas {
            columns: columns.iter().map(|c| (c.0, c.1.into())).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_view_gets_new_formulas() {
        let (raw, id) = database("", &format(0));
        assert_eq!(change(&raw, id, ViewFormulas::default()).unwrap(), raw);
        let new = ViewFormulas {
            selection: Some("SELECT Form = \"U\" & Date < @Now".into()),
            columns: vec![
                (0, "@UpperCase(Status)".into()),
                (1, "5".into()),
                (2, "x := 1; x + Num".into()),
                (3, "1".into()),
            ],
            hidden: vec![(1, "Num = 1 | Num = 2".into())],
        };
        let changed = change(&raw, id, new).unwrap();
        let (found, design) = items(&changed, id);
        let get = |name: &str| found.iter().find(|i| i.0 == name).map(|i| &i.1[..]);

        // The columns that showed a field have other names now.
        let names: Vec<_> = design.columns.iter().map(|c| &c.name[..]).collect();
        assert_eq!(names, ["$3", "$1", "$2", "$4"]);
        let sorting = b"\x0F\0\x01\0\0\x44\0\x66\0\0\0\x02\0$3";
        assert_eq!(get("$Collation").unwrap(), sorting);
        // A constant is not calculated, except in a column with a total.
        let new = Format::read(get(VIEW_FORMAT).unwrap()).unwrap();
        let constants: Vec<_> = new.columns.iter().map(|c| c.constant.len()).collect();
        assert_eq!(constants, [0, 14, 0, 0]);
        assert!(new.rest.ends_with(b"end"));
        let read = Combined::read(get(FORMULA).unwrap()).unwrap();
        let expected: [&[u8]; 4] = [b"$3", b"$2", b"$4", b"$Conflict"];
        assert_eq!(read.names, expected);
        assert_eq!(Some(read.columns), new.formulas());
        let selection = design.selection.unwrap().unwrap();
        let source = selection.selection_source(&Locale::us());
        assert_eq!(source, "SELECT Form = \"U\" & Date < @Now");
        let hidden = design.columns[1].hide_formula().unwrap().unwrap();
        assert_eq!(hidden.source(&Locale::us()), "Num = 1 | Num = 2");
        assert_eq!(get(USES_TIME), Some(&[][..]));
        assert_eq!(get("$Signature"), None);

        // Without the time, the mark is gone.
        let selection = Some("SELECT @All".into());
        let new = ViewFormulas {
            selection,
            ..Default::default()
        };
        let changed = change(&changed, id, new).unwrap();
        assert!(!items(&changed, id).0.iter().any(|i| i.0 == USES_TIME));
    }

    #[test]
    fn a_column_shows_another_field() {
        let (raw, id) = database("", &format(0));
        let changed = change(&raw, id, columns(&[(0, "Subject"), (3, "NUM")])).unwrap();
        let (found, design) = items(&changed, id);
        let names: Vec<_> = design.columns.iter().map(|c| &c.name[..]).collect();
        assert_eq!(names, ["Subject", "$1", "$2", "Num"]);
        assert!(found
            .iter()
            .any(|i| i.0 == "$Collation" && i.1.ends_with(b"\x07\0Subject")));
    }

    #[test]
    fn wrong_formulas_change_nothing() {
        let (raw, id) = database("", &format(0));
        let error = |new| change(&raw, id, new).unwrap_err().to_string();
        assert!(error(columns(&[(0, "@If(1")])).contains("column 1"));
        assert!(error(columns(&[(0, "SELECT x")])).contains("SELECT"));
        assert!(error(columns(&[(0, "@DocNumber")])).contains("@DocNumber"));
        assert!(error(columns(&[(4, "x")])).contains("no column 5"));
        let new = ViewFormulas {
            hidden: vec![(0, "1".into())],
            ..Default::default()
        };
        assert!(error(new).contains("no such formula"));
        // A shared column, and the selection of a folder.
        let (raw, id) = database("", &format(SHARED));
        let error = change(&raw, id, columns(&[(0, "x")])).unwrap_err();
        assert!(error.to_string().contains("shared column"));
        let (raw, id) = database("F", &format(0));
        let new = ViewFormulas {
            selection: Some("SELECT @All".into()),
            ..Default::default()
        };
        let error = change(&raw, id, new).unwrap_err();
        assert!(error.to_string().contains("folder"));
        // Formulas of columns that do not fit.
        let mut other = format(0);
        other.columns[1] = column("$1", "x := Num; x + 2", 0);
        let read = Combined::read(&combined(&format(0))).unwrap();
        assert!(read.added(&format(0)).is_some());
        assert!(read.added(&other).is_none());
    }

    /// The view with the second column shared.
    fn with_shared_column(hidden: &str) -> Format {
        let mut view = format(0);
        put_u16(&mut view.rest, 50 + COLUMN_2 + FLAGS_3, SHARED, "").unwrap();
        view.hide(1, &formula(hidden)).unwrap();
        let end = view.rest.len() - 3;
        view.rest.splice(end.., *b"\x02\0\x09\0col.Total\0");
        view
    }

    #[test]
    fn a_shared_column_changes_the_views() {
        let mut shared = format(0);
        shared.columns = vec![shared.columns.remove(1)];
        shared.columns[0].name = b"$7".to_vec();
        shared.head[2] = 1;
        shared.rest.drain(50..50 + COLUMN_2);
        shared.rest.drain(50 + COLUMN_2..50 + 3 * COLUMN_2);
        let (raw, element) = add(
            &create_database("Test", TIME).unwrap(),
            "Total|col.Total",
            "^",
            &shared,
        );
        let (raw, same) = add(&raw, "A", "", &with_shared_column("Num = 1"));
        let (raw, folder) = add(&raw, "B", "F", &with_shared_column("Num = 3"));
        let (raw, other) = add(&raw, "C", "", &format(0));
        let db = Database::open(&raw).unwrap();
        let uses = views_with_shared_column(&db, element).unwrap();
        assert_eq!(uses, [(same, 1), (folder, 1)]);
        assert_eq!(views_with_shared_column(&db, same).unwrap(), []);

        let new = ViewFormulas {
            hidden: vec![(0, "Num = 2".into())],
            ..columns(&[(0, "Num * 3")])
        };
        // One of the views changes itself, too.
        let all = [(same, columns(&[(0, "Subject")])), (element, new)];
        let changed = replace_view_formulas(&db, &all, &Locale::us(), TIME).unwrap();
        let found = |id: u32, column: usize| {
            let (_, design) = items(&changed, id);
            let column = &design.columns[column];
            let text = |f: Formula| f.source(&Locale::us());
            let hidden = column.hide_formula().unwrap().unwrap();
            let formula = column.formula().unwrap().unwrap();
            (column.name.clone(), text(formula), text(hidden))
        };
        let expected = |name: &str, formula: &str, hidden: &str| {
            (name.to_owned(), formula.to_owned(), hidden.to_owned())
        };
        assert_eq!(found(element, 0), expected("$7", "Num * 3", "Num = 2"));
        assert_eq!(found(same, 1), expected("$1", "Num * 3", "Num = 2"));
        // It is hidden in another way here.
        assert_eq!(found(folder, 1), expected("$1", "Num * 3", "Num = 3"));
        assert_eq!(items(&changed, same).1.columns[0].name, "Subject");
        assert_eq!(items(&changed, other).0, items(&raw, other).0);

        // The copy cannot be changed, even together with the column.
        for with in [ViewFormulas::default(), columns(&[(0, "5")])] {
            let all = [(same, columns(&[(1, "Num")])), (element, with)];
            let error = replace_view_formulas(&db, &all, &Locale::us(), TIME).unwrap_err();
            assert!(error.to_string().contains("shared column"));
        }
    }

    #[test]
    fn colors_of_the_user_are_not_calculated() {
        let mut own = format(OWN_COLOR);
        own.columns[0] = column("$C", "@UserName", 0);
        // Only the two statements of the second column.
        assert_eq!(own.formulas().unwrap().len(), 2);
        assert_eq!(own.stored_names().len(), 3);
    }

    #[test]
    fn the_text_is_compared() {
        let present = "title: A\n\n---- columns ----\nselection:\n    SELECT @All\n\
                       column 1: A \"T\"\ncolumn 2: $1\n    x := 1;\n    \n    x\n  \
                       hidden when:\n    B\n\n---- form formula (formula) ----\nselection:\n";
        let new = |old: &str, new: &str| {
            assert!(present.contains(old));
            ViewFormulas::from_text(present, &present.replace(old, new))
        };
        // Line ends and white space at their end mean nothing.
        assert!(new("\n", "\r\n").unwrap().is_empty());
        assert!(new("    \n", "\n").unwrap().is_empty());
        let formulas = new(
            "@All\ncolumn 1: A \"T\"\n",
            "a |\n      b\ncolumn 1: A \"T\"\n    B\n",
        );
        let formulas = formulas.unwrap();
        assert_eq!(formulas.selection.as_deref(), Some("SELECT a |\n  b"));
        assert_eq!(formulas.columns, [(0, "B".to_owned())]);
        assert_eq!(new("    B", "    C").unwrap().hidden, [(1, "C".into())]);

        for (old, edited) in [
            ("title: A", "title: B"),
            ("\"T\"", "\"U\""),
            ("    B", "B"),
            ("    SELECT @All\n", ""),
            ("SELECT @All", "a\u{FFFD}"),
            ("column 1: A \"T\"\n", ""),
            ("\n---- form formula (formula) ----\nselection:\n", ""),
        ] {
            assert!(new(old, edited).is_err(), "{edited}");
        }
    }
}

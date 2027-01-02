//! Change views, folders and shared columns: the formulas of the selection and
//! the columns, what hides columns, their titles, sorting and other properties,
//! and which columns there are.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, Database, DesignKind, DesignSource, Expr, FontStyle, Formula, Locale, NoteClass,
    NoteItem, ResolvedNote, Result, Statement, StatementKind, Timedate, ViewOptions, ITEM_SUMMARY,
    STYLE_NAMES,
};

use crate::design::{
    add_own_items, check_defaults, clear_marks, design_changed, has_default, set_default, OwnItem,
};
use crate::edit::{
    check_version, encode_value, next_time, put_u16, refuse, store_in, u16_of, FieldValue, Image,
};
use crate::record::Record;
use crate::reencode_nibble_layer;
use layout::number_of;
use looks::LookLine;

mod calendar;
mod columns;
mod layout;
#[cfg(test)]
mod link_tests;
mod looks;
mod new;
mod options;
mod shared;

pub use columns::ColumnChange;
pub use layout::{ColumnPlace, NewColumn};
pub(crate) use new::NewView;
pub(crate) use shared::SharedColumns;
use shared::{needs_shared, several_columns, Taking};

const VIEW_FORMAT: &str = "$ViewFormat";
const FORMULA: &str = "$Formula";
const TOTALS: &str = "$Totals";
const FONTS: &str = "$Fonts";
const SORTING: &str = "$Collation";
/// An empty item of views whose rows change with the time.
const USES_TIME: &str = "$FormulaTV";
const TIME_FUNCTIONS: [&str; 5] = ["Now", "Today", "Yesterday", "Tomorrow", "Accessed"];
/// Notes calculates these when it shows the row. The column then has a code as
/// its constant value.
pub(crate) const ROW_FUNCTIONS: [&str; 9] = [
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
const LAST_NAME: usize = 4;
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
/// A formula hides the column.
const HAS_HIDE_FORMULA: usize = 0x0008;
/// The column is a copy of a shared one, or only its formula is.
const SHARED: usize = 0x2000;
const SHARED_FORMULA: usize = 0x4000;
const HIDE_SIZE: usize = 26;
const IMAGE_SIZE: usize = 28;

/// Sizes in `$Collation`, and places in the data of a column.
const SORTING_HEAD: usize = 6;
const SORTING_COLUMN: usize = 7;

/// New formulas for a view, as text, and new properties of its columns. Columns
/// count from 0. What is not given stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewFormulas {
    pub selection: Option<String>,
    pub columns: Vec<(usize, String)>,
    /// Formulas that hide columns. Only columns that have one can get another.
    pub hidden: Vec<(usize, String)>,
    pub properties: Vec<(usize, ColumnChange)>,
    /// Options of the view with their new values, as [`nsf_core::ViewOptions`] has
    /// them.
    pub options: Vec<(String, String)>,
    /// The columns in their new order, if some are added, removed or moved. The other
    /// changes have the numbers from before.
    pub order: Option<Vec<ColumnPlace>>,
    /// The names of the fonts, for the item that keeps them.
    pub styles: Option<Vec<String>>,
    pub calendar: Option<CalendarChange>,
}

/// What changes about the calendar of a view: properties with their new values, as
/// [`nsf_core::Calendar`] has them, and fonts with their place in
/// [`nsf_core::Calendar::FONTS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarChange {
    /// The view was a list. All properties are given.
    New {
        options: Vec<(String, String)>,
        fonts: Vec<(usize, FontStyle)>,
    },
    Changed {
        options: Vec<(String, String)>,
        fonts: Vec<(usize, FontStyle)>,
    },
    /// The view becomes a list.
    Removed,
}

/// Which formula of the text a part belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// A line of the section with the options.
    Option,
    /// A line of the section about the calendar.
    Calendar,
    /// A line of the section with the fonts.
    Style,
    Selection,
    Column(usize),
    Hidden(usize),
    /// A line about the look of the column.
    Look(usize),
}

impl ViewFormulas {
    /// Compares the text of a view, as [`nsf_core::DesignSource::text`] returns it,
    /// with an edited one. Returns an error if something else than the selection and
    /// the columns was edited.
    ///
    /// A column keeps its name. A line with another name is a new column, and a
    /// column whose lines are missing is removed. The order is that of the lines,
    /// whatever their numbers are.
    pub fn from_text(present: &str, edited: &str) -> Result<Self> {
        let fail = |detail: String| refuse("view", detail);
        let (old, new) = (parts(present), parts(edited));
        let mut formulas = Self::default();
        let others = layout::compare_columns(&old, &new, &mut formulas);
        let numbers = layout::check_numbers(&new);
        let (old, new) = others.map_err(fail)?;
        let (old, new) = options::compare(old, new, &mut formulas).map_err(fail)?;
        for (i, part) in new.iter().enumerate() {
            if old.get(i).is_some_and(|o| o.line == part.line) {
                continue;
            }
            let detail = format!(
                "line {}: only the options, the formulas and the columns can be changed, and each \
                 line of a formula starts with 4 spaces",
                part.number
            );
            return Err(fail(detail));
        }
        if old.len() != new.len() {
            return Err(fail("the end of the text is missing".into()));
        }
        for (old, new) in old.into_iter().zip(new) {
            if new.place == Some(Place::Selection) {
                formulas.selection = new.changed_text(old).map_err(fail)?;
            }
        }
        if formulas.is_empty() {
            numbers.map_err(fail)?;
        }
        Ok(formulas)
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The views that a click on the title of a column is to open, by the names in the text.
    pub fn opened_views(&self) -> impl Iterator<Item = &str> {
        let changed = self
            .properties
            .iter()
            .filter_map(|(_, change)| match change {
                ColumnChange::Opens(view) => Some(&view[..]),
                ColumnChange::Shared(new) => Some(&new.opens[..]),
                _ => None,
            });
        let new = self.order.iter().flatten().filter_map(|place| match place {
            ColumnPlace::New(new) => Some(&new.opens[..]),
            ColumnPlace::Present(_) => None,
        });
        changed.chain(new).filter(|name| !name.is_empty())
    }

    /// Does the view get columns from shared ones?
    fn needs_shared(&self) -> bool {
        let changed = self
            .properties
            .iter()
            .filter_map(|(_, change)| match change {
                ColumnChange::Shared(new) => Some(&new.heading[..]),
                _ => None,
            });
        let new = self.order.iter().flatten().filter_map(|place| match place {
            ColumnPlace::New(new) => Some(&new.heading[..]),
            ColumnPlace::Present(_) => None,
        });
        needs_shared(changed.chain(new))
    }
}

/// A line of the text of a view, and the formula below it.
struct Part {
    number: usize,
    line: String,
    place: Option<Place>,
    text: String,
}

impl Part {
    /// Some editors remove white space at the end of lines.
    fn has_same_text(&self, other: &Self) -> bool {
        let lines = |part: &Self| {
            let lines = part.text.lines().map(|l| l.trim_end().to_owned());
            lines.collect::<Vec<_>>()
        };
        lines(self) == lines(other)
    }

    /// The formula, if it is not the one from before.
    fn changed_text(&self, before: &Self) -> std::result::Result<Option<String>, String> {
        if self.has_same_text(before) {
            return Ok(None);
        }
        if self.text.is_empty() {
            return Err(format!("line {}: a formula is missing", self.number));
        }
        self.checked_text().map(|text| Some(text.to_owned()))
    }

    /// A formula in place of a value in the line, behind an empty line.
    fn formula_below(&self) -> std::result::Result<String, String> {
        let lines = self.checked_text()?.lines();
        let lines = lines.map(|line| format!("\n{}", line.trim_end()));
        Ok(lines.collect())
    }

    fn checked_text(&self) -> std::result::Result<&str, String> {
        let detail = if self.text.contains('\u{FFFD}') {
            "the formula has a character that the text cannot show"
        } else if self.text.starts_with("constant: ") {
            "write the constant value as a formula, a text in quotation marks"
        } else {
            return Ok(&self.text);
        };
        Err(format!("line {}: {detail}", self.number))
    }
}

fn parts(text: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let (mut in_columns, mut in_options, mut in_styles) = (false, false, false);
    let mut in_calendar = false;
    let mut column = 0;
    for (i, line) in text.lines().enumerate() {
        if line.starts_with("---- ") {
            in_columns = line.trim_end() == "---- columns ----";
            in_options = line.trim_end() == options::HEADING;
            in_styles = line.trim_end() == looks::HEADING;
            in_calendar = line.trim_end() == calendar::HEADING;
        }
        let below = parts.last_mut().filter(|p| p.place.is_some());
        if let Some(part) = below.filter(|_| line.trim().is_empty() || line.starts_with("    ")) {
            part.text += line.get(4..).unwrap_or_default();
            part.text.push('\n');
            continue;
        }
        let line = line.trim_end();
        // Below other lines, an empty one belongs to them. The heading goes with its section.
        if in_calendar && line.is_empty() {
            continue;
        }
        let number = |rest: &str| {
            rest.split_once(':')?
                .0
                .parse::<usize>()
                .ok()?
                .checked_sub(1)
        };
        let place = match line {
            _ if in_options && line != options::HEADING && !line.is_empty() => Some(Place::Option),
            _ if in_calendar && line != calendar::HEADING && !line.is_empty() => {
                Some(Place::Calendar)
            }
            _ if in_styles && line != looks::HEADING && !line.is_empty() => Some(Place::Style),
            _ if !in_columns => None,
            "selection:" => Some(Place::Selection),
            "  hidden when:" => Some(Place::Hidden(column)),
            _ if LookLine::parse(line).is_some() => Some(Place::Look(column)),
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

/// Give views and folders new formulas and properties of columns, each with its
/// note ID.
///
/// Numbers and dates in the formulas follow `locale`. The columns keep their
/// names, except those that showed a field: with a formula, they get a name such
/// as `$5`, and with another field its name. The sortings by such a column are
/// changed as well. The signature is removed, as it no longer fits. A stored
/// index is then out of date, and Notes builds it anew.
///
/// If a shared column gets other formulas or properties, all views and folders that use it get
/// them as well, as each has a copy. [`views_with_shared_column`] lists them. Those that only
/// use its formula get no other properties. A view that gets a shared column in the same call
/// gets the changed one.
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
    check_defaults(ViewOptions::DEFAULT, views.iter().map(|v| &v.1.options[..]))?;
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
    let needs = found.iter().any(|(_, formulas, _)| formulas.needs_shared());
    if needs {
        // First the shared columns, then what is made from them.
        let is_shared = |id: u32| {
            let note = found.iter().find(|f| f.0.rrv_identifier == id);
            let source = note.and_then(|f| db.design_source(f.0));
            source.is_some_and(|s| s.kind == DesignKind::SharedColumn)
        };
        let (first, then): (Vec<_>, Vec<_>) = views.iter().cloned().partition(|v| is_shared(v.0));
        if !first.is_empty() {
            let image = replace_view_formulas(db, &first, locale, changed)?;
            return replace_view_formulas(&Database::open(&image)?, &then, locale, changed);
        }
    }
    let mut columns = match needs {
        true => SharedColumns::read(db, &notes)?,
        false => SharedColumns::default(),
    };
    if found.iter().any(|f| f.1.opened_views().next().is_some()) {
        columns.add_views(db, Vec::new())?;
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
        for usage in uses_of(db, &notes, &source)? {
            let (id, column) = (usage.note_id, usage.column);
            if usage.formula_only && formulas.columns.is_empty() {
                continue;
            }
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
            let is_same =
                || Ok::<_, nsf_core::Error>(hides(note, 0)? == hides(found[at].0, column)?);
            let hidden = match !usage.formula_only && is_same()? {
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
            let properties = formulas.properties.iter().filter(|_| !usage.formula_only);
            let properties = properties.map(|(_, change)| (column, change.clone()));
            new.1.properties.extend(properties);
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
        let taking = Taking {
            all: &columns,
            locale,
            now: changed,
            taken: 0,
            is_new: false,
        };
        replace(db, &mut image, note, formulas, shared, &taking)?;
    }
    design_changed(&mut image, changed)?;
    let bytes = image.finish()?;
    match (found.iter()).any(|f| has_default(ViewOptions::DEFAULT, &f.1.options)) {
        true => clear_marks(bytes, NoteClass::VIEW),
        false => Ok(bytes),
    }
}

/// A column of a view or folder that comes from a shared one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedColumnUse {
    /// The view or folder.
    pub note_id: u32,
    /// The number of the column, from 0.
    pub column: usize,
    /// Only the formula comes from the shared column.
    pub formula_only: bool,
}

/// The views and folders that use a shared column. Returns nothing if the note is no
/// shared column, and an error if a view uses a name that several shared columns have.
pub fn views_with_shared_column(db: &Database, note_id: u32) -> Result<Vec<SharedColumnUse>> {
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
) -> Result<Vec<SharedColumnUse>> {
    let column_title = column.title.clone();
    let is_name = |name: &String| *name == column.title || column.aliases.contains(name);
    let is_gone = |n: &ResolvedNote| n.in_trash || n.header.is_likely_deletion_stub();
    let sources = notes.iter().filter(|n| !is_gone(n));
    let sources = sources.filter_map(|n| db.design_source(n));
    let same = |name: &str| {
        let all = sources
            .clone()
            .filter(|s| s.kind == DesignKind::SharedColumn);
        all.filter(|s| s.title == name || s.aliases.iter().any(|a| a == name))
            .count()
    };
    let mut known = HashSet::new();
    let mut uses = Vec::new();
    for note in notes {
        let is_view = (db.design_source(note))
            .is_some_and(|s| matches!(s.kind, DesignKind::View | DesignKind::Folder));
        if !is_view || note.in_trash || note.header.is_likely_deletion_stub() {
            continue;
        }
        let columns = db.view_design(note)?.map_or(Vec::new(), |d| d.columns);
        for (i, column) in columns.iter().enumerate() {
            if let Some(shared) = column.shared.as_ref().filter(|s| is_name(&s.name)) {
                if known.insert(shared.name.clone()) && same(&shared.name) > 1 {
                    return Err(refuse(&column_title, several_columns(&shared.name)));
                }
                uses.push(SharedColumnUse {
                    note_id: note.rrv_identifier,
                    column: i,
                    formula_only: shared.formula_only,
                });
            }
        }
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
    taking: &Taking<'_>,
) -> Result<()> {
    let (locale, changed) = (taking.locale, taking.now);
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
    let faces = item(FONTS).and_then(|i| i.as_text_list());
    format.faces = faces.unwrap_or_default();
    let old_faces = format.faces.len();
    let old = Combined::read(formula_item.data()).ok_or_else(|| unknown(FORMULA))?;
    let added = old.added(&format).ok_or_else(|| {
        fail("the formulas of the columns do not fit those of the selection".into())
    })?;

    let parse = |place: &str, text: &str| {
        Formula::parse(text, locale).map_err(|e| fail(format!("{place}: {e}")))
    };
    let compiled =
        |place: &str, result: Result<Vec<u8>>| result.map_err(|e| fail(format!("{place}: {e}")));
    let sortings = format.sortings();
    let totals = format.totals();
    let mut selection = old.selection.clone();
    let mut option_items = None;
    if let Some(text) = &formulas.selection {
        if source.kind != DesignKind::View {
            return Err(fail("a folder or shared column has no selection".into()));
        }
        let formula = parse("selection", text)?;
        selection = compiled("selection", formula.compile(locale, changed))?[2..].to_vec();
    }
    let mut renamed = Vec::new();
    for (index, change) in &formulas.properties {
        let ColumnChange::Shared(new) = change else {
            continue;
        };
        if source.kind == DesignKind::SharedColumn {
            return Err(fail("a shared column cannot come from another one".into()));
        }
        let result = format.take_shared(*index, new, taking);
        let result = result.map_err(|e| fail(format!("column {}: {e}", index + 1)))?;
        renamed.extend(result);
    }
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
            return Err(fail(format!("{place} {IS_SHARED}")));
        }
        let column = &mut format.columns[*index];
        let mut gets_new_name = false;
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
                None => {
                    gets_new_name = true;
                    new_name
                }
            };
            if !old_name.is_empty() && column.name != old_name {
                renamed.push((old_name, column.name.clone()));
            }
        }
        let item = nsf_core::decode_lmbcs(&column.name);
        column.formula = compiled(&place, formula.compile_column(&item, locale, changed))?;
        if gets_new_name {
            format.count_name(*index);
        }
    }
    for (index, text) in &formulas.hidden {
        let place = format!("column {}, hidden when", index + 1);
        let formula = parse(&place, text)?;
        let formula = compiled(&place, formula.compile(locale, changed))?;
        format
            .hide(*index, &formula)
            .ok_or_else(|| fail(format!("{place}: there is no such formula")))?;
    }

    for (index, change) in &formulas.properties {
        let place = format!("column {}", index + 1);
        if matches!(change, ColumnChange::Shared(_)) {
            continue;
        }
        let is_copy = format.flags_3(*index).unwrap_or(0) & (SHARED | SHARED_FORMULA) == SHARED;
        if is_copy && !shared.contains(index) {
            return Err(fail(format!("{place} {IS_SHARED}")));
        }
        let result = format.change(*index, change, taking);
        result.map_err(|e| fail(format!("{place}: {e}")))?;
    }
    if let Some(order) = &formulas.order {
        if source.kind == DesignKind::SharedColumn {
            return Err(fail("a shared column is always a single one".into()));
        }
        let arranged = format.arrange(order, taking.all, locale, changed);
        arranged.map_err(fail)?;
    }

    let mut new_calendar = None;
    let added = match formulas.options.is_empty() && formulas.calendar.is_none() {
        true => added,
        false => {
            let design = db.view_design(note)?.and_then(|d| d.options);
            let before = design.ok_or_else(|| fail("a shared column has no options".into()))?;
            let mut base = before.clone();
            match formulas.calendar {
                Some(CalendarChange::New { .. }) if source.kind != DesignKind::View => {
                    return Err(fail("only views can become calendars, not folders".into()));
                }
                Some(CalendarChange::New { .. }) => base.set_calendar(true),
                Some(CalendarChange::Removed) => base.set_calendar(false),
                _ => {}
            }
            let after = options::changed(&base, &formulas.options, locale, changed);
            let mut after = after.map_err(fail)?;
            if let Some(change) = &formulas.calendar {
                let present = item(calendar::ITEM).map(|i| i.data());
                let new = change.apply(present, &mut after, &mut format);
                new_calendar = new.map_err(fail)?;
            }
            let added = options::names(&before, &after, added).map_err(fail)?;
            (format.put_options(&after)).ok_or_else(|| unknown(VIEW_FORMAT))?;
            option_items = Some((before, after));
            added
        }
    };

    let mut record = Record::read(db, note, title)?;
    record.take_items(&["$Signature"]);
    record.count_version(changed);
    let sequence = record.sequence_number();
    let combined = old.write(&format, &selection, &added)?;
    let new_format = format.write()?;
    let uses_time = uses_time(&combined, &format)?;
    // The sortings and totals follow from the columns, if they did before.
    let mut stored: Vec<(&str, &[u8])> = (items.iter())
        .filter_map(|i| Some((name(i)?, i.data())))
        .filter(|(name, _)| is_sorting(name))
        .collect();
    stored.sort_by_key(|(name, _)| (name.len(), name.to_ascii_lowercase()));
    // The first sorting tells whether the keys are unique.
    let unique = stored
        .first()
        .is_some_and(|(_, data)| options::has_unique_keys(data));
    let marked = |mut sortings: Option<Vec<Vec<u8>>>| {
        if let Some(sortings) = &mut sortings {
            columns::keep_old_bits(sortings, &stored);
            if let Some(first) = sortings.first_mut() {
                options::set_unique_keys(first, unique);
            }
        }
        sortings
    };
    let sortings = marked(sortings);
    let is_arranged = formulas.order.is_some();
    let resorts = formulas.properties.iter().any(|(_, c)| c.sorts())
        || is_arranged && sortings != marked(format.sortings());
    let sortings = sortings
        .zip(marked(format.sortings()))
        .and_then(|(old, new)| {
            // Those that stay the same can have a layout of their own.
            let is_same = |at: usize| old.len() == new.len() && old[at] == new[at];
            let can_differ = resorts && renamed.is_empty();
            let is_known = |at: usize| old[at] == stored[at].1 || can_differ && is_same(at);
            let is_known = old.len() == stored.len() && (0..old.len()).all(is_known);
            let new = new.iter().enumerate().map(|(at, new)| {
                let stays = stored.get(at).filter(|_| is_same(at));
                stays.map_or_else(|| new.clone(), |(_, data)| data.to_vec())
            });
            is_known.then(|| new.collect::<Vec<_>>())
        });
    let new_sortings = match sortings {
        Some(new) => Some(new),
        // The sorting of a shared column matters only in the views.
        None if stored.is_empty() && source.kind == DesignKind::SharedColumn => None,
        None if resorts => return Err(unknown("the sorting")),
        None => None,
    };
    let has_total = formulas
        .properties
        .iter()
        .any(|(_, c)| matches!(c, ColumnChange::Total(_) | ColumnChange::Shared(_)));
    let stored_totals = item(TOTALS).map(|i| i.data());
    let new_totals = match stored_totals == totals.as_deref() {
        true => format.totals(),
        false if has_total || is_arranged => return Err(unknown("the list of totals")),
        false => stored_totals.map(<[u8]>::to_vec),
    };
    for item in &items {
        let Some(name) = name(item) else { continue };
        let is = |wanted: &str| name.eq_ignore_ascii_case(wanted);
        if is(VIEW_FORMAT) {
            record.replace_data(name, |_| Some(new_format.clone()))?;
        } else if is(FORMULA) {
            record.replace_data(name, |_| Some(combined.clone()))?;
        } else if is(USES_TIME) && !uses_time {
            record.take_items(&[name]);
        } else if is(TOTALS) {
            match &new_totals {
                Some(new) => record.replace_data(name, |_| Some(new.clone()))?,
                None => drop(record.take_items(&[name])),
            }
        } else if let Some(at) = position_of_sorting(name).filter(|_| new_sortings.is_some()) {
            match new_sortings.as_ref().and_then(|s| s.get(at)) {
                Some(new) => record.replace_data(name, |_| Some(new.clone()))?,
                None => drop(record.take_items(&[name])),
            }
        } else if is_sorting(name) {
            for (old, new) in &renamed {
                record.replace_data(name, |data| rename(data, old, new))?;
            }
        }
    }
    for (old, _) in renamed.iter().filter(|_| new_sortings.is_none()) {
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
    let mut new: Vec<OwnItem<'_>> = Vec::new();
    if uses_time && item(USES_TIME).is_none() {
        new.push((USES_TIME, TYPE_TEXT, ITEM_SUMMARY, Vec::new()));
    }
    if let Some(totals) = new_totals.filter(|_| stored_totals.is_none()) {
        new.push((TOTALS, TYPE_TEXT_LIST, ITEM_SUMMARY | ITEM_SIGN, totals));
    }
    let numbers: Vec<String> = (0..new_sortings.as_ref().map_or(0, Vec::len))
        .map(|n| match n {
            0 => SORTING.to_owned(),
            n => format!("{SORTING}{n}"),
        })
        .collect();
    let all = numbers.iter().zip(new_sortings.into_iter().flatten());
    for (name, sorting) in all.skip(stored.len()) {
        new.push((name, TYPE_SORTING, ITEM_SUMMARY, sorting));
    }
    if let Some((before, after)) = &option_items {
        let present: Vec<&str> = items.iter().filter_map(name).collect();
        new.extend(options::store(&mut record, &present, before, after)?);
        if before.is_default != after.is_default {
            set_default(image, &mut record, NoteClass::VIEW, after.is_default);
        }
    }
    if let Some(data) = new_calendar {
        match item(calendar::ITEM).and_then(name) {
            Some(name) => record.replace_data(name, |_| Some(data.clone()))?,
            None => {
                let flags = ITEM_SUMMARY | ITEM_SIGN;
                new.push((calendar::ITEM, calendar::TYPE, flags, data));
            }
        }
    }
    let faces = Some(&format.faces).filter(|f| f.len() > old_faces);
    for (wanted, flags, list) in [
        (FONTS, ITEM_SUMMARY, faces),
        (STYLE_NAMES, 0, formulas.styles.as_ref()),
    ] {
        let Some(list) = list else { continue };
        let value = text_list(title, list)?;
        match item(wanted).and_then(name) {
            Some(name) => record.replace_data(name, |_| Some(value.clone()))?,
            None => new.push((wanted, TYPE_TEXT_LIST, flags, value)),
        }
    }
    add_own_items(image, &mut record, &new, sequence)?;
    store_in(image, note, record)
}

fn text_list(title: &str, list: &[String]) -> Result<Vec<u8>> {
    let list: Vec<&str> = list.iter().map(String::as_str).collect();
    let encoded = encode_value(title, FieldValue::TextList(&list))?;
    Ok(encoded.values.concat())
}

const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
const TYPE_SORTING: u16 = 0x0002;
const ITEM_SIGN: u16 = 0x0001;
const IS_SHARED: &str =
    "is a shared column, which has to be changed itself; without 'shared column' \
                         in its line, it belongs to the view alone";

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
#[derive(Debug, Clone, PartialEq)]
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
    /// The typefaces, for each one its number, its family and its name.
    faces: Vec<String>,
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
            faces: Vec::new(),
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
        self.new_name_after(0)
    }

    fn new_name_after(&self, taken: usize) -> Vec<u8> {
        let numbers = self.columns.iter().filter_map(|c| number_of(&c.name));
        let last = numbers.max().unwrap_or(0);
        // The number of the last name that was given, even if its column is gone.
        let last = last.max(u16_of(&self.head, LAST_NAME)).max(taken);
        format!("${}", last.saturating_add(1)).into_bytes()
    }

    /// Remember the number in a new name, if the view does so.
    fn count_name(&mut self, column: usize) {
        let number = number_of(&self.columns[column].name).and_then(|n| u16::try_from(n).ok());
        let last = u16_of(&self.head, LAST_NAME);
        if let Some(number) = number.filter(|n| last != 0 && usize::from(*n) > last) {
            self.head[LAST_NAME..LAST_NAME + 2].copy_from_slice(&number.to_le_bytes());
        }
    }

    /// Replace the formula that hides a column. `None` if it has none.
    fn hide(&mut self, index: usize, formula: &[u8]) -> Option<()> {
        self.put_hide_formula(index, formula, false)
    }

    fn put_hide_formula(&mut self, index: usize, formula: &[u8], is_new: bool) -> Option<()> {
        let count = self.columns.len();
        let size_at = |rest: &[u8], at: usize| rest.get(at..at + 2).map(|s| u16_of(s, 0));
        let columns = size_at(&self.rest, 0)?;
        let table = columns + COLUMN_2 * count;
        let mut at = table + size_at(&self.rest, table)?;
        for i in 0..count.min(index + 1) {
            let column = columns + COLUMN_2 * i;
            let old = size_at(&self.rest, column + HIDE_SIZE)?;
            if i == index {
                (self.rest.get(at..at + old)).filter(|f| f.is_empty() == is_new)?;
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
    position_of_sorting(name).is_some()
}

fn position_of_sorting(name: &str) -> Option<usize> {
    let name = name.to_ascii_lowercase();
    match name.strip_prefix("$collation")? {
        "" => Some(0),
        number if number.bytes().all(|b| b.is_ascii_digit()) => number.parse().ok(),
        _ => None,
    }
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
    use nsf_core::{ColumnAlignment, ColumnSort, NoteClass, ViewDesign, ViewTotal};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const TYPE_FORMAT: u16 = 0x0401;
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
            faces: Vec::new(),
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
        let sorting = b"\x13\0\x01\0\0\x44\0\x66\0\0\0\x06\0Status";
        add_with(raw, title, flags, format, sorting, &[])
    }

    fn add_with(
        raw: &[u8],
        title: &str,
        flags: &str,
        format: &Format,
        sorting: &[u8],
        more: &[OwnItem<'_>],
    ) -> (Vec<u8>, u32) {
        let db = Database::open(raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut items = vec![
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
        items.extend_from_slice(more);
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
            ..Default::default()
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
        let uses: Vec<_> = uses.iter().map(|u| (u.note_id, u.column)).collect();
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
    fn columns_get_other_properties() {
        let mut sorted = format(0);
        sorted.columns[0].data[2] = 1;
        let sum = 1 << 2;
        sorted.columns[3].data[COLUMN_FLAGS_2] = 0;
        let (raw, id) = database("", &sorted);
        let ascending = ColumnSort {
            descending: false,
            category: false,
        };
        let properties = |list: &[(usize, ColumnChange)]| ViewFormulas {
            properties: list.to_vec(),
            ..Default::default()
        };
        let new = properties(&[
            (0, ColumnChange::Sort(None)),
            (0, ColumnChange::Title("Größe".into())),
            (1, ColumnChange::Sort(Some(ascending))),
            (1, ColumnChange::Hidden(true)),
            (3, ColumnChange::Total(Some(ViewTotal::Sum))),
            (
                3,
                ColumnChange::Click {
                    ascending: true,
                    descending: true,
                },
            ),
        ]);
        let changed = change(&raw, id, new).unwrap();
        let (found, design) = items(&changed, id);
        let get = |name: &str| found.iter().find(|i| i.0 == name).map(|i| &i.1[..]);
        assert_eq!(design.columns[0].title, "Größe");
        assert_eq!(design.columns[0].sort, None);
        assert_eq!(design.columns[1].sort, Some(ascending));
        assert!(design.columns[1].hidden);
        assert_eq!(design.columns[3].total, Some(ViewTotal::Sum));
        assert_eq!(
            get("$Collation").unwrap(),
            b"\x0F\0\x01\0\0\x44\0\x66\0\0\0\x02\0$1"
        );
        let click = b"\x10\0\x01\0\0\x44\x01\x66\0\0\0\x03\0Num";
        assert!(get("$Collation2").unwrap().ends_with(click));
        // The constant has no place in the list.
        assert_eq!(get(TOTALS).unwrap(), b"\x03\0\x01\0\x01\0\x01\x00001");
        let read = Format::read(get(VIEW_FORMAT).unwrap()).unwrap();
        assert_eq!(usize::from(read.columns[3].data[COLUMN_FLAGS_2]), sum);

        // And back again.
        let ascending = ColumnChange::Sort(Some(ascending));
        let back = properties(&[
            (0, ascending.clone()),
            (0, ColumnChange::Title("Title".into())),
            (1, ColumnChange::Sort(None)),
            (1, ColumnChange::Hidden(false)),
            (3, ColumnChange::Total(None)),
            (
                3,
                ColumnChange::Click {
                    ascending: false,
                    descending: false,
                },
            ),
        ]);
        let changed = change(&changed, id, back).unwrap();
        let old = items(&raw, id).0;
        let old: Vec<_> = old.into_iter().filter(|i| i.0 != "$Signature").collect();
        assert_eq!(items(&changed, id).0, old);

        let error = |new| change(&raw, id, new).unwrap_err().to_string();
        let total = ColumnChange::Total(Some(ViewTotal::Sum));
        assert!(error(properties(&[(2, total)])).contains("no total"));
        assert!(error(properties(&[(4, ascending.clone())])).contains("4 columns"));
        // A sorting that does not come from the columns.
        let (raw, id) = database("", &format(0));
        let error = change(&raw, id, properties(&[(1, ascending)])).unwrap_err();
        assert!(error.to_string().contains("sorting"));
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
                       column 1: A \"T\" (width 10)\ncolumn 2: $1 (width 1)\n    x := 1;\n    \n    x\n  \
                       hidden when:\n    B\n\n---- form formula (formula) ----\nselection:\n";
        let new = |old: &str, new: &str| {
            assert!(present.contains(old));
            ViewFormulas::from_text(present, &present.replace(old, new))
        };
        // Line ends and white space at their end mean nothing.
        assert!(new("\n", "\r\n").unwrap().is_empty());
        assert!(new("    \n", "\n").unwrap().is_empty());
        let formulas = new(
            "@All\ncolumn 1: A \"T\" (width 10)\n",
            "a |\n      b\ncolumn 1: A \"T\" (width 10)\n    B\n",
        );
        let formulas = formulas.unwrap();
        assert_eq!(formulas.selection.as_deref(), Some("SELECT a |\n  b"));
        assert_eq!(formulas.columns, [(0, "B".to_owned())]);
        assert_eq!(new("    B", "    C").unwrap().hidden, [(1, "C".into())]);

        let changes = new("\"T\" (width 10)", "\"U \"V\" (w)\" (width 7.5, right)").unwrap();
        let expected = [
            ColumnChange::Title("U \"V\" (w)".into()),
            ColumnChange::Width(60),
            ColumnChange::Alignment(ColumnAlignment::Right),
        ];
        assert_eq!(changes.properties, expected.map(|c| (0, c)));
        let changes = new("$1 (width 1)", "$1 (width 1, category, descending, sum)").unwrap();
        let sort = ColumnSort {
            descending: true,
            category: true,
        };
        // Now it counts whether the sorting is case and accent sensitive.
        let group = nsf_core::ColumnLook::find("case sensitive").unwrap().0;
        let word = |group| ColumnChange::Word { group, word: None };
        let expected = [
            word(group),
            word(group + 1),
            ColumnChange::Sort(Some(sort)),
            ColumnChange::Total(Some(ViewTotal::Sum)),
        ];
        assert_eq!(changes.properties, expected.map(|c| (1, c)));

        for (old, edited) in [
            ("title: A", "title: B"),
            ("column 1: A", "column 1: B"),
            ("column 1: A", "column 3: A"),
            ("\"T\"", "\"T"),
            ("\"T\"", "\"\u{FFFD}\""),
            (" (width 10)", ""),
            ("(width 10)", "(width 7,5)"),
            ("(width 10)", "(width -1)"),
            ("(width 10)", "(width 0.1)"),
            ("(width 10)", "(width 10, category)"),
            ("(width 10)", "(width 10, wide)"),
            ("(width 10)", "(width 10, ascending, descending)"),
            ("(width 10)", "(shared column X)"),
            ("    B", "B"),
            ("    SELECT @All\n", ""),
            ("SELECT @All", "a\u{FFFD}"),
            ("\n---- form formula (formula) ----\nselection:\n", ""),
        ] {
            assert!(new(old, edited).is_err(), "{edited}");
        }
    }

    #[test]
    fn columns_are_compared_by_name() {
        let line = |name: &str| format!("{name} \"{name}\" (width 10)");
        let text = |lines: &[&str]| {
            let lines = lines.iter().enumerate();
            let lines: String = (lines.map(|(i, l)| format!("column {}: {l}\n", i + 1))).collect();
            format!("---- columns ----\nselection:\n    SELECT @All\n{lines}")
        };
        let [a, b, c] = ["A", "$2", "C"].map(line);
        let b = &format!("{b}\n    x + 1\n  hidden when:\n    y")[..];
        let present = text(&[&a, b, &c]);
        let edit = |lines: &[&str]| ViewFormulas::from_text(&present, &text(lines));
        use ColumnPlace::Present;

        // New, moved and gone.
        let new = "\"New\" (width 5, right)\n    1 + 2\n  hidden when:\n    z";
        let changes = edit(&[&c, new, &a]).unwrap();
        let new = ColumnPlace::New(Box::new(NewColumn {
            heading: "\"New\" (width 5, right)".into(),
            formula: "1 + 2".into(),
            hidden_when: "z".into(),
            ..NewColumn::default()
        }));
        assert_eq!(changes.order.unwrap(), [Present(2), new, Present(0)]);
        assert!(changes.properties.is_empty() && changes.columns.is_empty());
        // The numbers do not matter then.
        let edited = present.replace("column 2", "column 1: D (width 1)\ncolumn 1");
        let changes = ViewFormulas::from_text(&present, &edited).unwrap();
        assert!(matches!(
            &changes.order.unwrap()[..],
            [Present(0), ColumnPlace::New(_), Present(1), Present(2)]
        ));
        // A moved column can be changed as well; the numbers are those from before.
        let other = b.replace("width 10", "width 9").replace("x + 1", "x + 2");
        let changes = edit(&[&other, &a, &c]).unwrap();
        assert_eq!(changes.order.unwrap(), [Present(1), Present(0), Present(2)]);
        assert_eq!(changes.properties, [(1, ColumnChange::Width(72))]);
        assert_eq!(changes.columns, [(1, "x + 2".into())]);
        // The same field twice: one of them is the present one.
        let changes = edit(&[&a, &a, b, &c]).unwrap();
        assert!(matches!(
            &changes.order.unwrap()[..2],
            [Present(0), ColumnPlace::New(_)]
        ));

        // Without its name, and with old numbers, as an editor shows it after saving.
        let unnamed = b.replacen("$2 ", "", 1);
        assert!(edit(&[&a, &unnamed, &c]).unwrap().is_empty());
        let text = present
            .replace(b, &unnamed.replace("x + 1", "x"))
            .replace("column 3", "column 1");
        let changes = ViewFormulas::from_text(&present, &text).unwrap();
        assert_eq!(changes, columns(&[(1, "x")]));

        let error = |lines: &[&str]| edit(lines).unwrap_err().to_string();
        assert!(error(&[]).contains("at least one"));
        let renamed = a.replacen('A', "Z", 1);
        assert!(error(&[&renamed, b, &c]).contains("name of a column"));
        let wide = |width: &str| a.replace("width 10", width);
        let twice = [&wide("width 1")[..], &wide("width 2"), b, &c];
        assert!(error(&twice).contains("several columns"));
        let shown = b.split("\n  hidden").next().unwrap();
        assert!(error(&[&a, shown, &c]).contains("hidden when"));
        assert!(error(&[&a, b, &c, "D (width 1)\n    constant: x"]).contains("quotation marks"));
        assert!(error(&[&a, b, &c, "D (width 1)\nD"]).contains("4 spaces"));
        let swapped = present.replace("column 1", "column 3");
        let error = ViewFormulas::from_text(&present, &swapped).unwrap_err();
        assert!(error.to_string().contains("order of the lines"));
    }

    /// A column of a new view, given like in a text.
    fn new_column(heading: &str, formula: &str, hidden_when: &str) -> ColumnPlace {
        ColumnPlace::New(Box::new(NewColumn {
            heading: heading.into(),
            formula: formula.into(),
            hidden_when: hidden_when.into(),
            ..NewColumn::default()
        }))
    }

    /// A view with columns whose end of `$ViewFormat` has all optional parts.
    fn arranged() -> Format {
        let text = "---- columns ----\ncolumn 1: Status (width 10, ascending)\n\
                    column 2: (width 5, click ascending)\n    x := Num; x + 1\n  hidden when:\n    \
                    Num = 1\ncolumn 3: Num (width 5, sum)\n";
        let view = NewView::parse(DesignKind::View, "a", text).unwrap();
        let mut format = view
            .format(false, &SharedColumns::default(), &Locale::us(), TIME)
            .unwrap();
        format.head[LAST_NAME] = 7;
        // The second column has all parts, the third one the name of an image.
        let about = usize::from(format.rest[0]) + COLUMN_2;
        let flags = 0x0008 | 0x0040 | 0x0080 | 0x0800 | 0x1000 | 0x2000 | 0x8000;
        put_u16(&mut format.rest, about + FLAGS_3, flags, "").unwrap();
        put_u16(&mut format.rest, about + COLUMN_2 + FLAGS_3, 0x1000, "").unwrap();
        // After a click, the view is also sorted by the third column.
        put_u16(&mut format.rest, about + columns::SECOND_NUMBER, 2, "").unwrap();
        format.columns[1].data[columns::FLAGS + 1] |= 0x10;
        let end = format.rest.len() - 8;
        assert_eq!(format.rest[end], 8);
        let mut time = [0; 34];
        time[..2].copy_from_slice(b"XC");
        time[15..19].fill(1);
        let mut number = [0; 55];
        number[..2].copy_from_slice(b"YC");
        (number[8], number[12], number[33]) = (1, 1, 1);
        let parts = [
            &time[..],
            &number,
            b"`C\x06\0ab",
            b"\x02\0i2\x02\0i3",
            b"\x01\0s",
            b"aC\x05\0m",
            b"\0\0",
        ];
        format.rest.extend(parts.concat());
        format
    }

    #[test]
    fn a_view_gets_other_columns() {
        use ColumnPlace::Present;
        let mut format = arranged();
        format.columns[0].data[14] = 9;
        let raw = create_database("Test", TIME).unwrap();
        let sortings = format.sortings().unwrap();
        let totals = (TOTALS, TYPE_TEXT_LIST, 0, format.totals().unwrap());
        let more = [
            ("$Collation1", TYPE_SORTING, 0, sortings[1].clone()),
            totals,
        ];
        let (raw, id) = add_with(&raw, "View", "", &format, &sortings[0], &more);
        let new = |order: Vec<ColumnPlace>| ViewFormulas {
            order: Some(order),
            ..Default::default()
        };
        let read = |raw: &[u8]| {
            let (found, design) = items(raw, id);
            let get = |name: &str| found.iter().find(|i| i.0 == name).map(|i| i.1.clone());
            let format = Format::read(&get(VIEW_FORMAT).unwrap()).unwrap();
            let combined = Combined::read(&get(FORMULA).unwrap()).unwrap();
            assert_eq!(Some(combined.columns), format.formulas());
            assert!(combined.names.starts_with(&format.stored_names()));
            let sortings: Vec<_> = (found.iter())
                .filter(|i| is_sorting(&i.0))
                .map(|i| i.1.clone())
                .collect();
            (format, design, sortings, get(TOTALS))
        };
        let names = |d: &ViewDesign| d.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>();

        let order = vec![
            Present(2),
            new_column("Subject \"S\" (width 20, descending)", "", ""),
            new_column("$1 \"T\" (width 3, sum)", "Num * 2", "Num = 2"),
            Present(0),
            Present(1),
        ];
        let changed = change(&raw, id, new(order)).unwrap();
        let (after, design, sortings, totals) = read(&changed);
        // A name that was given before is not used again.
        assert_eq!(names(&design), ["Num", "Subject", "$8", "Status", "$1"]);
        assert_eq!(after.head[LAST_NAME], 8);
        let hidden = |i: usize| {
            let formula = design.columns[i].hide_formula();
            formula.map(|f| f.unwrap().source(&Locale::us()))
        };
        assert_eq!(hidden(2).as_deref(), Some("Num = 2"));
        assert_eq!(hidden(4).as_deref(), Some("Num = 1"));
        let shared = design.columns[4].shared.as_ref();
        assert_eq!(shared.map(|s| &s.name[..]), Some("s"));
        assert_eq!(design.columns[3].shared, None);
        // The image of the third column is in front of that of the second one now.
        let is_there = |part: &[u8]| after.rest.windows(part.len()).any(|w| w == part);
        assert!(is_there(b"\x02\0i3\x02\0i2"));
        assert_eq!(sortings.len(), 2);
        assert_eq!(
            sorting_names(&sortings[0]).unwrap(),
            [&b"Subject"[..], b"Status"]
        );
        assert_eq!(sorting_names(&sortings[1]).unwrap(), [&b"$1"[..], b"Num"]);
        assert_eq!(
            totals.unwrap(),
            b"\x05\0\x01\0\x01\0\x01\0\x01\0\x01\x0010100"
        );

        // Without the column by which the view is also sorted after a click.
        let order = vec![Present(4), new_column("A (width 1)", "", "")];
        let changed = change(&changed, id, new(order)).unwrap();
        let (after, design, sortings, totals) = read(&changed);
        assert_eq!(names(&design), ["$1", "A"]);
        assert_eq!(sorting_names(&sortings[1]).unwrap(), [b"$1"]);
        assert_eq!(sorting_names(&sortings[0]).unwrap().len(), 0);
        assert_eq!((totals, hidden_of(&design)), (None, 1));
        let is_there = |part: &[u8]| after.rest.windows(part.len()).any(|w| w == part);
        assert!(is_there(b"\x02\0i2\x01\0saC") && !is_there(b"i3"));

        for (order, error) in [
            (vec![Present(9)], "only 2 columns"),
            (vec![Present(0), Present(0)], "given twice"),
            (vec![], "at least one"),
            (
                vec![Present(0), new_column("(width 1)", "", "")],
                "column 2: needs",
            ),
            (
                vec![Present(0), new_column("$1 (width 1)", "", "")],
                "has a formula",
            ),
            (
                vec![Present(1), new_column("a (width 1)", "1 + 2", "")],
                "free one",
            ),
            (
                vec![Present(1), new_column("B (width 1)", "@If(1", "")],
                "column 2",
            ),
            (
                vec![
                    Present(1),
                    new_column("B (width 1, shared column X)", "", ""),
                ],
                "shared",
            ),
        ] {
            let message = change(&changed, id, new(order)).unwrap_err().to_string();
            assert!(message.contains(error), "{message}");
        }
        // The name of a removed column is not used again, even if the view does not count.
        let mut format = arranged();
        format.head[LAST_NAME] = 0;
        let order = [Present(0), new_column("(width 1)", "1 + 2", "")];
        let shared = SharedColumns::default();
        format
            .arrange(&order, &shared, &Locale::us(), TIME)
            .unwrap();
        assert_eq!(format.columns[1].name, b"$2");

        // Something unknown at the end.
        let mut format = arranged();
        format.rest.push(1);
        assert!(format
            .arrange(&[Present(0)], &shared, &Locale::us(), TIME)
            .is_err());
    }

    fn hidden_of(design: &ViewDesign) -> usize {
        let columns = design.columns.iter();
        columns.filter(|c| c.hide_formula().is_some()).count()
    }
}

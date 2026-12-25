//! The `views` and `view` commands: rows from the stored index of a view, or
//! calculated ones.

use nsf_core::{
    replace_row_codes, Database, FieldKind, Formula, Locale, NoteClass, ResolvedNote, Timedate,
    ViewColumn, ViewDesign, ViewEntry, ViewIndex, ViewTotal, ViewValue,
};
use serde_json::{json, Value};

use crate::attachments::printable;
use crate::{export, field_value, fmt_time, parse_id, time_json, Reader};

/// A view or folder and what is known about its index.
pub struct Listed {
    note_id: u32,
    unid: String,
    /// Name and aliases, separated by `|`.
    title: String,
    is_folder: bool,
    /// Number of rows, and can they be outdated? `None` without an index.
    index: Result<Option<(usize, bool)>, String>,
}

/// All views and folders.
pub fn list(db: &Database) -> Result<Vec<Listed>, String> {
    let views = views(db)?.into_iter().map(|(note, title)| {
        let index = db.view_index(&note).and_then(|index| {
            let Some(index) = index else { return Ok(None) };
            let outdated = index.outdated || index.uses_time;
            Ok(Some((index.rows(0)?.len(), outdated)))
        });
        let bdb = db.bucket_descriptor_block().ok().flatten();
        let flags = field_value(db, bdb.as_ref(), &note, "$Flags");
        Listed {
            note_id: note.rrv_identifier,
            unid: note.header.unid_hex(),
            title,
            is_folder: flags.is_some_and(|flags| flags.contains('F')),
            index: index.map_err(|e| e.to_string()),
        }
    });
    Ok(views.collect())
}

impl Listed {
    pub fn failed(&self) -> bool {
        self.index.is_err()
    }

    pub fn line(&self) -> String {
        let state = match &self.index {
            Ok(Some((rows, false))) => format!("{rows} row(s)"),
            Ok(Some((rows, true))) => format!("{rows} row(s), may be outdated"),
            Ok(None) => "no stored index".into(),
            Err(e) => format!("NOT READ: {e}"),
        };
        let kind = if self.is_folder { "folder" } else { "view" };
        let title = printable(&self.title);
        format!("0x{:X}  {kind:6}  {title}  {state}", self.note_id)
    }

    pub fn json(&self) -> Value {
        let index = self.index.as_ref().ok().copied().flatten();
        json!({
            "note_id": format!("{:X}", self.note_id),
            "unid": self.unid,
            "title": self.title,
            "folder": self.is_folder,
            "rows": index.map(|(rows, _)| rows),
            "outdated": index.map(|(_, outdated)| outdated),
            "error": self.index.as_ref().err(),
        })
    }
}

/// One view with its rows.
pub struct Rows {
    note_id: u32,
    title: String,
    sorting: u16,
    sortings: u16,
    hierarchical: bool,
    columns: Vec<ViewColumn>,
    rows: Vec<nsf_core::ViewRow>,
    /// The time of the last update and whether rows can be outdated. `None` for
    /// calculated rows.
    stored: Option<(Timedate, bool)>,
    warnings: Vec<String>,
}

/// The rows of the view with this name, alias or note ID (`0x…`).
pub fn read(
    db: &Database,
    wanted: &str,
    sorting: u16,
    calculate: bool,
    reader: &Reader,
) -> Result<Rows, String> {
    let (note, title) = find(db, wanted)?;
    if calculate {
        return calculated(db, &note, title, sorting, reader);
    }
    let reason = match db.view_index(&note) {
        Ok(Some(index)) if sorting >= index.sortings || index.is_built(sorting) => {
            return stored(&index, &note, title, sorting)
        }
        Ok(Some(_)) => format!("Notes has not stored the rows in sorting {sorting} yet"),
        Ok(None) => "Notes has not stored the rows of this view".to_string(),
        Err(e) => format!("the stored rows cannot be read ({e})"),
    };
    let mut rows = calculated(db, &note, title, sorting, reader)
        .map_err(|e| format!("{reason}, and they cannot be calculated: {e}"))?;
    rows.warnings
        .insert(0, format!("{reason}; they are calculated"));
    Ok(rows)
}

fn stored(
    index: &ViewIndex,
    note: &ResolvedNote,
    title: String,
    sorting: u16,
) -> Result<Rows, String> {
    let reason = match (index.outdated, index.uses_time) {
        (true, _) => Some("documents or the view were changed later"),
        (false, true) => Some("the view depends on the current date or time"),
        (false, false) => None,
    };
    let mut rows = index.rows(sorting).map_err(|e| e.to_string())?;
    replace_row_codes(&mut rows);
    let outdated = reason.map(|reason| {
        format!(
            "the index is from {}, and {reason}; rows can be missing or outdated; --calculate \
             shows the current ones of a view",
            fmt_time(index.updated)
        )
    });
    Ok(Rows {
        note_id: note.rrv_identifier,
        title,
        sorting,
        sortings: index.sortings,
        hierarchical: index.hierarchical,
        columns: index.columns.clone(),
        rows,
        stored: Some((index.updated, reason.is_some())),
        warnings: outdated.into_iter().collect(),
    })
}

fn calculated(
    db: &Database,
    note: &ResolvedNote,
    title: String,
    sorting: u16,
    reader: &Reader,
) -> Result<Rows, String> {
    let settings = reader.settings()?;
    let view = db.calculate_view(note, sorting, &settings);
    let mut view = view.map_err(|e| e.to_string())?;
    replace_row_codes(&mut view.rows);
    let warnings = view.incomplete.iter().map(|(column, error)| {
        let name = &view.columns[*column].name;
        format!("column {name} is incomplete: {error}")
    });
    Ok(Rows {
        note_id: note.rrv_identifier,
        title,
        sorting,
        sortings: view.sortings,
        hierarchical: view.hierarchical,
        warnings: warnings.collect(),
        columns: view.columns,
        rows: view.rows,
        stored: None,
    })
}

impl Rows {
    /// A line with the column titles and one per row, separated by tabs.
    pub fn text(&self) -> String {
        let columns = &self.columns;
        let shown: Vec<usize> = (0..columns.len()).filter(|&i| !columns[i].hidden).collect();
        let mut out = "Position\tNote".to_owned();
        for &i in &shown {
            let title = match columns[i].title.trim() {
                "" => &columns[i].name,
                title => title,
            };
            out += &format!("\t{}", printable(title));
        }
        out.push('\n');
        for row in &self.rows {
            out += &position(&row.position);
            out += &match &row.entry {
                ViewEntry::Document { note_id, .. } => format!("\t0x{note_id:X}"),
                ViewEntry::Category => "\t".into(),
                ViewEntry::MissingParent { .. } => "\tmissing".into(),
                ViewEntry::Total => "\ttotal".into(),
            };
            for &i in &shown {
                let value = row.values[i].as_ref().map(value_text).unwrap_or_default();
                out += &format!("\t{}", printable(&value.replace('\n', " ")));
            }
            out.push('\n');
        }
        out
    }

    pub fn json(&self) -> Value {
        let rows = self.rows.iter().map(|row| {
            let (kind, note_id, unid) = match &row.entry {
                ViewEntry::Document { note_id, unid } => {
                    ("document", Some(format!("{note_id:X}")), Some(unid))
                }
                ViewEntry::MissingParent { note_id, unid } => {
                    ("missing_parent", Some(format!("{note_id:X}")), Some(unid))
                }
                ViewEntry::Category => ("category", None, None),
                ViewEntry::Total => ("total", None, None),
            };
            let values = row.values.iter();
            let values = values.map(|v| v.as_ref().map_or(Value::Null, value_json));
            json!({
                "position": position(&row.position),
                "kind": kind,
                "note_id": note_id,
                "unid": unid,
                "values": values.collect::<Vec<_>>(),
            })
        });
        json!({
            "note_id": format!("{:X}", self.note_id),
            "title": self.title,
            "hierarchical": self.hierarchical,
            "sorting": self.sorting,
            "sortings": self.sortings,
            "calculated": self.stored.is_none(),
            "updated": self.stored.and_then(|(updated, _)| time_json(updated)),
            "outdated": self.stored.map(|(_, outdated)| outdated),
            "warnings": self.warnings,
            "columns": self.columns,
            "rows": rows.collect::<Vec<_>>(),
        })
    }

    /// What users should know before they rely on the rows.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
}

/// The design of the view with this name, alias or note ID.
pub struct Design {
    note_id: u32,
    title: String,
    design: ViewDesign,
}

pub fn design(db: &Database, wanted: &str) -> Result<Design, String> {
    let (note, title) = find(db, wanted)?;
    let design = db.view_design(&note).map_err(|e| e.to_string())?;
    Ok(Design {
        note_id: note.rrv_identifier,
        title,
        design: design.ok_or("the note has no design of a view")?,
    })
}

type Compiled = nsf_core::Result<Formula>;

/// The source text of a formula as Notes shows it to users in the USA.
fn source(formula: &Compiled, selects: bool) -> Result<String, String> {
    let formula = formula.as_ref().map_err(|e| e.to_string())?;
    let us = Locale::us();
    Ok(match selects {
        true => formula.selection_source(&us),
        false => formula.source(&us),
    })
}

fn source_text(formula: &Compiled, selects: bool) -> String {
    let text = source(formula, selects).unwrap_or_else(|e| format!("NOT READ: {e}"));
    // Tabs are common in formulas and harmless.
    let line = |line: &str| {
        line.split('\t')
            .map(printable)
            .collect::<Vec<_>>()
            .join("\t")
    };
    let lines = text.lines().map(|text| format!("    {}", line(text)));
    lines.collect::<Vec<_>>().join("\n")
}

fn total_label(total: ViewTotal) -> &'static str {
    match total {
        ViewTotal::Sum => "sum",
        ViewTotal::AveragePerChild => "average per child",
        ViewTotal::PercentOfAll => "percent of all",
        ViewTotal::PercentOfParent => "percent of parent",
        ViewTotal::AveragePerDocument => "average per document",
    }
}

/// The selection and, for each column, its properties and formula.
pub fn design_text(design: &ViewDesign) -> String {
    let hierarchical = if design.hierarchical { "yes" } else { "no" };
    let mut out = format!("responses in a hierarchy: {hierarchical}\n");
    if let Some(selection) = &design.selection {
        out += &format!("selection:\n{}\n", source_text(selection, true));
    }
    for (i, column) in design.columns.iter().enumerate() {
        let mut line = format!("column {}: {}", i + 1, printable(&column.name));
        if !column.title.trim().is_empty() {
            line += &format!(" \"{}\"", printable(column.title.trim()));
        }
        let mut properties = Vec::new();
        if let Some(sort) = column.sort {
            properties.push(if sort.descending {
                "descending"
            } else {
                "ascending"
            });
            if sort.category {
                properties.push("category");
            }
        }
        if column.hidden {
            properties.push("hidden");
        }
        if column.responses_only {
            properties.push("responses only");
        }
        properties.extend(column.total.map(total_label));
        if !properties.is_empty() {
            line += &format!(" ({})", properties.join(", "));
        }
        out += &format!("{line}\n");
        if let Some(formula) = column.formula() {
            out += &format!("{}\n", source_text(&formula, false));
        } else if let Some(constant) = &column.constant {
            out += &format!("    constant: {}\n", printable(&value_text(constant)));
        }
        if let Some(formula) = column.hide_formula() {
            out += &format!("  hidden when:\n{}\n", source_text(&formula, false));
        }
    }
    out
}

impl Design {
    pub fn text(&self) -> String {
        let title = printable(&self.title);
        format!(
            "0x{:X}  {title}\n{}",
            self.note_id,
            design_text(&self.design)
        )
    }

    pub fn json(&self) -> Value {
        let columns = self.design.columns.iter().map(|column| {
            let formula = column.formula();
            let formula = formula.as_ref().map(|f| source(f, false));
            let hidden = column.hide_formula();
            let hidden = hidden.as_ref().map(|f| source(f, false));
            json!({
                "name": column.name,
                "title": column.title,
                "hidden": column.hidden,
                "sort": column.sort.map(|s| if s.descending { "descending" } else { "ascending" }),
                "category": column.sort.is_some_and(|s| s.category),
                "responses_only": column.responses_only,
                "total": column.total,
                "formula": formula.as_ref().and_then(|f| f.as_ref().ok()),
                "error": formula.as_ref().and_then(|f| f.as_ref().err()),
                "constant": column.constant.as_ref().map(value_json),
                "hide_formula": hidden.as_ref().and_then(|f| f.as_ref().ok()),
                "hide_error": hidden.as_ref().and_then(|f| f.as_ref().err()),
            })
        });
        let selection = self.design.selection.as_ref().map(|s| source(s, true));
        json!({
            "note_id": format!("{:X}", self.note_id),
            "title": self.title,
            "hierarchical": self.design.hierarchical,
            "selection": selection.as_ref().and_then(|s| s.as_ref().ok()),
            "error": selection.as_ref().and_then(|s| s.as_ref().err()),
            "columns": columns.collect::<Vec<_>>(),
        })
    }
}

fn position(numbers: &[u32]) -> String {
    let numbers: Vec<_> = numbers.iter().map(u32::to_string).collect();
    numbers.join(".")
}

/// High byte of the type of numbers and lists of numbers.
const NUMBER_CLASS: u8 = 3;

fn value_text(value: &ViewValue) -> String {
    if value.is_error() {
        return "(error)".into();
    }
    if value.is_unavailable() {
        return String::new();
    }
    let text = value.item().render(FieldKind::Unknown);
    // Notes stores an infinite number, alone or in a list, for some impossible
    // calculations, and shows an error.
    if text == "inf" && value.as_bytes().get(1) == Some(&NUMBER_CLASS) {
        return "(error)".into();
    }
    text
}

fn value_json(value: &ViewValue) -> Value {
    if value.is_error() || value.is_unavailable() {
        return Value::Null;
    }
    match export::export_value(&value.item(), FieldKind::Unknown) {
        // Number lists, for example, have no form of their own yet.
        Value::Null => json!(value_text(value)),
        known => known,
    }
}

fn views(db: &Database) -> Result<Vec<(ResolvedNote, String)>, String> {
    let bdb = db.bucket_descriptor_block().map_err(|e| e.to_string())?;
    let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
    let is_view = |n: &ResolvedNote| {
        n.header.note_class.0 & !DEFAULT_ELEMENT == NoteClass::VIEW
            && !n.header.is_likely_deletion_stub()
    };
    let views = notes.into_iter().filter(is_view).map(|note| {
        let title = field_value(db, bdb.as_ref(), &note, "$TITLE");
        (note, title.unwrap_or_default())
    });
    Ok(views.collect())
}

/// Bit in the class of the element that Notes uses by default.
const DEFAULT_ELEMENT: u16 = 0x8000;

fn find(db: &Database, wanted: &str) -> Result<(ResolvedNote, String), String> {
    if wanted.starts_with("0x") || wanted.starts_with("0X") {
        // Also elements that are not views but have an index.
        let id = parse_id(wanted)?;
        let bdb = db.bucket_descriptor_block().map_err(|e| e.to_string())?;
        let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
        let note = notes.into_iter().find(|n| n.rrv_identifier == id);
        let note = note.ok_or_else(|| format!("note 0x{id:X} not found"))?;
        let title = field_value(db, bdb.as_ref(), &note, "$TITLE");
        return Ok((note, title.unwrap_or_default()));
    }
    let wanted = wanted.trim().to_lowercase();
    let mut found = views(db)?;
    found.retain(|(_, title)| {
        let title = title.to_lowercase();
        title == wanted || title.split('|').any(|name| name.trim() == wanted)
    });
    let ids: Vec<_> = found
        .iter()
        .map(|(note, _)| format!("0x{:X}", note.rrv_identifier))
        .collect();
    match found.len() {
        0 => Err("there is no view or folder with this name; `views` lists them".into()),
        1 => Ok(found.remove(0)),
        _ => Err(format!(
            "several have this name, use a note ID: {}",
            ids.join(", ")
        )),
    }
}

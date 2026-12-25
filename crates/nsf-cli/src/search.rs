//! Documents that fit a formula, with the values of others.

use nsf_core::{Database, Formula, Locale, Settings, Value, ViewValue};
use serde_json::json;

use crate::attachments::printable;
use crate::csv::Table;
use crate::export::time_entry;

pub struct Found {
    /// The titles, or else the formulas as the user wrote them.
    columns: Vec<String>,
    documents: Vec<Document>,
    pub warnings: Vec<String>,
    /// Number of documents, also of those that are left out.
    pub total: usize,
}

struct Document {
    note_id: u32,
    unid: String,
    values: Vec<Option<Value>>,
}

pub fn search(
    db: &Database,
    formula: &str,
    columns: &[String],
    settings: &Settings,
) -> Result<Found, String> {
    search_page(db, formula, columns, settings, 0, usize::MAX)
}

/// Without the first `offset` documents, and at most `limit`.
pub fn search_page(
    db: &Database,
    formula: &str,
    columns: &[String],
    settings: &Settings,
    offset: usize,
    limit: usize,
) -> Result<Found, String> {
    let parse = |text: &str| {
        let formula = Formula::parse(text, &settings.locale);
        formula.map_err(|e| format!("the formula '{text}' is wrong: {e}"))
    };
    let formula = parse(formula)?;
    let columns = match columns {
        [] => vec!["Form".to_owned()],
        columns => columns.to_vec(),
    };
    // `TITLE := FORMULA` alone would be no formula, as it has no value.
    let titled = |column: &String| match (parse(column), column.split_once(":=")) {
        (Err(e), Some((title, formula))) => match parse(formula) {
            Ok(formula) => Ok((title.trim().to_owned(), formula)),
            Err(_) => Err(e),
        },
        (formula, _) => Ok((column.clone(), formula?)),
    };
    let columns = columns.iter().map(titled);
    let columns = columns.collect::<Result<Vec<_>, String>>()?;
    let (columns, parsed): (Vec<_>, Vec<_>) = columns.into_iter().unzip();
    let mut warnings: Vec<Option<String>> = vec![None; columns.len()];
    let notes = db.search(&formula, settings).map_err(|e| e.to_string())?;
    let documents = notes.iter().skip(offset).take(limit).map(|note| {
        let values = parsed.iter().enumerate().map(|(i, column)| {
            match db.evaluate(note, column, settings) {
                Ok(value) => Some(value),
                Err(e) => {
                    let text = format!("column '{}' is incomplete: {e}", columns[i]);
                    warnings[i].get_or_insert(text);
                    None
                }
            }
        });
        Document {
            note_id: note.rrv_identifier,
            unid: note.header.unid_hex(),
            values: values.collect(),
        }
    });
    let documents = documents.collect();
    Ok(Found {
        columns,
        documents,
        total: notes.len(),
        warnings: warnings.into_iter().flatten().collect(),
    })
}

impl Found {
    /// A line with the columns and one per document, separated by tabs.
    pub fn text(&self) -> String {
        let mut out = "Note".to_owned();
        for column in &self.columns {
            out += &format!("\t{}", printable(column));
        }
        out.push('\n');
        for document in &self.documents {
            out += &format!("0x{:X}", document.note_id);
            for value in &document.values {
                let text = value.as_ref().map(text).unwrap_or_default();
                out += &format!("\t{}", printable(&text.replace('\n', " ")));
            }
            out.push('\n');
        }
        out
    }

    pub fn table<'a>(&self, locale: &'a Locale) -> Table<'a> {
        let titles = ["Note"]
            .into_iter()
            .chain(self.columns.iter().map(|c| &c[..]));
        let mut table = Table::new(locale, &titles.collect::<Vec<_>>());
        for document in &self.documents {
            table.row(document.note_id, document.values.iter().map(Option::as_ref));
        }
        table
    }

    pub fn json(&self) -> serde_json::Value {
        let documents = self.documents.iter().map(|document| {
            let values = document.values.iter();
            let values = values.map(|v| v.as_ref().map_or(json!(null), value_json));
            json!({
                "note_id": format!("{:X}", document.note_id),
                "unid": document.unid,
                "values": values.collect::<Vec<_>>(),
            })
        });
        json!({
            "columns": self.columns,
            "warnings": self.warnings,
            "documents": documents.collect::<Vec<_>>(),
        })
    }
}

/// As the rows of a view are shown.
fn text(value: &Value) -> String {
    let value = ViewValue::new(value);
    value.as_ref().map(ViewValue::text).unwrap_or_default()
}

/// A list only if there are several values, and `null` for errors.
fn value_json(value: &Value) -> serde_json::Value {
    let mut values: Vec<_> = match value {
        Value::Text(texts) => texts.iter().map(|t| json!(t)).collect(),
        Value::Number(numbers) => numbers.iter().map(|n| json!(n)).collect(),
        Value::Time(times) => times.iter().map(time_entry).collect(),
        _ => return json!(null),
    };
    match values.len() {
        1 => values.remove(0),
        _ => json!(values),
    }
}

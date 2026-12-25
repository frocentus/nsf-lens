//! Design elements as text, as `nsf-lens design` writes them to files.

use crate::design::{CodeLanguage, DesignCode, DesignSource};
use crate::view::{ColumnAlignment, ViewColumn, ViewDesign, ViewTotal};
use crate::{Formula, Locale, Result};

impl DesignSource {
    /// Everything in the element that is text, in sections. Views and folders
    /// need their [`ViewDesign`] for the selection and the columns. Formulas are
    /// written with the regional settings of the USA.
    pub fn text(&self, view: Option<&ViewDesign>) -> String {
        text(self, view.map(view_text).as_deref())
    }
}

impl ViewDesign {
    /// The selection and, for each column, its properties and formula.
    pub fn text(&self) -> String {
        view_text(self)
    }
}

fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect()
}

fn source_text(formula: &Result<Formula>, selects: bool) -> String {
    let text = match formula {
        Ok(formula) if selects => formula.selection_source(&Locale::us()),
        Ok(formula) => formula.source(&Locale::us()),
        Err(e) => format!("NOT READ: {e}"),
    };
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

fn view_text(design: &ViewDesign) -> String {
    let hierarchical = if design.hierarchical { "yes" } else { "no" };
    let mut out = format!("responses in a hierarchy: {hierarchical}\n");
    if let Some(selection) = &design.selection {
        out += &format!("selection:\n{}\n", source_text(selection, true));
    }
    for (i, column) in design.columns.iter().enumerate() {
        out += &format!("column {}: {}\n", i + 1, heading_of_column(column));
        if let Some(formula) = column.formula() {
            out += &format!("{}\n", source_text(&formula, false));
        } else if let Some(constant) = &column.constant {
            out += &format!("    constant: {}\n", printable(&constant.text()));
        }
        if let Some(formula) = column.hide_formula() {
            out += &format!("  hidden when:\n{}\n", source_text(&formula, false));
        }
    }
    out
}

/// Name, title and properties of a column.
fn heading_of_column(column: &ViewColumn) -> String {
    let mut line = printable(&column.name);
    if !column.title.trim().is_empty() {
        line += &format!(" \"{}\"", printable(column.title.trim()));
    }
    let width = format!("width {}", f64::from(column.width) / 8.0);
    let mut properties = vec![&width[..]];
    if let Some(sort) = column.sort {
        properties.push(match sort.descending {
            true => "descending",
            false => "ascending",
        });
        if sort.category {
            properties.push("category");
        }
    }
    let mut add = |is_set: bool, name| {
        if is_set {
            properties.push(name);
        }
    };
    add(column.click_ascending, "click ascending");
    add(column.click_descending, "click descending");
    add(column.hidden, "hidden");
    add(column.responses_only, "responses only");
    add(column.separate_values, "separate values");
    add(column.alignment == ColumnAlignment::Right, "right");
    add(column.alignment == ColumnAlignment::Center, "centered");
    properties.extend(column.total.map(total_label));
    let shared = column.shared.as_deref().map(printable);
    let shared = shared.map(|name| format!("shared column {name}"));
    properties.extend(shared.as_deref());
    format!("{line} ({})", properties.join(", "))
}

impl DesignCode {
    /// Its place, event and language, as in the text of the element.
    pub fn heading(&self) -> String {
        heading(self)
    }
}

fn heading(code: &DesignCode) -> String {
    let language = match code.language {
        CodeLanguage::Formula => "formula",
        CodeLanguage::LotusScript => "LotusScript",
        CodeLanguage::JavaScript => "JavaScript",
        CodeLanguage::ServerJavaScript => "server JavaScript",
        CodeLanguage::SimpleAction => "simple action",
    };
    let place = [code.place.as_str(), code.event.as_str()];
    let place: Vec<&str> = place.into_iter().filter(|p| !p.is_empty()).collect();
    match place.as_slice() {
        [] => language.to_owned(),
        place => format!("{} ({language})", one_line(&place.join(", "))),
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Everything that is text in an element, in sections.
fn text(element: &DesignSource, columns: Option<&str>) -> String {
    let mut out = format!("title: {}\n", one_line(&element.title));
    let aliases = element.aliases.iter().filter(|a| **a != element.title);
    for alias in aliases {
        out += &format!("alias: {}\n", one_line(alias));
    }
    if !element.comment.is_empty() {
        out += &format!("comment: {}\n", one_line(&element.comment));
    }
    let mut section = |heading: &str, text: &str| {
        out += &format!("\n---- {heading} ----\n{}\n", text.trim_end());
    };
    if let Some(columns) = columns {
        section("columns", columns);
    }
    if !element.text.is_empty() {
        section("text", &element.text);
    }
    if !element.fields.is_empty() {
        let mut fields = String::new();
        for field in &element.fields {
            fields += &format!("{}: {}, {}\n", field.name, field.data_type, field.editing);
            if !field.description.is_empty() {
                fields += &format!("    description: {}\n", one_line(&field.description));
            }
            for choice in &field.choices {
                fields += &format!("    choice: {}\n", one_line(choice));
            }
        }
        section("fields", &fields);
    }
    for code in &element.codes {
        section(&heading(code), &code.source);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings() {
        let heading = |place: &str, event: &str| {
            heading(&DesignCode {
                place: place.into(),
                event: event.into(),
                language: CodeLanguage::Formula,
                source: String::new(),
                location: None,
            })
        };
        let expected = "field A, default value (formula)";
        assert_eq!(heading("field A", "default value"), expected);
        assert_eq!(heading("", "window title"), "window title (formula)");
        assert_eq!(heading("action A\nB", ""), "action A B (formula)");
        assert_eq!(heading("", ""), "formula");
    }
}

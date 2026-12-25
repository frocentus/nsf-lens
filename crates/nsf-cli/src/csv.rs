//! Tables for spreadsheets.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use nsf_core::{Locale, TimeEntry, Value};

/// Rows of cells as a CSV file (RFC 4180) in UTF-8. Its mark at the start tells
/// Excel the encoding.
pub struct Table<'a> {
    locale: &'a Locale,
    text: String,
}

impl<'a> Table<'a> {
    /// `titles` are those of the columns.
    pub fn new<S: AsRef<str>>(locale: &'a Locale, titles: &[S]) -> Self {
        let mut table = Self {
            locale,
            text: "\u{FEFF}".into(),
        };
        table.line(titles.iter().map(|t| t.as_ref().trim().to_owned()));
        table
    }

    /// Adds a document with its values.
    pub fn row<'v>(&mut self, note_id: u32, values: impl Iterator<Item = Option<&'v Value>>) {
        let values = values.map(|v| v.map(|v| cell(v, self.locale)).unwrap_or_default());
        let cells = [format!("0x{note_id:X}")].into_iter().chain(values);
        self.line(cells.collect::<Vec<_>>().into_iter());
    }

    fn line(&mut self, cells: impl Iterator<Item = String>) {
        // What Excel expects where numbers have a decimal comma.
        let separator = if self.locale.decimal == ',' { ';' } else { ',' };
        let special = [separator, '"', '\n', '\r'];
        for (i, cell) in cells.enumerate() {
            if i > 0 {
                self.text.push(separator);
            }
            if cell.contains(special) || cell.trim() != cell {
                self.text += &format!("\"{}\"", cell.replace('"', "\"\""));
            } else {
                self.text += &cell;
            }
        }
        self.text += "\r\n";
    }

    /// Writes the file, which must not exist yet.
    pub fn write(self, path: &Path) -> Result<(), String> {
        let file = OpenOptions::new().write(true).create_new(true).open(path);
        file.and_then(|mut file| file.write_all(self.text.as_bytes()))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

/// Several values are in one cell. Errors and missing values leave it empty.
fn cell(value: &Value, locale: &Locale) -> String {
    let number = |n: &f64| match n.is_finite() {
        true => n.to_string().replace('.', &locale.decimal.to_string()),
        false => String::new(),
    };
    let time = |entry: &TimeEntry| match entry {
        TimeEntry::One(time) => locale.sortable_time(*time),
        TimeEntry::Range(from, to) => {
            let [from, to] = [from, to].map(|t| locale.sortable_time(*t));
            format!("{from} - {to}")
        }
    };
    let cells: Vec<String> = match value {
        Value::Text(texts) => texts.clone(),
        Value::Number(numbers) => numbers.iter().map(number).collect(),
        Value::Time(times) => times.iter().map(time).collect(),
        _ => Vec::new(),
    };
    cells.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_written_for_the_region() {
        let time = nsf_core::Timedate::from_iso8601("2026-07-01T10:30:00Z").unwrap();
        let day = nsf_core::Timedate::from_iso8601("2026-12-24").unwrap();
        let values = [
            Value::text("a;\"b\"\nc"),
            Value::text(" x"),
            Value::Number(vec![1.5, -2.0]),
            Value::Number(vec![f64::INFINITY]),
            Value::time(time),
            Value::time(day),
            Value::text("ä, ö"),
        ];
        let table = |locale: &Locale| {
            let mut table = Table::new(locale, &["Note", "A"]);
            table.row(0x8FA, values.iter().map(Some).chain([None]));
            table.text
        };
        assert_eq!(
            table(&Locale::german()),
            "\u{FEFF}Note;A\r\n0x8FA;\"a;\"\"b\"\"\nc\";\" x\";\"1,5; -2\";;\
             2026-07-01 12:30:00;2026-12-24;ä, ö;\r\n"
        );
        assert_eq!(
            table(&Locale::us()),
            "\u{FEFF}Note,A\r\n0x8FA,\"a;\"\"b\"\"\nc\",\" x\",1.5; -2,,\
             2026-07-01 10:30:00,2026-12-24,\"ä, ö\",\r\n"
        );
    }
}

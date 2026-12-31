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
        table.line(
            titles
                .iter()
                .map(|t| plain_text(t.as_ref().trim().to_owned())),
        );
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
            if cell.contains(special) || cell.starts_with('\'') || cell.trim() != cell {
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

/// A text from the database that a spreadsheet must not run as a formula: it gets
/// a `'` in front if it starts like one.
fn plain_text(text: String) -> String {
    let is_break = text.starts_with(['\t', '\r']);
    if is_break || text.trim_start().starts_with(['=', '+', '-', '@']) {
        return format!("'{text}");
    }
    text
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
        Value::Text(texts) => return plain_text(texts.join("; ")),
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
    fn texts_are_no_formulas_for_excel() {
        let values = [
            Value::text("=1+1"),
            Value::text("+49 30"),
            Value::text("-5"),
            Value::text("@SUM(A1)"),
            Value::text("\t=1"),
            Value::text("\rx"),
            Value::text(" =\"a\""),
            Value::Text(vec!["=1".into(), "b".into()]),
            Value::text("a=b"),
            Value::Number(vec![-1.5]),
            Value::Number(vec![-5.0]),
        ];
        let german = Locale::german();
        let mut table = Table::new(&german, &["Note", "=A1", " -B", "C-D"]);
        table.row(0x8FA, values.iter().map(Some));
        assert_eq!(
            table.text,
            "\u{FEFF}Note;\"'=A1\";\"'-B\";C-D\r\n\
             0x8FA;\"'=1+1\";\"'+49 30\";\"'-5\";\"'@SUM(A1)\";\"'\t=1\";\"'\rx\";\
             \"' =\"\"a\"\"\";\"'=1; b\";a=b;-1,5;-5\r\n"
        );
    }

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

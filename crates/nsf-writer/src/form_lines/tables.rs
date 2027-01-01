//! The tables in the text of a form or page.

use std::collections::BTreeMap;
use std::ops::Range;

use nsf_core::{
    is_style_name, is_table_line, read_marks, set_html, CellParts, CellStyle, DesignSource,
    DesignTable, RowText, TableColumn, TableLook, CELL_HTML, CELL_LOOKS, FRAME, FRAME_IMAGE,
    HEIGHT, HTML_ID, MORE, PREFIX, ROW_TEXTS, TABLE_HTML, TIMER, WHOLE,
};

use super::buttons::record;
use super::plan::{Plan, CELLS};
use super::styles::Faces;
use super::*;

pub(super) const HEADING: &str = "---- tables ----";
pub(super) const TEXT_HEADING: &str = "---- text ----";
/// Those that can also come after it.
pub(super) const OTHERS: [&str; 6] = [
    "---- fields ----",
    "---- buttons ----",
    "---- images ----",
    "---- embedded elements ----",
    "---- hotspots ----",
    "---- sections ----",
];
pub(super) const BEGUN: &str = "[table ";
pub(super) const END_LINE: &str = "[end of table]";
pub(super) const TABLES: [u16; 2] = [0xA3, 0xCF];
pub(super) const TABLE_ENDS: [u16; 2] = [0xA5, 0xD1];
/// The records around the first ones of a table.
pub(super) const AROUND: [u8; 4] = [1, 0, 0xFB, 0xFF];
/// The first ones, in this order.
pub(super) const FIRST: [u16; 5] = [PREFIX, MORE, FRAME, FRAME_IMAGE, TABLE_HTML];
/// Of columns in percent together, if the others need all of the table.
const LEAST: u32 = 1440;
/// How many columns a cell covers.
const SPAN: usize = 13;
const USUAL_FONT: &str = "sans-serif 10";
const TAB_FONT: &str = "tab font";
const COLUMNS: &str = "columns";

type Outcome<T> = std::result::Result<T, String>;

/// What is different in a table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableChange {
    /// Its number in [`DesignSource::tables`].
    pub number: usize,
    pub name: String,
    /// The width and the options, for [`TableLook::set_words`].
    pub words: Option<String>,
    /// The others, as [`DesignTable::lines`] has them. An empty value is the usual one.
    pub lines: Vec<(String, String)>,
}

impl TableChange {
    fn line(&self, key: &str) -> Option<&str> {
        let mut lines = self.lines.iter().filter(|l| l.0 == key);
        lines.next().map(|l| &l.1[..])
    }

    fn font(&self) -> Option<FontStyle> {
        FontStyle::parse(self.line(TAB_FONT)?).ok()
    }
}

/// What a line below a table is about.
enum Key<'k> {
    /// The columns, the font of the tabs, or for [`TableLook::set`].
    Table(&'k str),
    Row(u8, RowText),
    /// An attribute for HTML, with the numbers of the row and the column.
    Cell([u8; 2], &'k str),
}

impl<'k> Key<'k> {
    fn parse(key: &'k str) -> Option<Self> {
        let number = |text: &str| text.parse::<u8>().ok()?.checked_sub(1);
        if let Some((row, kind)) = key.strip_prefix("row ").and_then(|r| r.split_once(' ')) {
            if let Some(row) = number(row) {
                let kind = RowText::ALL.iter().find(|k| k.0 == kind)?;
                return Some(Self::Row(row, kind.1));
            }
        }
        if let Some((place, key)) = key.strip_prefix("cell ").and_then(|r| r.split_once(' ')) {
            let (row, column) = place.split_once(',')?;
            let is_known = key.starts_with("HTML ") && TableLook::keys().any(|k| k == key);
            return is_known.then_some(Self::Cell([number(row)?, number(column)?], key));
        }
        let mut keys = TableLook::keys().chain([COLUMNS, TAB_FONT]);
        keys.any(|k| k == key).then_some(Self::Table(key))
    }
}

/// A table in the section `tables`, with the lines below it.
struct Entry<'a> {
    name: &'a str,
    words: &'a str,
    lines: Vec<(&'a str, &'a str)>,
}

fn entries(text: &str) -> Outcome<Vec<Entry<'_>>> {
    let mut out: Vec<Entry<'_>> = Vec::new();
    for line in text.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
        let parts = line.trim_start().split_once(':');
        let is_below = line.starts_with([' ', '\t']);
        match (is_below, parts, out.last_mut()) {
            (true, _, None) => return Err(format!("'{}' belongs to no table", line.trim())),
            (true, Some((key, value)), Some(table)) => {
                let (key, value) = (key.trim_end(), value.trim());
                let name = table.name;
                if Key::parse(key).is_none() {
                    let keys = [COLUMNS, TAB_FONT].into_iter().chain(TableLook::keys());
                    return Err(format!(
                        "'{}' cannot be added to the table {name}: possible are lines with {}, \
                         'row 1 name', 'row 1 label', and such as 'cell 1,2 {HTML_ID}'",
                        line.trim(),
                        keys.collect::<Vec<_>>().join(", ")
                    ));
                }
                if table.lines.iter().any(|l| l.0 == key) {
                    return Err(format!("the table {name} has two lines with '{key}'"));
                }
                table.lines.push((key, value));
            }
            (false, Some((name, words)), _) => {
                if out.iter().any(|t| t.name == name) {
                    return Err(format!("the table {name} is there twice"));
                }
                out.push(Entry {
                    name,
                    words: words.trim(),
                    lines: Vec::new(),
                });
            }
            (_, None, _) => {
                return Err(format!(
                    "'{}' is no line of a table; an example is 't1: fixed width'",
                    line.trim()
                ))
            }
        }
    }
    Ok(out)
}

/// Where the name is in a line that begins a table, which can have a paragraph style.
pub(super) fn begun(line: &str) -> Option<Range<usize>> {
    let (text, marks) = read_marks(line);
    if !is_table_line(text.trim()) || marks.iter().any(|m| m.0 > 0) {
        return None;
    }
    let start = line.find(BEGUN)? + BEGUN.len();
    Some(start..line.trim_end().len() - 1)
}

pub(crate) fn begins_table(line: &str) -> bool {
    begun(line).is_some()
}

/// Whether a line that begins or ends a table got something else.
pub(super) fn is_mixed(source: &DesignSource, line: &str) -> bool {
    let (text, _) = read_marks(line);
    let text = text.trim();
    if begun(line).is_some() || is_table_line(text) || source.text.contains(text) {
        return false;
    }
    let names = source.tables.iter().map(|t| format!("{BEGUN}{}]", t.name));
    names
        .chain([END_LINE.to_owned()])
        .any(|l| text.contains(&l))
}

pub(super) fn mixed(line: &str) -> String {
    format!("'{line}': the lines '[table …]' and '[end of table]' can have nothing else")
}

/// Whether tables without an ID get this name.
fn is_given(name: &str) -> bool {
    let number = name.strip_prefix('t');
    number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Takes the section `tables` out of a text and finds what is different in it. The
/// lines of the rest have the names that the tables have now.
pub(crate) fn take_tables(
    source: &DesignSource,
    text: &str,
) -> Outcome<(String, Vec<TableChange>)> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let text_start = lines.iter().position(|l| *l == TEXT_HEADING);
    let end = lines.iter().rposition(|l| *l == HEADING);
    let end = end.filter(|e| text_start.map_or(true, |s| s < *e));
    let all = lines[..end.unwrap_or(lines.len())].iter();
    let names: Vec<&str> = all.filter_map(|l| Some(&l[begun(l)?])).collect();
    if source.tables.is_empty() {
        // Without tables, such a line can be a text.
        return match (names.is_empty(), end) {
            (true, Some(_)) => Err(format!("'{HEADING}': the text has no tables")),
            _ => Ok((text.to_owned(), Vec::new())),
        };
    }
    let Some(end) = end else {
        return Err(match names.is_empty() {
            true => "the tables are missing: this text comes from an older version, so export it \
                     again"
                .into(),
            false => format!("the line '{HEADING}' is missing"),
        });
    };
    if let Some(line) = lines[..end].iter().find(|l| is_mixed(source, l)) {
        return Err(mixed(line));
    }
    let after = lines[end + 1..].iter().position(|l| OTHERS.contains(l));
    let after = after.map_or(lines.len(), |n| end + 1 + n);
    let section = lines[end + 1..after].join("\n");
    let entries = entries(&section)?;
    // New ones are only there together with all that are present, by their own names.
    let has_new = names.len() > source.tables.len();
    let is_own = |name: &str| !has_new || source.tables.iter().any(|t| t.name == name);
    let names: Vec<&str> = names.into_iter().filter(|n| is_own(n)).collect();
    if names.len() < source.tables.len() {
        let gone = source.tables.iter().find(|t| !names.contains(&&t.name[..]));
        let gone = gone.map_or("", |t| &t.name);
        return Err(format!("the table {gone} is missing in the text"));
    }
    if let Some(entry) = entries.iter().find(|e| !names.contains(&e.name)) {
        let name = entry.name;
        return Err(format!(
            "the section 'text' has no line '[table {name}]' for the table {name}"
        ));
    }
    let mut out = Vec::new();
    for (number, (table, name)) in source.tables.iter().zip(&names).enumerate() {
        let entry = entries.iter().find(|e| e.name == *name);
        let entry = entry.ok_or_else(|| {
            format!("[table {name}]: the section 'tables' has no line for this table")
        })?;
        out.extend(change(number, table, entry)?);
    }
    let mut own = source.tables.iter();
    let rest = lines[..end].iter().map(|line| match begun(line) {
        Some(place) if is_own(&line[place.clone()]) => {
            let own = own.next().map_or("", |t| &t.name);
            [&line[..place.start], own, &line[place.end..]].concat()
        }
        _ => (*line).to_owned(),
    });
    let others = lines[after..].iter().map(|l| (*l).to_owned());
    let mut rest = rest.chain(others).collect::<Vec<_>>().join("\n");
    rest.truncate(rest.trim_end().len());
    Ok((rest, out))
}

fn change(number: usize, table: &DesignTable, entry: &Entry<'_>) -> Outcome<Option<TableChange>> {
    let name = &table.name;
    let mut out = TableChange {
        number,
        name: name.clone(),
        ..TableChange::default()
    };
    if entry.words != table.look.words() {
        out.words = Some(entry.words.to_owned());
    }
    let old = table.lines();
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    for (key, value) in &entry.lines {
        let old = old.iter().find(|l| l.0 == *key);
        if old.map_or(true, |l| one_line(&l.1) != one_line(value)) {
            out.lines.push(((*key).to_owned(), (*value).to_owned()));
        }
    }
    let is_there = |key: &str| entry.lines.iter().any(|l| l.0 == key);
    let gone = old.iter().filter(|l| !is_there(&l.0));
    out.lines.extend(gone.map(|l| (l.0.clone(), String::new())));
    if entry.name != name && !out.lines.iter().any(|l| l.0 == HTML_ID && !l.1.is_empty()) {
        let own = format!("t{}", number + 1);
        let id = match is_given(entry.name) {
            true if entry.name == own => "",
            false if is_style_name(entry.name) => entry.name,
            _ => {
                return Err(format!(
                    "'{}' cannot be the name of a table: a letter, then letters, digits, _ and -; \
                     without a name, it is {own}",
                    entry.name
                ))
            }
        };
        out.lines.retain(|l| l.0 != HTML_ID);
        out.lines.push((HTML_ID.to_owned(), id.to_owned()));
    }
    if out.line(COLUMNS) == Some("") {
        return Err(format!("the table {name} needs a line with '{COLUMNS}'"));
    }
    Ok((out.words.is_some() || !out.lines.is_empty()).then_some(out))
}

/// Where the records of a table are.
pub(super) struct Places {
    pub begin: usize,
    /// For each cell, the number of its record and the end of those that belong to it.
    pub cells: Vec<Range<usize>>,
}

/// Where the first records of a table are.
pub(super) struct Before {
    pub start: usize,
    pub more: Option<usize>,
}

/// The edges and the share of each column. `total` is the width of all of them.
pub(super) fn edges(look: &TableLook, columns: &[TableColumn], total: u32) -> Vec<Vec<u8>> {
    let fixed = columns.iter().filter(|c| c.share.is_none());
    let fixed: u32 = fixed.map(|c| u32::from(c.width)).sum();
    // Notes calculates it again when it shows the table.
    let rest = total.saturating_sub(fixed).max(LEAST);
    let mut left = u32::from(look.left());
    let mut out = Vec::new();
    for column in columns {
        let right = left
            + match column.share {
                Some(share) => rest * u32::from(share) / WHOLE,
                None => u32::from(column.width),
            };
        let edge = |at: u32| u16::try_from(at).unwrap_or(u16::MAX).to_le_bytes();
        let share = column.share.unwrap_or(0).to_le_bytes();
        out.push([edge(left), edge(right), share].concat());
        left = right;
    }
    out
}

/// The record of a cell with the edges and share of its column.
pub(super) fn with_edges(cell: &[u8], columns: &[Vec<u8>], is_fixed: bool) -> Option<Vec<u8>> {
    let mut body = cell.to_vec();
    let column = usize::from(*body.get(1)?);
    body.get_mut(2..8)?.copy_from_slice(columns.get(column)?);
    // If the table is not fixed, a merged cell begins with the first column that it covers.
    let count = body.get(SPAN).map_or(1, |n| usize::from(*n)).max(1);
    let first = column.checked_sub(count - 1).filter(|_| !is_fixed);
    if let Some(first) = first.and_then(|n| columns.get(n)) {
        body[2..4].copy_from_slice(&first[..2]);
    }
    Some(body)
}

impl Plan<'_, '_> {
    /// The tables in the order of their beginnings.
    pub(super) fn tables(&self) -> Vec<Places> {
        let mut out: Vec<Places> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        for (i, part) in self.body.parts.iter().enumerate() {
            let signature = part.signature;
            if TABLES.contains(&signature) {
                open.push(out.len());
                out.push(Places {
                    begin: i,
                    cells: Vec::new(),
                });
                continue;
            }
            let is_end = TABLE_ENDS.contains(&signature);
            if !is_end && !CELLS.contains(&signature) {
                continue;
            }
            let Some(table) = open.last().map(|t| &mut out[*t]) else {
                continue;
            };
            if let Some(cell) = table.cells.last_mut() {
                cell.end = i;
            }
            if is_end {
                open.pop();
            } else {
                table.cells.push(i..i + 1);
            }
        }
        out
    }

    /// The records of a cell itself, without those of tables in it.
    pub(super) fn own_records(&self, cell: &Range<usize>) -> Vec<usize> {
        let mut depth = 0;
        let mut out = Vec::new();
        for i in cell.clone().skip(1) {
            match self.body.parts[i].signature {
                s if TABLES.contains(&s) => depth += 1,
                s if TABLE_ENDS.contains(&s) => depth -= 1,
                _ if depth == 0 => out.push(i),
                _ => {}
            }
        }
        out
    }

    /// Write one of the records behind the contents of a cell, or remove it.
    fn set_last(&mut self, cell: &Range<usize>, signature: u16, body: &[u8]) -> Result<()> {
        let own = self.own_records(cell);
        let parts = &self.body.parts;
        let of = |i: &usize| parts[*i].signature;
        let present = own.iter().find(|i| of(i) == signature).copied();
        let new = record(self.title, signature, body)?;
        match present {
            Some(at) => self.replaced[at] = Some(new),
            None => {
                let mut later = CELL_LOOKS.iter().skip_while(|s| **s != signature);
                later.next();
                let later: Vec<u16> = later.copied().collect();
                let next = own.iter().find(|i| later.contains(&of(i)));
                self.insert(next.copied().unwrap_or(cell.end), &new);
            }
        }
        Ok(())
    }

    /// Give the cells whose marks these are their looks.
    pub(super) fn set_cells(&mut self, looks: &BTreeMap<usize, &CellStyle>) -> Result<()> {
        let cells = self.tables().into_iter().flat_map(|t| t.cells);
        for cell in cells.collect::<Vec<_>>() {
            let Some(look) = looks.get(&cell.start) else {
                continue;
            };
            let (title, part) = (self.title, &self.body.parts[cell.start]);
            let mut old = CellParts {
                cell: part.body.to_vec(),
                ..CellParts::default()
            };
            for i in self.own_records(&cell) {
                let part = &self.body.parts[i];
                if let Some(place) = old.part(part.signature) {
                    *place = part.body.to_vec();
                }
            }
            let mut new = old.clone();
            let changed = new.set_style(look);
            changed.map_err(|e| refuse(title, format!("the look of a cell: {e}")))?;
            if new.cell != old.cell {
                self.replaced[cell.start] = Some(short(part.signature, &new.cell));
            }
            for signature in CELL_LOOKS {
                let old = old.part(signature).map(std::mem::take);
                let new = new.part(signature).map(std::mem::take);
                if let Some(new) = new.filter(|new| old.as_ref() != Some(new)) {
                    self.set_last(&cell, signature, &new)?;
                }
            }
        }
        Ok(())
    }

    /// The look of a table, and where its first records are.
    pub(super) fn look_of_table(&self, places: &Places) -> Option<(Before, TableLook)> {
        let begin = places.begin;
        let first_cell = places.cells.first()?.start;
        let parts = &self.body.parts;
        let find = |mut range: Range<usize>, signature: u16| {
            range.find(|i| parts[*i].signature == signature)
        };
        let before = parts[..begin].iter();
        let paragraph = before.clone().rposition(|p| p.signature == PARAGRAPH);
        let start = { before }.rposition(|p| p.signature == PREFIX);
        let start = start.filter(|p| paragraph.map_or(true, |start| start < *p))?;
        let body = |at: Option<usize>| at.map_or(Vec::new(), |i| parts[i].body.to_vec());
        let more = find(start..begin, MORE);
        let look = TableLook {
            prefix: parts[start].body.to_vec(),
            more: body(more),
            frame: body(find(start..begin, FRAME)),
            has_frame_image: find(start..begin, FRAME_IMAGE).is_some(),
            html: body(find(start..begin, TABLE_HTML)),
            begin: parts[begin].body.to_vec(),
            timer: body(find(begin..first_cell, TIMER)),
        };
        look.is_complete().then_some((Before { start, more }, look))
    }

    /// Give a table other properties.
    fn change_table(&mut self, change: &TableChange, faces: &Faces) -> Result<()> {
        let name = &change.name;
        let title = self.title;
        let fail = |detail: String| refuse(title, format!("table {name}: {detail}"));
        let unknown = || fail("is stored in an unknown way and cannot be changed".into());
        let tables = self.tables();
        let places = tables.get(change.number).ok_or_else(unknown)?;
        let begin = places.begin;
        let first_cell = places.cells.first().map(|c| c.start);
        let first_cell = first_cell.ok_or_else(unknown)?;
        let parts = &self.body.parts;
        let (Before { start: prefix, .. }, old) = self.look_of_table(places).ok_or_else(unknown)?;
        let find = |mut range: Range<usize>, signature: u16| {
            range.find(|i| parts[*i].signature == signature)
        };
        let body = |at: Option<usize>| at.map_or(Vec::new(), |i| parts[i].body.to_vec());
        let mut new = old.clone();
        let columns = self.new_look(change, places, &mut new, faces);
        let columns = columns.map_err(fail)?;

        // The records in front of the table.
        let is_enclosed = prefix > 0 && {
            let before = &parts[prefix - 1];
            before.signature == BEGIN && before.body == AROUND
        };
        let mut added = Vec::new();
        for (signature, old, new) in [
            (PREFIX, &old.prefix, &new.prefix),
            (MORE, &old.more, &new.more),
            (FRAME, &old.frame, &new.frame),
            (TABLE_HTML, &old.html, &new.html),
        ] {
            if old == new {
                continue;
            }
            let new = record(title, signature, new)?;
            if let Some(at) = find(prefix..begin, signature) {
                self.replaced[at] = Some(new);
            } else if is_enclosed {
                let later = FIRST.iter().skip_while(|s| **s != signature).skip(1);
                let later = later.filter_map(|s| find(prefix..begin, *s)).min();
                let end = later.or_else(|| find(prefix..begin, END));
                self.insert(end.unwrap_or(begin), &new);
            } else {
                added.extend(new);
            }
        }
        if !added.is_empty() {
            let mut all = short(BEGIN, &AROUND);
            all.extend(
                self.replaced[prefix]
                    .as_deref()
                    .unwrap_or(parts[prefix].raw),
            );
            all.resize(all.len().next_multiple_of(2), 0);
            all.extend(added);
            all.extend(short(END, &AROUND));
            self.replaced[prefix] = Some(all);
        }

        // The table, and what is directly behind its beginning.
        if old.begin != new.begin {
            self.replaced[begin] = Some(short(parts[begin].signature, &new.begin));
        }
        if old.row_height() != new.row_height() {
            let of_cells = places.cells.iter().flat_map(|c| self.own_records(c));
            let mut all = (begin..first_cell).chain(of_cells);
            let present = all.find(|i| parts[*i].signature == HEIGHT);
            let height = match new.row_height() {
                0 => Vec::new(),
                height => short(HEIGHT, &height.to_le_bytes()),
            };
            match present {
                Some(at) => self.replaced[at] = Some(height),
                None => self.insert(begin + 1, &height),
            }
        }
        if old.timer != new.timer {
            let timer = record(title, TIMER, &new.timer)?;
            match find(begin..first_cell, TIMER) {
                Some(at) => self.replaced[at] = Some(timer),
                None => self.insert(first_cell, &timer),
            }
        }
        if let Some(columns) = columns {
            self.set_columns(places, &new, &columns);
        }

        let mut rows = Vec::new();
        let mut html: BTreeMap<[u8; 2], Vec<(&str, &str)>> = BTreeMap::new();
        for (key, value) in &change.lines {
            match Key::parse(key) {
                Some(Key::Row(row, kind)) => rows.push((row, kind, value)),
                Some(Key::Cell(cell, key)) => html.entry(cell).or_default().push((key, value)),
                _ => {}
            }
        }
        rows.sort();
        for (row, kind, text) in rows {
            self.set_row_text(places, row, kind, text).map_err(fail)?;
        }
        for (place, lines) in html {
            let is_place = |c: &&Range<usize>| parts[c.start].body.starts_with(&place);
            let cell = places.cells.iter().find(is_place);
            let [row, column] = place.map(|n| u16::from(n) + 1);
            let cell = cell.ok_or_else(|| fail(format!("there is no cell {row},{column}")))?;
            let own = self.own_records(cell).into_iter();
            let present = { own }.find(|i| parts[*i].signature == CELL_HTML);
            let mut html = body(present);
            for (key, value) in lines {
                set_html(&mut html, key, value).map_err(fail)?;
            }
            self.set_last(cell, CELL_HTML, &html)?;
        }
        Ok(())
    }

    /// Change the look, and return the columns if they are other ones.
    fn new_look(
        &self,
        change: &TableChange,
        places: &Places,
        look: &mut TableLook,
        faces: &Faces,
    ) -> Outcome<Option<Vec<TableColumn>>> {
        let first = self.first_row(places);
        let old = look.columns(&first);
        let was_fixed = look.is_fixed();
        if let Some(words) = &change.words {
            look.set_words(words)?;
        }
        let mut new = match change.line(COLUMNS) {
            Some(text) => TableColumn::parse_all(text).map_err(|e| format!("{COLUMNS}: {e}"))?,
            None => old.clone(),
        };
        if new.len() != old.len() {
            return Err(format!(
                "{COLUMNS}: the table has {} columns, but the line {} widths",
                old.len(),
                new.len()
            ));
        }
        for (new, old) in new.iter_mut().zip(&old) {
            // The text has rounded widths.
            if new.to_string() == old.to_string() {
                *new = *old;
            }
        }
        let is_changed = change.line(COLUMNS).is_some()
            || look.is_fixed() != was_fixed
            || look.columns(&first) != old;
        if is_changed {
            (look.set_columns(&new)).map_err(|e| format!("{COLUMNS}: {e}"))?;
        }
        let mut set = |key: &str, value: &str| match Key::parse(key) {
            Some(Key::Table(TAB_FONT)) => {
                let value = if value.is_empty() { USUAL_FONT } else { value };
                let font = FontStyle::parse(value)?;
                look.set_tab_font(&font, faces.face(&font)?)
            }
            Some(Key::Table(key)) if key != COLUMNS => look.set(key, value),
            Some(_) => Ok(()),
            None => Err("is not known".into()),
        };
        for (key, value) in &change.lines {
            set(key, value).map_err(|e| format!("{key}: {e}"))?;
        }
        Ok(is_changed.then_some(new))
    }

    /// The contents of the records of the cells in the first row.
    pub(super) fn first_row(&self, places: &Places) -> Vec<Vec<u8>> {
        let parts = &self.body.parts;
        let cells = places.cells.iter().map(|c| parts[c.start].body);
        let cells = cells.filter(|body| body.first() == Some(&0));
        cells.map(<[u8]>::to_vec).collect()
    }

    /// Give the cells their new edges.
    fn set_columns(&mut self, places: &Places, look: &TableLook, columns: &[TableColumn]) {
        let parts = &self.body.parts;
        let old = look.columns(&self.first_row(places));
        let total: u32 = old.iter().map(|c| u32::from(c.width)).sum();
        let new = edges(look, columns, total);
        for cell in &places.cells {
            let part = &parts[cell.start];
            if let Some(body) = with_edges(part.body, &new, look.is_fixed()) {
                self.replaced[cell.start] = Some(short(part.signature, &body));
            }
        }
    }

    fn set_row_text(&mut self, places: &Places, row: u8, kind: RowText, text: &str) -> Outcome<()> {
        let parts = &self.body.parts;
        let cells = places.cells.iter();
        let mut cells = cells.filter(|c| parts[c.start].body.first() == Some(&row));
        let all = cells.clone().flat_map(|c| self.own_records(c));
        let texts = all.filter(|i| parts[*i].signature == ROW_TEXTS);
        let present =
            { texts }.find(|i| RowText::read(parts[*i].body).is_some_and(|t| t.0 == kind));
        let first = cells.next();
        let first = first.ok_or_else(|| format!("there is no row {}", u16::from(row) + 1))?;
        let new = match text.is_empty() {
            true => Vec::new(),
            false => {
                let body = kind.write(text)?;
                long(self.title, ROW_TEXTS, &body).map_err(|e| e.to_string())?
            }
        };
        if let Some(at) = present {
            self.replaced[at] = Some(new);
            return Ok(());
        }
        // The name comes in front of the label.
        let later = match kind {
            RowText::Name => &CELL_LOOKS[1..],
            RowText::Label => &CELL_LOOKS[2..],
        };
        let own = self.own_records(first).into_iter();
        let next = { own }.find(|i| later.contains(&parts[*i].signature));
        self.insert(next.unwrap_or(first.end), &new);
        Ok(())
    }
}

/// Give tables of forms, subforms and pages other properties. Each has the note ID of
/// its element. The looks of the cells are changed by [`change_styles`].
///
/// Returns an error, and never a partial result, if a table is stored in an unknown way.
/// Only ODS 55 can be written.
pub fn change_tables(
    db: &Database,
    forms: &[(u32, Vec<TableChange>)],
    changed: Timedate,
) -> Result<Option<Vec<u8>>> {
    check_version(db, "form")?;
    let mut out: Option<Vec<u8>> = None;
    for (id, changes) in forms.iter().filter(|f| !f.1.is_empty()) {
        let rewrite = |db: &Database| {
            super::styles::rewrite(db, *id, changed, |plan, faces| {
                for font in changes.iter().filter_map(TableChange::font) {
                    faces.number(plan.title, &font)?;
                }
                changes.iter().try_for_each(|c| plan.change_table(c, faces))
            })
        };
        let new = match &out {
            Some(bytes) => rewrite(&Database::open(bytes)?)?,
            None => rewrite(db)?,
        };
        out = new.or(out);
    }
    Ok(out)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::create_database;
    use crate::design::insert_own_note;
    use crate::element::replace_element_file;
    use nsf_core::{NoteClass, ParagraphStyle};

    pub(crate) const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn cell(row: u8, column: u8) -> Vec<u8> {
        let edge = |n: u8| (1024 + 567 * u16::from(n)).to_le_bytes();
        let edges = [
            edge(column),
            edge(column + 1),
            [0, 0],
            [0x55, 0],
            [0x11, 0x11],
        ];
        let body = [&[row, column][..], &edges.concat(), &[1, 1, 0, 0]].concat();
        short(CELLS[0], &body)
    }

    /// A form with a table of two rows and columns, whose last cell has another table.
    pub(crate) fn form() -> (Vec<u8>, u32) {
        form_with(&[])
    }

    /// The same with other records in the second cell.
    pub(crate) fn form_with(records: &[u8]) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let look = ParagraphStyle::parse("plain").unwrap();
        let paragraph = [short(PARAGRAPH, &[]), short(STYLE, &[1, 0])].concat();
        let text = |text: &str| long("", TEXT, &[&[1, 0, 0, 10], text.as_bytes()].concat());
        let text = |t: &str| [&paragraph[..], &text(t).unwrap()].concat();
        let begin = |signature: u16| {
            let begin = [0, 4, 40, 0, 60, 0, 0, 0, 0, 0, 2, 0];
            let prefix = long("", PREFIX, &[0; 40]).unwrap();
            [&paragraph[..], &prefix, &short(signature, &begin)].concat()
        };
        let body = [
            short(PARAGRAPH, &[]),
            long("", 0xFF82, &look.new_definition(1)).unwrap(),
            short(STYLE, &[1, 0]),
            text("Before"),
            begin(TABLES[0]),
            cell(0, 0),
            text("a"),
            cell(0, 1),
            [&paragraph[..], records].concat(),
            cell(1, 0),
            text("c"),
            cell(1, 1),
            text("d"),
            begin(TABLES[1]),
            [&[0xD0], &cell(0, 0)[1..]].concat(),
            text("in"),
            short(TABLE_ENDS[1], &[]),
            text("e"),
            short(TABLE_ENDS[0], &[]),
            text("After"),
        ];
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, b"C".to_vec()),
            ("$Body", 1, 0, body.concat()),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    pub(crate) fn text_of(raw: &[u8], id: u32) -> String {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        db.design_source(&note).unwrap().text(None)
    }

    pub(crate) fn write(raw: &[u8], id: u32, text: &str) -> Result<Option<Vec<u8>>> {
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes)
    }

    pub(crate) fn with(text: &str, changes: &[(&str, &str)]) -> String {
        changes.iter().fold(text.to_owned(), |text, (old, new)| {
            assert!(text.contains(old), "{old}");
            text.replacen(old, new, 1)
        })
    }

    /// Changes the text, which has to be the same afterwards.
    pub(crate) fn changed(raw: &[u8], id: u32, changes: &[(&str, &str)]) -> Vec<u8> {
        let edited = with(&text_of(raw, id), changes);
        let new = write(raw, id, &edited).unwrap().unwrap();
        assert_eq!(text_of(&new, id), edited);
        new
    }

    pub(crate) fn records(raw: &[u8], id: u32) -> Vec<String> {
        let db = Database::open(raw).unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&find_note(&db, id, "").unwrap());
        let body = items
            .iter()
            .find(|i| names.name(i.name_id) == Some("$Body"));
        let records = walk_cd(body.unwrap().data()).records;
        records
            .iter()
            .map(|r| format!("{:X}", r.signature))
            .collect()
    }

    const TEXT_PART: &str = "\nBefore\n[table t1]\n|| a\n|\n|| c\n| d\n[table t2]\n|| in\n\
                             [end of table]\ne\n[end of table]\nAfter\n";
    const FIRST_COLUMNS: &str = "t1: fixed width\n    columns: 1cm, 1cm\n";

    #[test]
    fn tables_are_changed() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        assert!(text.contains(TEXT_PART), "{text}");
        assert!(text.contains(&format!(
            "\n---- tables ----\n{FIRST_COLUMNS}t2: fixed width\n"
        )));
        assert!(write(&raw, id, &text).unwrap().is_none());
        let own =
            "t1: between the margins, tabs, tabs of equal width\n    columns: 2cm, 100%\n    \
                   row height: 1cm\n    row spacing: 0.2cm\n    background: every second row red, \
                   others white\n    frame: solid 1px\n    tab font: Arial 9, bold\n    \
                   row 1 label: One\n    row 2 name: r2\n    row 2 label: Two\n    \
                   cell 2,2 HTML class: x\n    cell 2,2 HTML title: y\n    HTML class: big\n";
        let new = changed(&raw, id, &[(FIRST_COLUMNS, own)]);
        let expected = "DD FFFB FF5C FFFC FF7A DE A3 E2 A4 81 83 FF85 FFE3 A4 81 83 A4 81 83 FF85 \
                        FFE3 FFE3 A4 81 83 FF85 81 83 FFFB CF D0 81 83 FF85 D1 81 83 FF85 FF7B A5";
        let found = records(&new, id).join(" ");
        assert!(found.contains(expected), "{found}");
        // Once more, now that the records are there, and back.
        let new = changed(
            &new,
            id,
            &[
                ("tabs, tabs of equal width", "next row by time"),
                ("    row spacing: 0.2cm\n", ""),
                ("solid 1px\n", "double 2px, red\n    row time: 0.5s\n"),
                ("row 1 label: One", "row 1 label: Uno"),
                ("class: x", "class: z"),
            ],
        );
        let text = text_of(&new, id);
        let start = text.find("t1: between").unwrap();
        let end = text.find("t2: fixed").unwrap();
        let back = [&text[..start], FIRST_COLUMNS, &text[end..]].concat();
        let new = write(&new, id, &back).unwrap().unwrap();
        assert_eq!(text_of(&new, id), back);
    }

    #[test]
    fn merged_cells_begin_with_the_right_column() {
        let columns = [vec![1, 0, 2, 0, 0, 0], vec![2, 0, 3, 0, 9, 0]];
        let mut cell = [0; 16];
        cell[1] = 1;
        for (count, is_fixed, left) in [(1, false, 2), (2, false, 1), (2, true, 2)] {
            cell[SPAN] = count;
            let found = with_edges(&cell, &columns, is_fixed).unwrap();
            assert_eq!(found[..8], [0, 1, left, 0, 3, 0, 9, 0]);
        }
    }

    #[test]
    fn tables_get_names() {
        let (raw, id) = form();
        let names = [("[table t2]", "[table Inner]"), ("t2: ", "Inner: ")];
        let new = changed(&raw, id, &names);
        let names = [("[table Inner]", "[table t2]"), ("Inner: ", "t2: ")];
        let new = changed(&new, id, &names);
        assert_eq!(text_of(&new, id), text_of(&raw, id));
    }

    #[test]
    fn cells_get_looks_and_contents() {
        let (raw, id) = form();
        let red = "cell red: background red, no lines, image \"a.gif\" once\n";
        let new = changed(
            &raw,
            id,
            &[
                (
                    "cell default: plain\n",
                    &format!("cell default: plain\n{red}"),
                ),
                ("|| a\n|\n", "||{red} new a\n|{red} b\n"),
                ("| d\n", "|{red}\n"),
            ],
        );
        let found = records(&new, id).join(" ");
        let expected = "A4 81 83 FF85 D3 FF78 FFEE A4 81 83 FF85 D3 FF78 FFEE A4 81 83 FF85 A4 81 \
                        83 81 83 FFFB CF D0 81 83 FF85 D1 81 83 FF85 D3 FF78 FFEE A5";
        assert!(found.contains(expected), "{found}");
        let text = with(&text_of(&new, id), &[(red, "")]).replace("{red}", "");
        let new = write(&new, id, &text).unwrap().unwrap();
        assert_eq!(text_of(&new, id), text);
        assert!(!records(&new, id).contains(&"D3".to_owned()));
    }

    #[test]
    fn other_changes_are_refused() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        let cases = [
            (&[("[table t2]", "[table t9]")][..], "no line '[table t2]'"),
            (
                &[("[table t2]", "[table t9]"), ("t2: ", "t9: ")],
                "'t9' cannot be the name",
            ),
            (
                &[("After", "[table x]\nAfter")],
                "table x: the line '[end of table]' is missing",
            ),
            (&[("t2: ", "t1: ")], "t1 is there twice"),
            (&[("[table t2]", "[table t2] x")], "can have nothing else"),
            (&[("[end of table]", "[end of table] x")], "nothing else"),
            (
                &[("1cm, 1cm", "2cm")],
                "the table has 2 columns, but the line 1",
            ),
            (&[("columns", "colums")], "possible are lines with"),
            (
                &[("t1: fixed width", "t1: narrow")],
                "table t1: 'narrow' is not known",
            ),
            (&[("t2: ", "    row 9 name: x\nt2: ")], "there is no row 9"),
            (
                &[("t2: ", "    cell 1,7 HTML id: x\nt2: ")],
                "there is no cell 1,7",
            ),
            (&[("---- tables ----\n", "")], "tables ----' is missing"),
            (
                &[("|| c", "|| c\n| x")],
                "table t1: row 2 has 3 cells, but the first row 2",
            ),
            (
                &[("|| a", "| a")],
                "the first cell of a row has to begin with '||'",
            ),
            (
                &[("e\n[end of table]", "e")],
                "table t1: the line '[end of table]' is missing",
            ),
            (&[("|| a\n|\n|| c\n| d\n", "")], "has to be in a cell"),
            (&[("|| a", "||> a")], "this cell belongs to a merged one"),
            (
                &[("|| a\n|", "|| a\n|>")],
                "the merged cells around cell 1,2 are no rectangle",
            ),
        ];
        for (changes, expected) in cases {
            let error = write(&raw, id, &with(&text, changes)).unwrap_err();
            let error = error.to_string();
            assert!(error.contains(expected), "{error}\n{expected}");
        }
    }
}

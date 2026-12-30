//! Give tables other rows, columns and merged cells, and write new ones.

use super::grid::{covered, grid_changes, own_text, Merged, Shape, Shown};
use super::plan::{Plan, CELLS, STYLE_DEFINITION, STYLE_FORMULA};
use super::tables::{edges, with_edges, Places, AROUND, FIRST, TABLES, TABLE_ENDS};
use super::*;

use nsf_core::{
    CellParts, ParagraphStyle, TableColumn, TableLook, CELL_LOOKS, HEIGHT, PREFIX, WHOLE,
};

/// A paragraph is hidden like another one.
const STYLE_REFERENCE: u16 = 0xBC;
/// Bits in the flags of a cell that goes on at the right or below.
const RIGHT: u8 = 4;
const BELOW: u8 = 8;
/// A cell with a line of one pixel around it, which is not merged.
const PLAIN_CELL: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0x55, 2, 0x11, 0x11, 1, 1, 0, 0];
/// Notes calculates the widths again when it shows the table.
const TABLE_WIDTH: u16 = 8640;
const USUAL_LEFT: u16 = 1440;
/// Between the edge of a cell and a table in it.
const CELL_LEFT: u16 = 15;

/// A new table, with the contents of its cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTable {
    /// The rows, all with the same number of cells.
    pub rows: Vec<Vec<NewCell>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewCell {
    /// `>` or `v` if it belongs to a merged one that goes on at the right or below.
    pub covered: Option<char>,
    /// Its paragraphs. A table is alone in its line.
    pub lines: Vec<Vec<LinePart>>,
}

impl NewTable {
    /// All pieces in the cells, in their order, also those in tables in it.
    pub(super) fn parts(&self) -> Vec<&LinePart> {
        let cells = self.rows.iter().flatten();
        let mut parts = cells.flat_map(|c| &c.lines).flatten();
        flat(&mut parts as &mut dyn Iterator<Item = _>)
    }

    fn merged(&self) -> Vec<Merged> {
        let is =
            |row: usize, column: usize, mark: char| self.rows[row][column].covered == Some(mark);
        let mut out = Vec::new();
        for (row, cells) in self.rows.iter().enumerate() {
            for (column, cell) in cells.iter().enumerate() {
                let left = (0..column).rev().take_while(|c| is(row, *c, '>')).count();
                let above = (0..row).rev().take_while(|r| is(*r, column, 'v')).count();
                if cell.covered.is_none() && left + above > 0 {
                    out.push(Merged {
                        row: row - above,
                        column: column - left,
                        rows: above + 1,
                        columns: left + 1,
                    });
                }
            }
        }
        out
    }
}

/// The pieces of lines with those in the cells of new tables.
pub(super) fn flat<'p>(parts: impl Iterator<Item = &'p LinePart>) -> Vec<&'p LinePart> {
    let mut out = Vec::new();
    for part in parts {
        match part {
            LinePart::Table(table) => out.extend(table.parts()),
            part => out.push(part),
        }
    }
    out
}

pub(super) fn flat_mut<'p>(parts: impl Iterator<Item = &'p mut LinePart>) -> Vec<&'p mut LinePart> {
    let mut out = Vec::new();
    for part in parts {
        match part {
            LinePart::Table(table) => {
                let cells = table.rows.iter_mut().flatten();
                let parts = cells.flat_map(|c| &mut c.lines).flatten();
                out.extend(flat_mut(
                    &mut parts.into_iter() as &mut dyn Iterator<Item = _>
                ));
            }
            part => out.push(part),
        }
    }
    out
}

/// The numbers and merged cells in the record of a cell.
fn place_cell(body: &mut [u8], row: usize, column: usize, merged: &[Merged]) {
    // A table has at most 255 rows.
    (body[0], body[1]) = (row as u8, column as u8);
    body[9] = body[9] & !(RIGHT | BELOW)
        | match covered(merged, row, column) {
            "" => 0,
            ">" => RIGHT,
            _ => BELOW,
        };
    let own = merged.iter().find(|m| m.contains(row, column));
    let own = own.filter(|m| m.is_last(row, column));
    let (rows, columns) = own.map_or((1, 1), |m| (m.rows, m.columns));
    (body[12], body[13]) = (rows as u8, columns as u8);
}

/// The columns of a table that gets others: the new ones are like those next to them.
fn new_columns(old: &[TableColumn], numbers: &[Option<usize>]) -> Vec<TableColumn> {
    let mut out: Vec<TableColumn> = Vec::new();
    for (i, number) in numbers.iter().enumerate() {
        let near = numbers[..i].iter().rev().chain(&numbers[i..]);
        let near = number.or_else(|| near.flatten().copied().next());
        out.extend(near.and_then(|n| old.get(n)));
    }
    // The shares are those of a whole again.
    let sum: u32 = out.iter().filter_map(|c| c.share).map(u32::from).sum();
    if sum == 0 {
        return out;
    }
    let mut left = WHOLE;
    let last = out.iter().rposition(|c| c.share.is_some());
    for (i, column) in out.iter_mut().enumerate() {
        if let Some(share) = &mut column.share {
            let new = match Some(i) == last {
                true => left,
                false => u32::from(*share) * WHOLE / sum,
            };
            *share = new as u16;
            left -= new;
        }
    }
    out
}

impl Plan<'_, '_> {
    /// Give a table other rows, columns and merged cells.
    pub(super) fn reshape(&mut self, tables: &[Places], shape: &Shape) -> Result<()> {
        let title = self.title;
        let number = shape.table + 1;
        let unknown = || {
            refuse(
                title,
                format!("the table number {number} is stored in an unknown way"),
            )
        };
        let places = tables.get(shape.table).ok_or_else(unknown)?;
        let parts = &self.body.parts;
        let (prefix, old_look) = self.look_of_table(places).ok_or_else(unknown)?;
        let old_columns = old_look.columns(&self.first_row(places));
        let width = old_columns.len();
        let is_grid = width > 0
            && places.cells.len() % width == 0
            && places.cells.iter().enumerate().all(|(i, cell)| {
                let body = parts[cell.start].body;
                body.len() >= PLAIN_CELL.len()
                    && (usize::from(body[0]), usize::from(body[1])) == (i / width, i % width)
            });
        if !is_grid || old_look.prefix.len() < 6 {
            return Err(unknown());
        }
        let end = places.cells.last().map_or(places.begin, |c| c.end);
        let columns = new_columns(&old_columns, &shape.columns);
        let mut look = old_look.clone();
        let has_other_columns =
            columns.len() != width || shape.columns.iter().enumerate().any(|(i, c)| *c != Some(i));
        if has_other_columns {
            let set = look.set_columns(&columns);
            set.map_err(|e| refuse(title, format!("the table number {number}: {e}")))?;
        }
        (look.prefix[4], look.prefix[5]) = (shape.rows.len() as u8, columns.len() as u8);
        let total = columns.iter().map(|c| u32::from(c.width)).sum();
        let edges = edges(&look, &columns, total);

        let mut records: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut added: Vec<(usize, Vec<u8>)> = Vec::new();
        // New cells that wait for the next one that stays.
        let mut waiting = Vec::new();
        let mut stays = vec![false; places.cells.len()];
        for (r, row) in shape.rows.iter().enumerate() {
            for (c, column) in shape.columns.iter().enumerate() {
                let own = row.zip(*column).map(|(r, c)| r * width + c);
                let model = match own {
                    Some(own) => Some(own),
                    None => self.model(places, shape, width, r, c),
                };
                let model = places.cells.get(model.ok_or_else(unknown)?);
                let model = model.ok_or_else(unknown)?;
                let signature = parts[model.start].signature;
                let mut body = match own {
                    Some(_) => parts[model.start].body.to_vec(),
                    None => PLAIN_CELL.to_vec(),
                };
                let mut rest = Vec::new();
                if own.is_some() && body[9] & (RIGHT | BELOW) == 0 {
                    // One that belongs to a merged one from now on shows nothing.
                    let is_covered = !covered(&shape.merged, r, c).is_empty();
                    if is_covered {
                        self.check_gone(model.clone(), &shape.shown)?;
                    }
                }
                if own.is_none() {
                    let own = self.own_records(model);
                    let style = own.iter().find(|i| parts[**i].signature == STYLE);
                    let style = style.ok_or_else(unknown)?;
                    rest = [&short(PARAGRAPH, &[]), parts[*style].bytes].concat();
                    // It looks like the one next to it, but without its image.
                    let mut like = CellParts {
                        cell: parts[model.start].body.to_vec(),
                        ..CellParts::default()
                    };
                    for i in own {
                        if let Some(place) = like.part(parts[i].signature) {
                            *place = parts[i].body.to_vec();
                        }
                    }
                    let mut style = like.style();
                    (style.image, style.repeat) = (None, 0);
                    let mut new = CellParts {
                        cell: body,
                        ..CellParts::default()
                    };
                    let set = new.set_style(&style);
                    set.map_err(|e| refuse(title, format!("the look of a cell: {e}")))?;
                    for signature in CELL_LOOKS {
                        let part = new.part(signature).map(std::mem::take);
                        if let Some(part) = part.filter(|p| !p.is_empty()) {
                            rest.extend(buttons::record(title, signature, &part)?);
                        }
                    }
                    body = new.cell;
                }
                place_cell(&mut body, r, c, &shape.merged);
                let body = with_edges(&body, &edges, look.is_fixed()).ok_or_else(unknown)?;
                let record = short(signature, &body);
                match own {
                    Some(own) => {
                        stays[own] = true;
                        records.push((model.start, record));
                        added.push((model.start, std::mem::take(&mut waiting)));
                    }
                    None => waiting.extend([record, rest].concat()),
                }
            }
        }
        added.push((end, waiting));

        let mut height = None;
        for (cell, stays) in places.cells.iter().zip(stays) {
            if !stays {
                let own = self.own_records(cell);
                let own = own.into_iter().find(|i| parts[*i].signature == HEIGHT);
                height = height.or(own.map(|i| parts[i].raw));
                self.check_gone(cell.clone(), &shape.shown)?;
                self.remove(cell.clone());
            }
        }
        for (at, record) in records {
            self.replaced[at] = Some(record);
        }
        for (at, records) in added {
            self.insert(at, &records);
        }
        // The least height of the rows is in one of the cells.
        if let Some(height) = height {
            self.insert(places.begin + 1, height);
        }
        for (at, signature, old, new) in [
            (Some(prefix.start), PREFIX, &old_look.prefix, &look.prefix),
            (prefix.more, nsf_core::MORE, &old_look.more, &look.more),
        ] {
            if let Some(at) = at.filter(|_| old != new) {
                self.replaced[at] = Some(buttons::record(title, signature, new)?);
            }
        }
        if old_look.begin != look.begin {
            let signature = parts[places.begin].signature;
            self.replaced[places.begin] = Some(short(signature, &look.begin));
        }
        Ok(())
    }

    /// The cell that a new one is like: one in the same column, or else in the same row.
    fn model(
        &self,
        places: &Places,
        shape: &Shape,
        width: usize,
        row: usize,
        column: usize,
    ) -> Option<usize> {
        let near = |list: &[Option<usize>], at: usize| -> Vec<usize> {
            let before = list[..at].iter().rev();
            before.chain(&list[at..]).flatten().copied().collect()
        };
        let rows = near(&shape.rows, row);
        let columns = near(&shape.columns, column);
        let cells: Vec<usize> = match (shape.rows[row], shape.columns[column]) {
            (None, Some(column)) => rows.iter().map(|r| r * width + column).collect(),
            (Some(row), None) => columns.iter().map(|c| row * width + c).collect(),
            _ => (rows.first().zip(columns.first()))
                .map(|(r, c)| r * width + c)
                .into_iter()
                .collect(),
        };
        // Those that belong to a merged one have no look of their own.
        let is_shown = |cell: &&usize| {
            let cell = places.cells.get(**cell);
            cell.is_some_and(|c| self.body.parts[c.start].body[9] & (RIGHT | BELOW) == 0)
        };
        cells.iter().find(is_shown).or(cells.first()).copied()
    }

    /// The contents of cells that go are taken away already. An error if there is something
    /// left that the text does not show.
    fn check_gone(&self, range: std::ops::Range<usize>, shown: &Shown) -> Result<()> {
        let parts = &self.body.parts;
        let is_known = |i: usize| match parts[i].signature {
            PARAGRAPH | STYLE | COLOR | STYLE_DEFINITION | STYLE_FORMULA | STYLE_REFERENCE => true,
            BEGIN | END => true,
            TEXT => self.text(i).trim().is_empty(),
            nsf_core::TIMER => true,
            other => {
                let tables = [CELLS, TABLES, TABLE_ENDS].concat();
                [&tables[..], &FIRST, &CELL_LOOKS].concat().contains(&other)
            }
        };
        let mut place = String::new();
        for i in range {
            let part = &parts[i];
            if CELLS.contains(&part.signature) && place.is_empty() {
                place = shown.cell(part.body[0].into(), part.body[1].into());
            }
            if !self.is_removed(i) && !is_known(i) {
                return self.fail(format!(
                    "{place} cannot be removed or merged with the next one: it has something \
                     that the text does not show, such as a layer or a hotspot"
                ));
            }
        }
        Ok(())
    }

    /// Remove records with all that is new in them. The definitions of styles stay.
    fn remove(&mut self, range: std::ops::Range<usize>) {
        for i in range.clone() {
            let part = &self.body.parts[i];
            let is_definition = [STYLE_DEFINITION, STYLE_FORMULA].contains(&part.signature);
            if is_definition && !self.is_removed(i) {
                self.definitions.extend(part.raw);
            }
            self.replaced[i] = Some(Vec::new());
            if i > range.start {
                self.before[i].clear();
            }
        }
    }

    /// Remove a table with the paragraph that it is in.
    pub(super) fn remove_table(
        &mut self,
        tables: &[Places],
        number: usize,
        shown: &Shown,
    ) -> Result<()> {
        let parts = &self.body.parts;
        let found = tables.get(number).and_then(|places| {
            let start = self.look_of_table(places)?.0.start;
            Some((places, start))
        });
        let Some((places, prefix)) = found else {
            return Err(refuse(
                self.title,
                format!(
                    "the table number {} is stored in an unknown way",
                    number + 1
                ),
            ));
        };
        let end = places.cells.last().map_or(places.begin, |c| c.end);
        let is_enclosed =
            prefix > 0 && parts[prefix - 1].signature == BEGIN && parts[prefix - 1].body == AROUND;
        let first = prefix - usize::from(is_enclosed);
        let paragraph = parts[..first]
            .iter()
            .rposition(|p| p.signature == PARAGRAPH);
        // The paragraph goes as well if nothing else is in it, and another one follows.
        let is_empty = |i: usize| match parts[i].signature {
            STYLE | COLOR | STYLE_DEFINITION | STYLE_FORMULA => true,
            BEGIN | END => parts[i].body.ends_with(&TEXT.to_le_bytes()),
            TEXT => self.text(i).trim().is_empty(),
            _ => self.is_removed(i),
        };
        let follows = parts.get(end + 1).is_some_and(|p| p.signature == PARAGRAPH);
        let start = paragraph.filter(|p| follows && (p + 1..first).all(is_empty));
        for cell in &places.cells {
            self.check_gone(cell.clone(), shown)?;
        }
        self.remove(start.unwrap_or(first)..end + 1);
        Ok(())
    }
}

/// Where a new table is.
pub(super) struct TablePlace<'p> {
    /// The record with the number of the paragraph style.
    pub style: &'p [u8],
    pub left: u16,
    pub width: u16,
    pub is_inside: bool,
}

impl<'p> TablePlace<'p> {
    /// The place of a table in the text, or in a cell with these edges.
    pub(super) fn new(body: &Body<'_>, style: &'p [u8], cell: Option<usize>) -> Self {
        let edges = cell.map(|c| {
            let body = body.parts[c].body;
            (u16_of(body, 2) as u16, u16_of(body, 4) as u16)
        });
        if let Some((left, right)) = edges {
            return Self {
                style,
                left: left.saturating_add(CELL_LEFT),
                width: right.saturating_sub(left).max(TABLE_WIDTH / 8),
                is_inside: true,
            };
        }
        // The table begins where the text of the paragraph does.
        let number = style.get(2..4);
        let mut definitions = body
            .parts
            .iter()
            .filter(|p| p.signature == STYLE_DEFINITION);
        let definition = definitions.find(|p| p.body.get(..2) == number);
        let margins = definition.map(|d| ParagraphStyle::read(d.body).margins);
        let left = match margins {
            Some([nsf_core::Margin::Twips(left), ..]) => left,
            _ => USUAL_LEFT,
        };
        Self {
            style,
            left,
            width: TABLE_WIDTH,
            is_inside: false,
        }
    }
}

impl NewTable {
    /// All records of the table. `records` returns those of a piece of a line.
    pub(super) fn records(
        &self,
        title: &str,
        place: &TablePlace<'_>,
        records: &mut dyn FnMut(&LinePart) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let count = self.rows.first().map_or(0, Vec::len);
        let share = WHOLE / count.max(1) as u32;
        let columns: Vec<TableColumn> = (0..count)
            .map(|i| TableColumn {
                width: place.width / count as u16,
                share: Some(match i + 1 == count {
                    true => (WHOLE - share * i as u32) as u16,
                    false => share as u16,
                }),
                fits: false,
            })
            .collect();
        let mut prefix = vec![0; 40];
        (prefix[4], prefix[5]) = (self.rows.len() as u8, count as u8);
        // Colors and a flag that all tables of Notes have, also without a background.
        prefix[20..30].copy_from_slice(&[0xC0, 0xC0, 0xC0, 0, 0x80, 0x80, 0x80, 0, 1, 0]);
        let mut begin = Vec::new();
        for value in [place.left, 40, 60, 0, 0, 2] {
            begin.extend(value.to_le_bytes());
        }
        let mut look = TableLook {
            prefix,
            begin,
            ..TableLook::default()
        };
        let set = look.set_words("as wide as the window");
        set.and_then(|()| look.set_columns(&columns))
            .map_err(|e| refuse(title, format!("a new table: {e}")))?;
        let total = columns.iter().map(|c| u32::from(c.width)).sum();
        let edges = edges(&look, &columns, total);
        let kind = usize::from(place.is_inside);
        let mut out = buttons::record(title, PREFIX, &look.prefix)?;
        out.extend(short(TABLES[kind], &look.begin));
        let merged = self.merged();
        let paragraph = [&short(PARAGRAPH, &[]), place.style].concat();
        for (r, row) in self.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let mut body = PLAIN_CELL.to_vec();
                place_cell(&mut body, r, c, &merged);
                let body = with_edges(&body, &edges, look.is_fixed()).unwrap_or(body);
                out.extend(short(CELLS[kind], &body));
                let inner = TablePlace {
                    style: place.style,
                    left: (u16_of(&body, 2) as u16).saturating_add(CELL_LEFT),
                    width: columns[c].width.max(TABLE_WIDTH / 8),
                    is_inside: true,
                };
                if cell.lines.is_empty() {
                    out.extend(&paragraph);
                }
                for (i, line) in cell.lines.iter().enumerate() {
                    out.extend(&paragraph);
                    for part in line {
                        match part {
                            LinePart::Table(table) => {
                                out.extend(table.records(title, &inner, records)?);
                                // Something has to follow it.
                                if i + 1 == cell.lines.len() {
                                    out.extend(&paragraph);
                                }
                            }
                            part => out.extend(records(part)?),
                        }
                    }
                }
            }
        }
        out.extend(short(TABLE_ENDS[kind], &[0; 4]));
        Ok(out)
    }
}

/// Give the tables of an element other rows, columns and merged cells, and remove tables.
pub(super) fn reshape_tables(
    db: &Database,
    note_id: u32,
    shapes: &[Shape],
    gone: &[(usize, Shown)],
    changed: Timedate,
) -> Result<Option<Vec<u8>>> {
    styles::rewrite(db, note_id, changed, |plan, _| {
        let tables = plan.tables();
        for shape in shapes {
            plan.reshape(&tables, shape)?;
        }
        gone.iter()
            .try_for_each(|(table, shown)| plan.remove_table(&tables, *table, shown))
    })
}

/// Writes a text of an element whose tables stay.
type Write<'a, T> =
    &'a mut dyn FnMut(&Database, &DesignSource, &str) -> Result<(Option<Vec<u8>>, T)>;

/// Writes a text whose tables have other rows, columns or merged cells, or that has other
/// tables. `write` changes the element so that it has a text with the same tables.
///
/// Returns nothing if the tables have the same rows and columns.
pub(crate) fn change_with_tables<T>(
    db: &Database,
    note_id: u32,
    source: &DesignSource,
    text: &str,
    changed: Timedate,
    write: Write<'_, T>,
) -> Result<Option<(Vec<u8>, Vec<T>)>> {
    let own = own_text(source);
    let error = |detail: String| refuse(&source.title, detail);
    let text = text.replace("\r\n", "\n");
    let changes = grid_changes(source, &own, &text).map_err(error)?;
    let Some(changes) = changes else {
        return Ok(None);
    };
    let read = |db: &Database| -> Result<DesignSource> {
        let note = find_note(db, note_id, "form")?;
        let source = db.design_source(&note);
        source.ok_or_else(|| error("is no design element any more".into()))
    };
    let mut results = Vec::new();
    // First with everything that is new, so that contents can move.
    let grown = changes.grown();
    let mut bytes = match grown.is_empty() {
        true => None,
        false => reshape_tables(db, note_id, &grown, &[], changed)?,
    };
    let mut step = |bytes: &mut Option<Vec<u8>>,
                    text: &dyn Fn(&DesignSource, &str) -> Result<String>|
     -> Result<()> {
        let new = match bytes {
            Some(bytes) => {
                let db = Database::open(bytes)?;
                let source = read(&db)?;
                write(&db, &source, &text(&source, &own_text(&source))?)?
            }
            None => write(db, source, &text(source, &own)?)?,
        };
        results.push(new.1);
        if new.0.is_some() {
            *bytes = new.0;
        }
        Ok(())
    };
    let between = std::cell::RefCell::new(None);
    step(&mut bytes, &|source, own| {
        let new = changes.text_between(source, own).map_err(error)?;
        let text = new.text.clone();
        *between.borrow_mut() = Some(new);
        Ok(text)
    })?;
    // Then without all that is gone.
    let between = between.into_inner();
    let (shapes, gone) = between.map_or_else(Default::default, |b| changes.shrunk(&b));
    if !shapes.is_empty() || !gone.is_empty() {
        let new = match &bytes {
            Some(bytes) => {
                reshape_tables(&Database::open(bytes)?, note_id, &shapes, &gone, changed)?
            }
            None => reshape_tables(db, note_id, &shapes, &gone, changed)?,
        };
        bytes = new.or(bytes);
    }
    // Now the tables have the properties that the text tells, and the styles its names if
    // the element can have them.
    let mut after = |has_names| {
        step(&mut bytes, &|source, own| {
            let text = changes.text_after(source, own, has_names);
            text.map_err(error)
        })
    };
    if after(true).is_err() {
        after(false)?;
    }
    Ok(bytes.map(|bytes| (bytes, results)))
}

#[cfg(test)]
mod tests {
    use super::short;
    use crate::form_lines::tables::tests::{
        changed, form, form_with, records, text_of, with, write,
    };

    const RED: &str = "cell default: plain\ncell red: background red\n";
    const COLUMNS: &str = "    columns: 1cm, 1cm\n";

    /// Changes the text, and returns the new one.
    fn after(raw: &[u8], id: u32, changes: &[(&str, &str)]) -> (Vec<u8>, String) {
        let new = write(raw, id, &with(&text_of(raw, id), changes));
        let new = new.unwrap().unwrap();
        let text = text_of(&new, id);
        (new, text)
    }

    #[test]
    fn rows_are_added_and_removed() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        for rows in [
            ("|| c\n", "|| x\n| y\nmore\n|| c\n"),
            ("|| a\n", "||\n|\n|| a\n"),
            (
                "e\n[end of table]\nAfter",
                "e\n|| x\n|\n[end of table]\nAfter",
            ),
            ("|| in\n", "|| in\n|| second\n"),
        ] {
            let new = changed(&raw, id, &[rows]);
            let back = write(&new, id, &text).unwrap().unwrap();
            assert_eq!(text_of(&back, id), text);
            assert_eq!(records(&back, id), records(&raw, id));
        }
    }

    #[test]
    fn columns_are_added_and_removed() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        let cells = [("|| a\n", "|| a\n| new\n"), ("|| c\n", "|| c\n| other\n")];
        // Without a width, the new one is like the one before it.
        let (new, own) = after(&raw, id, &cells);
        assert!(own.contains("    columns: 1cm, 1cm, 1cm\n"), "{own}");
        let columns = (COLUMNS, "    columns: 1cm, 3cm, 1cm\n");
        let new_too = changed(&raw, id, &[cells[0], cells[1], columns]);
        for new in [new, new_too] {
            let back = write(&new, id, &text).unwrap().unwrap();
            assert_eq!(text_of(&back, id), text);
        }
        let first = [
            ("|| a\n|\n", "||\n"),
            ("|| c\n| d\n", "|| d\n"),
            (COLUMNS, "    columns: 1cm\n"),
        ];
        changed(&raw, id, &first);
    }

    #[test]
    fn cells_are_merged_and_separated() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        for cells in [
            &[("|| a\n|\n", "||>\n| a\n")][..],
            &[("|| a\n", "||v\n"), ("|| c\n", "|| a and c\n")],
            &[("|| a\n|\n|| c\n", "||v\n|v\n||>\n")],
        ] {
            let new = changed(&raw, id, cells);
            let back = write(&new, id, &text).unwrap().unwrap();
            assert_eq!(text_of(&back, id), text);
        }
        // A new row in the middle of a merged cell, and one that goes with it.
        let merged = changed(&raw, id, &[("|| a\n", "||v\n")]);
        for (raw, from) in [(&raw, "|| a\n"), (&merged, "||v\n")] {
            let text = text_of(raw, id);
            let new = with(
                &text,
                &[(from, "||v{red}\n"), ("cell default: plain\n", RED)],
            );
            let error = write(raw, id, &new).unwrap_err().to_string();
            assert!(error.contains("to a merged one"), "{error}");
        }
        let more = changed(&merged, id, &[("|| c\n", "||v\n| new\n|| c\n")]);
        changed(&more, id, &[("||v\n|\n||v\n", "||v\n")]);
        changed(&merged, id, &[("||v\n|\n", "")]);
    }

    #[test]
    fn tables_are_added_and_removed() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        let table = "[table new]\n|| [Name]\n|{red} x\n||\n| y\nz\n[end of table]\n";
        let more = "\n---- fields ----\nName: text, editable\n\n---- tables ----\n";
        let styles = (
            "cell default: plain\n",
            "cell default: plain\ncell red: background red\n",
        );
        let own = "new: fixed width\n    columns: 3cm, 4cm\n    lines: red\n";
        let new = changed(
            &raw,
            id,
            &[
                styles,
                ("Before\n", &format!("Before\n{table}")),
                ("\n---- tables ----\n", &format!("{more}{own}")),
                // The others have other numbers now.
                ("[table t1]", "[table t2]"),
                ("[table t2]\n|| in", "[table t3]\n|| in"),
                ("t2: ", "t3: "),
                ("t1: ", "t2: "),
            ],
        );
        let empty = "\n---- fields ----\n\n---- tables ----\n";
        let empty = with(&text, &[("\n---- tables ----\n", empty)]);
        let back = write(&new, id, &empty).unwrap().unwrap();
        assert_eq!(text_of(&back, id), text);
        assert_eq!(records(&back, id), records(&raw, id));

        // At the end, in a cell, and with a table in it. Nothing is said about them.
        let inner =
            "|| 1\n[table]\n|| 2\n| 3\n[end of table]\n| 4\n".replace("[table]", "[table in-new]");
        for (old, new) in [
            (
                "\nAfter\n",
                format!("\nAfter\n[table new]\n{inner}[end of table]\n"),
            ),
            (
                "|| a\n",
                format!("|| a\n[table new]\n{inner}[end of table]\n"),
            ),
        ] {
            let (new, own) = after(&raw, id, &[(old, &new)]);
            assert!(own.contains(&inner), "{own}");
            assert!(
                own.contains("new: as wide as the window\n    columns: 50%, 50%\n"),
                "{own}"
            );
            let back = write(&new, id, &text).unwrap().unwrap();
            assert_eq!(text_of(&back, id), text);
        }

        // Without any table, and with one again.
        let without = &text[..text.find("[table t1]").unwrap()];
        let without = format!("{without}After\n");
        let new = write(&raw, id, &without).unwrap().unwrap();
        let plain = text_of(&new, id);
        assert!(!plain.contains("table"), "{plain}");
        let new = write(
            &new,
            id,
            &format!("{plain}[table a]\n|| x\n[end of table]\n"),
        );
        let own = text_of(&new.unwrap().unwrap(), id);
        assert!(own.contains("[table a]\n|| x\n[end of table]\n"), "{own}");
    }

    /// A cell with something that the text does not show stays.
    #[test]
    fn hidden_contents_are_not_lost() {
        let (raw, id) = form_with(&short(0x52, &[0; 4]));
        let text = text_of(&raw, id);
        let error = |changes: &[(&str, &str)]| {
            let error = write(&raw, id, &with(&text, changes)).unwrap_err();
            error.to_string()
        };
        for changes in [
            &[("|| a\n|\n", "")][..],
            &[
                ("|| a\n|\n", "|| a\n"),
                ("| d\n[table t2]\n|| in\n[end of table]\ne\n", ""),
                ("t2: fixed width\n    columns: 1cm\n", ""),
                (COLUMNS, "    columns: 1cm\n"),
            ],
            &[("|| a\n|\n|| c\n| d\n", "|| a\n|v\n|| c\n| d\n")],
        ] {
            let error = error(changes);
            assert!(
                error.contains("table t1: cell 1,2 cannot be removed"),
                "{error}"
            );
        }
        changed(&raw, id, &[("|| a\n", "|| 1\n| 2\n|| a\n")]);
    }

    #[test]
    fn computed_texts_go_with_their_cells() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        let code = "\n---- computed text x, value (formula) ----\n1\n";
        let new = with(&text, &[("|| a\n", "|| a [computed: x]\n[subform: S]\n")]) + code;
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        assert!(
            text.contains("|| a [computed: x]\n[subform: S]\n"),
            "{text}"
        );
        let start = text.find("|| a").unwrap();
        let end = start + text[start..].find("|| c").unwrap();
        // The code goes with the row, also if its section is still there.
        let gone = [&text[..start], &text[end..]].concat();
        for new in [gone.clone(), with(&gone, &[(code, "")])] {
            let own = text_of(&write(&raw, id, &new).unwrap().unwrap(), id);
            assert!(
                !own.contains("computed") && !own.contains("[subform"),
                "{own}"
            );
            assert!(own.contains("|| c\n"), "{own}");
        }
        // They can also move to another cell.
        let moved = with(&gone, &[("|| c\n", "|| c [computed: x]\n[subform: S]\n")]);
        let own = text_of(&write(&raw, id, &moved).unwrap().unwrap(), id);
        assert!(own.contains("|| c [computed: x]\n[subform: S]\n"), "{own}");
        assert!(own.contains(code), "{own}");
    }

    /// Without a line in the section `tables`, a table with another name is a new one.
    #[test]
    fn tables_are_replaced() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        let start = text.find("[table t2]").unwrap();
        let end = start + text[start..].find("[end of table]\n").unwrap();
        let new = format!("{}[table new]\n|| other\n{}", &text[..start], &text[end..]);
        let new = with(&new, &[("t2: fixed width\n    columns: 1cm\n", "")]);
        let own = text_of(&write(&raw, id, &new).unwrap().unwrap(), id);
        assert!(
            own.contains("[table new]\n|| other\n[end of table]\ne\n"),
            "{own}"
        );
        assert!(
            own.contains("new: as wide as the window\n    columns: 100%\n"),
            "{own}"
        );
    }

    #[test]
    fn contents_move_between_cells() {
        let (raw, id) = form();
        let fields = "\n---- fields ----\nA: number, computed\n    description: d\n\n\
                      ---- tables ----\n";
        let code = "\n---- field A, default value (formula) ----\n1 + 1\n";
        let text = with(
            &text_of(&raw, id),
            &[("\n---- tables ----\n", fields), ("|| a\n", "|| [A]\n")],
        );
        let raw = write(&raw, id, &(text + code)).unwrap().unwrap();
        // From a row that goes into a new one, and into a new table.
        let new = changed(
            &raw,
            id,
            &[("|| [A]\n|\n", ""), ("e\n[end", "e\n|| x [A]\n|\n[end")],
        );
        assert!(text_of(&new, id).contains("(formula) ----\n1 + 1\n"));
        let table = "[table new]\n|| [A]\n[end of table]\nAfter\n";
        let (_, own) = after(&raw, id, &[("|| [A]\n|\n", ""), ("After\n", table)]);
        assert!(own.contains(table), "{own}");
        assert!(own.contains("(formula) ----\n1 + 1\n"), "{own}");
    }

    #[test]
    fn labels_go_with_their_rows() {
        let (raw, id) = form();
        let lines = "    row 1 label: One\n    row 2 label: Two\n    cell 2,1 HTML class: x\n";
        let raw = changed(&raw, id, &[(COLUMNS, &format!("{COLUMNS}{lines}"))]);
        let (_, own) = after(&raw, id, &[("|| a\n", "|| new\n|\n|| a\n")]);
        let expected = "    row 2 label: One\n    row 3 label: Two\n    cell 3,1 HTML class: x\n";
        assert!(own.contains(expected), "{own}");
        let (_, own) = after(&raw, id, &[("|| a\n|\n", "")]);
        assert!(
            own.contains("    row 1 label: Two\n    cell 1,1 HTML class: x\n"),
            "{own}"
        );
        assert!(!own.contains("One"), "{own}");
        // What was changed is taken as it is.
        let (_, own) = after(
            &raw,
            id,
            &[
                ("|| a\n", "|| new\n|\n|| a\n"),
                ("row 1 label: One", "row 1 label: New"),
            ],
        );
        assert!(
            own.contains("    row 1 label: New\n    row 2 label: Two\n    cell 2,1"),
            "{own}"
        );
    }
}

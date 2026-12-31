//! The rows, columns and merged cells of the tables in the text of a form or page, and new and
//! removed tables.

use std::collections::BTreeMap;
use std::ops::Range;

use nsf_core::{cell_mark, hide_formulas, read_marks, DesignKind, DesignSource};

use super::tables::{begun, is_mixed, mixed, BEGUN, END_LINE, HEADING, OTHERS, TEXT_HEADING};

/// The formula for the image of a cell.
const IMAGE_HEADING: &str = "---- name of a resource (formula) ----";
const MAX_ROWS: usize = 255;
const MAX_COLUMNS: usize = 64;
const COLUMNS: &str = "columns";
/// How much a pair that is only at the same place counts, and one of empty cells.
const PLACE: f64 = 0.01;
const EMPTY: f64 = 0.3;
/// Tables have to be this similar to be the same one with another name.
const SAME_TABLE: f64 = 0.4;

type Outcome<T> = std::result::Result<T, String>;

/// Cells that are merged into one: the first row and column, and how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Merged {
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

impl Merged {
    pub(super) fn contains(&self, row: usize, column: usize) -> bool {
        (self.row..self.row + self.rows).contains(&row)
            && (self.column..self.column + self.columns).contains(&column)
    }

    /// The cell with the contents is the last one.
    pub(super) fn is_last(&self, row: usize, column: usize) -> bool {
        (row + 1, column + 1) == (self.row + self.rows, self.column + self.columns)
    }

    /// Whether a cell goes on below or at the right, or has the contents.
    fn mark(&self, row: usize) -> &'static str {
        match row + 1 < self.row + self.rows {
            true => "v",
            false => ">",
        }
    }
}

/// The text of a cell with the mark that begins it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GridCell {
    pub lines: Range<usize>,
    /// `>` or `v` if it belongs to a merged one that goes on at the right or below.
    pub covered: Option<char>,
}

/// A table in lines of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Grid {
    pub name: String,
    pub rows: Vec<Vec<GridCell>>,
    /// The table, the row and the column that it is in.
    pub parent: Option<[usize; 3]>,
    /// From the line that begins it to the one that ends it.
    pub lines: Range<usize>,
}

impl Grid {
    pub(super) fn columns(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    pub(super) fn merged(&self) -> Outcome<Vec<Merged>> {
        let mark = |row: usize, column: usize| self.rows[row][column].covered;
        let mut out = Vec::new();
        let mut covered = 0;
        for row in 0..self.rows.len() {
            for column in 0..self.columns() {
                if mark(row, column).is_some() {
                    covered += 1;
                    continue;
                }
                let left = (0..column).rev();
                let left = left.take_while(|c| mark(row, *c) == Some('>')).count();
                let above = (0..row).rev();
                let above = above.take_while(|r| mark(*r, column) == Some('v')).count();
                if left + above > 0 {
                    out.push(Merged {
                        row: row - above,
                        column: column - left,
                        rows: above + 1,
                        columns: left + 1,
                    });
                }
            }
        }
        let mut found = 0;
        for merged in &out {
            for row in merged.row..merged.row + merged.rows {
                for column in merged.column..merged.column + merged.columns {
                    if merged.is_last(row, column) {
                        continue;
                    }
                    found += 1;
                    if mark(row, column).map(String::from).as_deref() != Some(merged.mark(row)) {
                        return Err(self.no_rectangle(row, column));
                    }
                }
            }
        }
        if found != covered {
            let cells = self.rows.iter().enumerate();
            let mut cells = cells.flat_map(|(r, cells)| (0..cells.len()).map(move |c| (r, c)));
            let lost = |(r, c): &(usize, usize)| {
                mark(*r, *c).is_some() && !out.iter().any(|m| m.contains(*r, *c))
            };
            let (row, column) = cells.find(lost).unwrap_or_default();
            return Err(self.no_rectangle(row, column));
        }
        Ok(out)
    }

    fn no_rectangle(&self, row: usize, column: usize) -> String {
        format!(
            "table {}: the merged cells around cell {},{} are no rectangle: the last row has '|>' \
             in all cells but the last one, which has the contents, and the rows above it '|v'",
            self.name,
            row + 1,
            column + 1
        )
    }
}

/// Whether a line of a form begins with the mark of a cell, or begins or ends a table.
pub(super) fn is_structure(line: &str) -> bool {
    cell_mark(line).is_some() || begun(line).is_some() || is_end(line)
}

fn is_end(line: &str) -> bool {
    line.contains(END_LINE) && read_marks(line).0.trim() == END_LINE
}

/// The tables in the lines of a text.
pub(super) fn grids(lines: &[&str], range: Range<usize>) -> Outcome<Vec<Grid>> {
    let mut out: Vec<Grid> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for number in range {
        let line = lines[number].trim_end();
        if let Some(name) = begun(line) {
            let parent = open.last().and_then(|table| {
                let row = out[*table].rows.len().checked_sub(1)?;
                Some([*table, row, out[*table].rows[row].len() - 1])
            });
            if let (Some(table), None) = (open.last(), parent) {
                let table = &out[*table].name;
                return Err(format!(
                    "table {table}: '{line}' has to be in a cell: '||' begins a row and '|' the \
                     next cell"
                ));
            }
            open.push(out.len());
            out.push(Grid {
                name: line[name].to_owned(),
                rows: Vec::new(),
                parent,
                lines: number..number + 1,
            });
            continue;
        }
        let Some(table) = open.last().map(|t| &mut out[*t]) else {
            if is_end(line) {
                return Err(format!("'{END_LINE}': no table has begun"));
            }
            continue;
        };
        let is_end = is_end(line);
        let mark = cell_mark(line);
        if is_end || mark.is_some() {
            if let Some(cell) = table.rows.last_mut().and_then(|r| r.last_mut()) {
                cell.lines.end = number;
            }
        }
        if is_end {
            table.lines.end = number + 1;
            open.pop();
            check_size(table)?;
        } else if let Some(mark) = mark {
            let mark = &line[..mark];
            let cell = GridCell {
                lines: number..number + 1,
                covered: mark.chars().find(|c| *c != '|'),
            };
            match (mark.starts_with("||"), table.rows.last_mut()) {
                (false, Some(row)) => row.push(cell),
                (true, _) => table.rows.push(vec![cell]),
                (false, None) => {
                    return Err(format!(
                        "table {}: the first cell of a row has to begin with '||'",
                        table.name
                    ))
                }
            }
        }
    }
    match open.last() {
        Some(table) => Err(format!(
            "table {}: the line '{END_LINE}' is missing",
            out[*table].name
        )),
        None => Ok(out),
    }
}

fn check_size(table: &Grid) -> Outcome<()> {
    let name = &table.name;
    let columns = table.columns();
    if let Some(row) = table.rows.iter().position(|r| r.len() != columns) {
        return Err(format!(
            "table {name}: row {} has {} cells, but the first row {columns}: all rows need the \
             same number, and merged cells count as well",
            row + 1,
            table.rows[row].len()
        ));
    }
    if columns == 0 {
        return Err(format!("table {name}: a table needs at least one cell"));
    }
    if table.rows.len() > MAX_ROWS || columns > MAX_COLUMNS {
        return Err(format!(
            "table {name}: a table can have {MAX_ROWS} rows and {MAX_COLUMNS} columns"
        ));
    }
    Ok(())
}

/// The words of some lines without marks.
fn words(lines: &[&str], range: Range<usize>) -> Vec<String> {
    let mut out = Vec::new();
    for line in &lines[range] {
        if begun(line).is_some() || is_end(line) {
            continue;
        }
        let text = read_marks(line).0;
        let text = &text[cell_mark(&text).unwrap_or(0)..];
        let words = text.split(|c: char| c.is_whitespace() || "[]:".contains(c));
        out.extend(words.filter(|w| !w.is_empty()).map(str::to_owned));
    }
    out.sort();
    out
}

/// Between 0 and 1: how many words both have.
fn similarity(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return EMPTY;
    }
    let (mut i, mut j, mut same) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => (i, j, same) = (i + 1, j + 1, same + 1),
        }
    }
    2.0 * f64::from(same) / (a.len() + b.len()) as f64
}

/// The old and the new number of a row or column. One that is gone has no new one.
type Pair = (Option<usize>, Option<usize>);

/// Bring two lists together, so that the pairs have the most weight. Pairs without any weight
/// are none.
fn pairs(old: usize, new: usize, weight: &dyn Fn(usize, usize) -> f64) -> Vec<Pair> {
    let width = new + 1;
    let mut best = vec![0.0_f64; (old + 1) * width];
    for i in (0..old).rev() {
        for j in (0..new).rev() {
            let both = weight(i, j);
            let one = best[(i + 1) * width + j].max(best[i * width + j + 1]);
            best[i * width + j] = match both > 0.0 {
                true => one.max(both + best[(i + 1) * width + j + 1]),
                false => one,
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < old || j < new {
        let here = best[i * width + j];
        if i < old && j < new && weight(i, j) > 0.0 && {
            let both = weight(i, j) + best[(i + 1) * width + j + 1];
            both >= here
        } {
            out.push((Some(i), Some(j)));
            (i, j) = (i + 1, j + 1);
        } else if i < old && best[(i + 1) * width + j] >= here {
            out.push((Some(i), None));
            i += 1;
        } else if j < new {
            out.push((None, Some(j)));
            j += 1;
        } else {
            out.push((Some(i), None));
            i += 1;
        }
    }
    out
}

/// What becomes of a table that is there.
#[derive(Debug, Clone)]
struct Layout {
    /// Its number in the new text, if it stays.
    new: Option<usize>,
    /// All old and new rows and columns.
    rows: Vec<Pair>,
    columns: Vec<Pair>,
    /// The merged cells that stay, and all of the new text, with the numbers of the pairs.
    kept: Vec<Merged>,
    merged: Vec<Merged>,
    is_grown: bool,
    is_shrunk: bool,
}

/// The new shape of a table: for each row and column the number that it has now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shape {
    /// The number of the table.
    pub table: usize,
    pub rows: Vec<Option<usize>>,
    pub columns: Vec<Option<usize>>,
    pub merged: Vec<Merged>,
    pub shown: Shown,
}

/// How the text calls a table and its rows and columns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Shown {
    pub name: String,
    pub rows: Vec<Option<usize>>,
    pub columns: Vec<Option<usize>>,
}

impl Shown {
    /// The place of a cell, such as `table t1: cell 2,1`.
    pub(super) fn cell(&self, row: usize, column: usize) -> String {
        let find = |list: &[Option<usize>], n: usize| list.get(n).copied().flatten();
        let row = find(&self.rows, row).unwrap_or(row) + 1;
        let column = find(&self.columns, column).unwrap_or(column) + 1;
        format!("table {}: cell {row},{column}", self.name)
    }
}

/// The lines of an element, and where its sections are.
struct Text<'a> {
    /// Without blanks at their ends.
    lines: Vec<&'a str>,
    /// As they are.
    whole: Vec<&'a str>,
    text: Range<usize>,
    /// Behind the fields and buttons.
    end: usize,
    /// The section `tables` with its heading.
    tables: Option<Range<usize>>,
}

fn is_heading(line: &str) -> bool {
    line.len() > 10 && line.starts_with("---- ") && line.ends_with(" ----")
}

impl<'a> Text<'a> {
    fn new(source: &DesignSource, text: &'a str) -> Option<Self> {
        let whole: Vec<&str> = text.lines().collect();
        let lines: Vec<&str> = whole.iter().map(|l| l.trim_end()).collect();
        let start = lines.iter().position(|l| *l == TEXT_HEADING)? + 1;
        let is_text = |line: &str| source.text.lines().any(|l| l.trim_end() == line);
        let after = |from: usize| {
            let rest = lines[from..].iter();
            let next = { rest }.position(|l| is_heading(l) && !is_text(l));
            next.map_or(lines.len(), |n| from + n)
        };
        let text = start..after(start);
        // Behind the text come the fields and buttons.
        let mut at = text.end;
        while lines.get(at).is_some_and(|l| OTHERS.contains(l)) {
            at = after(at + 1);
        }
        let has_tables = lines.get(at) == Some(&HEADING);
        let tables = has_tables.then(|| at..after(at + 1));
        Some(Self {
            lines,
            whole,
            text,
            end: at,
            tables,
        })
    }

    /// Where the section `tables` is, or has to be.
    fn place_of_tables(&self) -> Range<usize> {
        self.tables.clone().unwrap_or(self.end..self.end)
    }

    /// The lines of a table in the section `tables`, without its name.
    fn entry(&self, name: &str) -> Option<Range<usize>> {
        let section = self.tables.clone()?;
        let begin = format!("{name}:");
        let mut lines = section.clone().skip(1);
        let start = lines.find(|l| self.lines[*l].starts_with(&begin))?;
        let is_below = |l: &usize| self.lines[*l].starts_with([' ', '\t']);
        let count = (start + 1..section.end).take_while(is_below).count();
        Some(start..start + 1 + count)
    }

    /// The keys and values below a table.
    fn below(&self, name: &str) -> Vec<(&'a str, &'a str)> {
        let entry = self.entry(name).unwrap_or(0..0);
        let lines = self.lines[entry].iter().skip(1);
        let parts = lines.filter_map(|l| l.trim().split_once(':'));
        parts.map(|(k, v)| (k.trim_end(), v.trim())).collect()
    }
}

/// Which table a place in the text between belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Old(usize),
    New(usize),
}

/// How the tables of an element get other rows, columns and merged cells.
pub(super) struct GridChanges<'a> {
    old_text: &'a str,
    new_text: &'a str,
    old: Vec<Grid>,
    new: Vec<Grid>,
    layouts: Vec<Layout>,
}

/// Whether two texts have the same tables with the same rows, columns and merged cells.
fn is_same(old: &[Grid], new: &[Grid]) -> bool {
    let shape = |grid: &Grid| {
        let rows = grid.rows.iter();
        let marks = rows.map(|r| r.iter().map(|c| c.covered).collect::<Vec<_>>());
        (grid.parent, marks.collect::<Vec<_>>())
    };
    old.len() == new.len() && old.iter().zip(new).all(|(a, b)| shape(a) == shape(b))
}

/// Whether the section `tables` has all tables with another name. Else they are new ones.
fn has_lines(text: &Text<'_>, old: &[Grid], new: &[Grid]) -> bool {
    let mut pairs = old.iter().zip(new);
    let is_known = |name: &str| is_given(name) || text.entry(name).is_some();
    text.tables.is_none() || pairs.all(|(a, b)| a.name == b.name || is_known(&b.name))
}

/// The text of an element, with a section for its text even if that is empty.
pub(super) fn own_text(source: &DesignSource) -> String {
    use DesignKind::{Form, Help, Page, Subform};
    let mut text = source.text(None);
    let mut at = 0;
    let mut end = None;
    for line in text.split_inclusive('\n') {
        match line.trim_end() {
            TEXT_HEADING => return text,
            "---- form ----" | "---- subform ----" | "---- page ----" | "---- help ----"
            | "---- styles ----" => {}
            line if is_heading(line) => end = end.or(Some(at)),
            _ => {}
        }
        at += line.len();
    }
    if matches!(source.kind, Form | Subform | Page | Help) {
        match end {
            Some(at) => text.insert_str(at, &format!("{TEXT_HEADING}\n\n")),
            None => text += &format!("\n{TEXT_HEADING}\n"),
        }
    }
    text
}

/// Finds out which rows, columns and tables are new or gone. `old_text` is the text of the
/// element as it is shown. Returns nothing if all are the same.
pub(super) fn grid_changes<'a>(
    source: &DesignSource,
    old_text: &'a str,
    new_text: &'a str,
) -> Outcome<Option<GridChanges<'a>>> {
    use DesignKind::{Form, Help, Page, Subform};
    if !matches!(source.kind, Form | Subform | Page | Help) {
        return Ok(None);
    }
    let texts = Text::new(source, old_text).zip(Text::new(source, new_text));
    let Some((old, new)) = texts else {
        return Ok(None);
    };
    // Without tables, such a line can be a text.
    let begins = new.lines[new.text.clone()].iter();
    let mut begins = begins.filter(|l| begun(l).is_some());
    if source.tables.is_empty() && begins.all(|l| source.text.contains(*l)) {
        return Ok(None);
    }
    let unknown = "the tables cannot get other rows or columns: a text in a cell looks like the \
                   beginning of another one";
    let old_grids = grids(&old.lines, old.text.clone());
    let new_grids = grids(&new.lines, new.text.clone());
    if let Some(line) = new.lines[new.text.clone()]
        .iter()
        .find(|l| is_mixed(source, l))
    {
        return Err(mixed(line));
    }
    let (old_grids, new_grids) = match (old_grids, new_grids) {
        (Ok(old), Ok(grids)) if is_same(&old, &grids) && has_lines(&new, &old, &grids) => {
            return Ok(None);
        }
        // Such tables can only keep their cells.
        (Err(_), _) => return Ok(None),
        (_, Err(error)) => return Err(error),
        (Ok(old), Ok(new)) => (old, new),
    };
    // Without any table, the section goes as well.
    if new.tables.is_none() && old.tables.is_some() && !new_grids.is_empty() {
        return Err(format!("the line '{HEADING}' is missing"));
    }
    if old_grids.len() != source.tables.len() {
        return Err(unknown.into());
    }
    for (i, grid) in new_grids.iter().enumerate() {
        if new_grids[..i].iter().any(|g| g.name == grid.name) {
            let name = &grid.name;
            return Err(format!(
                "[table {name}]: a table with this name is there twice"
            ));
        }
        check_covered(grid, &new.lines)?;
    }
    let pairs = same_tables(&old, &old_grids, &new, &new_grids);
    let mut layouts = Vec::new();
    for (number, grid) in old_grids.iter().enumerate() {
        let own = pairs.get(&number).map(|n| (*n, &new_grids[*n]));
        layouts.push(layout((&old.lines, grid), &new.lines, own)?);
    }
    Ok(Some(GridChanges {
        old_text,
        new_text,
        old: old_grids,
        new: new_grids,
        layouts,
    }))
}

/// Cells that belong to a merged one have no contents, but for the last one.
fn check_covered(grid: &Grid, lines: &[&str]) -> Outcome<()> {
    for cell in grid.rows.iter().flatten().filter(|c| c.covered.is_some()) {
        let mut own = lines[cell.lines.clone()].iter().enumerate();
        let filled = own.find(|(i, line)| {
            let text = read_marks(line).0;
            let mark = if *i == 0 { cell_mark(&text) } else { None };
            let has_look = *i == 0 && cell_mark(line).is_some_and(|m| line[m..].starts_with('{'));
            has_look || !text[mark.unwrap_or(0)..].trim().is_empty()
        });
        if let Some((_, line)) = filled {
            return Err(format!(
                "'{line}': this cell belongs to a merged one, whose contents and look are in its \
                 last cell"
            ));
        }
    }
    Ok(())
}

/// Which old table is which new one.
fn same_tables(
    old: &Text<'_>,
    old_grids: &[Grid],
    new: &Text<'_>,
    new_grids: &[Grid],
) -> BTreeMap<usize, usize> {
    let words_of = |text: &Text<'_>, grids: &[Grid]| -> Vec<Vec<String>> {
        let all = grids.iter().map(|g| words(&text.lines, g.lines.clone()));
        all.collect()
    };
    let (a, b) = (words_of(old, old_grids), words_of(new, new_grids));
    let mut out = BTreeMap::new();
    // Those that are in nothing, and then those in tables that are the same.
    let mut parents = vec![(None, None)];
    while let Some((old_parent, new_parent)) = parents.pop() {
        let children = |grids: &[Grid], parent: Option<usize>| -> Vec<usize> {
            let all = grids.iter().enumerate();
            let all = all.filter(|(_, g)| g.parent.map(|p| p[0]) == parent);
            all.map(|(i, _)| i).collect()
        };
        let olds = children(old_grids, old_parent);
        let news = children(new_grids, new_parent);
        let weight = |i: usize, j: usize| {
            let (i, j) = (olds[i], news[j]);
            let similar = similarity(&a[i], &b[j]);
            match old_grids[i].name == new_grids[j].name {
                true => 1.0 + similar,
                false if similar > SAME_TABLE => similar,
                false => 0.0,
            }
        };
        for (i, j) in pairs(olds.len(), news.len(), &weight) {
            if let (Some(i), Some(j)) = (i, j) {
                out.insert(olds[i], news[j]);
                parents.push((Some(olds[i]), Some(news[j])));
            }
        }
    }
    out
}

fn layout(
    (old_lines, old): (&[&str], &Grid),
    new_lines: &[&str],
    new: Option<(usize, &Grid)>,
) -> Outcome<Layout> {
    let gone = |count: usize| (0..count).map(|i| (Some(i), None)).collect::<Vec<Pair>>();
    let Some((number, new)) = new else {
        return Ok(Layout {
            new: None,
            rows: gone(old.rows.len()),
            columns: gone(old.columns()),
            kept: old.merged()?,
            merged: Vec::new(),
            is_grown: false,
            is_shrunk: true,
        });
    };
    let words_of = |lines: &[&str], grid: &Grid| -> Vec<Vec<Vec<String>>> {
        let rows = grid.rows.iter();
        let cells = |row: &Vec<GridCell>| {
            let cells = row.iter().map(|c| words(lines, c.lines.clone()));
            cells.collect()
        };
        rows.map(cells).collect()
    };
    let (a, b) = (words_of(old_lines, old), words_of(new_lines, new));
    let joined = |rows: &[Vec<Vec<String>>]| -> Vec<Vec<String>> {
        let rows = rows.iter().map(|r| {
            let mut all = r.concat();
            all.sort();
            all
        });
        rows.collect()
    };
    let (rows_a, rows_b) = (joined(&a), joined(&b));
    let rows = pairs(a.len(), b.len(), &|i, j| {
        PLACE + similarity(&rows_a[i], &rows_b[j])
    });
    let same_rows: Vec<(usize, usize)> = rows.iter().filter_map(|(i, j)| i.zip(*j)).collect();
    let columns = pairs(old.columns(), new.columns(), &|i, j| {
        let all = same_rows
            .iter()
            .map(|(r, s)| similarity(&a[*r][i], &b[*s][j]));
        PLACE + all.sum::<f64>()
    });
    // The merged cells with the numbers of all rows and columns.
    let place = |list: &[Pair], of: &dyn Fn(&Pair) -> Option<usize>, n: usize| {
        let found = list.iter().position(|p| of(p) == Some(n));
        found.unwrap_or_default()
    };
    let moved = |merged: &Merged, of: &dyn Fn(&Pair) -> Option<usize>| {
        let row = place(&rows, of, merged.row);
        let column = place(&columns, of, merged.column);
        Merged {
            row,
            column,
            rows: place(&rows, of, merged.row + merged.rows - 1) + 1 - row,
            columns: place(&columns, of, merged.column + merged.columns - 1) + 1 - column,
        }
    };
    let olds = old.merged()?;
    let olds: Vec<Merged> = olds.iter().map(|m| moved(m, &|p| p.0)).collect();
    let merged = new.merged()?;
    let news: Vec<Merged> = merged.iter().map(|m| moved(m, &|p| p.1)).collect();
    let kept: Vec<Merged> = olds.iter().filter(|m| news.contains(m)).copied().collect();
    let mut all = rows.iter().chain(&columns);
    let is_grown = all.any(|p| p.0.is_none()) || kept.len() < olds.len();
    let mut all = rows.iter().chain(&columns);
    let is_shrunk = all.any(|p| p.1.is_none()) || kept.len() < news.len();
    Ok(Layout {
        new: Some(number),
        rows,
        columns,
        kept,
        merged,
        is_grown,
        is_shrunk,
    })
}

impl GridChanges<'_> {
    /// The tables that get rows and columns, or whose merged cells are separated, with all
    /// that will go later.
    pub(super) fn grown(&self) -> Vec<Shape> {
        let all = self.layouts.iter().enumerate();
        let all = all.filter(|(_, layout)| layout.is_grown);
        let shapes = all.map(|(table, layout)| Shape {
            table,
            rows: layout.rows.iter().map(|p| p.0).collect(),
            columns: layout.columns.iter().map(|p| p.0).collect(),
            merged: layout.kept.clone(),
            shown: self.shown(table),
        });
        shapes.collect()
    }

    fn shown(&self, table: usize) -> Shown {
        let layout = &self.layouts[table];
        Shown {
            name: self.old[table].name.clone(),
            rows: layout.rows.iter().map(|p| p.0).collect(),
            columns: layout.columns.iter().map(|p| p.0).collect(),
        }
    }

    /// The text for the element with all rows and columns, and in it which tables they are.
    /// `source` is the element that has them already.
    pub(super) fn text_between(&self, source: &DesignSource, own: &str) -> Outcome<Between> {
        let (Some(new), Some(own)) = (Text::new(source, self.new_text), Text::new(source, own))
        else {
            return Err("has no text".into());
        };
        let styles = |lines: &[&str]| -> Option<Vec<String>> {
            let start = lines.iter().position(|l| *l == "---- styles ----")?;
            let lines = lines[start + 1..].iter().take_while(|l| !is_heading(l));
            let names = lines.filter_map(|l| l.strip_prefix("cell ")?.split_once(':'));
            Some(names.map(|n| n.0.trim().to_owned()).collect())
        };
        let mut writer = Writer {
            changes: self,
            source,
            new: &new,
            old: Text::new(source, self.old_text),
            looks: styles(&new.lines),
            order: Vec::new(),
            out: Vec::new(),
        };
        writer.lines(new.text.clone(), Cell::Outside);
        let mut out: Vec<String> = Vec::new();
        let copy = |out: &mut Vec<String>, range: Range<usize>| {
            out.extend(new.whole[range].iter().map(|l| (*l).to_owned()));
        };
        copy(&mut out, 0..new.text.start);
        out.append(&mut writer.out);
        let tables = own.tables.clone();
        let tables = tables.map_or(Vec::new(), |t| own.lines[t].to_vec());
        let place = new.place_of_tables();
        copy(&mut out, new.text.end..place.start);
        out.extend(tables.iter().map(|l| (*l).to_owned()));
        out.extend(self.formulas_between(source, &new, &own));
        Ok(Between {
            text: out.join("\n") + "\n",
            order: writer.order,
        })
    }

    /// The formulas and scripts of the new text, with those for images of cells that go.
    fn formulas_between(
        &self,
        source: &DesignSource,
        new: &Text<'_>,
        own: &Text<'_>,
    ) -> Vec<String> {
        let headings: Vec<String> = { source.codes.iter() }
            .map(|c| c.heading())
            .chain(hide_formulas(&source.styles).into_iter().map(|f| f.0))
            .map(|heading| format!("---- {heading} ----"))
            .collect();
        let sections = |text: &Text<'_>| -> Vec<Range<usize>> {
            let first = text.place_of_tables().end;
            let all = first..text.lines.len();
            let is_start = |l: &usize| headings.iter().any(|h| h == text.lines[*l]);
            let mut starts: Vec<usize> = { all }.filter(is_start).collect();
            starts.push(text.lines.len());
            starts.windows(2).map(|w| w[0]..w[1]).collect()
        };
        let (olds, news) = (sections(own), sections(new));
        let count = |text: &Text<'_>, list: &[Range<usize>]| {
            { list.iter() }
                .filter(|s| text.lines[s.start] == IMAGE_HEADING)
                .count()
        };
        let mut out: Vec<String> = Vec::new();
        let mut copy = |text: &Text<'_>, range: Range<usize>| {
            out.extend(text.whole[range].iter().map(|l| (*l).to_owned()));
        };
        let mut at = new.place_of_tables().end;
        if count(own, &olds) > count(new, &news) {
            let words_of = |text: &Text<'_>, list: &[Range<usize>]| -> Vec<Vec<String>> {
                { list.iter() }
                    .map(|s| words(&text.lines, s.clone()))
                    .collect()
            };
            let (a, b) = (words_of(own, &olds), words_of(new, &news));
            let weight =
                |i: usize, j: usize| match own.lines[olds[i].start] == new.lines[news[j].start] {
                    true => 1.0 + similarity(&a[i], &b[j]),
                    false => 0.0,
                };
            for pair in pairs(olds.len(), news.len(), &weight) {
                match pair {
                    (_, Some(j)) => {
                        copy(new, at..news[j].end);
                        at = news[j].end;
                    }
                    (Some(i), None) if own.lines[olds[i].start] == IMAGE_HEADING => {
                        if let Some(first) = news.first().filter(|n| at < n.start) {
                            copy(new, at..first.start);
                            at = first.start;
                        }
                        copy(own, olds[i].clone());
                    }
                    _ => {}
                }
            }
        }
        copy(new, at..new.lines.len());
        out
    }

    /// The tables of the text between that lose rows, columns or cells, and those that go.
    pub(super) fn shrunk(&self, between: &Between) -> (Vec<Shape>, Vec<(usize, Shown)>) {
        let mut shapes = Vec::new();
        let mut gone = Vec::new();
        for (table, which) in between.order.iter().enumerate() {
            let Which::Old(number) = which else { continue };
            let layout = &self.layouts[*number];
            if layout.new.is_none() {
                gone.push((table, self.shown(*number)));
            } else if layout.is_shrunk {
                let staying = |pairs: &[Pair]| {
                    let all = pairs.iter().enumerate().filter(|p| p.1 .1.is_some());
                    all.map(|(i, _)| Some(i)).collect()
                };
                shapes.push(Shape {
                    table,
                    rows: staying(&layout.rows),
                    columns: staying(&layout.columns),
                    merged: layout.merged.clone(),
                    shown: self.shown(*number),
                });
            }
        }
        (shapes, gone)
    }

    /// The new text with the names that the tables have now. What it does not say about them
    /// is as it is now: `source` is the element with the new tables, and `own` its text.
    ///
    /// Without `has_names`, the styles and buttons have the names that they have by themselves
    /// and not those of the new text.
    pub(super) fn text_after(
        &self,
        source: &DesignSource,
        own: &str,
        has_names: bool,
    ) -> Outcome<String> {
        if self.new.is_empty() && Text::new(source, own).is_none() {
            // Without the tables, nothing is left.
            return Ok(own.to_owned());
        }
        let texts = Text::new(source, self.new_text).zip(Text::new(source, own));
        let (Some((new, own)), true) = (texts, source.tables.len() == self.new.len()) else {
            return Err("the tables cannot be changed in this way".into());
        };
        let old = Text::new(source, self.old_text);
        // Everything else is in the element already.
        let own_grids;
        let (base, grids) = match has_names {
            true => (&new, &self.new),
            false => {
                own_grids = grids(&own.lines, own.text.clone())?;
                (&own, &own_grids)
            }
        };
        if grids.len() != self.new.len() {
            return Err("the tables cannot be changed in this way".into());
        }
        let to_owned = |lines: &[&str]| lines.iter().map(|l| (*l).to_owned()).collect();
        let mut lines: Vec<String> = to_owned(&base.whole);
        let mut section = Vec::new();
        for (number, (grid, table)) in self.new.iter().zip(&source.tables).enumerate() {
            let given = is_given(&grid.name);
            let name = if given { &table.name } else { &grid.name };
            let at = grids[number].lines.start;
            if let Some(place) = begun(base.lines[at]) {
                lines[at].replace_range(place, name);
            }
            let mut below: Vec<(String, String)> = Vec::new();
            let present = own.below(&table.name);
            let columns = present.iter().find(|l| l.0 == COLUMNS).map_or("", |l| l.1);
            let given = new.below(&grid.name);
            let layout = self.layouts.iter().position(|l| l.new == Some(number));
            let old = layout.map(|at| {
                let lines = old
                    .as_ref()
                    .map_or(Vec::new(), |o| o.below(&self.old[at].name));
                (&self.layouts[at], lines)
            });
            let is_row = |key: &str| key.starts_with("row ") && key[4..].starts_with(digit);
            let is_place = |key: &str| is_row(key) || key.starts_with("cell ");
            // What is about rows and cells goes with them if nobody has changed it.
            let of = |lines: &[(&str, &str)]| -> Vec<(String, String)> {
                let lines = lines.iter().filter(|l| is_place(l.0));
                let mut lines: Vec<_> = lines.map(|l| (l.0.to_owned(), l.1.to_owned())).collect();
                lines.sort();
                lines
            };
            let moved = old.as_ref().filter(|o| of(&o.1) == of(&given));
            for (key, value) in &given {
                let same = |l: &&(&str, &str)| l.0 == COLUMNS && l.1 == *value;
                let is_old = old.as_ref().is_some_and(|o| o.1.iter().any(|l| same(&l)));
                let is_other = old.as_ref().is_some_and(|o| {
                    let columns = &o.0.columns;
                    columns.iter().any(|c| c.0.is_none() || c.1.is_none())
                });
                if *key == COLUMNS && is_old && is_other {
                    below.push((COLUMNS.to_owned(), columns.to_owned()));
                    continue;
                }
                match moved.filter(|_| is_place(key)) {
                    Some((layout, _)) => {
                        let key = moved_key(layout, key);
                        below.extend(key.map(|key| (key, (*value).to_owned())));
                    }
                    None => below.push(((*key).to_owned(), (*value).to_owned())),
                }
            }
            if !below.iter().any(|l| l.0 == COLUMNS) {
                below.insert(0, (COLUMNS.to_owned(), columns.to_owned()));
            }
            let words = match new.entry(&grid.name) {
                Some(entry) => new.lines[entry.start][grid.name.len() + 1..].trim(),
                None => {
                    let entry = own.entry(&table.name).ok_or("a table has no line")?;
                    own.lines[entry.start][table.name.len() + 1..].trim()
                }
            };
            section.push(format!("{name}: {words}"));
            section.extend(below.iter().map(|(k, v)| format!("    {k}: {v}")));
        }
        // Lines for tables that are not there are a mistake that is found later.
        if let Some(tables) = &new.tables {
            let known: Vec<Range<usize>> = (self.new.iter())
                .filter_map(|g| new.entry(&g.name))
                .collect();
            for line in tables.clone().skip(1) {
                let is_known = known.iter().any(|k| k.contains(&line));
                if !is_known && !new.lines[line].is_empty() {
                    section.push(new.lines[line].to_owned());
                }
            }
        }
        if !section.is_empty() {
            section.insert(0, HEADING.to_owned());
            section.push(String::new());
        }
        let place = base.place_of_tables();
        if place.start > 0 && !lines[place.start - 1].is_empty() && !section.is_empty() {
            section.insert(0, String::new());
        }
        // The formulas can have another order now.
        section.extend(to_owned(&own.whole[own.place_of_tables().end..]));
        lines.splice(place.start.., section);
        Ok(lines.join("\n") + "\n")
    }
}

fn digit(c: char) -> bool {
    c.is_ascii_digit()
}

/// Whether tables without an ID get this name.
fn is_given(name: &str) -> bool {
    let number = name.strip_prefix('t');
    number.is_some_and(|n| !n.is_empty() && n.chars().all(digit))
}

/// `row 2 label` or `cell 2,1 HTML id` with the new numbers, or nothing if it is gone.
fn moved_key(layout: &Layout, key: &str) -> Option<String> {
    let find = |pairs: &[Pair], number: &str| {
        let old = number.parse::<usize>().ok()?.checked_sub(1);
        let pair = pairs.iter().find(|p| p.0 == old && old.is_some())?;
        pair.1.map(|n| n + 1)
    };
    let (what, rest) = key.split_once(' ')?;
    let (place, kind) = rest.split_once(' ')?;
    Some(match place.split_once(',') {
        Some((row, column)) => {
            let (row, column) = (find(&layout.rows, row)?, find(&layout.columns, column)?);
            format!("{what} {row},{column} {kind}")
        }
        None => format!("{what} {} {kind}", find(&layout.rows, place)?),
    })
}

/// A text for the element that has all rows and columns, also those that go.
pub(super) struct Between {
    pub text: String,
    order: Vec<Which>,
}

/// Where lines of the text between are.
enum Cell {
    Outside,
    /// The number of the table, the row and the column.
    Old([usize; 3]),
    New,
}

impl Cell {
    /// Whether an old table was here.
    fn has(&self, table: &Grid) -> bool {
        match self {
            Cell::Outside => table.parent.is_none(),
            Cell::Old(place) => table.parent == Some(*place),
            Cell::New => false,
        }
    }
}

/// Writes the lines of the text between.
struct Writer<'w> {
    changes: &'w GridChanges<'w>,
    source: &'w DesignSource,
    new: &'w Text<'w>,
    old: Option<Text<'w>>,
    /// The looks of cells that the new text knows, if it has any.
    looks: Option<Vec<String>>,
    order: Vec<Which>,
    out: Vec<String>,
}

impl Writer<'_> {
    /// Lines of the new text with the tables in them.
    fn lines(&mut self, range: Range<usize>, cell: Cell) {
        let new = &self.changes.new;
        let layouts = &self.changes.layouts;
        // Old tables that were here and are gone, each behind the line that was before it.
        let mut gone: Vec<usize> = (0..self.changes.old.len())
            .filter(|n| layouts[*n].new.is_none() && cell.has(&self.changes.old[*n]))
            .collect();
        gone.reverse();
        let mut at = range.start;
        while at < range.end {
            let table = new.iter().position(|g| g.lines.start == at);
            let here = table.and_then(|t| layouts.iter().position(|l| l.new == Some(t)));
            // The old tables keep their order.
            let waits = |gone: usize| {
                let starts = layouts[..gone]
                    .iter()
                    .filter_map(|l| Some(new[l.new?].lines.start));
                { starts }.any(|start| (at..range.end).contains(&start))
            };
            while let Some(table) = gone.last().copied() {
                let is_first = here.is_some_and(|here| table < here);
                if !is_first && (waits(table) || !self.is_before(table, at)) {
                    break;
                }
                gone.pop();
                self.gone(table);
            }
            let Some(table) = table else {
                self.out.push(self.new.whole[at].to_owned());
                at += 1;
                continue;
            };
            match here {
                Some(old) => self.table(old),
                None => self.new_table(table),
            }
            at = new[table].lines.end;
        }
        for table in gone.into_iter().rev() {
            self.gone(table);
        }
    }

    /// Whether an old table that is gone was in front of this line of the new text.
    fn is_before(&self, table: usize, at: usize) -> bool {
        let Some(old) = &self.old else { return true };
        let grid = &self.changes.old[table];
        let line = self.new.lines[at];
        // The next line that both have tells the place.
        let rest = &old.lines[grid.lines.end..old.text.end];
        !line.is_empty()
            && rest.contains(&line)
            && !old.lines[old.text.start..grid.lines.start].contains(&line)
    }

    fn begin(&mut self, name: &str) {
        self.out.push(format!("{BEGUN}{name}]"));
    }

    /// The mark of a cell between, with a look that the new text knows.
    fn mark(&self, column: usize, covered: &str, old: Option<&GridCell>) -> String {
        let bars = if column == 0 { "||" } else { "|" };
        let mut out = format!("{bars}{covered}");
        let Some(looks) = self.looks.as_ref().filter(|_| covered.is_empty()) else {
            return out;
        };
        let line = old
            .zip(self.old.as_ref())
            .map(|(c, t)| t.lines[c.lines.start]);
        let own = line.and_then(|l| {
            let rest = &l[cell_mark(l)?..];
            Some(rest.strip_prefix('{')?.split_once('}')?.0)
        });
        let known = own.filter(|name| looks.iter().any(|l| l == name));
        let has_default = looks.is_empty() || looks.iter().any(|l| l == "default");
        let name = known.or(match has_default {
            true => None,
            false => looks.first().map(String::as_str),
        });
        if let Some(name) = name {
            out += &format!("{{{name}}}");
        }
        out
    }

    /// A table that stays, with all rows and columns.
    fn table(&mut self, number: usize) {
        let layout = &self.changes.layouts[number];
        let old = &self.changes.old[number];
        let Some(new) = layout.new.map(|n| &self.changes.new[n]) else {
            return;
        };
        self.order.push(Which::Old(number));
        let mut begin = self.new.lines[new.lines.start].to_owned();
        if let Some(place) = begun(&begin) {
            begin.replace_range(place, &self.source.tables[number].name);
        }
        self.out.push(begin);
        // There can be something in front of the first cell.
        let first = new.rows[0][0].lines.start;
        for line in new.lines.start + 1..first {
            self.out.push(self.new.whole[line].to_owned());
        }
        for (r, row) in layout.rows.iter().enumerate() {
            for (c, column) in layout.columns.iter().enumerate() {
                let covered = covered(&layout.kept, r, c);
                let old_cell = row.0.zip(column.0).map(|(r, c)| &old.rows[r][c]);
                let place = row.0.zip(column.0).map(|(r, c)| [number, r, c]);
                let Some((new_row, new_column)) = row.1.zip(column.1) else {
                    let mark = self.mark(c, covered, old_cell);
                    self.out.push(mark);
                    self.gone_in(place);
                    continue;
                };
                let cell = &new.rows[new_row][new_column];
                let line = self.new.whole[cell.lines.start];
                let rest = &line[cell_mark(line).unwrap_or(0)..];
                let mark = match cell.covered.is_some() || !covered.is_empty() {
                    // These have no look of their own.
                    true => self.mark(c, covered, old_cell),
                    false => format!("{}{rest}", if c == 0 { "||" } else { "|" }),
                };
                self.out.push(mark);
                let place = place.map_or(Cell::New, Cell::Old);
                self.lines(cell.lines.start + 1..cell.lines.end, place);
            }
        }
        self.out.push(END_LINE.to_owned());
    }

    /// A new table as it is, with a name that no other one has.
    fn new_table(&mut self, number: usize) {
        let lines = self.changes.new[number].lines.clone();
        for line in lines {
            let mut text = self.new.whole[line].to_owned();
            if let Some(place) = begun(self.new.lines[line]) {
                let inner = self.changes.new.iter().position(|g| g.lines.start == line);
                self.order.push(Which::New(inner.unwrap_or(number)));
                let is_known = |name: &str| self.source.tables.iter().any(|t| t.name == name);
                let mut name = format!("new-{}", self.order.len());
                while is_known(&name) {
                    name += "-1";
                }
                text.replace_range(place, &name);
            }
            self.out.push(text);
        }
    }

    /// The tables that a cell had that is gone.
    fn gone_in(&mut self, cell: Option<[usize; 3]>) {
        let Some(cell) = cell else { return };
        for number in 0..self.changes.old.len() {
            if self.changes.old[number].parent == Some(cell) {
                self.gone(number);
            }
        }
    }

    /// A table that is gone, without any contents.
    fn gone(&mut self, number: usize) {
        self.order.push(Which::Old(number));
        let grid = &self.changes.old[number];
        let layout = &self.changes.layouts[number];
        let name = self.source.tables[number].name.clone();
        self.begin(&name);
        for (r, row) in grid.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let mark = self.mark(c, covered(&layout.kept, r, c), Some(cell));
                self.out.push(mark);
                self.gone_in(Some([number, r, c]));
            }
        }
        self.out.push(END_LINE.to_owned());
    }
}

/// How a cell goes on: `>`, `v`, or nothing if it is a single one or has the contents.
pub(super) fn covered(merged: &[Merged], row: usize, column: usize) -> &'static str {
    let merged = merged.iter().find(|m| m.contains(row, column));
    match merged {
        Some(m) if !m.is_last(row, column) => m.mark(row),
        _ => "",
    }
}

/// Whether a text has other tables than the element, or tables with other rows, columns or
/// merged cells. [`replace_element_file`](crate::replace_element_file) can write such a text,
/// [`design_text_changes`](crate::design_text_changes) refuses it.
///
/// Returns an error for mistakes in the lines of the tables.
pub fn has_other_tables(source: &DesignSource, text: &str) -> nsf_core::Result<bool> {
    let own = own_text(source);
    let changes = grid_changes(source, &own, text);
    let changes = changes.map_err(|e| crate::edit::refuse(&source.title, e))?;
    Ok(changes.is_some())
}

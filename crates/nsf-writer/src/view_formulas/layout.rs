//! Add, remove and move the columns of a view.

use std::collections::HashSet;

use nsf_core::{encode_lmbcs, FontStyle, Formula, Locale, Timedate};

use super::calendar::CalendarLines;
use super::columns::{
    all_changes, heading_changes, Heading, FLAGS, SECOND_COLUMN, SECOND_DESCENDING, SECOND_NUMBER,
};
use super::looks::{LookLines, Styles};
use super::new::{ABOUT_COLUMN, COLUMN as PLAIN_COLUMN};
use super::{
    constant, field, same_name, Column, ColumnChange, Format, Part, Place, SharedColumns, Taking,
    ViewFormulas, COLUMN_2, COLUMN_2_SIGNATURE, FLAGS_3, HAS_HIDE_FORMULA, HIDE_SIZE, IMAGE_SIZE,
    ROW_FUNCTIONS,
};
use crate::edit::{put_u16, u16_of};

/// The font of the values, and that of the title in the 46 bytes of a column.
const FONT: std::ops::Range<usize> = 14..18;
const TITLE_FONT: std::ops::Range<usize> = 2..6;

/// Where a column of the changed view comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnPlace {
    /// A column that the view has already, with its number from 0.
    Present(usize),
    New(Box<NewColumn>),
}

/// A column that a view gets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewColumn {
    /// Name, title and properties, as in the text of a view: `Total "Total"
    /// (width 12, right, sum)`. A column with a formula needs no name. `(shared column
    /// Total)` is enough for a copy of a shared column.
    pub heading: String,
    /// Empty if the column shows the field with its name.
    pub formula: String,
    /// Empty if no formula hides the column.
    pub hidden_when: String,
    /// The fonts of the values and the title. Without them, the column looks like the
    /// one beside it.
    pub font: Option<FontStyle>,
    pub title_font: Option<FontStyle>,
    /// How numbers, dates and names look, as in the text of the view, or empty.
    pub numbers: String,
    pub dates: String,
    pub names: String,
    /// The image for the twisties: its name between quotes, a formula behind an empty
    /// line, or empty.
    pub twistie_image: String,
    /// The title, an alias or the universal ID of the view that a click on the title
    /// opens, or empty.
    pub opens: String,
}

/// Parts that only some columns have. They are behind each other: first all of
/// the first kind, then those of the next one.
#[derive(Clone, Copy)]
struct OptionalPart {
    flag: usize,
    size: fn(&[u8]) -> Option<usize>,
}

const IMAGE_RECORD: [u8; 2] = [0xF6, 0xFF];

fn word(data: &[u8], at: usize) -> Option<usize> {
    data.get(at..at + 2).map(|s| u16_of(s, 0))
}

fn bytes(data: &[u8], at: std::ops::Range<usize>) -> Option<usize> {
    Some(data.get(at)?.iter().map(|b| usize::from(*b)).sum())
}

/// A record with this signature and its size behind it.
fn record(data: &[u8], signature: &[u8; 2]) -> Option<usize> {
    data.starts_with(signature).then(|| word(data, 2))?
}

/// The formats of times and numbers with their signs, that of names, a title that the view
/// does not show, the name of the shared column, and more about the column.
const OPTIONAL: [OptionalPart; 6] = [
    OptionalPart {
        flag: 0x0040,
        size: |d| d.starts_with(b"XC").then(|| Some(30 + bytes(d, 15..19)?))?,
    },
    OptionalPart {
        flag: 0x0080,
        size: |d| {
            let signs = || Some(52 + word(d, 8)? + word(d, 12)? + bytes(d, 33..34)?);
            d.starts_with(b"YC").then(signs)?
        },
    },
    OptionalPart {
        flag: 0x0800,
        size: |d| record(d, b"`C"),
    },
    OptionalPart {
        flag: 0x1000,
        size: |d| Some(2 + word(d, 0)?),
    },
    OptionalPart {
        flag: 0x2000,
        size: |d| Some(2 + word(d, 0)?),
    },
    OptionalPart {
        flag: 0x8000,
        size: |d| record(d, b"aC"),
    },
];

/// What `$ViewFormat` has behind the texts of the columns.
#[derive(Debug, PartialEq)]
pub(super) struct Rest {
    view: Vec<u8>,
    pub columns: Vec<MoreAboutColumn>,
    more: Vec<u8>,
    /// With the image in the background, if there is one.
    pub even_more: Vec<u8>,
    /// Zeros.
    end: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct MoreAboutColumn {
    pub about: Vec<u8>,
    /// The formula that hides it, and the image for its twisties.
    pub hides: Vec<u8>,
    pub optional: [Vec<u8>; OPTIONAL.len()],
}

fn take<'a>(rest: &mut &'a [u8], size: usize) -> Option<&'a [u8]> {
    let (start, end) = (rest.get(..size)?, rest.get(size..)?);
    *rest = end;
    Some(start)
}

/// A part that starts with its size.
fn take_sized<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let size = word(rest, 0)?;
    take(rest, size).filter(|part| part.len() >= 2)
}

impl Rest {
    /// `None` if there is something that is not understood.
    pub(super) fn read(mut data: &[u8], count: usize) -> Option<Self> {
        let rest = &mut data;
        let view = take_sized(rest)?.to_vec();
        let mut columns = Vec::new();
        for _ in 0..count {
            let about = take(rest, COLUMN_2)?.to_vec();
            if word(&about, 0) != Some(COLUMN_2_SIGNATURE) {
                return None;
            }
            columns.push(MoreAboutColumn {
                about,
                ..Default::default()
            });
        }
        // Views of old versions do not have it.
        let more = match rest.is_empty() {
            true => Vec::new(),
            false => take_sized(rest)?.to_vec(),
        };
        for column in &mut columns {
            let size = word(&column.about, HIDE_SIZE)? + word(&column.about, IMAGE_SIZE)?;
            column.hides = take(rest, size)?.to_vec();
        }
        let mut even_more = match rest.is_empty() {
            true => Vec::new(),
            false => take_sized(rest)?.to_vec(),
        };
        if rest.starts_with(&IMAGE_RECORD) {
            let size = word(rest, 2)?.next_multiple_of(2);
            even_more.extend(take(rest, size)?);
        }
        for (i, part) in OPTIONAL.iter().enumerate() {
            for column in &mut columns {
                if word(&column.about, FLAGS_3)? & part.flag != 0 {
                    let size = (part.size)(rest)?;
                    column.optional[i] = take(rest, size)?.to_vec();
                }
            }
        }
        rest.iter().all(|b| *b == 0).then(|| Self {
            view,
            columns,
            more,
            even_more,
            end: rest.to_vec(),
        })
    }

    /// Can columns have the parts that are not in all of them?
    pub(super) fn has_place_for_more(&self) -> bool {
        !self.more.is_empty() && !self.even_more.is_empty()
    }

    pub(super) fn write(&self) -> Vec<u8> {
        let mut out = self.view.clone();
        out.extend(self.columns.iter().flat_map(|c| &c.about));
        out.extend(&self.more);
        out.extend(self.columns.iter().flat_map(|c| &c.hides));
        out.extend(&self.even_more);
        for i in 0..OPTIONAL.len() {
            out.extend(self.columns.iter().flat_map(|c| &c.optional[i]));
        }
        out.extend(&self.end);
        out
    }
}

impl Format {
    /// Put the columns in this order, with new ones between them. New columns have
    /// the fonts of the one in front of them, or else of the next one.
    pub(super) fn arrange(
        &mut self,
        order: &[ColumnPlace],
        shared: &SharedColumns,
        locale: &Locale,
        created: Timedate,
    ) -> Result<(), String> {
        let count = self.columns.len();
        let mut places = vec![None; count];
        for (new, place) in order.iter().enumerate() {
            if let ColumnPlace::Present(old) = place {
                let place = places.get_mut(*old);
                let place = place.ok_or_else(|| format!("the view has only {count} columns"))?;
                if place.replace(new).is_some() {
                    return Err(format!("column {} is given twice", old + 1));
                }
            }
        }
        if count > 0 && order.is_empty() {
            return Err("a view needs at least one column".into());
        }
        let rest = Rest::read(&self.rest, count);
        let mut rest = rest.ok_or("the columns have an unknown layout")?;
        // A column that is removed now does not leave its name to a new one.
        let taken = self.columns.iter().filter_map(|c| number_of(&c.name)).max();
        let taken = taken.unwrap_or(0);
        let old_columns = std::mem::take(&mut self.columns);
        let mut old: Vec<_> = old_columns
            .into_iter()
            .zip(std::mem::take(&mut rest.columns))
            .map(Some)
            .collect();
        let fonts: Vec<_> = (old.iter().flatten())
            .map(|(column, more)| (column.data[FONT].to_vec(), more.about[TITLE_FONT].to_vec()))
            .collect();
        for (at, place) in order.iter().enumerate() {
            let (column, more) = match place {
                ColumnPlace::Present(old_at) => {
                    let (mut column, mut more) = old[*old_at].take().unwrap_or_else(plain);
                    move_second_column(&mut column, &mut more, &places)?;
                    (column, more)
                }
                ColumnPlace::New(_) => {
                    let (mut column, mut more) = plain();
                    let present = |place: &ColumnPlace| match place {
                        ColumnPlace::Present(old) => Some(&fonts[*old]),
                        ColumnPlace::New(_) => None,
                    };
                    let before = order[..at].iter().rev().find_map(present);
                    if let Some((font, title)) =
                        before.or_else(|| order[at..].iter().find_map(present))
                    {
                        column.data[FONT].copy_from_slice(font);
                        more.about[TITLE_FONT].copy_from_slice(title);
                    }
                    (column, more)
                }
            };
            self.columns.push(column);
            rest.columns.push(more);
        }
        let number = |e: nsf_core::Error| e.to_string();
        put_u16(&mut self.head, 2, order.len(), "number of columns").map_err(number)?;
        self.rest = rest.write();

        let new: Vec<_> = (order.iter().enumerate())
            .filter_map(|(at, place)| match place {
                ColumnPlace::Present(_) => None,
                ColumnPlace::New(new) => Some((at, new)),
            })
            .collect();
        let at_column = |at: usize| move |e: String| format!("column {}: {e}", at + 1);
        // All names are needed to find free ones.
        let mut headings = Vec::new();
        for (at, new) in &new {
            let heading = Heading::parse(&new.heading).map_err(at_column(*at))?;
            self.columns[*at].name = encode_lmbcs(heading.name);
            headings.push(heading);
        }
        let taking = Taking {
            all: shared,
            locale,
            now: created,
            taken,
            is_new: true,
        };
        for ((at, new), heading) in new.iter().zip(&headings) {
            (self.fill_new(*at, new, heading, &taking)).map_err(at_column(*at))?;
        }
        Ok(())
    }

    /// Title, properties and formulas of a new column, which has its name already.
    fn fill_new(
        &mut self,
        at: usize,
        new: &NewColumn,
        heading: &Heading<'_>,
        taking: &Taking<'_>,
    ) -> Result<(), String> {
        let (locale, created, taken) = (taking.locale, taking.now, taking.taken);
        if heading.whole().is_some() {
            return self.take_shared(at, new, taking).map(|_| ());
        }
        if new.heading.contains('\u{FFFD}') {
            return Err("the line has a character that the text cannot show".into());
        }
        let mut changes = all_changes(heading);
        changes.extend(new.font.clone().map(ColumnChange::Font));
        changes.extend(new.title_font.clone().map(ColumnChange::TitleFont));
        for (text, change) in [
            (
                &new.numbers,
                ColumnChange::Numbers as fn(String) -> ColumnChange,
            ),
            (&new.dates, ColumnChange::Dates),
            (&new.names, ColumnChange::Names),
            (&new.twistie_image, ColumnChange::TwistieImage),
            (&new.opens, ColumnChange::Opens),
        ] {
            if !text.is_empty() {
                changes.push(change(text.clone()));
            }
        }
        for change in changes {
            self.change(at, &change, taking)?;
        }
        if heading.shared.is_some() {
            self.take_shared(at, new, taking)?;
            return self.hide_new(at, new, locale, created);
        }
        let name = self.columns[at].name.clone();
        let mut others = (self.columns.iter().enumerate())
            .filter(|(i, c)| *i != at && !name.is_empty() && c.name.eq_ignore_ascii_case(&name));
        if new.formula.is_empty() {
            if name.is_empty() {
                return Err("needs the name of a field or a formula".into());
            }
            if others.any(|(_, c)| !c.shows_field()) {
                let detail = format!("the name {} belongs to another column", heading.name);
                return Err(detail + ", which has a formula");
            }
        } else {
            let is_used = others.next().is_some();
            let formula = Formula::parse(&new.formula, locale).map_err(|e| e.to_string())?;
            if let Some(function) = ROW_FUNCTIONS.iter().find(|f| formula.calls(f)) {
                return Err(format!("@{function} is not supported"));
            }
            let shows_same = field(&formula).is_some_and(|f| same_name(&name, f));
            // A copy of another line has its name, too.
            let is_copy = is_used && !shows_same;
            if is_copy && number_of(&name).is_none() {
                let detail = format!("another column has the name {}", heading.name);
                return Err(detail + "; without a name, the column gets a free one");
            }
            if name.is_empty() || is_copy {
                let free = self.new_name_after(taken);
                self.columns[at].name = field(&formula).map_or(free, encode_lmbcs);
                self.count_name(at);
            }
            let column = &mut self.columns[at];
            column.constant = constant(&formula)
                .filter(|_| column.can_be_constant())
                .unwrap_or_default();
            let name = nsf_core::decode_lmbcs(&column.name);
            let compiled = formula.compile_column(&name, locale, created);
            column.formula = compiled.map_err(|e| e.to_string())?;
        }
        self.hide_new(at, new, locale, created)
    }

    /// The formula that hides a new column.
    fn hide_new(
        &mut self,
        at: usize,
        new: &NewColumn,
        locale: &Locale,
        created: Timedate,
    ) -> Result<(), String> {
        if !new.hidden_when.is_empty() {
            let fail = |e: nsf_core::Error| format!("hidden when: {e}");
            let formula = Formula::parse(&new.hidden_when, locale);
            let formula = formula.map_err(|e| format!("hidden when: {e}"))?;
            let formula = formula.compile(locale, created).map_err(fail)?;
            let flags = u16_of(&self.rest, 0) + COLUMN_2 * at + FLAGS_3;
            let present = self.flags_3(at).unwrap_or(0);
            put_u16(&mut self.rest, flags, present | HAS_HIDE_FORMULA, "").map_err(fail)?;
            (self.put_hide_formula(at, &formula, true)).ok_or("hidden when: does not fit")?;
        }
        Ok(())
    }
}

/// A column as Notes writes it without any settings.
fn plain() -> (Column, MoreAboutColumn) {
    let column = Column {
        data: PLAIN_COLUMN.to_vec(),
        name: Vec::new(),
        title: Vec::new(),
        formula: Vec::new(),
        constant: Vec::new(),
    };
    let more = MoreAboutColumn {
        about: ABOUT_COLUMN.to_vec(),
        ..Default::default()
    };
    (column, more)
}

/// After a click, a view can also be sorted by a second column, which is given by
/// its number.
fn move_second_column(
    column: &mut Column,
    more: &mut MoreAboutColumn,
    places: &[Option<usize>],
) -> Result<(), String> {
    let flags = u16_of(&column.data, FLAGS);
    // Without the flag, the number can be anything.
    let Some(place) = places.get(u16_of(&more.about, SECOND_NUMBER)) else {
        return Ok(());
    };
    let at = place.unwrap_or(0) as u16;
    more.about[SECOND_NUMBER..SECOND_NUMBER + 2].copy_from_slice(&at.to_le_bytes());
    if place.is_none() {
        let flags = flags & !(SECOND_COLUMN | SECOND_DESCENDING);
        column.data[FLAGS..FLAGS + 2].copy_from_slice(&(flags as u16).to_le_bytes());
    }
    Ok(())
}

/// The number in a name such as `$5`.
pub(super) fn number_of(name: &[u8]) -> Option<usize> {
    let digits = std::str::from_utf8(name.strip_prefix(b"$")?).ok()?;
    let is_number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    digits.parse().ok().filter(|_| is_number)
}

/// The lines of a column in the text of a view.
struct Lines<'a> {
    heading: &'a str,
    part: &'a Part,
    hidden: Option<&'a Part>,
    look: LookLines,
}

impl Lines<'_> {
    fn is_same(&self, other: &Lines<'_>) -> bool {
        self.heading == other.heading && self.look == other.look && self.has_same_formulas(other)
    }

    fn has_same_formulas(&self, other: &Lines<'_>) -> bool {
        let same = |a: Option<&Part>, b: Option<&Part>| match (a, b) {
            (Some(a), Some(b)) => a.has_same_text(b),
            (a, b) => a.is_none() && b.is_none(),
        };
        self.part.has_same_text(other.part) && same(self.hidden, other.hidden)
    }
}

/// Separates the columns from the other lines.
fn columns_of(parts: &[Part]) -> Result<(Vec<Lines<'_>>, Vec<&Part>), String> {
    let mut columns: Vec<Lines<'_>> = Vec::new();
    let mut others = Vec::new();
    for part in parts {
        match (part.place, columns.last_mut()) {
            (Some(Place::Column(_)), _) => columns.push(Lines {
                heading: part.line.split_once(':').map_or("", |l| l.1).trim(),
                part,
                hidden: None,
                look: LookLines::default(),
            }),
            (Some(Place::Look(_)), Some(column)) => column.look.add(part)?,
            (Some(Place::Hidden(_)), Some(column)) if column.hidden.is_none() => {
                column.hidden = Some(part);
            }
            _ => others.push(part),
        }
    }
    Ok((columns, others))
}

/// Someone who changes nothing but the numbers wants to move columns.
pub(super) fn check_numbers(parts: &[Part]) -> Result<(), String> {
    let mut last = 0;
    for part in parts {
        if let Some(Place::Column(number)) = part.place {
            if number < last {
                let detail = "the order of the lines counts, not their numbers; to move a \
                              column, move its lines";
                return Err(format!("line {}: {detail}", part.number));
            }
            last = number;
        }
    }
    Ok(())
}

/// What the lines say about a column.
fn new_column(column: &Lines<'_>, styles: &Styles) -> Result<NewColumn, String> {
    let fail = |detail: &str| Err(format!("line {}: {detail}", column.part.number));
    let text = |part: Option<&Part>| match part {
        Some(part) => Ok(part.checked_text()?.to_owned()),
        None => Ok::<_, String>(String::new()),
    };
    if column.hidden.is_some_and(|h| h.text.is_empty()) {
        return fail("the formula that hides the column is missing");
    }
    let is_short = Heading::parse(column.heading).is_ok_and(|h| h.is_short);
    let has_more = !column.part.text.is_empty() || column.hidden.is_some();
    if is_short && (has_more || column.look != LookLines::default()) {
        return fail(ONLY_ONE_LINE);
    }
    if is_short {
        return Ok(NewColumn {
            heading: column.heading.to_owned(),
            ..NewColumn::default()
        });
    }
    let [font, title_font] = styles.fonts_of(column.part, &column.look)?;
    let mut out = NewColumn {
        font,
        title_font,
        heading: column.heading.to_owned(),
        formula: text(Some(column.part))?,
        hidden_when: text(column.hidden)?,
        ..NewColumn::default()
    };
    column.look.complete(&mut out);
    Ok(out)
}

pub(super) const ONLY_ONE_LINE: &str =
    "the formula and the look come from the shared column; remove the lines below this one";

/// Compares the columns of two texts, and returns the lines that belong to none.
///
/// A column is known by its name, and the order is that of the lines. Several
/// columns can have the same name; those that were not edited are found first.
pub(super) fn compare_columns<'a>(
    old: &'a [Part],
    new: &'a [Part],
    changes: &mut ViewFormulas,
) -> Result<(Vec<&'a Part>, Vec<&'a Part>), String> {
    let (old, mut old_others) = columns_of(old)?;
    let (new, mut new_others) = columns_of(new)?;
    let old_styles = Styles::take(&mut old_others)?;
    let new_styles = Styles::take(&mut new_others)?;
    if new_styles.is_missing(&old_styles) {
        return Err(format!("the line '{}' is missing", super::looks::HEADING));
    }
    let old_calendar = CalendarLines::take(&mut old_others)?;
    let new_calendar = CalendarLines::take(&mut new_others)?;
    changes.calendar = old_calendar.changes(&old_styles, &new_calendar, &new_styles)?;
    let at_line = |lines: &Lines<'_>, detail: &str| format!("line {}: {detail}", lines.part.number);

    let mut found: Vec<Option<usize>> = vec![None; new.len()];
    let mut left: Vec<usize> = (0..old.len()).collect();
    for (at, column) in new.iter().enumerate() {
        if let Some(i) = left.iter().position(|o| old[*o].is_same(column)) {
            found[at] = Some(left.remove(i));
        }
    }
    // The line of a shared column that is still the short one, with which it was added.
    for (at, column) in new.iter().enumerate() {
        let heading = Heading::parse(column.heading).ok();
        let Some(short) = heading.filter(|h| h.is_short && found[at].is_none()) else {
            continue;
        };
        let same = |i: &usize| {
            let heading = Heading::parse(old[*i].heading);
            heading.is_ok_and(|h| {
                h.shared == short.shared && (short.name.is_empty() || h.name == short.name)
            })
        };
        if let Some(place) = left.iter().position(same) {
            found[at] = Some(left.remove(place));
        }
    }
    let mut seen = HashSet::new();
    for at in 0..new.len() {
        if found[at].is_some() {
            continue;
        }
        let key = |lines: &Lines<'_>| -> Result<_, String> {
            let heading = Heading::parse(lines.heading).map_err(|e| at_line(lines, &e))?;
            Ok((heading.name.to_owned(), heading.shared))
        };
        let name = key(&new[at])?;
        if !seen.insert(name.clone()) {
            continue;
        }
        let mut same_old = Vec::new();
        for i in &left {
            if key(&old[*i])? == name {
                same_old.push(*i);
            }
        }
        let mut same_new = Vec::new();
        for i in (at..new.len()).filter(|i| found[*i].is_none()) {
            if key(&new[i])? == name {
                same_new.push(i);
            }
        }
        if same_old.is_empty() {
            continue;
        }
        if same_old.len() != same_new.len() {
            let detail = "several columns have this name, and it is not clear which one was \
                          changed; add or remove one in a step of its own";
            return Err(at_line(&new[at], detail));
        }
        for (old, new) in same_old.into_iter().zip(same_new) {
            left.retain(|i| *i != old);
            found[new] = Some(old);
        }
    }

    // A column that becomes a shared one, or no longer is one.
    for (at, column) in new.iter().enumerate() {
        let is_name = |lines: &Lines<'_>, name: &str| {
            Heading::parse(lines.heading).is_ok_and(|h| h.name == name)
        };
        let heading = Heading::parse(column.heading).ok();
        let Some(wanted) = heading.filter(|h| found[at].is_none() && !h.name.is_empty()) else {
            continue;
        };
        let mut same = left.iter().filter(|i| is_name(&old[**i], wanted.name));
        let first = same.next().copied();
        let mut others = new.iter().zip(&found).enumerate();
        let is_single = same.next().is_none()
            && !others.any(|(i, (c, f))| i != at && f.is_none() && is_name(c, wanted.name));
        if let Some(only) = first.filter(|_| is_single) {
            left.retain(|i| *i != only);
            found[at] = Some(only);
        }
    }

    // The short line can have the title of a shared column, and the view its alias. If it
    // is another shared column, the old copy becomes that one.
    for (at, column) in new.iter().enumerate() {
        let is_copy = |lines: &Lines<'_>, is_short: bool| {
            Heading::parse(lines.heading)
                .is_ok_and(|h| h.is_short == is_short && h.whole().is_some())
        };
        if found[at].is_none() && is_copy(column, true) {
            if let Some(place) = left
                .iter()
                .position(|i| *i == at && is_copy(&old[*i], false))
            {
                found[at] = Some(left.remove(place));
            }
        }
    }

    // A column that got a free name before, in a text that does not have it yet.
    for (at, column) in new.iter().enumerate() {
        let heading = Heading::parse(column.heading);
        let Some(wanted) = heading
            .ok()
            .filter(|h| found[at].is_none() && h.name.is_empty() && !h.is_short)
        else {
            continue;
        };
        let same = |i: &usize| {
            let heading = Heading::parse(old[*i].heading);
            let formula_only = |h: &Heading<'_>| h.shared.as_ref().map(|s| s.formula_only);
            heading.is_ok_and(|h| {
                let is_same = h.shared == wanted.shared
                    || formula_only(&h) == formula_only(&wanted)
                        && all_changes(&h) == all_changes(&wanted);
                h.title == wanted.title && is_same
            }) && !old[*i].part.text.is_empty()
        };
        if let Some(place) = left.iter().position(same) {
            found[at] = Some(left.remove(place));
        }
    }

    for (at, column) in new.iter().enumerate() {
        let Some(old_at) = found[at] else {
            // Nothing but another name: this is no new column.
            for i in &left {
                let (a, b) = (
                    Heading::parse(old[*i].heading),
                    Heading::parse(column.heading),
                );
                let same = a.is_ok_and(|a| {
                    b.is_ok_and(|b| {
                        all_changes(&a) == all_changes(&b) && a.shared == b.shared && !b.is_short
                    })
                });
                let same = same && old[*i].look == column.look;
                if same && old[*i].has_same_formulas(column) {
                    let detail = "the name of a column cannot be changed; to show another field, \
                                  write its name below this line, after 4 spaces";
                    return Err(at_line(column, detail));
                }
            }
            continue;
        };
        let before = &old[old_at];
        let was = Heading::parse(before.heading).map_err(|e| at_line(before, &e))?;
        let is = Heading::parse(column.heading).map_err(|e| at_line(column, &e))?;
        if was.shared != is.shared {
            let given = Box::new(new_column(column, &new_styles)?);
            changes
                .properties
                .push((old_at, ColumnChange::Shared(given)));
        } else if is.is_short {
            new_column(column, &new_styles)?;
        }
        // Everything else comes from the shared column.
        if is.is_short || was.shared != is.shared && is.whole().is_some() {
            continue;
        }
        // First of all: a click can sort the view from then on.
        if column.look.opens().is_empty() && !before.look.opens().is_empty() {
            let gone = ColumnChange::Opens(String::new());
            changes.properties.push((old_at, gone));
        }
        if before.heading != column.heading {
            let new = heading_changes(before.heading, column.heading);
            let new = new.map_err(|e| at_line(column, &e))?;
            let new = new.into_iter().map(|c| (old_at, c));
            changes
                .properties
                .extend(new.collect::<Vec<(usize, ColumnChange)>>());
        }
        let fonts = old_styles.fonts_of(before.part, &before.look)?;
        let [font, title] = new_styles.fonts_of(column.part, &column.look)?;
        let mut looks = Vec::new();
        looks.extend(
            font.filter(|f| fonts[0].as_ref() != Some(f))
                .map(ColumnChange::Font),
        );
        looks.extend(
            title
                .filter(|f| fonts[1].as_ref() != Some(f))
                .map(ColumnChange::TitleFont),
        );
        type Property = (fn(&LookLines) -> &str, fn(String) -> ColumnChange);
        let properties: [Property; 4] = [
            (LookLines::numbers, ColumnChange::Numbers),
            (LookLines::dates, ColumnChange::Dates),
            (LookLines::names, ColumnChange::Names),
            (LookLines::twistie_image, ColumnChange::TwistieImage),
        ];
        for (value, change) in properties {
            let new = value(&column.look);
            if new != value(&before.look) {
                looks.push(change(new.to_owned()));
            }
        }
        let opens = column.look.opens();
        if !opens.is_empty() && opens != before.look.opens() {
            looks.push(ColumnChange::Opens(opens.to_owned()));
        }
        changes
            .properties
            .extend(looks.into_iter().map(|c| (old_at, c)));
        // Without a formula, it is that of the shared column.
        let takes_formula =
            is.shared.is_some() && (was.shared != is.shared || column.part.text.is_empty());
        if !takes_formula {
            if let Some(text) = column.part.changed_text(before.part)? {
                changes.columns.push((old_at, text));
            }
        }
        match (before.hidden, column.hidden) {
            (Some(before), Some(hidden)) => {
                if let Some(text) = hidden.changed_text(before)? {
                    changes.hidden.push((old_at, text));
                }
            }
            (None, None) => {}
            _ => {
                let detail = "'hidden when:' can only be changed, not added to a column that \
                              the view has already, or removed from it";
                return Err(at_line(column, detail));
            }
        }
    }

    let names = |columns: &[Lines<'_>]| -> Vec<(String, String)> {
        columns.iter().map(|c| c.look.fonts()).collect()
    };
    let stays = found
        .iter()
        .map(|f| f.unwrap_or(old.len()))
        .eq(0..old.len());
    // The names are kept with the numbers of the columns.
    if new_styles != old_styles
        || names(&old) != names(&new)
        || old_calendar.font_names() != new_calendar.font_names()
        || !stays && new_styles.has_names()
    {
        changes.styles = Some(new_styles.stored(&names(&new), &new_calendar));
    }
    if stays {
        return Ok((old_others, new_others));
    }
    if new.is_empty() {
        return Err("a view needs at least one column".into());
    }
    let mut order = Vec::new();
    for (column, found) in new.iter().zip(found) {
        order.push(match found {
            Some(old) => ColumnPlace::Present(old),
            None => ColumnPlace::New(Box::new(new_column(column, &new_styles)?)),
        });
    }
    changes.order = Some(order);
    Ok((old_others, new_others))
}

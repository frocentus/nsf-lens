//! Title, width, sorting and other properties of the columns of a view.

use nsf_core::{encode_lmbcs, ColumnAlignment, ColumnSort, ViewTotal};

use super::{
    Format, COLUMN_2, COLUMN_FLAGS_2, SEPARATE_VALUES, SORTING_COLUMN, SORTING_HEAD, TOTAL,
};
use crate::edit::{put_u16, u16_of};

pub(super) const FLAGS: usize = 2;
const WIDTH: usize = 12;
const SORTED: usize = 0x0001;
const CATEGORY: usize = 0x0002;
const DESCENDING: usize = 0x0004;
const HIDDEN: usize = 0x0008;
const RESPONSES_ONLY: usize = 0x0010;
const CLICK_ASCENDING: usize = 0x0100;
const CLICK_DESCENDING: usize = 0x0200;
/// A click on the title opens another view.
const CLICK_OPENS_VIEW: usize = 0x0800;
/// After a click, the view is also sorted by a second column.
pub(super) const SECOND_COLUMN: usize = 0x1000;
pub(super) const SECOND_DESCENDING: usize = 0x2000;
const IGNORES_CASE: usize = 0x4000;
const IGNORES_ACCENTS: usize = 0x8000;
const ALIGNMENT: usize = 0x0003;
/// The number of the second column, in the 46 bytes of a column.
pub(super) const SECOND_NUMBER: usize = 22;

/// The start of a sorting and of its keys.
const SORTING_MARK: u8 = 0x44;
const KEY_MARK: u8 = 0x66;
const KEY_CATEGORY: u8 = 7;
const KEY_UNSORTED: u8 = 0x10;

/// A new property of a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnChange {
    Title(String),
    /// In eighths of the width of a character.
    Width(u16),
    Sort(Option<ColumnSort>),
    /// By which orders the user can sort with a click on the title.
    Click {
        ascending: bool,
        descending: bool,
    },
    Hidden(bool),
    ResponsesOnly(bool),
    /// Whether each of several values gets a row.
    SeparateValues(bool),
    Alignment(ColumnAlignment),
    Total(Option<ViewTotal>),
}

impl ColumnChange {
    /// Does the change concern the sortings of the view?
    pub(super) fn sorts(&self) -> bool {
        matches!(
            self,
            Self::Sort(_) | Self::Click { .. } | Self::SeparateValues(_)
        )
    }
}

/// What the text of a view tells about a column behind its number.
#[derive(Debug, PartialEq)]
pub(super) struct Heading<'a> {
    pub name: &'a str,
    pub title: &'a str,
    width: u16,
    sort: Option<ColumnSort>,
    ascending: bool,
    descending: bool,
    hidden: bool,
    responses_only: bool,
    separate_values: bool,
    alignment: ColumnAlignment,
    total: Option<ViewTotal>,
    pub shared: Option<&'a str>,
}

impl<'a> Heading<'a> {
    pub(super) fn parse(text: &'a str) -> Result<Self, String> {
        let start = " (width ";
        let missing = || "the properties of a column start with its width, as in (width 10)";
        let (label, properties) = match text.rfind(start) {
            Some(at) => (&text[..at], &text[at + start.len()..]),
            // Neither name nor title.
            None => ("", text.strip_prefix(&start[1..]).ok_or_else(missing)?),
        };
        let properties = properties.strip_suffix(')').ok_or_else(missing)?;
        // A new column can come without a name.
        let start = label.trim_start();
        let split = match start.strip_prefix('"').ok_or(start) {
            Ok(title) => Some(("", title)),
            Err(label) => label.split_once(" \""),
        };
        let (name, title) = match split {
            Some((name, title)) => {
                let title = title.strip_suffix('"');
                (
                    name,
                    title.ok_or("the title needs a quotation mark at its end")?,
                )
            }
            None => (label.trim(), ""),
        };
        let (width, mut rest) = properties.split_once(", ").unwrap_or((properties, ""));
        let eighths = width.parse::<f64>().map(|w| w * 8.0);
        let eighths = eighths.ok().filter(|w| (0.0..=65_535.0).contains(w));
        let eighths = eighths.filter(|w| w.fract() == 0.0);
        let width = eighths.ok_or("the width is a number such as 10 or 7.5, in steps of 0.125")?;
        let mut out = Self {
            name,
            title,
            width: width as u16,
            sort: None,
            ascending: false,
            descending: false,
            hidden: false,
            responses_only: false,
            separate_values: false,
            alignment: ColumnAlignment::Left,
            total: None,
            shared: None,
        };
        let mut category = false;
        while !rest.is_empty() {
            // The name of a shared column can contain anything.
            if let Some(name) = rest.strip_prefix("shared column ") {
                out.shared = Some(name);
                break;
            }
            let (property, more) = rest.split_once(", ").unwrap_or((rest, ""));
            rest = more;
            let property = property.trim();
            let total = match property {
                "sum" => Some(ViewTotal::Sum),
                "average per child" => Some(ViewTotal::AveragePerChild),
                "percent of all" => Some(ViewTotal::PercentOfAll),
                "percent of parent" => Some(ViewTotal::PercentOfParent),
                "average per document" => Some(ViewTotal::AveragePerDocument),
                _ => None,
            };
            let is_new = match property {
                "ascending" | "descending" => {
                    let sort = ColumnSort {
                        descending: property == "descending",
                        category: false,
                    };
                    out.sort.replace(sort).is_none()
                }
                "right" | "centered" => {
                    let is_new = out.alignment == ColumnAlignment::Left;
                    out.alignment = match property {
                        "right" => ColumnAlignment::Right,
                        _ => ColumnAlignment::Center,
                    };
                    is_new
                }
                "category" => !std::mem::replace(&mut category, true),
                "click ascending" => !std::mem::replace(&mut out.ascending, true),
                "click descending" => !std::mem::replace(&mut out.descending, true),
                "hidden" => !std::mem::replace(&mut out.hidden, true),
                "responses only" => !std::mem::replace(&mut out.responses_only, true),
                "separate values" => !std::mem::replace(&mut out.separate_values, true),
                _ if total.is_some() => {
                    let is_new = out.total.is_none();
                    out.total = total;
                    is_new
                }
                _ => return Err(format!("'{property}' is no property of a column")),
            };
            if !is_new {
                return Err(format!("'{property}' does not fit the other properties"));
            }
        }
        if let Some(sort) = &mut out.sort {
            sort.category = category;
        } else if category {
            return Err("a category has to be ascending or descending".into());
        }
        Ok(out)
    }
}

/// The differences of two lines of a column, without `column` and the number.
pub(super) fn heading_changes(old: &str, new: &str) -> Result<Vec<ColumnChange>, String> {
    let (old, new) = (Heading::parse(old)?, Heading::parse(new)?);
    // Without a name, it keeps the present one.
    let same_name = new.name.is_empty() || old.name == new.name;
    if !same_name || old.shared != new.shared {
        return Err("the name of a column cannot be changed".into());
    }
    if new.title != old.title && new.title.contains('\u{FFFD}') {
        return Err("the title has a character that the text cannot show".into());
    }
    let pairs = all_changes(&old).into_iter().zip(all_changes(&new));
    Ok(pairs.filter(|(o, n)| o != n).map(|(_, n)| n).collect())
}

/// All properties of a column.
pub(super) fn all_changes(heading: &Heading<'_>) -> [ColumnChange; 9] {
    [
        ColumnChange::Title(heading.title.trim().to_owned()),
        ColumnChange::Width(heading.width),
        ColumnChange::Sort(heading.sort),
        ColumnChange::Click {
            ascending: heading.ascending,
            descending: heading.descending,
        },
        ColumnChange::Hidden(heading.hidden),
        ColumnChange::ResponsesOnly(heading.responses_only),
        ColumnChange::SeparateValues(heading.separate_values),
        ColumnChange::Alignment(heading.alignment),
        ColumnChange::Total(heading.total),
    ]
}

impl Format {
    pub(super) fn change(&mut self, index: usize, change: &ColumnChange) -> Result<(), String> {
        let count = self.columns.len();
        let column = (self.columns.get_mut(index))
            .ok_or_else(|| format!("the view has only {count} columns"))?;
        let mut flags = u16_of(&column.data, FLAGS);
        let mut more = u16_of(&column.data, COLUMN_FLAGS_2);
        let set = |word: &mut usize, bit: usize, on: bool| match on {
            true => *word |= bit,
            false => *word &= !bit,
        };
        match change {
            ColumnChange::Title(title) => column.title = encode_lmbcs(title),
            ColumnChange::Width(width) => {
                column.data[WIDTH..WIDTH + 2].copy_from_slice(&width.to_le_bytes())
            }
            ColumnChange::Sort(sort) => {
                set(&mut flags, SORTED, sort.is_some());
                set(&mut flags, DESCENDING, sort.is_some_and(|s| s.descending));
                set(&mut flags, CATEGORY, sort.is_some_and(|s| s.category));
            }
            ColumnChange::Click {
                ascending,
                descending,
            } => {
                if flags & CLICK_OPENS_VIEW != 0 {
                    return Err("a click on the title opens another view".into());
                }
                set(&mut flags, CLICK_ASCENDING, *ascending);
                set(&mut flags, CLICK_DESCENDING, *descending);
                if !ascending && !descending {
                    set(&mut flags, SECOND_COLUMN | SECOND_DESCENDING, false);
                }
            }
            ColumnChange::Hidden(on) => set(&mut flags, HIDDEN, *on),
            ColumnChange::ResponsesOnly(on) => set(&mut flags, RESPONSES_ONLY, *on),
            ColumnChange::SeparateValues(on) => set(&mut more, SEPARATE_VALUES, *on),
            ColumnChange::Alignment(alignment) => {
                set(&mut more, ALIGNMENT, false);
                more |= match alignment {
                    ColumnAlignment::Left => 0,
                    ColumnAlignment::Right => 1,
                    ColumnAlignment::Center => 2,
                };
            }
            ColumnChange::Total(total) => {
                set(&mut more, TOTAL, false);
                more |= match total {
                    None => 0,
                    Some(ViewTotal::Sum) => 1 << 2,
                    Some(ViewTotal::AveragePerChild) => 2 << 2,
                    Some(ViewTotal::PercentOfAll) => 3 << 2,
                    Some(ViewTotal::PercentOfParent) => 4 << 2,
                    Some(ViewTotal::AveragePerDocument) => 5 << 2,
                };
            }
        }
        column.data[FLAGS..FLAGS + 2].copy_from_slice(&(flags as u16).to_le_bytes());
        column.data[COLUMN_FLAGS_2..COLUMN_FLAGS_2 + 2]
            .copy_from_slice(&(more as u16).to_le_bytes());
        if !column.constant.is_empty() && !column.can_be_constant() {
            return Err(
                "a column with the same text or number for all documents can have no total \
                 and no separate values"
                    .into(),
            );
        }
        Ok(())
    }

    /// The sortings `$Collation`, `$Collation1` and so on: the first one, then those
    /// after a click on a title. `None` for views of old versions.
    pub(super) fn sortings(&self) -> Option<Vec<Vec<u8>>> {
        let flags = |i: usize| u16_of(&self.columns[i].data, FLAGS);
        let separate = |i: usize| u16_of(&self.columns[i].data, COLUMN_FLAGS_2) & SEPARATE_VALUES;
        let key = |i: usize, click: Option<bool>| -> Option<(Vec<u8>, &[u8])> {
            let bit = |word: usize, bit: usize, value: u8| if word & bit != 0 { value } else { 0 };
            let more = self.flags_3(i)?;
            let descending = click.unwrap_or(flags(i) & DESCENDING != 0);
            let is_sorted = click.is_some() || flags(i) & SORTED != 0;
            let kind = u8::from(descending)
                | bit(flags(i), IGNORES_CASE, 0x02)
                | bit(flags(i), IGNORES_ACCENTS, 0x04)
                | bit(separate(i), SEPARATE_VALUES, 0x08)
                | if is_sorted { 0 } else { KEY_UNSORTED }
                | bit(more, 1, 0x20)
                | bit(more, 2, 0x40)
                | bit(more, 4, 0x80);
            let category = bit(flags(i), CATEGORY, KEY_CATEGORY);
            Some((vec![kind, KEY_MARK, category], &self.columns[i].name))
        };
        let sorting = |keys: Vec<(Vec<u8>, &[u8])>| -> Option<Vec<u8>> {
            let mut out = vec![0, 0, 0, 0, 0, SORTING_MARK];
            debug_assert_eq!(out.len(), SORTING_HEAD);
            put_u16(&mut out, 2, keys.len(), "sorting").ok()?;
            let mut names: Vec<u8> = Vec::new();
            for (key, name) in keys {
                out.extend(key);
                out.extend(u16::try_from(names.len()).ok()?.to_le_bytes());
                out.extend(u16::try_from(name.len()).ok()?.to_le_bytes());
                names.extend(name);
            }
            debug_assert_eq!((out.len() - SORTING_HEAD) % SORTING_COLUMN, 0);
            out.extend(names);
            let size = out.len();
            put_u16(&mut out, 0, size, "sorting").ok()?;
            Some(out)
        };

        let count = self.columns.len();
        let sorted = (0..count).filter(|i| flags(*i) & SORTED != 0 || separate(*i) != 0);
        let mut all = vec![sorting(
            sorted.map(|i| key(i, None)).collect::<Option<_>>()?,
        )?];
        for i in 0..count {
            for (bit, descending) in [(CLICK_ASCENDING, false), (CLICK_DESCENDING, true)] {
                if flags(i) & bit == 0 {
                    continue;
                }
                let mut keys = vec![key(i, Some(descending))?];
                if flags(i) & SECOND_COLUMN != 0 {
                    let at = u16_of(&self.rest, 0) + COLUMN_2 * i + SECOND_NUMBER;
                    let second = u16_of(&self.rest, at);
                    self.columns.get(second)?;
                    let mut key = key(second, Some(flags(i) & SECOND_DESCENDING != 0))?;
                    // Categories are only possible in the first place.
                    key.0[2] = 0;
                    keys.push(key);
                }
                all.push(sorting(keys)?);
            }
        }
        Some(all)
    }

    /// The item `$Totals`: a digit for each column whose values are stored, as a
    /// list. `None` if no column has a total.
    pub(super) fn totals(&self) -> Option<Vec<u8>> {
        let stored = self.columns.iter().filter(|c| c.constant.is_empty());
        let codes = stored.map(|c| (u16_of(&c.data, COLUMN_FLAGS_2) & TOTAL) >> 2);
        let codes: Vec<u8> = codes.map(|code| b'0' + code as u8).collect();
        if codes.iter().all(|c| *c == b'0') {
            return None;
        }
        let mut out = (codes.len() as u16).to_le_bytes().to_vec();
        out.extend([1, 0].repeat(codes.len()));
        out.extend(codes);
        Some(out)
    }
}

//! Title, width, sorting and other properties of the columns of a view.

use nsf_core::{
    encode_lmbcs, ColumnAlignment, ColumnLook, ColumnSort, FontStyle, SharedUse, ViewTotal,
};

use super::layout::NewColumn;
use super::shared::Taking;
use super::{
    Format, COLUMN_2, COLUMN_FLAGS_2, SEPARATE_VALUES, SORTING_COLUMN, SORTING_HEAD, TOTAL,
};
use crate::edit::{put_u16, u16_of};
use crate::form_lines::compile_text;

pub(super) const FLAGS: usize = 2;
const WIDTH: usize = 12;
const SORTED: usize = 0x0001;
const CATEGORY: usize = 0x0002;
const DESCENDING: usize = 0x0004;
const HIDDEN: usize = 0x0008;
const RESPONSES_ONLY: usize = 0x0010;
const CLICK_ASCENDING: usize = 0x0100;
const CLICK_DESCENDING: usize = 0x0200;
/// A click on the title opens another view, whose universal ID is in the 46 bytes of a column.
const OPENED_VIEW: std::ops::Range<usize> = 6..22;
const CLICK_OPENS_VIEW: usize = 0x0800;
const OPENS_AND_SORTS: &str = "a click on the title can open a view or sort this one, not both";
/// After a click, the view is also sorted by a second column.
pub(super) const SECOND_COLUMN: usize = 0x1000;
pub(super) const SECOND_DESCENDING: usize = 0x2000;
const IGNORES_CASE: usize = 0x4000;
const IGNORES_ACCENTS: usize = 0x8000;
const ALIGNMENT: usize = 0x0003;
/// The number of the second column, in the 46 bytes of a column.
pub(super) const SECOND_NUMBER: usize = 22;

/// In the flags of a sorting: Notes builds it when someone needs it.
const SORTING_FLAGS: usize = 4;
const ON_DEMAND: u8 = 0x02;
/// Only Notes 5 hides the column.
const HIDDEN_IN_5: usize = 0x0400;
/// Old versions have left these in some keys.
const OLD_BITS: u8 = 0x06;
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
    /// After a click on the title, the view is also sorted by the column with this
    /// name, and whether this is descending.
    Second(Option<(String, bool)>),
    /// A word of one of the groups in [`ColumnLook::groups`], or none of them.
    Word {
        group: usize,
        word: Option<&'static str>,
    },
    Font(FontStyle),
    TitleFont(FontStyle),
    /// How numbers look, as in the text of the view; empty for nothing special.
    Numbers(String),
    /// How dates and times look; empty if this is left to the user.
    Dates(String),
    /// How names of people look; empty for nothing special.
    Names(String),
    /// The image for the twisties: its name between quotes, a formula behind an empty line, or
    /// empty for the usual ones.
    TwistieImage(String),
    /// The title, an alias or the universal ID of the view that a click on the title opens, or
    /// empty.
    Opens(String),
    /// It becomes a copy of a shared column, takes only the formula from one, or belongs to
    /// the view alone, as this line and those below it say. For a copy, no other changes
    /// are possible.
    Shared(Box<NewColumn>),
}

impl ColumnChange {
    /// Does the change concern the sortings of the view?
    pub(super) fn sorts(&self) -> bool {
        matches!(
            self,
            Self::Sort(_)
                | Self::Click { .. }
                | Self::SeparateValues(_)
                | Self::Second(_)
                | Self::Shared(_)
        ) || matches!(self, Self::Word { group, .. } if ColumnLook::concerns_sorting(*group))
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
    second: Option<(&'a str, bool)>,
    words: Vec<Option<&'static str>>,
    pub shared: Option<SharedUse>,
    /// Only the shared column is given, and maybe a name.
    pub is_short: bool,
}

/// In place of the properties of a column.
const SHORT: &str = "(shared column ";

impl<'a> Heading<'a> {
    pub(super) fn parse(text: &'a str) -> Result<Self, String> {
        if let Some(short) = Self::parse_short(text) {
            return short;
        }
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
            width: width as u16,
            title,
            ..Self::plain(name)
        };
        let mut category = false;
        while !rest.is_empty() {
            // The name of a shared column can contain anything.
            if let Some(shared) = SharedUse::parse(rest) {
                out.shared = Some(shared);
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
                _ => {
                    if let Some(name) = property.strip_prefix("then by ") {
                        let (name, order) = name.rsplit_once(' ').unwrap_or((name, ""));
                        let descending = match order {
                            "ascending" => false,
                            "descending" => true,
                            _ => {
                                let detail = "a second sorting is given as in 'then by Name \
                                              ascending'";
                                return Err(detail.into());
                            }
                        };
                        out.second.replace((name.trim(), descending)).is_none()
                    } else if let Some((group, word)) = ColumnLook::find(property) {
                        out.words[group].replace(word).is_none()
                    } else {
                        return Err(format!("'{property}' is no property of a column"));
                    }
                }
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
        let clicks = out.ascending || out.descending;
        if out.second.is_some() && !clicks {
            let detail = "'then by' needs 'click ascending' or 'click descending'";
            return Err(detail.into());
        }
        for word in out.words.iter().flatten() {
            if ColumnLook::is_about_sorting(word) && !out.sorts() {
                return Err(format!("'{word}' only fits a column that sorts the view"));
            }
            if out.hidden && *word == "hidden in Notes 5" {
                return Err(format!("'{word}' does not fit 'hidden'"));
            }
        }
        Ok(out)
    }
}

impl<'a> Heading<'a> {
    fn plain(name: &'a str) -> Self {
        Self {
            name,
            title: "",
            width: 0,
            sort: None,
            ascending: false,
            descending: false,
            hidden: false,
            responses_only: false,
            separate_values: false,
            alignment: ColumnAlignment::Left,
            total: None,
            second: None,
            words: vec![None; ColumnLook::groups().count()],
            shared: None,
            is_short: false,
        }
    }

    /// `(shared column Total)`, with a name in front of it or not. Everything else
    /// comes from the shared column.
    fn parse_short(text: &'a str) -> Option<Result<Self, String>> {
        let at = text.find(SHORT)?;
        let name = text[..at].trim();
        if text[..at].contains(" (width ") || text.starts_with("(width ") {
            return None;
        }
        if name.contains([' ', '"']) {
            let detail = "the title and all properties come from the shared column; write only \
                          '(shared column Name)'";
            return Some(Err(detail.into()));
        }
        let shared = text[at + 1..].strip_suffix(')').and_then(SharedUse::parse);
        let missing = "the line ends with the name of the shared column and a parenthesis";
        Some(shared.ok_or_else(|| missing.into()).map(|shared| Self {
            shared: Some(shared),
            is_short: true,
            ..Self::plain(name)
        }))
    }

    /// The shared column that the whole column comes from, not only its formula.
    pub(super) fn whole(&self) -> Option<&SharedUse> {
        self.shared.as_ref().filter(|s| !s.formula_only)
    }
}

impl Heading<'_> {
    fn sorts(&self) -> bool {
        self.sort.is_some() || self.ascending || self.descending
    }
}

/// The differences of two lines of a column, without `column` and the number.
pub(super) fn heading_changes(old: &str, new: &str) -> Result<Vec<ColumnChange>, String> {
    let (old, new) = (Heading::parse(old)?, Heading::parse(new)?);
    // Without a name, it keeps the present one.
    let same_name = new.name.is_empty() || old.name == new.name;
    if !same_name {
        return Err("the name of a column cannot be changed".into());
    }
    if new.title != old.title && new.title.contains('\u{FFFD}') {
        return Err("the title has a character that the text cannot show".into());
    }
    Ok(differences(&old, &new))
}

/// What is different in the second one, without the name.
pub(super) fn differences(old: &Heading<'_>, new: &Heading<'_>) -> Vec<ColumnChange> {
    let pairs = all_changes(old).into_iter().zip(all_changes(new));
    // The text of a column that sorted nothing did not have all words.
    let is_new = |change: &ColumnChange| {
        let ColumnChange::Word { group, .. } = change else {
            return false;
        };
        let mut words = ColumnLook::groups().nth(*group).into_iter().flatten();
        new.sorts() && !old.sorts() && words.any(ColumnLook::is_about_sorting)
    };
    let changed = pairs.filter(|(o, n)| o != n || is_new(n));
    changed.map(|(_, n)| n).collect()
}

/// All properties of a column.
pub(super) fn all_changes(heading: &Heading<'_>) -> Vec<ColumnChange> {
    let words = heading.words.iter().enumerate();
    let mut all: Vec<ColumnChange> = words
        .map(|(group, word)| ColumnChange::Word { group, word: *word })
        .collect();
    all.extend([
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
        ColumnChange::Second(heading.second.map(|(name, down)| (name.to_owned(), down))),
    ]);
    all
}

/// The keys of a sorting: where each begins, and the name of its column.
fn keys_of(sorting: &[u8]) -> Vec<(usize, &[u8])> {
    let word = |at: usize| sorting.get(at..at + 2).map(|s| u16_of(s, 0));
    let count = word(2).unwrap_or(0);
    let names = SORTING_HEAD + SORTING_COLUMN * count;
    let key = |i: usize| {
        let at = SORTING_HEAD + SORTING_COLUMN * i;
        let start = names + word(at + 3)?;
        Some((at, sorting.get(start..start + word(at + 5)?)?))
    };
    (0..count).map_while(key).collect()
}

/// Gives the keys the bits of old versions that their columns have in the stored
/// sortings.
pub(super) fn keep_old_bits(sortings: &mut [Vec<u8>], stored: &[(&str, &[u8])]) {
    let mut old: Vec<(&[u8], u8)> = Vec::new();
    for (_, sorting) in stored {
        let keys = keys_of(sorting).into_iter();
        old.extend(keys.map(|(at, name)| (name, sorting[at] & OLD_BITS)));
    }
    old.retain(|key| key.1 != 0);
    for sorting in sortings {
        let keys: Vec<(usize, u8)> = keys_of(sorting)
            .into_iter()
            .filter_map(|(at, name)| Some((at, old.iter().find(|o| o.0 == name)?.1)))
            .collect();
        for (at, bits) in keys {
            sorting[at] |= bits;
        }
    }
}

impl Format {
    pub(super) fn change(
        &mut self,
        index: usize,
        change: &ColumnChange,
        taking: &Taking<'_>,
    ) -> Result<(), String> {
        let count = self.columns.len();
        if index >= count {
            return Err(format!("the view has only {count} columns"));
        }
        match change {
            ColumnChange::Title(title) => return self.set_title(index, title),
            ColumnChange::Second(second) => return self.set_second(index, second.as_ref()),
            ColumnChange::Word { group, word } => {
                return self.change_look(index, &|look| look.set(*group, *word))
            }
            ColumnChange::Font(font) => return self.set_font(index, false, font),
            ColumnChange::TitleFont(font) => return self.set_font(index, true, font),
            ColumnChange::Numbers(text) => {
                return self.change_look(index, &|look| look.set_numbers(text))
            }
            ColumnChange::Dates(text) => {
                return self.change_look(index, &|look| look.set_dates(text))
            }
            ColumnChange::Names(text) => {
                return self.change_look(index, &|look| look.set_names(text))
            }
            ColumnChange::TwistieImage(image) => {
                let Some(formula) = image.strip_prefix('\n') else {
                    return self.change_look(index, &|look| look.set_twistie_image(image));
                };
                let formula = compile_text(formula, taking.locale, taking.now);
                let formula = formula.map_err(|e| format!("twistie image: {e}"))?;
                return self.change_look(index, &|look| look.set_twistie_formula(&formula));
            }
            ColumnChange::Opens(view) => return self.set_opened(index, view, taking),
            _ => {}
        }
        let only_in_5 = self.flags_3(index).unwrap_or(0) & HIDDEN_IN_5 != 0;
        let column = &mut self.columns[index];
        let mut flags = u16_of(&column.data, FLAGS);
        let mut more = u16_of(&column.data, COLUMN_FLAGS_2);
        let set = |word: &mut usize, bit: usize, on: bool| match on {
            true => *word |= bit,
            false => *word &= !bit,
        };
        match change {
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
                if flags & CLICK_OPENS_VIEW != 0 && (*ascending || *descending) {
                    return Err(OPENS_AND_SORTS.into());
                }
                set(&mut flags, CLICK_ASCENDING, *ascending);
                set(&mut flags, CLICK_DESCENDING, *descending);
                if !ascending && !descending {
                    set(&mut flags, SECOND_COLUMN | SECOND_DESCENDING, false);
                }
            }
            // A column that only Notes 5 hides has the flag, too.
            ColumnChange::Hidden(on) => set(&mut flags, HIDDEN, *on || only_in_5),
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
            // Done above, or before all others.
            _ => {}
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

    /// The view that a click on the title opens.
    fn set_opened(&mut self, index: usize, view: &str, taking: &Taking<'_>) -> Result<(), String> {
        let id = match view {
            "" => None,
            view => {
                let found = taking.all.view(view);
                Some(found.map_err(|e| format!("click opens: {e}"))?)
            }
        };
        self.change_look(index, &|look| {
            let flags = u16_of(&look.column, FLAGS);
            if id.is_some() && flags & (CLICK_ASCENDING | CLICK_DESCENDING) != 0 {
                return Err(OPENS_AND_SORTS.into());
            }
            let place = look.about.get_mut(OPENED_VIEW);
            let place = place.ok_or("the view was saved by an old version of Notes")?;
            place.copy_from_slice(&id.unwrap_or_default());
            let flags = match id {
                Some(_) => flags | CLICK_OPENS_VIEW,
                None => flags & !CLICK_OPENS_VIEW,
            };
            look.column[FLAGS..FLAGS + 2].copy_from_slice(&(flags as u16).to_le_bytes());
            Ok(())
        })
    }

    /// The column that sorts the view after this one, if someone clicks on its title.
    fn set_second(&mut self, index: usize, second: Option<&(String, bool)>) -> Result<(), String> {
        let data = &mut self.columns[index].data;
        let flags = u16_of(data, FLAGS) & !(SECOND_COLUMN | SECOND_DESCENDING);
        let (flags, number) = match second {
            None => (flags, 0),
            Some((name, descending)) => {
                let wanted = encode_lmbcs(name);
                let mut columns = self.columns.iter().enumerate();
                let found = columns.position(|(i, c)| i != index && c.name == wanted);
                let found = found.ok_or_else(|| format!("there is no other column {name}"))?;
                let down = if *descending { SECOND_DESCENDING } else { 0 };
                (flags | SECOND_COLUMN | down, found)
            }
        };
        self.columns[index].data[FLAGS..FLAGS + 2].copy_from_slice(&(flags as u16).to_le_bytes());
        if self.flags_3(index).is_none() {
            return match second {
                None => Ok(()),
                Some(_) => Err("the view was saved by an old version of Notes".into()),
            };
        }
        let at = u16_of(&self.rest, 0) + COLUMN_2 * index + SECOND_NUMBER;
        put_u16(&mut self.rest, at, number, "column").map_err(|e| e.to_string())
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
        let is_unsorted = |i: &usize| flags(*i) & SORTED == 0 && separate(*i) != 0;
        let unsorted: Vec<usize> = (0..count).filter(is_unsorted).collect();
        let on_demand = self.sorted_on_demand();
        for (i, on_demand) in on_demand.into_iter().enumerate().take(count) {
            for (bit, descending) in [(CLICK_ASCENDING, false), (CLICK_DESCENDING, true)] {
                if flags(i) & bit == 0 {
                    continue;
                }
                let mut chosen = vec![i];
                let mut keys = vec![key(i, Some(descending))?];
                if flags(i) & SECOND_COLUMN != 0 {
                    let at = u16_of(&self.rest, 0) + COLUMN_2 * i + SECOND_NUMBER;
                    let second = u16_of(&self.rest, at);
                    self.columns.get(second)?;
                    chosen.push(second);
                    let mut key = key(second, Some(flags(i) & SECOND_DESCENDING != 0))?;
                    // Categories are only possible in the first place.
                    key.0[2] = 0;
                    keys.push(key);
                }
                // Each of several values gets a row in all of them.
                for more in unsorted.iter().filter(|c| !chosen.contains(c)) {
                    keys.push(key(*more, None)?);
                }
                let mut sorting = sorting(keys)?;
                if on_demand {
                    sorting[SORTING_FLAGS] |= ON_DEMAND;
                }
                all.push(sorting);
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

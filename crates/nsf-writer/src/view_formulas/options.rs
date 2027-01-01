//! The options of a view or folder: its look and its behavior.

use nsf_core::{encode_lmbcs, Locale, Result, Timedate, ViewOptions, ITEM_SUMMARY};

use super::layout::Rest;
use super::{
    position_of_sorting, text_list, CalendarChange, Format, Part, Place, ViewFormulas, COLUMN_2,
    HEAD, ITEM_SIGN, SORTING, TYPE_TEXT, TYPE_TEXT_LIST,
};
use crate::design::OwnItem;
use crate::edit::u16_of;
use crate::form_lines::compile_text;
use crate::record::Record;

/// The line above the options.
pub(super) const HEADING: &str = "---- view ----";
const INDEX: &str = "$Index";
/// A frameset and one of its frames, in which the view opens.
pub(super) const FRAME: &str = "$FrameInfo";
const FLAGS: &str = "$Flags";
const LOGS_UPDATES: &str = "$LogViewUpdates";
const PUBLIC_ACCESS: &str = "$PublicAccess";
/// What Notes keeps in the index if responses are below their documents.
const PARENTS: &[u8] = b"$REF";
const ALL_PARENTS: &[u8] = b"$TUA";
const CONFLICTS: &[u8] = b"$Conflict";
/// In the flags of a sorting: each key is in the view only once.
const UNIQUE_KEYS: u8 = 0x01;

/// The options in these lines, with those that are not named.
pub(super) fn parse(lines: &[&Part]) -> std::result::Result<Vec<(String, String)>, String> {
    let mut given: Vec<(&str, String)> = Vec::new();
    // Any view has the parts that are needed to see whether a value is right.
    let mut plain = super::new::plain_options();
    // Some only mean something with another one in front of them.
    let order = |part: &&Part| {
        let name = part.line.split(':').next().unwrap_or_default().trim();
        ViewOptions::defaults().position(|d| d.0 == name)
    };
    let mut lines: Vec<&Part> = lines.to_vec();
    lines.sort_by_key(order);
    for part in lines {
        let fail = |detail: String| Err(format!("line {}: {detail}", part.number));
        let Some((name, value)) = part.line.split_once(':') else {
            return fail("an option is a name and a value, as in 'background: white'".into());
        };
        let (name, value) = (name.trim(), value.trim());
        let value = match value {
            "" if name == ViewOptions::IMAGE && !part.text.is_empty() => part.formula_below()?,
            _ if !part.text.is_empty() => {
                return fail("the lines below are not understood".into());
            }
            value => value.to_owned(),
        };
        if given.iter().any(|g| g.0 == name) {
            return fail(format!("'{name}' is given twice"));
        }
        // Values that are not understood can only stay.
        let result = match &value[..] {
            ViewOptions::UNKNOWN => Ok(()),
            // It is compiled later.
            formula if formula.starts_with('\n') => plain.set(name, "\"image\""),
            value => plain.set(name, value),
        };
        if let Err(detail) = result {
            return fail(detail);
        }
        given.push((name, value));
    }
    let all = ViewOptions::defaults().map(|(name, usual)| {
        let found = given.iter().find(|g| g.0 == name);
        (name.to_owned(), found.map_or(usual, |g| &g.1).to_owned())
    });
    Ok(all.collect())
}

/// Compares the options in two texts, and returns the lines that belong to none.
pub(super) fn compare<'a>(
    old: Vec<&'a Part>,
    new: Vec<&'a Part>,
    changes: &mut ViewFormulas,
) -> std::result::Result<(Vec<&'a Part>, Vec<&'a Part>), String> {
    let is_option = |part: &&Part| part.place == Some(Place::Option);
    let has_options = |parts: &[&Part]| parts.iter().any(|p| p.line == HEADING);
    if has_options(&old) && !has_options(&new) {
        return Err(format!("the line '{HEADING}' is missing"));
    }
    let (before, old): (Vec<_>, Vec<_>) = old.into_iter().partition(is_option);
    let (after, new): (Vec<_>, Vec<_>) = new.into_iter().partition(is_option);
    let lines = |parts: &[&'a Part]| parts.iter().map(|p| &p.line[..]).collect::<Vec<&'a str>>();
    // The calendar had headings of its own.
    let becomes_list = changes.calendar == Some(CalendarChange::Removed);
    if becomes_list || lines(&before) != lines(&after) || after.iter().any(|p| !p.text.is_empty()) {
        let (before, after) = (parse(&before)?, parse(&after)?);
        let changed = before
            .into_iter()
            .zip(after)
            .filter(|(old, new)| old != new || becomes_list && new.0 == "headings");
        changes.options = changed.map(|(_, new)| new).collect();
    }
    Ok((old, new))
}

/// The options with new values for some of them.
pub(super) fn changed(
    before: &ViewOptions,
    new: &[(String, String)],
    locale: &Locale,
    now: Timedate,
) -> std::result::Result<ViewOptions, String> {
    let mut after = before.clone();
    for (name, value) in new {
        let result = match value.strip_prefix('\n') {
            Some(formula) if name == ViewOptions::IMAGE => compile_text(formula, locale, now)
                .and_then(|formula| after.set_image_formula(&formula)),
            _ => after.set(name, value),
        };
        result.map_err(|detail| format!("{name}: {detail}"))?;
    }
    Ok(after)
}

/// Are responses below the documents they belong to?
fn is_hierarchical(options: &ViewOptions) -> bool {
    options.get("responses in a hierarchy").as_deref() == Some("yes")
}

/// What Notes stores in the index besides the columns, which depends on the hierarchy.
pub(super) fn names(
    before: &ViewOptions,
    after: &ViewOptions,
    mut names: Vec<Vec<u8>>,
) -> std::result::Result<Vec<Vec<u8>>, String> {
    let on = is_hierarchical(after);
    if on == is_hierarchical(before) {
        return Ok(names);
    }
    if names.iter().any(|n| n == ALL_PARENTS) {
        let detail = "the view also shows responses without their parents; the hierarchy can only \
                      be changed in Designer";
        return Err(detail.into());
    }
    names.retain(|n| n != PARENTS);
    if on {
        let conflicts = names.iter().position(|n| n == CONFLICTS);
        names.insert(conflicts.map_or(0, |at| at + 1), PARENTS.to_vec());
    }
    Ok(names)
}

pub(super) fn has_unique_keys(sorting: &[u8]) -> bool {
    sorting.get(4).is_some_and(|flags| flags & UNIQUE_KEYS != 0)
}

pub(super) fn set_unique_keys(sorting: &mut [u8], on: bool) {
    if let Some(flags) = sorting.get_mut(4) {
        *flags = *flags & !UNIQUE_KEYS | if on { UNIQUE_KEYS } else { 0 };
    }
}

/// Put the items of the options that are not in `$ViewFormat` into the note. Returns
/// those that it does not have yet.
pub(super) fn store(
    record: &mut Record,
    present: &[&str],
    before: &ViewOptions,
    after: &ViewOptions,
) -> Result<Vec<OwnItem<'static>>> {
    let mut new: Vec<OwnItem<'static>> = Vec::new();
    let switch = |on: bool| on.then(|| "1".to_owned());
    let texts = [
        (INDEX, Some(before.index.clone()), Some(after.index.clone())),
        (FLAGS, Some(before.flags.clone()), Some(after.flags.clone())),
        (
            LOGS_UPDATES,
            switch(before.logs_updates),
            switch(after.logs_updates),
        ),
        (
            PUBLIC_ACCESS,
            switch(before.public_access),
            switch(after.public_access),
        ),
    ];
    for (item, before, after) in texts {
        if before == after {
            continue;
        }
        let name = present.iter().find(|n| n.eq_ignore_ascii_case(item));
        match (name, after) {
            (Some(name), Some(text)) => {
                record.replace_data(name, |_| Some(encode_lmbcs(&text)))?;
            }
            (Some(name), None) => drop(record.take_items(&[name])),
            (None, Some(text)) => {
                let flags = ITEM_SUMMARY | ITEM_SIGN;
                new.push((item, TYPE_TEXT, flags, encode_lmbcs(&text)));
            }
            (None, None) => {}
        }
    }
    if before.frame != after.frame {
        let name = present.iter().find(|n| n.eq_ignore_ascii_case(FRAME));
        let list = match after.frame.is_empty() {
            true => None,
            false => Some(text_list(FRAME, &after.frame)?),
        };
        match (name, list) {
            (Some(name), Some(list)) => record.replace_data(name, |_| Some(list.clone()))?,
            (Some(name), None) => drop(record.take_items(&[name])),
            (None, Some(list)) => {
                new.push((FRAME, TYPE_TEXT_LIST, ITEM_SUMMARY | ITEM_SIGN, list));
            }
            (None, None) => {}
        }
    }
    if before.unique_keys != after.unique_keys {
        let first = present.iter().find(|n| position_of_sorting(n) == Some(0));
        record.replace_data(first.unwrap_or(&SORTING), |sorting| {
            let mut sorting = sorting.to_vec();
            set_unique_keys(&mut sorting, after.unique_keys);
            Some(sorting)
        })?;
    }
    Ok(new)
}

impl Format {
    /// Take over the parts about the whole view. `None` if they have another layout.
    pub(super) fn put_options(&mut self, options: &ViewOptions) -> Option<()> {
        let put = |bytes: &mut [u8], new: &[u8]| -> Option<()> {
            // Old views do not have all parts.
            if !new.is_empty() {
                bytes.get_mut(..new.len())?.copy_from_slice(new);
            }
            Some(())
        };
        // The number of the columns and the last name can be new ones.
        put(&mut self.head[6..], options.head.get(6..HEAD)?)?;
        let columns = u16_of(&self.rest, 0);
        put(&mut self.rest, &options.view)?;
        let more = columns + COLUMN_2 * self.columns.len();
        put(self.rest.get_mut(more..)?, &options.more)?;
        if !options.even_more.is_empty() {
            let mut rest = Rest::read(&self.rest, self.columns.len())?;
            rest.even_more = [&options.even_more[..], &options.image].concat();
            self.rest = rest.write();
        }
        Some(())
    }
}

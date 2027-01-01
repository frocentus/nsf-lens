//! The entries of outlines: change their formulas in place, or all of them as their
//! text shows them.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, Database, DesignSource, ElementLink, Locale, OutlineContents, OutlineEntry,
    Result, Timedate,
};

use crate::design::design_changed;
use crate::edit::{check_version, find_note, next_time, refuse, store_in, u16_of, Image};
use crate::form_lines::compile_text;
use crate::links::{
    self, code_text, encode_action, encode_link, formula_heading, frame_name, level, one_line,
    parse_link, plain_place, replace_formulas, split_line, stored_formulas, unquote, Outcome,
    Sections, CLASS_ACTION, KIND_ACTION,
};
use crate::record::Record;

const HEADER: usize = 74;
const PART_COUNT: usize = 4;
const ENTRY: usize = 72;
const ENTRY_EXTRA: usize = 2;
/// Where an entry has the lengths of its parts, in the order of the parts.
const PARTS: [usize; 10] = [16, 20, 24, 28, 32, 36, 56, 58, 18, 22];

// The first word of a part is its type.
const TYPE_RECORD: usize = 1;
const TYPE_FORMULA: usize = 0x600;
/// Behind the type: the length of a record, and that of its formula.
const RECORD_SIZE: usize = 4;
const RECORD_NAME_SIZE: usize = 14;

/// Put a formula into an item of an outline, in the place of the one from
/// `start` on. All lengths that contain it are adjusted. Returns `None`
/// if the item is not as expected.
pub(crate) fn replace_formula(
    data: &mut Vec<u8>,
    is_first: bool,
    start: usize,
    len: usize,
    formula: &[u8],
) -> Option<()> {
    let word = |at: usize| Some(u16_of(data.get(at..at + 2)?, 0));
    let mut entry = 0;
    if is_first {
        entry = HEADER + 2 * word(PART_COUNT)?;
    }
    // The entry with the formula, then the part of it.
    loop {
        let end = entry + ENTRY + word(entry + ENTRY_EXTRA)?;
        if start < end {
            break;
        }
        entry = end;
    }
    let mut part = entry + ENTRY;
    let mut sizes = PARTS.iter().map(|at| entry + at);
    let size = loop {
        let size = sizes.next()?;
        let end = part + word(size)?;
        if (part..end).contains(&start) && start + len <= end {
            break size;
        }
        part = end;
    };
    let mut lengths = vec![entry + ENTRY_EXTRA, size];
    match word(part)? {
        TYPE_FORMULA if start == part + 2 && word(size)? == len + 2 => {}
        TYPE_RECORD => lengths.extend([part + RECORD_SIZE, part + RECORD_NAME_SIZE]),
        _ => return None,
    }
    let mut new_lengths = Vec::new();
    for at in lengths {
        let new = word(at)?.checked_sub(len)? + formula.len();
        new_lengths.push((at, u16::try_from(new).ok()?));
    }
    for (at, new) in new_lengths {
        data[at..at + 2].copy_from_slice(&new.to_le_bytes());
    }
    data.splice(start..start + len, formula.iter().copied());
    Some(())
}

/// The items with the entries.
pub(crate) const ENTRIES: &str = "$SiteMapList";
/// The heading of their section in the text.
const SECTION: &str = "entries";
/// Notes begins another item when the entries need more than this.
const MAX_ENTRIES: usize = 60_000;
const VERSION: usize = 0x0601;

// Places in an entry, and in `RawEntry::parts`.
const FLAGS: usize = 4;
const NUMBER: usize = 8;
const LEVEL: usize = 14;
const KIND: usize = 38;
const CLASS: usize = 40;
const LABEL: usize = 0;
const LINK: usize = 1;
const IMAGE: usize = 2;
const TARGET: usize = 3;
const HIDE: usize = 4;
const ALIAS: usize = 5;
const POPUP: usize = 8;

/// What it opens is in the same database.
const HERE: u32 = 1;
const HIDDEN_IN_NOTES: u32 = 2;
const PRIVATE: u32 = 4;
const HIDDEN_ON_WEB: u32 = 0x10;
const HAS_HIDE_FORMULA: u32 = 0x20;
const HAS_CHILDREN: u32 = 0x100;
const KEEPS_FOCUS: u32 = 0x200;
const NO_IMAGE: u32 = 0x400;
const HAS_TEXT: u32 = 0x800;
const RIGHT_TO_LEFT: u32 = 0x1000;

const TEXT: [u8; 2] = [0, 5];
const FORMULA: [u8; 2] = [0, 6];
const RECORD: [u8; 4] = [1, 0, 0xF6, 0xFF];
/// Numbers of entries begin with this one.
const FIRST_NUMBER: u32 = 100;

const EVENTS: [&str; 7] = [
    "label",
    "click",
    NAME,
    ELEMENT_KIND,
    "image",
    "target frame",
    "hide when",
];
const NAME: &str = "name of the element";
const ELEMENT_KIND: &str = "kind of the element";

/// The entries that an outline should have.
#[derive(Debug, Clone)]
pub struct EntryChanges(Vec<EntryChange>);

#[derive(Debug, Clone)]
struct EntryChange {
    /// The number of the entry that it was, from 0, and what the text shows of it.
    old: Option<(usize, OutlineEntry)>,
    new: OutlineEntry,
    /// Formulas that are added, changed or removed.
    formulas: Vec<(&'static str, Option<String>)>,
}

/// A line such as `entry 2 "Help", action`.
#[derive(Debug, Clone)]
struct Line<'a> {
    at: usize,
    number: Option<usize>,
    /// Without the number.
    text: String,
    whole: &'a str,
    entry: OutlineEntry,
}

/// What is different in the edited text of an outline.
pub(crate) fn take_entries(source: &DesignSource, edited: &str) -> Outcome<Option<EntryChanges>> {
    let before = source.text(None);
    if crate::codes::same_text(&before, edited) {
        return Ok(None);
    }
    let old = Sections::read(&before, SECTION)?;
    let new = Sections::read(edited, SECTION)?;
    let old_lines = old.lines.as_deref().unwrap_or_default();
    let new_lines = new.lines_after(&old, SECTION)?;
    // Old lines are there to compare; some have what cannot be written again.
    let mut old_entries = Vec::new();
    for ((_, line), entry) in old_lines.iter().zip(&source.entries) {
        let read = read_line(line).unwrap_or_else(|_| Line {
            at: 0,
            number: None,
            text: String::new(),
            whole: line,
            entry: entry.clone(),
        });
        old_entries.push(Line {
            number: Some(old_entries.len()),
            ..read
        });
    }
    let new_entries = read_lines(new_lines, &old_entries)?;
    let found = match_lines(&old_entries, &new_entries);
    let mut out = changes(&old_entries, &new_entries, &found);

    let mut seen = HashSet::new();
    for section in &new.codes {
        let fail = |detail: &str| {
            Err(format!(
                "line {}: the section '{}' {detail}",
                section.at, section.heading
            ))
        };
        let Some((place, event)) = formula_heading(section.heading, &EVENTS) else {
            return fail("is none of an outline");
        };
        let Some(at) = place_of(place, &old_entries, &new_entries, &found) else {
            return fail("belongs to no entry");
        };
        if !seen.insert((at, event)) {
            return fail("is there twice");
        }
        let text = code_text(section)?;
        let before = found[at].and_then(|n| old_formula(source, n, event));
        if !before.is_some_and(|before| crate::codes::same_text(before, &text)) {
            out[at].formulas.push((event, Some(text)));
        }
    }
    for (at, line) in new_entries.iter().enumerate() {
        let had = |event| found[at].is_some_and(|n| old_formula(source, n, event).is_some());
        for event in EVENTS {
            if had(event) && !seen.contains(&(at, event)) {
                out[at].formulas.push((event, None));
            }
        }
        let has = |event| seen.contains(&(at, event));
        check(line, &has).map_err(|detail| format!("line {}: {detail}", line.at))?;
    }
    let is_same = |(at, change): (usize, &EntryChange)| {
        let old = change.old.as_ref();
        change.formulas.is_empty() && old.is_some_and(|(n, old)| *n == at && *old == change.new)
    };
    let is_same = out.len() == source.entries.len() && out.iter().enumerate().all(is_same);
    Ok((!is_same).then_some(EntryChanges(out)))
}

/// The entries in the text of an outline that does not exist yet.
pub(crate) fn new_entries(sections: &Sections<'_>) -> Outcome<EntryChanges> {
    let lines = sections.lines.as_deref().unwrap_or_default();
    let entries = read_lines(lines, &[])?;
    let found = vec![None; entries.len()];
    let mut out = changes(&[], &entries, &found);
    let mut seen = HashSet::new();
    for section in &sections.codes {
        let place = formula_heading(section.heading, &EVENTS);
        let place = place.and_then(|(p, e)| Some((place_of(p, &[], &entries, &found)?, e)));
        let Some((at, event)) = place.filter(|p| seen.insert(*p)) else {
            return Err(format!(
                "line {}: the section '{}' belongs to no entry, or is there twice",
                section.at, section.heading
            ));
        };
        out[at].formulas.push((event, Some(code_text(section)?)));
    }
    for (at, line) in entries.iter().enumerate() {
        let has = |event| seen.contains(&(at, event));
        check(line, &has).map_err(|detail| format!("line {}: {detail}", line.at))?;
    }
    Ok(EntryChanges(out))
}

fn changes(old: &[Line<'_>], new: &[Line<'_>], found: &[Option<usize>]) -> Vec<EntryChange> {
    let new = new.iter().zip(found);
    new.map(|(line, found)| EntryChange {
        old: found.map(|n| (n, old[n].entry.clone())),
        new: line.entry.clone(),
        formulas: Vec::new(),
    })
    .collect()
}

/// The source of a formula of the entry with this number.
fn old_formula<'a>(source: &'a DesignSource, number: usize, event: &str) -> Option<&'a str> {
    let is_own = |place: &str| {
        let rest = place.strip_prefix("entry ")?;
        rest.split(' ').next()?.parse::<usize>().ok()
    };
    let mut codes = source.codes.iter();
    let code = codes.find(|c| c.event == event && is_own(&c.place) == Some(number + 1));
    code.map(|c| &c.source[..])
}

/// Do the formulas fit the line?
fn check(line: &Line<'_>, has: &dyn Fn(&'static str) -> bool) -> Outcome<()> {
    let entry = &line.entry;
    let is_action = entry.contents == OutlineContents::Action;
    let is_computed = |link: &ElementLink| link.is_formula;
    let link = match &entry.contents {
        OutlineContents::Link(link) => Some(link),
        _ => None,
    };
    if has("label") && !entry.label.is_empty() {
        return Err(
            "the entry has a text and a formula for it; only one of them is possible".into(),
        );
    }
    if has("target frame") && !entry.target.is_empty() {
        return Err("the frame is given by its name and by a formula".into());
    }
    if has("click") && !is_action {
        return Err("an entry with a formula 'click' needs the word 'action'".into());
    }
    match (has(NAME), link.is_some_and(is_computed)) {
        (true, false) => Err(format!(
            "the formula '{NAME}' needs a kind in the line, as in 'view from a formula'"
        )),
        (false, true) => Err(format!("the section with the formula '{NAME}' is missing")),
        (false, false) if has(ELEMENT_KIND) => Err(format!(
            "the formula '{ELEMENT_KIND}' needs the formula '{NAME}'"
        )),
        _ => match (has("image"), entry.image.as_ref().is_some_and(is_computed)) {
            (true, false) => {
                Err("the formula 'image' needs 'image from a formula' in the line".into())
            }
            (false, true) => Err("the section with the formula 'image' is missing".into()),
            _ => Ok(()),
        },
    }
}

fn read_lines<'a>(lines: &[(usize, &'a str)], old: &[Line<'_>]) -> Outcome<Vec<Line<'a>>> {
    let mut out: Vec<Line<'a>> = Vec::new();
    for (at, line) in lines {
        let fail = |detail: String| format!("line {at}: {detail}");
        let known = old.iter().find(|o| o.whole == *line);
        let read = match (read_line(line), known) {
            (Ok(read), _) => read,
            (Err(_), Some(known)) => Line {
                at: 0,
                number: known.number,
                text: String::new(),
                whole: line,
                entry: known.entry.clone(),
            },
            (Err(detail), None) => return Err(fail(detail)),
        };
        let most = out.last().map_or(0, |last| last.entry.level + 1);
        if read.entry.level > most && known.is_none() {
            return Err(fail(
                "the entry is too far to the right: only 4 spaces more than the one before".into(),
            ));
        }
        out.push(Line { at: *at, ..read });
    }
    Ok(out)
}

/// Reads one line. `at` stays 0.
fn read_line(line: &str) -> Outcome<Line<'_>> {
    let (level, rest) = level(line)?;
    let parts = split_line(rest)?;
    let missing =
        || "a line begins with 'entry', as in 'entry 2 \"Orders\", view \"Orders\"'".to_owned();
    let first = parts[0].strip_prefix("entry").ok_or_else(missing)?;
    if !first.is_empty() && !first.starts_with([' ', '"']) {
        return Err(missing());
    }
    let first = first.trim();
    let digits = first.len() - first.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, label) = first.split_at(digits);
    let label = label.trim();
    let mut entry = OutlineEntry {
        level: u16::try_from(level).map_err(|_| "the entry is too far to the right")?,
        label: match label {
            "" => String::new(),
            label => unquote(label)?,
        },
        alias: String::new(),
        popup: String::new(),
        contents: OutlineContents::None,
        target: String::new(),
        image: None,
        shows_image: true,
        keeps_focus: false,
        hidden_in_notes: false,
        hidden_on_web: false,
        right_to_left: false,
    };
    let mut seen = HashSet::new();
    for part in &parts[1..] {
        let is_new = |what: &str, seen: &mut HashSet<String>| match seen.insert(what.to_owned()) {
            true => Ok(()),
            false => Err(format!("'{part}' does not fit what is in front of it")),
        };
        let word = [
            ("without image", &mut entry.shows_image, false),
            ("keeps the focus", &mut entry.keeps_focus, true),
            ("hidden in Notes", &mut entry.hidden_in_notes, true),
            ("hidden on the web", &mut entry.hidden_on_web, true),
            ("right to left", &mut entry.right_to_left, true),
        ];
        if let Some((name, value, on)) = word.into_iter().find(|w| w.0 == *part) {
            is_new(name, &mut seen)?;
            *value = on;
            continue;
        }
        let texts = [
            ("alias ", &mut entry.alias),
            ("popup ", &mut entry.popup),
            ("opens in ", &mut entry.target),
        ];
        let mut texts = texts.into_iter();
        if let Some((name, value)) = texts.find(|t| part.starts_with(t.0)) {
            is_new(name, &mut seen)?;
            let text = part[name.len()..].trim();
            *value = match name {
                "opens in " => frame_name(text)?,
                _ => unquote(text)?,
            };
            continue;
        }
        let contents = match *part {
            "no contents" => Some(OutlineContents::None),
            "action" => Some(OutlineContents::Action),
            "all other views" => Some(OutlineContents::OtherViews),
            "all other folders" => Some(OutlineContents::OtherFolders),
            "all other private views" => Some(OutlineContents::OtherPrivateViews),
            "all other private folders" => Some(OutlineContents::OtherPrivateFolders),
            _ => {
                let kind = part.strip_prefix("special kind ");
                kind.and_then(|k| k.parse().ok())
                    .map(OutlineContents::Special)
            }
        };
        if let Some(contents) = contents {
            is_new("contents", &mut seen)?;
            entry.contents = contents;
            continue;
        }
        match parse_link(part)? {
            Some(link) if ["image", "icon"].contains(&link.kind) => {
                is_new("image", &mut seen)?;
                entry.image = Some(link);
            }
            Some(link) => {
                is_new("contents", &mut seen)?;
                entry.contents = OutlineContents::Link(link);
            }
            None => {
                return Err(format!(
                    "'{part}' is not understood; possible are a design element such as 'view \
                     \"All\"', 'URL \"…\"', 'action', 'no contents', 'all other views', 'all other \
                     folders', 'all other private views', 'all other private folders', 'alias \
                     \"…\"', 'popup \"…\"', 'opens in …', 'image \"…\"', 'without image', 'keeps \
                     the focus', 'hidden in Notes', 'hidden on the web' and 'right to left'"
                ));
            }
        }
    }
    Ok(Line {
        at: 0,
        number: number.parse::<usize>().ok().and_then(|n| n.checked_sub(1)),
        text: rest.replacen(number, "", 1),
        whole: line,
        entry,
    })
}

/// Which entry each line was before.
///
/// The number and the text together tell it; otherwise the same line or the same text
/// with another number. An entry with a new text keeps its number.
fn match_lines(old: &[Line<'_>], new: &[Line<'_>]) -> Vec<Option<usize>> {
    let mut found: Vec<Option<usize>> = vec![None; new.len()];
    let mut used = vec![false; old.len()];
    let mut pass = |fits: &dyn Fn(&Line<'_>, &Line<'_>) -> bool| {
        for (line, found) in new.iter().zip(&mut found) {
            if found.is_none() {
                let mut free = (0..old.len()).filter(|n| !used[*n]);
                *found = free.find(|n| fits(&old[*n], line));
                if let Some(n) = found {
                    used[*n] = true;
                }
            }
        }
    };
    pass(&|a, b| a.number == b.number && a.entry.label == b.entry.label);
    pass(&|a, b| a.text == b.text);
    pass(&|a, b| a.entry.label == b.entry.label && !b.entry.label.is_empty());
    pass(&|a, b| a.number == b.number);
    found
}

/// The line that the heading of a formula belongs to.
fn place_of(
    place: &str,
    old: &[Line<'_>],
    new: &[Line<'_>],
    found: &[Option<usize>],
) -> Option<usize> {
    let places = [one_line(place), plain_place(place)];
    places.iter().find_map(|p| find_place(p, old, new, found))
}

fn find_place(
    place: &str,
    old: &[Line<'_>],
    new: &[Line<'_>],
    found: &[Option<usize>],
) -> Option<usize> {
    let heading = |line: &Line<'_>, with_number: bool| {
        let number = line.number.filter(|_| with_number);
        let number = number.map_or(String::new(), |n| format!("{} ", n + 1));
        one_line(&format!("entry {number}{}", line.entry.label))
    };
    if let Some(at) = new.iter().position(|l| heading(l, true) == place) {
        return Some(at);
    }
    let before = old.iter().position(|l| heading(l, true) == place);
    let at = before.and_then(|n| found.iter().position(|f| *f == Some(n)));
    if at.is_some() {
        return at;
    }
    // Without the number, or with another one.
    let rest = place.strip_prefix("entry")?.trim_start();
    let label = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    let label = label.trim_start();
    let mut same = (0..new.len()).filter(|n| {
        let own = one_line(&new[*n].entry.label);
        own == rest || own == label
    });
    let only = same.next();
    only.filter(|_| same.next().is_none() && !rest.is_empty())
}

/// An entry as it is stored.
#[derive(Debug, Clone)]
struct RawEntry {
    head: [u8; ENTRY],
    parts: [Vec<u8>; PARTS.len()],
}

/// The header of an outline and its entries.
fn read_items(items: &[Vec<u8>]) -> Option<(Vec<u8>, Vec<RawEntry>)> {
    let first = items.first().filter(|f| f.len() >= HEADER)?;
    let count = u16_of(first, PART_COUNT);
    let counts = first.get(HEADER..HEADER + 2 * count)?;
    let mut out = Vec::new();
    for (i, count) in counts.chunks_exact(2).enumerate() {
        let item = items.get(i)?;
        let start = if i == 0 { HEADER + counts.len() } else { 0 };
        let mut rest = item.get(start..)?;
        for _ in 0..u16_of(count, 0) {
            let head: [u8; ENTRY] = rest.get(..ENTRY)?.try_into().ok()?;
            rest = &rest[ENTRY..];
            let mut parts: [Vec<u8>; PARTS.len()] = Default::default();
            let mut size = 0;
            for (part, at) in parts.iter_mut().zip(PARTS) {
                let len = u16_of(&head, at);
                *part = rest.get(..len)?.to_vec();
                rest = &rest[len..];
                size += len;
            }
            if u16_of(&head, 0) != ENTRY || u16_of(&head, ENTRY_EXTRA) != size {
                return None;
            }
            out.push(RawEntry { head, parts });
        }
        if !rest.is_empty() {
            return None;
        }
    }
    Some((first[..HEADER].to_vec(), out))
}

/// The data of the items. `header` is that from before.
fn write_items(header: &[u8], entries: &[RawEntry]) -> Outcome<Vec<Vec<u8>>> {
    let mut items: Vec<(usize, Vec<u8>)> = vec![(0, Vec::new())];
    for entry in entries {
        let data = entry.write()?;
        let last = items.len() - 1;
        if items[last].0 > 0 && items[last].1.len() + data.len() > MAX_ENTRIES {
            items.push((0, Vec::new()));
        }
        if let Some(last) = items.last_mut() {
            last.0 += 1;
            last.1.extend(data);
        }
    }
    let word = |n: usize| u16::try_from(n).map_err(|_| "there are too many entries");
    let mut first = header.to_vec();
    for (at, value) in [
        (2, items.len()),
        (PART_COUNT, items.len()),
        (6, entries.len()),
    ] {
        first[at..at + 2].copy_from_slice(&word(value)?.to_le_bytes());
    }
    for (count, _) in &items {
        first.extend(word(*count)?.to_le_bytes());
    }
    let mut out: Vec<Vec<u8>> = items.into_iter().map(|i| i.1).collect();
    first.append(&mut out[0]);
    out[0] = first;
    Ok(out)
}

/// The compiled code of an entry, or the reason why it cannot be compiled.
type Compile<'a> = &'a dyn Fn(&str) -> Outcome<Vec<u8>>;

impl EntryChanges {
    /// The items with these entries. `old` are those from before, if there are some.
    pub(crate) fn items(&self, old: &[Vec<u8>], compile: Compile<'_>) -> Outcome<Vec<Vec<u8>>> {
        let (header, old) = match old {
            [] => {
                let mut header = vec![0; HEADER];
                header[..2].copy_from_slice(&(VERSION as u16).to_le_bytes());
                header[8] = ENTRY as u8;
                (header, Vec::new())
            }
            _ => read_items(old).ok_or("the entries are stored in an unknown way")?,
        };
        let numbers = old.iter().map(RawEntry::number);
        let mut next = numbers
            .max()
            .map_or(FIRST_NUMBER, |n| n.saturating_add(1).max(FIRST_NUMBER));
        let levels: Vec<u16> = self.0.iter().map(|c| c.new.level).collect();
        let has_child =
            |levels: &[u16], n: usize| levels.get(n + 1).is_some_and(|l| *l > levels[n]);
        let old_levels: Vec<u16> = old.iter().map(|e| u16_of(&e.head, LEVEL) as u16).collect();
        let mut out = Vec::new();
        for (n, change) in self.0.iter().enumerate() {
            let before = change.old.as_ref();
            let mut entry = match before.map(|(number, _)| old.get(*number)) {
                Some(Some(entry)) => entry.clone(),
                Some(None) => return Err("the entries are stored in an unknown way".into()),
                None => {
                    next += 1;
                    RawEntry::new(next - 1)
                }
            };
            let fail = |detail| format!("entry {} \"{}\": {detail}", n + 1, change.new.label);
            entry.apply(change, compile).map_err(fail)?;
            // Notes leaves the flag when the last entry below is removed.
            let had = before.is_some_and(|(number, _)| has_child(&old_levels, *number));
            if has_child(&levels, n) != had {
                entry.set_flag(HAS_CHILDREN, !had);
            }
            out.push(entry);
        }
        write_items(&header, &out)
    }
}

impl RawEntry {
    fn new(number: u32) -> Self {
        let mut head = [0; ENTRY];
        head[0] = ENTRY as u8;
        head[NUMBER..NUMBER + 4].copy_from_slice(&number.to_le_bytes());
        Self {
            head,
            parts: Default::default(),
        }
    }

    fn number(&self) -> u32 {
        let number = &self.head[NUMBER..NUMBER + 4];
        number.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b))
    }

    fn set_flag(&mut self, flag: u32, on: bool) {
        let place = &mut self.head[FLAGS..FLAGS + 4];
        for (byte, flag) in place.iter_mut().zip(flag.to_le_bytes()) {
            *byte = if on { *byte | flag } else { *byte & !flag };
        }
    }

    fn put(&mut self, at: usize, value: u16) {
        self.head[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write(&self) -> Outcome<Vec<u8>> {
        let mut head = self.head;
        let mut data = Vec::new();
        for (part, at) in self.parts.iter().zip(PARTS) {
            let size = u16::try_from(part.len()).map_err(|_| "a formula is too long")?;
            head[at..at + 2].copy_from_slice(&size.to_le_bytes());
            data.extend(part);
        }
        let size = u16::try_from(data.len());
        let size = size.ok().filter(|s| usize::from(*s) + ENTRY <= MAX_ENTRIES);
        let size = size.ok_or("the texts and formulas of an entry are too long")?;
        head[ENTRY_EXTRA..ENTRY_EXTRA + 2].copy_from_slice(&size.to_le_bytes());
        Ok([&head[..], &data].concat())
    }

    /// The body of the record in a part.
    fn record(&self, part: usize) -> Option<&[u8]> {
        let part = self.parts[part].strip_prefix(&RECORD[..])?;
        part.get(2..)?.get(..u16_of(part, 0).checked_sub(4)?)
    }

    fn set_record(&mut self, part: usize, body: &[u8]) -> Outcome<()> {
        let size = u16::try_from(body.len() + 4).map_err(|_| "a formula is too long")?;
        let mut out = [&RECORD[..], &size.to_le_bytes(), body].concat();
        out.resize(out.len().next_multiple_of(2), 0);
        self.parts[part] = out;
        Ok(())
    }

    fn apply(&mut self, change: &EntryChange, compile: Compile<'_>) -> Outcome<()> {
        let EntryChange { old, new, formulas } = change;
        let old = old.as_ref().map(|o| &o.1);
        let given = |event: &str| formulas.iter().find(|f| f.0 == event);
        let compiled = |event: &str| -> Outcome<Option<Vec<u8>>> {
            let text = given(event).and_then(|f| f.1.as_ref());
            let formula = text.map(|t| compile(t).map_err(|e| format!("{event}: {e}")));
            formula.transpose()
        };
        // Texts, some of which can also be a formula.
        let is_other = |part: fn(&OutlineEntry) -> &str| match old {
            Some(old) => part(old) != part(new),
            None => true,
        };
        let texts = [
            (LABEL, "label", &new.label, is_other(|e| &e.label)),
            (TARGET, "target frame", &new.target, is_other(|e| &e.target)),
            (ALIAS, "", &new.alias, is_other(|e| &e.alias)),
            (POPUP, "", &new.popup, is_other(|e| &e.popup)),
        ];
        for (part, event, text, is_other) in texts {
            if !is_other && given(event).is_none() {
                continue;
            }
            self.parts[part] = match compiled(event)? {
                Some(formula) => [&FORMULA[..], &formula].concat(),
                None if text.is_empty() => Vec::new(),
                None => [&TEXT[..], &encode_lmbcs(text), &[0]].concat(),
            };
            if part == LABEL {
                self.set_flag(HAS_TEXT, !text.is_empty());
            }
        }
        if given("hide when").is_some() {
            let formula = compiled("hide when")?;
            self.set_flag(HAS_HIDE_FORMULA, formula.is_some());
            let formula = formula.map(|f| [&FORMULA[..], &f].concat());
            self.parts[HIDE] = formula.unwrap_or_default();
        }

        // What it opens. Formulas that are not given are those from before.
        let stored = self.record(LINK).map(stored_formulas).unwrap_or_default();
        let event = match &new.contents {
            OutlineContents::Action => "click",
            _ => NAME,
        };
        let mut both = Vec::new();
        for (event, stored) in [event, ELEMENT_KIND].into_iter().zip(stored) {
            both.extend(match given(event) {
                Some(_) => compiled(event)?.unwrap_or_default(),
                None => stored,
            });
        }
        let is_given = ["click", NAME, ELEMENT_KIND]
            .iter()
            .any(|e| given(e).is_some());
        if old.map(|o| &o.contents) != Some(&new.contents) {
            self.set_contents(&new.contents, &both)?;
        } else if is_given {
            let body = match (&new.contents, self.record(LINK)) {
                (OutlineContents::Action, _) if both.is_empty() => None,
                (OutlineContents::Action, None) => Some(encode_action(&both)?),
                (_, body) => {
                    let new = body.and_then(|body| replace_formulas(body, &both));
                    Some(new.ok_or("the formula is stored in an unknown way")?)
                }
            };
            match body {
                Some(body) => {
                    if self.parts[LINK].is_empty() {
                        self.put(CLASS, CLASS_ACTION);
                    }
                    self.set_record(LINK, &body)?;
                }
                None => {
                    self.put(CLASS, 0);
                    self.parts[LINK] = Vec::new();
                }
            }
        }

        if old.map(|o| &o.image) != Some(&new.image) || given("image").is_some() {
            let stored = self.record(IMAGE).map(stored_formulas).unwrap_or_default();
            let formula = match given("image") {
                Some(_) => compiled("image")?.unwrap_or_default(),
                None => stored.concat(),
            };
            match &new.image {
                Some(image) => self.set_record(IMAGE, &encode_link(image, &formula)?)?,
                None => self.parts[IMAGE] = Vec::new(),
            }
        }
        self.put(LEVEL, new.level);
        self.set_flag(NO_IMAGE, !new.shows_image);
        self.set_flag(KEEPS_FOCUS, new.keeps_focus);
        self.set_flag(HIDDEN_IN_NOTES, new.hidden_in_notes);
        self.set_flag(HIDDEN_ON_WEB, new.hidden_on_web);
        self.set_flag(RIGHT_TO_LEFT, new.right_to_left);
        Ok(())
    }

    fn set_contents(&mut self, contents: &OutlineContents, formulas: &[u8]) -> Outcome<()> {
        use OutlineContents::*;
        let mut is_here = false;
        let (kind, class) = match contents {
            None => (0, 0),
            Action if formulas.is_empty() => (KIND_ACTION as i16, 0),
            Action => (KIND_ACTION as i16, CLASS_ACTION),
            OtherViews | OtherPrivateViews => (-4, 0),
            OtherFolders | OtherPrivateFolders => (-3, 0),
            Link(link) => {
                is_here = link.kind != "URL" && link.database.is_none();
                (links::storage(link) as i16, links::class(link))
            }
            Special(_) => {
                return Err("what belongs to Notes itself can be kept, but not added".into())
            }
        };
        match contents {
            Link(link) => self.set_record(LINK, &encode_link(link, formulas)?)?,
            Action if !formulas.is_empty() => self.set_record(LINK, &encode_action(formulas)?)?,
            _ => self.parts[LINK] = Vec::new(),
        }
        self.put(KIND, kind as u16);
        self.put(CLASS, class);
        self.set_flag(HERE, is_here);
        let is_private = matches!(contents, OtherPrivateViews | OtherPrivateFolders);
        self.set_flag(PRIVATE, is_private);
        Ok(())
    }
}

/// Give outlines other entries, as [`design_text_changes`](crate::design_text_changes) finds
/// them in an edited text.
///
/// Returns an error, and never a partial result, if an outline cannot be changed.
pub fn change_outlines(
    db: &Database,
    outlines: &[(u32, EntryChanges)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "outline")?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (id, changes)) in outlines.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "outline")?;
        let source = db.design_source(&note);
        let title = source.map(|s| s.title).unwrap_or_default();
        let mut record = Record::read(db, &note, &title)?;
        let places = record.positions(ENTRIES);
        let items = db.note_items(&note);
        let old: Vec<Vec<u8>> = places.iter().map(|at| items[*at].data().to_vec()).collect();
        let new = changes.items(&old, &|text| compile_text(text, locale, changed));
        let new = new.map_err(|detail| refuse(&title, detail))?;
        record.count_version(changed);
        replace_items(&mut record, &places, &title, new)?;
        record.take_items(&["$Signature"]);
        store_in(&mut image, &note, record)?;
        design_changed(&mut image, changed)?;
    }
    image.finish()
}

/// Put new data in the place of the first of these items, and remove the others.
pub(crate) fn replace_items(
    record: &mut Record,
    places: &[usize],
    title: &str,
    data: Vec<Vec<u8>>,
) -> Result<()> {
    let Some((first, others)) = places.split_first() else {
        return Err(refuse(title, "does not have its usual contents"));
    };
    for at in others.iter().rev() {
        record.replace_at(*at, title, Vec::new())?;
    }
    record.replace_at(*first, title, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_design, replace_element_file, NewDesign, NewKind};

    fn put(data: &mut [u8], at: usize, value: usize) {
        data[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
    }

    /// Two entries, each with a formula for the label and one in a record.
    fn outline(label: &[u8], click: &[u8]) -> Vec<u8> {
        let mut record = vec![0; 28];
        put(&mut record, 0, TYPE_RECORD);
        put(&mut record, RECORD_SIZE, 26 + click.len());
        put(&mut record, RECORD_NAME_SIZE, click.len());
        record.extend(click);
        let mut entry = vec![0; ENTRY];
        put(&mut entry, 0, ENTRY);
        put(&mut entry, ENTRY_EXTRA, 2 + label.len() + record.len());
        put(&mut entry, 16, 2 + label.len());
        put(&mut entry, 20, record.len());
        entry.extend([0, 6]);
        entry.extend(label);
        entry.extend(record);
        let mut out = vec![0; HEADER + 2];
        put(&mut out, PART_COUNT, 1);
        [out, entry.clone(), entry].concat()
    }

    #[test]
    fn lengths_follow_the_formulas() {
        let old = outline(b"label.", b"click");
        let new = outline(b"a longer label", b"c");
        let places = |text: &[u8]| -> Vec<usize> {
            let at = |i: &usize| old[*i..].starts_with(text);
            (0..old.len()).filter(at).collect()
        };
        let mut changes = Vec::new();
        for place in places(b"label.") {
            changes.push((place, 6, &b"a longer label"[..]));
        }
        for place in places(b"click") {
            changes.push((place, 5, b"c"));
        }
        assert_eq!(changes.len(), 4);
        changes.sort_unstable();
        let mut data = old.clone();
        for (start, len, formula) in changes.into_iter().rev() {
            replace_formula(&mut data, true, start, len, formula).unwrap();
        }
        assert!(data == new);

        // Nothing that is not a formula, and nothing too long.
        let mut data = old.clone();
        let label = places(b"label.")[0];
        assert!(replace_formula(&mut data, true, label - 1, 6, b"x").is_none());
        assert!(replace_formula(&mut data, true, label, 5, b"x").is_none());
        assert!(replace_formula(&mut data, true, label, 6, &[0; 70_000]).is_none());
        assert!(replace_formula(&mut data, true, old.len(), 1, b"x").is_none());
        assert!(data == old);
    }

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const TEXT: &str = "\
title: Menu

---- entries ----
entry 1 \"All\", alias \"A\", popup \"The \"\"first\"\"\", view \"All\\Docs\", opens in \"Right, below\", image \"a.gif\"
    entry 2 \"Open\", action, keeps the focus
        entry 3, page from a formula, image from a formula, hidden in Notes, hidden on the web
    entry 4 \"Views\", all other private views, without image
entry 5 \"Web\", URL \"http://a.example/?b=c,d\", right to left
entry 6 \"Mail\", folder \"($Inbox)\" in the mail file
entry 7 \"By ID\", view \"0123456789ABCDEF0123456789ABCDEF\" in database 85255F6B:005A8AFA
entry 8 \"Nothing\", no contents
entry 9 \"Nothing\", action
entry 10 \"Any\", element from a formula

---- entry 2 Open, click (formula) ----
@Command([FileOpenDatabase])

---- entry 2 Open, target frame (formula) ----
\"Left\"

---- entry 3, label (formula) ----
@UserName

---- entry 3, name of the element (formula) ----
\"P\"

---- entry 3, image (formula) ----
\"b.gif\"

---- entry 8 Nothing, hide when (formula) ----
@False

---- entry 10 Any, name of the element (formula) ----
\"V\"

---- entry 10 Any, kind of the element (formula) ----
\"View\"
";

    fn text_of(raw: &[u8]) -> (u32, String) {
        let db = Database::open(raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let mut texts = notes.iter().filter_map(|n| {
            let source = db.design_source(n)?;
            assert_eq!(source.problems, [""; 0]);
            Some((n.rrv_identifier, source.text(None)))
        });
        texts.next().unwrap()
    }

    fn create(text: &str) -> Result<Vec<u8>> {
        let empty = create_database("Test", TIME).unwrap();
        let new = NewDesign {
            kind: NewKind::Outline,
            title: "Menu",
            contents: text.as_bytes(),
        };
        let db = Database::open(&empty).unwrap();
        create_design(&db, &[new], &Locale::us(), TIME).map(|r| r.0)
    }

    fn change(raw: &[u8], text: &str) -> Result<Option<Vec<u8>>> {
        let db = Database::open(raw).unwrap();
        let (id, _) = text_of(raw);
        let changed = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME);
        changed.map(|c| c.bytes)
    }

    /// The lines of all entries as they are stored.
    fn stored(raw: &[u8]) -> Vec<RawEntry> {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, text_of(raw).0, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        let items = items
            .iter()
            .filter(|i| names.name(i.name_id) == Some(ENTRIES));
        let items: Vec<Vec<u8>> = items.map(|i| i.data().to_vec()).collect();
        read_items(&items).unwrap().1
    }

    #[test]
    fn new_outlines_have_what_the_text_says() {
        let raw = create(TEXT).unwrap();
        let sorted = |text: &str| {
            let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
            lines.sort();
            lines
        };
        let (_, text) = text_of(&raw);
        assert_eq!(sorted(&text), sorted(TEXT));
        assert_eq!(text_of(&create(&text).unwrap()).1, text);
        assert!(change(&raw, &text).unwrap().is_none());

        // As Notes stores them.
        let entries = stored(&raw);
        let flags = |n: usize| u16_of(&entries[n].head, FLAGS) as u32;
        assert_eq!(flags(0), HERE | HAS_CHILDREN | HAS_TEXT);
        assert_eq!(flags(1), HAS_CHILDREN | KEEPS_FOCUS | HAS_TEXT);
        assert_eq!(flags(2), HERE | HIDDEN_IN_NOTES | HIDDEN_ON_WEB);
        assert_eq!(flags(3), PRIVATE | NO_IMAGE | HAS_TEXT);
        assert_eq!(flags(4), RIGHT_TO_LEFT | HAS_TEXT);
        assert_eq!(flags(7), HAS_HIDE_FORMULA | HAS_TEXT);
        let numbers: Vec<u32> = entries.iter().map(RawEntry::number).collect();
        assert_eq!(numbers, (100..110).collect::<Vec<_>>());
        let empty = create("title: Menu").unwrap();
        let with_one = "title: Menu\n\n---- entries ----\nentry 1 \"A\", no contents\n";
        let changed = change(&empty, with_one).unwrap().unwrap();
        assert_eq!(text_of(&changed).1, with_one);
    }

    #[test]
    fn everything_can_be_changed_and_changed_back() {
        let raw = create(TEXT).unwrap();
        let (_, old) = text_of(&raw);
        // A link by an ID gets the own database if it has none.
        let own = Database::open(&raw).unwrap().replica_id().unwrap();
        let own = format!(" in database {own}");
        let edits: [(&str, &str); 12] = [
            (
                "alias \"A\", popup \"The \"\"first\"\"\", view \"All\\Docs\"",
                "page \"P\"",
            ),
            (
                "opens in \"Right, below\", image \"a.gif\"",
                "image \"b.gif\"",
            ),
            ("image \"a.gif\"", "without image"),
            ("action, keeps the focus", "action, right to left"),
            ("hidden in Notes, hidden on the web", "keeps the focus"),
            (
                "all other private views, without image",
                "all other folders",
            ),
            ("right to left", "hidden in Notes"),
            (" in the mail file", ""),
            (" in database 85255F6B:005A8AFA", ""),
            (
                "entry 8 \"Nothing\", no contents",
                "entry 8 \"Nothing\", form \"F\"",
            ),
            (
                "@Command([FileOpenDatabase])",
                "@Command([FileCloseWindow])",
            ),
            ("@UserName", "@UserName + \"x\""),
        ];
        for (from, to) in edits {
            assert!(old.contains(from), "{from}");
            let new = old.replacen(from, to, 1);
            let changed = change(&raw, &new).unwrap().unwrap();
            let is_link = from.starts_with(" in database");
            let new = if is_link {
                old.replacen(from, &own, 1)
            } else {
                new
            };
            assert_eq!(text_of(&changed).1, new);
            let back = change(&changed, &old).unwrap().unwrap();
            assert_eq!(text_of(&back).1, old);
        }
        // Formulas come and go.
        let hide = "\n---- entry 8 Nothing, hide when (formula) ----\n@False\n";
        let new = old.replace(hide, "");
        let changed = change(&raw, &new).unwrap().unwrap();
        assert_eq!(text_of(&changed).1, new);
        let click = "\n---- entry 9 Nothing, click (formula) ----\n@Return(1)\n";
        let changed = change(&raw, &format!("{old}{click}")).unwrap().unwrap();
        assert!(text_of(&changed).1.contains(click));
        assert_eq!(stored(&changed)[8].head[CLASS], 14);
        let back = change(&changed, &old).unwrap().unwrap();
        assert_eq!(text_of(&back).1, old);
        // A text instead of the formula for the label.
        let label = "\n---- entry 3, label (formula) ----\n@UserName\n";
        let new = old
            .replace(label, "")
            .replace("entry 3,", "entry 3 \"Me\",");
        let changed = change(&raw, &new).unwrap().unwrap();
        assert_eq!(
            text_of(&changed).1,
            new.replace("---- entry 3 \"Me\",", "---- entry 3 Me,")
        );
    }

    #[test]
    fn entries_are_added_moved_and_removed() {
        let raw = create(TEXT).unwrap();
        let (_, old) = text_of(&raw);
        let before = stored(&raw);
        // A new one without a number, one with another text, and one that is gone. The
        // headings do not have to follow.
        let new = old.replace("entry 5 \"Web\"", "entry 5 \"Internet\"");
        let new = new.replace("entry 6 ", "entry \"New\", action\nentry 6 ");
        let gone = "    entry 4 \"Views\", all other private views, without image\n";
        let new = new.replace(gone, "");
        let new = format!("{new}\n---- entry New, click (formula) ----\n@Return(2)\n");
        let changed = change(&raw, &new).unwrap().unwrap();
        let (_, text) = text_of(&changed);
        assert!(text.contains("\nentry 4 \"Internet\", URL"));
        assert!(text.contains("\nentry 5 \"New\", action\n"));
        assert!(text.contains("\n---- entry 5 New, click (formula) ----\n@Return(2)\n"));
        assert!(text.contains("\n---- entry 8 Nothing, hide when (formula) ----\n@False\n"));
        let after = stored(&changed);
        let numbers: Vec<u32> = after.iter().map(RawEntry::number).collect();
        assert_eq!(numbers, [100, 101, 102, 104, 110, 105, 106, 107, 108, 109]);
        // The others are as before, byte by byte.
        assert_eq!(after[5].write(), before[5].write());
        assert_eq!(after[9].write(), before[9].write());

        // Up by one level, and no longer the one above others.
        let new = old.replace("        entry 3,", "    entry 3,");
        let changed = change(&raw, &new).unwrap().unwrap();
        assert_eq!(text_of(&changed).1, new);
        assert_eq!(
            u16_of(&stored(&changed)[1].head, FLAGS) as u32 & HAS_CHILDREN,
            0
        );
    }

    #[test]
    fn many_entries_need_several_items() {
        let mut text = "title: Menu\n\n---- entries ----\n".to_owned();
        for n in 1..=700 {
            let alias = "x".repeat(100);
            text += &format!("entry {n} \"Entry {n}\", alias \"{alias}\", no contents\n");
        }
        let raw = create(&text).unwrap();
        assert_eq!(text_of(&raw).1, text);
        let short = &text[..text.find("entry 300 ").unwrap()];
        let changed = change(&raw, short).unwrap().unwrap();
        assert_eq!(text_of(&changed).1, short);
        let back = change(&changed, &text).unwrap().unwrap();
        assert_eq!(text_of(&back).1, text);
    }

    #[test]
    fn entries_open_documents_by_their_ids() {
        let id = "FEDCBA9876543210FEDCBA9876543210";
        let view = "0123456789ABCDEF0123456789ABCDEF";
        let links = [
            format!("document \"{id}\""),
            format!("document \"{id}\" in view \"{view}\" in database 85255F6B:005A8AFA"),
        ];
        let text =
            |link: &str| format!("title: Menu\n\n---- entries ----\nentry 1 \"A\", {link}\n");
        let mut raw = create(&text("page \"Menu\"")).unwrap();
        // Notes looks for the IDs in the wrong database if the link does not name one.
        let own = Database::open(&raw).unwrap().replica_id().unwrap();
        for link in &links {
            let found = match link.contains("in database") {
                true => text(link),
                false => text(&format!("{link} in database {own}")),
            };
            raw = change(&raw, &text(link)).unwrap().unwrap();
            assert_eq!(text_of(&raw).1, found);
            let made = text_of(&create(&text(link)).unwrap()).1;
            assert!(
                made.contains(link) && made.contains("in database"),
                "{made}"
            );
        }
    }

    #[test]
    fn mistakes_are_refused_with_their_lines() {
        let raw = create(TEXT).unwrap();
        let (_, old) = text_of(&raw);
        let cases = [
            (
                "    entry 2",
                "        entry 2",
                "line 5: the entry is too far to the right",
            ),
            (
                "    entry 2",
                "  entry 2",
                "line 5: each level has 4 spaces",
            ),
            ("entry 1 \"All\"", "\"All\"", "a line begins with 'entry'"),
            (
                "entry 1 \"All\"",
                "entry 1 All",
                "has to be in quotation marks",
            ),
            (
                "popup \"The \"\"first\"\"\"",
                "popup \"The \"first\"\"",
                "in quotation marks",
            ),
            ("alias \"A\"", "aliases \"A\"", "is not understood"),
            ("keeps the focus", "all other views", "does not fit"),
            ("view \"All\\Docs\"", "view", "the name is missing"),
            (
                "view \"All\\Docs\"",
                "document \"A\"",
                "a document is given by its universal ID",
            ),
            (
                "view \"All\\Docs\"",
                "special kind -16",
                "can be kept, but not added",
            ),
            (
                "in the mail file",
                "in the post",
                "a database is given by its replica ID",
            ),
            (
                "entry 2 \"Open\", action",
                "entry 2 \"Open\", no contents",
                "needs the word 'action'",
            ),
            (
                "page from a formula",
                "page \"P\"",
                "needs a kind in the line",
            ),
            (
                "image from a formula",
                "image \"b.gif\"",
                "needs 'image from a formula'",
            ),
            ("image \"a.gif\"", "image from a formula", "is missing"),
            ("entry 3,", "entry 3 \"Me\",", "a text and a formula"),
            (
                "action, keeps",
                "action, opens in Right, keeps",
                "by its name and by a formula",
            ),
            (
                "---- entry 8 Nothing,",
                "---- entry 8 Other,",
                "belongs to no entry",
            ),
            (
                "---- entry 8 Nothing, hide",
                "---- entry 8 Nothing, show",
                "is none of an outline",
            ),
            ("@False", "@False +", "hide when"),
            ("---- entries ----", "---- lines ----", "is missing"),
        ];
        for (from, to, expected) in cases {
            assert!(old.contains(from), "{from}");
            let error = change(&raw, &old.replacen(from, to, 1)).unwrap_err();
            let text = error.to_string();
            assert!(text.contains(expected), "{to}: {text}");
        }
    }
}

//! Find out what was edited in the text of a form.

use std::collections::BTreeMap;

use nsf_core::{DesignKind, DesignSource, TextPartKind};

use super::*;
use crate::codes::same_text;

const TEXT_HEADING: &str = "---- text ----";
const FIELDS_HEADING: &str = "---- fields ----";
/// Designer does not allow longer names.
const MAX_NAME: usize = 32;
/// More lines than this are not compared with each other.
const MAX_COMPARED: usize = 4_000_000;

type Outcome<T> = std::result::Result<T, String>;

/// A section with a code of a field that the element does not have.
#[derive(Debug, Clone)]
pub(crate) struct NewSection {
    name: String,
    event: String,
    language: CodeLanguage,
    heading: String,
    text: String,
}

/// The sections of a text with codes of fields that are new, and the text without
/// them.
pub(crate) fn take_new_sections(
    source: &DesignSource,
    text: &str,
) -> Outcome<(String, Vec<NewSection>)> {
    let mut found: Vec<NewSection> = Vec::new();
    if !matches!(source.kind, DesignKind::Form | DesignKind::Subform) {
        return Ok((text.to_owned(), found));
    }
    let present: Vec<String> = source.codes.iter().map(|c| c.heading()).collect();
    let mut rest = String::new();
    let mut is_new = false;
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("---- ");
        let heading = heading.and_then(|h| h.strip_suffix(" ----"));
        if let Some(heading) = heading {
            let section = new_section(source, heading);
            let section = section.filter(|_| !present.iter().any(|p| p == heading));
            is_new = section.is_some();
            if let Some(section) = section {
                if found.iter().any(|f| f.heading == section.heading) {
                    return Err(format!("the section '{heading}' is there twice"));
                }
                found.push(section);
                continue;
            }
        }
        match found.last_mut().filter(|_| is_new) {
            Some(section) => section.text += line,
            None => rest += line,
        }
    }
    for section in &mut found {
        section.text.truncate(section.text.trim_end().len());
        if section.text.trim().is_empty() {
            let heading = &section.heading;
            return Err(format!("{heading}: the code is missing"));
        }
    }
    Ok((rest, found))
}

/// Whether a form can get a section with this heading.
pub(crate) fn can_be_new(source: &DesignSource, heading: &str) -> bool {
    matches!(source.kind, DesignKind::Form | DesignKind::Subform)
        && new_section(source, heading).is_some()
}

fn new_section(source: &DesignSource, heading: &str) -> Option<NewSection> {
    let place = heading.strip_prefix("field ")?;
    let languages = [
        (" (formula)", CodeLanguage::Formula),
        (" (JavaScript)", CodeLanguage::JavaScript),
        (" (LotusScript)", CodeLanguage::LotusScript),
    ];
    let found = languages.into_iter();
    let mut found = found.filter_map(|(end, language)| Some((place.strip_suffix(end)?, language)));
    let (place, language) = found.next()?;
    let (name, event) = place.rsplit_once(", ").unwrap_or((place, ""));
    // Other lines like this can be part of a script.
    let is_present = source.fields.iter().any(|f| f.name == name);
    if is_present && (known(&FORMULAS, event).is_none() || language != CodeLanguage::Formula) {
        return None;
    }
    Some(NewSection {
        name: name.to_owned(),
        event: event.to_owned(),
        language,
        heading: heading.to_owned(),
        text: String::new(),
    })
}

/// The head of a text, its lines of text and those of the fields.
struct Sections<'a> {
    head: String,
    text: Option<Vec<&'a str>>,
    fields: Option<Vec<&'a str>>,
}

fn sections(text: &str) -> Sections<'_> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let text = lines.iter().position(|l| *l == TEXT_HEADING);
    let fields = lines.iter().rposition(|l| *l == FIELDS_HEADING);
    let fields = fields.filter(|f| text.map_or(true, |t| t < *f));
    let head = text.or(fields).unwrap_or(lines.len());
    Sections {
        head: lines[..head].join("\n"),
        text: text.map(|t| lines[t + 1..fields.unwrap_or(lines.len())].to_vec()),
        fields: fields.map(|f| lines[f + 1..].to_vec()),
    }
}

/// A field in the list of fields, such as `Total: number, computed`, with the
/// lines below it.
#[derive(Debug, Clone, PartialEq)]
struct Entry<'a> {
    name: &'a str,
    kind: &'a str,
    details: Vec<&'a str>,
}

impl Entry<'_> {
    fn description(&self) -> Option<&str> {
        let mut details = self.details.iter();
        details.find_map(|d| d.strip_prefix("description: "))
    }

    fn choices(&self) -> Vec<&str> {
        let details = self.details.iter();
        details.filter_map(|d| d.strip_prefix("choice: ")).collect()
    }

    /// The value of another property; nothing if it is the usual one.
    fn property(&self, key: &str) -> &str {
        let details = self.details.iter().filter_map(|d| d.split_once(':'));
        let mut found = details.filter(|d| d.0.trim_end() == key);
        found.next().map_or("", |d| d.1.trim())
    }

    fn check_details(&self) -> Outcome<()> {
        let mut found: Vec<&str> = Vec::new();
        for detail in &self.details {
            let (key, _) = detail.split_once(':').unwrap_or((detail, ""));
            let key = key.trim_end();
            if key == "choice" {
                continue;
            }
            if key != "description" && !FieldLook::keys().any(|k| k == key) {
                let known = ["description", "choice"]
                    .into_iter()
                    .chain(FieldLook::keys());
                let known: Vec<&str> = known.collect();
                return Err(format!(
                    "'{detail}' cannot be added to the field {}: possible are lines with {}",
                    self.name,
                    known.join(", ")
                ));
            }
            if found.contains(&key) {
                return Err(match key {
                    "description" => format!("the field {} has two descriptions", self.name),
                    key => format!("the field {} has two lines with '{key}'", self.name),
                });
            }
            found.push(key);
        }
        Ok(())
    }
}

fn entries<'a>(lines: &[&'a str]) -> Outcome<Vec<Entry<'a>>> {
    let mut out: Vec<Entry<'a>> = Vec::new();
    for line in lines.iter().filter(|l| !l.is_empty()) {
        if line.starts_with([' ', '\t']) {
            let last = out.last_mut();
            let last = last.ok_or_else(|| format!("'{}' belongs to no field", line.trim()))?;
            last.details.push(line.trim());
            continue;
        }
        let (name, kind) = line.split_once(": ").ok_or_else(|| {
            format!("'{line}' is no field; a line such as 'Total: number, editable' is expected")
        })?;
        out.push(Entry {
            name,
            kind: kind.trim(),
            details: Vec::new(),
        });
    }
    Ok(out)
}

/// A piece of a line as it was.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Token<'a> {
    kind: TextPartKind,
    text: &'a str,
}

/// The pieces of a line, or nothing if not all of it is known. Texts next to
/// each other are one.
fn tokens<'a>(source: &DesignSource, number: usize, line: &'a str) -> Option<Vec<Token<'a>>> {
    let first = source.parts.partition_point(|p| p.line < number);
    let parts = source.parts[first..].iter();
    let mut out: Vec<Token> = Vec::new();
    let (mut at, mut start) = (0, 0);
    for part in parts.take_while(|p| p.line == number) {
        if part.start != at {
            return None;
        }
        let end = at + part.len;
        match out.last_mut() {
            Some(last) if last.kind == part.kind && part.kind == TextPartKind::Text => {
                last.text = line.get(start..end)?;
            }
            _ => {
                start = at;
                out.push(Token {
                    kind: part.kind,
                    text: line.get(at..end)?,
                });
            }
        }
        at = end;
    }
    (at == line.len()).then_some(out)
}

/// What becomes of the lines, with their numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Keep(usize),
    Edit(usize, usize),
    Remove(usize),
    /// How many old lines come before the new one.
    Add(usize, usize),
}

/// Bring the lines together so that little changes. `is_fixed` tells which of the
/// old ones have to stay.
fn align(old: &[&str], new: &[&str], is_fixed: &[bool]) -> Outcome<Vec<Step>> {
    let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let same_end = old[first..].iter().rev().zip(new[first..].iter().rev());
    let end = same_end.take_while(|(a, b)| a == b).count();
    let (rows, columns) = (old.len() - first - end, new.len() - first - end);
    if rows.saturating_mul(columns) > MAX_COMPARED {
        return Err("too many lines were changed at once".into());
    }
    let one_side = |line: &str| if line.is_empty() { 1 } else { 1000 };
    let remove = |i: usize| match is_fixed[first + i] {
        true => 1_000_000,
        false => one_side(old[first + i]),
    };
    let add = |j: usize| one_side(new[first + j]);
    let edit = |i: usize, j: usize| {
        let (a, b) = (old[first + i], new[first + j]);
        match (a == b, a.is_empty() || b.is_empty()) {
            (true, _) => 0,
            (_, true) => 3_000_000,
            _ => 1900 - (900.0 * similarity(a, b)) as u32,
        }
    };
    let width = columns + 1;
    let mut costs = vec![0u32; (rows + 1) * width];
    for i in 0..=rows {
        for j in 0..=columns {
            let from = [
                (i > 0 && j > 0).then(|| costs[(i - 1) * width + j - 1] + edit(i - 1, j - 1)),
                (i > 0).then(|| costs[(i - 1) * width + j].saturating_add(remove(i - 1))),
                (j > 0).then(|| costs[i * width + j - 1] + add(j - 1)),
            ];
            costs[i * width + j] = from.into_iter().flatten().min().unwrap_or(0);
        }
    }
    let mut steps: Vec<Step> = (0..end).map(|n| Step::Keep(old.len() - 1 - n)).collect();
    let (mut i, mut j) = (rows, columns);
    while i > 0 || j > 0 {
        let cost = costs[i * width + j];
        if i > 0 && j > 0 && cost == costs[(i - 1) * width + j - 1] + edit(i - 1, j - 1) {
            (i, j) = (i - 1, j - 1);
            steps.push(match old[first + i] == new[first + j] {
                true => Step::Keep(first + i),
                false => Step::Edit(first + i, first + j),
            });
        } else if j > 0 && cost == costs[i * width + j - 1] + add(j - 1) {
            j -= 1;
            steps.push(Step::Add(first + i, first + j));
        } else {
            i -= 1;
            steps.push(Step::Remove(first + i));
        }
    }
    steps.extend((0..first).rev().map(Step::Keep));
    steps.reverse();
    Ok(steps)
}

/// Between 0 and 1.
fn similarity(a: &str, b: &str) -> f64 {
    let fields = |line: &str| -> Vec<String> {
        let parts = line.split('[').skip(1);
        let names = parts.filter_map(|p| Some(p.split_once(']')?.0.to_owned()));
        names.collect()
    };
    let old = fields(a);
    if fields(b).iter().any(|f| old.contains(f)) {
        return 1.0;
    }
    let start = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let end = a.chars().rev().zip(b.chars().rev());
    let end = end.take_while(|(a, b)| a == b).count();
    let shorter = a.chars().count().min(b.chars().count());
    let longer = a.chars().count().max(b.chars().count());
    0.9 * (start + end).min(shorter) as f64 / longer.max(1) as f64
}

/// Which pieces a new line has. `others` are those of the old line that are
/// neither text nor fields; they have to stay in this order.
fn read_line(
    line: &str,
    others: &[&str],
    old_text: &str,
    is_field: &dyn Fn(&str) -> bool,
) -> Outcome<Vec<LinePart>> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut found = 0;
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let mut part = None;
        // The mark of a cell is only one at the beginning.
        let other = others.get(found);
        let other = other.filter(|o| rest.starts_with(**o));
        if let Some(other) = other {
            part = Some((LinePart::Other(found), other.len()));
            found += 1;
        } else if c == '[' {
            let name = rest[1..].split_once(']').map(|(name, _)| name);
            if let Some(name) = name.filter(|n| is_field(n)) {
                part = Some((LinePart::Present(name.to_owned()), name.len() + 2));
            } else if let Some(name) =
                name.filter(|n| !old_text.contains(&rest[..n.len() + 2]) && !n.is_empty())
            {
                // Something else that has a colon was changed.
                if let Some(other) = other_left(others, found).filter(|_| name.contains(": ")) {
                    return Err(other);
                }
                return Err(format!(
                    "[{name}]: brackets are for fields, and the section 'fields' has no line \
                     '{name}: text, editable' or similar"
                ));
            }
        }
        match part {
            Some((part, len)) => {
                if !text.is_empty() {
                    out.push(LinePart::Text(std::mem::take(&mut text)));
                }
                out.push(part);
                rest = &rest[len..];
            }
            None => {
                text.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !text.is_empty() {
        out.push(LinePart::Text(text));
    }
    match other_left(others, found) {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

fn other_left(others: &[&str], found: usize) -> Option<String> {
    let other = others.get(found)?.trim();
    Some(format!(
        "'{other}' cannot be removed, changed or moved here"
    ))
}

fn field_of(code: &DesignCode) -> Option<&str> {
    code.place.strip_prefix("field ")
}

/// Compares the texts of a form without its formulas and scripts, and finds what
/// was changed. `missing` are the numbers of the codes without a section, and
/// `changed` those with another text.
///
/// Also returns new texts for the codes of fields with a new name.
pub(crate) fn compare(
    source: &DesignSource,
    old: &str,
    new: &str,
    mut added_codes: Vec<NewSection>,
    missing: &[usize],
    changed: &[usize],
) -> Outcome<(FormChanges, Vec<(usize, String)>)> {
    let not_there = |code: &DesignCode| {
        Err(format!(
            "the line '---- {} ----' is missing",
            code.heading()
        ))
    };
    let is_shared = |name: &str| source.fields.iter().any(|f| f.name == name && f.is_shared);
    let edited = changed.iter().filter_map(|i| field_of(&source.codes[*i]));
    if let Some(name) = { edited }.find(|name| is_shared(name)) {
        return Err(shared(name));
    }
    if same_text(old, new) && added_codes.is_empty() && missing.is_empty() {
        return Ok(Default::default());
    }
    let has_fields = matches!(source.kind, DesignKind::Form | DesignKind::Subform);
    let (old, new) = (sections(old), sections(new));
    if !has_fields && source.kind != DesignKind::Page || !same_text(&old.head, &new.head) {
        if let Some(code) = missing.first() {
            return not_there(&source.codes[*code]);
        }
        return Err(match has_fields {
            true => "only the text, fields, formulas and scripts can be changed, in their sections",
            false => "only formulas and scripts can be changed, in their sections",
        }
        .into());
    }
    for (heading, old, new) in [
        (TEXT_HEADING, &old.text, &new.text),
        (FIELDS_HEADING, &old.fields, &new.fields),
    ] {
        if old.is_some() && new.is_none() {
            return Err(format!("the line '{heading}' is missing"));
        }
    }

    // The fields by their names. A form can have one several times.
    let (old_fields, new_fields) = (
        old.fields.unwrap_or_default(),
        new.fields.unwrap_or_default(),
    );
    let (old_fields, new_fields) = (entries(&old_fields)?, entries(&new_fields)?);
    if !has_fields && !new_fields.is_empty() {
        return Err("a page cannot have fields".into());
    }
    let count = |list: &[Entry], name: &str| list.iter().filter(|f| f.name == name).count();
    let mut kept = Vec::new();
    let mut added = Vec::new();
    let mut taken = vec![false; old_fields.len()];
    for field in &new_fields {
        let at = (0..old_fields.len()).find(|i| !taken[*i] && old_fields[*i].name == field.name);
        match at {
            Some(at) => {
                taken[at] = true;
                kept.push((&old_fields[at], field));
            }
            None => added.push(field),
        }
    }
    let removed = old_fields.iter().zip(&taken).filter(|(_, taken)| !**taken);
    let removed: Vec<&Entry> = removed.map(|(field, _)| field).collect();
    for field in &added {
        let mut names = new_fields.iter().filter(|f| same_field(f.name, field.name));
        if names.nth(1).is_some() {
            return Err(format!("the field {} is there twice", field.name));
        }
    }
    let edited = kept.iter().filter(|(a, b)| a != b).map(|(a, _)| a);
    for field in removed.iter().chain(edited) {
        if count(&old_fields, field.name) > 1 {
            return Err(several(field.name));
        }
    }

    // The lines of the text.
    let old_lines: Vec<&str> = source.text.lines().collect();
    let new_lines = new.text.unwrap_or_default();
    let trimmed: Vec<&str> = old_lines.iter().map(|l| l.trim_end()).collect();
    let pieces: Vec<_> = (old_lines.iter().enumerate())
        .map(|(i, line)| tokens(source, i, line))
        .collect();
    let is_fixed = pieces.iter().map(|p| match p {
        Some(tokens) => tokens.iter().any(|t| t.kind == TextPartKind::Other),
        None => true,
    });
    let steps = align(&trimmed, &new_lines, &is_fixed.collect::<Vec<_>>())?;
    let is_field = |name: &str| new_fields.iter().any(|f| f.name == name);
    let pieces_of = |i: usize| {
        let tokens = pieces[i].as_ref();
        tokens.ok_or_else(|| format!("the line '{}' cannot be changed", trimmed[i]))
    };
    let name_of_field = |t: &Token| {
        let name = t.text.strip_prefix('[')?.strip_suffix(']')?;
        (t.kind == TextPartKind::Field).then(|| name.to_owned())
    };
    let mut out = FormChanges::default();
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    // Fields that have the place of another one.
    let mut instead: Vec<(String, String)> = Vec::new();
    for step in steps {
        let parts = match step {
            Step::Keep(i) => {
                let tokens = pieces[i].iter().flatten();
                let names = tokens.filter_map(name_of_field);
                names.map(LinePart::Present).collect()
            }
            Step::Remove(i) if trimmed[i].is_empty() => Vec::new(),
            Step::Remove(i) => {
                if let Some(other) = pieces_of(i)?.iter().find(|t| t.kind == TextPartKind::Other) {
                    let other = other.text.trim();
                    return Err(format!("'{other}' cannot be removed or changed here"));
                }
                out.removed_lines.push(i);
                Vec::new()
            }
            Step::Add(_, j) if new_lines[j].is_empty() => Vec::new(),
            Step::Add(after, j) => {
                let line = new_lines[j];
                if line == "|" || line.starts_with("| ") {
                    return Err(format!("'{line}': tables cannot get new cells"));
                }
                let parts = read_line(line, &[], "", &is_field)?;
                out.lines.push(NewLine {
                    after,
                    parts: parts.clone(),
                });
                parts
            }
            Step::Edit(i, j) => {
                let tokens = pieces_of(i)?;
                let others = tokens.iter().filter(|t| t.kind == TextPartKind::Other);
                let others: Vec<&str> = others.map(|t| t.text.trim_end()).collect();
                let texts = tokens.iter().filter(|t| t.kind == TextPartKind::Text);
                let texts: String = texts.map(|t| t.text).collect();
                let is_old_field = |name: &str| old_fields.iter().any(|f| f.name == name);
                // White space at the end does not count, and stays.
                let end = &old_lines[i][trimmed[i].len()..];
                let line = new_lines[j].to_owned() + end;
                let parts = read_line(&line, &others, &texts, &is_field)?;
                let read = read_line(old_lines[i], &others, &texts, &is_old_field)?;
                let kinds = |parts: &[LinePart]| -> Vec<TextPartKind> {
                    let kinds = parts.iter().map(|p| match p {
                        LinePart::Text(_) => TextPartKind::Text,
                        LinePart::Other(_) => TextPartKind::Other,
                        _ => TextPartKind::Field,
                    });
                    kinds.collect()
                };
                if kinds(&read) != tokens.iter().map(|t| t.kind).collect::<Vec<_>>() {
                    return Err(format!(
                        "the line '{}' cannot be changed: its brackets are ambiguous",
                        trimmed[i]
                    ));
                }
                instead.extend(replaced(&read, &parts, &removed, &added));
                out.edited_lines.push((i, parts.clone()));
                parts
            }
        };
        for part in &parts {
            if let LinePart::Present(name) = part {
                *used.entry(name.clone()).or_default() += 1;
            }
        }
    }
    let mut old_used: BTreeMap<String, usize> = BTreeMap::new();
    for name in pieces.iter().flatten().flatten().filter_map(name_of_field) {
        *old_used.entry(name).or_default() += 1;
    }
    let uses = |list: &BTreeMap<String, usize>, name: &str| list.get(name).copied().unwrap_or(0);
    for field in &new_fields {
        let name = field.name;
        let expected = match uses(&old_used, name) {
            0 if count(&old_fields, name) == 0 => 1,
            n => n,
        };
        let number = uses(&used, name);
        if number < expected {
            return Err(format!(
                "the field {name} has no place: add a line with [{name}] in the section 'text', \
                 or remove it from the section 'fields'"
            ));
        }
        if number > expected {
            return Err(format!("[{name}] is there twice"));
        }
    }
    if let Some((name, _)) = used.iter().find(|(name, _)| !is_field(name)) {
        return Err(format!(
            "[{name}]: the section 'fields' has no line for this field; remove it from the \
             section 'text' as well"
        ));
    }

    // A new name for a field is a new one at the same place that is the same else.
    let is_same = |old: &&Entry, new: &&&Entry| old.kind == new.kind && old.details == new.details;
    for (a, b) in instead {
        let old = removed.iter().find(|f| f.name == a);
        let new = added.iter().find(|f| f.name == b);
        if let (Some(old), Some(new)) = (old, new) {
            if is_same(old, &new) {
                check_name(new.name)?;
                out.renamed.push((a, b));
            }
        }
    }
    if let Some((name, _)) = out.renamed.iter().find(|r| is_shared(&r.0)) {
        return Err(shared(name));
    }
    let new_name = |name: &str| {
        let renamed = out.renamed.iter().find(|r| r.0 == name);
        renamed.map(|r| r.1.clone())
    };
    let is_new_name = |name: &str| out.renamed.iter().any(|r| r.1 == name);
    let scripts = source.codes.iter();
    let mut scripts = scripts.filter(|c| c.language == CodeLanguage::LotusScript);
    if let Some(name) = scripts.find_map(|c| field_of(c).filter(|n| new_name(n).is_some())) {
        return Err(format!(
            "the field {name} cannot get another name, as it has LotusScript"
        ));
    }
    for field in &removed {
        if new_name(field.name).is_none() {
            out.removed_fields.push(field.name.to_owned());
        }
    }

    let mut new_codes = Vec::new();
    let mut without = Vec::new();
    for (i, code) in source.codes.iter().enumerate() {
        let Some(name) = field_of(code) else {
            if missing.contains(&i) {
                return not_there(code);
            }
            continue;
        };
        let is_missing = missing.contains(&i);
        if out.removed_fields.iter().any(|f| f == name) {
            if !is_missing && (changed.contains(&i) || out.renamed.len() < added.len()) {
                return Err(format!(
                    "the field {name} is removed: remove its section '{}' as well, or name it \
                     after another field",
                    code.heading()
                ));
            }
            continue;
        }
        let renamed = new_name(name);
        let section = renamed.as_ref().and_then(|new| {
            let is_code = |s: &NewSection| {
                s.name == *new && s.event == code.event && s.language == code.language
            };
            let at = added_codes.iter().position(is_code)?;
            Some(added_codes.remove(at))
        });
        match (section, is_missing) {
            (Some(section), false) => {
                return Err(format!(
                    "the sections '{}' and '{}' are for the same field",
                    code.heading(),
                    section.heading
                ));
            }
            (Some(section), true) => {
                if !same_text(&code.source, &section.text) {
                    new_codes.push((i, section.text));
                }
            }
            (None, true) => {
                let event = known(&FORMULAS, &code.event);
                let event = event.filter(|_| code.language == CodeLanguage::Formula);
                if is_shared(name) {
                    return Err(shared(name));
                }
                let Some(event) = event.filter(|_| count(&old_fields, name) == 1) else {
                    return not_there(code);
                };
                without.push((name.to_owned(), event));
            }
            (None, false) => {}
        }
    }
    out.removed_formulas = without;

    // The new fields and formulas.
    let is_really_new = |f: &&&Entry| !is_new_name(f.name);
    let mut fields = Vec::new();
    for field in added.iter().filter(is_really_new) {
        fields.push(new_field(field)?);
    }
    for (old, new) in &kept {
        out.fields.extend(field_change(source, old, new)?);
    }
    for section in added_codes {
        let NewSection { name, heading, .. } = &section;
        let event = known(&FORMULAS, &section.event);
        let event = event.filter(|_| section.language == CodeLanguage::Formula);
        let event = event.ok_or_else(|| {
            format!(
                "'{heading}' cannot be added: only a default value, an input translation, an \
                 input validation and choices are possible"
            )
        })?;
        let renamed = out.renamed.iter().find(|r| r.1 == *name).map(|r| &r.0);
        if let Some(field) = fields.iter_mut().find(|f| f.name == *name) {
            field.formulas.push((event, section.text));
        } else if new_fields.iter().any(|f| f.name == *name) {
            if count(&new_fields, name) > 1 {
                return Err(several(name));
            }
            if is_shared(name) {
                return Err(shared(name));
            }
            let name = renamed.unwrap_or(name).clone();
            out.formulas.push((name, event, section.text));
        } else {
            return Err(format!(
                "{heading}: the section 'fields' has no line for this field"
            ));
        }
    }

    check_formulas(source, &out, &fields, &new_fields)?;
    for field in &mut fields {
        field.formulas.sort_by_key(|f| f.0);
    }
    // In the lines, fields have the names that the form knows.
    let edited = out.edited_lines.iter_mut().map(|l| &mut l.1);
    let lines = out.lines.iter_mut().map(|l| &mut l.parts).chain(edited);
    for part in lines.flatten() {
        let LinePart::Present(name) = part else {
            continue;
        };
        if let Some(at) = fields.iter().position(|f| f.name == *name) {
            *part = LinePart::Field(fields.remove(at));
        } else if let Some((old, _)) = out.renamed.iter().find(|r| r.1 == *name) {
            name.clone_from(old);
        }
    }
    Ok((out, new_codes))
}

/// Notes does not use the copy of a shared field in a form.
fn shared(name: &str) -> String {
    format!(
        "{name} is a shared field: change it in its own file in 'shared-fields'; here it can only \
         be moved or removed"
    )
}

fn several(name: &str) -> String {
    format!("the form has the field {name} several times, so it cannot be changed")
}

/// Pairs of removed and added fields with the same place in a line.
fn replaced(
    old: &[LinePart],
    new: &[LinePart],
    removed: &[&Entry],
    added: &[&Entry],
) -> Vec<(String, String)> {
    let find = |parts: &[LinePart], list: &[&Entry]| -> Vec<(usize, String)> {
        let mut stay = 0;
        let mut found = Vec::new();
        for part in parts {
            match part {
                LinePart::Present(name) if list.iter().any(|f| f.name == name) => {
                    found.push((stay, name.clone()));
                }
                LinePart::Text(_) => {}
                _ => stay += 1,
            }
        }
        found
    };
    let (old, new) = (find(old, removed), find(new, added));
    let same_place = old.into_iter().zip(new);
    let same_place = same_place.filter(|(a, b)| a.0 == b.0);
    same_place.map(|(a, b)| (a.1, b.1)).collect()
}

fn check_name(name: &str) -> Outcome<()> {
    let is_letter = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let starts = name.starts_with(|c: char| is_letter(c) && !c.is_numeric());
    let size = encode_text(name, name).map_or(usize::MAX, |n| n.len());
    if !starts || !name.chars().all(|c| is_letter(c) || c == '.') || size > MAX_NAME {
        return Err(format!(
            "'{name}' cannot be the name of a field: at most {MAX_NAME} letters, digits, _ and $"
        ));
    }
    Ok(())
}

/// The type and the kind of a field.
fn kinds_of(name: &str, kind: &str) -> Outcome<(FieldType, FieldEditing)> {
    let (data_type, editing) = kind.split_once(", ").unwrap_or((kind, ""));
    let data_type = known(&TYPES, data_type.trim()).ok_or_else(|| {
        let types = TYPES.map(|t| t.0).join(", ");
        format!("field {name}: a field can get the types {types}")
    })?;
    let editing = known(&EDITING, editing.trim()).ok_or_else(|| {
        let kinds = EDITING.map(|t| t.0).join(", ");
        format!("field {name}: after the type and a comma, one of these is expected: {kinds}")
    })?;
    use FieldEditing::{Computed, Editable};
    if data_type == FieldType::RichText && ![Editable, Computed].contains(&editing) {
        return Err(format!(
            "field {name}: rich text can only be editable or computed"
        ));
    }
    Ok((data_type, editing))
}

fn new_field(entry: &Entry) -> Outcome<NewField> {
    let name = entry.name;
    check_name(name)?;
    let (data_type, editing) = kinds_of(name, entry.kind)?;
    entry.check_details()?;
    if !entry.choices().is_empty() && data_type != FieldType::Choices {
        return Err(only_choices(name));
    }
    let look: Vec<(String, String)> = (FieldLook::keys())
        .map(|key| (key.to_owned(), entry.property(key).to_owned()))
        .filter(|p| !p.1.is_empty())
        .collect();
    let set = new_look(data_type, editing).set_all(&look);
    set.map_err(|e| format!("field {name}: {e}"))?;
    Ok(NewField {
        name: name.to_owned(),
        data_type,
        editing,
        description: entry.description().unwrap_or_default().to_owned(),
        choices: entry.choices().into_iter().map(str::to_owned).collect(),
        look,
        formulas: Vec::new(),
    })
}

fn only_choices(name: &str) -> String {
    format!("field {name}: only fields with the type 'choices' can have lines with 'choice:'")
}

/// What is different in the line of a field that stays.
fn field_change(source: &DesignSource, old: &Entry, new: &Entry) -> Outcome<Option<FieldChange>> {
    if old == new {
        return Ok(None);
    }
    let name = old.name;
    if old.kind.ends_with("shared") {
        return Err(shared(name));
    }
    new.check_details()?;
    let mut out = FieldChange {
        name: name.to_owned(),
        ..FieldChange::default()
    };
    if old.kind != new.kind {
        let detail = |_| {
            let kind = old.kind;
            format!("field {name}: '{kind}' can only be changed in Designer")
        };
        let old = kinds_of(name, old.kind).map_err(detail)?;
        out.kind = Some((old, kinds_of(name, new.kind)?));
    }
    if old.description() != new.description() {
        out.description = Some(new.description().unwrap_or_default().to_owned());
    }
    let field = source.fields.iter().find(|f| f.name == name);
    let had_choices = field.is_some_and(|f| f.look.is_choice());
    let has_choices = match out.kind {
        Some((old, new)) if old.0 != new.0 => new.0 == FieldType::Choices,
        _ => had_choices,
    };
    if !has_choices && !new.choices().is_empty() {
        return Err(only_choices(name));
    }
    if old.choices() != new.choices() {
        // Their texts are shown with single spaces.
        let present = field.map(|f| &f.choices[..]).unwrap_or_default();
        let old = old.choices();
        let choices = new.choices().into_iter().map(|choice| {
            let at = old.iter().position(|o| *o == choice);
            let stored = at.and_then(|at| present.get(at));
            stored.cloned().unwrap_or_else(|| choice.to_owned())
        });
        out.choices = Some(choices.collect());
    }
    let is_other_type = out.kind.is_some_and(|(old, new)| old.0 != new.0);
    for key in FieldLook::keys() {
        // Another type can have other usual values.
        let value = new.property(key);
        if is_other_type || value != old.property(key) {
            out.look.push((key.to_owned(), value.to_owned()));
        }
    }
    let mut look = field.map(|f| f.look.clone()).unwrap_or_default();
    change_look(&mut look, &out).map_err(|e| format!("field {name}: {e}"))?;
    Ok(Some(out))
}

/// Whether a field can have a formula: one for input only if users can enter text, and
/// one for choices only if there are some.
fn can_have(event: FieldFormula, with_input: bool, is_choice: bool) -> bool {
    match event {
        FieldFormula::DefaultValue => true,
        FieldFormula::Choices => is_choice,
        _ => with_input,
    }
}

/// Choices are either a list or calculated.
fn one_source(name: &str, has_list: bool, has_formula: bool) -> Outcome<()> {
    match (has_list, has_formula) {
        (true, true) => Err(format!(
            "the field {name} has lines with 'choice:' and also a formula for the choices"
        )),
        (false, false) => Err(format!(
            "the field {name} has no choices: add lines such as 'choice: Open', or a section with \
             the line '---- field {name}, choices (formula) ----'"
        )),
        _ => Ok(()),
    }
}

/// Whether the fields that change have the formulas that they need, and no others.
fn check_formulas(
    source: &DesignSource,
    changes: &FormChanges,
    fields: &[NewField],
    all: &[Entry],
) -> Outcome<()> {
    let needs = |name: &str| {
        Err(format!(
            "the field {name} is computed and needs a formula, in a section with the line \
             '---- field {name}, default value (formula) ----'"
        ))
    };
    let not_possible = |name: &str, event: &FieldFormula| {
        if *event == FieldFormula::Choices {
            return Err(format!(
                "field {name}: only the type 'choices' can have a formula for them"
            ));
        }
        let event = name_of(&FORMULAS, event);
        Err(format!(
            "field {name}, {event}: only editable fields can have it, and not those with rich text"
        ))
    };
    for field in fields {
        let with_input =
            field.editing == FieldEditing::Editable && field.data_type != FieldType::RichText;
        let is_choice = field.data_type == FieldType::Choices;
        let mut events = field.formulas.iter().map(|f| f.0);
        let mut other = events.clone();
        if let Some(event) = other.find(|e| !can_have(*e, with_input, is_choice)) {
            return not_possible(&field.name, &event);
        }
        let has_formula = events.any(|e| e == FieldFormula::Choices);
        let has_dialog = field.look.iter().any(|l| l.0 == "chosen from");
        if is_choice && !has_dialog {
            one_source(&field.name, !field.choices.is_empty(), has_formula)?;
        }
        let mut events = field.formulas.iter().map(|f| f.0);
        if field.editing != FieldEditing::Editable
            && !events.any(|e| e == FieldFormula::DefaultValue)
        {
            return needs(&field.name);
        }
    }
    // Whether the formula for the choices is removed.
    let is_without = |name: &str| {
        let mut removed = changes.removed_formulas.iter();
        removed.any(|f| f.0 == name && f.1 == FieldFormula::Choices)
    };
    let formulas = changes.formulas.iter().map(|f| &f.0);
    let without = changes.removed_formulas.iter().map(|f| &f.0);
    let kinds = changes.fields.iter();
    let kinds = kinds.filter(|f| f.kind.is_some() || f.choices.is_some());
    for old_name in formulas.chain(without).chain(kinds.map(|f| &f.name)) {
        let renamed = changes.renamed.iter().find(|r| r.0 == *old_name);
        let name = renamed.map_or(old_name, |r| &r.1);
        let entry = all.iter().find(|f| f.name == name);
        let kind = entry.map_or("", |f| f.kind);
        let is_editable = kind.ends_with(", editable");
        let mut events: Vec<FieldFormula> = (source.codes.iter())
            .filter(|c| field_of(c) == Some(old_name) && c.language == CodeLanguage::Formula)
            .filter_map(|c| known(&FORMULAS, &c.event))
            .collect();
        let is_removed = |e: &FieldFormula| {
            (changes.removed_formulas.iter()).any(|f| f.0 == *old_name && f.1 == *e)
        };
        events.retain(|e| !is_removed(e));
        let new = changes.formulas.iter().filter(|f| f.0 == *old_name);
        events.extend(new.map(|f| f.1));
        let with_input = is_editable && !kind.starts_with("rich text");
        let field = source.fields.iter().find(|f| f.name == *old_name);
        let has_other_type = (changes.fields.iter())
            .any(|f| f.name == *old_name && f.kind.is_some_and(|(old, new)| old.0 != new.0));
        let was_choice = field.is_some_and(|f| f.look.is_choice());
        let is_choice = kind.starts_with("choices, ") || was_choice && !has_other_type;
        let mut other = events.iter();
        if let Some(event) = other.find(|e| !can_have(**e, with_input, is_choice)) {
            return not_possible(name, event);
        }
        let has_list = entry.is_some_and(|e| !e.choices().is_empty());
        let has_formula = events.contains(&FieldFormula::Choices);
        let had_none = was_choice && !has_other_type && field.is_some_and(|f| f.choices.is_empty());
        let has_dialog = entry.is_some_and(|e| !e.property("chosen from").is_empty());
        if is_choice && (has_list || !(has_dialog || had_none && !is_without(old_name))) {
            one_source(name, has_list, has_formula)?;
        }
        if !is_editable && !events.contains(&FieldFormula::DefaultValue) {
            return needs(name);
        }
    }
    Ok(())
}

//! Finds mistakes in the text of a design element, with their places.
//!
//! The rules are those of [`replace_element_file`]: the element is changed in
//! memory, and the result is thrown away. In addition, all formulas are checked
//! one by one, so that more than the first mistake is found.

use std::collections::HashSet;
use std::ops::Range;

use nsf_core::{
    cell_mark, read_marks, styles_of_hide_heading, AgentOptions, CodeLanguage, Database,
    DesignKind, Error, Formula, Locale, Result, Timedate,
};

use crate::action_lines::is_of_actions;
use crate::codes::design_text_changes;
use crate::edit::find_note;
use crate::element::{is_settings, own_script, replace_element_file};
use crate::form_lines::{begins_table, can_be_new, can_have_styles, has_other_tables};
use crate::form_options::IMAGE_FORMULA;
use crate::item_codes::can_be_code;
use crate::simple_actions::{ENDING, OF_SECTION};
use crate::view_formulas::ROW_FUNCTIONS;
use crate::{create_design, NewDesign, NewKind, NAME_INDEX};

/// More mistakes than these are not worth showing.
const MOST: usize = 100;

/// A mistake in a text. Lines count from 0, and so do the places in the line,
/// in units of UTF-16 as in most editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextProblem {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub message: String,
}

/// The mistakes for which [`replace_element_file`] would refuse this text. An
/// empty list means that it can be written.
///
/// Returns an error if the element is not there, or if the database is the reason
/// and not the text.
pub fn check_element_file(
    db: &Database,
    note_id: u32,
    number: usize,
    contents: &str,
    locale: &Locale,
    now: Timedate,
) -> Result<Vec<TextProblem>> {
    let note = find_note(db, note_id, "design")?;
    let source = db.design_source(&note).ok_or_else(|| Error::Unsupported {
        what: "design",
        detail: format!("note {note_id:X} is no design element"),
    })?;
    let view = match source.kind {
        DesignKind::View | DesignKind::Folder | DesignKind::SharedColumn => {
            db.view_design(&note)?
        }
        _ => None,
    };
    if number < source.files.len() {
        return Ok(Vec::new());
    }
    let own_script = own_script(&source).filter(|_| !is_settings(&source, number));
    let (old, is_code) = match &source.codes[..] {
        codes if own_script.is_some_and(|at| at < codes.len()) => (String::new(), true),
        [code]
            if matches!(source.kind, DesignKind::Agent | DesignKind::ScriptLibrary)
                && !is_settings(&source, number) =>
        {
            (code.source.clone(), true)
        }
        _ => {
            // Texts can come without the styles and options.
            let has = |wanted: &str| contents.lines().any(|l| heading(l) == Some(wanted));
            let mut source = source.clone();
            if !has("styles") {
                source.styles.clear();
            }
            source.options = source.options.filter(|o| has(o.heading()));
            (source.text(view.as_ref()), false)
        }
    };
    let is_formula =
        is_code && own_script.is_none() && source.codes[0].language == CodeLanguage::Formula;
    let contents = contents.trim_start_matches('\u{FEFF}');
    let lines: Vec<&str> = contents.lines().collect();
    let blocks = match (is_code, is_formula) {
        (true, true) => vec![whole(&lines)],
        (true, false) => Vec::new(),
        (false, _) => blocks(&lines),
    };
    let old_lines: Vec<&str> = old.lines().collect();
    let known = match is_code {
        true => vec![whole(&old_lines)],
        false => self::blocks(&old_lines),
    };
    let known: HashSet<String> = known.into_iter().map(|b| b.text).collect();
    let changed = blocks.iter().filter(|b| !known.contains(&b.text));
    let mut problems: Vec<_> = changed
        .filter_map(|block| check_formula(block, &lines, locale, now))
        .collect();
    // With a wrong formula, the dry run would only find the same again.
    let result = match problems.is_empty() {
        true => {
            replace_element_file(db, note_id, number, contents.as_bytes(), locale, now).map(|_| ())
        }
        false if is_code => Ok(()),
        // Other tables are only compared when all formulas are right.
        false => match has_other_tables(&source, contents) {
            Ok(false) => design_text_changes(&source, view.as_ref(), contents).map(|_| ()),
            Ok(true) => Ok(()),
            Err(error) => Err(error),
        },
    };
    // A mistake in a heading makes everything around it wrong.
    // Those of framesets and outlines have the line in the message.
    let has_places = matches!(
        source.kind,
        DesignKind::Frameset | DesignKind::Outline | DesignKind::Agent | DesignKind::Properties
    );
    let is_known = |line: &str| {
        has_places
            || old_lines.contains(&line.trim_end())
            || heading(line).is_some_and(|h| can_be_new(&source, h))
            || heading(line) == Some(IMAGE_FORMULA) && source.options.is_some()
            || heading(line) == Some("styles") && can_have_styles(&source)
            || heading(line).is_some_and(|h| styles_of_hide_heading(h).is_some())
                && can_have_styles(&source)
            || heading(line) == Some("calendar") && source.kind == DesignKind::View
            || heading(line).is_some_and(|h| is_of_actions(&source, contents, h))
            || heading(line).is_some_and(|h| can_be_code(&source, contents, h))
    };
    let sections: Vec<usize> = (0..lines.len())
        .filter(|l| !is_code && lines[*l].starts_with("----"))
        .collect();
    let wrong = sections.iter().position(|l| !is_known(lines[*l]));
    match (result, wrong) {
        (Ok(()), _) if problems.is_empty() => {}
        (_, Some(wrong)) => {
            let line = sections[wrong];
            let before = wrong.checked_sub(1).map_or(0, |n| sections[n]);
            let after = sections.get(wrong + 1).copied().unwrap_or(lines.len());
            problems.retain(|p| !(before..after).contains(&p.line));
            let length = lines[line].trim_end().chars().count();
            let message = "there is no section with this heading".to_owned();
            problems.push(in_line(&lines, line, 0..length, message));
        }
        (Err(error), None) => {
            let detail = detail_of(error, &source.title)?;
            problems.push(locate(&lines, &old_lines, &detail));
        }
        (Ok(()), None) => {}
    }
    problems.sort_by_key(|p| (p.line, p.start));
    problems.truncate(MOST);
    Ok(problems)
}

/// The same for a new element and [`create_design`].
pub fn check_new_element(
    db: &Database,
    new: &NewDesign<'_>,
    locale: &Locale,
    now: Timedate,
) -> Result<Vec<TextProblem>> {
    let Ok(contents) = std::str::from_utf8(new.contents) else {
        return Ok(Vec::new());
    };
    let lines: Vec<&str> = contents.lines().collect();
    let blocks = match new.kind {
        NewKind::FormulaAgent => vec![whole(&lines)],
        NewKind::View
        | NewKind::Folder
        | NewKind::SharedColumn
        | NewKind::Frameset
        | NewKind::SimpleAgent
        | NewKind::Outline
        | NewKind::Form
        | NewKind::Subform
        | NewKind::Page
        | NewKind::AboutDocument
        | NewKind::UsingDocument
        | NewKind::DatabaseFormulas => blocks(&lines),
        _ => Vec::new(),
    };
    let mut problems: Vec<_> = blocks
        .iter()
        .filter_map(|block| check_formula(block, &lines, locale, now))
        .collect();
    if problems.is_empty() {
        if let Err(error) = create_design(db, &[*new], locale, now) {
            problems.push(locate(&lines, &[], &detail_of(error, new.title)?));
        }
    }
    problems.truncate(MOST);
    Ok(problems)
}

/// What is wrong with the text, without the name of the element.
fn detail_of(error: Error, title: &str) -> Result<String> {
    let detail = match &error {
        Error::Unsupported { what, detail } if *what != NAME_INDEX => detail,
        _ => return Err(error),
    };
    let named = detail.strip_prefix(&format!("field '{title}': "));
    let detail = named.or_else(|| detail.strip_prefix("field 'view': "));
    Ok(detail.map_or_else(|| error.to_string(), str::to_owned))
}

/// A formula in the text of an element.
struct Block {
    /// Of its first line.
    line: usize,
    /// Characters in front of each line that do not belong to it.
    indent: usize,
    is_column: bool,
    text: String,
}

fn joined<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let lines: Vec<&str> = lines.map(str::trim_end).collect();
    lines.join("\n").trim_end().to_owned()
}

fn whole(lines: &[&str]) -> Block {
    Block {
        line: 0,
        indent: 0,
        is_column: false,
        text: joined(lines.iter().copied()),
    }
}

fn heading(line: &str) -> Option<&str> {
    line.trim_end().strip_prefix("---- ")?.strip_suffix(" ----")
}

/// The option of a view with the image in its background, which can have a formula below.
const BACKGROUND: &str = "background image:";

/// The formulas in their sections, and those of the columns of a view.
fn blocks(lines: &[&str]) -> Vec<Block> {
    let mut out = Vec::new();
    let mut section = "";
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        let (indent, is_column) = match heading(line) {
            Some(name) => {
                section = name;
                if !name.ends_with("(formula)") {
                    continue;
                }
                (0, false)
            }
            None if section == AgentOptions::ACTIONS_HEADING || section.ends_with(ENDING) => {
                let line = line.trim_end();
                match line.strip_prefix("    ") {
                    None if line.starts_with("run formula") => (4, false),
                    Some(line) if line.ends_with(" formula:") => (8, false),
                    _ => continue,
                }
            }
            None if section == "view" => match line.trim_end() == BACKGROUND {
                true => (4, false),
                false => continue,
            },
            None if section != "columns" => continue,
            None => match line.trim_end() {
                "selection:" | "  hidden when:" | "  twistie image:" => (4, false),
                line if line.starts_with("column ") => (4, true),
                _ => continue,
            },
        };
        let is_inside = |line: &&&str| match indent {
            0 => heading(line).is_none(),
            _ => line.trim().is_empty() || line.starts_with(&" ".repeat(indent)),
        };
        let count = lines[at..].iter().take_while(is_inside).count();
        let inside = lines[at..at + count].iter();
        let text = joined(inside.map(|l| l.get(indent..).unwrap_or_default()));
        if !text.trim().is_empty() && !(is_column && text.starts_with("constant: ")) {
            out.push(Block {
                line: at,
                indent,
                is_column,
                text,
            });
        }
        at += count;
    }
    out
}

impl Block {
    /// The place of some characters of the formula, which are in one line.
    fn problem(&self, lines: &[&str], place: Range<usize>, message: String) -> TextProblem {
        let before: Vec<char> = self.text.chars().take(place.start).collect();
        let line = before.iter().filter(|c| **c == '\n').count();
        let start = before.iter().rev().take_while(|c| **c != '\n').count() + self.indent;
        let line = self.line + line;
        in_line(lines, line, start..start + place.len(), message)
    }
}

/// A problem at some characters of a line.
fn in_line(lines: &[&str], line: usize, place: Range<usize>, message: String) -> TextProblem {
    let text = lines.get(line).copied().unwrap_or_default();
    let units = |count: usize| text.chars().take(count).map(char::len_utf16).sum();
    TextProblem {
        line,
        start: units(place.start),
        end: units(place.end),
        message,
    }
}

fn check_formula(
    block: &Block,
    lines: &[&str],
    locale: &Locale,
    now: Timedate,
) -> Option<TextProblem> {
    let text: Vec<char> = block.text.chars().collect();
    let formula = match Formula::parse(&block.text, locale) {
        Ok(formula) => formula,
        Err(error) => {
            let place = token_at(&text, error.position);
            return Some(block.problem(lines, place, error.message));
        }
    };
    let calls = calls(&text);
    let called = |name: &str| {
        let mut calls = calls.iter();
        calls.find(|c| c.name.eq_ignore_ascii_case(name))
    };
    if block.is_column {
        if let Some(name) = ROW_FUNCTIONS.iter().find(|f| formula.calls(f)) {
            let place = called(name).map_or(0..text.len(), |c| c.place.clone());
            let message = format!("@{name} is not supported");
            return Some(block.problem(lines, one_line(&text, place), message));
        }
    }
    let compiled = match block.is_column {
        true => formula.compile_column("x", locale, now),
        false => formula.compile(locale, now),
    };
    let message = match compiled {
        Ok(_) => return None,
        Err(Error::Unsupported { detail, .. }) => detail,
        Err(error) => error.to_string(),
    };
    // Errors of the compiler have no place, but they name what is wrong.
    let call = calls.iter().find(|c| {
        let prefix = format!("@{} does not take {} arguments", c.name, c.arguments);
        message.eq_ignore_ascii_case(&prefix)
    });
    let quoted = message.split_once(']').filter(|m| m.0.starts_with('['));
    let named = quoted.map(|m| format!("{}]", m.0)).or_else(|| {
        let selects = message.starts_with("SELECT ");
        selects.then(|| "SELECT".to_owned())
    });
    let named = named.and_then(|name| {
        let name: Vec<char> = name.to_lowercase().chars().collect();
        let mut starts = 0..text.len();
        let start = starts.find(|at| {
            let here = text[*at..].iter().flat_map(|c| c.to_lowercase());
            here.take(name.len()).eq(name.iter().copied())
        })?;
        Some(start..start + name.len())
    });
    let place = call.map(|c| c.place.clone()).or(named);
    let place = one_line(&text, place.unwrap_or(0..text.len()));
    Some(block.problem(lines, place, message))
}

/// The part of a place that is in its first line.
fn one_line(text: &[char], place: Range<usize>) -> Range<usize> {
    let length = text[place.clone()].iter().take_while(|c| **c != '\n');
    place.start..place.start + length.count()
}

/// The word, text or sign at a place; at the end, the last one.
fn token_at(text: &[char], position: usize) -> Range<usize> {
    let mut start = position.min(text.len());
    if text.get(start).map_or(true, |c| c.is_whitespace()) {
        let before = text[..start].iter().rposition(|c| !c.is_whitespace());
        start = before.unwrap_or(0);
    }
    let is_word = |c: &char| c.is_alphanumeric() || "_$.".contains(*c);
    let rest = text.get(start + 1..).unwrap_or_default();
    let more = match text.get(start) {
        None => return 0..0,
        Some('"' | '{') => usize::MAX,
        Some('[') => rest.iter().position(|c| *c == ']').map_or(0, |at| at + 1),
        Some('@') => rest.iter().take_while(|c| is_word(c)).count(),
        Some(c) if is_word(c) => rest.iter().take_while(|c| is_word(c)).count(),
        Some(_) => 0,
    };
    let end = start.saturating_add(more).saturating_add(1).min(text.len());
    one_line(text, start..end)
}

/// A function in the text of a formula.
struct Call {
    name: String,
    /// With the `@`.
    place: Range<usize>,
    arguments: usize,
}

/// All functions in a formula without syntax errors.
fn calls(text: &[char]) -> Vec<Call> {
    let mut out: Vec<Call> = Vec::new();
    // Which call a parenthesis belongs to.
    let mut open: Vec<Option<usize>> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at + 1..];
        let length = |end: char| {
            rest.iter()
                .position(|c| *c == end)
                .map_or(rest.len(), |n| n + 1)
        };
        match text[at] {
            '{' => at += length('}'),
            '[' => {
                // Behind a name, it is the number of a value.
                let content = &rest[..length(']')];
                let is_index = at > 0 && (text[at - 1].is_alphanumeric() || text[at - 1] == ')');
                if !is_index && !content.contains(&'(') {
                    at += content.len();
                }
            }
            '"' => {
                at += 1;
                while at < text.len() && text[at] != '"' {
                    at += if text[at] == '\\' { 2 } else { 1 };
                }
            }
            '@' => {
                let name: String = rest
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
                    .collect();
                let end = at + 1 + name.len();
                let mut next = end;
                while text.get(next).is_some_and(|c| c.is_whitespace()) {
                    next += 1;
                }
                let has_arguments = text.get(next) == Some(&'(');
                out.push(Call {
                    name,
                    place: at..end,
                    arguments: usize::from(has_arguments),
                });
                at = end - 1;
                if has_arguments {
                    open.push(Some(out.len() - 1));
                    at = next;
                }
            }
            '(' => open.push(None),
            ')' => {
                open.pop();
            }
            ';' => {
                if let Some(Some(call)) = open.last() {
                    out[*call].arguments += 1;
                }
            }
            _ => {}
        }
        at += 1;
    }
    out
}

/// Finds the place that a message is about. Messages name a line, a field or a
/// section; else it is the first line that differs from the old text.
fn locate(lines: &[&str], old: &[&str], detail: &str) -> TextProblem {
    let (named, message) = match numbered(lines, detail).or_else(|| of_section(lines, detail)) {
        Some((line, rest)) => (Some(line), rest),
        None => (named(lines, detail), detail),
    };
    let differs = || {
        let same = lines
            .iter()
            .zip(old)
            .take_while(|(a, b)| a.trim_end() == b.trim_end());
        same.count().min(lines.len().saturating_sub(1))
    };
    let mut line = named.unwrap_or_else(differs);
    // An empty line cannot be marked.
    let is_empty = |line: &usize| lines.get(*line).map_or(true, |l| l.trim().is_empty());
    if is_empty(&line) {
        let next = (line..lines.len()).find(|l| !is_empty(l));
        let near = next.or_else(|| (0..line).rev().find(|l| !is_empty(l)));
        line = near.unwrap_or(0);
    }
    let text = lines.get(line).copied().unwrap_or_default();
    let count = |text: &str| text.chars().count();
    // The part of the line that the message names.
    let without_sections = message.replace("section '", "").replace("sections '", "");
    let parts = without_sections.split('\'').skip(1).step_by(2);
    let mut parts: Vec<String> = parts.map(str::to_owned).collect();
    let brackets = message.split_once(']').and_then(|m| m.0.rsplit_once('['));
    parts.extend(brackets.map(|m| format!("[{}]", m.1)));
    parts.extend(
        message
            .split_whitespace()
            .find(|w| w.starts_with('@'))
            .map(str::to_owned),
    );
    let is_twice = message.contains("twice");
    let found = parts
        .iter()
        .filter(|p| !p.trim().is_empty())
        .find_map(|part| {
            let at = match is_twice {
                true => text.rfind(&part[..]),
                false => text.find(&part[..]),
            };
            at.map(|at| count(&text[..at])..count(&text[..at]) + count(part))
        });
    let place = found.unwrap_or_else(|| {
        let content = text.trim();
        let start = count(text) - count(text.trim_start());
        start..start + count(content)
    });
    in_line(lines, line, place, message.to_owned())
}

/// The line of messages such as `line 5: …` and `column 2: …`.
fn numbered<'a>(lines: &[&str], detail: &'a str) -> Option<(usize, &'a str)> {
    let (place, rest) = detail.split_once(": ")?;
    if let Some(number) = place.strip_prefix("line ") {
        let line = number.parse::<usize>().ok()?.checked_sub(1)?;
        return (line < lines.len()).then_some((line, rest));
    }
    place.strip_prefix("column ")?.parse::<usize>().ok()?;
    let start = format!("{place}:");
    let line = lines.iter().position(|l| l.starts_with(&start))?;
    let function = rest.split_whitespace().find(|w| w.starts_with('@'));
    let mut below = lines[line + 1..].iter().take_while(|l| l.starts_with(' '));
    let inside = match rest.split_once(": ") {
        Some((name, _)) if ["click opens", "twistie image"].contains(&name) => {
            below.position(|l| l.trim_start().starts_with(name))
        }
        _ => function.and_then(|f| below.position(|l| l.contains(f))),
    };
    Some((inside.map_or(line, |n| line + 1 + n), rest))
}

/// The line of messages such as `button B, click (simple actions): line 2 of the section: …`.
fn of_section<'a>(lines: &[&str], detail: &'a str) -> Option<(usize, &'a str)> {
    let (at, rest) = lines.iter().enumerate().find_map(|(at, line)| {
        let rest = detail.strip_prefix(heading(line)?)?;
        Some((at, rest.strip_prefix(": line ")?))
    })?;
    let (number, rest) = rest.split_once(OF_SECTION)?;
    let line = at + number.parse::<usize>().ok()?;
    (line < lines.len()).then_some((line, rest))
}

/// The line that a message names in another way.
fn named(lines: &[&str], detail: &str) -> Option<usize> {
    let is_twice = detail.contains("twice");
    let find = |is_wanted: &dyn Fn(&str) -> bool| match is_twice {
        true => lines.iter().rposition(|l| is_wanted(l)),
        false => lines.iter().position(|l| is_wanted(l)),
    };
    // A new line is behind the one that is named.
    if let Some((_, after)) = detail.split_once("after the line '") {
        let is_it = |line: &str| !line.is_empty() && after.starts_with(&format!("{line}'"));
        let line = find(&|l| is_it(l.trim()) || is_it(read_marks(l).0.trim()));
        return line.map(|n| (n + 1).min(lines.len() - 1));
    }
    let section = |name: &str| find(&|l| heading(l) == Some(name));
    let by_heading = find(&|l| {
        heading(l).is_some_and(|h| {
            detail.starts_with(&format!("{h}: "))
                || detail.contains(&format!("section '{h}'"))
                    && !["text", "fields", "actions"].contains(&h)
                || detail.starts_with(&h.replace(" (formula)", ":"))
        })
    });
    // Such as `action "A": …` and `several actions have the title 'A'`.
    let title = detail
        .strip_prefix("action \"")
        .and_then(|d| d.split_once("\": "));
    let title = title.map(|t| t.0).or_else(|| {
        let (_, after) = detail.split_once("actions have the title '")?;
        Some(after.split_once('\'')?.0)
    });
    if let Some(title) = title.filter(|_| by_heading.is_none()) {
        let start = format!("\"{title}\"");
        let is_it = |l: &str| {
            let line = l.strip_prefix("action ").and_then(|l| l.split_once(": "));
            line.is_some_and(|l| l.1.starts_with(&start))
        };
        return find(&is_it);
    }
    let quoted = || {
        // Messages have the lines without the names of their styles.
        let is_quoted = |line: &str| !line.is_empty() && detail.contains(&format!("'{line}'"));
        find(&|l| is_quoted(l.trim()) || is_quoted(read_marks(l).0.trim()))
    };
    let bracket = |name: &str| find(&|l| l.contains(&format!("[{name}]")));
    if let Some(line) = in_text_of_table(lines, detail) {
        return Some(line);
    }
    let looks = ["embedded elements", "images", "hotspots", "sections"];
    if let Some(line) = looks
        .iter()
        .find_map(|s| look_in(lines, section(s)?, detail))
    {
        return Some(line);
    }
    let line = by_heading.or_else(quoted);
    if line.is_some() {
        return line;
    }
    let name = detail.split_once('[').and_then(|d| d.1.split_once(']'));
    if let Some(line) = name.and_then(|name| bracket(name.0)) {
        return Some(line);
    }
    if let Some((name, rest)) = table_in(detail) {
        let first = section("tables").unwrap_or(lines.len());
        let is_table = |l: &str| l.split_once(':').is_some_and(|l| l.0 == name);
        let mut list = lines.iter().enumerate().skip(first + 1);
        let table = match is_twice {
            true => list.rfind(|l| is_table(l.1)),
            false => list.find(|l| is_table(l.1)),
        };
        let table = table
            .map(|l| l.0)
            .or_else(|| bracket(&format!("table {name}")))?;
        let below = lines.iter().enumerate().skip(table + 1);
        let mut below = below.take_while(|(_, l)| l.starts_with([' ', '\t']));
        let is_key = |key: &str| {
            rest.strip_prefix(key).is_some_and(|r| r.starts_with(':'))
                || rest.contains(&format!("'{key}'"))
        };
        let line = below.find(|(_, l)| l.split_once(':').is_some_and(|l| is_key(l.0.trim())));
        return Some(line.map_or(table, |l| l.0));
    }
    let name = field_in(detail)?;
    let first = section("fields").unwrap_or(lines.len());
    let list = lines.iter().enumerate().skip(first + 1);
    let mut list = list.take_while(|(_, l)| heading(l).is_none());
    let start = format!("{name}:");
    let line = match is_twice {
        true => list.filter(|(_, l)| l.starts_with(&start)).last(),
        false => list.find(|(_, l)| l.starts_with(&start)),
    };
    let line = line.map(|l| property_in(lines, l.0, detail).unwrap_or(l.0));
    line.or_else(|| bracket(name))
}

/// The line of an image or embedded element for messages such as `view Orders: …` and `the image
/// logo.gif has no place`, or the one below it that has a key or value which the message quotes.
fn look_in(lines: &[&str], heading_at: usize, detail: &str) -> Option<usize> {
    let what = heading(lines[heading_at])?.trim_end_matches('s');
    let whole = detail;
    let about = detail.strip_prefix(&format!("the {what} "));
    let is_it = |line: &str| {
        let mut names = line.match_indices(':').map(|m| &line[..m.0]);
        let is_name = |name: &str| match about {
            Some(rest) => rest.strip_prefix(name).is_some_and(|r| r.starts_with(' ')),
            None => {
                let of_mark = ["hotspot", "section"].contains(&what);
                let detail = detail.strip_prefix(what).filter(|_| of_mark);
                let detail = detail.map(str::trim_start);
                let detail = detail.unwrap_or(whole);
                detail.starts_with(&format!("{name}: "))
            }
        };
        !line.starts_with([' ', '\t']) && names.any(is_name)
    };
    let end = (heading_at + 1..lines.len()).find(|n| heading(lines[*n]).is_some());
    let mut list = heading_at + 1..end.unwrap_or(lines.len());
    let at = match detail.contains(" twice") {
        true => list.rfind(|n| is_it(lines[*n])),
        false => list.find(|n| is_it(lines[*n])),
    }?;
    let quoted = detail.split('\'').nth(1).filter(|_| about.is_none());
    let own = |n: &usize| quoted.is_some_and(|q| lines[*n].contains(q));
    if own(&at) {
        return Some(at);
    }
    let mut below = (at + 1..lines.len()).take_while(|n| lines[*n].starts_with([' ', '\t']));
    Some(below.find(own).unwrap_or(at))
}

/// The line below a field that has a value which the message quotes.
fn property_in(lines: &[&str], field: usize, detail: &str) -> Option<usize> {
    let quoted: Vec<&str> = detail.split('\'').skip(1).step_by(2).collect();
    let below = lines.iter().enumerate().skip(field + 1);
    let mut below = below.take_while(|(_, l)| l.starts_with([' ', '\t']));
    let has_it = |line: &str| {
        let values = line.split_once(':').map_or("", |l| l.1);
        values.split(',').any(|v| quoted.contains(&v.trim()))
    };
    below.find(|(_, l)| has_it(l)).map(|l| l.0)
}

/// The line in the section `text` for messages about the rows and cells of a table.
fn in_text_of_table(lines: &[&str], detail: &str) -> Option<usize> {
    let (name, rest) = detail.strip_prefix("table ")?.split_once(": ")?;
    let begin = format!("[table {name}]");
    let start = lines.iter().position(|l| l.trim_end().ends_with(&begin))?;
    // The rows and cells with the lines that begin them.
    let mut depth = 0;
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for (at, line) in lines.iter().enumerate().skip(start) {
        if begins_table(line) {
            depth += 1;
        } else if line.trim_end() == "[end of table]" {
            depth -= 1;
            if depth == 0 {
                break;
            }
        } else if depth == 1 && cell_mark(line).is_some() {
            if line.starts_with("||") || rows.is_empty() {
                rows.push(Vec::new());
            }
            rows.last_mut()?.push(at);
        }
    }
    let number = |text: &str| text.parse::<usize>().ok()?.checked_sub(1);
    if let Some((_, place)) = rest.split_once("around cell ") {
        let (row, column) = place.split_once(' ')?.0.split_once(',')?;
        return rows.get(number(row)?)?.get(number(column)?).copied();
    }
    if let Some((row, _)) = rest
        .strip_prefix("row ")
        .and_then(|r| r.split_once(" has "))
    {
        return rows.get(number(row)?)?.first().copied();
    }
    if let Some((line, _)) = rest.split_once("' has to be in a cell") {
        let is_it = |l: &&str| line.strip_prefix('\'') == Some(l.trim_end());
        return Some(start + lines[start..].iter().position(is_it)?);
    }
    if rest.starts_with("the first cell of a row") {
        return Some(start + 1);
    }
    let of_all = rest.starts_with("a table ") || rest.starts_with("the line '[end of table]'");
    (of_all || rest.contains("cannot be removed or merged")).then_some(start)
}

/// The name in messages such as `table t1: …` and `the table t1 has …`, and what follows.
fn table_in(detail: &str) -> Option<(&str, &str)> {
    let direct = detail.strip_prefix("table ").map(|d| d.split_once(": "));
    let found = direct.unwrap_or_else(|| detail.split_once("the table ")?.1.split_once([' ', ':']));
    found.filter(|f| !f.0.is_empty())
}

/// The name in messages such as `the field A has …` and `A is a shared field`.
fn field_in(detail: &str) -> Option<&str> {
    let end = |text: &str| text.find([' ', ':', ',', '\'', ';']).unwrap_or(text.len());
    if let Some((name, _)) = detail.split_once(" is a shared field") {
        return Some(name);
    }
    if let Some((name, _)) = detail.split_once("' cannot be the name of a field") {
        return name.strip_prefix('\'');
    }
    let at = detail.find("field ")? + "field ".len();
    let name = &detail[at..];
    Some(&name[..end(name)]).filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form_lines::tests::{form, FORM};
    use crate::{create_database, NewDesign};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    /// The marked characters with `<` and `>` in their line, and the message.
    fn shown(text: &str, problems: &[TextProblem]) -> Vec<(String, String)> {
        let lines: Vec<&str> = text.lines().collect();
        let marked = problems.iter().map(|p| {
            let units: Vec<u16> = lines[p.line].encode_utf16().collect();
            let part = |range: Range<usize>| String::from_utf16(&units[range]).unwrap();
            let (start, end) = (part(0..p.start), part(p.end..units.len()));
            let marked = format!("{start}<{}>{end}", part(p.start..p.end));
            (marked, p.message.clone())
        });
        marked.collect()
    }

    fn check(raw: &[u8], id: u32, text: &str) -> Vec<(String, String)> {
        let db = Database::open(raw).unwrap();
        let problems = check_element_file(&db, id, 0, text, &Locale::us(), TIME).unwrap();
        // It never says anything else than writing the text.
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME);
        assert_eq!(problems.is_empty(), new.is_ok(), "{problems:?}\n{text}");
        shown(text, &problems)
    }

    #[test]
    fn mistakes_in_actions_have_a_place() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        let actions = "\n---- actions ----\nbar height: 5ex\naction 1: \"Save\" (icon 3)\n\
                       action 2: \"Edit\" (edit)\n\n\
                       ---- action Save, click (formula) ----\n@Command([FileSave])\n";
        let all = format!("{FORM}{actions}");
        assert_eq!(check(&raw, id, &all), []);
        for (from, to, place) in [
            ("5ex", "5", "<bar height: 5>"),
            ("icon 3", "icons 3", "action 1: \"Save\" (<icons 3>)"),
            (
                "(edit)",
                "(shared action 5)",
                "<action 2: \"Edit\" (shared action 5)>",
            ),
            ("\"Edit\"", "\"Save\"", "action 2: \"<Save>\" (edit)"),
            (
                "action Save, click",
                "action Safe, click",
                "<---- action Safe, click (formula) ---->",
            ),
            (
                "click (formula)",
                "klick (formula)",
                "<action 1: \"Save\" (icon 3)>",
            ),
            ("([FileSave])", "([FileSave]", "@Command([FileSave<]>"),
        ] {
            assert!(all.contains(from), "{from}");
            let found = check(&raw, id, &all.replacen(from, to, 1));
            assert_eq!(found.len(), 1, "{to}: {found:?}");
            assert_eq!(found[0].0, place, "{to}: {}", found[0].1);
        }
    }

    #[test]
    fn mistakes_in_forms_have_a_place() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        assert_eq!(check(&raw, id, FORM), []);
        let one = |changes: &[(&str, &str)]| {
            let mut edited = FORM.to_owned();
            for (from, to) in changes {
                assert!(edited.contains(from), "{from}");
                edited = edited.replacen(from, to, 1);
            }
            let mut found = check(&raw, id, &edited);
            assert_eq!(found.len(), 1, "{found:?}");
            found.remove(0)
        };
        let placed = |line: &str| {
            let list = format!("\n{line}\nA: text");
            one(&[("Title\n", "Title [X]\n"), ("\nA: text", &list)]).0
        };
        for (from, to, place) in [
            ("title: Form", "title: X|Y", "title: <X|Y>"),
            ("---- fields ----\n", "", "<A: text, editable>"),
            ("Title\n", "Title\n[X]\n", "<[X]>"),
            ("Title\n", "Title\n[B]\n", "B: <[B]> [C]"),
            ("Title\n", "Title\n| x\n", "<| x>"),
            ("[subform: S]\n", "", "<|| Cell [A]>"),
            ("[subform: S]", "[subform: T]", "<[subform: T]>"),
            ("Cell [A]", "Cell", "<A: text, editable>"),
            ("B: text, editable\n", "", "B: <[B]> [C]"),
            (
                "\nA: text",
                "\nX: text, editable\nA: text",
                "<X: text, editable>",
            ),
            ("\nA: text", "\nX\nA: text", "<X>"),
            ("\nA: text", "\n    choice: a\nA: text", "    <choice: a>"),
            (
                "\nA: text, editable",
                "\nA: text, computed",
                "<A: text, computed>",
            ),
            (
                "\nA: text, editable",
                "\nA: choices, editable",
                "<A: choices, editable>",
            ),
            ("\nB: text", "\n    x: y\nB: text", "    <x: y>"),
            (
                "\nA: text, editable",
                "\nA: choices, editable\n    options: several values, new values\n    \
                 shown as: check boxes\n    choice: x",
                "    options: several values, <new values>",
            ),
            ("t1: fixed", "t1: narrow", "<t1: narrow width>"),
            ("columns: 0cm", "colums: 0cm", "    <colums: 0cm>"),
            ("    columns: 0cm\n", "", "<t1: fixed width>"),
            ("t1: fixed", "t2: fixed", "<t2: fixed width>"),
            ("[table t1]", "[table t2]", "<[table t2]>"),
        ] {
            let (found, message) = one(&[(from, to)]);
            assert_eq!(found, place, "{to}: {message}");
        }
        // Computed texts and subforms.
        let code = "\n---- computed text x, value (formula) ----\n";
        let end = "    columns: 0cm\n";
        let with_code = |text: &str, formula: &str| {
            let new = format!("{end}{code}{formula}\n");
            one(&[("Title\n", text), (end, &new)]).0
        };
        assert_eq!(
            one(&[("Title\n", "Title [computed: x]\n")]).0,
            "Title <[computed: x]>"
        );
        assert_eq!(
            one(&[("Title\n", "Title [subform: X]\n")]).0,
            "Title <[subform: X]>"
        );
        // Embedded views.
        let view = FORM.replacen("Title\n", "[view: X]\n", 1);
        assert_eq!(check(&raw, id, &view), []);
        let look = |line: &str| {
            let section = format!("\n\n---- embedded elements ----\n{line}\n\n---- tables");
            one(&[("Title\n", "[view: X]\n"), ("\n\n---- tables", &section)]).0
        };
        assert_eq!(look("view X: 5 wide"), "view X: <5 wide>");
        assert_eq!(
            look("view X: 5cm wide\n    border: solid\n    on the web: Java"),
            "    on the web: <Java>"
        );
        assert_eq!(
            look("view X: 5cm wide\n    colour: red"),
            "    <colour: red>"
        );
        assert_eq!(look("view Y: 5cm wide"), "<view Y: 5cm wide>");
        assert_eq!(
            look("view X: 5cm wide\nview X: 6cm wide"),
            "<view X: 6cm wide>"
        );
        let twice = "[computed: x] [computed: x]\n";
        assert_eq!(with_code(twice, "1"), "[computed: x] <[computed: x]>");
        assert_eq!(with_code("Title\n", "1"), format!("<{}>", code.trim()));
        assert_eq!(with_code("[computed: x]\n", "1 + * 2"), "1 + <*> 2");
        let option = |line: &str| {
            let section = format!("\n\n---- form ----\ntype: document\n{line}\n\n---- text");
            one(&[("\n\n---- text", &section)]).0
        };
        assert_eq!(option("background: blu"), "background: <blu>");
        assert_eq!(option("nothing"), "<nothing>");
        assert_eq!(placed("X: colour, editable"), "<X: colour, editable>");
        assert_eq!(placed("X: text"), "<X: text>");
        assert_eq!(placed("X: text, computed"), "<X: text, computed>");
        let (_, message) = one(&[("Title\n", "Title\n[X]\n")]);
        assert!(
            message.starts_with("[X]: brackets are for fields"),
            "{message}"
        );
    }

    #[test]
    fn messages_about_tables_have_a_line() {
        let text = "---- tables ----\nt1: tabs\n    columns: 1cm\nt2: tabs\n    frame: thick\n\
                    \x20   columns: 2cm\nt2: tabs";
        let lines: Vec<&str> = text.lines().collect();
        for (detail, line) in [
            ("table t1: 'x' is not known", 1),
            ("table t2: columns: 'x' is no width", 5),
            ("the table t2 needs a line with 'columns'", 5),
            ("table t2: frame: 'thick' is not possible", 4),
            ("the table t2 is there twice", 6),
        ] {
            assert_eq!(named(&lines, detail), Some(line), "{detail}");
        }
    }

    #[test]
    fn messages_about_cells_have_a_line() {
        let text = "||\n{p1}[table a]\n||\n[table b]\n|| 1\n| 2\n|| 3\n[end of table]\n\
                    |> x\nmore\n||{c1}\n| y\n[end of table]\nend";
        let lines: Vec<&str> = text.lines().collect();
        for (detail, line) in [
            (
                "table a: the merged cells around cell 1,2 are no rectangle: '||'",
                Some(8),
            ),
            ("table a: row 2 has 3 cells, but the first row 2", Some(10)),
            ("table b: row 2 has 1 cells, but the first row 2", Some(6)),
            (
                "table a: the first cell of a row has to begin with '||'",
                Some(2),
            ),
            ("table a: the line '[end of table]' is missing", Some(1)),
            (
                "table a: 'more' has to be in a cell: '||' begins a row",
                Some(9),
            ),
            (
                "table b: cell 9,9 cannot be removed or merged with the next one",
                Some(3),
            ),
            ("table gone: cell 1,1 cannot be removed or merged", None),
        ] {
            assert_eq!(named(&lines, detail), line, "{detail}");
        }
    }

    #[test]
    fn mistakes_in_formulas_have_a_place() {
        let (raw, id) = form(b"C", &["A", "B", "C"]);
        let with = |code: &str| {
            let heading = "---- field A, default value (formula) ----";
            check(&raw, id, &format!("{FORM}\n{heading}\n{code}\n"))
        };
        for (code, place, message) in [
            ("x := 1;\n@Lef(A; 1)", "<@Lef>(A; 1)", "unknown function"),
            (
                "@Left(\"ä😀\"; [CX])",
                "@Left(\"ä😀\"; <[CX]>)",
                "unknown keyword or date",
            ),
            ("1 +", "1 <+>", "the formula is incomplete"),
            (
                "@Trim(\"a; b)\nc",
                "@Trim(<\"a; b)>",
                "the end of the text is missing",
            ),
            ("(1 2)", "(1 <2>)", ") expected"),
            (
                "@Left(@Left(A; 1); @Left(\"(;\"))",
                "@Left(@Left(A; 1); <@Left>(\"(;\"))",
                "@Left does not take 1 arguments",
            ),
            ("@Trim", "<@Trim>", "@Trim does not take 0 arguments"),
        ] {
            assert_eq!(
                with(code),
                [(place.to_owned(), message.to_owned())],
                "{code}"
            );
        }
        assert_eq!(with("@Left(A[1]; 2) + @Text(1)"), []);
        // All formulas are checked, and the rest as well.
        let more = "---- field A, default value (formula) ----\n1 +\n\n\
                    ---- field A, input validation (formula) ----\n@X\n";
        let found = check(
            &raw,
            id,
            &format!("{FORM}\n{more}").replace("Title", "Title [Y]"),
        );
        let places: Vec<&str> = found.iter().map(|f| &f.0[..]).collect();
        assert_eq!(places, ["Title <[Y]>", "1 <+>", "<@X>"]);
        // A wrong heading would make the formula above it wrong, too.
        let more = "---- field A, default value (formula) ----\n1\n\n\
                    ---- field A, input valid (formula) ----\n@Success\n";
        let found = check(&raw, id, &format!("{FORM}\n{more}"));
        assert_eq!(found[0].0, "<---- field A, input valid (formula) ---->");
        assert_eq!(found.len(), 1);
        let empty = format!("{FORM}\n---- field A, default value (formula) ----\n");
        assert!(check(&raw, id, &empty)[0]
            .0
            .starts_with("<---- field A, default"));
    }

    #[test]
    fn mistakes_in_views_and_agents_have_a_place() {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let view = "---- columns ----\nselection:\n    SELECT @All\n\
                    column 1: A \"A\" (width 9)\ncolumn 2: $1 \"B\" (width 9)\n    A + 1\n";
        let new = |kind, title, contents: &'static str| NewDesign {
            kind,
            title,
            contents: contents.as_bytes(),
        };
        let us = Locale::us();
        let elements = [
            new(NewKind::View, "All", view),
            new(NewKind::FormulaAgent, "Run", "SELECT @All"),
            new(NewKind::LotusScriptLibrary, "Lib", "Sub A\nEnd Sub"),
        ];
        let (raw, ids) = create_design(&db, &elements, &us, TIME).unwrap();
        let note_db = Database::open(&raw).unwrap();
        let note = find_note(&note_db, ids[0], "").unwrap();
        let source = note_db.design_source(&note).unwrap();
        let text = source.text(note_db.view_design(&note).unwrap().as_ref());
        assert_eq!(check(&raw, ids[0], &text), []);
        let one = |from: &str, to: &str| {
            assert!(text.contains(from), "{from} in {text}");
            let mut found = check(&raw, ids[0], &text.replacen(from, to, 1));
            assert_eq!(found.len(), 1, "{found:?}");
            found.remove(0).0
        };
        assert_eq!(one("SELECT @All", "SELECT @Al"), "    SELECT <@Al>");
        assert_eq!(one("    A + 1", "    A +\n      @Y"), "      <@Y>");
        assert_eq!(one("A + 1", "SELECT A"), "    <SELECT> A");
        assert_eq!(
            one("A + 1", "\"1\" + @DocNumber"),
            "    \"1\" + <@DocNumber>"
        );
        let wide = "column 2: $1 \"B\" (width 9";
        assert_eq!(
            one(wide, &format!("{wide}, red")),
            format!("{wide}, <red>)")
        );
        assert!(one(wide, "column 2: $1 \"B\" (width x").starts_with("<column 2"));
        // Lines and formulas about images, names and other views.
        let a = "column 1: A \"A\" (width 9)\n";
        for (lines, wrong) in [
            ("  names: a person\n", "  names: <a person>"),
            ("  twistie image: a.gif\n", "  twistie image: <a.gif>"),
            ("  twistie image:\n    \"a\" + @Al\n", "    \"a\" + <@Al>"),
            ("  click opens: Other\n", "  click opens: <Other>"),
        ] {
            assert_eq!(one(a, &format!("{a}{lines}")), wrong);
        }
        let white = "background: white\n";
        for (lines, wrong) in [
            ("background image: a.gif\n", "background image: <a.gif>"),
            ("background image:\n    @Al\n", "    <@Al>"),
            ("open in frame: Main\n", "<open in frame: Main>"),
        ] {
            assert_eq!(one(white, &format!("{white}{lines}")), wrong);
        }
        let first = "---- columns ----";
        let calendar = format!("---- calendar ----\ntoday: bright\n\n{first}");
        assert_eq!(one(first, &calendar), "today: <bright>");
        // Without the spaces, it is no formula of the column.
        let column = "<column 2: $1 \"B\" (width 9)>";
        assert_eq!(one("    A + 1", "A + 1"), column);

        assert_eq!(
            check(&raw, ids[1], "SELECT @All; @Al"),
            [(
                "SELECT @All; <@Al>".to_owned(),
                "unknown function".to_owned(),
            )]
        );
        assert_eq!(check(&raw, ids[2], "Sub B\nEnd Sub"), []);
        let missing = check_element_file(&db, 1, 0, "", &us, TIME);
        assert!(missing.is_err());

        let made = |kind, contents: &'static str| {
            let found = check_new_element(&db, &new(kind, "New", contents), &us, TIME).unwrap();
            shown(contents, &found)
                .into_iter()
                .map(|f| f.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(made(NewKind::View, view), [""; 0]);
        assert_eq!(made(NewKind::FormulaAgent, "@All +"), ["@All <+>"]);
        let wrong = "---- columns ----\ncolumn 1: A (width 9, x)\n";
        assert_eq!(made(NewKind::Folder, wrong), ["column 1: A (width 9, <x>)"]);
    }

    #[test]
    fn mistakes_in_framesets_and_outlines_have_a_place() {
        let frames = "title: F\n\n---- frames ----\ncolumns 200px *\n    frame A, view \"V\"\n    \
                      frame B, page from a formula\n\n---- frame B, name of the element (formula) \
                      ----\n\"P\"\n";
        let entries = "title: O\n\n---- entries ----\nentry 1 \"A\", action\n    entry 2 \"B\", \
                       no contents\n\n---- entry 1 A, click (formula) ----\n@Return(1)\n";
        let us = Locale::us();
        let empty = crate::create_database("Test", TIME).unwrap();
        let db = Database::open(&empty).unwrap();
        for (kind, text, cases) in [
            (
                NewKind::Frameset,
                frames,
                [
                    (
                        "frame A, view",
                        "frame A, wide, view",
                        "    frame A, <wide>, view \"V\"",
                    ),
                    ("200px *", "200px", "    <frame B, page from a formula>"),
                    ("\"P\"", "\"P\" +", "\"P\" <+>"),
                    (
                        "---- frame B,",
                        "---- frame C,",
                        "<---- frame C, name of the element (formula) ---->",
                    ),
                ],
            ),
            (
                NewKind::Outline,
                entries,
                [
                    ("no contents", "nothing", "    entry 2 \"B\", <nothing>"),
                    (
                        "    entry 2",
                        "        entry 2",
                        "        <entry 2 \"B\", no contents>",
                    ),
                    ("@Return(1)", "@Return(1", "@Return(<1>"),
                    (
                        "---- entry 1 A,",
                        "---- entry 7 C,",
                        "<---- entry 7 C, click (formula) ---->",
                    ),
                ],
            ),
        ] {
            fn new(kind: NewKind, text: &str) -> NewDesign<'_> {
                NewDesign {
                    kind,
                    title: "T",
                    contents: text.as_bytes(),
                }
            }
            let (raw, ids) = create_design(&db, &[new(kind, text)], &us, TIME).unwrap();
            let changed = Database::open(&raw).unwrap();
            assert!(check_element_file(&changed, ids[0], 0, text, &us, TIME)
                .unwrap()
                .is_empty());
            for (from, to, expected) in cases {
                let wrong = text.replacen(from, to, 1);
                let found = check_element_file(&changed, ids[0], 0, &wrong, &us, TIME).unwrap();
                assert_eq!(found.len(), 1, "{found:?}");
                assert_eq!(shown(&wrong, &found)[0].0, expected);
                let found = check_new_element(&db, &new(kind, &wrong), &us, TIME).unwrap();
                assert_eq!(shown(&wrong, &found)[0].0, expected);
            }
        }
    }
}

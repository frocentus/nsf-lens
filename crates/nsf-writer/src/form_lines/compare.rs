//! Find out what was edited in the text of a form.

use std::borrow::Cow;
use std::collections::BTreeMap;

use nsf_core::{
    cell_mark, ButtonLook, DesignKind, DesignSource, EmbeddedKind, EmbeddedLook, HotspotLook,
    ImageLook, RuleLook, SectionLook, TextPartKind, RULE_TEXT, TABLE_END,
};

use super::grid::{grids, is_structure, Grid};
use super::hotspots;
use super::pieces;
use super::sections as marks;
use super::tables::begun;
use super::*;
use crate::codes::same_text;
use crate::events::{event_of_new, is_button_event};
use crate::simple_actions;

const TEXT_HEADING: &str = "---- text ----";
const FIELDS_HEADING: &str = "---- fields ----";
const BUTTONS_HEADING: &str = "---- buttons ----";
const IMAGES_HEADING: &str = "---- images ----";
const EMBEDDED_HEADING: &str = "---- embedded elements ----";
const HOTSPOTS_HEADING: &str = "---- hotspots ----";
const SECTIONS_HEADING: &str = "---- sections ----";
/// What errors call the pieces with properties.
const IMAGE: &str = "image";
const EMBEDDED: &str = "embedded element";
const HOTSPOT: &str = "hotspot";
const HOTSPOT_END: &str = "end of a hotspot";
const SECTION: &str = "section";
const SECTION_END: &str = "end of a section";
/// Those whose changes are found by comparing their lines.
const WITH_LINES: [&str; 6] = [IMAGE, EMBEDDED, HOTSPOT, HOTSPOT_END, SECTION, SECTION_END];
const HTML_ID: &str = "HTML id";
/// Designer does not allow longer names.
const MAX_NAME: usize = 32;
/// More lines than this are not compared with each other.
const MAX_COMPARED: usize = 4_000_000;

/// The line with the name of an embedded element, if it is not the one in the text.
const ELEMENT: &str = "element";

/// The event of a button with a formula.
const CLICK: &str = "click";

type Outcome<T> = std::result::Result<T, String>;

/// What codes and lines in the lists are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Field,
    Button,
    /// A computed text, a subform, an image or something else with its kind and name in
    /// brackets.
    Piece,
}

impl Owner {
    fn what(self) -> &'static str {
        match self {
            Owner::Field => "field",
            Owner::Button => "button",
            Owner::Piece => "piece",
        }
    }
}

/// A section with a code of a field or button that the element does not have.
#[derive(Debug, Clone)]
pub(crate) struct NewSection {
    of: Owner,
    name: String,
    event: String,
    language: CodeLanguage,
    heading: String,
    text: String,
}

impl NewSection {
    /// The section as it was in the text.
    pub(crate) fn lines(&self) -> String {
        format!("\n---- {} ----\n{}\n", self.heading, self.text)
    }
}

/// The sections of a text with codes of fields and buttons that are new, and the text without
/// them.
pub(crate) fn take_new_sections(
    source: &DesignSource,
    text: &str,
) -> Outcome<(String, Vec<NewSection>)> {
    match has_parts(source) {
        true => take_sections(source, text, &|_| true),
        false => Ok((text.to_owned(), Vec::new())),
    }
}

/// Whether the list of fields has a line for this one. The same words can be in the text of the
/// form, as in `Name: [Name]`.
pub(crate) fn has_field_line(text: &str, name: &str) -> bool {
    let lines = text.lines().skip_while(|l| l.trim_end() != FIELDS_HEADING);
    let mut lines = lines.skip(1).take_while(|l| !l.starts_with("---- "));
    lines.any(|l| l.strip_prefix(name).is_some_and(|r| r.starts_with(": ")))
}

/// The scripts of fields that the form does not have, if one with scripts is gone: it can have
/// got another name.
pub(crate) fn take_scripts_of_new_fields(
    source: &DesignSource,
    text: &str,
) -> Outcome<(String, Vec<NewSection>)> {
    let has_fields = matches!(source.kind, DesignKind::Form | DesignKind::Subform);
    let has_line = |name: &str| has_field_line(text, name);
    let scripts = source.codes.iter();
    let mut scripts = scripts.filter(|c| c.language != CodeLanguage::Formula);
    if !has_fields || !scripts.any(|c| field_of(c).is_some_and(|name| !has_line(name))) {
        return Ok((text.to_owned(), Vec::new()));
    }
    take_sections(source, text, &|section| {
        section.of == Owner::Field
            && section.language != CodeLanguage::Formula
            && !source.fields.iter().any(|f| f.name == section.name)
            && has_line(&section.name)
    })
}

fn take_sections(
    source: &DesignSource,
    text: &str,
    is_wanted: &dyn Fn(&NewSection) -> bool,
) -> Outcome<(String, Vec<NewSection>)> {
    let mut found: Vec<NewSection> = Vec::new();
    let present: Vec<String> = source.codes.iter().map(|c| c.heading()).collect();
    let mut rest = String::new();
    let mut is_new = false;
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("---- ");
        let heading = heading.and_then(|h| h.strip_suffix(" ----"));
        if let Some(heading) = heading {
            let section = new_section(source, heading);
            let section = section.filter(|_| !present.iter().any(|p| p == heading));
            let section = section.filter(is_wanted);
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
    has_parts(source)
        && (new_section(source, heading).is_some()
            || source.kind != DesignKind::SharedField
                && [
                    BUTTONS_HEADING,
                    IMAGES_HEADING,
                    EMBEDDED_HEADING,
                    HOTSPOTS_HEADING,
                    SECTIONS_HEADING,
                ]
                .contains(&&format!("---- {heading} ----")[..]))
}

/// Whether the text of the element has fields or buttons that can be changed.
fn has_parts(source: &DesignSource) -> bool {
    use DesignKind::{Form, Help, Page, SharedField, Subform};
    matches!(source.kind, Form | Subform | Page | Help | SharedField)
}

fn new_section(source: &DesignSource, heading: &str) -> Option<NewSection> {
    if source.kind == DesignKind::SharedField && !heading.starts_with("field ") {
        return None;
    }
    if let Some((name, event, language)) = hotspots::section(heading) {
        return Some(NewSection {
            of: Owner::Piece,
            name,
            event: event.to_owned(),
            language,
            heading: heading.to_owned(),
            text: String::new(),
        });
    }
    let of_piece = heading.strip_suffix(" (formula)");
    let of_piece = of_piece.and_then(|h| h.rsplit_once(", "));
    let of_piece =
        of_piece.and_then(|(place, event)| Some((pieces::piece_of_section(place, event)?, event)));
    if let Some((name, event)) = of_piece {
        let is_present = source.codes.iter().any(|c| c.heading() == heading);
        return (!is_present).then(|| NewSection {
            of: Owner::Piece,
            name,
            event: event.to_owned(),
            language: CodeLanguage::Formula,
            heading: heading.to_owned(),
            text: String::new(),
        });
    }
    let of_field = heading.strip_prefix("field ");
    let place = of_field.or_else(|| heading.strip_prefix("button "))?;
    let is_button = of_field.is_none();
    let languages = [
        (" (formula)", CodeLanguage::Formula),
        (" (JavaScript)", CodeLanguage::JavaScript),
        (" (LotusScript)", CodeLanguage::LotusScript),
        (simple_actions::ENDING, CodeLanguage::SimpleAction),
    ];
    let found = languages.into_iter();
    let mut found = found.filter_map(|(end, language)| Some((place.strip_suffix(end)?, language)));
    let (place, language) = found.next()?;
    // The LotusScript of a button has no event, and its name can have a comma.
    let is_script = is_button && language == CodeLanguage::LotusScript;
    let parts = place.rsplit_once(", ").filter(|_| !is_script);
    let (name, event) = parts.unwrap_or((place, ""));
    // Other lines like this can be part of a script.
    let is_present = match is_button {
        true => source.buttons.iter().any(|b| b.name == name),
        false => source.fields.iter().any(|f| f.name == name),
    };
    let is_possible = match language {
        CodeLanguage::Formula if !is_button => known(&FORMULAS, event).is_some(),
        CodeLanguage::Formula | CodeLanguage::SimpleAction => is_button && event == CLICK,
        _ => false,
    };
    let is_event = is_button && language == CodeLanguage::JavaScript && is_button_event(event);
    if is_present && !is_possible && !is_event {
        return None;
    }
    Some(NewSection {
        of: match is_button {
            true => Owner::Button,
            false => Owner::Field,
        },
        name: name.to_owned(),
        event: event.to_owned(),
        language,
        heading: heading.to_owned(),
        text: String::new(),
    })
}

/// The head of a text, its lines of text and those of the fields and buttons.
struct Sections<'a> {
    head: String,
    text: Option<Vec<&'a str>>,
    fields: Option<Vec<&'a str>>,
    buttons: Vec<&'a str>,
    images: Vec<&'a str>,
    embedded: Vec<&'a str>,
    hotspots: Vec<&'a str>,
    sections: Vec<&'a str>,
}

fn sections(text: &str) -> Sections<'_> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let text = lines.iter().position(|l| *l == TEXT_HEADING);
    let fields = lines.iter().rposition(|l| *l == FIELDS_HEADING);
    let fields = fields.filter(|f| text.map_or(true, |t| t < *f));
    let buttons = lines.iter().rposition(|l| *l == BUTTONS_HEADING);
    let buttons = buttons.filter(|b| text.max(fields).map_or(true, |t| t < *b));
    let images = lines.iter().rposition(|l| *l == IMAGES_HEADING);
    let images = images.filter(|i| text.max(fields).max(buttons).map_or(true, |t| t < *i));
    let before = text.max(fields).max(buttons).max(images);
    let embedded = lines.iter().rposition(|l| *l == EMBEDDED_HEADING);
    let embedded = embedded.filter(|e| before.map_or(true, |t| t < *e));
    let before = before.max(embedded);
    let hotspots = lines.iter().rposition(|l| *l == HOTSPOTS_HEADING);
    let hotspots = hotspots.filter(|h| before.map_or(true, |t| t < *h));
    let before = before.max(hotspots);
    let sections = lines.iter().rposition(|l| *l == SECTIONS_HEADING);
    let sections = sections.filter(|s| before.map_or(true, |t| t < *s));
    let after_hotspots = sections.unwrap_or(lines.len());
    let after_embedded = hotspots.unwrap_or(after_hotspots);
    let after_images = embedded.unwrap_or(after_embedded);
    let last = images.unwrap_or(after_images);
    let end = buttons.unwrap_or(last);
    let head = text.or(fields).unwrap_or(end);
    Sections {
        head: lines[..head].join("\n"),
        text: text.map(|t| lines[t + 1..fields.unwrap_or(end)].to_vec()),
        fields: fields.map(|f| lines[f + 1..end].to_vec()),
        buttons: buttons.map_or(Vec::new(), |b| lines[b + 1..last].to_vec()),
        images: images.map_or(Vec::new(), |i| lines[i + 1..after_images].to_vec()),
        embedded: embedded.map_or(Vec::new(), |e| lines[e + 1..after_embedded].to_vec()),
        hotspots: hotspots.map_or(Vec::new(), |h| lines[h + 1..after_hotspots].to_vec()),
        sections: sections.map_or(Vec::new(), |s| lines[s + 1..].to_vec()),
    }
}

/// A field in the list of fields, such as `Total: number, computed`, with the
/// lines below it, or a button in the list of buttons.
#[derive(Debug, Clone, PartialEq)]
struct Entry<'a> {
    of: Owner,
    name: &'a str,
    kind: &'a str,
    details: Vec<&'a str>,
}

impl Entry<'_> {
    fn what(&self) -> &'static str {
        match self.of {
            Owner::Piece if pieces::image_of(self.name).is_some() => IMAGE,
            Owner::Piece if pieces::embedded_kind(self.name).is_some() => EMBEDDED,
            Owner::Piece if hotspots::name_of(self.name).is_some() => HOTSPOT,
            Owner::Piece if pieces::ended(self.name).is_some() => HOTSPOT_END,
            Owner::Piece if marks::name_of(self.name).is_some() => SECTION,
            Owner::Piece if marks::ended(self.name).is_some() => SECTION_END,
            of => of.what(),
        }
    }

    /// The name that the lists have.
    fn listed_name(&self) -> Cow<'_, str> {
        match self.what() {
            IMAGE => pieces::image_of(self.name).unwrap_or(self.name).into(),
            // Such as `view Orders`.
            EMBEDDED => self.name.replacen(": ", " ", 1).into(),
            HOTSPOT => hotspots::name_of(self.name).unwrap_or(self.name).into(),
            SECTION => marks::name_of(self.name).unwrap_or(self.name).into(),
            _ => self.name.into(),
        }
    }

    /// The label of a button is its name if no line tells something else.
    fn label(&self) -> &str {
        let details = self.details.iter().filter_map(|d| d.split_once(':'));
        let mut labels = details.filter(|d| d.0.trim_end() == "label");
        labels.next().map_or(self.name, |d| d.1.trim())
    }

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
            if key == "choice" && self.of == Owner::Field || key == "text" && self.what() == HOTSPOT
            {
                continue;
            }
            let known: Vec<&str> = match self.of {
                Owner::Button => ButtonLook::keys().collect(),
                Owner::Piece if self.what() == HOTSPOT => HotspotLook::keys().to_vec(),
                Owner::Piece if self.what() == SECTION => SectionLook::keys(),
                Owner::Piece => match pieces::embedded_kind(self.name) {
                    Some(kind) => kind.keys(),
                    None => ImageLook::keys().collect(),
                },
                Owner::Field => (["description", "choice"].into_iter())
                    .chain(FieldLook::keys())
                    .collect(),
            };
            if !known.contains(&key) {
                return Err(format!(
                    "'{detail}' cannot be added to the {} {}: possible are lines with {}",
                    self.what(),
                    self.listed_name(),
                    known.join(", ")
                ));
            }
            if found.contains(&key) {
                return Err(match key {
                    "description" => format!("the field {} has two descriptions", self.name),
                    key => {
                        let what = self.what();
                        format!(
                            "the {what} {} has two lines with '{key}'",
                            self.listed_name()
                        )
                    }
                });
            }
            found.push(key);
        }
        Ok(())
    }
}

/// `what` is one of the entries.
fn entries<'a>(lines: &[&'a str], of: Owner, what: &str) -> Outcome<Vec<Entry<'a>>> {
    let is_button = of == Owner::Button;
    let mut out: Vec<Entry<'a>> = Vec::new();
    for line in lines.iter().filter(|l| !l.is_empty()) {
        if line.starts_with([' ', '\t']) {
            let last = out.last_mut();
            let last = last.ok_or_else(|| format!("'{}' belongs to no {what}", line.trim()))?;
            last.details.push(line.trim());
            continue;
        }
        if [HOTSPOT, SECTION].contains(&what) {
            let parts = line.split_once(':').filter(|p| !p.1.trim().is_empty());
            let (name, kind) = parts.ok_or_else(|| {
                let example = match what {
                    HOTSPOT => "h1: link to URL \"https://…\"",
                    _ => "s1: collapsed",
                };
                format!("'{line}' is no {what}; a line such as '{example}' is expected")
            })?;
            out.push(Entry {
                of,
                name,
                kind: kind.trim(),
                details: Vec::new(),
            });
            continue;
        }
        let (name, kind) = match of != Owner::Field {
            // Only the name can have a colon.
            true => (line.strip_suffix(':').map(|name| (name, "")))
                .or_else(|| line.rsplit_once(": "))
                .ok_or_else(|| match is_button {
                    true => format!(
                        "'{line}' is no button; a line such as 'Send: 3cm wide' is expected"
                    ),
                    false if what == EMBEDDED => format!(
                        "'{line}' is no embedded element; a line such as 'view Orders: 100% wide, \
                         5cm high' is expected"
                    ),
                    false => format!(
                        "'{line}' is no image; a line such as 'logo.gif: 5cm wide, 2cm high' is \
                         expected"
                    ),
                })?,
            false => line.split_once(": ").ok_or_else(|| {
                format!(
                    "'{line}' is no field; a line such as 'Total: number, editable' is expected"
                )
            })?,
        };
        out.push(Entry {
            of,
            name,
            kind: kind.trim(),
            details: Vec::new(),
        });
    }
    Ok(out)
}

/// The computed texts, subforms and so on in the lines of a text. Those that are only a text
/// of the form are none.
fn piece_entries<'a>(
    source: &DesignSource,
    lines: impl Iterator<Item = &'a str>,
) -> Vec<Entry<'a>> {
    let pieces = lines.flat_map(pieces::pieces_in);
    let pieces = pieces.filter(|name| {
        let own = format!("[{name}]");
        !source.text.contains(&own) || owned_pieces(source).any(|p| p == own)
    });
    let entry = |name| Entry {
        of: Owner::Piece,
        name,
        kind: "",
        details: Vec::new(),
    };
    pieces.map(entry).collect()
}

/// Give the images or embedded elements in the text the properties of their section. `known`
/// are the lines that can stay there without them.
fn add_looks<'a>(
    pieces: &mut [Entry<'a>],
    what: &str,
    looks: Vec<Entry<'a>>,
    known: &[Entry<'_>],
) -> Outcome<()> {
    for (i, image) in looks.iter().enumerate() {
        let name = image.name;
        if looks[..i].iter().any(|other| other.name == name) {
            return Err(format!(
                "the {what} {name} is there twice in the section '{what}s'"
            ));
        }
        let mut found = pieces.iter_mut();
        match found.find(|p| p.what() == what && p.listed_name() == name) {
            Some(piece) => {
                piece.kind = image.kind;
                piece.details.clone_from(&image.details);
            }
            None if known.contains(image) => {}
            None if what == SECTION => {
                return Err(format!(
                    "the section {name} has no place: put lines with [section {name}] and [end of \
                     section {name}] around some lines in the section 'text', or remove it from \
                     the section 'sections'"
                ));
            }
            None if what == HOTSPOT => {
                return Err(format!(
                    "the hotspot {name} has no place: put [hotspot {name}] and [end of {name}] \
                     around a text in the section 'text', or remove it from the section 'hotspots'"
                ));
            }
            None => {
                let piece = match what {
                    IMAGE => format!("image: {name}"),
                    // As the kinds have at most two words, the name comes after them.
                    _ => match name.strip_prefix("computed ") {
                        Some(rest) => format!("computed {}", rest.replacen(' ', ": ", 1)),
                        None => name.replacen(' ', ": ", 1),
                    },
                };
                return Err(format!(
                    "the {what} {name} has no place: add a line with [{piece}] in the section \
                     'text', or remove it from the section '{what}s'"
                ));
            }
        }
    }
    Ok(())
}

/// The pieces of the form with their brackets.
fn owned_pieces(source: &DesignSource) -> impl Iterator<Item = &str> {
    let lines: Vec<&str> = source.text.lines().collect();
    let parts = source.parts.iter();
    let parts = parts.filter(|p| p.kind == TextPartKind::Piece);
    parts.filter_map(move |p| lines.get(p.line)?.get(p.start..p.start + p.len))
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
///
/// Lines that begin a cell or begin or end a table are never brought together with others.
fn align(
    old: &[&str],
    new: &[&str],
    is_fixed: &[bool],
    is_table: &dyn Fn(usize) -> bool,
) -> Outcome<Vec<Step>> {
    let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let same_end = old[first..].iter().rev().zip(new[first..].iter().rev());
    let end = same_end.take_while(|(a, b)| a == b).count();
    let (rows, columns) = (old.len() - first - end, new.len() - first - end);
    if rows.saturating_mul(columns) > MAX_COMPARED {
        return Err("too many lines were changed at once".into());
    }
    const NEVER: u64 = 5_000_000;
    // It is better to move the mark of a section than the lines around it.
    let one_side = |line: &str| match marks::mark_of_line(line) {
        Some(_) => 10,
        None if line.is_empty() => 1,
        None => 1000,
    };
    let remove = |i: usize| match is_fixed[first + i] {
        true => 1_000_000,
        false => one_side(old[first + i]),
    };
    let add = |j: usize| match is_table(first + j) || kind(new[first + j]).is_empty() {
        true => one_side(new[first + j]),
        false => NEVER,
    };
    let edit = |i: usize, j: usize| {
        let (a, b) = (old[first + i], new[first + j]);
        match (a == b, a.is_empty() || b.is_empty()) {
            _ if is_table(first + j) => NEVER,
            (true, _) => 0,
            (_, true) => 3_000_000,
            _ if kind(a) != kind(b) => NEVER,
            _ if marks::mark_of_line(a).map(|m| m.1) != marks::mark_of_line(b).map(|m| m.1) => {
                NEVER
            }
            _ => 1900 - (900.0 * similarity(a, b)) as u64,
        }
    };
    let width = columns + 1;
    let mut costs = vec![0u64; (rows + 1) * width];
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

/// The mark of the cell that a line begins, or whether it begins or ends a table.
fn kind(line: &str) -> &str {
    match cell_mark(line) {
        Some(length) => &line[..length],
        None if begun(line).is_some() => "begin",
        None if is_structure(line) => "end",
        None => "",
    }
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

/// The lines of a new table.
struct Block<'a> {
    lines: Vec<&'a str>,
    /// The table, and those in it.
    grids: Vec<Grid>,
}

impl Block<'_> {
    fn table(&self, number: usize, is_field: &dyn Fn(&str) -> bool) -> Outcome<NewTable> {
        let grid = &self.grids[number];
        // The merged cells have to be rectangles.
        grid.merged()?;
        let mut rows = Vec::new();
        for row in &grid.rows {
            let mut cells = Vec::new();
            for cell in row {
                let line = self.lines[cell.lines.start];
                let text = &line[cell_mark(line).unwrap_or(0)..];
                let text = text.strip_prefix(' ').unwrap_or(text);
                let mut lines = vec![read_line(text, &[], "", is_field)?];
                let mut at = cell.lines.start + 1;
                while at < cell.lines.end {
                    if let Some(inner) = self.grids.iter().position(|g| g.lines.start == at) {
                        lines.push(vec![LinePart::Table(self.table(inner, is_field)?)]);
                        at = self.grids[inner].lines.end;
                        continue;
                    }
                    if !self.lines[at].is_empty() {
                        lines.push(read_line(self.lines[at], &[], "", is_field)?);
                    }
                    at += 1;
                }
                cells.push(NewCell {
                    covered: cell.covered,
                    lines,
                });
            }
            rows.push(cells);
        }
        Ok(NewTable { rows })
    }
}

/// The lines of a text in which each new table is only one, and these tables by the numbers
/// of their lines.
fn with_blocks<'a>(
    source: &DesignSource,
    lines: Vec<&'a str>,
) -> Outcome<(Vec<&'a str>, BTreeMap<usize, Block<'a>>)> {
    let is_new = |line: &str| {
        begun(line).is_some_and(|name| {
            let is_text = source.tables.is_empty() && source.text.contains(line);
            !is_text && !source.tables.iter().any(|t| t.name == line[name.clone()])
        })
    };
    let mut blocks = BTreeMap::new();
    if !lines.iter().any(|l| is_new(l)) {
        return Ok((lines, blocks));
    }
    let all = grids(&lines, 0..lines.len())?;
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let grid = all.iter().find(|g| g.lines.start == at);
        if let Some(grid) = grid.filter(|_| is_new(lines[at])) {
            let own = lines[grid.lines.clone()].to_vec();
            let grids = grids(&own, 0..own.len())?;
            blocks.insert(out.len(), Block { lines: own, grids });
            out.push(lines[at]);
            at = grid.lines.end;
            continue;
        }
        out.push(lines[at]);
        at += 1;
    }
    Ok((out, blocks))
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
            let mut len = other.len();
            if rest.len() == line.len() && cell_mark(line) == Some(len) {
                // The blank behind the mark of a cell is not in its text.
                len += usize::from(rest[len..].starts_with(' '));
            }
            part = Some((LinePart::Other(found), len));
            found += 1;
        } else if c == '[' {
            // Another bracket inside is the one of the name, as in `[at [A]]`.
            let name = rest[1..].split_once(']').map(|(name, _)| name);
            let name = name.filter(|n| !n.contains('['));
            let is_rule = |n: &str| {
                let rest = n.strip_prefix(RULE_TEXT);
                rest.is_some_and(|r| r.is_empty() || r.starts_with(':'))
            };
            let is_text = |n: &str| old_text.contains(&rest[..n.len() + 2]);
            if let Some(name) = name.filter(|n| is_rule(n) && !is_text(n)) {
                let look = RuleLook::parse(name).map_err(|e| format!("[{name}]: {e}"))?;
                part = Some((LinePart::Rule(look.to_string()), name.len() + 2));
            } else if let Some(name) = name.filter(|n| is_field(n)) {
                part = Some((LinePart::Present(name.to_owned()), name.len() + 2));
            } else if let Some(name) = name.filter(|n| !is_text(n) && !n.is_empty()) {
                // Something else that has a colon was changed.
                if let Some(other) = other_left(others, found).filter(|_| name.contains(": ")) {
                    return Err(other);
                }
                return Err(format!(
                    "[{name}]: brackets are for fields and buttons, but neither the section \
                     'fields' has a line '{name}: text, editable' or similar, nor the section \
                     'buttons' a line '{name}:'"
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

/// The field, button or piece that a code belongs to.
fn owner(source: &DesignSource, code: &DesignCode) -> Option<(Owner, String)> {
    let button = code.place.strip_prefix("button ");
    let button = button.filter(|name| source.buttons.iter().any(|b| b.name == *name));
    let field = field_of(code).map(|name| (Owner::Field, name.to_owned()));
    let button = button.map(|name| (Owner::Button, name.to_owned()));
    let piece = || Some((Owner::Piece, pieces::piece_of(&code.place)?));
    field.or(button).or_else(piece)
}

/// Compares the texts of a form without its formulas and scripts, and finds what
/// was changed. `missing` are the numbers of the codes without a section, and
/// `changed` those with another text.
///
/// Also returns new texts for the codes of fields with a new name, and the scripts of fields
/// that are really new.
#[allow(clippy::type_complexity)]
pub(crate) fn compare(
    source: &DesignSource,
    old: &str,
    new: &str,
    mut added_codes: Vec<NewSection>,
    missing: &[usize],
    changed: &[usize],
) -> Outcome<(FormChanges, Vec<(usize, String)>, Vec<NewSection>)> {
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
    for section in &added_codes {
        simple_actions::check(&section.heading, section.language, &section.text)?;
    }
    if same_text(old, new) && added_codes.is_empty() && missing.is_empty() {
        return Ok(Default::default());
    }
    use DesignKind::{Form, SharedField, Subform};
    let has_fields = matches!(source.kind, Form | Subform | SharedField);
    let (old, new) = (sections(old), sections(new));
    let is_page = match source.kind {
        DesignKind::Page => Some("a page"),
        DesignKind::Help => Some("a help document"),
        _ => None,
    };
    if !has_fields && is_page.is_none() || !same_text(&old.head, &new.head) {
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
    let (mut old_fields, mut new_fields) = (
        entries(&old_fields, Owner::Field, "field")?,
        entries(&new_fields, Owner::Field, "field")?,
    );
    if !has_fields && !new_fields.is_empty() {
        return Err(format!("{} cannot have fields", is_page.unwrap_or("this")));
    }
    if source.kind == SharedField {
        check_single(&old.text, &new.text, &old_fields, &new_fields)?;
        let lists = [
            &new.buttons,
            &new.images,
            &new.embedded,
            &new.hotspots,
            &new.sections,
        ];
        if lists.iter().any(|l| !l.is_empty()) {
            return Err(
                "a shared field cannot have buttons, images, embedded elements, hotspots or \
                 sections"
                    .into(),
            );
        }
    }
    // The buttons are placed in the same way.
    old_fields.extend(entries(&old.buttons, Owner::Button, "button")?);
    new_fields.extend(entries(&new.buttons, Owner::Button, "button")?);
    let (old_text, new_text) = (old.text.unwrap_or_default(), new.text.unwrap_or_default());
    let mut old_pieces = piece_entries(source, old_text.iter().copied());
    let mut new_pieces = piece_entries(source, new_text.iter().copied());
    for (what, old, new) in [
        (IMAGE, &old.images, &new.images),
        (EMBEDDED, &old.embedded, &new.embedded),
        (HOTSPOT, &old.hotspots, &new.hotspots),
        (SECTION, &old.sections, &new.sections),
    ] {
        let old = entries(old, Owner::Piece, what)?;
        let new = entries(new, Owner::Piece, what)?;
        add_looks(&mut new_pieces, what, new, &old)?;
        add_looks(&mut old_pieces, what, old, &[])?;
    }
    check_marks(&old_text, &old_pieces, &new_text, &new_pieces)?;
    old_fields.extend(old_pieces);
    new_fields.extend(new_pieces);
    let count = |list: &[Entry], name: &str| list.iter().filter(|f| f.name == name).count();
    let mut kept = Vec::new();
    let mut added = Vec::new();
    let mut taken = vec![false; old_fields.len()];
    for field in &new_fields {
        let is_same = |old: &Entry| old.name == field.name && old.of == field.of;
        let at = (0..old_fields.len()).find(|i| !taken[*i] && is_same(&old_fields[*i]));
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
        let is_same = |other: &&Entry| match (other.of, field.of) {
            (Owner::Field, Owner::Field) => same_field(other.name, field.name),
            _ => other.name == field.name,
        };
        let mut names = new_fields.iter().filter(is_same);
        let first = names.next().is_some_and(|f| f.of != field.of);
        if names.next().is_some() {
            return Err(match first {
                true => format!(
                    "{} is a field and also a button: name the button differently, and give it a \
                     line 'label: {}'",
                    field.name, field.name
                ),
                false if [IMAGE, EMBEDDED].contains(&field.what()) => format!(
                    "[{0}] is there twice: the second one is [{0} (2)], and so on",
                    field.name
                ),
                false if field.of == Owner::Piece => format!("[{}] is there twice", field.name),
                false => format!("the {} {} is there twice", field.what(), field.name),
            });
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
    let new_lines = new_text;
    let trimmed: Vec<&str> = old_lines.iter().map(|l| l.trim_end()).collect();
    let pieces: Vec<_> = (old_lines.iter().enumerate())
        .map(|(i, line)| tokens(source, i, line))
        .collect();
    let is_fixed = pieces.iter().map(|p| match p {
        Some(tokens) => tokens.iter().any(|t| t.kind == TextPartKind::Other),
        None => true,
    });
    let (new_lines, blocks) = with_blocks(source, new_lines)?;
    let is_fixed: Vec<bool> = is_fixed.collect();
    let steps = align(&trimmed, &new_lines, &is_fixed, &|j| {
        blocks.contains_key(&j)
    })?;
    let is_field = |name: &str| new_fields.iter().any(|f| f.name == name);
    let pieces_of = |i: usize| {
        let tokens = pieces[i].as_ref();
        tokens.ok_or_else(|| format!("the line '{}' cannot be changed", trimmed[i]))
    };
    let name_of_field = |t: &Token| {
        let name = t.text.strip_prefix('[')?.strip_suffix(']')?;
        let is_named =
            ![TextPartKind::Text, TextPartKind::Rule, TextPartKind::Other].contains(&t.kind);
        is_named.then(|| name.to_owned())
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
                let parts = match blocks.get(&j) {
                    Some(block) => vec![LinePart::Table(block.table(0, &is_field)?)],
                    None if is_structure(line) => {
                        return Err(format!("'{line}': this line belongs to no table"));
                    }
                    None => read_line(line, &[], "", &is_field)?,
                };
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
                let mark = |line: &str| cell_mark(line).map(|len| line[..len].to_owned());
                let (old_mark, new_mark) = (mark(trimmed[i]), mark(new_lines[j]));
                if old_mark != new_mark {
                    return Err(match old_mark {
                        Some(old) => format!(
                            "'{}': the cell has to begin with '{old}', as before",
                            new_lines[j]
                        ),
                        None => {
                            let mut others = tokens.iter();
                            let other = others.find(|t| t.kind == TextPartKind::Other);
                            other.map_or_else(
                                || format!("'{}': tables cannot get new cells here", new_lines[j]),
                                |o| format!("'{}' cannot be removed or changed here", o.text),
                            )
                        }
                    });
                }
                let is_covered = new_mark.is_some_and(|m| m.ends_with(['>', 'v']));
                if is_covered && cell_mark(trimmed[i]) == Some(trimmed[i].len()) {
                    return Err(format!(
                        "'{}': this cell belongs to a merged one, whose contents are in its last \
                         cell",
                        new_lines[j]
                    ));
                }
                let is_old_field = |name: &str| old_fields.iter().any(|f| f.name == name);
                // White space at the end does not count, and stays.
                let end = match cell_mark(trimmed[i]) == Some(trimmed[i].len()) {
                    true => "",
                    false => &old_lines[i][trimmed[i].len()..],
                };
                let line = new_lines[j].to_owned() + end;
                let parts = read_line(&line, &others, &texts, &is_field)?;
                let read = read_line(old_lines[i], &others, &texts, &is_old_field)?;
                let kinds = |parts: &[LinePart]| -> Vec<TextPartKind> {
                    let kinds = parts.iter().map(|p| match p {
                        LinePart::Text(_) => TextPartKind::Text,
                        LinePart::Other(_) => TextPartKind::Other,
                        LinePart::Rule(_) => TextPartKind::Rule,
                        _ => TextPartKind::Field,
                    });
                    kinds.collect()
                };
                let present = tokens.iter().map(|t| match t.kind {
                    TextPartKind::Button | TextPartKind::Piece => TextPartKind::Field,
                    kind => kind,
                });
                if kinds(&read) != present.collect::<Vec<_>>() {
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
        check_alone(&parts, matches!(step, Step::Keep(_)))?;
        for part in flat(parts.iter()) {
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
            let what = field.what();
            return Err(format!(
                "the {what} {name} has no place: add a line with [{name}] in the section 'text', \
                 or remove it from the section '{what}s'"
            ));
        }
        if number > expected {
            return Err(format!("[{name}] is there twice"));
        }
    }
    if let Some((name, _)) = used.iter().find(|(name, _)| !is_field(name)) {
        let old = old_fields.iter().find(|f| f.name == *name);
        let what = old.map_or("field", Entry::what);
        return Err(format!(
            "[{name}]: the section '{what}s' has no line for this {what}; remove it from the \
             section 'text' as well"
        ));
    }

    // A new name for a field is a new one at the same place that is the same else.
    // A button can change at the same time, as its name is only its label.
    let is_same = |old: &&Entry, new: &&&Entry| match old.of {
        Owner::Field => old.kind == new.kind && old.details == new.details,
        Owner::Button => true,
        Owner::Piece if old.what() == HOTSPOT => {
            new.what() == HOTSPOT && hotspots::is_same_kind(old.kind, new.kind)
        }
        Owner::Piece if old.what() == SECTION => new.what() == SECTION,
        Owner::Piece => pieces::can_be_renamed(old.name, new.name),
    };
    // It is another button if its code is another one.
    let has_same_codes = |of: Owner, old: &str, new: &str| {
        let codes = source.codes.iter().enumerate();
        let codes = codes.filter(|(_, c)| owner(source, c) == Some((of, old.to_owned())));
        let gone: Vec<_> = (codes.filter(|(i, _)| missing.contains(i)))
            .map(|(_, c)| (&c.event, c.language))
            .collect();
        let sections = added_codes.iter().filter(|s| s.of == of && s.name == new);
        gone == sections.map(|s| (&s.event, s.language)).collect::<Vec<_>>()
    };
    let mut new_names: Vec<(Owner, String, String)> = Vec::new();
    for (a, b) in instead {
        let old = removed.iter().find(|f| f.name == a);
        let new = added.iter().find(|f| f.name == b);
        if let (Some(old), Some(new)) = (old, new) {
            let is_same =
                is_same(old, &new) && (old.of == Owner::Field || has_same_codes(old.of, &a, &b));
            if old.of == new.of && is_same {
                check_new_name(new)?;
                match old.of {
                    Owner::Field => out.renamed.push((a.clone(), b.clone())),
                    Owner::Button => {}
                    Owner::Piece if WITH_LINES.contains(&old.what()) => {}
                    Owner::Piece => out.renamed_pieces.push((a.clone(), b.clone())),
                }
                new_names.push((old.of, a, b));
            }
        }
    }
    // Both marks of a hotspot have to get the new name, or else it is another hotspot.
    let of_marks = |name: fn(&str) -> Option<&str>| -> Vec<(String, String)> {
        let names = new_names.iter().filter(|r| r.0 == Owner::Piece);
        let names = names.filter_map(|r| Some((name(&r.1)?.to_owned(), name(&r.2)?.to_owned())));
        names.collect()
    };
    let mark_names = [
        [hotspots::name_of as fn(&str) -> Option<&str>, pieces::ended],
        [marks::name_of, marks::ended],
    ];
    let both_renamed = mark_names.map(|names| names.map(of_marks));
    new_names.retain(|(of, old, new)| {
        let of_kind = mark_names.iter().zip(&both_renamed);
        let mut of_kind = of_kind.filter(|_| *of == Owner::Piece);
        of_kind.all(|(names, [begun, ended])| {
            let name = |piece: &str| {
                let name = names[0](piece).or(names[1](piece));
                name.map(str::to_owned)
            };
            let names = name(old).zip(name(new));
            names.map_or(true, |names| {
                begun.contains(&names) && ended.contains(&names)
            })
        })
    });
    if let Some((name, _)) = out.renamed.iter().find(|r| is_shared(&r.0)) {
        return Err(shared(name));
    }
    let new_name = |of: Owner, name: &str| {
        let renamed = new_names.iter().find(|r| (r.0, &r.1[..]) == (of, name));
        renamed.map(|r| r.2.clone())
    };
    let is_new_name = |f: &Entry| new_names.iter().any(|r| (r.0, &r.2[..]) == (f.of, f.name));
    for field in &removed {
        if new_name(field.of, field.name).is_none() {
            let list = match field.of {
                Owner::Field => &mut out.removed_fields,
                Owner::Button => &mut out.removed_buttons,
                Owner::Piece => &mut out.removed_pieces,
            };
            list.push(field.name.to_owned());
        }
    }

    let mut new_codes = Vec::new();
    let mut without = Vec::new();
    // New formulas for the only category of embedded views, by the old names.
    let mut categories: Vec<(String, String)> = Vec::new();
    for (i, code) in source.codes.iter().enumerate() {
        let Some((of, name)) = owner(source, code) else {
            if missing.contains(&i) {
                return not_there(code);
            }
            continue;
        };
        let is_missing = missing.contains(&i);
        let name = &name[..];
        let what = of.what();
        let gone = match of {
            Owner::Field => &out.removed_fields,
            Owner::Button => &out.removed_buttons,
            Owner::Piece => &out.removed_pieces,
        };
        if gone.iter().any(|f| f == name) {
            if !is_missing && (changed.contains(&i) || new_names.len() < added.len()) {
                return Err(format!(
                    "the {what} {name} is removed: remove its section '{}' as well, or name it \
                     after another {what}",
                    code.heading()
                ));
            }
            continue;
        }
        let renamed = new_name(of, name);
        let section = renamed.as_ref().and_then(|new| {
            let is_code = |s: &NewSection| {
                (s.of, &s.name) == (of, new)
                    && (&s.event, s.language) == (&code.event, code.language)
            };
            let at = added_codes.iter().position(is_code)?;
            Some(added_codes.remove(at))
        });
        // The kind of a hotspot tells whether it has formulas.
        let of_section = marks::name_of(name).is_some();
        let of_hotspot = hotspots::name_of(name).is_some()
            && [pieces::VALUE, hotspots::ELEMENT_KIND].contains(&&code.event[..]);
        let is_needless = (of_hotspot || of_section)
            && new_fields.iter().any(|f| {
                let needs_formula = match of_section {
                    true => marks::needs_formula(f.kind),
                    false => hotspots::needs_formula(f.kind, &code.event),
                };
                f.name == renamed.as_deref().unwrap_or(name) && !needs_formula
            });
        if is_needless && !is_missing {
            let what = if of_section { SECTION } else { HOTSPOT };
            return Err(format!(
                "remove the section '{}' as well: the line of this {what} says nothing about a \
                 formula",
                code.heading()
            ));
        }
        match (section, is_missing) {
            (Some(section), false) => {
                return Err(format!(
                    "the sections '{}' and '{}' are for the same {what}",
                    code.heading(),
                    section.heading
                ));
            }
            (Some(section), true) => {
                if !same_text(&code.source, &section.text) {
                    new_codes.push((i, section.text));
                }
            }
            (None, true) if of == Owner::Piece && code.event == pieces::CATEGORY => {
                categories.push((name.to_owned(), String::new()));
            }
            (None, true) if is_needless => {}
            (None, true) if of != Owner::Field => return not_there(code),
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
    let is_really_new = |f: &&&Entry| !is_new_name(f);
    let mut fields = Vec::new();
    let mut buttons = Vec::new();
    let mut pieces: Vec<(String, NewPiece)> = Vec::new();
    for field in added.iter().filter(is_really_new) {
        match field.of {
            Owner::Button => buttons.push(new_button(field)?),
            Owner::Field => fields.push(new_field(field)?),
            Owner::Piece => {
                let mut piece = pieces::new_piece(field.name)?;
                match field.what() {
                    IMAGE => piece.image = new_image(field)?,
                    EMBEDDED => piece.embedded = new_embedded(field)?,
                    HOTSPOT => piece.hotspot = new_hotspot(field)?,
                    SECTION => piece.section = new_section_look(field)?,
                    _ => {}
                }
                let is_subform = [PieceKind::Subform, PieceKind::ComputedSubform];
                if let Some(page) = is_page.filter(|_| is_subform.contains(&piece.kind)) {
                    return Err(format!("{page} cannot have subforms"));
                }
                pieces.push((field.name.to_owned(), piece));
            }
        }
    }
    let renamed = new_names
        .iter()
        .filter(|r| r.0 != Owner::Field)
        .filter_map(|(of, old, new)| {
            let old = removed.iter().find(|f| f.of == *of && f.name == old)?;
            let new = added.iter().find(|f| f.of == *of && f.name == new)?;
            Some((*old, *new))
        });
    let both = kept.iter().map(|(old, new)| (*old, *new));
    for (old, new) in both.chain(renamed) {
        match old.of {
            Owner::Button => out.buttons.extend(button_change(source, old, new)?),
            Owner::Piece if old.what() == IMAGE => {
                out.images.extend(image_change(source, old, new)?);
            }
            Owner::Piece if old.what() == EMBEDDED => {
                out.embedded.extend(embedded_change(source, old, new)?);
            }
            Owner::Piece if old.what() == HOTSPOT => out.hotspots.extend(hotspot_change(old, new)?),
            Owner::Piece if old.what() == SECTION => {
                out.sections.extend(section_change(source, old, new)?);
            }
            _ => {}
        }
    }
    for (old, new) in kept.iter().filter(|e| e.0.of == Owner::Field) {
        out.fields.extend(field_change(source, old, new)?);
    }
    let (of_pieces, others): (Vec<_>, Vec<_>) =
        added_codes.into_iter().partition(|s| s.of == Owner::Piece);
    for section in of_pieces {
        if hotspots::name_of(&section.name).is_some() {
            let old = new_names.iter();
            let mut old = old.filter(|r| r.0 == Owner::Piece && r.2 == section.name);
            let old = old.next().map_or(section.name.clone(), |r| r.1.clone());
            let kind = new_fields.iter().find(|f| f.name == section.name);
            let kind = kind.map(|f| f.kind);
            add_hotspot_code(source, &mut out, &mut pieces, (&old, kind), section)?;
            continue;
        }
        if marks::name_of(&section.name).is_some() {
            let old = new_names.iter();
            let mut old = old.filter(|r| r.0 == Owner::Piece && r.2 == section.name);
            let old = old.next().map_or(section.name.clone(), |r| r.1.clone());
            let entry = new_fields.iter().find(|f| f.name == section.name);
            let kind = entry.map(|f| f.kind);
            add_title(&mut out, &mut pieces, (&old, kind), section)?;
            continue;
        }
        let piece = pieces.iter_mut().find(|p| p.0 == section.name);
        let is_category = section.event == pieces::CATEGORY;
        if is_category && piece.is_none() && count(&new_fields, &section.name) > 0 {
            let old = new_names.iter();
            let mut old = old.filter(|r| r.0 == Owner::Piece && r.2 == section.name);
            let name = old.next().map_or(section.name, |r| r.1.clone());
            categories.push((name, section.text));
            continue;
        }
        let Some((_, piece)) = piece else {
            return Err(format!(
                "{}: the section 'text' has no [{}]",
                section.heading, section.name
            ));
        };
        match is_category {
            true => piece.embedded.category = Some(section.text),
            false => piece.formula = section.text,
        }
    }
    for (name, formula) in categories {
        match out.embedded.iter_mut().find(|e| e.name == name) {
            Some(change) => change.properties.category = Some(formula),
            None => out.embedded.push(EmbeddedChange {
                name,
                properties: EmbeddedProperties {
                    category: Some(formula),
                    ..EmbeddedProperties::default()
                },
                icon: None,
            }),
        }
    }
    let of_hotspots: Vec<_> = pieces.iter().map(|p| p.1.hotspot.clone()).collect();
    for ((name, _), hotspot) in pieces.iter().zip(&of_hotspots) {
        if let Some(event) = hotspots::missing_formula(hotspot) {
            return Err(format!(
                "[{name}] needs a section '---- {name}, {event} (formula) ----' with its formula"
            ));
        }
    }
    check_titles(source, &out, &pieces)?;
    // The mark at the end of a hotspot also has some of its records.
    let ends: Vec<Option<usize>> = (pieces.iter())
        .map(|(name, _)| {
            let name = pieces::ended(name)?;
            pieces
                .iter()
                .position(|p| hotspots::name_of(&p.0) == Some(name))
        })
        .collect();
    for ((_, piece), begin) in pieces.iter_mut().zip(ends) {
        if let Some(begin) = begin {
            piece.hotspot = of_hotspots[begin].clone();
        }
    }
    let mut formulas = pieces.iter().filter(|p| p.1.formula.is_empty());
    if let Some((name, place)) = formulas.find_map(|p| Some((&p.0, pieces::place_of(&p.0)?))) {
        return Err(format!(
            "[{name}] needs a section '---- {place}, {} (formula) ----' with its formula",
            pieces::VALUE
        ));
    }
    let (of_buttons, of_fields): (Vec<_>, Vec<_>) =
        others.into_iter().partition(|s| s.of == Owner::Button);
    for section in of_buttons {
        let old = new_names
            .iter()
            .find(|r| r.0 == Owner::Button && r.2 == section.name);
        let old = old.map_or(&section.name, |r| &r.1).clone();
        add_click(source, &mut out, &mut buttons, &old, section)?;
    }
    let mut scripts = Vec::new();
    for section in of_fields {
        let NewSection { name, heading, .. } = &section;
        let mut names = new_fields.iter().filter(|f| f.of == Owner::Field);
        let is_script = section.language != CodeLanguage::Formula
            && matches!(source.kind, Form | Subform)
            && names.any(|f| f.name == *name);
        if is_script {
            scripts.push(section);
            continue;
        }
        let event = known(&FORMULAS, &section.event);
        let event = event.filter(|_| section.language == CodeLanguage::Formula);
        let event = event.ok_or_else(|| only_formulas(heading))?;
        let renamed = out.renamed.iter().find(|r| r.1 == *name).map(|r| &r.0);
        if let Some(field) = fields.iter_mut().find(|f| f.name == *name) {
            if field.is_shared {
                return Err(shared(name));
            }
            field.formulas.push((event, section.text));
        } else if new_fields
            .iter()
            .any(|f| f.name == *name && f.of == Owner::Field)
        {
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
    for part in flat_mut(lines.flatten()) {
        let LinePart::Present(name) = part else {
            continue;
        };
        if let Some(at) = fields.iter().position(|f| f.name == *name) {
            *part = LinePart::Field(fields.remove(at));
        } else if let Some(at) = buttons.iter().position(|b| b.name == *name) {
            *part = LinePart::Button(buttons.remove(at));
        } else if let Some(at) = pieces.iter().position(|p| p.0 == *name) {
            *part = LinePart::Piece(Box::new(pieces.remove(at).1));
        } else if let Some((_, old, _)) = new_names.iter().find(|r| r.2 == *name) {
            name.clone_from(old);
        }
    }
    Ok((out, new_codes, scripts))
}

/// The names of the hotspots whose marks do not belong together, with what is wrong.
fn wrong_marks<'a>(lines: &[&str], known: &[Entry<'a>]) -> Vec<(&'a str, String)> {
    struct Open<'a> {
        name: &'a str,
        path: Vec<usize>,
        is_section: bool,
    }
    let mut out: Vec<(&str, String)> = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    // Those in another one, which they would end.
    let mut inside: Vec<(&str, &str)> = Vec::new();
    // The tables and cells that the line is in.
    let mut path: Vec<usize> = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        if begun(line).is_some() {
            path.push(number);
            continue;
        }
        if *line == TABLE_END {
            path.pop();
            continue;
        }
        let mark = cell_mark(line);
        if mark.is_some() {
            path.pop();
            path.push(number);
        }
        let mut rest = &line[mark.unwrap_or(0)..];
        let mark = marks::mark_of_line(rest);
        let mark = mark.filter(|_| known.iter().any(|k| rest.trim() == format!("[{}]", k.name)));
        if let Some((name, is_end)) = mark {
            // That of the entry lives longer than the line.
            let piece = rest.trim().trim_matches(['[', ']']);
            let own = known
                .iter()
                .find(|k| k.name == piece)
                .map_or("", |k| k.name);
            let error = match is_end {
                false => {
                    let hotspot = open.last().filter(|o| !o.is_section);
                    let error = hotspot.map(|hotspot| {
                        format!(
                            "[section {name}] cannot be in a hotspot: [end of {}] has to be in \
                             front of it",
                            hotspot.name
                        )
                    });
                    open.push(Open {
                        name: marks::name_of(own).unwrap_or_default(),
                        path: path.clone(),
                        is_section: true,
                    });
                    error
                }
                true => match open.pop() {
                    Some(last) if last.is_section && last.name == name => {
                        (last.path != path).then(|| {
                            format!(
                                "[section {name}] and [end of section {name}] have to be in the \
                                 same cell, or both outside of it"
                            )
                        })
                    }
                    last => {
                        open.extend(last);
                        Some(format!(
                            "[end of section {name}] needs a [section {name}] in front of it, and \
                             whatever begins between them also has to end there"
                        ))
                    }
                },
            };
            out.extend(error.map(|error| (own, error)));
            continue;
        }
        while !rest.is_empty() {
            let name = rest.strip_prefix('[').and_then(|r| r.split_once(']'));
            let name = name.map(|n| n.0);
            let entry = name.and_then(|n| known.iter().find(|k| k.name == n));
            let (mark, length) = match entry {
                Some(entry) => (Some(entry.name), entry.name.len() + 2),
                None => (None, rest.chars().next().map_or(1, char::len_utf8)),
            };
            if let Some(name) = mark.and_then(hotspots::name_of) {
                let outer = open.last().filter(|o| !o.is_section);
                inside.extend(outer.map(|o| (name, o.name)));
                open.push(Open {
                    name,
                    path: path.clone(),
                    is_section: false,
                });
            } else if let Some(name) = mark.and_then(pieces::ended) {
                match open.pop() {
                    Some(last) if last.name == name && !last.is_section => {
                        if last.path != path {
                            let error = format!(
                                "[hotspot {name}] and [end of {name}] have to be in the same cell"
                            );
                            out.push((name, error));
                        }
                    }
                    last => {
                        let error = format!(
                            "[end of {name}] needs a [hotspot {name}] in front of it, and \
                             no other hotspot between them"
                        );
                        out.push((name, error));
                        open.extend(last);
                    }
                }
            }
            rest = &rest[length..];
        }
    }
    let left = open.into_iter().filter(|o| {
        let is_known = |out: &[(&str, String)]| out.iter().any(|w| w.0 == o.name);
        !is_known(&out)
    });
    let left: Vec<_> = left
        .map(|o| {
            let name = o.name;
            let error = match o.is_section {
                true => format!("[section {name}] needs a line with [end of section {name}]"),
                false => format!("[hotspot {name}] needs an [end of {name}] behind its text"),
            };
            (name, error)
        })
        .collect();
    out.extend(left);
    let is_wrong = |name: &str| out.iter().any(|w| w.0 == name);
    inside.retain(|(_, outer)| !is_wrong(outer));
    out.extend(inside.into_iter().map(|(name, outer)| {
        let error = format!(
            "[hotspot {name}] begins inside of [hotspot {outer}]: Notes ends a hotspot where \
             another one begins, so [end of {outer}] has to be in front of it"
        );
        (name, error)
    }));
    out
}

/// Each hotspot needs both marks, and a line in its section. What was there before can stay.
fn check_marks(old_text: &[&str], old: &[Entry], new_text: &[&str], new: &[Entry]) -> Outcome<()> {
    let known = wrong_marks(old_text, old);
    let wrong = wrong_marks(new_text, new).into_iter();
    let mut wrong = wrong.filter(|w| !known.iter().any(|k| k.0 == w.0));
    if let Some((_, error)) = wrong.next() {
        return Err(error);
    }
    let mut sections = new.iter().filter(|e| e.what() == SECTION);
    if let Some(entry) = sections.clone().find(|e| e.kind.is_empty()) {
        return Err(format!(
            "[{}] needs a line in the section 'sections', such as '{}: collapsed'",
            entry.name,
            entry.listed_name()
        ));
    }
    let is_alone = |line: &str| {
        let name = line.strip_prefix('[').and_then(|l| l.strip_suffix(']'));
        name.is_some_and(|n| !n.contains(['[', ']']) && marks::mark_of_line(line).is_none())
    };
    let without = sections.find(|e| {
        let mark = format!("[{}]", e.name);
        let mut lines = new_text.iter().skip_while(|l| !l.ends_with(&mark));
        marks::is_controlled(e.kind) && !lines.nth(1).is_some_and(|l| is_alone(l))
    });
    // If none had it before, this is refused as well, for that reason.
    let had_one = old.iter().any(|e| marks::is_controlled(e.kind));
    if let Some(entry) = without.filter(|_| had_one) {
        return Err(format!(
            "[{}] has '{}', so the next line has to be the one with the field for it, as before",
            entry.name,
            nsf_core::CONTROLLED
        ));
    }
    let mut without = new.iter().filter(|e| e.what() == HOTSPOT);
    match without.find(|e| e.kind.is_empty()) {
        Some(entry) => Err(format!(
            "[{}] needs a line in the section 'hotspots', such as '{}: action' or '{1}: link to \
             URL \"https://…\"'",
            entry.name,
            entry.listed_name()
        )),
        None => Ok(()),
    }
}

/// A subform needs a line or cell of its own.
fn check_alone(parts: &[LinePart], is_kept: bool) -> Outcome<()> {
    let alone = parts.iter().find_map(|p| match p {
        LinePart::Present(name) if pieces::is_alone(name) => Some(name),
        _ => None,
    });
    let count = parts.iter().filter(|p| !matches!(p, LinePart::Other(_)));
    match alone {
        Some(name) if !is_kept && count.count() > 1 => Err(format!(
            "'[{name}]' has to be alone in its line: in Notes, it has a paragraph of its own"
        )),
        _ => Ok(()),
    }
}

/// The code of a new button, or a formula for one that has none.
fn add_click(
    source: &DesignSource,
    out: &mut FormChanges,
    new: &mut [NewButton],
    old: &str,
    section: NewSection,
) -> Outcome<()> {
    let NewSection { name, heading, .. } = &section;
    let is_possible = match section.language {
        CodeLanguage::Formula | CodeLanguage::SimpleAction => section.event == CLICK,
        CodeLanguage::LotusScript => section.event.is_empty(),
        _ => false,
    };
    if let Some(button) = new.iter_mut().find(|b| b.name == *name) {
        let is_event = section.language == CodeLanguage::JavaScript;
        if !is_possible && !is_event {
            return Err(format!(
                "'{heading}' cannot be added: a new button can have a section '---- button {name}, \
                 click (formula) ----', '---- button {name}, click (simple actions) ----', \
                 '---- button {name} (LotusScript) ----' or '---- button {name}, onClick \
                 (JavaScript) ----'"
            ));
        }
        if button.click.is_some() || !is_event && !button.events.is_empty() {
            return Err(only_one(name));
        }
        if is_event {
            let place = format!("button {name}");
            let event = event_of_new(heading, &place, &section.event, section.text.clone())?;
            button.events.push(event);
            return Ok(());
        }
        button.click = Some((section.language, section.text));
        return Ok(());
    }
    if !source.buttons.iter().any(|b| b.name == old) {
        return Err(format!(
            "{heading}: the section 'buttons' has no line for this button"
        ));
    }
    let has_code = source
        .codes
        .iter()
        .any(|c| owner(source, c) == Some((Owner::Button, old.to_owned())));
    let is_event = section.language == CodeLanguage::JavaScript;
    if has_code || !is_event && (!is_possible || section.language == CodeLanguage::LotusScript) {
        return Err(format!(
            "'{heading}' cannot be added: only a button without code can get a formula, \
             simple actions or JavaScript"
        ));
    }
    let place = match out.buttons.iter().position(|b| b.name == old) {
        Some(place) => place,
        None => {
            out.buttons.push(ButtonChange {
                name: old.to_owned(),
                ..ButtonChange::default()
            });
            out.buttons.len() - 1
        }
    };
    let change = &mut out.buttons[place];
    match is_event {
        true => {
            let place = format!("button {name}");
            let event = event_of_new(heading, &place, &section.event, section.text.clone())?;
            change.events.push(event);
        }
        false => change.click = Some((section.language, section.text.clone())),
    }
    if change.click.is_some() && !change.events.is_empty() {
        return Err(only_one(name));
    }
    Ok(())
}

fn only_one(button: &str) -> String {
    format!(
        "the button {button} can only have one of these: a formula, LotusScript, JavaScript or \
         simple actions"
    )
}

fn check_new_name(entry: &Entry) -> Outcome<()> {
    let name = entry.name;
    match entry.of {
        Owner::Field => return check_name(name),
        Owner::Piece => return pieces::new_piece(name).map(|_| ()),
        Owner::Button => {}
    }
    if name.is_empty() || name.contains(['[', ']']) || name != name.trim() {
        return Err(format!(
            "'{name}' cannot be the name of a button: use another one, and a line 'label:'"
        ));
    }
    Ok(())
}

/// The other properties of a button, except its label.
fn button_keys() -> impl Iterator<Item = &'static str> {
    ButtonLook::keys().filter(|k| *k != "label")
}

/// Try the properties, to find mistakes.
fn check_button(name: &str, mut look: ButtonLook, new: &ButtonProperties) -> Outcome<()> {
    let applied = new.apply(&mut look, &mut |_| Ok(5));
    applied.map_err(|e| format!("button {name}: {e}"))
}

fn new_button(entry: &Entry) -> Outcome<NewButton> {
    check_new_name(entry)?;
    entry.check_details()?;
    let others = button_keys().map(|key| (key.to_owned(), entry.property(key).to_owned()));
    let properties = ButtonProperties {
        label: Some(entry.label().to_owned()),
        words: (!entry.kind.is_empty()).then(|| entry.kind.to_owned()),
        others: others.filter(|p| !p.1.is_empty()).collect(),
    };
    check_button(entry.name, ButtonLook::new(""), &properties)?;
    Ok(NewButton {
        name: entry.name.to_owned(),
        properties,
        click: None,
        events: Vec::new(),
    })
}

/// The other properties of an image, except its resource.
fn image_keys() -> impl Iterator<Item = &'static str> {
    ImageLook::keys().filter(|k| *k != "resource")
}

/// The name of the resource of an image that has a fixed one.
fn resource<'e>(entry: &'e Entry) -> Option<&'e str> {
    let usual = pieces::resource_of(entry.name)?;
    Some(match entry.property("resource") {
        "" => usual,
        own => own,
    })
}

/// Try the properties, to find mistakes.
fn check_image(entry: &Entry, mut look: ImageLook, new: &ImageProperties) -> Outcome<()> {
    if resource(entry).is_none() && !entry.property("resource").is_empty() {
        return Err(format!(
            "the image {} has no resource with a fixed name",
            entry.listed_name()
        ));
    }
    let applied = new.apply(&mut look, &mut |_| Ok(5));
    applied.map_err(|e| format!("image {}: {e}", entry.listed_name()))
}

fn new_image(entry: &Entry) -> Outcome<ImageProperties> {
    entry.check_details()?;
    let others = image_keys().map(|key| (key, entry.property(key)));
    let resource = Some(("resource", entry.property("resource")));
    let others = resource.into_iter().chain(others);
    let others = others.filter(|p| !p.1.is_empty());
    let properties = ImageProperties {
        words: (!entry.kind.is_empty()).then(|| entry.kind.to_owned()),
        others: others
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
    };
    check_image(entry, ImageLook::new("")?, &properties)?;
    Ok(properties)
}

/// What is different in the lines of an image that stays.
fn image_change(source: &DesignSource, old: &Entry, new: &Entry) -> Outcome<Option<ImageChange>> {
    new.check_details()?;
    let others = image_keys().filter(|key| old.property(key) != new.property(key));
    let others = others.map(|key| (key.to_owned(), new.property(key).to_owned()));
    let resource = resource(new).filter(|new| resource(old) != Some(new));
    let resource = resource.map(|name| ("resource".to_owned(), name.to_owned()));
    let properties = ImageProperties {
        words: (old.kind != new.kind).then(|| new.kind.to_owned()),
        others: resource.into_iter().chain(others).collect(),
    };
    let look = source.images.iter().find(|i| i.name == old.listed_name());
    let look = look.map_or_else(|| ImageLook::new(""), |i| Ok(i.look.clone()));
    check_image(new, look?, &properties)?;
    Ok((!properties.is_empty()).then(|| ImageChange {
        name: old.name.to_owned(),
        properties,
    }))
}

/// The name of an embedded element, if it is not computed.
fn element<'e>(entry: &'e Entry) -> Option<&'e str> {
    let usual = pieces::element_of(entry.name)?;
    Some(match entry.property(ELEMENT) {
        "" => usual,
        own => own,
    })
}

/// Try the properties, to find mistakes.
fn check_embedded(entry: &Entry, mut look: EmbeddedLook, new: &EmbeddedProperties) -> Outcome<()> {
    if element(entry).is_none() && !entry.property(ELEMENT).is_empty() {
        return Err(format!(
            "the embedded element {} has no fixed name",
            entry.listed_name()
        ));
    }
    let applied = new.apply(&mut look, &mut |_| Ok(5));
    applied.map_err(|e| format!("{}: {e}", entry.listed_name()))
}

fn usual_embedded(entry: &Entry) -> EmbeddedLook {
    let kind = pieces::embedded_kind(entry.name);
    let mut look = EmbeddedLook::new(kind.unwrap_or(EmbeddedKind::View));
    if let Some(name) = pieces::element_of(entry.name) {
        // Only for the properties that belong to the name, and it is checked later.
        let _ = look.set_element(name);
    }
    look
}

/// The properties of an embedded element, except its name.
fn embedded_keys(entry: &Entry) -> Vec<&'static str> {
    let kind = pieces::embedded_kind(entry.name);
    let mut keys = kind.map_or(Vec::new(), |k| k.keys());
    keys.retain(|k| *k != ELEMENT);
    keys
}

fn new_embedded(entry: &Entry) -> Outcome<EmbeddedProperties> {
    entry.check_details()?;
    let element = [(ELEMENT, entry.property(ELEMENT))].into_iter();
    let keys = embedded_keys(entry).into_iter();
    let others = element.chain(keys.map(|key| (key, entry.property(key))));
    let properties = EmbeddedProperties {
        words: (!entry.kind.is_empty()).then(|| entry.kind.to_owned()),
        others: others
            .filter(|p| !p.1.is_empty())
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        category: None,
    };
    let look = usual_embedded(entry);
    if look.kind == EmbeddedKind::LinkIcon && entry.kind.is_empty() {
        let name = entry.listed_name();
        return Err(format!(
            "[{}] needs a line in the section 'embedded elements', such as '{name}: view \
             \"0123456789ABCDEF0123456789ABCDEF\"'",
            entry.name
        ));
    }
    check_embedded(entry, look, &properties)?;
    Ok(properties)
}

/// What is different in the lines of an embedded element that stays.
fn embedded_change(
    source: &DesignSource,
    old: &Entry,
    new: &Entry,
) -> Outcome<Option<EmbeddedChange>> {
    new.check_details()?;
    // With another name in the text only, it keeps the properties.
    let is_listed = !new.kind.is_empty() || !new.details.is_empty() || old.name == new.name;
    let keys = embedded_keys(new).into_iter().filter(|_| is_listed);
    let others = keys.filter(|key| old.property(key) != new.property(key));
    let others = others.map(|key| (key.to_owned(), new.property(key).to_owned()));
    let name = element(new).filter(|new| element(old) != Some(new));
    let name = name.map(|name| (ELEMENT.to_owned(), name.to_owned()));
    let properties = EmbeddedProperties {
        words: (is_listed && old.kind != new.kind).then(|| new.kind.to_owned()),
        others: name.into_iter().chain(others).collect(),
        category: None,
    };
    let look = source.embedded.iter().find(|e| e.piece == old.name);
    let look = look.map_or_else(|| usual_embedded(old), |e| e.look.clone());
    check_embedded(new, look, &properties)?;
    let stored = source.embedded.iter().find(|e| e.piece == old.name);
    let stored = stored.filter(|e| e.look.kind == EmbeddedKind::LinkIcon);
    Ok((!properties.is_empty()).then(|| EmbeddedChange {
        name: old.name.to_owned(),
        properties,
        icon: stored.map(|e| e.look.clone()),
    }))
}

/// The lines below a hotspot. Those of a text are one property.
fn hotspot_properties(entry: &Entry) -> Vec<(&'static str, String)> {
    let texts = entry.details.iter().filter_map(|d| d.strip_prefix("text:"));
    let texts: Vec<&str> = texts.map(str::trim).collect();
    let text = [("text", texts.join("\n"))].into_iter();
    let others = HotspotLook::keys().into_iter().filter(|k| *k != "text");
    let others = others.map(|key| (key, entry.property(key).to_owned()));
    text.chain(others).collect()
}

fn check_hotspot(entry: &Entry, old: Option<&str>, new: &HotspotProperties) -> Outcome<()> {
    let checked = new.check(entry.kind, old);
    checked.map_err(|e| format!("{}: {e}", entry.name))
}

fn new_hotspot(entry: &Entry) -> Outcome<HotspotProperties> {
    entry.check_details()?;
    let others = hotspot_properties(entry).into_iter();
    let others = others.filter(|o| !o.1.is_empty());
    let properties = HotspotProperties {
        words: Some(entry.kind.to_owned()),
        others: others.map(|(k, v)| (k.to_owned(), v)).collect(),
        ..HotspotProperties::default()
    };
    check_id(entry)?;
    check_hotspot(entry, None, &properties)?;
    Ok(properties)
}

/// The ID for HTML is the name, except if that is only a number.
fn check_id(entry: &Entry) -> Outcome<()> {
    let has_name = hotspots::name_of(entry.name).is_some_and(nsf_core::is_hotspot_name);
    match has_name && !entry.property(HTML_ID).is_empty() {
        true => Err(format!(
            "{}: its name is already its ID for HTML, so it needs no line '{HTML_ID}:'",
            entry.name
        )),
        false => Ok(()),
    }
}

/// What is different in the lines of a hotspot that stays.
fn hotspot_change(old: &Entry, new: &Entry) -> Outcome<Option<HotspotChange>> {
    new.check_details()?;
    if old.name != new.name || old.property(HTML_ID) != new.property(HTML_ID) {
        check_id(new)?;
    }
    let before = hotspot_properties(old);
    let others = hotspot_properties(new).into_iter().zip(before);
    let others = others.filter(|(new, old)| new != old).map(|(new, _)| new);
    let mut others: Vec<(String, String)> = others.map(|(k, v)| (k.to_owned(), v)).collect();
    if old.name != new.name {
        let name = hotspots::name_of(new.name).unwrap_or_default();
        let id = match nsf_core::is_hotspot_name(name) {
            true => name.to_owned(),
            false => new.property(HTML_ID).to_owned(),
        };
        others.retain(|o| o.0 != HTML_ID);
        others.push((HTML_ID.to_owned(), id));
    }
    let words = (old.kind != new.kind).then(|| new.kind.to_owned());
    let properties = HotspotProperties {
        keeps_link: words.is_some() && hotspots::is_same_link(old.kind, new.kind),
        words,
        others,
        ..HotspotProperties::default()
    };
    check_hotspot(new, Some(old.kind), &properties)?;
    Ok((!properties.is_empty()).then(|| HotspotChange {
        name: old.name.to_owned(),
        properties,
    }))
}

/// The properties of a section, except the line with its state.
fn section_properties(entry: &Entry) -> Vec<(&'static str, String)> {
    let keys = SectionLook::keys().into_iter();
    keys.map(|key| (key, entry.property(key).to_owned()))
        .collect()
}

fn check_section(entry: &Entry, mut look: SectionLook, new: &SectionProperties) -> Outcome<()> {
    let applied = new.apply(&mut look, &mut |_| Ok(5));
    applied.map_err(|e| format!("{}: {e}", entry.name))
}

fn new_section_look(entry: &Entry) -> Outcome<SectionProperties> {
    entry.check_details()?;
    let others = section_properties(entry).into_iter();
    let others = others.filter(|o| !o.1.is_empty());
    let properties = SectionProperties {
        words: Some(entry.kind.to_owned()),
        others: others.map(|(k, v)| (k.to_owned(), v)).collect(),
        title: None,
    };
    check_section(entry, SectionLook::default(), &properties)?;
    Ok(properties)
}

/// What is different in the lines of a section that stays.
fn section_change(
    source: &DesignSource,
    old: &Entry,
    new: &Entry,
) -> Outcome<Option<SectionChange>> {
    new.check_details()?;
    let others = section_properties(new)
        .into_iter()
        .zip(section_properties(old));
    let others = others.filter(|(new, old)| new != old).map(|(new, _)| new);
    let properties = SectionProperties {
        words: (old.kind != new.kind).then(|| new.kind.to_owned()),
        others: others.map(|(k, v)| (k.to_owned(), v)).collect(),
        title: None,
    };
    let look = source.sections.iter().find(|s| s.name == old.listed_name());
    let look = look.map_or_else(SectionLook::default, |s| s.look.clone());
    check_section(new, look, &properties)?;
    Ok((!properties.is_empty()).then(|| SectionChange {
        name: old.name.to_owned(),
        properties,
    }))
}

/// The formula for the title of a section that is new, or had none. `old` is its mark before,
/// and `kind` its line now.
fn add_title(
    out: &mut FormChanges,
    new: &mut [(String, NewPiece)],
    (old, kind): (&str, Option<&str>),
    section: NewSection,
) -> Outcome<()> {
    let NewSection { name, heading, .. } = &section;
    let kind = kind.ok_or_else(|| format!("{heading}: the section 'text' has no [{name}]"))?;
    if !marks::needs_formula(kind) {
        return Err(format!(
            "'{heading}' cannot be added: the line of this section does not have 'title from a \
             formula'"
        ));
    }
    if let Some((_, piece)) = new.iter_mut().find(|p| p.0 == *name) {
        piece.section.title = Some(section.text);
        return Ok(());
    }
    let place = match out.sections.iter().position(|s| s.name == old) {
        Some(place) => place,
        None => {
            out.sections.push(SectionChange {
                name: old.to_owned(),
                ..SectionChange::default()
            });
            out.sections.len() - 1
        }
    };
    out.sections[place].properties.title = Some(section.text);
    Ok(())
}

/// Each section whose line says so needs a formula for its title.
fn check_titles(
    source: &DesignSource,
    out: &FormChanges,
    new: &[(String, NewPiece)],
) -> Outcome<()> {
    let new = new.iter().map(|(name, piece)| (name, &piece.section));
    let changed = out.sections.iter().map(|s| (&s.name, &s.properties));
    for (name, properties) in new.chain(changed) {
        let needs_formula = properties
            .words
            .as_deref()
            .is_some_and(marks::needs_formula);
        let has_one = source.codes.iter().any(|c| c.place == *name);
        if needs_formula && properties.title.is_none() && !has_one {
            return Err(format!(
                "[{name}] needs a section '---- {name}, {} (formula) ----' with its formula",
                marks::TITLE
            ));
        }
    }
    Ok(())
}

/// The code of a hotspot that is new, or has none yet. `old` is its mark before, and `kind` its
/// line now.
fn add_hotspot_code(
    source: &DesignSource,
    out: &mut FormChanges,
    new: &mut [(String, NewPiece)],
    (old, kind): (&str, Option<&str>),
    section: NewSection,
) -> Outcome<()> {
    let NewSection { name, heading, .. } = &section;
    let kind = kind.ok_or_else(|| format!("{heading}: the section 'text' has no [{name}]"))?;
    let code = (&heading[..], &section.event[..], section.language);
    if let Some((_, piece)) = new.iter_mut().find(|p| p.0 == *name) {
        return piece.hotspot.add_code(kind, code, section.text.clone());
    }
    let is_formula = |c: &DesignCode| c.event == pieces::VALUE || c.event == hotspots::ELEMENT_KIND;
    let is_value = section.event == pieces::VALUE || section.event == hotspots::ELEMENT_KIND;
    let mut own = source.codes.iter().filter(|c| c.place == old);
    if own.any(|c| !is_value && !is_formula(c)) {
        return Err(format!(
            "'{heading}' cannot be added: only an action without code can get some"
        ));
    }
    let place = match out.hotspots.iter().position(|h| h.name == old) {
        Some(place) => place,
        None => {
            out.hotspots.push(HotspotChange {
                name: old.to_owned(),
                ..HotspotChange::default()
            });
            out.hotspots.len() - 1
        }
    };
    let properties = &mut out.hotspots[place].properties;
    properties.add_code(kind, code, section.text.clone())
}

/// What is different in the lines of a button that stays.
fn button_change(source: &DesignSource, old: &Entry, new: &Entry) -> Outcome<Option<ButtonChange>> {
    new.check_details()?;
    let others = button_keys().filter(|key| old.property(key) != new.property(key));
    let properties = ButtonProperties {
        label: (old.label() != new.label()).then(|| new.label().to_owned()),
        words: (old.kind != new.kind).then(|| new.kind.to_owned()),
        others: others
            .map(|key| (key.to_owned(), new.property(key).to_owned()))
            .collect(),
    };
    if properties.is_empty() {
        return Ok(None);
    }
    let button = source.buttons.iter().find(|b| b.name == old.name);
    let look = button.map(|b| b.look.clone());
    check_button(
        new.name,
        look.unwrap_or_else(|| ButtonLook::new("")),
        &properties,
    )?;
    Ok(Some(ButtonChange {
        name: old.name.to_owned(),
        properties,
        click: None,
        events: Vec::new(),
    }))
}

/// Notes does not use the copy of a shared field in a form.
/// What the list of fields has for a shared field.
const SHARED: &str = "shared";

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
                LinePart::Text(_) | LinePart::Rule(_) => {}
                _ => stay += 1,
            }
        }
        found
    };
    let (mut old, new) = (find(old, removed), find(new, added));
    let same_place = new.into_iter().filter_map(|(place, new)| {
        let at = old.iter().position(|o| o.0 == place)?;
        Some((old.remove(at).1, new))
    });
    same_place.collect()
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

/// A shared field is always a single one, with the same name.
fn check_single(
    old_text: &Option<Vec<&str>>,
    new_text: &Option<Vec<&str>>,
    old: &[Entry],
    new: &[Entry],
) -> Outcome<()> {
    let name = old.first().map_or("", |f| f.name);
    let lines = |text: &Option<Vec<&str>>| text.iter().flatten().filter(|l| !l.is_empty()).count();
    let is_same = match (old_text, new_text) {
        (Some(old), Some(new)) => same_text(&old.join("\n"), &new.join("\n")),
        _ => lines(old_text) == lines(new_text),
    };
    let names = |list: &[Entry]| list.iter().map(|f| f.name.to_owned()).collect::<Vec<_>>();
    match names(old) == names(new) {
        true if is_same => Ok(()),
        true => Err(format!(
            "the text of a shared field is only its name, [{name}]"
        )),
        false if new.len() == 1 => Err(format!(
            "the shared field {name} cannot get another name, as forms know it by this one; make \
             a new file for another field"
        )),
        false => Err(format!("this is always one field, {name}")),
    }
}

/// The field in the text of a new shared field.
pub(super) fn new_shared_field(name: &str, text: &str) -> Outcome<NewField> {
    let empty = DesignSource::empty(DesignKind::SharedField, name.to_owned());
    let (rest, codes) = take_new_sections(&empty, &text.replace("\r\n", "\n"))?;
    let found = sections(&rest);
    let head = found.head.lines().filter(|l| !l.is_empty());
    for line in head {
        match line.strip_prefix("title:") {
            Some(title) if title.trim() == name => {}
            None if line.starts_with("comment:") => {}
            Some(title) => {
                return Err(format!(
                    "the title is '{}', but the file is called '{name}'",
                    title.trim()
                ))
            }
            None => return Err(format!("'{line}' is not understood")),
        }
    }
    let fields = entries(&found.fields.unwrap_or_default(), Owner::Field, "field")?;
    let [entry] = &fields[..] else {
        return Err(format!(
            "a shared field needs a section '{FIELDS_HEADING}' with a single field, such as \
             '{name}: text, editable'"
        ));
    };
    if entry.name != name {
        return Err(format!(
            "the field is called {}, but the file '{name}'",
            entry.name
        ));
    }
    let mut lines = found.text.iter().flatten().filter(|l| !l.is_empty());
    if lines.any(|l| *l != format!("[{name}]"))
        || !found.buttons.is_empty()
        || !found.images.is_empty()
    {
        return Err(format!(
            "the text of a shared field is only its name, [{name}]"
        ));
    }
    let mut field = new_field(entry)?;
    if field.is_shared {
        return Err("the field needs a type, such as 'text, editable'".into());
    }
    for section in codes {
        let event = known(&FORMULAS, &section.event);
        let event = event.filter(|_| section.language == CodeLanguage::Formula);
        let heading = &section.heading;
        let event = event.ok_or_else(|| only_formulas(heading))?;
        if section.name != name {
            return Err(format!("{heading}: this is another field than {name}"));
        }
        field.formulas.push((event, section.text));
    }
    field.formulas.sort_by_key(|f| f.0);
    let changes = FormChanges::default();
    check_formulas(&empty, &changes, std::slice::from_ref(&field), &fields)?;
    Ok(field)
}

fn only_formulas(heading: &str) -> String {
    format!(
        "'{heading}' cannot be added: only a default value, an input translation, an input \
         validation and choices are possible"
    )
}

fn new_field(entry: &Entry) -> Outcome<NewField> {
    let name = entry.name;
    check_name(name)?;
    if entry.kind == SHARED || entry.kind.ends_with(", shared") {
        if entry.kind != SHARED || !entry.details.is_empty() {
            return Err(format!(
                "a form gets a shared field with the line '{name}: {SHARED}' alone; all the rest \
                 is in its own file in 'shared-fields'"
            ));
        }
        return Ok(NewField {
            name: name.to_owned(),
            is_shared: true,
            data_type: FieldType::Text,
            editing: FieldEditing::Editable,
            description: String::new(),
            choices: Vec::new(),
            look: Vec::new(),
            formulas: Vec::new(),
        });
    }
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
        is_shared: false,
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
    if old.kind.ends_with(SHARED) {
        return Err(shared(name));
    }
    if new.kind.ends_with(SHARED) {
        return Err(format!(
            "the field {name} cannot become a shared one in a single step: remove it, and add it \
             again after that"
        ));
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

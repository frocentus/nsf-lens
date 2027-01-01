//! Give the texts of a form other fonts and paragraph styles.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use nsf_core::{
    cell_mark, color_by_number, color_number, encode_lmbcs, font_faces, hide_formulas,
    is_table_line, read_marks, stored_styles, styles_of_hide_heading, CellStyle, DesignKind,
    FontStyle, Formula, ParagraphStyle, StyleKind, StyleLook, TextPartKind, TextStyle,
    DEFAULT_STYLE, ITEM_NO_TYPE_WORD, STYLE_NAMES,
};

use super::buttons::BUTTON;
use super::plan::{number_of, shared_formula, Plan, CELLS, SHARED_FORMULA, STYLE_FORMULA};
use super::tables::{begun, TABLE_ENDS};
use super::*;
use crate::edit::Encoded;

const HEADING: &str = "---- styles ----";
const TEXT_HEADING: &str = "---- text ----";
const FIELDS_HEADING: &str = "---- fields ----";
const BUTTONS_HEADING: &str = "---- buttons ----";
const IMAGES_HEADING: &str = "---- images ----";
const EMBEDDED_HEADING: &str = "---- embedded elements ----";
const HOTSPOTS_HEADING: &str = "---- hotspots ----";
const SECTIONS_HEADING: &str = "---- sections ----";
pub(super) const FONTS: &str = "$Fonts";
/// The names of styles that one field gets. Notes allows 32 KB.
const MAX_NAME_LIST: usize = 30_000;
const FONT_TABLE: u16 = 0xFF8B;
/// The size of a typeface in the list of the element, and that of its name.
const FACE: usize = 34;
/// Notes has numbers of its own for the typefaces below.
const FIRST_FACE: u8 = 5;
const STYLE_DEFINITION: u16 = 0xFF82;
/// Where the formula is in its record, behind the number of the style.
const FORMULA: usize = 10;
/// The mark for a field that has an ID for HTML.
const FIELD_ID: u16 = 0xFFF7;
/// The font of a field in its record.
const FIELD_FONT: usize = 14;
const BUTTON_FONT: usize = 8;
/// Bits of a color that mark the text like a highlighter.
const HIGHLIGHT: u8 = 0xE0;

type Outcome<T> = std::result::Result<T, String>;

/// How the text of a form should look: all of its styles and lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleChanges {
    /// With the numbers of the paragraph styles that the form has already.
    pub styles: Vec<TextStyle>,
    pub lines: Vec<StyledLine>,
    /// Fonts that look different now, for texts that are not in these lines.
    replaced: Vec<(FontStyle, FontStyle)>,
}

/// A line that is not empty, and the names of its styles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledLine {
    pub text: String,
    pub paragraph: String,
    /// That of the cell which the line begins.
    pub cell: String,
    /// Where another font begins. The line begins with the font `default`.
    pub fonts: Vec<(usize, String)>,
}

impl StyledLine {
    /// The font at a place.
    fn font_at(&self, at: usize) -> &str {
        let before = self.fonts.iter().take_while(|f| f.0 <= at);
        before.last().map_or(DEFAULT_STYLE, |f| &f.1)
    }

    /// Whether this is a cell with nothing or only blanks. The text does not show the font
    /// and the paragraph style of those.
    fn is_blank_cell(&self) -> bool {
        let blank = cell_mark(&self.text).map(|bars| self.text[bars..].trim().is_empty());
        blank == Some(true) && self.fonts.is_empty() && self.paragraph == DEFAULT_STYLE
    }
}

impl StyleChanges {
    fn font(&self, name: &str) -> Option<&FontStyle> {
        self.styles.iter().find_map(|s| match &s.look {
            StyleLook::Font(font) if s.name == name => Some(font),
            _ => None,
        })
    }

    fn paragraph(&self, name: &str) -> Option<(&TextStyle, &ParagraphStyle)> {
        self.styles.iter().find_map(|s| match &s.look {
            StyleLook::Paragraph(look) if s.name == name => Some((s, look)),
            _ => None,
        })
    }

    fn cell(&self, name: &str) -> Option<&CellStyle> {
        self.styles.iter().find_map(|s| match &s.look {
            StyleLook::Cell(look) if s.name == name => Some(look),
            _ => None,
        })
    }

    /// Whether the form looks like this, with the same names.
    fn fits(&self, source: &DesignSource) -> bool {
        let shown = |s: &TextStyle| (s.to_string(), s.hide_when.clone());
        let sorted = |styles: &[TextStyle]| {
            let mut styles: Vec<_> = styles.iter().map(shown).collect();
            styles.sort();
            styles
        };
        if sorted(&self.styles) != sorted(&source.styles) {
            return false;
        }
        let name = |style: Option<usize>| Some(source.styles.get(style?)?.name.as_str());
        let Ok(lines) = matched(source, self) else {
            return false;
        };
        if check_marks(source, &lines).is_err() {
            return false;
        }
        source.parts.iter().all(|part| {
            let Some(line) = lines.get(&part.line) else {
                return true;
            };
            let same = |own: Option<&str>, wanted: &str| own.map_or(true, |own| own == wanted);
            let end = part.start + part.len;
            let mut inside = line.fonts.iter();
            let is_whole = part.font.is_none()
                || !inside.any(|(at, name)| {
                    (part.start + 1..end).contains(at) && name != line.font_at(part.start)
                });
            let is_shown = !line.is_blank_cell();
            is_whole
                && (!is_shown || same(name(part.font), line.font_at(part.start)))
                && (!is_shown || same(name(part.paragraph), &line.paragraph))
                && same(name(part.cell), &line.cell)
        })
    }
}

/// A line with its styles, also if spaces at its beginning are missing in one of the
/// two: the text of an element is shown without those in front of its first line.
fn matched_line<'c>(own: &str, line: &'c StyledLine) -> Option<Cow<'c, StyledLine>> {
    if own == line.text {
        return Some(Cow::Borrowed(line));
    }
    // A new table can have another name, and so can those behind it.
    if begun(own).is_some() && begun(&line.text).is_some() {
        return Some(Cow::Owned(StyledLine {
            text: own.to_owned(),
            ..line.clone()
        }));
    }
    let text = line.text.trim_start();
    if own.trim_start() != text {
        return None;
    }
    let (before, now) = (line.text.len() - text.len(), own.len() - text.len());
    let fonts = line.fonts.iter();
    let fonts = fonts.map(|(at, name)| ((*at).max(before) - before + now, name.clone()));
    Some(Cow::Owned(StyledLine {
        text: own.to_owned(),
        fonts: fonts.collect(),
        ..line.clone()
    }))
}

/// The line with the names that the buttons have now. A new one can get another name
/// than in the text, as that comes from its label.
fn with_own_names(own: &str, buttons: &[Range<usize>], line: &StyledLine) -> Option<StyledLine> {
    let blanks = |text: &str| text.len() - text.trim_start().len();
    let (mut own_at, mut at) = (blanks(own), blanks(&line.text));
    let mut text = line.text[..at].to_owned();
    let mut fonts = line.fonts.clone();
    for button in buttons {
        let before = own.get(own_at..button.start)?;
        let rest = line.text[at..].strip_prefix(before)?;
        let name = &rest[..rest.starts_with('[').then(|| rest.find(']'))?? + 1];
        let end = at + before.len() + name.len();
        text += before;
        text += &own[button.clone()];
        for (font, old) in fonts.iter_mut().zip(&line.fonts) {
            if old.0 >= end {
                font.0 = old.0 - end + text.len();
            }
        }
        (own_at, at) = (button.end, end);
    }
    text += &line.text[at..];
    Some(StyledLine {
        text,
        fonts,
        ..line.clone()
    })
}

/// The line with the mark of a cell and the next one as one line. The text of an element is
/// shown like this if the first line of a cell was emptied.
fn joined(mark: &StyledLine, next: &StyledLine) -> Option<StyledLine> {
    let is_alone = cell_mark(&mark.text) == Some(mark.text.len());
    if !is_alone || cell_mark(&next.text).is_some() || is_table_line(&next.text) {
        return None;
    }
    let before = mark.text.len() + 1;
    let fonts = next.fonts.iter();
    Some(StyledLine {
        text: format!("{} {}", mark.text, next.text),
        fonts: fonts
            .map(|(at, name)| (at + before, name.clone()))
            .collect(),
        paragraph: next.paragraph.clone(),
        cell: mark.cell.clone(),
    })
}

/// The line if it is the one with this number, also if its buttons have other names.
fn with_names<'c>(
    source: &DesignSource,
    number: usize,
    own: &str,
    line: &'c StyledLine,
) -> Option<Cow<'c, StyledLine>> {
    matched_line(own, line).or_else(|| {
        let first = source.parts.partition_point(|p| p.line < number);
        let parts = source.parts[first..].iter();
        let parts = parts.take_while(|p| p.line == number);
        let named = [
            TextPartKind::Button,
            TextPartKind::Piece,
            TextPartKind::Rule,
        ];
        let buttons = parts.filter(|p| named.contains(&p.kind));
        let buttons: Vec<_> = buttons.map(|p| p.start..p.start + p.len).collect();
        let named = with_own_names(own, &buttons, line);
        let named = named.filter(|_| !buttons.is_empty());
        let same = named.as_ref().and_then(|line| matched_line(own, line));
        same.map(|line| Cow::Owned(line.into_owned()))
    })
}

/// The lines of a form by their numbers.
fn matched<'c>(
    source: &DesignSource,
    changes: &'c StyleChanges,
) -> Outcome<BTreeMap<usize, Cow<'c, StyledLine>>> {
    let present = source.text.lines().enumerate();
    let present: Vec<(usize, &str)> = present
        .map(|(i, line)| (i, line.trim_end()))
        .filter(|l| !l.1.is_empty())
        .collect();
    let mut out = BTreeMap::new();
    let mut lines = changes.lines.iter().peekable();
    for (number, own) in &present {
        let Some(line) = lines.next() else { break };
        let mut found = with_names(source, *number, own, line);
        if found.is_none() {
            let line = lines.peek().and_then(|next| joined(line, next));
            let same = line.as_ref();
            let same = same.and_then(|line| with_names(source, *number, own, line));
            found = same.map(|line| Cow::Owned(line.into_owned()));
            lines.next_if(|_| found.is_some());
        }
        out.insert(
            *number,
            found.ok_or_else(|| format!("the line '{own}' got another text"))?,
        );
    }
    match present.len() == out.len() && lines.next().is_none() {
        true => Ok(out),
        false => Err("the form got another number of lines".into()),
    }
}

/// Refuses names of styles in places where they mean nothing.
fn check_marks(source: &DesignSource, lines: &BTreeMap<usize, Cow<'_, StyledLine>>) -> Outcome<()> {
    for (number, line) in lines {
        let first = source.parts.partition_point(|p| p.line < *number);
        let parts = source.parts[first..].iter();
        let parts: Vec<_> = parts.take_while(|p| p.line == *number).collect();
        let text = &line.text;
        let is_cell = parts.first().is_some_and(|p| p.cell.is_some());
        if line.cell != DEFAULT_STYLE && !is_cell {
            return Err(format!(
                "the line '{text}': the look '{}' has to be at the first line of a cell that does \
                 not belong to a merged one",
                line.cell
            ));
        }
        let is_empty = cell_mark(text) == Some(text.len());
        if line.paragraph != DEFAULT_STYLE && !is_empty && parts.is_empty() {
            return Err(format!(
                "the line '{text}': the paragraph style '{}' has to be at a line with a text or \
                 field",
                line.paragraph
            ));
        }
        let is_end = super::sections::mark_of_line(text).is_some_and(|m| m.1);
        if is_end && parts.iter().all(|p| p.paragraph.is_none()) && line.paragraph != DEFAULT_STYLE
        {
            return Err(format!(
                "the line '{text}': the end of a section belongs to the paragraph in front of it, \
                 so it cannot have the paragraph style '{}'",
                line.paragraph
            ));
        }
        for (i, (at, name)) in line.fonts.iter().enumerate() {
            let next = line.fonts.get(i + 1).map_or(text.len(), |f| f.0);
            let covered = text.get(*at..next).unwrap_or_default();
            let mut shown = parts.iter().filter(|p| p.font.is_some());
            let has_text = shown.any(|p| p.start < next && *at < p.start + p.len);
            if !has_text && !covered.trim().is_empty() && name != DEFAULT_STYLE {
                return Err(format!(
                    "the line '{text}': '{{{name}}}' is in front of '{}', which has no font here",
                    covered.trim()
                ));
            }
        }
    }
    Ok(())
}

/// Whether the text of an element can have a section with styles.
pub(crate) fn can_have_styles(source: &DesignSource) -> bool {
    use DesignKind::*;
    matches!(source.kind, Form | Subform | Page | Help)
}

/// A section with a formula that hides paragraphs.
pub(crate) struct HideSection {
    heading: String,
    names: Vec<String>,
    formula: String,
}

/// Takes the sections with formulas that hide paragraphs out of the text of an element.
pub(crate) fn take_hide_formulas(
    source: &DesignSource,
    text: &str,
) -> Outcome<(String, Vec<HideSection>)> {
    let mut found: Vec<HideSection> = Vec::new();
    if !can_have_styles(source) {
        return Ok((text.to_owned(), found));
    }
    let mut rest = String::new();
    let mut is_inside = false;
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("---- ");
        if let Some(heading) = heading.and_then(|h| h.strip_suffix(" ----")) {
            // An element without texts shows the numbers of the styles only.
            let is_known = || source.codes.iter().any(|c| c.heading() == heading);
            let names = styles_of_hide_heading(heading).filter(|_| !is_known());
            is_inside = names.is_some();
            if let Some(names) = names {
                found.push(HideSection {
                    heading: heading.to_owned(),
                    names: names.into_iter().map(str::to_owned).collect(),
                    formula: String::new(),
                });
                continue;
            }
        }
        match found.last_mut().filter(|_| is_inside) {
            Some(section) => section.formula += line,
            None => rest += line,
        }
    }
    let mut seen: Vec<&str> = Vec::new();
    for section in &mut found {
        section.formula.truncate(section.formula.trim_end().len());
        let heading = &section.heading;
        if section.formula.trim().is_empty() {
            return Err(format!("{heading}: the code is missing"));
        }
        for name in &section.names {
            if seen.contains(&&name[..]) {
                return Err(format!("{heading}: '{name}' has a formula already"));
            }
            seen.push(name);
        }
    }
    Ok((rest, found))
}

/// Give the styles the formulas of the sections. Each style that is hidden by a formula
/// needs one, and no other has one. `lines` are those of the styles, and `number` is that
/// of the first one.
fn set_formulas(
    source: &DesignSource,
    styles: &mut [TextStyle],
    sections: &[HideSection],
    lines: &[&str],
    number: usize,
) -> Outcome<()> {
    for section in sections {
        for name in &section.names {
            let heading = &section.heading;
            let is_named = |s: &&mut TextStyle| s.kind() == StyleKind::Paragraph && s.name == *name;
            let Some(style) = styles.iter_mut().find(is_named) else {
                let number = name.strip_prefix("style ").unwrap_or_default();
                let is_old = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
                return Err(match is_old {
                    true => format!(
                        "{heading}: older texts have numbers here, now it is the names of the \
                         paragraph styles: read the element again"
                    ),
                    false => format!("{heading}: there is no paragraph style '{name}'"),
                });
            };
            if !hides_by_formula(style) {
                return Err(format!(
                    "{heading}: the line of the paragraph style '{name}' needs \
                     'hidden by a formula'"
                ));
            }
            style.hide_when = Some(section.formula.clone());
        }
    }
    let olds = same_styles(source, styles);
    for (style, old) in styles.iter().zip(olds) {
        // One that is not readable stays as it is.
        let is_unknown = |old: usize| {
            let old = &source.styles[old];
            hides_by_formula(old) && old.hide_when.is_none()
        };
        let has_formula = style.hide_when.is_some() || old.is_some_and(is_unknown);
        if hides_by_formula(style) && !has_formula {
            let name = &style.name;
            let start = format!("paragraph {name}:");
            let line = lines.iter().position(|l| l.trim().starts_with(&start));
            let line = number + line.unwrap_or(0);
            return Err(format!(
                "line {line}: 'hidden by a formula' of the paragraph style '{name}' needs the section \
                 '---- paragraph {name}, hide when (formula) ----'"
            ));
        }
    }
    Ok(())
}

/// Takes the section `styles` and the names of styles in the lines out of a text,
/// which is that of an element up to its first code. `formulas` are the other sections.
///
/// Without the section, the text is one without styles, and the element keeps them.
pub(crate) fn take_styles(
    source: &DesignSource,
    text: &str,
    formulas: &[HideSection],
) -> Outcome<(String, Option<StyleChanges>)> {
    if !can_have_styles(source) {
        return Ok((text.to_owned(), None));
    }
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let first = lines.iter().position(|l| *l == TEXT_HEADING);
    let find = |heading: &str| {
        let last = lines.iter().rposition(|l| *l == heading);
        last.filter(|l| first.map_or(true, |f| f < *l))
    };
    let last = [
        FIELDS_HEADING,
        BUTTONS_HEADING,
        IMAGES_HEADING,
        EMBEDDED_HEADING,
        HOTSPOTS_HEADING,
        SECTIONS_HEADING,
    ];
    let last = last.into_iter();
    let last = { last }.find_map(find);
    let end = last.unwrap_or(lines.len());
    let begin = first.map_or(end, |f| f + 1);
    let head = first.unwrap_or(end);
    let own_name = |name: &str| source.styles.iter().any(|s| s.name == name);
    let Some(heading) = lines[..head].iter().position(|l| *l == HEADING) else {
        for (i, line) in lines[begin..end].iter().enumerate() {
            let mut marks = read_marks(line).1.into_iter();
            let is_mark =
                |name: &str| own_name(name) && !source.text.contains(&format!("{{{name}}}"));
            if let Some((_, name)) = marks.find(|m| is_mark(m.1)) {
                return Err(format!(
                    "line {}: '{{{name}}}' is the name of a style, but the line '{HEADING}' is \
                     missing",
                    begin + i + 1
                ));
            }
        }
        let own = hide_formulas(&source.styles);
        let is_own = |s: &&HideSection| own.iter().any(|(h, f)| *h == s.heading && *f == s.formula);
        if let Some(section) = formulas.iter().find(|s| !is_own(s)) {
            return Err(format!(
                "{}: this needs the line '{HEADING}' with the paragraph styles",
                section.heading
            ));
        }
        return Ok((text.to_owned(), None));
    };

    let mut styles = read_styles(source, &lines[heading + 1..head], heading + 2)?;
    let own = &lines[heading + 1..head];
    set_formulas(source, &mut styles, formulas, own, heading + 2)?;
    let mut out = StyleChanges {
        styles,
        ..Default::default()
    };
    let mut plain: Vec<String> = lines[..heading].iter().map(|l| (*l).to_owned()).collect();
    plain.extend(first.map(|f| lines[f].to_owned()));
    for (i, line) in lines[begin..end].iter().enumerate() {
        let line = read_line(&out, line).map_err(|e| format!("line {}: {e}", begin + i + 1))?;
        plain.push(line.text.clone());
        if !line.text.is_empty() {
            out.lines.push(line);
        }
    }
    plain.extend(lines[end..].iter().map(|l| (*l).to_owned()));
    let olds = same_styles(source, &out.styles);
    for (new, old) in out.styles.iter().zip(olds) {
        let old = old.map(|old| &source.styles[old].look);
        if let (Some(StyleLook::Font(old)), StyleLook::Font(new)) = (old, &new.look) {
            if old != new {
                out.replaced.push((old.clone(), new.clone()));
            }
        }
    }
    // Without any text left, the styles that it had are gone too.
    let is_same =
        |a: &TextStyle, b: &TextStyle| a.to_string() == b.to_string() && a.hide_when == b.hide_when;
    let is_known = |s: &TextStyle| source.styles.iter().any(|o| is_same(o, s));
    let is_gone = out.lines.is_empty() && out.styles.iter().all(is_known);
    let is_same = is_gone || out.fits(source);
    Ok((plain.join("\n"), (!is_same).then_some(out)))
}

fn hides_by_formula(style: &TextStyle) -> bool {
    matches!(&style.look, StyleLook::Paragraph(look) if look.is_hidden_by_formula())
}

/// Which style of the element each of the new ones was: that with the same name,
/// else one with the same look or at the same place whose name is gone.
fn same_styles(source: &DesignSource, new: &[TextStyle]) -> Vec<Option<usize>> {
    let old = &source.styles;
    let mut out: Vec<Option<usize>> = vec![None; new.len()];
    let place = |styles: &[TextStyle], at: usize| {
        let kind = styles[at].kind();
        styles[..at].iter().filter(|s| s.kind() == kind).count()
    };
    for pass in 0..3 {
        for i in 0..new.len() {
            if out[i].is_some() {
                continue;
            }
            let found = (0..old.len()).find(|n| {
                let same_kind = old[*n].kind() == new[i].kind();
                let is_gone = !new.iter().any(|s| s.has_name_of(&old[*n]));
                let fits = match pass {
                    0 => old[*n].has_name_of(&new[i]),
                    1 => is_gone && old[*n].look == new[i].look,
                    _ => is_gone && place(old, *n) == place(new, i),
                };
                same_kind && fits && !out.contains(&Some(*n))
            });
            out[i] = found;
        }
    }
    out
}

/// The lines of the section. `number` is that of the first one.
fn read_styles(source: &DesignSource, lines: &[&str], number: usize) -> Outcome<Vec<TextStyle>> {
    let mut out: Vec<TextStyle> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fail = |detail: String| Err(format!("line {}: {detail}", number + i));
        let style = match TextStyle::parse(line.trim()) {
            Ok(style) => style,
            Err(detail) => return fail(detail),
        };
        let name = &style.name;
        let same_name =
            |s: &&TextStyle| s.name == *name && (name != DEFAULT_STYLE || s.kind() == style.kind());
        if out.iter().any(|s| same_name(&s)) {
            return fail(format!("the style '{name}' is there twice"));
        }
        let what = match style.kind() {
            StyleKind::Font => "fonts",
            _ => "cells",
        };
        let is_same = |s: &&TextStyle| s.kind() != StyleKind::Paragraph && s.look == style.look;
        if let Some(other) = out.iter().find(is_same) {
            return fail(format!(
                "the {what} '{}' and '{name}' look the same, so that Notes cannot tell them \
                 apart: use only one of them",
                other.name
            ));
        }
        out.push(style);
    }
    let missing = source
        .styles
        .iter()
        .find(|s| s.name == DEFAULT_STYLE && !out.iter().any(|o| o.has_name_of(s)));
    if let Some(style) = missing {
        return Err(format!("the line '{style}' is missing"));
    }
    let olds = same_styles(source, &out);
    for (style, old) in out.iter_mut().zip(olds) {
        let old = old.map(|old| source.styles[old].numbers.clone());
        style.numbers = old.unwrap_or_default();
    }
    Ok(out)
}

fn read_line(changes: &StyleChanges, line: &str) -> Outcome<StyledLine> {
    let (text, marks) = read_marks(line);
    let mut out = StyledLine {
        text: text.trim_end().to_owned(),
        paragraph: DEFAULT_STYLE.to_owned(),
        cell: DEFAULT_STYLE.to_owned(),
        fonts: Vec::new(),
    };
    let bars = cell_mark(&text);
    let mut marks = marks.into_iter().peekable();
    let at_bars = marks.next_if(|m| Some(m.0) == bars && changes.cell(m.1).is_some());
    if let Some((_, name)) = at_bars {
        out.cell = name.to_owned();
    }
    let begin = bars.map(|bars| bars + 1);
    for (i, (at, name)) in marks.enumerate() {
        if changes.font(name).is_some() {
            out.fonts.push((at, name.to_owned()));
        } else if changes.cell(name).is_some() && name != DEFAULT_STYLE {
            return Err(format!(
                "'{{{name}}}' is the look of a cell and has to be directly behind the '|' that \
                 begins it, with a blank after it"
            ));
        } else if changes.paragraph(name).is_none() {
            return Err(format!(
                "'{{{name}}}': there is no style with this name; write '{{{{{name}}}' for the \
                 text itself"
            ));
        } else if i == 0 && (at == 0 || Some(at) == begin) {
            out.paragraph = name.to_owned();
        } else {
            return Err(format!(
                "'{{{name}}}' is a paragraph style and has to be at the beginning of the line, \
                 or in a cell behind the '|' and a blank"
            ));
        }
    }
    Ok(out)
}

/// Give the texts and fields of forms, subforms and pages other fonts and
/// paragraph styles. Each has its note ID and how it should look.
///
/// The names of styles are stored in the element if they are not those that
/// [`DesignSource::styles`] would find without them. Returns `None` if nothing is
/// different. Numbers and dates in the formulas that hide paragraphs follow `locale`.
///
/// Returns an error, and never a partial result, if a text is stored in a way that
/// does not allow it. Only ODS 55 can be written.
pub fn change_styles(
    db: &Database,
    forms: &[(u32, StyleChanges)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Option<Vec<u8>>> {
    check_version(db, "form")?;
    let mut out: Option<Vec<u8>> = None;
    for (id, changes) in forms {
        let new = match &out {
            Some(bytes) => change_form(&Database::open(bytes)?, *id, changes, locale, changed)?,
            None => change_form(db, *id, changes, locale, changed)?,
        };
        out = new.or(out);
    }
    Ok(out)
}

fn change_form(
    db: &Database,
    id: u32,
    changes: &StyleChanges,
    locale: &Locale,
    changed: Timedate,
) -> Result<Option<Vec<u8>>> {
    let source = source_of(db, id)?;
    let mut changes = changes.clone();
    let formulas = compile_formulas(&source.title, &mut changes.styles, locale, changed)?;
    if changes.fits(&source) {
        return Ok(None);
    }
    // The first text of all brings the first styles, and the first table a look of cells.
    for kind in [StyleKind::Font, StyleKind::Paragraph, StyleKind::Cell] {
        let is_given = |s: &&TextStyle| s.kind() == kind;
        let has_some = changes.styles.iter().any(|s| is_given(&s));
        // A text for an empty element does not have to name the usual look.
        let is_new = |s: &&TextStyle| {
            !has_some || s.name == DEFAULT_STYLE && !changes.styles.iter().any(|c| c.has_name_of(s))
        };
        let styles = source.styles.iter().filter(is_given).filter(is_new);
        let styles: Vec<TextStyle> = styles.cloned().collect();
        if styles.is_empty() {
            continue;
        }
        changes.styles.extend(styles);
        if changes.fits(&source) {
            return Ok(None);
        }
    }
    let looks = restyle(db, id, &source, &mut changes, &formulas, changed)?;
    let fits = |bytes: &[u8]| -> Result<bool> {
        let source = source_of(&Database::open(bytes)?, id)?;
        Ok(changes.fits(&source))
    };
    if let Some(bytes) = &looks {
        if fits(bytes)? {
            return Ok(looks);
        }
    }
    // The names are not those that the styles get by themselves.
    let names = stored_styles(&changes.styles);
    let bytes = match &looks {
        Some(bytes) => store_names(&Database::open(bytes)?, id, &source.title, &names, changed)?,
        None => store_names(db, id, &source.title, &names, changed)?,
    };
    match fits(&bytes)? {
        true => Ok(Some(bytes)),
        false => Err(refuse(
            &source.title,
            "these styles cannot be stored: a text of this form is not like others",
        )),
    }
}

/// The formulas that hide paragraphs, compiled, by their text. The styles get the text that
/// the element will show.
fn compile_formulas(
    title: &str,
    styles: &mut [TextStyle],
    locale: &Locale,
    changed: Timedate,
) -> Result<HashMap<String, Vec<u8>>> {
    let mut out = HashMap::new();
    for style in styles {
        let Some(text) = &mut style.hide_when else {
            continue;
        };
        let named = |error: String| {
            let name = &style.name;
            refuse(
                title,
                format!("paragraph {name}, hide when (formula): {error}"),
            )
        };
        let formula = Formula::parse(text, locale).map_err(|e| named(e.to_string()))?;
        let compiled = formula.compile(locale, changed)?;
        let shown = Formula::from_compiled(&compiled).map_err(|e| named(e.to_string()))?;
        *text = shown.source(&Locale::us());
        out.insert(text.clone(), compiled);
    }
    Ok(out)
}

fn source_of(db: &Database, id: u32) -> Result<DesignSource> {
    let source = db.design_source(&find_note(db, id, "form")?);
    source.ok_or_else(|| refuse("form", "is no design element"))
}

/// The typefaces of an element.
pub(super) struct Faces {
    by_number: HashMap<u8, String>,
    new: Vec<(u8, String)>,
    /// The item that lists them, if there is one.
    stored: Option<Vec<u8>>,
}

impl Faces {
    /// `fonts` is the item that lists them.
    pub(super) fn read(body: &Body<'_>, fonts: Option<&NoteItem<'_>>) -> Self {
        let mut out = Self {
            by_number: fonts.map(|i| font_faces(i.data())).unwrap_or_default(),
            new: Vec::new(),
            stored: fonts.map(|i| i.data().to_vec()),
        };
        // Numbers that are used without a name are not free.
        let is_button = |p: &Part<'_>| p.signature == BUTTON && p.body.len() >= 12;
        let used = body.parts.iter().filter(|p| has_font(p) || is_button(p));
        for part in used {
            let face = part.body[font_place(part)];
            let name = || format!("typeface {face}");
            out.by_number.entry(face).or_insert_with(name);
        }
        out
    }

    /// The number of a typeface that is there.
    pub(super) fn face(&self, font: &FontStyle) -> Outcome<u8> {
        let mut found = self.by_number.iter().filter(|f| *f.1 == font.face);
        let found = font.known_face().or_else(|| found.next().map(|f| *f.0));
        found.ok_or_else(|| format!("the typeface {} is not there", font.face))
    }

    /// Add the new ones to the item, or make one.
    pub(super) fn store(
        &self,
        record: &mut Record,
        image: &mut Image<'_>,
        title: &str,
    ) -> Result<()> {
        if self.new.is_empty() {
            return Ok(());
        }
        let list = self.list(title, self.stored.as_deref().unwrap_or_default())?;
        if let Some(at) = record.position(FONTS) {
            return record.replace_at(at, title, vec![list]);
        }
        let kind = FieldKind::RichText;
        let number = image.all_name_numbers(&[(FONTS, kind)])?;
        let (name, same_type) = number[0];
        // As Notes does it, neither signed nor encrypted.
        let (flags, value) = match same_type {
            true => (ITEM_NO_TYPE_WORD, list),
            false => (0, [&1u16.to_le_bytes()[..], &list].concat()),
        };
        let sequence = record.sequence_number();
        let added = record.add_raw(name, flags, 0, sequence, value);
        added.ok_or_else(|| refuse(title, "has too many typefaces"))?;
        Ok(())
    }

    /// The number of a typeface, which can be a new one.
    pub(super) fn number(&mut self, title: &str, font: &FontStyle) -> Result<u8> {
        if let Some(number) = font.known_face() {
            return Ok(number);
        }
        let mut found = self.by_number.iter().filter(|f| *f.1 == font.face);
        if let Some((number, _)) = found.next() {
            return Ok(*number);
        }
        let mut free = (FIRST_FACE..=u8::MAX).filter(|n| !self.by_number.contains_key(n));
        let number = free.next();
        let number = number.ok_or_else(|| refuse(title, "has too many typefaces"))?;
        self.by_number.insert(number, font.face.clone());
        self.new.push((number, font.face.clone()));
        Ok(number)
    }

    /// The list of the element with the new ones.
    fn list(&self, title: &str, old: &[u8]) -> Result<Vec<u8>> {
        let mut entries = Vec::new();
        let mut others = Vec::new();
        for record in walk_cd(old).records {
            match record.signature == FONT_TABLE && record.body.len() >= 2 {
                true => entries.extend(&record.body[2..]),
                false => others.extend(record.bytes),
            }
        }
        for (number, name) in &self.new {
            let mut entry = vec![*number, font_family(name)];
            let name = encode_text(title, name)?;
            entry.extend(&name[..name.len().min(FACE - 3)]);
            entry.resize(FACE, 0);
            entries.extend(entry);
        }
        let count = u16::try_from(entries.len() / FACE).unwrap_or(u16::MAX);
        let body = [&count.to_le_bytes()[..], &entries].concat();
        Ok([long(title, FONT_TABLE, &body)?, others].concat())
    }
}

/// The kind of a typeface as in Windows, for computers that do not have it.
pub(crate) fn font_family(name: &str) -> u8 {
    const FIXED: [&str; 4] = ["courier", "consolas", "mono", "lucida console"];
    const SERIF: [&str; 7] = [
        "times", "georgia", "garamond", "cambria", "palatino", "bookman", "century",
    ];
    // All others are TrueType.
    const BITMAPS: [&str; 5] = [
        "courier",
        "ms sans serif",
        "ms serif",
        "small fonts",
        "system",
    ];
    let name = name.to_lowercase();
    let is = |list: &[&str]| list.iter().any(|n| name.contains(n));
    let family = match (is(&FIXED), is(&SERIF)) {
        (true, _) => 0x31,
        (_, true) => 0x12,
        _ => 0x22,
    };
    match BITMAPS.contains(&&name[..]) {
        true => family,
        false => family | 4,
    }
}

/// Write the fonts and paragraph styles. New styles get their numbers.
fn restyle(
    db: &Database,
    id: u32,
    source: &DesignSource,
    changes: &mut StyleChanges,
    formulas: &HashMap<String, Vec<u8>>,
    changed: Timedate,
) -> Result<Option<Vec<u8>>> {
    let lines = matched(source, changes).map_err(|e| refuse(&source.title, e))?;
    check_marks(source, &lines).map_err(|e| refuse(&source.title, e))?;
    rewrite(db, id, changed, |plan, faces| {
        let title = plan.title;
        plan.set_paragraphs(source, changes, formulas)?;
        plan.set_hide_formulas(source, changes, formulas)?;
        let lines = matched(source, changes).map_err(|e| refuse(title, e))?;
        plan.set_fonts(source, changes, &lines, faces)?;
        let mut looks = BTreeMap::new();
        for part in source.parts.iter().filter(|p| p.cell.is_some()) {
            let look = lines.get(&part.line).and_then(|l| changes.cell(&l.cell));
            if let (Some(at), Some(look)) = (plan.number(part), look) {
                looks.insert(at, look);
            }
        }
        plan.set_cells(&looks)
    })
}

/// Change the records of a form. Returns `None` if they are the same after that.
pub(super) fn rewrite(
    db: &Database,
    id: u32,
    changed: Timedate,
    change: impl FnOnce(&mut Plan<'_, '_>, &mut Faces) -> Result<()>,
) -> Result<Option<Vec<u8>>> {
    let source = source_of(db, id)?;
    let title = &source.title;
    let note = find_note(db, id, "form")?;
    let names = db.bucket_descriptor_block()?;
    let items = db.note_items(&note);
    let named = |i: &NoteItem<'_>, wanted: &str| {
        let name = names.as_ref().and_then(|n| n.name(i.name_id));
        name.is_some_and(|n| n.eq_ignore_ascii_case(wanted))
    };
    let bodies = items.iter().enumerate().filter(|i| named(i.1, "$Body"));
    let bodies: Vec<(usize, &[u8])> = bodies.map(|(i, item)| (i, item.data())).collect();
    let body = Body::read(title, &bodies)?;
    let mut faces = Faces::read(&body, items.iter().find(|i| named(i, FONTS)));

    let mut plan = Plan::new(title, &body);
    change(&mut plan, &mut faces)?;
    let new_bodies = plan.finish(&bodies);

    let mut record = Record::read(db, &note, title)?;
    let mut image = Image::new(db, Some(next_time(db, changed)?))?;
    let changed = next_time(db, changed)?;
    let mut is_same = true;
    record.count_version(changed);
    // The last one first, so that the numbers still fit.
    for ((item, old), (_, data)) in bodies.iter().zip(&new_bodies).rev() {
        if old != data {
            is_same = false;
            record.replace_at(*item, title, rich_text(title, data, &[])?)?;
        }
    }
    if is_same {
        return Ok(None);
    }
    faces.store(&mut record, &mut image, title)?;
    record.take_items(&["$Signature"]);
    store_in(&mut image, &note, record)?;
    design_changed(&mut image, changed)?;
    image.finish().map(Some)
}

/// Store the names of the styles in a field of the element.
fn store_names(
    db: &Database,
    id: u32,
    title: &str,
    lines: &[String],
    changed: Timedate,
) -> Result<Vec<u8>> {
    let changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let note = find_note(db, id, "form")?;
    let mut record = Record::read(db, &note, title)?;
    record.count_version(changed);
    record.take_items(&["$Signature", STYLE_NAMES]);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut new = name_lists(&lines)?;
    // It can be long, and no view shows it.
    new.summary = Some(false);
    let number = image.all_name_numbers(&[(STYLE_NAMES, new.kind)])?;
    record.add_value(STYLE_NAMES, number[0].0, number[0].1, new)?;
    store_in(&mut image, &note, record)?;
    design_changed(&mut image, changed)?;
    image.finish()
}

/// The names of styles as a list, or as several ones if they are too long for one.
fn name_lists(lines: &[&str]) -> Result<Encoded> {
    let mut lists: Vec<Vec<&str>> = vec![Vec::new()];
    let mut size = 0;
    for line in lines {
        // Each line has its length in the list.
        let len = encode_lmbcs(line).len() + 2;
        if size + len > MAX_NAME_LIST {
            lists.push(Vec::new());
            size = 0;
        }
        size += len;
        lists.last_mut().expect("there is one").push(line);
    }
    let encoded = |list: &Vec<&str>| encode_value(STYLE_NAMES, FieldValue::TextList(list));
    let mut out = encoded(&lists[0])?;
    for list in &lists[1..] {
        out.values.extend(encoded(list)?.values);
    }
    Ok(out)
}

/// The record with the formula of a paragraph style.
fn formula_record(title: &str, number: u16, formula: &[u8]) -> Result<Vec<u8>> {
    let mut body = vec![0; FORMULA];
    body[..2].copy_from_slice(&number.to_le_bytes());
    body.extend(formula);
    long(title, STYLE_FORMULA, &body)
}

/// Where the font is in the contents of a text or field.
fn font_place(part: &Part<'_>) -> usize {
    match part.signature {
        FIELD => FIELD_FONT,
        BUTTON => BUTTON_FONT,
        _ => 0,
    }
}

/// The records of a color after a text or field.
fn color_records(color: Option<[u8; 3]>, highlight: u8) -> Vec<u8> {
    match color {
        Some(rgb) if highlight == 0 && color_number(rgb).1 => Vec::new(),
        Some([red, green, blue]) => short(COLOR, &[1, highlight, red, green, blue, 0]),
        None => short(COLOR, &[8, highlight, 0, 0, 0, 0]),
    }
}

/// The four bytes of a font that has another look now, and its colors, if they
/// are other ones.
fn new_font(
    title: &str,
    (old, colors): ([u8; 4], &[&[u8]]),
    (before, after): (&FontStyle, &FontStyle),
    faces: &mut Faces,
) -> Result<([u8; 4], Option<Vec<u8>>)> {
    let mut font = old;
    if before.face != after.face {
        font[0] = faces.number(title, after)?;
    }
    if before.attributes != after.attributes {
        let mut visible = FontStyle::visible(old[1]);
        if after.attributes & !visible != 0 {
            // The effect uses the same bits.
            visible = u8::MAX;
        }
        font[1] = old[1] & !visible | after.attributes;
    }
    font[3] = after.size;
    if before.color == after.color {
        return Ok((font, None));
    }
    font[2] = after.color.map_or(0, |rgb| color_number(rgb).0);
    let highlight = colors.first().and_then(|c| c.get(1));
    let highlight = highlight.map_or(0, |flags| flags & HIGHLIGHT);
    Ok((font, Some(color_records(after.color, highlight))))
}

impl<'a> Plan<'_, 'a> {
    /// The enclosure of a text or field that has nothing else in it.
    fn own_enclosure(&self, at: usize) -> Option<std::ops::Range<usize>> {
        let parts = &self.body.parts;
        let is_own = |of: u16| {
            let signature = parts[at].signature;
            of == signature || signature == FIELD && of == FIELD_ID
        };
        let range = self.enclosure(at)?;
        let body = parts[range.start].body;
        let of = body.get(body.len().checked_sub(2)?..)?;
        is_own(u16::from_le_bytes([of[0], of[1]])).then_some(range)
    }

    /// The numbers of the records with the colors of a text or field.
    fn colors(&self, at: usize) -> Vec<usize> {
        let range = self.own_enclosure(at).map_or(at..at, |r| at + 1..r.end);
        let parts = &self.body.parts;
        let colors = range.filter(|i| parts[*i].signature == COLOR);
        // The second one of a field is the background of its control.
        let is_field = parts[at].signature == FIELD;
        colors.take(if is_field { 1 } else { usize::MAX }).collect()
    }

    fn set_fonts(
        &mut self,
        source: &DesignSource,
        changes: &StyleChanges,
        lines: &BTreeMap<usize, Cow<'_, StyledLine>>,
        faces: &mut Faces,
    ) -> Result<()> {
        // What the lines say about each record, with the places in its text.
        let mut wanted: BTreeMap<usize, Vec<(usize, &FontStyle)>> = BTreeMap::new();
        for part in &source.parts {
            let Some(line) = lines.get(&part.line) else {
                continue;
            };
            let end = part.start + part.len;
            let inside = |at: usize| part.start < at && at < end;
            if part.kind != TextPartKind::Text {
                if let Some((_, name)) = line.fonts.iter().find(|f| inside(f.0)) {
                    let piece = &line.text[part.start..end.min(line.text.len())];
                    return self.fail(format!("'{piece}': '{{{name}}}' cannot be inside of it"));
                }
            }
            let Some(own) = part.font.and_then(|n| source.styles.get(n)) else {
                continue;
            };
            let own = &own.name[..];
            if line.is_blank_cell() && own != DEFAULT_STYLE && changes.font(own).is_some() {
                continue;
            }
            let Some(record) = self.number(part) else {
                return self.fail(format!("the line '{}' cannot be changed", line.text));
            };
            let runs = wanted.entry(record).or_default();
            let begin = [(part.start, line.font_at(part.start))];
            let others = line.fonts.iter().filter(|f| inside(f.0));
            let others = others.map(|f| (f.0, &f.1[..]));
            for (at, name) in begin.into_iter().chain(others) {
                // A form without texts has no default.
                if let Some(font) = changes.font(name) {
                    runs.push((at - part.start + part.offset, font));
                }
            }
        }
        for at in 0..self.body.parts.len() {
            let part = &self.body.parts[at];
            if ![TEXT, FIELD].contains(&part.signature) || part.body.len() < font_place(part) + 4 {
                continue;
            }
            let place = font_place(part);
            let Ok(old) = <[u8; 4]>::try_from(&part.body[place..place + 4]) else {
                continue;
            };
            let colors = self.colors(at);
            let records: Vec<&[u8]> = colors.iter().map(|i| self.body.parts[*i].body).collect();
            let mut before = FontStyle::read(old, &faces.by_number);
            records.iter().for_each(|color| before.read_color(color));

            let mut runs = wanted.remove(&at).unwrap_or_default();
            if runs.is_empty() {
                let new = changes.replaced.iter().find(|r| r.0 == before);
                runs.extend(new.map(|r| (0, &r.1)));
            }
            runs.sort_by_key(|r| r.0);
            runs.dedup_by(|b, a| a.1 == b.1);
            match &runs[..] {
                [] => {}
                [(_, font)] => {
                    let look = (&before, *font);
                    let (font, new) = new_font(self.title, (old, &records), look, faces)?;
                    self.set_font(at, font, new, &colors)?;
                }
                _ => {
                    let mut pieces = Vec::new();
                    let text = self.text(at);
                    for (i, (start, font)) in runs.iter().enumerate() {
                        let start = if i == 0 { 0 } else { *start };
                        let end = runs.get(i + 1).map_or(text.len(), |r| r.0);
                        let look = (&before, *font);
                        let new = new_font(self.title, (old, &records), look, faces)?;
                        let old = || colors.iter().flat_map(|i| self.body.parts[*i].raw);
                        let colors = new.1.unwrap_or_else(|| old().copied().collect());
                        pieces.push((text[start..end].to_owned(), new.0, colors));
                    }
                    self.split(at, &pieces, &colors)?;
                }
            }
        }
        Ok(())
    }

    /// Give a text or field another font, and other colors if there are some.
    fn set_font(
        &mut self,
        at: usize,
        font: [u8; 4],
        new_colors: Option<Vec<u8>>,
        colors: &[usize],
    ) -> Result<()> {
        let part = &self.body.parts[at];
        let place = part.bytes.len() - part.body.len() + font_place(part);
        if part.bytes[place..place + 4] == font && new_colors.is_none() {
            return Ok(());
        }
        let mut record = part.raw.to_vec();
        record[place..place + 4].copy_from_slice(&font);
        let first = colors.first().filter(|first| {
            let mut others = self.body.parts[*first + 1..].iter();
            let mut others = others.by_ref().take_while(|p| p.signature != END);
            part.signature == FIELD && others.any(|p| p.signature == COLOR)
        });
        if let (Some(new), Some(first)) = (&new_colors, first) {
            // It stays in front of the background of the control, also if the number in
            // the font is enough.
            let new = match new.is_empty() {
                true => match color_by_number(font[2].into()) {
                    Some([red, green, blue]) => short(COLOR, &[1, 0, red, green, blue, 0]),
                    None => short(COLOR, &[9, 0, 0, 0, 0, 0]),
                },
                false => new.clone(),
            };
            self.replaced[*first] = Some(new);
        } else if let Some(new) = new_colors {
            record.resize(record.len().next_multiple_of(2), 0);
            for i in colors {
                self.replaced[*i] = Some(Vec::new());
            }
            if self.own_enclosure(at).is_some() {
                record.extend(new);
            } else if !new.is_empty() {
                if part.signature == FIELD {
                    return self.fail("a field is stored in an unknown way");
                }
                record = enclosed(TEXT, &[&record, &new]);
            }
        }
        self.replaced[at] = Some(record);
        Ok(())
    }

    /// Divide a text into several ones with their fonts and colors.
    fn split(
        &mut self,
        at: usize,
        pieces: &[(String, [u8; 4], Vec<u8>)],
        colors: &[usize],
    ) -> Result<()> {
        let range = self.own_enclosure(at).unwrap_or(at..at + 1);
        let mut others = range.clone().skip(1).take(range.len().saturating_sub(2));
        if others.any(|i| i != at && !colors.contains(&i)) {
            let text = self.text(at);
            return self.fail(format!("'{}' is stored in an unknown way", text.trim()));
        }
        let mut out = Vec::new();
        for (text, font, colors) in pieces {
            let body = [&font[..], &encode_text(self.title, text)?].concat();
            let text = long(self.title, TEXT, &body)?;
            match colors.is_empty() {
                true => out.extend(text),
                false => out.extend(enclosed(TEXT, &[&text, colors])),
            }
        }
        for i in range.clone() {
            self.replaced[i] = Some(Vec::new());
        }
        self.replaced[range.start] = Some(out);
        Ok(())
    }

    /// Change the formulas of the paragraph styles that the element has already. Some have
    /// one of their own, and others use that of another style.
    fn set_hide_formulas(
        &mut self,
        source: &DesignSource,
        changes: &StyleChanges,
        formulas: &HashMap<String, Vec<u8>>,
    ) -> Result<()> {
        let title = self.title;
        let parts = &self.body.parts;
        let mut definitions: BTreeMap<u16, usize> = BTreeMap::new();
        let mut own: BTreeMap<u16, usize> = BTreeMap::new();
        let mut shared: BTreeMap<u16, (u16, Vec<usize>)> = BTreeMap::new();
        for (i, part) in parts.iter().enumerate() {
            match (part.signature, number_of(part), shared_formula(part)) {
                (STYLE_DEFINITION, Some(number), _) => {
                    definitions.insert(number, i);
                }
                (STYLE_FORMULA, Some(number), _) => {
                    own.insert(number, i);
                }
                (SHARED_FORMULA, _, Some((from, to))) => {
                    shared.entry(to).or_insert((from, Vec::new())).1.push(i);
                }
                _ => {}
            }
        }
        let formula_at = |i: usize| parts[i].body.get(FORMULA..).unwrap_or_default();
        let stored = |number: u16| {
            let from = shared.get(&number).and_then(|s| own.get(&s.0));
            own.get(&number).or(from).map(|i| formula_at(*i))
        };
        // The styles with another formula than before.
        let mut wanted: BTreeMap<u16, Option<&[u8]>> = BTreeMap::new();
        for style in &changes.styles {
            for number in style.numbers.iter().filter(|n| definitions.contains_key(n)) {
                let mut olds = source.styles.iter();
                let old = olds.find(|s| s.numbers.contains(number));
                // That of a style without a line is not shown before it has a name.
                let is_same = match (&style.hide_when, old) {
                    (new, Some(old)) => *new == old.hide_when,
                    (None, None) => true,
                    (Some(new), None) => {
                        stored(*number) == formulas.get(new).map(|formula| &formula[..])
                    }
                };
                if !is_same {
                    let new = style.hide_when.as_ref().and_then(|f| formulas.get(f));
                    wanted.insert(*number, new.map(|f| &f[..]));
                }
            }
        }
        if wanted.is_empty() {
            return Ok(());
        }
        let new_of = |number: u16| {
            wanted
                .get(&number)
                .map_or_else(|| stored(number), |new| *new)
        };
        let mut added: Vec<(usize, Vec<u8>)> = Vec::new();
        for (number, definition) in &definitions {
            let new = new_of(*number);
            let is_own = own.get(number);
            // Another style can have another formula now.
            let from = shared.get(number);
            let is_shared = is_own.is_none() && from.is_some_and(|s| new_of(s.0) == new);
            if let Some((_, records)) = from.filter(|_| !is_shared || new.is_none()) {
                for i in records {
                    self.replaced[*i] = Some(Vec::new());
                }
            }
            match (new, is_own) {
                (Some(new), Some(i)) if formula_at(*i) != new => {
                    self.replaced[*i] = Some(formula_record(title, *number, new)?);
                }
                (None, Some(i)) => self.replaced[*i] = Some(Vec::new()),
                (Some(new), None) if !is_shared => {
                    added.push((*definition, formula_record(title, *number, new)?));
                }
                _ => {}
            }
        }
        for (definition, record) in added {
            self.add_behind(definition, &record);
        }
        Ok(())
    }

    /// Change the definitions of paragraph styles, and which of them a paragraph has.
    fn set_paragraphs(
        &mut self,
        source: &DesignSource,
        changes: &mut StyleChanges,
        formulas: &HashMap<String, Vec<u8>>,
    ) -> Result<()> {
        let title = self.title;
        let parts = &self.body.parts;
        let known = |p: &&Part<'_>| [STYLE, STYLE_DEFINITION].contains(&p.signature);
        let mut last = parts.iter().filter(known).filter_map(number_of).max();
        // Those that are used get a number, and those with a formula, which needs a place.
        let used: Vec<&str> = changes.lines.iter().map(|l| &l.paragraph[..]).collect();
        for style in &mut changes.styles {
            let is_used = used.contains(&&style.name[..]);
            let StyleLook::Paragraph(look) = &style.look else {
                continue;
            };
            let formula = style.hide_when.as_ref().and_then(|f| formulas.get(f));
            if style.numbers.is_empty() && (is_used || formula.is_some()) {
                let next = last.map_or(Some(1), |n| n.checked_add(1));
                let next = next.ok_or_else(|| refuse(title, "has too many paragraph styles"))?;
                last = Some(next);
                let body = look.new_definition(next);
                self.definitions
                    .extend(long(title, STYLE_DEFINITION, &body)?);
                if let Some(formula) = formula {
                    self.definitions
                        .extend(formula_record(title, next, formula)?);
                }
                style.numbers.push(next);
            }
        }
        for (i, part) in parts.iter().enumerate() {
            if part.signature != STYLE_DEFINITION {
                continue;
            }
            let number = number_of(part);
            let style = changes.styles.iter().find_map(|s| match &s.look {
                StyleLook::Paragraph(p) if number.is_some_and(|n| s.numbers.contains(&n)) => {
                    Some(p)
                }
                _ => None,
            });
            let before = ParagraphStyle::read(part.body);
            if let Some(style) = style.filter(|s| **s != before) {
                let body = style.write(&before, part.body);
                self.replaced[i] = Some(long(title, STYLE_DEFINITION, &body)?);
            }
        }

        let lines = matched(source, changes).map_err(|e| refuse(title, e))?;
        // The number that each paragraph gets, and a line of it.
        let mut wanted: BTreeMap<usize, (u16, &str)> = BTreeMap::new();
        for (number, line) in &lines {
            let first = source.parts.partition_point(|p| p.line < *number);
            let own = source.parts[first..]
                .iter()
                .take_while(|p| p.line == *number);
            // The mark of a cell is in front of the paragraph.
            let own = { own }.find_map(|p| {
                let at = self.number(p)?;
                let marks = [CELLS, TABLE_ENDS].concat();
                (!marks.contains(&parts[at].signature)).then_some((at, p.paragraph))
            });
            let Some((at, shown)) = own else {
                continue;
            };
            let shown = shown.and_then(|n| source.styles.get(n));
            let is_kept = shown.map_or(true, |s| changes.paragraph(&s.name).is_some());
            // The end of a section is in the paragraph of the line in front of it.
            let is_end = super::sections::mark_of_line(&line.text).is_some_and(|m| m.1);
            if is_end || line.is_blank_cell() && is_kept {
                continue;
            }
            let Some((style, _)) = changes.paragraph(&line.paragraph) else {
                continue;
            };
            let place = parts[..at].iter().rposition(|p| p.signature == STYLE);
            let start = parts[..at].iter().rposition(|p| p.signature == PARAGRAPH);
            let is_present = |s: &TextStyle| s.numbers.iter().any(|n| style.numbers.contains(n));
            if place < start && shown.is_some_and(is_present) {
                continue;
            }
            let (Some(place), true) = (place, place >= start) else {
                return self.fail(format!(
                    "the paragraph with '{}' is stored in an unknown way",
                    line.text
                ));
            };
            let present = number_of(&parts[place]).unwrap_or_default();
            let new = match style.numbers.contains(&present) {
                true => present,
                false => style.numbers.first().copied().unwrap_or(present),
            };
            match wanted.get(&place) {
                Some((other, text)) if *other != new => {
                    return self.fail(format!(
                        "the lines '{text}' and '{}' are one paragraph: both need the same \
                         paragraph style",
                        line.text
                    ));
                }
                _ => wanted.insert(place, (new, &line.text)),
            };
        }
        for (place, (number, _)) in wanted {
            if number_of(&parts[place]) != Some(number) {
                self.replaced[place] = Some(short(STYLE, &number.to_le_bytes()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create_database;
    use crate::design::insert_own_note;
    use crate::element::replace_element_file;
    use nsf_core::NoteClass;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const STYLES: &str = "\
        font default: sans-serif 10\n\
        font f1: Arial 16, bold, dark blue\n\
        paragraph default: plain\n\
        paragraph p2: centered\n\
        cell default: plain\n";
    const TABLES: &str = "\n---- tables ----\nt1: fixed width\n    columns: 0cm\n";

    fn paragraph(number: u8) -> Vec<u8> {
        [short(PARAGRAPH, &[]), short(STYLE, &[number, 0])].concat()
    }

    fn text(font: [u8; 4], text: &str) -> Vec<u8> {
        long("", TEXT, &[&font, text.as_bytes()].concat()).unwrap()
    }

    /// A form with a title in the middle, two lines in one paragraph and a cell.
    fn form() -> (Vec<u8>, u32) {
        form_with_cell(1, "Cell")
    }

    fn form_with_cell(style: u8, cell: &str) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let define = |number: u16, look: &str| {
            let look = ParagraphStyle::parse(look).unwrap();
            long("", STYLE_DEFINITION, &look.new_definition(number)).unwrap()
        };
        let plain = [1, 0, 0, 10];
        let body = [
            short(PARAGRAPH, &[]),
            define(1, "plain"),
            define(2, "centered"),
            short(STYLE, &[2, 0]),
            text([5, 1, 10, 16], "Title"),
            paragraph(1),
            text(plain, "Name: {f1}\0More of it"),
            paragraph(1),
            short(0xA3, &[0; 8]),
            short(
                0xA4,
                &[0, 1, 0, 0, 0, 0, 0, 0, 0x55, 0, 0x11, 0x11, 1, 1, 0, 0],
            ),
            paragraph(style),
            text(plain, cell),
            short(0xA5, &[]),
            paragraph(1),
            text(plain, "End"),
        ];
        let mut face = vec![1, 0, 5, 0x22];
        face.extend(b"Arial");
        face.resize(2 + FACE, 0);
        let fonts = long("", FONT_TABLE, &face).unwrap();
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, b"C".to_vec()),
            ("$Body", 1, 0, body.concat()),
            (FONTS, 1, 0, fonts),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    #[test]
    fn blank_cells_keep_their_style() {
        let (raw, id) = form_with_cell(2, "\t");
        let (new, _) = changed(&raw, id, &[("End\n", "End\nMore\n")]);
        let db = Database::open(&new).unwrap();
        let source = source_of(&db, id).unwrap();
        let mut parts = source.parts.iter().filter(|p| p.paragraph.is_some());
        let blank =
            |p: &&nsf_core::TextPart| source.text.lines().nth(p.line).unwrap().starts_with('|');
        let part = parts.find(blank).unwrap();
        assert_eq!(source.styles[part.paragraph.unwrap()].name, "p2");
    }

    const HIDE_P2: &str = "\n---- paragraph p2, hide when (formula) ----\nA = 1\n";

    /// The numbers of the styles with formulas, and of those that use them.
    type Formulas = (Vec<(u16, String)>, Vec<(u16, u16)>);

    fn formulas_of(raw: &[u8], id: u32) -> Formulas {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "form").unwrap();
        let (mut own, mut shared) = (Vec::new(), Vec::new());
        for item in db.note_items(&note) {
            let names = db.bucket_descriptor_block().unwrap().unwrap();
            if names.name(item.name_id) != Some("$Body") {
                continue;
            }
            for record in walk_cd(item.data()).records {
                let word = |at: usize| u16::from(record.body[at]);
                if record.signature == STYLE_FORMULA {
                    let formula = Formula::from_compiled(&record.body[FORMULA..]).unwrap();
                    own.push((word(0), formula.source(&Locale::us())));
                } else if record.signature == SHARED_FORMULA {
                    shared.push((word(0), word(2)));
                }
            }
        }
        (own, shared)
    }

    #[test]
    fn formulas_hide_paragraphs() {
        let (raw, id) = form();
        let hidden = ("p2: centered", "p2: centered, hidden by a formula");
        let end = ("columns: 0cm\n", &*format!("columns: 0cm\n{HIDE_P2}"));
        let (new, text) = changed(&raw, id, &[hidden, end]);
        assert_eq!(formulas_of(&new, id).0, [(2, "A = 1".to_owned())]);

        // Another formula, and the same for two styles.
        let (other, _) = changed(&new, id, &[("A = 1", "@IsNewDoc | A = 2")]);
        assert_eq!(
            formulas_of(&other, id).0,
            [(2, "@IsNewDoc | A = 2".to_owned())]
        );
        let more = [
            (
                "p2: centered, hidden by a formula",
                "p2: centered, hidden by a formula\nparagraph hint: left 5cm, hidden by a formula",
            ),
            ("End\n", "{hint}End\n"),
            ("paragraph p2, hide", "paragraph p2, hint, hide"),
        ];
        let (two, long) = changed(&new, id, &more);
        let same = |n| (n, "A = 1".to_owned());
        let mut found = formulas_of(&two, id).0;
        found.sort();
        assert_eq!(found, [same(2), same(3)]);
        // A style without a line keeps it.
        let (unused, _) = changed(&two, id, &[("{hint}End\n", "End\n")]);
        assert_eq!(formulas_of(&unused, id).0.len(), 2);
        // Each gets its own.
        let own = "p2, hide when (formula) ----\nA = 1\n\n---- paragraph hint, hide when (formula) ----\nB";
        let (_, _) = changed(
            &two,
            id,
            &[("p2, hint, hide when (formula) ----\nA = 1", own)],
        );
        assert!(long.contains("---- paragraph p2, hint, hide when (formula) ----"));

        let none = [(", hidden by a formula", ""), (HIDE_P2, "")];
        let (old, _) = changed(&new, id, &none);
        assert!(formulas_of(&old, id).0.is_empty());

        let cases = [
            (
                HIDE_P2,
                "",
                "needs the section '---- paragraph p2, hide when",
            ),
            (
                ", hidden by a formula",
                "",
                "'p2' needs 'hidden by a formula'",
            ),
            (
                "paragraph p2, hide",
                "paragraph p2, x, hide",
                "no paragraph style 'x'",
            ),
            (
                "paragraph p2, hide",
                "paragraph p2, f1, hide",
                "no paragraph style 'f1'",
            ),
            (
                "paragraph p2, hide",
                "paragraph p2, p2, hide",
                "'p2' has a formula already",
            ),
            (
                "paragraph p2, hide",
                "paragraph style 2, hide",
                "older texts have numbers",
            ),
            ("A = 1\n", "", "the code is missing"),
            ("A = 1\n", "A = \n", "paragraph p2, hide when (formula):"),
        ];
        for (old, new_text, expected) in cases {
            let error = write(&new, id, &with(&text, &[(old, new_text)])).unwrap_err();
            let error = error.to_string();
            assert!(error.contains(expected), "{new_text}: {error}");
        }
        // Without the styles, the sections cannot be changed.
        let start = text.find("---- styles").unwrap();
        let plain = [&text[..start], &text[text.find("---- text").unwrap()..]].concat();
        let plain = plain
            .replace("{p2}", "")
            .replace("{f1}T", "T")
            .replace("{{", "{");
        assert!(write(&new, id, &plain).unwrap().is_none());
        let error = write(&new, id, &plain.replace("A = 1", "A = 2")).unwrap_err();
        assert!(error
            .to_string()
            .contains("needs the line '---- styles ----'"));
    }

    /// A form where the paragraph `B` uses the formula that belongs to that of `A`.
    fn with_shared_formula() -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let define = |number: u16, look: &str| {
            let look = ParagraphStyle::parse(look).unwrap();
            long("", STYLE_DEFINITION, &look.new_definition(number)).unwrap()
        };
        let formula = Formula::parse("X = 1", &Locale::us()).unwrap();
        let formula = formula.compile(&Locale::us(), TIME).unwrap();
        let plain = [1, 0, 0, 10];
        let body = [
            short(PARAGRAPH, &[]),
            define(1, "plain"),
            short(STYLE, &[1, 0]),
            text(plain, "Title"),
            short(PARAGRAPH, &[]),
            define(2, "hidden by a formula"),
            formula_record("", 2, &formula).unwrap(),
            short(STYLE, &[2, 0]),
            text(plain, "A"),
            short(PARAGRAPH, &[]),
            define(3, "centered, hidden by a formula"),
            short(STYLE, &[3, 0]),
            short(SHARED_FORMULA, &[2, 0, 3, 0]),
            text(plain, "B"),
            paragraph(3),
            text(plain, "C"),
        ];
        let items = [
            ("$TITLE", 0x500, ITEM_SUMMARY, b"Form".to_vec()),
            ("$Flags", 0x500, ITEM_SUMMARY, b"C".to_vec()),
            ("$Body", 1, 0, body.concat()),
        ];
        let id = insert_own_note(&mut image, NoteClass::FORM, &items, TIME).unwrap();
        (image.finish().unwrap(), id)
    }

    #[test]
    fn shared_formulas_are_shown_and_divided() {
        let (raw, id) = with_shared_formula();
        let text = text_of(&raw, id);
        let heading = "---- paragraph default, p2, hide when (formula) ----\nX = 1\n";
        assert!(text.contains(heading), "{text}");
        let formula = |number, text: &str| (number, text.to_owned());

        // Both together keep what they share.
        let (new, _) = changed(&raw, id, &[("X = 1", "X = 2")]);
        assert_eq!(
            formulas_of(&new, id),
            (vec![formula(2, "X = 2")], vec![(2, 3)])
        );
        // Only one of them.
        let divided = "---- paragraph default, hide when (formula) ----\nX = 1\n\n\
                       ---- paragraph p2, hide when (formula) ----\nX = 2\n";
        let (new, _) = changed(&raw, id, &[(heading, divided)]);
        let expected = vec![formula(2, "X = 2"), formula(3, "X = 1")];
        assert_eq!(formulas_of(&new, id), (expected, Vec::new()));
        // The one that has the formula loses it.
        let rest = "---- paragraph default, hide when (formula) ----\nX = 1\n";
        let changes = [(heading, rest), ("p2: hidden by a formula", "p2: plain")];
        let (new, _) = changed(&raw, id, &changes);
        assert_eq!(
            formulas_of(&new, id),
            (vec![formula(3, "X = 1")], Vec::new())
        );
        // The paragraph with the record goes, and another one has the style.
        let (new, _) = changed(&raw, id, &[("B\n", "")]);
        let expected = vec![formula(3, "X = 1"), formula(2, "X = 1")];
        assert_eq!(formulas_of(&new, id), (expected, Vec::new()));
    }

    #[test]
    fn a_control_behind_a_shared_formula_gets_a_text() {
        let (raw, id) = with_shared_formula();
        let fields = "C\n\n---- fields ----\nX: choices, editable\n    shown as: combo box\n    \
                      control: 5cm wide\n    choice: One\n";
        let (labeled, _) = changed(&raw, id, &[("B\n", "B [X]\n"), ("C\n", fields)]);
        let (alone, _) = changed(&labeled, id, &[("B [X]\n", "[X]\n")]);
        let db = Database::open(&alone).unwrap();
        let note = find_note(&db, id, "form").unwrap();
        let items = db.note_items(&note);
        let body = items.iter().find(|i| i.data().starts_with(&[0x81, 2]));
        let records = walk_cd(body.unwrap().data()).records;
        let at = records.iter().position(|r| r.signature == CONTROL).unwrap();
        // The formula, the empty text, and the beginning of the field.
        let before: Vec<u16> = records[at - 3..at].iter().map(|r| r.signature).collect();
        assert_eq!(before, [SHARED_FORMULA, TEXT, BEGIN]);
        assert_eq!(records[at - 2].body.len(), 4);
    }

    fn text_of(raw: &[u8], id: u32) -> String {
        let db = Database::open(raw).unwrap();
        source_of(&db, id).unwrap().text(None)
    }

    fn write(raw: &[u8], id: u32, text: &str) -> Result<Option<Vec<u8>>> {
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes)
    }

    fn with(text: &str, changes: &[(&str, &str)]) -> String {
        changes.iter().fold(text.to_owned(), |text, (old, new)| {
            assert_eq!(text.matches(old).count(), 1, "{old}");
            text.replace(old, new)
        })
    }

    /// Changes the text, which has to be the same afterwards.
    fn changed(raw: &[u8], id: u32, changes: &[(&str, &str)]) -> (Vec<u8>, String) {
        let edited = with(&text_of(raw, id), changes);
        let new = write(raw, id, &edited).unwrap().unwrap();
        let text = text_of(&new, id);
        let sorted = |text: &str| {
            let mut lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
            // The order of the styles is not kept.
            let end = lines.iter().position(|l| *l == TEXT_HEADING).unwrap();
            lines[..end].sort_unstable();
            lines.join("\n")
        };
        assert_eq!(sorted(&text), sorted(&edited));
        (new, text)
    }

    fn has_names(raw: &[u8], id: u32) -> bool {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        let has = items
            .iter()
            .any(|i| names.name(i.name_id) == Some(STYLE_NAMES));
        has
    }

    #[test]
    fn styles_are_shown() {
        let (raw, id) = form();
        let expected = format!(
            "title: Form\n\n---- styles ----\n{STYLES}\n---- text ----\n{{p2}}{{f1}}Title\n\
             Name: {{{{f1}}\nMore of it\n[table t1]\n| Cell\n[end of table]\nEnd\n{TABLES}"
        );
        assert_eq!(text_of(&raw, id), expected);
        assert!(write(&raw, id, &expected).unwrap().is_none());
        // Without the section, the styles stay.
        let plain = "title: Form\n\n---- text ----\nTitle\nName: {f1}\nMore of it\n\
                     [table t1]\n| Cell\n[end of table]\nEnd\n";
        let plain = &format!("{plain}{TABLES}");
        assert!(write(&raw, id, plain).unwrap().is_none());
        let new = write(&raw, id, &with(plain, &[("Title", "New")])).unwrap();
        let new = text_of(&new.unwrap(), id);
        assert_eq!(new, with(&expected, &[("Title", "New")]));
    }

    #[test]
    fn long_lists_of_names() {
        let lines: Vec<String> = (0..1500)
            .map(|i| format!("paragraph p{i}: left {i}cm, right 2cm, hidden in web browsers = {i}"))
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(name_lists(&lines[..100]).unwrap().values.len(), 1);
        assert_eq!(name_lists(&lines).unwrap().values.len(), 4);
        assert_eq!(name_lists(&[]).unwrap().values.len(), 1);
        // The reader gets all of them.
        let (raw, id) = form();
        let mut own: Vec<String> = vec!["font big: Arial 16, bold, dark blue".into()];
        own.extend(
            (0..1500).map(|i| format!("font x{i}: Arial {}, italic, #0{:05x}", 9 + i % 20, i)),
        );
        let db = Database::open(&raw).unwrap();
        own.rotate_left(1);
        let new = store_names(&db, id, "Form", &own, TIME).unwrap();
        assert!(text_of(&new, id).contains("{big}Title"));
    }

    #[test]
    fn looks_are_changed() {
        let (raw, id) = form();
        let (new, _) = changed(
            &raw,
            id,
            &[("Arial 16, bold, dark blue", "Verdana 20, #102030")],
        );
        assert!(!has_names(&new, id));
        let (new, _) = changed(&new, id, &[("p2: centered", "p2: left 5%, bullets")]);
        let (new, _) = changed(
            &new,
            id,
            &[(": sans-serif 10", ": Times New Roman 9, italic")],
        );
        // Back again, it is the same as before.
        let edited = with(&text_of(&raw, id), &[("Name", "Name")]);
        let new = write(&new, id, &edited).unwrap().unwrap();
        assert_eq!(text_of(&new, id), edited);
    }

    #[test]
    fn styles_are_added_named_and_removed() {
        let (raw, id) = form();
        let names = [
            ("font f1:", "font title:"),
            ("paragraph p2:", "paragraph middle:"),
            ("{p2}{f1}", "{middle}{title}"),
        ];
        let (new, _) = changed(&raw, id, &names);
        assert!(has_names(&new, id));
        // They keep the order that the user has given them.
        let title = "font title: Arial 16, bold, dark blue\n";
        let default = "font default: sans-serif 10\n";
        let text = with(&text_of(&new, id), &[(title, ""), (default, "")]);
        let start = [default, "font big: Arial 30\n", title].concat();
        let text = with(
            &text,
            &[("- styles ----\n", &format!("- styles ----\n{start}"))],
        );
        let ordered = write(&new, id, &text).unwrap().unwrap();
        assert_eq!(text_of(&ordered, id), text);

        // Another name and another look at once.
        let both = [
            (
                "paragraph middle: centered",
                "paragraph head: right aligned",
            ),
            ("{middle}", "{head}"),
        ];
        let (other, _) = changed(&new, id, &both);
        let db = Database::open(&other).unwrap();
        assert!(source_of(&db, id)
            .unwrap()
            .styles
            .iter()
            .any(|s| s.numbers == [2]));

        // A part of a line, a cell, a new line and a style that nothing has.
        let more = [
            (
                "\nparagraph default",
                "\nfont label: Arial 8, red\nparagraph default",
            ),
            (
                "\nparagraph middle",
                "\nfont later: Georgia 9\nparagraph right: right aligned\nparagraph middle",
            ),
            ("More of it", "More {label}of{default} it"),
            ("Cell", "{right}{label}Cell"),
            ("End", "End\n{middle}{title}Last"),
        ];
        let (new, text) = changed(&new, id, &more);
        // Another change keeps the names, and all text can lose its style.
        let (new, _) = changed(
            &new,
            id,
            &[("Arial 8, red", "Arial 8, green"), ("End", "The end")],
        );
        let without = [
            ("{middle}{title}Title", "Title"),
            ("\n{middle}{title}Last", ""),
            ("paragraph middle: centered\n", ""),
        ];
        let (_, text_after) = changed(&new, id, &without);
        assert!(text.contains("middle") && !text_after.contains("middle"));
    }

    #[test]
    fn the_default_can_be_unused() {
        let (raw, id) = form();
        let changes = [
            ("Name", "{f1}Name"),
            ("More", "{f1}More"),
            ("Cell", "{f1}Cell"),
            ("End", "{f1}End"),
        ];
        let (new, text) = changed(&raw, id, &changes);
        assert!(text.contains("font default: sans-serif 10"));
        changed(&new, id, &[("{f1}End", "End")]);
    }

    #[test]
    fn mistakes_have_a_place() {
        let (raw, id) = form();
        let db = Database::open(&raw).unwrap();
        let text = text_of(&raw, id);
        let place = |old: &str, new: &str| {
            let text = with(&text, &[(old, new)]);
            let found = crate::check_element_file(&db, id, 0, &text, &Locale::us(), TIME).unwrap();
            let marked = found.iter().map(|p| {
                let line = text.lines().nth(p.line).unwrap();
                line[p.start..p.end].to_owned()
            });
            marked.collect::<Vec<_>>()
        };
        assert!(place("Name", "Name").is_empty());
        assert_eq!(place("bold,", "bolt,"), ["bolt"]);
        assert_eq!(place("p2: centered", "p2: midle"), ["midle"]);
        assert_eq!(place("Cell", "{x}Cell"), ["{x}"]);
        assert_eq!(place("Cell", "{p2}Cell"), Vec::<String>::new());
        assert_eq!(place("Name", "{p2}Name"), ["{p2}Name: {{f1}"]);
        let hidden = "p2: hidden by a formula";
        assert_eq!(place("p2: centered", hidden), ["hidden by a formula"]);
        let heading = "---- paragraph p2, hide when (formula) ----";
        let end = |code: &str| format!("columns: 0cm\n\n{heading}\n{code}\n");
        assert_eq!(place("columns: 0cm\n", &end("A = 1")), ["p2"]);
        assert_eq!(place("columns: 0cm\n", &end("A = = 1")), ["p2", "="]);
    }

    #[test]
    fn wrong_styles_are_refused() {
        let (raw, id) = form();
        let text = text_of(&raw, id);
        let cases = [
            ("Arial 16", "Arial", "line 5: style f1: 'Arial' is no font"),
            ("bold,", "bolt,", "line 5: style f1: 'bolt' is no color"),
            (
                "p2: centered",
                "p2: midle",
                "line 7: style p2: 'midle' is no property",
            ),
            (
                "p2: centered",
                "f1: centered",
                "line 7: the style 'f1' is there twice",
            ),
            (
                "font default: sans-serif 10\n",
                "",
                "'font default: sans-serif 10' is missing",
            ),
            (
                "Arial 16, bold, dark blue",
                "sans-serif 10",
                "'default' and 'f1' look the same",
            ),
            (
                "{f1}Title",
                "{f3}Title",
                "line 11: '{f3}': there is no style",
            ),
            ("Cell", "Cell {p2}x", "'{p2}' is a paragraph style"),
            ("Name", "{p2}Name", "are one paragraph"),
            ("| Cell", "|{p2}", "behind the '|' and a blank"),
            ("| Cell", "| {c1}Cell", "'{c1}': there is no style"),
            ("cell default: plain", "cell default: plane", "'plane'"),
            (
                "cell default: plain\n",
                "",
                "'cell default: plain' is missing",
            ),
            (
                "cell default: plain",
                "cell default: plain\ncell a: plain",
                "the cells 'default' and 'a' look the same",
            ),
            (
                "p2: centered",
                "p2: hidden by a formula",
                "'hidden by a formula' of the paragraph style 'p2' needs the section",
            ),
            (
                "---- styles ----\n",
                "",
                "is the name of a style, but the line",
            ),
        ];
        for (old, new, expected) in cases {
            let error = write(&raw, id, &with(&text, &[(old, new)])).unwrap_err();
            let error = error.to_string();
            assert!(error.contains(expected), "{new}: {error}");
        }
        let start = text.find("---- styles").unwrap();
        let end = text.find("---- text").unwrap();
        let without = [&text[..start], &text[end..]].concat();
        let error = write(&raw, id, &without).unwrap_err().to_string();
        assert!(
            error.contains("the line '---- styles ----' is missing"),
            "{error}"
        );
    }

    #[test]
    fn an_emptied_line_joins_the_next_one() {
        let line = |text: &str, cell: &str| StyledLine {
            text: text.into(),
            fonts: vec![(1, "f1".into())],
            paragraph: "p1".into(),
            cell: cell.into(),
        };
        let found = joined(&line("||", "red"), &line("a b", DEFAULT_STYLE)).unwrap();
        let expected = StyledLine {
            fonts: vec![(4, "f1".into())],
            ..line("|| a b", "red")
        };
        assert_eq!(format!("{found:?}"), format!("{expected:?}"));
        for (mark, next) in [("|| a", "b"), ("|", "| b"), ("|", "[table t2]"), ("a", "b")] {
            assert!(joined(&line(mark, "red"), &line(next, "red")).is_none());
        }
    }
}

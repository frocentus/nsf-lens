//! Change the records of a form: its texts, fields and paragraphs.

use std::collections::{BTreeMap, BTreeSet};

use nsf_core::{
    decode_lmbcs, ButtonLook, DesignSource, HotspotRecords, SectionRecords, TextPart, TextPartKind,
};

use super::*;
use crate::events::event_records;

pub(super) const STYLE_DEFINITION: u16 = 0xFF82;
pub(super) const STYLE_FORMULA: u16 = 0xFFBB;
/// The number of a paragraph style, and that of another one that has its formula too.
pub(super) const SHARED_FORMULA: u16 = 0xBC;
/// What belongs to paragraph styles and not to the paragraph that it is in.
pub(super) const DEFINITIONS: [u16; 3] = [STYLE_DEFINITION, STYLE_FORMULA, SHARED_FORMULA];
const CLIENT_EVENT: u16 = 0xFF5F;
/// The compiled script of a button.
const BUTTON_SCRIPT: u16 = 0xFFB1;
const FLAGS: u16 = 0x62;
/// Records that begin a cell.
pub(super) const CELLS: [u16; 2] = [0xA4, 0xD0];
/// Records that end a table, a hotspot, a section and so on.
const ENDS: [u16; 8] = [0xA5, 0xD1, 0xAA, 0xAE, 0x7F, 0xFFCD, 0xFFE7, 0xB9];
const HOTSPOTS: [u16; 3] = [0xFFA9, 0xFFAD, 0xFF7E];
const HOTSPOT_ENDS: [u16; 3] = [0xAA, 0xAE, 0x7F];

const NOT_IN_LINK: &str = "a field, button or image cannot be put into a link";

/// What is written at a place in a text.
enum Piece {
    Text(String),
    Records(Vec<u8>, Mark),
}

/// What records do that are new in a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// A hotspot begins, so they belong to what follows.
    Begin,
    End,
    Other,
}

impl Mark {
    fn of(part: &LinePart) -> Mark {
        match part {
            LinePart::Piece(piece) if piece.kind == PieceKind::HotspotBegin => Mark::Begin,
            LinePart::Piece(piece) if piece.kind == PieceKind::HotspotEnd => Mark::End,
            LinePart::Present(name) if hotspots::name_of(name).is_some() => Mark::Begin,
            LinePart::Present(name) if pieces::ended(name).is_some() => Mark::End,
            _ => Mark::Other,
        }
    }

    /// Where the first hotspot begins that does not end in the same pieces.
    fn begun(pieces: &[Piece]) -> Option<usize> {
        let mut open = Vec::new();
        for (i, piece) in pieces.iter().enumerate() {
            match piece {
                Piece::Records(_, Mark::Begin) => open.push(i),
                Piece::Records(_, Mark::End) => {
                    open.pop();
                }
                _ => {}
            }
        }
        open.first().copied()
    }
}

/// A change in all of the text of a record.
struct TextEdit {
    start: usize,
    end: usize,
    new: Vec<Piece>,
}

/// The new state of the records of a form.
pub(super) struct Plan<'b, 'a> {
    pub(super) title: &'b str,
    pub(super) body: &'b Body<'a>,
    /// New contents of records; nothing for those that are removed.
    pub(super) replaced: Vec<Option<Vec<u8>>>,
    /// New records in front of each record, and after the last one.
    pub(super) before: Vec<Vec<u8>>,
    texts: BTreeMap<usize, Vec<TextEdit>>,
    /// The names of the buttons, with the numbers of their records.
    buttons: BTreeMap<String, usize>,
    /// The same for computed texts, subforms and so on.
    pub(super) pieces: BTreeMap<String, usize>,
    /// Those that have marks in the text.
    pub(super) hotspots: Vec<HotspotRecords>,
    pub(super) sections: Vec<SectionRecords>,
    /// New definitions of styles, and those whose paragraph is removed.
    pub(super) definitions: Vec<u8>,
}

impl<'b, 'a> Plan<'b, 'a> {
    pub(super) fn new(title: &'b str, body: &'b Body<'a>) -> Self {
        let count = body.parts.len();
        Self {
            title,
            body,
            replaced: vec![None; count],
            before: vec![Vec::new(); count + 1],
            texts: BTreeMap::new(),
            buttons: BTreeMap::new(),
            pieces: BTreeMap::new(),
            hotspots: hotspots::find(body),
            sections: sections::find(body),
            definitions: Vec::new(),
        }
    }

    pub(super) fn fail<T>(&self, detail: impl Into<String>) -> Result<T> {
        Err(refuse(self.title, detail))
    }

    /// The record of a field and the records around it that belong to it.
    fn field(&self, name: &str) -> Result<(std::ops::Range<usize>, usize)> {
        let parts = &self.body.parts;
        let found = parts.iter().enumerate();
        let found = found.filter(|(_, p)| p.signature == FIELD);
        let mut found = found.filter(|(_, p)| field_name(p.body).as_deref() == Some(name));
        let (Some((at, _)), None) = (found.next(), found.next()) else {
            return self.fail(format!("the field {name} is not there exactly once"));
        };
        let range = self.enclosure(at);
        let range = range.filter(|r| {
            let fields = parts[r.clone()].iter().filter(|p| p.signature == FIELD);
            fields.count() == 1
        });
        let range = range.ok_or_else(|| {
            refuse(
                self.title,
                format!("the field {name} is stored in an unknown way"),
            )
        })?;
        Ok((range, at))
    }

    /// Find the buttons, computed texts, subforms and so on.
    pub(super) fn find_pieces(&mut self, source: &DesignSource) {
        let lines: Vec<&str> = source.text.lines().collect();
        for part in &source.parts {
            let name = lines[part.line].get(part.start + 1..(part.start + part.len).max(1) - 1);
            let (Some(name), Some(at)) = (name, self.number(part)) else {
                continue;
            };
            let list = match part.kind {
                TextPartKind::Button => &mut self.buttons,
                TextPartKind::Piece => &mut self.pieces,
                _ => continue,
            };
            list.insert(name.to_owned(), at);
        }
    }

    /// The records of a computed text, a subform or something else in the text.
    pub(super) fn piece(&self, name: &str, at: usize) -> Result<std::ops::Range<usize>> {
        let parts = &self.body.parts;
        if let Some(image) = self.picture(at) {
            return Ok(image);
        }
        if let Some(own) = self.mark(at).or_else(|| self.icon(at)) {
            return Ok(own);
        }
        let is_begin = |i: &usize| is_hotspot(&parts[*i]);
        let is_end = |i: &usize| HOTSPOT_ENDS.contains(&parts[*i].signature);
        let begin = (0..=at).rev().find(is_begin);
        let end = (at..parts.len()).find(is_end);
        let is_limit = |i: &usize| [BEGIN, END, PARAGRAPH, TEXT].contains(&parts[*i].signature);
        let start = begin.and_then(|begin| (0..begin).rev().find(is_limit));
        let last = end.and_then(|end| (end + 1..parts.len()).find(is_limit));
        let range = start.zip(last).filter(|(start, last)| {
            let around = (parts[*start].body, parts[*last].body);
            let hotspots = (*start..*last).filter(is_begin).count();
            let has_paragraph = parts[*start..*last]
                .iter()
                .any(|p| p.signature == PARAGRAPH);
            around == buttons::AROUND && hotspots == 1 && !has_paragraph
        });
        match range {
            Some((start, last)) => Ok(start..last + 1),
            None => self.fail(format!(
                "[{name}] is stored in an unknown way and cannot be moved, renamed or removed"
            )),
        }
    }

    /// The records for a mark in the text, in front of the contents of a hotspot or behind
    /// them.
    fn mark(&self, at: usize) -> Option<std::ops::Range<usize>> {
        let hotspot = self.hotspots.iter().find_map(|h| match at {
            at if at == h.first() => Some(h.begin.clone()),
            at if at == h.last => Some(h.end.clone()),
            _ => None,
        });
        let mut sections = self.sections.iter();
        hotspot.or_else(|| {
            sections.find_map(|s| match at {
                at if at == s.first => Some(s.begin.clone()),
                at if at == s.last => Some(s.end.clone()),
                _ => None,
            })
        })
    }

    /// Give a computed text another name, which is its ID for HTML.
    pub(super) fn rename_piece(&mut self, old: &str, new: &str) -> Result<()> {
        let id = pieces::id_of(new);
        let Some(at) = self.pieces.get(old).copied() else {
            return self.fail(format!("has no [{old}]"));
        };
        let range = self.piece(old, at)?;
        let parts = &self.body.parts;
        let present = range.clone().find(|i| parts[*i].signature == HTML);
        let mut html = present.map_or(Vec::new(), |i| parts[i].body.to_vec());
        if html.is_empty() && id.is_empty() {
            return Ok(());
        }
        let set = nsf_core::set_html(&mut html, "HTML id", id);
        set.map_err(|e| refuse(self.title, format!("[{old}]: {e}")))?;
        let record = buttons::record(self.title, HTML, &html)?;
        let end = range
            .clone()
            .rfind(|i| HOTSPOT_ENDS.contains(&parts[*i].signature));
        match present {
            Some(i) => self.replaced[i] = Some(record),
            None => self.insert(end.unwrap_or(range.end), &record),
        }
        Ok(())
    }

    /// The records of a button.
    fn button(&self, name: &str, at: usize) -> Result<std::ops::Range<usize>> {
        let parts = &self.body.parts;
        let is_limit = |p: &Part<'_>| [BEGIN, END, PARAGRAPH].contains(&p.signature);
        let start = parts[..at].iter().rposition(is_limit);
        let end = parts[at..].iter().position(is_limit).map(|n| at + n);
        let range = start.zip(end).filter(|(start, end)| {
            let around = (parts[*start].body, parts[*end].body);
            around == buttons::AROUND && parts[start + 1..*end].iter().any(is_hotspot)
        });
        match range {
            Some((start, end)) => Ok(start..end + 1),
            None => self.fail(format!(
                "the button {name} is stored in an unknown way and cannot be changed or moved"
            )),
        }
    }

    /// The records of a button without an end. Some old forms have those.
    fn open_button(&self, at: usize) -> std::ops::Range<usize> {
        let parts = &self.body.parts;
        let own = [
            COLOR,
            buttons::BACKGROUND,
            buttons::PURPOSE,
            HTML,
            BUTTON_SCRIPT,
            CLIENT_EVENT,
        ];
        let inside = parts[at + 1..].iter();
        let inside = inside.take_while(|p| own.contains(&p.signature));
        let end = at + 1 + inside.count();
        let has_code = at > 0 && is_hotspot(&parts[at - 1]);
        let begin = at - usize::from(has_code);
        let has_begin = has_code && begin > 0 && parts[begin - 1].signature == BEGIN;
        begin - usize::from(has_begin)..end
    }

    /// Give a button other properties or a formula.
    pub(super) fn change_button(
        &mut self,
        change: &ButtonChange,
        new_parts: &NewParts<'_>,
    ) -> Result<()> {
        let name = &change.name;
        let Some(at) = self.buttons.get(name).copied() else {
            return self.fail(format!("has no button {name}"));
        };
        let range = self.button(name, at)?;
        let parts = &self.body.parts;
        if parts[at].body.len() < buttons::HEAD {
            return self.fail(format!("the button {name} is not readable"));
        }
        // Behind the button, and before its scripts.
        let known = [COLOR, buttons::BACKGROUND, buttons::PURPOSE, HTML];
        let count = parts[at + 1..range.end].iter();
        let count = count.take_while(|p| known.contains(&p.signature)).count();
        let own = at + 1..at + 1 + count;
        let find = |signature: u16| own.clone().find(|i| parts[*i].signature == signature);
        let body = |signature: u16| find(signature).map_or(Vec::new(), |i| parts[i].body.to_vec());
        let old = ButtonLook {
            button: parts[at].body.to_vec(),
            font_color: body(COLOR),
            background: body(buttons::BACKGROUND),
            purpose: body(buttons::PURPOSE),
            html: body(HTML),
        };
        let mut new = old.clone();
        let faces = &mut |font: &FontStyle| new_parts.faces.face(font);
        let applied = change.properties.apply(&mut new, faces);
        applied.map_err(|e| refuse(self.title, format!("button {name}: {e}")))?;
        let mut edits = Vec::new();
        if old.button != new.button {
            edits.push((
                Some(at),
                at,
                long(self.title, buttons::BUTTON, &new.button)?,
            ));
        }
        for ((signature, old), (_, new)) in buttons::parts(&old).iter().zip(buttons::parts(&new)) {
            if *old != new {
                // The next one of those that come later.
                let later = known.iter().skip_while(|k| *k != signature).skip(1);
                let next = later.filter_map(|k| find(*k)).min().unwrap_or(own.end);
                let record = buttons::record(self.title, *signature, new)?;
                edits.push((find(*signature), next, record));
            }
        }
        if change.click.is_some() || !change.events.is_empty() {
            let is_begin = |i: &usize| is_hotspot(&parts[*i]);
            let begin = range.clone().find(is_begin).unwrap_or(range.start);
            if parts[begin].signature != HOTSPOTS[0] || u16_of(parts[begin].body, 6) != 0 {
                return self.fail(format!("the button {name} has another code already"));
            }
            let click = match &change.click {
                Some(text) => (CodeLanguage::Formula, &text[..]),
                None => (CodeLanguage::JavaScript, ""),
            };
            let (title, locale) = (self.title, new_parts.locale);
            let new = buttons::hotspot(title, name, Some(click), locale, new_parts.changed)?;
            let [events, languages] = event_records(&change.events);
            edits.push((Some(begin), begin, [new.0, events].concat()));
            // Its end depends on the kind of the code.
            let end = own.end;
            if parts.get(end).map(|p| p.signature) != Some(buttons::FORMULA_HOTSPOT.1) {
                return self.fail(format!("the button {name} is not readable"));
            }
            edits.push((Some(end), end, [short(new.1, &[]), languages].concat()));
        }
        for (present, place, record) in edits {
            match present {
                Some(i) => self.replaced[i] = Some(record),
                None => self.insert(place, &record),
            }
        }
        Ok(())
    }

    /// The records from the beginning to the end of what a record belongs to.
    pub(super) fn enclosure(&self, at: usize) -> Option<std::ops::Range<usize>> {
        let parts = &self.body.parts;
        let is_limit = |p: &Part<'_>| [BEGIN, END, PARAGRAPH].contains(&p.signature);
        let start = parts[..at].iter().rposition(is_limit)?;
        let end = at + parts[at..].iter().position(is_limit)?;
        let is_whole = parts[start].signature == BEGIN
            && parts[end].signature == END
            && parts[start].body == parts[end].body;
        is_whole.then_some(start..end + 1)
    }

    /// Give a field another name, type, formulas and so on.
    pub(super) fn change_field(
        &mut self,
        name: &str,
        change: impl FnOnce(&mut FieldRecord) -> Result<()>,
    ) -> Result<()> {
        let (range, at) = self.field(name)?;
        let parts = &self.body.parts;
        let old = FieldRecord::read(&parts[range.clone()]);
        let Some(old) = old else {
            return self.fail(format!("the field {name} is not readable"));
        };
        let mut new = old.clone();
        change(&mut new)?;
        if new.look.format != old.look.format && old.look.format.is_empty() {
            return self.fail(format!("the field {name} is stored in an unknown way"));
        }
        let (start, end) = (range.start, range.end - 1);
        let find = |signature: u16| {
            let mut numbers = range.clone();
            numbers.find(|i| parts[*i].signature == signature && !is_help(&parts[*i]))
        };
        // What comes behind the field, in this order: its events, the attributes for
        // HTML, the hint, scripts, the colors and flags.
        let before = |signatures: &[u16]| {
            let found = (at + 1..end).find(|i| signatures.contains(&parts[*i].signature));
            found.unwrap_or(end)
        };
        let (looks, record) = (&new.look, new.write(self.title)?);
        let mut edits = vec![(Some(at), at, long(self.title, FIELD, &record)?)];
        for (signature, place, old, new) in [
            (CONTROL, start + 1, &old.look.control, &looks.control),
            (FIELD_EXTENSION, at, &old.look.format, &looks.format),
            (FIELD_MORE, at, &old.look.more, &looks.more),
            (
                HTML,
                before(&[HINT, CLIENT_EVENT, COLOR, FLAGS]),
                &old.look.html,
                &looks.html,
            ),
            (
                HINT,
                before(&[CLIENT_EVENT, COLOR, FLAGS]),
                &old.look.hint,
                &looks.hint,
            ),
        ] {
            if old != new {
                let record = match new.is_empty() {
                    true => Vec::new(),
                    false => long(self.title, signature, new)?,
                };
                edits.push((find(signature), place, record));
            }
        }
        if old.look.colors != looks.colors {
            let colors = range.clone().filter(|i| parts[*i].signature == COLOR);
            let mut present = colors.clone();
            let place = present.next().unwrap_or(before(&[FLAGS]));
            edits.extend(colors.map(|i| (Some(i), i, Vec::new())));
            let records = looks.colors.iter().flat_map(|c| short(COLOR, c));
            edits.push((None, place, records.collect()));
        }
        if old.look.control.is_empty() != looks.control.is_empty() {
            let kind = if looks.control.is_empty() {
                FIELD
            } else {
                CONTROL
            };
            for (i, signature) in [(start, BEGIN), (end, END)] {
                let mut body = parts[i].body.to_vec();
                let size = body.len();
                if size < 2 {
                    return self.fail(format!("the field {name} is stored in an unknown way"));
                }
                body[size - 2..].copy_from_slice(&kind.to_le_bytes());
                edits.push((Some(i), i, short(signature, &body)));
            }
        }
        for (present, place, record) in edits {
            match present {
                Some(i) => self.replaced[i] = Some(record),
                None => self.insert(place, &record),
            }
        }
        Ok(())
    }

    /// The records of a field or button, which leave their place.
    pub(super) fn take(&mut self, name: &str) -> Result<Vec<u8>> {
        let range = match self.buttons.get(name) {
            Some(at) => self.button(name, *at)?,
            None => match self.pieces.get(name) {
                Some(at) => {
                    let range = self.piece(name, *at)?;
                    if self.picture(*at).is_some() {
                        self.check_link(name, &range)?;
                    }
                    range
                }
                None => self.field(name)?.0,
            },
        };
        let mut out = Vec::new();
        for i in range.clone() {
            if i > range.start {
                // What is new in front of all of it stays there.
                out.append(&mut self.before[i]);
            }
            out.extend(
                self.replaced[i]
                    .as_deref()
                    .unwrap_or(self.body.parts[i].raw),
            );
            out.resize(out.len().next_multiple_of(2), 0);
            self.replaced[i] = Some(Vec::new());
        }
        Ok(out)
    }

    /// Add new records in front of the record with this number.
    pub(super) fn insert(&mut self, at: usize, records: &[u8]) {
        self.before[at].extend(records);
    }

    pub(super) fn is_removed(&self, at: usize) -> bool {
        self.replaced[at].as_ref().is_some_and(Vec::is_empty)
    }

    /// The number of the record that a piece of the text comes from.
    pub(super) fn number(&self, part: &TextPart) -> Option<usize> {
        let place = (part.item, part.record);
        let parts = &self.body.parts;
        parts
            .binary_search_by_key(&place, |p| (p.item, p.start))
            .ok()
    }

    /// The link or button, without paragraphs, that a record is in. Those with marks in the
    /// text do not count, as their contents can be anything.
    pub(super) fn hotspot(&self, at: usize) -> Option<std::ops::Range<usize>> {
        let parts = &self.body.parts;
        let is_marked = |i: usize| {
            let mut marked = self.hotspots.iter();
            let is_hotspot = marked.any(|h| h.begin.contains(&i) || h.end.contains(&i));
            let mut sections = self.sections.iter();
            is_hotspot || sections.any(|s| s.begin.contains(&i) || s.end.contains(&i))
        };
        let is_begin = |i: usize| HOTSPOTS.contains(&parts[i].signature) && !is_marked(i);
        let is_end = |i: usize| HOTSPOT_ENDS.contains(&parts[i].signature) && !is_marked(i);
        let mut depth = 0;
        let mut start = None;
        for i in (0..=at).rev() {
            match parts[i].signature {
                PARAGRAPH => break,
                _ if is_end(i) && i < at => depth += 1,
                _ if is_begin(i) && depth > 0 => depth -= 1,
                _ if is_begin(i) => start = Some(i),
                _ => {}
            }
        }
        let start = start?;
        let mut depth = 0;
        for (i, part) in parts.iter().enumerate().skip(start) {
            match part.signature {
                PARAGRAPH => return None,
                _ if is_begin(i) => depth += 1,
                _ if is_end(i) => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some(start..i + 1);
            }
        }
        None
    }

    fn is_same_link(&self, a: usize, b: usize) -> bool {
        self.hotspot(a).is_some_and(|link| link.contains(&b))
    }

    /// The whole text of a record.
    pub(super) fn text(&self, at: usize) -> String {
        let text = self.body.parts[at].body.get(4..).unwrap_or_default();
        decode_lmbcs(text).replace(['\0', '\r'], "\n")
    }

    /// Which fields and other pieces of a line stay where they are: their numbers
    /// in the old and the new line.
    fn staying(&self, old: &[(TextPart, usize)], new: &[LinePart]) -> Vec<(usize, usize)> {
        let mut others = 0;
        let mut old_keys = Vec::new();
        for (part, at) in old {
            old_keys.push(match part.kind {
                TextPartKind::Text => None,
                TextPartKind::Field => {
                    let name = field_name(self.body.parts[*at].body);
                    name.map(LinePart::Present)
                }
                TextPartKind::Button => {
                    let mut buttons = self.buttons.iter();
                    let button = buttons.find(|b| b.1 == at);
                    button.map(|b| LinePart::Present(b.0.clone()))
                }
                TextPartKind::Piece => {
                    let mut pieces = self.pieces.iter();
                    let piece = pieces.find(|p| p.1 == at);
                    piece.map(|p| LinePart::Present(p.0.clone()))
                }
                TextPartKind::Rule => self.rule_text(*at).map(LinePart::Rule),
                TextPartKind::Other => {
                    others += 1;
                    Some(LinePart::Other(others - 1))
                }
            });
        }
        let weight = |i: usize, j: usize| match (&old_keys[i], &new[j]) {
            (Some(a), b) if a == b => match a {
                LinePart::Other(_) => 1000,
                _ => 1,
            },
            _ => 0,
        };
        // The best sequence of both from each pair of places on.
        let width = new.len() + 1;
        let mut best = vec![0usize; (old.len() + 1) * width];
        for i in (0..old.len()).rev() {
            for j in (0..new.len()).rev() {
                let both = weight(i, j);
                let both = if both > 0 {
                    both + best[(i + 1) * width + j + 1]
                } else {
                    0
                };
                let one = best[(i + 1) * width + j].max(best[i * width + j + 1]);
                best[i * width + j] = both.max(one);
            }
        }
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::new();
        while i < old.len() && j < new.len() {
            let both = weight(i, j);
            if both > 0 && best[i * width + j] == both + best[(i + 1) * width + j + 1] {
                out.push((i, j));
                (i, j) = (i + 1, j + 1);
            } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
        out
    }

    fn line_parts(&self, source: &DesignSource, line: usize) -> Result<Vec<(TextPart, usize)>> {
        let first = source.parts.partition_point(|p| p.line < line);
        let parts = source.parts[first..].iter().take_while(|p| p.line == line);
        let parts = parts.map(|p| Some((*p, self.number(p)?)));
        let parts: Option<Vec<_>> = parts.collect();
        parts.ok_or_else(|| {
            let text = source.text.lines().nth(line).unwrap_or_default();
            refuse(
                self.title,
                format!("the line '{}' cannot be changed", text.trim()),
            )
        })
    }

    /// The fields and buttons that the changed and new lines have at another place
    /// than before.
    pub(super) fn moved(
        &self,
        source: &DesignSource,
        changes: &FormChanges,
    ) -> Result<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        let mut add = |parts: &mut dyn Iterator<Item = &LinePart>| {
            out.extend(flat(parts).into_iter().filter_map(|p| match p {
                LinePart::Present(name) => Some(name.clone()),
                _ => None,
            }));
        };
        for line in &changes.lines {
            add(&mut line.parts.iter());
        }
        for (line, new) in &changes.edited_lines {
            let staying = self.staying(&self.line_parts(source, *line)?, new);
            let is_staying = |j: usize| staying.iter().any(|s| s.1 == j);
            let others = new.iter().enumerate();
            add(&mut others
                .filter(|(j, _)| !is_staying(*j))
                .map(|(_, part)| part));
        }
        Ok(out)
    }

    /// Give a line new contents. `records` returns those of a field and of a text.
    pub(super) fn edit_line(
        &mut self,
        source: &DesignSource,
        line: usize,
        new: &[LinePart],
        records: &mut dyn FnMut(usize, &LinePart) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let old = self.line_parts(source, line)?;
        let staying = self.staying(&old, new);
        for (i, (part, at)) in old.iter().enumerate() {
            if part.kind == TextPartKind::Rule && !staying.iter().any(|s| s.0 == i) {
                self.remove_rule(*at);
            }
        }
        // From one piece that stays to the next one.
        let (mut old_start, mut new_start) = (0, 0);
        let ends = staying.iter().map(|s| Some(*s)).chain([None]);
        for end in ends {
            let (old_end, new_end) = end.unwrap_or((old.len(), new.len()));
            let gap = &new[new_start..new_end];
            let texts = old[old_start..old_end].iter();
            let texts = texts.filter(|(p, _)| p.kind == TextPartKind::Text);
            let texts: Vec<(TextPart, usize)> = texts.copied().collect();
            if !texts.is_empty() {
                self.edit_gap(&texts, gap, records)?;
            } else if !gap.is_empty() {
                let last = old_start.checked_sub(1).map(|last| old[last].1);
                let next = end.map(|_| old[old_end].1);
                let at = match (end, old_start.checked_sub(1)) {
                    // Between two images of the same link, it is also part of the link.
                    _ if last.zip(next).is_some_and(|(a, b)| self.is_same_link(a, b)) => {
                        let is_possible = |p: &LinePart| match p {
                            LinePart::Text(_) | LinePart::Rule(_) => true,
                            LinePart::Piece(piece) => piece.kind.is_image(),
                            LinePart::Present(name) => pieces::image_of(name).is_some(),
                            _ => false,
                        };
                        if !gap.iter().all(is_possible) {
                            return self.fail(NOT_IN_LINK);
                        }
                        let next = next.unwrap_or_default();
                        let own = self.picture(next).or_else(|| self.enclosure(next));
                        own.map_or(next, |own| own.start)
                    }
                    (Some(_), _) => self.whole(old[old_end].1).start,
                    (None, Some(last))
                        if CELLS.contains(&self.body.parts[old[last].1].signature) =>
                    {
                        self.cell_begin(source, line, old[last].1)?
                    }
                    (None, Some(last)) => self.whole(old[last].1).end,
                    (None, None) => match old.first() {
                        Some(first) => self.whole(first.1).start,
                        None => return self.fail("an empty line cannot be changed"),
                    },
                };
                for part in gap {
                    let new = records(at, part)?;
                    self.insert(at, &new);
                }
            }
            (old_start, new_start) = (old_end + 1, new_end + 1);
        }
        Ok(())
    }

    /// Where the contents of an empty cell can be: in its first paragraph.
    fn cell_begin(&self, source: &DesignSource, line: usize, cell: usize) -> Result<usize> {
        let parts = &self.body.parts;
        let known = [PARAGRAPH, STYLE_DEFINITION, STYLE_FORMULA, STYLE];
        let first = parts[cell + 1..].iter();
        let count = { first }.take_while(|p| known.contains(&p.signature));
        let mut found = false;
        let mut has_paragraph = false;
        let mut end = cell + 1;
        for part in count {
            match part.signature {
                PARAGRAPH if has_paragraph => break,
                PARAGRAPH => has_paragraph = true,
                STYLE => found = true,
                _ => {}
            }
            end += 1;
        }
        if !found {
            let text = source.text.lines().nth(line).unwrap_or_default();
            return self.fail(format!(
                "the cell '{}' is stored in an unknown way",
                text.trim()
            ));
        }
        Ok(end)
    }

    /// All records that belong to a field, button or something else.
    fn whole(&self, at: usize) -> std::ops::Range<usize> {
        if let Some(picture) = self.picture(at) {
            let end = self.end_of_areas(picture.end).unwrap_or(picture.end);
            return self.hotspot(at).unwrap_or(picture.start..end);
        }
        let is_button = self.body.parts[at].signature == buttons::BUTTON;
        let button = is_button.then(|| {
            let button = self.button("", at).ok();
            button.unwrap_or_else(|| self.open_button(at))
        });
        let is_piece = self.pieces.values().any(|p| *p == at);
        let piece = is_piece.then(|| self.piece("", at).ok()).flatten();
        let whole = button.or(piece).or_else(|| self.hotspot(at));
        let whole = whole.or_else(|| self.enclosure(at));
        whole.unwrap_or(at..at + 1)
    }

    /// Change the texts between two pieces that stay.
    fn edit_gap(
        &mut self,
        old: &[(TextPart, usize)],
        new: &[LinePart],
        records: &mut dyn FnMut(usize, &LinePart) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let mut old_text = String::new();
        // Where the pieces begin in it.
        let mut starts = Vec::new();
        for (part, at) in old {
            starts.push(old_text.len());
            let text = self.text(*at);
            let text = text.get(part.offset..part.offset + part.len);
            old_text += match text {
                Some(text) => text,
                None => return self.fail("a text is stored in an unknown way"),
            };
        }
        let mut new_text = String::new();
        let mut inside = Vec::new();
        for part in new {
            match part {
                LinePart::Text(text) => new_text += text,
                _ => {
                    let data = Piece::Records(records(old[0].1, part)?, Mark::of(part));
                    inside.push((new_text.len(), data));
                }
            }
        }
        // Only what is different is replaced.
        let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
            let same = a.take_while(|(a, b)| a == b);
            same.map(|(a, _)| a.len_utf8()).sum()
        };
        let start = same(&mut old_text.chars().zip(new_text.chars()));
        let rest = (old_text[start..].chars().rev()).zip(new_text[start..].chars().rev());
        let end = same(&mut { rest });
        let new_end = new_text.len() - end;
        let old_end = old_text.len() - end;
        let mut edits: Vec<(usize, usize, Vec<Piece>)> = Vec::new();
        let mut middle = Vec::new();
        let mut at = start;
        let mut behind = Vec::new();
        for (place, data) in inside {
            if place < start {
                edits.push((place, place, vec![data]));
            } else if place <= new_end {
                middle.push(Piece::Text(new_text[at..place].to_owned()));
                middle.push(data);
                at = place;
            } else {
                let place = place - new_end + old_end;
                behind.push((place, place, vec![data]));
            }
        }
        middle.push(Piece::Text(new_text[at..new_end].to_owned()));
        edits.push((start, old_end, middle));
        edits.extend(behind);

        let is_in_link: Vec<bool> = old.iter().map(|o| self.hotspot(o.1).is_some()).collect();
        // Those at the same place belong together. A hotspot begins with the text behind it, as
        // the one in front can be in something else.
        let mut all: Vec<(usize, usize, Vec<Piece>)> = Vec::new();
        for (start, end, new) in edits {
            match all.last_mut().filter(|last| last.1 == start) {
                Some(last) => {
                    last.1 = end;
                    last.2.extend(new);
                }
                None => all.push((start, end, new)),
            }
        }
        let mut edits = Vec::new();
        for (start, end, mut new) in all {
            let next = starts.iter().rposition(|s| *s == end);
            let next = next.filter(|next| *next > 0 && !is_in_link[*next]);
            let begun = next.and_then(|_| Mark::begun(&new));
            let begun = begun.map(|begun| new.split_off(begun));
            edits.push((start, end, new, None));
            edits.extend(begun.map(|begun| (end, end, begun, next)));
        }
        for (start, end, new, next) in edits {
            let has_new = new.iter().any(|p| match p {
                Piece::Text(text) => !text.is_empty(),
                Piece::Records(..) => true,
            });
            if start == end && !has_new {
                continue;
            }
            // The piece that gets the new text: that with the replaced one, or else
            // the one in front of it, but no link if there is something else.
            let after = starts.iter().rposition(|s| *s <= start).unwrap_or(0);
            let is_between = starts[after] == start && after > 0;
            let target = match start == end && is_between {
                true if is_in_link[after - 1] && !is_in_link[after] => after,
                true => after - 1,
                false => after,
            };
            let target = next.unwrap_or(target);
            let mut new = new;
            let first = new.iter().position(|p| matches!(p, Piece::Records(..)));
            if let Some(first) = first.filter(|_| is_in_link[target]) {
                // Behind the text of the link is also behind the link.
                let is_behind = start == end && start == starts[target] + old[target].0.len;
                let is_text = |p: &Piece| matches!(p, Piece::Text(text) if !text.is_empty());
                if !is_behind || new[first..].iter().any(is_text) {
                    return self.fail(NOT_IN_LINK);
                }
                let place = self.whole(old[target].1).end;
                for piece in new.drain(first..) {
                    if let Piece::Records(records, _) = piece {
                        self.insert(place, &records);
                    }
                }
            }
            let mut new = Some(new);
            for (i, (part, record)) in old.iter().enumerate() {
                let begin = starts[i];
                let from = start.clamp(begin, begin + part.len);
                let to = end.clamp(begin, begin + part.len);
                let new = if i == target { new.take() } else { None };
                if from < to || new.is_some() {
                    self.texts.entry(*record).or_default().push(TextEdit {
                        start: from - begin + part.offset,
                        end: to - begin + part.offset,
                        new: new.unwrap_or_default(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Remove the text of a line. Its fields are taken away already.
    pub(super) fn remove_line(&mut self, source: &DesignSource, line: usize) -> Result<()> {
        for (part, at) in self.line_parts(source, line)? {
            if part.kind == TextPartKind::Rule {
                self.remove_rule(at);
            }
            if part.kind != TextPartKind::Text {
                continue;
            }
            let text = self.text(at);
            let (mut start, mut end) = (part.offset, part.offset + part.len);
            // With the blanks around it, and the break to the line before or after it.
            let is_blank = |c: char| c.is_whitespace() && c != '\n';
            start = text[..start].trim_end_matches(is_blank).len();
            end = text.len() - text[end..].trim_start_matches(is_blank).len();
            if text[..start].ends_with('\n') {
                start -= 1;
            } else if text[end..].starts_with('\n') {
                end += 1;
            }
            self.texts.entry(at).or_default().push(TextEdit {
                start,
                end,
                new: Vec::new(),
            });
        }
        Ok(())
    }

    /// Now all changes of the texts are known.
    pub(super) fn write_texts(&mut self) -> Result<()> {
        for (at, mut edits) in std::mem::take(&mut self.texts) {
            edits.sort_by_key(|e| e.start);
            let old = self.text(at);
            let mut pieces = vec![Piece::Text(String::new())];
            let mut done = 0;
            let mut add = |piece: Piece| match (pieces.last_mut(), piece) {
                (Some(Piece::Text(last)), Piece::Text(text)) => *last += &text,
                (_, piece) => pieces.push(piece),
            };
            for edit in edits {
                add(Piece::Text(old[done..edit.start.max(done)].to_owned()));
                edit.new.into_iter().for_each(&mut add);
                done = done.max(edit.end);
            }
            add(Piece::Text(old[done..].to_owned()));
            pieces.retain(|p| !matches!(p, Piece::Text(text) if text.is_empty()));

            let parts = &self.body.parts;
            let font = &parts[at].body[..4];
            let new_text = |text: &str| {
                let body = [font, &encode_text(self.title, text)?].concat();
                long(self.title, TEXT, &body)
            };
            if let [Piece::Text(text)] = &pieces[..] {
                self.replaced[at] = Some(new_text(text)?);
                continue;
            }
            if pieces.is_empty() && self.hotspot(at).is_some() {
                return self.fail(format!(
                    "'{}': the text of a link or button cannot be removed",
                    old.trim()
                ));
            }
            // Each part of the text gets the same colors.
            let range = self.enclosure(at);
            let more = range.clone().map_or(at + 1..at + 1, |r| at + 1..r.end - 1);
            let is_simple = more.clone().all(|i| parts[i].signature == COLOR)
                && range.as_ref().map_or(true, |r| r.start + 1 == at);
            if !is_simple {
                return self.fail(format!("'{}' is stored in an unknown way", old.trim()));
            }
            let colors: Vec<u8> = parts[more].iter().flat_map(|p| p.raw).copied().collect();
            let mut out = Vec::new();
            for piece in pieces {
                match piece {
                    Piece::Text(text) if range.is_some() => {
                        out.extend(enclosed(TEXT, &[&new_text(&text)?, &colors]));
                    }
                    Piece::Text(text) => out.extend(new_text(&text)?),
                    Piece::Records(records, _) => out.extend(records),
                }
            }
            let range = range.unwrap_or(at..at + 1);
            for i in range.clone() {
                self.replaced[i] = Some(Vec::new());
            }
            self.replaced[range.start] = Some(out);
        }
        Ok(())
    }

    /// Before a record goes: move what other paragraphs need of it.
    pub(super) fn keep_definition(&mut self, at: usize) {
        let part = &self.body.parts[at];
        if self.is_removed(at) || !DEFINITIONS.contains(&part.signature) {
            return;
        }
        if part.signature != SHARED_FORMULA {
            // With a formula that it has got here.
            let own = self.replaced[at].take();
            add_record(&mut self.definitions, own.as_deref().unwrap_or(part.raw));
            return;
        }
        // The style gets the formula itself, as the other one could come later now.
        let Some((from, to)) = shared_formula(part) else {
            return;
        };
        let own = |number: u16, signature: u16| {
            let mut parts = self.body.parts.iter();
            parts.rposition(|p| p.signature == signature && number_of(p) == Some(number))
        };
        let formula = own(from, STYLE_FORMULA).filter(|_| own(to, STYLE_FORMULA).is_none());
        let (Some(formula), Some(definition)) = (formula, own(to, STYLE_DEFINITION)) else {
            return;
        };
        let record = with_number(&self.body.parts[formula], to);
        match self.is_removed(definition) {
            true => add_record(&mut self.definitions, &record),
            false => self.add_behind(definition, &record),
        }
    }

    /// The signatures of the records in front of a place, from its last paragraph on, as they
    /// will be.
    pub(super) fn last_paragraph(&self, at: usize) -> Vec<u16> {
        let parts = &self.body.parts;
        let of_record = |i: usize| self.replaced[i].as_deref().unwrap_or(parts[i].raw);
        let earlier = (0..at)
            .rev()
            .flat_map(|i| [of_record(i), &self.before[i][..]]);
        let mut out = Vec::new();
        for records in std::iter::once(&self.before[at][..]).chain(earlier) {
            for record in walk_cd(records).records.iter().rev() {
                out.insert(0, record.signature);
                if record.signature == PARAGRAPH {
                    return out;
                }
            }
        }
        out
    }

    /// Put a record behind another one, which stays.
    pub(super) fn add_behind(&mut self, at: usize, record: &[u8]) {
        let own = self.replaced[at].take();
        let mut own = own.unwrap_or_else(|| self.body.parts[at].raw.to_vec());
        add_record(&mut own, record);
        self.replaced[at] = Some(own);
    }

    /// Remove the paragraphs of these lines if nothing else is in them. A cell or
    /// section keeps one.
    pub(super) fn remove_paragraphs(&mut self, source: &DesignSource, lines: &[usize]) {
        let parts = &self.body.parts;
        let is_paragraph = |p: &Part<'_>| p.signature == PARAGRAPH;
        let mut paragraphs = BTreeSet::new();
        for part in source.parts.iter().filter(|p| lines.contains(&p.line)) {
            let Some(at) = self.number(part) else {
                continue;
            };
            let Some(paragraph) = parts[..at].iter().rposition(is_paragraph) else {
                continue;
            };
            // What ends a section belongs to the paragraph in front of it, and so does all
            // that follows in the same one.
            let is_end = |i: usize| self.sections.iter().any(|s| s.end.contains(&i));
            if !(paragraph..=at).any(is_end) {
                paragraphs.insert(paragraph);
            }
        }
        let is_definition = |s: u16| DEFINITIONS.contains(&s);
        let is_limit = |p: &Part<'_>| CELLS.contains(&p.signature) || ENDS.contains(&p.signature);
        let mut removed = BTreeSet::new();
        for start in paragraphs {
            let rest = parts[start + 1..].iter();
            let end = { rest }.position(|p| is_paragraph(p) || is_limit(p));
            let end = end.map_or(parts.len(), |n| start + 1 + n);
            let is_empty = (start + 1..end).all(|i| {
                let is_plain = match parts[i].signature {
                    STYLE | COLOR => true,
                    // Those of layers and others begin or end in other paragraphs.
                    BEGIN | END => parts[i].body.ends_with(&TEXT.to_le_bytes()),
                    TEXT => self.text(i).trim().is_empty(),
                    other => is_definition(other),
                };
                (is_plain || self.is_removed(i)) && self.before[i].is_empty()
            });
            // Something added at the end belongs to it.
            if !is_empty || !self.before[end].is_empty() {
                continue;
            }
            // Its neighbours in the same cell, or outside.
            let is_edge = |i: &usize| {
                let begins = crate::form_lines::BEGINS.contains(&parts[*i].signature);
                (is_limit(&parts[*i]) || begins) && !self.is_removed(*i)
            };
            let first = (0..start).rev().find(is_edge).map_or(0, |i| i + 1);
            let last = (start..parts.len()).find(is_edge).unwrap_or(parts.len());
            let others = (first..last).filter(|i| *i != start && is_paragraph(&parts[*i]));
            if { others }.any(|i| !removed.contains(&i)) {
                removed.insert(start);
                for i in start..end {
                    self.keep_definition(i);
                    self.replaced[i] = Some(Vec::new());
                }
            }
        }
    }

    /// The new contents of the items.
    pub(super) fn finish(self, items: &[(usize, &[u8])]) -> Vec<(usize, Vec<u8>)> {
        let parts = &self.body.parts;
        let mut out: Vec<(usize, Vec<u8>)> = Vec::new();
        for (item, old) in items {
            let mut data = Vec::new();
            let mut add = |records: &[u8]| {
                // The last record may not be filled up.
                if !records.is_empty() {
                    data.resize(data.len().next_multiple_of(2), 0);
                    data.extend(records);
                }
            };
            let first = parts.partition_point(|p| p.item < *item);
            let end = parts.partition_point(|p| p.item <= *item);
            for i in first..end {
                add(&self.before[i]);
                add(self.replaced[i].as_deref().unwrap_or(parts[i].raw));
            }
            if end == parts.len() && end > first {
                add(&self.before[end]);
            }
            out.push((*item, if first == end { old.to_vec() } else { data }));
        }
        if !self.definitions.is_empty() {
            for (_, data) in &mut out {
                let records = walk_cd(data).records;
                let paragraph = records.iter().find(|r| r.signature == PARAGRAPH);
                let at = paragraph
                    .map(|r| r.bytes.as_ptr() as usize - data.as_ptr() as usize + r.bytes.len());
                if let Some(at) = at {
                    data.splice(at..at, self.definitions);
                    break;
                }
            }
        }
        out
    }
}

fn add_record(records: &mut Vec<u8>, record: &[u8]) {
    records.resize(records.len().next_multiple_of(2), 0);
    records.extend(record);
}

/// The number that the record of a paragraph style begins with.
pub(super) fn number_of(part: &Part<'_>) -> Option<u16> {
    let bytes = part.body.get(..2)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

/// Which style has the formula, and the other one that uses it.
pub(super) fn shared_formula(part: &Part<'_>) -> Option<(u16, u16)> {
    let to = part.body.get(2..4)?;
    Some((number_of(part)?, u16::from_le_bytes([to[0], to[1]])))
}

/// The record with a formula for another style.
fn with_number(part: &Part<'_>, number: u16) -> Vec<u8> {
    let mut out = part.raw.to_vec();
    let at = part.bytes.len() - part.body.len();
    out[at..at + 2].copy_from_slice(&number.to_le_bytes());
    out
}

fn is_hotspot(part: &Part<'_>) -> bool {
    HOTSPOTS.contains(&part.signature)
}

/// The help text of a rich text field, which is stored like a hint.
fn is_help(part: &Part<'_>) -> bool {
    part.signature == HINT && !FieldLook::is_hint(part.body)
}

/// The parts of the records of a field.
#[derive(Clone)]
pub(super) struct FieldRecord {
    pub(super) look: FieldLook,
    /// Three formulas, the name, the description and the choices.
    parts: [Vec<u8>; 6],
    end: Vec<u8>,
}

impl FieldRecord {
    pub(super) fn new(look: FieldLook, parts: [Vec<u8>; 6]) -> Self {
        Self {
            look,
            parts,
            end: Vec::new(),
        }
    }

    fn read(records: &[Part<'_>]) -> Option<Self> {
        let field = records.iter().find(|p| p.signature == FIELD)?;
        let find = |signature: u16| {
            let mut found = records.iter().filter(|p| p.signature == signature);
            let found = found.find(|p| !is_help(p));
            found.map_or(Vec::new(), |p| p.body.to_vec())
        };
        let colors = records.iter().filter(|p| p.signature == COLOR);
        let body = field.body;
        let head = body.get(..FIELD_PARTS)?;
        let mut at = FIELD_PARTS;
        let mut parts: [Vec<u8>; 6] = Default::default();
        for (part, size) in parts.iter_mut().zip(FIELD_SIZES) {
            let end = at + u16_of(head, size);
            *part = body.get(at..end)?.to_vec();
            at = end;
        }
        Some(Self {
            look: FieldLook {
                head: head.to_vec(),
                more: find(FIELD_MORE),
                format: find(FIELD_EXTENSION),
                control: find(CONTROL),
                hint: find(HINT),
                html: find(HTML),
                colors: colors.map(|c| c.body.to_vec()).collect(),
            },
            parts,
            end: body[at..].to_vec(),
        })
    }

    fn write(&self, title: &str) -> Result<Vec<u8>> {
        let mut out = self.look.head.clone();
        for (number, part) in self.parts.iter().enumerate() {
            put_size(title, &mut out, number, part.len())?;
        }
        out.extend(self.parts.concat());
        out.extend(&self.end);
        Ok(out)
    }

    /// All records of a new field.
    pub(super) fn enclosed(&self, title: &str) -> Result<Vec<u8>> {
        let look = &self.look;
        let field = self.write(title)?;
        let mut records = Vec::new();
        for (signature, body) in [
            (CONTROL, &look.control),
            (FIELD_EXTENSION, &look.format),
            (FIELD_MORE, &look.more),
            (FIELD, &field),
            (HTML, &look.html),
            (HINT, &look.hint),
        ] {
            if !body.is_empty() {
                records.push(long(title, signature, body)?);
            }
        }
        records.extend(look.colors.iter().map(|c| short(COLOR, c)));
        let records: Vec<&[u8]> = records.iter().map(|r| &r[..]).collect();
        let kind = if look.control.is_empty() {
            FIELD
        } else {
            CONTROL
        };
        Ok(enclosed(kind, &records))
    }

    pub(super) fn set_formula(&mut self, event: FieldFormula, formula: Vec<u8>) {
        self.parts[event.part()] = formula;
    }

    pub(super) fn has_formula(&self, event: FieldFormula) -> bool {
        let part = &self.parts[event.part()];
        match event {
            // A list begins with the number of its texts.
            FieldFormula::Choices => part.len() > 2 && part[..2] == [0, 0],
            _ => !part.is_empty(),
        }
    }

    pub(super) fn set_name(&mut self, name: Vec<u8>) {
        self.parts[3] = name;
    }

    pub(super) fn set_description(&mut self, text: Vec<u8>) {
        self.parts[4] = text;
    }

    pub(super) fn set_choices(&mut self, list: Vec<u8>) {
        self.parts[CHOICES] = list;
    }
}

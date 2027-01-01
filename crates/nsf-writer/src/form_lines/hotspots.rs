//! The action hotspots, pop-ups and links in the text of a form or page.

use nsf_core::{
    encode_lmbcs, find_hotspots, is_hotspot_name, set_html, CodeLanguage, ElementLink, HotspotLook,
    HotspotRecords, Locale, Result, Timedate, ACTION, HIGHLIGHTED, LINK_TO, OTHER_LINK, POP_UPS,
    WITH_BORDER,
};

use super::buttons::{hotspot_code, AROUND};
use super::pieces::VALUE;
use super::plan::Plan;
use super::{compile_text, long, short, Body, NewParts, Part, BEGIN, END, HTML};
use crate::edit::{refuse, u16_of};
use crate::events::{event_records, is_button_event, NewEvent};
use crate::links::{encode_link, parse_link, stored_formulas};
use crate::simple_actions;

type Outcome<T> = std::result::Result<T, String>;

/// How the marks in the text begin.
pub(super) const HOTSPOT: &str = "hotspot";
pub(super) const END_OF: &str = "end of";

/// The events of formulas.
const CLICK: &str = "click";
/// A link can also calculate what kind of element it leads to.
pub(super) const ELEMENT_KIND: &str = "kind of the element";
const FROM_FORMULA: &str = " from a formula";

const POP_UP: u16 = 0xFFA9;
const PLAIN: u16 = 0xFFAD;
const LINK: u16 = 0xFF7E;
const TARGET: u16 = 0xFFF6;
const FRAME: u16 = 0xFFF2;
const POP_UP_END: u16 = 0xAA;
const PLAIN_END: u16 = 0xAE;
const LINK_END: u16 = 0x7F;
const EVENTS: [u16; 4] = [0xFFF9, 0xFFDC, 0xFF66, 0xFF65];

const ACTION_KIND: u16 = 2;
const POP_UP_KINDS: [u16; 2] = [1, 22];
const LINK_KIND: u16 = 0x20;
/// The address of a link once more.
const ADDRESS_KIND: u16 = 11;
const ADDRESS_FLAG: u32 = 0x1000;
const BOX: u32 = 4;
const NO_BORDER: u32 = 8;
const HAS_FORMULA: u32 = 0x10;
const IS_SIGNED: u32 = 0x1_0000;
const IS_HIGHLIGHTED: u32 = 0x10_0000;
const FRAME_HEAD: usize = 8;

/// Properties and codes of a hotspot with their new values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotspotProperties {
    /// Its kind and look, such as `link to page "Menu", with a border`.
    pub words: Option<String>,
    /// The text of a pop-up, its frame and the attributes for HTML. An empty value is none.
    pub others: Vec<(String, String)>,
    /// The formula for the text of a pop-up, or for what a link leads to.
    pub value: Option<String>,
    /// The formula for the kind of the element that a link leads to.
    pub element_kind: Option<String>,
    /// The formula, simple actions or LotusScript of an action.
    pub click: Option<(CodeLanguage, String)>,
    /// JavaScript instead of them.
    pub events: Vec<NewEvent>,
    /// Only other words are different, and the link stays as it is stored.
    pub keeps_link: bool,
}

/// What is different in a hotspot that stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotspotChange {
    /// As its mark in the text, such as `hotspot h1`.
    pub name: String,
    pub properties: HotspotProperties,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Action,
    /// On click or on mouse over, and whether a formula calculates the text.
    PopUp(usize, bool),
    Link(ElementLink),
    /// One that the text does not show.
    OtherLink,
}

impl Kind {
    fn is_pop_up(&self) -> bool {
        matches!(self, Self::PopUp(..))
    }

    fn is_link(&self) -> bool {
        matches!(self, Self::Link(_) | Self::OtherLink)
    }

    fn what(&self) -> &'static str {
        match self {
            Self::Action => "an action",
            Self::PopUp(..) => "a pop-up",
            Self::Link(_) | Self::OtherLink => "a link",
        }
    }
}

/// The line of a hotspot.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Words {
    kind: Kind,
    has_border: bool,
    is_highlighted: bool,
}

impl Words {
    fn parse(words: &str) -> Outcome<Self> {
        let mut rest = words.trim();
        let (mut has_border, mut is_highlighted) = (false, false);
        loop {
            let mut take = |word: &str, is_there: &mut bool| {
                let before = rest.strip_suffix(word).map(str::trim_end);
                let before = before.and_then(|b| b.strip_suffix(','));
                if let Some(before) = before {
                    (rest, *is_there) = (before.trim_end(), true);
                }
                before.is_some()
            };
            if !take(WITH_BORDER, &mut has_border) && !take(HIGHLIGHTED, &mut is_highlighted) {
                break;
            }
        }
        let pop_up = |is_computed: bool, text: &str| {
            let place = POP_UPS.iter().position(|p| *p == text)?;
            Some(Kind::PopUp(place, is_computed))
        };
        let kind = match rest {
            ACTION => Kind::Action,
            OTHER_LINK => Kind::OtherLink,
            _ => match rest.strip_prefix(LINK_TO) {
                Some(link) => {
                    let link = parse_link(link)?;
                    let link = link.filter(|l| !["image", "icon"].contains(&l.kind));
                    Kind::Link(link.ok_or_else(|| {
                        format!(
                            "'{rest}': after 'link to', one of these is expected: 'URL \
                             \"https://…\"', 'page \"Menu\"', the same for 'form', 'view', \
                             'folder', 'frameset' or 'navigator', 'document' with its universal \
                             ID, 'database' with its replica ID, or 'URL from a formula'"
                        )
                    })?)
                }
                None => {
                    let computed = rest.strip_suffix(FROM_FORMULA);
                    let kind = pop_up(false, rest);
                    let kind = kind.or_else(|| pop_up(true, computed?));
                    kind.ok_or_else(|| {
                        format!(
                            "'{rest}' is no kind of a hotspot: possible are '{ACTION}', '{}', \
                             '{}' and links such as 'link to URL \"https://…\"' or 'link to page \
                             \"Menu\"', and behind them ', {WITH_BORDER}'",
                            POP_UPS[0], POP_UPS[1]
                        )
                    })?
                }
            },
        };
        if is_highlighted && !kind.is_pop_up() {
            return Err(format!("'{words}': only a pop-up can be {HIGHLIGHTED}"));
        }
        Ok(Self {
            kind,
            has_border,
            is_highlighted,
        })
    }

    fn style(&self, flags: u32) -> u32 {
        let mut flags = flags & !(NO_BORDER | IS_HIGHLIGHTED);
        if !self.has_border {
            flags |= NO_BORDER;
        }
        if self.is_highlighted {
            flags |= IS_HIGHLIGHTED;
        }
        flags
    }

    /// Whether a formula with this event is needed.
    fn needs(&self, event: &str) -> bool {
        match &self.kind {
            Kind::PopUp(_, is_computed) => *is_computed && event == VALUE,
            Kind::Link(link) if link.is_formula => {
                event == VALUE || event == ELEMENT_KIND && link.kind == "element"
            }
            _ => false,
        }
    }
}

/// The name in the mark that begins a hotspot.
pub(super) fn name_of(piece: &str) -> Option<&str> {
    piece.strip_prefix(HOTSPOT)?.strip_prefix(' ')
}

/// Whether this can be the name of a new hotspot. An `h` with a number is only the one in the
/// text.
pub(super) fn is_possible_name(name: &str) -> bool {
    is_hotspot_name(name) || is_number(name)
}

fn is_number(name: &str) -> bool {
    let number = name.strip_prefix('h').unwrap_or_default();
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}

/// The mark, the event and the language of a section, if it is one for a hotspot.
pub(super) fn section(heading: &str) -> Option<(String, &str, CodeLanguage)> {
    let place = name_of(heading)?;
    let languages = [
        (" (formula)", CodeLanguage::Formula),
        (" (JavaScript)", CodeLanguage::JavaScript),
        (" (LotusScript)", CodeLanguage::LotusScript),
        (simple_actions::ENDING, CodeLanguage::SimpleAction),
    ];
    let mut languages = languages.into_iter();
    let (place, language) = languages.find_map(|(end, l)| Some((place.strip_suffix(end)?, l)))?;
    let (name, event) = place.split_once(", ").unwrap_or((place, ""));
    let is_event = match language {
        CodeLanguage::JavaScript => is_button_event(event),
        CodeLanguage::Formula => [CLICK, VALUE, ELEMENT_KIND].contains(&event),
        CodeLanguage::SimpleAction => event == CLICK,
        _ => event.is_empty(),
    };
    let is_known = is_event && is_possible_name(name);
    is_known.then(|| (format!("{HOTSPOT} {name}"), event, language))
}

/// Whether the kind of a hotspot, given by its line, needs a formula for this event.
pub(super) fn needs_formula(words: &str, event: &str) -> bool {
    Words::parse(words).is_ok_and(|w| w.needs(event))
}

/// The formula that the line of a hotspot needs and that is missing.
pub(super) fn missing_formula(properties: &HotspotProperties) -> Option<&'static str> {
    let words = Words::parse(properties.words.as_deref()?).ok()?;
    let missing = [
        (VALUE, properties.value.is_none()),
        (ELEMENT_KIND, properties.element_kind.is_none()),
    ];
    let mut missing = missing.into_iter().filter(|m| m.1 && words.needs(m.0));
    missing.next().map(|m| m.0)
}

/// Whether both lines are for the same link.
pub(super) fn is_same_link(old: &str, new: &str) -> bool {
    let kinds = Words::parse(old).ok().zip(Words::parse(new).ok());
    kinds.is_some_and(|(old, new)| old.kind.is_link() && old.kind == new.kind)
}

/// Whether both lines are for the same kind of hotspot.
pub(super) fn is_same_kind(old: &str, new: &str) -> bool {
    let kinds = Words::parse(old).ok().zip(Words::parse(new).ok());
    kinds.is_some_and(|(old, new)| old.kind.what() == new.kind.what())
}

impl HotspotProperties {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn other(&self, key: &str) -> Option<&str> {
        let mut others = self.others.iter();
        others.find(|o| o.0 == key).map(|o| &o.1[..])
    }

    /// Find mistakes. `words` is the line of the hotspot with these properties, and `old`
    /// that before, if it was there.
    pub(super) fn check(&self, words: &str, old: Option<&str>) -> Outcome<()> {
        let new = Words::parse(words)?;
        let old = old.and_then(|old| Words::parse(old).ok());
        if new.kind == Kind::OtherLink && old.as_ref().map(|o| &o.kind) != Some(&new.kind) {
            return Err(format!("a '{OTHER_LINK}' can only be made there"));
        }
        if let Some(old) = old.filter(|old| old.kind.what() != new.kind.what()) {
            return Err(format!(
                "{} cannot become {}: give the new hotspot another name",
                old.kind.what(),
                new.kind.what()
            ));
        }
        let has = |key: &str| self.other(key).is_some_and(|v| !v.is_empty());
        if has("text") && !matches!(new.kind, Kind::PopUp(_, false)) {
            return Err("only a pop-up without a formula has a line 'text:'".into());
        }
        if has("frame") && new.kind.is_pop_up() {
            return Err("a pop-up opens in no frame".into());
        }
        if new.kind.is_link() && self.words.is_some() {
            if let Kind::Link(link) = &new.kind {
                encode_link(link, &[])?;
            }
        }
        let mut html = Vec::new();
        for (key, value) in self.others.iter().filter(|o| o.0.starts_with("HTML")) {
            set_html(&mut html, key, value)?;
        }
        Ok(())
    }

    /// Add the code of a section. `words` is the line of the hotspot.
    pub(super) fn add_code(
        &mut self,
        words: &str,
        (heading, event, language): (&str, &str, CodeLanguage),
        text: String,
    ) -> Outcome<()> {
        let words = Words::parse(words)?;
        let is_action = words.kind == Kind::Action;
        let only_one = Err(format!(
            "'{heading}' cannot be added: an action can only have one of these: a formula, \
             LotusScript, JavaScript or simple actions"
        ));
        match (language, event) {
            (CodeLanguage::JavaScript, _) if is_action => {
                if self.click.is_some() {
                    return only_one;
                }
                let place = heading.split(',').next().unwrap_or_default();
                let event = crate::events::event_of_new(heading, place, event, text)?;
                self.events.push(event);
            }
            (CodeLanguage::Formula | CodeLanguage::SimpleAction, CLICK)
            | (CodeLanguage::LotusScript, _)
                if is_action =>
            {
                if self.click.is_some() || !self.events.is_empty() {
                    return only_one;
                }
                self.click = Some((language, text));
            }
            (CodeLanguage::Formula, VALUE) if words.needs(VALUE) => self.value = Some(text),
            (CodeLanguage::Formula, ELEMENT_KIND) if words.needs(ELEMENT_KIND) => {
                self.element_kind = Some(text);
            }
            _ => {
                return Err(format!(
                    "'{heading}' does not fit the kind of this hotspot: an action has a section \
                     with 'click (formula)', 'click (simple actions)', '(LotusScript)' or 'onClick \
                     (JavaScript)', and a \
                     pop-up or link '{FROM_FORMULA}' has one with '{VALUE} (formula)'",
                    FROM_FORMULA = FROM_FORMULA.trim()
                ))
            }
        }
        Ok(())
    }
}

/// The records in front of the contents of a hotspot, and those behind them.
#[derive(Default)]
struct Records {
    first: (u16, Vec<u8>),
    link: Vec<u8>,
    address: Vec<u8>,
    /// Whole records.
    events: Vec<u8>,
    frame: Vec<u8>,
    /// Whole records such as the compiled script.
    others: Vec<u8>,
    html: Vec<u8>,
    end: u16,
    languages: Vec<u8>,
}

fn head(kind: u16, flags: u32, data: &[u8]) -> Outcome<Vec<u8>> {
    let size = u16::try_from(data.len()).map_err(|_| "its text or code is too long")?;
    let start = [&kind.to_le_bytes()[..], &flags.to_le_bytes()].concat();
    Ok([&start[..], &size.to_le_bytes(), data].concat())
}

fn flags_of(head: &[u8]) -> u32 {
    (u16_of(head, 2) | u16_of(head, 4) << 16) as u32
}

impl Records {
    fn read(body: &Body<'_>, hotspot: &HotspotRecords) -> Self {
        let parts = &body.parts;
        let first = &parts[hotspot.first()];
        let mut out = Self {
            first: (first.signature, first.body.to_vec()),
            end: parts[hotspot.last].signature,
            ..Self::default()
        };
        let raw = |part: &Part<'_>| {
            let mut raw = part.raw.to_vec();
            raw.resize(raw.len().next_multiple_of(2), 0);
            raw
        };
        let mut is_known = true;
        for part in &parts[hotspot.first() + 1..hotspot.begin.end] {
            // Those behind another beginning belong to it.
            is_known &= part.signature != BEGIN;
            match part.signature {
                TARGET if is_known => out.link = part.body.to_vec(),
                PLAIN if is_known => out.address = part.body.to_vec(),
                FRAME if is_known => out.frame = part.body.to_vec(),
                s if EVENTS.contains(&s) => out.events.extend(raw(part)),
                _ => out.others.extend(raw(part)),
            }
        }
        if hotspot.last > hotspot.end.start {
            out.html = parts[hotspot.end.start].body.to_vec();
        }
        let languages = &parts[hotspot.last + 1..hotspot.end.end - 1];
        out.languages = languages.iter().flat_map(raw).collect();
        out
    }

    /// One without properties.
    fn new(words: &Words) -> Self {
        let first = match words.kind {
            Kind::Action => (PLAIN, ACTION_KIND, BOX | HAS_FORMULA),
            Kind::PopUp(..) => (POP_UP, POP_UP_KINDS[0], BOX),
            _ => (LINK, LINK_KIND, 0),
        };
        Self {
            first: (first.0, head(first.1, first.2, &[]).unwrap_or_default()),
            end: match words.kind {
                Kind::PopUp(..) => POP_UP_END,
                _ => PLAIN_END,
            },
            ..Self::default()
        }
    }

    fn set_flags(&mut self, flags: u32) {
        self.first.1[2..6].copy_from_slice(&flags.to_le_bytes());
    }

    fn change(
        &mut self,
        words: &Words,
        new: &HotspotProperties,
        locale: &Locale,
        changed: Timedate,
    ) -> Outcome<()> {
        let compile = |text: &Option<String>, event: &str| match text {
            Some(text) => {
                let formula = compile_text(text, locale, changed);
                formula
                    .map_err(|e| format!("{event} (formula): {e}"))
                    .map(Some)
            }
            None => Ok(None),
        };
        let value = compile(&new.value, VALUE)?;
        let element_kind = compile(&new.element_kind, ELEMENT_KIND)?;
        let flags = words.style(flags_of(&self.first.1));
        match &words.kind {
            Kind::PopUp(place, is_computed) => {
                // Without the byte that fills it up.
                let old = self.first.1.get(8..8 + u16_of(&self.first.1, 6));
                let old = old.unwrap_or_default().to_vec();
                let had_formula = flags & HAS_FORMULA != 0;
                let text = new.other("text");
                let is_new = value.is_some() || text.is_some() || had_formula != *is_computed;
                let data = match (is_computed, value, text) {
                    (true, Some(formula), _) => formula,
                    (true, None, _) if had_formula => old,
                    (false, _, Some(text)) if !text.is_empty() => {
                        [encode_lmbcs(text), vec![0]].concat()
                    }
                    (false, _, None) if !had_formula => old,
                    (true, ..) => return Err("its formula is missing".into()),
                    (false, ..) => return Err("a line 'text:' with its text is missing".into()),
                };
                let mut flags = flags & !HAS_FORMULA;
                if *is_computed {
                    flags |= HAS_FORMULA;
                }
                if is_new {
                    flags &= !IS_SIGNED;
                }
                self.first.1 = head(POP_UP_KINDS[*place], flags, &data)?;
            }
            Kind::Action => {
                self.set_flags(flags);
                let click = match (&new.click, new.events.is_empty()) {
                    (Some((language, text)), _) => Some((*language, &text[..])),
                    (None, false) => Some((CodeLanguage::JavaScript, "")),
                    (None, true) => None,
                };
                if click.is_some() {
                    // All kinds of code are in the same record here.
                    let (_, code_flags, code) = hotspot_code(click, locale, changed)?;
                    let flags = words.style(code_flags | BOX);
                    self.first.1 = head(ACTION_KIND, flags, &code)?;
                    let [events, languages] = event_records(&new.events);
                    (self.events, self.languages) = (events, languages);
                }
            }
            Kind::Link(link) => {
                self.set_flags(flags);
                let old = stored_formulas(&self.link);
                let [old_value, old_kind] = old;
                let formulas = match link.is_formula {
                    true => {
                        let value = value.unwrap_or(old_value);
                        if value.is_empty() {
                            return Err("its formula is missing".into());
                        }
                        let kind = match link.kind {
                            "element" => element_kind.unwrap_or(old_kind),
                            _ => Vec::new(),
                        };
                        [value, kind].concat()
                    }
                    false => Vec::new(),
                };
                if new.words.is_some() || new.value.is_some() || new.element_kind.is_some() {
                    let old = HotspotLook {
                        begin: self.first.1.clone(),
                        link: self.link.clone(),
                        ..HotspotLook::default()
                    };
                    let is_same = Words::parse(&old.words()).is_ok_and(|o| o.kind == words.kind)
                        || new.keeps_link;
                    let has_new = new.value.is_some() || new.element_kind.is_some();
                    if !is_same || has_new {
                        self.link = encode_link(link, &formulas)?;
                        // That of a link by the number of a list.
                        self.others.clear();
                    }
                }
                let is_address = link.kind == "URL" && !link.is_formula;
                self.address = match is_address {
                    true => {
                        let address = [encode_lmbcs(&link.name), vec![0]].concat();
                        head(ADDRESS_KIND, words.style(ADDRESS_FLAG), &address)?
                    }
                    false => Vec::new(),
                };
                self.end = if is_address { PLAIN_END } else { LINK_END };
            }
            Kind::OtherLink => {
                self.set_flags(flags);
                if self.address.len() >= 6 {
                    let flags = words.style(flags_of(&self.address));
                    self.address[2..6].copy_from_slice(&flags.to_le_bytes());
                }
            }
        }
        if let Some(frame) = new.other("frame") {
            if self.frame.get(2..4).is_some_and(|k| k != [0, 0]) {
                return Err("a formula calculates its frame already".into());
            }
            let name = encode_lmbcs(frame);
            let size =
                u16::try_from(name.len()).map_err(|_| "the name of the frame is too long")?;
            let mut record = vec![0; FRAME_HEAD];
            record[..2].copy_from_slice(&size.to_le_bytes());
            self.frame = [record, name].concat();
        }
        if words.kind.is_link() && self.frame.is_empty() {
            self.frame = vec![0; FRAME_HEAD];
        } else if !words.kind.is_link() && self.frame == [0; FRAME_HEAD] {
            self.frame.clear();
        }
        for (key, value) in new.others.iter().filter(|o| o.0.starts_with("HTML")) {
            set_html(&mut self.html, key, value)?;
        }
        Ok(())
    }

    fn write(&self, title: &str) -> Result<[Vec<u8>; 2]> {
        let record = |signature: u16, body: &[u8]| match body.is_empty() {
            true => Ok(Vec::new()),
            false => long(title, signature, body),
        };
        let begin = [
            short(BEGIN, AROUND.0),
            long(title, self.first.0, &self.first.1)?,
            record(TARGET, &self.link)?,
            self.events.clone(),
            record(PLAIN, &self.address)?,
            record(FRAME, &self.frame)?,
            self.others.clone(),
        ];
        let end = [
            record(HTML, &self.html)?,
            short(self.end, &[]),
            self.languages.clone(),
            short(END, AROUND.1),
        ];
        Ok([begin.concat(), end.concat()])
    }
}

/// The records of a new hotspot: those in front of its contents, and those behind them.
pub(super) fn records(
    title: &str,
    name: &str,
    new: &HotspotProperties,
    locale: &Locale,
    changed: Timedate,
) -> Result<[Vec<u8>; 2]> {
    let fail = |e: String| refuse(title, format!("{HOTSPOT} {name}: {e}"));
    let words = Words::parse(new.words.as_deref().unwrap_or_default()).map_err(fail)?;
    let mut out = Records::new(&words);
    out.change(&words, new, locale, changed).map_err(fail)?;
    if is_hotspot_name(name) {
        set_html(&mut out.html, "HTML id", name).map_err(fail)?;
    }
    out.write(title)
}

/// The hotspots in the records of a form.
pub(super) fn find(body: &Body<'_>) -> Vec<HotspotRecords> {
    let parts: Vec<(u16, &[u8])> = body.parts.iter().map(|p| (p.signature, p.body)).collect();
    find_hotspots(&parts)
}

impl Plan<'_, '_> {
    /// Give a hotspot other properties.
    pub(super) fn change_hotspot(
        &mut self,
        change: &HotspotChange,
        new_parts: &NewParts<'_>,
    ) -> Result<()> {
        let name = &change.name;
        let at = self.pieces.get(name).copied();
        let hotspot = at.and_then(|at| self.hotspots.iter().find(|h| h.first() == at));
        let Some(hotspot) = hotspot.cloned() else {
            return self.fail(format!("has no [{name}]"));
        };
        let fail = |e: String| refuse(self.title, format!("{name}: {e}"));
        let mut records = Records::read(self.body, &hotspot);
        let old = HotspotLook {
            begin: records.first.1.clone(),
            link: records.link.clone(),
            ..HotspotLook::default()
        };
        let new = &change.properties;
        let words = new.words.clone().unwrap_or_else(|| old.words());
        let words = Words::parse(&words).map_err(fail)?;
        let changed = records.change(&words, new, new_parts.locale, new_parts.changed);
        changed.map_err(fail)?;
        let [begin, end] = records.write(self.title)?;
        for (range, at, records) in [
            (hotspot.begin.clone(), hotspot.first(), begin),
            (hotspot.end.clone(), hotspot.last, end),
        ] {
            for i in range {
                self.replaced[i] = Some(Vec::new());
            }
            self.replaced[at] = Some(records);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use nsf_core::ImageLook;

    use crate::form_lines::images::image;
    use crate::form_lines::tables::tests::{form_with, text_of, with, write};
    use crate::form_lines::tests::{form, FORM};
    use crate::form_lines::{long, short, TEXT};

    /// Hotspots of all kinds behind the first line of the form.
    const LINES: &str = "Title
See [hotspot h1]our website[end of h1], [hotspot menu]the menu[end of menu] or [hotspot h2]what \
                         you like[end of h2].
[hotspot h3]Run[end of h3] and [hotspot h4]run again[end of h4] and [hotspot h5]in a browser[end \
                         of h5]
[hotspot h6]Help[end of h6], [hotspot h7]more help[end of h7]
";
    const LIST: &str = "
---- hotspots ----
h1: link to URL \"https://www.example.com/a?b=1\"
    frame: Main
menu: link to page \"Menu, all\", with a border
    HTML class: big
h2: link to element from a formula
h3: action
h4: action, with a border
    frame: Main
h5: action
h6: pop-up on click, highlighted
    text: First: line
    text: Second line
h7: pop-up on mouse over from a formula
";
    const CODES: &str = "
---- hotspot h2, value (formula) ----
@If(A = \"\"; \"All\"; A)

---- hotspot h2, kind of the element (formula) ----
\"view\"

---- hotspot h3, click (formula) ----
@Command([FileSave])

---- hotspot h4 (LotusScript) ----
Sub Click(Source As Button)
\tMsgbox \"Hi\"
End Sub

---- hotspot h5, onClick (JavaScript) ----
alert('x');

---- hotspot h5, onClick (client) (JavaScript) ----
alert('y');

---- hotspot h7, value (formula) ----
\"Help for \" + @UserName
";

    fn with_hotspots() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = FORM.replace("Title\n", LINES) + CODES;
        let new = new.replace("\n---- tables", &format!("{LIST}\n---- tables"));
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        (raw, id, text)
    }

    #[test]
    fn hotspots_are_added() {
        let (raw, id, text) = with_hotspots();
        assert!(text.contains(LINES), "{text}");
        assert!(text.contains(LIST), "{text}");
        // Notes adds what binds the event of a script.
        let (before, script) = CODES.split_once("Sub Click").unwrap();
        assert!(text.contains(before), "{text}");
        assert!(text.contains(script), "{text}");
        assert!(text.contains("On Event Click From Source Call Click"));
        assert!(write(&raw, id, &text).unwrap().is_none());
    }

    #[test]
    fn hotspots_change() {
        let (raw, id, text) = with_hotspots();
        let value = "\n---- hotspot h2, value (formula) ----\n@If(A = \"\"; \"All\"; A)\n";
        let kind = "\n---- hotspot h2, kind of the element (formula) ----\n\"view\"\n";
        let help = "\n---- hotspot h7, value (formula) ----\n\"Help for \" + @UserName\n";
        for changes in [
            &[("a?b=1", "")][..],
            &[("URL \"https://www.example.com/a?b=1\"", "view \"All\"")],
            &[("page \"Menu, all\", with a border", "URL \"http://x\"")],
            &[(
                "page \"Menu, all\"",
                "form \"A\" in database 85255F6B:005A8AFA",
            )],
            &[("    frame: Main\nmenu", "menu")],
            &[("    frame: Main\nmenu", "    frame: Other\nmenu")],
            &[("HTML class: big", "HTML class: a\n    HTML title: b")],
            &[("    HTML class: big\n", "")],
            &[("h3: action", "h3: action, with a border\n    frame: Other")],
            &[("h4: action, with a border\n    frame: Main", "h4: action")],
            &[(
                "h6: pop-up on click, highlighted",
                "h6: pop-up on mouse over",
            )],
            &[("    text: Second line\n", "")],
            &[("text: First: line", "text: Another one")],
            &[("h7: pop-up on mouse over", "h7: pop-up on click")],
            &[
                (
                    "h7: pop-up on mouse over from a formula",
                    "h7: pop-up on click\n    text: x",
                ),
                (help, ""),
            ],
            &[
                ("h2: link to element from", "h2: link to page from"),
                (kind, ""),
            ],
            &[
                (
                    "h2: link to element from a formula",
                    "h2: link to page \"P\"",
                ),
                (value, ""),
                (kind, ""),
            ],
            &[("@If(A = \"\"; \"All\"; A)", "\"B\"")],
            &[("alert('x')", "alert('z')")],
            &[("[FileSave]", "[FileCloseWindow]")],
            // The contents.
            &[("our website", "the web site")],
            &[("See [hotspot h1]our", "Look at [hotspot h1]")],
            &[("our website[end of h1]", "our[end of h1] website")],
            &[("See [hotspot h1]", "[hotspot h1]See ")],
            &[
                ("the menu[end of menu]", "[A][end of menu]"),
                ("Cell {f2}[A]", "Cell"),
            ],
            // Another place.
            &[
                ("[hotspot h6]Help[end of h6], ", ""),
                (
                    "Run[end of h3]",
                    "Run[end of h3], [hotspot h6]Help[end of h6],",
                ),
            ],
        ] {
            let new = with(&text, changes);
            let written = write(&raw, id, &new).unwrap_or_else(|e| panic!("{changes:?}: {e}"));
            let read = text_of(&written.unwrap(), id);
            assert_eq!(sorted(&read), sorted(&new), "{changes:?}");
        }
    }

    /// The numbers of hotspots without names follow their order in the text.
    fn sorted(text: &str) -> Vec<String> {
        let number = |line: &str| {
            let mut out = line.to_owned();
            for i in 1..9 {
                out = out.replace(&format!("h{i}"), "h");
            }
            out
        };
        let mut lines: Vec<String> = text.lines().map(number).collect();
        lines.sort();
        lines
    }

    #[test]
    fn hotspots_come_and_go() {
        let (raw, id, text) = with_hotspots();
        // Without the marks, the text stays.
        let changes = [
            ("[hotspot menu]the menu[end of menu]", "the menu"),
            (
                "menu: link to page \"Menu, all\", with a border\n    HTML class: big\n",
                "",
            ),
        ];
        let raw = write(&raw, id, &with(&text, &changes)).unwrap().unwrap();
        let text = text_of(&raw, id);
        assert!(
            text.contains("[end of h1], the menu or [hotspot h2]"),
            "{text}"
        );
        // Around a text that is there, and with another name.
        let changes = [
            ("the menu or", "the [hotspot top]menu[end of top] or"),
            ("[hotspot h1]", "[hotspot web]"),
            ("[end of h1]", "[end of web]"),
            ("\nh1: ", "\ntop: link to form \"F\"\nweb: "),
        ];
        let raw = write(&raw, id, &with(&text, &changes)).unwrap().unwrap();
        let text = text_of(&raw, id);
        let line = "See [hotspot web]our website[end of web], the [hotspot top]menu[end of top] or";
        assert!(text.contains(line), "{text}");
        assert!(text.contains("\nweb: link to URL \"https://www.example.com/a?b=1\"\n    frame"));
        assert!(text.contains("\ntop: link to form \"F\"\n"), "{text}");
        // One with a code gets a name, and is another kind with a new one.
        let changes = [
            ("[hotspot h2]", "[hotspot run]"),
            ("[end of h2]", "[end of run]"),
            ("\nh2: ", "\nrun: "),
            ("hotspot h2,", "hotspot run,"),
        ];
        let raw = write(&raw, id, &with(&text, &changes)).unwrap().unwrap();
        let text = text_of(&raw, id);
        assert!(text.contains("---- hotspot run, click (formula) ----\n@Command([FileSave])"));
        let changes = [
            ("[hotspot run]", "[hotspot tip]"),
            ("[end of run]", "[end of tip]"),
            ("\nrun: action\n", "\ntip: pop-up on click\n    text: T\n"),
            (
                "\n---- hotspot run, click (formula) ----\n@Command([FileSave])\n",
                "",
            ),
        ];
        let raw = write(&raw, id, &with(&text, &changes)).unwrap().unwrap();
        let text = text_of(&raw, id);
        assert!(
            text.contains("\ntip: pop-up on click\n    text: T\n"),
            "{text}"
        );
        assert!(!text.contains("FileSave"), "{text}");
    }

    /// The section behind the list of fields, or at the end.
    fn with_list(text: &str, list: &str) -> String {
        with(
            text,
            &[(
                "\n---- tables",
                &format!("\n---- hotspots ----\n{list}\n\n---- tables"),
            )],
        )
    }

    #[test]
    fn hotspots_begin_with_the_text_behind_them() {
        // HTML that is taken over as it is ends between the texts.
        let text = |text: &str| long("", TEXT, &[&[1, 0, 0, 10], text.as_bytes()].concat());
        let records = [
            short(0xFFCC, &[0; 4]),
            text("<b>").unwrap(),
            short(0xFFCD, &[0; 4]),
            text("Next").unwrap(),
            text(" | ").unwrap(),
            text("Last").unwrap(),
        ];
        let (raw, id) = form_with(&records.concat());
        let old = text_of(&raw, id);
        for (line, list) in [
            ("[hotspot h1]Next[end of h1] | Last", "h1: action"),
            (
                "[hotspot h1]Next[end of h1][hotspot h2] | [end of h2][hotspot h3]Last[end of h3]",
                "h1: action\nh2: action\nh3: action",
            ),
            (
                "new [hotspot h1]Next[end of h1][hotspot h2] | Last[end of h2]",
                "h1: action\nh2: action",
            ),
        ] {
            let new = with_list(&with(&old, &[("Next | Last", line)]), list);
            let raw = write(&raw, id, &new).unwrap().unwrap();
            assert_eq!(text_of(&raw, id), new);
        }
    }

    #[test]
    fn a_hotspot_and_its_image_have_attributes_of_their_own() {
        let look = ImageLook::new("a.gif").unwrap();
        let (raw, id) = form_with(&image("", &look).unwrap());
        let old = text_of(&raw, id);
        let new = with(
            &old,
            &[("[image: a.gif]", "[hotspot a][image: a.gif][end of a]")],
        );
        let new = with_list(&new, "a: action\n    HTML title: Of the hotspot");
        let raw = write(&raw, id, &new).unwrap().unwrap();
        assert_eq!(text_of(&raw, id), new);
        let list = "\n---- images ----\na.gif:\n    HTML title: Of the image\n\n---- hotspots";
        let new = with(&new, &[("\n---- hotspots", list)]);
        let raw = write(&raw, id, &new).unwrap().unwrap();
        assert_eq!(text_of(&raw, id), new);
    }

    #[test]
    fn an_action_without_code_gets_one() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = FORM.replace("Title\n", "Title [hotspot a]x[end of a]\n");
        let new = new.replace(
            "\n---- tables",
            "\n---- hotspots ----\na: action\n\n---- tables",
        );
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        for code in [
            "\n---- hotspot a, click (formula) ----\n1\n",
            "\n---- hotspot a (LotusScript) ----\nSub Click(Source As Button)\nEnd Sub\n",
            "\n---- hotspot a, onClick (JavaScript) ----\na();\n",
        ] {
            let raw = write(&raw, id, &(text.clone() + code)).unwrap().unwrap();
            let text = text_of(&raw, id);
            let (heading, end) = code.split_once(" ----\n").unwrap();
            assert!(
                text.contains(heading) && text.contains(end),
                "{code}\n{text}"
            );
            let error = write(
                &raw,
                id,
                &(text + "\n---- hotspot a, onFocus (JavaScript) ----\nb();\n"),
            );
            if !code.contains("JavaScript") {
                let error = error.unwrap_err().to_string();
                assert!(
                    error.contains("only an action without code can get some"),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn mistakes_are_refused() {
        let (raw, id, text) = with_hotspots();
        for (changes, expected) in [
            (
                &[("[end of h1]", "")][..],
                "[hotspot h1] needs an [end of h1] behind its text",
            ),
            (
                &[("[hotspot h1]", "")],
                "[end of h1] needs a [hotspot h1] in front of it",
            ),
            (
                &[("[end of h1], [hotspot menu]", "[hotspot menu], [end of h1]")],
                "[end of h1] needs a [hotspot h1]",
            ),
            (
                &[
                    ("our website", "our [hotspot x]web[end of x]site"),
                    ("\nh3: ", "\nx: action\nh3: "),
                ],
                "[hotspot x] begins inside of [hotspot h1]",
            ),
            (
                &[("\nh3: action\n", "\n")],
                "[hotspot h3] needs a line in the section 'hotspots'",
            ),
            (
                &[("\nh3: action\n", "\nh3:\n")],
                "'h3:' is no hotspot; a line such as",
            ),
            (
                &[("\nh3: action\n", "\nh3: action\nh9: action\n")],
                "the hotspot h9 has no place",
            ),
            (
                &[("\nh3: action\n", "\nh3: button\n")],
                "'button' is no kind of a hotspot",
            ),
            (
                &[("\nh3: action\n", "\nh3: action, highlighted\n")],
                "only a pop-up can be",
            ),
            (
                &[("\nh3: action\n", "\nh3: link to page \"A\"\n")],
                "an action cannot become a link",
            ),
            (
                &[("\nh3: action\n", "\nh3: action\n    text: x\n")],
                "has a line 'text:'",
            ),
            (
                &[("\nh3: action\n", "\nh3: action\n    size: x\n")],
                "possible are lines with",
            ),
            (
                &[("link to page \"Menu, all\"", "link to \"A\"")],
                "after 'link to', one of these",
            ),
            (
                &[("link to page \"Menu, all\"", "link made in Designer")],
                "can only be made there",
            ),
            (
                &[
                    ("    HTML class", "    HTML id: x\n    HTML class"),
                    ("[hotspot menu]the", "[hotspot menu]a"),
                ],
                "needs no line 'HTML id:'",
            ),
            (
                &[(
                    "pop-up on mouse over from a formula",
                    "pop-up on click\n    text: x",
                )],
                "remove the section",
            ),
            (
                &[("\"Menu, all\"", "from a formula")],
                "its formula is missing",
            ),
            (
                &[("    text: First: line\n    text: Second line\n", "")],
                "a line 'text:'",
            ),
            (
                &[
                    ("Title", "Title [hotspot x]a[end of x]"),
                    ("\nh3: ", "\nx: link to URL from a formula\nh3: "),
                ],
                "[hotspot x] needs a section '---- hotspot x, value (formula) ----'",
            ),
            (
                &[(
                    "\n---- hotspot h3, click",
                    "\n---- hotspot h1, click (formula) ----\n1\n\n---- hotspot h3, click",
                )],
                "does not fit the kind of this hotspot",
            ),
        ] {
            let error = write(&raw, id, &with(&text, changes)).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}\n{expected}");
        }
    }
}

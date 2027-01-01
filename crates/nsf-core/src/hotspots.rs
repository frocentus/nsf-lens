//! Action hotspots, pop-ups and links in the text of forms and pages: where their records
//! are, and what Designer has in their properties.

use std::ops::Range;

use crate::decode_lmbcs;
use crate::design_text::link_text;
use crate::frames::ElementLink;
use crate::reader::{u16_at, u32_at};
use crate::sections::{self, SectionRecords};
use crate::table_looks::html_lines;
use crate::text_styles::is_style_name;

const BEGIN: u16 = 0xDD;
const END: u16 = 0xDE;
const POP_UP: u16 = 0xFFA9;
const HOTSPOT: u16 = 0xFFAD;
const LINK: u16 = 0xFF7E;
/// Records that begin and end a hotspot of any kind.
const BEGINS: [u16; 3] = [POP_UP, HOTSPOT, LINK];
const ENDS: [u16; 3] = [0xAA, 0xAE, 0x7F];
/// What a link leads to, the frame for it, and the attributes for HTML.
const TARGET: u16 = 0xFFF6;
const FRAME: u16 = 0xFFF2;
const HTML: u16 = 0xFF7A;
/// Which event has which language, behind the end.
const EVENT_LANGUAGE: u16 = 0xFF5F;
/// Scripts of events, the frame and the compiled script, behind the record that begins it.
const OWN: [u16; 6] = [0xFFF9, 0xFFDC, 0xFF66, 0xFF65, FRAME, 0xFFB1];
/// Around the records of a hotspot.
const AROUND: (&[u8], &[u8]) = (&[0, 0, 0xAD, 0xFF], &[0, 0, 0xAE, 0]);
/// Around a link by the number of an entry in a list of the element.
const AROUND_NUMBER: &[u8] = &[0, 0, 0x91, 0xFF];
/// Around the areas of an image, which are not in the text.
const AROUND_AREAS: &[u8] = &[1, 0, 0xF4, 0xFF];
/// Records that begin and end tables, sections, layout regions and layers.
const OUTER_BEGINS: [u16; 5] = [0xA3, 0xCF, 0xFFCC, 0xB7, 0xFFE6];
const OUTER_ENDS: [u16; 5] = [0xA5, 0xD1, 0xFFCD, 0xB9, 0xFFE7];
const LAYOUT: u16 = 0xB7;
const CELLS: [u16; 2] = [0xA4, 0xD0];

/// The number at the beginning of the record for each kind.
pub const ACTION_KIND: u16 = 2;
pub const CLICKED_POP_UP: u16 = 1;
pub const HOVERED_POP_UP: u16 = 22;
pub const LINK_KIND: u16 = 0x20;
/// The record with a fixed address once more, for programs that only know hotspots.
pub const ADDRESS_KIND: u16 = 11;

const NO_BORDER: u32 = 8;
const HAS_FORMULA: u32 = 0x10;
const IS_COMPUTED_TEXT: u32 = 0x4_0000;
const IS_HIGHLIGHTED: u32 = 0x10_0000;

/// The words for the kinds and looks.
pub const ACTION: &str = "action";
pub const POP_UPS: [&str; 2] = ["pop-up on click", "pop-up on mouse over"];
pub const LINK_TO: &str = "link to ";
/// A link that the text does not show, such as one to a document.
pub const OTHER_LINK: &str = "link made in Designer";
pub const WITH_BORDER: &str = "with a border";
pub const HIGHLIGHTED: &str = "highlighted";

/// The records of a hotspot by their numbers: those in front of its contents, and those
/// behind them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotspotRecords {
    pub begin: Range<usize>,
    pub end: Range<usize>,
    /// The record that ends it, which is one of the last ones.
    pub last: usize,
}

impl HotspotRecords {
    /// The record that begins it, behind the one around all of it.
    pub fn first(&self) -> usize {
        self.begin.start + 1
    }
}

/// Find the action hotspots, pop-ups and links in records, given by their signatures and
/// contents. Only those are found whose records are all known, and whose contents are in one
/// cell.
pub fn find_hotspots(records: &[(u16, &[u8])]) -> Vec<HotspotRecords> {
    let found = find_containers(records).into_iter();
    let found = found.filter_map(|f| match f {
        Found::Hotspot(hotspot) => Some(hotspot),
        Found::Section(_) => None,
    });
    found.collect()
}

/// What has marks at its beginning and its end.
pub(crate) enum Found {
    Hotspot(HotspotRecords),
    Section(SectionRecords),
}

/// The same that has not ended. It is nothing if not all of its records are known.
enum Open {
    Unknown,
    Hotspot(Range<usize>),
    /// The first records, and the numbers of the one that begins it and that of the title.
    Section(Range<usize>, usize, usize),
}

/// Whether this is the record with the address of a link once more, which has no end of its
/// own.
fn is_address(record: &(u16, &[u8])) -> bool {
    record.0 == HOTSPOT && record.1.len() >= 8 && u16_at(record.1, 0) == ADDRESS_KIND
}

/// Find the hotspots and sections, in the order in which they begin.
pub(crate) fn find_containers(records: &[(u16, &[u8])]) -> Vec<Found> {
    let mut found = Vec::new();
    // The places that are open now, and the hotspots with their places.
    let mut path = vec![0];
    let mut hidden = 0;
    let mut open: Vec<(Open, Vec<usize>)> = Vec::new();
    let mut i = 0;
    while let Some(&(signature, body)) = records.get(i) {
        match signature {
            LAYOUT => hidden += 1,
            BEGIN if body == AROUND_AREAS => hidden += 1,
            END if body == AROUND_AREAS && hidden > 0 => hidden -= 1,
            _ => {}
        }
        if signature == OUTER_ENDS[3] && hidden > 0 {
            hidden -= 1;
        }
        if OUTER_BEGINS.contains(&signature) {
            path.push(i);
        } else if OUTER_ENDS.contains(&signature) {
            path.pop();
        } else if CELLS.contains(&signature) {
            path.pop();
            path.push(i);
        } else if BEGINS.contains(&signature) {
            let section = sections::begins_section(signature, body);
            let begin = match section {
                true => sections::begin_of(records, i).map_or(Open::Unknown, |(begin, title)| {
                    Open::Section(begin, i, title)
                }),
                false => begin_of(records, i).map_or(Open::Unknown, Open::Hotspot),
            };
            i = match &begin {
                Open::Hotspot(begin) | Open::Section(begin, ..) => begin.end,
                Open::Unknown if signature == LINK => {
                    let own = records[i + 1..].iter();
                    let next = i + 1 + own.take_while(|r| [TARGET, FRAME].contains(&r.0)).count();
                    next + usize::from(records.get(next).is_some_and(is_address))
                }
                Open::Unknown => i + 1,
            };
            let begin = if hidden == 0 { begin } else { Open::Unknown };
            open.push((begin, path.clone()));
            continue;
        } else if ENDS.contains(&signature) {
            match open.pop().filter(|(_, place)| *place == path) {
                Some((Open::Hotspot(begin), _)) => {
                    found.extend(end_of(records, i, begin.end).map(|end| {
                        let last = i;
                        Found::Hotspot(HotspotRecords { begin, end, last })
                    }));
                }
                Some((Open::Section(begin, first, title), _)) if signature == ENDS[1] => {
                    found.push(Found::Section(SectionRecords {
                        end: sections::end_of(records, i, begin.end),
                        begin,
                        first,
                        title,
                        last: i,
                    }));
                }
                _ => {}
            }
        }
        i += 1;
    }
    found.sort_by_key(|f| match f {
        Found::Hotspot(hotspot) => hotspot.begin.start,
        Found::Section(section) => section.begin.start,
    });
    found
}

/// The records of a hotspot in front of its contents, if this one begins it.
fn begin_of(records: &[(u16, &[u8])], at: usize) -> Option<Range<usize>> {
    let start = at.checked_sub(1)?;
    if records[start] != (BEGIN, AROUND.0) {
        return None;
    }
    let (signature, body) = records[at];
    if body.len() < 6 {
        return None;
    }
    let (kind, flags) = (u16_at(body, 0), u32_at(body, 2));
    let mut end = at + 1;
    let has = |at: usize, signature: u16| records.get(at).is_some_and(|r| r.0 == signature);
    match (signature, kind) {
        (HOTSPOT, ACTION_KIND) => {}
        (POP_UP, CLICKED_POP_UP | HOVERED_POP_UP) if flags & IS_COMPUTED_TEXT == 0 => {}
        (LINK, LINK_KIND) if has(end, TARGET) => {
            end += 1;
            // Designer writes the address in front of the frame, other programs behind it.
            let has_frame = has(end, FRAME);
            end += usize::from(has_frame);
            end += usize::from(records.get(end).is_some_and(is_address));
            end += usize::from(!has_frame && has(end, FRAME));
            if records.get(end) == Some(&(BEGIN, AROUND_NUMBER)) {
                let inside = records[end..].iter();
                end += 1 + { inside }.position(|r| *r == (END, AROUND_NUMBER))?;
            }
            return Some(start..end);
        }
        _ => return None,
    }
    if body.len() < 8 {
        return None;
    }
    end += records[end..]
        .iter()
        .take_while(|r| OWN.contains(&r.0))
        .count();
    Some(start..end)
}

/// The records of a hotspot behind its contents, which this one ends.
fn end_of(records: &[(u16, &[u8])], at: usize, contents: usize) -> Option<Range<usize>> {
    let has_html = at > contents && records[at - 1].0 == HTML;
    let languages = records[at + 1..].iter();
    let end = at + 1 + languages.take_while(|r| r.0 == EVENT_LANGUAGE).count();
    let is_end = records.get(end) == Some(&(END, AROUND.1));
    is_end.then_some(at - usize::from(has_html)..end + 1)
}

/// Whether a hotspot can have this name. It is also its ID for HTML. Those of an `h` with a
/// number are for hotspots without a name of their own.
pub fn is_hotspot_name(name: &str) -> bool {
    let number = name.strip_prefix('h').unwrap_or_default();
    let is_number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    // The ends of tables and of the header have marks like that of a hotspot.
    is_style_name(name) && !is_number && !["table", "header"].contains(&name)
}

/// The mark in front of the contents of a hotspot, without its brackets.
pub fn hotspot_begin(name: &str) -> String {
    format!("hotspot {name}")
}

/// The mark behind them.
pub fn hotspot_end(name: &str) -> String {
    format!("end of {name}")
}

/// An action hotspot, a pop-up or a link in the text of a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignHotspot {
    /// Its ID for HTML, or its number such as `h1`.
    pub name: String,
    pub look: HotspotLook,
}

impl DesignHotspot {
    /// The lines below that with its kind.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let mut lines = self.look.lines();
        lines.retain(|l| *l != ("HTML id", self.name.clone()));
        lines
    }
}

/// The contents of the records with the properties of a hotspot. Those that it does not have
/// are empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotspotLook {
    /// The record that begins it.
    pub begin: Vec<u8>,
    pub link: Vec<u8>,
    pub frame: Vec<u8>,
    pub html: Vec<u8>,
}

impl HotspotLook {
    /// From the records at its beginning and end.
    pub fn read(records: &[(u16, &[u8])], hotspot: &HotspotRecords) -> Self {
        let find = |range: Range<usize>, signature: u16| {
            let found = records[range].iter().find(|r| r.0 == signature);
            found.map_or(Vec::new(), |r| r.1.to_vec())
        };
        Self {
            begin: records[hotspot.first()].1.to_vec(),
            link: find(hotspot.begin.clone(), TARGET),
            frame: find(hotspot.begin.clone(), FRAME),
            html: find(hotspot.end.clone(), HTML),
        }
    }

    /// The names of the lines that a hotspot can have.
    pub fn keys() -> [&'static str; 7] {
        [
            "text",
            "frame",
            "HTML id",
            "HTML class",
            "HTML style",
            "HTML title",
            "HTML attributes",
        ]
    }

    fn flags(&self) -> u32 {
        u32_at(&self.begin, 2)
    }

    /// Its kind, what a link leads to, and whether it has a border.
    pub fn words(&self) -> String {
        let has_formula = self.flags() & HAS_FORMULA != 0;
        let mut words = match u16_at(&self.begin, 0) {
            _ if !self.link.is_empty() => match ElementLink::read(&self.link) {
                Some(link) => format!("{LINK_TO}{}", link_text(&link)),
                None => OTHER_LINK.to_owned(),
            },
            ACTION_KIND => ACTION.to_owned(),
            kind => {
                let what = POP_UPS[usize::from(kind == HOVERED_POP_UP)];
                match has_formula {
                    true => format!("{what} from a formula"),
                    false => what.to_owned(),
                }
            }
        };
        for (is_there, word) in [
            (self.flags() & NO_BORDER == 0, WITH_BORDER),
            (self.flags() & IS_HIGHLIGHTED != 0, HIGHLIGHTED),
        ] {
            if is_there {
                words += ", ";
                words += word;
            }
        }
        words
    }

    /// The text of a pop-up that no formula calculates.
    pub fn text(&self) -> String {
        let is_pop_up = [CLICKED_POP_UP, HOVERED_POP_UP].contains(&u16_at(&self.begin, 0));
        if !is_pop_up || !self.link.is_empty() || self.flags() & HAS_FORMULA != 0 {
            return String::new();
        }
        let text = self.begin.get(8..).unwrap_or_default();
        let text = text.split(|b| *b == 0).next().unwrap_or_default();
        decode_lmbcs(text).replace("\r\n", "\n").replace('\r', "\n")
    }

    /// The frame in which a link opens, if no formula calculates it.
    pub fn frame(&self) -> String {
        match self.frame.len() > 8 && u16_at(&self.frame, 2) == 0 {
            true => {
                let end = self
                    .frame
                    .len()
                    .min(8 + usize::from(u16_at(&self.frame, 0)));
                decode_lmbcs(&self.frame[8..end])
            }
            false => String::new(),
        }
    }

    /// The other properties. Each line of the text of a pop-up is one of its own.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let text = self.text();
        let text = text.trim_end().split('\n');
        let mut lines: Vec<(&str, String)> = text.map(|l| ("text", l.trim().to_owned())).collect();
        if lines.iter().all(|l| l.1.is_empty()) {
            lines.clear();
        }
        let frame = self.frame();
        if !frame.is_empty() {
            lines.push(("frame", frame));
        }
        lines.extend(html_lines(&self.html));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Record = (u16, &'static [u8]);

    const TEXT: Record = (0xFF85, b"\0\0\0\x0ctext");
    const FIRST: Record = (BEGIN, AROUND.0);
    const LAST: Record = (END, AROUND.1);
    const ACTION_RECORD: Record = (HOTSPOT, &[2, 0, 0x1C, 0, 0, 0, 0, 0]);
    const CLOSED: Record = (0xAE, &[]);

    fn found(records: &[(u16, &[u8])]) -> Vec<(Range<usize>, Range<usize>)> {
        let found = find_hotspots(records).into_iter();
        found.map(|h| (h.begin, h.end)).collect()
    }

    #[test]
    fn hotspots_are_found_with_their_records() {
        let html: Record = (HTML, &[0; 20]);
        let language: Record = (EVENT_LANGUAGE, &[0; 12]);
        let event: Record = (0xFFF9, &[0; 28]);
        let records = [
            TEXT,
            FIRST,
            ACTION_RECORD,
            event,
            (FRAME, &[0; 8]),
            TEXT,
            html,
            CLOSED,
            language,
            LAST,
        ];
        assert_eq!(found(&records), [(1..5, 6..10)]);
        // One in another one, and a link with its address.
        let link = [
            FIRST,
            (LINK, &[0x20, 0, 8, 0, 0, 0, 0, 0][..]),
            (TARGET, &[0; 30]),
            (FRAME, &[0; 8]),
            (HOTSPOT, &[11, 0, 8, 0x10, 0, 0, 1, 0, b'x', 0]),
            TEXT,
            CLOSED,
            LAST,
        ];
        let mut inside = [&[FIRST, ACTION_RECORD][..], &link, &[CLOSED, LAST]].concat();
        assert_eq!(found(&inside), [(0..2, 10..12), (2..7, 8..10)]);
        // The order in which Designer writes them.
        inside.swap(5, 6);
        assert_eq!(found(&inside), [(0..2, 10..12), (2..7, 8..10)]);
    }

    #[test]
    fn hotspots_over_the_end_of_something_are_left_out() {
        // The contents begin in HTML that is taken over as it is, and end behind it.
        for (begin, end) in OUTER_BEGINS.into_iter().zip(OUTER_ENDS) {
            let (begin, end): (Record, Record) = ((begin, &[]), (end, &[]));
            let over = [begin, FIRST, ACTION_RECORD, end, TEXT, CLOSED, LAST];
            assert_eq!(found(&over), []);
            if begin.0 != LAYOUT {
                let inside = [begin, FIRST, ACTION_RECORD, TEXT, CLOSED, LAST, end];
                assert_eq!(found(&inside), [(1..3, 4..6)]);
            }
        }
        // Without the records around it.
        assert_eq!(found(&[ACTION_RECORD, TEXT, CLOSED]), []);
        assert_eq!(found(&[FIRST, ACTION_RECORD, TEXT, CLOSED]), []);
        assert_eq!(found(&[FIRST, (HOTSPOT, &[2, 0]), TEXT, CLOSED, LAST]), []);
    }

    #[test]
    fn properties_become_words() {
        let look = |begin: &[u8]| HotspotLook {
            begin: begin.to_vec(),
            ..HotspotLook::default()
        };
        let pop_up = look(b"\x16\0\0\0\x10\0\x05\0a\nb \0");
        assert_eq!(
            pop_up.words(),
            "pop-up on mouse over, with a border, highlighted"
        );
        let lines = pop_up.lines();
        assert_eq!(lines, [("text", "a".to_owned()), ("text", "b".to_owned())]);
        let computed = look(&[1, 0, 0x1C, 0, 0, 0, 2, 0, b'x', 0]);
        assert_eq!(computed.words(), "pop-up on click from a formula");
        assert_eq!(computed.lines(), []);
        let mut action = look(ACTION_RECORD.1);
        action.frame = b"\x04\0\0\0\0\0\0\0Main".to_vec();
        assert_eq!(action.words(), "action");
        assert_eq!(action.lines(), [("frame", "Main".to_owned())]);
        // A frame from a formula has a section of its own.
        action.frame[2] = 1;
        assert_eq!(action.lines(), []);
    }

    #[test]
    fn names_of_hotspots() {
        for name in ["menu", "h", "home", "h1a", "a1"] {
            assert!(is_hotspot_name(name), "{name}");
        }
        for name in ["", "h1", "h27", "table", "header", "a b", "a]"] {
            assert!(!is_hotspot_name(name), "{name}");
        }
    }
}

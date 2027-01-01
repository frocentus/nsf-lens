//! The arrangement of framesets, and links to design elements in general.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};
use crate::{FontStyle, Formula, Locale};

/// A design element, database or address that a frame or an entry of an outline
/// shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementLink {
    /// Such as `form`, `view`, `page` or `URL`.
    pub kind: &'static str,
    /// The name with aliases, the address, or the universal ID of a view or
    /// document. Empty for a database.
    pub name: String,
    /// `name` is a formula that calculates it.
    pub is_formula: bool,
    /// The replica ID of another database, or one that each user has, such as
    /// `mail file`.
    pub database: Option<String>,
    /// The universal ID of the view that a link to a document also has.
    pub view: Option<String>,
}

const LINK_HEADER: usize = 22;
const LINK_FORMULA: u32 = 1;
/// The database is one that each user has.
const LINK_USER_DATABASE: u32 = 0x80;
/// The IDs are in the record itself, and not in the field `$FormLinks`.
const LINK_IDS: u32 = 2;
/// The three flags below are there.
const LINK_CHOICES: u32 = 0x100;
const LINK_NO_ACTION_BAR: u32 = 0x8000_0000;
const LINK_NO_HEADER: u32 = 0x4000_0000;
const LINK_SIMPLE: u32 = 0x1000_0000;

/// The body of the record with a link that has its IDs in itself. The record can also have
/// their number in the field `$FormLinks`, whose contents are `links`.
pub(crate) fn link_with_ids<'a>(body: &'a [u8], links: &[u8]) -> Cow<'a, [u8]> {
    if body.len() < LINK_HEADER {
        return body.into();
    }
    let has_number = u16_at(body, 4) == 2 && u32_at(body, 0) & LINK_IDS == 0;
    let start = LINK_HEADER + usize::from(u16_at(body, 10)) + usize::from(u16_at(body, 12));
    if !has_number || body.len() != start + 2 {
        return body.into();
    }
    let Some(ids) = crate::controls::ids_of(u16_at(body, start), links) else {
        return body.into();
    };
    let mut out = [&body[..start], ids].concat();
    out[0] |= LINK_IDS as u8;
    out.into()
}

impl ElementLink {
    /// A link by the IDs of the database, the view and the document. `kind` is that of a link
    /// without a document.
    pub(crate) fn from_ids(kind: &'static str, data: &[u8], is_user_database: bool) -> Self {
        let ids = [&data[8..24], &data[24..40]].map(|id| {
            let part = |at| u32_at(id, at);
            let is_set = id.iter().any(|b| *b != 0);
            let text = || {
                let (a, b) = (part(4), part(0));
                format!("{a:08X}{b:08X}{:08X}{:08X}", part(12), part(8))
            };
            is_set.then(text)
        });
        let [view, document] = ids;
        let kind = match (&document, &view) {
            (Some(_), _) => "document",
            (None, Some(_)) if kind != "folder" => "view",
            (None, Some(_)) => "folder",
            (None, None) => "database",
        };
        let (name, view) = match document {
            Some(document) => (document, view),
            None => (view.unwrap_or_default(), None),
        };
        Self {
            kind,
            name,
            is_formula: false,
            database: database(data, is_user_database),
            view,
        }
    }

    /// From the body of the record with a link.
    pub(crate) fn read(body: &[u8]) -> Option<Self> {
        if body.len() < LINK_HEADER {
            return None;
        }
        let flags = u32_at(body, 0);
        let hints = usize::from(u16_at(body, 10)) + usize::from(u16_at(body, 12));
        let data = body.get(LINK_HEADER + hints..)?;
        let len = usize::from(u16_at(body, 8));
        let kind = match u16_at(body, 6) {
            1 => "document",
            2 => "view",
            3 => "form",
            4 => "navigator",
            5 => "database",
            6 => "frameset",
            7 => "page",
            8 | 19 => "image",
            9 => "icon",
            10 => "help about the database",
            11 => "help on using the database",
            20 => "folder",
            _ => "element",
        };
        let is_user_database = flags & LINK_USER_DATABASE != 0;
        let (kind, name, database) = match u16_at(body, 4) {
            1 => ("URL", data.get(..len)?, None),
            2 if data.len() >= 40 => return Some(Self::from_ids(kind, data, is_user_database)),
            // Notes makes such a link from DXL, and it leads nowhere. It can have a number without
            // IDs for it.
            2 if len == 0 && data.len() <= 2 => (kind, &[][..], None),
            3 if data.len() >= 8 => (
                kind,
                data[8..].get(..len)?,
                database(data, is_user_database),
            ),
            _ => return None,
        };
        let is_formula = flags & LINK_FORMULA != 0;
        let name = match is_formula {
            true => Formula::from_compiled(name).ok()?.source(&Locale::us()),
            false => decode_lmbcs(name).trim_end_matches('\0').to_owned(),
        };
        Some(Self {
            kind,
            name,
            is_formula,
            database,
            view: None,
        })
    }
}

/// Databases that each user has, with the numbers instead of their IDs.
pub const USER_DATABASES: [(&str, u32); 3] = [
    ("mail file", 0x0E00),
    ("address book", 0x0E01),
    ("subscriptions", 0x0E02),
];

/// The database of a link, or none if it is the same one.
fn database(data: &[u8], is_user_database: bool) -> Option<String> {
    let (high, low) = (u32_at(data, 4), u32_at(data, 0));
    let mut users = USER_DATABASES.iter();
    let user = users.find(|d| is_user_database && d.1 == low);
    match user {
        Some((name, _)) => Some((*name).to_owned()),
        None if (high, low) == (0, 0) => None,
        None => Some(format!("{high:08X}:{low:08X}")),
    }
}

/// The formulas for the name and for the kind of the element, in the body of the
/// record with a link.
pub(crate) fn link_formulas(body: &[u8]) -> [Option<&[u8]>; 2] {
    if body.len() < LINK_HEADER || u32_at(body, 0) & LINK_FORMULA == 0 {
        return [None; 2];
    }
    let hints = usize::from(u16_at(body, 10)) + usize::from(u16_at(body, 12));
    // Names have the ID of the database in front, addresses and actions do not.
    let id = if u16_at(body, 4) == 3 { 8 } else { 0 };
    let start = LINK_HEADER + hints + id;
    let formulas = body.get(start..start + usize::from(u16_at(body, 8)));
    let formulas = formulas.filter(|f| f.len() > 2).unwrap_or_default();
    if formulas.is_empty() {
        return [None; 2];
    }
    // Each formula begins with its length.
    let first = usize::from(u16_at(formulas, 0)).clamp(2, formulas.len());
    let (name, kind) = formulas.split_at(first);
    [Some(name), Some(kind).filter(|k| k.len() > 2)]
}

/// The height of a row or the width of a column in a frameset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSize {
    Pixels(u16),
    Percent(u16),
    /// Its part of what the others leave.
    Relative(u16),
}

/// An area that is divided into rows and columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameSet {
    /// At least one. Usually either the rows or the columns are only one.
    pub rows: Vec<FrameSize>,
    pub columns: Vec<FrameSize>,
    /// In pixels; `None` if nothing is specified.
    pub border_width: Option<u16>,
    pub border_color: Option<[u8; 3]>,
    /// In pixels.
    pub spacing: u16,
    /// Row by row.
    pub areas: Vec<FrameArea>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameArea {
    Set(FrameSet),
    Frame(Frame),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub name: String,
    /// The name of the frame in which links open.
    pub target: String,
    pub contents: Option<ElementLink>,
    /// `Some(true)` always, `Some(false)` never, `None` if necessary.
    pub scroll_bars: Option<bool>,
    pub resizable: bool,
    /// With a border that looks three-dimensional.
    pub border: bool,
    /// In pixels; `None` if nothing is specified.
    pub margin_width: Option<u16>,
    pub margin_height: Option<u16>,
    /// It gets the focus when the frameset opens.
    pub initial_focus: bool,
    /// Three choices for what it shows, such as a view.
    pub hides_action_bar: bool,
    pub hides_header: bool,
    pub simple_appearance: bool,
    pub caption: Option<FrameCaption>,
}

/// The border of a frame with a text or arrows to open and close it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameCaption {
    pub has_text: bool,
    pub has_arrows: bool,
    /// Where the border is: `top`, `bottom`, `left` or `right`.
    pub side: &'static str,
    pub centered: bool,
    /// The size when the user opens the frame.
    pub open: Option<FrameSize>,
    pub font: Option<FontStyle>,
    pub background: Option<[u8; 3]>,
}

pub(crate) const FRAMESET: u16 = 0xFFF0;
pub(crate) const FRAME: u16 = 0xFFF1;
const FRAMESET_HEADER: usize = 46;
const FRAME_HEADER: usize = 32;
/// More than Notes can show, and enough to protect the stack.
const MAX_DEPTH: usize = 64;

const SET_BORDER_WIDTH: u32 = 4;
const SET_BORDER_COLOR: u32 = 0x40;
const MARGIN_WIDTH: u32 = 2;
const MARGIN_HEIGHT: u32 = 4;
const SCROLL_BARS: u32 = 0x10;
const CAPTION_TEXT: u32 = 0x20;
const CAPTION_ARROWS: u32 = 0x40;
const CAPTION_PERCENT: u32 = 0x80;
const INITIAL_FOCUS: u32 = 0x100;
/// In the second word with flags.
const HAS_CAPTION: u16 = 0x2000;
const HAS_COLORS: u16 = 0x4000;
const HAS_TYPEFACE: u16 = 0x1000;
/// The color of the background, the font and the color of the text.
const COLORS_SIZE: usize = 16;

/// The part of the record with the caption, behind the names of the frame.
pub(crate) fn caption_data(body: &[u8]) -> Option<&[u8]> {
    if body.len() < FRAME_HEADER || u16_at(body, 4) & HAS_CAPTION == 0 {
        return None;
    }
    let names = usize::from(u16_at(body, 18)) + usize::from(u16_at(body, 22));
    body.get(FRAME_HEADER + names..).filter(|d| d.len() >= 2)
}

/// Its name, if it has one.
pub(crate) fn frame_name(body: &[u8]) -> String {
    let name = body.get(FRAME_HEADER..FRAME_HEADER + usize::from(u16_at(body, 18)));
    name.map(decode_lmbcs).unwrap_or_default()
}

impl Frame {
    fn read(body: &[u8], faces: &HashMap<u8, String>) -> Option<Self> {
        if body.len() < FRAME_HEADER {
            return None;
        }
        let flags = u32_at(body, 0);
        let set = |flag: u32, at: usize| (flags & flag != 0).then(|| u16_at(body, at));
        let name_end = FRAME_HEADER + usize::from(u16_at(body, 18));
        let target = body.get(name_end..name_end + usize::from(u16_at(body, 22)))?;
        let shown = flags & (CAPTION_TEXT | CAPTION_ARROWS);
        let caption = match caption_data(body) {
            Some(data) if shown != 0 => {
                let rest = data.get(2 + usize::from(u16_at(data, 0))..)?;
                let look = caption_look(u16_at(body, 4), rest.get(6..)?, faces);
                let rest = rest.get(..6)?;
                let open = u16_at(rest, 4);
                Some(FrameCaption {
                    has_text: flags & CAPTION_TEXT != 0,
                    has_arrows: flags & CAPTION_ARROWS != 0,
                    side: match u16_at(rest, 0) {
                        0 => "top",
                        1 => "bottom",
                        2 => "left",
                        3 => "right",
                        _ => return None,
                    },
                    centered: u16_at(rest, 2) == 2,
                    open: match (open, flags & CAPTION_PERCENT != 0) {
                        (0, _) => None,
                        (_, true) => Some(FrameSize::Percent(open)),
                        (_, false) => Some(FrameSize::Pixels(open)),
                    },
                    background: look.as_ref().and_then(|l| l.0),
                    font: look.map(|l| l.1),
                })
            }
            _ => None,
        };
        Some(Self {
            name: frame_name(body),
            target: decode_lmbcs(target),
            contents: None,
            scroll_bars: match set(SCROLL_BARS, 8) {
                Some(1) => Some(true),
                Some(2) => Some(false),
                _ => None,
            },
            resizable: body[7] == 0,
            border: body[6] != 0,
            margin_width: set(MARGIN_WIDTH, 10),
            margin_height: set(MARGIN_HEIGHT, 12),
            initial_focus: flags & INITIAL_FOCUS != 0,
            hides_action_bar: false,
            hides_header: false,
            simple_appearance: false,
            caption,
        })
    }
}

/// The color of the background and the font of a caption, in what follows its text.
fn caption_look(
    parts: u16,
    data: &[u8],
    faces: &HashMap<u8, String>,
) -> Option<(Option<[u8; 3]>, FontStyle)> {
    let colors = data
        .get(..COLORS_SIZE)
        .filter(|_| parts & HAS_COLORS != 0)?;
    // The value 1 stands for an exact color.
    let exact = |at: usize| {
        (u16_at(colors, at) == 1).then(|| [colors[at + 2], colors[at + 3], colors[at + 4]])
    };
    let mut font = FontStyle::read(colors[6..10].try_into().ok()?, faces);
    if parts & HAS_TYPEFACE != 0 {
        let name = data.get(COLORS_SIZE..)?;
        let name = name.get(2..2 + usize::from(u16_at(name.get(..2)?, 0)))?;
        font.face = decode_lmbcs(name).trim_end_matches('\0').to_owned();
    }
    if let Some(color) = exact(10) {
        font.color = Some(color);
    }
    Some((exact(0), font))
}

/// The records of a frameset in their order.
pub(crate) enum FrameRecord<'a> {
    Set(&'a [u8]),
    /// With the record of its contents.
    Frame(&'a [u8], Option<&'a [u8]>),
}

/// The frameset, or `None` if the records do not fit together.
pub(crate) fn read_frames(
    records: &[FrameRecord<'_>],
    faces: &HashMap<u8, String>,
    links: &[u8],
) -> Option<FrameSet> {
    let mut records = records.iter();
    let FrameRecord::Set(body) = records.next()? else {
        return None;
    };
    let set = read_set(body, &mut records, 0, faces, links)?;
    records.next().is_none().then_some(set)
}

fn read_set<'a, 'b: 'a>(
    body: &[u8],
    records: &mut impl Iterator<Item = &'a FrameRecord<'b>>,
    depth: usize,
    faces: &HashMap<u8, String>,
    links: &[u8],
) -> Option<FrameSet> {
    if body.len() < FRAMESET_HEADER || depth > MAX_DEPTH {
        return None;
    }
    let flags = u32_at(body, 0);
    let rows = usize::from(u16_at(body, 30));
    let columns = usize::from(u16_at(body, 32));
    let sizes = body.get(FRAMESET_HEADER..FRAMESET_HEADER + 4 * (rows + columns))?;
    let mut sizes = sizes
        .chunks_exact(4)
        .map(|size| match (u16_at(size, 0), u16_at(size, 2)) {
            (1, value) => Some(FrameSize::Pixels(value)),
            (2, value) => Some(FrameSize::Percent(value)),
            (3, value) => Some(FrameSize::Relative(value)),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let mut columns = sizes.split_off(rows);
    for list in [&mut sizes, &mut columns] {
        if list.is_empty() {
            list.push(FrameSize::Relative(1));
        }
    }
    let mut areas = Vec::new();
    for _ in 0..sizes.len() * columns.len() {
        areas.push(match records.next()? {
            FrameRecord::Set(body) => {
                FrameArea::Set(read_set(body, records, depth + 1, faces, links)?)
            }
            FrameRecord::Frame(body, contents) => {
                let mut frame = Frame::read(body, faces)?;
                if let Some(contents) = contents {
                    frame.contents = Some(ElementLink::read(&link_with_ids(contents, links))?);
                    let flags = u32_at(contents, 0);
                    let is_set = |flag| flags & LINK_CHOICES != 0 && flags & flag != 0;
                    frame.hides_action_bar = is_set(LINK_NO_ACTION_BAR);
                    frame.hides_header = is_set(LINK_NO_HEADER);
                    frame.simple_appearance = is_set(LINK_SIMPLE);
                }
                FrameArea::Frame(frame)
            }
        });
    }
    // The value 1 stands for an exact color.
    let has_color = flags & SET_BORDER_COLOR != 0 && u16_at(body, 38) == 1;
    Some(FrameSet {
        rows: sizes,
        columns,
        border_width: (flags & SET_BORDER_WIDTH != 0).then(|| u16_at(body, 10)),
        border_color: has_color.then(|| [body[40], body[41], body[42]]),
        spacing: u16_at(body, 14),
        areas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(records: &[FrameRecord<'_>]) -> Option<FrameSet> {
        read_frames(records, &HashMap::new(), &[])
    }

    #[test]
    fn links_with_a_number_have_their_ids_in_a_list() {
        let mut body = vec![0; LINK_HEADER];
        (body[4], body[6], body[10], body[12]) = (2, 1, 3, 2);
        body.extend(b"CN=hi\x01\0");
        let mut list = vec![0; 2 + 80];
        list[0] = 2;
        (list[42], list[42 + 24]) = (1, 2);
        let link = link_with_ids(&body, &list);
        assert_eq!((link[0], link.len()), (2, LINK_HEADER + 5 + 40));
        let link = ElementLink::read(&link).unwrap();
        assert_eq!(link.kind, "document");
        assert_eq!(link.name, "00000000000000020000000000000000");
        assert_eq!(
            (&link.database.unwrap()[..], link.view),
            ("00000000:00000001", None)
        );
        // Without the list, it leads nowhere.
        for list in [&[][..], &list[..50], &[1, 0]] {
            assert_eq!(link_with_ids(&body, list), body);
        }
        let link = ElementLink::read(&body).unwrap();
        assert_eq!((link.kind, &link.name[..]), ("document", ""));
        for len in 0..body.len() {
            link_with_ids(&body[..len], &list);
        }
    }

    fn set(rows: &[(u16, u16)], columns: &[(u16, u16)]) -> Vec<u8> {
        let mut body = vec![0; FRAMESET_HEADER];
        body[0] = 0x44;
        body[10] = 2;
        body[30] = rows.len() as u8;
        body[32] = columns.len() as u8;
        body[38] = 1;
        body[40..43].copy_from_slice(&[1, 0xAB, 3]);
        for (kind, value) in rows.iter().chain(columns) {
            body.extend(kind.to_le_bytes());
            body.extend(value.to_le_bytes());
        }
        body
    }

    fn frame(name: &str, target: &str) -> Vec<u8> {
        let mut body = vec![0; FRAME_HEADER];
        body[0] = 0xF0;
        body[5] = 0x20;
        body[7] = 1;
        body[8] = 2;
        body[18] = name.len() as u8;
        body[22] = target.len() as u8;
        body.extend(name.bytes());
        body.extend(target.bytes());
        // No formula, at the left, centered, 30 percent.
        body.extend([0, 0, 2, 0, 2, 0, 30, 0]);
        body
    }

    fn link(kind: u16, class: u16, flags: u8, data: &[u8], len: usize) -> Vec<u8> {
        let mut body = vec![0; LINK_HEADER];
        body[0] = flags;
        body[4] = kind as u8;
        body[6] = class as u8;
        body[8] = len as u8;
        body.extend(data);
        body
    }

    #[test]
    fn frames_are_nested() {
        let (outer, inner) = (set(&[], &[(1, 90), (3, 1)]), set(&[(2, 40), (3, 3)], &[]));
        let (a, b) = (frame("", ""), frame("View", "Preview"));
        let view = link(3, 2, 0, b"\0\0\0\0\0\0\0\0All", 3);
        let records = [
            FrameRecord::Set(&outer),
            FrameRecord::Frame(&a, None),
            FrameRecord::Set(&inner),
            FrameRecord::Frame(&b, Some(&view)),
            FrameRecord::Frame(&a, None),
        ];
        let text = read(&records).unwrap().text();
        let caption = "caption and arrows centered at the left, opens to 30%";
        let expected = format!(
            "columns 90px *, border 2px, border color #01ab03\n    \
             frame, no scroll bars, fixed size, {caption}\n    \
             rows 40% 3*, border 2px, border color #01ab03\n        \
             frame View, view \"All\", links open in Preview, no scroll bars, fixed size, {caption}\n        \
             frame, no scroll bars, fixed size, {caption}\n"
        );
        assert_eq!(text, expected);
        assert!(read(&records[..4]).is_none());
        assert!(read(&records[1..]).is_none());
        for end in 0..outer.len() {
            assert!(read(&[FrameRecord::Set(&outer[..end])]).is_none());
        }
        // It ends without an overflow of the stack.
        let one = set(&[], &[(3, 1)]);
        let many: Vec<_> = (0..100_000).map(|_| FrameRecord::Set(&one)).collect();
        assert!(read(&many).is_none());
    }

    #[test]
    fn links_name_their_database() {
        let read = |body: &[u8]| ElementLink::read(body).unwrap();
        let mail = read(&link(3, 3, 0x80, b"\0\x0E\0\0\0\0\0\0Memo", 4));
        assert_eq!((mail.kind, &mail.name[..]), ("form", "Memo"));
        assert_eq!(mail.database.as_deref(), Some("mail file"));
        let url = read(&link(1, 0, 0, b"/a", 2));
        assert_eq!((url.kind, &url.name[..], url.database), ("URL", "/a", None));
        let mut ids = [0; 40];
        ids[..8].copy_from_slice(&[4, 3, 2, 1, 8, 7, 6, 5]);
        let database = read(&link(2, 5, 2, &ids, 0));
        assert_eq!((database.kind, &database.name[..]), ("database", ""));
        assert_eq!(database.database.as_deref(), Some("05060708:01020304"));
        ids[8..24].copy_from_slice(&[4, 3, 2, 1, 8, 7, 6, 5, 1, 0, 0, 0, 2, 0, 0, 0]);
        let view = read(&link(2, 2, 2, &ids, 0));
        assert_eq!(view.kind, "view");
        assert_eq!(view.name, "05060708010203040000000200000001");
        assert!(ElementLink::read(&link(3, 3, 0, b"\0\0", 9)).is_none());
    }
}

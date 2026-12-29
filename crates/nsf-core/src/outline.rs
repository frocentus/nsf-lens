//! The entries of outlines, which users see as a navigation.

use crate::frames::{link_formulas, ElementLink};
use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};

/// An entry of an outline. Its formulas are in [`crate::DesignSource::codes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    /// 0 for the entries at the top; the others belong to the one before with a
    /// lower level.
    pub level: u16,
    /// Empty if a formula calculates it.
    pub label: String,
    pub alias: String,
    /// The text that appears next to the mouse pointer, for buttons of toolbars.
    pub popup: String,
    pub contents: OutlineContents,
    /// The name of the frame in which it opens.
    pub target: String,
    pub image: Option<ElementLink>,
    pub shows_image: bool,
    pub keeps_focus: bool,
    pub hidden_in_notes: bool,
    pub hidden_on_web: bool,
    pub right_to_left: bool,
}

/// What a click on an entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutlineContents {
    None,
    /// It runs a formula.
    Action,
    Link(ElementLink),
    /// All views or folders that the outline does not name.
    OtherViews,
    OtherFolders,
    OtherPrivateViews,
    OtherPrivateFolders,
    /// Something of Notes itself, such as a button of a toolbar. DXL does not
    /// tell the kind either.
    Special(i16),
}

/// A formula of an entry, in its compiled form.
pub(crate) struct EntryFormula<'a> {
    /// The number of the entry, from 0 on.
    pub entry: usize,
    pub event: &'static str,
    pub data: &'a [u8],
}

const HEADER: usize = 74;
const ENTRY: usize = 72;

// Offsets of the lengths of the parts, in the order of the parts.
const LABEL: usize = 16;
const LINK: usize = 20;
const IMAGE: usize = 24;
const TARGET: usize = 28;
const HIDE: usize = 32;
const ALIAS: usize = 36;
const TOOLBAR_OLD: usize = 56;
const TOOLBAR: usize = 58;
const POPUP: usize = 18;
/// The document that a bookmark belongs to.
const DOCUMENT: usize = 22;
const PARTS: [usize; 10] = [
    LABEL,
    LINK,
    IMAGE,
    TARGET,
    HIDE,
    ALIAS,
    TOOLBAR_OLD,
    TOOLBAR,
    POPUP,
    DOCUMENT,
];

const HIDDEN_IN_NOTES: u32 = 2;
const PRIVATE: u32 = 4;
const HIDDEN_ON_WEB: u32 = 0x10;
const KEEPS_FOCUS: u32 = 0x200;
const NO_IMAGE: u32 = 0x400;
const RIGHT_TO_LEFT: u32 = 0x1000;

// The first word of a part is its type.
const TYPE_TEXT: u16 = 0x0500;
const TYPE_FORMULA: u16 = 0x0600;
const TYPE_RECORD: u16 = 1;

fn text(part: &[u8]) -> String {
    match part.len() > 2 && u16_at(part, 0) == TYPE_TEXT {
        true => decode_lmbcs(until_nul(&part[2..])),
        false => String::new(),
    }
}

fn until_nul(data: &[u8]) -> &[u8] {
    let end = data.iter().position(|b| *b == 0);
    &data[..end.unwrap_or(data.len())]
}

fn formula(part: &[u8]) -> Option<&[u8]> {
    (part.len() > 2 && u16_at(part, 0) == TYPE_FORMULA).then(|| &part[2..])
}

/// The body of the record in a part.
fn record(part: &[u8]) -> Option<&[u8]> {
    if part.len() < 6 || u16_at(part, 0) != TYPE_RECORD {
        return None;
    }
    part.get(6..2 + usize::from(u16_at(part, 4)))
}

/// Read the values of the items of an outline. `None` if they are not valid.
pub(crate) fn read_outline<'a>(
    items: &[&'a [u8]],
) -> Option<(Vec<OutlineEntry>, Vec<EntryFormula<'a>>)> {
    let first = items.first().filter(|f| f.len() >= HEADER)?;
    // One count for each item.
    let parts = usize::from(u16_at(first, 4));
    let counts = first.get(HEADER..HEADER + 2 * parts)?;
    if usize::from(u16_at(first, 8)) != ENTRY || items.len() < parts {
        return None;
    }
    let mut entries = Vec::new();
    let mut formulas = Vec::new();
    for (i, count) in counts.chunks_exact(2).enumerate() {
        let mut rest = match i {
            0 => &items[0][HEADER + 2 * parts..],
            _ => items[i],
        };
        for _ in 0..u16_at(count, 0) {
            let size = ENTRY + usize::from(u16_at(rest.get(..ENTRY)?, 2));
            let entry = rest.get(..size)?;
            entries.push(read_entry(entry, entries.len(), &mut formulas)?);
            rest = &rest[size..];
        }
        if !rest.is_empty() {
            return None;
        }
    }
    Some((entries, formulas))
}

fn read_entry<'a>(
    entry: &'a [u8],
    number: usize,
    formulas: &mut Vec<EntryFormula<'a>>,
) -> Option<OutlineEntry> {
    let (head, mut rest) = entry.split_at(ENTRY);
    if usize::from(u16_at(head, 0)) != ENTRY {
        return None;
    }
    let mut parts = [&entry[..0]; PARTS.len()];
    for (part, at) in parts.iter_mut().zip(PARTS) {
        let len = usize::from(u16_at(head, at));
        *part = rest.get(..len)?;
        rest = &rest[len..];
    }
    if !rest.is_empty() {
        return None;
    }
    let [label, link, image, target, hide, alias, _, _, popup, _] = parts;
    let flags = u32_at(head, 4);
    let mut add = |event, data: Option<&'a [u8]>| {
        formulas.extend(data.map(|data| EntryFormula {
            entry: number,
            event,
            data,
        }));
    };
    add("label", formula(label));
    let link = record(link);
    let image = record(image);
    let kind = u16_at(head, 38) as i16;
    let is_action = link.is_some_and(|body| body.len() >= 22 && u16_at(body, 4) == 5);
    let event = if is_action {
        "click"
    } else {
        "name of the element"
    };
    // A link to a document has no formula, and neither has an old icon.
    let of_link = |body: Option<&'a [u8]>| body.map_or([None; 2], link_formulas);
    let [name, class] = of_link(link);
    add(event, name);
    add("kind of the element", class);
    add("image", of_link(image)[0]);
    add("target frame", formula(target));
    add("hide when", formula(hide));

    let is_private = flags & PRIVATE != 0;
    let element = link.filter(|_| !is_action).and_then(ElementLink::read);
    Some(OutlineEntry {
        level: u16_at(head, 14),
        label: text(label),
        alias: text(alias),
        popup: text(popup),
        contents: match (kind, element) {
            _ if is_action => OutlineContents::Action,
            // An action without a formula.
            (5, None) => OutlineContents::Action,
            (0, None) => OutlineContents::None,
            (1..=i16::MAX, Some(element)) => OutlineContents::Link(element),
            (-4, _) if is_private => OutlineContents::OtherPrivateViews,
            (-4, _) => OutlineContents::OtherViews,
            (-3, _) if is_private => OutlineContents::OtherPrivateFolders,
            (-3, _) => OutlineContents::OtherFolders,
            _ => OutlineContents::Special(kind),
        },
        target: text(target),
        image: image.and_then(ElementLink::read),
        shows_image: flags & NO_IMAGE == 0,
        keeps_focus: flags & KEEPS_FOCUS != 0,
        hidden_in_notes: flags & HIDDEN_IN_NOTES != 0,
        hidden_on_web: flags & HIDDEN_ON_WEB != 0,
        right_to_left: flags & RIGHT_TO_LEFT != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An entry with parts at the places of their lengths.
    fn entry(level: u8, kind: i16, flags: u32, parts: &[(usize, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0; ENTRY];
        out[0] = ENTRY as u8;
        out[4..8].copy_from_slice(&flags.to_le_bytes());
        out[14] = level;
        out[38..40].copy_from_slice(&kind.to_le_bytes());
        for at in PARTS {
            for (_, data) in parts.iter().filter(|p| p.0 == at) {
                out[at] = data.len() as u8;
                out.extend(data);
            }
        }
        out[2] = (out.len() - ENTRY) as u8;
        out
    }

    fn part(kind: u16, data: &[u8]) -> Vec<u8> {
        [&kind.to_le_bytes(), data].concat()
    }

    fn link(flags: u8, kind: u8, class: u8, id: &[u8], name: &[u8]) -> Vec<u8> {
        let mut body = vec![0; 22];
        (body[0], body[4], body[6], body[8]) = (flags, kind, class, name.len() as u8);
        body.extend(id);
        body.extend(name);
        let head = [0xF6, 0xFF, body.len() as u8 + 4, 0];
        part(TYPE_RECORD, &[&head[..], &body].concat())
    }

    #[test]
    fn entries_can_be_in_several_items() {
        let formula = |text: &[u8]| [&[text.len() as u8 + 2, 0], text].concat();
        let both = [formula(b"name"), formula(b"kind")].concat();
        let first = entry(
            0,
            3,
            0,
            &[
                (LABEL, part(TYPE_TEXT, b"All\0\0")),
                (ALIAS, part(TYPE_TEXT, b"a\0")),
                (TARGET, part(TYPE_TEXT, b"View\0")),
                (LINK, link(0, 3, 2, &[0; 8], b"By Date")),
                (POPUP, part(TYPE_TEXT, b"Help\0")),
            ],
        );
        let second = entry(
            1,
            3,
            HIDDEN_ON_WEB | NO_IMAGE,
            &[
                (LABEL, part(TYPE_FORMULA, b"label")),
                (LINK, link(1, 3, 2, &[0; 8], &both)),
                (HIDE, part(TYPE_FORMULA, b"hide")),
            ],
        );
        let third = entry(0, 5, 0, &[(LINK, link(1, 5, 14, &[], &formula(b"click")))]);
        let others = [entry(0, -4, PRIVATE, &[]), entry(0, -10, 0, &[])].concat();

        let mut head = [0; HEADER];
        (head[0], head[4], head[6], head[8]) = (1, 2, 5, 72);
        let one = [&head[..], &[2, 0, 3, 0], &first, &second].concat();
        let two = [third, others].concat();
        let (entries, formulas) = read_outline(&[&one, &two, &[]]).unwrap();
        assert_eq!(entries.len(), 5);
        let all = &entries[0];
        assert_eq!(
            [&all.label, &all.alias, &all.target, &all.popup],
            ["All", "a", "View", "Help"]
        );
        let OutlineContents::Link(view) = &all.contents else {
            panic!("{:?}", all.contents);
        };
        assert_eq!((view.kind, &view.name[..]), ("view", "By Date"));
        assert_eq!((entries[1].level, entries[1].shows_image), (1, false));
        assert!(entries[1].hidden_on_web && !entries[1].hidden_in_notes);
        assert_eq!(entries[2].contents, OutlineContents::Action);
        assert_eq!(entries[3].contents, OutlineContents::OtherPrivateViews);
        assert_eq!(entries[4].contents, OutlineContents::Special(-10));
        let found: Vec<_> = formulas.iter().map(|f| (f.entry, f.event)).collect();
        let expected = [
            (1, "label"),
            (1, "name of the element"),
            (1, "kind of the element"),
            (1, "hide when"),
            (2, "click"),
        ];
        assert_eq!(found, expected);
        assert_eq!(formulas[2].data, formula(b"kind"));

        // Damaged items are refused.
        for end in 0..one.len() {
            assert!(read_outline(&[&one[..end], &two]).is_none());
        }
        assert!(read_outline(&[&one, &two[..two.len() - 1]]).is_none());
        assert!(read_outline(&[&one]).is_none());
        assert!(read_outline(&[]).is_none());
    }
}

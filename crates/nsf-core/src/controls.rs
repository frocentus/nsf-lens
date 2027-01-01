//! The other elements that can be embedded in forms and pages: link icons, navigators, editors,
//! date pickers, group schedulers, folder panes and controls for uploading files. All of them
//! are an [`EmbeddedLook`].

use std::collections::HashMap;

use crate::design_text::{link_text, one_line};
use crate::embedded::{
    cm, flags, put, put_flags, read_text, size_of, text_record, word, EmbeddedKind, EmbeddedLook,
    BLACK, BORDER_KEY, ELEMENT_KEY, FITS_HEIGHT, FITS_WIDTH, FIXED_HEIGHT, FIXED_WIDTH, FLAGS,
    HEIGHT, NAME_KEY, NOTHING, OLD_FIT, PLACEHOLDER_SIZE, SCROLLBARS, TARGET_KEY, THIN_SCROLLBARS,
    USUAL_FONT, WIDTH,
};
use crate::frames::{ElementLink, USER_DATABASES};
use crate::hotspots::OTHER_LINK;
use crate::table_looks::{html_lines, set_html, Fill, TableLook, HTML_KEYS};
use crate::text_styles::{color_text, parse_color, twips_text, FontStyle};
use crate::{decode_lmbcs, encode_lmbcs};

/// The icon of a link by its number in the field `$FormLinks`, and with its IDs.
pub const NUMBERED_LINK: u16 = 0xFF91;
pub const LINK_ICON: u16 = 0xFF92;
/// More about a date picker, and about an editor.
pub const DATE_LOOK: u16 = 0xFF5D;
pub const EDITOR_LOOK: u16 = 0xFFFF;
/// The IDs of the database, the view and the document.
pub const LINK_IDS: usize = 40;

/// The size of an element that has none of its own.
pub const USUAL_SIZE: &str = "usual size";
const WINDOW_WIDE: &str = "as wide as the window";
const WINDOW_HIGH: &str = "as high as the window";
const PROPORTIONAL: (&str, u32) = ("proportional", 0x2_0000);

const COMMENT_KEYS: [&str; 3] = ["comment", "server", "anchor"];
const FONT_KEY: &str = "font";
const HEADER_KEY: &str = "header color";
const BACKGROUND_KEY: &str = "background";
const DATABASE_KEY: &str = "database";

// In the record with the size.
const FONT: usize = 10;
const FILL: usize = 32;
const COLOR: usize = 38;
// In that with more about a date picker, whose flags are at the beginning.
const DATE_SIZE: usize = 58;
const HAS_HEADER: u32 = 1;
const HAS_TARGET: u32 = 2;
const HEADER: usize = 4;
const TARGET_SIZE: usize = 16;
const EDITOR_SIZE: usize = 60;
const NO_ACTIONS: (&str, u32) = ("without action bar", 4);
const NAME_SIZE: usize = 4;
// In the record with the name of a navigator.
const LINK_DATABASE: usize = 22;
const USER_DATABASE: u8 = 0x80;

impl EmbeddedKind {
    /// Whether it is none of those with many properties, a view or an outline.
    pub fn is_control(self) -> bool {
        !matches!(self, Self::View | Self::Outline)
    }

    fn has_size(self) -> bool {
        matches!(self, Self::DatePicker | Self::Editor | Self::Scheduler)
    }
}

/// The names of the lines below such an element.
pub(crate) fn keys(kind: EmbeddedKind) -> Vec<&'static str> {
    match kind {
        EmbeddedKind::LinkIcon => [&COMMENT_KEYS[..], &[TARGET_KEY]].concat(),
        EmbeddedKind::Navigator => vec![ELEMENT_KEY, DATABASE_KEY],
        EmbeddedKind::Editor => vec![ELEMENT_KEY, NAME_KEY, BORDER_KEY],
        EmbeddedKind::DatePicker => {
            vec![TARGET_KEY, FONT_KEY, HEADER_KEY, BACKGROUND_KEY, BORDER_KEY]
        }
        EmbeddedKind::FolderPane => vec![FONT_KEY],
        EmbeddedKind::Upload => HTML_KEYS.to_vec(),
        _ => Vec::new(),
    }
}

pub(crate) fn new(kind: EmbeddedKind) -> EmbeddedLook {
    let mut out = EmbeddedLook::empty(kind);
    if kind == EmbeddedKind::LinkIcon {
        out.body = vec![0; LINK_IDS + COMMENT_KEYS.len()];
        return out;
    }
    out.body = kind.numbers().0.to_le_bytes().to_vec();
    out.body.extend([8, 0, 0, 0, 0, 0]);
    if kind.has_size() {
        let mut placeholder = vec![0; PLACEHOLDER_SIZE];
        put(&mut placeholder, 0, kind.numbers().0);
        for at in [FONT, 22, 26] {
            placeholder[at..at + 4].copy_from_slice(&USUAL_FONT);
        }
        placeholder[FILL..FILL + 6].copy_from_slice(&NOTHING);
        placeholder[COLOR..COLOR + 6].copy_from_slice(&BLACK);
        let (bits, width, height) = match kind {
            EmbeddedKind::Editor => (0x4409, 100, 2880),
            _ => (0x4408, 0, 0),
        };
        put_flags(&mut placeholder, FLAGS, bits);
        put(&mut placeholder, WIDTH, width);
        put(&mut placeholder, HEIGHT, height);
        out.placeholder = placeholder;
    }
    match kind {
        EmbeddedKind::DatePicker => {
            out.details = vec![0; DATE_SIZE];
            out.details[HEADER..HEADER + 6].copy_from_slice(&NOTHING);
        }
        EmbeddedKind::Editor => {
            out.details = vec![0; EDITOR_SIZE];
            out.details[0] = 1;
        }
        _ => {}
    }
    out
}

pub(crate) fn is_complete(look: &EmbeddedLook) -> bool {
    let has_details = match look.kind {
        EmbeddedKind::LinkIcon => return look.body.len() > LINK_IDS,
        EmbeddedKind::DatePicker => look.details.len() >= DATE_SIZE,
        EmbeddedKind::Editor => look.details.len() >= 4,
        _ => true,
    };
    let has_size = !look.kind.has_size() || look.placeholder.len() == PLACEHOLDER_SIZE;
    has_details && has_size && look.body.len() >= 8
}

/// The record of an icon with its IDs, from that with a number. `links` are the contents of the
/// field `$FormLinks`. Without the IDs, it leads nowhere.
pub(crate) fn icon_with_ids(body: &[u8], links: &[u8]) -> Vec<u8> {
    let ids = ids_of(word(body, 0), links).unwrap_or(&[0; LINK_IDS]);
    [ids, body.get(2..).unwrap_or_default()].concat()
}

/// The IDs with this number.
pub(crate) fn ids_of(number: u16, links: &[u8]) -> Option<&[u8]> {
    let number = usize::from(number);
    let start = 2 + LINK_IDS * number;
    let count = usize::from(word(links, 0));
    links
        .get(start..start + LINK_IDS)
        .filter(|_| number < count)
}

/// What a link icon leads to.
fn target_of(look: &EmbeddedLook) -> Option<ElementLink> {
    let ids = look.body.get(..LINK_IDS)?;
    let is_set = ids.iter().any(|b| *b != 0);
    is_set.then(|| ElementLink::from_ids("element", ids, false))
}

/// The comment, the server and the anchor of a link icon.
fn comments(look: &EmbeddedLook) -> [Vec<u8>; 3] {
    let rest = look.body.get(LINK_IDS..).unwrap_or_default();
    let mut texts = rest.split(|b| *b == 0);
    std::array::from_fn(|_| texts.next().unwrap_or_default().to_vec())
}

/// The size of an element.
fn size_words(look: &EmbeddedLook) -> Vec<String> {
    let bits = flags(&look.placeholder, FLAGS);
    let [width, height] = [WIDTH, HEIGHT].map(|at| word(&look.placeholder, at));
    let width = match (bits & FITS_WIDTH != 0, width) {
        (true, 0) => Some(WINDOW_WIDE.to_owned()),
        (true, width) => Some(format!("{width}% wide")),
        (false, 0) => None,
        (false, width) => Some(format!("{} wide", twips_text(width))),
    };
    let height = match (bits & FITS_HEIGHT != 0, height) {
        (true, _) => Some(WINDOW_HIGH.to_owned()),
        (false, 0) => None,
        (false, height) => Some(format!("{} high", twips_text(height))),
    };
    let mut out: Vec<String> = [width, height].into_iter().flatten().collect();
    if out.is_empty() {
        out.push(USUAL_SIZE.to_owned());
    }
    out
}

pub(crate) fn words(look: &EmbeddedLook) -> String {
    if look.kind == EmbeddedKind::LinkIcon {
        return target_of(look).map_or(OTHER_LINK.to_owned(), |link| link_text(&link));
    }
    if !look.kind.has_size() {
        return USUAL_SIZE.to_owned();
    }
    let mut out = size_words(look);
    let bits = flags(&look.placeholder, FLAGS);
    match look.kind {
        EmbeddedKind::DatePicker if bits & PROPORTIONAL.1 != 0 => {
            out.push(PROPORTIONAL.0.to_owned());
        }
        EmbeddedKind::Editor if bits & SCROLLBARS == 0 => out.push(
            match bits & THIN_SCROLLBARS {
                0 => "scrollbars",
                _ => "thin scrollbars",
            }
            .to_owned(),
        ),
        _ => {}
    }
    if look.kind == EmbeddedKind::Editor && flags(&look.details, 0) & NO_ACTIONS.1 != 0 {
        out.push(NO_ACTIONS.0.to_owned());
    }
    out.join(", ")
}

impl EmbeddedLook {
    /// Give the icon of a link the IDs of a database, a view and a document.
    pub fn set_link_ids(&mut self, ids: &[u8; LINK_IDS]) {
        if self.kind == EmbeddedKind::LinkIcon {
            self.body[..LINK_IDS].copy_from_slice(ids);
        }
    }
}

/// The opposite, except for the target of a link icon.
pub(crate) fn set_words(look: &mut EmbeddedLook, text: &str) -> Result<(), String> {
    if text == words(look) {
        return Ok(());
    }
    let kind = look.kind.text();
    match look.kind {
        EmbeddedKind::Scheduler => {
            return Err(format!("a {kind} can only be changed in Designer"));
        }
        EmbeddedKind::LinkIcon => return Err(format!("'{text}' is no link")),
        EmbeddedKind::DatePicker | EmbeddedKind::Editor => {}
        _ => {
            return Err(format!(
                "'{text}' is not possible for the {kind}, only '{USUAL_SIZE}'"
            ))
        }
    }
    let is_date = look.kind == EmbeddedKind::DatePicker;
    let before = size_words(look);
    let (mut width, mut height) = (None, None);
    let mut options = if is_date { 0 } else { SCROLLBARS };
    let mut without_actions = false;
    let mut found: Vec<&str> = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if found.contains(&part) {
            return Err(format!("'{part}' is there twice"));
        }
        found.push(part);
        let size = |end: &str| {
            let size = part.strip_suffix(end).and_then(cm);
            size.filter(|n| *n > 0).map(|n| (0, n))
        };
        let percent = part.strip_suffix("% wide").and_then(|n| n.parse().ok());
        let percent = percent.filter(|n| (1..=100).contains(n));
        let is_new = match part {
            USUAL_SIZE => width.replace((0, 0)).is_none() && height.replace((0, 0)).is_none(),
            WINDOW_WIDE => width.replace((FITS_WIDTH, 0)).is_none(),
            WINDOW_HIGH => height.replace((FITS_HEIGHT, 0)).is_none(),
            _ if is_date && part == PROPORTIONAL.0 => {
                options |= PROPORTIONAL.1;
                true
            }
            _ if !is_date && part == NO_ACTIONS.0 => {
                without_actions = true;
                true
            }
            "scrollbars" | "thin scrollbars" if !is_date => {
                let thin = if part == "scrollbars" {
                    0
                } else {
                    THIN_SCROLLBARS
                };
                let is_new = options == SCROLLBARS;
                options = thin;
                is_new
            }
            _ => match (percent, size(" wide"), size(" high")) {
                (Some(n), ..) => width.replace((FITS_WIDTH, n)).is_none(),
                (_, Some(size), _) => width.replace(size).is_none(),
                (_, _, Some(size)) => height.replace(size).is_none(),
                _ => {
                    let options = if is_date {
                        PROPORTIONAL.0
                    } else {
                        "scrollbars"
                    };
                    return Err(format!(
                        "'{part}' is not possible for the {kind}; examples are '{USUAL_SIZE}', \
                         '8cm wide, 5cm high', '100% wide', '{WINDOW_HIGH}' and '{options}'"
                    ));
                }
            },
        };
        if !is_new {
            return Err(format!("'{part}' does not fit the others"));
        }
    }
    let mut bits = flags(&look.placeholder, FLAGS);
    let all = if is_date {
        PROPORTIONAL.1
    } else {
        SCROLLBARS | THIN_SCROLLBARS
    };
    bits = bits & !all | options;
    let is_wide = |part: &String| part.ends_with("wide") || part == WINDOW_WIDE;
    for (size, at, all, kept) in [
        (
            width,
            WIDTH,
            FITS_WIDTH | OLD_FIT | FIXED_WIDTH,
            before.iter().find(|p| is_wide(p)),
        ),
        (
            height,
            HEIGHT,
            FITS_HEIGHT | FIXED_HEIGHT,
            before.iter().find(|p| !is_wide(p)),
        ),
    ] {
        // With bits that the text does not show.
        if kept.is_some_and(|k| found.contains(&&k[..])) {
            continue;
        }
        let (bit, size) = size.unwrap_or((0, 0));
        let fixed = if at == HEIGHT { FIXED_HEIGHT } else { 0 };
        bits = bits & !all | bit | fixed;
        if bit != FITS_HEIGHT {
            put(&mut look.placeholder, at, size);
        }
    }
    put_flags(&mut look.placeholder, FLAGS, bits);
    if !is_date {
        let bits = flags(&look.details, 0) & !NO_ACTIONS.1;
        let bit = if without_actions { NO_ACTIONS.1 } else { 0 };
        put_flags(&mut look.details, 0, bits | bit);
    }
    Ok(())
}

/// The font with its color, if the element has one.
pub(crate) fn font(look: &EmbeddedLook, faces: &HashMap<u8, String>) -> FontStyle {
    let stored = match look.kind {
        EmbeddedKind::FolderPane => look.body.get(8..12),
        _ => look.placeholder.get(FONT..FONT + 4),
    };
    let stored = stored.map_or(USUAL_FONT, |f| [f[0], f[1], f[2], f[3]]);
    let mut out = FontStyle::read(stored, faces);
    if look.kind == EmbeddedKind::DatePicker {
        out.read_color(look.placeholder.get(COLOR..).unwrap_or_default());
    }
    out
}

fn fill(data: &[u8], at: usize) -> Option<String> {
    Some(match Fill::read(data.get(at..at + 6)?)? {
        Fill::Transparent => "none".to_owned(),
        fill => fill.to_string(),
    })
}

/// What the line `key` tells, except for the font. Nothing if the element has none.
pub(crate) fn value(look: &EmbeddedLook, key: &str) -> Option<String> {
    let some = |text: String| Some(one_line(&text)).filter(|t| !t.is_empty());
    if let Some(i) = COMMENT_KEYS.iter().position(|k| *k == key) {
        return some(decode_lmbcs(&comments(look)[i]));
    }
    match key {
        TARGET_KEY if look.kind == EmbeddedKind::LinkIcon => match word(&look.target, 2) & 1 {
            0 => some(read_text(&look.target, 8)),
            _ => None,
        },
        TARGET_KEY => {
            let end = DATE_SIZE + usize::from(word(&look.details, TARGET_SIZE));
            some(decode_lmbcs(look.details.get(DATE_SIZE..end)?))
        }
        NAME_KEY => {
            let end = EDITOR_SIZE + usize::from(word(&look.details, NAME_SIZE));
            some(decode_lmbcs(look.details.get(EDITOR_SIZE..end)?))
        }
        HEADER_KEY if flags(&look.details, 0) & HAS_HEADER == 0 => None,
        HEADER_KEY => fill(&look.details, HEADER),
        BACKGROUND_KEY => fill(&look.placeholder, FILL),
        DATABASE_KEY => ElementLink::read(&look.link)?.database,
        BORDER_KEY => {
            let look = TableLook {
                frame: look.border.clone(),
                ..TableLook::default()
            };
            let mut lines = look.lines().into_iter();
            lines.find(|l| l.0 == "frame").map(|l| l.1)
        }
        key => {
            let mut lines = html_lines(&look.html).into_iter();
            lines.find(|l| l.0 == key).map(|l| l.1)
        }
    }
}

fn color_record(value: &str, usual: [u8; 6]) -> Result<[u8; 6], String> {
    if value.is_empty() {
        return Ok(usual);
    }
    if value == "none" {
        return Ok(NOTHING);
    }
    let color = parse_color(value)
        .ok_or_else(|| format!("'{value}' is no color; use a name such as 'teal', or '#008080'"))?;
    Ok(match color {
        Some([red, green, blue]) => [1, 0, red, green, blue, 0],
        None => [9, 0, 0, 0, 0, 0],
    })
}

/// Change one of the lines, except for the name of an element and the border. An empty value is
/// the usual one.
pub(crate) fn set(
    look: &mut EmbeddedLook,
    key: &str,
    value: &str,
    face: &mut dyn FnMut(&FontStyle) -> Result<u8, String>,
) -> Result<(), String> {
    let new = encode_lmbcs(value);
    if !keys(look.kind).contains(&key) {
        return Err(format!(
            "'{key}' is not possible for a {}",
            look.kind.text()
        ));
    }
    if let Some(i) = COMMENT_KEYS.iter().position(|k| *k == key) {
        let mut texts = comments(look);
        texts[i] = new;
        look.body.truncate(LINK_IDS);
        for text in texts {
            look.body.extend(text);
            look.body.push(0);
        }
        size_of(&look.body)?;
        return Ok(());
    }
    match key {
        TARGET_KEY if look.kind == EmbeddedKind::LinkIcon => {
            look.target = match value.is_empty() {
                true => Vec::new(),
                false => text_record(&new, 8)?,
            };
        }
        TARGET_KEY => {
            look.details.truncate(DATE_SIZE);
            put(&mut look.details, TARGET_SIZE, size_of(&new)?);
            let bits = flags(&look.details, 0) & !HAS_TARGET;
            let bit = if new.is_empty() { 0 } else { HAS_TARGET };
            put_flags(&mut look.details, 0, bits | bit);
            look.details.extend(new);
        }
        NAME_KEY => {
            look.details.resize(EDITOR_SIZE, 0);
            put(&mut look.details, NAME_SIZE, size_of(&new)?);
            // Without an even size, Designer loses the border, which follows.
            let is_odd = new.len() % 2 == 1;
            look.details.extend(new);
            look.details.extend(is_odd.then_some(0));
        }
        FONT_KEY => {
            let usual = font(&EmbeddedLook::new(look.kind), &HashMap::new());
            let font = match value {
                "" => usual,
                value => FontStyle::parse(value)?,
            };
            let number = match look.kind {
                // Its color is in a place of its own.
                EmbeddedKind::DatePicker => 0,
                _ => font.number_of_color("the font of a folder pane")?,
            };
            let stored = [face(&font)?, font.attributes, number, font.size];
            if look.kind == EmbeddedKind::FolderPane {
                let data: &[u8] = if value.is_empty() { &[] } else { &stored };
                look.body.truncate(6);
                look.body.extend((data.len() as u16).to_le_bytes());
                look.body.extend(data);
            } else {
                look.placeholder[FONT..FONT + 4].copy_from_slice(&stored);
                let color = color_record(&color_text(font.color), BLACK)?;
                look.placeholder[COLOR..COLOR + 6].copy_from_slice(&color);
            }
        }
        HEADER_KEY => {
            let color = color_record(value, NOTHING)?;
            look.details[HEADER..HEADER + 6].copy_from_slice(&color);
            let bits = flags(&look.details, 0) & !HAS_HEADER;
            let bit = if color == NOTHING { 0 } else { HAS_HEADER };
            put_flags(&mut look.details, 0, bits | bit);
        }
        BACKGROUND_KEY => {
            let color = color_record(value, NOTHING)?;
            look.placeholder[FILL..FILL + 6].copy_from_slice(&color);
        }
        DATABASE_KEY => set_database(look, value)?,
        key => set_html(&mut look.html, key, value)?,
    }
    Ok(())
}

/// Give the record with the name of a navigator the replica ID of a database.
fn set_database(look: &mut EmbeddedLook, value: &str) -> Result<(), String> {
    let mut id = [0; 8];
    let user = USER_DATABASES.iter().find(|d| d.0 == value);
    if let Some((_, number)) = user {
        id[..4].copy_from_slice(&number.to_le_bytes());
    } else if !value.is_empty() {
        let parts = value.split_once(':');
        let parts = parts.filter(|p| [p.0, p.1].iter().all(|p| p.len() == 8));
        let number = |text: &str| u32::from_str_radix(text, 16).ok();
        let parts = parts.and_then(|(high, low)| Some((number(high)?, number(low)?)));
        let (high, low) = parts.ok_or_else(|| {
            format!(
                "'{value}' is no replica ID such as '85255F6B:005A8AFA', and not 'mail file', \
                 'address book' or 'subscriptions'"
            )
        })?;
        id[..4].copy_from_slice(&low.to_le_bytes());
        id[4..].copy_from_slice(&high.to_le_bytes());
    }
    if look.is_computed() {
        return Err("a formula calculates the name of the navigator".into());
    }
    let place = look.link.get_mut(LINK_DATABASE..LINK_DATABASE + 8);
    place
        .ok_or("the navigator has no fixed name")?
        .copy_from_slice(&id);
    look.link[0] &= !USER_DATABASE;
    if user.is_some() {
        look.link[0] |= USER_DATABASE;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedded::DesignEmbedded;

    const IDS: [u8; LINK_IDS] = {
        let mut ids = [0; LINK_IDS];
        // The low half of an ID is in front.
        (ids[0], ids[4]) = (2, 1);
        (ids[8], ids[12], ids[16], ids[20]) = (4, 3, 6, 5);
        (ids[24], ids[28], ids[32], ids[36]) = (8, 7, 10, 9);
        ids
    };
    const VIEW: &str = "00000003000000040000000500000006";
    const DOCUMENT: &str = "0000000700000008000000090000000A";

    fn set(look: &mut EmbeddedLook, key: &str, value: &str) -> Result<(), String> {
        look.set(key, value, &mut |f| Ok(f.known_face().unwrap_or(5)))
    }

    fn lines(look: &EmbeddedLook) -> Vec<(&'static str, String)> {
        let faces = HashMap::from([(5, "Arial".to_owned())]);
        let element = DesignEmbedded {
            piece: format!("{}: x1", look.kind.text()),
            fonts: look.fonts(&faces),
            look: look.clone(),
        };
        element.lines()
    }

    #[test]
    fn all_lines_can_be_set_and_reset() {
        for kind in EmbeddedKind::ALL.into_iter().filter(|k| k.is_control()) {
            let mut usual = EmbeddedLook::new(kind);
            usual.set_element("x1").unwrap();
            assert!(usual.is_complete());
            assert_eq!(lines(&usual), [], "{kind:?}");
            for key in kind.keys() {
                let values: &[&str] = match key {
                    ELEMENT_KEY => continue,
                    FONT_KEY => &["Arial 12, bold, red"],
                    HEADER_KEY | BACKGROUND_KEY => &["teal", "#010203", "system color"],
                    BORDER_KEY => &["solid 1px"],
                    DATABASE_KEY => &["85255F6B:005A8AFA", "mail file"],
                    _ => &["Größe", "Detail"],
                };
                for value in values {
                    let mut look = usual.clone();
                    set(&mut look, key, value).unwrap();
                    assert!(look.is_complete());
                    assert_eq!(lines(&look), [(key, (*value).to_owned())], "{kind:?}");
                    set(&mut look, key, "").unwrap();
                    assert_eq!(look, usual, "{kind:?} {key}");
                }
            }
            assert!(set(&mut usual, "opened", "all").is_err());
        }
    }

    #[test]
    fn sizes_are_read_and_set() {
        for (kind, texts) in [
            (
                EmbeddedKind::DatePicker,
                &[
                    "8cm wide, 5cm high, proportional",
                    "as wide as the window, as high as the window",
                    "50% wide, 1cm high",
                    "3cm wide",
                    "usual size, proportional",
                    USUAL_SIZE,
                ][..],
            ),
            (
                EmbeddedKind::Editor,
                &[
                    "100% wide, 5cm high, scrollbars",
                    "8cm wide, as high as the window, thin scrollbars, without action bar",
                    "50% wide, without action bar",
                    "100% wide, 5.08cm high",
                ],
            ),
        ] {
            let usual = EmbeddedLook::new(kind);
            let mut look = usual.clone();
            for text in texts {
                look.set_words(text).unwrap();
                assert_eq!(look.words(), *text);
            }
            assert_eq!(look, usual);
            for text in [
                "",
                "5cm",
                "0cm wide",
                "1cm wide, 2cm wide",
                "3cm high, 3cm high",
                "flat",
            ] {
                let before = look.clone();
                let result = look.set_words(text);
                assert!(result.is_err() || text.is_empty(), "{text}");
                look = before;
            }
        }
        let mut upload = EmbeddedLook::new(EmbeddedKind::Upload);
        assert_eq!(upload.words(), USUAL_SIZE);
        upload.set_words(USUAL_SIZE).unwrap();
        assert!(upload.set_words("3cm wide").is_err());
        let mut scheduler = EmbeddedLook::new(EmbeddedKind::Scheduler);
        assert!(scheduler.set_words("3cm wide").is_err());
    }

    #[test]
    fn icons_lead_to_what_their_ids_tell() {
        let mut icon = EmbeddedLook::new(EmbeddedKind::LinkIcon);
        assert_eq!(icon.words(), OTHER_LINK);
        icon.set_link_ids(&IDS);
        set(&mut icon, "anchor", "here").unwrap();
        let text =
            format!("document \"{DOCUMENT}\" in view \"{VIEW}\" in database 00000001:00000002");
        assert_eq!(icon.words(), text);
        assert_eq!(icon.body, [&IDS[..], b"\0\0here\0"].concat());

        // With a number, the IDs are in a list.
        let list = [&[2, 0][..], &[0; LINK_IDS], &IDS].concat();
        let body = icon_with_ids(b"\x01\0note\0\0\0", &list);
        assert_eq!(body, [&IDS[..], b"note\0\0\0"].concat());
        for (number, list) in [(2, &list[..]), (1, &list[..60]), (0, &[])] {
            let body = icon_with_ids(&[number, 0, b'a', 0, 0, 0], list);
            assert_eq!(body, [&[0; LINK_IDS][..], b"a\0\0\0"].concat());
        }
        assert_eq!(icon_with_ids(&[], &[]), [0; LINK_IDS]);
    }

    #[test]
    fn short_records_are_no_problem() {
        for kind in EmbeddedKind::ALL {
            for len in 0..70 {
                let data = vec![0xFF; len];
                let mut look = EmbeddedLook::empty(kind);
                for signature in EmbeddedLook::new(kind).parts().map(|p| p.0) {
                    if let Some(part) = look.part_mut(signature) {
                        part.clone_from(&data);
                    }
                }
                look.words();
                look.is_complete();
                lines(&look);
            }
        }
    }
}

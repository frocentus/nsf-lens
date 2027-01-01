//! Properties of forms and pages that have items of their own: the image in the
//! background, what a document launches, the frame it opens in, and what is printed
//! above and below each page.

use crate::pictures::{ImageKind, ImageLook};
use crate::text_styles::FontStyle;
use crate::view_options::one_of;
use crate::{color_by_number, decode_lmbcs, encode_lmbcs, walk_cd, ViewOptions};

const UNKNOWN: &str = ViewOptions::UNKNOWN;
pub(crate) const NONE: &str = "none";

/// A text between quotes, if it fits in one line.
pub(crate) fn quoted(text: &str) -> String {
    match text.contains(char::is_control) {
        true => UNKNOWN.to_owned(),
        false => format!("\"{text}\""),
    }
}

pub(crate) fn unquoted(value: &str) -> Option<&str> {
    let text = value.strip_prefix('"')?.strip_suffix('"')?;
    (!text.is_empty() && !text.contains(char::is_control)).then_some(text)
}

// The records of an image in the background.
const BEGIN: [u8; 6] = [0xDD, 6, 1, 0, 0x99, 0];
const END: [u8; 6] = [0xDE, 6, 1, 0, 0x99, 0];
const GRAPHIC: [u8; 6] = [0x99, 0, 0x1C, 0, 0, 0];
const HEADER: [u8; 6] = [0x7D, 0, 0x1C, 0, 0, 0];
const HEADER_SIZE: usize = 22;
const RESOURCE: u16 = 0xFFF6;
pub(crate) const COMPUTED: &str = "by a formula";
const EMBEDDED: &str = "embedded";

/// What the text says about the item with the image, which is not empty.
pub(crate) fn image_text(item: &[u8]) -> String {
    let records = walk_cd(item).records;
    let resource = records.iter().find(|r| r.signature == RESOURCE);
    let look = ImageLook {
        resource: resource.map_or(Vec::new(), |r| r.body.to_vec()),
        ..ImageLook::default()
    };
    match look.kind() {
        ImageKind::Resource => quoted(&look.resource()),
        ImageKind::Computed => COMPUTED.to_owned(),
        ImageKind::Embedded => EMBEDDED.to_owned(),
    }
}

/// The item with the image that has this name, or an empty one.
pub(crate) fn image_item(value: &str) -> Result<Vec<u8>, String> {
    if value == NONE {
        return Ok(Vec::new());
    }
    let name = unquoted(value).ok_or(
        "this is 'none', or the name of an image resource between quotes, as in \"logo.gif\"; \
         other images can only be chosen in Designer",
    )?;
    Ok(item_with(&ImageLook::new(name)?))
}

/// The same with a compiled formula that has the name as its result.
pub(crate) fn computed_image_item(formula: &[u8]) -> Result<Vec<u8>, String> {
    let mut look = ImageLook::new("")?;
    look.set_formula(formula)?;
    Ok(item_with(&look))
}

fn item_with(look: &ImageLook) -> Vec<u8> {
    let mut out = [&BEGIN[..], &GRAPHIC, &look.graphic, &HEADER].concat();
    out.extend([0; HEADER_SIZE]);
    out.extend(RESOURCE.to_le_bytes());
    out.extend(((look.resource.len() + 4) as u16).to_le_bytes());
    out.extend(&look.resource);
    if out.len() % 2 != 0 {
        out.push(0);
    }
    out.extend(END);
    out
}

/// What is launched, with the type, when it is hidden and launched, the flags for OLE
/// and the field that gets an object, as Designer sets them.
const LAUNCHES: [(&str, [u32; 5]); 4] = [
    ("first attachment", [8, 4, 4, 0, 2]),
    ("first document link", [4, 4, 4, 0, 2]),
    ("first OLE object", [2, 0x27, 7, 2, 2]),
    ("URL", [0x10, 4, 4, 0, 2]),
];
const NEW_OBJECT: (&str, u32) = ("new OLE object", 1);
const LAUNCH_RECORD: [u8; 4] = [0xBF, 0xFF, 50, 0];
const LAUNCH_SIZE: usize = 50;
pub(crate) const NOTHING: &str = "nothing";

/// What the text says about the item `$AutoLaunch`.
pub(crate) fn launch_text(item: &[u8]) -> String {
    let Some(kind) = item.get(4..8).filter(|_| item.len() >= LAUNCH_SIZE) else {
        return UNKNOWN.to_owned();
    };
    let kind = u32::from_le_bytes([kind[0], kind[1], kind[2], kind[3]]);
    let known = LAUNCHES.iter().map(|l| (l.0, l.1[0]));
    let mut known = known.chain([NEW_OBJECT, (NOTHING, 0)]);
    known
        .find(|l| l.1 == kind)
        .map_or(UNKNOWN, |l| l.0)
        .to_owned()
}

/// The item for this value, and when it launches: bits for new documents, editing and
/// reading, which are also in `$Info`.
pub(crate) fn launch_item(value: &str) -> Result<(Vec<u8>, u8), String> {
    if value == NOTHING {
        return Ok((Vec::new(), 0));
    }
    let found = LAUNCHES.iter().find(|l| l.0 == value);
    let (_, words) =
        found.ok_or_else(|| one_of([NOTHING].into_iter().chain(LAUNCHES.iter().map(|l| l.0))))?;
    let mut out = LAUNCH_RECORD.to_vec();
    out.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    out.resize(LAUNCH_SIZE, 0);
    Ok((out, words[2] as u8))
}

const IN: &str = "\" in \"";

/// The frame that shows a form or page. The item has the frameset and the frame.
pub(crate) fn frame_text(item: &[String]) -> String {
    match item {
        [set, frame] if !set.is_empty() && !frame.is_empty() => {
            let text = quoted(&format!("{frame}{IN}{set}"));
            match frame_item(&text) {
                Ok(found) if found == item => text,
                _ => UNKNOWN.to_owned(),
            }
        }
        _ => UNKNOWN.to_owned(),
    }
}

pub(crate) fn frame_item(value: &str) -> Result<Vec<String>, String> {
    if value == NONE {
        return Ok(Vec::new());
    }
    let parts = unquoted(value).and_then(|v| v.split_once(IN));
    let parts = parts.filter(|(frame, set)| !frame.is_empty() && !set.is_empty());
    let (frame, set) = parts
        .ok_or("this is 'none', or a frame and its frameset, as in \"Content\" in \"Main\"")?;
    if frame.len() + set.len() > 1000 {
        return Err("these names are too long".into());
    }
    Ok(vec![set.to_owned(), frame.to_owned()])
}

// The text that is printed above or below each page: a record with the name of the
// typeface, a font as in texts, and the length of the text that follows.
const PRINT_RECORD: [u8; 2] = [0x8E, 0xFF];
const FACE: usize = 5;
const FONT: usize = 37;
const TEXT_SIZE: usize = 41;
const TEXT: usize = 43;
const MOST_TEXT: usize = 255;
const MOST_FACE: usize = 31;
const FACES: [(&str, &str); 5] = [
    ("serif", "Default Serif"),
    ("sans-serif", "Default Sans Serif"),
    ("multilingual", "Default MultiLingual"),
    ("user-interface", "Default User Interface"),
    ("monospace", "Default Monospace"),
];
pub(crate) const PRINT_FONT: &str = "sans-serif 9";

pub(crate) fn print_text(item: &[u8]) -> String {
    let text = || {
        let size = item
            .get(TEXT_SIZE..TEXT)
            .filter(|_| item.starts_with(&PRINT_RECORD))?;
        let size = usize::from(u16::from_le_bytes([size[0], size[1]]));
        item.get(TEXT..TEXT + size)
    };
    text().map_or_else(|| UNKNOWN.to_owned(), |t| quoted(&decode_lmbcs(t)))
}

/// The item with this text. It keeps the font of the one before, if there was one.
pub(crate) fn print_item(value: &str, before: &[u8]) -> Result<Vec<u8>, String> {
    if value == NONE {
        return Ok(Vec::new());
    }
    let text =
        unquoted(value).ok_or("this is 'none', or a text between quotes, as in \"Page &P\"")?;
    let text = encode_lmbcs(text);
    if text.len() > MOST_TEXT {
        return Err(format!("the text is longer than {MOST_TEXT} bytes"));
    }
    let mut out = match before.get(..TEXT) {
        Some(head) => head.to_vec(),
        None => {
            let mut head = PRINT_RECORD.to_vec();
            head.resize(TEXT, 0);
            let font = FontStyle::parse(PRINT_FONT)?;
            print_font(&font, &mut head)?;
            head
        }
    };
    out[TEXT_SIZE..TEXT].copy_from_slice(&(text.len() as u16).to_le_bytes());
    out.extend(text);
    if out.len() % 2 != 0 {
        out.push(0);
    }
    let size = out.len() as u16;
    out[2..4].copy_from_slice(&size.to_le_bytes());
    Ok(out)
}

pub(crate) fn print_font_text(item: &[u8]) -> Option<String> {
    let name = item.get(FACE..FONT)?;
    let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
    let name = decode_lmbcs(&name[..end]);
    let known = FACES.iter().find(|f| f.1 == name);
    let [_, attributes, color, size] = *item.get(FONT..TEXT_SIZE)? else {
        return None;
    };
    let font = FontStyle {
        face: known.map_or(name, |f| f.0.to_owned()),
        size,
        attributes: attributes & FontStyle::visible(attributes),
        color: color_by_number(color.into()),
    };
    Some(font.to_string())
}

/// Puts a font into the item.
pub(crate) fn print_font(font: &FontStyle, item: &mut [u8]) -> Result<(), String> {
    let known = FACES.iter().find(|f| f.0 == font.face);
    let face = encode_lmbcs(known.map_or(&font.face, |f| f.1));
    if face.len() > MOST_FACE {
        return Err(format!(
            "'{}' is too long for the name of a font",
            font.face
        ));
    }
    let color = font.number_in_view().map_err(|_| {
        "this text can only have one of the 240 colors of Notes, such as dark blue".to_owned()
    })?;
    let place = &mut item[FACE..FONT];
    let is_same = place.starts_with(&face) && place[face.len()] == 0;
    if !is_same {
        place.fill(0);
        place[..face.len()].copy_from_slice(&face);
        // Notes only gives a number to this one and takes all others by their name.
        item[FONT] = u8::from(font.face == FACES[1].0);
    }
    item[FONT + 1..TEXT_SIZE].copy_from_slice(&[font.attributes, color, font.size]);
    Ok(())
}

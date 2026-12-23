//! Rich text as Notes stores it: a sequence of text records with a font each
//! and paragraph marks between them, spread over items of at most 32 KB.

use nsf_core::Result;

use crate::edit::{encode_text, refuse};

const TEXT: [u8; 2] = [0x85, 0xFF];
pub(crate) const PARAGRAPH: [u8; 2] = [0x81, 0x02];
const HOTSPOT: [u8; 2] = [0xA9, 0xFF];
const HOTSPOT_END: [u8; 2] = [0xAA, 0x02];
/// `HOTSPOTREC_TYPE_FILE` of the C API.
const HOTSPOT_FILE: u16 = 4;
/// Begin of a run, no border.
const HOTSPOT_FLAGS: u32 = 0x0009;
const GRAPHIC: [u8; 2] = [0x99, 0x00];
const IMAGE_HEADER: [u8; 2] = [0x7D, 0x00];
const IMAGE_SEGMENT: [u8; 2] = [0x7C, 0x00];
const IMAGE_GIF: u16 = 1;
/// The icon in links to files, drawn for this project.
const ICON: &[u8] = include_bytes!("../templates/attachment.gif");
const ICON_SIDE: u16 = 32;
/// UTF-16 units in one text record. Notes limits a record to 16,128 bytes, and
/// no unit takes more than three.
const RECORD_UNITS: usize = 5000;
/// Longest value of an item; Notes itself was seen to go up to 30,300 bytes.
pub(crate) const ITEM: usize = 30_000;
/// Items are numbered with one byte.
pub(crate) const MAX_ITEMS: usize = 255;

/// The look of a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// Font size in points, from 1 to 250.
    pub size: u8,
}

impl Default for TextStyle {
    /// The default of Notes: 10 points without attributes.
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            size: 10,
        }
    }
}

/// Text in one style. `\n` starts a new paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRun<'a> {
    pub text: &'a str,
    pub style: TextStyle,
}

impl<'a> From<&'a str> for TextRun<'a> {
    fn from(text: &'a str) -> Self {
        let style = TextStyle::default();
        Self { text, style }
    }
}

/// The values of the items of a rich text field.
pub(crate) fn encode_rich_text(field: &str, runs: &[TextRun<'_>]) -> Result<Vec<Vec<u8>>> {
    let mut items = vec![Vec::new()];
    let mut push = |record: &[u8]| {
        let last = items.len() - 1;
        if items[last].len() + record.len() + 1 > ITEM {
            items.push(Vec::new());
        }
        let item = items.last_mut().expect("there is an item");
        item.extend_from_slice(record);
        item.resize(item.len().next_multiple_of(2), 0);
    };
    for run in runs {
        let TextStyle { size, .. } = run.style;
        if !(1..=250).contains(&size) {
            return Err(refuse(field, format!("font size {size} is not supported")));
        }
        let attributes = u8::from(run.style.bold)
            | u8::from(run.style.italic) << 1
            | u8::from(run.style.underline) << 2
            | u8::from(run.style.strikethrough) << 3;
        let text = run.text.replace("\r\n", "\n");
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                push(&PARAGRAPH);
            }
            for piece in pieces(line) {
                let text = encode_text(field, piece)?;
                let len = (8 + text.len()) as u16;
                let font = [1, attributes, 0, size]; // Helvetica, black
                push(&[&TEXT[..], &len.to_le_bytes(), &font, &text].concat());
            }
        }
    }
    if items.len() > MAX_ITEMS {
        return Err(refuse(field, "rich text is too long (about 7 MB)"));
    }
    Ok(items)
}

/// A link that leads to an attached file: an icon and the name of the file.
/// `name` is the stored form of the name.
///
/// The Notes client takes a link without a graphic for damaged: it reports a
/// corrupted attachment and adds an icon of its own.
pub(crate) fn file_reference(name: &[u8]) -> Vec<u8> {
    // The name in the item, and the one to show.
    let names = [name, &[0], name, &[0]].concat();
    let mut hotspot = [&HOTSPOT[..], &((12 + names.len()) as u16).to_le_bytes()].concat();
    hotspot.extend(HOTSPOT_FILE.to_le_bytes());
    hotspot.extend(HOTSPOT_FLAGS.to_le_bytes());
    hotspot.extend((names.len() as u16).to_le_bytes());
    hotspot.extend(names);
    let mut text = [&TEXT[..], &((8 + name.len()) as u16).to_le_bytes()].concat();
    text.extend([1, 0, 0, TextStyle::default().size]);
    text.extend(name);
    let mut out = Vec::new();
    for record in [&hotspot[..], &icon(), &text, &HOTSPOT_END] {
        out.extend_from_slice(record);
        out.resize(out.len().next_multiple_of(2), 0);
    }
    out
}

/// The records of the icon, in the form in which Notes stores GIF pictures.
fn icon() -> Vec<u8> {
    let size = ICON.len() as u16;
    let mut out = [&GRAPHIC[..], &28u32.to_le_bytes(), &[0; 18], &[1, 0, 0, 0]].concat();
    out.extend(IMAGE_HEADER);
    out.extend(28u32.to_le_bytes());
    for value in [IMAGE_GIF, ICON_SIDE, ICON_SIDE] {
        out.extend(value.to_le_bytes());
    }
    out.extend(u32::from(size).to_le_bytes());
    out.extend(1u32.to_le_bytes()); // segments
    out.extend([0; 8]);
    out.extend(IMAGE_SEGMENT);
    out.extend((10 + u32::from(size)).to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(size.next_multiple_of(2).to_le_bytes());
    out.extend(ICON);
    out
}

/// Parts of a line that each fit into one record.
fn pieces(line: &str) -> Vec<&str> {
    let (mut out, mut start, mut units) = (Vec::new(), 0, 0);
    for (at, c) in line.char_indices() {
        units += c.len_utf16();
        if units > RECORD_UNITS {
            out.push(&line[start..at]);
            (start, units) = (at, c.len_utf16());
        }
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_core::parse_rich_text;

    #[test]
    fn records_are_the_ones_notes_writes() {
        let style = |bold, size| TextStyle {
            bold,
            size,
            ..Default::default()
        };
        let runs = [
            TextRun::from("zwei\tdrei\nf\n\ng"),
            TextRun {
                text: "Bold",
                style: style(true, 10),
            },
            TextRun {
                text: "size18",
                style: style(false, 18),
            },
        ];
        let expected = [
            &[0x85, 0xFF, 17, 0, 1, 0, 0, 10][..],
            b"zwei\tdrei\0",
            &[0x81, 2, 0x85, 0xFF, 9, 0, 1, 0, 0, 10, b'f', 0],
            &[0x81, 2, 0x81, 2, 0x85, 0xFF, 9, 0, 1, 0, 0, 10, b'g', 0],
            &[0x85, 0xFF, 12, 0, 1, 1, 0, 10],
            b"Bold",
            &[0x85, 0xFF, 14, 0, 1, 0, 0, 18],
            b"size18",
        ];
        let items = encode_rich_text("Body", &runs).unwrap();
        assert_eq!(items, [expected.concat()]);
        // An empty field has one item without contents.
        assert_eq!(encode_rich_text("Body", &[]).unwrap(), [vec![]]);
        assert_eq!(
            encode_rich_text("Body", &["".into()]).unwrap(),
            [Vec::<u8>::new()]
        );
    }

    #[test]
    fn links_to_files_contain_a_graphic() {
        assert_eq!(ICON[..10], *b"GIF89a\x20\0\x20\0");
        assert_eq!(ICON.len() % 2, 0);
        for name in ["a.txt", "ab.txt"] {
            let link = file_reference(name.as_bytes());
            let walk = nsf_core::walk_cd(&link);
            let kinds: Vec<u8> = walk.records.iter().map(|r| r.bytes[0]).collect();
            assert_eq!(kinds, [0xA9, 0x99, 0x7D, 0x7C, 0x85, 0xAA]);
            let lengths: Vec<usize> = walk.records.iter().map(|r| r.bytes.len()).collect();
            assert_eq!(lengths[1..4], [28, 28, 10 + ICON.len()]);
            let read = parse_rich_text("Body", &[&link]);
            assert_eq!((read.unread_bytes, read.text.as_str()), (0, name));
        }
    }

    #[test]
    fn long_text_is_split_at_characters() {
        let line = "aß漢😀Ж€".repeat(9000);
        let text = format!("{line}\n{line}");
        let items = encode_rich_text("Body", &[text.as_str().into()]).unwrap();
        assert!(items.len() > 3);
        assert!(items.iter().all(|i| i.len() <= ITEM && i.len() % 2 == 0));
        for record in items.iter().flat_map(|i| nsf_core::walk_cd(i).records) {
            assert!(record.bytes.len() <= 16_128);
        }
        let values: Vec<&[u8]> = items.iter().map(Vec::as_slice).collect();
        let read = parse_rich_text("Body", &values);
        assert_eq!((read.unread_bytes, read.text), (0, text));
    }

    #[test]
    fn what_cannot_be_stored_is_refused() {
        assert!(encode_rich_text("Body", &["a\0b".into()]).is_err());
        let style = TextStyle {
            size: 0,
            ..Default::default()
        };
        assert!(encode_rich_text("Body", &[TextRun { text: "a", style }]).is_err());
        let long = "x".repeat(8_000_000);
        assert!(encode_rich_text("Body", &[long.as_str().into()]).is_err());
    }
}

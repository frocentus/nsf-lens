//! The actions of forms and views, and the bar with their buttons.

use std::collections::HashMap;
use std::fmt;

use crate::cd::walk_cd;
use crate::reader::u16_at;
use crate::text_styles::{color_number, color_text, font_faces, parse_color};
use crate::{color_by_number, decode_lmbcs, encode_lmbcs, FontStyle};

const BAR: u16 = 0xBD;
const MORE_ABOUT_BAR: u16 = 0xFF79;
const FONTS: u16 = 0xFF8B;
const BORDER: u16 = 0xFFFC;
const BAR_IMAGE: u16 = 0xFF71;
/// The image of an action, or the one behind all buttons.
const IMAGE: u16 = 0xFFF6;
const ACTION: u16 = 0xFFBE;
const MORE_ABOUT_ACTION: u16 = 0xFF5E;
const TARGET_FRAME: u16 = 0xFFF2;
/// Which languages an action has.
const PROPERTY: u16 = 0xFF5F;
/// Begins and ends a block of records that Notes 6 and later ignore.
const IGNORE: u16 = 0x59;
const IGNORED_BY: usize = 0;
const IGNORE_FLAGS: usize = 2;

/// A record as it is stored, with the byte that fills it up.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    signature: u16,
    /// The size of what is in front of the body.
    head: usize,
    bytes: Vec<u8>,
}

impl Record {
    fn new(signature: u16, body: &[u8]) -> Self {
        let mut bytes = signature.to_le_bytes().to_vec();
        let head = match signature & 0xFF00 {
            0xFF00 => {
                bytes.extend((body.len() as u16 + 4).to_le_bytes());
                4
            }
            _ => {
                bytes[1] = body.len() as u8 + 2;
                2
            }
        };
        bytes.extend(body);
        bytes.resize(bytes.len().next_multiple_of(2), 0);
        Self {
            signature,
            head,
            bytes,
        }
    }

    fn body(&self) -> &[u8] {
        let size = match self.head {
            4 => usize::from(u16_at(&self.bytes, 2)),
            _ => self.bytes.len(),
        };
        self.bytes.get(self.head..size).unwrap_or_default()
    }

    fn byte(&self, at: usize) -> u8 {
        self.body().get(at).copied().unwrap_or(0)
    }

    fn word(&self, at: usize) -> u16 {
        u16::from(self.byte(at)) | u16::from(self.byte(at + 1)) << 8
    }

    fn put(&mut self, at: usize, value: &[u8]) {
        if let Some(place) = self
            .bytes
            .get_mut(self.head + at..self.head + at + value.len())
        {
            place.copy_from_slice(value);
        }
    }

    /// Set the bits of a mask in a byte.
    fn put_bits(&mut self, at: usize, mask: u8, bits: u8) {
        self.put(at, &[self.byte(at) & !mask | bits]);
    }

    fn color(&self, at: usize) -> Option<[u8; 3]> {
        Some([self.byte(at + 2), self.byte(at + 3), self.byte(at + 4)])
    }

    fn put_color(&mut self, at: usize, kind: u8, rgb: [u8; 3]) {
        self.put(at, &[kind, 0, rgb[0], rgb[1], rgb[2], 0]);
    }
}

/// What a resource is called: an image in the database.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Image {
    Name(String),
    Formula,
    Unknown,
}

const IMAGE_NAME: usize = 30;

fn image(record: &Record) -> Image {
    let size = usize::from(record.word(8));
    let name = record.body().get(IMAGE_NAME..IMAGE_NAME + size);
    match (record.word(0), record.word(4), name) {
        (1, ..) => Image::Formula,
        (0, 3, Some(name)) => Image::Name(decode_lmbcs(name)),
        _ => Image::Unknown,
    }
}

fn image_record(signature: u16, name: &str) -> Record {
    let name = encode_lmbcs(name);
    let mut body = vec![0; IMAGE_NAME];
    (body[4], body[6], body[8]) = (3, 0x13, name.len() as u8);
    body.extend(name);
    Record::new(signature, &body)
}

/// An image whose name a compiled formula gives. An empty one stands for a formula that is
/// still to come.
fn computed_image_record(signature: u16, formula: &[u8]) -> Result<Record, String> {
    if formula.len() > MAX_RECORD - IMAGE_NAME {
        return Err("the formula for the image is too long".into());
    }
    let mut body = vec![0; IMAGE_NAME];
    (body[0], body[4], body[6]) = (1, 3, 0x13);
    body[8..10].copy_from_slice(&(formula.len() as u16).to_le_bytes());
    body.extend(formula);
    Ok(Record::new(signature, &body))
}

/// Whether the formula for this image is still to come.
fn needs_formula(record: &Record) -> bool {
    image(record) == Image::Formula && record.word(8) == 0
}

const BY_FORMULA: &str = "image by a formula";
/// The same for the bar and its buttons.
const COMPUTED: &str = "by a formula";

impl fmt::Display for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(name) => write!(f, "image \"{}\"", printable(name)),
            Self::Formula => f.write_str(BY_FORMULA),
            Self::Unknown => f.write_str("unknown image"),
        }
    }
}

fn printable(text: &str) -> String {
    text.replace(['\r', '\n', '\t', '\0'], " ")
}

/// Splits at commas that are not in quotation marks.
fn split(text: &str) -> Vec<&str> {
    let mut quoted = false;
    let is_end = |c: char| {
        quoted ^= c == '"';
        c == ',' && !quoted
    };
    text.split(is_end).map(str::trim).collect()
}

/// The text in quotation marks behind a word.
fn quoted<'a>(part: &'a str, word: &str) -> Option<&'a str> {
    let text = part.strip_prefix(word)?.trim();
    let text = text.strip_prefix('"')?.strip_suffix('"')?;
    (!text.is_empty() && !text.contains(['"', '\u{FFFD}'])).then_some(text)
}

/// The names of images and frames have to fit in their records.
fn short(name: &str) -> Result<String, String> {
    match encode_lmbcs(name).len() {
        1..=200 => Ok(name.to_owned()),
        _ => Err(format!("'{name}' is too long for a name")),
    }
}

/// The actions of an element in their order, with the properties of their bar.
///
/// The records stay as they are stored, except for what is changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionBar {
    bar: Vec<Record>,
    /// Actions of old versions between two marks. Notes 6 and later ignore them.
    ignored: Vec<Record>,
    pub actions: Vec<Action>,
}

/// One action with all of its records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    records: Vec<Record>,
}

/// What an action does when it is clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionClick {
    /// A compiled formula.
    Formula(Vec<u8>),
    /// The source as it is stored.
    LotusScript(Vec<u8>),
    /// The records of its events, and behind them those with their languages.
    JavaScript(Vec<u8>),
    /// As [`crate::with_simple_actions`] makes them.
    SimpleActions(Vec<u8>),
    /// A command of Notes, such as `edit`.
    Command,
}

const KIND: usize = 2;
const ICON: usize = 4;
const FLAGS: usize = 6;
const TITLE_SIZE: usize = 10;
const HIDE_SIZE: usize = 12;
const SHARED: usize = 14;
const TITLE: usize = 18;
const KIND_FORMULA: u16 = 1;
const KIND_SCRIPT: u16 = 2;
const KIND_SIMPLE: u16 = 3;
/// The commands of Notes since version 8, and the older ones.
const KIND_NEW_COMMAND: u16 = 4;
const KIND_COMMAND: u16 = 5;
/// Records with JavaScript follow.
const KIND_JAVASCRIPT: u16 = 7;
const NEW_COMMAND: u32 = 0x4000_0000;
/// In the bar and in the menu, and hidden nowhere.
const PLAIN_FLAGS: u32 = 0x019F;
const IS_SHARED: u32 = 0x0001_0000;
const HAS_IMAGE: u32 = 0x0010_0000;
const HAS_FRAME: u32 = 0x0040_0000;
/// The hide formula does not count.
const HIDE_IS_OFF: u32 = 0x80;
const SWITCHED_OFF: &str = "hide formula switched off";

/// Words with their bit, and whether it is set with the word or without it.
const WORDS: [(&str, u32, bool); 14] = [
    ("not in the bar", 0x02, false),
    ("not in the menu", 0x01, false),
    ("in the right-click menu", 0x1000_0000, true),
    ("only the icon", 0x0080_0000, true),
    ("icon at the right", 0x0008_0000, true),
    ("right aligned", 0x0100_0000, true),
    ("split button", 0x2000_0000, true),
    ("hidden when reading", 0x08, false),
    ("hidden when editing", 0x10, false),
    ("hidden in the preview", 0x04, false),
    ("hidden when editing in the preview", 0x0100, false),
    ("hidden in Notes", 0x2000, true),
    ("hidden on the web", 0x4000, true),
    ("hidden on mobile devices", 0x0400_0000, true),
];
const DISPLAYS: [(&str, u16); 2] = [("checkbox", 1), ("separator", 2)];
/// Another number for the first one, in old elements.
const OLD_CATEGORIZE: u16 = 0x0A06;
/// The commands of Notes, their numbers, and whether they are of the older kind.
const COMMANDS: [(&str, u16, bool); 19] = [
    ("categorize", 0x7C4E, true),
    ("edit", 0x0A02, true),
    ("send", 0x0A03, true),
    ("forward", 0x0A04, true),
    ("move to a folder", 0x7C3D, true),
    ("remove from a folder", 0x7C3E, true),
    ("open", 0x7D0E, false),
    ("open in a new window", 0x7C7E, false),
    ("print", 0x7C8E, false),
    ("delete", 0x7C9E, false),
    ("cut", 0x7CBE, false),
    ("copy", 0x7CCE, false),
    ("copy as a link", 0x7CDE, false),
    ("copy as a table", 0x7CEE, false),
    ("paste", 0x7CFE, false),
    ("mark as read", 0x7C5E, false),
    ("mark as unread", 0x7C6E, false),
    ("show properties", 0x7CAE, false),
    ("add a bookmark", 0x7D1E, false),
];

// The record with more about an action: how it is shown, and the sizes of its
// texts and formulas.
const MORE_SIZE: usize = 24;
const DISPLAY: usize = 4;
const ATTRIBUTES: usize = 4;
/// The place of each size from 6 on; the last two are texts.
const EVENTS: [&str; 3] = ["value", "label", "parent label"];

/// The properties of an action that the text shows in parentheses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Look {
    command: Option<u16>,
    shared: Option<u16>,
    icon: u16,
    image: Option<Image>,
    /// The words that are set.
    words: u32,
    display: u16,
    frame: Option<String>,
    attributes: String,
    is_off: bool,
}

impl Look {
    fn has(&self, bit: usize) -> bool {
        self.words & 1 << bit != 0
    }

    fn parts(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(command) = self.command {
            let known = COMMANDS.iter().find(|c| c.1 == command);
            out.push(match known {
                Some((name, ..)) => (*name).to_owned(),
                None => format!("command {command}"),
            });
        }
        if let Some(number) = self.shared {
            out.push(format!("shared action {number}"));
        }
        if self.icon != 0 {
            out.push(format!("icon {}", self.icon));
        }
        out.extend(self.image.iter().map(Image::to_string));
        let words = WORDS.iter().enumerate().filter(|w| self.has(w.0));
        out.extend(words.map(|(_, w)| w.0.to_owned()));
        let display = DISPLAYS.iter().find(|d| d.1 == self.display);
        out.extend(display.map(|d| d.0.to_owned()));
        if let Some(frame) = &self.frame {
            out.push(format!("opens in \"{}\"", printable(frame)));
        }
        if !self.attributes.is_empty() {
            out.push(format!("attributes \"{}\"", printable(&self.attributes)));
        }
        if self.is_off {
            out.push(SWITCHED_OFF.into());
        }
        out
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self::default();
        if text.trim().is_empty() {
            return Ok(out);
        }
        for part in split(text) {
            let number = |word: &str| part.strip_prefix(word)?.parse::<u16>().ok();
            let is_new = if let Some(bit) = WORDS.iter().position(|w| w.0 == part) {
                let is_new = !out.has(bit);
                out.words |= 1 << bit;
                is_new
            } else if let Some(command) = COMMANDS.iter().find(|c| c.0 == part) {
                out.command.replace(command.1).is_none()
            } else if let Some(command) = number("command ") {
                out.command.replace(command).is_none()
            } else if let Some(display) = DISPLAYS.iter().find(|d| d.0 == part) {
                std::mem::replace(&mut out.display, display.1) == 0
            } else if let Some(icon) = number("icon ").filter(|n| *n > 0) {
                std::mem::replace(&mut out.icon, icon) == 0
            } else if let Some(shared) = number("shared action ") {
                out.shared.replace(shared).is_none()
            } else if let Some(name) = quoted(part, "image ") {
                out.image.replace(Image::Name(short(name)?)).is_none()
            } else if part == BY_FORMULA {
                out.image.replace(Image::Formula).is_none()
            } else if part == "unknown image" {
                out.image.replace(Image::Unknown).is_none()
            } else if let Some(name) = quoted(part, "opens in ") {
                out.frame.replace(short(name)?).is_none()
            } else if let Some(text) = quoted(part, "attributes ") {
                std::mem::replace(&mut out.attributes, short(text)?).is_empty()
            } else if part == SWITCHED_OFF {
                !std::mem::replace(&mut out.is_off, true)
            } else {
                return Err(format!(
                    "'{part}' is no property of an action; possible are {} and others",
                    Action::words()
                        .take(4)
                        .map(|w| format!("'{w}'"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        Ok(out)
    }
}

impl Action {
    /// All words without a value that an action can have.
    pub fn words() -> impl Iterator<Item = &'static str> {
        let words = WORDS.iter().map(|w| w.0);
        words.chain(DISPLAYS.iter().map(|d| d.0))
    }

    /// The names of the commands of Notes.
    pub fn commands() -> impl Iterator<Item = &'static str> {
        COMMANDS.iter().map(|c| c.0)
    }

    /// A new action. `properties` are those in the parentheses of its line.
    pub fn new(title: &str, properties: &str, click: ActionClick) -> Result<Self, String> {
        let look = Look::parse(properties)?;
        if look.shared.is_some() {
            return Err("a shared action has no code of its own".into());
        }
        let command = look
            .command
            .and_then(|n| COMMANDS.iter().find(|c| c.1 == n));
        let (kind, flags, data) = match (&click, command) {
            (ActionClick::Formula(data), None) => (KIND_FORMULA, 0, &data[..]),
            (ActionClick::LotusScript(data), None) => (KIND_SCRIPT, 0, &data[..]),
            (ActionClick::SimpleActions(data), None) => (KIND_SIMPLE, 0, &data[..]),
            (ActionClick::JavaScript(_), None) => (KIND_JAVASCRIPT, 0, &[][..]),
            (ActionClick::Command, Some((.., true))) => (KIND_COMMAND, 0, &[0; 4][..]),
            (ActionClick::Command, Some(_)) => (KIND_NEW_COMMAND, NEW_COMMAND, &[0; 4][..]),
            (ActionClick::Command, None) => {
                return Err("this command of Notes is not known".into());
            }
            _ => return Err("a command of Notes has no code of its own".into()),
        };
        let mut body = vec![0; TITLE];
        body[KIND] = kind as u8;
        body[FLAGS..FLAGS + 4].copy_from_slice(&(PLAIN_FLAGS | flags).to_le_bytes());
        body.extend(data);
        if let Some((_, number, _)) = command {
            // In front of it is the number of the action.
            body[TITLE + 2..TITLE + 4].copy_from_slice(&number.to_le_bytes());
        }
        if body.len() > MAX_RECORD {
            return Err("the code is too long for an action".into());
        }
        let mut records = vec![Record::new(ACTION, &body)];
        let number = match kind {
            KIND_SCRIPT => 2,
            KIND_SIMPLE => 1,
            _ => 0,
        };
        if number > 0 {
            let property = [1, 0, 0xD5, 0, number, 0, 0, 0, 0, 0, 0, 0];
            records.push(Record::new(PROPERTY, &property));
        }
        if let ActionClick::JavaScript(events) = &click {
            let walk = walk_cd(events);
            if events.is_empty() || walk.unread > 0 {
                return Err("the events of an action are not readable".into());
            }
            records.extend(
                walk.records
                    .iter()
                    .map(|r| Record::new(r.signature, r.body)),
            );
        }
        let mut out = Self { records };
        out.set_title(title)?;
        out.apply(&look)?;
        Ok(out)
    }

    fn first(&self) -> &Record {
        &self.records[0]
    }

    fn find(&self, signature: u16) -> Option<&Record> {
        self.records.iter().find(|r| r.signature == signature)
    }

    fn flags(&self) -> u32 {
        u32::from(self.first().word(FLAGS)) | u32::from(self.first().word(FLAGS + 2)) << 16
    }

    fn put_flag(&mut self, flag: u32, on: bool) {
        let flags = self.flags() & !flag | if on { flag } else { 0 };
        self.records[0].put(FLAGS, &flags.to_le_bytes());
    }

    pub fn title(&self) -> String {
        let size = usize::from(self.first().word(TITLE_SIZE));
        let title = self.first().body().get(TITLE..TITLE + size);
        decode_lmbcs(title.unwrap_or_default())
    }

    /// The code or command, without the title and the hide formula.
    fn code(&self) -> &[u8] {
        let body = self.first().body();
        let start = TITLE + usize::from(self.first().word(TITLE_SIZE)).next_multiple_of(2);
        let end = body.len().saturating_sub(self.hide_size());
        body.get(start..end).unwrap_or_default()
    }

    fn hide_size(&self) -> usize {
        self.first().word(HIDE_SIZE).into()
    }

    fn hide(&self) -> &[u8] {
        let body = self.first().body();
        &body[body.len().saturating_sub(self.hide_size())..]
    }

    /// Put the first record together anew.
    fn rebuild(&mut self, title: &[u8], hide: &[u8]) -> Result<(), String> {
        let mut body = self.first().body()[..TITLE].to_vec();
        body[TITLE_SIZE..TITLE_SIZE + 2].copy_from_slice(&(title.len() as u16).to_le_bytes());
        body[HIDE_SIZE..HIDE_SIZE + 2].copy_from_slice(&(hide.len() as u16).to_le_bytes());
        body.extend(title);
        body.resize(body.len().next_multiple_of(2), 0);
        body.extend(self.code());
        body.extend(hide);
        if body.len() > MAX_RECORD {
            return Err("the formulas are too long for an action".into());
        }
        self.records[0] = Record::new(ACTION, &body);
        Ok(())
    }

    pub fn set_title(&mut self, title: &str) -> Result<(), String> {
        let bytes = encode_lmbcs(title);
        if title.trim().is_empty() || bytes.len() > 255 {
            return Err("the title of an action has 1 to 255 characters".into());
        }
        let hide = self.hide().to_vec();
        self.rebuild(&bytes, &hide)
    }

    /// The number that a shared action and its copies have.
    pub fn number(&self) -> Option<u16> {
        self.is_shared().then(|| self.first().word(SHARED))
    }

    /// Is it a copy of a shared action?
    pub fn is_shared(&self) -> bool {
        self.flags() & IS_SHARED != 0
    }

    /// The number of the shared action in the properties of a line.
    pub fn shared_number(properties: &str) -> Result<Option<u16>, String> {
        Ok(Look::parse(properties)?.shared)
    }

    /// The same, and the properties without this number.
    pub fn split_number(properties: &str) -> Result<(Option<u16>, String), String> {
        let mut look = Look::parse(properties)?;
        let number = look.shared.take();
        Ok((number, look.parts().join(", ")))
    }

    /// Make it a shared action with this number, by which its copies know it.
    pub fn share(&mut self, number: u16) {
        self.put_flag(IS_SHARED, true);
        self.records[0].put(SHARED, &number.to_le_bytes());
    }

    /// Do the properties of a line have a command of Notes?
    pub fn is_command(properties: &str) -> Result<bool, String> {
        Ok(Look::parse(properties)?.command.is_some())
    }

    /// Is it a line in a menu? It does nothing, so it needs no code.
    pub fn is_separator(properties: &str) -> Result<bool, String> {
        Ok(Look::parse(properties)?.display == DISPLAYS[1].1)
    }

    /// Can it be the action of a line with these properties? The command and the
    /// number of a shared action do not change.
    pub fn is_like(&self, properties: &str) -> bool {
        let old = self.look();
        Look::parse(properties)
            .is_ok_and(|new| new.command == old.command && new.shared == old.shared)
    }

    /// Has it LotusScript, which Notes compiles?
    pub fn has_script(&self) -> bool {
        self.first().word(KIND) == KIND_SCRIPT
    }

    fn look(&self) -> Look {
        let flags = self.flags();
        let words = WORDS.iter().enumerate();
        let words = words.filter(|(_, (_, bit, on))| (flags & bit != 0) == *on);
        let code = self.code();
        let is_command =
            [KIND_COMMAND, KIND_NEW_COMMAND].contains(&self.first().word(KIND)) && code.len() >= 4;
        let frame = self.find(TARGET_FRAME).and_then(|r| {
            let name = r.body().get(8..8 + usize::from(r.word(0)))?;
            (r.word(2) == 0 && !name.is_empty()).then(|| decode_lmbcs(name))
        });
        Look {
            command: is_command.then(|| match u16_at(code, 2) {
                OLD_CATEGORIZE => COMMANDS[0].1,
                command => command,
            }),
            shared: self.number(),
            // Behind an image is the number that the icon had before.
            icon: match self.find(IMAGE) {
                Some(_) => 0,
                None => self.first().word(ICON),
            },
            image: self.find(IMAGE).map(image),
            words: words.map(|(i, _)| 1 << i).sum(),
            display: self.find(MORE_ABOUT_ACTION).map_or(0, |r| r.word(DISPLAY)),
            frame,
            attributes: decode_lmbcs(&self.pieces()[ATTRIBUTES]),
            is_off: self.hide_size() > 0 && flags & HIDE_IS_OFF != 0,
        }
    }

    /// Its properties, as they are in the parentheses of its line.
    pub fn properties(&self) -> String {
        self.look().parts().join(", ")
    }

    /// Give it the properties of an edited line.
    pub fn set_properties(&mut self, properties: &str) -> Result<(), String> {
        let new = Look::parse(properties)?;
        self.apply(&new)
    }

    fn apply(&mut self, new: &Look) -> Result<(), String> {
        let old = self.look();
        if *new == old {
            return Ok(());
        }
        if new.command != old.command {
            return Err(
                "the command of an action cannot be changed; remove the action and add \
                        a new one"
                    .into(),
            );
        }
        if new.shared != old.shared {
            return Err("whether an action is a shared one can only be changed in Designer".into());
        }
        if new.is_off && self.hide_size() == 0 {
            return Err(format!(
                "'{SWITCHED_OFF}' needs a section with the formula 'hide when'"
            ));
        }
        if new.image.is_some() && new.icon != 0 {
            return Err("an action has either an icon or an image".into());
        }
        if new.icon != old.icon || new.image.is_none() {
            self.records[0].put(ICON, &new.icon.to_le_bytes());
        }
        for (i, (_, bit, on)) in WORDS.iter().enumerate() {
            if new.has(i) != old.has(i) {
                self.put_flag(*bit, new.has(i) == *on);
            }
        }
        if self.hide_size() > 0 {
            self.put_flag(HIDE_IS_OFF, new.is_off);
        }
        if new.image != old.image {
            let record = match &new.image {
                None => None,
                Some(Image::Name(name)) => Some(image_record(IMAGE, name)),
                Some(Image::Formula) => Some(computed_image_record(IMAGE, &[])?),
                Some(Image::Unknown) => return Err("this image is not known".into()),
            };
            self.put_flag(HAS_IMAGE, record.is_some());
            self.put_record(IMAGE, record);
        }
        if new.frame != old.frame {
            if old.frame.is_none() && self.find(TARGET_FRAME).is_some() {
                return Err("a formula chooses the frame of this action".into());
            }
            let record = new.frame.as_ref().map(|name| {
                let name = encode_lmbcs(name);
                let mut body = vec![name.len() as u8, 0, 0, 0, 0, 0, 0, 0];
                body.extend(name);
                Record::new(TARGET_FRAME, &body)
            });
            self.put_flag(HAS_FRAME, record.is_some());
            self.put_record(TARGET_FRAME, record);
        }
        if new.display != old.display || new.attributes != old.attributes {
            let mut pieces = self.pieces();
            pieces[ATTRIBUTES] = encode_lmbcs(&new.attributes);
            self.put_pieces(new.display, &pieces)?;
        }
        Ok(())
    }

    /// Replace, add or remove the record of a kind.
    fn put_record(&mut self, signature: u16, record: Option<Record>) {
        const ORDER: [u16; 4] = [ACTION, IMAGE, TARGET_FRAME, MORE_ABOUT_ACTION];
        let rank = |s: u16| ORDER.iter().position(|o| *o == s).unwrap_or(ORDER.len());
        self.records.retain(|r| r.signature != signature);
        if let Some(record) = record {
            let after = |r: &Record| rank(r.signature) > rank(signature);
            let at = self.records.iter().position(after);
            self.records
                .insert(at.unwrap_or(self.records.len()), record);
        }
    }

    /// The formulas of the events, a text and the attributes from the record with more.
    fn pieces(&self) -> [Vec<u8>; 5] {
        let mut out: [Vec<u8>; 5] = Default::default();
        if let Some(record) = self.find(MORE_ABOUT_ACTION) {
            let mut at = MORE_SIZE;
            for (i, piece) in out.iter_mut().enumerate() {
                let size = usize::from(record.word(6 + 2 * i));
                *piece = record
                    .body()
                    .get(at..at + size)
                    .unwrap_or_default()
                    .to_vec();
                at += size;
            }
        }
        out
    }

    fn put_pieces(&mut self, display: u16, pieces: &[Vec<u8>; 5]) -> Result<(), String> {
        let mut body = match self.find(MORE_ABOUT_ACTION) {
            Some(record) => {
                let size: usize = self.pieces().iter().map(Vec::len).sum();
                // Some have a byte more that fills them up.
                let is_known = [0, 1].map(|more| MORE_SIZE + size + more);
                let is_known = is_known.contains(&record.body().len());
                let head = record.body().get(..MORE_SIZE).filter(|_| is_known);
                head.ok_or("the action has an unknown layout")?.to_vec()
            }
            None => vec![0; MORE_SIZE],
        };
        body[DISPLAY..DISPLAY + 2].copy_from_slice(&display.to_le_bytes());
        for (i, piece) in pieces.iter().enumerate() {
            body[6 + 2 * i..8 + 2 * i].copy_from_slice(&(piece.len() as u16).to_le_bytes());
        }
        let is_empty = body.iter().all(|b| *b == 0);
        body.extend(pieces.concat());
        if body.len() > MAX_RECORD {
            return Err("the formulas are too long for an action".into());
        }
        let record = (!is_empty).then(|| Record::new(MORE_ABOUT_ACTION, &body));
        self.put_record(MORE_ABOUT_ACTION, record);
        Ok(())
    }

    /// The event of the formula for the name of the image.
    pub const IMAGE_EVENT: &'static str = "name of a resource";

    /// Can the formula of this event be added and removed?
    pub fn is_optional(event: &str) -> bool {
        event == "hide when" || event == Self::IMAGE_EVENT || EVENTS.contains(&event)
    }

    /// Whether a line with these properties has `image by a formula`.
    pub fn is_image_computed(properties: &str) -> Result<bool, String> {
        Ok(Look::parse(properties)?.image == Some(Image::Formula))
    }

    /// Whether the properties have `image by a formula`, but there is no formula yet.
    pub fn needs_image_formula(&self) -> bool {
        self.find(IMAGE).is_some_and(needs_formula)
    }

    /// Add or remove the formula of an event for which [`Self::is_optional`] is true.
    pub fn set_formula(&mut self, event: &str, formula: Option<&[u8]>) -> Result<(), String> {
        let formula = formula.unwrap_or_default();
        if event == "hide when" {
            let size = usize::from(self.first().word(TITLE_SIZE));
            let title = self.first().body()[TITLE..TITLE + size].to_vec();
            self.put_flag(HIDE_IS_OFF, formula.is_empty());
            return self.rebuild(&title, formula);
        }
        if event == Self::IMAGE_EVENT {
            let is_computed = self.find(IMAGE).map(image) == Some(Image::Formula);
            if !is_computed && !formula.is_empty() {
                return Err(format!("{event}: this needs the property '{BY_FORMULA}'"));
            }
            if is_computed {
                self.put_record(IMAGE, Some(computed_image_record(IMAGE, formula)?));
            }
            return Ok(());
        }
        let place = EVENTS.iter().position(|e| *e == event);
        let place = place.ok_or_else(|| format!("an action has no formula '{event}'"))?;
        let mut pieces = self.pieces();
        pieces[place] = formula.to_vec();
        let display = self.find(MORE_ABOUT_ACTION).map_or(0, |r| r.word(DISPLAY));
        self.put_pieces(display, &pieces)
    }
}

/// What Notes accepts as one record.
const MAX_RECORD: usize = 0xFFF0;

// In the record of the bar.
const OLD_BACKGROUND: usize = 0;
const OLD_LINE_COLOR: usize = 2;
const LINE_STYLE: usize = 4;
const HAS_LINE: usize = 6;
const BAR_FLAGS: usize = 10;
const BAR_FLAGS_2: usize = 11;
const BUTTON_FONT: usize = 18;
const BUTTON_HEIGHT: usize = 22;
const BUTTON_MARGIN: usize = 24;
const HAS_BACKGROUND: u8 = 0x01;
const TRANSPARENT_BUTTONS: u8 = 0x04;
const SYSTEM_BUTTONS: u8 = 0x08;
/// The highest number of a shared action so far.
const LAST_NUMBER: usize = 14;
const HAS_BUTTON_IMAGE: u8 = 0x10;
const HAS_BAR_IMAGE: u8 = 0x20;
const FIXED_MARGIN: u8 = 0x40;
const HEIGHT_KIND: u8 = 0x07;
const WIDTH_KIND: u8 = 0x18;
// In the record with more about it.
const LINE_COLOR: usize = 6;
const FONT_COLOR: usize = 12;
const BUTTON_COLOR: usize = 18;
const BUTTON_BORDER: usize = 24;
const IMAGE_REPEAT: usize = 28;
const WIDE_BUTTONS: usize = 30;
const BUTTON_TEXT: usize = 31;
const INNER_MARGIN: usize = 34;
const BAR_HEIGHT: usize = 46;
const HEIGHT_UNIT: usize = 54;
// In the record of the border.
const BORDER_STYLE: usize = 4;
const BORDER_WIDTHS: usize = 6;
const BORDER_COLOR: usize = 38;
const BORDER_SIZE: usize = 54;

/// The kinds of a color.
const EXACT: u8 = 1;
const NO_COLOR: u8 = 5;
const SYSTEM: u8 = 9;

/// The options of the bar with their usual values, in the order of the text. The
/// first one is always there.
const OPTIONS: [(&str, &str); 18] = [
    ("bar background", "white"),
    ("bar image", "none"),
    ("bar height", "default"),
    ("bar line", "none"),
    ("bar border", "none"),
    ("bar alignment", "left"),
    ("button font", "sans-serif 9"),
    ("button background", "none"),
    ("button image", "none"),
    ("button borders", "on hover"),
    ("button height", "default"),
    ("button width", "default"),
    ("button margin", "default"),
    ("button inner margin", "0px"),
    ("button text", "left"),
    ("button arrows", "no"),
    ("usual right-click commands", "yes"),
    ("applet in browsers", "no"),
];
const LINES: [&str; 3] = ["single", "double", "triple"];
const REPEATS: [&str; 8] = [
    "as it is",
    "once",
    "tiled vertically",
    "tiled horizontally",
    "tiled",
    "tiled from the center",
    "resized",
    "centered",
];
const BORDERS: [&str; 10] = [
    "none", "solid", "double", "inset", "outset", "ridge", "groove", "dotted", "dashed", "picture",
];
const HOVER: [&str; 4] = ["on hover", "always", "never", "Notes style"];
const ALIGNMENTS: [&str; 3] = ["left", "center", "right"];

const UNKNOWN: &str = "unknown";
/// Without a typeface and size, Notes takes its usual font.
const USUAL_FONT: &str = "default";
const NO_FONT: &str = "serif 0";

fn choice(value: &str, names: &[&str]) -> Result<u8, String> {
    let found = names.iter().position(|n| *n == value);
    found.map(|i| i as u8).ok_or_else(|| {
        let names: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
        format!("this is one of {}", names.join(", "))
    })
}

fn yes(value: &str) -> Result<bool, String> {
    match value {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err("this is 'yes' or 'no'".into()),
    }
}

fn exact_color(value: &str) -> Result<[u8; 3], String> {
    let color = parse_color(value).flatten();
    color
        .ok_or_else(|| format!("'{value}' is no color; one such as 'red' or '#336699' is expected"))
}

/// The kind of a color and its parts.
fn any_color(value: &str) -> Result<(u8, [u8; 3]), String> {
    Ok(match value {
        "none" => (NO_COLOR, [0xFF; 3]),
        "system" => (SYSTEM, [0; 3]),
        color => (EXACT, exact_color(color)?),
    })
}

fn pixels(value: &str, most: u16) -> Result<u16, String> {
    let number = value.strip_suffix("px").and_then(|n| n.parse::<u16>().ok());
    let number = number.filter(|n| *n <= most);
    number.ok_or_else(|| format!("'{value}' is no size from 0px to {most}px"))
}

impl ActionBar {
    /// Where the formulas for the images of the bar and its buttons are, as in
    /// [`DesignCode::place`](crate::DesignCode::place).
    pub const PLACE: &'static str = "actions";
    /// The options with an image that a formula can choose. The events of these formulas have
    /// the same names.
    pub const IMAGES: [&'static str; 2] = ["bar image", "button image"];

    pub(crate) fn image_event(signature: u16) -> &'static str {
        Self::IMAGES[usize::from(signature != BAR_IMAGE)]
    }

    /// Whether this value of such an option needs a formula.
    pub fn is_computed_image(value: &str) -> bool {
        split(value)[0] == COMPUTED
    }

    /// Set the compiled formula for one of [`Self::IMAGES`]. The option has to be
    /// `by a formula` already.
    pub fn set_image_formula(&mut self, option: &str, formula: &[u8]) -> Result<(), String> {
        let signature = match option {
            "bar image" => BAR_IMAGE,
            "button image" => IMAGE,
            _ => return Err(format!("'{option}' has no formula")),
        };
        if self.find(signature).map(image) != Some(Image::Formula) {
            return Err(format!("{option}: this is not '{COMPUTED}'"));
        }
        let record = computed_image_record(signature, formula)?;
        self.put_record(signature, Some(record));
        Ok(())
    }

    /// The record for an image that is a name in quotation marks or `by a formula`. The
    /// formula stays if there is one.
    fn new_image(&self, signature: u16, value: &str) -> Result<Record, String> {
        if value == COMPUTED {
            let old = self.find(signature);
            let old = old.filter(|r| image(r) == Image::Formula).cloned();
            return old.map_or_else(|| computed_image_record(signature, &[]), Ok);
        }
        let name = quoted(value, "").ok_or(match signature {
            BAR_IMAGE => {
                "this is 'none', 'by a formula' or the name of an image as in '\"back.gif\", tiled'"
            }
            _ => "this is 'none', 'by a formula' or the name of an image in quotation marks",
        })?;
        Ok(image_record(signature, &short(name)?))
    }

    /// The records of a bar as Notes makes it, without actions.
    pub fn plain() -> Self {
        let mut bar = [0; 26];
        for (at, value) in [(0, 1), (4, 1), (10, 1), (18, 1), (21, 9)] {
            bar[at] = value;
        }
        let mut more = [0; 104];
        for (at, value) in [(26, 0x1F), (36, 3)] {
            more[at] = value;
        }
        let mut more = Record::new(MORE_ABOUT_BAR, &more);
        more.put_color(0, EXACT, [0xFF; 3]);
        more.put_color(LINE_COLOR, EXACT, [0; 3]);
        more.put_color(FONT_COLOR, EXACT, [0; 3]);
        let mut out = Self {
            bar: vec![Record::new(BAR, &bar), more],
            ignored: Vec::new(),
            actions: Vec::new(),
        };
        // Without a color, some clients show black buttons.
        out.set_button_background("none").unwrap_or_default();
        out
    }

    /// From the contents of the item `$V5ACTIONS`, which can have several parts.
    pub fn read(parts: &[&[u8]]) -> Option<Self> {
        let mut out = Self {
            bar: Vec::new(),
            ignored: Vec::new(),
            actions: Vec::new(),
        };
        let mut is_ignored = false;
        for data in parts {
            let walk = walk_cd(data);
            if walk.unread > 0 {
                return None;
            }
            for record in walk.records {
                let head = record.body.as_ptr() as usize - record.bytes.as_ptr() as usize;
                let start = record.bytes.as_ptr() as usize - data.as_ptr() as usize;
                let size = record.bytes.len().next_multiple_of(2);
                let end = data.len().min(start + size);
                let mut bytes = data[start..end].to_vec();
                bytes.resize(size, 0);
                let is_action = record.signature == ACTION;
                let is_mark = record.signature == IGNORE;
                if is_action && record.body.len() < TITLE {
                    return None;
                }
                let record = Record {
                    signature: record.signature,
                    head,
                    bytes,
                };
                if is_mark {
                    // The only block that was ever seen is in front of all actions.
                    let is_begin = record.word(IGNORE_FLAGS) == 1;
                    if record.word(IGNORED_BY) > 1
                        || is_begin == is_ignored
                        || is_begin && !(out.ignored.is_empty() && out.actions.is_empty())
                    {
                        return None;
                    }
                    is_ignored = is_begin;
                    out.ignored.push(record);
                    continue;
                }
                if is_ignored {
                    out.ignored.push(record);
                    continue;
                }
                match out.actions.last_mut() {
                    _ if is_action => out.actions.push(Action {
                        records: vec![record],
                    }),
                    Some(action) => action.records.push(record),
                    None => out.bar.push(record),
                }
            }
        }
        let is_known = |s: u16, size: usize| {
            let record = out.bar.iter().find(|r| r.signature == s);
            record.is_some_and(|r| r.body().len() >= size)
        };
        (is_known(BAR, 26) && !is_ignored).then_some(out)
    }

    /// The number of actions in front of the others that Notes ignores. The names of the
    /// items with compiled LotusScript count them.
    pub fn ignored_actions(&self) -> usize {
        let actions = self.ignored.iter().filter(|r| r.signature == ACTION);
        actions.count()
    }

    /// The contents of the item in pieces that must not be divided.
    pub fn pieces(&self) -> Vec<Vec<u8>> {
        let actions = self.actions.iter().flat_map(|a| &a.records);
        let records = self.bar.iter().chain(&self.ignored).chain(actions);
        records.map(|r| r.bytes.clone()).collect()
    }

    /// The highest number that a shared action of this bar ever had. Those of removed ones
    /// are not given again.
    pub fn last_number(&self) -> u16 {
        let actions = self.actions.iter().filter_map(Action::number);
        let stored = self.find(BAR).map_or(0, |bar| bar.word(LAST_NUMBER));
        actions.max().unwrap_or(0).max(stored)
    }

    /// Store this number.
    pub fn set_last_number(&mut self, number: u16) -> Result<(), String> {
        self.record(BAR)?.put(LAST_NUMBER, &number.to_le_bytes());
        Ok(())
    }

    /// All options of the bar with their usual values.
    pub fn options() -> impl Iterator<Item = (&'static str, &'static str)> {
        OPTIONS.iter().copied()
    }

    fn find(&self, signature: u16) -> Option<&Record> {
        self.bar.iter().find(|r| r.signature == signature)
    }

    fn record(&mut self, signature: u16) -> Result<&mut Record, String> {
        let found = self.bar.iter_mut().find(|r| r.signature == signature);
        found.ok_or_else(|| {
            "the actions were saved by an old version of Notes, which had no such options".into()
        })
    }

    fn put_record(&mut self, signature: u16, record: Option<Record>) {
        const ORDER: [u16; 6] = [FONTS, BAR, MORE_ABOUT_BAR, IMAGE, BAR_IMAGE, BORDER];
        let rank = |s: u16| ORDER.iter().position(|o| *o == s).unwrap_or(ORDER.len());
        let old = self.bar.iter().position(|r| r.signature == signature);
        match (old, record) {
            (Some(at), Some(record)) => self.bar[at] = record,
            (Some(at), None) => drop(self.bar.remove(at)),
            (None, None) => {}
            (None, Some(record)) => {
                let after = |r: &Record| rank(r.signature) > rank(signature);
                let at = self.bar.iter().position(after);
                self.bar.insert(at.unwrap_or(self.bar.len()), record);
            }
        }
    }

    fn faces(&self) -> HashMap<u8, String> {
        self.find(FONTS)
            .map_or_else(HashMap::new, |r| font_faces(&r.bytes))
    }

    /// The value of an option.
    pub fn option(&self, name: &str) -> Option<String> {
        let empty = Record::new(MORE_ABOUT_BAR, &[0; 104]);
        let bar = self.find(BAR)?;
        let more = self.find(MORE_ABOUT_BAR).unwrap_or(&empty);
        let flag = |bit: u8| bar.byte(BAR_FLAGS) & bit != 0;
        let flag_2 = |bit: u8| bar.byte(BAR_FLAGS_2) & bit != 0;
        let named = |names: &[&str], value: u8| {
            let name = names.get(usize::from(value));
            name.map_or(UNKNOWN, |n| n).to_owned()
        };
        // An exact color, or the number that older versions have.
        let color = |at: usize, old: Option<usize>| match (more.byte(at), old) {
            (NO_COLOR, _) => "none".to_owned(),
            (SYSTEM, _) => "system".to_owned(),
            (EXACT, _) | (_, None) => color_text(more.color(at)),
            (_, Some(old)) => color_text(color_by_number(bar.word(old))),
        };
        let image_of = |signature: u16| self.find(signature).map(image);
        Some(match name {
            "bar background" if !flag(HAS_BACKGROUND) => "system".into(),
            "bar background" => color(0, Some(OLD_BACKGROUND)),
            "bar image" => match image_of(BAR_IMAGE) {
                None => "none".into(),
                Some(image) => {
                    let repeat = named(&REPEATS, more.byte(IMAGE_REPEAT));
                    format!("{image}, {repeat}")
                        .trim_start_matches("image ")
                        .into()
                }
            },
            "bar height" => {
                let bytes = more.body().get(BAR_HEIGHT..BAR_HEIGHT + 8)?;
                let height = f64::from_le_bytes(bytes.try_into().ok()?);
                match more.word(HEIGHT_UNIT) {
                    0 => "default".into(),
                    2 => format!("{height}px"),
                    5 => format!("{height}ex"),
                    _ => UNKNOWN.into(),
                }
            }
            "bar line" => match (bar.word(HAS_LINE), bar.word(LINE_STYLE)) {
                (0, _) => "none".into(),
                (_, style @ 1..=3) => {
                    let color = color(LINE_COLOR, Some(OLD_LINE_COLOR));
                    format!("{}, {color}", LINES[usize::from(style) - 1])
                }
                _ => UNKNOWN.into(),
            },
            "bar border" => match self.find(BORDER) {
                Some(border) if border.word(BORDER_STYLE) != 0 => {
                    let width = |i: usize| border.word(BORDER_WIDTHS + 2 * i);
                    // They are stored as top, left, bottom and right.
                    let all = [width(0), width(3), width(2), width(1)];
                    let widths: Vec<String> = match all.iter().all(|w| *w == all[0]) {
                        true => vec![format!("{}px", all[0])],
                        false => all.iter().map(|w| format!("{w}px")).collect(),
                    };
                    let style = named(&BORDERS, border.byte(BORDER_STYLE));
                    let color = match border.byte(BORDER_COLOR) {
                        NO_COLOR => "none".into(),
                        SYSTEM => "system".into(),
                        _ => color_text(border.color(BORDER_COLOR)),
                    };
                    format!("{style} {}, {color}", widths.join(" "))
                }
                _ => "none".into(),
            },
            "bar alignment" if flag(0x02) => "right".into(),
            "bar alignment" => "left".into(),
            "button font" => {
                let font = bar.body().get(BUTTON_FONT..BUTTON_FONT + 4)?;
                let mut font = FontStyle::read(font.try_into().ok()?, &self.faces());
                match more.byte(FONT_COLOR) {
                    SYSTEM => font.color = None,
                    EXACT => font.color = more.color(FONT_COLOR),
                    _ => {}
                }
                match font.to_string().strip_prefix(NO_FONT) {
                    Some(rest) => format!("{USUAL_FONT}{rest}"),
                    None => font.to_string(),
                }
            }
            "button background" if flag(TRANSPARENT_BUTTONS) => "none".into(),
            "button background" if flag(SYSTEM_BUTTONS) => "system".into(),
            "button background" => color(BUTTON_COLOR, None),
            "button image" => match image_of(IMAGE) {
                None => "none".into(),
                Some(image) => image.to_string().trim_start_matches("image ").into(),
            },
            "button borders" => named(&HOVER, more.byte(BUTTON_BORDER)),
            "button height" => match bar.byte(BAR_FLAGS_2) & HEIGHT_KIND {
                0 => "default".into(),
                1 => "minimum".into(),
                3 => format!("{}px", bar.word(BUTTON_HEIGHT)),
                4.. => "as the image".into(),
                _ => UNKNOWN.into(),
            },
            "button width" if flag_2(WIDTH_KIND) => "as the image".into(),
            "button width" => "default".into(),
            "button margin" if flag(FIXED_MARGIN) => format!("{}px", bar.word(BUTTON_MARGIN)),
            "button margin" => "default".into(),
            "button inner margin" => format!("{}px", more.word(INNER_MARGIN)),
            "button text" => named(&ALIGNMENTS, more.byte(BUTTON_TEXT)),
            "button arrows" => yes_no(flag_2(0x20)),
            "usual right-click commands" => yes_no(!flag_2(0x40)),
            "applet in browsers" => yes_no(flag(0x80)),
            _ => return None,
        })
    }

    /// Change an option. `family` tells the kind of a typeface that is new here.
    pub fn set_option(
        &mut self,
        name: &str,
        value: &str,
        family: impl Fn(&str) -> u8,
    ) -> Result<(), String> {
        let Some(old) = self.option(name) else {
            let names: Vec<String> = OPTIONS.iter().map(|o| format!("'{}'", o.0)).collect();
            return Err(format!(
                "'{name}' is no option of the bar; possible are {}",
                names.join(", ")
            ));
        };
        if old == value {
            return Ok(());
        }
        let wrong = |reason: String| format!("{name}: {reason}");
        self.put_option(name, value, family).map_err(wrong)
    }

    fn put_option(
        &mut self,
        name: &str,
        value: &str,
        family: impl Fn(&str) -> u8,
    ) -> Result<(), String> {
        let flag = |bar: &mut Self, bit: u8, on: bool| -> Result<(), String> {
            bar.record(BAR)?
                .put_bits(BAR_FLAGS, bit, if on { bit } else { 0 });
            Ok(())
        };
        let flag_2 = |bar: &mut Self, mask: u8, bits: u8| -> Result<(), String> {
            bar.record(BAR)?.put_bits(BAR_FLAGS_2, mask, bits);
            Ok(())
        };
        match name {
            "bar background" => {
                let (kind, rgb) = any_color(value)?;
                self.record(MORE_ABOUT_BAR)?.put_color(0, kind, rgb);
                let number = match kind {
                    SYSTEM => 0,
                    _ => color_number(rgb).0,
                };
                self.record(BAR)?.put(OLD_BACKGROUND, &[number, 0]);
                flag(self, HAS_BACKGROUND, kind != SYSTEM)?;
            }
            "bar image" => {
                let new = match value {
                    "none" => None,
                    value => {
                        let parts = split(value);
                        let record = self.new_image(BAR_IMAGE, parts[0])?;
                        let repeat = match parts[1..] {
                            [] => 0,
                            [repeat] => choice(repeat, &REPEATS)?,
                            _ => return Err("there is too much behind the name".into()),
                        };
                        Some((record, repeat))
                    }
                };
                flag(self, HAS_BAR_IMAGE, new.is_some())?;
                let repeat = new.as_ref().map_or(0, |n| n.1);
                self.record(MORE_ABOUT_BAR)?.put(IMAGE_REPEAT, &[repeat]);
                self.put_record(BAR_IMAGE, new.map(|n| n.0));
            }
            "bar height" => {
                let units = [("ex", 5), ("px", 2)].into_iter();
                let mut units =
                    units.filter_map(|(u, n)| Some((value.strip_suffix(u)?.parse().ok()?, n)));
                let (height, unit) = match value {
                    "default" => (0.0, 0),
                    _ => units
                        .next()
                        .filter(|(h, _): &(f64, u8)| (0.0..=1000.0).contains(h))
                        .ok_or("this is 'default' or a height such as '5ex' or '30px'")?,
                };
                let more = self.record(MORE_ABOUT_BAR)?;
                more.put(BAR_HEIGHT, &height.to_le_bytes());
                more.put(HEIGHT_UNIT, &[unit, 0]);
            }
            "bar line" => {
                if value == "none" {
                    self.record(BAR)?.put(HAS_LINE, &[0, 0]);
                    return Ok(());
                }
                let (style, color) = value.split_once(',').unwrap_or((value, "black"));
                let style = choice(style.trim(), &LINES)
                    .map_err(|e| format!("{e} or 'none', with a color as in 'single, gray'"))?;
                let (kind, rgb) = any_color(color.trim())?;
                self.record(MORE_ABOUT_BAR)?
                    .put_color(LINE_COLOR, kind, rgb);
                let bar = self.record(BAR)?;
                bar.put(OLD_LINE_COLOR, &[color_number(rgb).0, 0]);
                bar.put(LINE_STYLE, &[style + 1, 0]);
                bar.put(HAS_LINE, &[1, 0]);
            }
            "bar border" => self.set_border(value)?,
            "bar alignment" => flag(self, 0x02, choice(value, &["left", "right"])? == 1)?,
            "button font" => self.set_font(value, family)?,
            "button background" => self.set_button_background(value)?,
            "button image" => {
                let new = match value {
                    "none" => None,
                    value => Some(self.new_image(IMAGE, value)?),
                };
                flag(self, HAS_BUTTON_IMAGE, new.is_some())?;
                self.put_record(IMAGE, new);
            }
            "button borders" => {
                let style = choice(value, &HOVER)?;
                self.record(MORE_ABOUT_BAR)?.put(BUTTON_BORDER, &[style, 0]);
            }
            "button height" => {
                let (kind, height) = match value {
                    "default" => (0, 0),
                    "minimum" => (1, 0),
                    "as the image" => (5, 0),
                    size => (3, pixels(size, 500)?),
                };
                flag_2(self, HEIGHT_KIND, kind)?;
                self.record(BAR)?.put(BUTTON_HEIGHT, &height.to_le_bytes());
            }
            "button width" => {
                let wide = choice(value, &["default", "as the image"])?;
                flag_2(self, WIDTH_KIND, wide * WIDTH_KIND)?;
                self.record(MORE_ABOUT_BAR)?.put(WIDE_BUTTONS, &[wide]);
            }
            "button margin" => {
                let margin = match value {
                    "default" => None,
                    size => Some(pixels(size, 500)?),
                };
                flag(self, FIXED_MARGIN, margin.is_some())?;
                let margin = margin.unwrap_or(0).to_le_bytes();
                self.record(BAR)?.put(BUTTON_MARGIN, &margin);
            }
            "button inner margin" => {
                let margin = pixels(value, 500)?.to_le_bytes();
                self.record(MORE_ABOUT_BAR)?.put(INNER_MARGIN, &margin);
            }
            "button text" => {
                let place = choice(value, &ALIGNMENTS)?;
                self.record(MORE_ABOUT_BAR)?.put(BUTTON_TEXT, &[place]);
            }
            "button arrows" => flag_2(self, 0x20, if yes(value)? { 0x20 } else { 0 })?,
            "usual right-click commands" => flag_2(self, 0x40, if yes(value)? { 0 } else { 0x40 })?,
            _ => flag(self, 0x80, yes(value)?)?,
        }
        Ok(())
    }

    fn set_button_background(&mut self, value: &str) -> Result<(), String> {
        let (kind, rgb) = any_color(value)?;
        let flags = match kind {
            NO_COLOR => TRANSPARENT_BUTTONS,
            SYSTEM => SYSTEM_BUTTONS,
            _ => 0,
        };
        self.record(MORE_ABOUT_BAR)?
            .put_color(BUTTON_COLOR, kind, rgb);
        let mask = TRANSPARENT_BUTTONS | SYSTEM_BUTTONS;
        self.record(BAR)?.put_bits(BAR_FLAGS, mask, flags);
        Ok(())
    }

    fn set_border(&mut self, value: &str) -> Result<(), String> {
        const HELP: &str = "this is 'none', or a style, one width or four of them and a color, as \
                            in 'solid 0px 0px 1px 0px, gray'";
        if value == "none" {
            if let Ok(border) = self.record(BORDER) {
                border.put(BORDER_STYLE, &[0, 0]);
            }
            return Ok(());
        }
        let (line, color) = value.split_once(',').unwrap_or((value, "black"));
        let mut words = line.split_whitespace();
        let style = choice(words.next().unwrap_or_default(), &BORDERS)?;
        let widths = words
            .map(|w| pixels(w, 100))
            .collect::<Result<Vec<_>, _>>()?;
        let [top, right, bottom, left] = match widths[..] {
            [all] => [all; 4],
            [a, b, c, d] => [a, b, c, d],
            _ => return Err(HELP.into()),
        };
        let (kind, rgb) = any_color(color.trim())?;
        if self.find(BORDER).is_none() {
            let mut body = [0; BORDER_SIZE];
            body[20] = 12;
            self.put_record(BORDER, Some(Record::new(BORDER, &body)));
        }
        let border = self.record(BORDER)?;
        border.put(BORDER_STYLE, &[style, 0]);
        for (i, width) in [top, left, bottom, right].into_iter().enumerate() {
            border.put(BORDER_WIDTHS + 2 * i, &width.to_le_bytes());
        }
        border.put_color(BORDER_COLOR, kind, rgb);
        Ok(())
    }

    fn set_font(&mut self, value: &str, family: impl Fn(&str) -> u8) -> Result<(), String> {
        const ENTRY: usize = 34;
        let font = match value.strip_prefix(USUAL_FONT) {
            Some(rest) if rest.is_empty() || rest.starts_with(',') => {
                FontStyle::parse(&format!("{NO_FONT}{rest}"))?
            }
            _ => FontStyle::parse(value)?,
        };
        let known = font.known_face().or_else(|| {
            let faces = self.faces();
            let mut same = faces
                .iter()
                .filter(|f| f.1.eq_ignore_ascii_case(&font.face));
            same.next().map(|f| *f.0)
        });
        let face = match known {
            Some(face) => face,
            None => {
                let faces = self.faces();
                let face = (5..=u8::MAX).find(|n| !faces.contains_key(n));
                let face = face.ok_or("there are too many typefaces")?;
                let mut body = match self.find(FONTS) {
                    Some(fonts) => fonts.body().to_vec(),
                    None => vec![0, 0],
                };
                body[0] += 1;
                let mut entry = vec![face, family(&font.face)];
                entry.extend(encode_lmbcs(&font.face));
                entry.resize(ENTRY, 0);
                body.extend(entry);
                self.put_record(FONTS, Some(Record::new(FONTS, &body)));
                face
            }
        };
        let (kind, rgb) = font.color.map_or((SYSTEM, [0; 3]), |rgb| (EXACT, rgb));
        self.record(MORE_ABOUT_BAR)?
            .put_color(FONT_COLOR, kind, rgb);
        let number = color_number(rgb).0;
        self.record(BAR)?
            .put(BUTTON_FONT, &[face, font.attributes, number, font.size]);
        Ok(())
    }

    /// The options of the bar that are not the usual ones, and a line for each action.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (i, (name, usual)) in OPTIONS.iter().enumerate() {
            let value = self.option(name).unwrap_or_default();
            if i == 0 || value != *usual {
                out += &format!("{name}: {value}\n");
            }
        }
        for (i, action) in self.actions.iter().enumerate() {
            out += &format!("action {}: {}\n", i + 1, action.line());
        }
        out
    }
}

impl Action {
    /// Its title and properties, as they are behind its number.
    pub fn line(&self) -> String {
        let title = printable(&self.title());
        match self.properties() {
            properties if properties.is_empty() => format!("\"{title}\""),
            properties => format!("\"{title}\" ({properties})"),
        }
    }

    /// The title and properties in such a line.
    pub fn split_line(line: &str) -> Option<(&str, &str)> {
        let line = line.trim().strip_prefix('"')?;
        if let Some(title) = line.strip_suffix('"') {
            return Some((title, ""));
        }
        let at = line.find("\" (")?;
        let properties = line[at + 3..].strip_suffix(')')?;
        Some((&line[..at], properties))
    }
}

fn yes_no(is_yes: bool) -> String {
    if is_yes { "yes" } else { "no" }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formula(title: &str, properties: &str) -> Result<Action, String> {
        Action::new(title, properties, ActionClick::Formula(vec![1, 2, 3, 4]))
    }

    #[test]
    fn all_properties_of_an_action_are_stored() {
        let words = Action::words().filter(|w| *w != "separator");
        let words = words.collect::<Vec<_>>().join(", ");
        let all = format!("icon 30, {words}, opens in \"a, b\", attributes \"[x], y\"");
        let action = formula("Größe\\B", &all).unwrap();
        assert_eq!(action.line(), format!("\"Größe\\B\" ({all})"));
        let mut changed = action.clone();
        changed
            .set_properties("separator, image \"a.gif\"")
            .unwrap();
        assert_eq!(changed.properties(), "image \"a.gif\", separator");
        changed.set_properties("").unwrap();
        // Nothing is left of the records with more about it.
        assert_eq!(changed, formula("Größe\\B", "").unwrap());
        changed.set_properties(&all).unwrap();
        assert_eq!(changed, action);
    }

    #[test]
    fn formulas_are_added_and_removed() {
        let plain = formula("Odd", "checkbox").unwrap();
        let mut action = plain.clone();
        for (event, code) in [("hide when", [9, 9]), ("label", [7, 7]), ("value", [8, 8])] {
            assert!(Action::is_optional(event));
            action.set_formula(event, Some(&code)).unwrap();
        }
        assert_eq!(
            (action.code(), action.hide()),
            (&[1, 2, 3, 4][..], &[9, 9][..])
        );
        assert_eq!(action.pieces()[..3], [vec![8, 8], vec![7, 7], vec![]]);
        action
            .set_properties("checkbox, hide formula switched off")
            .unwrap();
        action.set_title("Even").unwrap();
        assert_eq!(
            action.line(),
            "\"Even\" (checkbox, hide formula switched off)"
        );
        assert_eq!(action.code(), [1, 2, 3, 4]);
        action.set_title("Odd").unwrap();
        for event in ["hide when", "label", "value"] {
            action.set_formula(event, None).unwrap();
        }
        assert_eq!(action, plain);
        let error = action
            .set_properties("hide formula switched off")
            .unwrap_err();
        assert!(error.contains("needs a section"), "{error}");
    }

    #[test]
    fn commands_have_their_numbers() {
        for (name, number, is_old) in COMMANDS {
            let action = Action::new("A", name, ActionClick::Command).unwrap();
            assert_eq!(action.properties(), name);
            assert_eq!(u16_at(action.code(), 2), number);
            assert_eq!(action.first().word(KIND) == KIND_COMMAND, is_old);
        }
        assert!(Action::new("A", "", ActionClick::Command).is_err());
        assert!(formula("A", "edit").is_err());
        assert!(formula(" ", "").is_err());
    }

    #[test]
    fn all_options_of_the_bar_are_stored() {
        let mut bar = ActionBar::plain();
        assert_eq!(bar.text(), "bar background: white\n");
        let options = [
            ("bar background", "#010203"),
            ("bar image", "\"a, b.gif\", tiled"),
            ("bar height", "4.75ex"),
            ("bar line", "triple, red"),
            ("bar border", "dashed 1px 2px 3px 4px, blue"),
            ("bar alignment", "right"),
            ("button font", "Verdana 9, bold, system color"),
            ("button background", "system"),
            ("button image", "\"c.gif\""),
            ("button borders", "Notes style"),
            ("button height", "25px"),
            ("button width", "as the image"),
            ("button margin", "0px"),
            ("button inner margin", "4px"),
            ("button text", "center"),
            ("button arrows", "yes"),
            ("usual right-click commands", "no"),
            ("applet in browsers", "yes"),
        ];
        for (name, value) in options {
            bar.set_option(name, value, |_| 0x20).unwrap();
        }
        let text = options
            .map(|(name, value)| format!("{name}: {value}\n"))
            .concat();
        assert_eq!(bar.text(), text);
        // The same after it was stored.
        let bytes = bar.pieces().concat();
        assert_eq!(ActionBar::read(&[&bytes]).as_ref(), Some(&bar));
        // Notes ignores the actions between two marks.
        let action = Action::new("A", "edit", ActionClick::Command).unwrap();
        let mark = |flags: u8| Record::new(IGNORE, &[1, 0, flags, 0, 0, 0]).bytes;
        let old = [mark(1), action.records[0].bytes.clone(), mark(2)].concat();
        let action = &action.records[0].bytes[..];
        let read = |parts: &[&[u8]]| ActionBar::read(&[&parts.concat()]);
        let with_old = read(&[&bytes, &old, action]).unwrap();
        assert_eq!((with_old.ignored_actions(), with_old.actions.len()), (1, 1));
        assert_eq!(with_old.pieces().concat(), [&bytes, &old, action].concat());
        for wrong in [
            &[&bytes, action, &old][..],
            &[&bytes, &mark(1)],
            &[&bytes, &mark(2)],
        ] {
            assert_eq!(read(wrong), None);
        }
        for (name, usual) in ActionBar::options() {
            bar.set_option(name, usual, |_| 0).unwrap();
        }
        assert_eq!(bar.text(), "bar background: white\n");
        for (name, value) in [
            ("bar height", "5"),
            ("bar height", "-1ex"),
            ("bar image", "a.gif"),
            ("bar line", "red"),
            ("button font", "Verdana"),
            ("button arrows", "true"),
            ("something", "yes"),
        ] {
            assert!(
                bar.set_option(name, value, |_| 0).is_err(),
                "{name}: {value}"
            );
        }
    }
}

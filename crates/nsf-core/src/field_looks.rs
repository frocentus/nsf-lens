//! What Designer has in the properties of a field, besides its name, type and formulas.

use crate::text_styles::{color_text, parse_color, parse_twips, twips_text};
use crate::value_formats::{
    choices, dates_text, numbers_text, parse_dates, parse_numbers, quoted, split, DATES_SIZE,
    LEFT_TO_THE_USER, NUMBERS_SIZE,
};
use crate::{color_by_number, decode_lmbcs, encode_lmbcs};

/// The records of a field, without their heads. Those that a field does not have are
/// empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FieldLook {
    /// The 32 bytes in front of the formulas and texts of the field itself.
    pub head: Vec<u8>,
    /// Flags, and where the values are chosen from.
    pub more: Vec<u8>,
    /// How numbers and dates look, and formulas.
    pub format: Vec<u8>,
    /// The size, if the field is not in the style of Notes.
    pub control: Vec<u8>,
    pub hint: Vec<u8>,
    pub html: Vec<u8>,
    /// The color of the text, and that of the background of a control.
    pub colors: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flags {
    Head,
    First,
    Second,
}
use Flags::{First, Head, Second};

const KIND: usize = 2;
const SEPARATORS: usize = 4;
const NUMBERS: usize = 6;
const DATES: usize = 10;
const FONT_COLOR: usize = 16;
const TAB_ORDER: usize = 22;

const RICH_TEXT: u16 = 0x0001;
const MIME: u16 = 0x0019;
const NUMBER: u16 = 0x0300;
const TIME: u16 = 0x0400;
const TEXT: u16 = 0x0500;
const FORMULA: u16 = 0x0600;
const AUTHORS: u16 = 0x0700;

const HAS_AUTHORS: u32 = 0x01;
const HAS_NAMES: u32 = 0x04;
const HAS_READERS: u32 = 0x10;
const HAS_CHOICES: u32 = 0x200;
const CHECK_BOXES: u32 = 0x4000;
const RADIO_BUTTONS: u32 = 0x8000;
const NEW_VALUES: u32 = 0xC000;

const COMBO_BOX: u32 = 0x4000_0000;
const LIST_BOX: u32 = 0x8000_0000;
const COLUMNS: u32 = 0x0E00_0000;
const COLUMNS_AT: u32 = 25;
const BORDER: u32 = 0x3000_0000;
const COMBO_BORDER: u32 = 0x0060_0000;

const HTML_FORMULA: u32 = 0x02;
const PASSWORD: u32 = 0x20;
const HAS_CONTROL: u32 = 0x80;
const GROWS: u32 = 0x200;
const TIME_ZONE: u32 = 0x800;
const AS_HIGH_AS_FONT: u32 = 0x4000;
const AS_WIDE_AS_FONT: u32 = 0x8000;
const RICH_TEXT_LITE: u32 = 0x0008_0000;
const COLOR: u32 = 0x0010_0000;

const SEVERAL: &str = "several values";
const NEW: &str = "new values";
const AS_MIME: &str = "stored as MIME";
/// Options that are one bit or a few.
const OPTIONS: [(&str, Flags, u32); 17] = [
    ("initial focus", First, 0x0010_0000),
    ("refresh on change", First, 0x0002_0000),
    ("refresh choices", Second, 0x01),
    ("calculated after validation", First, 0x0008_0000),
    ("no button", First, 0x0004_0000),
    ("no brackets", Second, 0x04),
    ("only for editors", Head, 0x0400),
    ("signed", Head, 0x1000),
    ("encrypted", Head, 0x2000),
    ("tab leaves the field", Second, 0x10),
    ("names while typing", First, 0x0001_0000),
    ("names on refresh", Second, 0x0080_0000),
    ("online status", Second, 0x0200_0000),
    ("exiting on change", Second, 0x0400),
    ("applet in browsers", Second, 0x40),
    ("own control in browsers", Second, 0x0001_0000),
    ("fields as values", Second, 0x0100),
];
/// Both bits are there if the browser shows its own control.
const APPLET: u32 = 0x40;
const BROWSER_CONTROL: u32 = 0x0001_0000;

const SEPARATOR_NAMES: [&str; 5] = ["space", "comma", "semicolon", "new line", "blank line"];
const NO_SEPARATOR: &str = "none";

const DIALOG_LIST: &str = "dialog list";
const SHOWN_AS: [&str; 5] = [
    DIALOG_LIST,
    "check boxes",
    "radio buttons",
    "combo box",
    "list box",
];
const BORDERS: [&str; 3] = ["inset border", "single border", "no border"];

const ADDRESS_BOOK: &str = "address book";
const ACCESS_LIST: &str = "access control list";

const MORE_SIZE: usize = 16;
const HELPER: usize = 8;
const FORMAT_SIZE: usize = 76;
/// The same bytes are two bytes behind the head of such a block of a column.
const FORMAT_DATES: std::ops::Range<usize> = 43..68;
const CURRENCY_SIZE: usize = 27;
const FILE_SIZE: usize = 39;
const CHARACTERS: usize = 68;
const DATE_SEPARATORS: usize = 56;
/// Where the sizes of the texts for numbers are: the signs for decimals, thousands,
/// negative numbers and the currency.
const NUMBER_TEXTS: [usize; 4] = [2, 6, 10, CURRENCY_SIZE];

/// In all fields that Notes and Designer have written.
const CONTROL_SIZE: usize = 32;
const PERCENT_WIDE: u16 = 0x20;
const ALIGNED: u16 = 0x100;
const INCH: u16 = 1440;
/// What Designer gives to a new combo box or list box.
const USUAL_CONTROL: &str = "2.54cm wide, 0.635cm high";
/// What most color fields and many time zone fields of the templates have.
const PICKER_CONTROL: &str = "2.54cm wide, 0.508cm high, several lines";
const HINT_SIZE: usize = 10;
const HTML_SIZE: usize = 22;
/// In the order in which their texts are stored.
const HTML_KEYS: [&str; 5] = [
    "HTML id",
    "HTML class",
    "HTML style",
    "HTML title",
    "HTML attributes",
];
const SYSTEM: [u8; 6] = [9, 0, 0, 0, 0, 0];
const SYSTEM_BACKGROUND: [u8; 6] = [9, 0, 255, 255, 255, 0];
/// What a new field with dates shows.
const DATE: &str = "date";

fn word(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn dword(data: &[u8], at: usize) -> u32 {
    u32::from(word(data, at)) | u32::from(word(data, at + 2)) << 16
}

fn put_word(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_dword(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn text_of(data: &[u8]) -> String {
    let text = decode_lmbcs(data);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn separators(bits: u16) -> Vec<&'static str> {
    let names = SEPARATOR_NAMES.iter().enumerate();
    names
        .filter(|(i, _)| bits >> i & 1 != 0)
        .map(|n| *n.1)
        .collect()
}

/// Such as `12` from `12 columns`.
fn count_of(part: &str, unit: &str) -> Option<u16> {
    part.strip_suffix(unit)?.trim_end().parse().ok()
}

impl FieldLook {
    /// All that can be set, in the order in which they are shown.
    pub fn keys() -> impl Iterator<Item = &'static str> {
        let keys = [
            "hint",
            "options",
            "shown as",
            "control",
            "typed separators",
            "shown separator",
            "numbers",
            "dates",
            "chosen from",
            "tab order",
        ];
        keys.into_iter().chain(HTML_KEYS)
    }

    /// The name of the type.
    pub fn data_type(&self) -> &'static str {
        let flags = self.flags(Head);
        let more = self.flags(Second);
        match word(&self.head, KIND) {
            _ if more & PASSWORD != 0 => "password",
            _ if more & TIME_ZONE != 0 => "time zone",
            _ if more & COLOR != 0 => "color",
            _ if more & RICH_TEXT_LITE != 0 => "rich text lite",
            RICH_TEXT | MIME => "rich text",
            FORMULA => "formula",
            AUTHORS => "authors",
            kind => match kind & !1 {
                NUMBER => "number",
                TIME => "date/time",
                TEXT if flags & HAS_READERS != 0 => "readers",
                TEXT if flags & HAS_AUTHORS != 0 => "authors",
                TEXT if flags & HAS_NAMES != 0 => "names",
                TEXT if flags & HAS_CHOICES != 0 => "choices",
                TEXT => "text",
                _ => "other",
            },
        }
    }

    fn flags(&self, place: Flags) -> u32 {
        match place {
            Head => word(&self.head, 0).into(),
            First => dword(&self.more, 0),
            Second => dword(&self.more, 4),
        }
    }

    fn put_flags(&mut self, place: Flags, mask: u32, value: u32) {
        let new = self.flags(place) & !mask | value;
        if new == self.flags(place) {
            return;
        }
        match place {
            Head => put_word(&mut self.head, 0, new as u16),
            place => put_dword(self.more_mut(), if place == First { 0 } else { 4 }, new),
        }
    }

    /// The record with more flags, also if there was none.
    fn more_mut(&mut self) -> &mut Vec<u8> {
        if self.more.len() < MORE_SIZE {
            self.more.resize(MORE_SIZE, 0);
        }
        &mut self.more
    }

    /// Whether such a record is shown in the empty field, and not the help of a rich text
    /// field about what it can have.
    pub fn is_hint(body: &[u8]) -> bool {
        word(body, 2) & 1 == 0
    }

    /// Also fields with names can have them.
    fn has_choices(&self) -> bool {
        let special = PASSWORD | TIME_ZONE | COLOR | RICH_TEXT_LITE;
        self.flags(Head) & HAS_CHOICES != 0 && self.flags(Second) & special == 0
    }

    /// Whether an option means something for this field. Its bit can be there anyway.
    fn can_have(&self, option: &str) -> bool {
        match option {
            "refresh on change" | "refresh choices" => self.has_choices(),
            NEW | "no button" | "names while typing" | "names on refresh" => {
                self.has_choices() || self.has_names()
            }
            "fields as values" => self.data_type() == "formula",
            _ => true,
        }
    }

    fn has_names(&self) -> bool {
        ["names", "authors", "readers"].contains(&self.data_type())
    }

    /// Whether the field can have several values.
    pub fn is_multiple(&self) -> bool {
        let kind = word(&self.head, KIND);
        kind & 1 != 0 && [NUMBER, TIME, TEXT].contains(&(kind & !1))
    }

    fn has_control(&self) -> bool {
        self.control.len() >= 20 && self.flags(Second) & HAS_CONTROL != 0
    }

    /// The formula for the HTML attributes, with its place in the record.
    pub fn html_formula(more: &[u8]) -> Option<&[u8]> {
        let at = MORE_SIZE + usize::from(word(more, 10)) + usize::from(word(more, 12));
        let has_formula = dword(more, 4) & HTML_FORMULA != 0;
        more.get(at + 4..).filter(|f| has_formula && !f.is_empty())
    }

    /// The properties that are not the usual ones, with their values.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let lines = Self::keys().filter_map(|key| Some((key, self.get(key)?)));
        lines.collect()
    }

    /// The value of a property, if it is not the usual one.
    pub fn get(&self, key: &str) -> Option<String> {
        if self.head.len() < 32 {
            return None;
        }
        let kind = self.data_type();
        let list = |parts: Vec<String>| (!parts.is_empty()).then(|| parts.join(", "));
        match key {
            "hint" => {
                let text = self.hint.get(HINT_SIZE..)?;
                let size = usize::from(word(&self.hint, 0)).min(text.len());
                Some(text_of(&text[..size])).filter(|t| !t.is_empty())
            }
            "options" => list(self.options()),
            "shown as" if self.has_choices() => list(self.shown_as()),
            "control" if self.has_control() => list(self.control_parts()),
            "typed separators" if self.is_multiple() => {
                list(match separators(word(&self.head, SEPARATORS) & 0x1F) {
                    names if names.is_empty() => vec![NO_SEPARATOR.into()],
                    names => names.into_iter().map(str::to_owned).collect(),
                })
            }
            "shown separator" if self.is_multiple() => {
                let number = usize::from(word(&self.head, SEPARATORS) >> 12);
                let name = number.checked_sub(1).map(|i| SEPARATOR_NAMES.get(i));
                let name = name.map_or(NO_SEPARATOR, |n| n.copied().unwrap_or("unknown"));
                Some(name.to_owned())
            }
            "numbers" if kind == "number" => self.numbers_text(),
            "dates" if kind == "date/time" => {
                let text = self.dates_text();
                Some(text).filter(|t| t != DATE)
            }
            "chosen from" => self.chosen_from(),
            "tab order" => {
                let number = word(&self.head, TAB_ORDER);
                (number != 0).then(|| number.to_string())
            }
            key => {
                let index = HTML_KEYS.iter().position(|k| *k == key)?;
                let (texts, _) = self.html_texts()?;
                Some(text_of(texts[index])).filter(|t| !t.is_empty())
            }
        }
    }

    /// Change a property. An empty value is the usual one.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        if value.is_empty() && self.get(key).is_none() {
            return Ok(());
        }
        let kind = self.data_type();
        let only_for = |types: &str| Err(format!("'{key}' is only for fields with {types}"));
        if self.head.len() < 32 {
            return Err("the field is not readable".into());
        }
        match key {
            // Notes takes the first one as a help text.
            "hint" if kind == "rich text lite" && self.hint.is_empty() => {
                Err("a field with rich text lite can get a hint in Designer only".into())
            }
            "hint" => self.set_hint(value),
            "options" => self.set_options(value),
            "shown as" if !self.has_choices() => only_for("choices"),
            "shown as" => self.set_shown_as(value),
            "control" => self.set_control(value),
            "typed separators" | "shown separator" if !self.is_multiple() => {
                Err(format!("'{key}' needs the option '{SEVERAL}'"))
            }
            "typed separators" => {
                let mut bits = match value {
                    "" => self.usual_separators() & 0x0FFF,
                    _ => 0,
                };
                let parts = split(value).into_iter();
                for part in parts.filter(|p| !p.is_empty() && *p != NO_SEPARATOR) {
                    bits |= 1 << separator(part)?;
                }
                let others = word(&self.head, SEPARATORS) & !0x1F;
                put_word(&mut self.head, SEPARATORS, others | bits);
                Ok(())
            }
            "shown separator" => {
                let number = match value {
                    NO_SEPARATOR => 0,
                    "" => self.usual_separators() >> 12,
                    value => separator(value)? as u16 + 1,
                };
                let others = word(&self.head, SEPARATORS) & 0x0FFF;
                put_word(&mut self.head, SEPARATORS, others | number << 12);
                Ok(())
            }
            "numbers" if kind != "number" => only_for("numbers"),
            "numbers" => self.set_numbers(value),
            "dates" if kind != "date/time" => only_for("dates and times"),
            "dates" => self.set_dates(if value.is_empty() { DATE } else { value }),
            "chosen from" if !self.has_names() && !self.has_choices() => {
                only_for("names or choices")
            }
            "chosen from" => self.set_chosen_from(value),
            "tab order" => {
                let number = match value {
                    "" => Some(0),
                    value => value.parse().ok().filter(|n| *n > 0),
                };
                let number = number.ok_or("the tab order is a number from 1 to 65535")?;
                put_word(&mut self.head, TAB_ORDER, number);
                Ok(())
            }
            key => match HTML_KEYS.iter().position(|k| *k == key) {
                Some(index) => self.set_html(index, value),
                None => {
                    let known = choices(Self::keys());
                    Err(format!(
                        "'{key}' is no property of a field; possible are {known}"
                    ))
                }
            },
        }
    }

    /// All words for options.
    pub fn option_words() -> impl Iterator<Item = &'static str> {
        let words = [SEVERAL, NEW].into_iter();
        words.chain(OPTIONS.iter().map(|o| o.0)).chain([AS_MIME])
    }

    fn options(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.is_multiple() {
            out.push(SEVERAL);
        }
        if self.can_have(NEW) && self.flags(Head) & NEW_VALUES == NEW_VALUES {
            out.push(NEW);
        }
        let has = |place: Flags, bit: u32| self.flags(place) & bit != 0;
        let in_browser = has(Second, BROWSER_CONTROL);
        out.extend(OPTIONS.iter().filter_map(|(name, place, bit)| {
            let is_other = *place == Second && *bit == APPLET && in_browser;
            (has(*place, *bit) && !is_other && self.can_have(name)).then_some(*name)
        }));
        if word(&self.head, KIND) == MIME {
            out.push(AS_MIME);
        }
        out.into_iter().map(str::to_owned).collect()
    }

    fn set_options(&mut self, value: &str) -> Result<(), String> {
        let words = match value {
            "" => Vec::new(),
            value => split(value),
        };
        for (i, name) in words.iter().enumerate() {
            if !Self::option_words().any(|w| w == *name) {
                let known = choices(Self::option_words());
                return Err(format!(
                    "'{name}' is no option of a field; possible are {known}"
                ));
            }
            if words[..i].contains(name) {
                return Err(format!("the option '{name}' is there twice"));
            }
        }
        let has = |name: &str| words.contains(&name);
        for (name, place, bit) in OPTIONS {
            if !self.can_have(name) {
                if has(name) {
                    return Err(format!("this type of field cannot have '{name}'"));
                }
                continue;
            }
            self.put_flags(place, bit, if has(name) { bit } else { 0 });
        }
        if has("own control in browsers") {
            if has("applet in browsers") {
                return Err("a browser shows either an applet or its own control".into());
            }
            self.put_flags(Second, APPLET, APPLET);
        }
        self.set_multiple(has(SEVERAL))?;
        let kind = word(&self.head, KIND);
        match kind {
            RICH_TEXT | MIME => put_word(&mut self.head, KIND, if has(AS_MIME) { MIME } else { 1 }),
            _ if has(AS_MIME) => return Err(format!("'{AS_MIME}' is only for rich text")),
            _ => {}
        }
        let old = self.flags(Head) & NEW_VALUES;
        match (has(NEW), old) {
            (true, NEW_VALUES) => {}
            (true, _) if !self.can_have(NEW) => {
                return Err(format!("'{NEW}' is only for fields with names or choices"));
            }
            (true, 0) => self.put_flags(Head, NEW_VALUES, NEW_VALUES),
            (true, _) => return Err(no_new_values()),
            (false, NEW_VALUES) if self.can_have(NEW) => self.put_flags(Head, NEW_VALUES, 0),
            (false, _) => {}
        }
        Ok(())
    }

    /// Let the field have several values or one.
    pub fn set_multiple(&mut self, is_multiple: bool) -> Result<(), String> {
        if is_multiple == self.is_multiple() {
            return Ok(());
        }
        let kind = word(&self.head, KIND);
        let new = match (is_multiple, kind & !1) {
            // Only text can have several values.
            (true, AUTHORS) => {
                self.put_flags(Head, HAS_AUTHORS, HAS_AUTHORS);
                TEXT | 1
            }
            (true, NUMBER | TIME | TEXT) => kind | 1,
            (true, _) => return Err(format!("this type of field cannot have '{SEVERAL}'")),
            (false, _) if self.flags(Head) & HAS_AUTHORS != 0 => {
                self.put_flags(Head, HAS_AUTHORS, 0);
                AUTHORS
            }
            (false, _) => kind & !1,
        };
        put_word(&mut self.head, KIND, new);
        if is_multiple && word(&self.head, SEPARATORS) & 0x0FFF == 0 {
            let usual = self.usual_separators();
            put_word(&mut self.head, SEPARATORS, usual);
        }
        Ok(())
    }

    /// Those that Notes gives to a field that gets several values.
    fn usual_separators(&self) -> u16 {
        match self.has_names() || self.has_choices() {
            true => 0x2002,
            false => 0x3006,
        }
    }

    /// Make it a field with a special type that has a flag, such as `password`, or one
    /// without.
    pub fn set_special_type(&mut self, name: &str) {
        let bit = match name {
            "password" => PASSWORD,
            "time zone" => TIME_ZONE,
            "color" => COLOR,
            _ => 0,
        };
        self.put_flags(Second, PASSWORD | TIME_ZONE | COLOR, bit);
    }

    /// Remove what only fields with choices have, if its type is another one now.
    pub fn forget_choices(&mut self) {
        let is_refresh = |o: &&(&str, Flags, u32)| {
            ["refresh on change", "refresh choices", "no button"].contains(&o.0)
        };
        let border = self.border();
        for (_, place, bit) in OPTIONS.iter().filter(is_refresh) {
            self.put_flags(*place, *bit, 0);
        }
        self.put_flags(First, COMBO_BOX | LIST_BOX | COLUMNS | BORDER, 0);
        self.put_flags(Second, COMBO_BORDER, 0);
        self.put_flags(Head, HAS_CHOICES | NEW_VALUES, 0);
        if self.has_control() {
            self.put_border(border);
        }
    }

    /// Change several properties, given with their new values. A combo box, list box,
    /// color field or time zone field gets a control of the usual size if it has none.
    pub fn set_all(&mut self, changes: &[(String, String)]) -> Result<(), String> {
        let find = |key: &str| changes.iter().find(|c| c.0 == key);
        let is_new = |c: &&(String, String)| !split(&c.1).contains(&NEW);
        if self.can_have(NEW) && self.flags(Head) & NEW_VALUES == NEW_VALUES {
            // Before it is shown in a way that cannot have it.
            if find("options").filter(is_new).is_some() {
                self.put_flags(Head, NEW_VALUES, 0);
            }
        }
        let first = ["control", "shown as", "options"];
        let ordered = first.iter().filter_map(|key| find(key));
        let others = changes.iter().filter(|c| !first.contains(&&c.0[..]));
        for (key, value) in ordered.chain(others) {
            self.set(key, value)?;
        }
        // Without a control, Notes shows a combo box or list box as check boxes, and a
        // color or time zone field as text without a choice.
        if let Some(control) = self.usual_control().filter(|_| !self.has_control()) {
            self.set_control(control)?;
        }
        Ok(())
    }

    /// Whether the field has a list or formula with choices.
    pub fn is_choice(&self) -> bool {
        self.has_choices()
    }

    /// The number of the way in which choices are shown.
    fn choices_look(&self) -> usize {
        let (head, first) = (self.flags(Head) & NEW_VALUES, self.flags(First));
        match head {
            CHECK_BOXES => 1,
            RADIO_BUTTONS => 2,
            _ if first & COMBO_BOX != 0 => 3,
            _ if first & LIST_BOX != 0 => 4,
            _ => 0,
        }
    }

    /// The control of a combo box, list box, color field or time zone field, which
    /// Designer never stores without one.
    fn usual_control(&self) -> Option<&'static str> {
        if ["color", "time zone"].contains(&self.data_type()) {
            return Some(PICKER_CONTROL);
        }
        let is_box = self.has_choices() && [3, 4].contains(&self.choices_look());
        is_box.then_some(USUAL_CONTROL)
    }

    /// The number of the border in [`BORDERS`], if it is not the usual one.
    fn border(&self) -> Option<usize> {
        let first = (self.flags(First) & BORDER) >> 28;
        match (self.has_choices(), self.choices_look()) {
            (true, 3) => match self.flags(Second) & COMBO_BORDER {
                0x0040_0000 => Some(1),
                0x0020_0000 => Some(2),
                _ => None,
            },
            (true, 0) if !self.has_control() => None,
            _ if self.has_plain_border() => [None, Some(0), Some(2), None][first as usize],
            _ => [None, Some(1), Some(2), None][first as usize],
        }
    }

    /// Whether the usual border is a single line. That of choices without a control, and of
    /// each combo box, is inset.
    fn has_plain_border(&self) -> bool {
        !self.has_choices() || self.has_control() && self.choices_look() != 3
    }

    fn put_border(&mut self, border: Option<usize>) {
        let is_combo = self.has_choices() && self.choices_look() == 3;
        let place = if is_combo { Second } else { First };
        let mask = if is_combo { COMBO_BORDER } else { BORDER };
        let usual = usize::from(self.has_plain_border());
        let value = match (is_combo, border.filter(|b| *b != usual)) {
            (_, None) => 0,
            (true, Some(2)) => 0x0020_0000,
            (true, _) => 0x0040_0000,
            (false, Some(2)) => 0x2000_0000,
            (false, _) => 0x1000_0000,
        };
        self.put_flags(place, mask, value);
    }

    fn shown_as(&self) -> Vec<String> {
        let mut out = vec![SHOWN_AS[self.choices_look()].to_owned()];
        let columns = ((self.flags(First) & COLUMNS) >> COLUMNS_AT) + 1;
        if columns > 1 {
            out.push(format!("{columns} columns"));
        }
        out.extend(self.border().map(|b| BORDERS[b].to_owned()));
        out
    }

    fn set_shown_as(&mut self, value: &str) -> Result<(), String> {
        let value = if value.is_empty() { DIALOG_LIST } else { value };
        let parts = split(value);
        let look = SHOWN_AS.iter().position(|s| *s == parts[0]);
        let look = look.ok_or_else(|| {
            let known = choices(SHOWN_AS.into_iter());
            format!("choices can be shown as {known}, not as '{}'", parts[0])
        })?;
        let (mut columns, mut border) = (None, None);
        for part in &parts[1..] {
            let count = count_of(part, " columns").or(count_of(part, " column"));
            let is_new = if let Some(count) = count {
                if !(1..=8).contains(&count) {
                    return Err("choices can have 1 to 8 columns".into());
                }
                columns.replace(count).is_none()
            } else if let Some(found) = BORDERS.iter().position(|b| b == part) {
                border.replace(found).is_none()
            } else {
                return Err(format!(
                    "'{part}' is not known for choices; possible are '2 columns' and {}",
                    choices(BORDERS.into_iter())
                ));
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        if look == 0 && border.is_some() && !self.has_control() {
            return Err("a dialog list only has a border together with a line 'control:'".into());
        }
        let has_new_values = self.flags(Head) & NEW_VALUES == NEW_VALUES;
        let head = match look {
            1 | 2 if has_new_values => return Err(no_new_values()),
            1 => CHECK_BOXES,
            2 => RADIO_BUTTONS,
            _ if has_new_values => NEW_VALUES,
            _ => 0,
        };
        self.put_flags(First, BORDER, 0);
        self.put_flags(Second, COMBO_BORDER, 0);
        self.put_flags(Head, NEW_VALUES, head);
        let first = [0, 0, 0, COMBO_BOX, LIST_BOX][look];
        self.put_flags(First, COMBO_BOX | LIST_BOX, first);
        let columns = u32::from(columns.unwrap_or(1) - 1) << COLUMNS_AT;
        self.put_flags(First, COLUMNS, columns);
        self.put_border(border);
        Ok(())
    }

    fn control_parts(&self) -> Vec<String> {
        let flags = word(&self.control, 4);
        let more = self.flags(Second);
        let mut out = Vec::new();
        let characters = self.format.get(CHARACTERS).map_or(0, |f| f & 1);
        out.push(match flags & PERCENT_WIDE {
            0 if characters != 0 => {
                format!("{} characters wide", word(&self.format, CHARACTERS + 2))
            }
            0 => format!("{} wide", twips_text(word(&self.control, 6))),
            _ => format!("{}% wide", word(&self.control, 18)),
        });
        if word(&self.control, 8) != 0 {
            out.push(format!("{} high", twips_text(word(&self.control, 8))));
        }
        for (has, name) in [
            (more & GROWS != 0, "grows"),
            (
                more & (AS_HIGH_AS_FONT | GROWS) == AS_HIGH_AS_FONT,
                "as high as the font",
            ),
            (dword(&self.control, 0) & 1 != 0, "several lines"),
            (flags & ALIGNED != 0, "aligned with the text"),
        ] {
            if has {
                out.push(name.to_owned());
            }
        }
        if !self.has_choices() {
            out.extend(self.border().map(|b| BORDERS[b].to_owned()));
        }
        if let Some([flags, _, red, green, blue, ..]) = self.colors.get(1).map(|c| &c[..]) {
            if flags & 8 == 0 {
                let color = color_text(Some([*red, *green, *blue]));
                out.push(format!("background {color}"));
            }
        }
        out
    }

    fn set_control(&mut self, value: &str) -> Result<(), String> {
        // With a control, another border can be the usual one.
        let shown = self.border();
        let mask = HAS_CONTROL | GROWS | AS_HIGH_AS_FONT | AS_WIDE_AS_FONT;
        if value.is_empty() {
            if !self.has_choices() {
                self.put_flags(First, BORDER, 0);
            }
            self.put_flags(Second, mask, 0);
            self.control.clear();
            if self.has_choices() {
                self.put_border(shown);
            }
            self.colors.truncate(1);
            let usual = self.text_color();
            self.colors.retain(|c| *c != usual);
            self.put_characters(None);
            return Ok(());
        }
        let mut control = self.control.clone();
        control.resize(control.len().max(CONTROL_SIZE), 0);
        let (mut width, mut height, mut border, mut background) = (None, None, None, None);
        let (mut more, mut style, mut aligned) = (HAS_CONTROL, 0, 0);
        for part in split(value) {
            let mut add = |bit: u32| {
                let is_new = more & bit == 0;
                more |= bit;
                is_new
            };
            let is_new = if let Some(text) = part.strip_suffix(" wide") {
                let (flags, twips, percent, count) = if let Some(n) = count_of(text, "%") {
                    (PERCENT_WIDE, INCH, n, None)
                } else if let Some(n) = count_of(text, " characters") {
                    (0, INCH, 100, Some(n))
                } else {
                    (0, size(text)?, 100, None)
                };
                width.replace((flags, twips, percent, count)).is_none()
            } else if let Some(text) = part.strip_suffix(" high") {
                height.replace(size(text)?).is_none()
            } else if let Some(color) = part.strip_prefix("background ") {
                let color = parse_color(color).ok_or_else(|| {
                    format!("'{color}' is no color; use a name such as 'white', or '#f0f0f0'")
                })?;
                background.replace(color).is_none()
            } else if let Some(found) = BORDERS.iter().position(|b| *b == part) {
                if self.has_choices() {
                    return Err("the border of choices belongs to 'shown as'".into());
                }
                border.replace(found).is_none()
            } else {
                match part {
                    "grows" => add(GROWS),
                    "as high as the font" => add(AS_HIGH_AS_FONT),
                    "several lines" => std::mem::replace(&mut style, 1) == 0,
                    "aligned with the text" => std::mem::replace(&mut aligned, ALIGNED) == 0,
                    _ => {
                        return Err(format!(
                            "'{part}' is not known for a control; an example is '5cm wide, 1cm \
                             high, grows, several lines, aligned with the text, no border, \
                             background white'"
                        ))
                    }
                }
            };
            if !is_new {
                return Err(format!("'{part}' does not fit the others"));
            }
        }
        if more & GROWS != 0 && more & AS_HIGH_AS_FONT != 0 {
            return Err("a control either grows or is as high as the font".into());
        }
        let (flags, twips, percent, characters) = width.unwrap_or((0, INCH, 100, None));
        put_dword(&mut control, 0, dword(&self.control, 0) & !1 | style);
        if style != 0 {
            control[3] |= 0x80;
        }
        let others = word(&control, 4) & !(PERCENT_WIDE | ALIGNED);
        put_word(&mut control, 4, others | flags | aligned);
        put_word(&mut control, 6, twips);
        put_word(&mut control, 8, height.unwrap_or(0));
        put_word(&mut control, 18, percent);
        self.control = control;
        self.put_flags(Second, mask, more);
        self.put_characters(characters);
        self.put_border(if self.has_choices() { shown } else { border });
        if self.colors.is_empty() {
            // The first one is that of the text.
            self.colors.push(self.text_color());
        }
        self.colors.truncate(1);
        self.colors.push(match background.flatten() {
            Some([red, green, blue]) => vec![1, 0, red, green, blue, 0],
            None => SYSTEM_BACKGROUND.to_vec(),
        });
        Ok(())
    }

    /// The record with the color that the font of the field has anyway.
    fn text_color(&self) -> Vec<u8> {
        match color_by_number(self.head[FONT_COLOR].into()) {
            Some([red, green, blue]) => vec![1, 0, red, green, blue, 0],
            None => SYSTEM.to_vec(),
        }
    }

    /// The width in characters.
    fn put_characters(&mut self, count: Option<u16>) {
        if self.format.len() < FORMAT_SIZE {
            if count.is_none() {
                return;
            }
            self.format.resize(FORMAT_SIZE, 0);
        }
        self.format[CHARACTERS] = self.format[CHARACTERS] & !1 | u8::from(count.is_some());
        put_word(&mut self.format, CHARACTERS + 2, count.unwrap_or(0));
    }

    /// The texts of the format: four for numbers, a file name, four for dates, and
    /// what comes behind them.
    fn format_texts(&self) -> Option<(Vec<Vec<u8>>, Vec<u8>)> {
        let head = self.format.get(..FORMAT_SIZE)?;
        let sizes = NUMBER_TEXTS.iter().map(|at| dword(head, *at) as usize);
        let sizes = sizes.chain([usize::from(word(head, FILE_SIZE))]);
        let dates = DATE_SEPARATORS..DATE_SEPARATORS + 4;
        let sizes = sizes.chain(dates.map(|at| usize::from(head[at])));
        let mut at = FORMAT_SIZE;
        let mut out = Vec::new();
        for size in sizes {
            out.push(self.format.get(at..at.checked_add(size)?)?.to_vec());
            at += size;
        }
        Some((out, self.format[at..].to_vec()))
    }

    fn put_format_texts(&mut self, texts: &[Vec<u8>], rest: &[u8]) {
        self.format.truncate(FORMAT_SIZE);
        for (at, text) in NUMBER_TEXTS.iter().zip(texts) {
            put_dword(&mut self.format, *at, text.len() as u32);
        }
        for (i, text) in texts[5..].iter().enumerate() {
            self.format[DATE_SEPARATORS + i] = text.len() as u8;
        }
        self.format.extend(texts.concat());
        self.format.extend(rest);
    }

    /// The block for numbers, as columns have it.
    fn own_numbers(&self) -> Option<Vec<u8>> {
        let (texts, _) = self.format_texts()?;
        let mut out = vec![0x59, 0x43];
        out.extend(&self.head[NUMBERS..NUMBERS + 4]);
        out.extend(&self.format[..35]);
        out.resize(NUMBERS_SIZE, 0);
        // Texts for the sign of negative numbers are not known.
        out[33] = texts[3].len() as u8;
        out.extend([&texts[0][..], &texts[1], &texts[3]].concat());
        Some(out)
    }

    fn numbers_text(&self) -> Option<String> {
        let basic = self.head[NUMBERS..NUMBERS + 4].try_into().ok()?;
        numbers_text(basic, self.own_numbers().as_deref())
    }

    fn set_numbers(&mut self, value: &str) -> Result<(), String> {
        let value = if value.is_empty() { "general" } else { value };
        let (basic, own) = parse_numbers(value)?;
        let (mut texts, rest) = self.known_format()?;
        self.head[NUMBERS..NUMBERS + 4].copy_from_slice(&basic);
        self.format[..2].copy_from_slice(&own[6..8]);
        self.format[24..35].copy_from_slice(&own[30..41]);
        let mut at = NUMBERS_SIZE;
        for (text, size) in [(0, 8), (1, 12), (3, 33)] {
            let end = at + usize::from(own[size]);
            let new = own[at..end].iter().copied().filter(|b| *b != 0);
            texts[text] = new.collect();
            at = end;
        }
        texts[2].clear();
        self.put_format_texts(&texts, &rest);
        Ok(())
    }

    /// The texts of the format, which gets its usual size.
    fn known_format(&mut self) -> Result<(Vec<Vec<u8>>, Vec<u8>), String> {
        if self.format.len() < FORMAT_SIZE {
            self.format.resize(FORMAT_SIZE, 0);
        }
        let unknown = "the format of the field is not readable";
        Ok(self.format_texts().ok_or(unknown)?)
    }

    fn dates_text(&self) -> String {
        let basic = self.head[DATES..DATES + 4].try_into();
        let basic = basic.unwrap_or(LEFT_TO_THE_USER);
        let own = self
            .format_texts()
            .filter(|_| self.format[44..48] != [0; 4]);
        let own = own.map(|(texts, _)| {
            let mut out = vec![0x58, 0x43];
            out.extend(&self.format[FORMAT_DATES]);
            out.resize(DATES_SIZE, 0);
            // Only columns say again that the format is an own one.
            out[23] = out[2];
            out.extend(texts[5..].concat());
            out
        });
        let text = dates_text(basic, own.as_deref());
        text.unwrap_or_else(|| "year month day, hours minutes seconds".into())
    }

    fn set_dates(&mut self, value: &str) -> Result<(), String> {
        let (basic, own) = parse_dates(value)?;
        let (mut texts, rest) = self.known_format()?;
        self.head[DATES..DATES + 4].copy_from_slice(&basic);
        self.format[FORMAT_DATES].copy_from_slice(&own[2..27]);
        self.format[64] = 0;
        let mut at = DATES_SIZE;
        for (i, text) in texts[5..].iter_mut().enumerate() {
            let end = at + usize::from(own[15 + i]);
            *text = own[at..end].to_vec();
            at = end;
        }
        self.put_format_texts(&texts, &rest);
        Ok(())
    }

    fn chosen_from(&self) -> Option<String> {
        let sizes = [10, 12].map(|at| usize::from(word(&self.more, at)));
        match word(&self.more, HELPER) {
            1 => Some(ADDRESS_BOOK.into()),
            2 => Some(ACCESS_LIST.into()),
            3 => {
                let database = self.more.get(MORE_SIZE..MORE_SIZE + sizes[0])?;
                let view = &self.more[MORE_SIZE + sizes[0]..];
                let view = view.get(..sizes[1])?;
                let column = word(&self.more, 14);
                let mut out = format!("view \"{}\", column {column}", text_of(view));
                if !database.is_empty() {
                    out += &format!(", database \"{}\"", text_of(database));
                }
                Some(out)
            }
            _ => None,
        }
    }

    fn set_chosen_from(&mut self, value: &str) -> Result<(), String> {
        let (mut view, mut database, mut column) = (None, None, None);
        let helper = match value {
            "" => 0,
            ADDRESS_BOOK => 1,
            ACCESS_LIST => 2,
            value => {
                for part in split(value) {
                    let is_new = if let Some(name) = quoted(part, "view") {
                        view.replace(name).is_none()
                    } else if let Some(name) = quoted(part, "database") {
                        database.replace(name).is_none()
                    } else if let Some(number) = part.strip_prefix("column ") {
                        let number = number.parse::<u16>().ok().filter(|n| *n > 0);
                        let number = number.ok_or("the column is a number from 1")?;
                        column.replace(number).is_none()
                    } else {
                        return Err(format!(
                            "'{part}' is not known here; possible are '{ADDRESS_BOOK}', \
                             '{ACCESS_LIST}' and 'view \"Customers\", column 1'"
                        ));
                    };
                    if !is_new {
                        return Err(format!("'{part}' does not fit the others"));
                    }
                }
                view.ok_or("the view is missing, as in 'view \"Customers\", column 1'")?;
                3
            }
        };
        let texts = [database, view].map(|t| encode_lmbcs(t.unwrap_or_default()));
        let old = [10, 12].map(|at| usize::from(word(&self.more, at)));
        let tail = self.more.get(MORE_SIZE + old[0] + old[1]..);
        let tail = tail.unwrap_or_default().to_vec();
        if helper == 0 && self.more.is_empty() {
            return Ok(());
        }
        let more = self.more_mut();
        more.truncate(MORE_SIZE);
        put_word(more, HELPER, helper);
        put_word(more, 10, texts[0].len() as u16);
        put_word(more, 12, texts[1].len() as u16);
        put_word(more, 14, if helper == 3 { column.unwrap_or(1) } else { 0 });
        more.extend(texts.concat());
        more.extend(tail);
        Ok(())
    }

    fn set_hint(&mut self, value: &str) -> Result<(), String> {
        if value.is_empty() {
            self.hint.clear();
            return Ok(());
        }
        let text = encode_lmbcs(value);
        let size = u16::try_from(text.len()).map_err(|_| "the hint is too long")?;
        self.hint.resize(HINT_SIZE, 0);
        put_word(&mut self.hint, 0, size);
        self.hint.extend(text);
        // Notes only shows it if there is a record with more flags.
        self.more_mut();
        Ok(())
    }

    /// The five texts for HTML, and what comes behind them.
    fn html_texts(&self) -> Option<([&[u8]; 5], &[u8])> {
        let mut at = HTML_SIZE;
        let mut out: [&[u8]; 5] = [&[]; 5];
        for (i, text) in out.iter_mut().enumerate() {
            let end = at + usize::from(word(&self.html, 2 * i));
            *text = self.html.get(at..end)?;
            at = end;
        }
        Some((out, &self.html[at..]))
    }

    fn set_html(&mut self, index: usize, value: &str) -> Result<(), String> {
        if self.html.is_empty() {
            self.html.resize(HTML_SIZE, 0);
        }
        let texts = self.html_texts();
        let (mut texts, rest) = texts.ok_or("the HTML attributes are not readable")?;
        let new = encode_lmbcs(value);
        texts[index] = &new;
        let mut html = self.html[..HTML_SIZE].to_vec();
        for (i, text) in texts.iter().enumerate() {
            let size = u16::try_from(text.len()).map_err(|_| "this text is too long")?;
            put_word(&mut html, 2 * i, size);
        }
        html.extend(texts.concat());
        html.extend(rest);
        if html.iter().all(|b| *b == 0) {
            html.clear();
        }
        self.html = html;
        Ok(())
    }
}

fn separator(name: &str) -> Result<usize, String> {
    let found = SEPARATOR_NAMES.iter().position(|n| *n == name);
    found.ok_or_else(|| {
        let known = choices(SEPARATOR_NAMES.into_iter().chain([NO_SEPARATOR]));
        format!("'{name}' is no separator; possible are {known}")
    })
}

/// A size such as `5cm`.
fn size(text: &str) -> Result<u16, String> {
    let twips = text.strip_suffix("cm").and_then(parse_twips);
    twips.ok_or_else(|| format!("'{text}' is no size; an example is '5cm'"))
}

fn no_new_values() -> String {
    format!("check boxes and radio buttons cannot have the option '{NEW}'")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(kind: u16, flags: u16) -> FieldLook {
        let mut look = FieldLook {
            head: vec![0; 32],
            format: vec![0; FORMAT_SIZE],
            ..FieldLook::default()
        };
        put_word(&mut look.head, 0, 0x8A | flags);
        put_word(&mut look.head, KIND, kind);
        look
    }

    /// Set each value, see that it is shown, and remove it again.
    fn check(look: &FieldLook, values: &[(&str, &str)]) {
        for (key, value) in values {
            let mut new = look.clone();
            new.set(key, value).unwrap();
            assert_eq!(new.get(key).as_deref(), Some(*value), "{key}");
            assert_eq!(new.data_type(), look.data_type());
            new.set(key, "").unwrap();
            assert_eq!(new.get(key), look.get(key), "{key}");
            // Setting the same again changes nothing.
            new.set(key, value).unwrap();
            let same = new.clone();
            new.set(key, value).unwrap();
            assert!(new == same, "{key}: {value}");
        }
    }

    #[test]
    fn properties_are_set_and_removed() {
        let text = look(TEXT, 0);
        check(
            &text,
            &[
                ("hint", "Please enter"),
                ("options", "several values"),
                ("options", "initial focus, only for editors, encrypted"),
                ("options", "applet in browsers"),
                ("options", "own control in browsers"),
                ("control", "2.54cm wide"),
                ("control", "50% wide, 1cm high, grows, several lines"),
                ("control", "30 characters wide, as high as the font"),
                ("control", "5cm wide, aligned with the text, inset border"),
                ("control", "5cm wide, no border, background light gray"),
                ("tab order", "7"),
                ("HTML id", "a"),
                ("HTML attributes", "size=\"5\""),
            ],
        );
        check(
            &look(TEXT, HAS_CHOICES as u16),
            &[
                ("options", "new values, refresh on change, no button"),
                ("shown as", "check boxes, 3 columns, single border"),
                ("shown as", "combo box, no border"),
                ("shown as", "list box, single border"),
                ("chosen from", "access control list"),
                (
                    "chosen from",
                    "view \"By name\", column 2, database \"names.nsf\"",
                ),
            ],
        );
        check(
            &look(NUMBER, 0),
            &[
                (
                    "numbers",
                    "currency, 2 decimals, currency \"EUR\", currency behind",
                ),
                ("numbers", "general, percent"),
            ],
        );
        let mut time = look(TIME, 0);
        time.set_dates(DATE).unwrap();
        check(
            &time,
            &[
                ("dates", "year month day, hours minutes, time zone"),
                ("dates", "date, 24 hours, format \"www DD.MM.YYYY hh:mm\""),
            ],
        );
    }

    #[test]
    fn formulas_and_unknown_flags_stay() {
        let mut look = look(TEXT, 0);
        // A formula for HTML attributes.
        look.more = vec![0; 16];
        look.more[4] = HTML_FORMULA as u8;
        look.more.extend([2, 0, 0, 0, 7, 8]);
        look.format[72] = 1;
        look.format.push(9);
        look.set("chosen from", "address book").unwrap_err();
        put_word(&mut look.head, 0, 0x8A | HAS_NAMES as u16);
        look.set("chosen from", "view \"V\", column 3").unwrap();
        look.set("options", "names while typing").unwrap();
        look.set("control", "4cm wide").unwrap();
        assert_eq!(FieldLook::html_formula(&look.more), Some(&[7, 8][..]));
        assert_eq!(look.format[72..], [1, 0, 0, 0, 9]);
    }

    #[test]
    fn authors_and_new_values_are_special() {
        let mut authors = look(AUTHORS, HAS_NAMES as u16);
        authors.set("options", "several values").unwrap();
        assert_eq!(word(&authors.head, KIND), TEXT | 1);
        assert_eq!(authors.data_type(), "authors");
        assert_eq!(authors.get("typed separators").as_deref(), Some("comma"));
        authors.set("options", "").unwrap();
        assert_eq!(word(&authors.head, KIND), AUTHORS);

        let mut list = look(TEXT, HAS_CHOICES as u16);
        list.set("options", NEW).unwrap();
        assert!(list.clone().set("shown as", "check boxes").is_err());
        let changes = [("options", ""), ("shown as", "check boxes")];
        let changes = changes.map(|(a, b)| (a.to_owned(), b.to_owned()));
        list.set_all(&changes).unwrap();
        assert_eq!(list.get("shown as").as_deref(), Some("check boxes"));
        let changes = [("options", NEW), ("shown as", "list box")];
        let changes = changes.map(|(a, b)| (a.to_owned(), b.to_owned()));
        list.set_all(&changes).unwrap();
        assert_eq!(list.get("options").as_deref(), Some(NEW));
    }

    #[test]
    fn combo_boxes_and_list_boxes_get_a_control() {
        let set = |look: &mut FieldLook, changes: &[(&str, &str)]| {
            let changes = changes.iter().map(|c| (c.0.to_owned(), c.1.to_owned()));
            look.set_all(&changes.collect::<Vec<_>>()).unwrap();
        };
        for shown in ["combo box", "list box", "combo box, no border"] {
            let mut list = look(TEXT, HAS_CHOICES as u16);
            set(&mut list, &[("shown as", shown)]);
            assert_eq!(list.get("shown as").as_deref(), Some(shown));
            assert_eq!(list.get("control").as_deref(), Some(USUAL_CONTROL));
            assert_eq!(word(&list.control, 6), INCH);
            assert_eq!(word(&list.control, 8), INCH / 4);
            assert_eq!(list.control.len(), CONTROL_SIZE);
            // Its own size stays, and without one it is the usual one again.
            set(&mut list, &[("control", "5cm wide")]);
            assert_eq!(list.get("control").as_deref(), Some("5cm wide"));
            set(&mut list, &[("hint", "Please choose")]);
            assert_eq!(list.get("control").as_deref(), Some("5cm wide"));
            set(&mut list, &[("control", "")]);
            assert_eq!(list.get("control").as_deref(), Some(USUAL_CONTROL));
            assert_eq!(list.get("shown as").as_deref(), Some(shown));
        }
        // One without a control, from an older version, gets it with the next change.
        let mut old = look(TEXT, HAS_CHOICES as u16);
        old.set("shown as", "combo box").unwrap();
        assert_eq!(old.get("control"), None);
        set(&mut old, &[("tab order", "2")]);
        assert_eq!(old.get("control").as_deref(), Some(USUAL_CONTROL));

        for shown in ["dialog list", "check boxes", "radio buttons"] {
            let mut list = look(TEXT, HAS_CHOICES as u16);
            set(&mut list, &[("shown as", shown)]);
            assert_eq!(list.get("control"), None, "{shown}");
        }
        let mut text = look(TEXT, 0);
        set(&mut text, &[("tab order", "2")]);
        assert_eq!(text.get("control"), None);
    }

    #[test]
    fn color_and_time_zone_fields_get_a_control() {
        let set = |look: &mut FieldLook, key: &str, value: &str| {
            look.set_all(&[(key.to_owned(), value.to_owned())]).unwrap();
        };
        for name in ["color", "time zone"] {
            let mut field = look(TEXT, 0);
            field.set_special_type(name);
            assert_eq!(field.data_type(), name);
            field.set_all(&[]).unwrap();
            assert_eq!(field.get("control").as_deref(), Some(PICKER_CONTROL));
            // Byte by byte as in the templates.
            assert_eq!(field.control[..10], [1, 0, 0, 0x80, 0, 0, 0xA0, 5, 0x20, 1]);
            // Its own size stays, and without one it is the usual one again.
            set(&mut field, "control", "5cm wide");
            set(&mut field, "hint", "Please choose");
            assert_eq!(field.get("control").as_deref(), Some("5cm wide"));
            set(&mut field, "control", "");
            assert_eq!(field.get("control").as_deref(), Some(PICKER_CONTROL));
        }
        let mut password = look(TEXT, 0);
        password.set_special_type("password");
        password.set_all(&[]).unwrap();
        assert_eq!(password.get("control"), None);
    }

    #[test]
    fn a_currency_of_its_own_is_used() {
        let mut number = look(NUMBER, 0);
        let text = "currency, 2 decimals, thousands separators, currency \"EUR\", \
                    currency behind, currency with space";
        number.set("numbers", text).unwrap();
        // Notes only uses the currency if the format is an own one.
        assert_eq!(number.format[0], 1);
        assert_eq!(number.format[24..28], [1, 1, 3, 3]);
        assert_eq!(number.format[FORMAT_SIZE..], *b"EUR");
        assert_eq!(number.get("numbers").as_deref(), Some(text));
        number.set("numbers", "currency, 2 decimals").unwrap();
        assert_eq!(number.format[0], 0);
        assert_eq!(number.format[24..28], [0; 4]);
    }

    #[test]
    fn mistakes_are_explained() {
        for (key, value, expected) in [
            ("color", "red", "is no property of a field"),
            ("options", "several", "is no option of a field"),
            ("options", "signed, signed", "is there twice"),
            (
                "options",
                "new values",
                "only for fields with names or choices",
            ),
            ("options", "stored as MIME", "only for rich text"),
            ("control", "wide", "is not known for a control"),
            ("control", "5 wide", "'5' is no size"),
            ("control", "5cm wide, 4cm wide", "does not fit the others"),
            ("typed separators", "comma", "needs the option"),
            ("numbers", "fixed", "only for fields with numbers"),
            ("tab order", "first", "is a number"),
        ] {
            let error = look(TEXT, 0).set(key, value).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
        let mut list = look(TEXT, HAS_CHOICES as u16);
        let error = list.set("shown as", "dialog list, no border").unwrap_err();
        assert!(error.contains("only has a border together with"), "{error}");
        list.set("control", "5cm wide").unwrap();
        list.set("shown as", "dialog list, no border").unwrap();
    }
}

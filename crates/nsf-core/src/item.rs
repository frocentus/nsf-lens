//! Note item descriptors and summary values.

use std::sync::OnceLock;

use crate::cx::decompress_cx;
use crate::formula::{Formula, Locale};
use crate::lmbcs::{decode_lmbcs, try_decode_lmbcs};
use crate::reader::{u16_at, u32_at};
use crate::time::{TimeEntry, Timedate};

pub const ITEM_DESCRIPTOR_LEN: usize = 8;
pub const ITEM_SUMMARY: u16 = 0x0004;
/// The item is to be sealed when its note is encrypted. Says nothing about
/// whether it is encrypted; see [`ITEM_SEALED`].
pub const ITEM_SEAL: u16 = 0x0002;
/// The value, or the object it points to, is encrypted. Not in the C API;
/// observed on every item that Notes sealed and on no other.
pub const ITEM_SEALED: u16 = 0x0010;
/// A field of the type Authors.
pub(crate) const ITEM_AUTHORS: u16 = 0x0020;
const ITEM_NAMES: u16 = 0x0040;
const ITEM_READERS: u16 = 0x0400;

/// What the names of users and groups in a field are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    Names,
    /// Only they, and those in the other fields for it, may read the document.
    Readers,
    /// They may change the document with the access of an author.
    Authors,
}

impl NameKind {
    /// The bits of all kinds.
    pub const MASK: u16 = ITEM_NAMES | ITEM_READERS | ITEM_AUTHORS;

    /// The bits among the properties of an item, as the client sets them:
    /// readers and authors are names as well.
    pub fn flags(self) -> u16 {
        match self {
            Self::Names => ITEM_NAMES,
            Self::Readers => ITEM_NAMES | ITEM_READERS,
            Self::Authors => ITEM_NAMES | ITEM_AUTHORS,
        }
    }

    /// The kind of an item with these properties.
    pub fn of(type_flags: u16) -> Option<Self> {
        match type_flags {
            f if f & ITEM_READERS != 0 => Some(Self::Readers),
            f if f & ITEM_AUTHORS != 0 => Some(Self::Authors),
            f if f & ITEM_NAMES != 0 => Some(Self::Names),
            _ => None,
        }
    }
}
/// The value is bare data of the UNK-declared kind instead of carrying a type word.
pub const ITEM_NO_TYPE_WORD: u16 = 0x0008;
pub const ITEM_PLACEHOLDER: u16 = 0x0100;
/// The value is stored compressed: type word (unless `ITEM_NO_TYPE_WORD`), `u32`
/// original size including that type word, CX stream. Not in the C API.
pub const ITEM_COMPRESSED: u16 = 0x8000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    TextList,
    Rfc822Text,
    Number,
    NumberRange,
    Time,
    TimeRange,
    Formula,
    RichText,
    Object,
    Html,
    MimePart,
    NoteRefList,
    NoteLinkList,
    Unknown,
}

impl FieldKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::TextList => "Text list",
            Self::Rfc822Text => "RFC822 text",
            Self::Number => "Number",
            Self::NumberRange => "Number range",
            Self::Time => "Time",
            Self::TimeRange => "Time range",
            Self::Formula => "Formula",
            Self::RichText => "Rich text",
            Self::Object => "Attachment/object",
            Self::Html => "HTML",
            Self::MimePart => "MIME part",
            Self::NoteRefList => "Note reference list",
            Self::NoteLinkList => "Doc link list",
            Self::Unknown => "Unknown",
        }
    }

    /// The kind of fields with this data type of Notes.
    pub fn from_type_word(word: u16) -> Option<Self> {
        Some(match word {
            0x0001 => Self::RichText,
            0x0003 => Self::Object,
            0x0004 => Self::NoteRefList,
            0x0007 => Self::NoteLinkList,
            0x0015 => Self::Html,
            0x0019 => Self::MimePart,
            0x0300 => Self::Number,
            0x0301 => Self::NumberRange,
            0x0400 => Self::Time,
            0x0401 => Self::TimeRange,
            0x0500 => Self::Text,
            0x0501 => Self::TextList,
            0x0502 => Self::Rfc822Text,
            0x0600 | 0x0601 => Self::Formula,
            _ => return None,
        })
    }
}

/// Interpret the UNK table's `(item_class, item_type)` bytes.
pub fn field_kind(item_class: u8, item_type: u8) -> FieldKind {
    match item_class {
        0x05 => match item_type {
            0x01 => FieldKind::TextList,
            0x02 => FieldKind::Rfc822Text,
            _ => FieldKind::Text,
        },
        0x03 => match item_type {
            0x01 => FieldKind::NumberRange,
            _ => FieldKind::Number,
        },
        0x04 => match item_type {
            0x01 => FieldKind::TimeRange,
            _ => FieldKind::Time,
        },
        0x06 => FieldKind::Formula,
        0x00 => match item_type {
            0x01 => FieldKind::RichText,
            0x03 => FieldKind::Object,
            0x04 => FieldKind::NoteRefList,
            0x07 => FieldKind::NoteLinkList,
            0x15 => FieldKind::Html,
            0x19 => FieldKind::MimePart,
            _ => FieldKind::Unknown,
        },
        _ => FieldKind::Unknown,
    }
}

/// The Notes form of a mail header kept in an RFC 822 text item.
#[derive(Debug, Clone, PartialEq)]
pub enum Rfc822Value {
    Text(String),
    List(Vec<String>),
    Time(Timedate),
}

#[derive(Debug, Clone)]
pub struct NoteItem<'a> {
    pub name_id: u16,
    pub type_flags: u16,
    /// The value as stored; see [`Self::data`] for its content.
    pub value: &'a [u8],
    /// Decompressed value, filled on first use; `None` if it is damaged.
    unpacked: OnceLock<Option<Vec<u8>>>,
}

/// TYPE_SEAL2, the highest type of class 0 ("not computable").
const LAST_CLASS_0_TYPE: u16 = 0x001F;

fn is_empty_type_word(v: u16) -> bool {
    matches!(
        v,
        0x0300 | 0x0301 | 0x0400 | 0x0401 | 0x0500 | 0x0501 | 0x0600 | 0x0601 | 0x0700
    )
}

/// Decode a Notes text value; NUL is a line break inside Notes text.
fn notes_text(bytes: &[u8]) -> String {
    decode_lmbcs(bytes).replace('\0', "\n")
}

fn hex_summary(bytes: &[u8]) -> String {
    let mut s = bytes
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > 16 {
        s.push_str(" ...");
    }
    s
}

impl<'a> NoteItem<'a> {
    pub fn new(name_id: u16, type_flags: u16, value: &'a [u8]) -> Self {
        Self {
            name_id,
            type_flags,
            value,
            unpacked: OnceLock::new(),
        }
    }

    /// Value's own type word when flag `ITEM_NO_TYPE_WORD` is clear and the
    /// first two bytes are a known Notes data type.
    pub fn type_word(&self) -> Option<u16> {
        if self.type_flags & ITEM_NO_TYPE_WORD != 0 {
            return None;
        }
        // Avoid indexing when the value is shorter than two bytes.
        if self.value.len() < 2 {
            return None;
        }
        let w = u16_at(self.value, 0);
        // Types of class 0 have no kind of their own here, among them the
        // zero word of a placeholder and compiled LotusScript (0x0014).
        (w <= LAST_CLASS_0_TYPE || FieldKind::from_type_word(w).is_some()).then_some(w)
    }

    /// The value without type word, decompressed if necessary. Empty if a
    /// compressed value is damaged; see [`Self::is_damaged`].
    pub fn data(&self) -> &[u8] {
        if self.type_flags & ITEM_COMPRESSED != 0 {
            self.unpacked().unwrap_or_default()
        } else {
            self.stored_data()
        }
    }

    /// Is this a compressed value that cannot be decompressed?
    pub fn is_damaged(&self) -> bool {
        self.type_flags & ITEM_COMPRESSED != 0 && self.unpacked().is_none()
    }

    fn stored_data(&self) -> &'a [u8] {
        if self.type_word().is_some() {
            &self.value[2..]
        } else {
            self.value
        }
    }

    fn unpacked(&self) -> Option<&[u8]> {
        self.unpacked
            .get_or_init(|| {
                let stored = self.stored_data();
                let type_word = self.value.len() - stored.len();
                let size = u32_at(stored.get(..4)?, 0) as usize;
                let size = size.checked_sub(type_word)?;
                let data = decompress_cx(&stored[4..], size).ok()?;
                (data.len() == size).then_some(data)
            })
            .as_deref()
    }

    pub fn effective_kind(&self, field: FieldKind) -> FieldKind {
        self.type_word()
            .and_then(FieldKind::from_type_word)
            .unwrap_or(field)
    }

    fn bare(&self) -> NoteItem<'_> {
        self.with_value(self.data())
    }

    fn with_value<'b>(&self, value: &'b [u8]) -> NoteItem<'b> {
        let flags = (self.type_flags | ITEM_NO_TYPE_WORD) & !ITEM_COMPRESSED;
        NoteItem::new(self.name_id, flags, value)
    }

    pub fn as_text_list(&self) -> Option<Vec<String>> {
        let v = self.data();
        if v.len() < 4 {
            return None;
        }
        let count = usize::from(u16_at(v, 0));
        if count == 0 {
            return None;
        }
        let header = 2usize.checked_add(count.checked_mul(2)?)?;
        if header > v.len() {
            return None;
        }
        let mut lengths = Vec::with_capacity(count);
        let mut sum = 0usize;
        for i in 0..count {
            let len = usize::from(u16_at(v, 2 + i * 2));
            sum = sum.checked_add(len)?;
            lengths.push(len);
        }
        // Exact fit is the validation: bare concatenation has no delimiter.
        if header.checked_add(sum)? != v.len() {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        let mut off = header;
        for len in lengths {
            let end = off + len;
            out.push(notes_text(&v[off..end]));
            off = end;
        }
        Some(out)
    }

    /// The value decoded as LMBCS text, with Notes line breaks as `'\n'`.
    pub fn as_text(&self) -> String {
        notes_text(self.data())
    }

    /// Like [`Self::as_text`], but only if every byte belongs to a defined
    /// LMBCS sequence and no control characters other than tabs and line
    /// breaks occur, i.e. the value does not look like binary data.
    pub fn as_strict_text(&self) -> Option<String> {
        let v = self.data();
        if v.is_empty() || v.first() == Some(&0) {
            return None;
        }
        let text = try_decode_lmbcs(v)?.replace('\0', "\n");
        text.chars()
            .all(|c| !c.is_control() || matches!(c, '\t' | '\r' | '\n'))
            .then_some(text)
    }

    /// Decode an RFC 822 text item: a 14-byte `RFC822ITEMDESC`, the value in
    /// Notes form, then the original header line, which is not returned.
    pub fn as_rfc822(&self) -> Option<Rfc822Value> {
        const DESCRIPTOR_LEN: usize = 14;
        const FORMAT_MASK: u32 = 0x07;
        const FORMAT_DATE: u32 = 0x01;
        const TEXT_LIST: u32 = 0x10;
        let v = self.data();
        if v.len() < DESCRIPTOR_LEN || usize::from(u16_at(v, 0)) != DESCRIPTOR_LEN {
            return None;
        }
        let lengths = [6, 8, 10, 12].map(|at| usize::from(u16_at(v, at)));
        if DESCRIPTOR_LEN + lengths.iter().sum::<usize>() != v.len() {
            return None;
        }
        let native = self.with_value(&v[DESCRIPTOR_LEN..DESCRIPTOR_LEN + lengths[0]]);
        let flags = u32_at(v, 2);
        if flags & FORMAT_MASK == FORMAT_DATE {
            native.as_timestamp().map(Rfc822Value::Time)
        } else if flags & TEXT_LIST != 0 {
            native.as_text_list().map(Rfc822Value::List)
        } else {
            Some(Rfc822Value::Text(native.as_text()))
        }
    }

    /// Name and original line of a header field, without the value in the form
    /// of Notes.
    pub(crate) fn rfc822_line(&self) -> Option<(&[u8], &[u8])> {
        self.as_rfc822()?;
        let v = self.data();
        let rest = &v[14 + usize::from(u16_at(v, 6))..];
        let name = &rest[..usize::from(u16_at(v, 8))];
        (!name.is_empty()).then_some((name, rest))
    }

    pub fn is_printable_text(&self) -> bool {
        let v = self.data();
        !v.is_empty()
            && v.iter()
                .all(|&b| (0x20..0x7F).contains(&b) || matches!(b, b'\t' | b'\r' | b'\n'))
    }

    /// Decode a NUMBER value (little-endian IEEE-754 double) if it is finite.
    pub fn as_number(&self) -> Option<f64> {
        let data = self.data();
        let value = f64::from_le_bytes(data.get(..8)?.try_into().ok()?);
        value.is_finite().then_some(value)
    }

    /// Decode a TIME value: a moment, only a date, only a time, or empty.
    pub fn as_timestamp(&self) -> Option<Timedate> {
        let data = self.data();
        let t = Timedate::from_bytes(data.get(..8)?).ok()?;
        t.iso8601().is_some().then_some(t)
    }

    /// The entries of a date list. Notes stores ranges behind single values.
    pub fn as_time_list(&self) -> Option<Vec<TimeEntry>> {
        let v = self.data();
        if v.len() < 4 {
            return None;
        }
        let (singles, pairs) = (usize::from(u16_at(v, 0)), usize::from(u16_at(v, 2)));
        if 4 + singles * 8 + pairs * 16 != v.len() {
            return None;
        }
        let times = v[4..]
            .chunks_exact(8)
            .map(|b| {
                Timedate::from_bytes(b)
                    .ok()
                    .filter(|t| t.iso8601().is_some())
            })
            .collect::<Option<Vec<_>>>()?;
        let (one, two) = times.split_at(singles);
        let one = one.iter().map(|&t| TimeEntry::One(t));
        let two = two.chunks_exact(2).map(|t| TimeEntry::Range(t[0], t[1]));
        Some(one.chain(two).collect())
    }

    /// The source text of a formula, with numbers and dates in the American
    /// form and moments in UTC.
    pub fn as_formula(&self) -> Option<String> {
        let formula = Formula::from_compiled(self.data()).ok()?;
        Some(formula.source(&Locale::us()))
    }

    pub fn as_multiline_text(&self) -> Option<String> {
        let v = self.data();
        let printable = v.iter().filter(|&&b| (0x20..0x7F).contains(&b)).count();
        let texty = v
            .iter()
            .filter(|&&b| (0x20..0x7F).contains(&b) || matches!(b, 0 | b'\t' | b'\r' | b'\n'))
            .count();
        if printable < 8 || texty * 10 < v.len() * 9 || v.first() == Some(&0) {
            return None;
        }
        let mut out = String::with_capacity(v.len());
        for &b in v {
            match b {
                0 => out.push('\n'),
                0x20..=0x7E | b'\t' | b'\r' | b'\n' => out.push(b as char),
                _ => out.push('.'),
            }
        }
        Some(out.trim_end_matches('\n').to_string())
    }

    fn as_range(&self, fmt: fn(&[u8]) -> String) -> Option<String> {
        let v = self.data();
        if v.len() < 4 {
            return None;
        }
        let singles = usize::from(u16_at(v, 0));
        let pairs = usize::from(u16_at(v, 2));
        if singles + pairs == 0 || 4 + singles * 8 + pairs * 16 != v.len() {
            return None;
        }
        let mut out = Vec::with_capacity(singles + pairs);
        let body = &v[4..];
        for i in 0..singles {
            out.push(fmt(&body[i * 8..i * 8 + 8]));
        }
        for i in 0..pairs {
            let at = singles * 8 + i * 16;
            out.push(format!(
                "{} - {}",
                fmt(&body[at..at + 8]),
                fmt(&body[at + 8..at + 16])
            ));
        }
        Some(out.join("; "))
    }

    pub fn display_value(&self) -> String {
        if self.type_word().is_some() {
            return self.bare().display_value();
        }
        if self.value.is_empty() {
            return String::new();
        }
        if self.is_printable_text() {
            return self.as_text();
        }
        match self.value.len() {
            8 => {
                if let Ok(t) = Timedate::from_bytes(self.value) {
                    if let Some(c) = t.as_clock() {
                        return c.iso8601();
                    }
                }
                let f = f64::from_le_bytes(self.value.try_into().expect("length checked"));
                if f == 0.0 || (f.is_finite() && f.abs() >= 1e-4 && f.abs() < 1e15) {
                    return format_number(f);
                }
                hex_summary(self.value)
            }
            4 => u32::from_le_bytes(self.value.try_into().expect("length checked")).to_string(),
            2 => {
                let v = u16_at(self.value, 0);
                if is_empty_type_word(v) {
                    String::new()
                } else {
                    v.to_string()
                }
            }
            1 => self.value[0].to_string(),
            _ => hex_summary(self.value),
        }
    }

    pub fn render(&self, kind: FieldKind) -> String {
        if self.value.is_empty() {
            return String::new();
        }
        // Without a type word, these can be the bytes of a text, such as `♥`.
        let has_type = self.type_flags & ITEM_NO_TYPE_WORD == 0;
        if has_type && self.value.len() == 2 && is_empty_type_word(u16_at(self.value, 0)) {
            return String::new();
        }
        if self.is_damaged() {
            return "(damaged compressed value)".into();
        }
        if self.type_word().is_some() || self.type_flags & ITEM_COMPRESSED != 0 {
            return self.bare().render(self.effective_kind(kind));
        }
        match kind {
            FieldKind::TextList if self.as_text_list().is_some() => {
                self.as_text_list().unwrap_or_default().join("; ")
            }
            FieldKind::Text | FieldKind::TextList | FieldKind::Html
                if self.as_strict_text().is_some() =>
            {
                self.as_strict_text().unwrap_or_default()
            }
            FieldKind::Rfc822Text if self.as_rfc822().is_some() => match self.as_rfc822() {
                Some(Rfc822Value::Text(text)) => text,
                Some(Rfc822Value::List(entries)) => entries.join("; "),
                Some(Rfc822Value::Time(t)) => t.iso8601().unwrap_or_default(),
                None => String::new(),
            },
            FieldKind::Formula if self.as_formula().is_some() => {
                self.as_formula().unwrap_or_default()
            }
            FieldKind::Text
            | FieldKind::TextList
            | FieldKind::Rfc822Text
            | FieldKind::Formula
            | FieldKind::Html => {
                if self.is_printable_text() {
                    self.as_text()
                } else if let Some(t) = self.as_multiline_text() {
                    t
                } else {
                    hex_summary(self.value)
                }
            }
            FieldKind::NumberRange if self.as_range(fmt_number_bytes).is_some() => {
                self.as_range(fmt_number_bytes).unwrap_or_default()
            }
            FieldKind::TimeRange if self.as_range(fmt_time_bytes).is_some() => {
                self.as_range(fmt_time_bytes).unwrap_or_default()
            }
            FieldKind::Number | FieldKind::NumberRange => {
                if self.value.len() >= 8 {
                    let f = f64::from_le_bytes(self.value[..8].try_into().expect("length checked"));
                    if f.is_finite() {
                        format_number(f)
                    } else {
                        hex_summary(self.value)
                    }
                } else {
                    self.display_value()
                }
            }
            FieldKind::Time | FieldKind::TimeRange => {
                if self.value.len() >= 8 {
                    return fmt_time_bytes(&self.value[..8]);
                }
                hex_summary(self.value)
            }
            FieldKind::MimePart => "(MIME part)".to_string(),
            FieldKind::RichText => "(rich text)".to_string(),
            FieldKind::Object => "(attachment / object)".to_string(),
            FieldKind::NoteRefList | FieldKind::NoteLinkList => hex_summary(self.value),
            FieldKind::Unknown => self.display_value(),
        }
    }
}

fn format_number(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}

fn fmt_number_bytes(bytes: &[u8]) -> String {
    if bytes.len() >= 8 {
        format_number(f64::from_le_bytes(
            bytes[..8].try_into().expect("length checked"),
        ))
    } else {
        hex_summary(bytes)
    }
}

fn fmt_time_bytes(bytes: &[u8]) -> String {
    Timedate::from_bytes(bytes)
        .ok()
        .and_then(|t| t.iso8601())
        .unwrap_or_else(|| hex_summary(bytes))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ItemWalkStop {
    Complete,
    /// Every value was read, but the layout neither accounts for the whole note
    /// nor gives plausible values: they may belong to other items.
    LayoutNotConfirmed,
    TableDoesNotFit {
        needed: usize,
        record_len: usize,
    },
    ValueOverrunsRecord {
        index: usize,
        declared_size: usize,
        remaining: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnreachedReason {
    NoValueStored,
    ValueInNonSummary,
    Unexplained,
}

impl UnreachedReason {
    fn classify(flags: u16) -> Self {
        if flags & ITEM_PLACEHOLDER != 0 {
            Self::NoValueStored
        } else if flags & ITEM_SUMMARY == 0 {
            Self::ValueInNonSummary
        } else {
            Self::Unexplained
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct UnreachedItem {
    pub name_id: u16,
    pub flags: u16,
    pub reason: UnreachedReason,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ItemWalk<'a> {
    #[serde(skip)]
    pub items: Vec<NoteItem<'a>>,
    pub claimed: u16,
    pub stop: ItemWalkStop,
    pub unreached: Vec<UnreachedItem>,
    /// Bytes consumed from the verified non-summary payload (0 for legacy/flag walk).
    pub external_bytes_used: usize,
    /// Bytes available in that payload (0 when no verified payload was given).
    pub external_bytes_available: usize,
    /// True when the descriptor table was shorter than the note header claimed
    /// and the usable count was recovered from the BDB name table.
    pub header_count_adjusted: bool,
}

impl ItemWalk<'_> {
    pub fn incomplete(&self) -> bool {
        self.items.len() < usize::from(self.claimed)
    }
}

pub fn non_summary_total(record: &[u8], count: u16, header_len: usize) -> Option<usize> {
    let n = usize::from(count);
    let table_end = header_len.checked_add(n.checked_mul(ITEM_DESCRIPTOR_LEN)?)?;
    record.get(..table_end)?;
    let mut total = 0usize;
    for i in 0..n {
        let p = header_len + i * ITEM_DESCRIPTOR_LEN;
        let flags = u16_at(record, p + 2);
        if flags & ITEM_SUMMARY == 0 {
            total = total.checked_add(usize::from(u16_at(record, p + 4)))?;
        }
    }
    Some(total)
}

/// Walk declared items. Descriptors are always `count * 8` bytes at
/// `header_len`; only summary items consume bytes from the inline value area.
/// `non_summary` supplies bare values for pre-Notes-5 records.
pub fn walk_items_at<'a>(
    record: &'a [u8],
    count: u16,
    header_len: usize,
    non_summary: Option<&'a [u8]>,
) -> ItemWalk<'a> {
    let n = usize::from(count);
    let Some(table_end) = header_len.checked_add(n.saturating_mul(ITEM_DESCRIPTOR_LEN)) else {
        return empty_walk(count, header_len, record.len(), table_end(header_len, n));
    };
    if record.len() < table_end {
        return empty_walk(count, header_len, record.len(), table_end);
    }
    let mut items = Vec::with_capacity(n);
    let mut unreached = Vec::new();
    let mut cursor = table_end;
    let mut ns_cursor = 0usize;
    let mut stop = ItemWalkStop::Complete;
    for i in 0..n {
        let d = header_len + i * ITEM_DESCRIPTOR_LEN;
        let name_id = u16_at(record, d);
        let type_flags = u16_at(record, d + 2);
        let value_size = usize::from(u16_at(record, d + 4));
        let summary = type_flags & ITEM_SUMMARY != 0;
        let value = if !summary {
            non_summary.and_then(|ns| {
                let end = ns_cursor.checked_add(value_size)?;
                let v = ns.get(ns_cursor..end)?;
                ns_cursor = end;
                Some(v)
            })
        } else if stop != ItemWalkStop::Complete {
            None
        } else {
            let end = cursor.checked_add(value_size);
            match end.and_then(|e| record.get(cursor..e)) {
                Some(v) => {
                    cursor += value_size;
                    Some(v)
                }
                None => {
                    stop = ItemWalkStop::ValueOverrunsRecord {
                        index: i,
                        declared_size: value_size,
                        remaining: record.len().saturating_sub(cursor),
                    };
                    None
                }
            }
        };
        match value {
            Some(value) => items.push(NoteItem::new(name_id, type_flags, value)),
            None => unreached.push(UnreachedItem {
                name_id,
                flags: type_flags,
                reason: UnreachedReason::classify(type_flags),
            }),
        }
    }
    ItemWalk {
        items,
        claimed: count,
        stop,
        unreached,
        external_bytes_used: 0,
        external_bytes_available: 0,
        header_count_adjusted: false,
    }
}

/// Sum of every item descriptor's declared `value_size`.
pub fn declared_item_bytes(record: &[u8], count: u16, header_len: usize) -> Option<usize> {
    let n = usize::from(count);
    let table_end = header_len.checked_add(n.checked_mul(ITEM_DESCRIPTOR_LEN)?)?;
    record.get(..table_end)?;
    let mut total = 0usize;
    for i in 0..n {
        let d = header_len + i * ITEM_DESCRIPTOR_LEN;
        total = total.checked_add(usize::from(u16_at(record, d + 4)))?;
    }
    Some(total)
}

/// Upper bound for the steps [`choose_inline_items`] may take. A thousand
/// values in 64 KB need half of it.
const MAX_LAYOUT_STEPS: usize = 1 << 26;

/// Pick which descriptors' values occupy the inline area so their declared
/// sizes add up to `inline_sum`, preferring the assignment that disagrees least
/// with the descriptors' `ITEM_SUMMARY` flags. Returns one bool per descriptor,
/// and `None` if there is no such assignment or the search would take more than
/// [`MAX_LAYOUT_STEPS`].
fn choose_inline_items(
    record: &[u8],
    count: u16,
    header_len: usize,
    inline_sum: usize,
) -> Option<Vec<bool>> {
    let table_len = usize::from(count).checked_mul(ITEM_DESCRIPTOR_LEN)?;
    let table = record.get(header_len..header_len.checked_add(table_len)?)?;
    let items: Vec<(usize, bool)> = table
        .chunks_exact(ITEM_DESCRIPTOR_LEN)
        .map(|d| (usize::from(u16_at(d, 4)), u16_at(d, 2) & ITEM_SUMMARY != 0))
        .collect();
    // The flags alone, or all values: no other assignment is as good.
    let flagged: usize = items.iter().filter(|i| i.1).map(|i| i.0).sum();
    if flagged == inline_sum {
        return Some(
            items
                .iter()
                .map(|&(size, flag)| flag || size == 0)
                .collect(),
        );
    }
    if items.iter().map(|i| i.0).sum::<usize>() == inline_sum {
        return Some(vec![true; items.len()]);
    }

    // Each value that fits has a row with one bit for every sum the values
    // before it can have: does the best choice for this sum plus the size of
    // the value include the value?
    struct Row {
        item: usize,
        start: usize,
        width: usize,
    }
    let mut rows = Vec::new();
    let mut steps = 0usize;
    let mut reach = 0usize;
    for (item, &(size, _)) in items.iter().enumerate() {
        if size == 0 || size > inline_sum {
            continue;
        }
        let width = reach.min(inline_sum - size) + 1;
        rows.push(Row {
            item,
            start: steps,
            width,
        });
        steps += width;
        reach += size;
        if steps > MAX_LAYOUT_STEPS {
            return None;
        }
    }
    if reach < inline_sum {
        return None;
    }

    // Values whose place differs from their flag, relative to none inline.
    const UNREACHED: i32 = i32::MAX;
    let mut costs = vec![UNREACHED; inline_sum + 1];
    costs[0] = 0;
    let mut included = vec![0u64; steps.div_ceil(64)];
    for row in &rows {
        let (size, flag) = items[row.item];
        let change = if flag { -1 } else { 1 };
        for sum in (0..row.width).rev() {
            if costs[sum] == UNREACHED {
                continue;
            }
            let cost = costs[sum] + change;
            if cost < costs[sum + size] {
                costs[sum + size] = cost;
                let bit = row.start + sum;
                included[bit / 64] |= 1 << (bit % 64);
            }
        }
    }
    if costs[inline_sum] == UNREACHED {
        return None;
    }
    let mut chosen: Vec<bool> = items.iter().map(|i| i.0 == 0).collect();
    let mut sum = inline_sum;
    for row in rows.iter().rev() {
        let Some(before) = sum.checked_sub(items[row.item].0) else {
            continue;
        };
        let bit = row.start + before;
        if before < row.width && included[bit / 64] >> (bit % 64) & 1 != 0 {
            chosen[row.item] = true;
            sum = before;
        }
    }
    Some(chosen)
}

/// Modern-ODS item walk with layout reconciliation.
///
/// `inline_sum` is the number of bytes occupied by inline values after the
/// descriptor table; `external_payload` holds the non-summary bytes that are
/// not inline. Both can be derived exactly from the note:
///
/// - Inline non-summary form: the note header's non-summary identifier is a
///   relative offset inside the note record, followed by `non_summary_size`
///   bytes. `inline_sum = identifier - table_end`; payload is that tail.
/// - External object form: the identifier is a 256-byte page number and
///   `non_summary_size` is the total object size (68-byte header + payload).
///   `inline_sum = sum(all declared sizes) - payload.len()`.
///
/// A minimal-mismatch subset-sum then reconciles real files where the
/// `ITEM_SUMMARY` bit is stale: an unflagged `lastName` stored inline, an
/// unflagged `$UpdatedBy` stored inline, or a duplicated flagged sealed item
/// stored in the non-summary object. `None` falls back to the flag-only walk.
pub fn walk_items_adaptive<'a>(
    record: &'a [u8],
    count: u16,
    header_len: usize,
    inline_sum: Option<usize>,
    external_payload: Option<&'a [u8]>,
) -> ItemWalk<'a> {
    if let Some(target) = inline_sum {
        // Inline values cannot occupy more bytes than the record window after
        // its descriptor table. What is not inline must be the payload.
        let record_room = record
            .len()
            .saturating_sub(table_end(header_len, usize::from(count)));
        let pool_len = external_payload.map_or(0, <[u8]>::len);
        let external = declared_item_bytes(record, count, header_len)
            .and_then(|total| total.checked_sub(target));
        if target <= record_room && external == Some(pool_len) {
            if let Some(choice) = choose_inline_items(record, count, header_len, target) {
                let n = usize::from(count);
                let table_end = table_end(header_len, n);
                let mut items = Vec::with_capacity(n);
                let mut unreached = Vec::new();
                let mut cursor = table_end;
                let mut ext_cursor = 0usize;
                let mut stop = ItemWalkStop::Complete;
                for (i, &inlined) in choice.iter().enumerate().take(n) {
                    let d = header_len + i * ITEM_DESCRIPTOR_LEN;
                    let name_id = u16_at(record, d);
                    let type_flags = u16_at(record, d + 2);
                    let size = usize::from(u16_at(record, d + 4));
                    let value = if inlined {
                        match cursor.checked_add(size).and_then(|e| record.get(cursor..e)) {
                            Some(v) => {
                                cursor += size;
                                Some(v)
                            }
                            None => None,
                        }
                    } else if let Some(pool) = external_payload {
                        match ext_cursor
                            .checked_add(size)
                            .and_then(|e| pool.get(ext_cursor..e))
                        {
                            Some(v) => {
                                ext_cursor += size;
                                Some(v)
                            }
                            None => None,
                        }
                    } else {
                        None
                    };
                    match value {
                        Some(value) => items.push(NoteItem::new(name_id, type_flags, value)),
                        None => {
                            if stop == ItemWalkStop::Complete {
                                stop = ItemWalkStop::ValueOverrunsRecord {
                                    index: i,
                                    declared_size: size,
                                    remaining: if inlined {
                                        record.len().saturating_sub(cursor)
                                    } else {
                                        pool_len.saturating_sub(ext_cursor)
                                    },
                                };
                            }
                            unreached.push(UnreachedItem {
                                name_id,
                                flags: type_flags,
                                reason: UnreachedReason::Unexplained,
                            });
                        }
                    }
                }
                return ItemWalk {
                    items,
                    claimed: count,
                    stop,
                    unreached,
                    external_bytes_used: ext_cursor,
                    external_bytes_available: pool_len,
                    header_count_adjusted: false,
                };
            }
        }
    }
    walk_items_at(record, count, header_len, external_payload)
}

fn table_end(header_len: usize, n: usize) -> usize {
    header_len.saturating_add(n.saturating_mul(ITEM_DESCRIPTOR_LEN))
}

fn empty_walk(
    count: u16,
    header_len: usize,
    record_len: usize,
    needed: usize,
) -> ItemWalk<'static> {
    ItemWalk {
        items: Vec::new(),
        claimed: count,
        stop: ItemWalkStop::TableDoesNotFit {
            needed: table_end(header_len, usize::from(count)).max(needed),
            record_len,
        },
        unreached: Vec::new(),
        external_bytes_used: 0,
        external_bytes_available: 0,
        header_count_adjusted: false,
    }
}

pub fn parse_items(record: &[u8], count: u16) -> Vec<NoteItem<'_>> {
    walk_items_at(record, count, crate::note::NOTE_HEADER_LEN, None).items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(flags: u16, value: &[u8]) -> Vec<u8> {
        let mut v = vec![0u8; crate::note::NOTE_HEADER_LEN];
        v.extend_from_slice(&7u16.to_le_bytes());
        v.extend_from_slice(&flags.to_le_bytes());
        v.extend_from_slice(&(value.len() as u16).to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(value);
        v
    }

    #[test]
    fn formulas_are_shown_as_source_text() {
        // SELECT Form = "A"
        let formula = [
            0x26, 0x00, 0x00, 0x00, 0x16, 0x00, 0x05, 0x00, 0x04, 0x00, b'F', b'o', b'r', b'm',
            0x01, 0x00, 0x01, 0x00, b'A', 0x00, 0x0A, 0x02, 0x03, 0x00, 0x07, 0x00, 0x0E, 0x00,
            0x08, 0x00, b'\t', b'L', b'1', b'S', b'2', b'S', b'3', b'S',
        ];
        let item = NoteItem::new(1, ITEM_SUMMARY | ITEM_NO_TYPE_WORD, &formula);
        assert_eq!(item.render(FieldKind::Formula), "SELECT Form = \"A\"");
        let damaged = NoteItem::new(1, ITEM_SUMMARY | ITEM_NO_TYPE_WORD, &formula[..20]);
        assert!(damaged.render(FieldKind::Formula).starts_with("26 00"));
    }

    #[test]
    fn text_list_requires_exact_lengths() {
        let mut value = Vec::new();
        value.extend_from_slice(&2u16.to_le_bytes());
        value.extend_from_slice(&5u16.to_le_bytes());
        value.extend_from_slice(&3u16.to_le_bytes());
        value.extend_from_slice(b"AliceBob");
        let r = record(ITEM_SUMMARY | ITEM_NO_TYPE_WORD, &value);
        let walk = walk_items_at(&r, 1, crate::note::NOTE_HEADER_LEN, None);
        assert_eq!(
            walk.items[0].as_text_list().unwrap(),
            vec!["Alice".to_string(), "Bob".to_string()]
        );
        let mut bad = value.clone();
        *bad.last_mut().unwrap() = b'X';
        assert!(walk_items_at(
            &record(ITEM_SUMMARY | ITEM_NO_TYPE_WORD, &bad),
            1,
            crate::note::NOTE_HEADER_LEN,
            None
        )
        .items[0]
            .as_text_list()
            .is_some());
        bad.push(b'Y');
        let r = record(ITEM_SUMMARY | ITEM_NO_TYPE_WORD, &bad);
        let walk = walk_items_at(&r, 1, crate::note::NOTE_HEADER_LEN, None);
        assert!(walk.items[0].as_text_list().is_none());
    }

    #[test]
    fn non_summary_items_do_not_consume_inline_value_space() {
        let mut rec = vec![0u8; crate::note::NOTE_HEADER_LEN];
        for (id, flags, size) in [
            (0x7Eu16, 0x0002u16, 7219u16),
            (0x67, 0x0004, 5),
            (0x6B, 0x0004, 3),
        ] {
            rec.extend_from_slice(&id.to_le_bytes());
            rec.extend_from_slice(&flags.to_le_bytes());
            rec.extend_from_slice(&size.to_le_bytes());
            rec.extend_from_slice(&0u16.to_le_bytes());
        }
        rec.extend_from_slice(b"HelloEd!");
        let w = walk_items_at(&rec, 3, crate::note::NOTE_HEADER_LEN, None);
        assert_eq!(w.items.len(), 2);
        assert_eq!(w.items[0].as_text(), "Hello");
        assert_eq!(w.items[1].as_text(), "Ed!");
        assert_eq!(w.unreached[0].reason, UnreachedReason::ValueInNonSummary);
    }

    #[test]
    fn truncated_value_is_reported() {
        let mut rec = record(ITEM_SUMMARY | ITEM_NO_TYPE_WORD, b"abcdef");
        rec.truncate(rec.len() - 2);
        let w = walk_items_at(&rec, 1, crate::note::NOTE_HEADER_LEN, None);
        assert!(w.items.is_empty());
        assert!(matches!(w.stop, ItemWalkStop::ValueOverrunsRecord { .. }));
    }

    #[test]
    fn type_word_is_stripped_and_drives_kind() {
        let mut value = 0x0500u16.to_le_bytes().to_vec();
        value.extend_from_slice(b"hello");
        let rec = record(ITEM_SUMMARY, &value);
        let w = walk_items_at(&rec, 1, crate::note::NOTE_HEADER_LEN, None);
        let it = &w.items[0];
        assert_eq!(it.type_word(), Some(0x0500));
        assert_eq!(it.render(FieldKind::Unknown), "hello");
        let heart = NoteItem::new(1, 0, &[0, 5, 1, 3]);
        assert_eq!(heart.render(FieldKind::Unknown), "\u{2665}");
        assert_eq!(NoteItem::new(1, 0, &[0, 5]).render(FieldKind::Unknown), "");
        // Known only by number, and a placeholder without a value.
        let code = NoteItem::new(1, 0, &[0x14, 0, 7, 8, 9]);
        assert_eq!(code.data(), [7, 8, 9]);
        let placeholder = NoteItem::new(1, ITEM_PLACEHOLDER, &[0, 0]);
        assert!(placeholder.data().is_empty());
        assert_eq!(placeholder.render(FieldKind::Number), "");
    }

    fn record_with(items: &[(u16, u16, &[u8])]) -> Vec<u8> {
        let mut rec = vec![0u8; crate::note::NOTE_HEADER_LEN];
        for (id, flags, value) in items {
            rec.extend_from_slice(&id.to_le_bytes());
            rec.extend_from_slice(&flags.to_le_bytes());
            rec.extend_from_slice(&(value.len() as u16).to_le_bytes());
            rec.extend_from_slice(&0u16.to_le_bytes());
        }
        for (_, _, value) in items {
            rec.extend_from_slice(value);
        }
        rec
    }

    #[test]
    fn adaptive_walk_puts_an_unflagged_inline_value_before_the_external_payload() {
        // Real shape: items in descriptor order A, B (flagged 0 but stored
        // inline), X (unflagged, stored at a relative tail offset).
        let rec = record_with(&[
            (1, ITEM_SUMMARY | ITEM_NO_TYPE_WORD, b"One"),
            (2, 0, b"Tail"),
            (3, ITEM_NO_TYPE_WORD, b"EXT"),
        ]);
        // table_end 124; inline region covers "OneTail" (7 bytes); external is "EXT".
        let w = walk_items_adaptive(&rec, 3, crate::note::NOTE_HEADER_LEN, Some(7), Some(b"EXT"));
        assert_eq!(w.stop, ItemWalkStop::Complete);
        assert_eq!(w.items.len(), 3);
        assert_eq!(w.items[0].as_text(), "One");
        assert_eq!(w.items[1].as_text(), "Tail");
        assert_eq!(w.items[2].as_text(), "EXT");
        assert_eq!(w.external_bytes_used, 3);
        assert_eq!(w.external_bytes_available, 3);
    }

    #[test]
    fn adaptive_walk_reconciles_a_flagged_value_stored_externally() {
        // A is inline. Both B and C are in the external pool; B wrongly has
        // the SUMMARY flag set. The sizes make the assignment unambiguous.
        let rec = record_with(&[
            (1, ITEM_SUMMARY, b"Real"),
            (2, ITEM_SUMMARY, b"in-pool-duplicate"),
            (3, ITEM_SUMMARY, b"SKIP"),
            (4, 0, b"tail"),
        ]);
        let pool = b"in-pool-duplicateSKIPtail";
        let w = walk_items_adaptive(&rec, 4, crate::note::NOTE_HEADER_LEN, Some(4), Some(pool));
        assert_eq!(w.items.len(), 4);
        assert_eq!(w.items[1].as_text(), "in-pool-duplicate");
        assert_eq!(w.items[2].as_text(), "SKIP");
        assert_eq!(w.items[3].as_text(), "tail");
        assert_eq!(w.external_bytes_used, pool.len());
    }

    /// The search with a copy of the choice for each sum, without a limit.
    fn choose_with_masks(
        record: &[u8],
        count: u16,
        header_len: usize,
        inline_sum: usize,
    ) -> Option<Vec<bool>> {
        let n = usize::from(count);
        let tc = header_len.checked_add(n.checked_mul(ITEM_DESCRIPTOR_LEN)?)?;
        record.get(..tc)?;
        let mut sizes = Vec::with_capacity(n);
        let mut flagged = Vec::with_capacity(n);
        let mut base_cost = 0i32;
        for i in 0..n {
            let d = header_len + i * ITEM_DESCRIPTOR_LEN;
            let size = usize::from(u16_at(record, d + 4));
            let is_flag = u16_at(record, d + 2) & ITEM_SUMMARY != 0;
            sizes.push(size);
            flagged.push(is_flag);
            if size > 0 && is_flag {
                base_cost += 1;
            }
        }
        let words = n.div_ceil(64);
        // dp[sum] = (mismatch cost relative to flags, chosen-descriptor bitset).
        let mut dp: Vec<Option<(i32, Vec<u64>)>> = vec![None; inline_sum.saturating_add(1)];
        dp[0] = Some((base_cost, vec![0u64; words]));
        for i in 0..n {
            let size = sizes[i];
            if size == 0 || size > inline_sum {
                continue;
            }
            for sum in (0..=inline_sum - size).rev() {
                let Some((cost, mask)) = dp[sum].clone() else {
                    continue;
                };
                // Including a flagged value removes one mismatch from the base;
                // including an unflagged value adds one.
                let new_cost = cost + if flagged[i] { -1 } else { 1 };
                let better = dp[sum + size]
                    .as_ref()
                    .map_or(true, |(old, _)| new_cost < *old);
                if better {
                    let mut new_mask = mask;
                    new_mask[i / 64] |= 1u64 << (i % 64);
                    dp[sum + size] = Some((new_cost, new_mask));
                }
            }
        }
        let (_, mask) = dp.into_iter().nth(inline_sum)??;
        Some(
            (0..n)
                .map(|i| sizes[i] == 0 || (mask[i / 64] >> (i % 64)) & 1 != 0)
                .collect(),
        )
    }

    /// A table of values with these sizes and flags, without the values.
    fn table(items: &[(u16, bool)]) -> Vec<u8> {
        let descriptor = |&(size, flag): &(u16, bool)| {
            let flags = if flag { ITEM_SUMMARY } else { 0 };
            [0, flags, size, 0].map(u16::to_le_bytes).concat()
        };
        items.iter().flat_map(descriptor).collect()
    }

    #[test]
    fn inline_values_are_those_that_agree_best_with_the_flags() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |range: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % range
        };
        let mut found = 0;
        for _ in 0..20_000 {
            let largest = [3, 12, 60][next(3) as usize];
            let items: Vec<(u16, bool)> = (0..next(12))
                .map(|_| (next(largest) as u16, next(3) > 0))
                .collect();
            let record = table(&items);
            let total: u64 = items.iter().map(|i| u64::from(i.0)).sum();
            let sum = next(total + 3) as usize;
            let count = items.len() as u16;
            let choice = choose_inline_items(&record, count, 0, sum);
            assert_eq!(
                choice,
                choose_with_masks(&record, count, 0, sum),
                "{items:?} for {sum}"
            );
            found += usize::from(choice.is_some());
        }
        assert!(found > 5000, "{found}");
    }

    #[test]
    fn the_search_for_inline_values_is_limited() {
        let start = std::time::Instant::now();
        let mut items = vec![(10, false); 30_000];
        items[0].1 = true;
        let record = table(&items);
        assert_eq!(choose_inline_items(&record, 30_000, 0, 150_000), None);
        // The flags need no search.
        let choice = choose_inline_items(&record, 30_000, 0, 10).unwrap();
        assert!(choice[0] && !choice[1..].contains(&true));
        let choice = choose_inline_items(&record, 30_000, 0, 300_000).unwrap();
        assert!(!choice.contains(&false));
        // Without a choice the flags decide.
        let mut record = record;
        record.resize(record.len() + 150_000, 1);
        let rest = vec![2; 150_000];
        let walk = walk_items_adaptive(&record, 30_000, 0, Some(150_000), Some(&rest));
        assert_eq!((walk.items.len(), walk.unreached.len()), (15_001, 14_999));
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn adaptive_walk_falls_back_when_no_layout_hint_exists() {
        let rec = record_with(&[(1, ITEM_SUMMARY, b"abc"), (2, ITEM_NO_TYPE_WORD, b"def")]);
        let w = walk_items_adaptive(&rec, 2, crate::note::NOTE_HEADER_LEN, None, Some(b"def"));
        assert_eq!(w.items.len(), 2);
        assert_eq!(w.items[0].as_text(), "abc");
        assert_eq!(w.items[1].as_text(), "def");
    }

    #[test]
    fn compressed_values_are_unpacked_and_checked() {
        let stream = crate::cx::compress_cx(b"Text mit      Luecken");
        let bare = [&21u32.to_le_bytes(), &stream[..]].concat();
        let flags = ITEM_COMPRESSED | ITEM_NO_TYPE_WORD;
        let item = NoteItem::new(1, flags, &bare);
        assert_eq!(item.data(), b"Text mit      Luecken");
        assert_eq!(item.render(FieldKind::Text), "Text mit      Luecken");
        // With a type word, which stays uncompressed and counts for the size.
        let typed = [&[0, 5], &23u32.to_le_bytes()[..], &stream].concat();
        let item = NoteItem::new(1, ITEM_COMPRESSED, &typed);
        assert_eq!(item.effective_kind(FieldKind::Unknown), FieldKind::Text);
        assert_eq!(item.data(), b"Text mit      Luecken");
        assert!(!item.is_damaged());

        for damaged in [
            &bare[..3],
            &bare[..12],
            &[&22u32.to_le_bytes(), &stream[..]].concat(),
        ] {
            let item = NoteItem::new(1, flags, damaged);
            assert!(item.is_damaged());
            assert!(item.data().is_empty());
            assert_eq!(item.render(FieldKind::Text), "(damaged compressed value)");
        }
    }
}

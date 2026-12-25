//! Documents as mails in the format of the Internet (RFC 5322), the contents of
//! `.eml` files.
//!
//! What a mail from the Internet had is written as Notes keeps it: the original
//! lines of its header, and its parts with their boundaries. Only parts that
//! Notes has decoded get an encoding again. For a document that was written in
//! Notes, the header is made from its fields and the message from its text.

use std::fmt::Write as _;

use crate::address_book::AddressBook;
use crate::database::{Database, ResolvedNote};
use crate::formula::{abbreviate, Settings};
use crate::html::{base64, RICH_TEXT_CSS};
use crate::item::{FieldKind, NoteItem, ITEM_SEALED};
use crate::mime::{MimePart, BODY_IN_DBOBJECT, PART_BODY, PART_EPILOG, PART_MESSAGE, PART_PROLOG};
use crate::{decode_lmbcs, ItemWalkStop, Timedate};

/// Longest line in the header, and of base64.
const LINE: usize = 76;
/// The standard does not allow longer lines in the text of a mail.
const LONGEST_LINE: usize = 998;
/// Bytes of UTF-8 in an encoded word, which may have 75 characters.
const WORD: usize = 39;

/// A document as a mail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mail {
    /// The contents of an `.eml` file.
    pub data: Vec<u8>,
    /// What is missing in it, and why.
    pub problems: Vec<String>,
    /// Names in Notes for which no internet address is known.
    pub names_without_address: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Names or addresses.
    Address,
    Date,
    Text,
    /// Message IDs, which are not encoded.
    Ids,
    Importance,
    Priority,
}

/// Fields that become header fields if Notes does not have the original line.
const FIELDS: &[(&str, &str, Kind)] = &[
    ("SendTo", "To", Kind::Address),
    ("CopyTo", "Cc", Kind::Address),
    ("BlindCopyTo", "Bcc", Kind::Address),
    ("ReplyTo", "Reply-To", Kind::Address),
    ("Subject", "Subject", Kind::Text),
    ("PostedDate", "Date", Kind::Date),
    ("$MessageID", "Message-ID", Kind::Ids),
    ("In_Reply_To", "In-Reply-To", Kind::Ids),
    ("References", "References", Kind::Ids),
    ("Importance", "Importance", Kind::Importance),
    ("DeliveryPriority", "X-Priority", Kind::Priority),
];

/// Notes sets it for mails from the Internet.
const RECEIVED: &str = "$SMTPNotFromNotes";

/// Fields that only mails have.
const MARKS: [&str; 5] = [
    "SendTo",
    "PostedDate",
    "DeliveredDate",
    "$MessageID",
    RECEIVED,
];

type Item<'a> = (&'a str, FieldKind, NoteItem<'a>);

impl Database {
    /// Does the document have a field that is typical for a mail, or one in the
    /// form of a mail from the Internet?
    pub fn is_mail(&self, note: &ResolvedNote) -> bool {
        let is_typical = |&(name, kind, ref item): &Item<'_>| match kind {
            FieldKind::Rfc822Text => !name.eq_ignore_ascii_case("MIME_Version"),
            _ => MARKS.iter().any(|m| m.eq_ignore_ascii_case(name)) && !item.data().is_empty(),
        };
        note.header.note_class.is_document() && self.named_items(note).iter().any(is_typical)
    }

    /// The entries of a field with text, or none.
    pub(crate) fn texts_of(&self, note: &ResolvedNote, field: &str) -> Vec<String> {
        let items = self.named_items(note);
        let found = items.iter().find(|i| i.0.eq_ignore_ascii_case(field));
        found.map(texts).unwrap_or_default()
    }

    fn named_items(&self, note: &ResolvedNote) -> Vec<Item<'_>> {
        let Some(names) = self.cached_bdb() else {
            return Vec::new();
        };
        let items = self.note_items_walk(note).items.into_iter();
        let named = items.map(|item| {
            let kind = item.effective_kind(names.field_kind(item.name_id));
            (names.name(item.name_id).unwrap_or_default(), kind, item)
        });
        named.collect()
    }

    /// The document as a mail in the format of the Internet, for example for an
    /// `.eml` file.
    ///
    /// `settings` are those for the formulas in the text, as in
    /// [`Database::rich_text_html`]. Paragraphs that Notes hides are left out.
    /// Fields that a mail does not have are not written.
    ///
    /// Names in Notes get the internet address that is stored in the mail, or
    /// else the one in `addresses`.
    pub fn mail(
        &self,
        note: &ResolvedNote,
        settings: Option<&Settings>,
        addresses: &AddressBook,
    ) -> Mail {
        let mut out = Mail::default();
        if self.note_items_walk(note).stop != ItemWalkStop::Complete {
            out.problems.push("some fields could not be read".into());
        }
        let items = self.named_items(note);
        let mut header = Header::new(&items, addresses);
        out.names_without_address = std::mem::take(&mut header.unknown);
        let is_part = |item: &&Item<'_>| item.1 == FieldKind::MimePart;
        // All parts of a message have the same name.
        let name = items.iter().filter(is_part).map(|i| i.0);
        let name = name.clone().find(|n| is_body(n)).or(name.clone().next());
        let parts: Vec<_> = items.iter().filter(is_part).collect();
        let parts: Vec<_> = parts
            .into_iter()
            .filter(|i| Some(i.0) == name)
            .map(|i| &i.2)
            .collect();
        let sealed = items.iter().any(|(name, _, item)| {
            name.eq_ignore_ascii_case("$SealData")
                || (is_body(name) && item.type_flags & ITEM_SEALED != 0)
        });
        if sealed {
            out.problems.push("the message is encrypted".into());
        }
        let body = match parts.is_empty() {
            true => self.notes_message(note, &items, settings, &mut out.problems),
            false => self.message(note, &parts, &mut out.problems),
        };
        if header.date_is_missing {
            let time = note.header.sequence_time;
            header
                .lines
                .extend(date_line("Date", time).unwrap_or_default());
        }
        let has_type = body
            .get(..8)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"content-"));
        if has_type && !header.has_version {
            header.lines.extend_from_slice(b"MIME-Version: 1.0\r\n");
        }
        out.data = header.lines;
        out.data.extend_from_slice(&body);
        out
    }

    /// The parts of a message with their headers, as they were sent.
    fn message(
        &self,
        note: &ResolvedNote,
        items: &[&NoteItem<'_>],
        problems: &mut Vec<String>,
    ) -> Vec<u8> {
        let files = self.file_objects(note);
        let mut out = Vec::new();
        let mut used = Vec::new();
        // What the next part is in: is it an embedded message, which ends with
        // its only part, and is it signed?
        let mut open: Vec<(bool, bool)> = Vec::new();
        for item in items {
            if item.type_flags & ITEM_SEALED != 0 {
                continue;
            }
            let part = match MimePart::parse(item.data()) {
                Ok(part) => part,
                Err(error) => {
                    problems.push(format!("a part of the message is not readable: {error}"));
                    continue;
                }
            };
            let signed = open.last().is_some_and(|o| o.1);
            let mut stored = None;
            if part.flags & BODY_IN_DBOBJECT != 0 {
                let name = decode_lmbcs(part.data);
                let data = match files.iter().find(|f| f.name == name) {
                    Some(file) => self.read_file_object(file).map_err(|e| e.to_string()),
                    None => Err("the document does not have it".into()),
                };
                stored = Some(data.unwrap_or_else(|error| {
                    problems.push(format!("the file {name:?} is missing: {error}"));
                    Vec::new()
                }));
                used.push(name);
            }
            let data = stored.as_deref().unwrap_or(part.data);
            out.extend_from_slice(part.boundary);
            match part.part_type {
                PART_BODY if !signed => {
                    encode_again(&mut out, &part, data, stored.is_some());
                }
                _ => {
                    out.extend_from_slice(part.headers);
                    out.extend_from_slice(data);
                }
            }
            match part.part_type {
                PART_PROLOG => {
                    let kind = header_value(part.headers, "Content-Type").unwrap_or_default();
                    open.push((false, signed || kind.starts_with("multipart/signed")));
                    continue;
                }
                PART_MESSAGE => {
                    open.push((true, signed));
                    continue;
                }
                PART_EPILOG => drop(open.pop()),
                _ => {}
            }
            while open.last().is_some_and(|o| o.0) {
                open.pop();
            }
        }
        for file in files.iter().filter(|f| !used.contains(&f.name)) {
            let name = &file.name;
            problems.push(format!(
                "the file {name:?} belongs to no part of the message"
            ));
        }
        out
    }

    /// The message of a document that was written in Notes: the text as HTML,
    /// with its pictures and the attached files.
    fn notes_message(
        &self,
        note: &ResolvedNote,
        items: &[Item<'_>],
        settings: Option<&Settings>,
        problems: &mut Vec<String>,
    ) -> Vec<u8> {
        let mark = format!("=_nsf-lens-{}-", note.header.unid_hex());
        let mut rich = self.rich_text_html(note, settings, &|_| None);
        let mut text = None;
        // Documents of other kinds can have their text in another field.
        let place = rich.iter().position(|f| is_body(&f.item_name));
        let has_body = items.iter().any(|i| is_body(i.0));
        let place = place.or((!has_body && !rich.is_empty()).then_some(0));
        if let Some(field) = place.map(|i| rich.swap_remove(i)) {
            if field.unread_bytes > 0 {
                let bytes = field.unread_bytes;
                problems.push(format!("{bytes} bytes of the text could not be read"));
            }
            for formula in field.uncalculated {
                problems.push(format!("a formula was not calculated: {formula}"));
            }
            text = Some(html_part(&for_mails(&field.html), &mark));
        } else {
            let plain = |i: &&Item<'_>| {
                is_body(i.0)
                    && matches!(i.1, FieldKind::Text | FieldKind::TextList)
                    && i.2.type_flags & ITEM_SEALED == 0
            };
            if let Some((_, kind, item)) = items.iter().find(plain) {
                let value = item.render(*kind).replace("\r\n", "\n");
                let value = value.replace('\n', "\r\n");
                let kind = "Content-Type: text/plain; charset=UTF-8\r\n";
                text = Some(encoded_part(kind, value.as_bytes()));
            }
        }
        let mut parts = vec![text.unwrap_or_else(|| b"\r\n".to_vec())];
        for file in self.file_objects(note) {
            match self.read_file_object(&file) {
                Ok(data) => {
                    let name = file_name(&file.name);
                    let headers = format!(
                        "Content-Type: application/octet-stream\r\n\
                         Content-Disposition: attachment;\r\n {name}\r\n"
                    );
                    parts.push(encoded_part(&headers, &data));
                }
                Err(error) => {
                    problems.push(format!("the file {:?} is missing: {error}", file.name));
                }
            }
        }
        let mut out = container("mixed", &format!("{mark}0"), parts);
        if !out.ends_with(b"\r\n") {
            out.extend_from_slice(b"\r\n");
        }
        out
    }
}

fn is_body(name: &str) -> bool {
    name.eq_ignore_ascii_case("Body")
}

struct Header {
    lines: Vec<u8>,
    date_is_missing: bool,
    has_version: bool,
    /// Names without an address.
    unknown: Vec<String>,
}

impl Header {
    fn new(items: &[Item<'_>], addresses: &AddressBook) -> Self {
        let texts = |wanted: &str| -> Vec<String> {
            let found = items.iter().find(|i| i.0.eq_ignore_ascii_case(wanted));
            found.map(texts).unwrap_or_default()
        };
        // A mail from the Internet stays as it is, also without a date.
        let mut out = Self {
            lines: Vec::new(),
            date_is_missing: !items
                .iter()
                .any(|i| i.1 == FieldKind::Rfc822Text || i.0.eq_ignore_ascii_case(RECEIVED)),
            has_version: false,
            unknown: Vec::new(),
        };
        let has_parts = items.iter().any(|i| i.1 == FieldKind::MimePart);
        for item in items {
            let &(name, kind, ref value) = item;
            if value.type_flags & ITEM_SEALED != 0 {
                continue;
            }
            if kind == FieldKind::Rfc822Text {
                let Some((name, line)) = value.rfc822_line() else {
                    continue;
                };
                // Those about the contents belong to the parts.
                let is_version = name.eq_ignore_ascii_case(b"MIME-Version");
                let about = name.get(..8);
                if about.is_some_and(|n| n.eq_ignore_ascii_case(b"content-"))
                    || (is_version && !has_parts)
                {
                    continue;
                }
                out.has_version |= is_version;
                push_line(&mut out.lines, line);
                continue;
            }
            // Further lines of header fields that a document can have only once.
            if name.starts_with("ExtraHeaders") {
                for line in value.as_text_list().unwrap_or_default() {
                    if line.contains(':') {
                        push_line(&mut out.lines, line.as_bytes());
                    }
                }
                continue;
            }
            if name.eq_ignore_ascii_case("From") {
                // One who writes for another is only the sender.
                let mut boxes = |name: &str| {
                    let known = texts(&format!("INet{name}"));
                    mailboxes(&texts(name), &known, addresses, &mut out.unknown)
                };
                let (sender, mut from) = (boxes("From"), boxes("Principal"));
                if from.is_empty() || texts("Principal") == texts("From") {
                    from = sender;
                } else {
                    push_words(&mut out.lines, "Sender", &sender, ",");
                }
                push_words(&mut out.lines, "From", &from, ",");
                continue;
            }
            let field = FIELDS.iter().find(|f| f.0.eq_ignore_ascii_case(name));
            let Some(&(_, header, kind)) = field else {
                continue;
            };
            let values = texts(name);
            let first = values.first().map_or("", |v| v.trim());
            match kind {
                Kind::Address => {
                    let known = texts(&format!("INet{name}"));
                    let boxes = mailboxes(&values, &known, addresses, &mut out.unknown);
                    push_words(&mut out.lines, header, &boxes, ",");
                }
                Kind::Date => {
                    let line = value.as_timestamp().and_then(|t| date_line(header, t));
                    out.date_is_missing &= line.is_none();
                    out.lines.extend(line.unwrap_or_default());
                }
                Kind::Text => {
                    push_words(&mut out.lines, header, &text_words(&values.join(" ")), "")
                }
                Kind::Ids => {
                    let ids = values.join(" ");
                    let ids = ids.split_whitespace().map(clean).collect::<Vec<_>>();
                    push_words(&mut out.lines, header, &ids, "");
                }
                Kind::Importance | Kind::Priority => {
                    let word = match (kind, first) {
                        (Kind::Importance, "1") => "High",
                        (Kind::Importance, "3") => "Low",
                        (Kind::Priority, "H" | "h") => "1",
                        (Kind::Priority, "L" | "l") => "5",
                        _ => continue,
                    };
                    push_words(&mut out.lines, header, &[word.to_owned()], "");
                }
            }
        }
        out
    }
}

/// The entries of a field with text.
fn texts(item: &Item<'_>) -> Vec<String> {
    let &(_, kind, ref value) = item;
    if value.type_flags & ITEM_SEALED != 0 {
        return Vec::new();
    }
    match kind {
        FieldKind::Text => vec![value.as_text()],
        FieldKind::TextList => value.as_text_list().unwrap_or_default(),
        FieldKind::Rfc822Text => match value.as_rfc822() {
            Some(crate::Rfc822Value::Text(text)) => vec![text],
            Some(crate::Rfc822Value::List(list)) => list,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Add a header field in its original form. It cannot end the header, or begin
/// another field.
fn push_line(out: &mut Vec<u8>, line: &[u8]) {
    let lines = line.split(|&b| b == b'\n').map(|l| match l {
        [text @ .., b'\r'] => text,
        text => text,
    });
    let lines = lines.filter(|l| !l.iter().all(|b| b" \t".contains(b)));
    for (i, line) in lines.enumerate() {
        if i > 0 && !line.starts_with(b" ") && !line.starts_with(b"\t") {
            out.push(b' ');
        }
        out.extend(line.iter().filter(|&&b| b != b'\r' && b != 0));
        out.extend_from_slice(b"\r\n");
    }
}

/// Add a header field made of words, which are divided into lines. Without a
/// word there is no field.
fn push_words(out: &mut Vec<u8>, name: &str, words: &[String], separator: &str) {
    let mut width = name.len() + 1;
    for (i, word) in words.iter().enumerate() {
        if i == 0 {
            out.extend_from_slice(name.as_bytes());
            out.push(b':');
        } else {
            out.extend_from_slice(separator.as_bytes());
            width += separator.len();
        }
        if i > 0 && width + 1 + word.len() + separator.len() > LINE {
            out.extend_from_slice(b"\r\n");
            width = 0;
        }
        out.push(b' ');
        out.extend_from_slice(word.as_bytes());
        width += 1 + word.len();
    }
    if !words.is_empty() {
        out.extend_from_slice(b"\r\n");
    }
}

/// Without characters that could divide a line.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// A text as words for a header. All of it is encoded if one character needs it.
fn text_words(text: &str) -> Vec<String> {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = text.trim();
    let fits = |word: &str| word.len() < LINE - 20;
    if text.is_ascii() && !text.contains("=?") && text.split(' ').all(fits) {
        // Spaces in a row stay together.
        let mut words: Vec<String> = Vec::new();
        for word in text.split(' ') {
            match words.last_mut() {
                Some(last) if word.is_empty() || last.ends_with(' ') || last.is_empty() => {
                    last.push(' ');
                    last.push_str(word);
                }
                _ if word.is_empty() => {}
                _ => words.push(word.to_owned()),
            }
        }
        return words;
    }
    let mut words = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(WORD);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (word, behind) = rest.split_at(end);
        words.push(format!("=?UTF-8?B?{}?=", base64(word.as_bytes())));
        rest = behind;
    }
    words
}

/// Names in Notes, or addresses, as they are written in the header of a mail.
/// `internet` has the addresses that Notes knew for them, or `.`. Names for which
/// there is no address are added to `unknown`.
fn mailboxes(
    names: &[String],
    internet: &[String],
    addresses: &AddressBook,
    unknown: &mut Vec<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let name = clean(name);
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let known = internet.get(i).map(|a| address(a)).unwrap_or_default();
        let (name, address) = match name.strip_suffix('>').and_then(|n| n.rsplit_once('<')) {
            Some((phrase, found)) if found.contains('@') => (
                phrase.trim().trim_matches('"').replace("\\\"", "\""),
                address(found),
            ),
            _ if !name.contains(['/', ' ', '=', '"']) && name.contains('@') => {
                (String::new(), address(name))
            }
            _ => (abbreviate(name), String::new()),
        };
        let mut address = if known.contains('@') { known } else { address };
        if address.is_empty() {
            match addresses.address_of(&name) {
                Some(found) => address = found.to_owned(),
                None if unknown.contains(&name) => {}
                None => unknown.push(name.clone()),
            }
        }
        let phrase = match name.is_ascii() && !name.contains("=?") {
            true if name.is_empty() => String::new(),
            true => {
                let name = name.replace('\\', "\\\\").replace('"', "\\\"");
                format!("\"{name}\"")
            }
            false => text_words(&name).join("\r\n "),
        };
        out.push(match (phrase.is_empty(), address.is_empty()) {
            (true, _) => address,
            (_, true) => phrase,
            _ => format!("{phrase} <{address}>"),
        });
    }
    out
}

fn address(text: &str) -> String {
    let text = text.rsplit('<').next().unwrap_or_default();
    let is_part = |c: &char| !c.is_control() && !c.is_whitespace() && !"<>,;\"".contains(*c);
    text.chars().filter(is_part).collect()
}

fn date_line(name: &str, time: Timedate) -> Option<Vec<u8>> {
    // 2026-12-22T10:00:00.00+01:00, or only the date
    let text = time.iso8601()?;
    let (date, clock) = match text.split_once('T') {
        Some(found) => found,
        None => (&text[..], "00:00:00+00:00"),
    };
    let mut numbers = date.split('-').map(|n| n.parse::<i64>().ok());
    let (year, month, day) = (numbers.next()??, numbers.next()??, numbers.next()??);
    let month_name = "JanFebMarAprMayJunJulAugSepOctNovDec";
    let month_name = month_name.get(3 * (usize::try_from(month).ok()?.checked_sub(1)?)..)?;
    // Zeller's congruence, 0 is a Saturday.
    let (y, m) = if month < 3 {
        (year - 1, month + 12)
    } else {
        (year, month)
    };
    let weekday = (day + 13 * (m + 1) / 5 + y + y / 4 - y / 100 + y / 400).rem_euclid(7);
    let weekday = "SatSunMonTueWedThuFri".get(3 * weekday as usize..)?;
    let zone = clock.get(clock.len().checked_sub(6)?..)?.replace(':', "");
    let line = format!(
        "{name}: {}, {day} {} {year} {} {zone}\r\n",
        weekday.get(..3)?,
        month_name.get(..3)?,
        clock.get(..8)?
    );
    Some(line.into_bytes())
}

/// The value of a header field of a part in lower case.
fn header_value(headers: &[u8], name: &str) -> Option<String> {
    let (start, end) = header_range(headers, name)?;
    let value = String::from_utf8_lossy(&headers[start + name.len() + 1..end]);
    Some(value.trim().to_ascii_lowercase())
}

/// Where a header field is, with the line end.
fn header_range(headers: &[u8], name: &str) -> Option<(usize, usize)> {
    let mut found = None;
    let mut at = 0;
    for line in headers.split_inclusive(|&b| b == b'\n') {
        let goes_on = line.starts_with(b" ") || line.starts_with(b"\t");
        match &mut found {
            Some((_, end)) if goes_on => *end = at + line.len(),
            Some(_) => break,
            None => {
                let start = line.get(..name.len());
                if start.is_some_and(|s| s.eq_ignore_ascii_case(name.as_bytes()))
                    && line.get(name.len()) == Some(&b':')
                {
                    found = Some((at, at + line.len()));
                }
            }
        }
        at += line.len();
    }
    found
}

/// Write a part. Notes has decoded some of them, which could not be sent so.
fn encode_again(out: &mut Vec<u8>, part: &MimePart<'_>, data: &[u8], in_file: bool) {
    const ENCODING: &str = "Content-Transfer-Encoding";
    let mark = part.boundary;
    let mark = mark.strip_prefix(b"\r\n").unwrap_or(mark);
    let mark = mark.strip_suffix(b"\r\n").unwrap_or(mark);
    let is_plain = || {
        let mut lines = data.split(|&b| b == b'\n');
        // A line like the boundary would end the part.
        lines.all(|l| l.len() <= LONGEST_LINE && (mark.is_empty() || !l.starts_with(mark)))
    };
    let kind = header_value(part.headers, "Content-Type");
    let is_text = kind.map_or(true, |k| k.starts_with("text/"));
    // Applications can store other data without saying so.
    let is_binary = data.contains(&0) || (!is_text && !data.is_ascii());
    let encode = match header_value(part.headers, ENCODING).as_deref() {
        Some("binary") => true,
        Some("8bit" | "7bit") | None => is_binary || (in_file && !is_plain()),
        _ => false,
    };
    if !encode {
        out.extend_from_slice(part.headers);
        out.extend_from_slice(data);
        return;
    }
    let (start, end) = header_range(part.headers, ENCODING).unwrap_or((0, 0));
    out.extend_from_slice(&part.headers[..start]);
    let _ = std::io::Write::write_fmt(out, format_args!("{ENCODING}: base64\r\n"));
    out.extend_from_slice(&part.headers[end..]);
    push_base64(out, data);
}

fn push_base64(out: &mut Vec<u8>, data: &[u8]) {
    // Whole lines are three quarters of this many bytes.
    for (i, line) in data.chunks(LINE / 4 * 3).enumerate() {
        if i > 0 {
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(base64(line).as_bytes());
    }
}

/// A part with its headers.
fn encoded_part(headers: &str, data: &[u8]) -> Vec<u8> {
    let mut out = headers.as_bytes().to_vec();
    out.extend_from_slice(b"Content-Transfer-Encoding: base64\r\n\r\n");
    push_base64(&mut out, data);
    out
}

/// Parts in a container, if there is more than one.
fn container(kind: &str, boundary: &str, mut parts: Vec<Vec<u8>>) -> Vec<u8> {
    if parts.len() == 1 {
        return parts.pop().unwrap_or_default();
    }
    let mut out =
        format!("Content-Type: multipart/{kind};\r\n boundary=\"{boundary}\"\r\n").into_bytes();
    for part in parts {
        let _ = std::io::Write::write_fmt(&mut out, format_args!("\r\n--{boundary}\r\n"));
        out.extend_from_slice(&part);
    }
    let _ = std::io::Write::write_fmt(&mut out, format_args!("\r\n--{boundary}--\r\n"));
    out
}

/// The HTML of a rich text as a part, together with its pictures.
fn html_part(html: &str, mark: &str) -> Vec<u8> {
    // Only markup has these characters, those of the text are escaped.
    const PICTURE: &str = "<img src=\"data:image/";
    let mut page = format!(
        "<!DOCTYPE html>\r\n<html>\r\n<head>\r\n\
         <meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\">\r\n\
         <style>{RICH_TEXT_CSS}</style>\r\n</head>\r\n<body>\r\n<div class=\"rt\" style=\"{FONT}\">\r\n"
    );
    let mut pictures: Vec<(&str, &str)> = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(PICTURE) {
        page.push_str(&rest[..at]);
        rest = &rest[at + PICTURE.len()..];
        let end = rest.find('"').unwrap_or(rest.len());
        let (kind, data) = rest[..end].split_once(";base64,").unwrap_or_default();
        let known = pictures.iter().position(|p| *p == (kind, data));
        let number = known.unwrap_or_else(|| {
            pictures.push((kind, data));
            pictures.len() - 1
        });
        let _ = write!(page, "<img src=\"cid:{}@nsf-lens", number + 1);
        rest = &rest[end..];
    }
    page.push_str(rest);
    page.push_str("</div>\r\n</body>\r\n</html>\r\n");
    let headers = "Content-Type: text/html; charset=UTF-8\r\n";
    let mut parts = vec![encoded_part(headers, page.as_bytes())];
    for (i, (kind, data)) in pictures.into_iter().enumerate() {
        let (number, ending) = (i + 1, kind.replace("jpeg", "jpg"));
        let mut part = format!(
            "Content-Type: image/{kind}\r\n\
             Content-Disposition: inline; filename=\"image{number}.{ending}\"\r\n\
             Content-ID: <{number}@nsf-lens>\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n"
        );
        for (i, line) in data.as_bytes().chunks(LINE).enumerate() {
            if i > 0 {
                part.push_str("\r\n");
            }
            part.push_str(&String::from_utf8_lossy(line));
        }
        parts.push(part.into_bytes());
    }
    container("related", &format!("{mark}1"), parts)
}

/// The parameter with the name of a file.
fn file_name(name: &str) -> String {
    let name = clean(name);
    if name.is_ascii() && !name.contains(['"', '\\']) {
        return format!("filename=\"{name}\"");
    }
    let mut out = "filename*=UTF-8''".to_owned();
    for byte in name.bytes() {
        match byte.is_ascii_alphanumeric() || b"._-".contains(&byte) {
            true => out.push(byte.into()),
            false => drop(write!(out, "%{byte:02X}")),
        }
    }
    out
}

/// The font of a rich text, unless it says something else.
const FONT: &str = "font-family:Helvetica,Arial,sans-serif;font-size:10pt;color:#000000";

/// Change the HTML of a rich text so that mail programs show it as intended.
/// The HTML is our own, so that each element has its end.
///
/// Many of them ignore the style sheet of a mail, and would show elements that
/// are only marked as hidden. So those are removed, and the others get their
/// styles.
fn for_mails(html: &str) -> String {
    let mut out = String::with_capacity(2 * html.len());
    // The element that is left out, and how many of its name are open.
    let mut skipped: Option<(&str, usize)> = None;
    // The colors of the borders of the open tables.
    let mut colors: Vec<&str> = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        let end = rest[at..].find('>').map_or(rest.len(), |n| at + n + 1);
        let tag = &rest[at..end];
        let is_end = tag.starts_with("</");
        let name = tag.trim_start_matches(['<', '/']);
        let name = &name[..name.find([' ', '>']).unwrap_or(name.len())];
        if skipped.is_none() {
            out.push_str(&rest[..at]);
        }
        rest = &rest[end..];
        match &mut skipped {
            Some((element, open)) if *element == name => {
                *open = if is_end { *open - 1 } else { *open + 1 };
                if *open == 0 {
                    skipped = None;
                }
            }
            Some(_) => {}
            None if is_end => {
                if name == "table" {
                    colors.pop();
                }
                out.push_str(tag);
            }
            None if is_hidden(tag) => skipped = Some((name, 1)),
            None => {
                if name == "table" {
                    colors.push(style(tag, "border-color").unwrap_or("#000000"));
                }
                let color = colors.last().unwrap_or(&"#000000");
                push_styled(&mut out, tag, name, color, rest);
                // Without contents, a line would have no height.
                let is_line = matches!(name, "div" | "li");
                if is_line && rest.strip_prefix("</").is_some_and(|r| r.starts_with(name)) {
                    out.push_str("<br>");
                }
            }
        }
    }
    if skipped.is_none() {
        out.push_str(rest);
    }
    out
}

/// Add a tag with the styles that the style sheet has for it. `color` is the one
/// of the borders of the table, and `behind` the HTML after the tag.
fn push_styled(out: &mut String, tag: &str, name: &str, color: &str, behind: &str) {
    let class = tag
        .split(" class=\"")
        .nth(1)
        .and_then(|c| c.split('"').next());
    let mut css = match (name, class) {
        ("div" | "li", Some("nowrap")) => "white-space:pre".to_owned(),
        ("div", Some("label")) => "white-space:pre-wrap;font-weight:bold".to_owned(),
        ("div" | "li", _) => "white-space:pre-wrap".to_owned(),
        ("ul" | "ol", _) => "margin:0;padding-left:1.5em".to_owned(),
        // The colors and fonts outside of a table do not always count inside.
        ("td", _) => format!("border:1px solid {color};padding:2px 4px;vertical-align:top;{FONT}"),
        ("table", _) => "border-collapse:collapse;border-style:none".to_owned(),
        ("img", _) => "vertical-align:bottom".to_owned(),
        (_, Some("popup")) => "border-bottom:1px dotted".to_owned(),
        (_, Some("button")) => {
            "border:1px solid #808080;padding:0 .5em;background:#e8e8e8".to_owned()
        }
        (_, Some("missing")) => "color:#808080;font-style:italic".to_owned(),
        _ => return out.push_str(tag),
    };
    let own = style(tag, "");
    let before = match own {
        // The more special ones come last.
        Some(own) => {
            css.push(';');
            css.push_str(own);
            &tag[..tag.find(" style=\"").unwrap_or(tag.len())]
        }
        None => tag.trim_end_matches('>'),
    };
    out.push_str(before);
    // Notes needs these attributes when it turns a mail into rich text.
    match name {
        "table" => {
            let cell = behind.find("<td").map_or("", |at| &behind[at..]);
            let cell = &cell[..cell.find('>').unwrap_or(0)];
            let without = style(cell, "border-width").is_some_and(|b| b == "0px 0px 0px 0px");
            let border = u8::from(!without);
            let _ = write!(
                out,
                " border=\"{border}\" cellspacing=\"0\" cellpadding=\"2\""
            );
        }
        "td" => {
            if let Some(color) = style(tag, "background").filter(|c| c.starts_with('#')) {
                let _ = write!(out, " bgcolor=\"{color}\"");
            }
        }
        _ => {}
    }
    let _ = write!(out, " style=\"{css}\"");
    // What follows the styles, with the end of the tag.
    let after = own.and_then(|own| tag[before.len() + 8..].get(own.len() + 1..));
    out.push_str(after.unwrap_or(">"));
}

/// The value of a property in the attribute `style` of a tag, or with an empty
/// name the whole attribute.
fn style<'a>(tag: &'a str, property: &str) -> Option<&'a str> {
    // Quotation marks inside of attributes are escaped.
    let all = tag.split(" style=\"").nth(1)?.split('"').next()?;
    if property.is_empty() {
        return Some(all);
    }
    let mut parts = all.split(';').filter_map(|p| p.split_once(':'));
    parts.find(|p| p.0 == property).map(|p| p.1)
}

/// Does the tag have the attribute `hidden`, outside of quoted values?
fn is_hidden(tag: &str) -> bool {
    let outside = tag.split('"').step_by(2);
    let mut words = outside.flat_map(|t| t.split([' ', '>']));
    words.any(|w| w == "hidden")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn names_with_addresses() {
        let mut unknown = Vec::new();
        let names = strings(&[
            "CN=Eva Muster/O=Acme",
            "CN=Max/O=Acme",
            "a@example",
            "\"M, Eva\" <b@example>",
            "Jörg <c@example>",
            "Say \"x\"",
            "",
        ]);
        let boxes = mailboxes(
            &names,
            &strings(&["eva@example", "."]),
            &AddressBook::default(),
            &mut unknown,
        );
        assert_eq!(unknown, ["Max/Acme", "Say \"x\""]);
        let expected = [
            "\"Eva Muster/Acme\" <eva@example>",
            "\"Max/Acme\"",
            "a@example",
            "\"M, Eva\" <b@example>",
            "=?UTF-8?B?SsO2cmc=?= <c@example>",
            "\"Say \\\"x\\\"\"",
        ];
        assert_eq!(boxes, expected);
    }

    #[test]
    fn a_value_cannot_add_a_header_field() {
        let mut out = Vec::new();
        push_line(&mut out, b"X-A: 1\r\n\r\nBcc: x\n\ty\r\n");
        push_words(&mut out, "Subject", &text_words("a\r\nBcc: b"), "");
        let to = mailboxes(
            &strings(&["a@example>\r\nBcc: b"]),
            &[],
            &AddressBook::default(),
            &mut Vec::new(),
        );
        push_words(&mut out, "To", &to, ",");
        let text = String::from_utf8(out).unwrap();
        assert_eq!(
            text,
            "X-A: 1\r\n Bcc: x\r\n\ty\r\nSubject: a  Bcc: b\r\nTo: \"a@example>Bcc: b\"\r\n"
        );
    }

    #[test]
    fn long_header_fields_are_divided() {
        let mut out = Vec::new();
        let text = "€".repeat(40);
        push_words(&mut out, "Subject", &text_words(&text), "");
        push_words(&mut out, "To", &vec!["someone@example".to_owned(); 9], ",");
        let out = String::from_utf8(out).unwrap();
        assert!(out.split("\r\n").all(|l| l.len() <= LINE), "{out}");
        let subject = out.split("\r\nTo: ").next().unwrap();
        let value = subject.trim_start_matches("Subject: ").as_bytes();
        assert_eq!(crate::decode_header_value(value), text);
        assert_eq!(text_words("a  b c "), ["a  b", "c"]);
    }

    #[test]
    fn dates() {
        let line = |text: &str| {
            let time = Timedate::from_iso8601(text).unwrap();
            String::from_utf8(date_line("Date", time).unwrap()).unwrap()
        };
        assert_eq!(
            line("2024-02-29T23:05:09Z"),
            "Date: Thu, 29 Feb 2024 23:05:09 +0000\r\n"
        );
        assert_eq!(
            line("2000-01-01"),
            "Date: Sat, 1 Jan 2000 00:00:00 +0000\r\n"
        );
        assert_eq!(date_line("Date", Timedate::EMPTY), None);
    }

    #[test]
    fn hidden_elements_are_left_out() {
        let html = "<p>a</p><p hidden style=\"x\">b<p>c</p><img alt=\"\"></p>\
                    <p title=\"is hidden \">d &lt;</p><q hidden>e</q>f";
        let expected = "<p>a</p><p title=\"is hidden \">d &lt;</p>f";
        assert_eq!(for_mails(html), expected);
    }

    #[test]
    fn elements_get_their_styles() {
        let html = "<div></div><div class=\"nowrap\" style=\"margin-left:1pt\">a</div>\
                    <span class=\"missing\">b</span><img src=\"x\" alt=\"\">";
        assert_eq!(
            for_mails(html),
            "<div style=\"white-space:pre-wrap\"><br></div>\
             <div class=\"nowrap\" style=\"white-space:pre;margin-left:1pt\">a</div>\
             <span class=\"missing\" style=\"color:#808080;font-style:italic\">b</span>\
             <img src=\"x\" alt=\"\" style=\"vertical-align:bottom\">"
        );
    }

    #[test]
    fn tables_get_their_borders() {
        let html = "<table style=\"width:100%;border-color:#ff0000\"><tr>\
                    <td style=\"background:#00ff00\">a<table><tr>\
                    <td style=\"border-width:0px 0px 0px 0px\">b</td></tr></table></td>\
                    <td colspan=\"2\">c</td></tr></table>";
        let cell = |color: &str| {
            format!("border:1px solid {color};padding:2px 4px;vertical-align:top;{FONT}")
        };
        let table = "cellspacing=\"0\" cellpadding=\"2\" style=\"border-collapse:collapse;border-style:none";
        let (red, black) = (cell("#ff0000"), cell("#000000"));
        assert_eq!(
            for_mails(html),
            format!(
                "<table border=\"1\" {table};width:100%;border-color:#ff0000\"><tr>\
                 <td bgcolor=\"#00ff00\" style=\"{red};background:#00ff00\">a\
                 <table border=\"0\" {table}\"><tr>\
                 <td style=\"{black};border-width:0px 0px 0px 0px\">b</td></tr></table></td>\
                 <td colspan=\"2\" style=\"{red}\">c</td></tr></table>"
            )
        );
    }

    #[test]
    fn pictures_become_parts() {
        let html = "<img src=\"data:image/png;base64,AAAA\" alt=\"\">\
                    <img src=\"data:image/jpeg;base64,BBBB\"><img src=\"data:image/png;base64,AAAA\">";
        let part = String::from_utf8(html_part(html, "mark")).unwrap();
        assert!(part.starts_with("Content-Type: multipart/related;\r\n boundary=\"mark1\"\r\n"));
        assert_eq!(part.matches("\r\n--mark1\r\n").count(), 3);
        assert!(part.contains("filename=\"image2.jpg\"\r\nContent-ID: <2@nsf-lens>\r\n"));
        assert!(part.ends_with("\r\n\r\nBBBB\r\n--mark1--\r\n"));
        let page = part.split("\r\n\r\n").nth(2).unwrap().replace("\r\n", "");
        let page = page.split("--mark1").next().unwrap();
        let page = crate::decode_transfer(Some("base64"), page.as_bytes()).unwrap();
        let page = String::from_utf8(page).unwrap();
        let sources: Vec<_> = page.split("<img src=\"cid:").skip(1).collect();
        let starts = ["1@nsf-lens\" alt", "2@nsf-lens\">", "1@nsf-lens\">"];
        assert_eq!(sources.len(), 3);
        assert!(sources.iter().zip(starts).all(|(s, e)| s.starts_with(e)));
    }

    #[test]
    fn contents_that_cannot_be_sent_are_encoded() {
        let written = |headers: &str, data: &[u8], in_file: bool| {
            let part = MimePart {
                flags: 0,
                part_type: PART_BODY,
                boundary: b"--a\r\n",
                headers: headers.as_bytes(),
                data,
            };
            let mut out = Vec::new();
            encode_again(&mut out, &part, data, in_file);
            String::from_utf8_lossy(&out).into_owned()
        };
        let encoding = "Content-Transfer-Encoding: base64\r\n";
        let zip = "Content-Type: application/zip\r\n\r\n";
        let text = "Content-Type: text/plain\r\n\r\n";
        assert_eq!(written(zip, b"\xFF", false), format!("{encoding}{zip}/w=="));
        assert_eq!(
            written(text, b"a\0b", false),
            format!("{encoding}{text}YQBi")
        );
        assert_eq!(written(text, "ß".as_bytes(), false), format!("{text}ß"));
        // Too long, or like the boundary.
        let long = [b'a'; LONGEST_LINE + 1];
        assert!(written(text, &long, false).starts_with(text));
        assert!(written(text, &long, true).starts_with(encoding));
        assert!(written(text, b"x\r\n--a", true).starts_with(encoding));
        assert!(written(text, b"x\r\n--b", true).starts_with(text));
    }

    #[test]
    fn names_of_files() {
        assert_eq!(file_name("a b.txt"), "filename=\"a b.txt\"");
        assert_eq!(file_name("ß\"\r\n.txt"), "filename*=UTF-8''%C3%9F%22.txt");
    }
}

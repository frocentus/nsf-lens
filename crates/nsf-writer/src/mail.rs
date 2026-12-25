//! Import mails as they are sent on the Internet (`.eml` files).
//!
//! The header fields become fields of the document, each with its value for
//! Notes and its original text. The rest is a MIME message in the field `Body`.
//! Names, types and the division into parts are those of Notes.

use std::borrow::Cow;

use nsf_core::{
    decode_header_value, decode_transfer, encode_lmbcs, read_mime_part, Database, Error, FieldKind,
    MimeEntity, MimeSource, Result, Timedate,
};

use crate::attach::encode_file_name;
use crate::create::{create, Created};
use crate::edit::{encode_text, put_time, put_u16, refuse, Encoded};
use crate::mime::{
    encoded, part_item, text_value, PartFile, BODY, EPILOG, FILE_IN_DOCUMENT, HOST_STREAM, IN_FILE,
    MAX_PART, PROLOG,
};
use crate::record::same_name;
use crate::FieldValue;

const BODY_FIELD: &str = "Body";
const DELIVERED: &str = "DeliveredDate";
/// Type of a part that is a message. Its own parts follow.
const MESSAGE: u8 = 5;
/// The file has its contents as in the mail, with their transfer encoding.
const FILE_AS_SENT: usize = FILE_IN_DOCUMENT | 8;
/// What Notes sets for S/MIME, instead of `IN_FILE`.
const SMIME_IN_FILE: u32 = 4;
/// Containers and messages in each other.
const MAX_DEPTH: usize = 100;
/// Longer header fields are not available to views, which leaves room for others.
const MAX_SUMMARY: usize = 16_000;
/// Longest part of a file name before its ending.
const MAX_STEM: usize = 150;

const DESCRIPTOR: usize = 14;
const ADDRESS: u8 = 0;
const DATE: u8 = 1;
const TEXT: u8 = 2;
/// Set by Notes for all header fields.
const FORMAT: u8 = 8;
const LIST: u8 = 0x10;

/// A header field that Notes knows: its name, that of the field in Notes, the
/// type, and if a document can have several.
type Known = (&'static str, &'static str, u8, bool);

const KNOWN: &[Known] = &[
    ("From", "From", ADDRESS, true),
    ("To", "SendTo", ADDRESS, true),
    ("Cc", "CopyTo", ADDRESS, true),
    ("Bcc", "BlindCopyTo", ADDRESS, true),
    ("Reply-To", "ReplyTo", ADDRESS, true),
    ("Sender", "Sender", ADDRESS, true),
    ("Apparently-To", "Apparently_To", ADDRESS, true),
    ("Resent-From", "Resent_From", ADDRESS, true),
    ("Resent-To", "Resent_To", ADDRESS, true),
    ("Resent-Cc", "Resent_cc", ADDRESS, true),
    ("Resent-Bcc", "Resent_bcc", ADDRESS, true),
    ("Resent-Reply-To", "Resent_Reply_To", ADDRESS, true),
    ("Resent-Sender", "Resent_Sender", ADDRESS, true),
    ("Return-Receipt-To", "Return_Receipt_To", ADDRESS, false),
    (
        "Disposition-Notification-To",
        "Disposition_Notification_To",
        ADDRESS,
        false,
    ),
    ("Date", "PostedDate", DATE, false),
    ("Resent-Date", "Resent_Date", DATE, false),
    ("Expiry-Date", "ExpireDate", DATE, false),
    ("Reply-By", "ReplyDate", DATE, false),
    ("Subject", "Subject", TEXT, false),
    ("Message-ID", "$MessageID", TEXT, false),
    ("Resent-Message-ID", "Resent_Message_ID", TEXT, false),
    ("In-Reply-To", "In_Reply_To", TEXT, false),
    ("References", "References", TEXT, false),
    ("Keywords", "Keywords", TEXT, false),
    ("Comments", "Comments", TEXT, false),
    ("Importance", "Importance", TEXT, false),
    ("Sensitivity", "$KeepPrivate", TEXT, false),
    ("X-Priority", "DeliveryPriority", TEXT, false),
    ("X-Mailer", "$Mailer", TEXT, false),
    ("X-Newsreader", "$Newsreader", TEXT, false),
    ("MIME-Version", "MIME_Version", TEXT, false),
    ("Newsgroups", "Newsgroups", TEXT, false),
    ("Encrypted", "Encrypted", TEXT, false),
    ("Auto-Submitted", "Auto-submitted", TEXT, false),
    ("Return-Path", "Return_Path", TEXT, false),
    (
        "Authentication-Results",
        "Authentication_Results",
        TEXT,
        false,
    ),
    ("List-Archive", "List-Archive", TEXT, false),
    ("List-Help", "List-Help", TEXT, false),
    ("List-Id", "List-Id", TEXT, false),
    ("List-Owner", "List-Owner", TEXT, false),
    ("List-Post", "List-Post", TEXT, false),
    ("List-Subscribe", "List-Subscribe", TEXT, false),
    ("List-Unsubscribe", "List-Unsubscribe", TEXT, false),
    ("Body", "$BodyHeader", TEXT, true),
];

/// Of these, Notes keeps the first one, and the original text of the others in
/// this list.
const REPEATED: [&str; 3] = ["Authentication-Results", "Received-SPF", "DKIM-Signature"];
const REPEATED_FIELD: &str = "ExtraHeaders00001";

/// Notes writes these for itself, and does not keep them.
const LEFT_OUT: [&str; 5] = [
    "PostedDate",
    DELIVERED,
    "X-KeepSent",
    "X-MIMETrack",
    "X-Notes-Item",
];

const TRANSFER_ENCODING: &str = "Content-Transfer-Encoding";
const CONTENT_TYPE: &str = "Content-Type";
const PLAIN_TEXT: Header<'_> = Header {
    name: CONTENT_TYPE.as_bytes(),
    value: b" text/plain",
    line: b"Content-Type: text/plain\r\n",
};
/// The order in which Notes stores the headers of a part. Others come before.
const PART_HEADERS: [&str; 8] = [
    CONTENT_TYPE,
    "Content-Disposition",
    "Content-MD5",
    "Content-Language",
    "Content-Description",
    "Content-ID",
    "Content-Base",
    "Content-Location",
];

/// Create a document from a mail, the contents of an `.eml` file.
///
/// `fields` are further fields, usually `Form` with the value `Memo`. A header
/// field that would have the same name is left out, and `Body` is the message.
/// All else is as with [`crate::create_document`].
///
/// Header fields of which a document can have only one usually keep the last
/// value. Those that Notes writes for itself, such as `X-Notes-Item`, and dates
/// that cannot be read are left out. Signed and encrypted messages are stored
/// unchanged. The time in the first `Received` field becomes `DeliveredDate`,
/// which tells received mails from sent ones.
pub fn import_mail(
    db: &Database,
    mail: &[u8],
    fields: &[(&str, FieldValue<'_>)],
    created: Timedate,
) -> Result<Created> {
    if fields
        .iter()
        .any(|(_, value)| matches!(value, FieldValue::Mime(_)))
    {
        return Err(refuse(
            BODY_FIELD,
            "a mail cannot have a second MIME message",
        ));
    }
    let is_given = |name: &str| fields.iter().any(|(f, _)| f.eq_ignore_ascii_case(name));
    if is_given(BODY_FIELD) {
        return Err(refuse(BODY_FIELD, "is the message of the mail"));
    }
    let mail = with_line_ends(mail);
    let mail = match mail.starts_with(b"From ") {
        // The line that separates mails in mailbox files.
        true => &mail[next_line(&mail, 0)..],
        false => &mail[..],
    };
    let (headers, body) = split_headers(mail);
    let (own, rest): (Vec<_>, Vec<_>) = headers.fields.iter().partition(|h| !is_about_contents(h));
    let mut more = header_fields(&own, fields)?;
    let received = own.iter().find(|h| h.is("Received"));
    let received = received.and_then(|h| h.value.rsplit(|&b| b == b';').next());
    let received = received.and_then(|date| parse_date(&decode_header_value(date)));
    if let Some(time) = received.filter(|_| !is_given(DELIVERED)) {
        let mut value = vec![0; 8];
        put_time(&mut value, 0, time);
        let value = Encoded {
            flags: 0,
            kind: FieldKind::Time,
            summary: None,
            values: vec![value],
            files: Vec::new(),
        };
        more.push((DELIVERED.into(), value));
    }
    more.push(("$SMTPNotFromNotes".into(), text_value("1")));

    let mut parts = Parts::default();
    let headers = Headers {
        fields: rest,
        separated: headers.separated,
    };
    // Notes can neither show nor convert a message without anything in it.
    let body = if body.is_empty() { b"\r\n" } else { body };
    parts.part(&headers, body, b"", Context::default())?;
    if parts.has_calendar {
        more.push(("$NoteContainsIcal".into(), text_value("1")));
    }
    more.push((
        BODY_FIELD.into(),
        encoded(BODY_FIELD, parts.items, parts.files)?,
    ));
    create(db, fields, more, None, created)
}

/// Files that were saved on other systems can have single line feeds.
fn with_line_ends(mail: &[u8]) -> Cow<'_, [u8]> {
    let first = mail.iter().position(|&b| b == b'\n');
    if first.map_or(true, |at| at > 0 && mail[at - 1] == b'\r') {
        return mail.into();
    }
    let mut out = Vec::with_capacity(mail.len() + mail.len() / 32);
    for &byte in mail {
        if byte == b'\n' && out.last() != Some(&b'\r') {
            out.push(b'\r');
        }
        out.push(byte);
    }
    out.into()
}

fn trim_end(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().rposition(|b| !b.is_ascii_whitespace());
    &bytes[..end.map_or(0, |at| at + 1)]
}

fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().take_while(|b| b.is_ascii_whitespace());
    trim_end(&bytes[start.count()..])
}

/// The position after the line that begins or continues at `at`.
fn next_line(bytes: &[u8], at: usize) -> usize {
    let end = bytes[at..].iter().position(|&b| b == b'\n');
    end.map_or(bytes.len(), |end| at + end + 1)
}

/// Without the line end, which is only a line feed in some mails.
fn without_line_end(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// A header field of the mail or of a part.
#[derive(Clone, Copy)]
struct Header<'a> {
    name: &'a [u8],
    /// Everything after the colon, without the line end.
    value: &'a [u8],
    /// With its line ends.
    line: &'a [u8],
}

impl Header<'_> {
    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name.as_bytes())
    }
}

#[derive(Clone)]
struct Headers<'a> {
    fields: Vec<Header<'a>>,
    /// An empty line follows. Otherwise the contents begin with the first line
    /// that is not a header field.
    separated: bool,
}

fn split_headers(bytes: &[u8]) -> (Headers<'_>, &[u8]) {
    let mut fields = Vec::new();
    let mut at = 0;
    let mut separated = false;
    while at < bytes.len() {
        let mut end = next_line(bytes, at);
        if matches!(&bytes[at..end], b"\r\n" | b"\n") {
            at = end;
            separated = true;
            break;
        }
        while matches!(bytes.get(end), Some(b' ' | b'\t')) {
            end = next_line(bytes, end);
        }
        let line = &bytes[at..end];
        let Some(colon) = line.iter().position(|&b| b == b':') else {
            break;
        };
        let name = trim_end(&line[..colon]);
        if name.is_empty() || !name.iter().all(u8::is_ascii_graphic) {
            break;
        }
        let value = &line[colon + 1..];
        fields.push(Header {
            name,
            value: without_line_end(value),
            line,
        });
        at = end;
    }
    (Headers { fields, separated }, &bytes[at..])
}

/// Does this header field of a mail describe the contents? The others become
/// fields of the document.
fn is_about_contents(header: &Header<'_>) -> bool {
    let start = header.name.get(.."content-".len());
    start.is_some_and(|s| s.eq_ignore_ascii_case(b"content-"))
}

/// The fields of the document for these header fields.
fn header_fields(
    headers: &[Header<'_>],
    given: &[(&str, FieldValue<'_>)],
) -> Result<Vec<(String, Encoded)>> {
    struct Field {
        name: String,
        known: bool,
        values: Vec<Vec<u8>>,
    }
    let mut out: Vec<Field> = Vec::new();
    let mut repeated = Vec::new();
    for header in headers {
        if LEFT_OUT.iter().any(|name| header.is(name)) {
            continue;
        }
        let known = KNOWN.iter().find(|k| header.is(k.0));
        let (name, kind, several) = match known {
            Some(&(_, name, kind, several)) => (name.to_owned(), kind, several),
            None => (field_name(header.name), TEXT, header.is("Received")),
        };
        let taken = given.iter().any(|(f, _)| f.eq_ignore_ascii_case(&name));
        if taken || name.eq_ignore_ascii_case(BODY_FIELD) {
            continue;
        }
        let Some(value) = header_value(&name, header, kind)? else {
            continue;
        };
        let known = known.is_some();
        let same = |f: &Field| f.known == known && f.name.eq_ignore_ascii_case(&name);
        match out.iter().position(same) {
            Some(at) if several => out[at].values.push(value),
            Some(_) if REPEATED.iter().any(|name| header.is(name)) => {
                let line = without_line_end(header.line);
                repeated.push(encode_lmbcs(
                    &String::from_utf8_lossy(line).replace('\0', ""),
                ));
            }
            found => {
                if let Some(at) = found {
                    out.remove(at);
                }
                out.push(Field {
                    name,
                    known,
                    values: vec![value],
                });
            }
        }
    }
    // A header field called `SendTo` is not a recipient.
    let known: Vec<_> = out
        .iter()
        .filter(|f| f.known)
        .map(|f| f.name.clone())
        .collect();
    out.retain(|f| f.known || !known.iter().any(|k| k.eq_ignore_ascii_case(&f.name)));
    let fields = out.into_iter().map(|field| {
        let long = field.values.iter().any(|v| v.len() > MAX_SUMMARY);
        let value = Encoded {
            flags: 0,
            kind: FieldKind::Rfc822Text,
            summary: Some(field.known && !long),
            values: field.values,
            files: Vec::new(),
        };
        (field.name, value)
    });
    let mut fields: Vec<_> = fields.collect();
    if !repeated.is_empty() {
        let value = Encoded {
            flags: 0,
            kind: FieldKind::TextList,
            summary: Some(false),
            values: vec![text_list(REPEATED_FIELD, &repeated)?],
            files: Vec::new(),
        };
        fields.push((REPEATED_FIELD.into(), value));
    }
    Ok(fields)
}

fn text_list(field: &str, entries: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut list = Vec::new();
    for n in std::iter::once(entries.len()).chain(entries.iter().map(Vec::len)) {
        let n = u16::try_from(n).map_err(|_| too_long(field))?;
        list.extend(n.to_le_bytes());
    }
    list.extend(entries.concat());
    Ok(list)
}

/// The name of the field for an ASCII name of a header field.
fn field_name(name: &[u8]) -> String {
    let mut out = String::with_capacity(name.len());
    for &byte in name {
        match byte {
            b'-' => out.push('_'),
            _ if byte.is_ascii_alphanumeric() => out.push(byte.into()),
            _ => out.push_str(&format!("${byte:02X}")),
        }
    }
    out
}

/// The value of an item for a header field, or `None` if it is not a valid date.
fn header_value(field: &str, header: &Header<'_>, kind: u8) -> Result<Option<Vec<u8>>> {
    let blank = |b: &&u8| matches!(b, b' ' | b'\t');
    let space = header.value.iter().take_while(blank).count();
    let original = &header.value[space..];
    let text = decode_header_value(original);
    let text = text.trim().replace('\0', "");
    let mut flags = kind | FORMAT;
    let mut end = &b"\r\n"[..];
    let native = match kind {
        ADDRESS => {
            // The commas are only clear before the names are decoded.
            let raw = String::from_utf8_lossy(original).replace("\r\n", "");
            let mut addresses = Vec::new();
            for address in split_addresses(&raw) {
                addresses.push(encode_text(field, &address_text(address))?);
            }
            match &mut addresses[..] {
                [] => encode_text(field, &text)?,
                [one] => std::mem::take(one),
                _ => {
                    flags |= LIST;
                    text_list(field, &addresses)?
                }
            }
        }
        DATE => {
            end = b"";
            flags = DATE | FORMAT;
            let Some(time) = parse_date(&text) else {
                return Ok(None);
            };
            let mut bytes = vec![0; 8];
            put_time(&mut bytes, 0, time);
            bytes
        }
        _ => encode_text(field, &text)?,
    };
    let mut out = vec![0; DESCRIPTOR];
    out[0] = DESCRIPTOR as u8;
    out[2] = flags;
    let sizes = [
        native.len(),
        header.name.len(),
        1 + space,
        original.len() + end.len(),
    ];
    for (i, size) in sizes.into_iter().enumerate() {
        put_u16(&mut out, 6 + 2 * i, size, "header field").map_err(|_| too_long(field))?;
    }
    for bytes in [
        &native,
        header.name,
        b":",
        &header.value[..space],
        original,
        end,
    ] {
        out.extend_from_slice(bytes);
    }
    Ok(Some(out))
}

fn too_long(field: &str) -> Error {
    refuse(field, "the header field is too long")
}

/// The addresses of a list, without the names of groups.
fn split_addresses(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut comment) = (0, 0);
    let (mut quoted, mut angle, mut escaped) = (false, false, false);
    for (at, c) in text.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match c {
            '\\' if quoted || comment > 0 => escaped = true,
            '"' if comment == 0 => quoted = !quoted,
            _ if quoted => {}
            '(' => comment += 1,
            ')' if comment > 0 => comment -= 1,
            _ if comment > 0 => {}
            '<' => angle = true,
            '>' => angle = false,
            ',' | ';' if !angle => {
                out.push(&text[start..at]);
                start = at + 1;
            }
            ':' if !angle => start = at + 1,
            _ => {}
        }
    }
    out.push(&text[start..]);
    let addresses = out.into_iter().map(str::trim);
    addresses.filter(|a| !a.is_empty()).collect()
}

/// As Notes stores it: with the name in quotation marks.
fn address_text(address: &str) -> String {
    let decoded = |text: &str| decode_header_value(text.as_bytes()).replace('\0', "");
    let parts = address.strip_suffix('>').and_then(|a| a.rsplit_once('<'));
    let Some((name, address)) = parts else {
        return decoded(address);
    };
    let name = name.trim();
    let quoted = name.strip_prefix('"').and_then(|n| n.strip_suffix('"'));
    let name = match quoted {
        Some(inside) => decoded(inside),
        None => decoded(name).replace('\\', "\\\\").replace('"', "\\\""),
    };
    match name.is_empty() {
        true => format!("<{address}>"),
        false => format!("\"{name}\" <{address}>"),
    }
}

/// Read a date like `Tue, 22 Dec 2026 10:00:00 +0100`. The day of the week, the
/// seconds, the time of day and the time zone can be missing.
fn parse_date(text: &str) -> Option<Timedate> {
    let mut plain = String::new();
    let mut comment = 0;
    for c in text.chars() {
        match c {
            '(' => comment += 1,
            ')' if comment > 0 => comment -= 1,
            _ if comment > 0 => {}
            ',' => plain.push(' '),
            _ => plain.push(c),
        }
    }
    let mut words = plain.split_whitespace().peekable();
    words.next_if(|w| w.starts_with(|c: char| c.is_ascii_alphabetic()));
    let number = |text: &str, max: u32| {
        let digits =
            !text.is_empty() && text.len() <= 4 && text.bytes().all(|b| b.is_ascii_digit());
        digits
            .then(|| text.parse().ok())?
            .filter(|&n: &u32| n <= max)
    };
    let day = number(words.next()?, 31)?;
    let month = words.next()?.get(..3)?.to_ascii_lowercase();
    let names = "janfebmaraprmayjunjulaugsepoctnovdec";
    let month = (0..12).find(|m| names[3 * m..3 * m + 3] == month)? + 1;
    let year = words.next()?;
    let year = match (year.len(), number(year, 9999)?) {
        (4, year) => year,
        (_, year @ 0..=49) => 2000 + year,
        (_, year) => 1900 + year,
    };
    let date = format!("{year:04}-{month:02}-{day:02}");
    let Some(time) = words.next() else {
        return Timedate::from_iso8601(&date);
    };
    let mut parts = time.split(':');
    let hours = number(parts.next()?, 23)?;
    let minutes = number(parts.next()?, 59)?;
    let seconds = parts.next().map_or(Some(0), |s| number(s, 60))?;
    if parts.next().is_some() {
        return None;
    }
    let (offset, zone) = parse_zone(words.next().unwrap_or_default());
    let midnight = Timedate::from_iso8601(&format!("{date}T00:00Z"))?.as_clock()?;
    let local = i64::from(hours * 3600 + minutes * 60 + seconds);
    let mut time = Timedate::from_unix_seconds(midnight.unix_seconds_utc + local - offset * 60)?;
    time.inner_1 |= u32::from(zone) << 24;
    Some(time)
}

/// Minutes to the east of UTC, and the time zone as Notes stores it: up to 12
/// hours, with bits for quarters of an hour and the east. Without a known zone it
/// is UTC.
fn parse_zone(text: &str) -> (i64, u8) {
    const EAST: u8 = 0x40;
    let american = ["EDT", "EST CDT", "CST MDT", "MST PDT", "PST"];
    let named = |names: &str| names.split(' ').any(|z| z.eq_ignore_ascii_case(text));
    if let Some(i) = american.iter().position(|names| named(names)) {
        return (-60 * (4 + i as i64), 4 + i as u8);
    }
    let digits = text.strip_prefix(['+', '-']).unwrap_or_default();
    let valid = digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit());
    let Some(number) = digits.parse::<u16>().ok().filter(|_| valid) else {
        return (0, 0);
    };
    let (hours, minutes) = (number / 100, number % 100);
    let offset = i64::from(hours * 60 + minutes);
    if offset == 0 || hours > 14 || minutes > 59 {
        return (0, 0);
    }
    let zone = (hours.min(12) | (minutes / 15) << 4) as u8;
    match text.starts_with('+') {
        true => (offset, zone | EAST),
        false => (-offset, zone),
    }
}

/// Where a part is.
#[derive(Clone, Copy, Default)]
struct Context {
    depth: usize,
    /// In a signed message, which must not change.
    signed: bool,
    /// In a container whose parts are messages if they do not have a type.
    digest: bool,
}

/// Collects the items and files.
#[derive(Default)]
struct Parts {
    items: Vec<Vec<u8>>,
    files: Vec<PartFile>,
    has_calendar: bool,
}

impl Parts {
    /// `line` is the one with the boundary before the part.
    fn part(
        &mut self,
        headers: &Headers<'_>,
        body: &[u8],
        line: &[u8],
        context: Context,
    ) -> Result<()> {
        if context.depth > MAX_DEPTH {
            return Err(refuse(BODY_FIELD, "the message is nested too deeply"));
        }
        let mut block = header_block(headers, context.signed, None);
        let has_type = headers.fields.iter().any(|h| h.is(CONTENT_TYPE));
        if context.digest && !has_type {
            block.splice(0..0, *b"Content-Type: message/rfc822\r\n");
        }
        let about = describe(headers, context.digest && !has_type)?;
        self.has_calendar |= about.content_type == "text/calendar";
        let inside = Context {
            depth: context.depth + 1,
            digest: about.content_type == "multipart/digest",
            signed: context.signed || about.content_type == "multipart/signed",
        };
        if about.content_type.starts_with("multipart/") {
            let container = boundary(headers).map(|b| split_container(body, &b));
            let Some(container) = container.filter(|c| c.end.is_some() || !c.parts.is_empty())
            else {
                // Without parts, the contents would not be visible.
                let mut headers = headers.clone();
                headers.fields.retain(|h| !h.is(CONTENT_TYPE));
                headers.fields.push(PLAIN_TEXT);
                return self.part(&headers, body, line, context);
            };
            self.item(PROLOG, 0, line, &block, container.before)?;
            for (line, part) in container.parts {
                let (headers, body) = split_headers(part);
                self.part(&headers, body, line, inside)?;
            }
            return match container.end {
                Some((line, after)) => self.item(EPILOG, 0, line, b"", after),
                None => Ok(()),
            };
        }
        if about.content_type == "message/rfc822" {
            self.item(MESSAGE, 0, line, &block, b"")?;
            if is_encoded(&about) {
                // Not allowed. Notes keeps it as it is.
                return self.item(BODY, 0, b"", b"", body);
            }
            let (headers, body) = split_headers(body);
            return self.part(&headers, body, b"", inside);
        }
        self.leaf(headers, &about, &block, body, line, context.signed)
    }

    fn leaf(
        &mut self,
        headers: &Headers<'_>,
        about: &MimeEntity,
        block: &[u8],
        body: &[u8],
        line: &[u8],
        signed: bool,
    ) -> Result<()> {
        let kind = &about.content_type;
        let subtype = kind.strip_prefix("application/").unwrap_or_default();
        let smime = subtype.trim_start_matches("x-").starts_with("pkcs7-");
        let as_sent = signed || smime;
        let is_text = kind.starts_with("text/");
        let decoded = || {
            let encoding = about.transfer_encoding.as_deref();
            let data = decode_transfer(encoding, body)
                .or_else(|_| decode_transfer(encoding, &clean_base64(body)))
                .ok()?;
            let has_type = headers.fields.iter().any(|h| h.is(CONTENT_TYPE));
            let encoding = if is_text && has_type {
                "8bit"
            } else {
                "binary"
            };
            Some((header_block(headers, false, Some(encoding)), data))
        };
        // Damaged contents stay as they are.
        let decoded = || decoded().filter(|_| is_encoded(about) && !as_sent);
        let attached = about.disposition.as_deref() == Some("attachment");
        let inline = about.disposition.as_deref() == Some("inline");
        let named = about.file_name.is_some();
        let fits = |block: &[u8], data: &[u8]| line.len() + block.len() + data.len() < MAX_PART;

        let mut contents = None;
        if inline && named {
            contents = decoded();
            let (block, data) = match &contents {
                Some((block, data)) => (&block[..], &data[..]),
                None => (block, body),
            };
            if fits(block, data) {
                return self.item(BODY, 0, line, block, data);
            }
        } else if !attached && !named && fits(block, body) {
            return self.item(BODY, 0, line, block, body);
        }
        let contents = contents.or_else(decoded);
        let changed = contents.is_some();
        let (block, data) = contents.unwrap_or_else(|| (block.to_vec(), body.to_vec()));
        let flags = match is_encoded(about) && !changed {
            true => FILE_AS_SENT,
            false => FILE_IN_DOCUMENT,
        };
        // Texts and pictures that belong to the message.
        let shown = !attached && (is_text || kind.starts_with("image/"));
        let host = if shown || smime { HOST_STREAM } else { 0 };
        let name = self.file_name(about)?;
        self.files.push(PartFile {
            name: name.clone(),
            data,
            host,
            flags,
            times: None,
        });
        let in_file = if smime { SMIME_IN_FILE } else { IN_FILE };
        self.item(BODY, in_file, line, &block, &name)
    }

    /// A name for the file that no other one has.
    fn file_name(&self, about: &MimeEntity) -> Result<Vec<u8>> {
        let forbidden = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
        let name = about.file_name.as_deref().unwrap_or_default();
        let name = name.replace(forbidden, "");
        let name = name.trim_end_matches(['.', ' ']).trim_start();
        let (stem, ending) = match name.rfind('.') {
            _ if name.is_empty() => ("mime", ending(&about.content_type)),
            Some(at) if name.len() - at <= 20 => name.split_at(at),
            _ => (name, ""),
        };
        let stem: String = stem.chars().take(MAX_STEM).collect();
        let numbered = (2..).map(|n| format!("{stem}.{n:03}{ending}"));
        for name in std::iter::once(format!("{stem}{ending}")).chain(numbered) {
            let name = encode_file_name(&name)?;
            if !self.files.iter().any(|f| same_name(&f.name, &name)) {
                return Ok(name);
            }
        }
        unreachable!("there are more numbers than files")
    }

    fn item(&mut self, kind: u8, flags: u32, line: &[u8], block: &[u8], data: &[u8]) -> Result<()> {
        self.items.push(part_item(kind, flags, line, block, data)?);
        Ok(())
    }
}

fn is_encoded(about: &MimeEntity) -> bool {
    let encoding = about.transfer_encoding.as_deref();
    matches!(encoding, Some("base64" | "quoted-printable"))
}

/// Without characters that do not belong there, and complete at the end.
fn clean_base64(data: &[u8]) -> Vec<u8> {
    let valid = |b: &u8| b.is_ascii_alphanumeric() || b"+/".contains(b);
    let mut out: Vec<u8> = data.iter().copied().filter(valid).collect();
    if out.len() % 4 == 1 {
        out.pop();
    }
    out.resize(out.len().next_multiple_of(4), b'=');
    out
}

/// Ending for the file of a part without a name.
fn ending(content_type: &str) -> &'static str {
    match content_type {
        "text/plain" => ".txt",
        "text/html" => ".htm",
        "text/csv" => ".csv",
        "text/calendar" => ".ics",
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/tiff" => ".tif",
        "application/pdf" => ".pdf",
        "application/zip" => ".zip",
        _ => ".dat",
    }
}

/// The headers as Notes stores them: in its order, unless the part is signed,
/// and with another transfer encoding if the contents were decoded.
fn header_block(headers: &Headers<'_>, signed: bool, encoding: Option<&str>) -> Vec<u8> {
    let mut lines: Vec<Cow<'_, [u8]>> = Vec::new();
    if signed {
        lines.extend(headers.fields.iter().map(|h| h.line.into()));
    } else {
        let last = |name: &str| headers.fields.iter().rfind(|h| h.is(name));
        match encoding {
            Some(e) => lines.push(format!("{TRANSFER_ENCODING}: {e}\r\n").into_bytes().into()),
            None => lines.extend(last(TRANSFER_ENCODING).map(|h| h.line.into())),
        }
        let sorted =
            |h: &&Header<'_>| h.is(TRANSFER_ENCODING) || PART_HEADERS.iter().any(|name| h.is(name));
        let others = headers.fields.iter().filter(|h| !sorted(h));
        lines.extend(others.map(|h| h.line.into()));
        let known = PART_HEADERS.iter().filter_map(|name| last(name));
        lines.extend(known.map(|h| h.line.into()));
    }
    let mut out = Vec::new();
    for line in &lines {
        out.extend_from_slice(line);
        if !line.ends_with(b"\n") {
            out.extend(b"\r\n");
        }
    }
    if headers.separated {
        out.extend(b"\r\n");
    }
    out
}

/// Type, name and encoding of a part, as the reader understands them.
fn describe(headers: &Headers<'_>, is_message: bool) -> Result<MimeEntity> {
    let mut block = Vec::new();
    if is_message {
        block.extend(b"Content-Type: message/rfc822\r\n");
    }
    for name in [CONTENT_TYPE, "Content-Disposition", TRANSFER_ENCODING] {
        if let Some(header) = headers.fields.iter().rfind(|h| h.is(name)) {
            block.extend([name.as_bytes(), b":", header.value, b"\r\n"].concat());
        }
    }
    block.extend(b"\r\n");
    let part = part_item(BODY, 0, b"", &block, b"")?;
    let part = read_mime_part(&part).ok().flatten();
    let part = part.filter(|p| matches!(p.source, MimeSource::Inline(_)));
    part.ok_or_else(|| refuse(BODY_FIELD, "the headers of a part cannot be read"))
}

/// The boundary that separates the parts of a container.
fn boundary(headers: &Headers<'_>) -> Option<Vec<u8>> {
    let header = headers.fields.iter().rfind(|h| h.is(CONTENT_TYPE))?;
    let mut quoted = false;
    let mut escaped = false;
    let parameters = header.value.split(|&b| {
        if std::mem::take(&mut escaped) {
            return false;
        }
        escaped = quoted && b == b'\\';
        quoted ^= b == b'"';
        b == b';' && !quoted
    });
    for parameter in parameters.skip(1) {
        let Some(at) = parameter.iter().position(|&b| b == b'=') else {
            continue;
        };
        let (name, value) = (&parameter[..at], &parameter[at + 1..]);
        if !trim(name).eq_ignore_ascii_case(b"boundary") {
            continue;
        }
        let value = trim(value);
        let value = match value.strip_prefix(b"\"") {
            Some(inside) => inside.split(|&b| b == b'"').next().unwrap_or_default(),
            None => value
                .split(|b| b" \t(\r".contains(b))
                .next()
                .unwrap_or_default(),
        };
        // Spaces at the end are not part of it.
        let value = trim_end(value);
        return (!value.is_empty()).then(|| value.to_vec());
    }
    None
}

struct Container<'a> {
    /// What is before the first part.
    before: &'a [u8],
    /// The line with the boundary, and the part with its headers.
    parts: Vec<(&'a [u8], &'a [u8])>,
    /// The last boundary and what follows it, if the message is complete.
    end: Option<(&'a [u8], &'a [u8])>,
}

/// The line end before a boundary belongs to it.
fn split_container<'a>(body: &'a [u8], boundary: &[u8]) -> Container<'a> {
    let mark = [b"--", boundary].concat();
    let mut out = Container {
        before: body,
        parts: Vec::new(),
        end: None,
    };
    let mut line = None;
    let mut start = 0;
    let mut at = 0;
    let finish = |out: &mut Container<'a>, line: Option<&'a [u8]>, contents: &'a [u8]| match line {
        Some(line) => out.parts.push((line, contents)),
        None => out.before = contents,
    };
    while at < body.len() {
        let next = next_line(body, at);
        if let Some(rest) = body[at..next].strip_prefix(&mark[..]) {
            // The line end can already belong to the line before.
            let from = start + without_line_end(&body[start..at]).len();
            if rest.starts_with(b"--") {
                finish(&mut out, line, &body[start..from]);
                let end = at + mark.len() + 2;
                out.end = Some((&body[from..end], &body[end..]));
                return out;
            }
            if trim(rest).is_empty() {
                finish(&mut out, line, &body[start..from]);
                line = Some(&body[from..next]);
                start = next;
            }
        }
        at = next;
    }
    finish(&mut out, line, &body[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::empty_seed_bytes;
    use nsf_core::{
        AddressBook, Formula, Locale, MimeKind, ResolvedNote, Rfc822Value, Settings, Value,
    };

    const NOW: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn import(mail: &str) -> (Vec<u8>, u32) {
        let db = Database::open(&empty_seed_bytes().unwrap()).unwrap();
        let fields = [("Form", FieldValue::Text("Memo"))];
        let new = import_mail(&db, mail.replace('\n', "\r\n").as_bytes(), &fields, NOW).unwrap();
        (new.image, new.note_id)
    }

    fn note(db: &Database, id: u32) -> ResolvedNote {
        let notes = db.enumerate_notes().unwrap().notes;
        *notes.iter().find(|n| n.rrv_identifier == id).unwrap()
    }

    /// Names and values of the header fields, and the parts as
    /// `depth type name contents`.
    fn read(mail: &str) -> (Vec<(String, String)>, Vec<String>) {
        let (image, id) = import(mail);
        let db = Database::open(&image).unwrap();
        let note = note(&db, id);
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let mut fields = Vec::new();
        for item in db.note_items(&note) {
            let value = match item.as_rfc822() {
                Some(Rfc822Value::Text(text)) => text,
                Some(Rfc822Value::List(list)) => list.join("|"),
                Some(Rfc822Value::Time(time)) => time.iso8601().unwrap(),
                None => continue,
            };
            fields.push((names.name(item.name_id).unwrap().to_owned(), value));
        }
        let content = db.mime_content(&note);
        assert_eq!(content.unreadable, []);
        let part = |e: MimeEntity| {
            let data = match e.kind {
                MimeKind::Body => db.read_mime_entity(&e).unwrap(),
                _ => Vec::new(),
            };
            let name = e.file_name.unwrap_or_default();
            let data = String::from_utf8_lossy(&data).into_owned();
            format!("{} {} {name} {data}", e.depth, e.content_type)
        };
        (fields, content.entities.into_iter().map(part).collect())
    }

    /// The items of the message: flags, type, and text.
    fn items(mail: &str) -> Vec<String> {
        let mail = mail.replace('\n', "\r\n");
        let (headers, body) = split_headers(mail.as_bytes());
        let mut parts = Parts::default();
        parts.part(&headers, body, b"", Context::default()).unwrap();
        let show = |v: Vec<u8>| format!("{} {} {}", v[2], v[6], String::from_utf8_lossy(&v[20..]));
        let items = parts.items.into_iter().map(show);
        items.map(|i| i.replace("\r\n", "\n")).collect()
    }

    #[test]
    fn header_fields_become_fields() {
        let (fields, parts) = read(
            "Received: from a; Tue, 22 Dec 2026 10:00:01 +0100\n\
            Received: from b; Tue, 22 Dec 2026 10:00:00 +0100\n\
            From: =?UTF-8?Q?J=C3=B6rg_M?= <j@example>\n\
            To: Eva X <e@example>,\n \"M, Max\" <m@example>\n\
            Cc: c@example\n\
            Subject: =?ISO-8859-1?Q?Gr=FC=DFe?=\n\
            Date: Tue, 22 Dec 2026 10:00:00 +0100\n\
            X-Test: eins\n\
            X-Test: zwei\n\
            SendTo: other@example\n\
            Form: Other\n\
            X-Notes-Item: 1\n\
            X.Y: z\n\nText\n",
        );
        let expected = [
            ("Received", "from a; Tue, 22 Dec 2026 10:00:01 +0100"),
            ("Received", "from b; Tue, 22 Dec 2026 10:00:00 +0100"),
            ("From", "\"Jörg M\" <j@example>"),
            ("SendTo", "\"Eva X\" <e@example>|\"M, Max\" <m@example>"),
            ("CopyTo", "c@example"),
            ("Subject", "Grüße"),
            ("PostedDate", "2026-12-22T10:00:00.00+01:00"),
            ("X_Test", "zwei"),
            ("X$2EY", "z"),
        ];
        assert_eq!(fields, expected.map(|(n, v)| (n.to_owned(), v.to_owned())));
        assert_eq!(parts, ["0 text/plain  Text\r\n"]);
    }

    #[test]
    fn dates_are_read_as_in_notes() {
        for (text, time) in [
            (
                "Mon, 1 Jul 2024 08:09:10 -0500 (EST)",
                "2024-07-01T08:09:10.00-05:00",
            ),
            ("22 Dec 26 10:00 GMT", "2026-12-22T10:00:00.00+00:00"),
            ("22 Dec 99 1:2:3 +0530", "1999-12-22T01:02:03.00+05:30"),
            (
                "Tue, 22 Dec 2026 10:00:00 PDT",
                "2026-12-22T10:00:00.00-07:00",
            ),
            // Notes does not store zones of more than 12 hours.
            (
                "Tue, 22 Dec 2026 10:00:00 +1300",
                "2026-12-22T09:00:00.00+12:00",
            ),
            (
                "Tue, 22 Dec 2026 23:59:60 +0000",
                "2026-12-23T00:00:00.00+00:00",
            ),
            ("Tue, 22 Dec 2026", "2026-12-22"),
        ] {
            let read = parse_date(text).unwrap();
            assert_eq!(read.iso8601().unwrap(), time, "{text}");
        }
        for text in [
            "",
            "yesterday",
            "2026-12-22T10:00:00Z",
            "32 Dec 2026",
            "1 Dec 2026 25:00",
            "1 Déc 2026",
        ] {
            assert_eq!(parse_date(text), None, "{text}");
        }
    }

    #[test]
    fn addresses_are_separated() {
        let read = |text: &str| -> Vec<_> {
            let addresses = split_addresses(text).into_iter();
            addresses.map(address_text).collect()
        };
        assert_eq!(
            read("a@x, \"B, \\\"C\\\"\" <b@x>; <d@x>,, e@x (E, F), G: g@x, h@x;, 'I' <i@x>"),
            [
                "a@x",
                "\"B, \\\"C\\\"\" <b@x>",
                "<d@x>",
                "e@x (E, F)",
                "g@x",
                "h@x",
                "\"'I'\" <i@x>"
            ]
        );
        assert_eq!(read("undisclosed-recipients:;"), [""; 0]);
    }

    #[test]
    fn containers_are_divided_like_in_notes() {
        assert_eq!(
            items(
                "Content-Type: multipart/mixed;\n boundary=\"b\"\n\nbefore\n--b\n\none\n--bc\n--b\n\
                Content-ID: <1>\nContent-Type: message/rfc822\n\nSubject: x\n\ntwo\n--b--\nafter\n"
            ),
            [
                "2 1 Content-Type: multipart/mixed;\n boundary=\"b\"\n\nbefore",
                "3 2 \n--b\n\none\n--bc",
                "3 5 \n--b\nContent-Type: message/rfc822\nContent-ID: <1>\n\n",
                "2 2 Subject: x\n\ntwo",
                "1 3 \n--b--\nafter\n",
            ]
        );
        // The end is missing.
        assert_eq!(
            items("Content-Type: multipart/digest; boundary=b\n\n--b\n\nX: 1\n\none\n"),
            [
                "2 1 Content-Type: multipart/digest; boundary=b\n\n",
                "3 5 --b\nContent-Type: message/rfc822\n\n",
                "2 2 X: 1\n\none\n",
            ]
        );
        // There is no part at all.
        for boundary in ["", "; boundary=b"] {
            assert_eq!(
                items(&format!("Content-Type: multipart/mixed{boundary}\n\none\n")),
                ["2 2 Content-Type: text/plain\n\none\n"]
            );
        }
    }

    #[test]
    fn files_are_decoded_and_numbered() {
        let file =
            |headers: &str| format!("--b\nContent-Transfer-Encoding: base64\n{headers}\n\nYWJj\n");
        let start = "Subject: x\nContent-Type: multipart/mixed; boundary=b\n\n";
        let mail = [
            start,
            &file("Content-Type: application/x; name=\"=?UTF-8?Q?=C3=BC?=.bin\""),
            &file("Content-Type: application/x; name=\"C:\\\\\u{fc}.bin\""),
            &file("Content-Type: application/pdf\nContent-Disposition: attachment"),
            &file("Content-Type: image/png; name=a.png"),
            &file("Content-Type: image/png; name=b.png\nContent-Disposition: inline"),
            &file("Content-Type: image/png"),
            "--b--\n",
        ]
        .concat();
        let (image, id) = import(&mail);
        let db = Database::open(&image).unwrap();
        let note = note(&db, id);
        let files = db.file_objects(&note);
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["ü.bin", "Cü.bin", "mime.pdf", "a.png"]);
        for entity in db.mime_content(&note).entities.iter().skip(1) {
            assert_eq!(db.read_mime_entity(entity).unwrap(), b"abc");
        }
        // Pictures that belong to the message are not attachments.
        let settings = Settings {
            locale: Locale::us(),
            now: NOW,
            user_name: String::new(),
        };
        let formula = Formula::parse("@AttachmentNames", &settings.locale).unwrap();
        let document = db.formula_document(&note);
        let value = formula.evaluate(&document, &settings).unwrap().value;
        let expected = ["ü.bin", "Cü.bin", "mime.pdf"].map(String::from);
        assert_eq!(value, Value::Text(expected.to_vec()));

        let same = [
            start,
            &file("Content-Type: a/b; name=x.y").repeat(3),
            "--b--\n",
        ]
        .concat();
        let (image, id) = import(&same);
        let db = Database::open(&image).unwrap();
        let files = db.file_objects(&self::note(&db, id));
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["x.y", "x.002.y", "x.003.y"]);
    }

    #[test]
    fn signed_messages_do_not_change() {
        let part = "X: 1\nContent-Type: a/b; name=x.y\nContent-Transfer-Encoding: base64\n";
        let mail =
            format!("Content-Type: multipart/signed; boundary=b\n\n--b\n{part}\nYWJj\n--b--\n");
        assert_eq!(items(&mail)[1], format!("15 2 --b\n{part}\nx.y"));
        let (_, parts) = read(&mail);
        assert_eq!(parts[1], "1 a/b x.y abc");
    }

    #[test]
    fn unusual_mails_are_imported() {
        // Only line feeds, a line of a mailbox file, and a damaged encoding.
        let db = Database::open(&empty_seed_bytes().unwrap()).unwrap();
        let mail = b"From a\nSubject: x\nContent-Type: a/b; name=c\nContent-Transfer-Encoding: base64\n\nYQ!\n";
        let new = import_mail(&db, mail, &[], NOW).unwrap();
        let db = Database::open(&new.image).unwrap();
        let content = db.mime_content(&note(&db, new.note_id));
        assert_eq!(db.read_mime_entity(&content.entities[0]).unwrap(), b"a");
        for mail in ["", "Subject: x\n", "Subject: x\n\n", "no header\n"] {
            assert_eq!(read(mail).1.len(), 1, "{mail}");
        }
        let nested = "Content-Type: message/rfc822\n\n".repeat(200);
        assert!(import_mail(&db, nested.replace('\n', "\r\n").as_bytes(), &[], NOW).is_err());
        let body = [("body", FieldValue::Text("x"))];
        assert!(import_mail(&db, b"Subject: x\r\n\r\nx", &body, NOW).is_err());
    }

    /// The mail after an import and an export.
    fn exported(mail: &str) -> String {
        let (image, id) = import(mail);
        let db = Database::open(&image).unwrap();
        let note = note(&db, id);
        assert!(db.is_mail(&note));
        let mail = db.mail(&note, None, &AddressBook::default());
        assert_eq!(mail.problems, [""; 0]);
        String::from_utf8(mail.data).unwrap().replace("\r\n", "\n")
    }

    #[test]
    fn an_exported_mail_is_the_imported_one() {
        let start = "Received: from a; Tue, 22 Dec 2026 10:00:01 +0100\n\
            From: =?UTF-8?Q?J=C3=B6rg?= <j@example>\n\
            To: Eva <e@example>,\n \"M, Max\" <m@example>\n\
            Subject: =?ISO-8859-1?Q?Gr=FC=DFe?=\n\
            Date: Tue, 22 Dec 2026 10:00:00 +0100\n\
            MIME-Version: 1.0\n";
        let long = "SGFsbG8gV2VsdCE=\n".repeat(5000);
        let bodies = [
            "\nText\n".to_owned(),
            "\nno end of the line".to_owned(),
            "Content-Type: multipart/mixed; boundary=a\n\nbefore\n--a\n\
             Content-Type: message/rfc822\n\nSubject: inner\n\
             Content-Type: multipart/alternative; boundary=b\n\n\
             --b\n\nx\n--b\nContent-Type: text/html\n\ny\n--b--\n\
             --a\nContent-Type: text/plain\n\nlast\n--a--\nafter\n"
                .to_owned(),
            // Nothing in a signed message may change, also not in its files.
            format!(
                "Content-Type: multipart/signed; boundary=a\n\n--a\n\
                 content-type:  application/pdf; name=\"x.pdf\"\n\
                 Content-Transfer-Encoding: base64\n\n{long}\n--a\n\
                 Content-Type: application/pkcs7-signature; name=\"smime.p7s\"\n\
                 Content-Transfer-Encoding: base64\n\nAAAA\n--a--\n"
            ),
        ];
        for body in bodies {
            let mail = format!("{start}{body}");
            assert_eq!(exported(&mail), mail);
        }
        assert_eq!(exported("\nonly text\n"), "\nonly text\n");
    }

    #[test]
    fn decoded_files_are_encoded_again() {
        let mail = exported(
            "Subject: x\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=a\n\n\
             --a\nContent-Type: application/pdf; name=\"x.pdf\"\n\
             Content-Transfer-Encoding: quoted-printable\n\
             Content-Disposition: attachment\n\nab=00c\n--a--\n",
        );
        assert!(
            mail.contains("Content-Transfer-Encoding: base64\n"),
            "{mail}"
        );
        assert!(mail.contains("\n\nYWIAYw==\n--a--\n"), "{mail}");
    }

    #[test]
    fn mixed_line_ends() {
        let mail = "Subject: x\r\nContent-Type: multipart/mixed; boundary=a\r\n\r\n\
            --a\nContent-Type: text/html\n\nabc\n--a--\n";
        let db = Database::open(&empty_seed_bytes().unwrap()).unwrap();
        let new = import_mail(&db, mail.as_bytes(), &[], NOW).unwrap();
        let db = Database::open(&new.image).unwrap();
        let content = db.mime_content(&note(&db, new.note_id));
        let body = content.entities.iter().find(|e| e.kind == MimeKind::Body);
        let body = body.unwrap();
        assert_eq!(body.content_type, "text/html");
        assert_eq!(db.read_mime_entity(body).unwrap(), b"abc");
    }

    #[test]
    fn a_document_written_in_notes_as_a_mail() {
        let db = Database::open(&empty_seed_bytes().unwrap()).unwrap();
        let fields = [
            ("Form", FieldValue::Text("Memo")),
            ("From", FieldValue::Text("CN=Eva Muster/O=Acme")),
            ("SendTo", FieldValue::Text("a@example")),
            ("Subject", FieldValue::Text("Grüße")),
            ("Body", FieldValue::Text("Zeile 1\nZeile 2")),
        ];
        let new = crate::create_document(&db, &fields, NOW).unwrap();
        let db = Database::open(&new.image).unwrap();
        let note = note(&db, new.note_id);
        assert!(db.is_mail(&note));
        let mail = String::from_utf8(db.mail(&note, None, &AddressBook::default()).data).unwrap();
        for part in [
            "From: \"Eva Muster/Acme\"\r\n",
            "To: a@example\r\n",
            "Subject: =?UTF-8?B?R3LDvMOfZQ==?=\r\n",
            "\r\nDate: ",
            "MIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\n",
            "base64\r\n\r\nWmVpbGUgMQ0KWmVpbGUgMg==\r\n",
        ] {
            assert!(mail.contains(part), "{part:?} in {mail}");
        }
    }

    /// A database with one document for each list of fields, and their IDs.
    fn documents(all: &[&[(&str, FieldValue<'_>)]]) -> (Vec<u8>, Vec<u32>) {
        let mut image = empty_seed_bytes().unwrap();
        let mut ids = Vec::new();
        for fields in all {
            let db = Database::open(&image).unwrap();
            let new = crate::create_document(&db, fields, NOW).unwrap();
            ids.push(new.note_id);
            image = new.image;
        }
        (image, ids)
    }

    #[test]
    fn addresses_from_an_address_book() {
        let text = FieldValue::Text;
        let person = |name, address| {
            [
                ("Type", text("Person")),
                ("FullName", name),
                ("InternetAddress", text(address)),
            ]
        };
        let eva = FieldValue::TextList(&["CN=Eva Muster/O=Acme", "Eva Muster"]);
        let (image, _) = documents(&[
            &person(eva, "eva@example"),
            &person(text("CN=Jo Doe/O=Acme"), "jo@example"),
            &person(text("CN=Jo Doe/O=Acme"), "other@example"),
            &[
                ("Type", text("Person")),
                ("FirstName", text("Max")),
                ("LastName", text("Beispiel")),
                ("MailAddress", text("CN=Max Beispiel/O=Acme@ACME")),
                ("InternetAddress", text("max@example")),
            ],
            &[
                ("Type", text("Group")),
                ("ListName", text("West")),
                ("InternetAddress", text("west@example")),
            ],
            &[("Type", text("Other")), ("FullName", text("Uwe"))],
        ]);
        let mut book = AddressBook::default();
        book.add(&Database::open(&image).unwrap()).unwrap();
        assert_eq!(book.address_of("eva muster/acme@ACME"), Some("eva@example"));
        assert_eq!(book.address_of("Eva Muster"), Some("eva@example"));
        assert_eq!(
            book.address_of("CN=Max Beispiel/O=Acme"),
            Some("max@example")
        );
        assert_eq!(book.address_of("Max Beispiel"), Some("max@example"));
        assert_eq!(book.address_of("West"), Some("west@example"));
        // It is not clear which one is meant.
        assert_eq!(book.address_of("Jo Doe/Acme"), None);
        assert_eq!(book.address_of("Eva Muster/Other"), None);

        // Books that were added before have precedence.
        let (other, _) = documents(&[
            &person(text("Eva Muster"), "second@example"),
            &person(text("Uwe"), "uwe@example"),
        ]);
        book.add(&Database::open(&other).unwrap()).unwrap();
        assert_eq!(book.address_of("Eva Muster"), Some("eva@example"));
        assert_eq!(book.address_of("Uwe"), Some("uwe@example"));

        let (image, ids) = documents(&[&[
            ("From", text("CN=Eva Muster/O=Acme")),
            ("SendTo", text("CN=Jo Doe/O=Acme")),
        ]]);
        let db = Database::open(&image).unwrap();
        let mail = db.mail(&note(&db, ids[0]), None, &book);
        assert_eq!(mail.names_without_address, ["Jo Doe/Acme"]);
        let mail = String::from_utf8(mail.data).unwrap();
        assert!(mail.contains("From: \"Eva Muster/Acme\" <eva@example>\r\n"));
        assert!(mail.contains("To: \"Jo Doe/Acme\"\r\n"));
    }
}

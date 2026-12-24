//! MIME content stored natively in a note (`TYPE_MIME_PART` items).
//!
//! Notes keeps a message as a flat sequence of items of the same name: one per
//! multipart header, leaf body and closing boundary, in message order. Each
//! value has a 20-byte `MIME_PART` header, then boundary line, MIME headers and
//! data. Larger bodies live in a `$FILE` object; the item then holds only the
//! name of that file.

use std::fmt;

use encoding_rs::Encoding;
use mailparse::{parse_content_disposition, parse_content_type, parse_headers, MailHeaderMap};

use crate::attachment::{AttachmentError, FileObject};
use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};

const PART_HEADER_LEN: usize = 20;
const PART_VERSION: u16 = 2;
pub(crate) const BODY_IN_DBOBJECT: u32 = 0x0000_0004;
const SHARED_DBOBJECT: u32 = 8;

pub(crate) const PART_PROLOG: u8 = 1;
pub(crate) const PART_BODY: u8 = 2;
pub(crate) const PART_EPILOG: u8 = 3;
pub(crate) const PART_MESSAGE: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MimeKind {
    /// A container; its parts follow with a greater depth.
    Multipart,
    /// An embedded message; its parts follow with a greater depth.
    Message,
    Body,
}

/// Where the encoded bytes of a part are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MimeSource {
    Inline(Vec<u8>),
    File(FileObject),
    /// The part names a `$FILE` that the note does not have.
    MissingFile(String),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MimeEntity {
    pub item_name: String,
    pub kind: MimeKind,
    pub depth: usize,
    /// Lower-case `type/subtype`; `text/plain` when the part has no header.
    pub content_type: String,
    pub charset: Option<String>,
    pub transfer_encoding: Option<String>,
    /// For instance `gzip`. [`crate::Database::read_mime_entity`] leaves this
    /// encoding in place because it belongs to the content.
    pub content_encoding: Option<String>,
    pub disposition: Option<String>,
    pub file_name: Option<String>,
    pub content_id: Option<String>,
    #[serde(skip)]
    pub headers: Vec<(String, String)>,
    #[serde(skip)]
    pub source: MimeSource,
}

impl MimeEntity {
    /// Named or marked as an attachment, rather than part of the message text.
    pub fn is_attachment(&self) -> bool {
        self.kind == MimeKind::Body
            && (self.file_name.is_some() || self.disposition.as_deref() == Some("attachment"))
    }

    /// Decode the bytes of a `text/*` part. `None` for other types and for
    /// character sets this build does not know.
    pub fn text(&self, bytes: &[u8]) -> Option<String> {
        if !self.content_type.starts_with("text/") || self.content_encoding.is_some() {
            return None;
        }
        let encoding = match &self.charset {
            Some(label) => Encoding::for_label(label.as_bytes())?,
            // RFC 2045 says ASCII; what is sent in practice is one of these.
            None if std::str::from_utf8(bytes).is_ok() => encoding_rs::UTF_8,
            None => encoding_rs::WINDOWS_1252,
        };
        Some(encoding.decode(bytes).0.into_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MimeError {
    /// The item is encrypted for its readers.
    Sealed,
    /// The item is not a MIME part this build understands.
    Malformed {
        detail: &'static str,
    },
    UnsupportedTransferEncoding {
        encoding: String,
    },
    /// The data does not follow the declared transfer encoding.
    BadTransferEncoding,
    MissingFile {
        name: String,
    },
    File {
        error: AttachmentError,
    },
    /// Containers have no bytes of their own.
    NoBody,
}

impl fmt::Display for MimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sealed => write!(f, "encrypted for its readers"),
            Self::Malformed { detail } => write!(f, "not a readable MIME part: {detail}"),
            Self::UnsupportedTransferEncoding { encoding } => {
                write!(f, "unsupported transfer encoding {encoding:?}")
            }
            Self::BadTransferEncoding => write!(f, "data does not follow its transfer encoding"),
            Self::MissingFile { name } => write!(f, "the note has no file {name:?}"),
            Self::File { error } => error.fmt(f),
            Self::NoBody => write!(f, "a container has no content of its own"),
        }
    }
}

impl std::error::Error for MimeError {}

/// The MIME items of a note.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct MimeContent {
    /// Parts in message order. Closing boundaries are left out.
    pub entities: Vec<MimeEntity>,
    /// Name of each item that could not be read, and why.
    pub unreadable: Vec<(String, MimeError)>,
}

/// One `MIME_PART` value without its type word.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MimePart<'a> {
    pub(crate) flags: u32,
    pub(crate) part_type: u8,
    /// The boundary with its line ends.
    pub(crate) boundary: &'a [u8],
    pub(crate) headers: &'a [u8],
    pub(crate) data: &'a [u8],
}

impl<'a> MimePart<'a> {
    pub(crate) fn parse(value: &'a [u8]) -> Result<Self, &'static str> {
        if value.len() < PART_HEADER_LEN {
            return Err("shorter than its header");
        }
        if u16_at(value, 0) != PART_VERSION {
            return Err("unknown version");
        }
        let content = value
            .get(PART_HEADER_LEN..PART_HEADER_LEN + usize::from(u16_at(value, 8)))
            .ok_or("shorter than declared")?;
        let boundary_len = usize::from(u16_at(value, 10));
        if boundary_len > content.len() {
            return Err("boundary exceeds the part");
        }
        let (boundary, after_boundary) = content.split_at(boundary_len);
        let headers_len = usize::from(u16_at(value, 12));
        if headers_len > after_boundary.len() {
            return Err("headers exceed the part");
        }
        let (headers, data) = after_boundary.split_at(headers_len);
        Ok(Self {
            flags: u32_at(value, 2),
            part_type: value[6],
            boundary,
            headers,
            data,
        })
    }
}

/// Read the value of one MIME item on its own, without its type word.
///
/// `None` is the end of a container. Contents that are in a file of the note
/// have the source [`MimeSource::MissingFile`] with its name, and the depth is
/// always 0.
pub fn read_mime_part(value: &[u8]) -> Result<Option<MimeEntity>, MimeError> {
    let mut single = Collector::new(&[]);
    single.add("", value);
    match single.content.unreadable.pop() {
        Some((_, error)) => Err(error),
        None => Ok(single.content.entities.pop()),
    }
}

/// Collects the parts of one item name.
pub(crate) struct Collector<'a> {
    files: &'a [FileObject],
    /// Open containers by item name, innermost last.
    open: Vec<(String, MimeKind)>,
    pub(crate) content: MimeContent,
}

impl<'a> Collector<'a> {
    pub(crate) fn new(files: &'a [FileObject]) -> Self {
        Self {
            files,
            open: Vec::new(),
            content: MimeContent::default(),
        }
    }

    pub(crate) fn unreadable(&mut self, item_name: &str, error: MimeError) {
        self.content.unreadable.push((item_name.into(), error));
    }

    pub(crate) fn add(&mut self, item_name: &str, value: &[u8]) {
        let part = match MimePart::parse(value) {
            Ok(part) => part,
            Err(detail) => return self.unreadable(item_name, MimeError::Malformed { detail }),
        };
        // Parts of another item start a message of their own.
        self.open.retain(|(name, _)| name == item_name);
        let kind = match part.part_type {
            PART_PROLOG => MimeKind::Multipart,
            PART_BODY => MimeKind::Body,
            PART_MESSAGE => MimeKind::Message,
            PART_EPILOG => {
                if matches!(self.open.last(), Some((_, MimeKind::Multipart))) {
                    self.open.pop();
                }
                return self.close_messages();
            }
            _ => {
                let detail = "unknown part type";
                return self.unreadable(item_name, MimeError::Malformed { detail });
            }
        };
        match self.entity(item_name, kind, &part) {
            Ok(entity) => self.content.entities.push(entity),
            Err(detail) => self.unreadable(item_name, MimeError::Malformed { detail }),
        }
        match kind {
            MimeKind::Body => self.close_messages(),
            container => self.open.push((item_name.into(), container)),
        }
    }

    /// An embedded message ends with its only part; it has no closing item.
    fn close_messages(&mut self) {
        while matches!(self.open.last(), Some((_, MimeKind::Message))) {
            self.open.pop();
        }
    }

    fn entity(
        &self,
        item_name: &str,
        kind: MimeKind,
        part: &MimePart<'_>,
    ) -> Result<MimeEntity, &'static str> {
        let (headers, _) = parse_headers(part.headers).map_err(|_| "bad headers")?;
        let value = |name: &str| {
            headers
                .get_first_value(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let token = |name: &str| value(name).map(|v| v.to_ascii_lowercase());
        let content_type = value("Content-Type").map(|v| parse_content_type(&v));
        let disposition = value("Content-Disposition").map(|v| parse_content_disposition(&v));
        let file_name = disposition
            .as_ref()
            .and_then(|d| d.params.get("filename"))
            .or_else(|| content_type.as_ref().and_then(|t| t.params.get("name")))
            .filter(|n| !n.is_empty())
            // The standard forbids encoded words here, but many programs write
            // file names this way.
            .map(|n| decode_header_value(n.as_bytes()));
        if part.flags & (BODY_IN_DBOBJECT | SHARED_DBOBJECT) == SHARED_DBOBJECT {
            // No sample of this form; its data is not known to be the content.
            return Err("unsupported shared object");
        }
        let source = if part.flags & BODY_IN_DBOBJECT != 0 {
            let name = decode_lmbcs(part.data);
            match self.files.iter().find(|f| f.name == name) {
                Some(file) => MimeSource::File(file.clone()),
                None => MimeSource::MissingFile(name),
            }
        } else {
            MimeSource::Inline(part.data.to_vec())
        };
        Ok(MimeEntity {
            item_name: item_name.into(),
            kind,
            depth: self.open.len(),
            charset: content_type
                .as_ref()
                .and_then(|t| t.params.get("charset").cloned()),
            content_type: content_type.map_or("text/plain".into(), |t| t.mimetype),
            transfer_encoding: token("Content-Transfer-Encoding"),
            content_encoding: token("Content-Encoding"),
            disposition: disposition.map(|_| {
                let value = token("Content-Disposition").unwrap_or_default();
                value.split(';').next().unwrap_or("").trim().to_string()
            }),
            file_name,
            content_id: value("Content-ID"),
            headers: headers
                .iter()
                .map(|h| (h.get_key(), h.get_value()))
                .collect(),
            source,
        })
    }
}

/// Decode the value of a header field of a mail: joins its lines and replaces
/// the encoded words of RFC 2047. Words that cannot be decoded are kept.
pub fn decode_header_value(raw: &[u8]) -> String {
    let text = match std::str::from_utf8(raw) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(raw).0.into_owned(),
    };
    let text = text.replace("\r\n", "");
    let mut out = String::with_capacity(text.len());
    // Bytes of the words so far. One character can be in two words.
    let mut open: Option<(&'static Encoding, Vec<u8>)> = None;
    let mut rest = &text[..];
    while let Some(start) = rest.find("=?") {
        let (before, word) = rest.split_at(start);
        let Some((encoding, mut data, len)) = encoded_word(word) else {
            close_words(&mut open, &mut out);
            out.push_str(&rest[..start + 2]);
            rest = &rest[start + 2..];
            continue;
        };
        // Space between two words does not count.
        let joined = open.is_some() && before.trim_matches([' ', '\t']).is_empty();
        match &mut open {
            Some((last, bytes)) if joined && *last == encoding => bytes.append(&mut data),
            _ => {
                close_words(&mut open, &mut out);
                if !joined {
                    out.push_str(before);
                }
                open = Some((encoding, data));
            }
        }
        rest = &word[len..];
    }
    close_words(&mut open, &mut out);
    out.push_str(rest);
    out
}

fn close_words(open: &mut Option<(&'static Encoding, Vec<u8>)>, out: &mut String) {
    if let Some((encoding, bytes)) = open.take() {
        out.push_str(&encoding.decode_without_bom_handling(&bytes).0);
    }
}

/// The encoded word at the start of a text: its character set, bytes and length.
fn encoded_word(text: &str) -> Option<(&'static Encoding, Vec<u8>, usize)> {
    let mut parts = text.strip_prefix("=?")?.splitn(4, '?');
    let (label, method, data) = (parts.next()?, parts.next()?, parts.next()?);
    if !parts.next()?.starts_with('=') || data.contains(char::is_whitespace) {
        return None;
    }
    // A language can follow the character set.
    let charset = label.split('*').next()?;
    let encoding = Encoding::for_label(charset.as_bytes())?;
    let bytes = match method {
        "b" | "B" => decode_transfer(Some("base64"), data.as_bytes()),
        "q" | "Q" => {
            let data = data.replace('_', "=20");
            decode_transfer(Some("quoted-printable"), data.as_bytes())
        }
        _ => return None,
    };
    let len = "=?".len() + label.len() + 1 + method.len() + 1 + data.len() + "?=".len();
    Some((encoding, bytes.ok()?, len))
}

/// Undo a Content-Transfer-Encoding.
pub fn decode_transfer(encoding: Option<&str>, data: &[u8]) -> Result<Vec<u8>, MimeError> {
    let encoding = encoding.unwrap_or("7bit");
    match encoding {
        "7bit" | "8bit" | "binary" => Ok(data.to_vec()),
        "base64" | "quoted-printable" => {
            let mut message = format!("Content-Transfer-Encoding: {encoding}\r\n\r\n").into_bytes();
            message.extend_from_slice(data);
            mailparse::parse_mail(&message)
                .and_then(|m| m.get_body_raw())
                .map_err(|_| MimeError::BadTransferEncoding)
        }
        other => Err(MimeError::UnsupportedTransferEncoding {
            encoding: other.into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(part_type: u8, flags: u32, boundary: &str, headers: &str, data: &[u8]) -> Vec<u8> {
        let mut v = PART_VERSION.to_le_bytes().to_vec();
        v.extend(flags.to_le_bytes());
        v.extend([part_type, 0]);
        let total = boundary.len() + headers.len() + data.len();
        for word in [total, boundary.len(), headers.len(), 0, 0, 0] {
            v.extend((word as u16).to_le_bytes());
        }
        v.extend(boundary.as_bytes());
        v.extend(headers.as_bytes());
        v.extend(data);
        v
    }

    fn collect(parts: &[(&str, Vec<u8>)]) -> MimeContent {
        let mut c = Collector::new(&[]);
        for (name, value) in parts {
            c.add(name, value);
        }
        c.content
    }

    #[test]
    fn header_values_are_decoded() {
        for (raw, value) in [
            ("eine\r\n Zeile\r\n\tmehr", "eine Zeile\tmehr"),
            ("=?UTF-8?Q?J=C3=B6rg_M?= x", "Jörg M x"),
            ("a =?utf-8?B?w7w=?=\r\n =?UTF-8?b?w7Y=?= b", "a üö b"),
            // A character in two words.
            ("=?UTF-8?Q?=C3?= =?UTF-8?Q?=BC?=", "ü"),
            ("=?iso-8859-1*de?Q?=FC?= =?UTF-8?Q?=C3=BC?=", "üü"),
            (
                "a =?x-new?Q?abc?= =?UTF-8?Q?b",
                "a =?x-new?Q?abc?= =?UTF-8?Q?b",
            ),
            ("=? =?UTF-8?Q?a?=", "=? a"),
            ("=?UTF-8?Q?=C3=BC?=.pdf", "ü.pdf"),
        ] {
            assert_eq!(decode_header_value(raw.as_bytes()), value);
        }
        assert_eq!(decode_header_value(b"Gr\xFC\xDFe"), "Grüße");
    }

    #[test]
    fn nesting_follows_prolog_message_and_epilog() {
        let mixed = "Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n";
        let content = collect(&[
            ("Body", part(1, 2, "", mixed, b"")),
            ("Body", part(2, 3, "--b\r\n", "\r\n", b"one")),
            (
                "Body",
                part(
                    5,
                    3,
                    "\r\n--b\r\n",
                    "Content-Type: message/rfc822\r\n\r\n",
                    b"",
                ),
            ),
            ("Body", part(2, 2, "", "Subject: inner\r\n\r\n", b"two")),
            ("Body", part(2, 3, "\r\n--b\r\n", "\r\n", b"three")),
            ("Body", part(3, 1, "\r\n--b--", "", b"\r\n")),
            ("Other", part(2, 2, "", "\r\n", b"four")),
        ]);
        let shape: Vec<_> = content
            .entities
            .iter()
            .map(|e| (e.kind, e.depth, e.content_type.as_str()))
            .collect();
        assert_eq!(
            shape,
            [
                (MimeKind::Multipart, 0, "multipart/mixed"),
                (MimeKind::Body, 1, "text/plain"),
                (MimeKind::Message, 1, "message/rfc822"),
                (MimeKind::Body, 2, "text/plain"),
                (MimeKind::Body, 1, "text/plain"),
                (MimeKind::Body, 0, "text/plain"),
            ]
        );
        assert_eq!(
            content.entities[3].headers,
            [("Subject".into(), "inner".into())]
        );
        assert!(content.unreadable.is_empty());
    }

    #[test]
    fn single_parts_are_read_without_their_files() {
        let headers = "Content-Type: application/pdf; name=\"a.pdf\"\r\n\r\n";
        let found = read_mime_part(&part(2, 0xF, "\r\n--b\r\n", headers, b"a.002.pdf"));
        let found = found.unwrap().unwrap();
        assert_eq!(found.source, MimeSource::MissingFile("a.002.pdf".into()));
        assert!(found.is_attachment());
        assert_eq!(read_mime_part(&part(3, 1, "--b--", "", b"")), Ok(None));
        assert!(read_mime_part(b"no part").is_err());
    }

    #[test]
    fn headers_give_names_charsets_and_dispositions() {
        let name = |headers: &str| {
            let c = collect(&[("Body", part(2, 2, "", headers, b""))]);
            c.entities[0].file_name.clone()
        };
        assert_eq!(
            name("Content-Disposition: attachment;\r\n filename*=utf-8''Pr%C3%BCfung%20%E2%82%AC.bin\r\n\r\n").as_deref(),
            Some("Prüfung €.bin")
        );
        assert_eq!(
            name("Content-Type: image/png; name=\"=?iso-8859-1?q?Gr=F6=DFe.png?=\"\r\n\r\n")
                .as_deref(),
            Some("Größe.png")
        );
        assert_eq!(name("Content-Type: image/png\r\n\r\n"), None);

        let c = collect(&[(
            "Body",
            part(
                2,
                2,
                "",
                "CONTENT-TYPE: Text/HTML; Charset=ISO-8859-1\r\nContent-Disposition: ATTACHMENT\r\n\r\n",
                b"\xE4",
            ),
        )]);
        let e = &c.entities[0];
        assert_eq!(e.content_type, "text/html");
        assert_eq!(e.text(b"\xE4").as_deref(), Some("ä"));
        assert_eq!(e.disposition.as_deref(), Some("attachment"));
        assert!(e.is_attachment());
    }

    #[test]
    fn missing_objects_and_bad_values_are_reported() {
        let c = collect(&[
            ("Body", part(2, 2 | BODY_IN_DBOBJECT, "", "\r\n", b"a.bin")),
            ("Body", part(9, 0, "", "", b"")),
            ("Body", vec![2, 0, 0]),
        ]);
        assert_eq!(
            c.entities[0].source,
            MimeSource::MissingFile("a.bin".into())
        );
        assert_eq!(c.unreadable.len(), 2);
        let good = part(2, 3, "--b\r\n", "A: b\r\n\r\n", b"data");
        for cut in 0..good.len() {
            assert!(MimePart::parse(&good[..cut]).is_err());
        }
        for (at, byte) in [(10, 0xFF), (12, 0xFF), (0, 3)] {
            let mut bad = good.clone();
            bad[at] = byte;
            assert!(MimePart::parse(&bad).is_err());
        }
    }

    #[test]
    fn shared_objects_are_reported_not_guessed() {
        let value = part(
            2,
            2 | 8,
            "",
            "Content-Type: text/plain\r\n\r\n",
            b"name.txt",
        );
        let content = collect(&[("Body", value)]);
        assert!(content.entities.is_empty());
        assert_eq!(content.unreadable.len(), 1);
    }

    #[test]
    fn damaged_parts_never_panic() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as usize
        };
        let headers = "Content-Type: text/plain; charset=\"utf-8\"; name*0*=utf-8''a%C3%A4;\r\n \
             name*1=\"=?utf-8?b?w6Q=?=\"\r\nContent-Disposition: attachment; filename=x\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n";
        let good = part(2, 3, "--b\r\n", headers, b"w6TDtg==\r\n");
        for _ in 0..20_000 {
            let mut value = good.clone();
            for _ in 0..1 + next() % 4 {
                let at = next() % value.len();
                value[at] = next() as u8;
            }
            let content = collect(&[("Body", value)]);
            for e in &content.entities {
                let MimeSource::Inline(data) = &e.source else {
                    continue;
                };
                for encoding in ["base64", "quoted-printable"] {
                    if let Ok(bytes) = decode_transfer(Some(encoding), data) {
                        let _ = e.text(&bytes);
                    }
                }
            }
        }
    }

    #[test]
    fn transfer_encodings_are_undone_or_refused() {
        assert_eq!(decode_transfer(None, b"=41").unwrap(), b"=41");
        assert_eq!(
            decode_transfer(Some("base64"), b"QUJD\r\nREU=\r\n").unwrap(),
            b"ABCDE"
        );
        assert_eq!(
            decode_transfer(Some("quoted-printable"), b"=C3=A4 a=\r\nb\r\n").unwrap(),
            "ä ab\r\n".as_bytes()
        );
        assert_eq!(
            decode_transfer(Some("base64"), b"@@@"),
            Err(MimeError::BadTransferEncoding)
        );
        assert!(decode_transfer(Some("x-uuencode"), b"").is_err());
    }
}

//! The message of a mail as part of a page: its text with the pictures that
//! belong to it.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::ops::Range;

use nsf_core::{escape_html, picture_url, MimeEntity, MimeKind};

use crate::html::closed_frame;

/// A picture is repeated for each reference to it, which could be used to fill
/// the memory. Pages with more than this are no longer useful in a browser.
const MAX_PICTURES: usize = 128 << 20;
/// References are much shorter.
const MAX_REFERENCE: usize = 2000;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub html: String,
    /// Something that belongs to the message is not in `html`.
    pub incomplete: bool,
    /// Parts to list as attached files: position and size.
    pub files: Vec<(usize, Option<usize>)>,
}

/// Render the parts of a message. `read` returns the contents of a part.
pub fn render(
    entities: &[MimeEntity],
    read: &dyn Fn(&MimeEntity) -> Result<Vec<u8>, String>,
) -> Message {
    let mut parts = Vec::new();
    visible_parts(entities, 0..entities.len(), &mut parts);
    let mut out = Message::default();
    let mut pictures = Pictures {
        entities,
        read,
        urls: BTreeMap::new(),
        used: HashSet::new(),
        size: 0,
        too_large: false,
    };
    // Texts come first, to know which pictures they contain.
    let mut texts = BTreeMap::new();
    for &i in &parts {
        let entity = &entities[i];
        if entity.kind != MimeKind::Body || !entity.content_type.starts_with("text/") {
            continue;
        }
        let data = read(entity);
        let Some(text) = data.ok().and_then(|data| entity.text(&data)) else {
            continue;
        };
        let html = match entity.content_type.as_str() {
            "text/html" => closed_frame(&insert_pictures(&text, |r| pictures.find(r))),
            _ => format!("<pre>{}</pre>", escape_html(&text)),
        };
        texts.insert(i, html);
    }
    for &i in &parts {
        let entity = &entities[i];
        if entity.kind == MimeKind::Message {
            // The headers of the message are in its first part.
            let headers = entities.get(i + 1).map_or(&[][..], |e| &e.headers);
            let subject = headers.iter().find(|h| h.0.eq_ignore_ascii_case("Subject"));
            let subject = subject.map_or("", |h| h.1.as_str());
            let _ = writeln!(out.html, "<h2>Forwarded: {}</h2>", escape_html(subject));
        } else if let Some(html) = texts.get(&i) {
            let _ = writeln!(out.html, "{html}");
        } else if pictures.used.contains(&i) {
            continue;
        } else if let Some(url) = pictures.url(i) {
            let name = escape_html(entity.file_name.as_deref().unwrap_or_default());
            let _ = writeln!(out.html, "<p><img src=\"{url}\" alt=\"{name}\"></p>");
        } else {
            let name = entity.file_name.as_deref().unwrap_or(&entity.content_type);
            let name = escape_html(name);
            let _ = writeln!(
                out.html,
                "<p class=\"warning\">Part of the message that cannot be shown: {name}</p>"
            );
            out.incomplete = true;
        }
    }
    if pictures.too_large {
        out.html
            .push_str("<p class=\"warning\">Some pictures are left out, they are too large.</p>\n");
        out.incomplete = true;
    }
    for (i, entity) in entities.iter().enumerate() {
        if entity.is_attachment() && !pictures.used.contains(&i) && !texts.contains_key(&i) {
            out.files.push((i, read(entity).ok().map(|d| d.len())));
        }
    }
    out
}

/// Collect the texts, pictures and embedded messages to show, in their order.
/// Of several versions of the same text only one is wanted.
fn visible_parts(entities: &[MimeEntity], range: Range<usize>, out: &mut Vec<usize>) {
    let mut i = range.start;
    while i < range.end {
        let entity = &entities[i];
        let end = subtree_end(entities, i, range.end);
        match entity.kind {
            MimeKind::Multipart if entity.content_type == "multipart/alternative" => {
                visible_parts(entities, best_version(entities, i + 1..end), out);
            }
            MimeKind::Multipart => visible_parts(entities, i + 1..end, out),
            MimeKind::Message => {
                out.push(i);
                visible_parts(entities, i + 1..end, out);
            }
            MimeKind::Body => {
                let shown = is_text(entity) || entity.content_type.starts_with("image/");
                if shown && entity.disposition.as_deref() != Some("attachment") {
                    out.push(i);
                }
            }
        }
        i = end;
    }
}

/// The position after a part and everything inside of it.
fn subtree_end(entities: &[MimeEntity], at: usize, end: usize) -> usize {
    let mut inner = at + 1..end;
    let outside = inner.find(|&i| entities[i].depth <= entities[at].depth);
    outside.unwrap_or(end)
}

/// The last version with HTML, or else the last one with a text.
fn best_version(entities: &[MimeEntity], range: Range<usize>) -> Range<usize> {
    let mut versions = Vec::new();
    let mut i = range.start;
    while i < range.end {
        let end = subtree_end(entities, i, range.end);
        versions.push(i..end);
        i = end;
    }
    let has = |version: &Range<usize>, kind: &str| {
        let mut parts = entities[version.clone()].iter();
        parts.any(|e| is_text(e) && e.content_type.ends_with(kind))
    };
    let mut wanted = ["/html", ""].iter();
    let found = wanted.find_map(|kind| versions.iter().rev().find(|v| has(v, kind)));
    found.cloned().unwrap_or(range)
}

/// Is this text that belongs to the message, rather than a file?
fn is_text(entity: &MimeEntity) -> bool {
    entity.kind == MimeKind::Body
        && matches!(entity.content_type.as_str(), "text/plain" | "text/html")
        && !entity.is_attachment()
}

struct Pictures<'a> {
    entities: &'a [MimeEntity],
    read: &'a dyn Fn(&MimeEntity) -> Result<Vec<u8>, String>,
    urls: BTreeMap<usize, Option<String>>,
    /// Pictures that are inside of a text.
    used: HashSet<usize>,
    size: usize,
    too_large: bool,
}

impl Pictures<'_> {
    /// The picture that a reference in HTML stands for.
    fn find(&mut self, reference: &str) -> Option<String> {
        let id = match reference.get(..4) {
            Some(scheme) if scheme.eq_ignore_ascii_case("cid:") => {
                Some(percent_decoded(&reference[4..]))
            }
            _ => None,
        };
        let is_meant = |entity: &MimeEntity| match (&id, &entity.content_id) {
            (Some(id), Some(own)) => own.trim_matches(['<', '>']) == id,
            (Some(_), None) => false,
            (None, _) => entity.headers.iter().any(|(name, value)| {
                name.eq_ignore_ascii_case("Content-Location") && value.trim() == reference
            }),
        };
        let mut entities = self.entities.iter();
        let at = entities.position(|e| e.kind == MimeKind::Body && is_meant(e))?;
        let url = self.url(at)?;
        self.used.insert(at);
        Some(url)
    }

    fn url(&mut self, at: usize) -> Option<String> {
        let (read, entity) = (self.read, &self.entities[at]);
        let load = || read(entity).ok().and_then(|data| picture_url(&data));
        let url = self.urls.entry(at).or_insert_with(load).as_ref()?;
        if self.size + url.len() > MAX_PICTURES {
            self.too_large = true;
            return None;
        }
        self.size += url.len();
        Some(url.clone())
    }
}

fn percent_decoded(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let digit = |i: usize| char::from(*after.get(i)?).to_digit(16);
        match (first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                rest = &after[2..];
            }
            _ => {
                out.push(first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Replace the references for which `find` returns an address, in the
/// attributes of elements and in style sheets.
fn insert_pictures(html: &str, mut find: impl FnMut(&str) -> Option<String>) -> String {
    let bytes = html.as_bytes();
    // The position of `end`, which is ASCII, from `at` on.
    let position = |at: usize, end: &str| {
        let mut rest = bytes[at..].windows(end.len());
        let found = rest.position(|w| w.eq_ignore_ascii_case(end.as_bytes()));
        found.map_or(bytes.len(), |n| at + n)
    };
    let starts = |at: usize, name: &str| {
        let found = bytes.get(at..at + name.len());
        found.is_some_and(|b| b.eq_ignore_ascii_case(name.as_bytes()))
    };
    let mut out = String::with_capacity(html.len());
    let (mut copied, mut at) = (0, 0);
    while at < bytes.len() {
        if bytes[at] != b'<' {
            at += 1;
            continue;
        }
        if starts(at, "<!--") {
            at = position(at + 4, "-->");
            continue;
        }
        let is_name = bytes.get(at + 1).is_some_and(u8::is_ascii_alphabetic);
        let is_script = starts(at, "<script");
        // A style sheet is searched like the attributes of its element.
        let style_end = starts(at, "<style").then(|| position(at, "</style"));
        at += 1;
        if !is_name {
            continue;
        }
        let mut quote = None;
        // Can a reference begin here?
        let mut may_begin = false;
        while at < bytes.len() {
            let byte = bytes[at];
            match (style_end, quote) {
                (Some(end), _) if at >= end => break,
                (None, None) if byte == b'>' => break,
                (None, None) if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                (None, Some(open)) if byte == open => quote = None,
                _ => {}
            }
            if matches!(byte, b'"' | b'\'' | b'=' | b'(' | b',' | b';') {
                may_begin = true;
            } else if !byte.is_ascii_whitespace() {
                if may_begin {
                    let end = reference_end(html, at);
                    let reference = html[at..end].replace("&amp;", "&");
                    if let Some(url) = find(&reference) {
                        out.push_str(&html[copied..at]);
                        out.push_str(&url);
                        (copied, at) = (end, end);
                        may_begin = false;
                        continue;
                    }
                }
                may_begin = false;
            }
            at += 1;
        }
        if is_script {
            at = position(at, "</script");
        }
    }
    out.push_str(&html[copied..]);
    out
}

/// Where the reference that begins at `at` ends.
fn reference_end(html: &str, at: usize) -> usize {
    let is_end = |c: char| c.is_ascii_whitespace() || "\"'<>)".contains(c);
    let mut limit = html.len().min(at + MAX_REFERENCE);
    while !html.is_char_boundary(limit) {
        limit -= 1;
    }
    let text = &html[at..limit];
    let text = &text[..text.find(is_end).unwrap_or(text.len())];
    let quotes = ["&quot;", "&#39;", "&#34;"].iter();
    let end = quotes.filter_map(|q| text.find(q)).min();
    let text = text[..end.unwrap_or(text.len())].trim_end_matches(',');
    at + text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_core::MimeSource;

    const PICTURE: &str = "data:image/gif;base64,R0lGODlh";

    /// A part with `key: value` headers and its contents.
    fn part(depth: usize, content_type: &str, headers: &[(&str, &str)], data: &str) -> MimeEntity {
        let kind = match content_type {
            "message/rfc822" => MimeKind::Message,
            t if t.starts_with("multipart/") => MimeKind::Multipart,
            _ => MimeKind::Body,
        };
        let header = |name: &str| {
            let found = headers.iter().find(|h| h.0 == name);
            found.map(|h| h.1.to_owned())
        };
        MimeEntity {
            item_name: "Body".into(),
            kind,
            depth,
            content_type: content_type.into(),
            charset: None,
            transfer_encoding: None,
            content_encoding: None,
            disposition: header("Content-Disposition"),
            file_name: header("name"),
            content_id: header("Content-ID"),
            headers: headers
                .iter()
                .map(|h| (h.0.to_owned(), h.1.to_owned()))
                .collect(),
            source: MimeSource::Inline(data.into()),
        }
    }

    fn message(entities: &[MimeEntity]) -> Message {
        render(entities, &|entity| match &entity.source {
            MimeSource::Inline(data) if data != b"unreadable" => Ok(data.clone()),
            _ => Err("unreadable".into()),
        })
    }

    #[test]
    fn html_is_preferred_and_gets_its_pictures() {
        let out = message(&[
            part(0, "multipart/related", &[], ""),
            part(1, "multipart/alternative", &[], ""),
            part(2, "text/plain", &[], "plain"),
            part(2, "text/html", &[], "<img src=cid:a%40b>"),
            part(
                1,
                "image/gif",
                &[("Content-ID", "<a@b>"), ("name", "a.gif")],
                "GIF89a",
            ),
        ]);
        let html = format!("<iframe sandbox srcdoc=\"&lt;img src={PICTURE}&gt;\"></iframe>\n");
        assert_eq!(out.html, html);
        assert!(!out.incomplete && out.files.is_empty());
    }

    #[test]
    fn other_parts_are_shown_in_their_order() {
        let attached = [("Content-Disposition", "attachment"), ("name", "b.gif")];
        let out = message(&[
            part(0, "multipart/mixed", &[], ""),
            part(1, "text/plain", &[], "one"),
            part(1, "image/gif", &[("name", "\"a\"")], "GIF89a"),
            part(1, "message/rfc822", &[], ""),
            part(2, "text/plain", &[("Subject", "a<b")], "two"),
            part(1, "image/gif", &attached, "GIF89a"),
            part(1, "image/tiff", &[("name", "c.tif")], "II*\0"),
        ]);
        assert_eq!(
            out.html,
            format!(
                "<pre>one</pre>\n<p><img src=\"{PICTURE}\" alt=\"&quot;a&quot;\"></p>\n\
                 <h2>Forwarded: a&lt;b</h2>\n<pre>two</pre>\n<p class=\"warning\">\
                 Part of the message that cannot be shown: c.tif</p>\n"
            )
        );
        assert!(out.incomplete);
        assert_eq!(out.files, [(2, Some(6)), (5, Some(6)), (6, Some(4))]);
    }

    #[test]
    fn unreadable_text_is_reported() {
        let out = message(&[part(0, "text/plain", &[], "unreadable")]);
        assert!(out.incomplete && out.html.contains("cannot be shown: text/plain"));
    }

    #[test]
    fn references_are_replaced_where_browsers_look_for_them() {
        let insert = |html: &str| {
            insert_pictures(html, |r| {
                matches!(r, "cid:a" | "http://x/?a&b").then(|| "NEW".to_owned())
            })
        };
        for (html, wanted) in [
            ("<img src=\"cid:a\">", "<img src=\"NEW\">"),
            (
                "<img alt='a > b' src = cid:a>",
                "<img alt='a > b' src = NEW>",
            ),
            (
                "<td background='http://x/?a&amp;b'>",
                "<td background='NEW'>",
            ),
            (
                "<p style=\"background:url(&quot;cid:a&quot;)\">",
                "<p style=\"background:url(&quot;NEW&quot;)\">",
            ),
            (
                "<img srcset=\"cid:a 1x, cid:a 2x\">",
                "<img srcset=\"NEW 1x, NEW 2x\">",
            ),
            (
                "<style>p{background:url( 'cid:a' )}</style>(cid:a)",
                "<style>p{background:url( 'NEW' )}</style>(cid:a)",
            ),
        ] {
            assert_eq!(insert(html), wanted);
        }
        for same in [
            "text \"cid:a\" 1 < 2 \"cid:a\"",
            "<!-- ' <img src=\"cid:a\"> -->",
            "<script>x='<img src=\"cid:a\">'</script>",
            "<img src=\"cid:ab\">",
            "<img src=\"\u{e4}cid:a",
            "<",
            "",
        ] {
            assert_eq!(insert(same), same);
        }
        // Any sequence of these is copied as it is.
        let pieces = [
            "<",
            ">",
            "\"",
            "'",
            "=",
            "(",
            ")",
            "<img src=",
            "<style",
            "</style>",
            "<script>",
            "</script>",
            "<!--",
            "-->",
            "&quot;",
            "cid:",
            " ",
            "\u{e4}",
            "\u{1F4CE}",
            ",",
        ];
        let mut state = 1u32;
        for _ in 0..20_000 {
            let mut html = String::new();
            for _ in 0..12 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                html.push_str(pieces[(state >> 16) as usize % pieces.len()]);
            }
            assert_eq!(insert(&html), html);
        }
        // An unfinished reference at the limit, between the bytes of a character.
        let long = format!("<img src=\"a{}", "\u{e4}".repeat(MAX_REFERENCE));
        assert_eq!(insert(&long), long);
    }
}

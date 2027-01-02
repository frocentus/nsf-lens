//! `nsf-lens html`: documents as pages for the browser, with an overview.
//!
//! Everything comes from the database and is untrusted: text is escaped, scripts
//! and requests to other computers are forbidden by the header of each page, and
//! HTML mails are shown in a frame without any rights.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use nsf_core::{
    escape_html, Database, FieldKind, FileObject, ItemWalkStop, LinkTarget, MimeSource, Reference,
    ResolvedNote, Settings, Timedate, UnreachedReason, ITEM_SEALED, RICH_TEXT_CSS,
};

use crate::overview::{self, minute, Entry};
use crate::{attachments, mail};

const CSS: &str = "\
body{font:10pt Helvetica,Arial,sans-serif;max-width:60em;margin:2em auto;padding:0 1em}\
h1{font-size:16pt}.times{color:#555}h2{font-size:11pt;color:#555}\
.info td,.info th{text-align:left;vertical-align:top;padding:2px 12px 2px 0}\
.info td{white-space:pre-wrap;overflow-wrap:anywhere}\
.warning{color:#a00000}pre{white-space:pre-wrap}\
iframe{width:100%;height:80vh;border:1px solid #ccc}";

const POLICY: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; \
     form-action 'none'; base-uri 'none'";

/// What was written.
#[derive(Debug, Default)]
pub struct Summary {
    pub pages: usize,
    /// Pages of documents that could not be read completely.
    pub incomplete: usize,
    pub files: usize,
}

/// Write the documents, or only the note `only`, to a new or empty directory.
/// With `save_files` the attached files are saved in directories below `files`.
pub fn write_pages(
    db: &Database,
    only: Option<u32>,
    save_files: bool,
    settings: &Settings,
    dir: &Path,
) -> Result<Summary, String> {
    let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
    let chosen = |n: &&ResolvedNote| match only {
        Some(id) => n.rrv_identifier == id,
        None => {
            n.header.note_class.is_document() && !n.header.is_likely_deletion_stub() && !n.in_trash
        }
    };
    let notes: Vec<&ResolvedNote> = notes.iter().filter(chosen).collect();
    if let (Some(id), true) = (only, notes.is_empty()) {
        return Err(format!("no note 0x{id:X}"));
    }
    attachments::prepare_target(dir)?;

    let database = db.header().database_id.notes_hex_id();
    let files: HashMap<String, String> = notes
        .iter()
        .map(|n| (n.header.unid_hex(), file_name(n)))
        .collect();
    let page_of = |target: &LinkTarget| match target {
        LinkTarget::Notes {
            database: found,
            document: Some(document),
            ..
        } if found.as_ref().map_or(true, |d| *d == database) => files.get(document).cloned(),
        _ => None,
    };
    let mut summary = Summary::default();
    let mut entries = Vec::new();
    for note in notes {
        let page = Page::read(db, note, settings, &page_of, save_files.then_some(dir))?;
        write(&dir.join(file_name(note)), &page.html)?;
        summary.pages += 1;
        summary.incomplete += usize::from(page.incomplete);
        summary.files += page.saved;
        entries.push(Entry {
            file: file_name(note),
            title: page.title,
            form: page.form,
            created: db.created(note),
            unid: note.header.unid_hex(),
            parent: db.parent_unid(note),
        });
    }
    if only.is_none() {
        let page = frame("Documents", &overview::render(&entries));
        write(&dir.join("index.html"), &page)?;
    }
    Ok(summary)
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn file_name(note: &ResolvedNote) -> String {
    format!("{:X}.html", note.rrv_identifier)
}

/// HTML from the database in a frame that may not run scripts, load anything
/// or lead the page elsewhere. The policy of the page also applies inside.
pub fn closed_frame(source: &str) -> String {
    format!(
        "<iframe sandbox srcdoc=\"{}\"></iframe>",
        escape_html(source)
    )
}

/// A complete page. `title` is plain text, `body` is HTML.
fn frame(title: &str, body: &str) -> String {
    let title = escape_html(title);
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n\
         <meta name=\"referrer\" content=\"no-referrer\">\n\
         <title>{title}</title>\n<style>{CSS}{}{RICH_TEXT_CSS}</style>\n</head>\n\
         <body>\n<h1>{title}</h1>\n{body}</body>\n</html>\n",
        overview::CSS
    )
}

struct Page {
    title: String,
    form: String,
    html: String,
    incomplete: bool,
    /// Number of files that were saved.
    saved: usize,
}

/// An attached file, as it is listed on the page.
struct Attached {
    name: String,
    size: Option<usize>,
    /// Address of the saved file, or why there is none.
    saved: Option<Result<String, String>>,
}

impl Attached {
    /// Save the file for a note below `dir`, if there is one.
    fn new(
        note: &ResolvedNote,
        dir: Option<&Path>,
        name: String,
        size: Option<usize>,
        read: impl FnOnce() -> Result<Vec<u8>, String>,
    ) -> Self {
        let mut out = Self {
            name,
            size,
            saved: None,
        };
        if let Some(dir) = dir {
            let folder = format!("{:X}", note.rrv_identifier);
            let target = dir.join("files").join(&folder);
            out.saved = Some(read().and_then(|data| {
                let name = attachments::save(&target, &out.name, &data)?;
                out.size = Some(data.len());
                Ok(format!("files/{folder}/{}", percent_encoded(&name)))
            }));
        }
        out
    }

    fn address(&self) -> Option<&String> {
        self.saved.as_ref()?.as_ref().ok()
    }

    fn html(&self) -> String {
        let name = escape_html(&self.name);
        let size = self
            .size
            .map_or("not readable".into(), |n| format!("{n} bytes"));
        match &self.saved {
            None => format!("<li>{name} ({size})</li>"),
            Some(Ok(address)) => {
                format!(
                    "<li><a href=\"{}\">{name}</a> ({size})</li>",
                    escape_html(address)
                )
            }
            Some(Err(error)) => {
                let error = escape_html(error);
                format!("<li>{name} <span class=\"warning\">not saved: {error}</span></li>")
            }
        }
    }
}

/// A file name as a part of an address.
pub fn percent_encoded(name: &str) -> String {
    let mut out = String::new();
    for &byte in name.as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte.into());
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

impl Page {
    fn read(
        db: &Database,
        note: &ResolvedNote,
        settings: &Settings,
        page_of: &dyn Fn(&LinkTarget) -> Option<String>,
        save_to: Option<&Path>,
    ) -> Result<Self, String> {
        let names = db.bucket_descriptor_block().map_err(|e| e.to_string())?;
        let names = names.ok_or("database has no readable BDB")?;
        let mut fields: Vec<(String, String)> = Vec::new();
        // Long HTML is divided into several items.
        let mut sources: Vec<(String, String)> = Vec::new();
        let walk = db.note_items_walk(note);
        let unread = walk.unreached.iter();
        let unread = unread.filter(|u| u.reason == UnreachedReason::Unexplained);
        let mut incomplete = walk.stop != ItemWalkStop::Complete || unread.count() > 0;
        let mut sealed = BTreeSet::new();
        for item in &walk.items {
            let kind = names.field_kind(item.name_id);
            let is_value = matches!(
                item.effective_kind(kind),
                FieldKind::Text
                    | FieldKind::TextList
                    | FieldKind::Number
                    | FieldKind::Time
                    | FieldKind::TimeRange
                    | FieldKind::Rfc822Text
            );
            let name = names.name(item.name_id).unwrap_or_default();
            if name.starts_with('$') {
                continue;
            }
            if item.type_flags & ITEM_SEALED != 0 {
                sealed.insert(name.to_owned());
                continue;
            }
            incomplete |= item.is_damaged();
            if item.effective_kind(kind) == FieldKind::Html {
                let value = item.render(kind);
                match sources.iter_mut().find(|s| s.0 == name) {
                    Some((_, text)) => text.push_str(&value),
                    None => sources.push((name.to_owned(), value)),
                }
            }
            if is_value {
                fields.push((name.to_owned(), item.render(kind)));
            }
        }
        let find = |wanted: &str| {
            let mut found = fields.iter().filter(|f| f.0.eq_ignore_ascii_case(wanted));
            let value = found.find_map(|f| f.1.lines().next().map(str::trim));
            value.filter(|v| !v.is_empty()).map(str::to_owned)
        };
        let id = format!("Document {:X}", note.rrv_identifier);
        let title = ["Subject", "Title", "Name"].iter().find_map(|n| find(n));
        let title = title.unwrap_or(id);
        let form = find("Form").unwrap_or_default();

        let mut body = String::new();
        let time = |t: Timedate| minute(&t.iso8601().unwrap_or_default());
        let created = db.created(note).map(time);
        let _ = writeln!(
            body,
            "<p class=\"times\">Created {}, modified {}</p>",
            created.as_deref().unwrap_or("-"),
            time(note.header.modification_time)
        );
        if incomplete {
            body.push_str("<p class=\"warning\">Some fields could not be read.</p>\n");
        }
        if !sealed.is_empty() {
            let names = Vec::from_iter(sealed).join(", ");
            let names = escape_html(&names);
            let _ = writeln!(body, "<p class=\"warning\">Encrypted fields: {names}</p>");
        }
        let mime = db.mime_content(note);
        // Large parts of a mail are stored as files, under a name of their own.
        let is_part = |file: &FileObject| {
            let mut sources = mime.entities.iter().map(|e| &e.source);
            sources.any(|s| matches!(s, MimeSource::File(f) if f == file))
        };
        let mut files = Vec::new();
        for file in db.file_objects(note).iter().filter(|f| !is_part(f)) {
            let (name, size) = (file.name.clone(), Some(file.size as usize));
            let read = || db.read_file_object(file).map_err(|e| e.to_string());
            files.push(Attached::new(note, save_to, name, size, read));
        }
        let rich = db.rich_text_html(note, Some(settings), &|reference| match reference {
            Reference::Link(target) => page_of(target),
            Reference::File(name) => {
                let file = files.iter().find(|f| f.name == name)?;
                file.address().cloned()
            }
        });
        let shown = rich.iter().filter(|f| !f.item_name.starts_with('$'));
        for field in shown {
            let _ = writeln!(body, "<h2>{}</h2>", escape_html(&field.item_name));
            if field.unread_bytes > 0 {
                incomplete = true;
                let _ = writeln!(
                    body,
                    "<p class=\"warning\">This field is damaged, {} bytes could not be read.</p>",
                    field.unread_bytes
                );
            }
            if !field.uncalculated.is_empty() {
                let _ = writeln!(
                    body,
                    "<p class=\"warning\">Some formulas could not be calculated: {}. Paragraphs that \
                     they may hide are shown.</p>",
                    escape_html(&field.uncalculated.join("; "))
                );
            }
            let _ = writeln!(body, "<div class=\"rt\">\n{}</div>", field.html);
        }
        for (name, source) in &sources {
            let _ = writeln!(
                body,
                "<h2>{}</h2>\n{}",
                escape_html(name),
                closed_frame(source)
            );
        }
        let message = mail::render(&mime.entities, &|part| {
            db.read_mime_entity(part).map_err(|e| e.to_string())
        });
        if !message.html.is_empty() {
            body.push_str("<h2>Message</h2>\n");
            body.push_str(&message.html);
        }
        incomplete |= message.incomplete;
        if !mime.unreadable.is_empty() {
            incomplete = true;
            body.push_str("<p class=\"warning\">A part of the message could not be read.</p>\n");
        }
        for &(at, size) in &message.files {
            let part = &mime.entities[at];
            let name = attachments::part_name(part, at + 1);
            let read = || db.read_mime_entity(part).map_err(|e| e.to_string());
            files.push(Attached::new(note, save_to, name, size, read));
        }
        if !files.is_empty() {
            body.push_str("<h2>Attached files</h2>\n<ul>\n");
            for file in &files {
                incomplete |= matches!(file.saved, Some(Err(_)));
                let _ = writeln!(body, "{}", file.html());
            }
            body.push_str("</ul>\n");
        }
        body.push_str("<details><summary>Fields</summary>\n<table class=\"info\">\n");
        for (name, value) in &fields {
            let (name, value) = (escape_html(name), escape_html(value));
            let _ = writeln!(body, "<tr><th>{name}</th><td>{value}</td></tr>");
        }
        body.push_str("</table>\n</details>\n");
        Ok(Self {
            html: frame(&title, &body),
            title,
            form,
            incomplete,
            saved: files.iter().filter(|f| f.address().is_some()).count(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            locale: nsf_core::Locale::us(),
            now: Timedate::EMPTY,
            user_name: String::new(),
        }
    }

    #[test]
    fn a_file_that_cannot_be_saved_is_named_on_the_page() {
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let raw = nsf_writer::create_database("Test", now).unwrap();
        let raw = nsf_writer::create_document(&Database::open(&raw).unwrap(), &[], now);
        let db = Database::open(&raw.unwrap().image).unwrap();
        let note = db.enumerate_notes().unwrap().notes.remove(0);
        let exe = std::env::current_exe().unwrap();
        let dir = exe.with_file_name(format!("nsf-lens-html-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Takes the place of the directory for the files.
        std::fs::write(dir.join("files"), b"").unwrap();
        let read = || Ok(b"1".to_vec());
        let file = Attached::new(&note, Some(&dir), "a<b.txt".into(), None, read);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(file.address().is_none());
        let html = file.html();
        let start = "<li>a&lt;b.txt <span class=\"warning\">not saved: cannot write ";
        assert!(html.starts_with(start), "{html}");
    }

    #[test]
    fn foreign_html_stays_in_its_frame() {
        let frame = closed_frame("</iframe><script>\"x\"</script>");
        assert_eq!(
            frame,
            "<iframe sandbox srcdoc=\"&lt;/iframe&gt;&lt;script&gt;&quot;x&quot;\
             &lt;/script&gt;\"></iframe>"
        );
    }

    #[test]
    fn a_page_has_a_policy_and_an_escaped_title() {
        let page = frame("</title><script>", "<p>x</p>\n");
        assert!(page.contains("<title>&lt;/title&gt;&lt;script&gt;</title>"));
        assert!(page.contains("content=\"default-src 'none';"));
        assert!(!page.contains("<script"));
    }

    #[test]
    fn saved_files_are_linked() -> Result<(), Box<dyn std::error::Error>> {
        use nsf_writer::{attach_file, create_database, create_document, FieldValue, NewFile};

        let now = nsf_writer::edit::now()?;
        let image = create_database("Test", now)?;
        let fields = [("Subject", FieldValue::Text("Files"))];
        let created = create_document(&Database::open(&image)?, &fields, now)?;
        let mut image = created.image;
        for (name, data, field) in [
            ("a #1 \u{e4}.txt", "one", Some("Body")),
            ("index.html", "two", None),
        ] {
            let file = NewFile {
                name,
                data: data.as_bytes(),
                created: now,
                modified: now,
            };
            let db = Database::open(&image)?;
            image = attach_file(&db, created.note_id, file, field, None)?;
        }
        let db = Database::open(&image)?;

        // Next to the test program: security software may keep it out of %TEMP%.
        let exe = std::env::current_exe()?;
        let dir = exe.with_file_name(format!("nsf-lens-pages-{}", std::process::id()));
        let summary = write_pages(&db, None, true, &settings(), &dir)?;
        assert_eq!(
            (summary.pages, summary.files, summary.incomplete),
            (1, 2, 0)
        );
        let folder = format!("{:X}", created.note_id);
        let page = std::fs::read_to_string(dir.join(format!("{folder}.html")))?;
        let address = format!("files/{folder}/a%20%231%20%C3%A4.txt");
        assert_eq!(page.matches(&format!("<a href=\"{address}\">")).count(), 2);
        assert!(page.contains(&format!(
            "files/{folder}/index.html\">index.html</a> (3 bytes)"
        )));
        let saved = dir.join("files").join(folder);
        assert_eq!(std::fs::read(saved.join("a #1 \u{e4}.txt"))?, b"one");
        assert_eq!(std::fs::read(saved.join("index.html"))?, b"two");
        std::fs::remove_dir_all(&dir)?;

        let summary = write_pages(&db, None, false, &settings(), &dir)?;
        assert_eq!((summary.pages, summary.files), (1, 0));
        assert!(!dir.join("files").exists());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn the_overview_has_responses_and_the_time_of_creation(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use nsf_writer::{create_database, create_document, create_response, FieldValue};

        let time = |t: &str| Timedate::from_iso8601(t).ok_or("bad time");
        let now = time("2026-12-02T10:00Z")?;
        let image = create_database("Test", now)?;
        let fields = [("Subject", FieldValue::Text("Question"))];
        let old = time("2001-02-03T04:05Z")?;
        let first = create_document(&Database::open(&image)?, &fields, old)?;
        let fields = [("Subject", FieldValue::Text("Answer"))];
        let db = Database::open(&first.image)?;
        let second = create_response(&db, first.note_id, &fields, now)?;
        let db = Database::open(&second.image)?;

        let exe = std::env::current_exe()?;
        let dir = exe.with_file_name(format!("nsf-lens-overview-{}", std::process::id()));
        write_pages(&db, None, false, &settings(), &dir)?;
        let index = std::fs::read_to_string(dir.join("index.html"))?;
        std::fs::remove_dir_all(&dir)?;
        let line = |date: &str, id: u32, title: &str| {
            format!("<span class=\"date\">{date}</span><a href=\"{id:X}.html\">{title}</a>")
        };
        let question = line("2001-02-03 04:05", first.note_id, "Question");
        let answer = line("2026-12-02 10:00", second.note_id, "Answer");
        assert!(
            index.contains(&format!(
                "<details open><summary>{question} <span class=\"more\">(1 response)</span>\
                 </summary><ul>\n<li class=\"leaf\">{answer}</li>\n</ul></details>"
            )),
            "{index}"
        );
        Ok(())
    }
}

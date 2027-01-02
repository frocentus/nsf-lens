//! Gives XPages, custom controls, Java files and other files another name.

use nsf_core::{encode_lmbcs, Database, DesignKind, DesignSource, FieldKind, Result, Timedate};

use crate::build::{split_language, TEXTS};
use crate::design::design_changed;
use crate::edit::{check_version, find_note, next_time, refuse, store_in, Image};
use crate::files::{replace_compiled_source, CompiledSource, CLASS_ITEMS};
use crate::head::TakenNames;
use crate::new_design::{check_source_name, is_hidden, NewKind, XSP};
use crate::record::Record;

/// The result of [`rename_source`].
#[derive(Debug, Clone)]
pub struct Renamed {
    pub bytes: Vec<u8>,
    /// The note ID of each element with another name, the old name and the new one.
    pub elements: Vec<(u32, String, String)>,
    /// The note IDs of pages that use a custom control by its new name now.
    pub pages: Vec<u32>,
}

/// Give an XPage, a custom control, a Java file or another file a new name, with its ending.
///
/// The files with the texts of a page in other languages are renamed with it. A custom
/// control also has another tag then, which is changed in all pages. Formulas, scripts and
/// links that name the element stay as they are, and so does the source of a Java file.
/// The compiled classes are removed, as they have the old name; [`build`](crate::build)
/// makes them anew.
///
/// Returns an error if another element has the name in the same language. Only ODS 55 can
/// be written.
pub fn rename_source(
    db: &Database,
    note_id: u32,
    new_title: &str,
    changed: Timedate,
) -> Result<Renamed> {
    check_version(db, "design element")?;
    let note = find_note(db, note_id, "design")?;
    let source = db.design_source(&note);
    let source = source.ok_or_else(|| refuse("design", "is no design element"))?;
    let old_title = &source.title;
    let fail = |detail: String| refuse(old_title, detail);
    let kind = kind_of(&source).ok_or_else(|| {
        fail("only XPages, custom controls, Java files and other files are renamed here".into())
    })?;
    check_source_name(kind, new_title).map_err(|detail| fail(detail.into()))?;
    if kind == NewKind::File {
        let is_name = |part: &str| !part.trim().is_empty() && part != "." && part != "..";
        if !new_title.split('/').all(is_name) || new_title.contains(['\\', '|', ':']) {
            return Err(fail(format!("'{new_title}' is no name of a file")));
        }
        let is_class = |title: &str| title.starts_with("WEB-INF/");
        if is_hidden(old_title) != is_hidden(new_title)
            || is_class(old_title) != is_class(new_title)
        {
            let detail = "a file of the project behind the application stays one, and others do \
                          not become one";
            return Err(fail(detail.into()));
        }
    }

    let mut all = Vec::new();
    for note in db.enumerate_notes()?.notes {
        if !note.in_trash && !note.header.is_likely_deletion_stub() {
            if let Some(source) = db.design_source(&note) {
                all.push((note, source));
            }
        }
    }
    let mut renames = vec![(note_id, new_title.to_owned())];
    let pages = old_title.strip_suffix(XSP).zip(new_title.strip_suffix(XSP));
    if let Some((old, new)) = pages {
        let is_page = |name: &str| {
            let name = format!("{name}{XSP}");
            (all.iter()).any(|(_, s)| s.kind == source.kind && s.title == name)
        };
        for (note, texts) in all.iter().filter(|(_, s)| s.kind == source.kind) {
            let Some(name) = texts.title.strip_suffix(TEXTS) else {
                continue;
            };
            let (page, language) = split_language(name);
            if name == old {
                renames.push((note.rrv_identifier, format!("{new}{TEXTS}")));
            } else if page == old && !language.is_empty() && !is_page(name) {
                let title = format!("{new}_{language}{TEXTS}");
                renames.push((note.rrv_identifier, title));
            }
        }
    }
    let is_own = |id: u32| renames.iter().any(|r| r.0 == id);
    let taken = TakenNames::read(db, is_own)?;
    for (id, name) in &renames {
        let own = all.iter().find(|(n, _)| n.rrv_identifier == *id);
        let language = own.map_or("", |(_, s)| &s.language);
        if taken.has(source.kind, language, name) {
            let detail = format!("'{name}' is the name of another element already");
            return Err(fail(detail));
        }
        if let Some(other) = taken.unclear(source.kind, language, name) {
            let detail = format!("'{name}' is the name of an element in the language {other}");
            return Err(fail(detail));
        }
    }

    // The properties of a control have its names, and pages have its tag.
    let mut edited: Vec<Edited> = Vec::new();
    if let (DesignKind::CustomControl, Some((old, new)), [page, config]) =
        (source.kind, pages, &source.files[..])
    {
        let text = utf8(&config.1, old_title)?;
        let file = |name: &str| format!("<composite-file>/{name}{XSP}</composite-file>");
        let tag = |name: &str| format!("<composite-name>{name}</composite-name>");
        let has_tag = text.contains(&tag(old));
        let new_text = text
            .replace(&file(old), &file(new))
            .replace(&tag(old), &tag(new));
        edited.push(Edited {
            id: note_id,
            page: page.1.clone(),
            config: Some(new_text.into_bytes()),
            source: &source,
        });
        let uri = between(text, "<namespace-uri>", "</namespace-uri>").unwrap_or_default();
        for (note, page) in all.iter().filter(|(_, s)| {
            has_tag
                && matches!(s.kind, DesignKind::XPage | DesignKind::CustomControl)
                && s.title.ends_with(XSP)
        }) {
            let id = note.rrv_identifier;
            let Some(new) = with_tag(&page.files[0].1, uri.trim(), old, new) else {
                continue;
            };
            match edited.iter_mut().find(|e| e.id == id) {
                Some(own) => own.page = new,
                None => edited.push(Edited {
                    id,
                    page: new,
                    config: page.files.get(1).map(|f| f.1.clone()),
                    source: page,
                }),
            }
        }
    }
    let new_sources: Vec<_> = edited
        .iter()
        .map(|own| {
            let new = CompiledSource {
                source: &own.page,
                config: own.config.as_deref(),
                classes: &own.source.classes,
            };
            (own.id, new)
        })
        .collect();
    let image = replace_compiled_source(db, &new_sources, changed)?;
    let bytes = with_names(&Database::open(&image)?, &renames, changed)?;
    let old_name = |id: u32| {
        let own = all.iter().find(|(n, _)| n.rrv_identifier == id);
        own.map(|(_, s)| s.title.clone()).unwrap_or_default()
    };
    Ok(Renamed {
        bytes,
        elements: renames
            .into_iter()
            .map(|(id, new)| (id, old_name(id), new))
            .collect(),
        pages: edited
            .iter()
            .map(|e| e.id)
            .filter(|id| *id != note_id)
            .collect(),
    })
}

/// A page or control with another text.
struct Edited<'a> {
    id: u32,
    page: Vec<u8>,
    config: Option<Vec<u8>>,
    source: &'a DesignSource,
}

fn kind_of(source: &DesignSource) -> Option<NewKind> {
    let is_texts = source.title.ends_with(TEXTS);
    Some(match source.kind {
        DesignKind::XPage if is_texts => NewKind::XPageTexts,
        DesignKind::CustomControl if is_texts => NewKind::CustomControlTexts,
        DesignKind::XPage => NewKind::XPage,
        DesignKind::CustomControl => NewKind::CustomControl,
        DesignKind::Java => NewKind::Java,
        DesignKind::File => NewKind::File,
        _ => return None,
    })
}

fn utf8<'a>(data: &'a [u8], title: &str) -> Result<&'a str> {
    std::str::from_utf8(data).map_err(|_| refuse(title, "its properties are not in UTF-8"))
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(&rest[..rest.find(end)?])
}

/// The page with the tag `new` instead of `old`, if it has that one.
fn with_tag(page: &[u8], uri: &str, old: &str, new: &str) -> Option<Vec<u8>> {
    let mut text = std::str::from_utf8(page).ok()?.to_owned();
    let mut is_changed = false;
    for prefix in prefixes(&text, uri) {
        for start in ["<", "</"] {
            let tag = format!("{start}{prefix}:{old}");
            let mut from = 0;
            while let Some(at) = text[from..].find(&tag).map(|at| from + at) {
                from = at + tag.len();
                let next = text[from..].chars().next();
                if next.is_some_and(|c| c.is_whitespace() || c == '/' || c == '>') {
                    text.replace_range(from - old.len()..from, new);
                    from = from - old.len() + new.len();
                    is_changed = true;
                }
            }
        }
    }
    is_changed.then(|| text.into_bytes())
}

/// The prefixes that a page has for a namespace, such as `xc`.
fn prefixes(page: &str, uri: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (at, mark) in page.match_indices("xmlns:") {
        let Some((prefix, value)) = page[at + mark.len()..].split_once('=') else {
            continue;
        };
        let value = value.trim_start();
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        let prefix = prefix.trim();
        if value[1..].split(quote).next() == Some(uri) && !found.iter().any(|f| f == prefix) {
            found.push(prefix.to_owned());
        }
    }
    found
}

fn with_names(db: &Database, renames: &[(u32, String)], changed: Timedate) -> Result<Vec<u8>> {
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let names = db.bucket_descriptor_block()?;
    for (n, (id, new)) in renames.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "design")?;
        let items = db.note_items(&note);
        let name_of = |id| names.as_ref().and_then(|names| names.name(id));
        let mut record = Record::read(db, &note, new)?;
        let old = db.design_source(&note).map(|s| s.title).unwrap_or_default();
        for name in ["$TITLE", "$FileNames"] {
            let Some(item) = items.iter().find(|i| name_of(i.name_id) == Some(name)) else {
                continue;
            };
            let kind = names.as_ref().map(|names| names.field_kind(item.name_id));
            if item.effective_kind(kind.unwrap_or(FieldKind::Unknown)) != FieldKind::Text {
                return Err(refuse(&old, format!("{name} is no single text")));
            }
            let value = item.as_text();
            let value = value.trim();
            let last = |title: &str| title.rsplit('/').next().unwrap_or_default().to_owned();
            let value = match () {
                () if value == old => new.clone(),
                () if value == last(&old) => last(new),
                () => return Err(refuse(&old, format!("{name} has another name"))),
            };
            record.replace_data(name, |_| Some(encode_lmbcs(&value)))?;
        }
        let present = items.iter().filter_map(|i| name_of(i.name_id));
        let mut old: Vec<&str> = present
            .filter(|n| CLASS_ITEMS.iter().any(|c| n.starts_with(c)))
            .collect();
        old.push("$Signature");
        record.take_items(&old);
        record.count_version(changed);
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_design, NewDesign};
    use nsf_core::Locale;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn database(files: &[(NewKind, &str, &str)]) -> (Vec<u8>, Vec<u32>) {
        let db = Database::open(&create_database("Test", TIME).unwrap()).unwrap();
        let new: Vec<_> = files
            .iter()
            .map(|(kind, title, text)| NewDesign {
                kind: *kind,
                title,
                contents: text.as_bytes(),
            })
            .collect();
        create_design(&db, &new, &Locale::us(), TIME).unwrap()
    }

    fn files(image: &[u8]) -> Vec<(String, String)> {
        let db = Database::open(image).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let sources = notes.iter().filter_map(|n| db.design_source(n));
        let files = sources.flat_map(|s| s.files);
        let mut files: Vec<_> = files
            .map(|(name, data)| (name, String::from_utf8(data).unwrap()))
            .collect();
        files.sort();
        files
    }

    #[test]
    fn a_control_takes_its_tags_along() {
        let page = "<xp:view xmlns:xp=\"a\" xmlns:c='http://www.ibm.com/xsp/custom'>\
                    <c:box a=\"1\"/><c:boxes/><c:box>box</c:box></xp:view>";
        let (image, ids) = database(&[
            (NewKind::CustomControl, "box.xsp", "<xp:view/>"),
            (NewKind::CustomControlTexts, "box_de.properties", "a=b"),
            (NewKind::CustomControlTexts, "boxes.properties", "a=c"),
            (NewKind::XPage, "home.xsp", page),
            (NewKind::XPage, "box.xsp", "<xp:view/>"),
        ]);
        let db = Database::open(&image).unwrap();
        let new = rename_source(&db, ids[0], "frame.xsp", TIME).unwrap();
        assert_eq!(new.pages, [ids[3]]);
        assert_eq!(new.elements.len(), 2);
        let files = files(&new.bytes);
        let names: Vec<&str> = files.iter().map(|f| &f.0[..]).collect();
        let expected = [
            "box.xsp",
            "boxes.properties",
            "frame.xsp",
            "frame.xsp-config",
            "frame_de.properties",
            "home.xsp",
        ];
        assert_eq!(names, expected);
        assert!(files[3]
            .1
            .contains("<composite-name>frame</composite-name>"));
        assert!(files[3]
            .1
            .contains("<composite-file>/frame.xsp</composite-file>"));
        let page = page
            .replace("<c:box ", "<c:frame ")
            .replace("<c:box>", "<c:frame>");
        assert_eq!(files[5].1, page.replace("</c:box>", "</c:frame>"));
    }

    #[test]
    fn names_are_checked() {
        let (image, ids) = database(&[
            (NewKind::XPage, "a.xsp", "<xp:view/>"),
            (NewKind::XPage, "b.xsp", "<xp:view/>"),
            (NewKind::XPage, "a_fr.xsp", "<xp:view/>"),
            (NewKind::XPageTexts, "a_fr.properties", "a=b"),
            (NewKind::Java, "org/A.java", "package org; class A {}"),
            (NewKind::File, "a.txt", "a"),
            (NewKind::StyleSheet, "a.css", "a {}"),
        ]);
        let db = Database::open(&image).unwrap();
        for (at, name, is_right) in [
            (0, "B.xsp", false),
            (0, "A.xsp", true),
            (0, "c.txt", false),
            (4, "com/example/B.java", true),
            (4, "B.class", false),
            (5, "texts/b.txt", true),
            (5, "WEB-INF/b.txt", false),
            (5, "../b.txt", false),
            (6, "b.css", false),
        ] {
            let result = rename_source(&db, ids[at], name, TIME);
            assert_eq!(result.is_ok(), is_right, "{name}");
            if let Ok(new) = result {
                // `a_fr.properties` belongs to the page `a_fr`.
                assert_eq!(new.elements.len(), 1);
                let files = files(&new.bytes);
                assert!(files.iter().any(|f| f.0 == name), "{files:?}");
            }
        }
    }

    #[test]
    fn files_can_have_the_same_name_in_several_languages() {
        let (image, ids) = database(&[
            (NewKind::File, "a.css", "a {}"),
            (NewKind::File, "b.css", "b {}"),
        ]);
        let with_language = |image: &[u8], id: u32, language: &str| {
            let db = Database::open(image).unwrap();
            let note = find_note(&db, id, "").unwrap();
            let mut head = db.design_source(&note).unwrap().head();
            head.language = language.into();
            crate::change_heads(&db, &[(id, head)], TIME).unwrap().0
        };
        let rename = |image: &[u8]| {
            let db = Database::open(image).unwrap();
            rename_source(&db, ids[1], "A.css", TIME)
        };
        let image = with_language(&image, ids[0], "de");
        let error = rename(&image).unwrap_err().to_string();
        assert!(error.contains("in the language de"), "{error}");
        assert!(rename(&with_language(&image, ids[1], "DE")).is_err());
        let new = rename(&with_language(&image, ids[1], "en")).unwrap();
        let names: Vec<_> = files(&new.bytes).into_iter().map(|f| f.0).collect();
        assert_eq!(names, ["A.css", "a.css"]);
    }
}

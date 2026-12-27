//! The properties of forms, subforms and pages.

use nsf_core::{
    encode_lmbcs, walk_cd, Database, DesignSource, FormOptions, NoteItem, Result, Timedate,
    ITEM_SUMMARY,
};

use crate::design::{add_own_items, design_changed};
use crate::edit::{check_version, find_note, next_time, refuse, store_in, Image};
use crate::files::ITEM_SIGN;
use crate::record::Record;

const INFO: &str = "$Info";
const HTML_CODE: &str = "$HTMLCode";
const TYPE_TEXT: u16 = 0x0500;
const TYPE_RICH_TEXT: u16 = 0x0001;
const LINK_COLORS: u16 = 0xFF77;

type Outcome<T> = std::result::Result<T, String>;
/// Names of options with their new values, as [`FormOptions`] has them.
pub type NewOptions = Vec<(String, String)>;

/// The heading above the options of this element.
fn heading_of(source: &DesignSource) -> Option<String> {
    let options = source.options.as_ref()?;
    Some(format!("---- {} ----", options.heading()))
}

/// Takes the section with the options out of a text, and returns what is different
/// in it.
///
/// Without the section, the text is one without options, and the element keeps them.
pub(crate) fn take_options(source: &DesignSource, text: &str) -> Outcome<(String, NewOptions)> {
    let nothing = || (text.to_owned(), Vec::new());
    let (Some(before), Some(heading)) = (&source.options, heading_of(source)) else {
        return Ok(nothing());
    };
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().position(|l| l.trim_end() == heading) else {
        return Ok(nothing());
    };
    let rest = &lines[start + 1..];
    let size = rest.iter().position(|l| l.starts_with("---- "));
    let end = start + 1 + size.unwrap_or(rest.len());

    let mut after = before.clone();
    let mut given: Vec<&str> = Vec::new();
    for (i, line) in lines.iter().enumerate().take(end).skip(start + 1) {
        if line.trim().is_empty() {
            continue;
        }
        let fail = |detail: String| Err(format!("line {}: {detail}", i + 1));
        let Some((name, value)) = line.split_once(':') else {
            return fail("an option is a name and a value, as in 'background: white'".into());
        };
        let name = name.trim();
        if given.contains(&name) {
            return fail(format!("'{name}' is given twice"));
        }
        given.push(name);
        if let Err(detail) = after.set(name, value) {
            return fail(detail);
        }
    }
    let mut changed = Vec::new();
    for (name, usual) in before.defaults() {
        if !given.contains(&name) {
            let result = after.set(name, usual);
            result.map_err(|detail| format!("{name}: {detail}"))?;
        }
        let value = after
            .get(name)
            .filter(|v| before.get(name).as_ref() != Some(v));
        changed.extend(value.map(|value| (name.to_owned(), value)));
    }
    let mut others: Vec<&str> = lines[..start].to_vec();
    others.extend(&lines[end..]);
    Ok((others.join("\n") + "\n", changed))
}

/// Give forms, subforms and pages other properties. Each has its note ID and the
/// options with their new values, as [`FormOptions`] has them.
///
/// The signature is removed. Returns an error, and never a partial result, if there is
/// no such option or value. Only ODS 55 can be written.
pub fn change_form_options(
    db: &Database,
    forms: &[(u32, NewOptions)],
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "form")?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let forms = forms.iter().filter(|f| !f.1.is_empty());
    for (n, (id, new)) in forms.enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "form")?;
        let source = db.design_source(&note);
        let source = source.ok_or_else(|| refuse("form", "is no design element"))?;
        let title = &source.title;
        let before = source.options.as_ref();
        let before = before.ok_or_else(|| refuse(title, "has no options that can be changed"))?;
        let mut after = before.clone();
        for (name, value) in new {
            let result = after.set(name, value);
            result.map_err(|detail| refuse(title, format!("{name}: {detail}")))?;
        }

        let names = db.bucket_descriptor_block()?;
        let items = db.note_items(&note);
        let name_of = |i: &NoteItem<'_>| names.as_ref().and_then(|n| n.name(i.name_id));
        let place = |wanted: &str| {
            let same =
                |i: &NoteItem<'_>| name_of(i).is_some_and(|n| n.eq_ignore_ascii_case(wanted));
            items.iter().position(same)
        };
        let mut record = Record::read(db, &note, title)?;
        record.count_version(changed);
        if before.info != after.info {
            let at = place(INFO).ok_or_else(|| refuse(title, "has no $Info"))?;
            record.replace_at(at, title, vec![after.info.clone()])?;
        }
        let mut added = Vec::new();
        if before.links != after.links {
            let data = |at: usize| items.get(at).map_or(&[][..], |i| i.data());
            let has_links = |at: &usize| {
                let records = walk_cd(data(*at)).records;
                records.iter().any(|r| r.signature == LINK_COLORS)
            };
            let all = items.iter().enumerate();
            let all =
                all.filter(|i| name_of(i.1).is_some_and(|n| n.eq_ignore_ascii_case(HTML_CODE)));
            let all: Vec<usize> = all.map(|(at, _)| at).collect();
            let at = all.iter().copied().find(has_links).or(all.first().copied());
            let new = with_links(at.map_or(&[][..], data), &after.links);
            match at {
                Some(at) => record.replace_at(at, title, vec![new])?,
                None => added.push((HTML_CODE, TYPE_RICH_TEXT, ITEM_SIGN, new)),
            }
        }
        // Now the numbers of the items no longer matter.
        for (item, _, after) in texts(before)
            .into_iter()
            .zip(texts(&after))
            .map(|((item, before), (_, after))| (item, before, after))
            .filter(|(_, before, after)| before != after)
        {
            let name = place(item).and_then(|at| name_of(&items[at]));
            match (name, after) {
                (Some(name), Some(text)) => {
                    record.replace_data(name, |_| Some(encode_lmbcs(&text)))?;
                }
                (Some(name), None) => drop(record.take_items(&[name])),
                (None, Some(text)) => {
                    let flags = ITEM_SUMMARY | ITEM_SIGN;
                    added.push((item, TYPE_TEXT, flags, encode_lmbcs(&text)));
                }
                (None, None) => {}
            }
        }
        record.take_items(&["$Signature"]);
        let sequence = record.sequence_number();
        add_own_items(&mut image, &mut record, &added, sequence)?;
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// The items with a text that belong to the options.
fn texts(options: &FormOptions) -> [(&'static str, Option<String>); 6] {
    let text = |text: &String| (!text.is_empty()).then(|| text.clone());
    let switch = |on: bool| on.then(|| "1".to_owned());
    [
        ("$Flags", Some(options.flags.clone())),
        ("$WebFlags", text(&options.web_flags)),
        ("$ConflictAction", text(&options.conflicts)),
        ("$BackgroundRepeat", text(&options.repeat)),
        ("$NoBackgroundOverride", switch(options.no_override)),
        ("$PublicAccess", switch(options.public_access)),
    ]
}

/// The contents of `$HTMLCode` with other colors of links.
fn with_links(old: &[u8], links: &[u8]) -> Vec<u8> {
    let mut record = LINK_COLORS.to_le_bytes().to_vec();
    record.extend(((links.len() + 4) as u16).to_le_bytes());
    record.extend(links);
    let records = walk_cd(old).records;
    let Some(present) = records.iter().find(|r| r.signature == LINK_COLORS) else {
        record.extend(old);
        return record;
    };
    let start = present.bytes.as_ptr() as usize - old.as_ptr() as usize;
    [&old[..start], &record, &old[start + present.bytes.len()..]].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form_lines::tests::{form, FORM};
    use crate::{design_text_changes, replace_element_file};
    use nsf_core::Locale;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn source(raw: &[u8], id: u32) -> DesignSource {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        db.design_source(&note).unwrap()
    }

    fn items(raw: &[u8], id: u32) -> Vec<(String, Vec<u8>)> {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        let all = items.iter().map(|i| {
            let name = names.name(i.name_id).unwrap_or_default();
            (name.to_owned(), i.data().to_vec())
        });
        all.collect()
    }

    /// The form with this section, and what was different in it.
    fn write(raw: &[u8], id: u32, section: &str) -> Result<(Vec<u8>, usize)> {
        let text = FORM.replacen("\n\n", &format!("\n\n---- form ----\n{section}\n"), 1);
        let changes = design_text_changes(&source(raw, id), None, &text)?;
        assert!(changes.form.is_empty() && changes.codes.is_empty());
        let count = changes.options.len();
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok((new.bytes.unwrap_or_else(|| raw.to_vec()), count))
    }

    #[test]
    fn options_are_written_and_read_again() {
        let (raw, id) = form(b"D", &["A", "B", "C"]);
        let before = "type: document\nbackground: white\nsearch builder: no\n";
        assert_eq!(source(&raw, id).options.unwrap().text(), before);
        // Texts of older versions of this program do not have the section.
        assert!(design_text_changes(&source(&raw, id), None, FORM)
            .unwrap()
            .is_empty());
        assert_eq!(write(&raw, id, before).unwrap(), (raw.clone(), 0));

        let section = "type: response\nbackground: #123456\nhidden in: web\n\
                       inherit document: link in Body\nconflicts: merge\npublic access: yes\n\
                       HTML for all fields: yes\nvisited links: red\n";
        let (new, count) = write(&raw, id, section).unwrap();
        // The missing line has the usual value.
        assert_eq!(count, 9);
        assert_eq!(source(&new, id).options.unwrap().text(), section);
        let found = items(&new, id);
        let data = |name: &str| {
            let mut same = found.iter().filter(|i| i.0 == name);
            let first = same.next().map(|i| i.1.clone());
            assert!(same.next().is_none(), "{name}");
            first
        };
        assert_eq!(data("$Signature"), None);
        assert_eq!(data("$ConflictAction").unwrap(), b"1");
        assert_eq!(data("$Info").unwrap()[24..], *b"Body");
        assert_eq!(data("$HTMLCode").unwrap().len(), 42);
        let body = |raw: &[u8]| items(raw, id).into_iter().find(|i| i.0 == "$Body");
        assert_eq!(body(&new), body(&raw));

        let (back, _) = write(&new, id, before).unwrap();
        assert_eq!(source(&back, id).options.unwrap().text(), before);
        let names: Vec<String> = items(&back, id).into_iter().map(|i| i.0).collect();
        assert!(!names
            .iter()
            .any(|n| n == "$PublicAccess" || n == "$WebFlags"));
    }

    #[test]
    fn other_records_stay_when_links_get_a_color() {
        let html = [0x5F, 0xFF, 4, 0];
        let one = with_links(&html, &[1; 38]);
        assert_eq!(one[42..], html);
        let two = with_links(&[&html[..], &one].concat(), &[2; 38]);
        assert_eq!(two[..8], [0x5F, 0xFF, 4, 0, 0x77, 0xFF, 42, 0]);
        assert_eq!(two[8..46], [2; 38]);
        assert_eq!(two[46..], html);
    }

    #[test]
    fn wrong_options_are_refused() {
        let (raw, id) = form(b"", &["A", "B", "C"]);
        for (section, error) in [
            ("type: reply", "line 4: this is one of: document"),
            ("type", "line 4: an option is a name and a value"),
            ("colour: red", "line 4: 'colour' is no option of a form"),
            (
                "type: document\ntype: response",
                "line 5: 'type' is given twice",
            ),
            ("insert dialog: yes", "line 4: 'insert dialog' is no option"),
            ("background repeat: once", "line 4: there is no image"),
        ] {
            let found = write(&raw, id, section).unwrap_err().to_string();
            assert!(found.contains(error), "{section}: {found}");
        }
        let db = Database::open(&raw).unwrap();
        let new = |name: &str, value: &str| vec![(id, vec![(name.to_owned(), value.to_owned())])];
        assert!(change_form_options(&db, &new("type", "reply"), TIME).is_err());
        assert!(change_form_options(&db, &new("type", "response"), TIME).is_ok());
    }
}

//! The properties of forms, subforms and pages.

use nsf_core::{
    encode_lmbcs, walk_cd, Database, DesignSource, FormOptions, Locale, NoteClass, NoteItem,
    Result, Timedate, ITEM_SUMMARY,
};

use crate::design::{
    add_own_items, check_defaults, clear_marks, design_changed, has_default, set_default,
};
use crate::edit::{check_version, find_note, next_time, refuse, store_in, Image};
use crate::files::ITEM_SIGN;
use crate::form_lines::compile_text;
use crate::record::Record;

const INFO: &str = "$Info";
/// The heading of the formula that selects the image in the background.
pub(crate) const IMAGE_FORMULA: &str = "background, name of a resource (formula)";
/// Stands for one that is not compiled yet.
const ANY_FORMULA: [u8; 4] = [4, 0, 0, 0];
const HTML_CODE: &str = "$HTMLCode";
const FLAGS: &str = "$Flags";
const OLD_IMAGE: &str = "$Background";
const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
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

/// Takes the section with a formula for the image in the background out of the text of
/// an element that has none yet.
pub(crate) fn take_image_formula(
    source: &DesignSource,
    text: &str,
) -> Outcome<(String, Option<String>)> {
    let is_heading = |line: &str| {
        let name = line.trim_end().strip_prefix("---- ");
        name.and_then(|n| n.strip_suffix(" ----")) == Some(IMAGE_FORMULA)
    };
    let is_present = source.codes.iter().any(|c| c.heading() == IMAGE_FORMULA);
    if is_present || source.options.is_none() || !text.lines().any(is_heading) {
        return Ok((text.to_owned(), None));
    }
    let (mut rest, mut formula) = (String::new(), None);
    let mut is_inside = false;
    for line in text.split_inclusive('\n') {
        if is_heading(line) {
            if formula.replace(String::new()).is_some() {
                return Err(format!("the section '{IMAGE_FORMULA}' is there twice"));
            }
            is_inside = true;
            continue;
        }
        is_inside &= !line.starts_with("---- ");
        match formula.as_mut().filter(|_| is_inside) {
            Some(formula) => *formula += line,
            None => rest += line,
        }
    }
    let formula = formula.map(|f| f.trim_end().to_owned());
    match formula.as_deref().map(str::trim) {
        Some("") => Err(format!("{IMAGE_FORMULA}: the code is missing")),
        _ => Ok((rest, formula)),
    }
}

/// Whether the section with the formula for the image fits the options.
pub(crate) fn check_image_formula(
    source: &DesignSource,
    new: &NewOptions,
    has_section: bool,
) -> Outcome<()> {
    let is_image = |o: &&(String, String)| o.0 == FormOptions::IMAGE;
    let image = match new.iter().find(is_image) {
        Some((_, value)) => Some(value.clone()),
        None => source
            .options
            .as_ref()
            .and_then(|o| o.get(FormOptions::IMAGE)),
    };
    let is_computed = image.is_some_and(|i| i.lines().next() == Some(FormOptions::COMPUTED));
    match (is_computed, has_section) {
        (true, false) => Err(format!("the line '---- {IMAGE_FORMULA} ----' is missing")),
        (false, true) => Err(format!(
            "the section '{IMAGE_FORMULA}' needs the line '{}: {}'",
            FormOptions::IMAGE,
            FormOptions::COMPUTED
        )),
        _ => Ok(()),
    }
}

/// Takes the section with the options out of a text, and returns what is different
/// in it.
///
/// Without the section, the text is one without options, and the element keeps them.
/// `formula` is that of the image in the background, if there was none before.
pub(crate) fn take_options(
    source: &DesignSource,
    text: &str,
    formula: Option<&str>,
) -> Outcome<(String, NewOptions)> {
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

    let mut given: Vec<(&str, &str, usize)> = Vec::new();
    for (i, line) in lines.iter().enumerate().take(end).skip(start + 1) {
        if line.trim().is_empty() {
            continue;
        }
        let fail = |detail: String| Err(format!("line {}: {detail}", i + 1));
        let Some((name, value)) = line.split_once(':') else {
            return fail("an option is a name and a value, as in 'background: white'".into());
        };
        let name = name.trim();
        if given.iter().any(|g| g.0 == name) {
            return fail(format!("'{name}' is given twice"));
        }
        given.push((name, value, i + 1));
    }
    // Some only mean something with another one in front of them.
    let order = |name: &str| before.defaults().position(|d| d.0 == name);
    given.sort_by_key(|g| order(g.0));
    let mut after = before.clone();
    for (name, usual) in before.defaults() {
        if !given.iter().any(|g| g.0 == name) {
            let result = after.set(name, usual);
            result.map_err(|detail| format!("{name}: {detail}"))?;
        }
    }
    let is_computed = |options: &FormOptions| {
        options.get(FormOptions::IMAGE).as_deref() == Some(FormOptions::COMPUTED)
    };
    for (name, value, line) in &given {
        let is_new_formula = *name == FormOptions::IMAGE
            && value.trim() == FormOptions::COMPUTED
            && !is_computed(before);
        let result = match (is_new_formula, formula) {
            (true, None) => Err(format!("the section '{IMAGE_FORMULA}' is missing")),
            (true, Some(_)) => after.set_image_formula(&ANY_FORMULA),
            (false, _) => after.set(name, value),
        };
        result.map_err(|detail| format!("line {line}: {detail}"))?;
    }
    let mut changed = Vec::new();
    for (name, _) in before.defaults() {
        let value = after
            .get(name)
            .filter(|v| before.get(name).as_ref() != Some(v));
        changed.extend(value.map(|value| match formula {
            Some(formula) if name == FormOptions::IMAGE && value == FormOptions::COMPUTED => {
                (name.to_owned(), format!("{value}\n{formula}"))
            }
            _ => (name.to_owned(), value),
        }));
    }
    let mut others: Vec<&str> = lines[..start].to_vec();
    others.extend(&lines[end..]);
    Ok((others.join("\n") + "\n", changed))
}

/// Give forms, subforms and pages other properties. Each has its note ID and the
/// options with their new values, as [`FormOptions`] has them. For an image in the
/// background that a new formula selects, the value is [`FormOptions::COMPUTED`] with
/// the formula in the next line. Numbers and dates in it follow `locale`.
///
/// The signature is removed. Returns an error, and never a partial result, if there is
/// no such option or value. Only ODS 55 can be written.
pub fn change_form_options(
    db: &Database,
    forms: &[(u32, NewOptions)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "form")?;
    check_defaults(FormOptions::DEFAULT, forms.iter().map(|f| &f.1[..]))?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let changes = forms.iter().filter(|f| !f.1.is_empty());
    for (n, (id, new)) in changes.enumerate() {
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
            let formula = value.split_once('\n');
            let result = match formula.filter(|f| f.0 == FormOptions::COMPUTED) {
                Some((_, formula)) if name == FormOptions::IMAGE => {
                    compile_text(formula, locale, changed)
                        .and_then(|formula| after.set_image_formula(&formula))
                }
                _ => after.set(name, value),
            };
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
        for (before, after) in own_items(before).into_iter().zip(own_items(&after)) {
            if before.data == after.data {
                continue;
            }
            let item = after.name;
            let named =
                |i: &&NoteItem<'_>| name_of(i).is_some_and(|n| n.eq_ignore_ascii_case(item));
            let present: Vec<&NoteItem<'_>> = items.iter().filter(named).collect();
            if before.data.is_none() && !present.is_empty() {
                // Such as a field in the form, which has an item too.
                let detail = format!("already has {item} for something else, such as a field");
                return Err(refuse(title, detail));
            }
            let name = present.first().and_then(|i| name_of(i));
            match (name, after.data) {
                (Some(name), Some(data)) if present.len() == 1 => {
                    record.replace_data(name, |_| Some(data))?;
                }
                (name, data) => {
                    if let Some(name) = name {
                        record.take_items(&[name]);
                    }
                    added.extend(data.map(|data| (item, after.kind, after.flags, data)));
                }
            }
        }
        if before.has_old_image && !after.has_old_image {
            // The same image for version 4.
            if let Some(name) = place(OLD_IMAGE).and_then(|at| name_of(&items[at])) {
                record.take_items(&[name]);
            }
        }
        record.take_items(&["$Signature"]);
        let sequence = record.sequence_number();
        add_own_items(&mut image, &mut record, &added, sequence)?;
        if before.is_default != after.is_default {
            set_default(&mut image, &mut record, NoteClass::FORM, after.is_default);
        }
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    let bytes = image.finish()?;
    match forms
        .iter()
        .any(|f| has_default(FormOptions::DEFAULT, &f.1))
    {
        true => clear_marks(bytes, NoteClass::FORM),
        false => Ok(bytes),
    }
}

/// An item that belongs to the options.
struct OptionItem {
    name: &'static str,
    kind: u16,
    flags: u16,
    /// `None` if the element does not need it.
    data: Option<Vec<u8>>,
}

fn own_items(options: &FormOptions) -> Vec<OptionItem> {
    let text = |name: &'static str, text: &str| OptionItem {
        name,
        kind: TYPE_TEXT,
        flags: ITEM_SUMMARY | ITEM_SIGN,
        data: (!text.is_empty() || name == FLAGS).then(|| encode_lmbcs(text)),
    };
    let switch = |on: bool| if on { "1" } else { "" };
    let rich_text = |name: &'static str, data: &Vec<u8>| OptionItem {
        name,
        kind: TYPE_RICH_TEXT,
        flags: ITEM_SIGN,
        data: (!data.is_empty()).then(|| data.clone()),
    };
    let frame = OptionItem {
        name: "$FrameInfo",
        kind: TYPE_TEXT_LIST,
        flags: ITEM_SUMMARY | ITEM_SIGN,
        data: (!options.frame.is_empty()).then(|| text_list(&options.frame)),
    };
    vec![
        text(FLAGS, &options.flags),
        text("$WebFlags", &options.web_flags),
        text("$ConflictAction", &options.conflicts),
        text("$BackgroundRepeat", &options.repeat),
        text("$NoBackgroundOverride", switch(options.no_override)),
        text("$PublicAccess", switch(options.public_access)),
        text("$KeepPrivate", &options.keep_private),
        text("$HFFlags", &options.print_flags),
        frame,
        rich_text("$BackgroundR5", &options.image),
        rich_text("$RegionFrameset", &options.header_area),
        rich_text("$AUTOLAUNCH", &options.launch),
        rich_text("$Header", &options.printed[0]),
        rich_text("$Footer", &options.printed[1]),
    ]
}

/// The names in it are short.
fn text_list(entries: &[String]) -> Vec<u8> {
    let entries: Vec<Vec<u8>> = entries.iter().map(|e| encode_lmbcs(e)).collect();
    let sizes = std::iter::once(entries.len()).chain(entries.iter().map(Vec::len));
    let mut out: Vec<u8> = sizes.flat_map(|n| (n as u16).to_le_bytes()).collect();
    out.extend(entries.concat());
    out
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
    fn one_form_is_the_default() {
        let (raw, id) = form(b"", &["A", "B", "C"]);
        let usual = "type: document\nbackground: white\n";
        let is_default = |raw: &[u8], id: u32| source(raw, id).options.unwrap().is_default;
        let marks = |raw: &[u8]| {
            let notes = Database::open(raw)
                .unwrap()
                .enumerate_notes()
                .unwrap()
                .notes;
            let marked = notes.iter().filter(|n| n.header.note_class.0 == 0x8004);
            marked.map(|n| n.rrv_identifier).collect::<Vec<_>>()
        };
        assert!(!is_default(&raw, id));
        let section = "type: document\ndefault form: yes\nbackground: white\n";
        let (new, count) = write(&raw, id, section).unwrap();
        assert_eq!((count, marks(&new)), (1, vec![id]));
        assert_eq!(source(&new, id).options.unwrap().text(), section);

        // Another form becomes it, and this one loses its mark.
        let db = Database::open(&new).unwrap();
        let empty = Database::open(&crate::create_database("Test", TIME).unwrap()).unwrap();
        let copy = crate::copy_design(&empty, &db, &[id], TIME).unwrap();
        let elements = crate::design_elements(&Database::open(&copy).unwrap()).unwrap();
        assert_eq!(elements[0].class.0, 0x8004);
        let (two, other) = crate::form_lines::tests::add_form(&new, "Other");
        let yes = vec![("default form".to_owned(), "yes".to_owned())];
        let change = |raw: &[u8], forms: &[(u32, NewOptions)]| {
            change_form_options(&Database::open(raw).unwrap(), forms, &Locale::us(), TIME)
        };
        let moved = change(&two, &[(other, yes.clone())]).unwrap();
        assert_eq!(marks(&moved), [other]);
        assert!(is_default(&moved, other) && !is_default(&moved, id));
        assert!(change(&two, &[(other, yes.clone()), (id, yes)]).is_err());
        let (none, _) = write(&new, id, usual).unwrap();
        assert!(marks(&none).is_empty() && !is_default(&none, id));
    }

    #[test]
    fn options_can_have_items_of_their_own() {
        let (raw, id) = form(b"D", &["A", "B", "C"]);
        let section = "type: document\nbackground: white\nbackground image: \"a.gif\"\n\
                       background repeat: once\nsystem theme: no\nsearch builder: no\n\
                       open in frame: \"Content\" in \"Main\"\nlaunch: URL\n\
                       printing and copying: no\nprint header: \"Page &P\"\n\
                       print header font: Arial 10, bold, dark blue\n";
        // The font may be in front of its text.
        let mut lines: Vec<&str> = section.lines().collect();
        lines.reverse();
        let (new, _) = write(&raw, id, &(lines.join("\n") + "\n")).unwrap();
        assert_eq!(source(&new, id).options.unwrap().text(), section);
        let found = items(&new, id);
        let frame = found.iter().find(|i| i.0 == "$FrameInfo").unwrap();
        assert_eq!(frame.1, b"\x02\0\x04\0\x07\0MainContent");

        let other = section.replace("a.gif", "b.gif").replace("URL", "nothing");
        let (other, _) = write(&new, id, &other).unwrap();
        let names =
            |raw: &[u8]| -> Vec<String> { items(raw, id).into_iter().map(|i| i.0).collect() };
        assert!(names(&new).contains(&"$AUTOLAUNCH".to_owned()));
        assert!(!names(&other).contains(&"$AUTOLAUNCH".to_owned()));
        let (back, _) = write(&new, id, "type: document\nsearch builder: no\n").unwrap();
        for name in [
            "$BackgroundR5",
            "$BackgroundRepeat",
            "$FrameInfo",
            "$Header",
        ] {
            assert!(names(&new).contains(&name.to_owned()), "{name}");
            assert!(!names(&back).contains(&name.to_owned()), "{name}");
        }
    }

    #[test]
    fn a_formula_can_select_the_image() {
        let (raw, id) = form(b"", &["A", "B", "C"]);
        let write = |raw: &[u8], options: &str, formula: &str| -> Result<Vec<u8>> {
            let mut text = FORM.replacen("\n\n", &format!("\n\n---- form ----\n{options}\n"), 1);
            if !formula.is_empty() {
                text = format!(
                    "{}\n\n---- {IMAGE_FORMULA} ----\n{formula}\n",
                    text.trim_end()
                );
            }
            let db = Database::open(raw).unwrap();
            let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
            Ok(new.bytes.unwrap_or_else(|| raw.to_vec()))
        };
        let line = "background image: by a formula\n";
        let new = write(&raw, line, "@If(A = \"\"; \"a.gif\"; \"b.gif\")").unwrap();
        let of = |raw: &[u8]| {
            let source = source(raw, id);
            let code = source.codes.iter().find(|c| c.heading() == IMAGE_FORMULA);
            let image = source.options.unwrap().get(FormOptions::IMAGE).unwrap();
            (image, code.map(|c| c.source.clone()))
        };
        let formula = "@If(A = \"\"; \"a.gif\"; \"b.gif\")".to_owned();
        assert_eq!(of(&new), ("by a formula".into(), Some(formula)));
        let other = write(&new, line, "\"c.gif\"").unwrap();
        assert_eq!(of(&other).1.as_deref(), Some("\"c.gif\""));
        let named = write(&new, "background image: \"d.gif\"\n", "").unwrap();
        assert_eq!(of(&named), ("\"d.gif\"".into(), None));
        assert_eq!(of(&write(&new, "", "").unwrap()), ("none".into(), None));

        for (raw, line, formula, error) in [
            (&raw, line, "", "is missing"),
            (&raw, line, "@If(", "background image: "),
            (
                &raw,
                "",
                "\"a.gif\"",
                "needs the line 'background image: by a formula'",
            ),
            (&new, line, "", "is missing"),
            (&new, "", "\"a.gif\"", "needs the line"),
        ] {
            let found = write(raw, line, formula).unwrap_err().to_string();
            assert!(found.contains(error), "{line}{formula}: {found}");
        }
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
        assert!(change_form_options(&db, &new("type", "reply"), &Locale::us(), TIME).is_err());
        assert!(change_form_options(&db, &new("type", "response"), &Locale::us(), TIME).is_ok());
    }
}

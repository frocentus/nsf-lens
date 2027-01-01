//! Add and remove formulas and scripts that are an item of their own in a design element:
//! the window title of a form, the events of forms, views and the database script, and
//! LotusScript of the element or of a field.

use nsf_core::{
    CodeLanguage, Database, DesignCode, DesignKind, DesignSource, Locale, Result, Timedate,
    ITEM_SUMMARY,
};

use crate::codes::compiled_items;
use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{check_version, find_note, next_time, refuse, store_in, Image};
use crate::files::ITEM_SIGN;
use crate::form_lines::{compile_text, has_field_line};
use crate::links::Outcome;
use crate::lotusscript::{designer_source_of, has_procedure};
use crate::record::Record;
use crate::scripts::encode_lotusscript;

const TYPE_FORMULA: u16 = 0x0600;
const TYPE_TEXT: u16 = 0x0500;
const FIELD: &str = "field ";
const SCRIPT_OF: &str = " (LotusScript)";

/// Formulas and scripts of an element that are new or gone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemCodes {
    added: Vec<NewCode>,
    /// The names of the items.
    removed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct NewCode {
    heading: String,
    /// The name of its item.
    item: String,
    language: CodeLanguage,
    /// What the events of the script belong to.
    object: Option<&'static str>,
    text: String,
}

impl ItemCodes {
    pub(crate) fn extend(&mut self, other: Self) {
        self.added.extend(other.added);
        self.removed.extend(other.removed);
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// The items of the new codes, for an element that has none yet.
    pub(crate) fn items(
        &self,
        kind: DesignKind,
        locale: &Locale,
        created: Timedate,
    ) -> Outcome<Vec<OwnItem<'_>>> {
        let mut out = Vec::new();
        for code in &self.added {
            let items = code.items(kind, locale, created);
            out.extend(items.map_err(|detail| format!("{}: {detail}", code.heading))?);
        }
        Ok(out)
    }

    /// Also remove a code of the element.
    pub(crate) fn remove(&mut self, source: &DesignSource, code: &DesignCode) {
        self.removed.extend(item_of(source, code));
    }
}

impl NewCode {
    fn items(
        &self,
        kind: DesignKind,
        locale: &Locale,
        changed: Timedate,
    ) -> Outcome<Vec<OwnItem<'_>>> {
        let item = &self.item[..];
        if self.language == CodeLanguage::Formula {
            let data = compile_text(&self.text, locale, changed)?;
            return Ok(vec![(item, TYPE_FORMULA, flags(kind, item), data)]);
        }
        let text = designer_source_of(&self.text, self.object)?;
        let parts = encode_lotusscript(&text).into_iter();
        Ok(parts.map(|p| (item, TYPE_TEXT, ITEM_SIGN, p)).collect())
    }
}

/// Whether a code of the element is an item of its own.
pub(crate) fn is_item(source: &DesignSource, code: &DesignCode) -> bool {
    item_of(source, code).is_some()
}

/// The object whose events a script has, as `BindEvents` names it.
pub(crate) fn object_of(kind: DesignKind, place: &str) -> Option<&'static str> {
    use DesignKind::*;
    match kind {
        _ if place.starts_with("button ") || place.starts_with("action ") => Some("BUTTON"),
        _ if place.starts_with(FIELD) => Some("FIELD"),
        _ if !place.is_empty() => None,
        Form | Subform | Page => Some("NOTESUIDOCUMENT"),
        View | Folder => Some("NOTESUIVIEW"),
        DatabaseScript => Some("NOTESUIDATABASE"),
        _ => None,
    }
}

/// The name of the item with this code.
fn item_of(source: &DesignSource, code: &DesignCode) -> Option<String> {
    let is_script = code.language == CodeLanguage::LotusScript;
    if let Some(field) = code.place.strip_prefix(FIELD).filter(|_| is_script) {
        return Some(format!("$${field}"));
    }
    let is_it = |i: &&nsf_core::CodeItem| {
        (i.place, i.event, i.language) == (&code.place[..], &code.event[..], code.language)
    };
    Some(source.kind.code_items().find(is_it)?.item.to_owned())
}

/// The sections of an edited text for codes that the element does not have, and the text
/// without them.
pub(crate) fn take_item_codes(source: &DesignSource, text: &str) -> Outcome<(String, ItemCodes)> {
    take(source, text, "")
}

/// The same for an element that does not exist yet. The rest has empty lines in place of the
/// sections, so that the numbers of its lines stay right.
pub(crate) fn take_codes_of_new(kind: DesignKind, text: &str) -> Outcome<(String, ItemCodes)> {
    let nothing = DesignSource::empty(kind, String::new());
    let (rest, codes) = take(&nothing, text, "\n")?;
    check_headings(&nothing, &without_actions(&rest))?;
    check_events(&nothing, &codes)?;
    Ok((rest, codes))
}

/// The text without the headings of codes that belong to actions and their bar.
fn without_actions(text: &str) -> String {
    let lines = text.lines().filter(|l| !l.starts_with("---- action"));
    lines.collect::<Vec<_>>().join("\n")
}

/// `gap` replaces each line that is taken out.
fn take(source: &DesignSource, text: &str, gap: &str) -> Outcome<(String, ItemCodes)> {
    let mut rest = String::new();
    let mut found: Vec<NewCode> = Vec::new();
    let mut is_new = false;
    let present: Vec<String> = source.codes.iter().map(DesignCode::heading).collect();
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("---- ");
        if let Some(heading) = heading.and_then(|h| h.strip_suffix(" ----")) {
            let code = new_code(source, text, heading);
            let code = code.filter(|_| !present.iter().any(|p| p == heading));
            is_new = code.is_some();
            if let Some(code) = code {
                if found.iter().any(|f| f.heading == heading) {
                    return Err(format!("the section '{heading}' is there twice"));
                }
                found.push(code);
                rest += gap;
                continue;
            }
        }
        match found.last_mut().filter(|_| is_new) {
            Some(code) => {
                code.text += line;
                rest += gap;
            }
            None => rest += line,
        }
    }
    for code in &mut found {
        code.text.truncate(code.text.trim_end().len());
        if code.text.trim().is_empty() {
            return Err(format!("{}: the code is missing", code.heading));
        }
    }
    let codes = ItemCodes {
        added: found,
        removed: Vec::new(),
    };
    Ok((rest, codes))
}

/// The code with this heading, if the element can have it as an item.
fn new_code(source: &DesignSource, text: &str, heading: &str) -> Option<NewCode> {
    use DesignKind::{Form, SharedField, Subform};
    let new = |item: &str, language: CodeLanguage, place: &str| NewCode {
        heading: heading.to_owned(),
        item: item.to_owned(),
        language,
        object: object_of(source.kind, place).filter(|_| language == CodeLanguage::LotusScript),
        text: String::new(),
    };
    if let Some(field) = heading.strip_prefix(FIELD) {
        let field = field.strip_suffix(SCRIPT_OF)?;
        let is_possible = matches!(source.kind, Form | Subform | SharedField);
        return (is_possible && has_field_line(text, field))
            .then(|| new(&format!("$${field}"), CodeLanguage::LotusScript, FIELD));
    }
    let mut items = source.kind.code_items();
    let item = items.find(|i| i.heading() == heading)?;
    Some(new(item.item, item.language, item.place))
}

/// Whether the element can get a section with this heading.
pub(crate) fn can_be_code(source: &DesignSource, text: &str, heading: &str) -> bool {
    new_code(source, text, heading).is_some()
}

/// Whether all sections with code are known. Otherwise they would be a part of the code in
/// front of them.
pub(crate) fn check_headings(source: &DesignSource, text: &str) -> Outcome<()> {
    let present: Vec<String> = source.codes.iter().map(DesignCode::heading).collect();
    let is_in_code = |heading: &str| {
        let line = format!("---- {heading} ----");
        let mut codes = source.codes.iter().flat_map(|c| c.source.lines());
        codes.any(|l| l.trim_end() == line)
    };
    for line in text.lines() {
        let heading = line.trim_end().strip_prefix("---- ");
        let Some(heading) = heading.and_then(|h| h.strip_suffix(" ----")) else {
            continue;
        };
        let is_code = [" (formula)", SCRIPT_OF, " (JavaScript)"]
            .iter()
            .any(|end| heading.ends_with(end));
        if is_code && !present.iter().any(|p| p == heading) && !is_in_code(heading) {
            return Err(format!("there is no place for the section '{heading}'"));
        }
    }
    Ok(())
}

/// Whether the new codes fit the others: Notes runs only one for each event.
pub(crate) fn check_events(source: &DesignSource, new: &ItemCodes) -> Outcome<()> {
    let is_kept = |code: &&DesignCode| match item_of(source, code) {
        Some(item) => !new.removed.contains(&item),
        None => true,
    };
    let old = source.codes.iter().filter(is_kept);
    let of_element = |c: &&DesignCode| !c.place.starts_with(FIELD) && c.place != "globals";
    let mut formulas: Vec<(String, bool)> = Vec::new();
    let mut scripts: Vec<(&str, bool)> = Vec::new();
    for code in old
        .filter(of_element)
        .filter(|c| item_of(source, c).is_some())
    {
        match code.language {
            CodeLanguage::Formula => formulas.push((code.event.clone(), false)),
            _ => scripts.push((&code.source, false)),
        }
    }
    for code in new.added.iter().filter(|c| !c.heading.starts_with(FIELD)) {
        match code.language {
            CodeLanguage::Formula => {
                let event = code.heading.trim_end_matches(" (formula)");
                formulas.push((event.to_owned(), true));
            }
            _ if code.object.is_some() => scripts.push((&code.text, true)),
            _ => {}
        }
    }
    for (event, is_new) in &formulas {
        let name = match &event[..] {
            "load" | "unload" | "submit" => format!("on{event}"),
            event => event.replace(' ', ""),
        };
        let has = |s: &&(&str, bool)| (*is_new || s.1) && has_procedure(s.0, &name);
        if scripts.iter().any(|s| has(&s)) {
            return Err(format!(
                "{event} (formula): this event has LotusScript, too, and Notes only runs one of \
                 them"
            ));
        }
        let of_page = format!("{} (client)", js_name(event));
        let mut codes = source.codes.iter();
        if *is_new && codes.any(|c| c.place.is_empty() && c.event == of_page) {
            return Err(format!(
                "{event} (formula): this event has JavaScript for the client already, and Notes \
                 only runs one of them"
            ));
        }
    }
    Ok(())
}

/// The name that events of JavaScript have.
fn js_name(event: &str) -> &str {
    match event {
        "load" => "onLoad",
        "unload" => "onUnload",
        "submit" => "onSubmit",
        "help request" => "onHelp",
        _ => "",
    }
}

/// Add and remove formulas and scripts. Each element has its note ID. Numbers and dates in
/// formulas follow `locale`.
///
/// The signature and the compiled LotusScript of the element are removed;
/// [`compile_scripts`](crate::compile_scripts) makes the latter anew. Returns an error, and
/// never a partial result, if a code cannot be compiled or is there already. Only ODS 55
/// can be written.
pub fn change_item_codes(
    db: &Database,
    elements: &[(u32, ItemCodes)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "design element")?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    let elements = elements.iter().filter(|e| !e.1.is_empty());
    for (n, (id, codes)) in elements.enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "design element")?;
        let source = db.design_source(&note);
        let source = source.ok_or_else(|| refuse("code", "this is no design element"))?;
        let title = &source.title;
        let mut record = Record::read(db, &note, title)?;
        record.count_version(changed);
        let names = db.bucket_descriptor_block()?;
        let items = db.note_items(&note);
        // Their names can be in upper case.
        let stored = |wanted: &str| -> Vec<&str> {
            let all = items.iter().filter_map(|i| names.as_ref()?.name(i.name_id));
            let mut all: Vec<&str> = all.filter(|n| n.eq_ignore_ascii_case(wanted)).collect();
            all.dedup();
            all
        };
        let mut has_script = false;
        for item in &codes.removed {
            has_script |= source.codes.iter().any(|c| {
                c.language == CodeLanguage::LotusScript
                    && item_of(&source, c).as_deref() == Some(item)
            });
            record.take_items(&stored(item));
        }
        let mut added: Vec<OwnItem<'_>> = Vec::new();
        for code in &codes.added {
            let fail = |detail: String| refuse(title, format!("{}: {detail}", code.heading));
            let old = stored(&code.item);
            let is_gone = codes.removed.contains(&code.item);
            if code.language == CodeLanguage::Formula {
                if !old.is_empty() && !is_gone {
                    return Err(fail("there is a formula already".into()));
                }
                added.extend(code.items(source.kind, locale, changed).map_err(fail)?);
                continue;
            }
            let has_code = |c: &DesignCode| c.heading() == code.heading;
            if source.codes.iter().any(has_code) && !is_gone {
                return Err(fail("there is LotusScript already".into()));
            }
            // What is there has no text.
            record.take_items(&old);
            has_script = true;
            added.extend(code.items(source.kind, locale, changed).map_err(fail)?);
        }
        if has_script {
            let compiled = compiled_items(db, &note)?;
            record.take_items(&compiled.iter().map(|n| &n[..]).collect::<Vec<_>>());
        }
        record.take_items(&["$Signature"]);
        let sequence = record.sequence_number();
        add_own_items(&mut image, &mut record, &added, sequence)?;
        store_in(&mut image, &note, record)?;
    }
    design_changed(&mut image, changed)?;
    image.finish()
}

/// As Notes has them for these items. Its import of DXL does not mark the formulas of a
/// database script to be signed, but then it reports a wrong signature when it opens the
/// database.
fn flags(kind: DesignKind, item: &str) -> u16 {
    let is_view = matches!(kind, DesignKind::View | DesignKind::Folder);
    match item {
        "$FormFormula" | "$AppHelpFormula" if is_view => ITEM_SUMMARY | ITEM_SIGN,
        _ => ITEM_SIGN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_design, replace_element_file, NewDesign, NewKind};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn made(kind: NewKind, text: &str) -> (Vec<u8>, u32) {
        let raw = create_database("Test", TIME).unwrap();
        let new = NewDesign {
            kind,
            title: "A",
            contents: text.as_bytes(),
        };
        let db = Database::open(&raw).unwrap();
        let (raw, ids) = create_design(&db, &[new], &Locale::us(), TIME).unwrap();
        (raw, ids[0])
    }

    fn text_of(raw: &[u8], id: u32) -> String {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "design").unwrap();
        let view = db.view_design(&note).unwrap();
        db.design_source(&note).unwrap().text(view.as_ref())
    }

    /// The element after an edit, or what is wrong with it.
    fn edit(raw: &[u8], id: u32, text: &str) -> std::result::Result<Vec<u8>, String> {
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME);
        Ok(new.map_err(|e| e.to_string())?.bytes.unwrap_or_default())
    }

    const CLOSE: &str = "\n---- query close (formula) ----\n@Success\n";
    const SCRIPT: &str =
        "\n---- LotusScript ----\nSub Queryclose(Source As Notesuiview, Continue As Variant)\nEnd Sub\n";

    #[test]
    fn events_come_and_go() {
        let view = "title: A\n\n---- columns ----\nselection:\n    SELECT @All\n";
        let page = "title: A\n\n---- text ----\nHello\n";
        for (kind, text) in [(NewKind::View, view), (NewKind::Page, page)] {
            let (raw, id) = made(kind, text);
            let old = text_of(&raw, id);
            let with = edit(&raw, id, &(old.clone() + CLOSE)).unwrap();
            assert_eq!(text_of(&with, id), old.clone() + CLOSE);
            let other = text_of(&with, id).replace("@Success", "@True");
            assert!(text_of(&edit(&with, id, &other).unwrap(), id).contains("@True"));
            let without = edit(&with, id, &old).unwrap();
            assert_eq!(text_of(&without, id), old);

            // LotusScript for the same event replaces the formula.
            let script = edit(&with, id, &(old.clone() + SCRIPT)).unwrap();
            let text = text_of(&script, id);
            assert!(text.contains("On Event Queryclose From Source Call Queryclose"));
            let without = edit(&script, id, &old).unwrap();
            assert_eq!(text_of(&without, id), old);
            for (wrong, reason) in [
                (old.clone() + CLOSE + SCRIPT, "this event has LotusScript"),
                (text + CLOSE, "this event has LotusScript"),
                (old.clone() + CLOSE + CLOSE, "there twice"),
                (
                    old.clone() + "\n---- query close (formula) ----\n",
                    "the code is missing",
                ),
                (
                    old.clone() + "\n---- query send (formula) ----\n1\n",
                    "there is no place for the section 'query send (formula)'",
                ),
            ] {
                let error = edit(&raw, id, &wrong);
                let error = match error {
                    Err(error) => error,
                    // The text belongs to the element with the script.
                    Ok(_) => edit(&script, id, &wrong).unwrap_err(),
                };
                assert!(error.contains(reason), "{error}");
            }
        }
    }

    #[test]
    fn new_views_with_events() {
        const VIEW: &str = "title: A\n\n---- columns ----\nselection:\n    SELECT @All\n";
        const FORM: &str = "\n---- form (formula) ----\n\"Order\"\n";
        const GLOBALS: &str = "\n---- globals (LotusScript) ----\nDim count As Long\n";
        const ACTION: &str = "\n---- actions ----\naction 1: \"Go\"\n\n\
                              ---- action Go, click (formula) ----\n@Command([FileCloseWindow])\n";
        for kind in [NewKind::View, NewKind::Folder] {
            let view = match kind {
                NewKind::View => VIEW.to_owned(),
                _ => VIEW.replace("selection:\n    SELECT @All\n", ""),
            };
            let (raw, id) = made(kind, &(view.clone() + ACTION));
            let old = text_of(&raw, id);
            let codes = FORM.to_owned() + GLOBALS + SCRIPT;
            let later = text_of(&edit(&raw, id, &(old + &codes)).unwrap(), id);
            assert!(later.contains("On Event Queryclose From Source Call Queryclose"));
            // Their place in the text does not matter.
            for text in [
                view.clone() + ACTION + &codes,
                view.clone() + &codes + ACTION,
                (view.clone() + &codes + ACTION).replace('\n', "\r\n"),
                later.clone(),
            ] {
                let (raw, id) = made(kind, &text);
                assert_eq!(text_of(&raw, id), later);
            }
            let raw = create_database("Test", TIME).unwrap();
            let refused = |text: String, reason: &str| {
                let new = NewDesign {
                    kind,
                    title: "A",
                    contents: text.as_bytes(),
                };
                let db = Database::open(&raw).unwrap();
                let error = create_design(&db, &[new], &Locale::us(), TIME).unwrap_err();
                assert!(error.to_string().contains(reason), "{error}");
            };
            refused(view.clone() + CLOSE + SCRIPT, "this event has LotusScript");
            refused(view.clone() + CLOSE + CLOSE, "there twice");
            refused(
                view.clone() + &CLOSE.replace("@Success", "@If("),
                "query close (formula): ",
            );
            refused(
                view.clone() + &CLOSE.replace("close", "send"),
                "there is no place for the section 'query send (formula)'",
            );
            // The number of the line is that of the whole text.
            let wrong = view.clone() + CLOSE + "\n---- fields ----\n";
            let line = format!("line {}: ", wrong.lines().count());
            refused(wrong, &line);
        }
    }

    #[test]
    fn formulas_of_a_database_script_are_signed() {
        let (raw, id) = made(NewKind::DatabaseFormulas, &format!("title: A\n{CLOSE}"));
        let db = Database::open(&raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        let formula = items
            .iter()
            .find(|i| names.name(i.name_id) == Some("$DBAction3"));
        assert_ne!(formula.unwrap().type_flags & ITEM_SIGN, 0);
    }

    #[test]
    fn scripts_of_fields_go_with_them() {
        let text = "title: A\n\n---- text ----\nB [C]\nD [E]\n\n---- fields ----\n\
                    C: text, editable\nE: text, editable\n";
        let script = "\n---- field C (LotusScript) ----\nSub Entering(Source As Field)\nEnd Sub\n";
        let (raw, id) = made(NewKind::Form, &(text.to_owned() + script));
        let all = text_of(&raw, id);
        assert!(all.contains("Static Source As FIELD"));
        let at = all.find("\n---- field C (LotusScript)").unwrap();
        let without = edit(&raw, id, &all[..at]).unwrap();
        assert_eq!(text_of(&without, id), all[..at]);
        let gone = all[..at].replace("B [C]\n", "");
        let gone = gone.replace("C: text, editable\n", "");
        let gone = edit(&raw, id, &gone).unwrap();
        assert!(!text_of(&gone, id).contains("LotusScript"));
        let error = edit(&raw, id, &all.replace("field C (L", "field X (L")).unwrap_err();
        assert!(error.contains("field X"), "{error}");
    }

    #[test]
    fn scripts_get_the_new_name_of_their_field() {
        let text = "title: A\n\n---- text ----\nB [C]\nD [E]\n\n---- fields ----\n\
                    C: text, editable\nE: text, editable\n";
        let script = |field: &str| {
            format!(
                "\n---- field {field} (LotusScript) ----\nSub Entering(Source As Field)\n\
                 Print \"{field}\"\nEnd Sub\n"
            )
        };
        let (raw, id) = made(NewKind::Form, &(text.to_owned() + &script("C")));
        let all = text_of(&raw, id);
        let renamed = all.replace("[C]", "[X]").replace("\nC: ", "\nX: ");
        let new = renamed.replace("field C (", "field X (");
        // The heading can have the old or the new name.
        for edited in [&renamed, &new] {
            assert_eq!(text_of(&edit(&raw, id, edited).unwrap(), id), new);
        }
        // The text of the form has the old name in front of the field.
        let label = all.replace("B [C]", "C: [C]");
        let (raw_label, id_label) = made(NewKind::Form, &label);
        let other = label
            .replace("[C]", "[X]")
            .replace("\nC: text", "\nX: text");
        let other = other.replace("field C (", "field X (");
        let found = text_of(&edit(&raw_label, id_label, &other).unwrap(), id_label);
        assert_eq!(found, other);
        // Together with another code, and a new field with a script.
        let other = new.replace("Print \"C\"", "Print 1");
        let other = other.replace("B [X]", "B [X] [N]");
        let other = other.replace("\nX: ", "\nN: text, editable\nX: ") + &script("N");
        let found = text_of(&edit(&raw, id, &other).unwrap(), id);
        assert!(
            found.contains("field X (Lo") && found.contains("Print 1"),
            "{found}"
        );
        assert!(
            found.contains("field N (Lo") && found.contains("Print \"N\""),
            "{found}"
        );
        // Two fields change their names.
        let (raw, id) = made(
            NewKind::Form,
            &(text.to_owned() + &script("C") + &script("E")),
        );
        let all = text_of(&raw, id);
        let swapped = all.replace("B [C]\nD [E]", "B [E]\nD [C]");
        let lines = ["C: text, editable\n", "E: text, editable\n"];
        let swapped = swapped.replace(&lines.concat(), &[lines[1], lines[0]].concat());
        assert_eq!(text_of(&edit(&raw, id, &swapped).unwrap(), id), swapped);
        let both = all.replace("[C]", "[Y]").replace("\nC: ", "\nY: ");
        let both = both.replace("[E]", "[C]").replace("\nE: ", "\nC: ");
        let both = both.replace("field C (", "field Y (");
        let both = both.replace("field E (", "field C (");
        let found = text_of(&edit(&raw, id, &both).unwrap(), id);
        let sorted = |text: &str| {
            let mut sections: Vec<String> = text.split("\n----").map(str::to_owned).collect();
            sections.sort();
            sections
                .iter()
                .map(|s| s.trim_end().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(sorted(&found), sorted(&both));
    }
}

//! Change the first lines in the text of design elements: their names, their comment, who
//! may use them and what a refresh of the design does to them.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, Database, DesignHead, DesignKind, DesignSource, Error, FieldKind, NameKind,
    NoteItem, Result, Timedate, ITEM_SUMMARY,
};

use crate::codes::compiled_items;
use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{
    check_version, encode_value, find_note, next_time, refuse, store_in, FieldValue, Image,
};
use crate::files::ITEM_SIGN;
use crate::links::Outcome;
use crate::record::Record;
use crate::view_formulas::views_with_shared_column;

const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
const SIGNED: u16 = ITEM_SUMMARY | ITEM_SIGN;

/// The internal name of a form, for its LotusScript.
const SCRIPT_NAME: &str = "$$ScriptName";

/// The lines at the beginning, with their numbers, and all that follows. What is not known
/// is an error of what follows.
fn split(text: &str) -> (Vec<(usize, &str)>, &str) {
    let mut lines = Vec::new();
    let mut at = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if !line.trim().is_empty() && !DesignHead::is_line(line) {
            break;
        }
        at += line.len();
        let line = line.trim_end();
        if !line.is_empty() {
            lines.push((i + 1, line));
        }
    }
    (lines, &text[at..])
}

/// An edited text with the first lines that the element has now.
pub(crate) struct Taken {
    pub text: String,
    /// What the element should have after that, if it is different.
    pub head: Option<DesignHead>,
    /// By how many lines the edited text is longer.
    shift: isize,
}

impl Taken {
    /// Compares the first lines of an edited text with those of the element.
    pub(crate) fn read(source: &DesignSource, edited: &str) -> Result<Self> {
        let edited = edited.replace("\r\n", "\n");
        let as_it_is = Self {
            text: edited.clone(),
            head: None,
            shift: 0,
        };
        // The text for the code of a new agent does not need them.
        let (lines, rest) = split(&edited);
        if source.database.is_some() || source.kind == DesignKind::Agent && lines.is_empty() {
            return Ok(as_it_is);
        }
        let error = |detail: String| refuse(&source.title, detail);
        if source.kind != DesignKind::Agent {
            // Behind an empty line, it can be that the heading is missing.
            let head = edited.split("\n\n").next().unwrap_or_default();
            check_first_lines(head).map_err(error)?;
        }
        let kind = source.kind;
        let present = source.head().text(kind);
        let read = |lines: &[_]| DesignHead::parse(kind, "", lines).map_err(error);
        let (old, new) = (read(&split(&present).0)?, read(&lines)?);
        if old == new {
            // Nothing else can be in these lines, except for their order.
            if lines.iter().map(|l| l.1).eq(present.lines()) {
                return Ok(as_it_is);
            }
        } else {
            check(source, &old, &new).map_err(error)?;
        }
        let count = |text: &str| text.lines().count() as isize;
        let own = format!("{present}\n");
        Ok(Self {
            shift: count(&edited) - count(rest) - count(&own),
            text: own + rest,
            head: (old != new).then_some(new),
        })
    }

    /// The error with the number that its line has in the edited text.
    pub(crate) fn fix(&self, error: Error) -> Error {
        shift_line(error, self.shift)
    }
}

/// The error with another number of its line.
pub(crate) fn shift_line(error: Error, shift: isize) -> Error {
    let Error::Unsupported { what, detail } = &error else {
        return error;
    };
    let start = match detail.find("': line ") {
        Some(at) => at + "': line ".len(),
        None if detail.starts_with("line ") => "line ".len(),
        None => return error,
    };
    let length = detail[start..].bytes().take_while(u8::is_ascii_digit);
    let end = start + length.count();
    let number = detail[start..end].parse::<isize>();
    match number {
        Ok(number) if shift != 0 && detail[end..].starts_with(": ") => {
            let number = (number + shift).max(1);
            Error::Unsupported {
                what,
                detail: format!("{}{number}{}", &detail[..start], &detail[end..]),
            }
        }
        _ => error,
    }
}

/// The first lines of a new element.
pub(crate) fn new_head(kind: DesignKind, title: &str, text: &str) -> Outcome<DesignHead> {
    let head = DesignHead::parse(kind, title, &split(text).0)?;
    if !DesignHead::has_aliases(kind) && !head.aliases.is_empty() {
        return Err("this element has no aliases".into());
    }
    if !DesignHead::has_comment(kind) && !head.comment.is_empty() {
        return Err("this element has no comment".into());
    }
    if !DesignHead::has_readers(kind) && !head.readers.is_empty() {
        return Err("this element has no list of users".into());
    }
    Ok(head)
}

/// Whether a text has nothing but known lines in front of its first section.
pub(crate) fn check_first_lines(text: &str) -> Outcome<()> {
    let is_other = |line: &&str| !line.trim().is_empty() && !DesignHead::is_line(line);
    let head = text
        .lines()
        .enumerate()
        .take_while(|l| !l.1.starts_with("----"));
    match head.into_iter().find(|l| is_other(&l.1)) {
        Some((n, line)) => Err(format!("line {}: '{line}' is not understood", n + 1)),
        None => Ok(()),
    }
}

/// Whether all lines in front of the first section are known.
pub(crate) fn check_lines(head: &[&str]) -> Outcome<()> {
    match head.iter().find(|line| !DesignHead::is_line(line)) {
        Some(line) => Err(format!("the line '{line}' is not understood")),
        None => Ok(()),
    }
}

/// The lines with empty ones in place of all but the names and the comment.
pub(crate) fn only_names(text: &str) -> String {
    let (_, rest) = split(text);
    let head = &text[..text.len() - rest.len()];
    let known = ["title:", "alias:", "comment:"];
    let lines = head.split_inclusive('\n');
    let lines = lines.map(|line| match known.iter().any(|k| line.starts_with(k)) {
        true => line,
        false => "\n",
    });
    lines.collect::<String>() + rest
}

fn check_names(head: &DesignHead) -> Outcome<()> {
    for name in [&head.title].into_iter().chain(&head.aliases) {
        if name.is_empty() || name.contains('|') || name.contains(char::is_control) {
            return Err(format!("'{name}' is no name for a design element"));
        }
    }
    Ok(())
}

/// Whether the element can have these lines. Both are as in its text.
fn check(source: &DesignSource, old: &DesignHead, new: &DesignHead) -> Outcome<()> {
    let kind = source.kind;
    if new.title.is_empty() {
        return Err(format!("the line 'title: {}' is missing", old.title));
    }
    if !DesignHead::has_aliases(kind) {
        if new.title != old.title {
            return Err(match kind {
                DesignKind::SharedField => {
                    "the title of a shared field is the name of its field, which cannot be changed"
                }
                _ => "this element cannot have another title",
            }
            .into());
        }
        if new.aliases != old.aliases {
            return Err("this element has no aliases".into());
        }
    }
    if !DesignHead::has_comment(kind) && new.comment != old.comment {
        return Err("this element has no comment".into());
    }
    if !DesignHead::has_readers(kind) && !new.readers.iter().all(|r| old.readers.contains(r)) {
        return Err("this element has no list of users".into());
    }
    if (&new.title, &new.aliases) != (&old.title, &old.aliases) {
        check_names(new)?;
    }
    Ok(())
}

/// `new` as in a text, with the values of `stored` for all that is the same there.
fn merge(kind: DesignKind, stored: DesignHead, new: &DesignHead) -> Result<DesignHead> {
    let present = stored.text(kind);
    let old = DesignHead::parse(kind, "", &split(&present).0);
    let old = old.map_err(|detail| refuse(&stored.title, detail))?;
    let own = |same: bool, stored: String, new: &String| if same { stored } else { new.clone() };
    let list = |same: bool, stored: Vec<String>, new: &Vec<String>| match same {
        true => stored,
        false => new.clone(),
    };
    let aliases = match old.aliases == new.aliases {
        true => stored.aliases,
        // An alias that is the same as the title is not shown.
        false if stored.aliases.contains(&stored.title) && !new.aliases.contains(&stored.title) => {
            let hidden = [stored.title.clone()].into_iter();
            hidden.chain(new.aliases.iter().cloned()).collect()
        }
        false => new.aliases.clone(),
    };
    Ok(DesignHead {
        aliases,
        title: own(old.title == new.title, stored.title, &new.title),
        comment: own(old.comment == new.comment, stored.comment, &new.comment),
        creators: list(old.creators == new.creators, stored.creators, &new.creators),
        readers: list(old.readers == new.readers, stored.readers, &new.readers),
        is_protected: new.is_protected,
        passes_protection: new.passes_protection,
        template: own(old.template == new.template, stored.template, &new.template),
    })
}

/// Views and folders share their names, all others have names of their own.
fn group(kind: DesignKind) -> DesignKind {
    match kind {
        DesignKind::Folder => DesignKind::View,
        kind => kind,
    }
}

fn names(head: &DesignHead) -> impl Iterator<Item = &String> {
    [&head.title].into_iter().chain(&head.aliases)
}

fn last_name(head: &DesignHead) -> &String {
    head.aliases.last().unwrap_or(&head.title)
}

/// Whether Designer keeps the name and the aliases of these elements in a single text.
fn has_joined_names(kind: DesignKind) -> bool {
    use DesignKind::*;
    matches!(kind, View | Folder | SharedColumn | Agent | Frameset)
}

/// `$TITLE`, as Designer has it for elements of this kind.
pub(crate) fn title_item(kind: DesignKind, head: &DesignHead) -> Result<OwnItem<'static>> {
    let all: Vec<&str> = names(head).map(|n| &n[..]).collect();
    if has_joined_names(kind) || all.len() == 1 {
        return Ok(("$TITLE", TYPE_TEXT, SIGNED, encode_lmbcs(&all.join("|"))));
    }
    text_list("$TITLE", &all, 0)
}

fn text_list(name: &'static str, all: &[&str], flags: u16) -> Result<OwnItem<'static>> {
    let value = encode_value(name, FieldValue::TextList(all))?
        .values
        .concat();
    Ok((name, TYPE_TEXT_LIST, SIGNED | flags, value))
}

/// The items for access and the template. `None` for those that the element does not need.
fn access_items(head: &DesignHead) -> Result<[(&'static str, Option<OwnItem<'static>>); 3]> {
    let users = |name: &'static str, users: &[String], flags: u16| {
        Ok::<_, Error>(match users {
            [] => None,
            [user] => Some((name, TYPE_TEXT, SIGNED | flags, encode_lmbcs(user))),
            users => {
                let users: Vec<&str> = users.iter().map(|u| &u[..]).collect();
                Some(text_list(name, &users, flags)?)
            }
        })
    };
    // Unlike in documents, it is not marked as a list of names, too.
    let readers = NameKind::Readers.flags() & !NameKind::Names.flags();
    let template = || ("$Class", TYPE_TEXT, SIGNED, encode_lmbcs(&head.template));
    Ok([
        ("$FormUsers", users("$FormUsers", &head.creators, 0)?),
        ("$Readers", users("$Readers", &head.readers, readers)?),
        ("$Class", (!head.template.is_empty()).then(template)),
    ])
}

fn comment_item(head: &DesignHead) -> OwnItem<'static> {
    ("$Comment", TYPE_TEXT, SIGNED, encode_lmbcs(&head.comment))
}

/// Views and others have it even if it is empty.
fn needs_comment(kind: DesignKind, head: &DesignHead) -> bool {
    has_joined_names(kind) && kind != DesignKind::Agent || !head.comment.is_empty()
}

/// Give the items of a new element what its first lines say.
pub(crate) fn add_head(
    kind: DesignKind,
    head: &DesignHead,
    items: &mut Vec<OwnItem<'_>>,
) -> Result<()> {
    if kind != DesignKind::Help {
        items.retain(|i| i.0 != "$TITLE");
        items.insert(0, title_item(kind, head)?);
    }
    items.retain(|i| i.0 != "$Comment");
    if needs_comment(kind, head) {
        items.push(comment_item(head));
    }
    if let Some(flags) = items.iter_mut().find(|i| i.0 == "$Flags") {
        flags.3 = encode_lmbcs(&head.flags(kind, &nsf_core::decode_lmbcs(&flags.3)));
    }
    items.extend(access_items(head)?.into_iter().filter_map(|i| i.1));
    Ok(())
}

/// The note ID of a design element, and what its new name means for others.
pub type HeadNote = (u32, String);

/// Give design elements other names, another comment, other users and another protection.
/// Each has its note ID and the lines at the beginning of its text.
///
/// Other elements, formulas, scripts and documents still have the old name. What this means
/// is in the texts that are returned with the note IDs. LotusScript that was compiled with
/// another name is removed; [`compile_scripts`](crate::compile_scripts) makes it anew. The
/// signature is removed.
///
/// Returns an error, and never a partial result, if another element of the kind has one of
/// the names. Only ODS 55 can be written.
pub fn change_heads(
    db: &Database,
    elements: &[(u32, DesignHead)],
    changed: Timedate,
) -> Result<(Vec<u8>, Vec<HeadNote>)> {
    check_version(db, "design element")?;
    let mut found = Vec::new();
    for (id, new) in elements {
        let note = find_note(db, *id, "design")?;
        let source = db.design_source(&note);
        let source = source.ok_or_else(|| refuse("design", "is no design element"))?;
        let new = merge(source.kind, source.head(), new)?;
        found.push((note, source, new));
    }
    check_free(
        db,
        &found
            .iter()
            .map(|f| (f.0.rrv_identifier, f.1.kind, &f.1, &f.2))
            .collect::<Vec<_>>(),
    )?;

    let mut notes = Vec::new();
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (note, source, new)) in found.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let (kind, old, title) = (source.kind, source.head(), &source.title);
        let id = note.rrv_identifier;
        if kind == DesignKind::SharedColumn && last_name(&old) != last_name(new) {
            let views = views_with_shared_column(db, id)?.len();
            if views > 0 {
                let detail = format!(
                    "{views} column(s) of views use this shared column by the name '{}', which \
                     has to stay its last alias, or its title if there is none",
                    last_name(&old)
                );
                return Err(refuse(title, detail));
            }
        }
        notes.extend(consequences(kind, &old, new).into_iter().map(|n| (id, n)));
        let names = db.bucket_descriptor_block()?;
        let items = db.note_items(note);
        // The name and the type of an item that the element has.
        let present = |wanted: &str| {
            let names = names.as_ref()?;
            let mut all = items.iter().filter_map(|i: &NoteItem<'_>| {
                let name = names.name(i.name_id)?;
                let kind = i.effective_kind(names.field_kind(i.name_id));
                name.eq_ignore_ascii_case(wanted).then_some((name, kind, i))
            });
            all.next()
        };
        let mut record = Record::read(db, note, title)?;
        record.count_version(changed);
        let mut added: Vec<OwnItem<'static>> = Vec::new();
        let mut put = |record: &mut Record, name: &'static str, item: Option<OwnItem<'static>>| {
            let old = present(name);
            let Some(item) = item else {
                if let Some((name, ..)) = old {
                    record.take_items(&[name]);
                }
                return Ok(());
            };
            let word = match old.as_ref().map(|o| o.1) {
                Some(FieldKind::Text) => TYPE_TEXT,
                Some(FieldKind::TextList) => TYPE_TEXT_LIST,
                _ => 0,
            };
            match old {
                Some((name, ..)) if word == item.1 => record.replace_data(name, |_| Some(item.3)),
                old => {
                    if let Some((name, ..)) = old {
                        record.take_items(&[name]);
                    }
                    added.push(item);
                    Ok(())
                }
            }
        };
        let has_new_names = !self::names(&old).eq(self::names(new));
        if has_new_names {
            put(&mut record, "$TITLE", Some(title_item(kind, new)?))?;
            if let Some((_, _, item)) = present(SCRIPT_NAME) {
                let is_old = |name: &String| item.as_text().trim() == name;
                let name = match () {
                    () if is_old(last_name(&old)) => Some(last_name(new)),
                    () if is_old(&old.title) => Some(&new.title),
                    // Such as `Untitled`, the name that it had at first.
                    () => None,
                };
                let item = name.map(|n| (SCRIPT_NAME, TYPE_TEXT, ITEM_SIGN, encode_lmbcs(n)));
                if item.is_some() {
                    put(&mut record, SCRIPT_NAME, item)?;
                }
            }
        }
        if old.comment != new.comment {
            let item = needs_comment(kind, new).then(|| comment_item(new));
            put(&mut record, "$Comment", item)?;
        }
        for (before, after) in access_items(&old)?.into_iter().zip(access_items(new)?) {
            if before != after {
                put(&mut record, after.0, after.1)?;
            }
        }
        let flags = new.flags(kind, &source.flags);
        if flags != source.flags {
            let item = ("$Flags", TYPE_TEXT, SIGNED, encode_lmbcs(&flags));
            put(&mut record, "$Flags", Some(item))?;
        }
        // Agents and libraries are compiled without their names.
        let module = |head: &DesignHead| match kind {
            DesignKind::View | DesignKind::Folder => self::names(head).cloned().collect(),
            _ => vec![last_name(head).clone()],
        };
        if kind != DesignKind::Agent && module(&old) != module(new) {
            let compiled = compiled_items(db, note)?;
            record.take_items(&compiled.iter().map(|n| &n[..]).collect::<Vec<_>>());
        }
        record.take_items(&["$Signature"]);
        let sequence = record.sequence_number();
        add_own_items(&mut image, &mut record, &added, sequence)?;
        store_in(&mut image, note, record)?;
    }
    design_changed(&mut image, changed)?;
    Ok((image.finish()?, notes))
}

/// Whether no other element of the kind has one of the new names.
fn check_free(
    db: &Database,
    elements: &[(u32, DesignKind, &DesignSource, &DesignHead)],
) -> Result<()> {
    let key = |kind: DesignKind, name: &String| (group(kind), name.to_lowercase());
    let mut taken = HashSet::new();
    let is_renamed =
        |e: &&(u32, DesignKind, &DesignSource, &DesignHead)| !names(&e.2.head()).eq(names(e.3));
    let renamed: Vec<_> = elements.iter().filter(is_renamed).collect();
    if renamed.is_empty() {
        return Ok(());
    }
    for note in &db.enumerate_notes()?.notes {
        let id = note.rrv_identifier;
        let is_gone = note.in_trash || note.header.is_likely_deletion_stub();
        if is_gone || renamed.iter().any(|e| e.0 == id) {
            continue;
        }
        if let Some(source) = db.design_source(note) {
            taken.extend(names(&source.head()).map(|name| key(source.kind, name)));
        }
    }
    for (_, kind, source, new) in renamed {
        let old = source.head();
        let own: HashSet<_> = names(new).map(|name| key(*kind, name)).collect();
        for name in names(new).filter(|n| !names(&old).any(|o| o == *n)) {
            if taken.contains(&key(*kind, name)) {
                let detail = format!("'{name}' is the name of another element already");
                return Err(refuse(&source.title, detail));
            }
        }
        taken.extend(own);
    }
    Ok(())
}

/// What still has the old names.
fn consequences(kind: DesignKind, old: &DesignHead, new: &DesignHead) -> Vec<String> {
    let mut out = Vec::new();
    let is_gone = |name: &&String| !names(new).any(|n| n.eq_ignore_ascii_case(name));
    let (before, after) = (last_name(old), last_name(new));
    if kind == DesignKind::Form && before != after {
        out.push(match is_gone(&before) {
            true => format!(
                "documents that were created with this form have the name '{before}' for it: \
                 without such an alias, they are no longer opened with it"
            ),
            false => format!(
                "new documents get the name '{after}' for their form, those that are there \
                 keep '{before}'"
            ),
        });
    }
    let mut gone: Vec<String> = names(old)
        .filter(is_gone)
        .map(|n| format!("'{n}'"))
        .collect();
    gone.dedup();
    if !gone.is_empty() {
        out.push(format!(
            "formulas, scripts and other elements that use {} were not changed",
            gone.join(" or ")
        ));
    }
    if old.title != new.title
        && old.aliases.contains(&old.title)
        && new.aliases.contains(&old.title)
    {
        out.push(format!("'{}' is still an alias", old.title));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        check_element_file, create_database, create_design, replace_element_file, NewDesign,
        NewKind, ReplacedFile,
    };
    use nsf_core::Locale;

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const COLUMNS: &str =
        "---- columns ----\nselection:\n    SELECT @All\ncolumn 1: A \"A\" (width 9)\n";

    fn create(raw: &[u8], elements: &[(NewKind, &str, &str)]) -> Result<(Vec<u8>, Vec<u32>)> {
        let new: Vec<_> = elements
            .iter()
            .map(|(kind, title, text)| NewDesign {
                kind: *kind,
                title,
                contents: text.as_bytes(),
            })
            .collect();
        create_design(&Database::open(raw).unwrap(), &new, &Locale::us(), TIME)
    }

    fn source(raw: &[u8], id: u32) -> (DesignSource, String) {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let view = db.view_design(&note).unwrap();
        let source = db.design_source(&note).unwrap();
        let text = source.text(view.as_ref());
        (source, text)
    }

    fn write(raw: &[u8], id: u32, number: usize, text: &str) -> Result<ReplacedFile> {
        let db = Database::open(raw).unwrap();
        replace_element_file(&db, id, number, text.as_bytes(), &Locale::us(), TIME)
    }

    /// The text of the element, with these lines in front of its first section.
    fn with_head(raw: &[u8], id: u32, head: &str) -> String {
        let text = source(raw, id).1;
        let at = text.find("---- ").unwrap_or(text.len());
        match text.len() - at {
            0 => head.to_owned(),
            _ => format!("{head}\n{}", &text[at..]),
        }
    }

    #[test]
    fn views_get_other_names_and_users() {
        let raw = create_database("Test", TIME).unwrap();
        let other = format!("title: Other|x\n{COLUMNS}");
        assert!(create(&raw, &[(NewKind::View, "All", &other)]).is_err());
        let first = format!("title: All\nalias: a\nwho may use it: [Admin]\n\n{COLUMNS}");
        let elements = [
            (NewKind::View, "All", &first[..]),
            (NewKind::Folder, "Marked", COLUMNS),
        ];
        let (raw, ids) = create(&raw, &elements).unwrap();
        let text = source(&raw, ids[0]).1;
        assert!(text.starts_with("title: All\nalias: a\nwho may use it: [Admin]\n\n----"));
        assert!(write(&raw, ids[0], 0, &text).unwrap().bytes.is_none());

        let head = "title: Orders\nalias: a\nalias: b\ncomment: New\n\
                    who may use it: Anna Test/Acme\nwho may use it: Sales\n\
                    protected from refresh: yes\npasses protection on: yes\n\
                    inherits from template: Shop\n";
        let new = write(&raw, ids[0], 0, &with_head(&raw, ids[0], head)).unwrap();
        assert_eq!(
            new.notes,
            ["formulas, scripts and other elements that use 'All' were not changed"]
        );
        let new = new.bytes.unwrap();
        let (view, text) = source(&new, ids[0]);
        assert_eq!(text, with_head(&raw, ids[0], head));
        assert_eq!(view.readers, ["CN=Anna Test/O=Acme", "Sales"]);
        assert!(view.flags.ends_with("PrY"), "{}", view.flags);

        // The old title can become an alias.
        let kept = with_head(&raw, ids[1], "title: Red\nalias: Marked\n");
        let kept = write(&raw, ids[1], 0, &kept).unwrap();
        assert!(kept.notes.is_empty(), "{:?}", kept.notes);
        assert_eq!(source(&kept.bytes.unwrap(), ids[1]).0.aliases, ["Marked"]);

        // All of it can go again.
        let short = write(&new, ids[0], 0, &with_head(&raw, ids[0], "title: Orders\n"));
        let text = source(&short.unwrap().bytes.unwrap(), ids[0]).1;
        assert!(text.starts_with("title: Orders\n\n----"), "{text}");

        for (head, message) in [
            (
                "title: marked\n",
                "'marked' is the name of another element already",
            ),
            ("title: A|B\n", "is no name"),
            ("alias: a\n", "the line 'title: All' is missing"),
            (
                "title: All\nwho may read documents: A\n",
                "line 2: this element has no line",
            ),
            ("title: All\n\ncolor: red\n", "line 3: only the options"),
        ] {
            let text = with_head(&raw, ids[0], head);
            let error = write(&raw, ids[0], 0, &text).unwrap_err().to_string();
            assert!(error.contains(message), "{head}: {error}");
        }
    }

    #[test]
    fn mistakes_below_other_lines_keep_their_places() {
        let raw = create_database("Test", TIME).unwrap();
        let (raw, ids) = create(&raw, &[(NewKind::Outline, "Menu", "title: Menu")]).unwrap();
        let text = "title: Menu\nalias: a\nalias: b\n\n---- entries ----\nA\n    color: x\n";
        let db = Database::open(&raw).unwrap();
        let found = check_element_file(&db, ids[0], 0, text, &Locale::us(), TIME).unwrap();
        assert_eq!(found.len(), 1);
        let alone = text.replace("alias: a\nalias: b\n", "");
        let before = check_element_file(&db, ids[0], 0, &alone, &Locale::us(), TIME).unwrap();
        assert_eq!(found[0].line, before[0].line + 2);
    }

    #[test]
    fn other_kinds_keep_their_way_of_storing_names() {
        let raw = create_database("Test", TIME).unwrap();
        let field = "comment: For all\nprotected from refresh: yes\n\n\
                     ---- fields ----\nX: text, editable\n";
        let elements = [
            (NewKind::Outline, "Menu", "title: Menu"),
            (
                NewKind::Frameset,
                "Main",
                "---- frames ----\ncolumns *\n    frame\n",
            ),
            (NewKind::SharedField, "X", field),
            (NewKind::FormulaAgent, "Run", "SELECT @All"),
        ];
        let (raw, ids) = create(&raw, &elements).unwrap();
        let kind_of = |raw: &[u8], id: u32| {
            let db = Database::open(raw).unwrap();
            let note = find_note(&db, id, "").unwrap();
            let names = db.bucket_descriptor_block().unwrap().unwrap();
            let items = db.note_items(&note);
            let item = items
                .iter()
                .find(|i| names.name(i.name_id) == Some("$TITLE"));
            let item = item.unwrap();
            item.effective_kind(names.field_kind(item.name_id))
        };
        for (id, number, kind) in [
            (ids[0], 0, FieldKind::TextList),
            (ids[1], 0, FieldKind::Text),
            (ids[3], 1, FieldKind::Text),
        ] {
            let head = "title: New\nalias: n\ncomment: C\n";
            let text = with_head(&raw, id, head);
            let new = write(&raw, id, number, &text).unwrap().bytes.unwrap();
            assert_eq!(source(&new, id).1, text);
            assert_eq!(kind_of(&new, id), kind);
            // Without the alias, it is a text again.
            let text = with_head(&raw, id, "title: New\n");
            let new = write(&new, id, number, &text).unwrap().bytes.unwrap();
            assert_eq!(kind_of(&new, id), FieldKind::Text);
        }
        let text = source(&raw, ids[2]).1;
        assert!(text.starts_with("title: X\ncomment: For all\nprotected from refresh: yes\n"));
        for head in [
            "title: Y\n",
            "title: X\nalias: Y\n",
            "title: X\nwho may use it: A\n",
        ] {
            assert!(write(&raw, ids[2], 0, &with_head(&raw, ids[2], head)).is_err());
        }
        let new = write(&raw, ids[2], 0, &with_head(&raw, ids[2], "title: X\n"));
        assert_eq!(source(&new.unwrap().bytes.unwrap(), ids[2]).0.comment, "");
    }

    #[test]
    fn shared_columns_keep_the_name_that_views_know() {
        let raw = create_database("Test", TIME).unwrap();
        let shared = "title: Sum\nalias: s\n\n---- columns ----\ncolumn 1: S \"S\" (width 9)\n";
        let view = "---- columns ----\nselection:\n    SELECT @All\n\
                    column 1: S \"S\" (width 9, shared column s)\n";
        let elements = [
            (NewKind::SharedColumn, "Sum", shared),
            (NewKind::View, "All", view),
        ];
        let (raw, ids) = create(&raw, &elements).unwrap();
        let set = |head: &str| write(&raw, ids[0], 0, &with_head(&raw, ids[0], head));
        assert!(set("title: Total\nalias: s\n").is_ok());
        let error = set("title: Sum\nalias: t\n").unwrap_err().to_string();
        assert!(error.contains("by the name 's'"), "{error}");
    }

    #[test]
    fn hidden_aliases_stay_when_the_title_changes() {
        let names = |title: &str, aliases: &[&str]| DesignHead {
            title: title.into(),
            aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
            ..DesignHead::default()
        };
        let form = DesignKind::Form;
        let old = names("Order", &["Order"]);
        let new = merge(form, old.clone(), &names("Orders", &[])).unwrap();
        assert_eq!(new, names("Orders", &["Order"]));
        let notes = consequences(form, &old, &new);
        assert_eq!(notes, ["'Order' is still an alias"]);
        let new = merge(form, old.clone(), &names("Order", &["x"])).unwrap();
        assert_eq!(new, names("Order", &["Order", "x"]));
        assert_eq!(merge(form, old.clone(), &names("Order", &[])).unwrap(), old);
        let new = names("Bill", &[]);
        let notes = consequences(form, &names("Order", &["o"]), &new);
        assert!(notes[0].contains("have the name 'o' for it"), "{notes:?}");
        assert!(
            notes[1].contains("that use 'Order' or 'o' were"),
            "{notes:?}"
        );
    }
}

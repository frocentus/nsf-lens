//! `nsf-lens compare`: what differs between two databases.

use std::collections::{BTreeMap, HashMap};

use nsf_core::{Database, DesignSource, FieldKind, NoteItem, ResolvedNote};
use serde_json::{json, Value};

use crate::attachments::printable;
use crate::design::{directory, element_files};
use crate::{access, export};

/// Fields for names, readers and authors.
const SPECIAL_TEXTS: u16 = 0x0020 | 0x0040 | 0x0400;
/// Items of design elements that change without a change of the design.
const NOT_DESIGN: [&str; 12] = [
    "$LeftToDo",
    "$UpdatedBy",
    "$Revisions",
    "$Signature",
    "$Signer",
    "$Collection",
    "$ViewContainer",
    "$FolderObject",
    "$FolderIDTable",
    "$DesignerVersion",
    "$DesignerBuild",
    "$AssistRunInfo",
];

#[derive(Debug, Default)]
pub struct Comparison {
    pub documents: Section,
    pub design: Section,
    /// Lines of the access control lists, as `acl` prints them.
    acl: Option<[Vec<String>; 2]>,
    title: Option<[String; 2]>,
}

#[derive(Debug, Default)]
pub struct Section {
    removed: Vec<Entry>,
    added: Vec<Entry>,
    changed: Vec<Changed>,
    same: usize,
}

#[derive(Debug)]
struct Entry {
    note_id: u32,
    unid: String,
    /// The form of a document, or the directory of a design element.
    kind: String,
    title: String,
    /// Of a design element, if it has one.
    language: String,
}

#[derive(Debug)]
struct Changed {
    old: Entry,
    new: Entry,
    fields: Vec<Change>,
}

#[derive(Debug)]
struct Change {
    /// A field, or the file of a design element.
    name: String,
    /// `None` where the field is missing.
    old: Option<Shown>,
    new: Option<Shown>,
    /// Lines of a text file that are only in the old or only in the new one.
    lines: Vec<(Side, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Old,
    New,
}

/// A value for people and for programs.
type Shown = (String, Value);

/// What has to be the same in both databases, by the name of the field in lower
/// case.
type Fields = BTreeMap<String, Field>;

#[derive(Default)]
struct Field {
    name: String,
    /// One for each item with this name.
    values: Vec<(Contents, Shown)>,
}

/// Type and special type of the item, and its data. A file has no type.
type Contents = (Option<u16>, u16, Vec<u8>);

impl Comparison {
    pub fn is_same(&self) -> bool {
        let same = |s: &Section| s.removed.len() + s.added.len() + s.changed.len() == 0;
        same(&self.documents) && same(&self.design) && self.acl.is_none() && self.title.is_none()
    }
}

/// `ignored` are names of fields.
pub fn compare(old: &Database, new: &Database, ignored: &[String]) -> Result<Comparison, String> {
    let both = [old, new];
    let mut notes = Vec::new();
    for db in both {
        let mut all = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
        all.retain(|n| !n.header.is_likely_deletion_stub() && !n.in_trash);
        notes.push(all);
    }
    let is_ignored = |name: &str| ignored.iter().any(|i| i.eq_ignore_ascii_case(name));
    let mut out = Comparison {
        documents: documents(both, [&notes[0], &notes[1]], &is_ignored)?,
        design: design(both, [&notes[0], &notes[1]], &is_ignored)?,
        ..Comparison::default()
    };
    let titles = both.map(|db| db.title());
    out.title = (titles[0] != titles[1]).then_some(titles);
    let mut lists = Vec::new();
    for db in both {
        let list = db.access_control_list().map_err(|e| e.to_string())?;
        lists.push(list.as_ref().map(access::lines).unwrap_or_default());
    }
    if let [old, new] = &mut lists[..] {
        if old != new {
            out.acl = Some([std::mem::take(old), std::mem::take(new)]);
        }
    }
    Ok(out)
}

fn documents(
    [old, new]: [&Database; 2],
    [old_notes, new_notes]: [&[ResolvedNote]; 2],
    is_ignored: &dyn Fn(&str) -> bool,
) -> Result<Section, String> {
    let is_document = |n: &&ResolvedNote| n.header.note_class.is_document();
    let mut others: HashMap<String, &ResolvedNote> = new_notes
        .iter()
        .filter(is_document)
        .map(|n| (n.header.unid_hex(), n))
        .collect();
    let mut out = Section::default();
    for note in old_notes.iter().filter(is_document) {
        let before = fields(old, note)?;
        let Some(other) = others.remove(&note.header.unid_hex()) else {
            out.removed.push(document_entry(note, &before));
            continue;
        };
        let after = fields(new, other)?;
        let fields = changes(&before, &after, is_ignored);
        if fields.is_empty() {
            out.same += 1;
            continue;
        }
        out.changed.push(Changed {
            old: document_entry(note, &before),
            new: document_entry(other, &after),
            fields,
        });
    }
    for note in others.into_values() {
        out.added.push(document_entry(note, &fields(new, note)?));
    }
    out.sort();
    Ok(out)
}

fn document_entry(note: &ResolvedNote, fields: &Fields) -> Entry {
    let text = |name: &str| {
        let values = &fields.get(name)?.values;
        let text = values.first()?.1 .0.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    Entry {
        note_id: note.rrv_identifier,
        unid: note.header.unid_hex(),
        kind: text("form").unwrap_or_default(),
        title: ["subject", "title", "name"]
            .iter()
            .find_map(|n| text(n))
            .unwrap_or_default(),
        language: String::new(),
    }
}

/// The fields of a note by their names in lower case. Files are compared by
/// their contents, as their places in the database differ.
fn fields(db: &Database, note: &ResolvedNote) -> Result<Fields, String> {
    let bdb = db.bucket_descriptor_block().map_err(|e| e.to_string())?;
    let bdb = bdb.ok_or("the database has no table of names")?;
    let mut out = Fields::new();
    let mut add = |name: String, value| {
        let field = out.entry(name.to_lowercase()).or_default();
        field.values.push(value);
        field.name = name;
    };
    for item in db.note_fields_walk(note).items {
        let Some(name) = bdb.name(item.name_id) else {
            continue;
        };
        if name.eq_ignore_ascii_case("$FILE") {
            continue;
        }
        // The table of names has the type for items that do not have it. It says
        // nothing about others, and is not the same in all databases.
        let word = item.type_word().or(bdb.type_word(item.name_id));
        let field = word.and_then(FieldKind::from_type_word);
        let field = field.unwrap_or(FieldKind::Unknown);
        let contents = (word, item.type_flags & SPECIAL_TEXTS, item.data().to_vec());
        let shown = shown(&item, field);
        add(name.to_owned(), (contents, shown));
    }
    for file in db.file_objects(note) {
        let data = db.read_file_object(&file);
        // Without its contents, a file counts as the same if its size is.
        let data = data.unwrap_or_else(|_| file.size.to_le_bytes().to_vec());
        let shown = format!("{} bytes", file.size);
        let name = format!("file {}", file.name);
        add(name, ((None, 0, data), (shown.clone(), json!(shown))));
    }
    Ok(out)
}

fn shown(item: &NoteItem<'_>, kind: FieldKind) -> Shown {
    match export::export_value(item, kind) {
        Value::Null => {
            let size = format!("{} bytes", item.data().len());
            (size, Value::Null)
        }
        value => (item.render(kind), value),
    }
}

fn changes(old: &Fields, new: &Fields, is_ignored: &dyn Fn(&str) -> bool) -> Vec<Change> {
    let mut names: Vec<&String> = old.keys().chain(new.keys()).collect();
    names.sort();
    names.dedup();
    names.retain(|n| !is_ignored(n));
    let contents = |fields: &Fields, name: &str| -> Option<Vec<Contents>> {
        Some(
            fields
                .get(name)?
                .values
                .iter()
                .map(|(c, _)| c.clone())
                .collect(),
        )
    };
    names.retain(|n| contents(old, n) != contents(new, n));
    let shown = |fields: &Fields, name: &str| {
        let values = &fields.get(name)?.values;
        match &values[..] {
            [(_, shown)] => Some(shown.clone()),
            values => Some((format!("{} parts", values.len()), Value::Null)),
        }
    };
    let change = |name: &String| Change {
        name: (new.get(name).or(old.get(name))).map_or(String::new(), |f| f.name.clone()),
        old: shown(old, name),
        new: shown(new, name),
        lines: Vec::new(),
    };
    names.into_iter().map(change).collect()
}

/// An element with its files, by path.
struct Element<'a> {
    note: &'a ResolvedNote,
    source: DesignSource,
    files: BTreeMap<String, Vec<u8>>,
}

impl Element<'_> {
    fn key(&self) -> (&'static str, String) {
        (
            directory(self.source.kind),
            self.source.title.to_lowercase(),
        )
    }

    fn entry(&self) -> Entry {
        Entry {
            note_id: self.note.rrv_identifier,
            unid: self.note.header.unid_hex(),
            kind: directory(self.source.kind).into(),
            title: self.source.title.clone(),
            language: self.source.language.clone(),
        }
    }
}

fn design(
    dbs: [&Database; 2],
    notes: [&[ResolvedNote]; 2],
    is_ignored: &dyn Fn(&str) -> bool,
) -> Result<Section, String> {
    let elements = |i: usize| -> Vec<Element<'_>> {
        let sources = notes[i].iter();
        let sources = sources.filter_map(|note| Some((note, dbs[i].design_source(note)?)));
        let elements = sources.map(|(note, source)| {
            // What cannot be read is missing in the files, and its items show
            // whether it is the same.
            let mut files = BTreeMap::new();
            for (path, data) in element_files(dbs[i], note, &source, &mut Vec::new()) {
                files.insert(path.join("/"), data);
            }
            for (path, data) in &source.classes {
                files.insert(path.clone(), data.clone());
            }
            Element {
                note,
                source,
                files,
            }
        });
        elements.collect()
    };
    let (present, mut others) = (elements(0), elements(1));
    let count = |all: &[Element<'_>]| {
        let mut count: HashMap<_, usize> = HashMap::new();
        all.iter()
            .for_each(|e| *count.entry(e.key()).or_default() += 1);
        count
    };
    let counts = [count(&present), count(&others)];
    let mut out = Section::default();
    for old in present {
        // Several elements can have the same name.
        let key = old.key();
        let unid = old.note.header.unid_hex();
        let same_name = |e: &Element<'_>| e.key() == key;
        let at = others
            .iter()
            .position(|e| same_name(e) && e.note.header.unid_hex() == unid)
            .or_else(|| {
                let language = old.source.language.to_lowercase();
                let same_language = |e: &&Element<'_>| e.source.language.to_lowercase() == language;
                // With a single one, only its language has changed.
                let is_single = counts.iter().all(|c| c.get(&key) == Some(&1));
                let mut all = others.iter();
                all.position(|e| same_name(e) && (is_single || same_language(&e)))
            });
        let Some(at) = at else {
            out.removed.push(old.entry());
            continue;
        };
        let new = others.swap_remove(at);
        let mut names: Vec<&String> = old.files.keys().chain(new.files.keys()).collect();
        names.sort();
        names.dedup();
        names.retain(|name| old.files.get(*name) != new.files.get(*name));
        let size = |file: Option<&Vec<u8>>| {
            let size = format!("{} bytes", file?.len());
            Some((size.clone(), json!(size)))
        };
        let mut fields: Vec<Change> = names
            .into_iter()
            .map(|name| Change {
                name: name.clone(),
                old: size(old.files.get(name)),
                new: size(new.files.get(name)),
                lines: match (old.files.get(name), new.files.get(name)) {
                    (Some(old), Some(new)) => changed_lines(old, new),
                    _ => Vec::new(),
                },
            })
            .collect();
        if fields.is_empty() {
            let is_ignored = |name: &str| {
                is_ignored(name) || NOT_DESIGN.iter().any(|n| n.eq_ignore_ascii_case(name))
            };
            let items = [(0, &old), (1, &new)].map(|(i, e)| self::fields(dbs[i], e.note));
            let [before, after] = items;
            fields = changes(&before?, &after?, &is_ignored);
        }
        match fields.is_empty() {
            true => out.same += 1,
            false => out.changed.push(Changed {
                old: old.entry(),
                new: new.entry(),
                fields,
            }),
        }
    }
    out.added = others.iter().map(Element::entry).collect();
    out.sort();
    Ok(out)
}

/// More comparisons of lines than this take too long.
const MAX_COMPARISONS: usize = 25_000_000;

/// The lines that differ, in their order. Nothing for files that are no texts.
fn changed_lines(old: &[u8], new: &[u8]) -> Vec<(Side, String)> {
    let (Ok(old), Ok(new)) = (std::str::from_utf8(old), std::str::from_utf8(new)) else {
        return Vec::new();
    };
    if old.contains('\0') || new.contains('\0') {
        return Vec::new();
    }
    let mut old: Vec<&str> = old.lines().collect();
    let mut new: Vec<&str> = new.lines().collect();
    while !old.is_empty() && old.last() == new.last() {
        old.pop();
        new.pop();
    }
    let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[same..], &new[same..]);
    let mut out = Vec::new();
    let mut add = |side, line: &str| out.push((side, line.to_owned()));
    if old.len().saturating_mul(new.len()) > MAX_COMPARISONS {
        old.iter().for_each(|line| add(Side::Old, line));
        new.iter().for_each(|line| add(Side::New, line));
        return out;
    }
    // Length of the longest common part from line i and j on.
    let width = new.len() + 1;
    let mut common = vec![0u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = match old[i] == new[j] {
                true => common[(i + 1) * width + j + 1] + 1,
                false => common[(i + 1) * width + j].max(common[i * width + j + 1]),
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            (i, j) = (i + 1, j + 1);
        } else if j == new.len()
            || i < old.len() && common[(i + 1) * width + j] >= common[i * width + j + 1]
        {
            add(Side::Old, old[i]);
            i += 1;
        } else {
            add(Side::New, new[j]);
            j += 1;
        }
    }
    out
}

const MAX_CHARS: usize = 60;

fn short(text: &str) -> String {
    let text = printable(&text.replace('\n', " "));
    match text.char_indices().nth(MAX_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

impl Entry {
    fn line(&self) -> String {
        let id = format!("0x{:X}", self.note_id);
        let parts = [id, short(&self.kind), short(&self.title)];
        let line = parts.join("  ").trim_end().to_owned();
        match &self.language[..] {
            "" => line,
            language => format!("{line} ({})", short(language)),
        }
    }

    fn json(&self) -> Value {
        json!({
            "note_id": format!("{:X}", self.note_id),
            "unid": self.unid,
            "kind": self.kind,
            "title": self.title,
            "language": self.language,
        })
    }
}

impl Section {
    fn sort(&mut self) {
        let key = |e: &Entry| {
            let [kind, title, language] =
                [&e.kind, &e.title, &e.language].map(|t| t.to_lowercase());
            (kind, title, language, e.note_id)
        };
        self.removed.sort_by_cached_key(key);
        self.added.sort_by_cached_key(key);
        self.changed.sort_by_cached_key(|c| key(&c.old));
    }

    fn text(&self, title: &str) -> String {
        let mut out = format!(
            "{title}: {} removed, {} added, {} changed, {} the same\n",
            self.removed.len(),
            self.added.len(),
            self.changed.len(),
            self.same
        );
        for entry in &self.removed {
            out += &format!("- {}\n", entry.line());
        }
        for entry in &self.added {
            out += &format!("+ {}\n", entry.line());
        }
        for changed in &self.changed {
            out += &format!("~ {}\n", changed.new.line());
            for change in &changed.fields {
                let value = |v: &Option<Shown>| match v {
                    Some((text, _)) => short(text),
                    None => "(missing)".into(),
                };
                let (old, new) = (value(&change.old), value(&change.new));
                let values = match old == new {
                    true => "changed".to_owned(),
                    false => format!("{old} -> {new}"),
                };
                out += &format!("    {}: {values}\n", short(&change.name));
                for (side, line) in &change.lines {
                    let sign = if *side == Side::Old { '-' } else { '+' };
                    out += &format!("    {sign} {}\n", printable(&line.replace('\t', "    ")));
                }
            }
        }
        out
    }

    fn json(&self) -> Value {
        let list = |entries: &[Entry]| entries.iter().map(Entry::json).collect::<Vec<_>>();
        let value = |v: &Option<Shown>| v.as_ref().map(|v| v.1.clone());
        let changed = self.changed.iter().map(|changed| {
            let fields = changed.fields.iter().map(|change| {
                let lines = |side| {
                    let lines = change.lines.iter().filter(|(s, _)| *s == side);
                    lines.map(|(_, line)| line).collect::<Vec<_>>()
                };
                json!({
                    "name": change.name,
                    "was_missing": change.old.is_none(),
                    "is_missing": change.new.is_none(),
                    "old": value(&change.old),
                    "new": value(&change.new),
                    "removed_lines": lines(Side::Old),
                    "added_lines": lines(Side::New),
                })
            });
            json!({
                "old": changed.old.json(),
                "new": changed.new.json(),
                "changes": fields.collect::<Vec<_>>(),
            })
        });
        json!({
            "removed": list(&self.removed),
            "added": list(&self.added),
            "changed": changed.collect::<Vec<_>>(),
            "same": self.same,
        })
    }
}

impl Comparison {
    pub fn text(&self) -> String {
        let mut out = String::new();
        if let Some([old, new]) = &self.title {
            out += &format!("title: {} -> {}\n", short(old), short(new));
        }
        out += &self.documents.text("documents");
        out += &self.design.text("design");
        match &self.acl {
            None => out += "access control list: the same\n",
            Some([old, new]) => {
                out += "access control list: changed\n";
                for line in old.iter().filter(|l| !new.contains(l)) {
                    out += &format!("- {}\n", printable(line));
                }
                for line in new.iter().filter(|l| !old.contains(l)) {
                    out += &format!("+ {}\n", printable(line));
                }
            }
        }
        out
    }

    pub fn json(&self) -> Value {
        let pair =
            |pair: Option<[Value; 2]>| pair.map(|[old, new]| json!({"old": old, "new": new}));
        json!({
            "same": self.is_same(),
            "title": pair(self.title.as_ref().map(|[old, new]| [json!(old), json!(new)])),
            "documents": self.documents.json(),
            "design": self.design.json(),
            "access_control_list": pair(self.acl.as_ref().map(|[old, new]| [json!(old), json!(new)])),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_differ_are_found() {
        let lines = |old: &str, new: &str| -> String {
            let lines = changed_lines(old.as_bytes(), new.as_bytes());
            let sign = |side| if side == Side::Old { '-' } else { '+' };
            let lines = lines.iter().map(|(side, l)| format!("{}{l} ", sign(*side)));
            lines.collect()
        };
        assert_eq!(lines("a\nb\nc", "a\nb\nc"), "");
        assert_eq!(lines("a\nb\nc\nd", "a\nx\nc\ny\nd"), "-b +x +y ");
        assert_eq!(lines("a\nb\nb", "b\nb\nc"), "-a +c ");
        assert_eq!(lines("", "a\nb"), "+a +b ");
        assert_eq!(lines("a\nb", ""), "-a -b ");
        assert_eq!(lines("a\0", "b"), "");
    }

    #[test]
    fn variants_in_several_languages_are_compared_with_their_own() {
        use nsf_core::{Locale, Timedate};
        use nsf_writer::{create_database, create_design, NewDesign, NewKind};
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let database = |forms: &[(&str, &str)]| {
            let texts = forms.iter().map(|(language, text)| {
                let line = match *language {
                    "" => String::new(),
                    language => format!("language: {language}\n"),
                };
                format!("title: Order\n{line}\n---- text ----\n{text}\n")
            });
            let texts: Vec<_> = texts.collect();
            let new: Vec<_> = (texts.iter())
                .map(|text| NewDesign {
                    kind: NewKind::Form,
                    title: "Order",
                    contents: text.as_bytes(),
                })
                .collect();
            let db = Database::open(&create_database("Test", now).unwrap()).unwrap();
            Database::open(&create_design(&db, &new, &Locale::us(), now).unwrap().0).unwrap()
        };
        let compare = |old: &[(&str, &str)], new: &[(&str, &str)]| {
            let (old, new) = (database(old), database(new));
            let notes = [&old, &new].map(|db| db.enumerate_notes().unwrap().notes);
            let notes = [&notes[0][..], &notes[1][..]];
            let section = design([&old, &new], notes, &|_| false).unwrap();
            let lines = |all: &[Entry]| -> Vec<String> {
                let line = |e: &Entry| e.line().split_once("  ").unwrap().1.to_owned();
                all.iter().map(line).collect()
            };
            let changed: Vec<_> = section
                .changed
                .iter()
                .map(|c| c.old.language.clone())
                .collect();
            (lines(&section.removed), lines(&section.added), changed)
        };
        let none = Vec::<String>::new;
        let (removed, added, changed) =
            compare(&[("de", "A"), ("en", "B")], &[("fr", "A"), ("EN", "C")]);
        assert_eq!(removed, ["forms  Order (de)"]);
        assert_eq!(added, ["forms  Order (fr)"]);
        assert_eq!(changed, ["en"]);
        // With only one on each side, its language was changed.
        let (removed, added, changed) = compare(&[("de", "A")], &[("", "A")]);
        assert_eq!(
            (removed, added, changed),
            (none(), none(), vec!["de".to_owned()])
        );
    }
}

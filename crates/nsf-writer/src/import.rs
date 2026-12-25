//! Create and change many documents at once.

use std::collections::{HashMap, HashSet};

use nsf_core::{
    profile_key, Database, FieldKind, NameKind, PlainValue, ResolvedNote, Result, Timedate, Value,
};

use crate::author::{check_user, enter, enter_first, limits};
use crate::create::{store_new, Parents, Place};
use crate::edit::{check_version, encode_value, next_time, refuse, store_in, Encoded};
use crate::edit::{FieldValue, Image};
use crate::index::IdIndex;
use crate::names::{fold, Numbers};
use crate::record::{Record, REFERENCE_FIELD};
use crate::reencode_nibble_layer;
use crate::update::{encode, of};

/// The new value of a field.
#[derive(Debug, Clone, PartialEq)]
pub enum InputValue {
    /// [`Value::Unavailable`] removes the field.
    Value(Value),
    /// A text that does not count towards the size of the document.
    LongText(String),
    /// Rich text without formats.
    RichText(String),
    /// The names of users and groups. The field gets this kind.
    Names(NameKind, Vec<String>),
}

/// A document to be created or changed.
#[derive(Debug, Clone, Default)]
pub struct DocumentInput {
    /// The universal ID of the document, 32 hexadecimal digits. New documents
    /// need none.
    pub universal_id: Option<String>,
    /// Any name, so that others in the list can be responses to a new document.
    pub name: Option<String>,
    /// The universal ID or the name of the document this is a response to. A
    /// document that exists already stays where it is.
    pub parent: Option<String>,
    /// The name and the user of a profile document; the user is empty if it is for
    /// all. It is found by them and not by its universal ID, and it is created if
    /// there is none.
    pub profile: Option<(String, String)>,
    /// All others stay as they are. Names with `$` are reserved for Notes.
    pub fields: Vec<(String, InputValue)>,
    /// Names of fields whose values are missing here; only for the caller.
    pub omitted: Vec<String>,
}

/// A document of [`import_documents`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedDocument {
    pub note_id: u32,
    /// 32 hexadecimal digits, as Notes shows them.
    pub universal_id: String,
    pub state: ImportState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportState {
    Created,
    Changed,
    /// The document had these values already.
    Same,
}

/// The result of [`import_documents`].
#[derive(Debug, Clone)]
pub struct Imported {
    /// The new database.
    pub bytes: Vec<u8>,
    /// In the order of the input.
    pub documents: Vec<ImportedDocument>,
}

/// Create documents, and change those that exist, in one go.
///
/// A document with a universal ID is changed. If the database has no document
/// with it, that is an error, or with `create_missing` a new one gets this ID:
/// this moves documents from one database to another and keeps links to them.
/// Documents without an ID are always new.
///
/// Fields that are not given stay as they are, and documents that have all the
/// values already do not count as changed. Rich text is only replaced if it has
/// nothing but text. With `user`, the documents record who changed them as with
/// [`crate::record_author`].
///
/// Returns an error, and never a partial result, if one of the documents cannot
/// be stored. Only ODS 55 can be written.
pub fn import_documents(
    db: &Database,
    documents: &[DocumentInput],
    user: Option<&str>,
    create_missing: bool,
    changed: Timedate,
) -> Result<Imported> {
    check_version(db, "document")?;
    if let Some(user) = user {
        check_user(user)?;
    }
    let notes = db.enumerate_notes()?.notes;
    let ids: HashMap<String, &ResolvedNote> =
        notes.iter().map(|n| (n.header.unid_hex(), n)).collect();
    let mut plans = plan(db, documents, &ids, create_missing).map_err(|(n, e)| at(n, e))?;

    let mut done: Vec<Option<ImportedDocument>> = vec![None; documents.len()];
    let mut bytes = change(db, &mut plans, user, changed, &mut done)?;
    // Each round has the responses to the documents of the one before.
    loop {
        let known = |parent: &Parent| match parent {
            Parent::None => Some(None),
            Parent::Note(id) => Some(Some(*id)),
            Parent::New(n) => done[*n].as_ref().map(|d| Some(d.note_id)),
        };
        let round: Vec<(usize, Option<u32>)> = (0..plans.len())
            .filter(|&n| plans[n].note.is_none() && done[n].is_none())
            .filter_map(|n| Some((n, known(&plans[n].parent)?)))
            .collect();
        if round.is_empty() {
            break;
        }
        let new = match &bytes {
            Some(bytes) => create(&Database::open(bytes)?, &mut plans, &round, user, changed)?,
            None => create(db, &mut plans, &round, user, changed)?,
        };
        bytes = Some(new.0);
        for ((n, _), document) in round.iter().zip(new.1) {
            done[*n] = Some(document);
        }
    }
    if let Some(n) = done.iter().position(Option::is_none) {
        let error = refuse("@response_to", "the documents are responses to each other");
        return Err(at(n, error));
    }
    Ok(Imported {
        bytes: match bytes {
            Some(bytes) => bytes,
            None => reencode_nibble_layer(db, None)?,
        },
        documents: done.into_iter().flatten().collect(),
    })
}

enum Parent {
    None,
    Note(u32),
    /// Another document of the input.
    New(usize),
}

struct Plan<'a> {
    /// The document to be changed.
    note: Option<ResolvedNote>,
    universal_id: Option<[u8; 16]>,
    parent: Parent,
    is_profile: bool,
    /// `None` removes a field.
    fields: Vec<(&'a str, Option<Encoded>)>,
}

type Failed = (usize, nsf_core::Error);

fn plan<'a>(
    db: &Database,
    documents: &'a [DocumentInput],
    ids: &HashMap<String, &ResolvedNote>,
    create_missing: bool,
) -> std::result::Result<Vec<Plan<'a>>, Failed> {
    let mut names: HashMap<String, usize> = HashMap::new();
    for (n, document) in documents.iter().enumerate() {
        for name in [&document.name, &document.universal_id]
            .into_iter()
            .flatten()
        {
            if names
                .insert(name.to_uppercase(), n)
                .is_some_and(|old| old != n)
            {
                return Err((n, refuse("@id", format!("'{name}' is given twice"))));
            }
        }
    }
    let profiles: HashMap<String, ResolvedNote> =
        match documents.iter().any(|d| d.profile.is_some()) {
            true => (db.profile_documents().map_err(|e| (0, e))?.into_iter())
                .map(|p| (profile_key(&p.name, &p.user), p.note))
                .collect(),
            false => HashMap::new(),
        };
    let mut keys = HashSet::new();
    for (n, document) in documents.iter().enumerate() {
        let Some((name, user)) = &document.profile else {
            continue;
        };
        let problem = if name.is_empty() {
            "needs a name".into()
        } else if document.parent.is_some() {
            format!("'{name}' cannot be a response")
        } else if !keys.insert(profile_key(name, user)) {
            format!("'{name}' is given twice")
        } else {
            continue;
        };
        return Err((n, refuse("@profile", problem)));
    }
    let one = |document: &'a DocumentInput| -> Result<Plan<'a>> {
        let mut seen = HashSet::new();
        for (field, _) in &document.fields {
            if field.starts_with('$') {
                return Err(refuse(field, "is reserved for Notes"));
            }
            if !seen.insert(fold(field)) {
                return Err(refuse(field, "is given twice"));
            }
        }
        let unid = document.universal_id.as_ref();
        let universal_id = unid
            .map(|text| {
                parse_unid(text).ok_or_else(|| refuse("@unid", format!("'{text}' is wrong")))
            })
            .transpose()?;
        let note = unid.and_then(|id| ids.get(&id.to_uppercase()).copied());
        let key = (document.profile.as_ref()).map(|(name, user)| profile_key(name, user));
        let is_new_id = note.is_none();
        let note = match &key {
            Some(key) => profiles.get(key),
            None => note,
        };
        if let Some(note) = note {
            return existing(db, document, note);
        }
        if let Some(id) = unid.filter(|_| !create_missing && key.is_none()) {
            return Err(refuse("@unid", format!("there is no document {id}")));
        }
        let parent = match document.parent.as_ref().map(|p| (p, p.to_uppercase())) {
            None => Parent::None,
            Some((_, id)) if ids.contains_key(&id) => Parent::Note(ids[&id].rrv_identifier),
            Some((name, id)) => match names.get(&id) {
                Some(n) => Parent::New(*n),
                None => {
                    return Err(refuse(
                        "@response_to",
                        format!("there is no document {name}"),
                    ))
                }
            },
        };
        let fields = document.fields.iter().filter_map(|(field, value)| {
            let value = encode_input(field, value).transpose()?;
            Some(value.map(|v| (field.as_str(), Some(v))))
        });
        let mut all = Vec::new();
        if let Some(key) = &key {
            // The fields that Notes gives to a profile document.
            for (field, text) in [
                ("$Name", &key[..]),
                ("$NoPurge", " "),
                ("$ConflictAction", "2"),
            ] {
                let value = encode_value(field, FieldValue::Text(text))?;
                all.push((field, Some(value)));
            }
        }
        for field in fields {
            all.push(field?);
        }
        Ok(Plan {
            note: None,
            universal_id: universal_id.filter(|_| create_missing && is_new_id),
            parent,
            is_profile: key.is_some(),
            fields: all,
        })
    };
    let plans = documents.iter().enumerate();
    plans.map(|(n, d)| one(d).map_err(|e| (n, e))).collect()
}

/// What changes in a document that exists.
fn existing<'a>(
    db: &Database,
    document: &'a DocumentInput,
    note: &ResolvedNote,
) -> Result<Plan<'a>> {
    let is_live = !note.in_trash && !note.header.is_likely_deletion_stub();
    if !is_live || !note.header.note_class.is_document() {
        return Err(refuse("@unid", "this is a deleted document or no document"));
    }
    if let Some(parent) = &document.parent {
        let old = db.parent_unid(note);
        if old.map_or(true, |old| !old.eq_ignore_ascii_case(parent)) {
            let detail = "a document that exists cannot become a response to another one";
            return Err(refuse("@response_to", detail));
        }
    }
    let present: HashMap<String, PlainValue> = (db.plain_fields(note).into_iter())
        .map(|(name, value)| (fold(&name), value))
        .collect();
    let mut fields = Vec::new();
    for (field, value) in &document.fields {
        let old = present.get(&fold(field));
        let is_same = match (old, value) {
            (Some(PlainValue::Value(old)), InputValue::Value(new)) => old == new,
            (Some(PlainValue::LongText(old)), InputValue::LongText(new)) => old == new,
            (Some(PlainValue::LongText(old)), InputValue::Value(new)) => {
                *new == Value::text(old.as_str())
            }
            (Some(PlainValue::Value(old)), InputValue::LongText(new)) => {
                *old == Value::text(new.as_str())
            }
            (Some(PlainValue::RichText { text, .. }), InputValue::RichText(new)) => text == new,
            (Some(PlainValue::Names(kind, old)), InputValue::Names(new_kind, new)) => {
                kind == new_kind && same_names(old, new)
            }
            // The field stays what it is.
            (Some(PlainValue::Names(_, old)), InputValue::Value(Value::Text(new))) => {
                same_names(old, new)
            }
            (None, InputValue::Value(Value::Unavailable)) => true,
            _ => false,
        };
        if is_same {
            continue;
        }
        let removes = *value == InputValue::Value(Value::Unavailable);
        match old {
            Some(PlainValue::RichText { is_complete, .. }) if !is_complete && !removes => {
                let detail =
                    "has more than text, such as pictures, tables or links, which would be lost";
                return Err(refuse(field, detail));
            }
            Some(PlainValue::Value(_) | PlainValue::LongText(_) | PlainValue::Names(..))
                if matches!(value, InputValue::RichText(_)) =>
            {
                return Err(refuse(field, "is no rich text"));
            }
            _ => {}
        }
        fields.push((field.as_str(), encode_input(field, value)?));
    }
    Ok(Plan {
        note: Some(*note),
        universal_id: None,
        parent: Parent::None,
        is_profile: false,
        fields,
    })
}

fn encode_input(field: &str, value: &InputValue) -> Result<Option<Encoded>> {
    match value {
        InputValue::Value(value) => encode(field, value),
        InputValue::LongText(text) => encode_value(field, FieldValue::LongText(text)).map(Some),
        InputValue::Names(kind, names) => {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            encode_value(field, FieldValue::Names(*kind, &names)).map(Some)
        }
        InputValue::RichText(text) => {
            let parts = [text.as_str().into()];
            encode_value(field, FieldValue::RichText(&parts)).map(Some)
        }
    }
}

/// An empty list is an empty text.
fn same_names(old: &[String], new: &[String]) -> bool {
    let empty = |list: &[String]| list.iter().all(String::is_empty) && list.len() < 2;
    old == new || empty(old) && empty(new)
}

/// Changes the documents that exist. `None` if there is nothing to change.
fn change(
    db: &Database,
    plans: &mut [Plan<'_>],
    user: Option<&str>,
    changed: Timedate,
    done: &mut [Option<ImportedDocument>],
) -> Result<Option<Vec<u8>>> {
    let mut wanted = Vec::new();
    for (n, plan) in plans.iter_mut().enumerate() {
        let Some(note) = &plan.note else { continue };
        let is_same = plan.fields.is_empty();
        done[n] = Some(ImportedDocument {
            note_id: note.rrv_identifier,
            universal_id: note.header.unid_hex(),
            state: match is_same {
                true => ImportState::Same,
                false => ImportState::Changed,
            },
        });
        if !is_same {
            wanted.push((*note, std::mem::take(&mut plan.fields)));
        }
    }
    if wanted.is_empty() {
        return Ok(None);
    }
    store_changes(db, wanted, user, changed).map(Some)
}

/// Fields with their new values; `None` removes one.
pub(crate) type Changes<'a> = Vec<(&'a str, Option<Encoded>)>;

/// Change the fields of several documents, each with a time of its own.
pub(crate) fn store_changes(
    db: &Database,
    documents: Vec<(ResolvedNote, Changes<'_>)>,
    user: Option<&str>,
    changed: Timedate,
) -> Result<Vec<u8>> {
    let mut image = Image::new(db, Some(next_time(db, changed)?))?;
    let fields = documents.iter().flat_map(|d| &d.1);
    let kinds = fields.filter_map(|(field, value)| Some((*field, value.as_ref()?.kind)));
    let numbers = Numbers::new(&mut image, kinds)?;
    let limits = limits(db)?;
    for (n, (note, fields)) in documents.into_iter().enumerate() {
        if n > 0 {
            image.tick();
        }
        let store = || {
            let mut record = Record::read(db, &note, "document")?;
            record.check_not_in_trash("document")?;
            record.touch(image.modified);
            for (field, value) in fields {
                let value = value.map(|v| (numbers.get(field, v.kind), v));
                record.assign(field, value)?;
            }
            if let Some(user) = user {
                let time = Some(note.header.sequence_time);
                enter(db, &note, &mut image, &mut record, user, limits, time)?;
            }
            store_in(&mut image, &note, record)
        };
        store().map_err(|e| of(note.rrv_identifier, e))?;
    }
    image.finish()
}

fn create(
    db: &Database,
    plans: &mut [Plan<'_>],
    round: &[(usize, Option<u32>)],
    user: Option<&str>,
    created: Timedate,
) -> Result<(Vec<u8>, Vec<ImportedDocument>)> {
    let mut image = Image::new(db, Some(next_time(db, created)?))?;
    let mut index = IdIndex::locate(&image)?;
    let mut parents = Parents::new(db)?;
    let fields = round.iter().flat_map(|&(n, _)| &plans[n].fields);
    let kinds = fields.filter_map(|(field, value)| Some((*field, value.as_ref()?.kind)));
    let kinds: Vec<_> = kinds.collect();
    let numbers = Numbers::all(&mut image, kinds.into_iter())?;
    let reference = match round.iter().any(|r| r.1.is_some()) {
        true => image.all_name_numbers(&[(REFERENCE_FIELD, FieldKind::NoteRefList)])?[0],
        false => (0, false),
    };
    let mut documents = Vec::new();
    for (i, &(n, parent)) in round.iter().enumerate() {
        if i > 0 {
            image.tick();
        }
        let plan = &mut plans[n];
        let fields = std::mem::take(&mut plan.fields);
        let place = Place {
            universal_id: plan.universal_id,
            parent,
            is_profile: plan.is_profile,
            reference,
        };
        let new = store_new(
            &mut image,
            &mut index,
            &mut parents,
            place,
            |record, image| {
                for (field, value) in fields {
                    let Some(value) = value else { continue };
                    let (name, same_type) = numbers.get(field, value.kind);
                    record.add_value(field, name, same_type, value)?;
                }
                match user {
                    Some(user) => enter_first(image, record, user),
                    None => Ok(()),
                }
            },
        );
        let (note_id, universal_id) = new.map_err(|e| at(n, e))?;
        documents.push(ImportedDocument {
            note_id,
            universal_id,
            state: ImportState::Created,
        });
    }
    parents.finish(&mut image)?;
    Ok((image.finish()?, documents))
}

/// The error with the number of the document it is about.
fn at(n: usize, error: nsf_core::Error) -> nsf_core::Error {
    match error {
        nsf_core::Error::Unsupported { what, detail } => nsf_core::Error::Unsupported {
            what,
            detail: format!("document {}: {detail}", n + 1),
        },
        other => other,
    }
}

/// A universal ID as it is stored, from the form that Notes shows.
fn parse_unid(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        // Both halves are stored with the last byte first.
        let at = 2 * (i / 8 * 8 + 7 - i % 8);
        *byte = u8::from_str_radix(&text[at..at + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, documents_from_json};
    use nsf_core::NameKind;

    const JANE: &str = "CN=Jane Doe/O=Acme";
    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn import(image: &[u8], json: &str, create_missing: bool) -> Result<Imported> {
        let db = Database::open(image).unwrap();
        let documents = documents_from_json(json).unwrap();
        import_documents(&db, &documents, Some(JANE), create_missing, TIME)
    }

    fn seed() -> Imported {
        let json = r#"[
            {"@response_to": "b", "Form": "C"},
            {"@id": "a", "Form": "A", "Who": {"readers": ["x", "y"]}, "N": [1, 2.5]},
            {"@id": "b", "@response_to": "a", "Form": "B", "Body": {"rich_text": "a\nb"}},
            {"@response_to": "A", "Form": "D", "Long": {"long_text": "c"}}
        ]"#;
        import(&create_database("Test", TIME).unwrap(), json, false).unwrap()
    }

    fn fields(image: &[u8], id: u32) -> HashMap<String, PlainValue> {
        let db = Database::open(image).unwrap();
        let note = crate::edit::find_note(&db, id, "").unwrap();
        db.plain_fields(&note).into_iter().collect()
    }

    #[test]
    fn profile_documents_are_found_by_name_and_user() {
        let seed = import(
            &create_database("Test", TIME).unwrap(),
            r#"[{"@profile": "Settings", "Color": "red"},
                {"@profile": ["Settings", "CN=Jane Doe/O=Acme"], "Color": "blue"}]"#,
            false,
        )
        .unwrap();
        let ids: Vec<u32> = seed.documents.iter().map(|d| d.note_id).collect();
        let new = import(
            &seed.bytes,
            r#"[{"@profile": "SETTINGS", "Color": "green"},
                {"@profile": ["settings", "cn=jane doe/o=acme"], "Color": "blue"},
                {"@profile": "Other", "N": 1}]"#,
            false,
        )
        .unwrap();
        let states: Vec<_> = new.documents.iter().map(|d| d.state).collect();
        use ImportState::{Changed, Created, Same};
        assert_eq!(states, [Changed, Same, Created]);
        assert_eq!(
            [new.documents[0].note_id, new.documents[1].note_id],
            ids[..]
        );

        let db = Database::open(&new.bytes).unwrap();
        let profiles = db.profile_documents().unwrap();
        let names: Vec<_> = (profiles.iter())
            .map(|p| (p.name.as_str(), p.user.as_str()))
            .collect();
        let jane = JANE.to_lowercase();
        assert_eq!(
            names,
            [("other", ""), ("settings", ""), ("settings", &jane[..])]
        );
        let color = &fields(&new.bytes, ids[0])["Color"];
        assert_eq!(*color, PlainValue::Value(Value::text("green")));

        for wrong in [
            r#"[{"@profile": "A"}, {"@profile": "a"}]"#,
            r#"[{"@profile": ""}]"#,
            r#"[{"@id": "x"}, {"@profile": "A", "@response_to": "x"}]"#,
        ] {
            assert!(import(&seed.bytes, wrong, false).is_err(), "{wrong}");
        }
    }

    #[test]
    fn new_documents_can_be_responses_to_each_other() {
        let new = seed();
        let db = Database::open(&new.bytes).unwrap();
        let parent = |n: usize| {
            let note = crate::edit::find_note(&db, new.documents[n].note_id, "").unwrap();
            db.parent_unid(&note)
        };
        let id = |n: usize| Some(new.documents[n].universal_id.clone());
        assert_eq!((parent(0), parent(1)), (id(2), None));
        assert_eq!((parent(2), parent(3)), (id(1), id(1)));
        let a = fields(&new.bytes, new.documents[1].note_id);
        let readers = PlainValue::Names(NameKind::Readers, vec!["x".into(), "y".into()]);
        assert_eq!(a["Who"], readers);
        assert_eq!(a["N"], PlainValue::Value(Value::Number(vec![1.0, 2.5])));
        let b = fields(&new.bytes, new.documents[2].note_id);
        let text = PlainValue::RichText {
            text: "a\nb".into(),
            is_complete: true,
        };
        assert_eq!(b["Body"], text);
        let d = fields(&new.bytes, new.documents[3].note_id);
        assert_eq!(d["Long"], PlainValue::LongText("c".into()));
    }

    #[test]
    fn only_other_values_change_a_document() {
        let old = seed();
        let [_, a, _, _] = &old.documents[..] else {
            panic!()
        };
        let id = &a.universal_id;
        let same = format!(r#"{{"@unid": "{id}", "Form": "A", "who": ["x", "y"], "N": [1, 2.5]}}"#);
        let new = import(&old.bytes, &same, false).unwrap();
        assert_eq!(new.documents[0].state, ImportState::Same);
        assert_eq!(new.bytes, old.bytes);

        let other = format!(r#"{{"@unid": "{id}", "Who": "z", "N": null, "New": 3}}"#);
        let new = import(&old.bytes, &other, false).unwrap();
        assert_eq!(new.documents[0].state, ImportState::Changed);
        let a = fields(&new.bytes, a.note_id);
        // It still says who may read the document.
        assert_eq!(
            a["Who"],
            PlainValue::Names(NameKind::Readers, vec!["z".into()])
        );
        assert_eq!(a["New"], PlainValue::Value(Value::number(3.0)));
        assert!(!a.contains_key("N") && a.contains_key("Form"));
    }

    #[test]
    fn documents_keep_their_universal_id_in_another_database() {
        let id = "0123456789ABCDEFC1258ED8005D0679";
        let json = format!(r#"[{{"@unid": "{id}", "Form": "A"}}, {{"@response_to": "{id}"}}]"#);
        let empty = create_database("Test", TIME).unwrap();
        assert!(import(&empty, &json, false).is_err());
        let new = import(&empty, &json, true).unwrap();
        assert_eq!(new.documents[0].universal_id, id);
        let db = Database::open(&new.bytes).unwrap();
        let note = crate::edit::find_note(&db, new.documents[1].note_id, "").unwrap();
        assert_eq!(db.parent_unid(&note).as_deref(), Some(id));
    }

    #[test]
    fn mistakes_are_refused() {
        let old = seed();
        let (a, b) = (
            &old.documents[1].universal_id,
            &old.documents[2].universal_id,
        );
        for json in [
            r#"{"@unid": "1", "A": 1}"#.to_owned(),
            r#"{"@response_to": "nobody"}"#.to_owned(),
            r#"[{"@id": "a", "@response_to": "b"}, {"@id": "b", "@response_to": "a"}]"#.to_owned(),
            r#"[{"@id": "a"}, {"@id": "A"}]"#.to_owned(),
            r#"{"A": 1, "a": 2}"#.to_owned(),
            r#"{"$A": 1}"#.to_owned(),
            format!(r#"{{"@unid": "{b}", "@response_to": "{b}"}}"#),
            format!(r#"{{"@unid": "{a}", "Form": {{"rich_text": "a"}}}}"#),
        ] {
            assert!(import(&old.bytes, &json, false).is_err(), "{json}");
        }
    }
}

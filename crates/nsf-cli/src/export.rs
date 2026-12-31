use std::collections::HashMap;
use std::path::Path;

use nsf_core::{
    Database, FieldKind, Formula, NameKind, NoteItem, PlainValue, ProfileDocument, ResolvedNote,
    Rfc822Value, Settings, TimeEntry, Timedate,
};
use serde_json::{json, Map, Value};

fn time_value(t: Timedate) -> Value {
    json!({
        "iso": t.iso8601().filter(|iso| !iso.is_empty()),
        "raw_hex": t.hex_id(),
    })
}

pub fn time_entry(entry: &TimeEntry) -> Value {
    match *entry {
        TimeEntry::One(t) => time_value(t),
        TimeEntry::Range(start, end) => {
            json!({"start": time_value(start), "end": time_value(end)})
        }
    }
}

pub fn export_value(item: &NoteItem<'_>, declared_kind: FieldKind) -> Value {
    match item.effective_kind(declared_kind) {
        FieldKind::Rfc822Text => match item.as_rfc822() {
            Some(Rfc822Value::Text(text)) => json!(text),
            Some(Rfc822Value::List(entries)) => json!(entries),
            Some(Rfc822Value::Time(t)) => time_value(t),
            None => Value::Null,
        },
        FieldKind::Text | FieldKind::Html => json!(item.render(declared_kind)),
        FieldKind::TextList => item
            .as_text_list()
            .map(|entries| json!(entries))
            .unwrap_or(Value::Null),
        FieldKind::Number => item.as_number().map(|n| json!(n)).unwrap_or(Value::Null),
        FieldKind::Time => item.as_timestamp().map(time_value).unwrap_or(Value::Null),
        FieldKind::TimeRange => item
            .as_time_list()
            .map(|entries| entries.iter().map(time_entry).collect())
            .unwrap_or(Value::Null),
        FieldKind::Formula => json!(item.as_formula()),
        // Binary types, rich text, object references and number ranges
        // are kept as a marker in the field list but not losslessly exported yet.
        _ => Value::Null,
    }
}

/// The documents with plain values, as `import_documents` of the writer reads
/// them, or only those for which a formula is true, or only profile documents.
pub fn build_plain(
    db: &Database,
    select: Option<&Formula>,
    only_profiles: bool,
    settings: &Settings,
) -> Result<Vec<Value>, String> {
    let profiles = db.profile_documents().map_err(|e| e.to_string())?;
    let places: HashMap<u32, usize> = (profiles.iter().enumerate())
        .map(|(i, p)| (p.note.rrv_identifier, i))
        .collect();
    let profile_of = |note: &ResolvedNote| Some(&profiles[*places.get(&note.rrv_identifier)?]);
    let notes = match select {
        _ if only_profiles => profiles.iter().map(|p| p.note).collect(),
        Some(formula) => db.search(formula, settings).map_err(|e| e.to_string())?,
        None => {
            let mut notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
            notes.retain(|n| {
                let is_live = !n.in_trash && !n.header.is_likely_deletion_stub();
                let is_complete = !n.is_profile() || profile_of(n).is_some();
                n.header.note_class.is_document() && is_live && is_complete
            });
            notes
        }
    };
    let documents = notes.iter().map(|n| plain_document(db, n, profile_of(n)));
    Ok(documents.collect())
}

/// One document with plain values.
pub fn plain_document(
    db: &Database,
    note: &ResolvedNote,
    profile: Option<&ProfileDocument>,
) -> Value {
    let mut out = Map::new();
    out.insert("@unid".into(), json!(note.header.unid_hex()));
    if let Some(profile) = profile {
        let name = match profile.user.is_empty() {
            true => json!(profile.name),
            false => json!([profile.name, profile.user]),
        };
        out.insert("@profile".into(), name);
    }
    if let Some(parent) = db.parent_unid(note) {
        out.insert("@response_to".into(), json!(parent));
    }
    let mut omitted: Vec<String> = Vec::new();
    for (name, value) in db.plain_fields(note) {
        // Names with `@` are for what is not a field, such as `@unid`. A field with
        // such a name must not decide which document an import changes.
        match plain_value(value).filter(|_| !name.starts_with('@')) {
            Some(value) => {
                out.insert(name, value);
            }
            None => omitted.push(name),
        }
    }
    let files = db.file_objects(note);
    if !omitted.is_empty() {
        out.insert("@omitted".into(), json!(omitted));
    }
    if !files.is_empty() {
        let files: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        out.insert("@files".into(), json!(files));
    }
    Value::Object(out)
}

fn plain_value(value: PlainValue) -> Option<Value> {
    let time = |entry: &TimeEntry| {
        let text = |t: Timedate| t.iso8601().unwrap_or_default();
        json!({"time": match *entry {
            TimeEntry::One(t) => text(t),
            TimeEntry::Range(start, end) => format!("{}/{}", text(start), text(end)),
        }})
    };
    let number = |n: &f64| match *n {
        // Without a decimal point, as people write it.
        n if n.fract() == 0.0 && n.abs() < 1e15 => json!(n as i64),
        n => json!(n),
    };
    fn one_or_all<T>(list: &[T], value: impl Fn(&T) -> Value) -> Value {
        match list {
            [one] => value(one),
            list => list.iter().map(value).collect(),
        }
    }
    Some(match value {
        PlainValue::Value(nsf_core::Value::Text(list)) if list.is_empty() => json!(""),
        PlainValue::Value(nsf_core::Value::Text(list)) => one_or_all(&list, |t| json!(t)),
        PlainValue::Value(nsf_core::Value::Number(list)) => one_or_all(&list, number),
        PlainValue::Value(nsf_core::Value::Time(list)) => one_or_all(&list, time),
        PlainValue::Names(kind, list) => {
            let key = match kind {
                NameKind::Names => "names",
                NameKind::Readers => "readers",
                NameKind::Authors => "authors",
            };
            let list = match list.is_empty() {
                true => json!(""),
                false => one_or_all(&list, |t| json!(t)),
            };
            json!({ key: list })
        }
        PlainValue::LongText(text) => json!({ "long_text": text }),
        PlainValue::RichText { text, is_complete } => match is_complete {
            true => json!({ "rich_text": text }),
            false => json!({ "rich_text": text, "incomplete": true }),
        },
        PlainValue::Value(_) | PlainValue::Other => return None,
    })
}

/// Build the versioned export document used by the reimport through the Notes API and the
/// field-level Notes COM comparison.
pub fn build_export(db: &Database, source: &Path, all_notes: bool) -> Result<Value, String> {
    let bdb = db
        .bucket_descriptor_block()
        .map_err(|e| format!("BDB: {e}"))?
        .ok_or_else(|| "database has no readable BDB".to_string())?;
    let en = db.enumerate_notes().map_err(|e| e.to_string())?;

    let mut documents = Vec::new();
    for note in &en.notes {
        let live_document = note.header.note_class.is_document()
            && !note.header.is_likely_deletion_stub()
            && !note.in_trash;
        if !all_notes && !live_document {
            continue;
        }
        let walk = db.note_items_walk(note);
        let mut fields = Vec::new();
        let mut form: Option<String> = None;
        let buffer_start = db.bytes().as_ptr() as usize;
        for item in &walk.items {
            let name = bdb.name(item.name_id).map(str::to_string);
            let kind = bdb.field_kind(item.name_id);
            if form.is_none()
                && name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case("Form"))
            {
                form = Some(item.render(kind));
            }
            fields.push(json!({
                "name_id": item.name_id,
                "name": name,
                "kind": kind,
                "effective_kind": item.effective_kind(kind),
                "flags": item.type_flags,
                "raw_length": item.value.len(),
                "value_offset": (item.value.as_ptr() as usize)
                    .checked_sub(buffer_start),
                "damaged": item.is_damaged(),
                "value": export_value(item, kind),
            }));
        }
        documents.push(json!({
            "note_id": note.rrv_identifier,
            "note_id_hex": format!("{:08X}", note.rrv_identifier),
            "unid": note.header.unid_hex(),
            "note_class": note.header.note_class,
            "form": form,
            "fields": fields,
            "rich_text": db.rich_text(note),
            "mime": crate::attachments::mime_json(db, note),
            "attached_files": db
                .file_objects(note)
                .iter()
                .map(crate::attachments::describe)
                .collect::<Vec<_>>(),
            "item_walk_stop": walk.stop,
            "unreached": walk.unreached,
            "header_count_adjusted": walk.header_count_adjusted,
            "claimed_items": walk.claimed,
            "external_bytes_used": walk.external_bytes_used,
            "external_bytes_available": walk.external_bytes_available,
        }));
    }

    Ok(json!({
        "format": "nsf-lens-export/v1",
        "source_file": source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        "source_size": db.bytes().len(),
        "all_notes": all_notes,
        "selected_notes": documents.len(),
        "verified_notes_total": en.notes.len(),
        "unresolved_rrv_entries": en.unresolved,
        "documents": documents,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_core::Locale;
    use nsf_writer::{
        create_database, create_document, documents_from_json, import_documents, FieldValue,
        ImportState,
    };

    #[test]
    fn fields_do_not_replace_what_describes_the_document() {
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let empty = create_database("Test", now).unwrap();
        let other = "0123456789ABCDEF0123456789ABCDEF";
        let fields = [
            "@unid",
            "@response_to",
            "@profile",
            "@files",
            "@omitted",
            "@x",
        ];
        let fields = fields.map(|name| (name, FieldValue::Text(other)));
        let fields = [&fields[..], &[("Form", FieldValue::Text("A"))]].concat();
        let new = create_document(&Database::open(&empty).unwrap(), &fields, now).unwrap();
        let db = Database::open(&new.image).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.header.note_class.is_document());
        let note = note.unwrap();
        let plain = plain_document(&db, note, None);
        let mut names = plain["@omitted"].as_array().unwrap().clone();
        names.sort_by_key(|n| n.as_str().map(str::to_owned));
        assert_eq!(
            json!(names),
            json!([
                "@files",
                "@omitted",
                "@profile",
                "@response_to",
                "@unid",
                "@x"
            ])
        );
        let expected = json!({
            "@unid": note.header.unid_hex(), "@omitted": plain["@omitted"], "Form": "A",
        });
        assert_eq!(plain, expected);

        let read = documents_from_json(&plain.to_string()).unwrap();
        assert_eq!(read[0].universal_id, Some(note.header.unid_hex()));
        assert_eq!((&read[0].parent, &read[0].profile), (&None, &None));
        let again = import_documents(&db, &read, None, false, now).unwrap();
        assert_eq!(again.documents[0].state, ImportState::Same);
    }

    #[test]
    fn plain_documents_can_be_read_again() {
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let json = r#"[
            {"@id": "a", "Text": "ä\nb", "Texts": ["a", "b"], "Empty": "", "Number": 0.1,
             "Card": 4485788306368958.5, "Numbers": [1, -2.5], "Day": {"time": "2026-01-02"},
             "Times": [{"time": "10:30:00.00"}, {"time": "11:00:00.00/12:00:00.00"}],
             "Who": {"readers": ["x", "y"]}, "Rich": {"rich_text": "a\nb"},
             "Long": {"long_text": "c"}},
            {"@response_to": "a", "Form": "B"}
        ]"#;
        let empty = create_database("Test", now).unwrap();
        let import = |image: &[u8], json: &str| {
            let db = Database::open(image).unwrap();
            let documents = documents_from_json(json).unwrap();
            import_documents(&db, &documents, None, false, now).unwrap()
        };
        let new = import(&empty, json);
        let db = Database::open(&new.bytes).unwrap();
        let settings = Settings {
            locale: Locale::us(),
            now,
            user_name: String::new(),
        };
        let plain = Value::from(build_plain(&db, None, false, &settings).unwrap());
        let mut expected: Value = serde_json::from_str(json).unwrap();
        for (n, document) in new.documents.iter().enumerate() {
            let map = expected[n].as_object_mut().unwrap();
            map.remove("@id");
            map.insert("@unid".into(), json!(document.universal_id));
        }
        expected[1]["@response_to"] = json!(new.documents[0].universal_id);
        assert_eq!(plain, expected);
        let again = import(&new.bytes, &plain.to_string());
        let mut states = again.documents.iter().map(|d| d.state);
        assert!(states.all(|s| s == ImportState::Same));

        let select = Formula::parse("Number > 0", &settings.locale).unwrap();
        assert_eq!(
            build_plain(&db, Some(&select), false, &settings)
                .unwrap()
                .len(),
            1
        );
    }
}

use std::path::Path;

use nsf_core::{Database, FieldKind, NoteItem, Rfc822Value, TimeEntry, Timedate};
use serde_json::{json, Value};

fn time_value(t: Timedate) -> Value {
    json!({
        "iso": t.iso8601().filter(|iso| !iso.is_empty()),
        "raw_hex": t.hex_id(),
    })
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
            .map(|entries| {
                let entry = |entry: &TimeEntry| match *entry {
                    TimeEntry::One(t) => time_value(t),
                    TimeEntry::Range(start, end) => {
                        json!({"start": time_value(start), "end": time_value(end)})
                    }
                };
                entries.iter().map(entry).collect()
            })
            .unwrap_or(Value::Null),
        FieldKind::Formula => json!(item.as_formula()),
        // Binary types, rich text, object references and number ranges
        // are kept as a marker in the field list but not losslessly exported yet.
        _ => Value::Null,
    }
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

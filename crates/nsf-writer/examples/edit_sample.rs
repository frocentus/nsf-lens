//! Lengthens text fields all over a database and checks with the reader that
//! nothing else changed. Also adds fields with new names (texts, dates, rich text
//! and texts outside the record), and creates documents.
//!
//! `edit_sample <source.nsf> <new.nsf> <edits> [changed.tsv] [new documents] [deletions] [files] [responses]`
//! lists the changed fields (note ID, name) so that Notes' view of all others can
//! be compared. A new document gets the text fields of an existing one and one
//! with a new name. Then responses are created, and files attached, half of them with a
//! link in a rich text field. Deletions follow at the end; all other documents must keep their attached
//! files.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;

use nsf_core::{Database, FieldKind, NoteClass};
use nsf_writer::{
    add_field, attach_file, create_document, create_response, delete_document, edit::now,
    set_field, FieldValue, NewFile, Timedate,
};

type Items = BTreeMap<u32, Vec<(String, u16, Vec<u8>)>>;

fn items(db: &Database) -> nsf_core::Result<Items> {
    let bdb = db.bucket_descriptor_block()?;
    let name = |id| bdb.as_ref().and_then(|b| b.name(id)).unwrap_or("?");
    let notes = db.enumerate_notes()?.notes;
    Ok(notes
        .iter()
        .map(|n| {
            let walk = db.note_items_walk(n);
            let items = walk.items.iter();
            let items = items.map(|i| (name(i.name_id).into(), i.type_flags, i.data().to_vec()));
            (n.rrv_identifier, items.collect())
        })
        .collect())
}

/// The object a `$FILE` item leads to.
fn object_of(item: &(String, u16, Vec<u8>)) -> Option<u32> {
    let bytes = item.2.get(2..6).filter(|_| item.0 == "$FILE")?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// Every attached file that can be read, by its object.
fn files(db: &Database) -> nsf_core::Result<BTreeMap<u32, (u32, Vec<u8>)>> {
    let mut out = BTreeMap::new();
    for note in db.enumerate_notes()?.notes {
        for file in db.file_objects(&note) {
            let bytes = db.read_file_object(&file).unwrap_or_default();
            out.insert(file.object_identifier, (note.rrv_identifier, bytes));
        }
    }
    Ok(out)
}

fn new_file(path: &str) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        return Err(
            "usage: edit_sample <source> <new file> <edits> [changed.tsv] [documents] [deletions] [files] [responses]"
                .into(),
        );
    }
    let edits: usize = args[2].parse()?;
    let mut image = std::fs::read(&args[0])?;
    let db = Database::open(&image)?;
    let before = items(&db)?;
    let kinds: BTreeMap<String, FieldKind> = db
        .bucket_descriptor_block()?
        .map(|b| {
            let names = b.unk_names.iter().enumerate();
            names
                .map(|(i, n)| (n.clone(), b.field_kind(i as u16)))
                .collect()
        })
        .unwrap_or_default();
    let fields: Vec<(u32, &str, String)> = before
        .iter()
        .flat_map(|(id, items)| items.iter().map(move |i| (*id, i)))
        .filter(|(_, i)| kinds.get(&i.0) == Some(&FieldKind::Text) && !i.0.starts_with('$'))
        .filter_map(|(id, i)| {
            let text = nsf_core::try_decode_lmbcs(&i.2)?.replace('\0', "\n");
            Some((id, i.0.as_str(), text))
        })
        .collect();
    let step = (fields.len() / edits.max(1)).max(1);
    let documents: Vec<u32> = db
        .enumerate_notes()?
        .notes
        .iter()
        .filter(|n| n.header.note_class == NoteClass(1) && !n.header.is_likely_deletion_stub())
        .map(|n| n.rrv_identifier)
        .collect();
    let (mut changed, mut refused) = (BTreeSet::new(), BTreeMap::<String, u32>::new());
    let mut added = BTreeMap::<u32, Vec<(String, String)>>::new();
    for (id, field, text) in fields.iter().step_by(step) {
        let value = format!("{text} – geändert, Größe +{}", id % 97);
        let db = Database::open(&image)?;
        match set_field(&db, *id, field, FieldValue::Text(&value), Some(now()?)) {
            Ok(new) => {
                image = new;
                changed.insert((*id, *field));
            }
            Err(e) => {
                let reason = e.to_string();
                let reason = reason.rsplit("': ").next().unwrap_or_default().to_owned();
                *refused.entry(reason).or_default() += 1;
            }
        }
    }
    for i in 0..if documents.is_empty() { 0 } else { edits } {
        let id = documents[i * 7 % documents.len()];
        let (mut field, mut value) = (format!("Zusatz {}", i % 40), format!("neu für {id:X}"));
        let mut date = None;
        if i % 3 == 0 {
            field = format!("Datum {}", i % 40);
            value = format!("{}-07-15T14:30:05.00+02:00", 1980 + i % 70);
            date = Timedate::from_iso8601(&value);
        }
        let long = i % 3 == 1;
        if long {
            field = format!("{} {}", ["Lang", "Rich"][i % 2], i % 40);
            value = format!("{value}, Größe {i}. ").repeat(i % 200);
        }
        let runs = [value.as_str().into()];
        let db = Database::open(&image)?;
        let new_value = match date {
            Some(time) => FieldValue::Time(time),
            None if long && i % 2 == 1 => FieldValue::RichText(&runs),
            None if long => FieldValue::LongText(&value),
            None => FieldValue::Text(&value),
        };
        match add_field(&db, id, &field, new_value, Some(now()?)) {
            Ok(new) => {
                image = new;
                added.entry(id).or_default().push((field, value));
            }
            Err(e) => {
                let reason = e.to_string();
                let reason = reason.rsplit("': ").next().unwrap_or_default().to_owned();
                *refused.entry(reason).or_default() += 1;
            }
        }
    }
    let create: usize = args.get(4).map_or(Ok(0), |v| v.parse())?;
    let new_names: Vec<String> = (0..60).map(|i| format!("Größe {i}")).collect();
    let mut created = Vec::new();
    for i in 0..if documents.is_empty() { 0 } else { create } {
        let model = documents[i * documents.len() / create.min(documents.len()) % documents.len()];
        let mut content = BTreeMap::new();
        for (_, name, text) in fields.iter().filter(|f| f.0 == model) {
            content.entry(*name).or_insert(text.as_str());
        }
        content.insert(&new_names[i % new_names.len()], "neues Feld");
        let content: Vec<_> = content
            .into_iter()
            .map(|(name, text)| (name, FieldValue::Text(text)))
            .collect();
        match create_document(&Database::open(&image)?, &content, now()?) {
            Ok(new) => {
                image = new.image;
                created.push((new.note_id, content));
            }
            Err(e) => *refused.entry(e.to_string()).or_default() += 1,
        }
    }
    let respond: usize = args.get(7).map_or(Ok(0), |v| v.parse())?;
    let mut responses = Vec::new();
    for i in 0..if documents.is_empty() { 0 } else { respond } {
        // Every fourth one responds to the one before.
        let last = responses.last().map(|r: &(u32, u32)| r.0);
        let parent = last.filter(|_| i % 4 == 3);
        let parent = parent.unwrap_or(documents[i * 3 % documents.len()]);
        let content = [("Form", FieldValue::Text("Antwort"))];
        match create_response(&Database::open(&image)?, parent, &content, now()?) {
            Ok(new) => {
                image = new.image;
                responses.push((new.note_id, parent));
            }
            Err(e) => {
                let reason = e.to_string();
                let reason = reason.rsplit("': ").next().unwrap_or_default().to_owned();
                *refused.entry(reason).or_default() += 1;
            }
        }
    }
    let attach: usize = args.get(6).map_or(Ok(0), |v| v.parse())?;
    let mut new_files = Vec::new();
    let mut linked = BTreeSet::new();
    for i in 0..if documents.is_empty() { 0 } else { attach } {
        let id = documents[i * 5 % documents.len()];
        let data: Vec<u8> = (0..i * i * 40).map(|n| (n * n / 7 + i) as u8).collect();
        let name = format!("Beilage {i} für Tests.bin");
        let time = now()?;
        let file = NewFile {
            name: &name,
            data: &data,
            created: time,
            modified: time,
        };
        let rich = |f: &&(String, u16, Vec<u8>)| kinds.get(&f.0) == Some(&FieldKind::RichText);
        let field = before[&id].iter().filter(|_| i % 2 == 0).find(rich);
        let field = field.map(|f| f.0.as_str());
        let new = attach_file(&Database::open(&image)?, id, file, field, Some(time));
        match new {
            Ok(new) => {
                image = new;
                new_files.push((id, data));
                linked.extend(field.map(|f| (id, f)));
            }
            Err(e) => {
                let reason = e.to_string();
                let reason = reason.rsplit("': ").next().unwrap_or_default().to_owned();
                *refused.entry(reason).or_default() += 1;
            }
        }
    }
    let delete: usize = args.get(5).map_or(Ok(0), |v| v.parse())?;
    let mut deleted = BTreeSet::new();
    for i in 0..delete.min(documents.len()) {
        let id = documents[i * documents.len() / delete.min(documents.len())];
        match delete_document(&Database::open(&image)?, id, now()?) {
            Ok(new) => {
                image = new;
                deleted.insert(id);
            }
            Err(e) => *refused.entry(e.to_string()).or_default() += 1,
        }
    }
    let result = Database::open(&image)?;
    let mut old_files = files(&Database::open(&std::fs::read(&args[0])?)?)?;
    let file_count = old_files.len();
    old_files.retain(|_, file| !deleted.contains(&file.0));
    let mut now_files = files(&result)?;
    let added_files: BTreeMap<_, _> = now_files
        .iter()
        .filter(|(object, _)| !old_files.contains_key(object))
        .map(|(object, file)| (*object, file.clone()))
        .collect();
    now_files.retain(|object, _| old_files.contains_key(object));
    let attached = new_files.len();
    new_files.retain(|file| !deleted.contains(&file.0));
    let mut found: Vec<_> = added_files.values().cloned().collect();
    found.sort();
    new_files.sort();
    if found != new_files {
        return Err("a new file is missing or different".into());
    }
    if now_files != old_files {
        return Err("an attached file is missing or different".into());
    }
    let mut after = items(&result)?;
    for items in after.values_mut() {
        items.retain(|i| object_of(i).map_or(true, |o| !added_files.contains_key(&o)));
    }
    // Rich text with a new link must begin with what it was.
    let mut before = before.clone();
    for (id, field) in linked.iter().filter(|l| !deleted.contains(&l.0)) {
        let take = |all: &mut Items| {
            let items = all.get_mut(id).map(std::mem::take).unwrap_or_default();
            let (text, rest): (Vec<_>, _) = items.into_iter().partition(|i| i.0 == *field);
            all.insert(*id, rest);
            text.into_iter().flat_map(|i| i.2).collect::<Vec<u8>>()
        };
        let (old, new) = (take(&mut before), take(&mut after));
        if new.len() <= old.len() || !new.starts_with(&old) {
            return Err(format!("note {id:X} has other rich text").into());
        }
    }
    for (id, content) in &created {
        let stored = after.get(id).ok_or("a new note is missing")?;
        let texts = stored
            .iter()
            .map(|i| nsf_core::try_decode_lmbcs(&i.2).map(|t| t.replace('\0', "\n")));
        let expected = content.iter().map(|(_, v)| match v {
            FieldValue::Text(t) => Some((*t).to_owned()),
            _ => None,
        });
        if !texts.eq(expected) {
            return Err(format!("note {id:X} has other contents").into());
        }
    }
    // Parents list their new responses behind the old ones.
    let lists = db.bytes()[0x2C8] & 0x40 == 0;
    let notes = result.enumerate_notes()?.notes;
    let old_notes = db.enumerate_notes()?.notes;
    for &(id, parent) in responses.iter().filter(|r| !deleted.contains(&r.1)) {
        let find = |id| notes.iter().find(|n| n.rrv_identifier == id);
        let unid = &result.note_record(find(parent).ok_or("a parent is missing")?);
        let unid = &unid.ok_or("a parent is missing")?[10..26];
        let last = after[&id].last().ok_or("a response has no items")?;
        if last.0 != "$REF" || last.2 != [&[1, 0], unid].concat() {
            return Err(format!("note {id:X} does not refer to {parent:X}").into());
        }
        let count = |notes: &[nsf_core::ResolvedNote]| {
            let note = notes.iter().find(|n| n.rrv_identifier == parent);
            note.map_or(0, |n| usize::from(n.header.number_of_responses))
        };
        let new = responses.iter().filter(|r| r.1 == parent).count();
        if count(&notes) != count(&old_notes) + if lists { new } else { 0 } {
            return Err(format!("note {parent:X} has a wrong list of responses").into());
        }
    }
    let mut other = 0;
    for (id, old) in &before {
        let new = after.get(id).ok_or("a note is missing")?;
        if deleted.contains(id) {
            if !new.is_empty() {
                return Err("a deleted document has items".into());
            }
            continue;
        }
        let expected = added.get(id).map_or(&[][..], |a| a);
        if new.len() != old.len() + expected.len() {
            return Err("an item is missing".into());
        }
        for (item, (field, value)) in new[old.len()..].iter().zip(expected) {
            let text = match field.get(..4) {
                Some("Datu") => Timedate::from_bytes(&item.2)?.iso8601(),
                Some("Rich") => Some(nsf_core::parse_rich_text(field, &[&item.2]).text),
                _ => nsf_core::try_decode_lmbcs(&item.2),
            };
            if item.0 != *field || text.as_ref() != Some(value) {
                return Err(format!("note {id:X} has another added field").into());
            }
        }
        for (a, b) in old.iter().zip(new) {
            if a != b && !changed.contains(&(*id, a.0.as_str())) {
                other += 1;
            }
        }
    }
    new_file(&args[1])?.write_all(&image)?;
    if let Some(path) = args.get(3) {
        let mut out = new_file(path)?;
        for id in &deleted {
            writeln!(out, "{id:08X}\t*")?;
        }
        for (id, field) in &changed {
            writeln!(out, "{id:08X}\t{field}")?;
        }
        for (id, field) in &linked {
            writeln!(out, "{id:08X}\t{field}")?;
        }
        for (id, fields) in &added {
            for (field, _) in fields {
                writeln!(out, "{id:08X}\t{field}")?;
            }
        }
    }
    println!(
        "{} of {} notes, {} changed, {} added, {} created, {} responses, {attached} files attached, {} deleted with {} files, {other} other items differ, refused {refused:?}",
        after.len(),
        before.len(),
        changed.len(),
        added.values().map(Vec::len).sum::<usize>(),
        created.len(),
        responses.len(),
        deleted.len(),
        file_count - old_files.len(),
    );
    Ok(())
}

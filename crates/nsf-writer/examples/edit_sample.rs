//! Lengthens text fields all over a database and checks with the reader that
//! nothing else changed. Also adds fields with new names (texts and dates), and
//! creates documents.
//!
//! `edit_sample <source.nsf> <new.nsf> <edits> [changed.tsv] [new documents]`
//! lists the changed fields (note ID, name) so that Notes' view of all others can
//! be compared. A new document gets the text fields of an existing one and one
//! with a new name.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;

use nsf_core::{Database, FieldKind, NoteClass};
use nsf_writer::{add_field, create_document, edit::now, set_field, FieldValue, Timedate};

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
            "usage: edit_sample <source> <new file> <edits> [changed.tsv] [documents]".into(),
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
        let db = Database::open(&image)?;
        let new_value = date.map_or(FieldValue::Text(&value), FieldValue::Time);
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
    let after = items(&Database::open(&image)?)?;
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
    let mut other = 0;
    for (id, old) in &before {
        let new = after.get(id).ok_or("a note is missing")?;
        let expected = added.get(id).map_or(&[][..], |a| a);
        if new.len() != old.len() + expected.len() {
            return Err("an item is missing".into());
        }
        for (item, (field, value)) in new[old.len()..].iter().zip(expected) {
            let text = match field.starts_with("Datum") {
                true => Timedate::from_bytes(&item.2)?.iso8601(),
                false => nsf_core::try_decode_lmbcs(&item.2),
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
        for (id, field) in &changed {
            writeln!(out, "{id:08X}\t{field}")?;
        }
        for (id, fields) in &added {
            for (field, _) in fields {
                writeln!(out, "{id:08X}\t{field}")?;
            }
        }
    }
    println!(
        "{} of {} notes, {} changed, {} added, {} created, {other} other items differ, refused {refused:?}",
        after.len(),
        before.len(),
        changed.len(),
        added.values().map(Vec::len).sum::<usize>(),
        created.len()
    );
    Ok(())
}

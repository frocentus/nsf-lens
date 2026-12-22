//! Lengthens text fields all over a database and checks with the reader that
//! nothing else changed.
//!
//! `edit_sample <source.nsf> <new.nsf> <edits> [changed.tsv]` lists the changed
//! fields (note ID, name) so that Notes' view of all others can be compared.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;

use nsf_core::{Database, FieldKind};
use nsf_writer::{edit::now, set_field, FieldValue};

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
        return Err("usage: edit_sample <source> <new file> <edits> [changed.tsv]".into());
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
    let (mut changed, mut refused) = (BTreeSet::new(), BTreeMap::<String, u32>::new());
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
    let after = items(&Database::open(&image)?)?;
    let mut other = 0;
    for (id, old) in &before {
        let new = after.get(id).ok_or("a note is missing")?;
        if old.len() != new.len() {
            return Err("an item is missing".into());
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
    }
    println!(
        "{} of {} notes, {} changed, {other} other items differ, refused {refused:?}",
        after.len(),
        before.len(),
        changed.len()
    );
    Ok(())
}

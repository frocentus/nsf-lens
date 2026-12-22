//! Changes many fields one after another, each time from the previous result,
//! and writes the last image plus the values it should now contain.
//!
//! `edit_many <source.nsf> <new.nsf> <new truth.tsv> <edits> [longest text] [new documents]`
//! New documents are created between the edits and then edited like the others.
//! Expects the database of `scripts/create-edit-seed.ps1`. The truth file is
//! checked in Notes by `scripts/check-edits.ps1`.

use std::collections::BTreeMap;
use std::io::Write as _;

use nsf_core::{Database, NoteClass};
use nsf_writer::{create_document, edit::now, set_field, FieldValue};

const ALPHABET: &[&str] = &[
    "a", "e", " ", "n", "ä", "ö", "ü", "ß", "€", "–", "ł", "Ω", "Ж", "漢", "か", "한", "😀", "\n",
    "Z", "7",
];

/// A small deterministic generator (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n
    }

    fn text(&mut self, longest: usize) -> String {
        (0..self.below(longest))
            .map(|_| ALPHABET[self.below(ALPHABET.len())])
            .collect()
    }
}

fn new_file(path: &str) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

/// The bucket that holds a note.
fn bucket_of(db: &Database, id: u32) -> nsf_core::Result<Option<u64>> {
    let notes = db.enumerate_notes()?.notes;
    let at = notes
        .iter()
        .find(|n| n.rrv_identifier == id)
        .map(|n| n.file_offset);
    Ok(db
        .summary_bucket_offsets()?
        .into_iter()
        .filter(|&b| Some(b) < at)
        .max())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        return Err(
            "usage: edit_many <source> <new file> <new truth file> <edits> [longest] [documents]"
                .into(),
        );
    }
    let count: u32 = args[3].parse()?;
    let longest: usize = args.get(4).map_or(Ok(400), |v| v.parse())?;
    let mut image = std::fs::read(&args[0])?;
    let create: u32 = args.get(5).map_or(Ok(0), |v| v.parse())?;
    let mut documents: Vec<u32> = Database::open(&image)?
        .enumerate_notes()?
        .notes
        .iter()
        .filter(|n| n.header.note_class == NoteClass(1) && !n.header.is_likely_deletion_stub())
        .map(|n| n.rrv_identifier)
        .collect();
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let mut truth = BTreeMap::new();
    let (mut moved, mut full, mut created) = (0, 0, 0);
    let mut refused = BTreeMap::<String, u32>::new();
    for step in 0..count.max(create) {
        if step * create / count.max(create) != (step + 1) * create / count.max(create) {
            let texts = [random.text(longest), random.text(20), random.text(20)];
            let list: Vec<&str> = texts.iter().map(String::as_str).collect();
            let number = random.below(1_000_000) as f64 / 8.0 - 1000.0;
            let fields = [
                ("form", FieldValue::Text("Synthetic")),
                ("Number", FieldValue::Number(number)),
                ("Case", FieldValue::Text(&texts[0])),
                ("List", FieldValue::TextList(&list)),
            ];
            match create_document(&Database::open(&image)?, &fields, now()?) {
                Ok(new) => {
                    image = new.image;
                    documents.push(new.note_id);
                    truth.insert((new.note_id, "Form"), "Synthetic".into());
                    truth.insert((new.note_id, "Number"), number.to_string());
                    truth.insert((new.note_id, "Case"), texts[0].clone());
                    truth.insert((new.note_id, "List"), texts.join("\u{1}"));
                    truth.insert((new.note_id, "@UniversalID"), new.universal_id);
                    created += 1;
                }
                Err(e) => *refused.entry(e.to_string()).or_default() += 1,
            }
        }
        if step >= count {
            continue;
        }
        let id = documents[random.below(documents.len())];
        let texts = [random.text(longest), random.text(20), random.text(20)];
        let list: Vec<&str> = texts.iter().map(String::as_str).collect();
        let number = random.below(1_000_000) as f64 / 8.0 - 1000.0;
        let (field, value, expected) = match random.below(4) {
            0 => ("Number", FieldValue::Number(number), number.to_string()),
            1 => ("List", FieldValue::TextList(&list), texts.join("\u{1}")),
            _ => ("Case", FieldValue::Text(&texts[0]), texts[0].clone()),
        };
        let db = Database::open(&image)?;
        match set_field(&db, id, field, value, Some(now()?)) {
            Ok(new) => {
                let before = bucket_of(&db, id)?;
                moved += u32::from(before != bucket_of(&Database::open(&new)?, id)?);
                image = new;
                truth.insert((id, field), expected);
            }
            Err(e) if e.to_string().contains("no summary bucket") => full += 1,
            Err(e) => return Err(e.into()),
        }
    }
    new_file(&args[1])?.write_all(&image)?;
    let mut out = new_file(&args[2])?;
    for ((id, field), value) in &truth {
        let units: String = value.encode_utf16().map(|u| format!("{u:04X}")).collect();
        writeln!(out, "{id:X}\t{field}\t{units}")?;
    }
    if create > 0 {
        println!("{created} documents created, refused {refused:?}");
    }
    println!(
        "{count} edits: {moved} moved a note, {full} found no room; {} values to check",
        truth.len()
    );
    Ok(())
}

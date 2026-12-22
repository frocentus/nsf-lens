//! Changes many fields one after another, each time from the previous result,
//! and writes the last image plus the values it should now contain.
//!
//! `edit_many <source.nsf> <new.nsf> <new truth.tsv> <edits> [longest text] [new documents] [new names]`
//! New documents are created between the edits and then edited like the others.
//! With new names, every new document gets one of that many further fields, and
//! some edits add one to an existing document. Half of these fields are dates; the
//! truth file has them as text in ISO 8601 behind a character U+0002.
//! Expects the database of `scripts/create-edit-seed.ps1`. The truth file is
//! checked in Notes by `scripts/check-edits.ps1`.

use std::collections::BTreeMap;
use std::io::Write as _;

use nsf_core::{Database, NoteClass};
use nsf_writer::{add_field, create_document, edit::now, set_field, FieldValue, TimeEntry};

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

/// One of `names` further fields with a random value, and that value as text.
struct Extra {
    name: String,
    number: f64,
    texts: Vec<String>,
    dates: Vec<String>,
    entries: Vec<TimeEntry>,
}

/// A date, a time or a moment in ISO 8601.
fn date(random: &mut Random, form: usize, year: usize) -> String {
    let day = format!(
        "{year}-{:02}-{:02}",
        1 + random.below(12),
        1 + random.below(28)
    );
    let [h, m, s] = [24, 60, 60].map(|n| random.below(n));
    let time = format!("{h:02}:{m:02}:{s:02}");
    let sign = ["-", "+"][random.below(2)];
    let (hours, minutes) = (random.below(13), 15 * random.below(4));
    match form {
        0 => day,
        1 => time,
        _ => format!("{day}T{time}{sign}{hours:02}:{minutes:02}"),
    }
}

/// A single value or a range, which ends two years later.
fn date_entry(random: &mut Random) -> String {
    let form = random.below(3);
    let year = [1753 + random.below(1200), 1980 + random.below(120)][form / 2];
    let start = date(random, form, year);
    match random.below(3) {
        0 => format!("{start}/{}", date(random, form, year + 2)),
        _ => start,
    }
}

impl Extra {
    fn new(random: &mut Random, names: usize) -> Self {
        let n = random.below(names);
        let start = ["Größe", "Preis netto ", "Zusatz_", "ÀÉ"][n % 4];
        let count = [0, 1 + random.below(3)][random.below(2)];
        let mut dates: Vec<_> = (0..count).map(|_| date_entry(random)).collect();
        let entry = |d: &String| TimeEntry::from_iso8601(d).expect("a valid date");
        let entries = dates.iter().map(entry).collect();
        // Notes keeps ranges behind single values.
        dates.sort_by_key(|d| d.contains('/'));
        Self {
            dates,
            entries,
            name: format!("{start}{n}"),
            number: random.below(1_000_000) as f64 / 8.0 - 1000.0,
            texts: (0..random.below(4)).map(|_| random.text(20)).collect(),
        }
    }

    fn list(&self) -> Vec<&str> {
        self.texts.iter().map(String::as_str).collect()
    }

    /// The type changes from document to document.
    fn value<'a>(&'a self, list: &'a [&'a str]) -> (FieldValue<'a>, String) {
        if !self.dates.is_empty() {
            let value = match self.entries[..] {
                [TimeEntry::One(time)] if self.number > 0.0 => FieldValue::Time(time),
                _ => FieldValue::TimeList(&self.entries),
            };
            return (value, format!("\u{2}{}", self.dates.join("\u{1}")));
        }
        match list {
            [] => (FieldValue::Number(self.number), self.number.to_string()),
            [text] => (FieldValue::Text(text), (*text).to_owned()),
            _ => (FieldValue::TextList(list), list.join("\u{1}")),
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        return Err(
            "usage: edit_many <source> <new file> <truth file> <edits> [longest] [documents] [names]"
                .into(),
        );
    }
    let count: u32 = args[3].parse()?;
    let longest: usize = args.get(4).map_or(Ok(400), |v| v.parse())?;
    let mut image = std::fs::read(&args[0])?;
    let create: u32 = args.get(5).map_or(Ok(0), |v| v.parse())?;
    let names: usize = args.get(6).map_or(Ok(0), |v| v.parse())?;
    let mut documents: Vec<u32> = Database::open(&image)?
        .enumerate_notes()?
        .notes
        .iter()
        .filter(|n| n.header.note_class == NoteClass(1) && !n.header.is_likely_deletion_stub())
        .map(|n| n.rrv_identifier)
        .collect();
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let mut truth = BTreeMap::<(u32, String), String>::new();
    let (mut moved, mut absent, mut created, mut added) = (0, 0, 0, 0);
    let mut refused = BTreeMap::<String, u32>::new();
    for step in 0..count.max(create) {
        if step * create / count.max(create) != (step + 1) * create / count.max(create) {
            let texts = [random.text(longest), random.text(20), random.text(20)];
            let list: Vec<&str> = texts.iter().map(String::as_str).collect();
            let number = random.below(1_000_000) as f64 / 8.0 - 1000.0;
            let mut fields = vec![
                ("form", FieldValue::Text("Synthetic")),
                ("Number", FieldValue::Number(number)),
                ("Case", FieldValue::Text(&texts[0])),
                ("List", FieldValue::TextList(&list)),
            ];
            let extra = (names > 0).then(|| Extra::new(&mut random, names));
            let extra_list = extra.as_ref().map_or_else(Vec::new, Extra::list);
            let extra = extra.as_ref().map(|e| (&e.name, e.value(&extra_list)));
            if let Some((name, (value, _))) = &extra {
                fields.push((name, *value));
            }
            match create_document(&Database::open(&image)?, &fields, now()?) {
                Ok(new) => {
                    image = new.image;
                    documents.push(new.note_id);
                    truth.insert((new.note_id, "Form".into()), "Synthetic".into());
                    truth.insert((new.note_id, "Number".into()), number.to_string());
                    truth.insert((new.note_id, "Case".into()), texts[0].clone());
                    truth.insert((new.note_id, "List".into()), texts.join("\u{1}"));
                    truth.insert((new.note_id, "@UniversalID".into()), new.universal_id);
                    if let Some((name, (_, expected))) = extra {
                        truth.insert((new.note_id, name.clone()), expected);
                    }
                    created += 1;
                }
                Err(e) => *refused.entry(e.to_string()).or_default() += 1,
            }
        }
        if step >= count {
            continue;
        }
        let id = documents[random.below(documents.len())];
        if names > 0 && random.below(4) == 0 {
            let extra = Extra::new(&mut random, names);
            let list = extra.list();
            let (value, expected) = extra.value(&list);
            let db = Database::open(&image)?;
            match add_field(&db, id, &extra.name, value, Some(now()?)) {
                Ok(new) => {
                    image = new;
                    truth.insert((id, extra.name.clone()), expected);
                    added += 1;
                }
                Err(e) if e.to_string().contains("already in this note") => {}
                Err(e) => return Err(e.into()),
            }
            continue;
        }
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
                truth.insert((id, field.into()), expected);
            }
            Err(e) if e.to_string().contains("not in this note") => absent += 1,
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
        "{count} edits: {moved} moved a note, {absent} without this field, {added} added one; {} values to check",
        truth.len()
    );
    Ok(())
}

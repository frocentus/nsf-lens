//! Changes many fields one after another, each time from the previous result,
//! and writes the last image plus the values it should now contain.
//!
//! `edit_many <source.nsf> <new.nsf> <new truth.tsv> <edits> [longest text] [new documents] [new names] [longest rich text] [deletions] [files] [responses]`
//! New documents are created between the edits and then edited like the others.
//! With new names, every new document gets one of that many further fields, and
//! some edits add one to an existing document. Half of these fields are dates; the
//! truth file has them as text in ISO 8601 behind a character U+0002.
//! With a longest rich text, every document also gets the fields `Body` (rich
//! text, behind U+0003 in the truth file) and `Long` (text outside the record).
//! Deletions take place between the edits as well. The truth file has a line with the
//! universal ID for every deleted document and none for its fields.
//! Files are attached between the edits, half of them with a link in `Body`. The
//! truth file has their SHA-1 behind `@File` and the name.
//! That many of the new documents are responses to a random one. `@Parent` has the
//! universal ID of the other document, `@Responses` how many valid
//! and how many deleted ones the list of a document has.
//! Expects the database of `scripts/create-edit-seed.ps1`. The truth file is
//! checked in Notes by `scripts/check-edits.ps1`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;

use nsf_core::{Database, NoteClass};
use nsf_writer::{
    add_field, attach_file, create_document, create_response, delete_document, edit::now,
    set_field, FieldValue, NewFile, RichTextPart, TextRun, TextStyle, TimeEntry,
};
use sha1::{Digest, Sha1};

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

/// Rich text in several styles, and what it says. Mostly short.
struct Rich {
    texts: Vec<String>,
    styles: Vec<TextStyle>,
}

impl Rich {
    fn new(random: &mut Random, longest: usize) -> Self {
        let longest = longest >> (2 * random.below(6));
        let count = 1 + random.below(4);
        Self {
            texts: (0..count).map(|_| random.text(longest + 1)).collect(),
            styles: (0..count)
                .map(|_| TextStyle {
                    bold: random.below(2) == 0,
                    italic: random.below(3) == 0,
                    underline: random.below(4) == 0,
                    strikethrough: random.below(5) == 0,
                    size: 8 + random.below(20) as u8,
                    ..TextStyle::default()
                })
                .collect(),
        }
    }

    fn runs(&self) -> Vec<RichTextPart<'_>> {
        let runs = self.texts.iter().zip(&self.styles);
        runs.map(|(text, &style)| TextRun { text, style }.into())
            .collect()
    }

    fn expected(&self) -> String {
        format!("\u{3}{}", self.texts.concat())
    }
}

/// A text for a field outside the record, at most 32 KB.
fn long_text(random: &mut Random) -> String {
    let longest = [20, 300, 3000, 10_000][random.below(4)];
    random.text(longest)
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
            "usage: edit_many <source> <new file> <truth file> <edits> [longest] [documents] [names] [rich] [deletions] [files] [responses]"
                .into(),
        );
    }
    let count: u32 = args[3].parse()?;
    let longest: usize = args.get(4).map_or(Ok(400), |v| v.parse())?;
    let mut image = std::fs::read(&args[0])?;
    let create: u32 = args.get(5).map_or(Ok(0), |v| v.parse())?;
    let names: usize = args.get(6).map_or(Ok(0), |v| v.parse())?;
    let rich: usize = args.get(7).map_or(Ok(0), |v| v.parse())?;
    let delete: u32 = args.get(8).map_or(Ok(0), |v| v.parse())?;
    let attach: u32 = args.get(9).map_or(Ok(0), |v| v.parse())?;
    let mut attached = 0;
    let respond: u32 = args.get(10).map_or(Ok(0), |v| v.parse())?;
    // Each response and what it responds to.
    let mut parents = BTreeMap::<u32, u32>::new();
    let mut gone = BTreeSet::new();
    let source = Database::open(&image)?;
    for note in source.enumerate_notes()?.notes {
        let record = source.note_record(&note).unwrap_or_default();
        if record.len() < 84 {
            continue;
        }
        let parent = u32::from_le_bytes([record[80], record[81], record[82], record[83]]);
        let deleted = note.header.is_likely_deletion_stub();
        if parent != 0 && (!deleted || record[38] & 0x40 != 0) {
            parents.insert(note.rrv_identifier, parent);
            if deleted {
                gone.insert(note.rrv_identifier);
            }
        }
    }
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
            let body = (rich > 0).then(|| (Rich::new(&mut random, rich), long_text(&mut random)));
            let runs = body.as_ref().map_or_else(Vec::new, |b| b.0.runs());
            if let Some((_, long)) = &body {
                fields.push(("Body", FieldValue::RichText(&runs)));
                fields.push(("Long", FieldValue::LongText(long)));
            }
            let due = created * respond / create != (created + 1) * respond / create;
            let parent = (due && !documents.is_empty())
                // Few documents get most of the responses.
                .then(|| {
                    documents[random
                        .below(documents.len())
                        .min(random.below(documents.len()))]
                });
            let db = Database::open(&image)?;
            let new = match parent {
                Some(parent) => create_response(&db, parent, &fields, now()?),
                None => create_document(&db, &fields, now()?),
            };
            match new {
                Ok(new) => {
                    if let Some(parent) = parent {
                        let notes = db.enumerate_notes()?.notes;
                        let note = notes.iter().find(|n| n.rrv_identifier == parent);
                        let unid = note.ok_or("a note is missing")?.header.unid_hex();
                        truth.insert((new.note_id, "@Parent".into()), unid);
                        parents.insert(new.note_id, parent);
                    }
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
                    if let Some((body, long)) = &body {
                        truth.insert((new.note_id, "Body".into()), body.expected());
                        truth.insert((new.note_id, "Long".into()), long.clone());
                    }
                    created += 1;
                }
                Err(e) => *refused.entry(e.to_string()).or_default() += 1,
            }
        }
        if step * delete / count.max(create) != (step + 1) * delete / count.max(create) {
            let id = documents.swap_remove(random.below(documents.len()));
            let db = Database::open(&image)?;
            let notes = db.enumerate_notes()?.notes;
            let note = notes.iter().find(|n| n.rrv_identifier == id);
            let unid = note.ok_or("a note is missing")?.header.unid_hex();
            image = delete_document(&db, id, now()?)?;
            truth.retain(|key, _| key.0 != id);
            // Deleted responses stay in the list if they have responses themselves.
            // They leave it together with their last response.
            gone.insert(id);
            let mut last = Some(id);
            while let Some(id) = last {
                let ended = gone.contains(&id) && !parents.values().any(|&p| p == id);
                last = if ended { parents.remove(&id) } else { None };
            }
            truth.insert((id, "@Deleted".into()), unid);
        }
        let due = step * attach / count.max(create) != (step + 1) * attach / count.max(create);
        if due && !documents.is_empty() {
            let id = documents[random.below(documents.len())];
            let size = [3, 300, 5000, 90_000][random.below(4)];
            let data: Vec<u8> = (0..random.below(size))
                .map(|_| random.below(256) as u8)
                .collect();
            let name = format!("Anlage {} größer.bin", random.below(4));
            let field = (random.below(2) == 0).then_some("Body");
            let time = now()?;
            let file = NewFile {
                name: &name,
                data: &data,
                created: time,
                modified: time,
            };
            match attach_file(&Database::open(&image)?, id, file, field, Some(time)) {
                Ok(new) => {
                    image = new;
                    attached += 1;
                    let digest = format!("{:x}", Sha1::digest(&data));
                    truth.insert((id, format!("@File {name}")), digest);
                    if let Some(field) = field {
                        let body = truth.entry((id, field.into()));
                        let body = body.or_insert_with(|| "\u{3}".into());
                        let paragraph = if body.len() > 1 { "\n" } else { "" };
                        *body = format!("{body}{paragraph}{name}");
                    }
                }
                Err(e) if e.to_string().contains("of this name") => {}
                Err(e) => return Err(e.into()),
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
        let body = Rich::new(&mut random, rich);
        let runs = body.runs();
        let long = long_text(&mut random);
        let choice = random.below(if rich > 0 { 8 } else { 4 });
        let (field, value, expected) = match choice {
            0 => ("Number", FieldValue::Number(number), number.to_string()),
            1 => ("List", FieldValue::TextList(&list), texts.join("\u{1}")),
            4 | 5 => ("Body", FieldValue::RichText(&runs), body.expected()),
            // A plain text stays where the old one was.
            6 => ("Long", FieldValue::Text(&long), long.clone()),
            7 => ("Case", FieldValue::LongText(&texts[0]), texts[0].clone()),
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
    if respond > 0 {
        for &id in &documents {
            let listed = parents.iter().filter(|(_, &parent)| parent == id);
            let (deleted, valid): (Vec<_>, Vec<_>) =
                listed.partition(|(response, _)| gone.contains(response));
            let counts = format!("{} {}", valid.len(), deleted.len());
            truth.insert((id, "@Responses".into()), counts);
        }
        println!(
            "{} responses, {} of them deleted",
            parents.len(),
            parents.keys().filter(|id| gone.contains(id)).count()
        );
    }
    let mut out = new_file(&args[2])?;
    for ((id, field), value) in &truth {
        let units: String = value.encode_utf16().map(|u| format!("{u:04X}")).collect();
        writeln!(out, "{id:X}\t{field}\t{units}")?;
    }
    if attach > 0 {
        println!("{attached} files attached");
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

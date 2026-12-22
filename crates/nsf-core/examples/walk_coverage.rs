//! How well does the *declared* item table explain each note record?
//! Prints a histogram of `note size - (header + table + inline values)`.
use nsf_core::Database;
use std::collections::BTreeMap;

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("read");
        let Ok(db) = Database::open(&bytes) else {
            continue;
        };
        let Ok(en) = db.enumerate_notes() else {
            continue;
        };
        let mut hist: BTreeMap<String, usize> = BTreeMap::new();
        let mut samples = Vec::new();
        for note in &en.notes {
            let h = &note.header;
            let (hl, n) = (
                usize::from(h.header_len),
                usize::from(h.number_of_note_items),
            );
            if n == 0 {
                continue;
            }
            let start = note.file_offset as usize;
            let window = note.slot_len.unwrap_or(0).max(h.size) as usize;
            let Some(rec) = bytes_of(&db, start, window) else {
                continue;
            };
            let Some(total) = nsf_core::declared_item_bytes(rec, n as u16, hl) else {
                *hist.entry("table too long".into()).or_default() += 1;
                continue;
            };
            let (id, ns) = (
                h.non_summary_data_identifier as usize,
                h.non_summary_data_size as usize,
            );
            let table_end = hl + 8 * n;
            let external = if ns != 0 && !(id >= table_end && id + ns <= window) {
                ns.saturating_sub(0x44)
            } else {
                0
            };
            let used = table_end as i64 + total as i64 - external as i64;
            let slack = h.size as i64 - used;
            let walk = db.note_items_walk(note);
            let short = walk.items.len() + walk.unreached.len() < n;
            let kind = if external > 0 {
                "ext"
            } else if ns > 0 {
                "inrec"
            } else {
                "none"
            };
            let bucket = if (-4..=8).contains(&slack) {
                slack.to_string()
            } else {
                "other".into()
            };
            *hist
                .entry(format!("{kind} slack={bucket} short={short}"))
                .or_default() += 1;
            if bucket == "other" || short {
                samples.push(format!(
                    "{:X}: {kind} n={n} got={} slack={slack} size={} slot={:?}",
                    note.rrv_identifier,
                    walk.items.len(),
                    h.size,
                    note.slot_len
                ));
            }
        }
        println!("{path}: {hist:?}");
        for s in samples.iter().take(6) {
            println!("    {s}");
        }
    }
}

fn bytes_of(db: &Database, start: usize, len: usize) -> Option<&[u8]> {
    db.bytes().get(start..start.checked_add(len)?)
}

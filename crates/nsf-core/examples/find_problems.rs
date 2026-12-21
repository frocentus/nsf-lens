//! Print identifiers and reasons for the first incomplete item walks.
//! `cargo run -p nsf-core --example find_problems -- corpus/fixtures`

use nsf_core::{Database, ItemWalkStop, UnreachedReason};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "corpus/fixtures".into());
    let mut paths: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    for path in paths {
        let bytes = std::fs::read(&path)?;
        let Ok(db) = Database::open(&bytes) else {
            continue;
        };
        let Ok(en) = db.enumerate_notes() else {
            continue;
        };
        let mut shown = 0usize;
        for n in &en.notes {
            let w = db.note_fields_walk(n);
            let unexplained = w
                .unreached
                .iter()
                .filter(|u| u.reason == UnreachedReason::Unexplained)
                .count();
            if matches!(w.stop, ItemWalkStop::Complete) && unexplained == 0 {
                continue;
            }
            if shown < 6 {
                println!(
                    "{} rrv=0x{:08X} class=0x{:04X} note_size={} slot_len={:?} items={} read={} stop={:?} unexplained={} unreached={:?}",
                    path.file_name().and_then(|s| s.to_str()).unwrap_or("?"),
                    n.rrv_identifier,
                    n.header.note_class.0,
                    n.header.size,
                    n.slot_len,
                    n.header.number_of_note_items,
                    w.items.len(),
                    w.stop,
                    unexplained,
                    w.unreached.iter().filter(|u| u.reason == UnreachedReason::Unexplained).map(|u| (u.name_id, u.flags)).collect::<Vec<_>>()
                );
            }
            shown += 1;
        }
        if shown > 0 {
            println!("  -> {} affected note(s) in file", shown);
        }
    }
    Ok(())
}

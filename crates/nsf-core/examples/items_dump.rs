//! One line per item in the format of `scripts/items-raw-oracle.ps1`, with the
//! item flags as an additional last column. Usage: `items_dump FILE`.

use nsf_core::Database;
use sha2::{Digest, Sha256};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: items_dump FILE")?;
    let bytes = std::fs::read(path)?;
    let db = Database::open(&bytes)?;
    let Some(bdb) = db.bucket_descriptor_block()? else {
        return Ok(());
    };
    for note in &db.enumerate_notes()?.notes {
        for item in db.note_items_walk(note).items {
            println!(
                "{:08X}\t{}\t{}\t{}\t{:x}\t{:04X}",
                note.rrv_identifier,
                bdb.name(item.name_id).unwrap_or_default(),
                item.effective_kind(bdb.field_kind(item.name_id)).label(),
                item.data().len(),
                Sha256::digest(item.data()),
                item.type_flags,
            );
        }
    }
    Ok(())
}

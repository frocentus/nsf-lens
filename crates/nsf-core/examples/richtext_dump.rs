//! One line per rich text item in the format of `scripts/richtext-oracle.ps1`,
//! except that text is given as hex of UTF-8. Usage: `richtext_dump FILE`.

use nsf_core::{walk_cd, Database, FieldKind, ITEM_PLACEHOLDER, ITEM_SEALED};
use sha2::{Digest, Sha256};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: richtext_dump FILE")?;
    let bytes = std::fs::read(path)?;
    let db = Database::open(&bytes)?;
    let Some(bdb) = db.bucket_descriptor_block()? else {
        return Ok(());
    };
    for note in &db.enumerate_notes()?.notes {
        for item in db.note_items_walk(note).items {
            if item.effective_kind(bdb.field_kind(item.name_id)) != FieldKind::RichText {
                continue;
            }
            // Notes does not list these empty items.
            if item.type_flags & ITEM_PLACEHOLDER != 0 {
                continue;
            }
            let walk = walk_cd(item.data());
            let mut hash = Sha256::new();
            let mut list = Vec::new();
            for r in &walk.records {
                hash.update(r.signature.to_le_bytes());
                hash.update((r.bytes.len() as u32).to_le_bytes());
                hash.update(r.bytes);
                list.push(format!("{:04X}:{}", r.signature, r.bytes.len()));
            }
            let text = nsf_core::parse_rich_text("", &[item.data()]).text;
            let text: String = text.bytes().map(|b| format!("{b:02x}")).collect();
            let state = match item.type_flags & ITEM_SEALED {
                0 => format!("{:04}", walk.unread),
                _ => "SEALED".into(),
            };
            println!(
                "{:08X}\t{}\t{state}\t{}\t{:x}\t{}\t{text}",
                note.rrv_identifier,
                bdb.name(item.name_id).unwrap_or_default(),
                walk.records.len(),
                hash.finalize(),
                list.join(" "),
            );
        }
    }
    Ok(())
}

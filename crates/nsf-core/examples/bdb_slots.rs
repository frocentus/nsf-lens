//! Print both Information2 BDB slots for a file.
//! `cargo run -p nsf-core --example bdb_slots -- <file>`

use nsf_core::{Bdb, Database};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: bdb_slots <file>")?;
    let bytes = std::fs::read(&path)?;
    let db = Database::open(&bytes)?;
    let info = db.info2()?;
    for (i, slot) in info.bdbs.iter().enumerate() {
        let off = slot.byte_offset();
        println!(
            "slot {} position_pages={} size={} byte_offset={off:?}",
            i, slot.position_pages, slot.size_bytes
        );
        if let Some(off) = off {
            if off as usize + 66 <= bytes.len() && bytes[off as usize..off as usize + 2] == [1, 0] {
                match Bdb::parse_modern(&bytes, off, slot.size_bytes) {
                    Ok(b) => {
                        println!(
                            "  write_count={} rrv={} unk_count={} empty_last={:?} names_tail={:?}",
                            b.write_count,
                            b.rrv_buckets.len(),
                            b.unk_names.len(),
                            b.unk_names.last(),
                            b.unk_names.iter().rev().take(4).collect::<Vec<_>>()
                        );
                    }
                    Err(e) => println!("  parse error: {e}"),
                }
            } else {
                println!("  empty/non-BDB");
            }
        }
    }
    Ok(())
}

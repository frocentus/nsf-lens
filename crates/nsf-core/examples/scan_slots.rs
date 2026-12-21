//! Scan all mapped summary-bucket slots for note headers, independent of RRV.
//! `cargo run -p nsf-core --example scan_slots -- <file> [objective-bucket-index]`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: scan_slots <file> [bucket-index]")?;
    let only: Option<usize> = std::env::args().nth(2).and_then(|s| s.parse().ok());
    let bytes = std::fs::read(&path)?;
    let db = nsf_core::Database::open(&bytes)?;
    let bytes = db.bytes();
    let offsets = db.summary_bucket_offsets()?;
    for (i, off) in offsets.iter().enumerate() {
        let idx = i + 1;
        if let Some(o) = only {
            if o != idx {
                continue;
            }
        }
        let Ok(bucket) = nsf_core::Bucket::parse(&bytes[*off as usize..], *off) else {
            println!("bucket {idx} @0x{off:X}: not a bucket");
            continue;
        };
        let h = bucket.header();
        println!(
            "bucket {} @0x{:X}: size={} slots={} footer={}",
            idx, off, h.size, h.number_of_slots, h.footer_size
        );
        for s in 1..=h.number_of_slots {
            match bucket.slot(s as u16) {
                Ok((v, abs)) if v.len() >= 64 && v[0..2] == [0x04, 0x00] => {
                    let id = u32::from_le_bytes(v[6..10].try_into().unwrap());
                    let class = u16::from_le_bytes(v[40..42].try_into().unwrap());
                    let n = u16::from_le_bytes(v[50..52].try_into().unwrap());
                    println!("  slot {s:>3} @0x{abs:X} len={} rrv=0x{id:08X} class=0x{class:04X} items={n}", v.len());
                }
                _ => {}
            }
        }
    }
    Ok(())
}

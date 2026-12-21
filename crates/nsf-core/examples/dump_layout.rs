//! Print summary-bucket offsets and inspect a chosen bucket.
//! `cargo run -p nsf-core --example dump_layout -- <file>`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: dump_layout <file>")?;
    let bytes = std::fs::read(&path)?;
    let db = nsf_core::Database::open(&bytes)?;
    let i = db.inspect();
    if let Some(bdb) = &i.bdb {
        println!("BDB RRV descriptors: {:#?}", bdb.rrv_buckets);
    }
    println!("summary bucket offsets:");
    match db.summary_bucket_offsets() {
        Ok(v) => {
            for (n, o) in v.iter().enumerate() {
                println!("  index {}: 0x{:X}", n + 1, o);
            }
        }
        Err(e) => println!("  ERROR: {e}"),
    }
    Ok(())
}

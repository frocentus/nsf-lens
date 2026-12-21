//! W1 nibble roundtrip helper: read an NSF, re-encode its decoded bucket
//! nibbles, optionally compare with the raw input or write a fresh copy.

use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        return Err("usage: reencode <source.nsf> <output.nsf> [forced-key-nibble 0..15]".into());
    }
    let source = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[2]);
    if output.exists() {
        return Err(format!("refusing to overwrite {}", output.display()).into());
    }
    let forced = args.get(3).and_then(|s| s.parse::<u8>().ok());
    if args.get(3).is_some() && forced.is_none() {
        return Err("forced key must be an integer nibble 0..=15".into());
    }
    let raw = fs::read(&source)?;
    let db = nsf_core::Database::open(&raw)?;
    let encoded = nsf_writer::reencode_nibble_layer(&db, forced)?;
    fs::write(&output, &encoded)?;
    let identical = encoded == raw;
    println!(
        "source_bytes={} output_bytes={} byte_identical={} forced_key={:?}",
        raw.len(),
        encoded.len(),
        identical,
        forced
    );
    Ok(())
}

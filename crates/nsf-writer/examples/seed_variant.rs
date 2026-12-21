//! W2a seed-based prototype: from a tiny Notes-created seed copy, produce a
//! fresh file with synthetic text and number values by W1 edits + nibble
//! re-encoding. It does not create a container from zero and never overwrites.

use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        return Err("usage: seed_variant <minimal1-seed.nsf> <new-output.nsf>".into());
    }
    let source = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[2]);
    if output.exists() {
        return Err(format!("refusing to overwrite {}", output.display()).into());
    }
    let original = fs::read(&source)?;
    let mut image = original.clone();
    let rrv = 0x8F6u32;
    for (field, value) in [
        ("TextA", "Test1"),
        ("TextE", "Synthetic"),
        ("TextF", "Testbearbeiter"),
    ] {
        let db = nsf_core::Database::open(&image)?;
        image = nsf_writer::edit_text_field_same_length(&db, rrv, field, value)?;
    }
    let db = nsf_core::Database::open(&image)?;
    image = nsf_writer::edit_number_field(&db, rrv, "NumberA", 42.0)?;
    let differing = original.iter().zip(&image).filter(|(a, b)| a != b).count();
    fs::write(&output, &image)?;
    println!(
        "seed_bytes={} output_bytes={} differing_bytes={}",
        original.len(),
        image.len(),
        differing
    );
    Ok(())
}

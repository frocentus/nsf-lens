//! W1 same-length in-memory text edit on a decoded image, re-encoded into a
//! new bytes buffer. Writes only a caller-supplied new output path.

use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 6 {
        return Err(
            "usage: edit_text <source.nsf> <output.nsf> <rrv-hex> <field> <new-ascii>".into(),
        );
    }
    let source = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[2]);
    if output.exists() {
        return Err(format!("refusing to overwrite {}", output.display()).into());
    }
    let rrv = u32::from_str_radix(args[3].trim_start_matches("0x"), 16)?;
    let raw = fs::read(&source)?;
    let db = nsf_core::Database::open(&raw)?;
    let edited = nsf_writer::edit_text_field_same_length(&db, rrv, &args[4], &args[5])?;
    fs::write(&output, &edited)?;
    println!(
        "wrote {} bytes (source {} bytes, changed_bytes={})",
        edited.len(),
        raw.len(),
        raw.iter().zip(&edited).filter(|(a, b)| a != b).count()
    );
    Ok(())
}

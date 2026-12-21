//! W2b seed-based generator: no source NSF argument. Expands the embedded
//! Notes-created minimal template, applies synthetic W1 edits in memory and
//! writes only a new output path.

use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 {
        return Err("usage: generate_minimal <new-output.nsf>".into());
    }
    let output = PathBuf::from(&args[1]);
    if output.exists() {
        return Err(format!("refusing to overwrite {}", output.display()).into());
    }
    let bytes = nsf_writer::synthetic_minimal_database()?;
    fs::write(&output, &bytes)?;
    println!("wrote {} bytes", bytes.len());
    Ok(())
}

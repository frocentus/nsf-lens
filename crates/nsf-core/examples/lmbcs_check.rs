//! Compares the LMBCS decoder and encoder with what Notes does.
//!
//! `lmbcs_check encode.tsv [strings.tsv]`; the files come from
//! `scripts/lmbcs-oracle.ps1` and `scripts/lmbcs-strings-oracle.ps1`.

use nsf_core::{decode_lmbcs, encode_lmbcs};

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("hex"))
        .collect()
}

fn check(what: &str, rows: impl Iterator<Item = (String, Vec<u8>)>) {
    let (mut total, mut decoded, mut encoded) = (0, 0, 0);
    let mut examples = Vec::new();
    for (text, lmbcs) in rows {
        total += 1;
        let read = decode_lmbcs(&lmbcs) == text;
        let wrote = encode_lmbcs(&text) == lmbcs;
        decoded += usize::from(read);
        encoded += usize::from(wrote);
        if !(read && wrote) && examples.len() < 8 {
            examples.push(format!(
                "{text:?} Notes {lmbcs:02x?} ours {:02x?}",
                encode_lmbcs(&text)
            ));
        }
    }
    println!("{what}: {total}, decoded alike {decoded}, encoded alike {encoded}");
    for e in examples {
        println!("  {e}");
    }
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let read = |p: String| std::fs::read_to_string(p);
    let characters = read(args.next().expect("encode.tsv path"))?;
    check(
        "characters",
        characters.lines().map(|l| {
            let mut f = l.trim_start_matches('\u{FEFF}').split('\t');
            let c = u32::from_str_radix(f.next().expect("character"), 16).expect("hex");
            let c = char::from_u32(c).expect("scalar");
            (c.to_string(), bytes(f.next().expect("bytes")))
        }),
    );
    if let Some(path) = args.next() {
        let strings = read(path)?;
        check(
            "strings",
            strings.lines().map(|l| {
                let (units, lmbcs) = l.split_once('\t').expect("two columns");
                let units: Vec<u16> = bytes(units)
                    .chunks_exact(2)
                    .map(|b| u16::from_be_bytes([b[0], b[1]]))
                    .collect();
                (String::from_utf16(&units).expect("UTF-16"), bytes(lmbcs))
            }),
        );
    }
    Ok(())
}

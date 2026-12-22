//! Compares the LMBCS decoder with a mapping dumped by `scripts/lmbcs-oracle.ps1`.
//!
//! `cargo run -p nsf-core --example lmbcs_check -- out/lmbcs/encode.tsv`

use std::collections::BTreeMap;

fn main() {
    let path = std::env::args().nth(1).expect("encode.tsv path");
    let text = std::fs::read_to_string(path).expect("read");
    let (mut ok, mut bad) = (0usize, BTreeMap::<u8, Vec<String>>::new());
    for line in text.lines() {
        let mut f = line.split('\t');
        let cp = u32::from_str_radix(f.next().unwrap(), 16).unwrap();
        let hex = f.next().unwrap();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let got = nsf_core::decode_lmbcs(&bytes);
        if got.chars().eq(char::from_u32(cp)) {
            ok += 1;
        } else {
            bad.entry(bytes[0])
                .or_default()
                .push(format!("U+{cp:04X}={hex}->{got:?}"));
        }
    }
    println!("matched {ok}");
    for (group, list) in bad {
        println!(
            "group {group:02X}: {} differ, e.g. {:?} .. {:?}",
            list.len(),
            &list[..list.len().min(4)],
            list.last()
        );
    }
}

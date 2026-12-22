//! Counts UNK entries without a name per database (developer probe).
use nsf_core::Database;

/// Header field +34, the u32 in front of the name text, and the bytes behind it.
fn text_sizes(bytes: &[u8], db: &Database) -> Option<(u32, u32, usize)> {
    let u32_at = |b: &[u8], p: usize| Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?));
    let info = db.info2().ok()?;
    let at = info.bdbs.iter().find_map(|s| {
        let off = usize::try_from(s.byte_offset()?).ok()?;
        (bytes.get(off..off + 2)? == [1, 0]).then_some(off)
    })?;
    let h = bytes.get(at..)?;
    let stored = u32_at(h, 14)? as usize;
    let body =
        nsf_core::decompress_cx_chain(h.get(66..stored - 12)?, u32_at(h, 6)? as usize).ok()?;
    let start = u32_at(h, 38)? as usize * 8 + u32_at(h, 26)? as usize * 10;
    Some((
        u32_at(h, 34)?,
        u32_at(&body, start)?,
        body.len() - start - 4,
    ))
}

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("read");
        let line = match Database::open(&bytes).and_then(|db| db.bucket_descriptor_block()) {
            Ok(Some(b)) => {
                let empty: Vec<usize> = (0..b.unk_names.len())
                    .filter(|&i| b.unk_names[i].is_empty())
                    .collect();
                format!("{} names, unnamed ids {empty:?}", b.unk_names.len())
            }
            Ok(None) => "no BDB".into(),
            Err(e) => format!("{e}"),
        };
        let sizes = Database::open(&bytes)
            .ok()
            .and_then(|db| text_sizes(&bytes, &db));
        println!("{path}: {line}; text size/prefix/available {sizes:?}");
    }
}

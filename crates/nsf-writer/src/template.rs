//! Self-contained minimal seed template for the seed-based generator.
//!
//! The template is a Notes-created one-document ODS-55 seed, compressed with a
//! tiny RLE format and stored as hex in `templates/minimal1.rle.hex`. It is not
//! a from-zero container serializer: its purpose is to make the seed-based
//! path reproducible from the crate alone, without an external notes.ini or
//! Notes COM at build/run time.

use nsf_core::{Database, Result};

/// RLE stream: `0xFF, value, u32le length` or `literal_len (1..127), bytes`.
const TEMPLATE_HEX: &str = include_str!("../templates/minimal1.rle.hex");

fn decode_hex(text: &str) -> Result<Vec<u8>> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() % 2 != 0 {
        return Err(nsf_core::Error::Unsupported {
            what: "minimal template hex",
            detail: "odd number of hex digits".into(),
        });
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for pair in clean.chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16);
        let lo = (pair[1] as char).to_digit(16);
        match (hi, lo) {
            (Some(h), Some(l)) => out.push(((h << 4) | l) as u8),
            _ => {
                return Err(nsf_core::Error::Unsupported {
                    what: "minimal template hex",
                    detail: "non-hex digit".into(),
                })
            }
        }
    }
    Ok(out)
}

/// Expand the embedded RLE stream into the 327,680-byte Notes-created seed.
pub fn embedded_seed_bytes() -> Result<Vec<u8>> {
    expand(TEMPLATE_HEX)
}

/// The same without any document, as created by Notes.
#[cfg(test)]
pub(crate) fn empty_seed_bytes() -> Result<Vec<u8>> {
    expand(include_str!("../templates/empty.rle.hex"))
}

/// A database without any contents, as created and opened by Notes. Only the
/// entry for the user who opened it is removed.
#[cfg(test)]
pub(crate) fn new_seed_bytes() -> Result<Vec<u8>> {
    expand(include_str!("../templates/new.rle.hex"))
}

fn expand(hex: &str) -> Result<Vec<u8>> {
    let packed = decode_hex(hex)?;
    let mut out = Vec::with_capacity(327_680);
    let mut i = 0usize;
    while i < packed.len() {
        let tag = packed[i];
        i += 1;
        if tag == 0xFF {
            if i + 5 > packed.len() {
                return Err(nsf_core::Error::Unsupported {
                    what: "minimal template RLE",
                    detail: "truncated repeat".into(),
                });
            }
            let value = packed[i];
            let len = u32::from_le_bytes(packed[i + 1..i + 5].try_into().unwrap()) as usize;
            if len == 0 {
                return Err(nsf_core::Error::Unsupported {
                    what: "minimal template RLE",
                    detail: "zero-length repeat".into(),
                });
            }
            out.extend(std::iter::repeat(value).take(len));
            i += 5;
        } else {
            let len = usize::from(tag);
            if len == 0 || i + len > packed.len() {
                return Err(nsf_core::Error::Unsupported {
                    what: "minimal template RLE",
                    detail: "invalid or truncated literal".into(),
                });
            }
            out.extend_from_slice(&packed[i..i + len]);
            i += len;
        }
    }
    if out.len() != 327_680 || out.len() % 512 != 0 {
        return Err(nsf_core::Error::Unsupported {
            what: "minimal template RLE",
            detail: format!("unexpected expanded length {}", out.len()),
        });
    }
    Ok(out)
}

/// Produce a fresh, in-memory synthetic one-document NSF from the embedded
/// Notes-created seed. No external seed file and no Notes COM call is needed at
/// generation time. The returned bytes are a seed-based artifact, not a
/// from-zero container.
pub fn synthetic_minimal_database() -> Result<Vec<u8>> {
    let mut image = embedded_seed_bytes()?;
    let rrv = 0x8F6u32;
    for (field, value) in [
        ("TextA", "Test1"),
        ("TextE", "Synthetic"),
        ("TextF", "Testbearbeiter"),
    ] {
        let db = Database::open(&image)?;
        image = crate::edit_text_field_same_length(&db, rrv, field, value)?;
    }
    let db = Database::open(&image)?;
    image = crate::edit_number_field(&db, rrv, "NumberA", 42.0)?;
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_seed_expands_and_parses() {
        let seed = embedded_seed_bytes().unwrap();
        assert_eq!(seed.len(), 327_680);
        let db = Database::open(&seed).unwrap();
        assert_eq!(db.enumerate_notes().unwrap().notes.len(), 1);
    }

    /// Encrypted databases that Notes made have a trailer of 0x81010000, and
    /// RRV and summary buckets of random bytes.
    #[test]
    fn unreadable_notes_are_an_error_and_not_an_empty_database() {
        use nsf_core::ContainerStatus::{OpaqueOrEncrypted, Readable};
        const TRAILER: usize = 520 + 120;
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let rrv_buckets = db.inspect().rrv_buckets;
        let summary_buckets = db.nibble_bucket_offsets().unwrap();
        assert!(!rrv_buckets.is_empty() && !summary_buckets.is_empty());
        let status = |file: &[u8]| {
            let db = Database::open(file).unwrap();
            let status = db.inspect().status;
            assert_eq!(db.enumerate_notes().is_err(), status == OpaqueOrEncrypted);
            status
        };
        let garble = |file: &mut [u8], offsets: &[u64]| {
            for &at in offsets {
                for (i, byte) in file[at as usize..][..4096].iter_mut().enumerate() {
                    *byte ^= (i * 31 + 0x5A) as u8 | 1;
                }
            }
        };

        // The trailer alone says nothing as long as notes can be read.
        let mut file = seed.clone();
        file[TRAILER..TRAILER + 4].copy_from_slice(&0x8101_0000u32.to_le_bytes());
        assert_eq!(status(&file), Readable);
        garble(&mut file, &rrv_buckets);
        garble(&mut file, &summary_buckets);
        assert_eq!(status(&file), OpaqueOrEncrypted);
        let db = Database::open(&file).unwrap();
        let fields = [("Form", crate::FieldValue::Text("X"))];
        assert!(crate::create_document(&db, &fields, crate::edit::now().unwrap()).is_err());

        // Without the trailer, the buckets show it.
        file[TRAILER..TRAILER + 4].fill(0);
        assert_eq!(status(&file), OpaqueOrEncrypted);

        // A new database has no notes either, but nothing is wrong with it.
        let empty = crate::create_database("", crate::edit::now().unwrap()).unwrap();
        assert_eq!(status(&empty), Readable);
    }

    #[test]
    fn synthetic_minimal_database_is_deterministic() {
        let a = synthetic_minimal_database().unwrap();
        let b = synthetic_minimal_database().unwrap();
        assert_eq!(a, b);
        let db = Database::open(&a).unwrap();
        let notes = db.enumerate_notes().unwrap();
        assert_eq!(notes.notes.len(), 1);
        let note = notes
            .notes
            .iter()
            .find(|n| n.rrv_identifier == 0x8F6)
            .unwrap();
        let bdb = db.bucket_descriptor_block().unwrap().unwrap();
        let fields = db.note_items_walk(note).items;
        let text = |name: &str| -> String {
            let id = bdb.unk_names.iter().position(|n| n == name).unwrap() as u16;
            let item = fields.iter().find(|i| i.name_id == id).unwrap();
            item.as_text()
        };
        assert_eq!(text("TextA"), "Test1");
        assert_eq!(text("TextE"), "Synthetic");
        assert_eq!(text("TextF"), "Testbearbeiter");
        let number_id = bdb.unk_names.iter().position(|n| n == "NumberA").unwrap() as u16;
        let number = fields.iter().find(|i| i.name_id == number_id).unwrap();
        assert_eq!(number.as_number(), Some(42.0));
    }

    /// The seed was written by Notes, so it is independent of our serializer.
    #[test]
    fn every_field_name_of_the_notes_seed_is_read() {
        let bytes = embedded_seed_bytes().unwrap();
        let db = nsf_core::Database::open(&bytes).unwrap();
        let bdb = db.bucket_descriptor_block().unwrap().unwrap();
        assert!(!bdb.unk_names.is_empty());
        assert!(
            bdb.unk_names.iter().all(|n| !n.is_empty()),
            "{:?}",
            bdb.unk_names
        );
    }
}

//! Field-level serializers for the first from-zero ODS-55 container layer.
//!
//! These functions mirror the parsers in `nsf-core::header` and
//! `nsf-core::superblock`. They are intentionally byte-oriented and put every
//! field at its documented offset; no NSF seed/template bytes are read here.

use nsf_core::{
    Bdb, DbHeader, Error, Info2, NoteHeader, Result, RrvBucketDescriptor, RrvBucketKind,
    RrvLocation, Superblock, Timedate,
};

fn put_u16(out: &mut [u8], offset: usize, value: u16) {
    out[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut [u8], offset: usize, value: u32) {
    out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_time(out: &mut [u8], offset: usize, value: Timedate) {
    put_u32(out, offset, value.inner_0);
    put_u32(out, offset + 4, value.inner_1);
}

/// Serialize the file header, DBINFO core fields and the Information2
/// extension into a zero-filled database-header-sized buffer.
///
/// The caller can pass a header parsed from any ODS source; fields outside the
/// parsed core and Information2 remain zero. Keeping this separate from the
/// allocation/body layers makes byte-for-byte comparisons against a real notes
/// header easy.
pub fn serialize_database_header(header: &DbHeader, info2: &Info2) -> Vec<u8> {
    let len = header.file_header.db_header_size as usize;
    let mut out = vec![0u8; len];
    out[0..2].copy_from_slice(&header.file_header.signature);
    put_u32(&mut out, 2, header.file_header.db_header_size);
    let d = 6usize;
    put_u32(&mut out, d, header.ods);
    put_time(&mut out, d + 4, header.database_id);
    put_u16(&mut out, d + 12, header.app_version);
    put_u32(&mut out, d + 14, header.non_data_rrv_position);
    put_u32(&mut out, d + 18, header.available_non_data_rrv_id);
    put_u16(&mut out, d + 22, header.available_non_data_rrv_count);
    put_u32(&mut out, d + 24, header.activity_log_offset);
    put_time(&mut out, d + 28, header.bucket_modification);
    put_u16(&mut out, d + 36, header.database_class);
    put_u16(&mut out, d + 38, header.database_flags);
    put_u32(&mut out, d + 40, header.bdb_size);
    put_u32(&mut out, d + 44, header.bdb_position);
    put_u16(&mut out, d + 48, header.bdt_size);
    put_u32(&mut out, d + 50, header.bdt_position);
    put_u16(&mut out, d + 54, header.bdt_bitmaps);
    put_u32(&mut out, d + 56, header.data_rrv_position);
    put_u32(&mut out, d + 60, header.first_data_rrv_id);
    put_u32(&mut out, d + 64, header.available_data_rrv_id);
    put_u16(&mut out, d + 68, header.available_data_rrv_count);
    put_u16(&mut out, d + 70, header.rrv_bucket_size);
    put_u16(&mut out, d + 72, header.summary_bucket_size);
    put_u16(&mut out, d + 74, header.bitmap_size);
    put_u16(&mut out, d + 76, header.allocation_granularity);
    put_u32(&mut out, d + 78, header.extension_granularity);
    put_u32(&mut out, d + 82, header.file_size_256);
    out[520..644].copy_from_slice(&serialize_info2(info2));
    out
}

/// Serialize the 124-byte Information2 block (file offset 520).
pub fn serialize_info2(info: &Info2) -> [u8; 124] {
    let mut b = [0u8; 124];
    put_time(&mut b, 0, info.last_fixup_time);
    put_u32(&mut b, 8, info.database_quota_limit);
    put_u32(&mut b, 12, info.database_quota_warn);
    put_time(&mut b, 16, info.unknown_time_1);
    put_time(&mut b, 24, info.unknown_time_2);
    put_time(&mut b, 32, info.object_store_replica_id);
    for (index, slot) in info.superblocks.iter().enumerate() {
        let off = 40 + index * 8;
        put_u32(&mut b, off, slot.position_pages);
        put_u32(&mut b, off + 4, slot.size_bytes);
    }
    put_u32(&mut b, 72, info.maximum_extension_granularity);
    put_u16(&mut b, 76, info.summary_bucket_granularity);
    put_u16(&mut b, 78, info.non_summary_bucket_granularity);
    put_u32(&mut b, 80, info.minimum_summary_bucket_size);
    put_u32(&mut b, 84, info.minimum_non_summary_bucket_size);
    put_u32(&mut b, 88, info.maximum_summary_bucket_size);
    put_u32(&mut b, 92, info.maximum_non_summary_bucket_size);
    put_u16(&mut b, 96, info.non_summary_append_size);
    put_u16(&mut b, 98, info.non_summary_append_factor);
    put_u16(&mut b, 100, info.summary_bucket_fill_factor);
    put_u16(&mut b, 102, info.non_summary_bucket_fill_factor);
    for (index, slot) in info.bdbs.iter().enumerate() {
        let off = 104 + index * 8;
        put_u32(&mut b, off, slot.size_bytes);
        put_u32(&mut b, off + 4, slot.position_pages);
    }
    put_u32(&mut b, 120, info.trailer);
    b
}

/// Serialize the 100-byte fixed part of a superblock. The variable CX body is
/// written separately by the upcoming body serializer.
pub fn serialize_superblock_header(s: &Superblock) -> [u8; 100] {
    let mut h = [0u8; 100];
    h[0..2].copy_from_slice(&nsf_core::SUPERBLOCK_SIGNATURE);
    put_time(&mut h, 2, s.modification_time);
    put_u32(&mut h, 10, s.uncompressed_size);
    put_u32(&mut h, 14, s.number_of_summary_buckets);
    put_u32(&mut h, 18, s.number_of_non_summary_buckets);
    put_u32(&mut h, 22, s.number_of_bitmaps);
    put_u32(&mut h, 26, s.rrv_bucket_size);
    put_u32(&mut h, 30, s.data_rrv_position);
    put_u32(&mut h, 34, s.rrv_identifier_low);
    put_u32(&mut h, 38, s.rrv_identifier_high);
    put_u32(&mut h, 42, s.bitmap_size);
    put_u32(&mut h, 46, s.data_note_identifier_table_size);
    put_u32(&mut h, 50, s.modified_note_log_size);
    put_u32(&mut h, 54, s.folder_directory_object_size);
    put_u16(&mut h, 58, s.flags);
    put_u32(&mut h, 60, s.write_count);
    put_u32(&mut h, 64, s.declared_size);
    put_u16(&mut h, 68, s.compression_type);
    put_u32(&mut h, 70, s.summary_descriptor_pages);
    put_u32(&mut h, 74, s.non_summary_descriptor_pages);
    put_u32(&mut h, 78, s.soft_deleted_entries);
    put_u16(&mut h, 82, s.shared_template_information_size);
    put_u16(&mut h, 86, s.number_of_form_names);
    put_u32(&mut h, 88, s.form_bitmap_size);
    h
}

/// The most bytes that one compressed segment of a superblock may stand for.
/// Notes wrote 62,862 and read 64,062, but not 65,262.
const MAX_SEGMENT: usize = 64_000;

/// Divide the body of a superblock into segments as Notes does: a block of the
/// trash that does not fit into the current one begins another.
fn segments<'a>(header: &Superblock, body: &'a [u8]) -> Result<Vec<&'a [u8]>> {
    if body.len() <= MAX_SEGMENT {
        return Ok(vec![body]);
    }
    let too_long = || Error::Unsupported {
        what: "superblock",
        detail: format!("{} bytes are more than Notes reads", body.len()),
    };
    let layout = nsf_core::SuperblockLayout::new(header, body.len())?;
    let blocks = layout.trash_blocks(body).ok_or_else(too_long)?;
    let ends = blocks.iter().map(|b| b.start).chain([body.len()]);
    let (mut out, mut start, mut end) = (Vec::new(), 0, 0);
    for next in ends {
        if next - start > MAX_SEGMENT && end > start {
            out.push(&body[start..end]);
            start = end;
        }
        end = next;
    }
    out.push(&body[start..]);
    if out.iter().any(|s| s.len() > MAX_SEGMENT) {
        return Err(too_long());
    }
    Ok(out)
}

/// Build one complete superblock block (header + run-compressed CX body +
/// footer with XOR-32 checksum) from an uncompressed body.
///
/// The caller is responsible for placing the returned bytes into a superblock
/// slot of at least the returned length. Footer time equals header modification
/// time; the reader accepts that and uses header time for freshness.
pub fn serialize_superblock(header: &Superblock, body: &[u8]) -> Result<Vec<u8>> {
    let mut h = *header;
    h.uncompressed_size = u32::try_from(body.len()).map_err(|_| Error::BadField {
        structure: "superblock serializer",
        offset: 0,
        field: "body length",
        detail: "exceeds u32".into(),
    })?;
    h.compression_type = 1;
    // The segments fill the space up to the footer. Notes rejects the
    // superblock as corrupt if an end mark or padding follows.
    let mut compressed = Vec::new();
    let mut checksum = 0u32;
    for segment in segments(&h, body)? {
        let stream = nsf_core::compress_cx(segment);
        compressed.extend_from_slice(&(stream.len() as u32).to_le_bytes());
        compressed.extend_from_slice(&stream);
        checksum ^= stream.len() as u32;
        for chunk in stream.chunks(4) {
            // The last word of every segment counts as if filled with zeros.
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            checksum ^= u32::from_le_bytes(word);
        }
    }
    let declared = 100usize
        .checked_add(compressed.len())
        .and_then(|v| v.checked_add(12))
        .ok_or_else(|| Error::BadField {
            structure: "superblock serializer",
            offset: 0,
            field: "declared size",
            detail: "overflow".into(),
        })?;
    h.declared_size = u32::try_from(declared).map_err(|_| Error::BadField {
        structure: "superblock serializer",
        offset: 0,
        field: "declared size",
        detail: "exceeds u32".into(),
    })?;
    let mut out = vec![0u8; declared];
    out[..100].copy_from_slice(&serialize_superblock_header(&h));
    out[100..100 + compressed.len()].copy_from_slice(&compressed);
    let footer = declared - 12;
    put_time(&mut out, footer, h.modification_time);
    put_u32(&mut out, footer + 8, checksum);
    Ok(out)
}

/// Serialize a modern RRV bucket (ODS >= 41). Unused slots are zero entries;
/// the reader treats both zero and the all-ones tombstone as empty. The
/// checksum is the XOR-32 of the complete entry area, which matches both RRV
/// buckets of the minimal seed.
pub fn serialize_rrv_bucket(
    initial_rrv_identifier: u32,
    locations: &[Option<RrvLocation>],
    size: usize,
) -> Result<Vec<u8>> {
    if size < 32 + 8 || (size - 32) % 8 != 0 {
        return Err(Error::BadField {
            structure: "RRV bucket serializer",
            offset: 0,
            field: "size",
            detail: format!("{size} is not 32 + n*8"),
        });
    }
    let slots = (size - 32) / 8;
    if locations.len() > slots {
        return Err(Error::BadField {
            structure: "RRV bucket serializer",
            offset: 0,
            field: "locations",
            detail: format!("{} locations do not fit {slots} slots", locations.len()),
        });
    }
    let mut out = vec![0u8; size];
    out[0] = nsf_core::RRV_SIGNATURE;
    out[1] = nsf_core::RRV_HEADER_LEN as u8;
    put_u32(&mut out, 6, initial_rrv_identifier);
    put_u16(&mut out, 16, 0x0100); // 256-byte block unit used by Notes buckets
    for slot in 0..slots {
        let (a, b) = match locations.get(slot).copied().flatten() {
            None => (0, 0),
            Some(RrvLocation::FilePosition {
                file_position_pages,
            }) => (file_position_pages, 0),
            Some(RrvLocation::BucketSlot {
                bucket_index,
                slot_index,
                nonsum,
            }) => {
                let high = nonsum & 0x00E0_0000;
                let low = nonsum & 0x001F_FFFF;
                (
                    0x8000_0000 | (bucket_index & 0x00FF_FFFF) | (high << 7),
                    (low << 11) | u32::from(slot_index & 0x07FF),
                )
            }
        };
        put_u32(&mut out, 32 + slot * 8, a);
        put_u32(&mut out, 36 + slot * 8, b);
    }
    let mut checksum = 0u32;
    for chunk in out[32..].chunks_exact(4) {
        checksum ^= u32::from_le_bytes(chunk.try_into().unwrap());
    }
    put_u32(&mut out, 18, checksum);
    Ok(out)
}

/// Serialize a modern BDB from the parsed `Bdb` model. The compressed body is
/// a literal-only CX chain; header fields not exposed by `Bdb` (timestamps/
/// checksum/reserved words) are zero. The returned vector is the stored BDB
/// block, starting at slot-relative offset 0 with `stored_size` bytes.
pub fn serialize_bdb(bdb: &Bdb) -> Result<Vec<u8>> {
    let n_rrv = bdb.rrv_buckets.len();
    let n_unk = bdb.unk_names.len();
    if n_rrv > 1 << 20 || n_unk > 1 << 20 {
        return Err(Error::BadField {
            structure: "BDB serializer",
            offset: 0,
            field: "counts",
            detail: "implausibly large RRV/UNK count".into(),
        });
    }
    let mut body = Vec::new();
    for RrvBucketDescriptor {
        kind,
        file_offset,
        initial_rrv_identifier,
    } in &bdb.rrv_buckets
    {
        let pages = file_offset >> 8;
        if pages > u64::from(0xFFFF_FFFE_u32) {
            return Err(Error::BadField {
                structure: "BDB serializer",
                offset: 0,
                field: "RRV bucket file offset",
                detail: format!("{file_offset} does not fit 31 page bits"),
            });
        }
        let raw = (pages as u32) | u32::from(*kind == RrvBucketKind::NonData);
        body.extend_from_slice(&raw.to_le_bytes());
        body.extend_from_slice(&initial_rrv_identifier.to_le_bytes());
    }
    let mut text = Vec::new();
    let mut entries = Vec::with_capacity(n_unk * 10);
    for (index, name) in bdb.unk_names.iter().enumerate() {
        if !name.is_ascii() {
            return Err(Error::Unsupported {
                what: "BDB serializer",
                detail: "non-ASCII field names need an LMBCS encoder".into(),
            });
        }
        let bytes = name.as_bytes();
        if bytes.len() > u16::MAX as usize || text.len() > u32::MAX as usize {
            return Err(Error::BadField {
                structure: "BDB serializer",
                offset: 0,
                field: "UNK names",
                detail: "name or text table too large".into(),
            });
        }
        entries.extend_from_slice(&(text.len() as u32).to_le_bytes());
        entries.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        entries.push(bdb.unk_type_bytes.get(index).copied().unwrap_or(0));
        entries.push(bdb.unk_class_bytes.get(index).copied().unwrap_or(0));
        entries.extend_from_slice(&[0u8, 0u8]);
        text.extend_from_slice(bytes);
    }
    // Notes stores the name text length twice: in the header and as a prefix
    // in front of the text. Neither value includes the four prefix bytes.
    let unk_text_size = text.len();
    body.extend_from_slice(&entries);
    body.extend_from_slice(&(text.len() as u32).to_le_bytes());
    body.extend_from_slice(&text);
    let uncompressed_size = body.len();
    let compressed = nsf_core::compress_cx_chain_literals(&body);
    let stored_size = 66 + compressed.len() + 12;
    if stored_size < 66 + 12 + 4 || stored_size > u32::MAX as usize {
        return Err(Error::BadField {
            structure: "BDB serializer",
            offset: 0,
            field: "stored size",
            detail: format!("{stored_size} is invalid"),
        });
    }
    let mut out = vec![0u8; stored_size];
    out[0..2].copy_from_slice(&[0x01, 0x00]);
    put_u16(&mut out, 2, 2);
    put_u16(&mut out, 4, 1);
    put_u32(&mut out, 6, uncompressed_size as u32);
    put_u32(&mut out, 10, bdb.write_count);
    put_u32(&mut out, 14, stored_size as u32);
    put_u32(&mut out, 26, n_unk as u32);
    put_u32(&mut out, 30, 1); // blocks of name text
    put_u32(&mut out, 34, unk_text_size as u32);
    put_u32(&mut out, 38, n_rrv as u32);
    out[66..66 + compressed.len()].copy_from_slice(&compressed);
    Ok(out)
}

/// Serialize a modern note header (64-byte compact or 100-byte full form)
/// from the parsed `NoteHeader` model. Unknown gap/reserved bytes are zero.
pub fn serialize_note_header(h: &NoteHeader) -> Result<Vec<u8>> {
    let len = h.header_len as usize;
    if len != 64 && len != 100 {
        return Err(Error::BadField {
            structure: "note header serializer",
            offset: 0,
            field: "header length",
            detail: format!("{len} is not 64 or 100"),
        });
    }
    let mut out = vec![0u8; len];
    out[0..2].copy_from_slice(&nsf_core::NOTE_SIGNATURE);
    put_u32(&mut out, 2, h.size);
    put_u32(&mut out, 6, h.rrv_identifier);
    put_time(&mut out, 10, h.file_identifier);
    put_time(&mut out, 18, h.note_identifier);
    put_u32(&mut out, 26, h.sequence_number);
    put_time(&mut out, 30, h.sequence_time);
    put_u16(&mut out, 38, h.status_flags);
    put_u16(&mut out, 40, h.note_class.0);
    put_time(&mut out, 42, h.modification_time);
    put_u16(&mut out, 50, h.number_of_note_items);
    put_u16(&mut out, 54, h.number_of_responses);
    put_u32(&mut out, 56, h.non_summary_data_identifier);
    put_u32(&mut out, 60, h.non_summary_data_size);
    if len == 100 {
        put_time(&mut out, 64, h.access_time.unwrap_or_default());
        put_time(&mut out, 72, h.added_to_file.unwrap_or_default());
        put_u32(&mut out, 80, h.parent_note_identifier.unwrap_or(0));
        put_u32(&mut out, 86, h.folder_reference_count.unwrap_or(0));
        put_u32(&mut out, 94, h.folder_note_identifier.unwrap_or(0));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;
    use nsf_core::Database;

    #[test]
    fn database_header_and_info2_roundtrip_through_parser() {
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let info = db.info2().unwrap();
        let serialized = serialize_database_header(db.header(), &info);
        assert_eq!(Database::open(&serialized).unwrap().header(), db.header());
        assert_eq!(Info2::parse_at(&serialized).unwrap(), info);
        // A byte-for-byte comparison with the seed still differs in 53 bytes:
        // Notes persists additional DBINFO extension fields beyond the 128
        // core bytes parsed by nsf-core. This serializer deliberately models
        // the parser-known fields first; the unmodelled bytes are not
        // written here and must not be silently copied from the template.
        let raw = &seed[..serialized.len()];
        let unmodelled = raw.iter().zip(&serialized).filter(|(a, b)| a != b).count();
        assert_eq!(unmodelled, 53);
    }

    #[test]
    fn superblock_header_roundtrips_through_parser() {
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let fresh_copy = db.inspect().freshest_superblock.unwrap();
        let fresh = fresh_copy.header;
        let serialized = serialize_superblock_header(&fresh);
        assert_eq!(Superblock::parse(&serialized).unwrap(), fresh);
        let offset = fresh_copy.file_offset as usize;
        let differing: Vec<(usize, u8, u8)> = seed[offset..offset + 100]
            .iter()
            .zip(&serialized)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, (a, b))| (i, *a, *b))
            .collect();
        assert_eq!(
            differing.len(),
            0,
            "superblock header has extra bytes beyond modelled fields: {differing:?}"
        );
    }

    #[test]
    fn rrv_bucket_serializer_reproduces_notes_buckets() {
        use nsf_core::{RrvBucketHeader, RrvIter, RrvLocation};
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let size = db.header().rrv_bucket_size as usize;
        for offset in db.inspect().rrv_buckets {
            let off = offset as usize;
            let original = &seed[off..off + size];
            let (header, iter) = RrvIter::new(original, offset).unwrap();
            let slots = (size - 32) / 8;
            let mut locations: Vec<Option<RrvLocation>> = vec![None; slots];
            for entry in iter {
                let index = entry
                    .rrv_identifier
                    .wrapping_sub(header.initial_rrv_identifier)
                    as usize
                    / 4;
                locations[index] = Some(entry.location);
            }
            let serialized =
                serialize_rrv_bucket(header.initial_rrv_identifier, &locations, size).unwrap();
            // Tombstoned slots vs zero-filled unused slots are both logically
            // empty but differ in raw bytes. Compare the parsed entries and the
            // recomputed checksum instead of raw template equality.
            let reparsed_header = RrvBucketHeader::parse(&serialized, offset).unwrap();
            assert_eq!(
                reparsed_header.initial_rrv_identifier,
                header.initial_rrv_identifier
            );
            let (_, reparsed_iter) = RrvIter::new(&serialized, offset).unwrap();
            let got: Vec<_> = reparsed_iter.collect();
            let (_, original_iter) = RrvIter::new(original, offset).unwrap();
            let expected: Vec<_> = original_iter.collect();
            assert_eq!(got, expected, "RRV bucket at {offset}");
        }
    }

    #[test]
    fn bdb_serializer_roundtrips_through_modern_parser() {
        use nsf_core::Bdb;
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let bdb = db.bucket_descriptor_block().unwrap().unwrap();
        let serialized = serialize_bdb(&bdb).unwrap();
        let reparsed =
            Bdb::parse_modern(&serialized, 0, u32::try_from(serialized.len()).unwrap()).unwrap();
        assert_eq!(reparsed, bdb);
        assert!(
            serialized.len() < 4096,
            "literal CX BDB must fit its 4096-byte slot"
        );
    }

    #[test]
    fn superblock_block_roundtrips_through_reader_parser_and_cx() {
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let copy = db.freshest_superblock().unwrap().unwrap();
        let body = db.superblock_body(&copy).unwrap();
        let block = serialize_superblock(&copy.header, &body).unwrap();
        let parsed = Superblock::parse(&block).unwrap();
        assert_eq!(parsed.uncompressed_size, body.len() as u32);
        assert_eq!(parsed.compression_type, 1);
        assert_eq!(parsed.declared_size as usize, block.len());
        let region = &block[100..block.len() - 12];
        let roundtrip = nsf_core::decompress_cx_chain(region, body.len()).unwrap();
        assert_eq!(roundtrip, body);
        let footer = nsf_core::SuperblockFooter::parse(&block[block.len() - 12..]).unwrap();
        let mut checksum = 0u32;
        for (i, &b) in region.iter().enumerate() {
            checksum ^= u32::from(b) << (8 * (i % 4));
        }
        assert_eq!(footer.checksum, checksum);
    }

    #[test]
    fn note_header_serializer_roundtrips_through_parser() {
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        assert!(!notes.is_empty());
        for note in notes.iter().take(3) {
            let bytes = serialize_note_header(&note.header).unwrap();
            let reparsed = NoteHeader::parse_modern(&bytes).unwrap();
            assert_eq!(reparsed, note.header);
        }
    }
}

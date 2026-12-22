//! Superblock header and footer (100 + body + 12 bytes).

use crate::reader::{slice, u16_at, u32_at};
use crate::time::Timedate;
use crate::{Error, Result};

pub const SUPERBLOCK_SIGNATURE: [u8; 2] = [0x0E, 0x00];
pub const SUPERBLOCK_HEADER_LEN: usize = 100;
pub const SUPERBLOCK_FOOTER_LEN: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Superblock {
    pub modification_time: Timedate,
    pub uncompressed_size: u32,
    pub number_of_summary_buckets: u32,
    pub number_of_non_summary_buckets: u32,
    pub number_of_bitmaps: u32,
    pub rrv_bucket_size: u32,
    pub data_rrv_position: u32,
    pub rrv_identifier_low: u32,
    pub rrv_identifier_high: u32,
    pub bitmap_size: u32,
    pub data_note_identifier_table_size: u32,
    pub modified_note_log_size: u32,
    pub folder_directory_object_size: u32,
    pub flags: u16,
    pub write_count: u32,
    pub declared_size: u32,
    pub compression_type: u16,
    pub summary_descriptor_pages: u32,
    pub non_summary_descriptor_pages: u32,
    pub soft_deleted_entries: u32,
    pub shared_template_information_size: u16,
    pub number_of_form_names: u16,
    pub form_bitmap_size: u32,
}

impl Superblock {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let h = slice(bytes, 0, SUPERBLOCK_HEADER_LEN, "superblock header")?;
        if h[0..2] != SUPERBLOCK_SIGNATURE {
            return Err(Error::BadSignature {
                structure: "superblock header",
                offset: 0,
                expected: SUPERBLOCK_SIGNATURE,
                found: [h[0], h[1]],
            });
        }
        Ok(Self {
            modification_time: Timedate::from_bytes(&h[2..10])?,
            uncompressed_size: u32_at(h, 10),
            number_of_summary_buckets: u32_at(h, 14),
            number_of_non_summary_buckets: u32_at(h, 18),
            number_of_bitmaps: u32_at(h, 22),
            rrv_bucket_size: u32_at(h, 26),
            data_rrv_position: u32_at(h, 30),
            rrv_identifier_low: u32_at(h, 34),
            rrv_identifier_high: u32_at(h, 38),
            bitmap_size: u32_at(h, 42),
            data_note_identifier_table_size: u32_at(h, 46),
            modified_note_log_size: u32_at(h, 50),
            folder_directory_object_size: u32_at(h, 54),
            flags: u16_at(h, 58),
            write_count: u32_at(h, 60),
            declared_size: u32_at(h, 64),
            compression_type: u16_at(h, 68),
            summary_descriptor_pages: u32_at(h, 70),
            non_summary_descriptor_pages: u32_at(h, 74),
            soft_deleted_entries: u32_at(h, 78),
            shared_template_information_size: u16_at(h, 82),
            number_of_form_names: u16_at(h, 86),
            form_bitmap_size: u32_at(h, 88),
        })
    }
}

/// A 14-byte summary-bucket descriptor in a superblock descriptor page:
/// file position in 256-byte pages, modification time, and the largest and
/// second-largest free-space byte counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct SummaryBucketDescriptor {
    pub file_position_pages: u32,
    pub modification_time: Timedate,
    pub largest_free_bytes: u8,
    pub second_largest_free_bytes: u8,
}

impl SummaryBucketDescriptor {
    pub const LEN: usize = 14;

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < Self::LEN {
            return Err(Error::TooShort {
                structure: "summary bucket descriptor",
                offset: 0,
                needed: Self::LEN,
                available: bytes.len(),
            });
        }
        Ok(Self {
            file_position_pages: u32_at(bytes, 0),
            modification_time: Timedate::from_bytes(&bytes[4..12])?,
            largest_free_bytes: bytes[12],
            second_largest_free_bytes: bytes[13],
        })
    }
}

/// Candidate body offset of an allocation-bitmap-like region in
/// Notes-14.5/ODS-55 C-API-written superblocks.
///
/// A systematic fresh-database matrix showed that the earlier `0x2032`
/// candidate tracks note/object count (and is not an allocation map). This
/// `0x30B0` window instead grows its zero-bit prefix with text volume (427,
/// 459, 523 and 643 zero bits for 5/2000/5000/20000-byte text) while staying
/// unchanged for extra equally-sized notes. The semantics `0 = allocated,
/// 1 = free` and the bit-to-file-block mapping are still an experimental
/// candidate, not a confirmed on-disk rule.
pub const ALLOCATION_BITMAP_BODY_OFFSET: usize = 0x30B0;
pub const ALLOCATION_BITMAP_BYTES: usize = 2048;

#[derive(Debug, Clone, Copy)]
pub struct AllocationBitmap<'a> {
    bytes: &'a [u8],
}

impl<'a> AllocationBitmap<'a> {
    pub fn parse(body: &'a [u8]) -> Result<Self> {
        let end = ALLOCATION_BITMAP_BODY_OFFSET + ALLOCATION_BITMAP_BYTES;
        let bytes = body
            .get(ALLOCATION_BITMAP_BODY_OFFSET..end)
            .ok_or(Error::TooShort {
                structure: "allocation bitmap",
                offset: 0,
                needed: end,
                available: body.len(),
            })?;
        Ok(Self { bytes })
    }

    pub fn is_allocated(&self, block_index: u32) -> Option<bool> {
        let block = usize::try_from(block_index).ok()?;
        let byte = *self.bytes.get(block / 8)?;
        Some(((byte >> (block % 8)) & 1) == 0)
    }

    pub fn allocated_count(&self) -> usize {
        self.bytes.iter().map(|b| 8 - b.count_ones() as usize).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct SuperblockFooter {
    pub modification_time: Timedate,
    pub checksum: u32,
}

impl SuperblockFooter {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let b = slice(bytes, 0, SUPERBLOCK_FOOTER_LEN, "superblock footer")?;
        Ok(Self {
            modification_time: Timedate::from_bytes(&b[0..8])?,
            checksum: u32_at(b, 8),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct SuperblockCopy {
    pub slot: usize,
    pub file_offset: u64,
    pub header: Superblock,
}

/// Select the copy with the greatest (Julian day, centiseconds) key. Ties keep
/// the later slot, matching `max_by_key`'s behaviour in the baseline.
pub fn select_freshest(copies: &[SuperblockCopy]) -> Option<SuperblockCopy> {
    copies
        .iter()
        .max_by_key(|c| c.header.modification_time.sort_key())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_bitmap_uses_zero_for_allocated_and_one_for_free() {
        let mut body = vec![0u8; ALLOCATION_BITMAP_BODY_OFFSET + ALLOCATION_BITMAP_BYTES];
        body[ALLOCATION_BITMAP_BODY_OFFSET] = 0b0000_0001;
        let bitmap = AllocationBitmap::parse(&body).unwrap();
        assert!(!bitmap.is_allocated(0).unwrap()); // one bit = free
        assert!(bitmap.is_allocated(1).unwrap()); // zero bit = allocated
        assert_eq!(bitmap.allocated_count(), 16_384 - 1);
        assert!(AllocationBitmap::parse(&body[..body.len() - 1]).is_err());
    }
}

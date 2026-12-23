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

const SUMMARY_PAGE_ENTRY_LEN: usize = 14;
const SUMMARY_PAGE_LEN: usize = 8192;
const NON_SUMMARY_MAP_LEN: usize = 8198;
const BITMAP_DESCRIPTOR_LEN: usize = 20;
/// Number of blocks, and the header of the first one.
pub const TRASH_HEADER_LEN: usize = 4 + TRASH_BLOCK_HEADER_LEN;
pub const TRASH_ENTRY_LEN: usize = 24;
/// Number of entries, and with several blocks a note ID.
const TRASH_BLOCK_HEADER_LEN: usize = 8;
/// Place of the note ID in an entry.
const TRASH_NOTE: usize = 8;

/// Length of a page of the summary bucket map in the file.
pub const SUMMARY_MAP_PAGE_LEN: usize = SUMMARY_PAGE_LEN;

/// Decode the nibble layer of a map page outside the superblock, or encode it
/// with the given key.
///
/// From byte 40 on, the first byte of every 512 has the same low nibble, which
/// changes with every write. Notes refuses a page where they differ. The
/// original nibbles are kept at 0x16.
pub fn swap_map_page_nibbles(page: &mut [u8; SUMMARY_MAP_PAGE_LEN], key: Option<u8>) {
    for sector in 0..SUMMARY_MAP_PAGE_LEN / 512 {
        let (at, shift) = (0x16 + sector / 2, 4 * (1 - sector % 2));
        let first = 40 + sector * 512;
        if let Some(key) = key {
            page[at] = page[at] & !(0xF << shift) | (page[first] & 0xF) << shift;
            page[first] = page[first] & 0xF0 | key & 0xF;
        } else {
            page[first] = page[first] & 0xF0 | (page[at] >> shift) & 0xF;
        }
    }
}

/// Where the parts of an uncompressed superblock body start.
///
/// The bucket maps come first, then one descriptor per allocation bitmap, the
/// newest data RRV bucket, the last allocation bitmap and three tables. Their
/// sizes from the header must add up to the body, or the layout is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuperblockLayout {
    pub bitmap_descriptors: std::ops::Range<usize>,
    /// The current state of the RRV bucket at `data_rrv_position`; empty if the
    /// superblock holds none. The bucket in the file can be out of date.
    pub rrv_bucket: std::ops::Range<usize>,
    pub bitmap: std::ops::Range<usize>,
    /// Ring buffer of the latest changed notes, which views are updated from.
    pub modified_note_log: std::ops::Range<usize>,
    /// List of the folders; empty if the database never had one.
    pub folder_directory: std::ops::Range<usize>,
    /// Header and one entry for each note in the trash; empty if there is none.
    pub trash: std::ops::Range<usize>,
}

impl SuperblockLayout {
    pub fn new(header: &Superblock, body_len: usize) -> Result<Self> {
        // Every map page has an entry, only the last page itself is in here.
        let pages = header.summary_descriptor_pages as usize;
        let maps = pages.saturating_mul(SUMMARY_PAGE_ENTRY_LEN)
            + SUMMARY_PAGE_LEN * usize::from(pages > 0)
            + NON_SUMMARY_MAP_LEN * usize::from(header.non_summary_descriptor_pages > 0);
        let descriptors = maps.saturating_add(
            (header.number_of_bitmaps as usize).saturating_mul(BITMAP_DESCRIPTOR_LEN),
        );
        let rrv = descriptors.saturating_add(header.rrv_bucket_size as usize);
        let bitmap = rrv.saturating_add(header.bitmap_size as usize);
        let log = bitmap.saturating_add(header.data_note_identifier_table_size as usize);
        let log_end = log.saturating_add(header.modified_note_log_size as usize);
        let folders_end = log_end.saturating_add(header.folder_directory_object_size as usize);
        let trash = match header.soft_deleted_entries as usize {
            0 => 0,
            n => {
                let entries = n
                    .saturating_mul(TRASH_ENTRY_LEN)
                    .saturating_add(TRASH_HEADER_LEN);
                // A long list has several blocks, whose number is in the body.
                let more = body_len.saturating_sub(folders_end).saturating_sub(entries);
                let blocks = (more / TRASH_BLOCK_HEADER_LEN).min(n - 1);
                entries.saturating_add(blocks * TRASH_BLOCK_HEADER_LEN)
            }
        };
        let end = folders_end.saturating_add(trash);
        if end != body_len {
            return Err(Error::BadField {
                structure: "superblock body",
                offset: 0,
                field: "part sizes",
                detail: format!("add up to {end} bytes, the body has {body_len}"),
            });
        }
        Ok(Self {
            bitmap_descriptors: maps..descriptors,
            rrv_bucket: descriptors..rrv,
            bitmap: rrv..bitmap,
            modified_note_log: log..log_end,
            folder_directory: log_end..folders_end,
            trash: folders_end..end,
        })
    }

    /// Where the entries of each block of the trash are in the body; `None` if
    /// the list is damaged.
    pub fn trash_blocks(&self, body: &[u8]) -> Option<Vec<std::ops::Range<usize>>> {
        let list = body.get(..self.trash.end)?;
        let mut blocks = Vec::new();
        if self.trash.is_empty() {
            return Some(blocks);
        }
        let mut at = self.trash.start + 4;
        for _ in 0..u32_at(list, self.trash.start) {
            let start = at + TRASH_BLOCK_HEADER_LEN;
            let count = u32_at(list.get(at..start)?, 0) as usize;
            at = start.checked_add(count.checked_mul(TRASH_ENTRY_LEN)?)?;
            list.get(start..at)?;
            blocks.push(start..at);
        }
        (at == list.len()).then_some(blocks)
    }

    /// IDs of the notes in the trash; `None` if the list is damaged.
    pub fn notes_in_trash(&self, body: &[u8]) -> Option<Vec<u32>> {
        let blocks = self.trash_blocks(body)?.into_iter();
        let entries = blocks.flat_map(|b| body[b].chunks_exact(TRASH_ENTRY_LEN));
        Some(entries.map(|e| u32_at(e, TRASH_NOTE)).collect())
    }

    /// File offsets of the allocation bitmaps. The last one has a current copy
    /// in the body.
    pub fn bitmap_offsets(&self, body: &[u8]) -> Vec<u64> {
        body.get(self.bitmap_descriptors.clone())
            .unwrap_or_default()
            .chunks_exact(BITMAP_DESCRIPTOR_LEN)
            .map(|d| u64::from(u32_at(d, 0)) << 8)
            .collect()
    }
}

/// Which 256-byte pages of the file are in use: one bit per page, lowest bit
/// first, set for a free page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllocationMap {
    pub(crate) bits: Vec<u8>,
}

impl AllocationMap {
    /// `None` for a page that no bitmap covers.
    pub fn is_allocated(&self, page: u64) -> Option<bool> {
        let byte = self.bits.get(usize::try_from(page / 8).ok()?)?;
        Some(byte >> (page % 8) & 1 == 0)
    }

    /// All bitmaps in file order, as they are stored.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bits
    }

    /// Number of pages the bitmaps cover.
    pub fn pages(&self) -> u64 {
        self.bits.len() as u64 * 8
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

/// Select the current copy: the one with the highest write count, as Notes does.
/// The times are no help, because in a new database the older copy can have the
/// later one.
pub fn select_freshest(copies: &[SuperblockCopy]) -> Option<SuperblockCopy> {
    copies
        .iter()
        .max_by_key(|c| (c.header.write_count, c.header.modification_time.sort_key()))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_map_uses_zero_for_allocated_and_one_for_free() {
        let map = AllocationMap {
            bits: vec![0b0000_0001, 0b1000_0000],
        };
        assert_eq!(map.is_allocated(0), Some(false));
        assert_eq!(map.is_allocated(1), Some(true));
        assert_eq!(map.is_allocated(14), Some(true));
        assert_eq!(map.is_allocated(15), Some(false));
        assert_eq!(map.is_allocated(16), None);
        assert_eq!(map.pages(), 16);
    }

    #[test]
    fn write_count_decides_between_copies() {
        let mut raw = vec![0u8; SUPERBLOCK_HEADER_LEN];
        raw[..2].copy_from_slice(&SUPERBLOCK_SIGNATURE);
        let copy = |slot, day: u32, write_count| {
            let mut header = Superblock::parse(&raw).unwrap();
            header.modification_time.inner_1 = 0xC100_0000 | day;
            header.write_count = write_count;
            SuperblockCopy {
                slot,
                file_offset: 0x800 * slot as u64,
                header,
            }
        };
        let slot = |copies: &[_]| select_freshest(copies).map(|c| c.slot);
        let day = 0x25_8ED5;
        assert_eq!(slot(&[copy(0, day, 41), copy(1, day, 39)]), Some(0));
        assert_eq!(slot(&[copy(0, day, 39), copy(1, day, 41)]), Some(1));
        assert_eq!(slot(&[copy(0, day + 1, 3), copy(1, day, 41)]), Some(1));
        assert_eq!(slot(&[copy(0, day + 1, 41), copy(1, day, 41)]), Some(0));
        assert_eq!(slot(&[]), None);
    }

    #[test]
    fn layout_must_account_for_the_whole_body() {
        let mut raw = vec![0u8; SUPERBLOCK_HEADER_LEN];
        raw[..2].copy_from_slice(&SUPERBLOCK_SIGNATURE);
        for (at, v) in [(22, 1u32), (26, 4096), (42, 4096), (46, 18), (70, 1)] {
            raw[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let mut header = Superblock::parse(&raw).unwrap();
        let layout = SuperblockLayout::new(&header, 16_436).unwrap();
        assert_eq!(layout.rrv_bucket, 8226..12_322);
        assert_eq!(layout.bitmap, 12_322..16_418);
        assert_eq!(layout.folder_directory, 16_436..16_436);
        let mut body = vec![0u8; 16_436];
        body[8206] = 7;
        assert_eq!(layout.bitmap_offsets(&body), [0x700]);
        assert!(SuperblockLayout::new(&header, 16_437).is_err());
        header.soft_deleted_entries = 2;
        let layout = SuperblockLayout::new(&header, 16_496).unwrap();
        assert_eq!(layout.trash, 16_436..16_496);
        // Three notes in two blocks.
        header.soft_deleted_entries = 3;
        assert!(SuperblockLayout::new(&header, 16_519).is_err());
        let layout = SuperblockLayout::new(&header, 16_528).unwrap();
        let mut body = vec![0u8; 16_528];
        for (at, value) in [(0, 2u32), (4, 2), (20, 5), (44, 9), (60, 1), (76, 13)] {
            body[16_436 + at..][..4].copy_from_slice(&value.to_le_bytes());
        }
        assert_eq!(layout.notes_in_trash(&body), Some(vec![5, 9, 13]));
        assert_eq!(
            layout.trash_blocks(&body).unwrap(),
            [16_448..16_496, 16_504..16_528]
        );
        for (at, value) in [(0, 1u8), (0, 3), (4, 4), (60, 0), (63, 0xFF)] {
            let mut damaged = body.clone();
            damaged[16_436 + at] = value;
            assert_eq!(layout.notes_in_trash(&damaged), None);
        }
        header.soft_deleted_entries = u32::MAX;
        assert!(SuperblockLayout::new(&header, 16_436).is_err());
        header.soft_deleted_entries = 0;
        header.number_of_bitmaps = u32::MAX;
        header.bitmap_size = u32::MAX;
        assert!(SuperblockLayout::new(&header, 16_436).is_err());
    }
}

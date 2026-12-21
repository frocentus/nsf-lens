//! Record Relocation Vector buckets (modern and pre-Notes-5).

use crate::reader::u32_at;
use crate::{Error, Result};

pub const RRV_SIGNATURE: u8 = 0x06;
pub const RRV_HEADER_LEN: usize = 32;
pub const RRV_ENTRY_LEN: usize = 8;
pub const LEGACY_RRV_HEADER_LEN: usize = 10;
pub const LEGACY_RRV_ENTRY_LEN: usize = 4;
const FILE_POSITION_EMPTY_ALT: u32 = 0x7FFF_FFFF;
const BUCKET_INDEX_EMPTY_ALT: u32 = 0x00FF_FFFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct RrvBucketHeader {
    pub header_size: u8,
    pub initial_rrv_identifier: u32,
    pub stored_checksum: u32,
}

impl RrvBucketHeader {
    pub fn parse(buf: &[u8], file_offset: u64) -> Result<Self> {
        if buf.len() < RRV_HEADER_LEN {
            return Err(Error::TooShort {
                structure: "RRV bucket header",
                offset: file_offset,
                needed: RRV_HEADER_LEN,
                available: buf.len(),
            });
        }
        if buf[0] != RRV_SIGNATURE {
            return Err(Error::BadSignature {
                structure: "RRV bucket",
                offset: file_offset,
                expected: [RRV_SIGNATURE, 0x20],
                found: [buf[0], buf[1]],
            });
        }
        if buf[1] as usize != RRV_HEADER_LEN {
            return Err(Error::BadField {
                structure: "RRV bucket",
                offset: file_offset + 1,
                field: "header size",
                detail: format!("{} (expected 32)", buf[1]),
            });
        }
        Ok(Self {
            header_size: buf[1],
            initial_rrv_identifier: u32_at(buf, 6),
            stored_checksum: u32_at(buf, 18),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RrvLocation {
    BucketSlot {
        bucket_index: u32,
        slot_index: u16,
        nonsum: u32,
    },
    FilePosition {
        file_position_pages: u32,
    },
}

impl RrvLocation {
    pub fn file_byte_offset(&self) -> Option<u64> {
        match self {
            RrvLocation::FilePosition {
                file_position_pages,
            } => Some(u64::from(*file_position_pages) << 8),
            RrvLocation::BucketSlot { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct RrvEntry {
    pub rrv_identifier: u32,
    pub location: RrvLocation,
}

pub struct RrvIter<'a> {
    next_id: u32,
    remaining: &'a [u8],
}

impl<'a> RrvIter<'a> {
    pub fn new(bucket: &'a [u8], file_offset: u64) -> Result<(RrvBucketHeader, Self)> {
        let header = RrvBucketHeader::parse(bucket, file_offset)?;
        Ok((
            header,
            Self {
                next_id: header.initial_rrv_identifier,
                remaining: &bucket[RRV_HEADER_LEN..],
            },
        ))
    }
}

impl Iterator for RrvIter<'_> {
    type Item = RrvEntry;

    fn next(&mut self) -> Option<Self::Item> {
        while self.remaining.len() >= RRV_ENTRY_LEN {
            let entry = u32_at(self.remaining, 0);
            let bsid = u32_at(self.remaining, 4);
            self.remaining = &self.remaining[RRV_ENTRY_LEN..];
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(4);
            if entry & 0x8000_0000 == 0 {
                if entry == 0 || entry == FILE_POSITION_EMPTY_ALT {
                    continue;
                }
                return Some(RrvEntry {
                    rrv_identifier: id,
                    location: RrvLocation::FilePosition {
                        file_position_pages: entry,
                    },
                });
            }
            let bucket_index = entry & 0x00FF_FFFF;
            if bucket_index == 0 || bucket_index == BUCKET_INDEX_EMPTY_ALT {
                continue;
            }
            let nonsum_high = (entry >> 7) & 0x00E0_0000;
            let slot_index = (bsid & 0x0000_07FF) as u16;
            let nonsum_low = bsid >> 11;
            return Some(RrvEntry {
                rrv_identifier: id,
                location: RrvLocation::BucketSlot {
                    bucket_index,
                    slot_index,
                    nonsum: nonsum_high | nonsum_low,
                },
            });
        }
        None
    }
}

/// Pre-Notes-5 RRV bucket. Header: sig(1), header_size(1), previous byte
/// position(u32), initial RRV id(u32); then u32 byte positions of records.
#[derive(Debug, Clone, Copy)]
pub struct LegacyRrvBucket<'a> {
    pub previous_bucket_position: u32,
    pub initial_rrv_identifier: u32,
    entries: &'a [u8],
}

impl<'a> LegacyRrvBucket<'a> {
    pub fn parse(bucket: &'a [u8], file_offset: u64) -> Result<Self> {
        if bucket.len() < LEGACY_RRV_HEADER_LEN {
            return Err(Error::TooShort {
                structure: "legacy RRV bucket",
                offset: file_offset,
                needed: LEGACY_RRV_HEADER_LEN,
                available: bucket.len(),
            });
        }
        if bucket[0] != RRV_SIGNATURE || bucket[1] as usize != LEGACY_RRV_HEADER_LEN {
            return Err(Error::BadSignature {
                structure: "legacy RRV bucket",
                offset: file_offset,
                expected: [RRV_SIGNATURE, LEGACY_RRV_HEADER_LEN as u8],
                found: [bucket[0], bucket[1]],
            });
        }
        Ok(Self {
            previous_bucket_position: u32_at(bucket, 2),
            initial_rrv_identifier: u32_at(bucket, 6),
            entries: &bucket[LEGACY_RRV_HEADER_LEN..],
        })
    }

    /// `(rrv_identifier, absolute byte offset)` for each used slot.
    pub fn entries(&self) -> impl Iterator<Item = (u32, u64)> + 'a {
        let initial = self.initial_rrv_identifier;
        self.entries
            .chunks_exact(LEGACY_RRV_ENTRY_LEN)
            .enumerate()
            .filter_map(move |(i, e)| {
                let pos = u32_at(e, 0);
                if pos == 0 || pos == u32::MAX {
                    None
                } else {
                    Some((
                        initial.wrapping_add((i as u32).wrapping_mul(4)),
                        u64::from(pos),
                    ))
                }
            })
    }
}

//! Generic summary/non-summary bucket and its backward slot-index table.
//!
//! ODS buckets on current HCL Notes clients carry a per-bucket nibble
//! checksum/obfuscation layer: at byte `0x42` of every 512-byte block after
//! the first, the low nibble is replaced by the bucket's key nibble. The
//! original nibbles live in a packed, reversed table at the end of the
//! bucket. [`descramble_bucket_nibbles`] restores them in a mutable copy.

use crate::reader::{u16_at, u32_at};
use crate::time::Timedate;
use crate::{Error, Result};

pub const BUCKET_SIGNATURE: u8 = 0x02;
pub const BUCKET_HEADER_LEN: usize = 66;
pub const BUCKET_BLOCK_SIZE: usize = 512;
pub const BUCKET_NIBBLE_OFFSET: usize = 0x42;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct BucketHeader {
    pub header_size: u8,
    pub size: u32,
    pub modification_time: Timedate,
    pub checksum: u32,
    pub number_of_slots: u32,
    pub footer_size: u32,
}

impl BucketHeader {
    pub fn parse(bytes: &[u8], file_offset: u64) -> Result<Self> {
        if bytes.len() < BUCKET_HEADER_LEN {
            return Err(Error::TooShort {
                structure: "bucket header",
                offset: file_offset,
                needed: BUCKET_HEADER_LEN,
                available: bytes.len(),
            });
        }
        if bytes[0] != BUCKET_SIGNATURE {
            return Err(Error::BadSignature {
                structure: "bucket",
                offset: file_offset,
                expected: [BUCKET_SIGNATURE, 0x42],
                found: [bytes[0], bytes[1]],
            });
        }
        Ok(Self {
            header_size: bytes[1],
            size: u32_at(bytes, 6),
            modification_time: Timedate::from_bytes(&bytes[10..18])?,
            checksum: u32_at(bytes, 40),
            number_of_slots: u32_at(bytes, 44),
            footer_size: u32_at(bytes, 50),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct BucketSlot {
    pub offset: u16,
    pub size: u16,
}

#[derive(Debug, Clone, Copy)]
pub struct Bucket<'a> {
    file_offset: u64,
    header: BucketHeader,
    bytes: &'a [u8],
}

impl<'a> Bucket<'a> {
    /// Clamp the view to the bucket's declared size; never read into a
    /// neighbouring bucket through a corrupt declared size.
    pub fn parse(bytes: &'a [u8], file_offset: u64) -> Result<Self> {
        let header = BucketHeader::parse(bytes, file_offset)?;
        let end = (header.size as usize).min(bytes.len());
        Ok(Self {
            file_offset,
            header,
            bytes: &bytes[..end],
        })
    }

    pub fn header(&self) -> BucketHeader {
        self.header
    }

    /// `slot_index` is one-based, as stored in RRV bucket-slot entries.
    pub fn slot_entry(&self, slot_index: u16) -> Result<BucketSlot> {
        if slot_index == 0 || u32::from(slot_index) > self.header.number_of_slots {
            return Err(Error::BadField {
                structure: "bucket slot",
                offset: self.file_offset,
                field: "slot index",
                detail: format!("{slot_index} outside 1..={}", self.header.number_of_slots),
            });
        }
        let footer = self.header.footer_size as usize;
        let table_end = self
            .bytes
            .len()
            .checked_sub(footer)
            .ok_or(Error::TooShort {
                structure: "bucket slot table",
                offset: self.file_offset,
                needed: footer,
                available: self.bytes.len(),
            })?;
        let ordinal = usize::from(slot_index - 1);
        let table_len = (ordinal + 1)
            .checked_mul(4)
            .ok_or_else(|| Error::BadField {
                structure: "bucket slot table",
                offset: self.file_offset,
                field: "slot table offset",
                detail: "overflow".into(),
            })?;
        let start = table_end.checked_sub(table_len).ok_or(Error::TooShort {
            structure: "bucket slot table",
            offset: self.file_offset,
            needed: table_len,
            available: table_end,
        })?;
        let e = self.bytes.get(start..start + 4).ok_or(Error::TooShort {
            structure: "bucket slot table",
            offset: self.file_offset + start as u64,
            needed: 4,
            available: self.bytes.len().saturating_sub(start),
        })?;
        Ok(BucketSlot {
            offset: u16_at(e, 0),
            size: u16_at(e, 2),
        })
    }

    pub fn slot(&self, slot_index: u16) -> Result<(&'a [u8], u64)> {
        let s = self.slot_entry(slot_index)?;
        let start = usize::from(s.offset);
        let end = start
            .checked_add(usize::from(s.size))
            .ok_or_else(|| Error::BadField {
                structure: "bucket slot",
                offset: self.file_offset,
                field: "slot bounds",
                detail: "overflow".into(),
            })?;
        let value = self.bytes.get(start..end).ok_or(Error::TooShort {
            structure: "bucket slot value",
            offset: self.file_offset + start as u64,
            needed: usize::from(s.size),
            available: self.bytes.len().saturating_sub(start),
        })?;
        Ok((value, self.file_offset + start as u64))
    }
}

/// Restore the original low nibbles hidden by the 512-byte block nibble
/// checksum layer.
///
/// Layout observed in freshly Notes-written databases (ODS 55, also present
/// in older ODS fixtures): the first bucket block is the normal header. In
/// every following 512-byte block, the byte at offset `0x42` has the bucket
/// key nibble in its low half and the original high nibble in its high half.
/// The original low nibbles are packed two per byte, high nibble first, into
/// a table stored at the end of the bucket in reverse block order:
/// block `p` uses the last byte for `p = 0/1`, the second-last for `p = 2/3`,
/// and so on. Table entry 0 is padding and is not applied to the header.
///
/// Returns the number of changed bytes. All accesses are bounds checked.
pub fn descramble_bucket_nibbles(file: &mut [u8], bucket_offset: u64) -> Result<usize> {
    let start = usize::try_from(bucket_offset).map_err(|_| Error::OutOfBounds {
        structure: "bucket nibble table",
        offset: bucket_offset,
        length: 0,
        file_len: file.len(),
    })?;
    let header_view = file.get(start..).ok_or(Error::OutOfBounds {
        structure: "bucket nibble table",
        offset: bucket_offset,
        length: 0,
        file_len: file.len(),
    })?;
    let header = BucketHeader::parse(header_view, bucket_offset)?;
    let size = header.size as usize;
    if size < BUCKET_BLOCK_SIZE || size % BUCKET_BLOCK_SIZE != 0 {
        return Err(Error::BadField {
            structure: "bucket nibble table",
            offset: bucket_offset,
            field: "bucket size",
            detail: format!("{size} is not a positive multiple of {BUCKET_BLOCK_SIZE}"),
        });
    }
    let end = start.checked_add(size).ok_or(Error::OutOfBounds {
        structure: "bucket nibble table",
        offset: bucket_offset,
        length: size as u64,
        file_len: file.len(),
    })?;
    if end > file.len() {
        return Err(Error::OutOfBounds {
            structure: "bucket nibble table",
            offset: bucket_offset,
            length: size as u64,
            file_len: file.len(),
        });
    }
    let blocks = size / BUCKET_BLOCK_SIZE;
    let table_len = blocks.div_ceil(2);
    if (header.footer_size as usize) < table_len {
        return Err(Error::BadField {
            structure: "bucket nibble table",
            offset: bucket_offset,
            field: "footer size",
            detail: format!(
                "footer of {} bytes cannot contain a {table_len}-byte nibble table",
                header.footer_size
            ),
        });
    }
    let table_start = end - table_len;
    let mut changed = 0usize;
    for block in 1..blocks {
        // Blocks are paired high-nibble-first and stored newest-page-first.
        let entry = file[table_start + table_len - 1 - (block >> 1)];
        let low = if block % 2 == 0 {
            entry >> 4
        } else {
            entry & 0x0F
        };
        let at = start + block * BUCKET_BLOCK_SIZE + BUCKET_NIBBLE_OFFSET;
        let restored = (file[at] & 0xF0) | low;
        if restored != file[at] {
            file[at] = restored;
            changed += 1;
        }
    }
    Ok(changed)
}

/// Inverse of [`descramble_bucket_nibbles`] for a decoded bucket.
///
/// `file` must already contain the original low nibbles at block offset
/// `0x42` (for example the private buffer of [`crate::Database`]). For every
/// block the original low nibble is packed into the reversed table at the
/// bucket end, then the low nibble at `0x42` is replaced by `key`. The low
/// nibble of the header-adjacent byte at `0x42` is treated as the stored key
/// placeholder; its high nibble is preserved. Call [`descramble_bucket_nibbles`]
/// on a raw buffer to return to the decoded representation.
///
/// The key is validated to be a nibble. Returns the number of changed bytes.
pub fn scramble_bucket_nibbles(file: &mut [u8], bucket_offset: u64, key: u8) -> Result<usize> {
    if key > 0x0F {
        return Err(Error::BadField {
            structure: "bucket nibble key",
            offset: bucket_offset,
            field: "key",
            detail: format!("{key} is not a nibble"),
        });
    }
    let start = usize::try_from(bucket_offset).map_err(|_| Error::OutOfBounds {
        structure: "bucket nibble table",
        offset: bucket_offset,
        length: 0,
        file_len: file.len(),
    })?;
    let header_view = file.get(start..).ok_or(Error::OutOfBounds {
        structure: "bucket nibble table",
        offset: bucket_offset,
        length: 0,
        file_len: file.len(),
    })?;
    let header = BucketHeader::parse(header_view, bucket_offset)?;
    let size = header.size as usize;
    if size < BUCKET_BLOCK_SIZE || size % BUCKET_BLOCK_SIZE != 0 {
        return Err(Error::BadField {
            structure: "bucket nibble table",
            offset: bucket_offset,
            field: "bucket size",
            detail: format!("{size} is not a positive multiple of {BUCKET_BLOCK_SIZE}"),
        });
    }
    let end = start.checked_add(size).ok_or(Error::OutOfBounds {
        structure: "bucket nibble table",
        offset: bucket_offset,
        length: size as u64,
        file_len: file.len(),
    })?;
    if end > file.len() {
        return Err(Error::OutOfBounds {
            structure: "bucket nibble table",
            offset: bucket_offset,
            length: size as u64,
            file_len: file.len(),
        });
    }
    let blocks = size / BUCKET_BLOCK_SIZE;
    let table_len = blocks.div_ceil(2);
    if (header.footer_size as usize) < table_len {
        return Err(Error::BadField {
            structure: "bucket nibble table",
            offset: bucket_offset,
            field: "footer size",
            detail: format!(
                "footer of {} bytes cannot contain a {table_len}-byte nibble table",
                header.footer_size
            ),
        });
    }
    let table_start = end - table_len;
    let mut changed = 0usize;
    // Block zero's byte at the nibble offset doubles as the key placeholder.
    let at0 = start + BUCKET_NIBBLE_OFFSET;
    let keyed0 = (file[at0] & 0xF0) | key;
    if keyed0 != file[at0] {
        file[at0] = keyed0;
        changed += 1;
    }
    for block in 1..blocks {
        let at = start + block * BUCKET_BLOCK_SIZE + BUCKET_NIBBLE_OFFSET;
        let original_low = file[at] & 0x0F;
        let table_at = table_start + table_len - 1 - (block >> 1);
        let old_entry = file[table_at];
        let new_entry = if block % 2 == 0 {
            (old_entry & 0x0F) | (original_low << 4)
        } else {
            (old_entry & 0xF0) | original_low
        };
        if new_entry != old_entry {
            file[table_at] = new_entry;
            changed += 1;
        }
        let keyed = (file[at] & 0xF0) | key;
        if keyed != file[at] {
            file[at] = keyed;
            changed += 1;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_bucket() -> Vec<u8> {
        let size = 1024usize;
        let mut bytes = vec![0u8; size];
        bytes[0] = BUCKET_SIGNATURE;
        bytes[1] = 0x42;
        bytes[6..10].copy_from_slice(&(size as u32).to_le_bytes());
        bytes[44..48].copy_from_slice(&1u32.to_le_bytes());
        bytes[50..54].copy_from_slice(&1u32.to_le_bytes());
        // Block 1 byte at the nibble offset: high nibble belongs to the
        // original data, low nibble is the bucket key placeholder.
        bytes[512 + BUCKET_NIBBLE_OFFSET] = 0x55;
        // The last byte is the packed table entry for blocks 0 and 1:
        // block 0 high nibble (padding), block 1 low nibble = 3.
        bytes[size - 1] = 0x03;
        bytes
    }

    #[test]
    fn restores_original_low_nibble_from_reversed_table() {
        let mut bytes = synthetic_bucket();
        assert_eq!(descramble_bucket_nibbles(&mut bytes, 0).unwrap(), 1);
        assert_eq!(bytes[512 + BUCKET_NIBBLE_OFFSET], 0x53);
        assert_eq!(bytes[BUCKET_NIBBLE_OFFSET], 0x00);
    }

    #[test]
    fn rejects_inconsistent_footer_without_modifying() {
        let mut bytes = synthetic_bucket();
        bytes[50..54].copy_from_slice(&0u32.to_le_bytes());
        let before = bytes.clone();
        assert!(descramble_bucket_nibbles(&mut bytes, 0).is_err());
        assert_eq!(bytes, before);
    }

    #[test]
    fn encoder_roundtrips_a_decoded_bucket_with_all_blocks() {
        let size = 2048usize;
        let mut decoded = vec![0u8; size];
        decoded[0] = BUCKET_SIGNATURE;
        decoded[1] = 0x42;
        decoded[6..10].copy_from_slice(&(size as u32).to_le_bytes());
        decoded[50..54].copy_from_slice(&2u32.to_le_bytes());
        let lows = [0u8, 3, 7, 12];
        let highs = [0u8, 5, 6, 7];
        for block in 0..4usize {
            decoded[block * BUCKET_BLOCK_SIZE + BUCKET_NIBBLE_OFFSET] =
                (highs[block] << 4) | lows[block];
        }
        // Decoded buckets keep the already packed original nibbles in the
        // footer table. Block zero holds the key placeholder.
        let key = 0x0A;
        decoded[size - 2..].copy_from_slice(&[lows[2] << 4 | lows[3], lows[1]]);
        decoded[BUCKET_NIBBLE_OFFSET] = (highs[0] << 4) | key;
        let before = decoded.clone();
        assert_eq!(scramble_bucket_nibbles(&mut decoded, 0, key).unwrap(), 3);
        assert_eq!(decoded[BUCKET_NIBBLE_OFFSET], (highs[0] << 4) | key);
        for (block, &high) in highs.iter().enumerate().skip(1) {
            let at = block * BUCKET_BLOCK_SIZE + BUCKET_NIBBLE_OFFSET;
            assert_eq!(decoded[at], (high << 4) | key);
        }
        // Blocks 1..3 are packed in reverse order high nibble first; the
        // last byte's high nibble remains the block-zero table entry (zero).
        let table = &decoded[size - 2..];
        assert_eq!(table, &[lows[2] << 4 | lows[3], lows[1]]);
        assert_eq!(descramble_bucket_nibbles(&mut decoded, 0).unwrap(), 3);
        assert_eq!(decoded, before);
    }

    #[test]
    fn second_encode_reproduces_the_same_raw_bytes() {
        let mut raw = synthetic_bucket();
        scramble_bucket_nibbles(&mut raw, 0, 0x0A).unwrap();
        let encoded = raw.clone();
        descramble_bucket_nibbles(&mut raw, 0).unwrap();
        scramble_bucket_nibbles(&mut raw, 0, 0x0A).unwrap();
        assert_eq!(raw, encoded);
    }

    #[test]
    fn encoder_rejects_invalid_key_without_changes() {
        let mut bytes = synthetic_bucket();
        let before = bytes.clone();
        assert!(scramble_bucket_nibbles(&mut bytes, 0, 0x10).is_err());
        assert_eq!(bytes, before);
    }
}

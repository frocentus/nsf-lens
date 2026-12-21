//! Small checked little-endian readers. All offsets are absolute file offsets.

use crate::{Error, Result};

pub(crate) fn slice<'a>(
    bytes: &'a [u8],
    offset: u64,
    len: usize,
    structure: &'static str,
) -> Result<&'a [u8]> {
    let off = usize::try_from(offset).map_err(|_| Error::OutOfBounds {
        structure,
        offset,
        length: len as u64,
        file_len: bytes.len(),
    })?;
    let end = off.checked_add(len).ok_or(Error::OutOfBounds {
        structure,
        offset,
        length: len as u64,
        file_len: bytes.len(),
    })?;
    bytes.get(off..end).ok_or_else(|| {
        if end > bytes.len() {
            Error::OutOfBounds {
                structure,
                offset,
                length: len as u64,
                file_len: bytes.len(),
            }
        } else {
            Error::TooShort {
                structure,
                offset,
                needed: len,
                available: bytes.len().saturating_sub(off),
            }
        }
    })
}

/// Helper for functions which only have a &[u8] slice and know it is long enough
/// because they checked the required structure length up front.
#[inline]
pub(crate) fn u16_at(buf: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([buf[o], buf[o + 1]])
}

#[inline]
pub(crate) fn u32_at(buf: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]])
}

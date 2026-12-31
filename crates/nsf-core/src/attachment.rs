//! File attachments: the `$FILE` descriptor, its object record and the two
//! compression schemes Notes stores files with.
//!
//! The rich text only names an attachment. The bytes live in an object record
//! that the `$FILE` item points to by RRV identifier. A file is only returned
//! when it has exactly the size the item declares and every check value stored
//! with it agrees; everything else is an explicit [`AttachmentError`].

use std::fmt;

use sha1::{Digest, Sha1};

use crate::lmbcs::decode_lmbcs;
use crate::reader::{u16_at, u32_at};
use crate::Timedate;

const TYPE_OBJECT: u16 = 3;
const DESCRIPTOR_LEN: usize = 38;
const COMPRESS_MASK: u16 = 0x000F;
const HOST_MASK: u16 = 0x0F00;

/// Object record of ODS 43 and later: signature, u32 total size, and the
/// payload behind a fixed header.
const OBJECT_SIGNATURE: u16 = 0x001B;
pub(crate) const OBJECT_HEADER_LEN: usize = 115;
/// The shorter header in databases that an older Notes created, without a
/// check value.
const OLD_OBJECT_SIGNATURE: u16 = 0x0007;
const OLD_OBJECT_HEADER_LEN: usize = 22;
/// 40 hex digits SHA-1 of the stored payload, then 8 hex digits of its length.
const DIGEST_OFFSET: usize = 24;
const DIGEST_LEN: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileCompression {
    None,
    Huffman,
    Lz1,
    Other(u16),
}

/// The contents of one `$FILE` item. It describes a file; the bytes are read
/// with [`crate::Database::read_file_object`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileObject {
    pub name: String,
    /// Size of the attached file, not of its stored form.
    pub size: u32,
    pub object_identifier: u32,
    /// `OBJECT_xxx` of the C API without its flag bits; 0 is a plain file.
    pub object_type: u16,
    /// `HOST_xxx` of the C API; for instance 0x0900 stream, 0x0A00 link.
    pub host_type: u16,
    pub compression: FileCompression,
    pub flags: u16,
    #[serde(skip)]
    pub created: Timedate,
    #[serde(skip)]
    pub modified: Timedate,
    /// The file is encrypted for its readers, whose keys are not part of the
    /// database.
    pub sealed: bool,
}

impl FileObject {
    /// Parse a `$FILE` value including its type word. `None` when the value is
    /// not a complete object descriptor.
    pub fn parse(value: &[u8], sealed: bool) -> Option<Self> {
        if value.len() < DESCRIPTOR_LEN || u16_at(value, 0) != TYPE_OBJECT {
            return None;
        }
        let name_len = usize::from(u16_at(value, 8));
        let name = value.get(DESCRIPTOR_LEN..DESCRIPTOR_LEN + name_len)?;
        Some(Self {
            name: decode_lmbcs(name),
            size: u32_at(value, 18),
            object_identifier: u32_at(value, 4),
            object_type: u16_at(value, 2) & 0x1FFF,
            host_type: u16_at(value, 10) & HOST_MASK,
            compression: match u16_at(value, 12) & COMPRESS_MASK {
                0 => FileCompression::None,
                1 => FileCompression::Huffman,
                2 => FileCompression::Lz1,
                other => FileCompression::Other(other),
            },
            flags: u16_at(value, 16),
            created: Timedate::from_bytes(&value[22..30]).ok()?,
            modified: Timedate::from_bytes(&value[30..38]).ok()?,
            sealed,
        })
    }
}

/// Why the bytes of an attachment were not returned.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttachmentError {
    /// No RRV entry leads to the object.
    ObjectNotFound {
        identifier: u32,
    },
    /// The RRV entry leads to a record of another or an unknown type.
    NotAnObject {
        found_signature: u16,
    },
    /// The object record exceeds the file or is shorter than its header.
    ObjectOutOfBounds,
    /// The stored bytes do not match the SHA-1 or length kept with them.
    StoredDigestMismatch,
    /// The file is encrypted for its readers.
    Sealed,
    UnsupportedCompression(u16),
    /// The stored form does not decode; the text says where it failed.
    Corrupt {
        detail: &'static str,
    },
    /// It decodes, but not to the size the item declares.
    SizeMismatch {
        declared: u32,
        found: u64,
    },
}

impl fmt::Display for AttachmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ObjectNotFound { identifier } => {
                write!(f, "object 0x{identifier:X} not found")
            }
            Self::NotAnObject { found_signature } => write!(
                f,
                "record has signature 0x{found_signature:04X}, not a known object"
            ),
            Self::ObjectOutOfBounds => write!(f, "object record is out of bounds"),
            Self::StoredDigestMismatch => write!(f, "stored bytes do not match their SHA-1"),
            Self::Sealed => write!(f, "encrypted for its readers"),
            Self::UnsupportedCompression(c) => write!(f, "unsupported compression type {c}"),
            Self::Corrupt { detail } => write!(f, "cannot be decompressed: {detail}"),
            Self::SizeMismatch { declared, found } => {
                write!(f, "declared {declared} bytes, found {found}")
            }
        }
    }
}

impl std::error::Error for AttachmentError {}

/// The payload of the object record at the start of `record`, checked against
/// the SHA-1 and length in the record's header.
pub(crate) fn object_payload(record: &[u8]) -> Result<&[u8], AttachmentError> {
    let payload = object_content(record)?;
    if u16_at(record, 0) == OLD_OBJECT_SIGNATURE {
        return Ok(payload);
    }
    let digest = &record[DIGEST_OFFSET..DIGEST_OFFSET + DIGEST_LEN];
    // Notes leaves the field zero for empty files.
    if digest.iter().any(|&b| b != 0) {
        let expected = format!("{:X}{:08X}", Sha1::digest(payload), payload.len());
        if !expected.as_bytes().eq_ignore_ascii_case(digest) {
            return Err(AttachmentError::StoredDigestMismatch);
        }
    }
    Ok(payload)
}

/// The bytes behind the header of an object record.
pub(crate) fn object_content(record: &[u8]) -> Result<&[u8], AttachmentError> {
    if record.len() < OLD_OBJECT_HEADER_LEN {
        return Err(AttachmentError::ObjectOutOfBounds);
    }
    let header_len = match u16_at(record, 0) {
        OBJECT_SIGNATURE => OBJECT_HEADER_LEN,
        OLD_OBJECT_SIGNATURE => OLD_OBJECT_HEADER_LEN,
        found_signature => return Err(AttachmentError::NotAnObject { found_signature }),
    };
    record
        .get(header_len..u32_at(record, 2) as usize)
        .ok_or(AttachmentError::ObjectOutOfBounds)
}

/// Turn a verified payload into the attached file.
pub(crate) fn decode_payload(
    file: &FileObject,
    payload: &[u8],
) -> Result<Vec<u8>, AttachmentError> {
    if file.sealed {
        return Err(AttachmentError::Sealed);
    }
    let data = match file.compression {
        FileCompression::None => payload.to_vec(),
        FileCompression::Huffman => decompress_huffman(payload, file.size as usize)?,
        FileCompression::Lz1 => decompress_lz1_within(payload, file.size)?,
        FileCompression::Other(c) => return Err(AttachmentError::UnsupportedCompression(c)),
    };
    if data.len() as u64 != u64::from(file.size) {
        return Err(AttachmentError::SizeMismatch {
            declared: file.size,
            found: data.len() as u64,
        });
    }
    Ok(data)
}

fn corrupt(detail: &'static str) -> AttachmentError {
    AttachmentError::Corrupt { detail }
}

/// MSB-first bit reader.
struct Bits<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.pos / 8)?;
        let bit = byte >> (7 - self.pos % 8) & 1;
        self.pos += 1;
        Some(bit == 1)
    }

    fn take(&mut self, count: usize) -> Option<usize> {
        let mut value = 0;
        for _ in 0..count {
            value = value << 1 | usize::from(self.bit()?);
        }
        Some(value)
    }
}

/// `COMPRESS_HUFF`: a u32 byte sum of the file, then blocks of a tree (u16 size
/// in bytes, i16 entries) and its code bits. Node `n` has the entries `2n` for
/// bit 1 and `2n+1` for bit 0; a negative entry `-m` leads to node `m`, 0..=255
/// is a byte and 256 ends the block. The next block starts at a byte boundary.
///
/// Derived from Sherlock's `huff.rs` (Apache-2.0, see NOTICE.md).
fn decompress_huffman(raw: &[u8], expected: usize) -> Result<Vec<u8>, AttachmentError> {
    const SHORT: &str = "Huffman data ends early";
    const TABLE: &str = "bad Huffman tree";
    let sum = raw.get(..4).ok_or(corrupt(SHORT))?;
    let mut out = Vec::new();
    let mut pos = 4;
    while out.len() < expected {
        let size = raw.get(pos..pos + 2).ok_or(corrupt(SHORT))?;
        let size = usize::from(u16_at(size, 0));
        if !(4..=1024).contains(&size) || size % 4 != 0 {
            return Err(corrupt(TABLE));
        }
        let start = pos + 2 + size;
        let table = raw.get(pos + 2..start).ok_or(corrupt(SHORT))?;
        let mut bits = Bits {
            bytes: raw,
            pos: start * 8,
        };
        let mut node = 0usize;
        while out.len() < expected {
            let bit = bits.bit().ok_or(corrupt(SHORT))?;
            let at = 2 * (2 * node + usize::from(!bit));
            let entry = table.get(at..at + 2).ok_or(corrupt(TABLE))?;
            match i16::from_le_bytes([entry[0], entry[1]]) {
                next @ ..=-1 => node = usize::from(next.unsigned_abs()),
                byte @ 0..=255 => {
                    out.push(byte as u8);
                    node = 0;
                }
                256 => break,
                _ => return Err(corrupt(TABLE)),
            }
        }
        pos = bits.pos.div_ceil(8);
    }
    let found = out
        .iter()
        .fold(0u32, |sum, &b| sum.wrapping_add(u32::from(b)));
    if found != u32_at(sum, 0) {
        return Err(corrupt("Huffman byte sum differs"));
    }
    Ok(out)
}

const LZ1_CHUNK_HEADER_LEN: usize = 10;
pub(crate) const LZ1_COMPRESSED: u16 = 1;
pub(crate) const LZ1_STORED: u16 = 2;
pub(crate) const LZ1_LAST: u16 = 4;

/// `COMPRESS_LZ1`: chunks of u32 stored size, u32 original size and u16 flags
/// (1 compressed, 2 stored as is, 4 last chunk), each followed by its data.
/// Chunks do not refer to each other.
///
/// The format is not documented publicly. It was derived from files attached by
/// Notes itself; `docs/format-notes.md` has the evidence.
///
/// `declared` is a hard upper bound for the output: a chunk that would exceed
/// it is not unpacked. The error then counts the bytes up to this chunk.
fn decompress_lz1_within(raw: &[u8], declared: u32) -> Result<Vec<u8>, AttachmentError> {
    let mut out = Vec::new();
    let mut rest = raw;
    loop {
        if rest.len() < LZ1_CHUNK_HEADER_LEN {
            return Err(corrupt("LZ1 data ends early"));
        }
        let (header, tail) = rest.split_at(LZ1_CHUNK_HEADER_LEN);
        let stored = u32_at(header, 0) as usize;
        let original = u32_at(header, 4) as usize;
        let flags = u16_at(header, 8);
        let data = tail
            .get(..stored)
            .ok_or(corrupt("LZ1 chunk is out of bounds"))?;
        rest = &tail[stored..];
        let found = out.len() as u64 + original as u64;
        if found > u64::from(declared) {
            return Err(AttachmentError::SizeMismatch { declared, found });
        }
        match flags & !LZ1_LAST {
            LZ1_COMPRESSED => lz1_chunk(data, original, &mut out)?,
            LZ1_STORED if stored == original => out.extend_from_slice(data),
            _ => return Err(corrupt("unknown LZ1 chunk type")),
        }
        if flags & LZ1_LAST != 0 {
            if !rest.is_empty() {
                return Err(corrupt("data after the last LZ1 chunk"));
            }
            return Ok(out);
        }
    }
}

/// Unpacks the small files of the tests, whose size is not declared.
#[cfg(test)]
pub(crate) fn decompress_lz1(raw: &[u8]) -> Result<Vec<u8>, AttachmentError> {
    decompress_lz1_within(raw, 1 << 20)
}

/// One LZ1 chunk, MSB first:
///
/// ```text
/// 0 + 8 bits            byte
/// 10 + 7 bits           distance 1..=128
/// 11 + 11 bits          distance 129..=1920, first three bits not 111
/// 11 111 + 12 bits      distance 1921..; all ones ends the chunk
/// ```
///
/// A length follows each distance: 4 bits `k`; 0..=7 is `k + 2`, 8..=11 adds 4
/// bits to `10 + 16 * (k - 8)`, 12..=15 adds 8 bits to `74 + 256 * (k - 12)`.
fn lz1_chunk(data: &[u8], original: usize, out: &mut Vec<u8>) -> Result<(), AttachmentError> {
    const SHORT: &str = "LZ1 chunk ends early";
    let start = out.len();
    let mut bits = Bits {
        bytes: data,
        pos: 0,
    };
    loop {
        if !bits.bit().ok_or(corrupt(SHORT))? {
            out.push(bits.take(8).ok_or(corrupt(SHORT))? as u8);
        } else {
            let distance = if !bits.bit().ok_or(corrupt(SHORT))? {
                1 + bits.take(7).ok_or(corrupt(SHORT))?
            } else {
                match bits.take(3).ok_or(corrupt(SHORT))? {
                    7 => match bits.take(12).ok_or(corrupt(SHORT))? {
                        0xFFF => break,
                        far => 1921 + far,
                    },
                    high => 129 + (high << 8) + bits.take(8).ok_or(corrupt(SHORT))?,
                }
            };
            let k = bits.take(4).ok_or(corrupt(SHORT))?;
            let length = match k {
                0..=7 => k + 2,
                8..=11 => 10 + 16 * (k - 8) + bits.take(4).ok_or(corrupt(SHORT))?,
                _ => 74 + 256 * (k - 12) + bits.take(8).ok_or(corrupt(SHORT))?,
            };
            if distance > out.len() - start {
                return Err(corrupt("LZ1 distance leaves the chunk"));
            }
            for from in out.len() - distance..out.len() - distance + length {
                out.push(out[from]);
            }
        }
        if out.len() - start > original {
            return Err(corrupt("LZ1 chunk is longer than declared"));
        }
    }
    if out.len() - start != original || bits.pos.div_ceil(8) != data.len() {
        return Err(corrupt("LZ1 chunk size differs"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(bits: &str) -> Vec<u8> {
        let bits: Vec<u8> = bits.bytes().filter(|b| *b != b' ').collect();
        bits.chunks(8)
            .map(|c| {
                c.iter()
                    .enumerate()
                    .fold(0, |byte, (i, b)| byte | (b - b'0') << (7 - i))
            })
            .collect()
    }

    fn chunk(data: &[u8], original: u32, flags: u16) -> Vec<u8> {
        let mut out = (data.len() as u32).to_le_bytes().to_vec();
        out.extend(original.to_le_bytes());
        out.extend(flags.to_le_bytes());
        out.extend(data);
        out
    }

    const END: &str = "11 111 111111111111";

    fn descriptor(size: u32, compression: u16, name: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend(TYPE_OBJECT.to_le_bytes());
        v.extend(0u16.to_le_bytes());
        v.extend(0x11Au32.to_le_bytes());
        v.extend((name.len() as u16).to_le_bytes());
        for word in [0u16, compression, 0, 0] {
            v.extend(word.to_le_bytes());
        }
        v.extend(size.to_le_bytes());
        v.extend([0; 16]);
        v.extend(name);
        v
    }

    fn record(payload: &[u8]) -> Vec<u8> {
        let mut r = vec![0u8; OBJECT_HEADER_LEN];
        r[..2].copy_from_slice(&OBJECT_SIGNATURE.to_le_bytes());
        r[2..6].copy_from_slice(&((OBJECT_HEADER_LEN + payload.len()) as u32).to_le_bytes());
        let digest = format!("{:X}{:08X}", Sha1::digest(payload), payload.len());
        r[DIGEST_OFFSET..DIGEST_OFFSET + DIGEST_LEN].copy_from_slice(digest.as_bytes());
        r.extend(payload);
        r
    }

    #[test]
    fn both_object_headers_are_read() {
        let new = record(b"contents");
        assert_eq!(object_payload(&new), Ok(&b"contents"[..]));

        let mut old = vec![0x07, 0, 30, 0, 0, 0, 1, 0, 0, 0, 0x81];
        old.resize(OLD_OBJECT_HEADER_LEN, 0);
        old.extend(b"contents, and the rest of the page");
        assert_eq!(object_payload(&old), Ok(&b"contents"[..]));
        let short = object_payload(&old[..29]);
        assert_eq!(short, Err(AttachmentError::ObjectOutOfBounds));
        old[2] = 21;
        assert_eq!(
            object_payload(&old),
            Err(AttachmentError::ObjectOutOfBounds)
        );
        old[0] = 0x08;
        let found_signature = 8;
        let unknown = Err(AttachmentError::NotAnObject { found_signature });
        assert_eq!(object_payload(&old), unknown);
    }

    #[test]
    fn lz1_reads_every_distance_and_length_class() {
        // 'A', then runs of distance 1 with the length codes 2, 9, 25 and 1097.
        let runs = pack(&format!(
            "0 01000001  10 0000000 0000  10 0000000 0111  10 0000000 1000 1111 \
             10 0000000 1111 11111111  {END}"
        ));
        let n = 1 + 2 + 9 + 25 + 1097;
        assert_eq!(
            decompress_lz1(&chunk(&runs, n, LZ1_COMPRESSED | LZ1_LAST)).unwrap(),
            vec![b'A'; n as usize]
        );

        // Distances 128, 129, 1920 and 1921 over bytes that tell them apart.
        let mut want: Vec<u8> = (0..1921u32).map(|i| (i * i / 7 + i) as u8).collect();
        let mut code: String = want.iter().map(|b| format!("0{b:08b}")).collect();
        for (bits, distance) in [
            ("10 1111111", 128),
            ("11 000 00000000", 129),
            ("11 110 11111111", 1920),
            ("11 111 000000000000", 1921),
        ] {
            code += bits;
            code += "0001";
            for _ in 0..3 {
                want.push(want[want.len() - distance]);
            }
        }
        code += END;
        let data = chunk(&pack(&code), want.len() as u32, LZ1_COMPRESSED | LZ1_LAST);
        assert_eq!(decompress_lz1(&data).unwrap(), want);
    }

    #[test]
    fn lz1_chunks_can_be_stored_and_are_independent() {
        let mut data = chunk(b"raw", 3, LZ1_STORED);
        data.extend(chunk(
            &pack(&format!("0 01000010 {END}")),
            1,
            LZ1_COMPRESSED | LZ1_LAST,
        ));
        assert_eq!(decompress_lz1(&data).unwrap(), b"rawB");

        // Distance 1 at the start of a chunk must not reach into the previous.
        let mut data = chunk(b"raw", 3, LZ1_STORED);
        data.extend(chunk(
            &pack(&format!("10 0000000 0000 {END}")),
            2,
            LZ1_COMPRESSED | LZ1_LAST,
        ));
        assert!(decompress_lz1(&data).is_err());
    }

    #[test]
    fn damaged_lz1_is_refused() {
        let good = chunk(&pack(&format!("0 01000001 {END}")), 1, 5);
        assert_eq!(decompress_lz1(&good).unwrap(), b"A");
        for cut in 0..good.len() {
            assert!(decompress_lz1(&good[..cut]).is_err(), "cut at {cut}");
        }
        for (at, value) in [(4, 2), (8, 7), (8, 1)] {
            let mut bad = good.clone();
            bad[at] = value;
            assert!(decompress_lz1(&bad).is_err(), "byte {at} = {value}");
        }
        assert!(decompress_lz1(&[good.clone(), vec![0]].concat()).is_err());
    }

    #[test]
    fn lz1_output_stops_at_the_declared_size() {
        // 'A' and nine runs of 1097 bytes in 27 bytes.
        let run = "10 0000000 1111 11111111".repeat(9);
        let packed = pack(&format!("0 01000001 {run} {END}"));
        let n = 1 + 9 * 1097;
        let mut data = chunk(&packed, n, LZ1_COMPRESSED);
        data.extend(chunk(&packed, n, LZ1_COMPRESSED));
        data.extend(chunk(&packed, n, LZ1_COMPRESSED | LZ1_LAST));
        let unpack = |declared| {
            let file = FileObject::parse(&descriptor(declared, 2, b"x"), false).unwrap();
            decode_payload(&file, &data)
        };
        assert_eq!(unpack(3 * n).unwrap(), vec![b'A'; 3 * n as usize]);
        // The chunk that exceeds the size is the last one that is looked at.
        for (declared, chunks) in [(3 * n - 1, 3), (2 * n - 1, 2), (n - 1, 1), (0, 1)] {
            let found = u64::from(chunks * n);
            let error = AttachmentError::SizeMismatch { declared, found };
            assert_eq!(unpack(declared), Err(error));
        }
        // It does not even have to be intact.
        let bomb = chunk(&[0xFF; 8], u32::MAX, LZ1_COMPRESSED | LZ1_LAST);
        let found = u64::from(u32::MAX);
        let error = AttachmentError::SizeMismatch { declared: 5, found };
        assert_eq!(decompress_lz1_within(&bomb, 5), Err(error));
    }

    /// Node 0: 1 = 'A', 0 = node 1. Node 1: 1 = 'B', 0 = end of block.
    fn huffman(sum: u32, blocks: &[&str]) -> Vec<u8> {
        let mut raw = sum.to_le_bytes().to_vec();
        for bits in blocks {
            raw.extend(8u16.to_le_bytes());
            for entry in [i16::from(b'A'), -1, i16::from(b'B'), 256] {
                raw.extend(entry.to_le_bytes());
            }
            raw.extend(pack(bits));
        }
        raw
    }

    #[test]
    fn huffman_reads_blocks_and_checks_the_byte_sum() {
        let raw = huffman(65 * 2 + 66, &["1 01 00", "1 00"]);
        assert_eq!(decompress_huffman(&raw, 3).unwrap(), b"ABA");
        assert!(decompress_huffman(&raw, 4).is_err());
        for cut in 0..raw.len() {
            assert!(decompress_huffman(&raw[..cut], 3).is_err(), "cut at {cut}");
        }
        assert!(decompress_huffman(&huffman(1, &["1 01 1"]), 3).is_err());
        let mut bad = raw;
        bad[4] = 6;
        assert!(decompress_huffman(&bad, 3).is_err());
    }

    #[test]
    fn arbitrary_data_never_panics() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let len = next() as usize % 200;
            // Few distinct values keep the headers plausible more often.
            let mask = [0xFF, 0x0F, 0x03][next() as usize % 3];
            let noise: Vec<u8> = (0..len).map(|_| next() as u8 & mask).collect();
            let _ = decompress_huffman(&noise, 1000);
            let _ = decompress_lz1(&noise);
            let _ = decompress_lz1(&chunk(&noise, 1000, LZ1_COMPRESSED | LZ1_LAST));
            let _ = object_payload(&noise);
            let _ = FileObject::parse(&noise, false);
        }
    }

    #[test]
    fn descriptor_and_object_give_the_file() {
        let value = descriptor(3, 0, b"a.txt");
        let file = FileObject::parse(&value, false).unwrap();
        assert_eq!((file.name.as_str(), file.size), ("a.txt", 3));
        assert_eq!(file.object_identifier, 0x11A);
        assert!(FileObject::parse(&value[..value.len() - 1], false).is_none());

        let good = record(b"abc");
        assert_eq!(
            decode_payload(&file, object_payload(&good).unwrap()).unwrap(),
            b"abc"
        );
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(
            object_payload(&bad),
            Err(AttachmentError::StoredDigestMismatch)
        );
        assert_eq!(
            object_payload(&good[..good.len() - 1]),
            Err(AttachmentError::ObjectOutOfBounds)
        );
        assert!(matches!(
            decode_payload(&file, b"abcd"),
            Err(AttachmentError::SizeMismatch { .. })
        ));
        let sealed = FileObject::parse(&value, true).unwrap();
        assert_eq!(
            decode_payload(&sealed, b"abc"),
            Err(AttachmentError::Sealed)
        );
        let other = FileObject::parse(&descriptor(3, 5, b"x"), false).unwrap();
        assert_eq!(
            decode_payload(&other, b"abc"),
            Err(AttachmentError::UnsupportedCompression(5))
        );
    }
}

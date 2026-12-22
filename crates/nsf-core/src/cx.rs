//! Domino CX decompression (bit-oriented LZ77 variant).
//!
//! The stream starts with a 3-bit mode. Tokens are LSB-first:
//! `0 + 8 bits` is a literal, `1 ...` is a back-reference. Lengths and large
//! offsets use a unary width prefix followed by that many value bits. The
//! algorithm notes and the validation corpus are described in
//! `docs/format-notes.md`.

use std::collections::HashMap;

use crate::{Error, Result};

const MAX_RUN_WIDTH: u32 = 9;

struct BitReader<'a> {
    data: &'a [u8],
    byte: usize,
    bit: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], bit: u8) -> Self {
        Self { data, byte: 0, bit }
    }

    fn read_bit(&mut self) -> Result<u8> {
        let b = *self.data.get(self.byte).ok_or_else(|| Error::Compression {
            structure: "CX stream",
            detail: "truncated inside a token".into(),
        })?;
        let value = (b >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.byte += 1;
        }
        Ok(value)
    }

    fn read_bits(&mut self, count: u32) -> Result<u32> {
        let mut value = 0u32;
        for i in 0..count {
            value |= u32::from(self.read_bit()?) << i;
        }
        Ok(value)
    }

    fn read_run(&mut self) -> Result<u32> {
        let mut zeros = 0u32;
        while zeros < MAX_RUN_WIDTH - 1 && self.read_bit()? == 0 {
            zeros += 1;
        }
        // At the cap the next bit is the implicit terminator and is consumed.
        if zeros == MAX_RUN_WIDTH - 1 {
            let _ = self.read_bit()?;
        }
        let width = zeros + 1;
        let value = self.read_bits(width)?;
        Ok(((1u32 << width) - 1) + value)
    }

    fn exhausted(&self) -> bool {
        self.byte >= self.data.len()
    }
}

/// Minimal bit writer used by the W2 writer work. Bits are emitted LSB-first
/// into bytes, matching [`BitReader`] and the CX stream format.
struct BitWriter {
    data: Vec<u8>,
    bit: usize,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            data: Vec::new(),
            bit: 0,
        }
    }

    fn write_bit(&mut self, value: u8) {
        if self.bit % 8 == 0 {
            self.data.push(0);
        }
        if value & 1 != 0 {
            let index = self.bit / 8;
            self.data[index] |= 1 << (self.bit % 8);
        }
        self.bit += 1;
    }

    fn write_bits(&mut self, value: u32, count: u32) {
        for shift in 0..count {
            self.write_bit(((value >> shift) & 1) as u8);
        }
    }
}

/// Encode bytes as a valid CX stream using literal tokens only.
///
/// This is intentionally not a compressor: it is a simple, deterministic
/// serializer that lets the writer produce valid CX bodies (superblock, BDB,
/// name tables) before a back-reference compressor exists. The stream uses
/// mode 7 and the same end marker as the reader tests: tag 1, explicit run
/// width 8, value 1 → length ≥ 0x102. Size is `9 bits per input byte + marker`.
pub fn compress_cx_literals(input: &[u8]) -> Vec<u8> {
    let mut writer = BitWriter::new();
    writer.write_bits(7, 3); // mode
    for &byte in input {
        writer.write_bit(0); // literal
        writer.write_bits(u32::from(byte), 8);
    }
    // End marker: tag=1, min-length bit=0, 7 zero width bits, terminator 1,
    // 8-bit value 1 -> ((1<<8)-1)+1 +2 = 258 (>= 0x102).
    writer.write_bit(1);
    writer.write_bit(0);
    for _ in 0..7 {
        writer.write_bit(0);
    }
    writer.write_bit(1);
    writer.write_bits(1, 8);
    writer.data
}

/// Wrap one literal-only CX segment in the length-prefixed chain used by
/// modern superblocks and BDB bodies.
pub fn compress_cx_chain_literals(input: &[u8]) -> Vec<u8> {
    let segment = compress_cx_literals(input);
    let mut out = Vec::with_capacity(segment.len() + 8);
    out.extend_from_slice(&(segment.len() as u32).to_le_bytes());
    out.extend_from_slice(&segment);
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

fn write_cx_run(writer: &mut BitWriter, value: u32) {
    // Inverse of BitReader::read_run: width bits are preceded by (width-1)
    // zero bits and a terminator one, then the value minus the width bias.
    let width = 31 - (value + 1).leading_zeros();
    for _ in 0..width.saturating_sub(1) {
        writer.write_bit(0);
    }
    writer.write_bit(1);
    writer.write_bits(value - ((1u32 << width) - 1), width);
}

fn write_cx_eos(writer: &mut BitWriter) {
    writer.write_bit(1);
    writer.write_bit(0);
    for _ in 0..7 {
        writer.write_bit(0);
    }
    writer.write_bit(1);
    writer.write_bits(1, 8);
}

/// Compress bytes into one CX stream that Notes can read.
///
/// Follows three rules that hold for all streams in superblocks Notes wrote: a
/// back-reference is at most 256 bytes long, it does not overlap the bytes it
/// produces, and the last byte is a literal. Notes misreads streams that break
/// them, although the format could express that. The mode is theirs as well.
pub fn compress_cx(input: &[u8]) -> Vec<u8> {
    const MODE: u32 = 4;
    const MIN_LENGTH: usize = 3;
    const MAX_LENGTH: usize = 256;
    const MAX_DISTANCE: usize = 0x8000;
    const MAX_TRIES: usize = 64;

    let mut writer = BitWriter::new();
    writer.write_bits(MODE, 3);
    // Latest position of each three-byte sequence, and the one before each.
    let mut latest: HashMap<[u8; 3], usize> = HashMap::new();
    let mut previous = vec![usize::MAX; input.len()];
    let mut at = 0usize;
    while at < input.len() {
        let limit = (input.len() - at - 1).min(MAX_LENGTH);
        let (mut length, mut distance) = (0, 0);
        if limit >= MIN_LENGTH {
            let mut candidate = latest
                .get(&[input[at], input[at + 1], input[at + 2]])
                .copied();
            for _ in 0..MAX_TRIES {
                let Some(start) = candidate.filter(|c| at - c <= MAX_DISTANCE) else {
                    break;
                };
                let same = (0..limit.min(at - start))
                    .take_while(|&i| input[start + i] == input[at + i])
                    .count();
                if same > length {
                    (length, distance) = (same, at - start);
                }
                candidate = Some(previous[start]).filter(|&p| p != usize::MAX);
            }
        }
        if length >= MIN_LENGTH {
            writer.write_bit(1); // back-reference
            writer.write_bit(0); // explicit length
            write_cx_run(&mut writer, (length - 2) as u32);
            if distance > 0xFF {
                writer.write_bit(0);
                write_cx_run(&mut writer, (distance >> 8) as u32);
            } else {
                writer.write_bit(1);
            }
            writer.write_bits((distance & 0xFF) as u32, 8);
        } else {
            length = 1;
            writer.write_bit(0);
            writer.write_bits(u32::from(input[at]), 8);
        }
        for (i, key) in input.windows(3).enumerate().skip(at).take(length) {
            if let Some(p) = latest.insert([key[0], key[1], key[2]], i) {
                previous[i] = p;
            }
        }
        at += length;
    }
    write_cx_eos(&mut writer);
    writer.data
}

/// Wrap one compressed CX stream in a length-prefixed chain.
pub fn compress_cx_chain(input: &[u8]) -> Vec<u8> {
    let segment = compress_cx(input);
    let mut out = Vec::with_capacity(segment.len() + 8);
    out.extend_from_slice(&(segment.len() as u32).to_le_bytes());
    out.extend_from_slice(&segment);
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

/// Decompress one CX stream. `expected_size` is a hard upper bound for output.
pub fn decompress_cx(input: &[u8], expected_size: usize) -> Result<Vec<u8>> {
    let first = *input.first().ok_or_else(|| Error::Compression {
        structure: "CX stream",
        detail: "empty".into(),
    })?;
    let mode = first & 0x07;
    if mode < 3 {
        return Err(Error::Unsupported {
            what: "CX compression mode",
            detail: format!("{mode}"),
        });
    }
    let mut reader = BitReader::new(input, 3);
    let mut out = Vec::with_capacity(expected_size.min(1 << 20));
    while !reader.exhausted() {
        if reader.read_bit()? == 0 {
            let literal = reader.read_bits(8)? as u8;
            if out.len() >= expected_size {
                return Err(Error::Compression {
                    structure: "CX stream",
                    detail: "literal exceeds declared output size".into(),
                });
            }
            out.push(literal);
            continue;
        }

        // Bit 1 means "minimum length" (2 bytes); bit 0 means an explicit
        // run-coded length.
        let extra_len = if reader.read_bit()? == 0 {
            reader.read_run()?
        } else {
            0
        };
        let length = extra_len + 2;
        if length >= 0x102 {
            break; // end-of-stream marker
        }

        let mut distance = 0u32;
        if length > 2 && reader.read_bit()? == 0 {
            distance = reader.read_run()? << 8;
        }
        distance |= reader.read_bits(8)?;
        let (distance, length) = (distance as usize, length as usize);
        if distance == 0 || distance > out.len() {
            return Err(Error::Compression {
                structure: "CX stream",
                detail: format!(
                    "back-reference distance {distance} exceeds output {}",
                    out.len()
                ),
            });
        }
        if out.len() + length > expected_size {
            return Err(Error::Compression {
                structure: "CX stream",
                detail: "back-reference exceeds declared output size".into(),
            });
        }
        // Copy byte-wise because runs may overlap.
        for _ in 0..length {
            let b = out[out.len() - distance];
            out.push(b);
        }
    }
    Ok(out)
}

/// Flag in the length of a segment that is stored without compression.
const CX_STORED: u32 = 0x8000_0000;

/// Decompress the length-prefixed CX segment chain used for superblocks,
/// BDB bodies and name tables. Concatenated output stops at `expected_size`.
pub fn decompress_cx_chain(input: &[u8], expected_size: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(expected_size.min(1 << 20));
    let mut cursor = 0usize;
    while out.len() < expected_size {
        let Some(len_bytes) = input.get(cursor..cursor + 4) else {
            break;
        };
        let length = u32::from_le_bytes(len_bytes.try_into().expect("4-byte slice"));
        let seg_len = (length & !CX_STORED) as usize;
        if seg_len == 0 {
            break;
        }
        let start = cursor + 4;
        let end = start
            .checked_add(seg_len)
            .ok_or_else(|| Error::Compression {
                structure: "CX chain",
                detail: "segment length overflow".into(),
            })?;
        let seg = input.get(start..end).ok_or_else(|| Error::Compression {
            structure: "CX chain",
            detail: format!("segment at {cursor} declares {seg_len} bytes but is truncated"),
        })?;
        if length & CX_STORED != 0 {
            out.extend_from_slice(&seg[..seg.len().min(expected_size - out.len())]);
        } else {
            let part = decompress_cx(seg, expected_size - out.len())?;
            if part.is_empty() {
                break;
            }
            out.extend_from_slice(&part);
        }
        cursor = end;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_unsupported_modes_are_errors() {
        assert!(decompress_cx(&[], 16).is_err());
        assert!(matches!(
            decompress_cx(&[2, 0, 0], 16),
            Err(Error::Unsupported { .. })
        ));
    }

    #[test]
    fn chains_may_contain_stored_segments() {
        let mut chain = (CX_STORED | 3).to_le_bytes().to_vec();
        chain.extend_from_slice(b"abc");
        let packed = compress_cx(b"defdefdef");
        chain.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        chain.extend_from_slice(&packed);
        assert_eq!(decompress_cx_chain(&chain, 12).unwrap(), b"abcdefdefdef");
        assert_eq!(decompress_cx_chain(&chain, 2).unwrap(), b"ab");
        assert!(decompress_cx_chain(&chain[..6], 12).is_err());
    }

    #[test]
    fn rejects_backreference_before_start() {
        // mode=7, tag=1, min-length=1, low distance byte 0 -> invalid distance
        assert!(decompress_cx(&[0b0001_1111, 0, 0, 0], 64).is_err());
    }

    #[test]
    fn decodes_a_chain_of_one_literal_segment() {
        // Build a CX stream for the single byte 'A' (0x41), then EOS.
        // Bits are written LSB-first: mode 7 (3 bits), literal tag 0,
        // 8 bits 0x41, then tag 1, min-length bit 1, length run for 0x100:
        // zeros=8 -> implicit terminator, width 9, value=0x100-0x1FF? Use
        // 0x100 raw run-code: width 9 means bias 511, which is > 0x102;
        // instead width 8 (7 zeros + one + 8 bits value=0) gives bias 255 ->
        // length 257 -> end marker.
        // Directly hand-encode via a tiny bit writer in this test.
        struct Bits(Vec<u8>, usize);
        impl Bits {
            fn bit(&mut self, b: u8) {
                let idx = self.1;
                if idx % 8 == 0 {
                    self.0.push(0);
                }
                self.0[idx / 8] |= b << (idx % 8);
                self.1 += 1;
            }
            fn value(&mut self, v: u32, count: u32) {
                for i in 0..count {
                    self.bit(((v >> i) & 1) as u8);
                }
            }
        }
        let mut out = Bits(Vec::new(), 0);
        out.value(7, 3); // mode 7
        out.bit(0); // literal
        out.value(0x41, 8);
        // back-reference carrying the end marker: tag=1, min-len=0, run for
        // width 8: seven zeros, terminator 1, value 1 -> bias 255 + 1, plus
        // 2 = 258 (>= 0x102).
        out.bit(1);
        out.bit(0);
        for _ in 0..7 {
            out.bit(0);
        }
        out.bit(1);
        out.value(1, 8);
        assert_eq!(decompress_cx(&out.0, 10).unwrap(), b"A");
        // Wrap the compressed bytes in a u32 length prefix.
        let mut chain = (out.0.len() as u32).to_le_bytes().to_vec();
        chain.extend_from_slice(&out.0);
        chain.extend_from_slice(&[0u8; 4]);
        assert_eq!(decompress_cx_chain(&chain, 10).unwrap(), b"A");
    }

    #[test]
    fn literal_encoder_roundtrips_single_streams() {
        for data in [
            b"".as_slice(),
            b"A",
            b"nsf-lens",
            b"line1\r\nline2\0binary\xff",
            &vec![0u8; 513],
        ] {
            let encoded = compress_cx_literals(data);
            let decoded = decompress_cx(&encoded, data.len().max(1)).unwrap();
            assert_eq!(decoded, data);
        }
    }

    #[test]
    fn literal_encoder_roundtrips_chains() {
        for data in [b"".as_slice(), b"A", b"chain body", &vec![0xA5u8; 1025]] {
            let encoded = compress_cx_chain_literals(data);
            let decoded = decompress_cx_chain(&encoded, data.len()).unwrap();
            assert_eq!(decoded, data);
        }
    }

    #[test]
    fn run_encoder_roundtrips_runs_and_mixed_data() {
        let mut mixed = b"abc\0\0\0\0\0\0\0xyz".to_vec();
        mixed.extend(vec![0u8; 700]);
        mixed.extend(b"tail");
        mixed.extend(vec![0xAAu8; 1000]);
        for data in [b"".as_slice(), b"aaa", b"aaaab", &mixed] {
            let encoded = compress_cx(data);
            let decoded = decompress_cx(&encoded, data.len().max(1)).unwrap();
            assert_eq!(decoded, data);
            assert!(encoded.len() <= compress_cx_literals(data).len() + 2);
            let chained = compress_cx_chain(data);
            assert_eq!(decompress_cx_chain(&chained, data.len()).unwrap(), data);
        }
    }

    /// Notes reads no stream with overlapping or longer back-references, or one
    /// that ends with a back-reference.
    #[test]
    fn compressed_streams_follow_the_rules_of_notes() {
        let mut data = vec![0u8; 3000];
        data.extend((0..4000u32).map(|i| ((i * i) >> 7) as u8));
        data.extend_from_within(1000..6000);
        data.extend([7; 5]);
        let stream = compress_cx(&data);
        assert_eq!(decompress_cx(&stream, data.len()).unwrap(), data);
        assert!(stream.len() < data.len());
        assert_eq!(stream[0] & 7, 4);
        let mut reader = BitReader::new(&stream, 3);
        let mut last_is_literal = false;
        loop {
            if reader.read_bit().unwrap() == 0 {
                reader.read_bits(8).unwrap();
                last_is_literal = true;
                continue;
            }
            assert_eq!(reader.read_bit().unwrap(), 0);
            let length = reader.read_run().unwrap() + 2;
            if length >= 0x102 {
                break;
            }
            let far = reader.read_bit().unwrap() == 0;
            let high = if far {
                reader.read_run().unwrap() << 8
            } else {
                0
            };
            let distance = high | reader.read_bits(8).unwrap();
            assert!(length <= 256 && distance >= length, "{length} {distance}");
            last_is_literal = false;
        }
        assert!(last_is_literal);
    }
}

//! Compress files with LZ1, the way Notes does it for attachments.
//!
//! [`crate::attachment`] describes the format and reads it. The limits here are
//! those of the files that Notes compresses itself, so that its own reader never
//! meets anything unusual.

use crate::attachment::{LZ1_COMPRESSED, LZ1_LAST, LZ1_STORED};

const CHUNK: usize = 16_384;
/// A shorter rest belongs to the chunk before it.
const MIN_CHUNK: usize = 256;
/// The format could express more, but Notes does not use it.
const MAX_DISTANCE: usize = 4_740;
const MAX_LENGTH: usize = 1_097;
const LITERAL_BITS: usize = 9;
/// Earlier places with the same three bytes that are compared.
const MAX_TRIES: usize = 48;
const NONE: u16 = u16::MAX;

/// Compress a file as Notes stores it with the compression type 2.
///
/// The result can be longer than the input, by up to 10 bytes for each chunk of
/// 16 KB; the file is then better stored as it is.
pub fn compress_lz1(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 2);
    let mut rest = input;
    loop {
        let size = if rest.len() < CHUNK + MIN_CHUNK {
            rest.len()
        } else {
            CHUNK
        };
        let (chunk, tail) = rest.split_at(size);
        rest = tail;
        let packed = compress_chunk(chunk);
        // Notes keeps a chunk as it is unless an eighth of it is saved.
        let (kind, data) = if packed.len() < size - size / 8 {
            (LZ1_COMPRESSED, &packed[..])
        } else {
            (LZ1_STORED, chunk)
        };
        let last = if rest.is_empty() { LZ1_LAST } else { 0 };
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((size as u32).to_le_bytes());
        out.extend((kind | last).to_le_bytes());
        out.extend(data);
        if rest.is_empty() {
            return out;
        }
    }
}

/// Bytes that occurred before, `distance` bytes earlier.
#[derive(Clone, Copy, Default)]
struct Match {
    distance: usize,
    length: usize,
    /// Bits that it saves over single bytes.
    saved: usize,
}

impl Match {
    fn new(distance: usize, length: usize) -> Self {
        let place = match distance {
            0..=128 => 9,
            129..=1920 => 13,
            _ => 17,
        };
        let size = match length {
            0..=9 => 4,
            10..=73 => 8,
            _ => 12,
        };
        Self {
            distance,
            length,
            saved: (length * LITERAL_BITS).saturating_sub(place + size),
        }
    }
}

/// Where the bytes at each place of a chunk occurred before.
struct Places<'a> {
    input: &'a [u8],
    /// Latest place of each pair of bytes, and of each three by their hash.
    pairs: Vec<u16>,
    threes: Vec<u16>,
    previous: Vec<u16>,
    known: usize,
}

impl<'a> Places<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            pairs: vec![NONE; 1 << 16],
            threes: vec![NONE; 1 << 13],
            previous: vec![NONE; input.len()],
            known: 0,
        }
    }

    fn pair(&self, at: usize) -> usize {
        usize::from(self.input[at]) << 8 | usize::from(self.input[at + 1])
    }

    fn three(&self, at: usize) -> usize {
        let key = (self.pair(at) as u32) << 8 | u32::from(self.input[at + 2]);
        (key.wrapping_mul(0x9E37_79B1) >> 19) as usize
    }

    /// Take in all places before `at`.
    fn advance(&mut self, at: usize) {
        for place in self.known..at.min(self.input.len().saturating_sub(2)) {
            let (pair, three) = (self.pair(place), self.three(place));
            self.pairs[pair] = place as u16;
            self.previous[place] = std::mem::replace(&mut self.threes[three], place as u16);
        }
        self.known = self.known.max(at);
    }

    /// The match that saves most at a place. The last byte of a chunk is never
    /// part of one.
    fn best(&mut self, at: usize) -> Match {
        self.advance(at);
        let limit = (self.input.len() - 1 - at).min(MAX_LENGTH);
        let mut best = Match::default();
        if limit < 2 {
            return best;
        }
        let bytes = &self.input[at..at + limit];
        let mut check = |start: usize| {
            let before = self.input[start..].iter().zip(bytes);
            let length = before.take_while(|(a, b)| a == b).count();
            let found = Match::new(at - start, length);
            if length >= 2 && found.saved > best.saved {
                best = found;
            }
            length == limit
        };
        let near = |start: &u16| *start != NONE && at - usize::from(*start) <= MAX_DISTANCE;
        if let Some(start) = Some(self.pairs[self.pair(at)]).filter(near) {
            check(start.into());
        }
        if limit > 2 {
            let mut place = Some(self.threes[self.three(at)]).filter(near);
            for _ in 0..MAX_TRIES {
                let Some(start) = place else { break };
                if check(start.into()) {
                    break;
                }
                place = Some(self.previous[usize::from(start)]).filter(near);
            }
        }
        best
    }
}

fn compress_chunk(input: &[u8]) -> Vec<u8> {
    let mut bits = Bits::default();
    let mut places = Places::new(input);
    let mut at = 0;
    let mut next = None;
    while at < input.len() {
        let found = next.take().unwrap_or_else(|| places.best(at));
        if found.saved > 0 {
            // A single byte first, if that leads to a better match.
            let later = places.best(at + 1);
            if later.saved <= found.saved {
                bits.reference(found);
                at += found.length;
                continue;
            }
            next = Some(later);
        }
        bits.push(input[at].into(), LITERAL_BITS as u32);
        at += 1;
    }
    bits.push(0x1F_FFFF >> 4, 17);
    bits.finish()
}

/// Bits from the most significant one on.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    rest: u64,
    count: u32,
}

impl Bits {
    fn push(&mut self, value: u32, count: u32) {
        self.rest = self.rest << count | u64::from(value);
        self.count += count;
        while self.count >= 8 {
            self.count -= 8;
            self.bytes.push((self.rest >> self.count) as u8);
        }
    }

    fn reference(&mut self, found: Match) {
        let (distance, length) = (found.distance as u32, found.length as u32);
        match distance {
            0..=128 => self.push(0b10 << 7 | (distance - 1), 9),
            129..=1920 => self.push(0b11 << 11 | (distance - 129), 13),
            _ => self.push(0b11111 << 12 | (distance - 1921), 17),
        }
        match length {
            0..=9 => self.push(length - 2, 4),
            10..=73 => self.push(8 << 4 | (length - 10), 8),
            _ => self.push(12 << 8 | (length - 74), 12),
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.push(0, 8 - self.count);
        }
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachment::decompress_lz1;

    /// Stored size, original size and flags of all chunks.
    fn chunks(mut data: &[u8]) -> Vec<(usize, usize, u16)> {
        let mut found = Vec::new();
        while !data.is_empty() {
            let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
            let stored = word(0) as usize;
            let flags = u16::from_le_bytes([data[8], data[9]]);
            found.push((stored, word(4) as usize, flags));
            data = &data[10 + stored..];
        }
        found
    }

    fn noise(count: usize, range: u32) -> Vec<u8> {
        let mut state = 7u32;
        let mut next = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((state >> 16) % range) as u8
        };
        (0..count).map(|_| next()).collect()
    }

    #[test]
    fn compressed_files_are_read_back() {
        let text = b"The quick brown fox jumps over the lazy dog. ".repeat(3000);
        for size in [
            1, 2, 3, 4, 100, 16_383, 16_384, 16_385, 16_639, 16_640, 100_000,
        ] {
            for data in [&text[..size], &noise(size, 3), &noise(size, 256)] {
                assert_eq!(decompress_lz1(&compress_lz1(data)).unwrap(), data);
            }
        }
        // Every length and the borders of the distances.
        for length in (2..=1100).step_by(3) {
            for distance in [1, 2, 128, 129, 1920, 1921, MAX_DISTANCE, MAX_DISTANCE + 1] {
                let mut data = noise(distance, 256);
                (0..length).for_each(|_| data.push(data[data.len() - distance]));
                data.push(0);
                assert_eq!(decompress_lz1(&compress_lz1(&data)).unwrap(), data);
            }
        }
    }

    #[test]
    fn chunks_are_divided_as_notes_does_it() {
        let same = |size| chunks(&compress_lz1(&vec![b'a'; size]));
        // Notes needs 7 bytes for this one, too.
        assert_eq!(same(100), [(7, 100, 5)]);
        assert_eq!(same(16_386).len(), 1);
        let sizes: Vec<_> = same(34_384).iter().map(|c| (c.1, c.2)).collect();
        assert_eq!(sizes, [(16_384, 1), (16_384, 1), (1_616, 5)]);
        let mut mixed = noise(16_384, 256);
        mixed.extend(vec![b'a'; 500]);
        let found = chunks(&compress_lz1(&mixed));
        assert_eq!(found[0], (16_384, 16_384, 2));
        assert_eq!((found[1].1, found[1].2), (500, 5));
    }
}

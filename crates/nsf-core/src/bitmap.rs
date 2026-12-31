//! Pictures in the format of old Notes versions, and their conversion to PNG.

use crate::cd::CdRecord;

const HEADER: u16 = 0x95;
const SEGMENT: u16 = 0x96;
const COLOR_TABLE: u16 = 0x97;
const PATTERN_TABLE: u16 = 0x98;
const TRANSPARENT_TABLE: u16 = 0xC5;

const SEGMENT_HEADER_LEN: usize = 12;
/// A pattern has eight pixels, but takes the place of eight colors.
const PATTERN_LEN: usize = 24;
const PATTERN_PIXELS: usize = 8;
/// Larger pictures only come from damaged data.
const MAX_PIXELS: usize = 1 << 26;

/// A picture whose pixels are numbers of colors.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Bitmap {
    pub width: u16,
    pub height: u16,
    /// One byte per pixel, line by line.
    pixels: Vec<u8>,
    colors: Vec<[u8; 3]>,
    transparent: Vec<[u8; 3]>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BitmapError {
    /// Its colors are stored in a way that is not known.
    Unsupported,
    Damaged,
}

/// The picture that starts with the first record, and the number of its
/// records.
pub(crate) fn read_bitmap(records: &[CdRecord<'_>]) -> (Result<Bitmap, BitmapError>, usize) {
    let is_part = |r: &&CdRecord<'_>| {
        matches!(
            r.signature,
            SEGMENT | COLOR_TABLE | PATTERN_TABLE | TRANSPARENT_TABLE
        )
    };
    let parts = records.iter().skip(1).take_while(is_part).count();
    let used = (1 + parts).min(records.len());
    (decode(&records[..used]), used)
}

fn decode(records: &[CdRecord<'_>]) -> Result<Bitmap, BitmapError> {
    let Some((header, parts)) = records.split_first() else {
        return Err(BitmapError::Damaged);
    };
    let header = header.body;
    if records[0].signature != HEADER || header.len() < 32 {
        return Err(BitmapError::Damaged);
    }
    let word = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
    let (width, height) = (word(header, 16), word(header, 18));
    let (bits, segments) = (word(header, 20), word(header, 26));
    let part = |signature| parts.iter().find(|r| r.signature == signature);
    let body = |signature| part(signature).map_or(&[][..], |r| r.body);
    let mut colors = rgb(body(COLOR_TABLE));
    match bits {
        1 if colors.is_empty() => colors = vec![[0; 3], [255; 3]],
        1 => {}
        8 if !colors.is_empty() => {}
        _ => return Err(BitmapError::Unsupported),
    }
    let patterns = body(PATTERN_TABLE);
    let line_len = match bits {
        1 => usize::from(width).div_ceil(8),
        _ => usize::from(width),
    };

    let mut lines = 0;
    let mut data = Vec::new();
    let found = parts.iter().filter(|r| r.signature == SEGMENT);
    let size = usize::from(width) * usize::from(height);
    let complete = found.clone().count() == usize::from(segments);
    if !complete || size == 0 || size > MAX_PIXELS {
        return Err(BitmapError::Damaged);
    }
    for segment in found.map(|r| r.body) {
        if segment.len() < SEGMENT_HEADER_LEN {
            return Err(BitmapError::Damaged);
        }
        let (count, size) = (word(segment, 8), word(segment, 10));
        let packed = segment[SEGMENT_HEADER_LEN..].get(..size.into());
        let mut packed = packed.ok_or(BitmapError::Damaged)?;
        // A few bytes can stand for a long line, so more lines than the
        // picture has are not unpacked.
        lines += usize::from(count);
        if lines > usize::from(height) {
            return Err(BitmapError::Damaged);
        }
        for _ in 0..count {
            let line = unpack_line(&mut packed, line_len, patterns);
            data.extend(line.ok_or(BitmapError::Damaged)?);
        }
        if !packed.is_empty() {
            return Err(BitmapError::Damaged);
        }
    }
    if lines != usize::from(height) {
        return Err(BitmapError::Damaged);
    }
    if bits == 1 {
        let pixels = |line: &[u8]| -> Vec<u8> {
            let pixel = |x: usize| line[x / 8] >> (7 - x % 8) & 1;
            (0..width.into()).map(pixel).collect()
        };
        data = data.chunks_exact(line_len).flat_map(pixels).collect();
    }
    Ok(Bitmap {
        width,
        height,
        pixels: data,
        colors,
        transparent: rgb(body(TRANSPARENT_TABLE).get(4..).unwrap_or_default()),
    })
}

fn rgb(table: &[u8]) -> Vec<[u8; 3]> {
    let colors = table.chunks_exact(3).take(256);
    colors.map(|c| [c[0], c[1], c[2]]).collect()
}

/// One line. A code in the upper two bits tells what follows: 0 single
/// pixels, 1 a pattern with its count, 3 a repeated pixel.
fn unpack_line(packed: &mut &[u8], len: usize, patterns: &[u8]) -> Option<Vec<u8>> {
    let mut line = Vec::with_capacity(len);
    let mut take = |count: usize| {
        let part = packed.get(..count)?;
        *packed = &packed[count..];
        Some(part)
    };
    while line.len() < len {
        let code = take(1)?[0];
        let count = usize::from(code & 0x3F);
        match code >> 6 {
            0 => line.extend(take(count)?),
            1 if count == 0 => {
                let (times, number) = match take(2)? {
                    [times, number] => (usize::from(*times), usize::from(*number)),
                    _ => return None,
                };
                let at = number * PATTERN_LEN;
                let pattern = patterns.get(at..at + PATTERN_PIXELS)?;
                (0..times).for_each(|_| line.extend(pattern));
            }
            3 => line.resize(line.len() + count, take(1)?[0]),
            _ => return None,
        }
    }
    (line.len() == len).then_some(line)
}

impl Bitmap {
    pub fn to_png(&self) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend(u32::from(self.width).to_be_bytes());
        header.extend(u32::from(self.height).to_be_bytes());
        // Eight bits per pixel with a palette, not interlaced.
        header.extend([8, 3, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &header);

        // Notes shows numbers without a color in black.
        let highest = self.pixels.iter().copied().max().unwrap_or(0);
        let mut colors = self.colors.clone();
        colors.resize(colors.len().max(usize::from(highest) + 1), [0; 3]);
        chunk(&mut png, b"PLTE", &colors.concat());
        if !self.transparent.is_empty() {
            let alpha = |c| if self.transparent.contains(c) { 0 } else { 255 };
            let alpha: Vec<u8> = colors.iter().map(alpha).collect();
            chunk(&mut png, b"tRNS", &alpha);
        }

        let width = usize::from(self.width);
        let mut lines = Vec::with_capacity(self.pixels.len() + usize::from(self.height));
        let mut before: &[u8] = &[];
        for line in self.pixels.chunks_exact(width.max(1)) {
            if line == before {
                // The difference to the line above.
                lines.push(2);
                lines.resize(lines.len() + width, 0);
            } else {
                lines.push(0);
                lines.extend(line);
            }
            before = line;
        }
        chunk(&mut png, b"IDAT", &zlib(&lines));
        chunk(&mut png, b"IEND", &[]);
        png
    }
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend(kind);
    png.extend(data);
    let checksum = crc32(&png[start..]);
    png.extend(checksum.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            crc >> 1 ^ (0xEDB8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

/// Compresses only repeated bytes, which is enough for drawings (RFC 1950 and
/// 1951, one block with fixed codes).
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = Bits {
        bytes: vec![0x78, 0x01],
        free: 0,
    };
    out.push(0b011, 3);
    let mut at = 0;
    while at < data.len() {
        let before = at.checked_sub(1).map(|i| data[i]);
        let same = data[at..].iter().take(258);
        let same = same.take_while(|b| Some(**b) == before).count();
        if same >= 3 {
            out.length(same as u16);
            // One byte back.
            out.push(0, 5);
            at += same;
        } else {
            out.symbol(data[at].into());
            at += 1;
        }
    }
    out.symbol(256);
    let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65_521;
        (a, (b + a) % 65_521)
    });
    out.bytes.extend((b << 16 | a).to_be_bytes());
    out.bytes
}

struct Bits {
    bytes: Vec<u8>,
    /// Unused bits of the last byte.
    free: u32,
}

impl Bits {
    /// Appends bits, the lowest one first.
    fn push(&mut self, value: u32, count: u32) {
        for i in 0..count {
            if self.free == 0 {
                self.bytes.push(0);
                self.free = 8;
            }
            if let Some(last) = self.bytes.last_mut() {
                *last |= ((value >> i & 1) as u8) << (8 - self.free);
            }
            self.free -= 1;
        }
    }

    /// Appends a code of the fixed Huffman table, whose highest bit is first.
    fn symbol(&mut self, symbol: u32) {
        let (code, bits) = match symbol {
            0..=143 => (0x30 + symbol, 8),
            144..=255 => (0x190 + symbol - 144, 9),
            256..=279 => (symbol - 256, 7),
            _ => (0xC0 + symbol - 280, 8),
        };
        self.push(code.reverse_bits() >> (32 - bits), bits);
    }

    fn length(&mut self, length: u16) {
        const BASES: [u16; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        let code = BASES.partition_point(|base| *base <= length) - 1;
        let extra = match code {
            0..=7 | 28 => 0,
            _ => code as u32 / 4 - 1,
        };
        self.symbol(257 + code as u32);
        self.push(u32::from(length - BASES[code]), extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(width: u16, height: u16, bits: u16, lines: &[&[u8]]) -> Vec<(u16, Vec<u8>)> {
        let mut header = vec![0; 16];
        let words = [width, height, bits, 1, bits, 1, 0, 0];
        words.iter().for_each(|w| header.extend(w.to_le_bytes()));
        let data = lines.concat();
        let mut segment = vec![0; 8];
        segment.extend((lines.len() as u16).to_le_bytes());
        segment.extend((data.len() as u16).to_le_bytes());
        segment.extend(data);
        vec![(HEADER, header), (SEGMENT, segment)]
    }

    fn read(parts: &[(u16, Vec<u8>)]) -> Result<Bitmap, BitmapError> {
        let record = |(signature, body): &(u16, Vec<u8>)| CdRecord {
            signature: *signature,
            bytes: &[],
            body: Box::leak(body.clone().into_boxed_slice()),
        };
        let mut records: Vec<_> = parts.iter().map(record).collect();
        let used = records.len();
        records.push(record(&(0xFF85, Vec::new())));
        let (bitmap, count) = read_bitmap(&records);
        assert_eq!(count, used);
        bitmap
    }

    #[test]
    fn lines_are_unpacked() {
        let lines: [&[u8]; 2] = [
            &[0x40, 2, 1, 0xC4, 7],
            &[0xC3, 2, 1, 9, 0x40, 1, 0, 0x40, 1, 1],
        ];
        let mut parts = parts(20, 2, 8, &lines);
        assert_eq!(read(&parts), Err(BitmapError::Unsupported));
        parts.push((COLOR_TABLE, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(read(&parts), Err(BitmapError::Damaged));
        let mut patterns = vec![0xEE; 48];
        patterns[..8].copy_from_slice(&[0, 1, 2, 3, 4, 5, 6, 7]);
        patterns[24..32].copy_from_slice(&[1, 1, 1, 1, 2, 2, 2, 2]);
        parts.push((PATTERN_TABLE, patterns));
        let bitmap = read(&parts).unwrap();
        let first = [1, 1, 1, 1, 2, 2, 2, 2, 1, 1, 1, 1, 2, 2, 2, 2, 7, 7, 7, 7];
        let second = [2, 2, 2, 9, 0, 1, 2, 3, 4, 5, 6, 7, 1, 1, 1, 1, 2, 2, 2, 2];
        assert_eq!(bitmap.pixels, [first, second].concat());
        assert_eq!(bitmap.colors, [[1, 2, 3], [4, 5, 6]]);

        // A line that is too long, and codes without a meaning.
        for line in [&[0xD5, 1][..], &[0x94, 1], &[0x41, 1, 0], &[0xD4], &[0x14]] {
            parts[1] = super::tests::parts(20, 1, 8, &[line, &[0xD4, 1]])[1].clone();
            assert_eq!(read(&parts), Err(BitmapError::Damaged));
        }
    }

    #[test]
    fn lines_beyond_the_height_are_not_unpacked() {
        // Each segment has 20,000 lines of 2040 pixels in 60 KB.
        const SEGMENTS: u16 = 50;
        let lines = vec![&[0x40, 255, 0][..]; 20_000];
        let mut parts = parts(2040, 1, 8, &lines);
        parts[0].1[26..28].copy_from_slice(&SEGMENTS.to_le_bytes());
        let record = |signature, body| CdRecord {
            signature,
            bytes: &[],
            body,
        };
        let mut records = vec![record(HEADER, &parts[0].1)];
        records.extend((0..SEGMENTS).map(|_| record(SEGMENT, &parts[1].1)));
        records.push(record(COLOR_TABLE, &[1, 2, 3]));
        records.push(record(PATTERN_TABLE, &[0; PATTERN_LEN]));
        let start = std::time::Instant::now();
        let (bitmap, count) = read_bitmap(&records);
        assert_eq!((bitmap, count), (Err(BitmapError::Damaged), records.len()));
        assert!(start.elapsed().as_secs() < 1, "{:?}", start.elapsed());
    }

    #[test]
    fn pictures_with_two_colors_have_eight_pixels_per_byte() {
        let mut parts = parts(13, 2, 1, &[&[2, 0xFF, 0], &[2, 0x80, 8]]);
        let bitmap = read(&parts).unwrap();
        let first = [1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
        let second = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        assert_eq!(bitmap.pixels, [first, second].concat());
        assert_eq!(bitmap.colors, [[0; 3], [255; 3]]);
        parts.push((COLOR_TABLE, vec![255, 0, 0, 0, 255, 0]));
        assert_eq!(read(&parts).unwrap().colors, [[255, 0, 0], [0, 255, 0]]);
        parts[0].1[20] = 16;
        assert_eq!(read(&parts), Err(BitmapError::Unsupported));
    }

    #[test]
    fn png_has_colors_and_transparency() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let mut parts = parts(8, 2, 8, &[&[0xC8, 1], &[0xC8, 1]]);
        parts.insert(1, (TRANSPARENT_TABLE, vec![0, 0, 1, 0, 9, 8, 7]));
        parts.push((COLOR_TABLE, vec![9, 8, 7]));
        let png = read(&parts).unwrap().to_png();
        let has = |part: &[u8]| png.windows(part.len()).any(|w| w == part);
        assert!(has(b"IHDR\0\0\0\x08\0\0\0\x02\x08\x03\0\0\0"));
        assert!(has(b"\0\0\0\x06PLTE\x09\x08\x07\0\0\0"));
        assert!(has(b"\0\0\0\x02tRNS\0\xFF"));
        assert!(png.ends_with(b"\0\0\0\0IEND\xAE\x42\x60\x82"));
    }

    #[test]
    fn repeated_bytes_are_compressed() {
        // The same as other programs create with fixed codes.
        assert_eq!(zlib(b"a"), [0x78, 1, 0x4B, 4, 0, 0, 0x62, 0, 0x62]);
        assert!(zlib(&[0; 100_000]).len() < 800);
    }
}

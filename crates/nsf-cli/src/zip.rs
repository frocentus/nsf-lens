//! Reads ZIP archives, such as `.jar` files. Only the list of an archive on the disk
//! is kept in memory.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The record at the end, without its comment.
const END: usize = 22;
/// The head of an entry, without its name.
const HEAD: usize = 30;

/// Numbers in the order of the file, `None` behind its end.
pub struct Bytes<'a> {
    data: &'a [u8],
    pub at: usize,
    is_little: bool,
}

impl<'a> Bytes<'a> {
    pub fn new(data: &'a [u8], at: usize, is_little: bool) -> Self {
        Self {
            data,
            at,
            is_little,
        }
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let taken = self.data.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    pub fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        let bytes = self.take(2)?.try_into().ok()?;
        Some(match self.is_little {
            true => u16::from_le_bytes(bytes),
            false => u16::from_be_bytes(bytes),
        })
    }

    pub fn u32(&mut self) -> Option<u32> {
        let bytes = self.take(4)?.try_into().ok()?;
        Some(match self.is_little {
            true => u32::from_le_bytes(bytes),
            false => u32::from_be_bytes(bytes),
        })
    }

    pub fn size(&mut self) -> Option<usize> {
        usize::try_from(self.u32()?).ok()
    }
}

enum Source {
    Bytes(Vec<u8>),
    File(RefCell<File>, usize),
}

impl Source {
    fn size(&self) -> usize {
        match self {
            Self::Bytes(data) => data.len(),
            Self::File(_, size) => *size,
        }
    }

    fn read(&self, from: usize, count: usize) -> Option<Vec<u8>> {
        let end = from.checked_add(count)?;
        if end > self.size() {
            return None;
        }
        match self {
            Self::Bytes(data) => Some(data[from..end].to_vec()),
            Self::File(file, _) => {
                let mut file = file.borrow_mut();
                file.seek(SeekFrom::Start(from as u64)).ok()?;
                let mut data = vec![0; count];
                file.read_exact(&mut data).ok()?;
                Some(data)
            }
        }
    }
}

struct Entry {
    is_packed: bool,
    packed: usize,
    size: usize,
    offset: usize,
}

/// An archive with up to 65,535 files and less than 4 GB.
pub struct Archive {
    source: Source,
    entries: BTreeMap<String, Entry>,
}

impl Archive {
    pub fn of_bytes(data: Vec<u8>) -> Option<Self> {
        Self::open(Source::Bytes(data))
    }

    pub fn of_file(path: &Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let size = usize::try_from(file.metadata().ok()?.len()).ok()?;
        Self::open(Source::File(RefCell::new(file), size))
    }

    fn open(source: Source) -> Option<Self> {
        // Behind the last record, there can be a comment.
        let size = source.size();
        let last = size.checked_sub(END)?;
        let first = last.saturating_sub(0xFFFF);
        let tail = source.read(first, size - first)?;
        let end = (0..=last - first)
            .rev()
            .find(|&at| tail[at..].starts_with(b"PK\x05\x06"))?;
        let mut bytes = Bytes::new(&tail, end + 10, true);
        let count = bytes.u16()?;
        let (length, from) = (bytes.size()?, bytes.size()?);
        let list = source.read(from, length)?;
        let mut bytes = Bytes::new(&list, 0, true);
        let mut entries = BTreeMap::new();
        for _ in 0..count {
            if bytes.u32()? != 0x0201_4B50 {
                return None;
            }
            bytes.take(4)?;
            let is_encrypted = bytes.u16()? & 1 != 0;
            let method = bytes.u16()?;
            bytes.take(8)?;
            let (packed, size) = (bytes.size()?, bytes.size()?);
            let (name, extra, comment) = (bytes.u16()?, bytes.u16()?, bytes.u16()?);
            bytes.take(8)?;
            let offset = bytes.size()?;
            let name = String::from_utf8_lossy(bytes.take(name.into())?).into_owned();
            bytes.take(usize::from(extra) + usize::from(comment))?;
            if matches!(method, 0 | 8) && !is_encrypted && !name.ends_with('/') {
                let entry = Entry {
                    is_packed: method == 8,
                    packed,
                    size,
                    offset,
                };
                entries.insert(name, entry);
            }
        }
        Some(Self { source, entries })
    }

    /// The paths of the files in alphabetical order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// The contents of a file that is not larger than `most`.
    pub fn read(&self, name: &str, most: usize) -> Option<Vec<u8>> {
        let entry = self.entries.get(name)?;
        let head = self.source.read(entry.offset, HEAD)?;
        let mut bytes = Bytes::new(&head, 0, true);
        if bytes.u32()? != 0x0403_4B50 || entry.size > most {
            return None;
        }
        bytes.take(22)?;
        let (name, extra) = (bytes.u16()?, bytes.u16()?);
        let from = entry.offset + HEAD + usize::from(name) + usize::from(extra);
        let packed = self.source.read(from, entry.packed)?;
        match entry.is_packed {
            true => inflate(&packed, entry.size),
            false => Some(packed),
        }
    }
}

/// The bits of packed data, each byte from its lowest one.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> Option<usize> {
        let mut value = 0;
        for place in 0..count {
            let byte = self.data.get(self.at / 8)?;
            value |= usize::from(byte >> (self.at % 8) & 1) << place;
            self.at += 1;
        }
        Some(value)
    }

    fn symbol(&mut self, code: &Huffman) -> Option<usize> {
        let (mut value, mut first, mut index) = (0, 0, 0);
        for count in &code.counts[1..] {
            value = value << 1 | self.take(1)?;
            if value < first + count {
                return code.symbols.get(index + value - first).copied();
            }
            index += count;
            first = (first + count) << 1;
        }
        None
    }
}

struct Huffman {
    /// How many symbols have a code of each length.
    counts: [usize; 16],
    /// The symbols in the order of their codes.
    symbols: Vec<usize>,
}

impl Huffman {
    fn new(lengths: &[usize]) -> Self {
        let mut counts = [0; 16];
        for &length in lengths {
            counts[length] += 1;
        }
        counts[0] = 0;
        let mut symbols: Vec<_> = (0..lengths.len()).filter(|&s| lengths[s] > 0).collect();
        symbols.sort_by_key(|&s| (lengths[s], s));
        Self { counts, symbols }
    }
}

/// Unpacks data in the format *deflate* (RFC 1951).
fn inflate(data: &[u8], size: usize) -> Option<Vec<u8>> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut bits = Bits { data, at: 0 };
    let mut out = Vec::with_capacity(size);
    loop {
        let is_last = bits.take(1)? == 1;
        let (literals, distances) = match bits.take(2)? {
            0 => {
                bits.at = bits.at.next_multiple_of(8);
                let length = bits.take(16)?;
                bits.take(16)?;
                let from = bits.at / 8;
                out.extend_from_slice(data.get(from..from + length)?);
                bits.at += length * 8;
                if out.len() > size {
                    return None;
                }
                if is_last {
                    break;
                }
                continue;
            }
            1 => {
                let mut lengths = [8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                (Huffman::new(&lengths), Huffman::new(&[5; 30]))
            }
            2 => {
                let count = bits.take(5)? + 257;
                let all = count + bits.take(5)? + 1;
                let mut lengths = [0; 19];
                for &place in &ORDER[..bits.take(4)? + 4] {
                    lengths[place] = bits.take(3)?;
                }
                let code = Huffman::new(&lengths);
                let mut lengths = Vec::with_capacity(all);
                while lengths.len() < all {
                    let (length, times) = match bits.symbol(&code)? {
                        16 => (*lengths.last()?, 3 + bits.take(2)?),
                        17 => (0, 3 + bits.take(3)?),
                        18 => (0, 11 + bits.take(7)?),
                        length => (length, 1),
                    };
                    lengths.extend(std::iter::repeat(length).take(times));
                }
                (
                    Huffman::new(&lengths[..count]),
                    Huffman::new(lengths.get(count..all)?),
                )
            }
            _ => return None,
        };
        loop {
            let symbol = bits.symbol(&literals)?;
            let length = match symbol {
                0..=255 => {
                    out.push(symbol as u8);
                    if out.len() > size {
                        return None;
                    }
                    continue;
                }
                256 => break,
                257..=264 => symbol - 254,
                265..=284 => {
                    let extra = (symbol - 261) / 4;
                    ((4 + (symbol - 265) % 4) << extra) + 3 + bits.take(extra)?
                }
                285 => 258,
                _ => return None,
            };
            let symbol = bits.symbol(&distances)?;
            let distance = match symbol {
                0..=3 => symbol + 1,
                4..=29 => {
                    let extra = symbol / 2 - 1;
                    ((2 + symbol % 2) << extra) + 1 + bits.take(extra)?
                }
                _ => return None,
            };
            let from = out.len().checked_sub(distance)?;
            if out.len() + length > size {
                return None;
            }
            for at in from..from + length {
                out.push(out[at]);
            }
        }
        if is_last {
            break;
        }
    }
    (out.len() == size).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_all_kinds_of_blocks() {
        // Not packed, then with the fixed codes.
        assert_eq!(inflate(b"\x01\x03\x00\xFC\xFFabc", 3).unwrap(), b"abc");
        let packed = b"\x4B\x4C\x4A\x4E\x84\x21\x00";
        assert_eq!(inflate(packed, 12).unwrap(), b"abcabcabcabc");
        assert_eq!(inflate(packed, 11), None);
        assert_eq!(inflate(packed, 13), None);
        assert_eq!(inflate(&packed[..4], 12), None);
        assert_eq!(inflate(b"\x07", 0), None);
    }
}

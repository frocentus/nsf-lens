//! The index from universal IDs to note IDs.
//!
//! An extendible hash table in 4096-byte pages: a directory of leaf pages,
//! selected by the low bits of the hash, and in every leaf 31 doubly linked
//! chains. Each entry repeats the originator ID of its note. Layout and hash
//! function were derived from files written by Notes.

use std::collections::BTreeMap;

use nsf_core::{Error, Result};

use crate::edit::{damaged, put_u16, put_u32, u16_of, u32_of};

const PAGE: usize = 4096;
const SECTOR: usize = 512;
/// The first bytes of sectors 1 to 7 lend their low nibble to a write counter;
/// the original nibbles are kept here, behind the counter itself.
const NIBBLES: usize = 0x18;
/// Offsets inside a page are relative to this.
const BODY: usize = 0x20;
const LEAF: [u8; 2] = [0xAF, 0x1E];
const HEADER: [u8; 2] = [0x03, 0xEE];
const DIRECTORY_PAGE: u32 = 2;
const HEADER_PAGE: u32 = 3;

const COUNT: usize = 4;
const CHAINS: usize = 8;
const ENTRIES: usize = 0x88;
const ENTRY: usize = 38;

/// Universal ID, sequence number and sequence time.
pub(crate) const ORIGINATOR_ID: usize = 28;

fn unsupported(detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "universal ID index",
        detail: detail.into(),
    }
}

fn hash(unid: &[u8]) -> u32 {
    let [a, b, c, d] = [0, 4, 8, 12].map(|at| u32_of(unid, at));
    a ^ b ^ c ^ (a << 20) ^ (c << 8) ^ (c << 16) ^ (c << 24) ^ (d << 12) ^ (d << 20)
}

fn swap_nibbles(page: &mut [u8], store: bool) {
    let counter = page[NIBBLES] >> 4;
    for sector in 1..PAGE / SECTOR {
        let (at, shift) = (NIBBLES + sector / 2, 4 * (1 - sector % 2));
        let first = sector * SECTOR;
        if store {
            page[at] = page[at] & !(0xF << shift) | (page[first] & 0xF) << shift;
            page[first] = page[first] & 0xF0 | counter;
        } else {
            page[first] = page[first] & 0xF0 | (page[at] >> shift) & 0xF;
        }
    }
}

/// Where the pages of the index are.
pub(crate) struct IdIndex {
    leaves: BTreeMap<u32, usize>,
    directory: Vec<u32>,
    capacity: usize,
}

/// A decoded leaf page and the chain that belongs to one universal ID.
struct Leaf {
    offset: usize,
    page: Vec<u8>,
    chain: usize,
}

impl Leaf {
    fn body(&mut self) -> &mut [u8] {
        &mut self.page[BODY..]
    }

    /// The entry with this universal ID, as an offset in the body.
    fn find(&self, unid: &[u8]) -> Result<Option<usize>> {
        let body = &self.page[BODY..];
        let count = u16_of(body, COUNT);
        let (mut at, mut previous) = (u16_of(body, self.chain), 0);
        for _ in 0..=count {
            if at == 0 {
                return Ok(None);
            }
            let index = at.wrapping_sub(ENTRIES) / ENTRY;
            if at < ENTRIES
                || (at - ENTRIES) % ENTRY != 0
                || index >= count
                || u16_of(body, at + 2) != previous
            {
                break;
            }
            if body[at + 6..at + 22] == *unid {
                return Ok(Some(at));
            }
            previous = at;
            at = u16_of(body, at);
        }
        Err(damaged(self.offset, "universal ID index", "broken chain"))
    }

    fn write(mut self, file: &mut [u8]) {
        swap_nibbles(&mut self.page, true);
        file[self.offset..self.offset + PAGE].copy_from_slice(&self.page);
    }
}

impl IdIndex {
    pub(crate) fn locate(file: &[u8]) -> Result<Self> {
        let is_page = |at: usize, number: u32| {
            file.get(at..at + PAGE)
                .is_some_and(|p| u32_of(p, 0) == 0xFF00_0000 | number && u32_of(p, 4) == 4096)
        };
        let (mut leaves, mut header) = (BTreeMap::new(), None);
        for at in (0..file.len().saturating_sub(PAGE - 1)).step_by(256) {
            let page = &file[at..at + PAGE];
            if page[3] != 0xFF || u32_of(page, 4) as usize != PAGE {
                continue;
            }
            let number = u32_of(page, 0) & 0x00FF_FFFF;
            let twice = match page[BODY..BODY + 2] {
                [a, b] if [a, b] == LEAF => leaves.insert(number, at).is_some(),
                [a, b] if [a, b] == HEADER && number == HEADER_PAGE => header.replace(at).is_some(),
                _ => false,
            };
            if twice {
                return Err(unsupported(format!("page {number} exists twice")));
            }
        }
        // The first four pages lie next to each other.
        let missing = || unsupported("not found");
        let header = header.ok_or_else(missing)?;
        let directory = header.checked_sub(PAGE).ok_or_else(missing)?;
        if !is_page(directory, DIRECTORY_PAGE) {
            return Err(missing());
        }
        let body = &file[header + BODY..header + PAGE];
        let (depth, chains) = (usize::from(body[2]), body[3]);
        let size = u32_of(body, 0x24) as usize;
        if chains != 31
            || u32_of(body, 0x20) != DIRECTORY_PAGE
            || depth > 15
            || size != 1 << depth
            || BODY + 4 * size > SECTOR
        {
            return Err(unsupported("directory of unknown layout"));
        }
        let index = Self {
            directory: (0..size)
                .map(|i| u32_of(file, directory + BODY + 4 * i))
                .collect(),
            leaves,
            capacity: u16_of(body, 8),
        };
        if index.capacity > (PAGE - BODY - ENTRIES) / ENTRY {
            return Err(unsupported("leaf pages of unknown size"));
        }
        Ok(index)
    }

    fn leaf(&self, file: &[u8], unid: &[u8]) -> Result<Leaf> {
        let hash = hash(unid);
        let number = self.directory[hash as usize & (self.directory.len() - 1)];
        let offset = *self
            .leaves
            .get(&number)
            .ok_or_else(|| unsupported(format!("page {number} is missing")))?;
        let mut page = file[offset..offset + PAGE].to_vec();
        swap_nibbles(&mut page, false);
        let depth = u16_of(&page, BODY + 2);
        if depth > 15 || 1 << depth > self.directory.len() {
            return Err(damaged(offset, "universal ID index", "impossible depth"));
        }
        if u16_of(&page, BODY + COUNT) > self.capacity {
            return Err(damaged(offset, "universal ID index", "too many entries"));
        }
        let chain = 1 + (hash & (u32::MAX << depth)) as usize % 31;
        Ok(Leaf {
            offset,
            page,
            chain: CHAINS + 4 * chain,
        })
    }

    pub(crate) fn contains(&self, file: &[u8], unid: &[u8]) -> Result<bool> {
        Ok(self.leaf(file, unid)?.find(unid)?.is_some())
    }

    /// Add a note that is not in the index yet.
    pub(crate) fn insert(&self, file: &mut [u8], originator_id: &[u8], note: u32) -> Result<()> {
        let mut leaf = self.leaf(file, &originator_id[..16])?;
        if leaf.find(&originator_id[..16])?.is_some() {
            return Err(unsupported("the universal ID is already in use"));
        }
        let chain = leaf.chain;
        let body = leaf.body();
        let count = u16_of(body, COUNT);
        if count >= self.capacity {
            return Err(unsupported("no room for another note"));
        }
        let new = ENTRIES + count * ENTRY;
        let head = u16_of(body, chain);
        let entry = &mut body[new..new + ENTRY];
        entry.fill(0);
        put_u16(entry, 0, head, "chain")?;
        entry[6..6 + ORIGINATOR_ID].copy_from_slice(&originator_id[..ORIGINATOR_ID]);
        put_u32(entry, 34, note);
        put_u16(body, chain, new, "chain")?;
        // The old head, or the end of an empty chain, points back.
        let back = if head == 0 { chain + 2 } else { head + 2 };
        put_u16(body, back, new, "chain")?;
        put_u16(body, COUNT, count + 1, "count")?;
        leaf.write(file);
        Ok(())
    }

    /// Store a note's new sequence number and time.
    pub(crate) fn update(&self, file: &mut [u8], originator_id: &[u8], note: u32) -> Result<()> {
        let mut leaf = self.leaf(file, &originator_id[..16])?;
        let at = leaf
            .find(&originator_id[..16])?
            .filter(|&at| u32_of(&leaf.page, BODY + at + 34) == note)
            .ok_or_else(|| unsupported(format!("note {note:X} is missing")))?;
        leaf.body()[at + 6..at + 6 + ORIGINATOR_ID]
            .copy_from_slice(&originator_id[..ORIGINATOR_ID]);
        leaf.write(file);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;
    use nsf_core::Database;

    #[test]
    fn every_note_is_found_with_its_originator_id() {
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let index = IdIndex::locate(&seed).unwrap();
        for note in db.enumerate_notes().unwrap().notes {
            let record = db.note_record(&note).unwrap();
            let oid = &record[10..38];
            let leaf = index.leaf(&seed, &oid[..16]).unwrap();
            let at = leaf.find(&oid[..16]).unwrap().unwrap();
            let entry = &leaf.page[BODY + at..][..ENTRY];
            assert_eq!(entry[6..34], *oid);
            assert_eq!(u32_of(entry, 34), note.rrv_identifier);
        }
    }

    #[test]
    fn a_full_page_is_refused_and_nibbles_survive() {
        let mut file = embedded_seed_bytes().unwrap();
        let index = IdIndex::locate(&file).unwrap();
        let before = file.clone();
        let mut added = 0u32;
        let full = loop {
            // Always the same leaf page, all chains.
            let mut oid = [0u8; ORIGINATOR_ID];
            oid[..4].copy_from_slice(&(added << 4).to_le_bytes());
            oid[12] = 1;
            oid[16] = 1;
            oid[20] = (added * 37) as u8;
            if index.insert(&mut file, &oid, 0x1000 + added).is_err() {
                break oid;
            }
            assert!(index.contains(&file, &oid[..16]).unwrap());
            added += 1;
        };
        assert!(added > 50 && !index.contains(&file, &full[..16]).unwrap());
        for i in 0..added {
            let mut unid = [0u8; 16];
            unid[..4].copy_from_slice(&(i << 4).to_le_bytes());
            unid[12] = 1;
            assert!(index.contains(&file, &unid).unwrap());
        }
        let changed = before.iter().zip(&file).filter(|(a, b)| a != b).count();
        assert!(changed < PAGE);
    }
}

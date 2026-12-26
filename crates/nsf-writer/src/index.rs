//! The index from universal IDs to note IDs.
//!
//! An extendible hash table in 4096-byte pages: a directory of leaf pages,
//! selected by the low bits of the hash, and in every leaf 31 doubly linked
//! chains. Each entry repeats the originator ID of its note. A table outside
//! the index says where its pages are. Layout and hash function were derived
//! from files written by Notes.
//!
//! A second index of the same kind leads from names to design elements. The
//! writer does not maintain it but has Notes build it anew.

use nsf_core::{Error, Result, RrvIter, RrvLocation};

use crate::edit::{damaged, put_u16, put_u32, u16_of, u32_of, Image};
use crate::pages::PAGE as FILE_PAGE;

const PAGE: usize = 4096;
const SECTOR: usize = 512;
/// The first bytes of sectors 1 to 7 lend their low nibble to a write counter;
/// the original nibbles are kept here, behind the counter itself.
const NIBBLES: usize = 0x18;
/// Offsets inside a page are relative to this.
const BODY: usize = 0x20;
const PAGE_SIZE: usize = 4;
const LEAF: [u8; 2] = [0xAF, 0x1E];
const HEADER: [u8; 2] = [0x03, 0xEE];
/// The same for the index of names. Databases converted by Notes can have the
/// second one.
const NAME_HEADERS: [[u8; 2]; 2] = [[0x04, 0xEE], [0x03, 0xEE]];
/// In the file header: ID of the table of pages of the index of names.
const HEADER_NAME_INDEX: usize = 0x1B8;
/// Written there if there is no index. Notes creates and fills it then.
const NO_INDEX: u32 = u32::MAX;
const DIRECTORY_PAGE: usize = 2;
const HEADER_PAGE: usize = 3;

const DEPTH: usize = 2;
const COUNT: usize = 4;
const CHAINS: usize = 8;
const ENTRIES: usize = 0x88;
const ENTRY: usize = 38;
/// In the body of the header page. Databases with attachments have a second
/// index of this kind, whose keys are shorter.
const HEADER_KEY_SIZE: usize = 4;
const KEY_SIZE: usize = 16;
const HEADER_DIRECTORY: usize = 0x20;
const HEADER_DIRECTORY_SIZE: usize = 0x24;

/// The table of pages: a signature, its size, and an array of positions.
const TABLE: [u8; 2] = [0x1B, 0x00];
const TABLE_SIZE: usize = 2;
const TABLE_COUNT: usize = 0x10B;
const TABLE_CAPACITY: usize = 0x10F;
const TABLE_ENTRIES: usize = 0x113;
const TABLE_ENTRY: usize = 12;

/// Set in the note ID of a deleted note.
const DELETED: u32 = 0x8000_0000;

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
    /// ID and file offset of the table of pages.
    table_id: u32,
    table: usize,
    /// File offset of every page.
    pages: Vec<usize>,
    /// Page number of the leaf for every value of the low hash bits.
    directory: Vec<u32>,
    capacity: usize,
}

/// A decoded leaf page and the chain that belongs to one universal ID.
struct Leaf {
    number: u32,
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

    /// Add an entry at the head of the chain, as Notes does.
    fn push(&mut self, originator_id: &[u8], note: &[u8]) -> Result<()> {
        let chain = self.chain;
        let body = self.body();
        let count = u16_of(body, COUNT);
        let new = ENTRIES + count * ENTRY;
        let head = u16_of(body, chain);
        let entry = &mut body[new..new + ENTRY];
        entry.fill(0);
        put_u16(entry, 0, head, "chain")?;
        entry[6..6 + ORIGINATOR_ID].copy_from_slice(&originator_id[..ORIGINATOR_ID]);
        entry[34..38].copy_from_slice(&note[..4]);
        put_u16(body, chain, new, "chain")?;
        // The old head, or the end of an empty chain, points back.
        let back = if head == 0 { chain + 2 } else { head + 2 };
        put_u16(body, back, new, "chain")?;
        put_u16(body, COUNT, count + 1, "count")
    }

    fn write(self, file: &mut [u8]) {
        write_page(file, self.offset, self.page);
    }
}

fn read_page(file: &[u8], offset: usize) -> Vec<u8> {
    let mut page = file[offset..offset + PAGE].to_vec();
    swap_nibbles(&mut page, false);
    page
}

fn write_page(file: &mut [u8], offset: usize, mut page: Vec<u8>) {
    swap_nibbles(&mut page, true);
    file[offset..offset + PAGE].copy_from_slice(&page);
}

/// The places of all pages, if there is a table of pages at `table`.
fn page_table(file: &[u8], table: usize) -> Option<Vec<usize>> {
    let pages = listed_pages(file, table)?;
    let ours = |&(_, size): &(usize, usize)| size == PAGE;
    (pages.len() > HEADER_PAGE && pages.iter().all(ours))
        .then(|| pages.into_iter().map(|(at, _)| at).collect())
}

/// Offset and size of the pages of the index of a view. Its table is the same,
/// but there are pages of several sizes.
pub(crate) fn view_pages(file: &[u8], table: usize) -> Option<Vec<(usize, usize)>> {
    listed_pages(file, table)
}

fn listed_pages(file: &[u8], table: usize) -> Option<Vec<(usize, usize)>> {
    let head = file.get(table..table.checked_add(TABLE_ENTRIES)?)?;
    let count = u32_of(head, TABLE_COUNT) as usize;
    let capacity = u32_of(head, TABLE_CAPACITY) as usize;
    let size = TABLE_ENTRIES.checked_add(capacity.checked_mul(TABLE_ENTRY)?)?;
    if head[..2] != TABLE || u32_of(head, TABLE_SIZE) as usize != size || count > capacity {
        return None;
    }
    let entries = file.get(table + TABLE_ENTRIES..table.checked_add(size)?)?;
    let entries = entries.chunks_exact(TABLE_ENTRY).take(count).enumerate();
    entries
        .map(|(number, e)| {
            let at = u32_of(e, 0) as usize * FILE_PAGE;
            let page = file.get(at..at + BODY)?;
            let size = u16_of(page, PAGE_SIZE);
            let valid = u32_of(page, 0) as usize == 0xFF00_0000 | number
                && size.is_power_of_two()
                && size >= PAGE
                && at + size <= file.len();
            valid.then_some((at, size))
        })
        .collect()
}

/// The index of names in error messages. It is mostly not readable because
/// the database is open in Notes.
pub const NAME_INDEX: &str = "index of names";

/// Make Notes build the index of names anew when it opens the database next.
///
/// Its entries depend on rules of Notes about which elements can be found by
/// which name. If the head of the index has no signature, Notes releases the
/// index and fills a new one with all names.
pub(crate) fn invalidate_names(image: &mut Image<'_>) -> Result<()> {
    let id = u32_of(&image.bytes, HEADER_NAME_INDEX);
    if id == 0 || id == NO_INDEX {
        put_u32(&mut image.bytes, HEADER_NAME_INDEX, NO_INDEX);
        return Ok(());
    }
    let mut head = None;
    for (&offset, bucket) in &image.rrv {
        for entry in RrvIter::new(bucket, offset)?.1 {
            if let RrvLocation::FilePosition {
                file_position_pages,
            } = entry.location
            {
                if entry.rrv_identifier == id {
                    let table = file_position_pages as usize * FILE_PAGE;
                    head = page_table(&image.bytes, table).map(|p| p[HEADER_PAGE] + BODY);
                }
            }
        }
    }
    let signature = head
        .map(|at| &mut image.bytes[at..at + 2])
        .filter(|s| **s == [0, 0] || NAME_HEADERS.iter().any(|h| **s == *h))
        .ok_or_else(|| Error::Unsupported {
            what: NAME_INDEX,
            // Notes writes the head late when it fills a new index.
            detail: "unknown layout; is the database open in Notes?".into(),
        })?;
    signature.fill(0);
    Ok(())
}

/// Place of a hash value's chain in a leaf.
fn chain(hash: u32, depth: usize) -> usize {
    CHAINS + 4 * (1 + (hash & (u32::MAX << depth)) as usize % 31)
}

impl IdIndex {
    pub(crate) fn locate(image: &Image<'_>) -> Result<Self> {
        let file = &image.bytes[..];
        let mut found = None;
        for (&offset, bucket) in &image.rrv {
            for entry in RrvIter::new(bucket, offset)?.1 {
                let RrvLocation::FilePosition {
                    file_position_pages,
                } = entry.location
                else {
                    continue;
                };
                let table = file_position_pages as usize * FILE_PAGE;
                let Some(pages) = Self::pages(file, table) else {
                    continue;
                };
                if found
                    .replace((entry.rrv_identifier, table, pages))
                    .is_some()
                {
                    return Err(unsupported("exists twice"));
                }
            }
        }
        let (table_id, table, pages) = found.ok_or_else(|| unsupported("not found"))?;

        let body = &file[pages[HEADER_PAGE] + BODY..][..PAGE - BODY];
        let (depth, chains) = (usize::from(body[DEPTH]), body[3]);
        let size = u32_of(body, HEADER_DIRECTORY_SIZE) as usize;
        if chains != 31
            || u32_of(body, HEADER_DIRECTORY) as usize != DIRECTORY_PAGE
            || depth > 15
            || size != 1 << depth
            || BODY + 4 * size > PAGE
        {
            return Err(unsupported("directory of unknown layout"));
        }
        let directory = read_page(file, pages[DIRECTORY_PAGE]);
        let index = Self {
            table_id,
            table,
            directory: (0..size)
                .map(|i| u32_of(&directory, BODY + 4 * i))
                .collect(),
            capacity: u16_of(body, 8),
            pages,
        };
        if index.capacity == 0 || index.capacity > (PAGE - BODY - ENTRIES) / ENTRY {
            return Err(unsupported("leaf pages of unknown size"));
        }
        Ok(index)
    }

    /// Read the table of pages at `table`, if it is the one of this index.
    fn pages(file: &[u8], table: usize) -> Option<Vec<usize>> {
        let pages = page_table(file, table)?;
        let head = &file[pages[HEADER_PAGE] + BODY..];
        (head[..2] == HEADER && u16_of(head, HEADER_KEY_SIZE) == KEY_SIZE).then_some(pages)
    }

    fn leaf(&self, file: &[u8], unid: &[u8]) -> Result<Leaf> {
        let hash = hash(unid);
        let number = self.directory[hash as usize & (self.directory.len() - 1)];
        let offset = *self
            .pages
            .get(number as usize)
            .ok_or_else(|| unsupported(format!("page {number} is missing")))?;
        let page = read_page(file, offset);
        let depth = u16_of(&page, BODY + DEPTH);
        if page[BODY..BODY + 2] != LEAF || depth > 15 || 1 << depth > self.directory.len() {
            return Err(damaged(offset, "universal ID index", "impossible leaf"));
        }
        if u16_of(&page, BODY + COUNT) > self.capacity {
            return Err(damaged(offset, "universal ID index", "too many entries"));
        }
        Ok(Leaf {
            number,
            offset,
            page,
            chain: chain(hash, depth),
        })
    }

    pub(crate) fn contains(&self, file: &[u8], unid: &[u8]) -> Result<bool> {
        Ok(self.leaf(file, unid)?.find(unid)?.is_some())
    }

    /// Add a note that is not in the index yet.
    pub(crate) fn insert(
        &mut self,
        image: &mut Image<'_>,
        originator_id: &[u8],
        note: u32,
    ) -> Result<()> {
        loop {
            let mut leaf = self.leaf(&image.bytes, &originator_id[..16])?;
            if leaf.find(&originator_id[..16])?.is_some() {
                return Err(unsupported("the universal ID is already in use"));
            }
            if u16_of(leaf.body(), COUNT) < self.capacity {
                leaf.push(originator_id, &note.to_le_bytes())?;
                leaf.write(&mut image.bytes);
                return Ok(());
            }
            self.split(image, leaf)?;
        }
    }

    /// Distribute the entries of a full leaf over two, by one more bit of
    /// their hash values.
    fn split(&mut self, image: &mut Image<'_>, mut leaf: Leaf) -> Result<()> {
        let depth = u16_of(leaf.body(), DEPTH);
        if 1 << depth == self.directory.len() {
            self.double_directory(&mut image.bytes)?;
        }
        let number = self.pages.len() as u32;
        let offset = image.allocate(PAGE)?;
        self.add_page(image, offset)?;

        let old = leaf.page.clone();
        let body = leaf.body();
        put_u16(body, DEPTH, depth + 1, "depth")?;
        put_u16(body, COUNT, 0, "count")?;
        body[CHAINS..].fill(0);
        let mut new = Leaf {
            number,
            offset,
            page: leaf.page.clone(),
            chain: 0,
        };
        put_u32(&mut new.page, 0, 0xFF00_0000 | number);
        new.page[NIBBLES..NIBBLES + 4].copy_from_slice(&[0x10, 0, 0, 0]);
        for i in 0..u16_of(&old, BODY + COUNT) {
            let entry = &old[BODY + ENTRIES + i * ENTRY..][..ENTRY];
            let hash = hash(&entry[6..22]);
            let half = if hash >> depth & 1 == 0 {
                &mut leaf
            } else {
                &mut new
            };
            half.chain = chain(hash, depth + 1);
            half.push(&entry[6..], &entry[34..])?;
        }
        for (i, page) in self.directory.iter_mut().enumerate() {
            if *page == leaf.number && i >> depth & 1 == 1 {
                *page = new.number;
            }
        }
        leaf.write(&mut image.bytes);
        new.write(&mut image.bytes);
        let at = self.pages[DIRECTORY_PAGE];
        let mut directory = read_page(&image.bytes, at);
        for (i, page) in self.directory.iter().enumerate() {
            put_u32(&mut directory, BODY + 4 * i, *page);
        }
        write_page(&mut image.bytes, at, directory);
        Ok(())
    }

    fn double_directory(&mut self, file: &mut [u8]) -> Result<()> {
        let size = 2 * self.directory.len();
        if BODY + 4 * size > PAGE {
            return Err(unsupported("no room for another note"));
        }
        self.directory.extend_from_within(..);
        let body = self.pages[HEADER_PAGE] + BODY;
        file[body + DEPTH] += 1;
        put_u32(file, body + HEADER_DIRECTORY_SIZE, size as u32);
        Ok(())
    }

    /// Enter a new page into the table of pages. If the table is full it gets
    /// twice the size, and another place if necessary.
    fn add_page(&mut self, image: &mut Image<'_>, offset: usize) -> Result<()> {
        let count = self.pages.len();
        let capacity = u32_of(&image.bytes, self.table + TABLE_CAPACITY) as usize;
        if count == capacity {
            let old_len = TABLE_ENTRIES + TABLE_ENTRY * capacity;
            let len = old_len + TABLE_ENTRY * capacity;
            let old = self.table;
            if len.div_ceil(FILE_PAGE) > old_len.div_ceil(FILE_PAGE) {
                self.table = image.allocate(len)?;
                image.bytes.copy_within(old..old + old_len, self.table);
                let position = |at: usize| (at / FILE_PAGE) as u32;
                let (from, to) = (position(old), position(self.table));
                image.change_rrv_entry(self.table_id, |entry, low| {
                    (entry == from).then_some((to, low))
                })?;
                image.release(old, old_len)?;
            }
            let table = &mut image.bytes[self.table..self.table + len];
            for entry in table[old_len..].chunks_exact_mut(TABLE_ENTRY) {
                entry.fill(0);
                put_u32(entry, 4, u32::MAX);
            }
            put_u32(table, TABLE_SIZE, len as u32);
            put_u32(table, TABLE_CAPACITY, 2 * capacity as u32);
        }
        let table = &mut image.bytes[self.table..];
        let entry = &mut table[TABLE_ENTRIES + TABLE_ENTRY * count..][..TABLE_ENTRY];
        entry.fill(0);
        put_u32(entry, 0, (offset / FILE_PAGE) as u32);
        put_u32(entry, 4, 0xFFFF);
        put_u32(table, TABLE_COUNT, count as u32 + 1);
        self.pages.push(offset);
        Ok(())
    }

    /// Store a note's new sequence number and time.
    pub(crate) fn update(
        &self,
        image: &mut Image<'_>,
        originator_id: &[u8],
        note: u32,
    ) -> Result<()> {
        self.store(image, originator_id, |n| n == note, note)
    }

    /// Like [`IdIndex::update`], for a profile document. These have the mark of
    /// deleted notes all the time; without it, Notes cannot save them.
    pub(crate) fn update_profile(
        &self,
        image: &mut Image<'_>,
        originator_id: &[u8],
        note: u32,
    ) -> Result<()> {
        self.store(
            image,
            originator_id,
            |n| n & !DELETED == note,
            note | DELETED,
        )
    }

    /// Like [`IdIndex::insert`], for a profile document.
    pub(crate) fn insert_profile(
        &mut self,
        image: &mut Image<'_>,
        originator_id: &[u8],
        note: u32,
    ) -> Result<()> {
        self.insert(image, originator_id, note | DELETED)
    }

    /// Like [`IdIndex::update`], for a note that was in the trash.
    pub(crate) fn mark_restored(
        &self,
        image: &mut Image<'_>,
        originator_id: &[u8],
        note: u32,
    ) -> Result<()> {
        self.store(image, originator_id, |n| n & !DELETED == note, note)
    }
    /// Like [`IdIndex::update`], for a note that is deleted now.
    pub(crate) fn mark_deleted(
        &self,
        image: &mut Image<'_>,
        originator_id: &[u8],
        note: u32,
    ) -> Result<()> {
        self.store(
            image,
            originator_id,
            |n| n & !DELETED == note,
            note | DELETED,
        )
    }

    fn store(
        &self,
        image: &mut Image<'_>,
        originator_id: &[u8],
        found: impl Fn(u32) -> bool,
        new: u32,
    ) -> Result<()> {
        let mut leaf = self.leaf(&image.bytes, &originator_id[..16])?;
        let at = leaf
            .find(&originator_id[..16])?
            .filter(|&at| found(u32_of(&leaf.page, BODY + at + 34)))
            .ok_or_else(|| unsupported(format!("note {:X} is missing", new & !DELETED)))?;
        leaf.body()[at + 6..at + 6 + ORIGINATOR_ID]
            .copy_from_slice(&originator_id[..ORIGINATOR_ID]);
        put_u32(leaf.body(), at + 34, new);
        leaf.write(&mut image.bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;
    use nsf_core::Database;

    #[test]
    fn only_the_index_of_names_is_invalidated() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, None).unwrap();
        let before = image.bytes.clone();
        invalidate_names(&mut image).unwrap();
        let changed = |image: &Image<'_>| -> Vec<usize> {
            (0..before.len())
                .filter(|&i| image.bytes[i] != before[i])
                .collect()
        };
        let at = changed(&image);
        assert_eq!(at.len(), 2);
        assert!(NAME_HEADERS.contains(&[before[at[0]], before[at[1]]]));
        assert!(IdIndex::locate(&image).is_ok());
        // Once more before Notes has opened the database.
        invalidate_names(&mut image).unwrap();
        assert_eq!(changed(&image), at);

        // Without an index, Notes has to know that one is missing.
        put_u32(&mut image.bytes, HEADER_NAME_INDEX, 0);
        invalidate_names(&mut image).unwrap();
        assert_eq!(u32_of(&image.bytes, HEADER_NAME_INDEX), NO_INDEX);
        // Never touch something else.
        image.bytes[at[0]] = 0x55;
        let unreadable = |e: Error| {
            matches!(
                e,
                Error::Unsupported {
                    what: NAME_INDEX,
                    ..
                }
            )
        };
        put_u32(
            &mut image.bytes,
            HEADER_NAME_INDEX,
            u32_of(&before, HEADER_NAME_INDEX),
        );
        assert!(invalidate_names(&mut image).is_err_and(unreadable));
        put_u32(&mut image.bytes, HEADER_NAME_INDEX, 0xFFF2);
        assert!(invalidate_names(&mut image).is_err_and(unreadable));
    }

    #[test]
    fn every_note_is_found_with_its_originator_id() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let image = Image::new(&db, None).unwrap();
        let index = IdIndex::locate(&image).unwrap();
        for note in db.enumerate_notes().unwrap().notes {
            let record = db.note_record(&note).unwrap();
            let oid = &record[10..38];
            let leaf = index.leaf(&image.bytes, &oid[..16]).unwrap();
            let at = leaf.find(&oid[..16]).unwrap().unwrap();
            let entry = &leaf.page[BODY + at..][..ENTRY];
            assert_eq!(entry[6..34], *oid);
            assert_eq!(u32_of(entry, 34), note.rrv_identifier);
        }
    }

    #[test]
    fn a_note_that_is_marked_already_can_be_deleted_but_not_updated() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, None).unwrap();
        let index = IdIndex::locate(&image).unwrap();
        let note = db.enumerate_notes().unwrap().notes[0];
        let id = note.rrv_identifier;
        let oid = db.note_record(&note).unwrap()[10..38].to_vec();
        index.mark_deleted(&mut image, &oid, id).unwrap();
        assert!(index.update(&mut image, &oid, id).is_err());
        index.mark_deleted(&mut image, &oid, id).unwrap();
        assert!(index.mark_deleted(&mut image, &oid, id + 4).is_err());
    }

    #[test]
    fn the_index_grows_with_the_number_of_notes() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, None).unwrap();
        let mut index = IdIndex::locate(&image).unwrap();
        let (table, pages) = (index.table, index.pages.len());
        let notes = db.enumerate_notes().unwrap().notes;
        let oid = |i: u32| {
            let mut oid = [0u8; ORIGINATOR_ID];
            // Eight mixed bytes and a time, like a real universal ID.
            let mut mixed = (u64::from(i) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            oid[..8].copy_from_slice(&(mixed ^ (mixed >> 27)).to_le_bytes());
            oid[8..12].copy_from_slice(&[0x63, 0x42, 0x65, 0]);
            oid[12..16].copy_from_slice(&[0xD5, 0x8E, 0x25, 0xC1]);
            oid[16] = 1;
            oid
        };
        for i in 0..9000 {
            index.insert(&mut image, &oid(i), 0x1000 + 4 * i).unwrap();
        }
        assert!(index.directory.len() >= 128 && index.pages.len() > pages + 80);
        assert!(index.table != table);
        // The same after reading it again.
        let again = IdIndex::locate(&image).unwrap();
        assert_eq!(again.directory, index.directory);
        assert_eq!(again.pages, index.pages);
        for i in 0..9000 {
            let leaf = again.leaf(&image.bytes, &oid(i)[..16]).unwrap();
            let at = leaf.find(&oid(i)[..16]).unwrap().unwrap();
            assert_eq!(u32_of(&leaf.page, BODY + at + 34), 0x1000 + 4 * i);
        }
        for note in notes {
            let unid = &db.note_record(&note).unwrap()[10..26];
            assert!(again.contains(&image.bytes, unid).unwrap());
        }
    }
}

//! Take unused pages of the file into use, or enlarge the file.
//!
//! The allocation bitmaps have one bit per 256-byte page, set for a free page.
//! Each covers 8 MB; the superblock holds the current copy of the last one and
//! a descriptor for each. On top of that this module creates the two kinds of
//! blocks a database runs out of: summary buckets and RRV buckets.

use nsf_core::{Error, Result, RRV_HEADER_LEN};

use crate::edit::{damaged, put_u16, put_u32, u16_of, u32_of, Image};

pub(crate) const PAGE: usize = 256;
/// Everything new starts at a multiple of 4 KB, as in files written by Notes.
const ALIGN: usize = 16;
const BITMAP: usize = 4096;
const PAGES_PER_BITMAP: usize = BITMAP * 8;
const DESCRIPTOR: usize = 20;

/// Position of the current RRV bucket for everything but documents.
const HEADER_DATA_RRV_POSITION: usize = 0x14;
const HEADER_BITMAPS: usize = 0x3C;
const HEADER_RRV_POSITION: usize = 0x3E;
/// Lowest ID of a document.
const HEADER_FIRST_DOCUMENT_ID: usize = 0x42;
const HEADER_FILE_PAGES: usize = 0x58;
/// Counts how often space was allocated.
const HEADER_ALLOCATIONS: usize = 0x70;
/// Counts how often space was given back.
const HEADER_RELEASES: usize = 0x6C;
/// Pages with data: summary buckets, objects, and once more the note records,
/// rounded with every change.
const HEADER_DATA_PAGES: usize = 0x336;
/// Summary buckets that have ever held a note.
pub(crate) const HEADER_USED_BUCKETS: usize = 0x3B6;

/// Bucket sizes, their code in the bucket map, and the bytes behind the slot
/// table, where the nibble layer keeps the original values.
const BUCKET_SIZES: [(usize, u8, usize); 4] =
    [(8192, 3, 8), (16384, 4, 16), (32768, 5, 32), (63488, 6, 64)];
/// First byte of the first record in a bucket.
const BUCKET_DATA: usize = 68;

const RRV_BUCKET: usize = 4096;

fn full(detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "new space",
        detail: detail.into(),
    }
}

/// XOR of all 32-bit words; missing bytes at the end count as zero.
pub(crate) fn xor_words(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(0, |sum, chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum ^ u32::from_le_bytes(word)
    })
}

/// Free pages of one bitmap: longest run, first run, last run and checksum.
pub(crate) fn bitmap_summary(bits: &[u8]) -> [u8; 12] {
    let pages = bits.len() * 8;
    let (mut longest, mut run, mut leading) = (0, 0, None);
    for page in 0..pages {
        if bits[page / 8] >> (page % 8) & 1 != 0 {
            run += 1;
            longest = run.max(longest);
        } else {
            leading.get_or_insert(run);
            run = 0;
        }
    }
    let mut out = [0u8; 12];
    for (at, n) in [(0, longest), (2, leading.unwrap_or(run)), (4, run)] {
        out[at..at + 2].copy_from_slice(&(n as u16).to_le_bytes());
    }
    put_u32(&mut out, 6, xor_words(bits));
    out
}

impl Image<'_> {
    /// Offset of `len` unused bytes, filled with zeros.
    pub(crate) fn allocate(&mut self, len: usize) -> Result<usize> {
        self.allocate_at(len, ALIGN)
    }

    /// Room for the long values of a note or an attached file. Such objects
    /// start at any page and may be larger than the part of one bitmap.
    pub(crate) fn allocate_object(&mut self, size: usize) -> Result<usize> {
        let start = self.allocate_at(size, 1)?;
        self.count_data(size.div_ceil(PAGE) as i32);
        Ok(start)
    }

    pub(crate) fn release_object(&mut self, start: usize, size: usize) -> Result<()> {
        self.release(start, size)?;
        self.count_data(-(size.div_ceil(PAGE) as i32));
        Ok(())
    }

    /// Change the number of pages with data. Notes does not count them in some
    /// databases; there it is zero.
    fn count_data(&mut self, change: i32) {
        match u32_of(&self.bytes, HEADER_DATA_PAGES) {
            0 => {}
            n => put_u32(
                &mut self.bytes,
                HEADER_DATA_PAGES,
                n.wrapping_add_signed(change),
            ),
        }
    }

    /// Count a note record that had `old` bytes and has `new` bytes now.
    pub(crate) fn count_record(&mut self, old: usize, new: usize) {
        self.count_data(((new as f64 - old as f64) / PAGE as f64).round() as i32);
    }

    fn allocate_at(&mut self, len: usize, align: usize) -> Result<usize> {
        let bitmaps = self.superblock.header.number_of_bitmaps as usize;
        if self.layout.bitmap.len() != BITMAP
            || self.layout.bitmap_descriptors.len() != DESCRIPTOR * bitmaps
            || self.bitmap.len() != BITMAP * bitmaps
        {
            return Err(full("allocation bitmaps of unknown size"));
        }
        let pages = len.div_ceil(PAGE);
        let mut start = self.free_run(pages, align);
        for _ in 0..=pages.div_ceil(PAGES_PER_BITMAP) {
            if start.is_none() {
                self.add_bitmap()?;
                start = self.free_run(pages, align);
            }
        }
        let start = start.ok_or_else(|| full(format!("no {len} bytes in one piece")))?;
        self.mark(start, pages, false)?;
        let range = start * PAGE..(start + pages) * PAGE;
        if range.end > self.bytes.len() {
            self.bytes.resize(range.end, 0);
            put_u32(
                &mut self.bytes,
                HEADER_FILE_PAGES,
                (range.end / PAGE) as u32,
            );
        }
        self.bytes[range.clone()].fill(0);
        let count = u32_of(&self.bytes, HEADER_ALLOCATIONS).wrapping_add(1);
        put_u32(&mut self.bytes, HEADER_ALLOCATIONS, count);
        Ok(range.start)
    }

    /// Give back what [`Image::allocate`] or Notes allocated.
    pub(crate) fn release(&mut self, start: usize, len: usize) -> Result<()> {
        let pages = len.div_ceil(PAGE);
        self.bytes
            .get_mut(start..start + pages * PAGE)
            .ok_or_else(|| damaged(start, "released space", "outside the file"))?
            .fill(0xAA); // as Notes does
        let count = u32_of(&self.bytes, HEADER_RELEASES).wrapping_add(1);
        put_u32(&mut self.bytes, HEADER_RELEASES, count);
        self.mark(start / PAGE, pages, true)
    }

    /// The first run of free pages. Only objects, which need no alignment, may
    /// cross the border between two bitmaps.
    fn free_run(&self, pages: usize, align: usize) -> Option<usize> {
        let free = |page: usize| self.bitmap[page / 8] >> (page % 8) & 1 != 0;
        let mut start = 0;
        for page in 0..self.bitmap.len() * 8 {
            if align != 1 && page % PAGES_PER_BITMAP == 0 {
                start = page;
            }
            if !free(page) {
                start = (page + 1).next_multiple_of(align);
            } else if page + 1 == start + pages {
                return Some(start);
            }
        }
        None
    }

    /// Set the state of pages that all have the other state now.
    fn mark(&mut self, start: usize, pages: usize, free: bool) -> Result<()> {
        for page in start..start + pages {
            let byte = self
                .bitmap
                .get_mut(page / 8)
                .ok_or_else(|| damaged(page * PAGE, "allocation bitmap", "too short"))?;
            let bit = 1 << (page % 8);
            if (*byte & bit != 0) == free {
                return Err(damaged(page * PAGE, "allocation bitmap", "wrong state"));
            }
            *byte ^= bit;
        }
        for number in start / PAGES_PER_BITMAP..=(start + pages - 1) / PAGES_PER_BITMAP {
            self.store_bitmap(number)?;
        }
        Ok(())
    }

    fn store_bitmap(&mut self, number: usize) -> Result<()> {
        let bits = &self.bitmap[number * BITMAP..][..BITMAP];
        let at = self.layout.bitmap_descriptors.start + DESCRIPTOR * number;
        if at + DESCRIPTOR > self.layout.bitmap_descriptors.end {
            return Err(damaged(at, "allocation bitmap", "has no descriptor"));
        }
        let offset = u32_of(&self.body, at) as usize * PAGE;
        self.body[at + 6..at + 18].copy_from_slice(&bitmap_summary(bits));
        if (number + 1) * BITMAP == self.bitmap.len() {
            self.body[self.layout.bitmap.clone()].copy_from_slice(bits);
        } else {
            self.bytes
                .get_mut(offset..offset + BITMAP)
                .ok_or_else(|| damaged(offset, "allocation bitmap", "outside the file"))?
                .copy_from_slice(bits);
        }
        self.body_changed = true;
        Ok(())
    }

    /// Let the file grow by another 8 MB.
    fn add_bitmap(&mut self) -> Result<()> {
        let count = self.bitmap.len() / BITMAP;
        if u16_of(&self.bytes, HEADER_BITMAPS) != count {
            return Err(damaged(
                HEADER_BITMAPS,
                "number of bitmaps",
                "does not match",
            ));
        }
        // Up to now the superblock held the current copy of the last one.
        let last = self.layout.bitmap_descriptors.end - DESCRIPTOR;
        let offset = u32_of(&self.body, last) as usize * PAGE;
        let bits = self.bitmap[(count - 1) * BITMAP..].to_vec();
        self.bytes
            .get_mut(offset..offset + BITMAP)
            .ok_or_else(|| damaged(offset, "allocation bitmap", "outside the file"))?
            .copy_from_slice(&bits);

        self.bitmap.resize((count + 1) * BITMAP, 0xFF);
        let end = self.layout.bitmap_descriptors.end;
        self.body.splice(end..end, [0u8; DESCRIPTOR]);
        let header = &mut self.superblock.header;
        header.number_of_bitmaps += 1;
        header.uncompressed_size += DESCRIPTOR as u32;
        self.layout = nsf_core::SuperblockLayout::new(header, self.body.len())?;
        put_u16(
            &mut self.bytes,
            HEADER_BITMAPS,
            count + 1,
            "number of bitmaps",
        )?;
        self.store_bitmap(count)?;
        // This finds room in the new part at the latest.
        let position = self.allocate(BITMAP)?;
        put_u32(&mut self.body, end, (position / PAGE) as u32);
        Ok(())
    }

    /// Create an empty summary bucket that has room for a record and return
    /// its index.
    pub(crate) fn add_bucket(&mut self, record: usize) -> Result<usize> {
        let &(size, code, footer) = BUCKET_SIZES
            .iter()
            .find(|(size, ..)| 2 * record <= *size)
            .or(BUCKET_SIZES.last())
            .filter(|(size, _, footer)| BUCKET_DATA + record + 4 + footer <= *size)
            .ok_or_else(|| Error::Unsupported {
                what: "note",
                detail: format!("a record of {record} bytes fits into no bucket"),
            })?;
        if self.superblock.header.summary_descriptor_pages == 0 && self.buckets.is_empty() {
            self.create_bucket_map()?;
        }
        let bucket = self.buckets.len();
        let free = size - BUCKET_DATA - footer;
        let start = self.allocate(size)?;
        self.count_data((size / PAGE) as i32);
        let header = &mut self.bytes[start..start + BUCKET_DATA];
        header[..2].copy_from_slice(&[0x02, 0x42]);
        put_u32(header, 2, bucket as u32);
        put_u32(header, 6, size as u32);
        put_u16(header, 38, 1, "bucket")?;
        put_u16(header, 40, BUCKET_DATA, "end of data")?;
        put_u16(header, 42, free, "free space")?;
        put_u32(header, 50, footer as u32);
        put_u16(header, 60, 1, "bucket")?;
        header[66] = 1; // key of the nibble layer

        let added = self.add_to_bucket_map(start, code, free)?;
        debug_assert_eq!(added, bucket);
        Ok(bucket)
    }

    /// Create the next page of note IDs, or the first one for documents. The
    /// current one must be full.
    pub(crate) fn add_id_bucket(&mut self) -> Result<u32> {
        const ENTRIES: u32 = ((RRV_BUCKET - RRV_HEADER_LEN) / 8) as u32;
        let old = self.superblock.header.data_rrv_position;
        let resident = self.layout.rrv_bucket.clone();
        if (resident.len() != RRV_BUCKET && !(resident.is_empty() && old == 0))
            || u32_of(&self.bytes, HEADER_RRV_POSITION) != old
        {
            return Err(full("page of note IDs in an unknown place"));
        }
        let first = self.next_id_range()?;

        if resident.is_empty() {
            // The database has had no document until now.
            let zeros = [0u8; RRV_BUCKET];
            self.body.splice(resident.start..resident.start, zeros);
            let header = &mut self.superblock.header;
            header.rrv_bucket_size = RRV_BUCKET as u32;
            header.uncompressed_size += RRV_BUCKET as u32;
            self.layout = nsf_core::SuperblockLayout::new(header, self.body.len())?;
            put_u32(&mut self.bytes, HEADER_FIRST_DOCUMENT_ID, first);
        } else {
            // The old bucket is complete in the file from now on.
            let old_offset = old as usize * PAGE;
            let mut full_bucket = self.body[resident].to_vec();
            let checksum = xor_words(&full_bucket[RRV_HEADER_LEN..]);
            put_u32(&mut full_bucket, 18, checksum);
            self.bytes
                .get_mut(old_offset..old_offset + RRV_BUCKET)
                .ok_or_else(|| damaged(old_offset, "RRV bucket", "outside the file"))?
                .copy_from_slice(&full_bucket);
            self.rrv.insert(old_offset as u64, full_bucket);
        }

        let (position, bucket) = self.new_rrv_bucket(old, first)?;
        self.body[self.layout.rrv_bucket.clone()].copy_from_slice(&bucket);
        let header = &mut self.superblock.header;
        header.data_rrv_position = position;
        header.rrv_identifier_low = first;
        header.rrv_identifier_high = first + 4 * (ENTRIES - 1);
        put_u32(&mut self.bytes, HEADER_RRV_POSITION, position);
        self.body_changed = true;

        let mut descriptor = [0u8; 8];
        put_u32(&mut descriptor, 0, position);
        put_u32(&mut descriptor, 4, first);
        self.add_rrv_descriptor(&descriptor)?;
        Ok(first)
    }

    /// Create the next page of IDs for objects and other data. The current one
    /// must be full.
    pub(crate) fn add_data_id_bucket(&mut self) -> Result<u32> {
        let old = u32_of(&self.bytes, HEADER_DATA_RRV_POSITION);
        let first = self.next_id_range()?;
        let (position, _) = self.new_rrv_bucket(old, first)?;
        put_u32(&mut self.bytes, HEADER_DATA_RRV_POSITION, position);
        let mut descriptor = [0u8; 8];
        // The lowest bit tells these from the pages with the IDs of documents.
        put_u32(&mut descriptor, 0, position | 1);
        put_u32(&mut descriptor, 4, first);
        self.add_rrv_descriptor(&descriptor)?;
        Ok(first)
    }

    /// First ID behind all pages of IDs. Documents and data share the range.
    fn next_id_range(&self) -> Result<u32> {
        let ends = self.rrv.values().map(|b| {
            let entries = b.len().saturating_sub(RRV_HEADER_LEN) / 8;
            u64::from(u32_of(b, 6)) + 4 * entries as u64
        });
        ends.max()
            .and_then(|id| u32::try_from(id).ok())
            .filter(|&id| id < 0x7FFF_0000)
            .ok_or_else(|| full("no note IDs left"))
    }

    /// Store an empty RRV bucket and return its position and contents.
    fn new_rrv_bucket(&mut self, previous: u32, first: u32) -> Result<(u32, Vec<u8>)> {
        let start = self.allocate(RRV_BUCKET)?;
        let mut bucket = vec![0xFF; RRV_BUCKET];
        bucket[..RRV_HEADER_LEN].fill(0);
        bucket[0] = nsf_core::RRV_SIGNATURE;
        bucket[1] = RRV_HEADER_LEN as u8;
        put_u32(&mut bucket, 2, previous);
        put_u32(&mut bucket, 6, first);
        put_u16(&mut bucket, 16, 0x0100, "RRV bucket")?;
        self.bytes[start..start + RRV_BUCKET].copy_from_slice(&bucket);
        self.rrv.insert(start as u64, bucket.clone());
        Ok(((start / PAGE) as u32, bucket))
    }
}

/// Both checksums of every copy of the descriptor block.
#[cfg(test)]
pub(crate) fn check_descriptor_blocks(file: &[u8]) -> usize {
    use crate::names::{BLOCK_CHECKSUM, BLOCK_FOOTER, BLOCK_HEADER};
    let mut checked = 0;
    for slot in nsf_core::Info2::parse_at(file).unwrap().bdbs {
        let block = &file[slot.position_pages as usize * PAGE..][..slot.size_bytes as usize];
        if block[..2] != [1, 0] {
            continue;
        }
        let end = u32_of(block, 14) as usize - BLOCK_FOOTER;
        // Every segment, with its length in front, counts in whole words.
        let (mut body, mut sum) = (&block[BLOCK_HEADER..end], 0);
        while !body.is_empty() {
            let len = 4 + (u32_of(body, 0) & 0x7FFF_FFFF) as usize;
            sum ^= xor_words(&body[..len]);
            body = &body[len..];
        }
        assert_eq!(sum, u32_of(block, end + 8), "body");
        let mut header = block[..BLOCK_HEADER].to_vec();
        put_u32(&mut header, BLOCK_CHECKSUM, 0);
        assert_eq!(xor_words(&header), u32_of(block, BLOCK_CHECKSUM), "header");
        checked += 1;
    }
    checked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;
    use nsf_core::{Database, Timedate};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 0xC125_8ED5,
    };

    /// Reopen what was written.
    fn reopen(image: Image<'_>) -> Database {
        Database::open(&image.finish().unwrap()).unwrap()
    }

    #[test]
    fn descriptions_agree_with_those_written_by_notes() {
        let seed = embedded_seed_bytes().unwrap();
        assert!(check_descriptor_blocks(&seed) > 0);
        let db = Database::open(&seed).unwrap();
        let image = Image::new(&db, None).unwrap();
        let descriptors = &image.body[image.layout.bitmap_descriptors.clone()];
        for (bits, d) in image
            .bitmap
            .chunks(BITMAP)
            .zip(descriptors.chunks(DESCRIPTOR))
        {
            assert_eq!(bitmap_summary(bits)[..10], d[6..16]);
        }
        let pages = u32_of(&image.bytes, HEADER_FILE_PAGES) as usize;
        assert_eq!(pages * PAGE, seed.len());
    }

    #[test]
    fn allocated_space_is_free_before_and_used_afterwards() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let map = db.allocation_map().unwrap().unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut places = Vec::new();
        for len in [1, 4096, 8192, 63488, 700] {
            let at = image.allocate(len).unwrap();
            assert!(image.bytes[at..at + len].iter().all(|&b| b == 0));
            places.push(at / PAGE..(at + len).div_ceil(PAGE));
        }
        image.release(places[1].start * PAGE, 4096).unwrap();
        let after = reopen(image);
        let new = after.allocation_map().unwrap().unwrap();
        for page in 0..map.pages() {
            let ours = places.iter().filter(|r| r.contains(&(page as usize)));
            assert!(ours.clone().count() <= 1);
            let taken = ours.count() == 1 && !places[1].contains(&(page as usize));
            assert_eq!(
                new.is_allocated(page),
                Some(taken || map.is_allocated(page) == Some(true))
            );
        }
    }

    #[test]
    fn the_file_can_grow_beyond_one_bitmap() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        for _ in 0..150 {
            image.allocate(63488).unwrap();
        }
        let after = reopen(image);
        let superblock = after.freshest_superblock().unwrap().unwrap();
        assert_eq!(superblock.header.number_of_bitmaps, 2);
        assert_eq!(u16_of(after.bytes(), HEADER_BITMAPS), 2);
        let map = after.allocation_map().unwrap().unwrap();
        assert_eq!(map.pages() as usize, 2 * PAGES_PER_BITMAP);
        let body = after.superblock_body(&superblock).unwrap();
        let layout = nsf_core::SuperblockLayout::new(&superblock.header, body.len()).unwrap();
        for offset in layout.bitmap_offsets(&body) {
            assert_eq!(map.is_allocated(offset >> 8), Some(true));
        }
        let mut pages = (0..map.pages()).rev();
        let last = pages.find(|&p| map.is_allocated(p) == Some(true));
        assert_eq!((last.unwrap() as usize + 1) * PAGE, after.bytes().len());
        assert_eq!(
            after.enumerate_notes().unwrap().notes.len(),
            db.enumerate_notes().unwrap().notes.len()
        );
    }

    #[test]
    fn new_buckets_of_every_size_are_found_again() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let old = image.buckets.len();
        for i in 0..60 {
            let record = [100, 5000, 9000, 20_000, 60_000][i % 5];
            assert_eq!(image.add_bucket(record).unwrap(), old + i);
        }
        assert!(image.add_bucket(63_488).is_err());
        let after = reopen(image);
        assert_eq!(after.summary_bucket_offsets().unwrap().len(), old + 60);
        let map = after.summary_bucket_descriptors().unwrap();
        for (i, bucket) in map.iter().enumerate().skip(old) {
            let (size, code, _) = [
                BUCKET_SIZES[0],
                BUCKET_SIZES[1],
                BUCKET_SIZES[2],
                BUCKET_SIZES[3],
                BUCKET_SIZES[3],
            ][(i - old) % 5];
            assert_eq!(bucket.largest_free_bytes, code);
            assert_eq!(
                usize::from(bucket.second_largest_free_bytes),
                (size - 76) >> 8
            );
        }
    }

    #[test]
    fn a_new_page_of_note_ids_continues_the_old_ones() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let last = image.superblock.header.rrv_identifier_high;
        for i in 0..3 {
            let first = image.add_id_bucket().unwrap();
            assert_eq!(first, last + 4 + i * 508 * 4);
        }
        let names = db.bucket_descriptor_block().unwrap().unwrap().unk_names;
        let after = reopen(image);
        assert_eq!(check_descriptor_blocks(after.bytes()), 2);
        assert_eq!(
            after.rrv_buckets().unwrap().len(),
            db.rrv_buckets().unwrap().len() + 3
        );
        let block = after.bucket_descriptor_block().unwrap().unwrap();
        assert_eq!(block.unk_names, names);
        let notes = |db: &Database| {
            let notes = db.enumerate_notes().unwrap().notes;
            notes.iter().map(|n| n.rrv_identifier).collect::<Vec<_>>()
        };
        assert_eq!(notes(&after), notes(&db));
    }
}

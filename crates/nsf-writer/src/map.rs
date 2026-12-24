//! The map of summary buckets.
//!
//! A map page describes 567 buckets, 27 of them in a group with the newest time
//! and the largest free space. The last page lies in the superblock, full ones
//! in the file. The superblock starts with an entry for every page.

use nsf_core::{swap_map_page_nibbles, Error, Result, SUMMARY_MAP_PAGE_LEN};

use crate::edit::{damaged, mark_time, put_u32, u32_of, Image};
use crate::pages::PAGE;

/// Newest modification time of all buckets, which the file header repeats.
const HEADER_BUCKET_TIME: usize = 34;
/// Entries of pages, groups and buckets: page number, time, two bytes. A group
/// has no page number.
const ENTRY: usize = 14;
const TIME: usize = 4;
const GROUP: usize = 10;
const GROUP_FREE: usize = 8;

/// Layout of a page, without the header it has in the file.
const GROUPS: usize = 21;
const PER_GROUP: usize = 27;
const PER_PAGE: usize = GROUPS * PER_GROUP;
const ENTRIES: usize = GROUPS * GROUP;
const PAGE_BODY: usize = ENTRIES + PER_PAGE * ENTRY;

/// Room for one page and its entry in the superblock.
const MAP_IN_SUPERBLOCK: usize = 8206;

const FILE_HEADER: usize = 40;
/// Signature of a page in the file and its other constant bytes.
const FILE_SIGNATURE: [u8; 14] = [0x11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

/// Free space of a page or group that is still being filled.
const OPEN: u8 = 248;

fn group_of(index: usize) -> usize {
    index / PER_GROUP * GROUP
}

fn entry_of(index: usize) -> usize {
    ENTRIES + index * ENTRY
}

/// The largest and second largest of some free spaces.
fn two_largest(values: impl Iterator<Item = u8>) -> [u8; 2] {
    values.fold(
        [0, 0],
        |[a, b], v| {
            if v > a {
                [v, a]
            } else {
                [a, b.max(v)]
            }
        },
    )
}

fn largest_in_group(page: &[u8], group: usize, count: usize) -> [u8; 2] {
    let first = group * PER_GROUP;
    two_largest((first..count.min(first + PER_GROUP)).map(|i| page[entry_of(i) + 13]))
}

impl Image<'_> {
    fn map_pages(&self) -> usize {
        self.superblock.header.summary_descriptor_pages as usize
    }

    /// Start the map of a database that has had no bucket until now.
    pub(crate) fn create_bucket_map(&mut self) -> Result<()> {
        let mut page = vec![0u8; ENTRY + PAGE_BODY];
        page[ENTRY - 2] = OPEN;
        page[ENTRY + GROUP_FREE] = OPEN;
        page.resize(MAP_IN_SUPERBLOCK, 0xFF);
        self.body.splice(0..0, page);
        let header = &mut self.superblock.header;
        header.summary_descriptor_pages = 1;
        header.uncompressed_size += MAP_IN_SUPERBLOCK as u32;
        self.layout = nsf_core::SuperblockLayout::new(header, self.body.len())?;
        self.body_changed = true;
        Ok(())
    }

    /// Number of buckets on a map page, and an error for impossible sizes.
    fn map_count(&self, page: usize) -> Result<usize> {
        let pages = self.map_pages();
        let last = self.superblock.header.number_of_summary_buckets as usize;
        if page >= pages
            || last > PER_PAGE
            || self.buckets.len() != (pages - 1) * PER_PAGE + last
            || self.layout.bitmap_descriptors.start < pages * ENTRY + PAGE_BODY
        {
            let offset = self.superblock.file_offset as usize;
            return Err(damaged(offset, "bucket map", "inconsistent sizes"));
        }
        Ok(if page + 1 == pages { last } else { PER_PAGE })
    }

    fn map_page_offset(&self, page: usize) -> Result<usize> {
        let offset = u32_of(&self.body, page * ENTRY) as usize * PAGE;
        self.bytes
            .get(offset..offset + SUMMARY_MAP_PAGE_LEN)
            .filter(|p| p[..2] == FILE_SIGNATURE[..2])
            .ok_or_else(|| damaged(offset, "bucket map", "page not found"))?;
        Ok(offset)
    }

    fn read_map_page(&self, page: usize) -> Result<Vec<u8>> {
        if page + 1 == self.map_pages() {
            return Ok(self.body[self.map_pages() * ENTRY..][..PAGE_BODY].to_vec());
        }
        let offset = self.map_page_offset(page)?;
        let mut stored = [0u8; SUMMARY_MAP_PAGE_LEN];
        stored.copy_from_slice(&self.bytes[offset..offset + SUMMARY_MAP_PAGE_LEN]);
        swap_map_page_nibbles(&mut stored, None);
        Ok(stored[FILE_HEADER..][..PAGE_BODY].to_vec())
    }

    fn write_map_page(&mut self, page: usize, new: &[u8]) -> Result<()> {
        self.body_changed = true;
        if page + 1 == self.map_pages() {
            let start = self.map_pages() * ENTRY;
            self.body[start..start + PAGE_BODY].copy_from_slice(new);
            return Ok(());
        }
        let offset = self.map_page_offset(page)?;
        let mut stored = [0u8; SUMMARY_MAP_PAGE_LEN];
        stored.copy_from_slice(&self.bytes[offset..offset + SUMMARY_MAP_PAGE_LEN]);
        let key = stored[FILE_HEADER].wrapping_add(1);
        stored[FILE_HEADER..][..PAGE_BODY].copy_from_slice(new);
        swap_map_page_nibbles(&mut stored, Some(key));
        self.bytes[offset..offset + SUMMARY_MAP_PAGE_LEN].copy_from_slice(&stored);
        Ok(())
    }

    /// Enter the free space of a bucket into the map, which counts in units of
    /// 256 bytes, and the time of the change into every level.
    pub(crate) fn update_bucket_map(&mut self, bucket: usize, free: usize) -> Result<()> {
        let (number, index) = (bucket / PER_PAGE, bucket % PER_PAGE);
        let count = self.map_count(number)?;
        let mut page = self.read_map_page(number)?;
        let (entry, group) = (entry_of(index), group_of(index));
        if index >= count || u64::from(u32_of(&page, entry)) << 8 != self.buckets[bucket] {
            let offset = self.superblock.file_offset as usize;
            return Err(damaged(offset, "bucket map", "unexpected order"));
        }
        let units = (free >> 8) as u8;
        if self.modified.is_none() && page[entry + 13] == units {
            return Ok(());
        }
        if let Some(time) = self.modified {
            mark_time(&mut self.bytes, self.buckets[bucket] as usize + 10, time)?;
            mark_time(&mut self.bytes, HEADER_BUCKET_TIME, time)?;
            mark_time(&mut page, entry + TIME, time)?;
            mark_time(&mut page, group, time)?;
            mark_time(&mut self.body, number * ENTRY + TIME, time)?;
        }
        if page[entry + 13] != units {
            page[entry + 13] = units;
            let state = &mut page[group..group + GROUP];
            if state[GROUP_FREE] != OPEN {
                let largest = largest_in_group(&page, index / PER_GROUP, count)[0];
                page[group + GROUP_FREE] = largest;
                if page[group + GROUP_FREE + 1] != 0 {
                    page[group + GROUP_FREE + 1] = largest;
                }
            }
            if self.body[number * ENTRY + 12] != OPEN {
                let largest = (0..GROUPS).map(|g| page[g * GROUP + GROUP_FREE]).max();
                self.body[number * ENTRY + 12] = largest.unwrap_or(0);
                self.body[number * ENTRY + 13] = 0;
            }
        }
        self.write_map_page(number, &page)
    }

    /// Append a bucket without notes to the map and return its number.
    /// `code` stands for its size.
    pub(crate) fn add_to_bucket_map(
        &mut self,
        offset: usize,
        code: u8,
        free: usize,
    ) -> Result<usize> {
        let mut index = self.map_count(self.map_pages().wrapping_sub(1))?;
        if index == 0 && self.map_pages() > 1 {
            return Err(Error::Unsupported {
                what: "bucket map",
                detail: "without a bucket on its last page".into(),
            });
        }
        if index == PER_PAGE {
            self.start_map_page()?;
            index = 0;
        }
        let number = self.map_pages() - 1;
        let mut page = self.read_map_page(number)?;
        if index % PER_GROUP == 0 {
            if index > 0 {
                // The previous group is complete and states its free space.
                let last = largest_in_group(&page, index / PER_GROUP - 1, index);
                let at = group_of(index - 1) + GROUP_FREE;
                page[at..at + 2].copy_from_slice(&last);
            }
            let group = group_of(index);
            page[group..group + GROUP].fill(0);
            page[group + GROUP_FREE] = OPEN;
        }
        let entry = &mut page[entry_of(index)..][..ENTRY];
        entry.fill(0);
        put_u32(entry, 0, (offset / PAGE) as u32);
        entry[12] = code;
        entry[13] = (free >> 8) as u8;
        self.write_map_page(number, &page)?;
        self.superblock.header.number_of_summary_buckets += 1;
        self.buckets.push(offset as u64);
        self.new_buckets.push(offset as u64);
        Ok(self.buckets.len() - 1)
    }

    /// Move the full last page into the file and start an empty one.
    fn start_map_page(&mut self) -> Result<()> {
        let number = self.map_pages() - 1;
        let mut page = self.read_map_page(number)?;
        let last = largest_in_group(&page, GROUPS - 1, PER_PAGE);
        page[(GROUPS - 1) * GROUP + GROUP_FREE..][..2].copy_from_slice(&last);
        let largest = (0..GROUPS).map(|g| page[g * GROUP + GROUP_FREE]).max();

        let offset = self.allocate(SUMMARY_MAP_PAGE_LEN)?;
        self.bytes[offset..offset + FILE_SIGNATURE.len()].copy_from_slice(&FILE_SIGNATURE);
        let entry = &mut self.body[number * ENTRY..][..ENTRY];
        put_u32(entry, 0, (offset / PAGE) as u32);
        entry[12] = largest.unwrap_or(0);
        entry[13] = 0;

        let at = (number + 1) * ENTRY;
        let mut open = [0u8; ENTRY];
        open[12] = OPEN;
        self.body.splice(at..at, open);
        let header = &mut self.superblock.header;
        header.summary_descriptor_pages += 1;
        header.number_of_summary_buckets = 0;
        header.uncompressed_size += ENTRY as u32;
        self.layout = nsf_core::SuperblockLayout::new(header, self.body.len())?;
        self.write_map_page(number, &page)?;
        self.write_map_page(number + 1, &[0; PAGE_BODY])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;
    use nsf_core::{Database, SuperblockLayout, Timedate};

    #[test]
    fn full_map_pages_move_into_the_file() {
        let time = Timedate {
            inner_0: 6_000_000,
            inner_1: 0xC125_8ED5,
        };
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, Some(time)).unwrap();
        let old = image.buckets.len();
        // Two full pages and the first entries of a third.
        for i in old..2 * PER_PAGE + 5 {
            assert_eq!(image.add_bucket(100).unwrap(), i);
        }
        let expected = image.buckets.clone();
        // Changes on a page in the file and on the last one.
        for bucket in [58, 241, 566, 567, 2 * PER_PAGE] {
            image.update_bucket_map(bucket, 0x500).unwrap();
        }
        let after = Database::open(&image.finish().unwrap()).unwrap();
        assert_eq!(after.summary_bucket_offsets().unwrap(), expected);
        let superblock = after.freshest_superblock().unwrap().unwrap();
        assert_eq!(superblock.header.summary_descriptor_pages, 3);
        let body = after.superblock_body(&superblock).unwrap();
        assert!(SuperblockLayout::new(&superblock.header, body.len()).is_ok());

        let image = Image::new(&after, None).unwrap();
        for bucket in [58, 241, 566, 567, 2 * PER_PAGE] {
            let page = image.read_map_page(bucket / PER_PAGE).unwrap();
            let entry = &page[entry_of(bucket % PER_PAGE)..][..ENTRY];
            assert_eq!(u64::from(u32_of(entry, 0)) << 8, expected[bucket]);
            assert_eq!(entry[13], 5);
            let changed = Timedate::from_bytes(&entry[TIME..TIME + 8]).unwrap();
            assert_eq!(changed.sort_key(), crate::edit::tick(time).sort_key());
        }
        // Every page and complete group states its largest free space.
        assert_eq!(image.body[12], 0x1F);
        assert_eq!(image.body[2 * ENTRY + 12], OPEN);
        let first = image.read_map_page(0).unwrap();
        // Notes refuses the page if these differ.
        let stored = &image.bytes[image.map_page_offset(0).unwrap()..][..SUMMARY_MAP_PAGE_LEN];
        let mut keys = stored[FILE_HEADER..].iter().step_by(512).map(|b| b & 0xF);
        let key = keys.next().unwrap();
        assert!(keys.all(|k| k == key));
        assert!((1..GROUPS).all(|g| first[g * GROUP + GROUP_FREE] == 0x1F));
        let notes = |db: &Database| db.enumerate_notes().unwrap().notes.len();
        assert_eq!(notes(&after), notes(&db));
    }
}

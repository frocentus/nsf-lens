//! Create an empty database without Notes.
//!
//! The file is the one Notes 14.5 creates and opens: 327,680 bytes, no design,
//! no access control list, no documents. Everything is put together here; no
//! part comes from a file of Notes. A few constants in the file header and in
//! the index tables have no known meaning. They are the same in every database
//! that was examined.

use std::collections::BTreeSet;
use std::sync::Mutex;

use nsf_core::{
    encode_lmbcs, try_decode_lmbcs, Database, Error, Result, Superblock, Timedate, RRV_HEADER_LEN,
};

use crate::container::serialize_superblock;
use crate::edit::{damaged, put_time, put_u16, put_u32};
use crate::pages::{bitmap_summary, xor_words, PAGE};

const FILE_LEN: usize = 0x5_0000;
const ODS: u32 = 55;
/// Title, categories and template names share this area of the file header.
pub(crate) const HEADER_TITLE: usize = 0xC8;
pub(crate) const HEADER_TITLE_LEN: usize = 128;
/// Longest title Notes accepts, in bytes.
pub(crate) const MAX_TITLE: usize = 96;
const CENTISECONDS_PER_DAY: u32 = 8_640_000;

/// Places of the parts, all of them in 256-byte pages.
const SUPERBLOCKS: [(usize, usize); 3] = [(0x008, 0x0F0), (0x0F8, 0x0F0), (0x1E8, 0x1E0)];
const BITMAP: usize = 0x3C8;
const INDEX_TABLES: [usize; 2] = [0x3D8, 0x3DA];
const ID_BUCKET: usize = 0x3E0;
const DESCRIPTOR_BLOCKS: [usize; 2] = [0x3F0, 0x400];
const INDEXES: [usize; 2] = [0x410, 0x450];
const BLOCK_LEN: usize = 0x1000;
/// The pages the bitmap marks as used.
const USED: [std::ops::Range<usize>; 2] = [0..0x3DC, 0x3E0..0x490];

/// ID of the first index table, and with it of the first RRV bucket.
const FIRST_ID: u32 = 0x106;
const ID_ENTRIES: usize = (BLOCK_LEN - RRV_HEADER_LEN) / 8;
const LOG_ENTRIES: usize = 200;
const LOG_ENTRY: usize = 94;

/// Create an empty database with the given title, which may be empty.
///
/// The time becomes the creation time and the replica ID. Notes takes two files
/// with the same replica ID for replicas of one database, so every database
/// needs its own time. Within one process this function makes sure of that by
/// going to the next free hundredth of a second.
///
/// The database has neither forms nor views nor an access control list.
pub fn create_database(title: &str, created: Timedate) -> Result<Vec<u8>> {
    static USED_IDS: Mutex<BTreeSet<(u32, u32)>> = Mutex::new(BTreeSet::new());
    if created.as_clock().is_none() {
        return Err(damaged(0, "creation time", "is not a moment"));
    }
    let image = |id| build(title, id);
    image(created)?; // An error must not use up the time.
    let mut id = created;
    let mut used = USED_IDS.lock().unwrap_or_else(|e| e.into_inner());
    while !used.insert((id.inner_1 & 0x00FF_FFFF, id.inner_0)) {
        id.inner_0 += 1;
        if id.inner_0 == CENTISECONDS_PER_DAY {
            id.inner_0 = 0;
            id.inner_1 += 1;
        }
    }
    image(id)
}

fn build(title: &str, created: Timedate) -> Result<Vec<u8>> {
    let mut file = vec![0u8; FILE_LEN];
    write_header(&mut file, title, created)?;
    write_superblocks(&mut file, created)?;
    // Only the bitmap in the superblock is up to date.
    let bits = allocation_bits(0..INDEX_TABLES[0]);
    file[BITMAP * PAGE..][..bits.len()].copy_from_slice(&bits);
    write_id_bucket(&mut file);
    write_descriptor_block(&mut file, created);
    for (kind, (table, pages)) in INDEX_TABLES.into_iter().zip(INDEXES).enumerate() {
        write_index_table(&mut file, table * PAGE, kind, pages)?;
        write_index(&mut file, pages * PAGE, kind)?;
    }
    Database::open(&file)?;
    Ok(file)
}

fn write_header(file: &mut [u8], title: &str, created: Timedate) -> Result<()> {
    let refuse = |detail: &str| Error::Unsupported {
        what: "database title",
        detail: detail.into(),
    };
    if title.chars().any(char::is_control) {
        return Err(refuse("contains a control character"));
    }
    let stored = encode_lmbcs(title);
    if stored.len() > MAX_TITLE {
        return Err(refuse(&format!("is longer than {MAX_TITLE} bytes")));
    }
    if try_decode_lmbcs(&stored).as_deref() != Some(title) {
        return Err(refuse("has characters Notes cannot store"));
    }
    file[HEADER_TITLE..HEADER_TITLE + stored.len()].copy_from_slice(&stored);

    let mut purge = created;
    purge.inner_1 += 30;
    for (at, time) in [
        (0x0A, created),  // database ID
        (0x90, purge),    // a third of the cutoff interval later
        (0xB4, created),  // replica ID
        (0x208, created), // last check for damage
    ] {
        put_time(file, at, time);
    }
    let block = DESCRIPTOR_BLOCKS.map(|page| page as u32);
    for (at, value) in [
        (0x02, 0x800), // length of the header
        (0x06, ODS),
        (0x14, ID_BUCKET as u32),
        (0x18, FIRST_ID + 3 * 4),         // next ID for objects
        (0x2A, 0x4240_FF01),              // class and flags
        (0x54, 0x0001_0000),              // largest step of its growth
        (0x58, (FILE_LEN / PAGE) as u32), // length of the file
        (0x64, 1),                        // descriptor blocks got their place
        (0x68, 3),                        // IDs in use
        (0x70, 13),                       // allocations
        (0x1AC, FIRST_ID),                // tables of the two indexes
        (0x1B8, FIRST_ID + 4),
        (0x250, 0x0004_0000), // largest extension of the file
        (0x254, 0x0004_0004), // granularity of the buckets
        (0x258, 0x2000),      // smallest and largest buckets
        (0x25C, 0x8000),
        (0x260, 0xF800),
        (0x264, 0x8000),
        (0x268, 0x0005_01F4), // fill factors
        (0x26C, 0x0064_0062),
        (0x270, BLOCK_LEN as u32),
        (0x274, block[0]),
        (0x278, BLOCK_LEN as u32),
        (0x27C, block[1]),
        (0x2EC, 3), // write count of the newest superblock
        // Unknown.
        (0x2C4, 0x0200),
        (0x2C8, 0x0040_0000),
        (0x2CC, 0x8000),
        (0x334, 6),
    ] {
        put_u32(file, at, value);
    }
    for (i, (page, pages)) in SUPERBLOCKS.into_iter().enumerate() {
        put_u32(file, 0x230 + 8 * i, page as u32);
        put_u32(file, 0x234 + 8 * i, (pages * PAGE) as u32);
    }
    file[..2].copy_from_slice(&[0x1A, 0]);
    for (at, value) in [
        (0x1C, ID_ENTRIES - 3), // unused IDs for objects
        (0x3C, 1),              // bitmaps
        (0x4C, BLOCK_LEN),      // sizes: RRV bucket, summary bucket, bitmap
        (0x4E, 0x2000),
        (0x50, BLOCK_LEN),
        (0x52, 0x100), // granularity of the file
        (0xBE, 90),    // cutoff interval in days
    ] {
        put_u16(file, at, value, "file header")?;
    }
    Ok(())
}

/// One bit per page, set for a free one.
fn allocation_bits(used: impl Iterator<Item = usize>) -> Vec<u8> {
    let mut bits = vec![0xFFu8; BLOCK_LEN];
    for page in used {
        bits[page / 8] &= !(1 << (page % 8));
    }
    bits
}

/// Two copies with an increasing count. Notes fills the third place, which is
/// not in use yet, with `AA`.
fn write_superblocks(file: &mut [u8], created: Timedate) -> Result<()> {
    let bits = allocation_bits(USED.into_iter().flatten());
    let mut body = (BITMAP as u32).to_le_bytes().to_vec();
    body.extend([0; 2]);
    body.extend(bitmap_summary(&bits));
    body.resize(20, 0);
    body.extend(&bits);
    // The list of documents: 18 bytes, no entry.
    let documents = [&[4u8, 0, 0, 0, 0, 0, 0, 0, 0x41][..], &[0; 9]].concat();
    body.extend(&documents);
    // The log of changed notes: number of places, next place, last used one.
    body.extend((LOG_ENTRIES as u32).to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.extend(u32::MAX.to_le_bytes());
    body.resize(body.len() + LOG_ENTRIES * LOG_ENTRY, 0);

    for (i, (page, pages)) in SUPERBLOCKS.into_iter().enumerate() {
        let place = &mut file[page * PAGE..(page + pages) * PAGE];
        if i == 2 {
            place.fill(0xAA);
            continue;
        }
        let block = serialize_superblock(
            &Superblock {
                modification_time: created,
                uncompressed_size: body.len() as u32,
                number_of_summary_buckets: 0,
                number_of_non_summary_buckets: 0,
                number_of_bitmaps: 1,
                rrv_bucket_size: 0,
                data_rrv_position: 0,
                rrv_identifier_low: 0,
                rrv_identifier_high: 0,
                bitmap_size: BLOCK_LEN as u32,
                data_note_identifier_table_size: documents.len() as u32,
                modified_note_log_size: (12 + LOG_ENTRIES * LOG_ENTRY) as u32,
                folder_directory_object_size: 0,
                flags: 0,
                write_count: 2 + i as u32,
                declared_size: 0, // set by the serializer
                compression_type: 1,
                summary_descriptor_pages: 0,
                non_summary_descriptor_pages: 0,
                soft_deleted_entries: 0,
                shared_template_information_size: 0,
                number_of_form_names: 0,
                form_bitmap_size: u32::MAX,
            },
            &body,
        )?;
        place[..block.len()].copy_from_slice(&block);
    }
    Ok(())
}

/// The RRV bucket for objects. Its first two entries are the index tables, the
/// third is taken but empty.
fn write_id_bucket(file: &mut [u8]) {
    let bucket = &mut file[ID_BUCKET * PAGE..][..BLOCK_LEN];
    bucket[RRV_HEADER_LEN..].fill(0xFF);
    bucket[RRV_HEADER_LEN..][..24].fill(0);
    for (i, page) in INDEX_TABLES.into_iter().enumerate() {
        put_u32(bucket, RRV_HEADER_LEN + 8 * i, page as u32);
    }
    bucket[..2].copy_from_slice(&[nsf_core::RRV_SIGNATURE, RRV_HEADER_LEN as u8]);
    put_u32(bucket, 6, FIRST_ID);
    put_u32(bucket, 16, 0x100);
    let checksum = xor_words(&bucket[RRV_HEADER_LEN..]);
    put_u32(bucket, 18, checksum);
}

/// The first copy of the bucket descriptor block: one RRV bucket, no names.
/// The place of the second copy stays empty.
fn write_descriptor_block(file: &mut [u8], created: Timedate) {
    // Bit 31: the segment is not compressed. Bit 0: a bucket for objects.
    let mut data = [0u8; 12];
    put_u32(&mut data, 0, 8 | 1 << 31);
    put_u32(&mut data, 4, ID_BUCKET as u32 | 1);
    put_u32(&mut data, 8, FIRST_ID);

    let mut block = [0u8; 66 + 12 + 12];
    let stored = block.len() as u32;
    for (at, value) in [
        (0, 0x0002_0001),
        (4, 1),
        (6, 8), // length of the contents
        (10, 1),
        (14, stored),
        (38, 1), // RRV buckets
    ] {
        put_u32(&mut block, at, value);
    }
    put_time(&mut block, 18, created);
    let checksum = xor_words(&block[..66]);
    put_u32(&mut block, 54, checksum);
    block[66..78].copy_from_slice(&data);
    put_time(&mut block, 78, created);
    put_u32(&mut block, 86, xor_words(&data));
    file[DESCRIPTOR_BLOCKS[0] * PAGE..][..block.len()].copy_from_slice(&block);
}

/// The table that says where the four pages of an index are. `kind` is 0 for
/// the index of universal IDs and 1 for the one of user names.
fn write_index_table(file: &mut [u8], at: usize, kind: usize, pages: usize) -> Result<()> {
    let table = &mut file[at..at + 2 * PAGE];
    put_u16(table, 0, 0x1B, "index table")?;
    put_u32(table, 2, 0x143); // length
    put_u32(table, 0x10B, 4); // pages in use, and places for pages
    put_u32(table, 0x10F, 4);
    for i in 0..4 {
        let entry = 0x113 + 12 * i;
        put_u32(table, entry, (pages + i * BLOCK_LEN / PAGE) as u32);
        put_u16(table, entry + 4, 0xFFFF, "index table")?;
    }
    // Unknown, but the same in every file apart from what `kind` decides.
    let of_kind: [(usize, u32); 3] = [
        [(0xD3, 0xEEEE_EE03), (0xDF, 3), (0xE7, 0x10)],
        [(0xD3, 0x0003_0004), (0xDF, 0), (0xE7, 6)],
    ][kind];
    for (at, value) in [
        (0x06, 1),
        (0x08, 0x000A_FFFF),
        (0x63, 0x0000_C004),
        (0x81, 2),
        (0x93, 0x0010_FADE),
        (0x97, 0x1000_1000),
        (0x9B, 1),
        (0x9F, 1),
    ]
    .into_iter()
    .chain(of_kind)
    {
        put_u32(table, at, value);
    }
    Ok(())
}

/// The four pages of an index: two empty leaves, the directory and the head.
fn write_index(file: &mut [u8], at: usize, kind: usize) -> Result<()> {
    for number in 0..4 {
        let page = &mut file[at + number * BLOCK_LEN..][..BLOCK_LEN];
        put_u32(page, 0, 0xFF00_0000 | number as u32);
        put_u32(page, 4, BLOCK_LEN as u32);
        page[0x0E] = 2;
        page[0x18] = 0x10; // write count of the sectors
        let body = &mut page[0x20..];
        match (number, kind) {
            (0 | 1, 0) => {
                put_u32(body, 0, 0x0001_1EAF);
                put_u32(body, 6, 0x20);
            }
            (0 | 1, _) => {
                put_u32(body, 0, 0x0001_2FAF);
                put_u32(body, 6, 0x88);
            }
            (2, _) => put_u32(body, 4, 1), // hashes ending in 1 are in leaf 1
            (_, 0) => {
                put_u32(body, 0, 0x1F01_EE03);
                put_u32(body, 4, 0x0020_0010);
                put_u32(body, 8, 0x0001_0065);
                put_u32(body, 0x10, 0x0001_0FE0);
            }
            _ => {
                put_u32(body, 0, 0x1F01_EE04);
                put_u32(body, 8, 0x0001_0284);
                put_u32(body, 0x10, 0x0049_0FE0);
            }
        }
        if number == 3 {
            put_u32(body, 0x20, 2);
            put_u32(body, 0x24, 2);
        }
        for sector in 1..8 {
            page[sector * 512] = 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_document, FieldValue};

    /// When Notes created the database in `templates/new.rle.hex`.
    const NOTES_TIME: Timedate = Timedate {
        inner_0: 0x0053_FFA0,
        inner_1: 0xC125_8ED6,
    };

    #[test]
    fn a_new_database_is_the_one_notes_creates() {
        let notes = crate::template::new_seed_bytes().unwrap();
        let ours = build("", NOTES_TIME).unwrap();
        assert_eq!(ours.len(), notes.len());
        let body = |bytes: &[u8]| {
            let db = Database::open(bytes).unwrap();
            let copies = db.superblocks().unwrap();
            assert_eq!(copies.len(), 2);
            copies
                .iter()
                .map(|c| {
                    let mut header = c.header;
                    (header.declared_size, header.modification_time) = (0, NOTES_TIME);
                    (header, db.superblock_body(c).unwrap())
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(body(&ours), body(&notes));

        // Notes takes some hundredths of a second for all this. The checksum of
        // the descriptor block covers its time.
        let times = [
            0x208..0x210,
            0x3F012..0x3F01A,
            0x3F036..0x3F03A,
            0x3F04E..0x3F056,
        ];
        let packed = |at: usize| (0x800..0x1E800).contains(&at);
        for at in (0..ours.len()).filter(|&at| !packed(at)) {
            if !times.iter().any(|t| t.contains(&at)) {
                assert_eq!(ours[at], notes[at], "at {at:#X}");
            }
        }
        assert_eq!(crate::pages::check_descriptor_blocks(&ours), 1);
    }

    #[test]
    fn every_database_has_its_own_replica_id() {
        let last = Timedate {
            inner_0: CENTISECONDS_PER_DAY - 1,
            inner_1: 2_470_000,
        };
        let ids: BTreeSet<_> = (0..5)
            .map(|_| create_database("", last).unwrap()[0xB4..0xBC].to_vec())
            .collect();
        assert_eq!(ids.len(), 5);
        assert!(create_database("", Timedate::EMPTY).is_err());
    }

    #[test]
    fn titles_are_checked() {
        let title = |t: &str| build(t, NOTES_TIME);
        assert_eq!(title("Größe").unwrap()[0xC8..0xCE], *b"Gr\x94\xE1e\0");
        assert!(title(&"x".repeat(96)).is_ok());
        for bad in ["a\nb", "a\0", &"x".repeat(97)] {
            assert!(title(bad).is_err());
        }
    }

    #[test]
    fn documents_can_be_added_to_a_new_database() {
        let mut image = create_database("Test", NOTES_TIME).unwrap();
        for i in 0..300 {
            let fields = [
                ("Form", FieldValue::Text("Entry")),
                ("Number", FieldValue::Number(f64::from(i))),
            ];
            let db = Database::open(&image).unwrap();
            let new = create_document(&db, &fields, NOTES_TIME).unwrap();
            assert_eq!(new.note_id, 0x8F6 + 4 * i);
            image = new.image;
        }
        let db = Database::open(&image).unwrap();
        assert_eq!(db.enumerate_notes().unwrap().notes.len(), 300);
    }

    #[test]
    fn formulas_know_database_and_document() {
        use nsf_core::{Formula, Locale, Settings};
        let image = create_database("Größe", NOTES_TIME).unwrap();
        let db = Database::open(&image).unwrap();
        let fields = [
            ("From", FieldValue::Text("CN=Anna Berg/O=Acme")),
            ("Number", FieldValue::Number(1.0)),
        ];
        let image = create_document(&db, &fields, NOTES_TIME).unwrap().image;
        let db = Database::open(&image).unwrap();
        let note = &db.enumerate_notes().unwrap().notes[0];
        let document = db.formula_document(note);
        let settings = Settings {
            locale: Locale::german(),
            now: NOTES_TIME,
            user_name: String::new(),
        };
        let size: usize = db.note_items(note).iter().map(|i| 2 + i.data().len()).sum();
        let id = db.replica_id().unwrap();
        for (formula, result) in [
            ("@DbTitle", "Größe"),
            ("@ReplicaID", &id),
            ("@Author", "Anna Berg/Acme"),
            ("@Text(@DocLength)", &size.to_string()),
            ("@Text(@IsDocTruncated)", "0"),
            ("@GetProfileField(\"Settings\"; \"Color\")", ""),
        ] {
            let parsed = Formula::parse(formula, &settings.locale).unwrap();
            let value = parsed.evaluate(&document, &settings).unwrap().value;
            assert_eq!(value, nsf_core::Value::text(result), "{formula}");
        }
        assert_eq!(id.len(), 17);
    }
}

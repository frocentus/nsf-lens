//! Replace item values by values of any length.
//!
//! The note record is rebuilt and stored again: in its own summary bucket if
//! that has room, otherwise in another existing one. Everything that describes
//! the bucket follows: slot table, free space, bucket map and, for a moved
//! note, its RRV entry. No page is allocated, so the allocation bitmap stays
//! valid. The source image is never changed; the result is a new image.

use crate::index::IdIndex;
use nsf_core::{
    encode_lmbcs, try_decode_lmbcs, Database, Error, FieldKind, NoteClass, NoteItem, ResolvedNote,
    Result, SuperblockCopy, SuperblockLayout, Timedate, ITEM_COMPRESSED, ITEM_NO_TYPE_WORD,
    ITEM_PLACEHOLDER, ITEM_SEALED, ITEM_SUMMARY, RRV_HEADER_LEN,
};

const SUPPORTED_ODS: u32 = 55;
/// First byte of the first record in a bucket.
const BUCKET_DATA: usize = 68;
const MAP_PAGE_ENTRIES: usize = 224;
const MAP_ENTRY_LEN: usize = 14;
/// Entries in a map page outside the superblock.
const MAP_ENTRIES_PER_PAGE: usize = 567;
/// Newest modification time of all buckets, which the file header repeats.
const MAP_TIME: usize = 4;
const HEADER_BUCKET_TIME: usize = 34;
/// Modification time of the newest document.
pub(crate) const HEADER_DOCUMENT_TIME: usize = 0x88;
const MAP_GROUPS: usize = 14;
const MAP_GROUP_LEN: usize = 10;
const MAP_ENTRIES_PER_GROUP: usize = 27;
/// Free-space value of the group that is still being filled.
const MAP_GROUP_OPEN: u8 = 248;
const MAX_SLOTS: usize = 0x7FF;
/// Item flag of the C API: the value is covered by the note's signature.
const ITEM_SIGN: u16 = 0x0001;

/// A new value for an existing item. The item keeps its type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FieldValue<'a> {
    /// `\n` separates lines, as in [`nsf_core::NoteItem::as_multiline_text`].
    Text(&'a str),
    TextList(&'a [&'a str]),
    Number(f64),
}

pub(crate) fn refuse(field: &str, detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "field edit",
        detail: format!("field '{field}': {}", detail.into()),
    }
}

pub(crate) fn damaged(offset: usize, field: &'static str, detail: impl Into<String>) -> Error {
    Error::BadField {
        structure: "NSF writer",
        offset: offset as u64,
        field,
        detail: detail.into(),
    }
}

pub(crate) fn u16_of(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

pub(crate) fn u32_of(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

pub(crate) fn put_u16(b: &mut [u8], at: usize, v: usize, what: &'static str) -> Result<()> {
    let v = u16::try_from(v).map_err(|_| damaged(at, what, format!("{v} exceeds 16 bits")))?;
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
    Ok(())
}

pub(crate) fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

pub(crate) fn put_time(b: &mut [u8], at: usize, time: Timedate) {
    put_u32(b, at, time.inner_0);
    put_u32(b, at + 4, time.inner_1);
}

/// Like [`put_time`], unless a later time is already there.
pub(crate) fn advance_time(b: &mut [u8], at: usize, time: Timedate) -> Result<()> {
    if Timedate::from_bytes(&b[at..at + 8])?.sort_key() < time.sort_key() {
        put_time(b, at, time);
    }
    Ok(())
}

fn encode_text(field: &str, text: &str) -> Result<Vec<u8>> {
    if text.contains('\0') {
        return Err(refuse(field, "text contains a NUL character"));
    }
    let stored = text.replace("\r\n", "\n").replace('\n', "\0");
    if stored == "\0" {
        // Notes returns nothing for a value that is a single zero byte. It
        // stores a line feed itself in this case.
        return Ok(vec![0x0A]);
    }
    let bytes = encode_lmbcs(&stored);
    if try_decode_lmbcs(&bytes).as_deref() != Some(&stored) {
        return Err(refuse(field, "text has characters Notes cannot store"));
    }
    Ok(bytes)
}

pub(crate) fn encode_value(field: &str, value: FieldValue<'_>) -> Result<(FieldKind, Vec<u8>)> {
    Ok(match value {
        FieldValue::Text(text) => (FieldKind::Text, encode_text(field, text)?),
        FieldValue::Number(n) if n.is_finite() => (FieldKind::Number, n.to_le_bytes().to_vec()),
        FieldValue::Number(_) => return Err(refuse(field, "number must be finite")),
        FieldValue::TextList(entries) => {
            let texts = entries
                .iter()
                .map(|e| encode_text(field, e))
                .collect::<Result<Vec<_>>>()?;
            let mut out = Vec::new();
            for n in std::iter::once(texts.len()).chain(texts.iter().map(Vec::len)) {
                let n = u16::try_from(n).map_err(|_| refuse(field, "list is too long"))?;
                out.extend_from_slice(&n.to_le_bytes());
            }
            texts.iter().for_each(|t| out.extend_from_slice(t));
            (FieldKind::TextList, out)
        }
    })
}

pub(crate) fn check_version(db: &Database, what: &'static str) -> Result<()> {
    match db.header().ods {
        SUPPORTED_ODS => Ok(()),
        ods => Err(Error::Unsupported {
            what,
            detail: format!("ODS {ods} is not supported"),
        }),
    }
}

/// Notes stores its time zone in the top byte. It does not change the moment,
/// so a time without one takes over the zone of the database.
pub(crate) fn with_zone(db: &Database, time: Timedate) -> Timedate {
    let zone = db.header().bucket_modification.inner_1 & 0xFF00_0000;
    match time.inner_1 >> 24 {
        0 => Timedate {
            inner_1: time.inner_1 | zone,
            ..time
        },
        _ => time,
    }
}

/// Replace the value of one item of one note.
///
/// With `modified` the note also gets a new sequence number and the given time
/// as its modification time, as after saving it in Notes. The time also goes
/// into its bucket, the bucket map and the file header, where views look for
/// changes, and the note into the log of changed notes and the universal ID
/// index. Without it only the value changes, and views keep showing the old one.
///
/// Returns an error, and never a partial result, if the item does not exist
/// exactly once, has another type, is encrypted, signed, compressed or stored
/// outside the note record, or if no summary bucket has room. Only ODS 55 is
/// supported, the one version checked with Notes.
pub fn set_field(
    db: &Database,
    rrv_identifier: u32,
    field: &str,
    value: FieldValue<'_>,
    modified: Option<Timedate>,
) -> Result<Vec<u8>> {
    check_version(db, "field edit")?;
    let (kind, data) = encode_value(field, value)?;
    let modified = modified.map(|t| with_zone(db, t));
    let enumeration = db.enumerate_notes()?;
    let note = enumeration
        .notes
        .iter()
        .find(|n| n.rrv_identifier == rrv_identifier)
        .ok_or_else(|| refuse(field, format!("no note {rrv_identifier:X}")))?;
    let record = rebuild_record(db, note, field, kind, &data, modified)?;
    let mut image = Image::new(db, modified)?;
    image.store_record(note, &record)?;
    if let Some(time) = modified {
        if note.header.note_class == NoteClass(1) {
            advance_time(&mut image.bytes, HEADER_DOCUMENT_TIME, time)?;
        }
        image.log_change(&record, false)?;
        IdIndex::locate(&image.bytes)?.update(&mut image.bytes, &record[10..38], rrv_identifier)?;
    }
    image.finish()
}

/// The note record with the new value, padded to a multiple of four bytes.
fn rebuild_record(
    db: &Database,
    note: &ResolvedNote,
    field: &str,
    kind: FieldKind,
    data: &[u8],
    modified: Option<Timedate>,
) -> Result<Vec<u8>> {
    let bdb = db
        .bucket_descriptor_block()?
        .ok_or_else(|| refuse(field, "database has no field name table"))?;
    let old_len = note
        .slot_len
        .ok_or_else(|| refuse(field, "note is not stored in a bucket"))? as usize;
    let start = note.file_offset as usize;
    let old = &db.bytes()[start..start + old_len];
    if note.header.size as usize != old_len {
        return Err(refuse(field, "note size and slot size differ"));
    }
    let walk = db.note_items_walk(note);
    if walk.stop != nsf_core::ItemWalkStop::Complete
        || !walk.unreached.is_empty()
        || walk.header_count_adjusted
    {
        return Err(refuse(field, "the note is not completely readable"));
    }
    let base = db.bytes().as_ptr() as usize + start;
    let inline = |item: &NoteItem<'_>| {
        let at = (item.value.as_ptr() as usize).wrapping_sub(base);
        (at < old_len).then_some(at)
    };
    let mut found =
        (0..walk.items.len()).filter(|&i| bdb.name(walk.items[i].name_id) == Some(field));
    let (index, None) = (
        found
            .next()
            .ok_or_else(|| refuse(field, "not in this note"))?,
        found.next(),
    ) else {
        return Err(refuse(field, "occurs several times in this note"));
    };
    let item = &walk.items[index];
    let flags = item.type_flags;
    let stored_kind = item.effective_kind(bdb.field_kind(item.name_id));
    if flags & ITEM_SEALED != 0 {
        return Err(refuse(field, "is encrypted"));
    }
    if flags & (ITEM_COMPRESSED | ITEM_PLACEHOLDER) != 0 {
        return Err(refuse(field, "is compressed or a placeholder"));
    }
    if flags & ITEM_SIGN != 0
        && walk
            .items
            .iter()
            .any(|i| bdb.name(i.name_id) == Some("$Signature"))
    {
        return Err(refuse(
            field,
            "is signed; a new value would break the signature",
        ));
    }
    if stored_kind != kind {
        return Err(refuse(
            field,
            format!("is of type {}, not {}", stored_kind.label(), kind.label()),
        ));
    }
    let at = inline(item)
        .filter(|_| flags & ITEM_SUMMARY != 0)
        .ok_or_else(|| refuse(field, "is stored outside the note record"))?;

    // Values are followed by the response note IDs and up to eleven unused
    // bytes, 68 more if the record also holds the non-summary values.
    let prefix = item.value.len() - item.data().len();
    debug_assert!(prefix == 0 || flags & ITEM_NO_TYPE_WORD == 0);
    let value_end = at + item.value.len();
    let used = walk
        .items
        .iter()
        .filter_map(|i| inline(i).map(|a| a + i.value.len()))
        .max()
        .unwrap_or(value_end)
        + 4 * usize::from(note.header.number_of_responses);
    let non_summary_inside =
        note.header.non_summary_data_size != 0 && db.non_summary_object(note).is_none();
    let most = if non_summary_inside { 11 + 68 } else { 11 };
    let spare = old_len
        .checked_sub(used)
        .filter(|&n| n <= most)
        .ok_or_else(|| refuse(field, "the note record has unknown contents"))?
        / 4
        * 4;
    let mut new = Vec::with_capacity(old_len + data.len() + 12);
    new.extend_from_slice(&old[..at + prefix]);
    new.extend_from_slice(data);
    new.extend_from_slice(&old[value_end..used]);
    new.resize((new.len() + spare).next_multiple_of(4), 0);

    let descriptor = usize::from(note.header.header_len) + 8 * index;
    if u16_of(&new, descriptor) != usize::from(item.name_id)
        || u16_of(&new, descriptor + 4) != item.value.len()
    {
        return Err(damaged(
            start + descriptor,
            "item descriptor",
            "unexpected position",
        ));
    }
    put_u16(&mut new, descriptor + 4, prefix + data.len(), "item size")?;
    let size = new.len() as u32;
    put_u32(&mut new, 2, size);
    // Non-summary values inside the record are addressed by their offset.
    let non_summary = note.header.non_summary_data_identifier as usize;
    if non_summary_inside {
        if non_summary < value_end || non_summary > used {
            return Err(refuse(
                field,
                "the note has non-summary data at an unknown place",
            ));
        }
        let moved = non_summary + prefix + data.len() - item.value.len();
        put_u32(&mut new, 56, moved as u32);
    }
    if let Some(time) = modified {
        let sequence = u32_of(&new, 26).wrapping_add(1);
        put_u32(&mut new, 26, sequence);
        put_time(&mut new, 30, time);
        put_time(&mut new, 42, time);
        // Replication compares the items by this number.
        new[descriptor + 7] = sequence as u8;
    }
    Ok(new)
}

/// A decoded copy of the database that is being changed.
pub(crate) struct Image<'a> {
    db: &'a Database,
    pub(crate) bytes: Vec<u8>,
    buckets: Vec<u64>,
    pub(crate) superblock: SuperblockCopy,
    /// Uncompressed body of the newest superblock.
    pub(crate) body: Vec<u8>,
    pub(crate) layout: SuperblockLayout,
    pub(crate) body_changed: bool,
    modified: Option<Timedate>,
}

/// Position and extent of a bucket's slot table.
struct Layout {
    start: usize,
    slots: usize,
    /// End of the slot table, relative to the bucket.
    table_end: usize,
}

impl Layout {
    fn slot_at(&self, slot: usize) -> usize {
        self.start + self.table_end - 4 * slot
    }
}

impl<'a> Image<'a> {
    pub(crate) fn new(db: &'a Database, modified: Option<Timedate>) -> Result<Self> {
        let superblock = db
            .freshest_superblock()?
            .ok_or_else(|| damaged(0, "superblock", "missing"))?;
        let body = db.superblock_body(&superblock)?;
        Ok(Self {
            db,
            bytes: db.bytes().to_vec(),
            buckets: db.summary_bucket_offsets()?,
            layout: SuperblockLayout::new(&superblock.header, body.len())?,
            superblock,
            body,
            body_changed: false,
            modified,
        })
    }

    fn bucket_layout(&self, bucket: usize) -> Result<Layout> {
        let start = self.buckets[bucket] as usize;
        let header = self
            .bytes
            .get(start..start + 66)
            .filter(|h| h[..2] == [0x02, 0x42])
            .ok_or_else(|| damaged(start, "bucket", "no bucket header"))?;
        let size = u32_of(header, 6) as usize;
        let slots = u32_of(header, 44) as usize;
        let table_end = size.checked_sub(u32_of(header, 50) as usize);
        match table_end {
            Some(table_end)
                if slots <= MAX_SLOTS
                    && size <= usize::from(u16::MAX)
                    && start + size <= self.bytes.len()
                    && BUCKET_DATA + 4 * slots <= table_end =>
            {
                Ok(Layout {
                    start,
                    slots,
                    table_end,
                })
            }
            _ => Err(damaged(start, "bucket", "inconsistent sizes")),
        }
    }

    /// Offset and size of every slot; free slots are `(0, 0)`.
    fn slots(&self, l: &Layout) -> Result<Vec<(usize, usize)>> {
        let slots: Vec<_> = (1..=l.slots)
            .map(|s| {
                (
                    u16_of(&self.bytes, l.slot_at(s)),
                    u16_of(&self.bytes, l.slot_at(s) + 2),
                )
            })
            .collect();
        let limit = l.table_end - 4 * l.slots;
        let mut used: Vec<_> = slots.iter().copied().filter(|&s| s != (0, 0)).collect();
        used.sort_unstable();
        let mut end = BUCKET_DATA;
        for (at, len) in used {
            if at < end || at + len > limit {
                return Err(damaged(l.start, "slot table", "records overlap"));
            }
            end = at + len;
        }
        Ok(slots)
    }

    /// Free bytes in a bucket, not counting the slot table.
    fn room(&self, l: &Layout, slots: &[(usize, usize)]) -> usize {
        l.table_end - 4 * slots.len() - BUCKET_DATA - slots.iter().map(|s| s.1).sum::<usize>()
    }

    /// Write `records` (by slot, `None` for a free slot) without gaps, in the
    /// order in which they were stored.
    fn pack(
        &mut self,
        bucket: usize,
        l: &Layout,
        records: &[(usize, Option<Vec<u8>>)],
    ) -> Result<()> {
        let table = l.table_end - 4 * records.len();
        let mut order: Vec<usize> = (0..records.len()).collect();
        order.sort_by_key(|&i| records[i].0);
        let mut data = Vec::new();
        let mut places = vec![(0, 0); records.len()];
        for i in order {
            if let Some(r) = &records[i].1 {
                places[i] = (BUCKET_DATA + data.len(), r.len());
                data.extend_from_slice(r);
            }
        }
        let end = BUCKET_DATA + data.len();
        if end > table {
            return Err(damaged(l.start, "bucket", "records do not fit"));
        }
        self.bytes[l.start + BUCKET_DATA..l.start + end].copy_from_slice(&data);
        self.bytes[l.start + end..l.start + table].fill(0);
        for (i, (at, len)) in places.into_iter().enumerate() {
            let entry = l.slot_at(i + 1);
            put_u16(&mut self.bytes, entry, at, "slot offset")?;
            put_u16(&mut self.bytes, entry + 2, len, "slot size")?;
        }
        put_u16(&mut self.bytes, l.start + 40, end, "end of data")?;
        put_u16(&mut self.bytes, l.start + 42, table - end, "free space")?;
        put_u32(&mut self.bytes, l.start + 44, records.len() as u32);
        self.update_bucket_map(bucket, table - end)
    }

    fn records(&self, l: &Layout, slots: &[(usize, usize)]) -> Vec<(usize, Option<Vec<u8>>)> {
        slots
            .iter()
            .map(|&(at, len)| {
                let record = &self.bytes[l.start + at..l.start + at + len];
                (at, (len != 0).then(|| record.to_vec()))
            })
            .collect()
    }

    fn store_record(&mut self, note: &ResolvedNote, record: &[u8]) -> Result<()> {
        let at = note.file_offset;
        let home = (0..self.buckets.len())
            .filter(|&b| self.buckets[b] < at)
            .max_by_key(|&b| self.buckets[b])
            .ok_or_else(|| damaged(at as usize, "note", "is in no bucket"))?;
        let l = self.bucket_layout(home)?;
        let slots = self.slots(&l)?;
        let slot = slots
            .iter()
            .position(|&(o, len)| (l.start + o) as u64 == at && Some(len as u32) == note.slot_len)
            .ok_or_else(|| damaged(at as usize, "note", "is in no slot of its bucket"))?;
        let mut records = self.records(&l, &slots);
        if self.room(&l, &slots) + slots[slot].1 >= record.len() {
            records[slot].1 = Some(record.to_vec());
            return self.pack(home, &l, &records);
        }

        // Move the note into another bucket.
        records[slot].1 = None;
        self.pack(home, &l, &records)?;
        let (bucket, slot) = self.insert_record(record, Some(home))?;
        self.set_rrv_entry(note.rrv_identifier, Some(home), bucket, slot)
    }

    /// Store a record in the bucket that it fills best and return the bucket's
    /// index and the slot number.
    pub(crate) fn insert_record(
        &mut self,
        record: &[u8],
        except: Option<usize>,
    ) -> Result<(usize, usize)> {
        let mut best: Option<(usize, usize)> = None;
        for bucket in (0..self.buckets.len()).filter(|&b| Some(b) != except) {
            let l = self.bucket_layout(bucket)?;
            let slots = self.slots(&l)?;
            let entry = if slots.contains(&(0, 0)) { 0 } else { 4 };
            if entry != 0 && slots.len() >= MAX_SLOTS {
                continue;
            }
            if let Some(left) = self.room(&l, &slots).checked_sub(record.len() + entry) {
                if best.map_or(true, |(_, b)| left < b) {
                    best = Some((bucket, left));
                }
            }
        }
        let Some((target, _)) = best else {
            return Err(Error::Unsupported {
                what: "note",
                detail: format!("no summary bucket has {} free bytes", record.len()),
            });
        };
        let l = self.bucket_layout(target)?;
        let slots = self.slots(&l)?;
        let mut records = self.records(&l, &slots);
        let slot = slots
            .iter()
            .position(|&s| s == (0, 0))
            .unwrap_or(slots.len());
        records.resize(records.len().max(slot + 1), (0, None));
        records[slot] = (usize::MAX, Some(record.to_vec()));
        self.pack(target, &l, &records)?;
        Ok((target, slot + 1))
    }

    /// Point the note's RRV entry to its new bucket and slot. The entry must
    /// name the bucket `from`, or be unused.
    pub(crate) fn set_rrv_entry(
        &mut self,
        id: u32,
        from: Option<usize>,
        to: usize,
        slot: usize,
    ) -> Result<()> {
        let resident = u64::from(self.superblock.header.data_rrv_position) << 8;
        for (offset, bucket) in self.db.rrv_buckets()? {
            let first = nsf_core::RrvBucketHeader::parse(&bucket, offset)?.initial_rrv_identifier;
            let Some(index) = id.checked_sub(first).map(|d| d as usize / 4) else {
                continue;
            };
            let at = RRV_HEADER_LEN + 8 * index;
            if at + 8 > bucket.len() {
                continue;
            }
            let start = offset as usize;
            let (entry, low) = (u32_of(&bucket, at), u32_of(&bucket, at + 4));
            let (entry, low) = match from {
                Some(from)
                    if entry & 0x8000_0000 != 0 && (entry & 0x00FF_FFFF) as usize == from + 1 =>
                {
                    (entry, low)
                }
                None if (entry, low) == (u32::MAX, u32::MAX) => (0x8000_0000, 0),
                _ => return Err(damaged(start + at, "RRV entry", "has unexpected contents")),
            };
            let mut bucket = bucket.into_owned();
            let checksum = |b: &[u8]| {
                b[RRV_HEADER_LEN..]
                    .chunks_exact(4)
                    .fold(0, |c, w| c ^ u32_of(w, 0))
            };
            // Notes keeps no checksum in the superblock's copy of the bucket.
            let in_body = offset == resident && !self.layout.rrv_bucket.is_empty();
            if !in_body && checksum(&bucket) != u32_of(&bucket, 18) {
                return Err(damaged(start, "RRV bucket", "unknown checksum"));
            }
            put_u32(&mut bucket, at, entry & 0xFF00_0000 | (to as u32 + 1));
            put_u32(&mut bucket, at + 4, low & !0x7FF | slot as u32);
            if in_body {
                self.body[self.layout.rrv_bucket.clone()].copy_from_slice(&bucket);
                self.body_changed = true;
            } else {
                let new = checksum(&bucket);
                put_u32(&mut bucket, 18, new);
                self.bytes[start..start + bucket.len()].copy_from_slice(&bucket);
            }
            return Ok(());
        }
        Err(damaged(0, "RRV entry", format!("no entry for note {id:X}")))
    }

    /// Enter the free space of a bucket into the bucket map, which counts in
    /// units of 256 bytes, and the time of the change into every level.
    fn update_bucket_map(&mut self, bucket: usize, free: usize) -> Result<()> {
        let offset = self.superblock.file_offset as usize;
        let header = &self.superblock.header;
        let earlier = (header.summary_descriptor_pages as usize).saturating_sub(1);
        let page = earlier * MAP_ENTRY_LEN;
        let count = header.number_of_summary_buckets as usize;
        let units = (free >> 8) as u8;
        let Some(index) = bucket.checked_sub(earlier * MAP_ENTRIES_PER_PAGE) else {
            return Err(Error::Unsupported {
                what: "bucket map",
                detail: format!("bucket {bucket} is listed outside the superblock"),
            });
        };
        let entry = |i: usize| page + MAP_PAGE_ENTRIES + i * MAP_ENTRY_LEN;
        if index >= count || entry(count) > self.layout.bitmap_descriptors.start {
            return Err(damaged(offset, "bucket map", "too short"));
        }
        if u64::from(u32_of(&self.body, entry(index))) << 8 != self.buckets[bucket] {
            return Err(damaged(offset, "bucket map", "unexpected order"));
        }
        let group = page + MAP_GROUPS + index / MAP_ENTRIES_PER_GROUP * MAP_GROUP_LEN;
        if let Some(time) = self.modified {
            advance_time(&mut self.bytes, self.buckets[bucket] as usize + 10, time)?;
            advance_time(&mut self.bytes, HEADER_BUCKET_TIME, time)?;
            for at in [entry(index) + 4, group, page + MAP_TIME] {
                advance_time(&mut self.body, at, time)?;
            }
            self.body_changed = true;
        }
        if self.body[entry(index) + 13] == units {
            return Ok(());
        }
        self.body[entry(index) + 13] = units;
        self.body_changed = true;
        // A group keeps the largest free space of its buckets.
        let first = index / MAP_ENTRIES_PER_GROUP * MAP_ENTRIES_PER_GROUP;
        let largest = (first..count.min(first + MAP_ENTRIES_PER_GROUP))
            .map(|i| self.body[entry(i) + 13])
            .max()
            .unwrap_or(0);
        if self.body[group + 8] != MAP_GROUP_OPEN {
            self.body[group + 8] = largest;
            if self.body[group + 9] != 0 {
                self.body[group + 9] = largest;
            }
        }
        Ok(())
    }

    /// Add the note to the log of changed notes, as Notes does.
    pub(crate) fn log_change(&mut self, record: &[u8], new: bool) -> Result<()> {
        const HEADER: usize = 12;
        const SHORT_ENTRY: usize = 14;
        const LONG_ENTRY: usize = 94;
        let log = &mut self.body[self.layout.modified_note_log.clone()];
        if log.is_empty() {
            return Ok(());
        }
        let unknown = || Error::Unsupported {
            what: "log of changed notes",
            detail: "unknown layout".into(),
        };
        if log.len() < HEADER {
            return Err(unknown());
        }
        let capacity = u32_of(log, 0) as usize;
        let next = u32_of(log, 4) as usize;
        let last = u32_of(log, 8);
        let len = (log.len() - HEADER).checked_div(capacity).unwrap_or(0);
        if (len != SHORT_ENTRY && len != LONG_ENTRY) || next > capacity {
            return Err(unknown());
        }
        // A full log starts again with its oldest entry.
        let index = if next == capacity { 0 } else { next };
        let entry = &mut log[HEADER + index * len..][..len];
        entry.fill(0);
        entry[..8].copy_from_slice(&record[42..50]); // modification time
        entry[8..12].copy_from_slice(&record[6..10]); // note ID
        let design = u16_of(record, 40) & 0x7FFF != 1;
        entry[12] = if design { 0x10 } else { 0 } | if new { 0 } else { 0x02 };
        if len == LONG_ENTRY {
            entry[62..64].fill(0xFF);
            entry[66..94].copy_from_slice(&record[10..38]); // originator ID
        }
        put_u32(log, 4, index as u32 + 1);
        put_u32(log, 8, last.max(index as u32));
        self.body_changed = true;
        Ok(())
    }

    /// Write the superblock back into its place.
    fn write_superblock(&mut self) -> Result<()> {
        let start = self.superblock.file_offset as usize;
        let room = self.db.info2()?.superblocks[self.superblock.slot].size_bytes as usize;
        let block = crate::container::serialize_superblock(&self.superblock.header, &self.body)?;
        if block.len() > room || start + room > self.bytes.len() {
            return Err(damaged(start, "superblock", "does not fit its place"));
        }
        self.bytes[start..start + block.len()].copy_from_slice(&block);
        Ok(())
    }

    /// Complete the image: superblock and nibble layer of the buckets.
    pub(crate) fn finish(mut self) -> Result<Vec<u8>> {
        if self.body_changed {
            self.write_superblock()?;
        }
        for offset in self.db.nibble_bucket_offsets()? {
            let key = self.bytes[offset as usize + 0x42] & 0x0F;
            nsf_core::scramble_bucket_nibbles(&mut self.bytes, offset, key)?;
        }
        Ok(self.bytes)
    }
}

/// The current time as Notes stores it, in UTC.
pub fn now() -> Result<Timedate> {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| damaged(0, "clock", "is before 1970"))?;
    let day = since.as_secs() / 86_400 + 2_440_588;
    Ok(Timedate {
        inner_0: ((since.as_millis() / 10) % 8_640_000) as u32,
        inner_1: day as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::embedded_seed_bytes;

    const NOTE: u32 = 0x8F6;
    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn note(db: &Database) -> ResolvedNote {
        let notes = db.enumerate_notes().unwrap().notes;
        *notes.iter().find(|n| n.rrv_identifier == NOTE).unwrap()
    }

    /// Name, flags and content of every item.
    fn items(db: &Database) -> Vec<(String, u16, Vec<u8>)> {
        let bdb = db.bucket_descriptor_block().unwrap().unwrap();
        let walk = db.note_items_walk(&note(db));
        assert!(walk.unreached.is_empty());
        walk.items
            .iter()
            .map(|i| {
                let name = bdb.name(i.name_id).unwrap().to_owned();
                (name, i.type_flags, i.data().to_vec())
            })
            .collect()
    }

    #[test]
    fn a_value_can_grow_and_shrink() {
        let seed = embedded_seed_bytes().unwrap();
        let before = Database::open(&seed).unwrap();
        for text in [
            "",
            "\n",
            "ß",
            "Größer\nund länger – 漢字 😀",
            &"äx".repeat(900),
        ] {
            let raw =
                set_field(&before, NOTE, "TextA", FieldValue::Text(text), Some(TIME)).unwrap();
            assert_eq!(raw.len(), seed.len());
            let after = Database::open(&raw).unwrap();
            for (old, new) in items(&before).into_iter().zip(items(&after)) {
                if old.0 == "TextA" {
                    assert_eq!(new.2, encode_text("", text).unwrap());
                } else {
                    assert_eq!(old, new);
                }
            }
            // Every place that describes the bucket agrees with it.
            let image = Image::new(&after, None).unwrap();
            let n = note(&after);
            let bucket = (0..image.buckets.len())
                .filter(|&b| image.buckets[b] < n.file_offset)
                .max_by_key(|&b| image.buckets[b])
                .unwrap();
            let l = image.bucket_layout(bucket).unwrap();
            let room = image.room(&l, &image.slots(&l).unwrap());
            assert_eq!(u16_of(&image.bytes, l.start + 42), room);
            let map = after.summary_bucket_descriptors().unwrap();
            assert_eq!(
                usize::from(map[bucket].second_largest_free_bytes),
                room >> 8
            );
            assert_eq!(map[bucket].modification_time.sort_key(), TIME.sort_key());
            let (old, new) = (note(&before).header, n.header);
            assert_eq!(new.sequence_number, old.sequence_number + 1);
            assert_eq!(new.modification_time.sort_key(), TIME.sort_key());
            // The changed item and the index follow the sequence number.
            let record = after.note_record(&n).unwrap();
            let sequences = record[100..].chunks(8).take(items(&after).len());
            let raised = sequences.filter(|d| u32::from(d[7]) == new.sequence_number);
            assert_eq!(raised.count(), 1);
            let index = IdIndex::locate(&raw).unwrap();
            let mut same = raw.clone();
            index.update(&mut same, &record[10..38], NOTE).unwrap();
            assert_eq!(same, raw);
            let header = after.header().bucket_modification;
            assert_eq!(header.sort_key(), TIME.sort_key());
            let document_time = Timedate::from_bytes(&raw[HEADER_DOCUMENT_TIME..][..8]).unwrap();
            assert_eq!(document_time.sort_key(), TIME.sort_key());
            assert_eq!(
                after.allocation_map().unwrap(),
                before.allocation_map().unwrap()
            );
        }
    }

    #[test]
    fn numbers_keep_their_type_and_time_is_optional() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let raw = set_field(&db, NOTE, "NumberA", FieldValue::Number(-1.5), None).unwrap();
        let after = Database::open(&raw).unwrap();
        let value = items(&after)
            .into_iter()
            .find(|i| i.0 == "NumberA")
            .unwrap()
            .2;
        assert_eq!(value, (-1.5f64).to_le_bytes());
        assert_eq!(note(&after).header, note(&db).header);
    }

    #[test]
    fn impossible_edits_are_refused() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let long = "x".repeat(20_000);
        for (id, field, value) in [
            (NOTE, "TextA", FieldValue::Number(1.0)),
            (NOTE, "TextA", FieldValue::Text("a\0b")),
            (NOTE, "TextA", FieldValue::Text(&long)),
            (NOTE, "NumberA", FieldValue::Number(f64::NAN)),
            (NOTE, "NoSuchField", FieldValue::Text("x")),
            (0x7FF2, "TextA", FieldValue::Text("x")),
        ] {
            assert!(set_field(&db, id, field, value, None).is_err(), "{field}");
        }
    }
}

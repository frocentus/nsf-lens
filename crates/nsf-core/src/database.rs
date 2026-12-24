//! Top-level read-only database view and the RRV → bucket/slot → note walk.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use crate::attachment::{decode_payload, object_payload, AttachmentError, FileObject};
use crate::bdb::Bdb;
use crate::bucket::Bucket;
use crate::cd::{parse_link_list, parse_with_links, walk_cd};
use crate::header::{BdbSlot, DbHeader, Info2};
use crate::item::{
    declared_item_bytes, non_summary_total, walk_items_adaptive, walk_items_at, ItemWalk,
    ItemWalkStop, NoteItem, ITEM_COMPRESSED, ITEM_PLACEHOLDER, ITEM_SEALED,
};
use crate::lmbcs::{decode_lmbcs, try_decode_lmbcs};
use crate::mime::{decode_transfer, Collector, MimeContent, MimeEntity, MimeError, MimePart};
use crate::note::{NoteHeader, HIDDEN};
use crate::reader::{slice, u16_at, u32_at};
use crate::rrv::{LegacyRrvBucket, RrvBucketHeader, RrvIter, RrvLocation};
use crate::superblock::{
    select_freshest, swap_map_page_nibbles, AllocationMap, SummaryBucketDescriptor, Superblock,
    SuperblockCopy, SuperblockLayout, SUMMARY_MAP_PAGE_LEN, SUPERBLOCK_HEADER_LEN,
};
use crate::{
    html, Error, FieldKind, LinkTarget, MimeKind, MimeSource, Reference, Result, RichText,
    RichTextHtml, Timedate,
};

/// Raw summary bucket descriptors are 14 bytes: u32 file position + u64
/// timestamp-shaped time + two free-byte counters. Only the first u32 is used.
const SUMMARY_DESCRIPTOR_LEN: usize = 14;
const SUMMARY_RESIDENT_PREFIX: usize = 224;
const SUMMARY_PAGE_HEADER_LEN: usize = 250;
const SUMMARY_DESCRIPTORS_PER_PAGE: usize = 567;
/// The non-summary bucket map follows the summary map in the superblock body:
/// one page with a 70-byte prefix and six bytes per bucket.
const NON_SUMMARY_PAGE_START: usize = 8206;
const NON_SUMMARY_PAGE_LEN: usize = 8198;
const NON_SUMMARY_PREFIX: usize = 70;
const NON_SUMMARY_DESCRIPTOR_LEN: usize = 6;
/// Marks a non-summary identifier that names a bucket (low 24 bits, from 1)
/// and a slot (bits 24 to 30, from 1) instead of a page or an offset.
const NON_SUMMARY_SLOT_FLAG: u32 = 0x8000_0000;
/// Header of a non-summary object, in front of the item values.
const NON_SUMMARY_HEADER_LEN: usize = 0x44;
pub const MAX_WITHHELD_DETAIL: usize = 10_000;

pub struct Database {
    bytes: Vec<u8>,
    header: DbHeader,
    bdb_cache: OnceLock<std::result::Result<Option<Bdb>, Error>>,
    /// Profile documents by the text in their field `$Name`.
    profiles: OnceLock<HashMap<String, ResolvedNote>>,
    /// RRV identifier → byte offset of records that have their own pages.
    file_positions: OnceLock<BTreeMap<u32, u64>>,
    /// File offsets of the non-summary buckets in the order of their numbers.
    non_summary_buckets: Vec<u64>,
}

/// The items of a note that make up its rich text.
#[derive(Default)]
struct NoteRichText<'a> {
    fields: Vec<RichTextParts<'a>>,
    links: Vec<LinkTarget>,
    form_links: Vec<LinkTarget>,
}

impl NoteRichText<'_> {
    /// The targets that the links in this field refer to by number. The
    /// contents of forms and pages have a list of their own.
    fn targets(&self, field: &str) -> &[LinkTarget] {
        match field.eq_ignore_ascii_case("$Body") {
            true => &self.form_links,
            false => &self.links,
        }
    }
}

struct RichTextParts<'a> {
    name: &'a str,
    values: Vec<&'a [u8]>,
    /// Size of the items that are damaged.
    damaged: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ResolvedNote {
    pub rrv_identifier: u32,
    pub file_offset: u64,
    pub header: NoteHeader,
    /// Length of the containing bucket slot for bucket-slot records. `None`
    /// for direct file-position records. Used only as a hard bound when the
    /// note's declared `size` ends inside the last item value.
    pub slot_len: Option<u32>,
    /// Is the note in the trash (soft deletion)? It is complete, but Notes shows
    /// it only there and removes it after some time. The list in the superblock
    /// decides, because Notes can lose the flag of the note when it compacts.
    pub in_trash: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WithheldLocation {
    FilePosition { file_position_pages: u32 },
    FileOffset { byte_offset: u64 },
    BucketSlot { bucket_index: u32, slot_index: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WithheldReason {
    IdentityMismatch {
        found_identifier: u32,
        found_note_class: u16,
    },
    NotANoteRecord {
        found_signature: u16,
    },
    Unresolvable,
}

impl WithheldReason {
    pub fn key(self) -> &'static str {
        match self {
            Self::IdentityMismatch { .. } => "identity_mismatch",
            Self::NotANoteRecord { .. } => "not_a_note_record",
            Self::Unresolvable => "unresolvable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct WithheldEntry {
    pub rrv_identifier: u32,
    pub location: WithheldLocation,
    pub reason: WithheldReason,
}

#[derive(Debug, Clone, Default)]
pub struct Enumeration {
    pub notes: Vec<ResolvedNote>,
    pub unresolved: u64,
    pub withheld: Vec<WithheldEntry>,
    pub withheld_truncated: bool,
    pub bucket_slot_entries: u64,
    pub file_position_entries: u64,
}

impl Enumeration {
    fn record(
        &mut self,
        rrv_identifier: u32,
        location: WithheldLocation,
        resolved: std::result::Result<ResolvedNote, WithheldReason>,
    ) {
        match resolved {
            Ok(note) => self.notes.push(note),
            Err(reason) => {
                self.unresolved += 1;
                if self.withheld.len() < MAX_WITHHELD_DETAIL {
                    self.withheld.push(WithheldEntry {
                        rrv_identifier,
                        location,
                        reason,
                    });
                } else {
                    self.withheld_truncated = true;
                }
            }
        }
    }

    pub fn total_entries(&self) -> u64 {
        self.bucket_slot_entries + self.file_position_entries
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerStatus {
    Readable,
    Empty,
    OpaqueOrEncrypted,
    UnsupportedOrCorrupt,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct EnumerationSummary {
    pub rrv_entries: u64,
    pub bucket_slot_entries: u64,
    pub file_position_entries: u64,
    pub verified_notes: usize,
    pub unresolved: u64,
    pub document_notes: usize,
    pub likely_deletion_stubs: usize,
    pub live_document_notes: usize,
    pub design_notes: usize,
    pub class_histogram: BTreeMap<String, u64>,
    pub withheld_by_reason: BTreeMap<String, u64>,
    pub withheld_truncated: bool,
}

impl EnumerationSummary {
    fn from_enumeration(en: &Enumeration) -> Self {
        let mut class_histogram = BTreeMap::new();
        let mut document_notes = 0usize;
        let mut likely_deletion_stubs = 0usize;
        let mut live_document_notes = 0usize;
        let mut design_notes = 0usize;
        for note in &en.notes {
            if note.header.note_class.is_document() {
                document_notes += 1;
            }
            if note.header.is_likely_deletion_stub() {
                likely_deletion_stubs += 1;
            } else if note.header.note_class.is_document() && !note.in_trash {
                live_document_notes += 1;
            }
            if note.header.note_class.is_design() {
                design_notes += 1;
            }
            let key = format!(
                "0x{:04X} {}",
                note.header.note_class.0,
                note.header.note_class.name()
            );
            *class_histogram.entry(key).or_insert(0) += 1;
        }
        let mut withheld_by_reason = BTreeMap::new();
        for w in &en.withheld {
            *withheld_by_reason
                .entry(w.reason.key().to_string())
                .or_insert(0) += 1;
        }
        Self {
            rrv_entries: en.total_entries(),
            bucket_slot_entries: en.bucket_slot_entries,
            file_position_entries: en.file_position_entries,
            verified_notes: en.notes.len(),
            unresolved: en.unresolved,
            document_notes,
            likely_deletion_stubs,
            live_document_notes,
            design_notes,
            class_histogram,
            withheld_by_reason,
            withheld_truncated: en.withheld_truncated,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Inspection {
    pub file_size: usize,
    pub file_header: crate::header::FileHeader,
    pub header: DbHeader,
    pub info2: Option<Info2>,
    pub superblocks: Vec<SuperblockCopy>,
    pub freshest_superblock: Option<SuperblockCopy>,
    pub superblock_body_bytes: Option<usize>,
    pub summary_bucket_descriptors: Option<usize>,
    pub non_summary_buckets: usize,
    pub bdb: Option<Bdb>,
    pub rrv_buckets: Vec<u64>,
    pub valid_rrv_buckets: usize,
    pub invalid_rrv_buckets: usize,
    pub enumeration: Option<EnumerationSummary>,
    pub status: ContainerStatus,
    pub diagnostics: Vec<String>,
}

/// Bucket offsets from the superblock body. Only a map of one page has been
/// seen, so larger ones are reported instead of guessed.
fn parse_non_summary_bucket_map(
    body: &[u8],
    count: usize,
    pages: u32,
    offset: u64,
) -> Result<Vec<u64>> {
    let table = NON_SUMMARY_PREFIX + count.saturating_mul(NON_SUMMARY_DESCRIPTOR_LEN);
    if pages != 1 || table > NON_SUMMARY_PAGE_LEN {
        return Err(Error::BadField {
            structure: "non-summary bucket map",
            offset,
            field: "descriptor pages",
            detail: format!("{count} buckets on {pages} pages are not supported"),
        });
    }
    let start = NON_SUMMARY_PAGE_START + NON_SUMMARY_PREFIX;
    let end = NON_SUMMARY_PAGE_START + table;
    let map = body.get(start..end).ok_or(Error::TooShort {
        structure: "non-summary bucket map",
        offset,
        needed: end,
        available: body.len(),
    })?;
    Ok(map
        .chunks_exact(NON_SUMMARY_DESCRIPTOR_LEN)
        .map(|d| u64::from(u32_at(d, 0)) << 8)
        .collect())
}

/// The slot a non-summary identifier with [`NON_SUMMARY_SLOT_FLAG`] names.
fn non_summary_slot<'a>(bytes: &'a [u8], buckets: &[u64], id: u32) -> Option<&'a [u8]> {
    let number = (id & 0x00FF_FFFF) as usize;
    let slot = ((id >> 24) & 0x7F) as u16;
    let offset = *buckets.get(number.checked_sub(1)?)?;
    let bucket = bytes.get(usize::try_from(offset).ok()?..)?;
    let (value, _) = Bucket::parse(bucket, offset).ok()?.slot(slot).ok()?;
    Some(value)
}

impl Database {
    pub fn open(bytes: &[u8]) -> Result<Self> {
        let header = DbHeader::parse(bytes)?;
        let mut db = Self {
            bytes: bytes.to_vec(),
            header,
            bdb_cache: OnceLock::new(),
            profiles: OnceLock::new(),
            file_positions: OnceLock::new(),
            non_summary_buckets: Vec::new(),
        };
        // Bucket payloads from current Notes clients have a nibble-checksum
        // layer. Decode a private copy before any bucket, RRV or note reader
        // sees the bytes. Invalid buckets are left untouched; structural
        // validation still happens later in the normal readers.
        db.non_summary_buckets = db.read_non_summary_bucket_map().unwrap_or_default();
        for offset in db.nibble_bucket_offsets().unwrap_or_default() {
            let _ = crate::bucket::descramble_bucket_nibbles(&mut db.bytes, offset);
        }
        Ok(db)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn header(&self) -> &DbHeader {
        &self.header
    }

    pub fn info2(&self) -> Result<Info2> {
        Info2::parse_at(&self.bytes)
    }

    /// All populated superblock copies, skipping slots that are empty or start
    /// with 0xAA fill instead of the 0x0E 0x00 signature.
    pub fn superblocks(&self) -> Result<Vec<SuperblockCopy>> {
        let info = self.info2()?;
        let mut out = Vec::with_capacity(4);
        for (slot, s) in info.superblocks.iter().enumerate() {
            let Some(off) = s.byte_offset() else {
                continue;
            };
            let Ok(hdr) = slice(&self.bytes, off, SUPERBLOCK_HEADER_LEN, "superblock header")
            else {
                continue;
            };
            if hdr[0..2] != crate::superblock::SUPERBLOCK_SIGNATURE {
                continue;
            }
            let header = Superblock::parse(hdr)?;
            out.push(SuperblockCopy {
                slot,
                file_offset: off,
                header,
            });
        }
        Ok(out)
    }

    pub fn freshest_superblock(&self) -> Result<Option<SuperblockCopy>> {
        Ok(select_freshest(&self.superblocks()?))
    }

    /// Decompress the chained CX body between the 100-byte header and the
    /// 12-byte footer. The first four bytes of the region are a segment length.
    pub fn superblock_body(&self, copy: &SuperblockCopy) -> Result<Vec<u8>> {
        let total = copy.header.declared_size as usize;
        if total < SUPERBLOCK_HEADER_LEN + 12 + 4 {
            return Err(Error::BadField {
                structure: "superblock body",
                offset: copy.file_offset,
                field: "declared size",
                detail: format!("{total} too small"),
            });
        }
        let comp_len = total - SUPERBLOCK_HEADER_LEN - 12;
        let region = slice(
            &self.bytes,
            copy.file_offset + SUPERBLOCK_HEADER_LEN as u64,
            comp_len,
            "superblock compressed body",
        )?;
        crate::cx::decompress_cx_chain(region, copy.header.uncompressed_size as usize)
    }

    /// Raw 4-byte file positions from the global summary-bucket descriptor
    /// map. Out-of-file entries become zero and will not resolve, rather than
    /// aborting the whole enumeration.
    fn summary_bucket_raw_fps(&self, copy: &SuperblockCopy, body: &[u8]) -> Result<Vec<u32>> {
        let pages = copy.header.summary_descriptor_pages as usize;
        if pages > 4096 {
            return Err(Error::BadField {
                structure: "summary bucket descriptor map",
                offset: copy.file_offset,
                field: "descriptor page count",
                detail: format!("{pages} is implausible"),
            });
        }
        let mut fps = Vec::new();
        for page in 0..pages.saturating_sub(1) {
            let at = page * SUMMARY_DESCRIPTOR_LEN;
            let page_fp = body
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .ok_or(Error::TooShort {
                    structure: "summary descriptor page index",
                    offset: copy.file_offset,
                    needed: at + 4,
                    available: body.len(),
                })?;
            let page = usize::try_from(u64::from(page_fp) << 8)
                .ok()
                .and_then(|at| self.bytes.get(at..at.checked_add(SUMMARY_MAP_PAGE_LEN)?))
                .and_then(|page| <[u8; SUMMARY_MAP_PAGE_LEN]>::try_from(page).ok());
            let Some(mut page) = page else {
                // Keeps the numbers of the buckets on later pages.
                fps.extend([0; SUMMARY_DESCRIPTORS_PER_PAGE]);
                continue;
            };
            swap_map_page_nibbles(&mut page, None);
            let entries = page[SUMMARY_PAGE_HEADER_LEN..].chunks_exact(SUMMARY_DESCRIPTOR_LEN);
            fps.extend(entries.map(|d| u32_at(d, 0)));
        }
        let prefix = SUMMARY_RESIDENT_PREFIX + pages.saturating_sub(1) * SUMMARY_DESCRIPTOR_LEN;
        let count = copy.header.number_of_summary_buckets as usize;
        if count > 10_000_000 {
            return Err(Error::BadField {
                structure: "summary bucket descriptor map",
                offset: copy.file_offset,
                field: "summary bucket count",
                detail: format!("{count} is implausible"),
            });
        }
        for k in 0..count {
            let at = prefix + k * SUMMARY_DESCRIPTOR_LEN;
            let fp = body
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .unwrap_or(0);
            fps.push(fp);
        }
        Ok(fps)
    }

    /// Byte offsets of the summary buckets in global `bucket_index` order.
    pub fn summary_bucket_offsets(&self) -> Result<Vec<u64>> {
        let Some(sb) = self.freshest_superblock()? else {
            return Ok(Vec::new());
        };
        let body = self.superblock_body(&sb)?;
        Ok(self
            .summary_bucket_raw_fps(&sb, &body)?
            .into_iter()
            .map(|fp| u64::from(fp) << 8)
            .collect())
    }

    /// File offsets of the non-summary buckets; bucket 1 comes first. Empty
    /// if there are none or their map is not supported.
    pub fn non_summary_bucket_offsets(&self) -> &[u64] {
        &self.non_summary_buckets
    }

    /// File offsets of all buckets that carry the nibble layer.
    pub fn nibble_bucket_offsets(&self) -> Result<Vec<u64>> {
        let mut offsets = self.summary_bucket_offsets()?;
        offsets.extend(self.non_summary_buckets.iter().filter(|&&o| o != 0));
        Ok(offsets)
    }

    fn read_non_summary_bucket_map(&self) -> Result<Vec<u64>> {
        let Some(sb) = self.freshest_superblock()? else {
            return Ok(Vec::new());
        };
        let count = sb.header.number_of_non_summary_buckets as usize;
        let pages = sb.header.non_summary_descriptor_pages;
        if count == 0 {
            return Ok(Vec::new());
        }
        let body = self.superblock_body(&sb)?;
        parse_non_summary_bucket_map(&body, count, pages, sb.file_offset)
    }

    /// Decode the summary-bucket descriptors of the freshest superblock,
    /// including modification time and the two largest-free-byte counters.
    pub fn summary_bucket_descriptors(&self) -> Result<Vec<SummaryBucketDescriptor>> {
        let Some(sb) = self.freshest_superblock()? else {
            return Ok(Vec::new());
        };
        if sb.header.summary_descriptor_pages == 0 {
            return Ok(Vec::new());
        }
        let body = self.superblock_body(&sb)?;
        let at = SUMMARY_RESIDENT_PREFIX
            + (sb.header.summary_descriptor_pages as usize - 1) * SUMMARY_DESCRIPTOR_LEN;
        let count = sb.header.number_of_summary_buckets as usize;
        if count > 1_000_000 {
            return Err(Error::BadField {
                structure: "summary bucket descriptors",
                offset: sb.file_offset,
                field: "count",
                detail: format!("{count} is implausible"),
            });
        }
        let mut out = Vec::with_capacity(count);
        for idx in 0..count {
            let start = at + idx * SummaryBucketDescriptor::LEN;
            let slice = body
                .get(start..start + SummaryBucketDescriptor::LEN)
                .ok_or(Error::TooShort {
                    structure: "summary bucket descriptor",
                    offset: sb.file_offset,
                    needed: start + SummaryBucketDescriptor::LEN,
                    available: body.len(),
                })?;
            out.push(SummaryBucketDescriptor::parse(slice)?);
        }
        Ok(out)
    }

    /// Parse the freshest BDB. For modern ODS the two Info2 slots are both
    /// tried and the valid one with the higher write count wins.
    pub fn bucket_descriptor_block(&self) -> Result<Option<Bdb>> {
        self.bdb_cache
            .get_or_init(|| self.load_bucket_descriptor_block())
            .clone()
    }

    /// The same without a copy.
    pub(crate) fn cached_bdb(&self) -> Option<&Bdb> {
        self.bdb_cache
            .get_or_init(|| self.load_bucket_descriptor_block())
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
    }

    pub(crate) fn profiles(&self) -> &HashMap<String, ResolvedNote> {
        self.profiles.get_or_init(|| {
            let notes = self.enumerate_notes().map(|n| n.notes);
            let notes = notes.unwrap_or_default().into_iter();
            let notes = notes.filter(|n| n.header.status_flags & HIDDEN != 0);
            let named = notes.filter_map(|note| {
                let items = self.note_items(&note);
                let bdb = self.cached_bdb()?;
                let name = items.iter().find(|i| bdb.name(i.name_id) == Some("$Name"));
                Some((decode_lmbcs(name?.data()).to_lowercase(), note))
            });
            named.collect()
        })
    }

    /// The title of the database, as Notes shows it.
    pub fn title(&self) -> String {
        crate::header::title(&self.bytes)
    }

    /// The ID that all replicas of the database share, such as
    /// `C1258EAE:005C2B08`.
    pub fn replica_id(&self) -> Option<String> {
        let id = crate::header::replica_id(&self.bytes)?;
        Some(format!("{:08X}:{:08X}", id.inner_1, id.inner_0))
    }

    fn load_bucket_descriptor_block(&self) -> Result<Option<Bdb>> {
        if self.header.uses_byte_positions() {
            if self.header.bdb_position == 0 {
                return Ok(None);
            }
            return Ok(Some(Bdb::parse_legacy(
                &self.bytes,
                self.header.position_bytes(self.header.bdb_position),
                self.header.bdb_size,
            )?));
        }
        let info = self.info2()?;
        let mut best: Option<Bdb> = None;
        let mut first_error: Option<Error> = None;
        let mut saw_slot = false;
        for BdbSlot {
            size_bytes,
            position_pages,
        } in info.bdbs
        {
            let Some(off) = (if position_pages == 0 || size_bytes == 0 {
                None
            } else {
                Some(u64::from(position_pages) * 256)
            }) else {
                continue;
            };
            saw_slot = true;
            match Bdb::parse_modern(&self.bytes, off, size_bytes) {
                Ok(bdb) => {
                    if best
                        .as_ref()
                        .map_or(true, |b| bdb.write_count > b.write_count)
                    {
                        best = Some(bdb);
                    }
                }
                Err(e) => {
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                }
            }
        }
        if best.is_none() && saw_slot {
            if let Some(e) = first_error {
                return Err(e);
            }
        }
        Ok(best)
    }

    fn modern_rrv_layout(&self) -> Result<Option<(usize, BTreeSet<u64>)>> {
        let sb_size = self
            .freshest_superblock()?
            .map(|s| s.header.rrv_bucket_size as usize)
            .unwrap_or(0);
        let rrv_size = if sb_size != 0 {
            sb_size
        } else {
            self.header.rrv_bucket_size as usize
        };
        if rrv_size == 0 {
            return Ok(None);
        }
        let mut offsets = BTreeSet::new();
        if let Ok(Some(bdb)) = self.bucket_descriptor_block() {
            offsets.extend(bdb.rrv_buckets.iter().map(|d| d.file_offset));
        }
        if self.header.data_rrv_position != 0 {
            offsets.insert(u64::from(self.header.data_rrv_position) << 8);
        }
        if self.header.non_data_rrv_position != 0 {
            offsets.insert(u64::from(self.header.non_data_rrv_position) << 8);
        }
        Ok(Some((rrv_size, offsets)))
    }

    /// IDs of the notes in the trash, from the list in the superblock.
    fn notes_in_trash(&self) -> Option<Vec<u32>> {
        let copy = self.freshest_superblock().ok()??;
        if copy.header.soft_deleted_entries == 0 {
            return None;
        }
        let body = self.superblock_body(&copy).ok()?;
        let layout = SuperblockLayout::new(&copy.header, body.len()).ok()?;
        layout.notes_in_trash(&body)
    }

    /// The newest data RRV bucket as the superblock holds it, with the file
    /// offset it belongs to. Notes writes the bucket in the file only later, so
    /// there it can still consist of deletion marks.
    fn resident_rrv_bucket(&self) -> Option<(u64, Vec<u8>)> {
        let copy = self.freshest_superblock().ok()??;
        let body = self.superblock_body(&copy).ok()?;
        let layout = SuperblockLayout::new(&copy.header, body.len()).ok()?;
        let offset = u64::from(copy.header.data_rrv_position) << 8;
        let bucket = body.get(layout.rrv_bucket)?;
        let header = RrvBucketHeader::parse(bucket, offset).ok()?;
        (offset != 0 && header.initial_rrv_identifier == copy.header.rrv_identifier_low)
            .then(|| (offset, bucket.to_vec()))
    }

    /// The current contents of all RRV buckets, by file offset.
    pub fn rrv_buckets(&self) -> Result<BTreeMap<u64, Cow<'_, [u8]>>> {
        let Some((size, offsets)) = self.modern_rrv_layout()? else {
            return Ok(BTreeMap::new());
        };
        let mut buckets: BTreeMap<_, _> = offsets
            .into_iter()
            .filter_map(|o| Some((o, slice(&self.bytes, o, size, "RRV bucket").ok()?.into())))
            .collect();
        if let Some((offset, bucket)) = self.resident_rrv_bucket() {
            buckets.insert(offset, bucket.into());
        }
        Ok(buckets)
    }

    /// Which pages of the file are in use according to the newest superblock.
    pub fn allocation_map(&self) -> Result<Option<AllocationMap>> {
        let Some(copy) = self.freshest_superblock()? else {
            return Ok(None);
        };
        let body = self.superblock_body(&copy)?;
        let layout = SuperblockLayout::new(&copy.header, body.len())?;
        let mut bits = Vec::new();
        let offsets = layout.bitmap_offsets(&body);
        for &offset in offsets.iter().take(offsets.len().saturating_sub(1)) {
            let size = copy.header.bitmap_size as usize;
            bits.extend_from_slice(slice(&self.bytes, offset, size, "allocation bitmap")?);
        }
        bits.extend_from_slice(&body[layout.bitmap]);
        Ok(Some(AllocationMap { bits }))
    }

    fn note_at_modern(
        &self,
        expected: u32,
        file_offset: u64,
        slot_len: Option<u32>,
    ) -> std::result::Result<ResolvedNote, WithheldReason> {
        let Some(buf) = self.bytes.get(file_offset as usize..) else {
            return Err(WithheldReason::Unresolvable);
        };
        let found_signature = u16::from_le_bytes([
            buf.first().copied().unwrap_or(0),
            buf.get(1).copied().unwrap_or(0),
        ]);
        match NoteHeader::parse_modern(buf) {
            Ok(header) if header.rrv_identifier == expected => Ok(ResolvedNote {
                rrv_identifier: expected,
                file_offset,
                in_trash: header.has_trash_flag(),
                header,
                slot_len,
            }),
            Ok(header) => Err(WithheldReason::IdentityMismatch {
                found_identifier: header.rrv_identifier,
                found_note_class: header.note_class.0,
            }),
            Err(_) => Err(WithheldReason::NotANoteRecord { found_signature }),
        }
    }

    fn note_at_legacy(
        &self,
        expected: u32,
        file_offset: u64,
        slot_len: Option<u32>,
    ) -> std::result::Result<ResolvedNote, WithheldReason> {
        let Some(buf) = self.bytes.get(file_offset as usize..) else {
            return Err(WithheldReason::Unresolvable);
        };
        let found_signature = u16::from_le_bytes([
            buf.first().copied().unwrap_or(0),
            buf.get(1).copied().unwrap_or(0),
        ]);
        match NoteHeader::parse_legacy(buf) {
            Ok(header) if header.rrv_identifier == expected => Ok(ResolvedNote {
                rrv_identifier: expected,
                file_offset,
                in_trash: header.has_trash_flag(),
                header,
                slot_len,
            }),
            Ok(header) => Err(WithheldReason::IdentityMismatch {
                found_identifier: header.rrv_identifier,
                found_note_class: header.note_class.0,
            }),
            Err(_) => Err(WithheldReason::NotANoteRecord { found_signature }),
        }
    }

    fn resolve_bucket_slot(
        &self,
        raw_fps: &[u32],
        bucket_index: u32,
        slot_index: u16,
        expected: u32,
    ) -> std::result::Result<ResolvedNote, WithheldReason> {
        let Some(ordinal) = (bucket_index as usize).checked_sub(1) else {
            return Err(WithheldReason::Unresolvable);
        };
        let Some(&position) = raw_fps.get(ordinal) else {
            return Err(WithheldReason::Unresolvable);
        };
        let offset = u64::from(position) << 8;
        let slot = usize::try_from(offset)
            .ok()
            .and_then(|at| self.bytes.get(at..))
            .and_then(|buf| Bucket::parse(buf, offset).ok())
            .and_then(|bucket| {
                let (slot, at) = bucket.slot(slot_index).ok()?;
                Some((slot.len(), at))
            });
        let Some((len, at)) = slot else {
            return Err(WithheldReason::Unresolvable);
        };
        self.note_at_modern(expected, at, u32::try_from(len).ok())
    }

    /// All notes of the database. A database whose notes are unreadable as a
    /// whole, as in an encrypted one, is an error and not an empty list.
    pub fn enumerate_notes(&self) -> Result<Enumeration> {
        let notes = self.walk_notes()?;
        if self.is_opaque(&notes) {
            return Err(Error::Unsupported {
                what: "database",
                detail: "no note can be read, it is encrypted or damaged".into(),
            });
        }
        Ok(notes)
    }

    /// Signs of an encrypted database: there is no readable note, and either no
    /// RRV bucket begins with its signature or the Info2 trailer is not 0. The
    /// file header, superblock and field names stay readable in such a file.
    fn is_opaque(&self, notes: &Enumeration) -> bool {
        // ODS 20 has another RRV bucket header and no Information2.
        if !notes.notes.is_empty() || self.header.uses_byte_positions() {
            return false;
        }
        let buckets = match self.modern_rrv_layout() {
            Ok(Some((_, offsets))) => offsets,
            _ => BTreeSet::new(),
        };
        self.info2().is_ok_and(|i| i.trailer != 0)
            || (!buckets.is_empty() && !buckets.iter().any(|&at| self.has_rrv_header(at)))
    }

    fn has_rrv_header(&self, offset: u64) -> bool {
        slice(&self.bytes, offset, 32, "RRV bucket")
            .is_ok_and(|b| RrvBucketHeader::parse(b, offset).is_ok())
    }

    fn walk_notes(&self) -> Result<Enumeration> {
        if self.header.uses_byte_positions() {
            return Ok(self.enumerate_legacy());
        }
        let mut out = Enumeration::default();
        if self.modern_rrv_layout()?.is_none() {
            return Ok(out);
        }
        let buckets = self.rrv_buckets()?;

        let raw_fps = match self.freshest_superblock() {
            Ok(Some(sb)) => match self.superblock_body(&sb) {
                Ok(body) => self.summary_bucket_raw_fps(&sb, &body).unwrap_or_default(),
                Err(_) => Vec::new(),
            },
            _ => Vec::new(),
        };
        for (&off, bucket) in &buckets {
            let Ok((_, iter)) = RrvIter::new(bucket, off) else {
                continue;
            };
            for entry in iter {
                match entry.location {
                    RrvLocation::FilePosition {
                        file_position_pages,
                    } => {
                        out.file_position_entries += 1;
                        let target = u64::from(file_position_pages) << 8;
                        let r = self.note_at_modern(entry.rrv_identifier, target, None);
                        out.record(
                            entry.rrv_identifier,
                            WithheldLocation::FilePosition {
                                file_position_pages,
                            },
                            r,
                        );
                    }
                    RrvLocation::BucketSlot {
                        bucket_index,
                        slot_index,
                        nonsum: _,
                    } => {
                        out.bucket_slot_entries += 1;
                        let r = self.resolve_bucket_slot(
                            &raw_fps,
                            bucket_index,
                            slot_index,
                            entry.rrv_identifier,
                        );
                        out.record(
                            entry.rrv_identifier,
                            WithheldLocation::BucketSlot {
                                bucket_index,
                                slot_index,
                            },
                            r,
                        );
                    }
                }
            }
        }
        // Summary buckets carry their own slot table. If the superblock's RRV
        // bucket cannot be read, the one in the file may still lack the newest
        // notes; walk the summary buckets too and skip records already
        // reported through an RRV reference.
        let mut seen_ids: BTreeSet<u32> = out
            .notes
            .iter()
            .map(|n| n.header.rrv_identifier)
            .chain(out.withheld.iter().map(|w| w.rrv_identifier))
            .collect();
        for (ordinal, &fp) in raw_fps.iter().enumerate() {
            let bucket_off = u64::from(fp) << 8;
            let Some(buf) = self.bytes.get(bucket_off as usize..) else {
                continue;
            };
            let Ok(bucket) = Bucket::parse(buf, bucket_off) else {
                continue;
            };
            let count = bucket.header().number_of_slots.min(u32::from(u16::MAX));
            for slot_no in 1..=count {
                let Ok((slot, slot_off)) = bucket.slot(slot_no as u16) else {
                    continue;
                };
                let Ok(header) = NoteHeader::parse_modern(slot) else {
                    continue;
                };
                if !seen_ids.insert(header.rrv_identifier) {
                    continue;
                }
                out.bucket_slot_entries += 1;
                let resolved = self.note_at_modern(
                    header.rrv_identifier,
                    slot_off,
                    Some(u32::try_from(slot.len()).unwrap_or(u32::MAX)),
                );
                out.record(
                    header.rrv_identifier,
                    WithheldLocation::BucketSlot {
                        bucket_index: (ordinal as u32).saturating_add(1),
                        slot_index: slot_no as u16,
                    },
                    resolved,
                );
            }
        }
        let trash = self.notes_in_trash().unwrap_or_default();
        for note in &mut out.notes {
            note.in_trash |= trash.contains(&note.rrv_identifier);
        }
        Ok(out)
    }

    fn legacy_rrv_buckets(&self) -> Vec<(u64, LegacyRrvBucket<'_>)> {
        let bucket_size = self.header.rrv_bucket_size as usize;
        if bucket_size < crate::rrv::LEGACY_RRV_HEADER_LEN {
            return Vec::new();
        }
        let mut offsets = vec![
            self.header.data_rrv_position,
            self.header.non_data_rrv_position,
        ];
        if let Ok(Some(bdb)) = self.bucket_descriptor_block() {
            offsets.extend(
                bdb.rrv_buckets
                    .iter()
                    .filter_map(|d| u32::try_from(d.file_offset).ok()),
            );
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for start_raw in offsets {
            let mut pos = u64::from(start_raw);
            while pos != 0 && seen.insert(pos) {
                let Ok(buf) = slice(&self.bytes, pos, bucket_size, "legacy RRV bucket") else {
                    break;
                };
                let Ok(bucket) = LegacyRrvBucket::parse(buf, pos) else {
                    break;
                };
                pos = u64::from(bucket.previous_bucket_position);
                out.push((pos, bucket));
            }
        }
        out
    }

    fn enumerate_legacy(&self) -> Enumeration {
        let mut out = Enumeration::default();
        for (_, bucket) in self.legacy_rrv_buckets() {
            for (id, off) in bucket.entries() {
                out.file_position_entries += 1;
                let r = self.note_at_legacy(id, off, None);
                out.record(id, WithheldLocation::FileOffset { byte_offset: off }, r);
            }
        }
        out
    }

    pub fn note_record(&self, note: &ResolvedNote) -> Option<&[u8]> {
        let start = usize::try_from(note.file_offset).ok()?;
        let end = start.checked_add(note.header.size as usize)?;
        self.bytes.get(start..end)
    }

    /// Record window used for item parsing. For a bucket-slot record the
    /// slot's actual length is an allocation boundary: several real notes
    /// declare a `size` two to four bytes shorter than the final value's
    /// declared extent, while the remaining bytes still live inside that slot.
    /// Without a slot there is no such proven boundary, so only `size` is used.
    fn note_item_record(&self, note: &ResolvedNote) -> Option<&[u8]> {
        if let Some(slot_len) = note.slot_len {
            let start = usize::try_from(note.file_offset).ok()?;
            // Usually the slot is at least as large as the declared note. A
            // few records declare a note size slightly larger than the slot
            // table entry while the value bytes legitimately continue to the
            // declared end inside the bucket padding. Never shrink below the
            // note's own size; never read beyond the larger of both bounds.
            let len = (slot_len as usize).max(note.header.size as usize);
            let end = start.checked_add(len)?;
            return self.bytes.get(start..end);
        }
        self.note_record(note)
    }

    fn legacy_non_summary(&self, note: &ResolvedNote) -> Option<&[u8]> {
        let size = note.header.non_summary_data_size as usize;
        if note.header.non_summary_data_identifier == 0 || size == 0 {
            return None;
        }
        let rec = self.note_record(note)?;
        let declared = non_summary_total(rec, note.header.number_of_note_items, 84)?;
        if declared != size {
            return None;
        }
        let off = note.header.non_summary_data_identifier as usize;
        self.bytes.get(off..off.checked_add(size)?)
    }

    /// Notes normally stores the item count in the note header. Some records
    /// (observed after repair/compaction) retain a stale, too-large count while
    /// only a shorter descriptor table precedes the values. Return the longest
    /// prefix whose name IDs all exist in the UNK table.
    fn effective_item_count(&self, record: &[u8], declared: u16, header_len: usize) -> (u16, bool) {
        let Some(bdb) = self.cached_bdb() else {
            return (declared, false);
        };
        let name_count = bdb.unk_names.len();
        if name_count == 0 {
            return (declared, false);
        }
        let plausible = |n: usize| -> bool {
            let Some(end) = n.checked_mul(8).and_then(|v| header_len.checked_add(v)) else {
                return false;
            };
            if end > record.len() {
                return false;
            }
            (0..n).all(|i| usize::from(u16_at(record, header_len + i * 8)) < name_count)
        };
        if plausible(usize::from(declared)) {
            return (declared, false);
        }
        for n in (0..usize::from(declared)).rev() {
            if plausible(n) {
                return (n as u16, true);
            }
        }
        (declared, false)
    }

    fn modern_layout_for<'b>(
        &'b self,
        note: &ResolvedNote,
        record: &'b [u8],
        n: u16,
        header_len: usize,
    ) -> (Option<usize>, Option<&'b [u8]>) {
        let table_end = header_len.saturating_add(usize::from(n) * 8);
        let nsid = note.header.non_summary_data_identifier as usize;
        let nssize = note.header.non_summary_data_size as usize;
        if nsid != 0 && nssize != 0 {
            if self.non_summary_in_record(note, table_end, record.len()) {
                // Non-summary values stored at a relative offset at the end of
                // the note's own record (common for inline msgpack values).
                return (Some(nsid - table_end), record.get(nsid..nsid + nssize));
            }
            if let Some(obj) = self.non_summary_object(note) {
                if obj.len() >= NON_SUMMARY_HEADER_LEN {
                    let payload = &obj[NON_SUMMARY_HEADER_LEN..];
                    if let Some(total) = declared_item_bytes(record, n, header_len) {
                        // The object may end in unused bytes; Notes leaves 68 of
                        // them after sealing a small note. The flags decide when
                        // they account for the whole record.
                        let external = non_summary_total(record, n, header_len).unwrap_or(total);
                        let inline = total - external;
                        if external < payload.len()
                            && Self::item_table_covers_note(
                                note,
                                n,
                                header_len,
                                Some(inline),
                                false,
                            )
                        {
                            return (Some(inline), payload.get(..external));
                        }
                        if total >= payload.len() {
                            return (Some(total - payload.len()), Some(payload));
                        }
                    }
                }
            }
            (None, None)
        } else if nsid == 0 && nssize == 0 {
            (declared_item_bytes(record, n, header_len), None)
        } else {
            (None, None)
        }
    }

    /// Count values whose bytes contradict the field kind declared by the BDB
    /// (for example a "text" value containing binary bytes). Used only to pick
    /// between competing descriptor counts on an inconsistent note header.
    fn invalid_typed_values(&self, walk: &ItemWalk<'_>) -> usize {
        let Some(bdb) = self.cached_bdb() else {
            return 0;
        };
        let mut invalid = 0usize;
        for item in &walk.items {
            if item.type_flags & (ITEM_SEALED | ITEM_COMPRESSED) == ITEM_COMPRESSED
                && item.is_damaged()
            {
                invalid += 1;
            }
            if item.data().is_empty() || item.type_flags & ITEM_SEALED != 0 {
                continue;
            }
            let declared = bdb.field_kind(item.name_id);
            let ok = match item.effective_kind(declared) {
                // The first piece of a long HTML value starts with 76 zero bytes.
                crate::FieldKind::Html if item.data()[0] == 0 => {
                    let data = item.data();
                    let text = data.iter().position(|&b| b != 0).unwrap_or(data.len());
                    try_decode_lmbcs(&data[text..]).is_some()
                }
                crate::FieldKind::Text | crate::FieldKind::Html => {
                    item.as_strict_text().is_some() || item.as_multiline_text().is_some()
                }
                crate::FieldKind::Rfc822Text => item.as_rfc822().is_some(),
                crate::FieldKind::MimePart => MimePart::parse(item.data()).is_ok(),
                crate::FieldKind::RichText => walk_cd(item.data()).unread == 0,
                crate::FieldKind::TextList => {
                    item.data() == [0, 0] // an empty list
                        || item.as_text_list().is_some()
                        || item.as_strict_text().is_some()
                        || item.as_multiline_text().is_some()
                }
                crate::FieldKind::Number => item.as_number().is_some(),
                crate::FieldKind::Time => item.as_timestamp().is_some(),
                _ => true,
            };
            if !ok {
                invalid += 1;
            }
        }
        invalid
    }

    fn walk_is_structurally_complete(walk: &ItemWalk<'_>) -> bool {
        walk.stop == ItemWalkStop::Complete
            && walk.unreached.is_empty()
            && walk.external_bytes_used == walk.external_bytes_available
    }

    fn walk_is_clean(&self, walk: &ItemWalk<'_>) -> bool {
        Self::walk_is_structurally_complete(walk) && self.invalid_typed_values(walk) == 0
    }

    /// Is the non-summary identifier an offset into the note's own record?
    ///
    /// It is a page number otherwise, and a small page number can look like an
    /// offset into a long record. An object that names this note settles it.
    fn non_summary_in_record(&self, note: &ResolvedNote, table_end: usize, len: usize) -> bool {
        let id = note.header.non_summary_data_identifier as usize;
        let size = note.header.non_summary_data_size as usize;
        id >= table_end
            && id.checked_add(size).is_some_and(|e| e <= len)
            && self.non_summary_object(note).is_none()
    }

    /// Does an item table of `n` entries account for the whole note record?
    ///
    /// Header, table, inline values and the IDs of the responses are followed
    /// only by an optional eight-byte trailer and padding to four bytes, so at
    /// most 11 bytes may remain. Behind non-summary values Notes also leaves
    /// the room for the 68-byte header of their object. A shorter table can
    /// always look valid on its own; without this check it would silently drop
    /// the remaining items.
    fn item_table_covers_note(
        note: &ResolvedNote,
        n: u16,
        header_len: usize,
        inline_sum: Option<usize>,
        in_record: bool,
    ) -> bool {
        const MAX_TRAILING_BYTES: usize = 11;
        const OBJECT_HEADER_LEN: usize = 68;
        let table_end = header_len + usize::from(n) * 8;
        let ns = note.header.non_summary_data_size as usize;
        let size = note.header.size as usize;
        let responses = 4 * usize::from(note.header.number_of_responses);
        inline_sum
            .and_then(|v| v.checked_add(table_end + responses))
            .and_then(|v| v.checked_add(if in_record { ns } else { 0 }))
            .and_then(|used| size.checked_sub(used))
            .is_some_and(|rest| {
                rest <= MAX_TRAILING_BYTES + if in_record { OBJECT_HEADER_LEN } else { 0 }
            })
    }

    pub fn note_items_walk(&self, note: &ResolvedNote) -> ItemWalk<'_> {
        let Some(record) = self.note_item_record(note) else {
            return ItemWalk {
                items: Vec::new(),
                claimed: note.header.number_of_note_items,
                stop: ItemWalkStop::TableDoesNotFit {
                    needed: 0,
                    record_len: 0,
                },
                unreached: Vec::new(),
                external_bytes_used: 0,
                external_bytes_available: 0,
                header_count_adjusted: false,
            };
        };
        if self.header.uses_byte_positions() {
            let ns = self.legacy_non_summary(note);
            walk_items_at(record, note.header.number_of_note_items, 84, ns)
        } else {
            let declared = note.header.number_of_note_items;
            let header_len = usize::from(note.header.header_len);
            if declared == 0 {
                return walk_items_adaptive(
                    record,
                    0,
                    header_len,
                    declared_item_bytes(record, 0, header_len),
                    None,
                );
            }

            let (upper, _) = self.effective_item_count(record, declared, header_len);
            let mut fallback: Option<ItemWalk<'_>> = None;
            for n in (1..=upper).rev() {
                let (inline_sum, payload) = self.modern_layout_for(note, record, n, header_len);
                let table_end = header_len + usize::from(n) * 8;
                let size = note.header.size as usize;
                let in_record = self.non_summary_in_record(note, table_end, size);
                let covers =
                    Self::item_table_covers_note(note, n, header_len, inline_sum, in_record);
                if n != declared && !covers && fallback.is_some() {
                    continue;
                }
                let mut walk = walk_items_adaptive(record, n, header_len, inline_sum, payload);
                // The declared count is trusted when it explains the record,
                // whatever the values look like. A smaller one needs both.
                let accepted = if n == declared {
                    self.walk_is_clean(&walk)
                        || (covers && Self::walk_is_structurally_complete(&walk))
                } else {
                    covers && self.walk_is_clean(&walk)
                };
                if accepted {
                    if n != declared {
                        // Keep both facts visible: what the header claimed and
                        // how many descriptors actually produced a clean layout.
                        walk.claimed = declared;
                        walk.header_count_adjusted = true;
                    }
                    return walk;
                }
                if fallback.is_none() {
                    walk.claimed = declared;
                    walk.header_count_adjusted = n != declared;
                    fallback = Some(walk);
                }
            }
            if let Some(walk) = &mut fallback {
                if walk.stop == ItemWalkStop::Complete && walk.unreached.is_empty() {
                    walk.stop = ItemWalkStop::LayoutNotConfirmed;
                }
            }
            fallback.unwrap_or_else(|| {
                walk_items_adaptive(
                    record,
                    declared,
                    header_len,
                    declared_item_bytes(record, declared, header_len),
                    None,
                )
            })
        }
    }

    pub fn note_items(&self, note: &ResolvedNote) -> Vec<crate::NoteItem<'_>> {
        self.note_items_walk(note).items
    }

    /// Compatibility alias for callers that want all field values: summary
    /// items and values that had to be taken from the verified non-summary
    /// object are now both part of [`Self::note_items_walk`].
    pub fn note_fields_walk(&self, note: &ResolvedNote) -> ItemWalk<'_> {
        self.note_items_walk(note)
    }

    /// Return the complete non-summary object only if its own header agrees
    /// with the note's identifier and size. It has pages of its own or, in
    /// databases of older versions, a slot in a non-summary bucket.
    pub fn non_summary_object(&self, note: &ResolvedNote) -> Option<&[u8]> {
        if self.header.uses_byte_positions() {
            return None;
        }
        let id = note.header.non_summary_data_identifier;
        let size = note.header.non_summary_data_size as usize;
        if id == 0 || size < 10 {
            return None;
        }
        let obj = if id & NON_SUMMARY_SLOT_FLAG != 0 {
            // The slot is padded to four bytes.
            non_summary_slot(&self.bytes, &self.non_summary_buckets, id)?.get(..size)?
        } else {
            let off = usize::try_from(u64::from(id) << 8).ok()?;
            self.bytes.get(off..off.checked_add(size)?)?
        };
        let header_size = u32::from_le_bytes(obj[2..6].try_into().ok()?) as usize;
        let header_rrv = u32::from_le_bytes(obj[6..10].try_into().ok()?);
        if obj[0..2] != [0x10, 0x00] || header_size != size || header_rrv != note.rrv_identifier {
            return None;
        }
        Some(obj)
    }

    /// The rich text fields of a note in item order. Encrypted items are left out.
    pub fn rich_text(&self, note: &ResolvedNote) -> Vec<RichText> {
        self.with_rich_text(note, |parts| {
            let read = |field: &RichTextParts<'_>| {
                let targets = parts.targets(field.name);
                let mut out = parse_with_links(field.name, &field.values, targets);
                out.unread_bytes += field.damaged;
                out
            };
            parts.fields.iter().map(read).collect()
        })
    }

    /// The rich text fields of a note as HTML, to be shown with
    /// [`crate::RICH_TEXT_CSS`] inside of an element of the class `rt`.
    ///
    /// `resolve` can give the address to use for a link or an attached file.
    /// Without one, links to notes get an address that opens them in the Notes
    /// client, and files are only named. The font table `$Fonts` is not
    /// returned as a field.
    ///
    /// With `settings`, the formulas of a document are calculated: those that
    /// hide paragraphs and those for texts, titles and addresses. The ones in
    /// design elements are for the documents shown with them and are left alone.
    pub fn rich_text_html(
        &self,
        note: &ResolvedNote,
        settings: Option<&crate::Settings>,
        resolve: &dyn Fn(Reference<'_>) -> Option<String>,
    ) -> Vec<RichTextHtml> {
        let settings = settings.filter(|_| note.header.note_class.is_document());
        let document = settings.map(|s| (self.formula_document(note), s));
        let formulas = document
            .as_ref()
            .map(|(document, settings)| html::Formulas { document, settings });
        self.with_rich_text(note, |parts| {
            let is_fonts = |f: &&RichTextParts<'_>| f.name.eq_ignore_ascii_case("$Fonts");
            let fonts = parts.fields.iter().find(is_fonts);
            let fonts = fonts.and_then(|f| f.values.first());
            let fonts = fonts.map(|value| html::font_names(value));
            let fonts = fonts.unwrap_or_default();
            let render = |field: &RichTextParts<'_>| {
                let context = html::Context {
                    targets: parts.targets(field.name),
                    fonts: &fonts,
                    resolve,
                    formulas,
                };
                let mut out = html::render(field.name, &field.values, &context);
                out.unread_bytes += field.damaged;
                out
            };
            let fields = parts.fields.iter().filter(|f| !is_fonts(f));
            fields.map(render).collect()
        })
    }

    /// Call `read` with the items that make up the rich text of a note.
    fn with_rich_text<T>(
        &self,
        note: &ResolvedNote,
        read: impl FnOnce(&NoteRichText<'_>) -> Vec<T>,
    ) -> Vec<T> {
        let Ok(Some(bdb)) = self.bucket_descriptor_block() else {
            return Vec::new();
        };
        let items = self.note_items_walk(note).items;
        let mut out = NoteRichText::default();
        let mut numbers: Vec<u16> = Vec::new();
        for item in &items {
            if item.type_flags & (ITEM_SEALED | ITEM_PLACEHOLDER) != 0 {
                continue;
            }
            let name = bdb.name(item.name_id).unwrap_or_default();
            match item.effective_kind(bdb.field_kind(item.name_id)) {
                FieldKind::RichText => {}
                FieldKind::NoteLinkList => {
                    let list = match name {
                        n if n.eq_ignore_ascii_case("$Links") => &mut out.links,
                        n if n.eq_ignore_ascii_case("$FormLinks") => &mut out.form_links,
                        _ => continue,
                    };
                    if list.is_empty() {
                        *list = parse_link_list(item.data());
                    }
                    continue;
                }
                _ => continue,
            }
            let place = numbers.iter().position(|&n| n == item.name_id);
            let place = place.unwrap_or_else(|| {
                numbers.push(item.name_id);
                out.fields.push(RichTextParts {
                    name,
                    values: Vec::new(),
                    damaged: 0,
                });
                numbers.len() - 1
            });
            let field = &mut out.fields[place];
            field.values.push(item.data());
            if item.is_damaged() {
                field.damaged += item.value.len();
            }
        }
        read(&out)
    }

    /// When a note was created, also if that was in another database: the time in
    /// the field `$Created` or else in the universal ID.
    ///
    /// An ID can also be chosen freely. If it contains no time, this is when the
    /// note came into this file.
    pub fn created(&self, note: &ResolvedNote) -> Option<Timedate> {
        let items = self.note_items_walk(note).items;
        let item = self.item_of_kind(&items, "$Created", FieldKind::Time);
        let item = item.and_then(|item| item.as_timestamp());
        note.header.created(item)
    }

    /// The first item with this name, if it has this type.
    fn item_of_kind<'a, 'b>(
        &self,
        items: &'a [NoteItem<'b>],
        name: &str,
        kind: FieldKind,
    ) -> Option<&'a NoteItem<'b>> {
        let bdb = self.bucket_descriptor_block().ok()??;
        let mut items = items.iter();
        let item = items.find(|item| {
            bdb.name(item.name_id)
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })?;
        (item.effective_kind(bdb.field_kind(item.name_id)) == kind).then_some(item)
    }

    /// The universal ID of the document that a note is a response to.
    pub fn parent_unid(&self, note: &ResolvedNote) -> Option<String> {
        let id = self.parent_id(note)?;
        let half = |at| Timedate::from_bytes(&id[at..at + 8]).ok();
        Some(half(0)?.notes_hex_id() + &half(8)?.notes_hex_id())
    }

    /// The same as it is in the file.
    pub(crate) fn parent_id(&self, note: &ResolvedNote) -> Option<[u8; 16]> {
        let items = self.note_items_walk(note).items;
        let item = self.item_of_kind(&items, "$REF", FieldKind::NoteRefList)?;
        // The number of IDs, which is 1, and the ID.
        item.data().get(2..18)?.try_into().ok()
    }

    /// The files attached to a note, from its `$FILE` items. A `$FILE` item
    /// whose value is not an object descriptor describes no file.
    pub fn file_objects(&self, note: &ResolvedNote) -> Vec<FileObject> {
        let Ok(Some(bdb)) = self.bucket_descriptor_block() else {
            return Vec::new();
        };
        self.note_items_walk(note)
            .items
            .iter()
            .filter(|item| {
                bdb.name(item.name_id)
                    .is_some_and(|name| name.eq_ignore_ascii_case("$FILE"))
            })
            .filter_map(|item| FileObject::parse(item.value, item.type_flags & ITEM_SEALED != 0))
            .collect()
    }

    /// The stored record of an object, header included, in the format used since
    /// ODS 43. `None` if there is no such object or its record is incomplete.
    pub fn object_record(&self, identifier: u32) -> Option<&[u8]> {
        let offset = *self.file_positions().get(&identifier)?;
        let record = self.bytes.get(usize::try_from(offset).ok()?..)?;
        let header = record.get(..crate::attachment::OBJECT_HEADER_LEN)?;
        let size = u32::from_le_bytes([header[2], header[3], header[4], header[5]]) as usize;
        let known = header[..2] == [0x1B, 0x00] && size >= header.len();
        record.get(..size).filter(|_| known)
    }

    /// What an object holds, without the header of its record, which has two
    /// formats.
    pub(crate) fn object_content(&self, identifier: u32) -> Option<&[u8]> {
        let offset = *self.file_positions().get(&identifier)?;
        let record = self.bytes.get(usize::try_from(offset).ok()?..)?;
        crate::attachment::object_content(record).ok()
    }

    /// The bytes of an attached file, decompressed. Returned only when the
    /// size and all check values stored with the file agree.
    pub fn read_file_object(
        &self,
        file: &FileObject,
    ) -> std::result::Result<Vec<u8>, AttachmentError> {
        let identifier = file.object_identifier;
        let record = self
            .file_positions()
            .get(&identifier)
            .and_then(|&offset| self.bytes.get(usize::try_from(offset).ok()?..))
            .ok_or(AttachmentError::ObjectNotFound { identifier })?;
        decode_payload(file, object_payload(record)?)
    }

    /// The MIME parts of a note, from every item that holds native MIME.
    pub fn mime_content(&self, note: &ResolvedNote) -> MimeContent {
        let Ok(Some(bdb)) = self.bucket_descriptor_block() else {
            return MimeContent::default();
        };
        let files = self.file_objects(note);
        let mut parts = Collector::new(&files);
        let items = self.note_items_walk(note).items;
        let is_message = items.iter().any(|item| {
            bdb.name(item.name_id)
                .is_some_and(|name| name.eq_ignore_ascii_case("MIME_Version"))
        });
        for item in items {
            let name = bdb.name(item.name_id).unwrap_or_default();
            // Encrypting a note replaces its MIME items by `$SealData` items.
            if is_message && name.eq_ignore_ascii_case("$SealData") {
                parts.unreadable(name, MimeError::Sealed);
                continue;
            }
            if item.effective_kind(bdb.field_kind(item.name_id)) != FieldKind::MimePart {
                continue;
            }
            if item.type_flags & ITEM_SEALED != 0 {
                parts.unreadable(name, MimeError::Sealed);
            } else {
                parts.add(name, item.data());
            }
        }
        parts.content
    }

    /// The content of a MIME body with its transfer encoding undone.
    pub fn read_mime_entity(&self, entity: &MimeEntity) -> std::result::Result<Vec<u8>, MimeError> {
        if entity.kind != MimeKind::Body {
            return Err(MimeError::NoBody);
        }
        let stored;
        let data = match &entity.source {
            MimeSource::Inline(data) => data,
            MimeSource::File(file) => {
                stored = self
                    .read_file_object(file)
                    .map_err(|error| MimeError::File { error })?;
                &stored
            }
            MimeSource::MissingFile(name) => {
                return Err(MimeError::MissingFile { name: name.clone() })
            }
        };
        decode_transfer(entity.transfer_encoding.as_deref(), data)
    }

    fn file_positions(&self) -> &BTreeMap<u32, u64> {
        self.file_positions.get_or_init(|| {
            let mut positions = BTreeMap::new();
            if self.header.uses_byte_positions() {
                for (_, bucket) in self.legacy_rrv_buckets() {
                    positions.extend(bucket.entries());
                }
                return positions;
            }
            for (offset, bucket) in self.rrv_buckets().unwrap_or_default() {
                let Ok((_, entries)) = RrvIter::new(&bucket, offset) else {
                    continue;
                };
                positions.extend(
                    entries
                        .filter_map(|e| Some((e.rrv_identifier, e.location.file_byte_offset()?))),
                );
            }
            positions
        })
    }

    /// Non-fatal layered inspection for CLI/report use. It still never invents
    /// content: failures are diagnostics and the enumeration may be partial.
    pub fn inspect(&self) -> Inspection {
        let mut diagnostics = Vec::new();
        let info2 = match self.info2() {
            Ok(i) => Some(i),
            Err(e) => {
                diagnostics.push(format!("Information2: {e}"));
                None
            }
        };
        if let Some(i) = info2 {
            if i.trailer != 0 {
                diagnostics.push(
                    format!(
                        "Info2 trailer is 0x{:08X} (undocumented; non-zero correlates with an opaque/encrypted container in this corpus)",
                        i.trailer
                    ),
                );
            }
        }
        let superblocks = match self.superblocks() {
            Ok(v) => v,
            Err(e) => {
                diagnostics.push(format!("superblocks: {e}"));
                Vec::new()
            }
        };
        let freshest = select_freshest(&superblocks);
        let mut superblock_body_bytes = None;
        let mut summary_bucket_descriptors = None;
        if let Some(sb) = freshest {
            match self.superblock_body(&sb) {
                Ok(body) => {
                    superblock_body_bytes = Some(body.len());
                    match self.summary_bucket_raw_fps(&sb, &body) {
                        Ok(fps) => summary_bucket_descriptors = Some(fps.len()),
                        Err(e) => diagnostics.push(format!("summary bucket map: {e}")),
                    }
                }
                Err(e) => diagnostics.push(format!("superblock body: {e}")),
            }
        }
        if let Err(e) = self.read_non_summary_bucket_map() {
            diagnostics.push(format!("non-summary bucket map: {e}"));
        }
        let bdb = match self.bucket_descriptor_block() {
            Ok(v) => v,
            Err(e) => {
                diagnostics.push(format!("BDB: {e}"));
                None
            }
        };
        let rrv_buckets: Vec<u64> = match self.modern_rrv_layout() {
            Ok(Some((_, offsets))) => offsets.into_iter().collect(),
            Ok(None) => Vec::new(),
            Err(e) => {
                diagnostics.push(format!("RRV layout: {e}"));
                Vec::new()
            }
        };
        let mut valid_rrv_buckets = 0usize;
        let mut invalid_rrv_buckets = 0usize;
        for &off in &rrv_buckets {
            if self.has_rrv_header(off) {
                valid_rrv_buckets += 1;
            } else {
                invalid_rrv_buckets += 1;
            }
        }
        if invalid_rrv_buckets > 0 {
            diagnostics.push(format!(
                "{invalid_rrv_buckets} RRV bucket pointer(s) do not start with 06 20 (valid: {valid_rrv_buckets})"
            ));
        }
        let (status, enumeration) = match self.walk_notes() {
            Ok(en) => {
                let summary = EnumerationSummary::from_enumeration(&en);
                let status = if self.is_opaque(&en) {
                    diagnostics.push("no note can be read: encrypted or damaged".into());
                    ContainerStatus::OpaqueOrEncrypted
                } else if en.total_entries() == 0 {
                    ContainerStatus::Empty
                } else {
                    ContainerStatus::Readable
                };
                (status, Some(summary))
            }
            Err(e) => {
                diagnostics.push(format!("note enumeration: {e}"));
                (ContainerStatus::UnsupportedOrCorrupt, None)
            }
        };
        Inspection {
            file_size: self.bytes.len(),
            file_header: self.header.file_header,
            header: self.header,
            info2,
            superblocks,
            freshest_superblock: freshest,
            superblock_body_bytes,
            summary_bucket_descriptors,
            non_summary_buckets: self.non_summary_buckets.len(),
            bdb,
            rrv_buckets,
            valid_rrv_buckets,
            invalid_rrv_buckets,
            enumeration,
            status,
            diagnostics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(size: u32, id: u32, ns: u32) -> ResolvedNote {
        let mut b = vec![0u8; 128];
        b[0..2].copy_from_slice(&crate::NOTE_SIGNATURE);
        b[2..6].copy_from_slice(&size.to_le_bytes());
        b[56..60].copy_from_slice(&id.to_le_bytes());
        b[60..64].copy_from_slice(&ns.to_le_bytes());
        ResolvedNote {
            rrv_identifier: 0,
            file_offset: 0,
            header: NoteHeader::parse_modern(&b).unwrap(),
            slot_len: Some(size),
            in_trash: false,
        }
    }

    #[test]
    fn non_summary_buckets_are_found_through_the_map() {
        let mut body = vec![0u8; NON_SUMMARY_PAGE_START + NON_SUMMARY_PAGE_LEN];
        for (k, page) in [0x2F0u32, 0x410].into_iter().enumerate() {
            let at = NON_SUMMARY_PAGE_START + NON_SUMMARY_PREFIX + k * NON_SUMMARY_DESCRIPTOR_LEN;
            body[at..at + 4].copy_from_slice(&page.to_le_bytes());
        }
        let map = |count, pages| parse_non_summary_bucket_map(&body, count, pages, 0);
        assert_eq!(map(2, 1).unwrap(), [0x2_F000, 0x4_1000]);
        assert!(map(2, 2).is_err());
        assert!(map(1355, 1).is_err());
        assert!(parse_non_summary_bucket_map(&body[..8300], 5, 1, 0).is_err());
    }

    #[test]
    fn non_summary_slots_are_read_within_bounds() {
        // The second bucket, at 0x100, holds "first" and "second".
        let mut file = vec![0u8; 0x100 + 512];
        let b = &mut file[0x100..];
        b[0..2].copy_from_slice(&[2, 0x42]);
        b[6..10].copy_from_slice(&512u32.to_le_bytes());
        b[44..48].copy_from_slice(&2u32.to_le_bytes());
        b[50..54].copy_from_slice(&4u32.to_le_bytes());
        b[100..111].copy_from_slice(b"firstsecond");
        for (slot, (at, len)) in [(100u16, 5u16), (105, 6)].into_iter().enumerate() {
            let e = 512 - 4 - 4 * (slot + 1);
            b[e..e + 2].copy_from_slice(&at.to_le_bytes());
            b[e + 2..e + 4].copy_from_slice(&len.to_le_bytes());
        }
        let buckets = [0, 0x100];
        let slot = |id| non_summary_slot(&file, &buckets, id);
        assert_eq!(slot(0x8100_0002), Some(&b"first"[..]));
        assert_eq!(slot(0x8200_0002), Some(&b"second"[..]));
        // No such slot, no bucket at this offset, no such bucket number.
        for id in [
            0x8000_0002,
            0x8300_0002,
            0x8100_0001,
            0x8100_0000,
            0xFFFF_FFFF,
        ] {
            assert_eq!(slot(id), None);
        }
        assert_eq!(non_summary_slot(&file, &[0x10_0000], 0x8100_0001), None);
    }

    #[test]
    fn item_table_must_account_for_the_whole_note() {
        // 100-byte header, three items with 50 value bytes, eight-byte trailer
        // and two bytes of padding.
        let n = note(100 + 24 + 50 + 10, 0, 0);
        let covers = |count, sum| Database::item_table_covers_note(&n, count, 100, sum, false);
        assert!(covers(3, Some(50)));
        // A valid-looking prefix of the table leaves values unexplained.
        assert!(!covers(1, Some(20)));
        assert!(!covers(2, Some(45)));
        // More than the note can hold, or an unknown layout.
        assert!(!covers(4, Some(80)));
        assert!(!covers(3, None));
    }

    #[test]
    fn in_record_non_summary_values_count_towards_the_note() {
        let n = note(100 + 16 + 30 + 40 + 2, 100 + 16 + 30, 40);
        assert!(Database::item_table_covers_note(&n, 2, 100, Some(30), true));
        // The same size stored in an external object does not.
        assert!(!Database::item_table_covers_note(
            &n,
            2,
            100,
            Some(30),
            false
        ));
        // Notes leaves room for the header of an object behind them.
        let n = note(100 + 16 + 30 + 40 + 68 + 8, 100 + 16 + 30, 40);
        assert!(Database::item_table_covers_note(&n, 2, 100, Some(30), true));
        assert!(!Database::item_table_covers_note(
            &n,
            2,
            100,
            Some(20),
            true
        ));
    }

    #[test]
    fn response_ids_count_towards_the_note() {
        let mut n = note(100 + 16 + 30 + 3 * 4 + 8, 0, 0);
        assert!(!Database::item_table_covers_note(
            &n,
            2,
            100,
            Some(30),
            false
        ));
        n.header.number_of_responses = 3;
        assert!(Database::item_table_covers_note(
            &n,
            2,
            100,
            Some(30),
            false
        ));
    }
}

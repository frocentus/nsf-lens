//! Replace item values by values of any length.
//!
//! The note record is rebuilt and stored again: in its own summary bucket if
//! that has room, otherwise in another one, which is created if necessary.
//! Everything that describes the bucket follows: slot table, free space, bucket
//! map and, for a moved note, its RRV entry. Long texts and rich text follow
//! the summary values in the record or have an object with its own pages. The
//! source image is never changed; the result is a new image.

use std::collections::BTreeMap;

use crate::delete::{release_file, shares_files};
use crate::index::{invalidate_names, IdIndex};
use crate::mime::{complete, encode_mime, MimeMessage, PartFile};
use crate::names::fold;
use crate::pages::HEADER_USED_BUCKETS;
use crate::record::Record;
use crate::richtext::{encode_rich_text, RichTextPart};
use nsf_core::{
    encode_lmbcs, try_decode_lmbcs, Database, Error, FieldKind, NameKind, NoteClass, ResolvedNote,
    Result, SuperblockCopy, SuperblockLayout, TimeEntry, Timedate, RRV_HEADER_LEN,
};

const SUPPORTED_ODS: u32 = 55;
/// First byte of the first record in a bucket.
const BUCKET_DATA: usize = 68;
/// Modification time of the newest document.
pub(crate) const HEADER_DOCUMENT_TIME: usize = 0x88;
const HEADER_DESIGN_TIME: usize = 0xAC;
const TICKS_PER_DAY: u32 = 8_640_000;
const MAX_SLOTS: usize = 0x7FF;
/// Notes refuses to store longer values, counted with their type word.
const MAX_VALUE: usize = 0x7FFF;
/// In the status of a note: a profile document, and a deleted note.
const PROFILE: usize = 0x0040;
const DELETED: usize = 0x0001;
/// The longest text outside of the record that was tested with Notes.
const MAX_LONG_TEXT: usize = 64_968;

/// The value of a field. An existing item keeps its type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FieldValue<'a> {
    /// `\n` separates lines, as in [`nsf_core::NoteItem::as_multiline_text`].
    Text(&'a str),
    TextList(&'a [&'a str]),
    Number(f64),
    /// The names of users and groups, with what they are for.
    Names(NameKind, &'a [&'a str]),
    /// Notes cannot store an empty one.
    NumberList(&'a [f64]),
    /// A date, a time of day, a moment ([`Timedate::from_iso8601`]) or
    /// [`Timedate::EMPTY`].
    Time(Timedate),
    /// Ranges go behind the single values, as in Notes.
    TimeList(&'a [TimeEntry]),
    /// A text that is stored outside the note record. It does not count towards
    /// the 64 KB of the record, but views and searches by formula cannot use it.
    LongText(&'a str),
    /// Rich text of any length: text, links, pictures and tables. `\n` starts a
    /// new paragraph.
    RichText(&'a [RichTextPart<'a>]),
    /// A message with text, HTML, pictures and files. Only documents can have one.
    Mime(&'a MimeMessage<'a>),
}

/// A value as it is stored, without type words.
pub(crate) struct Encoded {
    /// Who the names in the value are; 0 if they are not known to be any.
    pub(crate) flags: u16,
    pub(crate) kind: FieldKind,
    /// `None` for a value that may stay where it is.
    pub(crate) summary: Option<bool>,
    /// One value per item; only rich text and MIME have several.
    pub(crate) values: Vec<Vec<u8>>,
    /// Files with parts of a MIME message.
    pub(crate) files: Vec<PartFile>,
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

/// Note the time of a change in a place that has the newest one.
pub(crate) fn mark_time(b: &mut [u8], at: usize, change: Timedate) -> Result<()> {
    advance_time(b, at, tick(change))
}

pub(crate) fn encode_text(field: &str, text: &str) -> Result<Vec<u8>> {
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

fn encode_time(field: &str, time: Timedate) -> Result<[u8; 8]> {
    if time.iso8601().is_none() {
        return Err(refuse(field, "is not a date Notes and the reader agree on"));
    }
    let mut out = [0; 8];
    put_time(&mut out, 0, time);
    Ok(out)
}

fn encode_time_list(field: &str, entries: &[TimeEntry]) -> Result<Vec<u8>> {
    if entries.is_empty() {
        return Err(refuse(field, "a date list needs an entry"));
    }
    let (mut singles, mut ranges) = (Vec::new(), Vec::new());
    for entry in entries {
        let times = match *entry {
            TimeEntry::One(time) => vec![time],
            TimeEntry::Range(start, end) => vec![start, end],
        };
        if times.contains(&Timedate::EMPTY) {
            return Err(refuse(field, "a date list cannot have empty entries"));
        }
        if let [start, end] = times[..] {
            let form = |t: Timedate| (t.is_date_only(), t.is_time_only());
            if form(start) != form(end) {
                return Err(refuse(field, "both ends of a range need the same form"));
            }
            // A range of times may pass midnight.
            if !start.is_time_only() && end.sort_key() < start.sort_key() {
                return Err(refuse(field, "a range ends before it starts"));
            }
        }
        let out = if times.len() == 1 {
            &mut singles
        } else {
            &mut ranges
        };
        for time in times {
            out.extend_from_slice(&encode_time(field, time)?);
        }
    }
    let mut out = vec![0; 4];
    put_u16(&mut out, 0, singles.len() / 8, "date list")?;
    put_u16(&mut out, 2, ranges.len() / 16, "date list")?;
    out.append(&mut singles);
    out.append(&mut ranges);
    Ok(out)
}

pub(crate) fn encode_value(field: &str, value: FieldValue<'_>) -> Result<Encoded> {
    let (kind, data) = match value {
        FieldValue::Text(text) | FieldValue::LongText(text) => {
            (FieldKind::Text, encode_text(field, text)?)
        }
        FieldValue::Number(n) if n.is_finite() => (FieldKind::Number, n.to_le_bytes().to_vec()),
        FieldValue::Number(_) => return Err(refuse(field, "number must be finite")),
        FieldValue::NumberList(entries) => {
            if entries.is_empty() || !entries.iter().all(|n| n.is_finite()) {
                return Err(refuse(field, "a number list needs finite numbers"));
            }
            let mut out = vec![0; 4];
            put_u16(&mut out, 0, entries.len(), "number list")?;
            entries
                .iter()
                .for_each(|n| out.extend_from_slice(&n.to_le_bytes()));
            (FieldKind::NumberRange, out)
        }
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
        FieldValue::Time(time) => (FieldKind::Time, encode_time(field, time)?.to_vec()),
        FieldValue::TimeList(entries) => (FieldKind::TimeRange, encode_time_list(field, entries)?),
        FieldValue::Names(kind, names) => {
            let value = match names {
                [] => FieldValue::Text(""),
                [name] => FieldValue::Text(name),
                names => FieldValue::TextList(names),
            };
            return Ok(Encoded {
                flags: kind.flags(),
                ..encode_value(field, value)?
            });
        }
        FieldValue::RichText(parts) => {
            return Ok(Encoded {
                flags: 0,
                kind: FieldKind::RichText,
                summary: Some(false),
                values: encode_rich_text(field, parts)?,
                files: Vec::new(),
            })
        }
        FieldValue::Mime(message) => return encode_mime(field, message),
    };
    let is_long = matches!(value, FieldValue::LongText(_));
    if data.len() > MAX_LONG_TEXT || data.len() + 2 > MAX_VALUE && !is_long {
        return Err(refuse(
            field,
            match is_long {
                true => "text is longer than Notes allows (64 KB)",
                false => "value is longer than Notes allows (32 KB)",
            },
        ));
    }
    Ok(Encoded {
        flags: 0,
        kind,
        summary: matches!(value, FieldValue::LongText(_)).then_some(false),
        values: vec![data],
        files: Vec::new(),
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

/// The time of a change: the given one, unless the database already has that
/// or a later one. Then it is the next free time, even if that is in the
/// future. Notes does the same, as every change needs a time of its own.
///
/// This is the sequence time. As the modification time, notes and all places
/// with the newest one get the next time after it: replication skips a change
/// that is not later than the last one it has seen by that time.
pub(crate) fn next_time(db: &Database, time: Timedate) -> Result<Timedate> {
    let time = with_zone(db, time);
    let mut free = time;
    for at in [HEADER_DOCUMENT_TIME, HEADER_DESIGN_TIME] {
        let used = db.bytes().get(at..at + 8);
        let used = Timedate::from_bytes(used.ok_or_else(|| damaged(at, "file", "too short"))?)?;
        // There is no time yet if nothing of the kind was changed.
        if used.iso8601().is_some() && used.sort_key() >= free.sort_key() {
            free = tick(used);
        }
    }
    let superblock = db.freshest_superblock()?;
    let saved = superblock.map(|s| s.header.modification_time);
    let later = saved.filter(|t| t.iso8601().is_some() && t.sort_key() > free.sort_key());
    Ok(later.unwrap_or(free))
}

/// The next time that can be stored, 1/100 of a second later.
pub(crate) fn tick(time: Timedate) -> Timedate {
    let (inner_0, day) = match time.inner_0.saturating_add(1) {
        TICKS_PER_DAY => (0, 1),
        ticks => (ticks, 0),
    };
    Timedate {
        inner_0,
        inner_1: time.inner_1.wrapping_add(day),
    }
}

/// Replace the value of one item of one note.
///
/// With `modified` the note also gets a new sequence number and the given time,
/// as after saving it in Notes. As every change needs a time of its own, it is a
/// later one if the database already has this time. The time also goes
/// into its bucket, the bucket map and the file header, where views look for
/// changes, and the note into the log of changed notes and the universal ID
/// index. Without it only the value changes, and views keep showing the old one.
///
/// Rich text is replaced as a whole, with all pictures and references to
/// attachments, and a MIME message with all files that belong to it. A text outside the record stays there; [`FieldValue::LongText`]
/// moves one out of it.
///
/// Returns an error, and never a partial result, if the item does not exist
/// exactly once, has another type, is encrypted or signed, or if the note
/// becomes too large. Only ODS 55 is supported, the one version checked with
/// Notes.
pub fn set_field(
    db: &Database,
    rrv_identifier: u32,
    field: &str,
    value: FieldValue<'_>,
    modified: Option<Timedate>,
) -> Result<Vec<u8>> {
    check_version(db, "field edit")?;
    let value = encode_value(field, value)?;
    let modified = modified.map(|t| next_time(db, t)).transpose()?;
    let note = find_note(db, rrv_identifier, field)?;
    let mut record = Record::read(db, &note, field)?;
    record.check_not_in_trash(field)?;
    record.touch(modified);
    if value.kind != FieldKind::MimePart {
        record.set_value(field, value)?;
        return store(Image::new(db, modified)?, &note, record);
    }
    check_document(&note, field)?;
    let old = record.part_files(field)?;
    record.set_value(
        field,
        Encoded {
            values: Vec::new(),
            files: Vec::new(),
            ..value
        },
    )?;
    let objects = old.iter().map(|name| record.remove_file(name));
    let objects = objects.collect::<Result<Vec<_>>>()?;
    if shares_files(db, &db.enumerate_notes()?.notes, rrv_identifier, &objects)? {
        return Err(refuse(
            field,
            "has a file that belongs to another note as well",
        ));
    }
    let mut image = Image::new(db, modified)?;
    for object in objects {
        release_file(&mut image, object)?;
    }
    add_message(&mut image, &mut record, field, value)?;
    store(image, &note, record)
}

/// Only documents were seen with MIME messages.
fn check_document(note: &ResolvedNote, field: &str) -> Result<()> {
    match note.header.note_class {
        NoteClass(1) => Ok(()),
        _ => Err(refuse(field, "only a document can have a MIME message")),
    }
}

/// Add a field with a MIME message, and the files that belong to it.
fn add_message(
    image: &mut Image<'_>,
    record: &mut Record,
    field: &str,
    mut value: Encoded,
) -> Result<()> {
    let (name, same_type) = image.name_numbers(&[(field, value.kind)])?[0];
    let files = std::mem::take(&mut value.files);
    record.add_value(field, name, same_type, value)?;
    complete(image, record, files)
}

/// Add an item to a note that has none of this name.
///
/// If the database does not know the field name, it is added as well, under the
/// conditions of [`crate::create_document`]. `modified` works as in
/// [`set_field`].
///
/// Returns an error, and never a partial result, if the note already has the
/// field or cannot be read completely, or if it becomes too large.
pub fn add_field(
    db: &Database,
    rrv_identifier: u32,
    field: &str,
    value: FieldValue<'_>,
    modified: Option<Timedate>,
) -> Result<Vec<u8>> {
    check_version(db, "field edit")?;
    let value = encode_value(field, value)?;
    let modified = modified.map(|t| next_time(db, t)).transpose()?;
    let note = find_note(db, rrv_identifier, field)?;
    let mut record = Record::read(db, &note, field)?;
    record.check_not_in_trash(field)?;
    if record.has(|name| fold(name) == fold(field)) {
        return Err(refuse(field, "is already in this note"));
    }
    let mut image = Image::new(db, modified)?;
    record.touch(modified);
    if value.kind == FieldKind::MimePart {
        check_document(&note, field)?;
        add_message(&mut image, &mut record, field, value)?;
        return store(image, &note, record);
    }
    let (name, same_type) = image.name_numbers(&[(field, value.kind)])?[0];
    record.add_value(field, name, same_type, value)?;
    store(image, &note, record)
}

pub(crate) fn find_note(db: &Database, rrv_identifier: u32, field: &str) -> Result<ResolvedNote> {
    db.enumerate_notes()?
        .notes
        .into_iter()
        .find(|n| n.rrv_identifier == rrv_identifier)
        .ok_or_else(|| refuse(field, format!("no note {rrv_identifier:X}")))
}

/// Put the new record of a note into the image and complete it.
pub(crate) fn store(mut image: Image<'_>, note: &ResolvedNote, record: Record) -> Result<Vec<u8>> {
    store_in(&mut image, note, record)?;
    image.finish()
}

/// The same for an image that other changes follow.
pub(crate) fn store_in(image: &mut Image<'_>, note: &ResolvedNote, record: Record) -> Result<()> {
    let parent = record.reference();
    let record = &record.write(image)?;
    image.store_record(note.rrv_identifier, record)?;
    if let Some(time) = image.modified {
        if note.header.note_class == NoteClass(1) {
            mark_time(&mut image.bytes, HEADER_DOCUMENT_TIME, time)?;
        }
        image.log_change(record, false, parent.as_ref())?;
        let index = IdIndex::locate(image)?;
        if note.is_profile() {
            index.update_profile(image, &record[10..38], note.rrv_identifier)?;
            // The index of names has the time of the version.
            invalidate_names(image)?;
        } else {
            index.update(image, &record[10..38], note.rrv_identifier)?;
        }
    }
    Ok(())
}

/// A decoded copy of the database that is being changed.
pub(crate) struct Image<'a> {
    pub(crate) db: &'a Database,
    pub(crate) bytes: Vec<u8>,
    /// Offsets of the summary buckets, and of those created here.
    pub(crate) buckets: Vec<u64>,
    pub(crate) new_buckets: Vec<u64>,
    /// Current contents of the RRV buckets by offset.
    pub(crate) rrv: BTreeMap<u64, Vec<u8>>,
    /// Current contents of all allocation bitmaps.
    pub(crate) bitmap: Vec<u8>,
    pub(crate) superblock: SuperblockCopy,
    /// Uncompressed body of the newest superblock.
    pub(crate) body: Vec<u8>,
    pub(crate) layout: SuperblockLayout,
    pub(crate) body_changed: bool,
    pub(crate) modified: Option<Timedate>,
    /// Which copy of the descriptor block was written here.
    pub(crate) block_copy: Option<usize>,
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
        if db.header().was_left_open() {
            // New data could take the place of notes that the lists do not know.
            return Err(Error::Unsupported {
                what: "database",
                detail:
                    "it was not closed properly; open and close it in Notes, or repair it with \
                         nfixup, and take a new copy"
                        .into(),
            });
        }
        let superblock = db
            .freshest_superblock()?
            .ok_or_else(|| damaged(0, "superblock", "missing"))?;
        let body = db.superblock_body(&superblock)?;
        Ok(Self {
            db,
            bytes: db.bytes().to_vec(),
            buckets: db.summary_bucket_offsets()?,
            new_buckets: Vec::new(),
            rrv: db
                .rrv_buckets()?
                .into_iter()
                .map(|(offset, bucket)| (offset, bucket.into_owned()))
                .collect(),
            bitmap: db
                .allocation_map()?
                .map_or_else(Vec::new, |map| map.as_bytes().to_vec()),
            layout: SuperblockLayout::new(&superblock.header, body.len())?,
            superblock,
            body,
            body_changed: false,
            modified,
            block_copy: None,
        })
    }

    /// Give the next note that is changed a time of its own.
    pub(crate) fn tick(&mut self) -> Option<Timedate> {
        self.modified = self.modified.map(tick);
        self.modified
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

    /// Index of the bucket that holds a note, and of its slot there.
    fn find_record(&mut self, id: u32) -> Result<(usize, usize)> {
        let mut found = None;
        self.change_rrv_entry(id, |entry, low| {
            let bucket = (entry & 0x00FF_FFFF) as usize;
            let slot = (low & 0x7FF) as usize;
            found = (entry & 0x8000_0000 != 0 && bucket != 0 && slot != 0)
                .then(|| (bucket - 1, slot - 1));
            found.map(|_| (entry, low))
        })?;
        let missing = || damaged(0, "note", format!("{id:X} is in no slot of its bucket"));
        let (bucket, slot) = found
            .filter(|&(bucket, _)| bucket < self.buckets.len())
            .ok_or_else(missing)?;
        let l = self.bucket_layout(bucket)?;
        let slots = self.slots(&l)?;
        let &(at, _) = slots.get(slot).filter(|s| s.1 >= 10).ok_or_else(missing)?;
        if u32_of(&self.bytes, l.start + at + 6) != id {
            return Err(missing());
        }
        Ok((bucket, slot))
    }

    /// Replace the record of a note. Other notes may get another position.
    pub(crate) fn store_record(&mut self, id: u32, record: &[u8]) -> Result<()> {
        let (home, slot) = self.find_record(id)?;
        let l = self.bucket_layout(home)?;
        let slots = self.slots(&l)?;
        self.count_record(slots[slot].1, record.len());
        let mut records = self.records(&l, &slots);
        if self.room(&l, &slots) + slots[slot].1 >= record.len() {
            records[slot].1 = Some(record.to_vec());
            return self.pack(home, &l, &records);
        }

        // Move the note into another bucket.
        records[slot].1 = None;
        self.pack(home, &l, &records)?;
        let (bucket, slot) = self.insert_record(record, Some(home))?;
        self.set_rrv_entry(id, Some(home), bucket, slot)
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
        let target = match best {
            Some((bucket, _)) => bucket,
            None => self.add_bucket(record.len())?,
        };
        let l = self.bucket_layout(target)?;
        let slots = self.slots(&l)?;
        if slots.is_empty() && self.bytes[l.start + 10..l.start + 18] == [0; 8] {
            let used = u32_of(&self.bytes, HEADER_USED_BUCKETS).wrapping_add(1);
            put_u32(&mut self.bytes, HEADER_USED_BUCKETS, used);
        }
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
        self.change_rrv_entry(id, |entry, low| {
            let (entry, low) = match from {
                Some(from)
                    if entry & 0x8000_0000 != 0 && (entry & 0x00FF_FFFF) as usize == from + 1 =>
                {
                    (entry, low)
                }
                None if (entry, low) == (u32::MAX, u32::MAX) => (0x8000_0000, 0),
                _ => return None,
            };
            Some((
                entry & 0xFF00_0000 | (to as u32 + 1),
                low & !0x7FF | slot as u32,
            ))
        })
    }

    /// Replace both halves of an RRV entry. `change` returns `None` if they are
    /// not what it expects.
    pub(crate) fn change_rrv_entry(
        &mut self,
        id: u32,
        mut change: impl FnMut(u32, u32) -> Option<(u32, u32)>,
    ) -> Result<()> {
        let resident = u64::from(self.superblock.header.data_rrv_position) << 8;
        // The ranges of two buckets may overlap. Then the entry in use counts.
        let mut found = None;
        for (&offset, bucket) in &self.rrv {
            let first = nsf_core::RrvBucketHeader::parse(bucket, offset)?.initial_rrv_identifier;
            let index = id.checked_sub(first).map(|d| d as usize / 4);
            let at = index.map(|i| RRV_HEADER_LEN + 8 * i);
            if let Some(at) = at.filter(|at| at + 8 <= bucket.len()) {
                let used = u32_of(bucket, at) != u32::MAX;
                found = found.max(Some((used, first, offset, at)));
            }
        }
        if let Some((_, _, offset, at)) = found {
            let bucket = self.rrv.entry(offset).or_default();
            let start = offset as usize;
            let checksum = |b: &[u8]| {
                b[RRV_HEADER_LEN..]
                    .chunks_exact(4)
                    .fold(0, |c, w| c ^ u32_of(w, 0))
            };
            // Notes keeps no checksum in the superblock's copy of the bucket.
            let in_body = offset == resident && !self.layout.rrv_bucket.is_empty();
            if !in_body && checksum(bucket) != u32_of(bucket, 18) {
                return Err(damaged(start, "RRV bucket", "unknown checksum"));
            }
            let (entry, low) = change(u32_of(bucket, at), u32_of(bucket, at + 4))
                .ok_or_else(|| damaged(start + at, "RRV entry", "has unexpected contents"))?;
            put_u32(bucket, at, entry);
            put_u32(bucket, at + 4, low);
            if in_body {
                self.body[self.layout.rrv_bucket.clone()].copy_from_slice(bucket);
                self.body_changed = true;
            } else {
                let new = checksum(bucket);
                put_u32(bucket, 18, new);
                self.bytes[start..start + bucket.len()].copy_from_slice(bucket);
            }
            return Ok(());
        }
        Err(damaged(0, "RRV entry", format!("no entry for note {id:X}")))
    }

    /// Add the note to the log of changed notes, as Notes does.
    pub(crate) fn log_change(
        &mut self,
        record: &[u8],
        new: bool,
        parent: Option<&[u8; 16]>,
    ) -> Result<()> {
        let design = u16_of(record, 40) & 0x7FFF != 1;
        let is_profile = u16_of(record, 38) & (PROFILE | DELETED) == PROFILE;
        let kind = match (design, is_profile) {
            (true, _) => 0x10,
            (_, true) => 0x0408,
            _ => 0,
        } | if new { 0 } else { 0x02 };
        self.log(record, kind, parent)
    }

    pub(crate) fn log(
        &mut self,
        record: &[u8],
        kind: u16,
        parent: Option<&[u8; 16]>,
    ) -> Result<()> {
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
        // Highest index used so far; an empty log has none.
        let last = Some(u32_of(log, 8)).filter(|&last| last != u32::MAX);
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
        entry[12..14].copy_from_slice(&kind.to_le_bytes());
        if len == LONG_ENTRY {
            if let Some(parent) = parent {
                entry[46..62].copy_from_slice(parent);
            }
            entry[62..64].fill(0xFF);
            entry[66..94].copy_from_slice(&record[10..38]); // originator ID
        }
        put_u32(log, 4, index as u32 + 1);
        put_u32(log, 8, last.unwrap_or(0).max(index as u32));
        self.body_changed = true;
        Ok(())
    }

    /// Write the superblock back into its place.
    fn write_superblock(&mut self) -> Result<()> {
        if let Some(time) = self.modified {
            // The next change continues here.
            let next = tick(tick(time));
            let saved = &mut self.superblock.header.modification_time;
            if saved.iso8601().is_none() || saved.sort_key() < next.sort_key() {
                *saved = next;
            }
        }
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
        let old = self.db.nibble_bucket_offsets()?;
        for offset in old.into_iter().chain(self.new_buckets) {
            let key = self.bytes[offset as usize + 0x42] & 0x0F;
            nsf_core::scramble_bucket_nibbles(&mut self.bytes, offset, key)?;
        }
        Ok(self.bytes)
    }
}

/// The current time as Notes stores it, in UTC.
pub fn now() -> Result<Timedate> {
    time_of(std::time::SystemTime::now())
}

/// A system time as Notes stores it, in UTC.
pub fn time_of(time: std::time::SystemTime) -> Result<Timedate> {
    let since = time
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
    use crate::pages::PAGE;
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

    #[test]
    fn refuses_a_database_that_was_left_open() {
        let mut raw = embedded_seed_bytes().unwrap();
        let change = |raw: &[u8]| {
            let db = Database::open(raw).unwrap();
            let value = FieldValue::Text("x");
            crate::add_field(&db, NOTE, "New", value, None).map(|_| ())
        };
        assert!(change(&raw).is_ok());
        // The flags behind the signature and the length.
        raw[6 + 38] |= 1;
        let error = change(&raw).unwrap_err().to_string();
        assert!(error.contains("not closed properly"), "{error}");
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
    fn a_note_can_get_more_fields() {
        let mut db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let old = items(&db);
        let list = ["a", "ß"];
        // A new name, a known one, and a known one with another type.
        for (field, value, data) in [
            (
                "Zusätzlich",
                FieldValue::Number(2.5),
                2.5f64.to_le_bytes().to_vec(),
            ),
            ("Form", FieldValue::Text("x"), b"x".to_vec()),
            (
                "Straße",
                FieldValue::TextList(&list),
                vec![2, 0, 1, 0, 1, 0, b'a', 0xE1],
            ),
        ] {
            let before = items(&db);
            if before.iter().any(|i| i.0 == field) {
                assert!(add_field(&db, NOTE, field, value, Some(TIME)).is_err());
                continue;
            }
            let raw = add_field(&db, NOTE, field, value, Some(TIME)).unwrap();
            let sequence = note(&db).header.sequence_number;
            db = Database::open(&raw).unwrap();
            let after = items(&db);
            assert_eq!(after[..before.len()], before);
            assert_eq!(after.len(), before.len() + 1);
            let last = after.last().unwrap();
            assert_eq!((&last.0[..], &last.2), (field, &data));
            assert_eq!(note(&db).header.sequence_number, sequence + 1);
            let spelled = field.to_uppercase().replace("SS", "ß");
            assert!(add_field(&db, NOTE, &spelled, value, Some(TIME)).is_err());
        }
        assert!(items(&db).len() >= old.len() + 2);
        // Fields added this way can be changed like the others.
        let raw = set_field(&db, NOTE, "Zusätzlich", FieldValue::Number(7.0), None).unwrap();
        let changed = items(&Database::open(&raw).unwrap());
        assert_eq!(changed[old.len()].2, 7f64.to_le_bytes());
    }

    #[test]
    fn every_change_gets_a_time_of_its_own() {
        let set = |raw: &[u8], time| {
            let db = Database::open(raw).unwrap();
            let new = set_field(&db, NOTE, "TextA", FieldValue::Text("x"), Some(time)).unwrap();
            let db = Database::open(&new).unwrap();
            let header = note(&db).header;
            let used = Timedate::from_bytes(&new[HEADER_DOCUMENT_TIME..][..8]).unwrap();
            assert_eq!(header.modification_time, used);
            assert_eq!(tick(header.sequence_time), used);
            let saved = db.freshest_superblock().unwrap().unwrap();
            assert_eq!(saved.header.modification_time, tick(used));
            let sequence = header.sequence_time.sort_key();
            (new, sequence)
        };
        let (day, ticks) = (TIME.inner_1, TICKS_PER_DAY - 3);
        let time = |ticks| Timedate {
            inner_0: ticks,
            inner_1: day,
        };
        let key = |ticks, day| {
            let time = Timedate {
                inner_0: ticks,
                inner_1: day,
            };
            time.sort_key()
        };
        let (first, used) = set(&embedded_seed_bytes().unwrap(), time(ticks));
        assert_eq!(used, key(ticks, day));
        // The same time again, and one before it when the day is over.
        let (second, used) = set(&first, time(ticks));
        assert_eq!(used, key(ticks + 2, day));
        let (mut third, used) = set(&second, time(5));
        assert_eq!(used, key(1, day + 1));
        // The design has the same clock.
        let design = Timedate {
            inner_0: 7,
            inner_1: day + 2,
        };
        put_time(&mut third, HEADER_DESIGN_TIME, design);
        let (fourth, used) = set(&third, time(5));
        assert_eq!(used, key(8, day + 2));
        let later = Timedate {
            inner_0: 3,
            inner_1: day + 3,
        };
        assert_eq!(set(&fourth, later).1, later.sort_key());
    }

    #[test]
    fn dates_are_stored_as_notes_stores_them() {
        let time = |text: &str| Timedate::from_iso8601(text).unwrap();
        let entry = |text: &str| TimeEntry::from_iso8601(text).unwrap();
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let moment = [0x14, 0xAC, 0x44, 0, 0x5B, 0x8B, 0x25, 0x41];
        let day = |last| [0xFF, 0xFF, 0xFF, 0xFF, last, 0x8B, 0x25, 0];
        // Mixed as in the C API: single values first, then the ranges.
        let mixed = ["2024-07-15/2024-07-16", "2024-07-15T13:30:05+01:00"].map(entry);
        let mut list = vec![1, 0, 1, 0];
        list.extend([moment, day(0x5B), day(0x5C)].concat());
        for (value, kind, data) in [
            (
                FieldValue::Time(time("2024-07-15T13:30:05+01:00")),
                FieldKind::Time,
                moment.to_vec(),
            ),
            (
                FieldValue::Time(Timedate::EMPTY),
                FieldKind::Time,
                vec![0xFF; 8],
            ),
            (FieldValue::TimeList(&mixed), FieldKind::TimeRange, list),
        ] {
            // Once under a new name and once under one of another type.
            for name in ["Datum", "TextA"] {
                let fields = [("Form", FieldValue::Text("x")), (name, value)];
                let new = crate::create_document(&db, &fields, TIME).unwrap();
                let db = Database::open(&new.image).unwrap();
                let notes = db.enumerate_notes().unwrap().notes;
                let note = notes.iter().find(|n| n.rrv_identifier == new.note_id);
                let walk = db.note_items_walk(note.unwrap());
                let item = &walk.items[1];
                let bdb = db.bucket_descriptor_block().unwrap().unwrap();
                assert_eq!(item.effective_kind(bdb.field_kind(item.name_id)), kind);
                assert_eq!(item.data(), data);
                let raw = set_field(&db, new.note_id, name, value, None);
                assert!(raw.is_ok());
                assert!(set_field(&db, new.note_id, name, FieldValue::Text("x"), None).is_err());
            }
        }
        for bad in [
            &[][..],
            &["2024-07-16/2024-07-15"],
            &["2024-07-16/14:30"],
            &["2024-07-16", "2024-07-15T13:30:05Z/2024-07-15T13:30:04Z"],
        ] {
            let list: Vec<_> = bad.iter().map(|t| entry(t)).collect();
            let list = FieldValue::TimeList(&list);
            assert!(
                add_field(&db, NOTE, "Datum", list, None).is_err(),
                "{bad:?}"
            );
        }
        let empty = [TimeEntry::One(Timedate::EMPTY)];
        assert!(add_field(&db, NOTE, "Datum", FieldValue::TimeList(&empty), None).is_err());
        let julian = Timedate {
            inner_0: u32::MAX,
            inner_1: 2_342_043,
        };
        assert!(add_field(&db, NOTE, "Datum", FieldValue::Time(julian), None).is_err());
        let night = [entry("22:00/06:00")];
        assert!(add_field(&db, NOTE, "Datum", FieldValue::TimeList(&night), None).is_ok());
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
            assert_eq!(
                map[bucket].modification_time.sort_key(),
                tick(TIME).sort_key()
            );
            let (old, new) = (note(&before).header, n.header);
            assert_eq!(new.sequence_number, old.sequence_number + 1);
            assert_eq!(new.modification_time.sort_key(), tick(TIME).sort_key());
            // The changed item and the index follow the sequence number.
            let record = after.note_record(&n).unwrap();
            let sequences = record[100..].chunks(8).take(items(&after).len());
            let raised = sequences.filter(|d| u32::from(d[7]) == new.sequence_number);
            assert_eq!(raised.count(), 1);
            let index = IdIndex::locate(&image).unwrap();
            let mut same = Image::new(&after, None).unwrap();
            index.update(&mut same, &record[10..38], NOTE).unwrap();
            assert_eq!(same.bytes, image.bytes);
            let header = after.header().bucket_modification;
            assert_eq!(header.sort_key(), tick(TIME).sort_key());
            let document_time = Timedate::from_bytes(&raw[HEADER_DOCUMENT_TIME..][..8]).unwrap();
            assert_eq!(document_time.sort_key(), tick(TIME).sort_key());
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

    /// Where the long values are: 0 nowhere, 1 in the record, 2 in an object
    /// whose header fits the note.
    fn place(db: &Database) -> u32 {
        let n = note(db);
        let size = n.header.non_summary_data_size;
        let record = db.note_record(&n).unwrap();
        let object = db.non_summary_object(&n);
        assert_eq!(record[39] & 0x20 != 0, size != 0 && object.is_none());
        let Some(object) = object else {
            return u32::from(size != 0);
        };
        assert_eq!(object[6..38], record[6..38]);
        assert_eq!(object[38..46], record[42..50]);
        assert_eq!(object[62..64], record[84..86]);
        let walk = db.note_items_walk(&n);
        let long = walk.items.iter().filter(|i| i.type_flags & 4 == 0);
        let sum = long.fold(0, |sum, i| sum ^ crate::pages::xor_words(i.value));
        assert_eq!(u32_of(object, 58), sum);
        2
    }

    #[test]
    fn long_values_move_between_record_and_object() {
        let mut db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let others = items(&db);
        let used = |db: &Database| {
            let map = db.allocation_map().unwrap().unwrap();
            let free: u32 = map.as_bytes().iter().map(|b| b.count_ones()).sum();
            8 * map.as_bytes().len() - free as usize
        };
        let before = used(&db);
        let long = "Größe ".repeat(500);
        let (medium, rich) = ("m".repeat(300), "ab\nc ".repeat(20_000));
        let run = |text| [crate::RichTextPart::from(text)];
        let (empty_runs, runs) = (run(""), run(rich.as_str()));
        // Object pages in use after each step.
        for (field, value, expected, pages) in [
            ("Body", FieldValue::RichText(&empty_runs), 0, 0),
            ("Lang", FieldValue::LongText("kurz"), 1, 0),
            ("Lang", FieldValue::Text(&medium), 1, 0),
            ("Lang", FieldValue::Text(&long), 2, 12),
            ("TextA", FieldValue::Text("nur im Record"), 2, 12),
            ("Lang", FieldValue::Text("k"), 2, 1),
            ("Body", FieldValue::RichText(&runs), 2, 1_100),
            ("Body", FieldValue::RichText(&empty_runs), 2, 1),
            ("TextB", FieldValue::LongText("ß"), 2, 1),
        ] {
            let exists = items(&db).iter().any(|i| i.0 == field);
            let change = if exists { set_field } else { add_field };
            let raw = change(&db, NOTE, field, value, Some(TIME)).unwrap();
            let old = db;
            db = Database::open(&raw).unwrap();
            assert_eq!(place(&db), expected, "{field}");
            let size = note(&db).header.non_summary_data_size as usize;
            let object = if expected == 2 {
                size.div_ceil(PAGE)
            } else {
                0
            };
            assert!(object.abs_diff(pages) <= pages / 20, "{object} pages");
            // Pages with data: objects, and note records rounded.
            let counted = |db: &Database| {
                let size = f64::from(note(db).header.size) / PAGE as f64;
                (u32_of(db.bytes(), 0x336), used(db), size)
            };
            let (old, new) = (counted(&old), counted(&db));
            if old.0 != 0 {
                let pages = new.1 as i64 - old.1 as i64 + (new.2 - old.2).round() as i64;
                assert_eq!(i64::from(new.0) - i64::from(old.0), pages);
            }
            // Pages of a replaced object are free again.
            assert_eq!(used(&db) - object, before);
        }
        let after = items(&db);
        for old in others
            .iter()
            .filter(|i| !["TextA", "TextB"].contains(&&i.0[..]))
        {
            assert!(after.contains(old));
        }
        let find = |name: &str| after.iter().find(|i| i.0 == name).unwrap();
        assert_eq!((find("Lang").1 & 4, &find("Lang").2[..]), (0, &b"k"[..]));
        assert_eq!(
            (find("TextB").1 & 4, &find("TextB").2[..]),
            (0, &[0xE1][..])
        );
        assert!(find("Body").2.is_empty());
    }

    #[test]
    fn overlapping_id_tables_lead_to_the_entry_in_use() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, None).unwrap();
        let place = image.find_record(NOTE).unwrap();
        for first in [NOTE - 400, NOTE] {
            let mut empty = vec![0xFF; 4096];
            empty[..RRV_HEADER_LEN].fill(0);
            empty[..2].copy_from_slice(&[nsf_core::RRV_SIGNATURE, RRV_HEADER_LEN as u8]);
            put_u32(&mut empty, 6, first);
            image.rrv.insert(u64::from(first), empty);
        }
        assert_eq!(image.find_record(NOTE).unwrap(), place);
    }

    #[test]
    fn impossible_edits_are_refused() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let long = "x".repeat(MAX_VALUE - 1);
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

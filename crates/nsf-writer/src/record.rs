//! A note record in parts, and the object with its long values.
//!
//! A record consists of a header, a descriptor of 8 bytes per item, the values
//! of the summary items and the IDs of the responses. All other values follow
//! in the record if they are short. Otherwise they have an object with pages of
//! its own: a header, which repeats the identity of the note, and the values.
//! Both kinds of values are in the order of the descriptors.

use std::collections::BTreeMap;

use nsf_core::{
    decode_lmbcs, read_mime_part, walk_cd, Bdb, CdRecord, Database, Error, FieldKind, ItemWalkStop,
    MimeKind, MimeSource, NameKind, NoteClass, NoteItem, ResolvedNote, Result, Timedate,
    ITEM_COMPRESSED, ITEM_NO_TYPE_WORD, ITEM_PLACEHOLDER, ITEM_SEAL, ITEM_SEALED, ITEM_SUMMARY,
};

use crate::edit::{put_time, put_u16, put_u32, refuse, tick, u16_of, u32_of, Encoded, Image};
use crate::names::{fold, type_word};
use crate::pages::{xor_words, PAGE};
use crate::richtext::{ITEM, MAX_ITEMS, PARAGRAPH};

/// Records of rich text, as [`walk_cd`] reports them.
const TEXT: u16 = 0xFF85;
const LINK: u16 = 0xFFA9;
const LINK_END: u16 = 0x00AA;
const LINK_TO_FILE: usize = 4;

const NOTE_HEADER: usize = 100;
const ID: usize = 6;
/// Universal ID, sequence number and its time, 28 bytes.
pub(crate) const ORIGINATOR: usize = 10;
pub(crate) const ORIGINATOR_LEN: usize = 28;
const SEQUENCE: usize = 26;
const SEQUENCE_TIME: usize = 30;
const NOTE_FLAGS: usize = 38;
const CLASS: usize = 40;
/// The record holds the non-summary values itself.
const FLAG_INSIDE: u16 = 0x2000;
/// The responses are listed in an object of their own. Notes moves them there
/// when the record no longer fits into a bucket, with about 15,800 responses.
const FLAG_RESPONSES_OUTSIDE: u16 = 0x0080;
/// Notes sets it in elements that it replaces.
const FLAG_CHANGED: u16 = 0x0002;
/// The sequence numbers of the items tell when each was last changed.
const FLAG_ITEM_SEQUENCES: u16 = 0x0020;
/// The last change added and removed no item.
const FLAG_SAME_ITEMS: u16 = 0x0400;
/// A profile document with a name that has been saved.
const PROFILE_FLAGS: u16 = 0x1240;
/// The note has attached files.
const FLAG_FILES: usize = 0x0004;
const MODIFIED: usize = 42;
const ACCESSED: usize = 64;
/// ID of the document that this one responds to, or 0.
const PARENT: usize = 80;
pub(crate) const REFERENCE_FIELD: &str = "$REF";
/// 2 in every new document, one more every time it is saved or deleted.
const VERSION: usize = 84;
const ITEMS: usize = 50;
const RESPONSES: usize = 54;
const NON_SUMMARY_ID: usize = 56;
const NON_SUMMARY_SIZE: usize = 60;
/// Item flag of the C API: the value is covered by the note's signature.
const ITEM_SIGN: u16 = 0x0001;
/// Longest value of a summary item, and of all of them. Notes divides rich text in
/// shared fields into items of less than 32 KB and refuses more than 63 KB.
const MAX_SUMMARY: usize = 32_000;
const MAX_ALL_SUMMARY: usize = 63_000;
/// Unused bytes at the end of a record written by Notes.
const SPARE: usize = 8;
/// Longest non-summary values that are put into the record. Notes was seen to
/// do so with 408 bytes, but not with 448, except in very long records.
const MAX_INSIDE: usize = 400;

/// Header of an object. Room for it is also left in a record that holds the
/// values itself.
const OBJECT_HEADER: usize = 68;
/// What is left of the record of a deleted note without responses.
const STUB: usize = 64;
/// Note flags of a deleted note, and of one whose responses are still listed.
const FLAGS_DELETED: usize = 0x0003;
const FLAG_DELETED: usize = 0x0001;
/// The note is complete, but in the trash.
const FLAG_IN_TRASH: usize = 0x8000;
const FLAG_HAS_RESPONSES: usize = 0x0040;
/// Kinds of objects that belong to a note: attached files, the documents that an
/// agent has done, and what is known of its last run.
pub(crate) const FILE_OBJECT: usize = 0;
pub(crate) const ALL_OBJECTS: [usize; 3] = [FILE_OBJECT, 3, 8];
/// The pages with the index of a view.
pub(crate) const CONTAINER_OBJECT: usize = 4;
/// These and the objects of views and folders.
pub(crate) const DESIGN_OBJECTS: [usize; 8] = [FILE_OBJECT, 1, 3, CONTAINER_OBJECT, 8, 9, 10, 12];
const OBJECT_MODIFIED: usize = 38;
/// XOR of the 32-bit words of all values. Every value begins with a new word.
const OBJECT_CHECKSUM: usize = 58;
/// Copy of a number in the record. Notes rejects the note if they differ.
const OBJECT_VERSION: usize = 62;
/// Set in the place of an object that shares a bucket with others.
const IN_BUCKET: u32 = 0x8000_0000;

/// Where the non-summary values of a note were when it was read.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// In the record, or there are none.
    Record,
    /// In an object of this size with its own pages.
    Object {
        start: usize,
        size: usize,
    },
    SharedBucket,
}

#[derive(Clone)]
pub(crate) struct Item {
    name: u16,
    flags: u16,
    /// Number among the items with this name.
    duplicate: u8,
    /// Sequence number of the note when the item was last changed.
    sequence: u8,
    /// Does the value begin with its type?
    typed: bool,
    kind: FieldKind,
    /// Is the value one of the summary values?
    summary: bool,
    value: Vec<u8>,
}

impl Item {
    /// The value without its type.
    pub(crate) fn data(&self) -> Vec<u8> {
        NoteItem::new(self.name, self.flags, &self.value)
            .data()
            .to_vec()
    }
}

fn too_large(field: &str) -> Error {
    refuse(field, "is too large: Notes only stores 63 KB of it")
}

/// Rich text for summary items. It is only divided between two records.
fn in_short_items(field: &str, data: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    for data in data {
        if data.len() <= MAX_SUMMARY {
            out.push(data);
            continue;
        }
        let walk = walk_cd(&data);
        if walk.unread > 0 {
            return Err(refuse(field, "has contents that are not readable"));
        }
        let start = |r: &CdRecord<'_>| r.bytes.as_ptr() as usize - data.as_ptr() as usize;
        let mut cuts: Vec<usize> = walk.records.iter().map(start).collect();
        cuts.push(data.len());
        let mut begin = 0;
        for pair in cuts.windows(2) {
            if pair[1] - begin > MAX_SUMMARY && pair[0] > begin {
                out.push(data[begin..pair[0]].to_vec());
                begin = pair[0];
            }
        }
        out.push(data[begin..].to_vec());
    }
    Ok(out)
}

/// A completely understood note.
pub(crate) struct Record {
    names: Option<Bdb>,
    header: Vec<u8>,
    items: Vec<Item>,
    responses: Vec<u8>,
    /// Unused bytes at the end.
    spare: usize,
    place: Place,
    /// Has the record non-summary values?
    inside: bool,
    non_summary_changed: bool,
    /// Sequence number of this change, if it is counted as one.
    sequence: Option<u8>,
}

impl Record {
    /// A new document without items.
    pub(crate) fn new(id: u32, unid: &[u8; 16], created: Timedate) -> Result<Self> {
        let mut header = vec![0; NOTE_HEADER];
        header[0] = 0x04;
        put_u32(&mut header, ID, id);
        header[ORIGINATOR..ORIGINATOR + 16].copy_from_slice(unid);
        put_u32(&mut header, SEQUENCE, 1);
        put_u16(&mut header, CLASS, 1, "note class")?;
        // Sequence, access and creation time.
        for at in [SEQUENCE_TIME, ACCESSED, 72] {
            put_time(&mut header, at, created);
        }
        put_time(&mut header, MODIFIED, tick(created));
        header[VERSION] = 2;
        Ok(Self {
            names: None,
            header,
            items: Vec::new(),
            responses: Vec::new(),
            spare: SPARE,
            place: Place::Record,
            inside: false,
            non_summary_changed: false,
            sequence: Some(1),
        })
    }

    /// A copy of a note from another database, still without items.
    pub(crate) fn copy(
        id: u32,
        originator: &[u8; ORIGINATOR_LEN],
        class: u16,
        flags: u16,
        copied: Timedate,
    ) -> Result<Self> {
        let mut unid = [0; 16];
        unid.copy_from_slice(&originator[..16]);
        let mut record = Self::new(id, &unid, copied)?;
        let header = &mut record.header;
        header[ORIGINATOR..ORIGINATOR + ORIGINATOR_LEN].copy_from_slice(originator);
        put_u16(header, NOTE_FLAGS, usize::from(flags), "flags")?;
        put_u16(header, CLASS, usize::from(class), "note class")?;
        record.non_summary_changed = true;
        Ok(record)
    }

    /// Append an item as it is. `value` begins with its type if the flags do not
    /// say that the name implies it. `None` if it is too long.
    pub(crate) fn add_raw(
        &mut self,
        name: u16,
        flags: u16,
        duplicate: u8,
        sequence: u8,
        value: Vec<u8>,
    ) -> Option<()> {
        u16::try_from(value.len()).ok()?;
        self.non_summary_changed |= flags & ITEM_SUMMARY == 0;
        self.items.push(Item {
            name,
            flags,
            duplicate,
            sequence,
            typed: flags & ITEM_NO_TYPE_WORD == 0,
            kind: FieldKind::Unknown,
            summary: flags & ITEM_SUMMARY != 0,
            value,
        });
        Some(())
    }

    pub(crate) fn read(db: &Database, note: &ResolvedNote, field: &str) -> Result<Self> {
        let len = note
            .slot_len
            .ok_or_else(|| refuse(field, "note is not stored in a bucket"))?
            as usize;
        let start = note.file_offset as usize;
        if note.header.size as usize != len {
            return Err(refuse(field, "note size and slot size differ"));
        }
        let walk = db.note_items_walk(note);
        if walk.stop != ItemWalkStop::Complete
            || !walk.unreached.is_empty()
            || walk.header_count_adjusted
        {
            return Err(refuse(field, "the note is not completely readable"));
        }
        let bytes = &db.bytes()[start..start + len];
        if u16_of(bytes, NOTE_FLAGS) as u16 & FLAG_RESPONSES_OUTSIDE != 0 {
            return Err(refuse(field, "the note has too many responses"));
        }
        let names = db.bucket_descriptor_block()?;
        let page = note.header.non_summary_data_identifier;
        let size = note.header.non_summary_data_size as usize;
        let object = db.non_summary_object(note);
        let place = match object {
            None => Place::Record,
            Some(_) if page & IN_BUCKET != 0 => Place::SharedBucket,
            Some(_) => Place::Object {
                start: page as usize * PAGE,
                size,
            },
        };
        let inside = object.is_none() && size != 0;
        let end_of_summary = if inside { page as usize } else { len };

        let header_len = usize::from(note.header.header_len);
        let mut items = Vec::with_capacity(walk.items.len());
        for (i, item) in walk.items.iter().enumerate() {
            let descriptor = &bytes[header_len + 8 * i..][..8];
            let at = (item.value.as_ptr() as usize).wrapping_sub(bytes.as_ptr() as usize);
            items.push(Item {
                name: u16_of(descriptor, 0) as u16,
                flags: u16_of(descriptor, 2) as u16,
                duplicate: descriptor[6],
                sequence: descriptor[7],
                typed: item.type_word().is_some(),
                kind: item.effective_kind(
                    names
                        .as_ref()
                        .map_or(FieldKind::Unknown, |n| n.field_kind(item.name_id)),
                ),
                summary: match item.value {
                    [] => item.type_flags & ITEM_SUMMARY != 0,
                    _ => at < end_of_summary,
                },
                value: item.value.to_vec(),
            });
        }
        let mut record = Self {
            names,
            header: bytes[..header_len].to_vec(),
            items,
            responses: Vec::new(),
            spare: 0,
            place,
            inside,
            non_summary_changed: false,
            sequence: None,
        };
        // Up to eleven bytes are unused, 68 more behind non-summary values.
        let responses = record.assemble(&[]).len();
        let end = responses + 4 * usize::from(note.header.number_of_responses);
        let unknown = || refuse(field, "the note record has unknown contents");
        record.responses = bytes.get(responses..end).ok_or_else(unknown)?.to_vec();
        let non_summary = record.values(false);
        let same = if inside {
            let used = record.assemble(&non_summary);
            record.spare = len.checked_sub(used.len()).ok_or_else(unknown)?;
            record.spare <= 11 + OBJECT_HEADER
                && end == page as usize
                && bytes[..used.len()] == used[..]
        } else {
            let used = record.assemble(&[]);
            record.spare = len.checked_sub(used.len()).ok_or_else(unknown)?;
            let object = object.map_or(&[][..], |o| &o[OBJECT_HEADER..]);
            record.spare <= 11
                && bytes[..used.len()] == used[..]
                && object.starts_with(&non_summary)
        };
        record.spare = record.spare / 4 * 4;
        if note.in_trash {
            let flags = u16_of(&record.header, NOTE_FLAGS) | FLAG_DELETED | FLAG_IN_TRASH;
            put_u16(&mut record.header, NOTE_FLAGS, flags, "flags")?;
        }
        same.then_some(record).ok_or_else(unknown)
    }

    /// The values of the summary items, or those of all others.
    fn values(&self, summary: bool) -> Vec<u8> {
        let items = self.items.iter().filter(|i| i.summary == summary);
        items.flat_map(|i| &i.value).copied().collect()
    }

    /// The record without unused bytes at its end.
    fn assemble(&self, non_summary: &[u8]) -> Vec<u8> {
        let mut out = self.header.clone();
        for item in &self.items {
            let [name, flags, len] =
                [item.name, item.flags, item.value.len() as u16].map(u16::to_le_bytes);
            out.extend([name, flags, len].concat());
            out.extend([item.duplicate, item.sequence]);
        }
        out.extend(self.values(true));
        out.extend(&self.responses);
        out.extend(non_summary);
        out
    }

    pub(crate) fn has(&self, name: impl Fn(&str) -> bool) -> bool {
        let names = self.names.as_ref();
        self.items
            .iter()
            .any(|i| names.and_then(|n| n.name(i.name)).is_some_and(&name))
    }

    /// Count a change of the fields of this note with the given time.
    pub(crate) fn touch(&mut self, modified: Option<Timedate>) {
        let Some(time) = modified else { return };
        let old = u32_of(&self.header, SEQUENCE);
        let flags = u16_of(&self.header, NOTE_FLAGS) as u16;
        if flags & FLAG_ITEM_SEQUENCES == 0 && old > 1 {
            // As Notes does it: any item may belong to the last change.
            self.items.iter_mut().for_each(|i| i.sequence = old as u8);
        }
        let flags = flags & !FLAG_SAME_ITEMS | FLAG_CHANGED | FLAG_ITEM_SEQUENCES;
        self.header[NOTE_FLAGS..NOTE_FLAGS + 2].copy_from_slice(&flags.to_le_bytes());
        self.count_version(time);
    }

    /// Give the note its next version with the given time.
    pub(crate) fn count_version(&mut self, time: Timedate) {
        let sequence = u32_of(&self.header, SEQUENCE).wrapping_add(1);
        put_u32(&mut self.header, SEQUENCE, sequence);
        put_time(&mut self.header, SEQUENCE_TIME, time);
        put_time(&mut self.header, MODIFIED, tick(time));
        self.sequence = Some(sequence as u8);
    }

    pub(crate) fn id(&self) -> u32 {
        u32_of(&self.header, ID)
    }

    /// Mark an agent as that of one user, or no longer.
    pub(crate) fn mark_private(&mut self, on: bool) {
        let private = (NoteClass::PRIVATE >> 8) as u8;
        self.header[CLASS + 1] = self.header[CLASS + 1] & !private | if on { private } else { 0 };
    }

    /// Mark the note as the default one of its class, or no longer.
    pub(crate) fn mark_default(&mut self, on: bool) {
        self.header[CLASS + 1] = self.header[CLASS + 1] & 0x7F | if on { 0x80 } else { 0 };
    }

    /// The version of this note as items have it.
    pub(crate) fn sequence_number(&self) -> u8 {
        u32_of(&self.header, SEQUENCE) as u8
    }

    /// Let further changes belong to the last change of this note.
    pub(crate) fn continue_change(&mut self) {
        self.sequence = Some(self.sequence_number());
    }

    /// Set flags of the item that was added last.
    pub(crate) fn add_flags_to_last(&mut self, flags: u16) {
        if let Some(item) = self.items.last_mut() {
            item.flags |= flags;
        }
    }

    /// Take the items with these names out of the record.
    pub(crate) fn take_items(&mut self, names: &[&str]) -> Vec<Item> {
        let known = self.names.as_ref();
        let listed = |i: &Item| {
            let name = known.and_then(|n| n.name(i.name));
            name.is_some_and(|n| names.contains(&n))
        };
        let items = std::mem::take(&mut self.items);
        let (taken, rest): (Vec<Item>, _) = items.into_iter().partition(listed);
        self.items = rest;
        self.non_summary_changed |= taken.iter().any(|i| !i.summary);
        taken
    }

    /// Give items other names: from the old name to the number of the new one, and whether
    /// this name implies the type `kind_word`, as it does for the old one.
    pub(crate) fn rename_items(&mut self, renames: &BTreeMap<String, (u16, bool)>, kind_word: u16) {
        let names = self.names.as_ref();
        for item in &mut self.items {
            let new = names.and_then(|n| renames.get(n.name(item.name)?));
            let Some(&(name, same_type)) = new else {
                continue;
            };
            item.name = name;
            if !item.typed && !same_type {
                item.value.splice(..0, kind_word.to_le_bytes());
                item.flags &= !ITEM_NO_TYPE_WORD;
                item.typed = true;
            }
            self.non_summary_changed |= !item.summary;
        }
    }

    /// Put items back that [`Record::take_items`] returned.
    pub(crate) fn put_items(&mut self, items: Vec<Item>, sequence: u8) {
        let changed = |i| Item { sequence, ..i };
        self.items.extend(items.into_iter().map(changed));
    }

    /// Put the items with this name behind all others, without changing them.
    pub(crate) fn move_to_end(&mut self, name: &str) {
        let names = self.names.as_ref();
        let named = |i: &Item| names.and_then(|n| n.name(i.name)) == Some(name);
        self.items.sort_by_key(named);
    }

    /// Mark the note as changed in this file, as Notes does, without counting it
    /// as a change of its contents.
    pub(crate) fn mark_changed(&mut self) {
        self.header[NOTE_FLAGS] |= FLAG_CHANGED as u8;
    }

    /// Drop all items for others that follow, and return the sequence number of
    /// this change as items have it. `flags` replace the note flags in `mask`.
    pub(crate) fn renew(&mut self, flags: u16, mask: u16, time: Timedate) -> Result<u8> {
        if self.header.len() != NOTE_HEADER {
            return Err(refuse("*", "the note has a header of an older version"));
        }
        self.count_version(time);
        put_time(&mut self.header, ACCESSED, time);
        let version = u16_of(&self.header, VERSION).wrapping_add(1) & 0xFFFF;
        put_u16(&mut self.header, VERSION, version, "version")?;
        let others = u16_of(&self.header, NOTE_FLAGS) as u16 & !mask;
        let flags = usize::from(others | flags & mask | FLAG_CHANGED);
        put_u16(&mut self.header, NOTE_FLAGS, flags, "flags")?;
        self.items.clear();
        self.non_summary_changed = true;
        Ok(self.sequence_number())
    }

    /// ID of the note that lists this one as a response.
    pub(crate) fn parent(&self) -> Option<u32> {
        let id = self.header.get(PARENT..PARENT + 4).map(|b| u32_of(b, 0));
        id.filter(|&id| id != 0)
    }

    pub(crate) fn is_deleted(&self) -> bool {
        let flags = u16_of(&self.header, NOTE_FLAGS);
        self.items.is_empty() && flags & FLAG_DELETED != 0 && !self.is_in_trash()
    }

    pub(crate) fn is_in_trash(&self) -> bool {
        let flags = FLAG_DELETED | FLAG_IN_TRASH;
        u16_of(&self.header, NOTE_FLAGS) & flags == flags
    }

    /// Move the note to the trash or restore it, which counts as a change.
    pub(crate) fn set_in_trash(&mut self, in_trash: bool, time: Timedate) -> Result<()> {
        self.count_version(time);
        if self.header.len() >= ACCESSED + 8 {
            put_time(&mut self.header, ACCESSED, time);
        }
        let trash = FLAG_DELETED | FLAG_IN_TRASH;
        let others = u16_of(&self.header, NOTE_FLAGS) & !trash;
        let flags = others | if in_trash { trash } else { 0 };
        put_u16(&mut self.header, NOTE_FLAGS, flags, "flags")
    }

    /// Notes does not save documents in the trash either.
    pub(crate) fn check_not_in_trash(&self, field: &str) -> Result<()> {
        if self.is_in_trash() {
            return Err(refuse(field, "the note is in the trash"));
        }
        Ok(())
    }

    /// Make this a response of another note, and give it responses.
    #[cfg(test)]
    pub(crate) fn relate(&mut self, parent: u32, responses: &[u32]) {
        put_u32(&mut self.header, PARENT, parent);
        self.responses = responses.iter().flat_map(|id| id.to_le_bytes()).collect();
    }

    /// Universal ID of the document this one responds to.
    pub(crate) fn reference(&self) -> Option<[u8; 16]> {
        let names = self.names.as_ref()?;
        let mut items = self.items.iter();
        let item = items.find(|i| {
            i.kind == FieldKind::NoteRefList && names.name(i.name) == Some(REFERENCE_FIELD)
        })?;
        // A list of universal IDs, of which there is only one.
        let start = if item.typed { 4 } else { 2 };
        item.value.get(start..start + 16)?.try_into().ok()
    }

    /// The note becomes a profile document.
    pub(crate) fn set_profile(&mut self) {
        self.header[NOTE_FLAGS..NOTE_FLAGS + 2].copy_from_slice(&PROFILE_FLAGS.to_le_bytes());
    }

    /// The document becomes a response to the note `id`.
    pub(crate) fn set_parent(&mut self, id: u32) {
        put_u32(&mut self.header, PARENT, id);
    }

    /// Append a new response. The unused bytes at the end are for this.
    pub(crate) fn add_response(&mut self, id: u32) {
        self.responses.extend(id.to_le_bytes());
        self.spare = self.spare.checked_sub(4).unwrap_or(SPARE);
    }

    /// The universal ID as it is stored.
    pub(crate) fn universal_id(&self) -> [u8; 16] {
        let mut unid = [0; 16];
        unid.copy_from_slice(&self.header[ORIGINATOR..ORIGINATOR + 16]);
        unid
    }

    #[cfg(test)]
    pub(crate) fn responses(&self) -> Vec<u32> {
        let ids = self.responses.chunks_exact(4);
        ids.map(|id| u32_of(id, 0)).collect()
    }

    pub(crate) fn has_responses(&self) -> bool {
        !self.responses.is_empty()
    }

    /// Notes counts a change of the list of responses without a new sequence
    /// number, but not in the trash.
    pub(crate) fn count_change(&mut self) -> Result<()> {
        if self.header.len() != NOTE_HEADER || self.is_in_trash() {
            return Ok(());
        }
        let version = u16_of(&self.header, VERSION).wrapping_add(1) & 0xFFFF;
        put_u16(&mut self.header, VERSION, version, "version")
    }

    /// Remove a note from the list of responses, and return whether it was there.
    pub(crate) fn remove_response(&mut self, id: u32) -> bool {
        let listed = |r: &[u8]| u32_of(r, 0) == id;
        let Some(at) = self.responses.chunks_exact(4).position(listed) else {
            return false;
        };
        self.responses.drain(4 * at..4 * at + 4);
        true
    }

    /// IDs of the objects with the attached files.
    pub(crate) fn files(&self) -> Result<Vec<u32>> {
        self.objects(&[FILE_OBJECT])
    }

    /// IDs of the objects, which have to be of these kinds.
    pub(crate) fn objects(&self, kinds: &[usize]) -> Result<Vec<u32>> {
        let objects = self.typed_objects(kinds)?;
        Ok(objects.into_iter().map(|(_, id)| id).collect())
    }

    /// The same with the type of each object.
    pub(crate) fn typed_objects(&self, kinds: &[usize]) -> Result<Vec<(usize, u32)>> {
        let objects = self.items.iter().filter(|i| i.kind == FieldKind::Object);
        objects
            .map(|item| {
                let descriptor = &item.value[if item.typed { 2 } else { 0 }..];
                let kind = |d: &[u8]| u16_of(d, 0) & 0x1FFF;
                if descriptor.len() < 6 || !kinds.contains(&kind(descriptor)) {
                    return Err(refuse("$FILE", "is an object of unknown type"));
                }
                Ok((kind(descriptor), u32_of(descriptor, 2)))
            })
            .collect()
    }

    /// Leave only what tells other replicas that the note was deleted, and what
    /// leads to its responses. Long values are released.
    pub(crate) fn delete(&mut self, image: &mut Image<'_>, time: Timedate) -> Result<()> {
        if self.header.len() != NOTE_HEADER {
            return Err(refuse("*", "the note has a header of an older version"));
        }
        self.count_version(time);
        self.items.clear();
        self.non_summary_changed = true;
        match self.place {
            Place::Record => {}
            Place::Object { start, size } => image.release_object(start, size)?,
            Place::SharedBucket => return Err(shared_bucket()),
        }
        self.place = Place::Record;
        self.header[ITEMS..STUB].fill(0);
        let created = self.header[72..PARENT + 4].to_vec();
        let version = u16_of(&self.header, VERSION) + 1;
        self.header[STUB..].fill(0);
        put_time(&mut self.header, STUB, time);
        self.header[72..PARENT + 4].copy_from_slice(&created);
        put_u16(&mut self.header, VERSION, version, "version")
    }

    /// The record of a deleted note.
    pub(crate) fn stub(mut self) -> Result<Vec<u8>> {
        let count = self.responses.len() / 4;
        let responses = if count == 0 { 0 } else { FLAG_HAS_RESPONSES };
        put_u16(
            &mut self.header,
            NOTE_FLAGS,
            FLAGS_DELETED | responses,
            "flags",
        )?;
        put_u16(&mut self.header, RESPONSES, count, "responses")?;
        if count == 0 {
            self.header.truncate(STUB);
        }
        let mut out = self.assemble(&[]);
        let size = out.len() as u32;
        put_u32(&mut out, 2, size);
        Ok(out)
    }

    /// Names of the attached files in their stored form.
    pub(crate) fn file_names(&self) -> Vec<&[u8]> {
        let objects = self.items.iter().filter(|i| i.kind == FieldKind::Object);
        objects
            .filter_map(|item| {
                let descriptor = &item.value[if item.typed { 2 } else { 0 }..];
                let len = u16_of(descriptor.get(6..8)?, 0);
                descriptor.get(36..36 + len)
            })
            .collect()
    }

    /// Append a `$FILE` item; `name` is the number of that name.
    pub(crate) fn add_file(&mut self, name: u16, descriptor: &[u8]) -> Result<()> {
        let same = |i: &Item| i.name == name;
        // After a file was removed there can be gaps. Notes does not fill them.
        let used = |n: u8| self.items.iter().any(|i| same(i) && i.duplicate == n);
        let highest = self.items.iter().filter(|i| same(i)).map(|i| i.duplicate);
        let duplicate = match highest.max() {
            None => Some(0),
            Some(last) => last
                .checked_add(1)
                .or_else(|| (0..=u8::MAX).find(|&n| !used(n))),
        };
        let duplicate =
            duplicate.ok_or_else(|| refuse("$FILE", "the note has too many attached files"))?;
        let mut flags = ITEM_SUMMARY | ITEM_SEAL;
        if !self.has(|name| name == "$Signature") {
            flags |= ITEM_SIGN;
        }
        let word = type_word(FieldKind::Object).to_le_bytes();
        let item = Item {
            name,
            flags,
            duplicate,
            sequence: self.sequence.unwrap_or(1),
            typed: true,
            kind: FieldKind::Object,
            summary: true,
            value: [&word[..], descriptor].concat(),
        };
        let last = self.items.iter().rposition(same);
        self.items
            .insert(last.map_or(self.items.len(), |i| i + 1), item);
        let flags = u16_of(&self.header, NOTE_FLAGS) | FLAG_FILES;
        put_u16(&mut self.header, NOTE_FLAGS, flags, "flags")
    }

    /// Remove the item of an attached file, and return the ID of its object.
    pub(crate) fn remove_file(&mut self, name: &[u8]) -> Result<u32> {
        let refuse = |detail: &str| refuse("$FILE", detail);
        let mut found = (0..self.items.len())
            .filter(|&at| file_name(&self.items[at]).is_some_and(|n| same_name(n, name)));
        let at = found.next();
        let at = at.ok_or_else(|| refuse("the document has no file of this name"))?;
        if found.next().is_some() {
            return Err(refuse("the document has several files of this name"));
        }
        if self.items[at].flags & ITEM_SIGN != 0 && self.has(|name| name == "$Signature") {
            return Err(refuse("the file is signed"));
        }
        let file = self.items.remove(at).value;
        let object = u32_of(&file, 4);
        if self.objects(&ALL_OBJECTS)?.contains(&object) {
            return Err(refuse("the file belongs to several fields"));
        }
        self.remove_mime_part(&decode_lmbcs(&file[38..38 + u16_of(&file, 8)]))?;
        if !self.items.iter().any(|i| file_name(i).is_some()) {
            let flags = u16_of(&self.header, NOTE_FLAGS) & !FLAG_FILES;
            put_u16(&mut self.header, NOTE_FLAGS, flags, "flags")?;
        }
        Ok(object)
    }

    /// Names of the attached files that have parts of the message in a field.
    pub(crate) fn part_files(&self, field: &str) -> Result<Vec<Vec<u8>>> {
        let names = self.names.as_ref();
        let named = |i: &&Item| names.and_then(|n| n.name(i.name)) == Some(field);
        let mut files: Vec<Vec<u8>> = Vec::new();
        for item in self.items.iter().filter(named) {
            let readable = item.flags & (ITEM_SEALED | ITEM_COMPRESSED | ITEM_PLACEHOLDER) == 0;
            if item.kind != FieldKind::MimePart || !readable {
                // The field is refused when its value is replaced.
                continue;
            }
            let part = read_mime_part(&item.value[if item.typed { 2 } else { 0 }..])
                .map_err(|_| refuse(field, "has a part that cannot be read"))?;
            if let Some(MimeSource::MissingFile(name)) = part.map(|p| p.source) {
                let mut all = self.file_names().into_iter();
                let file = all.find(|n| decode_lmbcs(n) == name);
                files.extend(file.map(<[u8]>::to_vec));
            }
        }
        Ok(files)
    }

    /// Remove the part of a MIME message that has its contents in this file, if
    /// there is one. The other parts stay as they are. Notes cannot show a
    /// message without any text or file, so that a container never gets empty
    /// here: an empty line takes the place of its only part.
    fn remove_mime_part(&mut self, file: &str) -> Result<()> {
        let refuse = |detail: &str| Err(refuse("$FILE", detail));
        let signed = self.has(|name| name == "$Signature");
        let mut found = None;
        for (at, item) in self.items.iter().enumerate() {
            if item.kind != FieldKind::MimePart {
                continue;
            }
            if item.flags & (ITEM_SEALED | ITEM_COMPRESSED | ITEM_PLACEHOLDER) != 0 {
                return refuse("a MIME part is encrypted, compressed or a placeholder");
            }
            let Ok(part) = read_mime_part(&item.value[if item.typed { 2 } else { 0 }..]) else {
                return refuse("a MIME part cannot be read");
            };
            let Some(part) = part.filter(|p| p.source == MimeSource::MissingFile(file.into()))
            else {
                continue;
            };
            if found.is_some() {
                return refuse("the file belongs to several MIME parts");
            }
            if part.content_type.starts_with("text/") && !part.is_attachment() {
                return refuse("the file is the text of the message");
            }
            if item.flags & ITEM_SIGN != 0 && signed {
                return refuse("the message is signed");
            }
            found = Some(at);
        }
        let Some(at) = found else { return Ok(()) };
        let field = self.items[at].name;
        let ours = |i: &Item| i.kind == FieldKind::MimePart && i.name == field;
        // Kinds of the parts before and after it, `None` for an end.
        let (mut before, mut after) = (None, None);
        for (other, item) in self.items.iter().enumerate().filter(|(_, i)| ours(i)) {
            let part = read_mime_part(&item.value[if item.typed { 2 } else { 0 }..]);
            let part = part.ok().flatten();
            let kind = part.as_ref().map(|p| p.kind);
            if other < at {
                before = Some(kind);
            } else if other > at && after.is_none() {
                after = Some(kind);
            }
            let Some(part) = part else { continue };
            // A signature is over all parts, and an encrypted message is one.
            let kind = part.content_type.as_str();
            if ["multipart/signed", "multipart/encrypted"].contains(&kind)
                || kind.ends_with("pkcs7-mime")
            {
                return refuse("the message is signed or encrypted");
            }
        }
        // Nothing would tell where a forwarded message without contents ends.
        if before == Some(Some(MimeKind::Message)) {
            return refuse("the file is all of a forwarded message");
        }
        if (before, after) == (Some(Some(MimeKind::Multipart)), Some(None)) {
            let item = &mut self.items[at];
            let start = if item.typed { 2 } else { 0 };
            item.value = [&item.value[..start], &empty_part(&item.value[start..])?].concat();
        } else {
            self.items.remove(at);
        }
        if self.items.iter().filter(|i| ours(i)).count() > MAX_ITEMS {
            return refuse("the message has too many parts");
        }
        let sequence = self.sequence;
        for (item, number) in self.items.iter_mut().filter(|i| ours(i)).zip(0..) {
            item.duplicate = number;
            item.sequence = sequence.unwrap_or(item.sequence);
        }
        self.non_summary_changed = true;
        Ok(())
    }

    /// Remove the links to a file from all rich text, with the icon and the name
    /// that they show. A field that has nothing else is removed, as in Notes.
    pub(crate) fn remove_links(&mut self, file: &[u8]) -> Result<()> {
        let rich = |i: &Item| i.kind == FieldKind::RichText;
        let name = [file, &[0]].concat();
        let mut fields: Vec<u16> = Vec::new();
        for item in self.items.iter().filter(|i| rich(i)) {
            if !fields.contains(&item.name) {
                fields.push(item.name);
            }
        }
        for number in fields {
            let names = self.names.as_ref();
            let field = names.and_then(|n| n.name(number)).unwrap_or("*").to_owned();
            let signed = self.has(|name| name == "$Signature");
            let ours = |i: &Item| rich(i) && i.name == number;
            // Links inside of the link that is being removed; it can go on in
            // the next item.
            let mut open: Option<usize> = None;
            let mut changed = false;
            for item in self.items.iter_mut().filter(|i| ours(i)) {
                if item.flags & (ITEM_SEALED | ITEM_COMPRESSED | ITEM_PLACEHOLDER) != 0 {
                    return Err(refuse(&field, "is encrypted, compressed or a placeholder"));
                }
                let start = if item.typed { 2 } else { 0 };
                let walk = walk_cd(&item.value[start..]);
                if walk.unread != 0 {
                    return Err(refuse(&field, "is not completely readable"));
                }
                let mut kept = item.value[..start].to_vec();
                let mut at = start;
                for record in &walk.records {
                    let end = at + record.bytes.len().next_multiple_of(2);
                    let bytes = &item.value[at..end.min(item.value.len())];
                    at = end;
                    match (open, record.signature) {
                        (None, LINK) if links_to(record.body, file) => open = Some(0),
                        (None, signature) => {
                            // Text and links to other files can contain the name.
                            let other = signature == LINK
                                && record.body.starts_with(&[LINK_TO_FILE as u8, 0]);
                            let mut parts = record.body.windows(name.len());
                            if signature != TEXT && !other && parts.any(|w| w == name) {
                                return Err(refuse(&field, "uses the file in an unknown way"));
                            }
                            kept.extend_from_slice(bytes);
                        }
                        (Some(inner), LINK) => open = Some(inner + 1),
                        (Some(inner), LINK_END) => open = inner.checked_sub(1),
                        (Some(_), _) => {}
                    }
                }
                if kept.len() == item.value.len() {
                    continue;
                }
                if item.flags & ITEM_SIGN != 0 && signed {
                    return Err(refuse(&field, "is signed"));
                }
                item.value = kept;
                item.sequence = self.sequence.unwrap_or(item.sequence);
                self.non_summary_changed |= !item.summary;
                changed = true;
            }
            if open.is_some() {
                return Err(refuse(&field, "has a link without an end"));
            }
            if changed {
                self.items
                    .retain(|i| !ours(i) || i.value.len() > if i.typed { 2 } else { 0 });
                let items = self.items.iter_mut().filter(|i| ours(i));
                items.zip(0..).for_each(|(i, n)| i.duplicate = n);
            }
        }
        Ok(())
    }

    /// Append records to an existing rich text field, as a new paragraph unless the
    /// field is empty.
    pub(crate) fn append_rich_text(&mut self, field: &str, records: &[u8]) -> Result<()> {
        let names = self.names.as_ref();
        let named = |i: &Item| names.and_then(|n| n.name(i.name)) == Some(field);
        let signed = self.has(|name| name == "$Signature");
        for item in self.items.iter().filter(|i| named(i)) {
            if item.kind != FieldKind::RichText {
                return Err(refuse(field, format!("is of type {}", item.kind.label())));
            }
            if item.flags & (ITEM_SEALED | ITEM_COMPRESSED | ITEM_PLACEHOLDER) != 0 {
                return Err(refuse(field, "is encrypted, compressed or a placeholder"));
            }
            if item.flags & ITEM_SIGN != 0 && signed {
                return Err(refuse(field, "is signed"));
            }
        }
        let count = self.items.iter().filter(|i| named(i)).count();
        let last = self.items.iter().rposition(named);
        let last = last.ok_or_else(|| refuse(field, "not in this note"))?;
        let empty = |i: &Item| i.value.len() <= if i.typed { 2 } else { 0 };
        let records = match self.items.iter().filter(|i| named(i)).all(empty) {
            true => records.to_vec(),
            false => [&PARAGRAPH[..], records].concat(),
        };
        let old = &mut self.items[last];
        let start = if old.typed { 2 } else { 0 };
        self.non_summary_changed |= !old.summary;
        let sequence = self.sequence.unwrap_or(old.sequence);
        let len = (old.value.len() - start).next_multiple_of(2);
        if len + records.len() <= ITEM {
            old.value.resize(start + len, 0);
            old.value.extend_from_slice(&records);
            old.sequence = sequence;
            return Ok(());
        }
        if count >= MAX_ITEMS {
            return Err(refuse(field, "is too long"));
        }
        let item = Item {
            name: old.name,
            flags: old.flags,
            duplicate: count as u8,
            sequence,
            typed: old.typed,
            kind: old.kind,
            summary: old.summary,
            value: [&old.value[..start], &records].concat(),
        };
        self.items.insert(last + 1, item);
        Ok(())
    }

    /// Replace the value of an existing field.
    pub(crate) fn set_value(&mut self, field: &str, new: Encoded) -> Result<()> {
        let names = self.names.as_ref();
        let named = |i: &Item| names.and_then(|n| n.name(i.name)) == Some(field);
        let first = self
            .items
            .iter()
            .position(named)
            .ok_or_else(|| refuse(field, "not in this note"))?;
        let found: Vec<&Item> = self.items.iter().filter(|i| named(i)).collect();
        let several = [FieldKind::RichText, FieldKind::MimePart].contains(&new.kind);
        if found.len() > 1 && !several {
            return Err(refuse(field, "occurs several times in this note"));
        }
        let signed = self.has(|name| name == "$Signature");
        for item in &found {
            if item.flags & ITEM_SEALED != 0 {
                return Err(refuse(field, "is encrypted"));
            }
            if item.flags & (ITEM_COMPRESSED | ITEM_PLACEHOLDER) != 0 {
                return Err(refuse(field, "is compressed or a placeholder"));
            }
            if item.flags & ITEM_SIGN != 0 && signed {
                return Err(refuse(
                    field,
                    "is signed; a new value would break the signature",
                ));
            }
            if item.kind != new.kind {
                return Err(refuse(
                    field,
                    format!("is of type {}, not {}", item.kind.label(), new.kind.label()),
                ));
            }
        }
        let old = &self.items[first];
        let summary = new.summary.unwrap_or(old.summary);
        let clear = if summary { 0 } else { ITEM_SUMMARY };
        let flags = kinds_of_names(old.flags & !clear, new.flags);
        self.non_summary_changed |= !summary || found.iter().any(|i| !i.summary);
        let sequence = self.sequence.unwrap_or(old.sequence);
        let items = new_items(field, old.name, flags, old.typed, summary, sequence, new)?;
        let keep: Vec<bool> = self.items.iter().map(|i| !named(i)).collect();
        let mut keep = keep.into_iter();
        self.items.retain(|_| keep.next() == Some(true));
        self.items.splice(first..first, items);
        Ok(())
    }

    /// Set a field to a value of any type, or remove it with `None`, as formulas in
    /// Notes do: a new value goes behind the other items and keeps who may read
    /// or change the document. `number` is the number of the name and whether it
    /// implies the type.
    pub(crate) fn assign(
        &mut self,
        field: &str,
        new: Option<((u16, bool), Encoded)>,
    ) -> Result<()> {
        let names = self.names.as_ref();
        let wanted = fold(field);
        let named = |i: &Item| {
            let name = names.and_then(|n| n.name(i.name));
            name.is_some_and(|n| fold(n) == wanted)
        };
        let signed = self.has(|name| name == "$Signature");
        let items = std::mem::take(&mut self.items);
        let (old, rest): (Vec<Item>, _) = items.into_iter().partition(named);
        self.items = rest;
        for item in &old {
            let problem = match item.kind {
                _ if item.flags & ITEM_SEALED != 0 => "is encrypted",
                _ if item.flags & (ITEM_COMPRESSED | ITEM_PLACEHOLDER) != 0 => {
                    "is compressed or a placeholder"
                }
                _ if item.flags & ITEM_SIGN != 0 && signed => {
                    "is signed; a new value would break the signature"
                }
                FieldKind::MimePart => "is a MIME message, which can have files of its own",
                FieldKind::Object => "belongs to a file",
                _ => continue,
            };
            return Err(refuse(field, problem));
        }
        self.non_summary_changed |= old.iter().any(|i| !i.summary);
        let Some(((name, same_type), value)) = new else {
            return Ok(());
        };
        let Some(old) = old.first() else {
            return self.add_value(field, name, same_type, value);
        };
        let summary = value.summary.unwrap_or(old.summary);
        let mut flags = kinds_of_names(old.flags, value.flags) & !ITEM_NO_TYPE_WORD;
        if !summary {
            flags &= !ITEM_SUMMARY;
        }
        if same_type {
            flags |= ITEM_NO_TYPE_WORD;
        }
        self.non_summary_changed |= !summary;
        let sequence = self.sequence.unwrap_or(1);
        let items = new_items(field, name, flags, !same_type, summary, sequence, value)?;
        self.items.extend(items);
        Ok(())
    }

    /// Change the data of the only item with this name. `change` returns `None` if
    /// they are not what it expects. Compressed data is stored uncompressed
    /// afterwards.
    pub(crate) fn replace_data(
        &mut self,
        field: &str,
        change: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
    ) -> Result<()> {
        let names = self.names.as_ref();
        let named = |i: &&mut Item| names.and_then(|n| n.name(i.name)) == Some(field);
        let mut found = self.items.iter_mut().filter(named);
        let (Some(item), None) = (found.next(), found.next()) else {
            return Err(refuse(field, "is not in this note exactly once"));
        };
        let old = NoteItem::new(item.name, item.flags, &item.value);
        if item.flags & (ITEM_SEALED | ITEM_PLACEHOLDER) != 0 || old.is_damaged() {
            return Err(refuse(field, "is encrypted, damaged or a placeholder"));
        }
        let data = change(old.data()).ok_or_else(|| refuse(field, "has unknown contents"))?;
        let start = if item.typed { 2 } else { 0 };
        item.flags &= !ITEM_COMPRESSED;
        item.value.truncate(start);
        item.value.extend(data);
        item.sequence = self.sequence.unwrap_or(item.sequence);
        self.non_summary_changed |= !item.summary;
        Ok(())
    }

    /// Replace the data of the item with this number by those of one or more items.
    pub(crate) fn replace_at(
        &mut self,
        index: usize,
        field: &str,
        data: Vec<Vec<u8>>,
    ) -> Result<()> {
        let old = self.items.get(index);
        let old = old.ok_or_else(|| refuse(field, "has fewer items than expected"))?;
        let is_damaged = NoteItem::new(old.name, old.flags, &old.value).is_damaged();
        if old.flags & (ITEM_SEALED | ITEM_PLACEHOLDER) != 0 || is_damaged {
            return Err(refuse(field, "is encrypted, damaged or a placeholder"));
        }
        let name = old.name;
        self.non_summary_changed |= !old.summary;
        let is_longer = data.iter().map(Vec::len).sum::<usize>() > old.value.len();
        let is_checked = old.summary && is_longer;
        let data = match old.kind {
            FieldKind::RichText if is_checked => in_short_items(field, data)?,
            _ => data,
        };
        if is_checked && data.iter().any(|d| d.len() > MAX_SUMMARY) {
            return Err(too_large(field));
        }
        let start = if old.typed { 2 } else { 0 };
        let new = data.into_iter().map(|data| Item {
            flags: old.flags & !ITEM_COMPRESSED,
            sequence: self.sequence.unwrap_or(old.sequence),
            value: [&old.value[..start], &data].concat(),
            ..old.clone()
        });
        let new: Vec<Item> = new.collect();
        let is_several = new.len() > 1;
        self.items.splice(index..=index, new);
        if is_checked && self.values(true).len() > MAX_ALL_SUMMARY {
            return Err(too_large(field));
        }
        if is_several {
            let named = self.items.iter_mut().filter(|i| i.name == name);
            for (number, item) in named.enumerate() {
                item.duplicate =
                    u8::try_from(number).map_err(|_| refuse(field, "needs more than 255 items"))?;
            }
        }
        Ok(())
    }

    /// The numbers of all items with this name.
    pub(crate) fn positions(&self, name: &str) -> Vec<usize> {
        let is_named = |i: &Item| self.names.as_ref().and_then(|n| n.name(i.name)) == Some(name);
        let items = self.items.iter().enumerate();
        items.filter(|i| is_named(i.1)).map(|i| i.0).collect()
    }

    /// Design is signed, but not encrypted.
    pub(crate) fn unseal(&mut self, name: &str) {
        for at in self.positions(name) {
            self.items[at].flags &= !ITEM_SEAL;
        }
    }

    /// The number of the first item with this name.
    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        let names = self.names.as_ref()?;
        let mut items = self.items.iter();
        items.position(|i| names.name(i.name) == Some(name))
    }

    /// Bring the last item to a place.
    pub(crate) fn move_last_to(&mut self, at: Option<usize>) {
        if let Some(at) = at.filter(|at| *at < self.items.len()) {
            self.items[at..].rotate_right(1);
        }
    }

    /// Append a field. `same_type` tells if its name implies the type.
    pub(crate) fn add_value(
        &mut self,
        field: &str,
        name: u16,
        same_type: bool,
        new: Encoded,
    ) -> Result<()> {
        let summary = new.summary.unwrap_or(true);
        let mut flags = new.flags | if summary { ITEM_SUMMARY } else { 0 };
        if [FieldKind::RichText, FieldKind::MimePart].contains(&new.kind) {
            // As Notes does it: to be signed and encrypted with the note.
            flags |= ITEM_SEAL;
            if !self.has(|name| name == "$Signature") {
                flags |= ITEM_SIGN;
            }
        }
        if same_type {
            flags |= ITEM_NO_TYPE_WORD;
        }
        self.non_summary_changed |= !summary;
        let sequence = self.sequence.unwrap_or(1);
        let items = new_items(field, name, flags, !same_type, summary, sequence, new)?;
        self.items.extend(items);
        Ok(())
    }

    /// Finish the record and store the values that are not part of it.
    pub(crate) fn write(mut self, image: &mut Image<'_>) -> Result<Vec<u8>> {
        let non_summary = self.values(false);
        let mut object = false;
        if self.non_summary_changed {
            match self.place {
                Place::Record => {}
                Place::Object { start, size } => image.release_object(start, size)?,
                Place::SharedBucket => return Err(shared_bucket()),
            }
            let short = self.place == Place::Record && non_summary.len() <= MAX_INSIDE;
            self.inside = short && !non_summary.is_empty();
            object = !short && !non_summary.is_empty();
            let flags = u16_of(&self.header, NOTE_FLAGS) as u16 & !FLAG_INSIDE;
            let flags = flags | if self.inside { FLAG_INSIDE } else { 0 };
            put_u16(&mut self.header, NOTE_FLAGS, usize::from(flags), "flags")?;
            self.spare = SPARE + if self.inside { OBJECT_HEADER } else { 0 };
        }
        if self.inside {
            let at = self.assemble(&[]).len() as u32;
            put_u32(&mut self.header, NON_SUMMARY_ID, at);
        }
        if self.non_summary_changed && !object {
            if !self.inside {
                put_u32(&mut self.header, NON_SUMMARY_ID, 0);
            }
            put_u32(&mut self.header, NON_SUMMARY_SIZE, non_summary.len() as u32);
        }
        if object {
            let size = OBJECT_HEADER + non_summary.len();
            let values = self.items.iter().filter(|i| !i.summary);
            let checksum = values.fold(0, |sum, i| sum ^ xor_words(&i.value));
            let start = image.allocate_object(size)?;
            put_u32(&mut self.header, NON_SUMMARY_ID, (start / PAGE) as u32);
            put_u32(&mut self.header, NON_SUMMARY_SIZE, size as u32);
            let out = &mut image.bytes[start..start + size];
            out[0] = 0x10;
            put_u32(out, 2, size as u32);
            out[ID..ID + 4].copy_from_slice(&self.header[ID..ID + 4]);
            put_u32(out, 46, size as u32);
            put_u32(out, OBJECT_CHECKSUM, checksum);
            out[OBJECT_VERSION..OBJECT_VERSION + 2]
                .copy_from_slice(&self.header[VERSION..VERSION + 2]);
            out[OBJECT_HEADER..].copy_from_slice(&non_summary);
            self.place = Place::Object { start, size };
        }
        if let Place::Object { start, .. } = self.place {
            if object || !self.non_summary_changed {
                let out = &mut image.bytes[start..start + OBJECT_HEADER];
                out[ORIGINATOR..OBJECT_MODIFIED]
                    .copy_from_slice(&self.header[ORIGINATOR..OBJECT_MODIFIED]);
                out[OBJECT_MODIFIED..OBJECT_MODIFIED + 8]
                    .copy_from_slice(&self.header[MODIFIED..MODIFIED + 8]);
            }
        }
        put_u16(&mut self.header, ITEMS, self.items.len(), "number of items")?;
        put_u16(
            &mut self.header,
            RESPONSES,
            self.responses.len() / 4,
            "responses",
        )?;
        let mut out = self.assemble(if self.inside { &non_summary } else { &[] });
        out.resize((out.len() + self.spare).next_multiple_of(4), 0);
        let size = out.len() as u32;
        put_u32(&mut out, 2, size);
        Ok(out)
    }
}

/// Upper and lower case do not matter in the names of attached files.
pub(crate) fn same_name(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && (a == b || decode_lmbcs(a).to_lowercase() == decode_lmbcs(b).to_lowercase())
}

/// The name of the attached file that an item describes: type word, type of the
/// object and its ID, then the length of the name.
fn file_name(item: &Item) -> Option<&[u8]> {
    let value = &item.value;
    let file = item.kind == FieldKind::Object
        && item.typed
        && value.len() >= 38
        && u16_of(value, 2) & 0x1FFF == FILE_OBJECT;
    value
        .get(38..38 + u16_of(value.get(8..10)?, 0))
        .filter(|_| file)
}

/// A MIME part with an empty line, for the place of another one.
fn empty_part(old: &[u8]) -> Result<Vec<u8>> {
    const HEADER: usize = 20;
    const HEADERS: &[u8] = b"Content-Type: text/plain; charset=us-ascii\r\n\r\n";
    const LINE: &[u8] = b"\r\n";
    let boundary = &old[HEADER..HEADER + u16_of(old, 10)];
    let mut part = vec![0; HEADER];
    part[0] = 2; // version
    part[2] = 3; // with boundary and headers
    part[6] = 2; // body
    put_u16(
        &mut part,
        8,
        boundary.len() + HEADERS.len() + LINE.len(),
        "MIME part",
    )?;
    put_u16(&mut part, 10, boundary.len(), "MIME part")?;
    put_u16(&mut part, 12, HEADERS.len(), "MIME part")?;
    Ok([&part, boundary, HEADERS, LINE].concat())
}

/// Is this the beginning of a link to an attached file?
fn links_to(body: &[u8], file: &[u8]) -> bool {
    let name = body.get(8..).and_then(|n| n.split(|&b| b == 0).next());
    body.len() >= 8 && u16_of(body, 0) == LINK_TO_FILE && name.is_some_and(|n| same_name(n, file))
}

fn shared_bucket() -> nsf_core::Error {
    nsf_core::Error::Unsupported {
        what: "note",
        detail: "it shares a bucket for long values with others".into(),
    }
}

/// The properties of an item that gets a new value. It keeps what its names are
/// for, unless the new value says something else.
fn kinds_of_names(old: u16, new: u16) -> u16 {
    match new {
        0 => old,
        new => old & !NameKind::MASK | new,
    }
}

fn new_items(
    field: &str,
    name: u16,
    flags: u16,
    typed: bool,
    summary: bool,
    sequence: u8,
    new: Encoded,
) -> Result<Vec<Item>> {
    let word = type_word(new.kind).to_le_bytes();
    let item = |(i, data): (usize, Vec<u8>)| {
        let value = if typed {
            [&word[..], &data].concat()
        } else {
            data
        };
        let duplicate = u8::try_from(i).ok();
        match duplicate.filter(|_| value.len() <= usize::from(u16::MAX)) {
            Some(duplicate) => Ok(Item {
                name,
                flags,
                duplicate,
                sequence,
                typed,
                kind: new.kind,
                summary,
                value,
            }),
            None => Err(refuse(field, "value is too long")),
        }
    };
    new.values.into_iter().enumerate().map(item).collect()
}

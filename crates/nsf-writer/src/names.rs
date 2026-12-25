//! The descriptor block (BDB): RRV buckets and field names of the database.
//!
//! Items refer to their field name by its number in this block. Upper and lower
//! case do not make a new name, and neither does another type of value. From 21
//! names on, a hash table leads from a name to its number.
//!
//! The file holds two copies of the block. A new version replaces the older.

use std::collections::{HashMap, HashSet};

use nsf_core::{decode_lmbcs, encode_lmbcs, Error, FieldKind, Result};

use crate::edit::{damaged, put_time, put_u32, refuse, u16_of, u32_of, Image};
use crate::pages::{xor_words, PAGE};

pub(crate) const BLOCK_HEADER: usize = 66;
pub(crate) const BLOCK_FOOTER: usize = 12;
/// Offset of the XOR of the block header, itself counted as zero.
pub(crate) const BLOCK_CHECKSUM: usize = 54;
const RRV_ENTRY: usize = 8;
const NAME_ENTRY: usize = 10;

/// Size and position of the two copies in the file header.
const HEADER_BLOCKS: usize = 0x270;
/// Counts the places the two copies have had.
const HEADER_BLOCK_PLACES: usize = 0x64;

/// Notes compresses at most this many bytes in one piece, whole entries in the
/// case of the name table.
const SEGMENT: usize = 64_918;
const NAME_SEGMENT: usize = 5_409 * NAME_ENTRY;

/// Notes refuses longer names.
const MAX_NAME: usize = 250;
/// More names, or longer ones, take a form that is not written here.
const MAX_NAMES: usize = 65_000;
const MAX_TEXT: usize = SEGMENT;
/// Databases with fewer names have no hash table.
const HASHED_NAMES: usize = 21;

fn unsupported(detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "field name table",
        detail: detail.into(),
    }
}

/// Lower case as Notes uses it to compare names.
pub(crate) fn fold(name: &str) -> String {
    name.chars()
        .map(|c| {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) => l,
                _ => c,
            }
        })
        .collect()
}

fn hash(name: &str) -> u32 {
    xor_words(&encode_lmbcs(&fold(name))).wrapping_mul(0x9E37_79B1)
}

fn insert(table: &mut [u16], name: &str, number: u16) -> Result<()> {
    let first = (hash(name) as usize)
        .checked_rem(table.len())
        .unwrap_or_default();
    let (before, after) = table.split_at_mut(first);
    let free = after.iter_mut().chain(before).find(|e| **e == 0);
    *free.ok_or_else(|| unsupported("the hash table is full"))? = number;
    Ok(())
}

fn hash_table(size: usize, names: &[String]) -> Result<Vec<u16>> {
    let mut table = vec![0; size];
    for (i, name) in names.iter().enumerate() {
        insert(&mut table, name, i as u16 + 1)?;
    }
    Ok(table)
}

fn next_prime(from: usize) -> usize {
    let prime = |n: &usize| (2..).take_while(|d| d * d <= *n).all(|d| n % d != 0);
    (from.max(2)..).find(prime).unwrap_or(from)
}

/// The stored form of a new name. Only characters are allowed for which the
/// conversion to lower case has been compared with Notes.
fn encode_name(name: &str) -> Result<Vec<u8>> {
    let bytes = encode_lmbcs(name);
    if name.is_empty() || name.trim() != name {
        return Err(refuse(name, "is empty or has spaces around it"));
    }
    // Notes has a name for agents that ends with a zero byte, "$AssistAction_Ex",
    // and copies it like that. Names with `$` only come from other databases.
    let text = match bytes.split_last() {
        Some((0, text)) if name.starts_with('$') => text,
        _ => &bytes[..],
    };
    if text.iter().any(|&b| b < 0x20 || b == 0x7F) || decode_lmbcs(&bytes) != name {
        return Err(refuse(name, "has characters not supported in a new name"));
    }
    if bytes.len() > MAX_NAME {
        return Err(refuse(name, "is longer than 250 characters"));
    }
    Ok(bytes)
}

/// The type word of a value.
pub(crate) fn type_word(kind: FieldKind) -> u16 {
    match kind {
        FieldKind::Number => 0x0300,
        FieldKind::NumberRange => 0x0301,
        FieldKind::TextList => 0x0501,
        FieldKind::Rfc822Text => 0x0502,
        FieldKind::Time => 0x0400,
        FieldKind::TimeRange => 0x0401,
        FieldKind::RichText => 0x0001,
        FieldKind::Object => 0x0003,
        FieldKind::NoteRefList => 0x0004,
        FieldKind::MimePart => 0x0019,
        _ => 0x0500,
    }
}

/// An unpacked descriptor block.
struct Block {
    header: Vec<u8>,
    rrv: Vec<u8>,
    entries: Vec<u8>,
    /// Lengths of the parts of `text`.
    sizes: Vec<u8>,
    text: Vec<u8>,
    table: Vec<u16>,
    /// Which of the two copies it was.
    copy: usize,
}

impl Block {
    /// The compressed contents and their checksum. Notes adds up the segments one
    /// by one, each filled with zeros to whole words, and otherwise rejects the
    /// block.
    fn compressed(&self) -> (Vec<u8>, u32) {
        let table: Vec<u8> = self.table.iter().flat_map(|n| n.to_le_bytes()).collect();
        let mut segments = vec![Vec::new()];
        for (part, most) in [
            (&self.rrv, SEGMENT),
            (&self.entries, NAME_SEGMENT),
            (&self.sizes, SEGMENT),
            (&self.text, SEGMENT),
            (&table, SEGMENT),
        ] {
            for piece in part.chunks(most) {
                match segments.last_mut() {
                    Some(last) if last.len() + piece.len() <= SEGMENT => {
                        last.extend_from_slice(piece);
                    }
                    _ => segments.push(piece.to_vec()),
                }
            }
        }
        let (mut out, mut checksum) = (Vec::new(), 0);
        for segment in segments {
            let stream = nsf_core::compress_cx(&segment);
            let len = stream.len() as u32;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&stream);
            checksum ^= len ^ xor_words(&stream);
        }
        (out, checksum)
    }

    fn len(&self) -> usize {
        let table = 2 * self.table.len();
        self.rrv.len() + self.entries.len() + self.sizes.len() + self.text.len() + table
    }

    fn names(&self) -> Vec<String> {
        self.entries
            .chunks_exact(NAME_ENTRY)
            .map(|e| {
                let at = u32_of(e, 0) as usize;
                let name = self.text.get(at..at.saturating_add(u16_of(e, 4)));
                name.map(decode_lmbcs).unwrap_or_default()
            })
            .collect()
    }
}

/// The numbers of several names, by name and type. One request for all of them is
/// faster, as each reads the whole table.
pub(crate) struct Numbers(HashMap<(String, u16), (u16, bool)>);

impl Numbers {
    /// Names that the database does not have yet are added.
    pub(crate) fn new<'a>(
        image: &mut Image<'_>,
        fields: impl Iterator<Item = (&'a str, FieldKind)>,
    ) -> Result<Self> {
        let fields: Vec<_> = fields.collect();
        match fields.iter().find(|f| f.0.starts_with('$')) {
            Some((field, _)) => Err(refuse(field, "is reserved for Notes")),
            None => Self::all(image, fields.into_iter()),
        }
    }

    /// Like [`Numbers::new`], but also for names of Notes itself.
    pub(crate) fn all<'a>(
        image: &mut Image<'_>,
        fields: impl Iterator<Item = (&'a str, FieldKind)>,
    ) -> Result<Self> {
        let mut keys = Vec::new();
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        for (field, kind) in fields {
            let key = (fold(field), type_word(kind));
            if seen.insert(key.clone()) {
                keys.push(key);
                names.push((field, kind));
            }
        }
        let numbers = image.all_name_numbers(&names)?;
        Ok(Self(keys.into_iter().zip(numbers).collect()))
    }

    /// The number of a name given to [`Numbers::new`], and whether it implies the
    /// type.
    pub(crate) fn get(&self, field: &str, kind: FieldKind) -> (u16, bool) {
        self.0[&(fold(field), type_word(kind))]
    }
}

impl Image<'_> {
    /// Offset and size of the places of the two copies.
    fn block_places(&self) -> Result<[(usize, usize); 2]> {
        let mut places = [(0, 0); 2];
        let slots = nsf_core::Info2::parse_at(&self.bytes)?.bdbs;
        for (place, slot) in places.iter_mut().zip(&slots) {
            let at = slot.position_pages as usize * PAGE;
            let size = slot.size_bytes as usize;
            let end = at.checked_add(size);
            if at == 0 || size <= BLOCK_HEADER || end.map_or(true, |e| e > self.bytes.len()) {
                return Err(unsupported("the block has fewer than two copies"));
            }
            *place = (at, size);
        }
        Ok(places)
    }

    fn read_block(&self) -> Result<Block> {
        let places = self.block_places()?;
        let rank = |(at, _): (usize, usize)| {
            let block = &self.bytes[at..at + BLOCK_HEADER];
            (block[..6] == [1, 0, 2, 0, 1, 0], u32_of(block, 10))
        };
        let copy = usize::from(rank(places[1]) > rank(places[0]));
        let (at, size) = places[copy];
        let header = self.bytes[at..at + BLOCK_HEADER].to_vec();
        let bad = |detail: &str| damaged(at, "descriptor block", detail);
        let stored = u32_of(&header, 14) as usize;
        if !rank(places[copy]).0 || !(BLOCK_HEADER + BLOCK_FOOTER..=size).contains(&stored) {
            return Err(bad("is not usable"));
        }
        let expected = u32_of(&header, 6) as usize;
        let mut rest = nsf_core::decompress_cx_chain(
            &self.bytes[at + BLOCK_HEADER..at + stored - BLOCK_FOOTER],
            expected,
        )?;
        let count = |at: usize, len: usize| (u32_of(&header, at) as usize).checked_mul(len);
        let mut parts = Vec::new();
        for len in [
            count(38, RRV_ENTRY),
            count(26, NAME_ENTRY),
            count(30, 4),
            count(34, 1),
            count(42, 2),
        ] {
            let len = len.filter(|&n| n <= rest.len());
            let tail = rest.split_off(len.ok_or_else(|| bad("is too short"))?);
            parts.push(std::mem::replace(&mut rest, tail));
        }
        let mut parts = parts.into_iter();
        let mut next = || parts.next().unwrap_or_default();
        let block = Block {
            rrv: next(),
            entries: next(),
            sizes: next(),
            text: next(),
            table: next()
                .chunks_exact(2)
                .map(|b| u16_of(b, 0) as u16)
                .collect(),
            copy,
            header,
        };
        if !rest.is_empty() || block.len() != expected {
            return Err(bad("has unknown contents"));
        }
        Ok(block)
    }

    fn write_block(&mut self, mut block: Block) -> Result<()> {
        let (data, data_checksum) = block.compressed();
        let stored = BLOCK_HEADER + data.len() + BLOCK_FOOTER;
        let mut places = self.block_places()?;
        // A second version of this edit replaces the first.
        let target = self.block_copy.unwrap_or(1 - block.copy);
        if stored > places[target].1 {
            places = self.enlarge_block_places(places, block.len().max(stored), 1 - target)?;
        }
        self.block_copy = Some(target);

        let numbers = [
            (6, block.len()),
            (10, u32_of(&block.header, 10).wrapping_add(1) as usize),
            (14, stored),
            (26, block.entries.len() / NAME_ENTRY),
            (30, block.sizes.len() / 4),
            (34, block.text.len()),
            (38, block.rrv.len() / RRV_ENTRY),
            (42, block.table.len()),
            (BLOCK_CHECKSUM, 0),
        ];
        let header = &mut block.header;
        for (at, n) in numbers {
            put_u32(header, at, n as u32);
        }
        if let Some(time) = self.modified {
            put_time(header, 18, time);
        }
        let checksum = xor_words(header);
        put_u32(header, BLOCK_CHECKSUM, checksum);
        let mut footer = [0u8; BLOCK_FOOTER];
        footer[..8].copy_from_slice(&header[18..26]);
        put_u32(&mut footer, 8, data_checksum);
        let new = [&header[..], &data, &footer].concat();
        let at = places[target].0;
        self.bytes[at..at + stored].copy_from_slice(&new);
        Ok(())
    }

    /// Move both copies to larger places. The copy `keep` stays valid.
    fn enlarge_block_places(
        &mut self,
        old: [(usize, usize); 2],
        contents: usize,
        keep: usize,
    ) -> Result<[(usize, usize); 2]> {
        let size = (contents + BLOCK_HEADER + BLOCK_FOOTER).next_multiple_of(4096);
        let mut new = [(0, size); 2];
        for place in &mut new {
            place.0 = self.allocate(size)?;
        }
        let kept = old[keep].1.min(size);
        self.bytes
            .copy_within(old[keep].0..old[keep].0 + kept, new[keep].0);
        for (i, (at, size)) in new.into_iter().enumerate() {
            put_u32(&mut self.bytes, HEADER_BLOCKS + 8 * i, size as u32);
            put_u32(
                &mut self.bytes,
                HEADER_BLOCKS + 8 * i + 4,
                (at / PAGE) as u32,
            );
        }
        for (at, size) in old {
            self.release(at, size)?;
        }
        let places = u32_of(&self.bytes, HEADER_BLOCK_PLACES).wrapping_add(1);
        put_u32(&mut self.bytes, HEADER_BLOCK_PLACES, places);
        Ok(new)
    }

    /// Enter an RRV bucket into the block.
    pub(crate) fn add_rrv_descriptor(&mut self, descriptor: &[u8; RRV_ENTRY]) -> Result<()> {
        let mut block = self.read_block()?;
        block.rrv.extend_from_slice(descriptor);
        self.write_block(block)
    }

    /// Numbers of the names of these fields, and whether the name stands for the
    /// same type of value. New names are entered into the block.
    pub(crate) fn name_numbers(
        &mut self,
        fields: &[(&str, FieldKind)],
    ) -> Result<Vec<(u16, bool)>> {
        match fields.iter().find(|f| f.0.starts_with('$')) {
            Some((field, _)) => Err(refuse(field, "is reserved for Notes")),
            None => self.all_name_numbers(fields),
        }
    }

    /// Like [`Image::name_numbers`], but also for names of Notes itself.
    pub(crate) fn all_name_numbers(
        &mut self,
        fields: &[(&str, FieldKind)],
    ) -> Result<Vec<(u16, bool)>> {
        let fields: Vec<_> = fields.iter().map(|f| (f.0, type_word(f.1))).collect();
        self.typed_name_numbers(&fields)
    }

    /// Like [`Image::all_name_numbers`], with the type words of the values.
    pub(crate) fn typed_name_numbers(
        &mut self,
        fields: &[(&str, u16)],
    ) -> Result<Vec<(u16, bool)>> {
        let mut block = self.read_block()?;
        let mut names = block.names();
        let old = names.len();
        let mut folded: Vec<String> = names.iter().map(|n| fold(n)).collect();
        let mut numbers = Vec::new();
        let mut changed = false;
        for &(field, kind_word) in fields {
            let same = names.iter().position(|n| n == field);
            let wanted = fold(field);
            if let Some(i) = same.or_else(|| folded.iter().position(|n| *n == wanted)) {
                let at = NAME_ENTRY * i + 6;
                let mut word = u16_of(&block.entries, at);
                let number = u16::try_from(i).map_err(|_| unsupported("too many names"))?;
                if word == 0 && kind_word != 0 {
                    // So far, only the design has the name. The first value
                    // decides on the type; without one, formulas in Notes
                    // find the field empty.
                    word = kind_word.into();
                    block.entries[at..at + 2].copy_from_slice(&kind_word.to_le_bytes());
                    changed = true;
                }
                numbers.push((number, word == usize::from(kind_word)));
                continue;
            }
            let name = encode_name(field)?;
            if names.len() == old {
                // Before the first new one: is everything as expected?
                let table = hash_table(block.table.len(), &names)
                    .ok()
                    .filter(|_| !block.table.is_empty());
                if old == 0 && block.sizes.is_empty() {
                    // A database without any name has no block of text either.
                    block.sizes = vec![0; 4];
                }
                if block.sizes.len() != 4
                    || table
                        .as_ref()
                        .map_or(old >= HASHED_NAMES, |t| *t != block.table)
                {
                    return Err(unsupported("has an unknown structure"));
                }
            }
            if names.len() >= MAX_NAMES || block.text.len() + name.len() > MAX_TEXT {
                return Err(unsupported("has no room for more names"));
            }
            let mut entry = [0u8; NAME_ENTRY];
            put_u32(&mut entry, 0, block.text.len() as u32);
            entry[4..6].copy_from_slice(&(name.len() as u16).to_le_bytes());
            entry[6..8].copy_from_slice(&kind_word.to_le_bytes());
            block.entries.extend_from_slice(&entry);
            block.text.extend_from_slice(&name);
            numbers.push((names.len() as u16, true));
            names.push(field.to_owned());
            folded.push(wanted);
            // At most half of the table is in use.
            let count = names.len();
            if count >= HASHED_NAMES && 2 * count > block.table.len() {
                block.table = hash_table(next_prime(3 * count), &names)?;
            } else if !block.table.is_empty() {
                insert(&mut block.table, field, count as u16)?;
            }
        }
        if names.len() > old {
            let size = block.text.len() as u32;
            put_u32(&mut block.sizes, 0, size);
            changed = true;
        }
        if changed {
            self.write_block(block)?;
        }
        Ok(numbers)
    }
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

    #[test]
    fn hash_values_are_those_of_notes() {
        for (name, value) in [
            ("Form", 0xA5B0_3B86),
            ("$DesignerBuild", 0x157A_E963),
            ("$INFO", 0xEB38_3FDB),
            ("$Info", 0xEB38_3FDB),
        ] {
            assert_eq!(hash(name), value);
        }
        assert_eq!(hash("GRÖßE Ä"), hash("größe ä"));
        // Sizes Notes chose for this many names.
        for (count, size) in [(21, 67), (34, 103), (79, 239), (279, 839), (643, 1931)] {
            assert_eq!(next_prime(3 * count), size);
        }
    }

    #[test]
    fn tables_written_by_notes_can_be_rebuilt() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let block = Image::new(&db, None).unwrap().read_block().unwrap();
        let names = block.names();
        assert_eq!(
            db.bucket_descriptor_block().unwrap().unwrap().unk_names,
            names
        );
        assert_eq!(block.table.is_empty(), names.len() < HASHED_NAMES);
        assert_eq!(
            hash_table(
                block.table.len(),
                &names[..block.table.len().min(names.len())]
            )
            .unwrap(),
            block.table
        );
    }

    #[test]
    fn the_checksum_counts_every_segment_in_whole_words() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut remainders = std::collections::BTreeSet::new();
        for step in 0..12 {
            let count = if step == 0 { 3000 } else { 3 };
            let names: Vec<_> = (0..count).map(|i| format!("Feld_{step}_{i}")).collect();
            let fields: Vec<_> = names.iter().map(|n| (&n[..], FieldKind::Number)).collect();
            image.name_numbers(&fields).unwrap();

            let (data, _) = image.read_block().unwrap().compressed();
            let first = u32_of(&data, 0) as usize;
            assert!(data.len() > 4 + first, "more than one segment");
            remainders.insert(first % 4);
            crate::pages::check_descriptor_blocks(&image.bytes);
        }
        // A sum over all bytes in one go differs only for uneven segments.
        assert!(remainders.iter().any(|&r| r != 0), "{remainders:?}");
    }

    #[test]
    fn the_first_value_decides_on_the_type() {
        // Names that only the design has are without a type.
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let names = ["Subject", "Other", "Free"].map(|n| (n, 0));
        image.typed_name_numbers(&names).unwrap();
        let db = Database::open(&image.bytes).unwrap();
        let fields = [
            ("Subject", crate::FieldValue::Text("x")),
            ("Other", crate::FieldValue::Number(1.0)),
        ];
        let first = crate::create_document(&db, &fields, TIME).unwrap();
        let db = Database::open(&first.image).unwrap();
        let fields = [("Subject", crate::FieldValue::Number(2.0))];
        let second = crate::create_document(&db, &fields, TIME).unwrap();
        for image in [&first.image, &second.image] {
            crate::pages::check_descriptor_blocks(image);
            let db = Database::open(image).unwrap();
            let block = db.bucket_descriptor_block().unwrap().unwrap();
            let kind = |name| {
                let id = block.unk_names.iter().position(|n| n == name).unwrap();
                block.field_kind(id as u16)
            };
            assert_eq!(kind("Subject"), FieldKind::Text);
            assert_eq!(kind("Other"), FieldKind::Number);
            assert_eq!(kind("Free"), FieldKind::Unknown);
        }
    }

    #[test]
    fn many_new_names_move_the_block_and_keep_the_old_ones() {
        let seed = embedded_seed_bytes().unwrap();
        let db = Database::open(&seed).unwrap();
        let old = db.bucket_descriptor_block().unwrap().unwrap().unk_names;
        let new: Vec<String> = (0..6000).map(|i| format!("Größe{i}")).collect();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut numbers = Vec::new();
        for names in new.chunks(1500) {
            let fields: Vec<_> = names.iter().map(|n| (&n[..], FieldKind::Number)).collect();
            numbers.extend(image.name_numbers(&fields).unwrap());
        }
        let first = old.len() as u16;
        assert!(numbers.iter().zip(first..).all(|(n, i)| *n == (i, true)));
        // Known by now, in another spelling and with another type.
        let again = image.name_numbers(&[("GRÖßE7", FieldKind::Text)]).unwrap();
        assert_eq!(again, [(first + 7, false)]);

        let block = image.read_block().unwrap();
        assert!(2 * block.names().len() <= block.table.len());
        assert_eq!(
            hash_table(block.table.len(), &block.names()).unwrap(),
            block.table
        );
        let raw = image.finish().unwrap();
        assert_eq!(crate::pages::check_descriptor_blocks(&raw), 2);
        let after = Database::open(&raw).unwrap();
        let bdb = after.bucket_descriptor_block().unwrap().unwrap();
        assert_eq!(bdb.unk_names, [old, new].concat());
        assert_eq!(bdb.field_kind(first), FieldKind::Number);
        assert_eq!(
            after.enumerate_notes().unwrap().notes.len(),
            db.enumerate_notes().unwrap().notes.len()
        );
    }

    #[test]
    fn unusable_names_are_refused() {
        let db = Database::open(&embedded_seed_bytes().unwrap()).unwrap();
        let mut image = Image::new(&db, None).unwrap();
        let mut one = |name: &str| image.name_numbers(&[(name, FieldKind::Text)]);
        for name in ["", " a", "a\tb", "$Mine", "漢字", "a€", &"x".repeat(251)] {
            assert!(one(name).is_err(), "{name}");
        }
        assert!(one(&"x".repeat(250)).is_ok());
        assert!(one("Straße 1.a-b_").is_ok());
        let long: Vec<String> = (0..260).map(|i| format!("{i:0>250}")).collect();
        let fields: Vec<_> = long.iter().map(|n| (&n[..], FieldKind::Text)).collect();
        assert!(image.name_numbers(&fields).is_err());
    }
}

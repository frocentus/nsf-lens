//! Write the access control list of a database.
//!
//! The list is an object whose ID is in the file header. A note of its own
//! belongs to it; in databases saved by Notes this note holds a digest and the
//! signature of the user who saved the list. This crate has no ID file and
//! signs nothing, so it leaves both out.

use std::collections::HashSet;

use nsf_core::{
    encode_lmbcs, try_decode_lmbcs, AccessControlList, AccessLevel, Database, Error, Result,
    Timedate,
};

use crate::attach::{object_header, put_object, put_object_at, OBJECT_HEADER, OBJECT_KIND};
use crate::delete::{release_file, FREED_ENTRY};
use crate::design::insert_own_note;
use crate::edit::{
    advance_time, check_version, find_note, put_u32, store_in, u32_of, with_zone, Image,
};
use crate::record::Record;

/// ID of the object with the list.
const HEADER_LIST: usize = 0x188;
const HEADER_NOTE: usize = 0x160;
/// Options of the database. Notes enforces the list locally only if this bit
/// is set as well as the one in the list.
const HEADER_OPTIONS: usize = 0x2C4;
const OPTION_UNIFORM: u8 = 0x20;
const HEADER_DESIGN_TIME: usize = 0xAC;
const NOTE_CLASS: u16 = 0x8040;
const OBJECT_CLASS: u16 = 0x0040;

const LIST_HEADER: usize = 40;
const NAME_LEN: usize = 16;
/// Names of the five privileges of old versions; the roles follow them.
const PRIVILEGES: usize = 5;
const MAX_ROLES: usize = 75;
const BUCKETS: usize = 16;
const ENTRY_HEADER: usize = 20;
/// Longest list of Notes, in bytes. This is room for about 950 names.
const MAX_LIST: usize = 32_767;
/// Longest user name of Notes, in bytes.
const MAX_NAME: usize = 256;

/// Items of the note that vouch for the list. They do not fit a changed one.
const SIGNED: [&str; 2] = ["$ACLDigest", "$Signature"];
/// Parts of the header whose meaning is not known.
const UNKNOWN: [std::ops::Range<usize>; 2] = [22..26, 30..32];

/// Give a database this access control list instead of the one that it has.
///
/// To change a list, read it with [`Database::access_control_list`] first and
/// keep what should stay, such as its history. This function writes the list as it
/// is given; [`AccessControlList::record_changes`] adds the lines to the history.
///
/// Notes treats a database without a list as if everyone were a manager. At
/// least one entry, or the default, has to be a manager. The list has no
/// signature, and that of the former list is removed. It does not encrypt
/// anything: without `uniform` Notes ignores it for local files, and other
/// programs can always read them.
///
/// Returns an error if the present list cannot be read completely. Only ODS 55
/// can be written.
pub fn set_access_control_list(
    db: &Database,
    list: &AccessControlList,
    created: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "access control list")?;
    let mut data = encode(list)?;
    let created = with_zone(db, created);
    let [old, note] = [HEADER_LIST, HEADER_NOTE].map(|at| u32_of(db.bytes(), at));
    let before = db.access_control_list()?;
    let mut image = Image::new(db, Some(created))?;
    if before.is_some() {
        let object = db.object_record(old).unwrap_or_default();
        let former = object
            .get(OBJECT_HEADER..)
            .filter(|former| former.len() >= LIST_HEADER)
            .ok_or_else(|| refuse("the present one cannot be read"))?;
        for part in UNKNOWN {
            data[part.clone()].copy_from_slice(&former[part]);
        }
        release_file(&mut image, old)?;
    }
    let mut header = object_header(OBJECT_CLASS, OBJECT_HEADER + data.len());
    header[OBJECT_KIND] = 0x01;
    if before.is_some() {
        // Notes keeps the ID of the object as well.
        put_object_at(&mut image, old, FREED_ENTRY, &header, &data)?;
    } else {
        let object = put_object(&mut image, &header, &data)?;
        put_u32(&mut image.bytes, HEADER_LIST, object);
    }
    if note != 0 {
        let note = find_note(db, note, SIGNED[0])?;
        if note.header.note_class.0 != NOTE_CLASS {
            return Err(refuse("its note has another class"));
        }
        let mut record = Record::read(db, &note, SIGNED[0])?;
        record.take_items(&SIGNED);
        record.count_version(created);
        store_in(&mut image, &note, record)?;
    } else {
        let note = insert_own_note(&mut image, NOTE_CLASS, &[], created)?;
        put_u32(&mut image.bytes, HEADER_NOTE, note);
    }
    if list.uniform {
        image.bytes[HEADER_OPTIONS] |= OPTION_UNIFORM;
    } else {
        image.bytes[HEADER_OPTIONS] &= !OPTION_UNIFORM;
    }
    advance_time(&mut image.bytes, HEADER_DESIGN_TIME, created)?;
    image.finish()
}

fn refuse(detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "access control list",
        detail: detail.into(),
    }
}

fn encode_name(name: &str, what: &str, max: usize) -> Result<Vec<u8>> {
    let stored = encode_lmbcs(name);
    if name.trim() != name || name.is_empty() || name.chars().any(char::is_control) {
        return Err(refuse(format!("'{name}' is no name for {what}")));
    }
    if stored.len() > max {
        return Err(refuse(format!("'{name}' is longer than {max} bytes")));
    }
    if try_decode_lmbcs(&stored).as_deref() != Some(name) {
        return Err(refuse(format!(
            "'{name}' has characters Notes cannot store"
        )));
    }
    Ok(stored)
}

fn encode(list: &AccessControlList) -> Result<Vec<u8>> {
    let mut levels = list
        .entries
        .iter()
        .map(|e| e.level)
        .chain([list.default.level]);
    if !levels.any(|level| level == AccessLevel::Manager) {
        return Err(refuse("needs at least one manager"));
    }
    if list.roles.len() > MAX_ROLES {
        return Err(refuse(format!("has more than {MAX_ROLES} roles")));
    }
    let mut names = vec![0; PRIVILEGES * NAME_LEN];
    let mut seen = HashSet::new();
    for role in &list.roles {
        let stored = encode_name(role, "a role", NAME_LEN - 1)?;
        if role.contains(['[', ']']) {
            return Err(refuse(format!("role '{role}': leave out the brackets")));
        }
        if !seen.insert(role.to_lowercase()) {
            return Err(refuse(format!("role '{role}' is given twice")));
        }
        names.extend(&stored);
        names.resize(names.len().next_multiple_of(NAME_LEN), 0);
    }

    let mut history = Vec::new();
    for line in &list.history {
        let stored = encode_lmbcs(line);
        if line.contains('\0') || try_decode_lmbcs(&stored).as_deref() != Some(line) {
            return Err(refuse("a line of the history cannot be stored"));
        }
        history.extend(stored);
        history.push(0);
    }
    if history.len() > MAX_LIST {
        return Err(refuse(format!("is longer than {MAX_LIST} bytes")));
    }

    let start = (LIST_HEADER + history.len()).next_multiple_of(2);
    let table = start + names.len();
    let first = table + 2 * BUCKETS;
    let mut out = vec![0; LIST_HEADER];
    out.extend(&history);
    out.resize(start, 0);
    out.extend(names);
    out.resize(first, 0);
    if list.default.name != AccessControlList::DEFAULT {
        return Err(refuse("the default has another name"));
    }
    let mut seen = HashSet::new();
    for (i, entry) in std::iter::once(&list.default)
        .chain(&list.entries)
        .enumerate()
    {
        let at = out.len();
        let stored = encode_name(&entry.name, "an entry", MAX_NAME)?;
        if entry.name.contains('/') && !entry.name.contains('=') {
            let detail = "a hierarchical name needs the form CN=.../O=...";
            return Err(refuse(format!("'{}': {detail}", entry.name)));
        }
        if !seen.insert(entry.name.to_lowercase()) {
            return Err(refuse(format!("'{}' is given twice", entry.name)));
        }
        let mut header = [0; ENTRY_HEADER];
        header[2..4].copy_from_slice(b"EA");
        header[4] = entry.level as u8;
        for role in &entry.roles {
            let number = list.roles.iter().position(|r| r == role);
            let number = number
                .ok_or_else(|| refuse(format!("'{}' has unknown role '{role}'", entry.name)))?;
            let bit = PRIVILEGES + number;
            header[6 + bit / 8] |= 1 << (bit % 8);
        }
        header[16..18].copy_from_slice(&entry.flags().to_le_bytes());
        header[18..20].copy_from_slice(&(stored.len() as u16).to_le_bytes());
        // The table leads to all entries but the first, the default. The newest
        // one of a bucket leads to the others.
        if i > 0 {
            let sum: usize = stored.iter().take(8).map(|&b| usize::from(b)).sum();
            let bucket = table + 2 * (sum % BUCKETS);
            header[..2].copy_from_slice(&out[bucket..bucket + 2]);
            out[bucket..bucket + 2].copy_from_slice(&(at as u16).to_le_bytes());
        }
        out.extend(header);
        out.extend(stored);
        out.push(0);
        out.resize(out.len().next_multiple_of(2), 0);
        if out.len() > MAX_LIST {
            return Err(refuse(format!("is longer than {MAX_LIST} bytes")));
        }
    }

    let lowest = list.entries.iter().map(|e| e.level);
    let lowest = lowest.fold(list.default.level, AccessLevel::min);
    let (flags, web) = list.stored_flags();
    out[..4].copy_from_slice(b"CA\x02\0");
    for (at, value) in [
        (4, out.len()),
        (6, list.entries.len() + 1),
        (8, lowest as usize),
        (12, PRIVILEGES + list.roles.len()),
        (14, start),
        (16, BUCKETS),
        (18, table),
        (20, first),
        (26, LIST_HEADER), // place of the history
        (28, 4 | usize::from(flags)),
        (32, 4 | usize::from(web) << 8),
        (34, LIST_HEADER),
        (36, history.len()),
        (38, list.history.len()),
    ] {
        out[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_document, FieldValue};
    use nsf_core::{AclEntry, EntryKind};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn list(entries: Vec<AclEntry>) -> AccessControlList {
        let mut list = AccessControlList::new(AccessLevel::None);
        list.entries = entries;
        list.roles = vec!["Lesen".into(), "Pflege".into()];
        list
    }

    fn word(b: &[u8], at: usize) -> usize {
        usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
    }

    #[test]
    fn a_list_with_one_entry_is_the_one_notes_writes() {
        let only = AccessControlList::new(AccessLevel::Manager);
        let mut expected = vec![0; 182];
        for (at, bytes) in [
            (
                0,
                &b"CA\x02\0\xB6\0\x01\0\x06\0\0\0\x05\0\x28\0\x10\0\x78\0\x98\0"[..],
            ),
            (26, b"\x28\0\x04\0\0\0\x04\x04\x28\0"),
            (154, b"EA\x06\0"),
            (170, b"\x09\0-Default-\0"),
        ] {
            expected[at..at + bytes.len()].copy_from_slice(bytes);
        }
        assert_eq!(encode(&only).unwrap(), expected);
    }

    #[test]
    fn the_table_leads_to_every_entry() {
        // Buckets as Notes assigned them; only the first eight bytes count.
        let known = [
            ("Anonymous", 6),
            ("Redakteure", 5),
            ("CN=A/OU=X/O=B", 15),
            ("OtherDomainServers", 2),
            ("LocalDomainServers", 11),
            ("CN=Server1/O=Firma", 3),
            ("M\u{fc}ller", 13),
            ("Leser", 11),
        ];
        let mut entries: Vec<_> = known
            .iter()
            .map(|k| AclEntry::new(k.0, AccessLevel::Manager, EntryKind::Person))
            .collect();
        entries[0].roles = vec!["Pflege".into()];
        entries[1].roles = vec!["Lesen".into(), "Pflege".into()];
        entries[2].may_delete = false;
        entries[2].may_replicate = false;
        let data = encode(&list(entries)).unwrap();
        assert_eq!(word(&data, 4), data.len());
        let mut found = 0;
        for bucket in 0..BUCKETS {
            let mut at = word(&data, word(&data, 18) + 2 * bucket);
            while at != 0 {
                let name = &data[at + 20..at + 20 + word(&data, at + 18)];
                let name = try_decode_lmbcs(name).unwrap();
                let place = known.iter().position(|k| k.0 == name).unwrap();
                assert_eq!(known[place].1, bucket, "{name}");
                assert_eq!(data[at + 6], [0x40, 0x60, 0][place.min(2)]);
                let flags = [0x20, 0x20, 0x1024, 0x20][place.min(3)];
                assert_eq!(word(&data, at + 16), flags);
                found += 1;
                at = word(&data, at);
            }
        }
        assert_eq!(found, known.len());
    }

    #[test]
    fn a_new_database_gets_a_list() {
        let raw = create_database("Access", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let manager = AclEntry::new(
            "CN=Jane Doe/O=Acme",
            AccessLevel::Manager,
            EntryKind::Person,
        );
        let mut list = list(vec![manager]);
        assert_eq!(raw[HEADER_OPTIONS] & OPTION_UNIFORM, 0);
        list.uniform = true;
        let raw = set_access_control_list(&db, &list, TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        assert_eq!(raw[HEADER_OPTIONS] & OPTION_UNIFORM, OPTION_UNIFORM);
        let object = db.object_record(u32_of(&raw, HEADER_LIST)).unwrap();
        assert_eq!(object[OBJECT_HEADER..], encode(&list).unwrap());
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.header.note_class.0 == NOTE_CLASS);
        assert_eq!(note.unwrap().rrv_identifier, u32_of(&raw, HEADER_NOTE));
        assert_eq!(db.access_control_list().unwrap(), Some(list));
        create_document(&db, &[("Form", FieldValue::Text("Memo"))], TIME).unwrap();
    }

    #[test]
    fn everything_in_a_list_can_be_read_again() {
        let mut all = AclEntry::new("CN=Srv/O=X", AccessLevel::Author, EntryKind::ServerGroup);
        all.roles = vec!["Pflege".into()];
        all.may_create = false;
        all.may_create_personal_agents = true;
        all.may_create_shared_folders = true;
        all.may_write_public = true;
        all.is_administration_server = true;
        all.changes_names = true;
        let mut list = list(vec![
            all,
            AclEntry::new("Zeta", AccessLevel::Manager, EntryKind::MixedGroup),
            AclEntry::new("Alpha", AccessLevel::Reader, EntryKind::PersonGroup),
        ]);
        list.default.may_read_public = true;
        list.web = AccessLevel::None;
        list.uniform = true;
        list.history = vec!["M\u{fc}ller changed Alpha".into(), "Alpha added".into()];
        let data = encode(&list).unwrap();
        assert_eq!(AccessControlList::parse(&data), Ok(list));
        assert_eq!((word(&data, 28), data[33]), (0x4005, 0x80));
        for len in 0..data.len() {
            assert!(AccessControlList::parse(&data[..len]).is_err());
        }
        for at in 0..data.len() {
            for bit in 0..8 {
                let mut data = data.clone();
                data[at] ^= 1 << bit;
                let _ = AccessControlList::parse(&data);
            }
        }
    }

    #[test]
    fn a_list_is_replaced_in_its_place() {
        let raw = create_database("Access", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let manager = AclEntry::new("Alpha", AccessLevel::Manager, EntryKind::Person);
        let mut list = list(vec![manager.clone()]);
        list.uniform = true;
        let first = set_access_control_list(&db, &list, TIME).unwrap();
        let db = Database::open(&first).unwrap();
        for i in 0..200 {
            let mut entry = manager.clone();
            entry.name = format!("Person {i}");
            list.entries.push(entry);
        }
        list.uniform = false;
        let later = Timedate {
            inner_0: TIME.inner_0 + 100,
            ..TIME
        };
        let second = set_access_control_list(&db, &list, later).unwrap();
        for place in [HEADER_LIST, HEADER_NOTE] {
            assert_eq!(u32_of(&first, place), u32_of(&second, place));
        }
        assert_eq!(second[HEADER_OPTIONS] & OPTION_UNIFORM, 0);
        let db = Database::open(&second).unwrap();
        assert_eq!(db.access_control_list().unwrap(), Some(list));
        let notes = db.enumerate_notes().unwrap().notes;
        let is_list = |n: &&nsf_core::ResolvedNote| n.header.note_class.0 == NOTE_CLASS;
        assert_eq!(notes.iter().filter(is_list).count(), 1);
    }

    #[test]
    fn unusable_lists_are_refused() {
        let entry = |name: &str| AclEntry::new(name, AccessLevel::Manager, EntryKind::Person);
        let mut unknown_role = entry("A");
        unknown_role.roles = vec!["Admin".into()];
        let mut reader = entry("A");
        reader.level = AccessLevel::Reader;
        for (entries, reason) in [
            (vec![], "manager"),
            (vec![reader], "manager"),
            (vec![unknown_role], "unknown role"),
            (vec![entry("A"), entry("a")], "twice"),
            (vec![entry("A"), entry("-default-")], "twice"),
            (vec![entry("Jane Doe/Acme")], "CN="),
            (vec![entry("")], "no name"),
            (vec![entry(" A")], "no name"),
            (vec![entry(&"x".repeat(257))], "longer"),
            (
                (0..2000).map(|i| entry(&format!("Person {i}"))).collect(),
                "longer",
            ),
        ] {
            let error = encode(&list(entries)).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
        for roles in [
            vec!["[Admin]"],
            vec!["A", "a"],
            vec!["sixteen letters."],
            vec![""],
        ] {
            let mut list = list(vec![entry("A")]);
            list.roles = roles.into_iter().map(String::from).collect();
            assert!(encode(&list).is_err());
        }
    }
}

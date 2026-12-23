//! Write the access control list of a database that has none.
//!
//! The list is an object whose ID is in the file header. A note of its own
//! belongs to it; in databases saved by Notes this note holds a digest and the
//! signature of the user who saved the list. This crate has no ID file and
//! signs nothing, so it leaves both out.

use std::collections::HashSet;

use nsf_core::{encode_lmbcs, try_decode_lmbcs, Database, Error, Result, Timedate};

use crate::attach::{object_header, put_object, OBJECT_HEADER, OBJECT_KIND};
use crate::design::insert_own_note;
use crate::edit::{advance_time, check_version, put_u32, u32_of, with_zone, Image};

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

const DEFAULT: &str = "-Default-";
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

const NO_CREATE: u16 = 0x0001;
const NO_DELETE: u16 = 0x0004;
const NO_REPLICATE: u16 = 0x1000;

/// What someone may do in a database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccessLevel {
    None,
    Depositor,
    Reader,
    Author,
    Editor,
    Designer,
    Manager,
}

/// Whom an entry of the access control list stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Unspecified,
    Person,
    Server,
    MixedGroup,
    PersonGroup,
    ServerGroup,
}

impl EntryKind {
    fn flags(self) -> u16 {
        match self {
            Self::Unspecified => 0,
            Self::Person => 0x20,
            Self::Server => 0x02,
            Self::MixedGroup => 0x40,
            Self::PersonGroup => 0x60,
            Self::ServerGroup => 0x42,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AclEntry {
    /// Hierarchical names in the canonical form, such as `CN=Jane Doe/O=Acme`.
    pub name: String,
    pub level: AccessLevel,
    pub kind: EntryKind,
    /// Names from [`AccessControlList::roles`].
    pub roles: Vec<String>,
    /// Matters for authors only.
    pub may_create: bool,
    pub may_delete: bool,
    pub may_replicate: bool,
}

impl AclEntry {
    /// An entry without roles and without restrictions within its level.
    pub fn new(name: impl Into<String>, level: AccessLevel, kind: EntryKind) -> Self {
        Self {
            name: name.into(),
            level,
            kind,
            roles: Vec::new(),
            may_create: true,
            may_delete: true,
            may_replicate: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessControlList {
    /// Access of everyone who has no entry (`-Default-`).
    pub default: AccessLevel,
    pub entries: Vec<AclEntry>,
    /// Without brackets.
    pub roles: Vec<String>,
    /// Enforce a consistent list across all replicas. Notes then also applies it
    /// to local databases.
    pub uniform: bool,
}

/// Give a database without an access control list this one.
///
/// Notes treats a database without a list as if everyone were a manager. At
/// least one entry, or the default, has to be a manager. The list has no
/// signature. It does not encrypt anything: without `uniform` Notes ignores it
/// for local files, and other programs can always read them.
///
/// Returns an error if the database already has a list. Only ODS 55 can be
/// written.
pub fn set_access_control_list(
    db: &Database,
    list: &AccessControlList,
    created: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "access control list")?;
    if [HEADER_LIST, HEADER_NOTE].map(|at| u32_of(db.bytes(), at)) != [0, 0] {
        return Err(refuse("the database already has one"));
    }
    let data = encode(list)?;
    let created = with_zone(db, created);
    let mut image = Image::new(db, Some(created))?;
    let mut header = object_header(OBJECT_CLASS, OBJECT_HEADER + data.len());
    header[OBJECT_KIND] = 0x01;
    let object = put_object(&mut image, &header, &data)?;
    put_u32(&mut image.bytes, HEADER_LIST, object);
    let note = insert_own_note(&mut image, NOTE_CLASS, &[], created)?;
    put_u32(&mut image.bytes, HEADER_NOTE, note);
    if list.uniform {
        image.bytes[HEADER_OPTIONS] |= OPTION_UNIFORM;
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
    let mut levels = list.entries.iter().map(|e| e.level).chain([list.default]);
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

    let table = LIST_HEADER + names.len();
    let first = table + 2 * BUCKETS;
    let mut out = vec![0; LIST_HEADER];
    out.extend(names);
    out.resize(first, 0);
    let default = AclEntry::new(DEFAULT, list.default, EntryKind::Unspecified);
    let mut seen = HashSet::new();
    for (i, entry) in std::iter::once(&default).chain(&list.entries).enumerate() {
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
        let flags = entry.kind.flags()
            | if entry.may_create { 0 } else { NO_CREATE }
            | if entry.may_delete { 0 } else { NO_DELETE }
            | if entry.may_replicate { 0 } else { NO_REPLICATE };
        header[16..18].copy_from_slice(&flags.to_le_bytes());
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
    let lowest = lowest.fold(list.default, AccessLevel::min);
    out[..4].copy_from_slice(b"CA\x02\0");
    for (at, value) in [
        (4, out.len()),
        (6, list.entries.len() + 1),
        (8, lowest as usize),
        (12, PRIVILEGES + list.roles.len()),
        (14, LIST_HEADER),
        (16, BUCKETS),
        (18, table),
        (20, first),
        (26, LIST_HEADER), // place of the empty history
        (28, 4 | usize::from(list.uniform)),
        (32, 0x0404), // highest access with a password from the web: editor
        (34, LIST_HEADER),
    ] {
        out[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_document, FieldValue};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };

    fn list(entries: Vec<AclEntry>) -> AccessControlList {
        AccessControlList {
            default: AccessLevel::None,
            entries,
            roles: vec!["Lesen".into(), "Pflege".into()],
            uniform: false,
        }
    }

    fn word(b: &[u8], at: usize) -> usize {
        usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
    }

    #[test]
    fn a_list_with_one_entry_is_the_one_notes_writes() {
        let only = AccessControlList {
            default: AccessLevel::Manager,
            entries: Vec::new(),
            roles: Vec::new(),
            uniform: false,
        };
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
    fn a_new_database_gets_a_list_once() {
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
        assert!(set_access_control_list(&db, &list, TIME).is_err());
        create_document(&db, &[("Form", FieldValue::Text("Memo"))], TIME).unwrap();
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

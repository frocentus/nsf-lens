//! The access control list of a database.
//!
//! It is an object of its own, whose ID is in the file header.

use crate::formula::abbreviate;
use crate::{decode_lmbcs, Database, DateOrder, Error, Locale, Result, Settings};

/// ID of the object with the list, in the file header.
const HEADER_LIST: usize = 0x188;
const SIGNATURE: &[u8] = b"CA\x02\0";
const ENTRY_SIGNATURE: &[u8] = b"EA";
const LIST_HEADER: usize = 40;
/// Notes keeps no more lines of the history.
const MAX_HISTORY: usize = 20;
const ENTRY_HEADER: usize = 20;
const NAME_LEN: usize = 16;
/// Names of the privileges of old versions; the roles follow them.
const PRIVILEGES: usize = 5;
/// Room for privileges and roles in an entry.
const MAX_NAMES: usize = 80;

const UNIFORM: u16 = 0x0001;
const NAMES_CHANGED: u16 = 0x4000;
const NO_WEB_ACCESS: u8 = 0x80;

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

impl AccessLevel {
    const ALL: [Self; 7] = [
        Self::None,
        Self::Depositor,
        Self::Reader,
        Self::Author,
        Self::Editor,
        Self::Designer,
        Self::Manager,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Depositor => "depositor",
            Self::Reader => "reader",
            Self::Author => "author",
            Self::Editor => "editor",
            Self::Designer => "designer",
            Self::Manager => "manager",
        }
    }

    /// The level with this [label](Self::label).
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.label() == label)
    }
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
    const ALL: [Self; 6] = [
        Self::Unspecified,
        Self::Person,
        Self::Server,
        Self::MixedGroup,
        Self::PersonGroup,
        Self::ServerGroup,
    ];
    const MASK: u16 = 0x62;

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

    pub fn label(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Person => "person",
            Self::Server => "server",
            Self::MixedGroup => "mixed",
            Self::PersonGroup => "persons",
            Self::ServerGroup => "servers",
        }
    }

    /// The kind with this [label](Self::label).
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.label() == label)
    }
}

/// Someone in the access control list, with the rights as they are stored. Notes
/// also takes the level into account: an editor can always create documents, and
/// a reader never.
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
    pub may_create_personal_agents: bool,
    pub may_create_personal_folders: bool,
    pub may_create_shared_folders: bool,
    /// Agents in LotusScript or Java.
    pub may_create_scripts: bool,
    pub may_read_public: bool,
    pub may_write_public: bool,
    pub is_administration_server: bool,
    /// The administration server also changes names in fields for readers and
    /// authors.
    pub changes_names: bool,
}

/// The right of an entry that a bit gives, or takes away if the second value is
/// `false`.
type Right = (u16, bool, fn(&mut AclEntry) -> &mut bool);

const RIGHTS: [Right; 11] = [
    (0x0001, false, |e| &mut e.may_create),
    (0x0004, false, |e| &mut e.may_delete),
    (0x0008, true, |e| &mut e.may_create_personal_agents),
    (0x0010, true, |e| &mut e.may_create_personal_folders),
    (0x0080, true, |e| &mut e.may_create_shared_folders),
    (0x0100, true, |e| &mut e.may_create_scripts),
    (0x0200, true, |e| &mut e.may_read_public),
    (0x0400, true, |e| &mut e.may_write_public),
    (0x1000, false, |e| &mut e.may_replicate),
    (0x4000, true, |e| &mut e.changes_names),
    (0x8000, true, |e| &mut e.is_administration_server),
];

impl AclEntry {
    /// Is everything the same, whatever the order of the roles?
    fn is_like(&self, other: &Self) -> bool {
        let sorted = |entry: &Self| {
            let mut entry = entry.clone();
            entry.roles.sort();
            entry
        };
        sorted(self) == sorted(other)
    }

    /// An entry without roles that may create, delete and replicate documents
    /// if its level allows that, but has no additional rights.
    pub fn new(name: impl Into<String>, level: AccessLevel, kind: EntryKind) -> Self {
        Self {
            name: name.into(),
            level,
            kind,
            roles: Vec::new(),
            may_create: true,
            may_delete: true,
            may_replicate: true,
            may_create_personal_agents: false,
            may_create_personal_folders: false,
            may_create_shared_folders: false,
            may_create_scripts: false,
            may_read_public: false,
            may_write_public: false,
            is_administration_server: false,
            changes_names: false,
        }
    }

    /// Kind and rights as they are stored in the list.
    pub fn flags(&self) -> u16 {
        let mut entry = self.clone();
        let rights = RIGHTS
            .iter()
            .filter(|(_, gives, right)| *right(&mut entry) == *gives);
        rights.fold(self.kind.flags(), |flags, (bit, _, _)| flags | bit)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessControlList {
    /// Access of everyone who has no entry. Its name is [`Self::DEFAULT`].
    pub default: AclEntry,
    pub entries: Vec<AclEntry>,
    /// Without brackets.
    pub roles: Vec<String>,
    /// Enforce a consistent list across all replicas. Notes then also applies it
    /// to local databases.
    pub uniform: bool,
    /// The highest access from the web with name and password.
    pub web: AccessLevel,
    /// Lines that Notes writes when the list is changed, the newest first.
    pub history: Vec<String>,
}

impl AccessControlList {
    pub const DEFAULT: &'static str = "-Default-";

    /// A list without entries, in which everyone has this access.
    pub fn new(default: AccessLevel) -> Self {
        Self {
            default: AclEntry::new(Self::DEFAULT, default, EntryKind::Unspecified),
            entries: Vec::new(),
            roles: Vec::new(),
            uniform: false,
            web: AccessLevel::Editor,
            history: Vec::new(),
        }
    }

    /// Add the lines to the history that Notes writes for the changes since
    /// `before`: one for each role and each entry that was added, changed or
    /// deleted. There is none for `uniform` and `web`.
    ///
    /// The lines have the name and the moment of the settings. Notes writes the
    /// day in front of the month or behind it; it is not known what it does if
    /// the year comes first.
    pub fn record_changes(&mut self, before: &Self, settings: &Settings) -> Result<()> {
        if settings.locale.date_order == DateOrder::YearMonthDay {
            return Err(Error::Unsupported {
                what: "access control list",
                detail: "history with the year in front of the month".into(),
            });
        }
        let gone = before.roles.iter().filter(|r| !self.roles.contains(r));
        let added = self.roles.iter().filter(|r| !before.roles.contains(r));
        let mut changes: Vec<String> = gone.map(|role| format!("deleted role {role}")).collect();
        changes.extend(added.map(|role| format!("updated role {role}")));

        let all = |list: &'_ Self| -> Vec<AclEntry> {
            std::iter::once(&list.default)
                .chain(&list.entries)
                .cloned()
                .collect()
        };
        let (old, new) = (all(before), all(self));
        let same_name = |a: &AclEntry, b: &AclEntry| a.name.to_lowercase() == b.name.to_lowercase();
        let entry =
            |action: &str, entry: &AclEntry| format!("{action} {}", abbreviate(&entry.name));
        for former in &old {
            if !new.iter().any(|e| same_name(e, former)) {
                changes.push(entry("deleted", former));
            }
        }
        for present in &new {
            match old.iter().find(|e| same_name(e, present)) {
                None => changes.push(entry("added", present)),
                Some(former) if !former.is_like(present) => {
                    changes.push(entry("updated", present));
                }
                Some(_) => {}
            }
        }
        if changes.is_empty() {
            return Ok(());
        }
        // Whatever the regional settings are, but for the order.
        let locale = Locale {
            date_separator: '/',
            time_separator: ':',
            clock_24: false,
            ..settings.locale.clone()
        };
        let time = locale.time(settings.now);
        let user = abbreviate(&settings.user_name);
        let lines = changes
            .iter()
            .rev()
            .map(|change| format!("{time} {user} {change}"));
        self.history.splice(..0, lines);
        self.history.truncate(MAX_HISTORY);
        Ok(())
    }

    /// The list as it is stored in the object, without the object's header.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let len = data
            .get(4..6)
            .map_or(0, |b| usize::from(b[0]) | usize::from(b[1]) << 8);
        let data = data
            .get(..len)
            .filter(|d| d.len() >= LIST_HEADER && d.starts_with(SIGNATURE))
            .ok_or_else(|| damaged(0, "header", "unknown or incomplete"))?;
        let word = |at: usize| {
            let bytes = data.get(at..at + 2);
            let bytes = bytes.ok_or_else(|| damaged(at, "offset", "leads out of the list"))?;
            Ok(usize::from(bytes[0]) | usize::from(bytes[1]) << 8)
        };

        let count = word(12)?;
        let start = word(14)?;
        let names = data
            .get(start..start + count * NAME_LEN)
            .filter(|_| (PRIVILEGES..=MAX_NAMES).contains(&count))
            .ok_or_else(|| damaged(12, "roles", "incomplete"))?;
        let mut names = names.chunks(NAME_LEN).map(text);
        // No database with such names was available.
        if names.by_ref().take(PRIVILEGES).any(|name| !name.is_empty()) {
            return Err(unsupported("privileges of an old version"));
        }
        let mut roles: Vec<String> = names.collect();

        // The default is the first entry, the table leads to all others.
        let mut places = vec![word(20)?];
        let (buckets, table) = (word(16)?, word(18)?);
        for bucket in 0..buckets {
            let mut at = word(table + 2 * bucket)?;
            while at != 0 {
                if places.len() > data.len() / ENTRY_HEADER {
                    return Err(damaged(at, "entry", "is linked several times"));
                }
                places.push(at);
                at = word(at)?;
            }
        }
        if places.len() != word(6)? {
            return Err(damaged(6, "entries", "their number is wrong"));
        }
        places.sort_unstable();
        let entries = places.iter().map(|&at| entry(data, at, &roles));
        let mut entries = entries.collect::<Result<Vec<_>>>()?;
        // A removed role leaves its place without a name.
        roles.retain(|role| !role.is_empty());
        if entries[0].name != Self::DEFAULT {
            return Err(damaged(places[0], "default", "is not the first entry"));
        }

        let flags = word(28)? as u16;
        let web = match data[33] {
            0 => AccessLevel::Editor,
            NO_WEB_ACCESS => AccessLevel::None,
            level => level_of(33, u16::from(level))?,
        };
        let (history, len) = (word(26)?, word(36)?);
        let history = data
            .get(history..history + len)
            .ok_or_else(|| damaged(26, "history", "incomplete"))?;
        let mut history: Vec<String> = history.split(|&b| b == 0).map(decode_lmbcs).collect();
        if history.last().is_some_and(String::is_empty) {
            history.pop();
        }
        Ok(Self {
            default: entries.remove(0),
            entries,
            roles,
            uniform: flags & UNIFORM != 0,
            web,
            history,
        })
    }

    /// Bits of the list that follow from its contents, and the highest access
    /// from the web as it is stored.
    pub fn stored_flags(&self) -> (u16, u8) {
        let entries = || self.entries.iter().chain([&self.default]);
        let names = entries().any(|e| e.changes_names);
        let mut flags = 0;
        if self.uniform {
            flags |= UNIFORM;
        }
        if names {
            flags |= NAMES_CHANGED;
        }
        let web = match self.web {
            AccessLevel::None => NO_WEB_ACCESS,
            level => level as u8,
        };
        (flags, web)
    }
}

impl Database {
    /// The access control list, or `None` if the database has none. Notes treats
    /// everyone as a manager then.
    pub fn access_control_list(&self) -> Result<Option<AccessControlList>> {
        let id = self.bytes().get(HEADER_LIST..HEADER_LIST + 4);
        let id = id.map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if id == 0 {
            return Ok(None);
        }
        let Some(data) = self.object_content(id) else {
            // Encrypted databases have a better message.
            self.enumerate_notes()?;
            return Err(damaged(HEADER_LIST, "object", "missing or damaged"));
        };
        AccessControlList::parse(data).map(Some)
    }
}

fn entry(data: &[u8], at: usize, roles: &[String]) -> Result<AclEntry> {
    let header = data
        .get(at..at + ENTRY_HEADER)
        .filter(|h| h[2..4] == *ENTRY_SIGNATURE)
        .ok_or_else(|| damaged(at, "entry", "unknown or incomplete"))?;
    let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let name = at + ENTRY_HEADER;
    let name = data
        .get(name..name + usize::from(word(18)))
        .ok_or_else(|| damaged(at, "entry", "its name is incomplete"))?;
    let flags = word(16);
    let mut kinds = EntryKind::ALL.into_iter();
    let kind = kinds
        .find(|kind| kind.flags() == flags & EntryKind::MASK)
        .ok_or_else(|| unsupported(format!("entry with the flags {flags:04X}")))?;
    let mut entry = AclEntry::new(decode_lmbcs(name), level_of(at, word(4))?, kind);
    let mut known = EntryKind::MASK;
    for (bit, gives, right) in RIGHTS {
        *right(&mut entry) = (flags & bit != 0) == gives;
        known |= bit;
    }
    if flags & !known != 0 {
        return Err(unsupported(format!("entry with the flags {flags:04X}")));
    }
    for bit in (0..MAX_NAMES).filter(|bit| header[6 + bit / 8] & 1 << (bit % 8) != 0) {
        let role = bit.checked_sub(PRIVILEGES).and_then(|i| roles.get(i));
        let role = role.ok_or_else(|| damaged(at, "entry", "has an unknown role"))?;
        if !role.is_empty() {
            entry.roles.push(role.clone());
        }
    }
    Ok(entry)
}

fn level_of(at: usize, stored: u16) -> Result<AccessLevel> {
    let level = AccessLevel::ALL.get(usize::from(stored)).copied();
    level.ok_or_else(|| damaged(at, "level", format!("unknown: {stored}")))
}

fn text(name: &[u8]) -> String {
    decode_lmbcs(name.split(|&b| b == 0).next().unwrap_or_default())
}

fn damaged(at: usize, field: &'static str, detail: impl Into<String>) -> Error {
    Error::BadField {
        structure: "access control list",
        offset: at as u64,
        field,
        detail: detail.into(),
    }
}

fn unsupported(detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "access control list",
        detail: detail.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timedate;

    fn settings(locale: Locale) -> Settings {
        Settings {
            locale,
            now: Timedate::from_iso8601("2026-12-24T14:05:09Z").unwrap(),
            user_name: "CN=Jane Doe/O=Acme".into(),
        }
    }

    fn entry(name: &str) -> AclEntry {
        AclEntry::new(name, AccessLevel::Editor, EntryKind::Person)
    }

    #[test]
    fn changes_are_in_the_history() {
        let mut before = AccessControlList::new(AccessLevel::Manager);
        before.entries = ["CN=A/O=X", "B", "C"].map(entry).to_vec();
        before.roles = vec!["Old".into(), "Kept".into()];
        before.entries[2].roles = before.roles.clone();
        before.history = vec!["first".into()];
        let mut list = before.clone();
        list.uniform = true;
        list.web = AccessLevel::Reader;
        list.entries[2].roles.reverse();
        list.record_changes(&before, &settings(Locale::german()))
            .unwrap();
        assert_eq!(list.history, ["first"]);

        list.default.level = AccessLevel::Reader;
        list.entries[0].level = AccessLevel::Author;
        list.entries[1] = entry("CN=D/OU=Y/O=X");
        list.entries[2].roles = vec!["Kept".into()];
        list.roles = vec!["Kept".into(), "New".into()];
        list.record_changes(&before, &settings(Locale::german()))
            .unwrap();
        let start = "24/12/2026 03:05:09 PM Jane Doe/Acme ";
        let changes: Vec<_> = list
            .history
            .iter()
            .map(|line| line.trim_start_matches(start))
            .collect();
        let expected = [
            "updated C",
            "added D/Y/X",
            "updated A/X",
            "updated -Default-",
            "deleted B",
            "updated role New",
            "deleted role Old",
            "first",
        ];
        assert_eq!(changes, expected);
        assert!(list.history[0].starts_with(start));
    }

    #[test]
    fn the_history_has_twenty_lines() {
        let before = AccessControlList::new(AccessLevel::Manager);
        let mut list = before.clone();
        list.history = vec!["old".into(); 15];
        list.entries = (0..9).map(|i| entry(&i.to_string())).collect();
        list.record_changes(&before, &settings(Locale::us()))
            .unwrap();
        assert_eq!(list.history.len(), 20);
        assert!(
            list.history[0].starts_with("12/24/2026 "),
            "{}",
            list.history[0]
        );
        assert!(list.history[0].ends_with(" Jane Doe/Acme added 8"));
        assert_eq!(list.history[9], "old");
    }
}

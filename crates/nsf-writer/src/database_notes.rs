//! Settings of a database that are in notes of their own: the rules for replication, and what
//! is archived.

use nsf_core::{
    encode_lmbcs, profile_key, ArchiveCriteria, ArchiveField, ArchiveSettings, Database,
    DatabaseProperties, Formula, Locale, NoteClass, ReplicationRule, ResolvedNote, Result,
    Timedate,
};

use crate::create::{store_new, Parents, Place};
use crate::delete::LOG_DELETED;
use crate::design::{add_own_items, insert_known_note, OwnItem, HEADER_DESIGN_TIMES, LOG_DESIGN};
use crate::edit::{mark_time, refuse, store_in, Image, HEADER_DOCUMENT_TIME};
use crate::index::{invalidate_names, IdIndex};
use crate::record::Record;

const TYPE_TEXT: u16 = 0x0500;
const TYPE_TEXT_LIST: u16 = 0x0501;
const TYPE_NUMBER: u16 = 0x0300;
const TYPE_TIME: u16 = 0x0400;
const TYPE_FORMULA: u16 = 0x0600;
const SUMMARY: u16 = 0x0004;
/// Such a field belongs to the signature, if there is one.
const SIGNED: u16 = 0x0001;
const RULE: u16 = NoteClass::REPLFORMULA;
/// Stands for all computers.
const ANY: &str = "-";
/// Flags in the file header. Without this one, replication ignores all rules. Notes sets it with the
/// first rule and keeps it after the last one is deleted.
const HEADER_FLAGS: usize = 0x2C;
const HAS_RULES: u8 = 0x10;
/// When Notes last changed a profile document.
const HEADER_PROFILE_TIME: usize = 0x372;
/// For a profile document in the log of changed notes.
const LOG_PROFILE: u16 = 0x0408;
const FORMULA: &str = "$ReplFormula";
/// `SELECT @All` as Notes stores it, without the white space of the source.
const ALL: [u8; 10] = [10, 0, 0, 0, 8, 0, 0x66, 0, 3, 0];
/// What the dialog of Notes stores besides the settings. Most of it is for older versions.
const ARCHIVE_TEXTS: [(&str, &str); 21] = [
    ("ArchiveVersion60", "6.0"),
    ("ExcludeFromView", "D"),
    ("From", "System"),
    ("Subject", "Please do not delete - Archive Profile"),
    ("Categories", "(Archive)"),
    ("SaveOptions", ""),
    ("Form", "Archive Profile"),
    ("ServerName", ""),
    ("ArchiveOnClientOrServer", "1"),
    ("ServerEnabled", ""),
    ("ArcLocChcs", "1"),
    ("ArcSrcChcs", "1"),
    ("ArchSrcServer", ""),
    ("ArchiveLocation", ""),
    ("ArchivingServer", ""),
    ("ArchiveServer", ""),
    ("JustDelete", ""),
    ("ArchivePath", ""),
    ("ArchiveExpired", ""),
    ("Enabled", "Yes"),
    ("ArchiveModified", ""),
];
const ARCHIVE_NUMBERS: [(&str, f64); 5] = [
    ("PROTECTFROMARCHIVE", 1.0),
    ("_ViewIcon", 11.0),
    ("ARCHIVEDBCREATED", 0.0),
    ("ExpiredLife", 5.0),
    ("ModifiedLife", 365.0),
];
/// In 1/100 of a second.
const NOON: u32 = 12 * 60 * 6000;
/// Profile documents that Notes also gives to the archive.
const COPIED_PROFILES: [&str; 4] = [
    "inotesprofile",
    "calendarprofile",
    "$shimmerid",
    "DOLSOfflineConfiguration",
];

/// The items of the note with the rules of a computer.
fn rule_items(rules: &[&ReplicationRule], now: Timedate) -> Result<Vec<OwnItem<'static>>> {
    let mut out: Vec<OwnItem<'static>> = Vec::new();
    for rule in rules {
        let formula = match rule.stored_formula() {
            Ok(text) if text == ReplicationRule::ALL => ALL.to_vec(),
            Ok(text) => {
                let locale = Locale::us();
                let place = format!("{}: formula", ReplicationRule::HEADING);
                let parsed = Formula::parse(text, &locale);
                parsed
                    .map_err(|e| refuse(&place, e.to_string()))?
                    .compile(&locale, now)?
            }
            Err(bytes) => bytes.to_vec(),
        };
        out.push((FORMULA, TYPE_FORMULA, SUMMARY, formula));
    }
    let Some(first) = rules.first() else {
        return Ok(out);
    };
    for (at, (name, _)) in first.entries().into_iter().enumerate() {
        let entries = rules.iter().map(|r| r.entries()[at].1.clone());
        out.push((
            name,
            TYPE_TEXT_LIST,
            SUMMARY,
            text_list(name, &entries.collect::<Vec<_>>())?,
        ));
    }
    Ok(out)
}

fn text_list(name: &str, entries: &[String]) -> Result<Vec<u8>> {
    let texts: Vec<Vec<u8>> = entries.iter().map(|e| encode_lmbcs(e)).collect();
    let mut out = Vec::new();
    for count in std::iter::once(texts.len()).chain(texts.iter().map(Vec::len)) {
        let count = u16::try_from(count).map_err(|_| refuse(name, "is too long"))?;
        out.extend_from_slice(&count.to_le_bytes());
    }
    texts.iter().for_each(|t| out.extend_from_slice(t));
    // The summary of a note has room for 32 KB.
    match out.len() < 0x3000 {
        true => Ok(out),
        false => Err(refuse(name, "is too long")),
    }
}

/// The items for fields of a profile document. A list with one entry is a text.
fn field_items(fields: Vec<(&'static str, ArchiveField)>) -> Result<Vec<OwnItem<'static>>> {
    let item = |(name, field): (&'static str, ArchiveField)| {
        let (word, data) = match field {
            ArchiveField::Text(text) => (TYPE_TEXT, encode_lmbcs(&text)),
            ArchiveField::List(list) if list.len() < 2 => (TYPE_TEXT, encode_lmbcs(&list.concat())),
            ArchiveField::List(list) => (TYPE_TEXT_LIST, text_list(name, &list)?),
            ArchiveField::Time(time) => {
                let parts = [time.inner_0.to_le_bytes(), time.inner_1.to_le_bytes()];
                (TYPE_TIME, parts.concat())
            }
        };
        // As the dialog of Notes stores them.
        let flags = match name {
            "Schedule" | "WeekDays" => SUMMARY,
            _ => SUMMARY | SIGNED,
        };
        Ok((name, word, flags, data))
    };
    fields.into_iter().map(item).collect()
}

/// Fields of a new profile document with the settings that are always the same.
fn usual_items(db: &Database) -> Result<Vec<OwnItem<'static>>> {
    let texts = ARCHIVE_TEXTS.iter();
    let texts = texts.map(|(name, text)| (*name, ArchiveField::Text((*text).to_owned())));
    let mut out = field_items(texts.collect())?;
    let numbers = ARCHIVE_NUMBERS.iter();
    out.extend(numbers.map(|(name, number)| {
        let data = number.to_le_bytes().to_vec();
        (*name, TYPE_NUMBER, SUMMARY | SIGNED, data)
    }));
    // For a schedule that is switched on later.
    let noon = ArchiveField::Time(Timedate {
        inner_0: NOON,
        inner_1: 0xFFFF_FFFF,
    });
    let tuesday = ArchiveField::Text("3".to_owned());
    out.extend(field_items(vec![
        ("Schedule", noon),
        ("WeekDays", tuesday),
    ])?);
    let copied = COPIED_PROFILES.map(str::to_owned);
    let list = text_list("ArchProfilesToCopy", &copied)?;
    let flags = SUMMARY | SIGNED;
    out.push(("ArchProfilesToCopy", TYPE_TEXT_LIST, flags, list));
    out.push(replica_item(db));
    Ok(out)
}

/// What changes together with the settings. Without the empty texts, the dialog of Notes adds enabled
/// criteria that are made of the fields for older versions.
fn renewed_items(db: &Database) -> Result<Vec<OwnItem<'static>>> {
    let empty = |name| (name, ArchiveField::Text(String::new()));
    let mut out = field_items(vec![empty("ArchiveModified"), empty("ArchiveExpired")])?;
    out.push(replica_item(db));
    Ok(out)
}

/// Notes refuses settings that belong to another replica ID.
fn replica_item(db: &Database) -> OwnItem<'static> {
    let id = db.bytes()[0xB4..0xBC].to_vec();
    ("SourceDBReplicaID", TYPE_TIME, SUMMARY | SIGNED, id)
}

/// Writes one after the other, each with a time of its own.
struct Writer<'i, 'a> {
    db: &'a Database,
    image: &'i mut Image<'a>,
    notes: &'i [ResolvedNote],
    is_first: bool,
}

/// Bring the notes in line with these settings.
pub(crate) fn write_notes<'a>(
    db: &'a Database,
    image: &mut Image<'a>,
    notes: &[ResolvedNote],
    old: &DatabaseProperties,
    new: &DatabaseProperties,
    is_first: bool,
) -> Result<()> {
    let mut writer = Writer {
        db,
        image,
        notes,
        is_first,
    };
    if old.replication() != new.replication() {
        writer.write_rules(old.replication(), new.replication())?;
    }
    if old.archive() != new.archive() {
        writer.write_archive(old.archive(), new.archive())?;
    }
    Ok(())
}

impl Writer<'_, '_> {
    /// The time for the next note.
    fn next(&mut self) -> Timedate {
        if !std::mem::take(&mut self.is_first) {
            self.image.tick();
        }
        self.image.modified.unwrap_or(Timedate::EMPTY)
    }

    fn write_rules(&mut self, old: &[ReplicationRule], new: &[ReplicationRule]) -> Result<()> {
        let mut computers: Vec<&str> = Vec::new();
        for rule in old.iter().chain(new) {
            if !(computers.iter()).any(|c| c.eq_ignore_ascii_case(rule.computer())) {
                computers.push(rule.computer());
            }
        }
        for computer in computers {
            let of = |rules: &[ReplicationRule]| -> Vec<ReplicationRule> {
                let own = rules.iter();
                let own = own.filter(|r| r.computer().eq_ignore_ascii_case(computer));
                own.cloned().collect()
            };
            let (before, now) = (of(old), of(new));
            if before == now {
                continue;
            }
            let time = self.next();
            let rules: Vec<&ReplicationRule> = now.iter().collect();
            let mut items = rule_items(&rules, time)?;
            if before.is_empty() {
                items.push(("$ReplVersion", TYPE_TEXT, SUMMARY, b"2".to_vec()));
                items.push(("$TITLE", TYPE_TEXT, SUMMARY, encode_lmbcs(computer)));
                let unid = {
                    let index = IdIndex::locate(self.image)?;
                    crate::create::new_universal_id(self.image, &index, time)?
                };
                let class = (RULE, computer == ANY);
                insert_known_note(self.image, class, &items, time, &unid)?;
            } else {
                let note = self.rule_note(computer)?;
                if now.is_empty() {
                    self.delete(&note)?;
                } else {
                    let names: Vec<&str> = items.iter().map(|i| i.0).collect();
                    self.replace(&note, &names, &items, time)?;
                }
            }
            for place in HEADER_DESIGN_TIMES {
                mark_time(&mut self.image.bytes, place, time)?;
            }
        }
        if !new.is_empty() {
            self.image.bytes[HEADER_FLAGS] |= HAS_RULES;
        }
        // It also has the rules, by the names of the computers.
        invalidate_names(self.image)
    }

    /// The note with the rules for this computer.
    fn rule_note(&self, computer: &str) -> Result<ResolvedNote> {
        let names = self.db.bucket_descriptor_block()?;
        let is_for = |note: &&ResolvedNote| {
            let items = self.db.note_items(note);
            let title = items.iter().find(|i| {
                let name = names.as_ref().and_then(|n| n.name(i.name_id));
                name == Some("$TITLE")
            });
            let title = title.map(|i| match i.as_text_list() {
                Some(list) if i.type_word() == Some(TYPE_TEXT_LIST) => list.concat(),
                _ => i.as_text(),
            });
            title.is_some_and(|t| t.eq_ignore_ascii_case(computer))
        };
        let notes = self.notes.iter();
        let rules = notes.filter(|n| {
            n.header.note_class.0 & 0x7FFF == RULE
                && !n.in_trash
                && !n.header.is_likely_deletion_stub()
        });
        let found: Vec<&ResolvedNote> = rules.filter(is_for).collect();
        match found[..] {
            [note] => Ok(*note),
            _ => Err(refuse(
                ReplicationRule::HEADING,
                format!("the database has several notes with rules for '{computer}'"),
            )),
        }
    }

    fn replace(
        &mut self,
        note: &ResolvedNote,
        names: &[&str],
        items: &[OwnItem<'_>],
        time: Timedate,
    ) -> Result<()> {
        let mut record = Record::read(self.db, note, "*")?;
        record.take_items(&["$Signature", "SignatureTime"]);
        record.take_items(names);
        record.count_version(time);
        let sequence = record.sequence_number();
        add_own_items(self.image, &mut record, items, sequence)?;
        store_in(self.image, note, record)
    }

    /// A deletion stub remains, as for other notes.
    fn delete(&mut self, note: &ResolvedNote) -> Result<()> {
        let id = note.rrv_identifier;
        let time = self.image.modified.unwrap_or(Timedate::EMPTY);
        let mut record = Record::read(self.db, note, "*")?;
        if !record.files()?.is_empty() {
            return Err(refuse("$FILE", "the settings have an attached file"));
        }
        record.delete(self.image, time)?;
        let stub = record.stub()?;
        self.image.store_record(id, &stub)?;
        let kind = match note.is_profile() {
            true => LOG_PROFILE,
            false => LOG_DESIGN,
        };
        self.image.log(&stub, kind | LOG_DELETED, None)?;
        IdIndex::locate(self.image)?.mark_deleted(self.image, &stub[10..38], id)?;
        // The header of the file keeps the ID of the rule for all computers, as in Notes.
        Ok(())
    }

    fn write_archive(
        &mut self,
        old: Option<&ArchiveSettings>,
        new: Option<&ArchiveSettings>,
    ) -> Result<()> {
        let criteria = |s: Option<&ArchiveSettings>| -> Vec<ArchiveCriteria> {
            s.map(|s| s.criteria.clone()).unwrap_or_default()
        };
        let (before, now) = (criteria(old), criteria(new));
        let settings = profile_key(ArchiveSettings::PROFILE, "");
        let only_settings =
            |s: Option<&ArchiveSettings>| s.map(|s| (s.fields(), s.is_scheduled(), s.has_log()));
        match new {
            None => self.delete_profile(&settings)?,
            Some(new) if only_settings(old) != only_settings(Some(new)) => {
                self.write_profile(&settings, new.fields(), &[], true)?;
            }
            Some(_) => {}
        }
        for criteria in &now {
            let is_same = before.iter().any(|b| b == criteria);
            if !is_same {
                let names = &ArchiveCriteria::FIELDS;
                self.write_profile(&criteria.key(), criteria.fields(), names, false)?;
            }
        }
        for criteria in &before {
            if !now.iter().any(|n| n.key() == criteria.key()) {
                self.delete_profile(&criteria.key())?;
            }
        }
        invalidate_names(self.image)
    }

    fn profile(&self, key: &str) -> Result<Option<ResolvedNote>> {
        let profiles = self.db.profile_documents()?.into_iter();
        let mut profiles = profiles.filter(|p| profile_key(&p.name, &p.user) == key);
        Ok(profiles.next().map(|p| p.note))
    }

    fn delete_profile(&mut self, key: &str) -> Result<()> {
        if let Some(note) = self.profile(key)? {
            let time = self.next();
            self.delete(&note)?;
            self.mark_profile(time)?;
        }
        Ok(())
    }

    fn mark_profile(&mut self, time: Timedate) -> Result<()> {
        for place in [HEADER_DOCUMENT_TIME, HEADER_PROFILE_TIME] {
            mark_time(&mut self.image.bytes, place, time)?;
        }
        Ok(())
    }

    /// Change a profile document, or create it. `names` are the fields that go if they are
    /// not among the new ones.
    fn write_profile(
        &mut self,
        key: &str,
        fields: Vec<(&'static str, ArchiveField)>,
        names: &[&'static str],
        is_settings: bool,
    ) -> Result<()> {
        let mut items = field_items(fields)?;
        let time = self.next();
        if let Some(note) = self.profile(key)? {
            if is_settings {
                items.extend(renewed_items(self.db)?);
            }
            let names = names.iter().copied().chain(items.iter().map(|i| i.0));
            let names: Vec<&str> = names.collect();
            self.replace(&note, &names, &items, time)?;
            return self.mark_profile(time);
        }
        let key = encode_lmbcs(key);
        let mut all = vec![
            ("$Name", TYPE_TEXT, SUMMARY, key),
            ("$NoPurge", TYPE_TEXT, SUMMARY, b" ".to_vec()),
            ("$ConflictAction", TYPE_TEXT, SUMMARY, b"2".to_vec()),
        ];
        if is_settings {
            let is_new = |i: &OwnItem<'_>| !items.iter().any(|own| own.0 == i.0);
            all.extend(usual_items(self.db)?.into_iter().filter(is_new));
        }
        all.append(&mut items);
        let mut index = IdIndex::locate(self.image)?;
        let mut parents = Parents::new(self.db)?;
        let place = Place {
            is_profile: true,
            ..Place::default()
        };
        store_new(
            self.image,
            &mut index,
            &mut parents,
            place,
            |record, image| add_own_items(image, record, &all, 1),
        )?;
        self.mark_profile(time)
    }
}

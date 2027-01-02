//! Take over design elements from another database: forms, views, agents and
//! what belongs to them.
//!
//! Design elements are notes like documents, but take their IDs from the range
//! of the objects and are not in the list of documents. Notes copies them with
//! their version and signature. In a replica they keep their universal ID;
//! elsewhere its first half becomes the ID of the database, also where one
//! element refers to another. The index of a view and the documents in a folder
//! are not part of the copy; Notes creates the index when the view is opened.
//!
//! An element that is replaced stays the same note: it keeps its IDs, its index
//! and the documents in it, and gets a new version, as if it had been edited.
//!
//! Agents have an object with the time and the log of the last run, which Notes
//! copies as well. A schedule is on or off in the copy as in the source. Notes
//! only replaces an agent if its version differs, so that a schedule that was
//! switched in the database stays as it is until there is a new version.
//!
//! Notes finds elements in an index of names, which it builds anew when it
//! opens the changed database.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use nsf_core::{
    Bdb, Database, DatabaseProperties, FieldKind, FileObject, ItemWalkStop, NoteClass, NoteItem,
    ResolvedNote, Result, Timedate, ITEM_COMPRESSED, ITEM_NO_TYPE_WORD, ITEM_PLACEHOLDER,
    ITEM_SEALED,
};

use crate::attach::{put_object, store_object, OBJECT_CLASS};
use crate::create::{new_universal_id, take_data_id};
use crate::delete::{object_ids, release_container, release_file, LOG_DELETED};
use crate::design_index;
use crate::edit::{
    check_version, mark_time, next_time, put_time, put_u16, put_u32, refuse, store_in, u16_of,
    u32_of, Image,
};
use crate::icon::HEADER_NOTE;
use crate::index::{invalidate_names, IdIndex};
use crate::names::type_word;
use crate::record::{Record, ORIGINATOR, ORIGINATOR_LEN};
use crate::record::{ALL_OBJECTS, CONTAINER_OBJECT, DESIGN_OBJECTS, FILE_OBJECT};
use crate::reencode_nibble_layer;

/// Newest modification of a design element, in two places.
pub(crate) const HEADER_DESIGN_TIMES: [usize; 2] = [0xAC, 0x342];
/// IDs of the default elements, one for every note class from 2 on.
const HEADER_DEFAULTS: usize = 0x14C;
const HEADER_DATABASE_ID: Range<usize> = 0x0A..0x12;
const HEADER_REPLICA_ID: Range<usize> = 0xB4..0xBC;
/// Set as long as a database never had a note of the class [`NoteClass::FILTER`].
const HEADER_NO_AGENTS: usize = 0x2C5;
const NO_AGENTS: u8 = 0x02;
const CLASS_DEFAULT: u16 = 0x8000;
/// What a copy keeps of the note flags. `0x0004` stands for attached files.
const KEPT_FLAGS: u16 = 0x4204;

const FLAG_DELETED: u16 = 0x0001;
pub(crate) const LOG_DESIGN: u16 = 0x10;

/// The list of folders in the superblock: signature, number of entries, and
/// from offset 8 on the entries, each beginning with a universal ID.
const FOLDERS: [u8; 4] = [0xF1, 0xF1, 0x01, 0x00];
const FOLDER_ENTRIES: usize = 8;
const FOLDER_ENTRY: usize = 26;

/// These flags tell the kinds of elements of one class apart, such as subforms
/// and pages. The list is `DESIGN_FLAGS_SUBCLASS` of the Notes C interface and
/// two more: script libraries in JavaScript, and elements of a single user.
const FLAGS_OF_KIND: &str = "UW#yi@GFXstmzk=K;g%[]{^,hV";
/// Elements of the same kind may have the same name if they are hidden from
/// different clients (`DESIGN_FLAGS_DISTINGUISH`), above all Notes and browsers.
const FLAGS_HIDDEN: &str = "nw123456789";
const FLAGS_HIDDEN_CLIENT: &str = "nw";
const FLAG_PROTECTED: char = 'P';
/// A view or folder of a single user that is stored in the database.
const FLAG_PRIVATE: char = 'V';
/// Data that agents store for themselves, in notes of the same class.
const FLAG_AGENT_DATA: char = 'X';
/// A database has only one script of its own, whatever its title is.
const FLAG_DATABASE_SCRIPT: char = 't';

const TITLE: &str = "$TITLE";
const FLAGS: &str = "$Flags";
const LANGUAGE: &str = "$LANGUAGE";
/// When an agent was changed, apart from switching its schedule on or off.
const AGENT_VERSION: &str = "$AssistVersion";
/// Objects that belong to one database: the index of a view and the documents
/// in a folder. Notes creates them when they are needed, together with the
/// entry of the folder in the superblock.
const LOCAL_OBJECTS: [&str; 4] = [
    "$Collection",
    "$ViewContainer",
    "$FolderObject",
    "$FolderIDTable",
];

/// A design element that [`copy_design`] can take over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignElement {
    pub note_id: u32,
    pub class: NoteClass,
    /// Name and aliases as they are stored, separated by `|`.
    pub title: String,
    /// `$Flags`; for instance `F` marks a folder and `U` a subform.
    pub flags: String,
    /// Such as `de`; empty if it has none. Elements can have the same name in several ones.
    pub language: String,
}

impl DesignElement {
    /// Is this the name or an alias of the element? Upper and lower case do not
    /// matter.
    pub fn is_named(&self, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        self.title.to_lowercase() == name
            || self
                .title
                .split('|')
                .any(|t| t.trim().to_lowercase() == name)
    }

    /// Is the element marked as one that Notes leaves alone when it refreshes
    /// the design? Views and folders that programs create have this mark too.
    pub fn is_protected(&self) -> bool {
        self.flags.contains(FLAG_PROTECTED)
    }

    /// What tells the kinds of elements apart: note class and flags.
    fn kind(&self) -> (u16, String) {
        (
            self.class.0 & !CLASS_DEFAULT,
            self.flags_among(FLAGS_OF_KIND),
        )
    }

    /// Title for comparisons.
    fn key(&self) -> String {
        if self.class.0 & !CLASS_DEFAULT == NoteClass::FILTER
            && self.flags.contains(FLAG_DATABASE_SCRIPT)
        {
            return String::new();
        }
        self.title.trim().to_lowercase()
    }

    fn flags_among(&self, of: &str) -> String {
        of.chars().filter(|&c| self.flags.contains(c)).collect()
    }
}

/// What [`update_design`] did with an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignAction {
    Added,
    Replaced,
    /// It is the same in both databases.
    Unchanged,
    /// It is protected, see [`DesignElement::is_protected`].
    Kept,
}

/// The new database and what became of each element, in the order given.
#[derive(Debug)]
pub struct DesignUpdate {
    pub image: Vec<u8>,
    /// Note ID in the new database, and what was done.
    pub elements: Vec<(u32, DesignAction)>,
}

/// The design elements of a database that can be copied: forms, views and
/// everything stored as such (subforms, pages, folders, images, ...), shared
/// fields, agents, script libraries, outlines and the database script. The
/// access control list, the database icon and the help documents are not among
/// them.
pub fn design_elements(db: &Database) -> Result<Vec<DesignElement>> {
    let Some(bdb) = db.bucket_descriptor_block()? else {
        return Ok(Vec::new());
    };
    let notes = db.enumerate_notes()?.notes;
    let elements = notes.iter().filter_map(|note| element(db, &bdb, note));
    Ok(elements.collect())
}

/// Is the note deleted, or in the trash?
fn is_deleted(note: &ResolvedNote) -> bool {
    note.in_trash || note.header.status_flags & FLAG_DELETED != 0
}

fn element(db: &Database, bdb: &Bdb, note: &ResolvedNote) -> Option<DesignElement> {
    let class = NoteClass(class_of(db, note));
    let base = class.0 & !CLASS_DEFAULT;
    let known = [
        NoteClass::FORM,
        NoteClass::VIEW,
        NoteClass::FIELD,
        NoteClass::FILTER,
    ];
    if is_deleted(note) || !known.contains(&base) {
        return None;
    }
    let items = db.note_items(note);
    let text = |name: &str| {
        let named = |i: &&NoteItem<'_>| bdb.name(i.name_id) == Some(name);
        let item = items.iter().find(named)?;
        Some(match item.effective_kind(bdb.field_kind(item.name_id)) {
            FieldKind::TextList => item.as_text_list()?.join("|"),
            _ => item.as_text(),
        })
    };
    let flags = text(FLAGS).unwrap_or_default();
    if base == NoteClass::FILTER && flags.contains(FLAG_AGENT_DATA) {
        return None;
    }
    Some(DesignElement {
        note_id: note.rrv_identifier,
        class,
        title: text(TITLE).unwrap_or_default(),
        flags,
        language: text(LANGUAGE).unwrap_or_default().trim().to_owned(),
    })
}

/// Copy design elements, given by their note IDs in `source`, into `db`.
///
/// The source may have an older format. Elements that they need, such as
/// subforms, have to be in the list as well. Folders are empty in the copy. If
/// `db` already has a default form or view, it stays the default.
///
/// Returns an error, and never a partial result, if an element is not one of
/// [`design_elements`] or cannot be read completely, or if `db` has it already
/// or has one of the same class and title. Both can only be there if they are for
/// different languages. Only ODS 55 can be written.
pub fn copy_design(
    db: &Database,
    source: &Database,
    elements: &[u32],
    copied: Timedate,
) -> Result<Vec<u8>> {
    let key = |e: &DesignElement| (e.kind(), e.flags_among(FLAGS_HIDDEN), e.key());
    let mut present: HashMap<_, Vec<String>> = HashMap::new();
    for e in design_elements(db)? {
        let languages = present.entry(key(&e)).or_default();
        languages.push(e.language.to_lowercase());
    }
    let update = transfer(db, source, elements, copied, |e| {
        let own = e.language.to_lowercase();
        // One without a language could be the same as one that has one.
        let is_same = |l: &String| *l == own || l.is_empty() || own.is_empty();
        if present
            .get(&key(e))
            .is_some_and(|all| all.iter().any(is_same))
        {
            return Err(refuse(
                &e.title,
                "the database has a design element of this name",
            ));
        }
        Ok(None)
    })?;
    Ok(update.image)
}

/// Like [`copy_design`], but replace the elements that `db` has already.
///
/// An element is replaced by the one with the same universal ID, or else by the
/// one of the same kind, title and language, or name if the aliases differ. An
/// element without a language can also be replaced by the only one that has one. It
/// keeps its note ID and universal ID, and a folder keeps its documents. Notes
/// builds the index of a replaced view again. Elements of `db` that the source does
/// not have stay as they are.
///
/// An agent counts as unchanged if its `$AssistVersion` is the same. Otherwise
/// whether its schedule is on and what is known of its last run come from the
/// source, as in Notes.
///
/// With `keep_protected`, elements of `db` stay if they are marked as protected
/// against such changes.
///
/// Returns an error, and never a partial result, in the same cases as
/// [`copy_design`], and if it is not clear which element is to be replaced.
pub fn update_design(
    db: &Database,
    source: &Database,
    elements: &[u32],
    keep_protected: bool,
    updated: Timedate,
) -> Result<DesignUpdate> {
    let old = design_elements(db)?;
    let matches = Matches::new(db, source, &old, elements)?;
    transfer(db, source, elements, updated, |e| {
        if matches.unclear.contains(&e.note_id) {
            return Err(refuse(
                &e.title,
                "several design elements have this name and kind",
            ));
        }
        let Some(&at) = matches.found.get(&e.note_id) else {
            return Ok(None);
        };
        Ok(Some(Target {
            id: old[at].note_id,
            keep: keep_protected && old[at].is_protected(),
            references: &matches.references,
        }))
    })
}

/// The element that is to be replaced.
struct Target<'a> {
    id: u32,
    /// Leave it as it is after all.
    keep: bool,
    /// Universal IDs in the source, and in this database.
    references: &'a HashMap<[u8; 16], [u8; 16]>,
}

/// Which elements of two databases are the same.
struct Matches {
    /// Note ID in the source, and index of the element here.
    found: HashMap<u32, usize>,
    unclear: HashSet<u32>,
    references: HashMap<[u8; 16], [u8; 16]>,
}

impl Matches {
    fn new(
        db: &Database,
        source: &Database,
        old: &[DesignElement],
        wanted: &[u32],
    ) -> Result<Self> {
        let new = design_elements(source)?;
        let (old_ids, new_ids) = (universal_ids(db)?, universal_ids(source)?);
        let mut matches = Self {
            found: HashMap::new(),
            unclear: HashSet::new(),
            references: HashMap::new(),
        };
        let mut taken = HashSet::new();
        let name = |e: &DesignElement| {
            let title = e.key();
            title.split('|').next().unwrap_or("").trim().to_owned()
        };
        type Key = ((u16, String), String, String, String, [u8; 16]);
        let is_neutral: HashMap<u32, bool> = (new.iter())
            .map(|e| (e.note_id, e.language.is_empty()))
            .collect();
        // From the surest sign to the weakest. A database that Notes creates from
        // a template has the universal IDs of the template.
        for step in 0..7 {
            let key = |e: &DesignElement, unid: Option<[u8; 16]>| -> Option<Key> {
                let hidden = e.flags_among(if matches!(step, 2 | 5) {
                    FLAGS_HIDDEN
                } else {
                    FLAGS_HIDDEN_CLIENT
                });
                let none = String::new;
                // The last steps are for those of which only one has a language.
                let language = match step {
                    2..=4 => e.language.to_lowercase(),
                    _ => none(),
                };
                match step {
                    0 | 1 => Some((e.kind(), none(), none(), none(), unid?)),
                    2 | 3 | 5 => Some((e.kind(), hidden, language, e.key(), [0; 16])),
                    _ => Some((e.kind(), hidden, language, name(e), [0; 16])),
                }
            };
            let mut groups: HashMap<Key, (Vec<u32>, Vec<usize>)> = HashMap::new();
            for e in &new {
                if matches.found.contains_key(&e.note_id) || matches.unclear.contains(&e.note_id) {
                    continue;
                }
                let unid = new_ids.get(&e.note_id).copied();
                let unid = unid.map(|u| {
                    if step == 0 {
                        u
                    } else {
                        local_id(db, source, &u)
                    }
                });
                if let Some(key) = key(e, unid) {
                    groups.entry(key).or_default().0.push(e.note_id);
                }
            }
            for (at, e) in old.iter().enumerate() {
                if taken.contains(&at) {
                    continue;
                }
                if let Some(key) = key(e, old_ids.get(&e.note_id).copied()) {
                    groups.entry(key).or_default().1.push(at);
                }
            }
            for (mut ids, mut places) in groups.into_values() {
                let is_single = ids.len() == 1 && places.len() == 1;
                if step > 4 && !(is_single && is_neutral[&ids[0]]) {
                    // Two languages are two elements.
                    places.retain(|at| old[*at].language.is_empty());
                    ids.retain(|id| !is_neutral[id]);
                }
                // Several elements with one title are the same in the end, in
                // whatever order they are replaced, but only if all of them are.
                let all = matches!(step, 2 | 3 | 5)
                    && ids.len() >= places.len()
                    && ids.iter().all(|id| wanted.contains(id));
                if places.is_empty() || ids.is_empty() {
                    continue;
                }
                if ids.len() + places.len() > 2 && !all {
                    // The first half of the ID may have been the difference.
                    if step > 1 {
                        matches.unclear.extend(ids);
                    }
                    continue;
                }
                for (id, at) in ids.into_iter().zip(places) {
                    matches.found.insert(id, at);
                    taken.insert(at);
                    if let Some((new, old)) = new_ids.get(&id).zip(old_ids.get(&old[at].note_id)) {
                        matches.references.insert(*new, *old);
                    }
                }
            }
        }
        Ok(matches)
    }
}

/// The universal IDs of all notes as they are stored.
fn universal_ids(db: &Database) -> Result<HashMap<u32, [u8; 16]>> {
    let notes = db.enumerate_notes()?.notes;
    let ids = notes.iter().filter_map(|n| {
        let record = db.note_record(n)?;
        let unid = record.get(ORIGINATOR..ORIGINATOR + 16)?;
        Some((n.rrv_identifier, unid.try_into().ok()?))
    });
    Ok(ids.collect())
}

/// The universal ID that a copy gets here.
fn local_id(db: &Database, source: &Database, unid: &[u8; 16]) -> [u8; 16] {
    let mut unid = *unid;
    if db.bytes()[HEADER_REPLICA_ID] != source.bytes()[HEADER_REPLICA_ID] {
        unid[..8].copy_from_slice(&db.bytes()[HEADER_DATABASE_ID]);
    }
    unid
}

fn transfer<'t>(
    db: &Database,
    source: &Database,
    elements: &[u32],
    copied: Timedate,
    target: impl Fn(&DesignElement) -> Result<Option<Target<'t>>>,
) -> Result<DesignUpdate> {
    check_version(db, "design element")?;
    let mut copied = next_time(db, copied)?;
    let names = source
        .bucket_descriptor_block()?
        .ok_or_else(|| refuse(TITLE, "the source has no field names"))?;
    let notes = source.enumerate_notes()?.notes;
    let here = Here::new(db)?;
    let mut seen = HashSet::new();
    let mut done = Vec::new();
    let mut copies = Vec::new();
    for &id in elements {
        let note = notes.iter().find(|n| n.rrv_identifier == id);
        let found = note.and_then(|n| Some((n, element(source, &names, n)?)));
        let (note, e) = found
            .ok_or_else(|| refuse(TITLE, format!("note {id:X} is no design element to copy")))?;
        if !seen.insert(id) {
            return Err(refuse(&e.title, "is given twice"));
        }
        let target = target(&e)?;
        if let Some(target) = target.as_ref().filter(|t| t.keep) {
            done.push((target.id, DesignAction::Kept));
            continue;
        }
        let mut copy = Copy::read(source, &names, note, e.title)?;
        copy.localize(db, source, target.as_ref().map(|t| t.references));
        if let Some(target) = &target {
            if copy.is_same(source, &here, target.id) {
                done.push((target.id, DesignAction::Unchanged));
                continue;
            }
        }
        let action = match target {
            Some(_) => DesignAction::Replaced,
            None => DesignAction::Added,
        };
        done.push((target.as_ref().map_or(0, |t| t.id), action));
        copies.push((done.len() - 1, target, copy));
    }

    let mut image = Image::new(db, Some(copied))?;
    let mut index = IdIndex::locate(&image)?;
    // All names at once, because the table of names is compressed.
    let fields: Vec<(&str, u16)> = copies
        .iter()
        .flat_map(|(_, _, c)| c.items.iter().map(|i| (i.name, i.word)))
        .collect();
    let mut numbers = image.typed_name_numbers(&fields)?.into_iter();
    let replica = db.bytes()[HEADER_REPLICA_ID] == source.bytes()[HEADER_REPLICA_ID];
    for (n, (place, target, copy)) in copies.iter().enumerate() {
        if n > 0 {
            copied = image.tick().unwrap_or(copied);
        }
        if let Some(target) = target {
            let change = (target.id, copy);
            replace(
                &mut image,
                &index,
                source,
                &here,
                change,
                copied,
                &mut numbers,
            )?;
            continue;
        }
        let mut originator = copy.originator;
        if !replica {
            originator[..8].copy_from_slice(&db.bytes()[HEADER_DATABASE_ID]);
        }
        if index.contains(&image.bytes, &originator[..16])? {
            let exists = |n: &ResolvedNote| {
                let record = db.note_record(n).unwrap_or_default();
                !is_deleted(n) && record.get(ORIGINATOR..ORIGINATOR + 16) == Some(&originator[..16])
            };
            if replica && here.notes.values().any(exists) {
                return Err(refuse(&copy.title, "the database has this design element"));
            }
            // With the ID of a deleted note, replication could delete the copy.
            originator[..16].copy_from_slice(&new_universal_id(&image, &index, copied)?);
        }
        let mut class = copy.class;
        let id = take_data_id(&mut image)?;
        if class & CLASS_DEFAULT != 0 {
            let place = default_place(class);
            // Notes leaves the ID of a deleted element there.
            let current = u32_of(&image.bytes, place);
            if current == 0 || here.notes.get(&current).is_some_and(is_deleted) {
                put_u32(&mut image.bytes, place, id);
            } else {
                class &= !CLASS_DEFAULT;
            }
        }
        if class & !CLASS_DEFAULT == NoteClass::FILTER {
            image.bytes[HEADER_NO_AGENTS] &= !NO_AGENTS;
        }
        let mut record = Record::copy(id, &originator, class, copy.flags, copied)?;
        copy.add_items(&mut image, source, &mut record, None, &mut numbers)?;
        insert(&mut image, &mut index, id, &originator, record)?;
        done[*place].0 = id;
    }
    if !copies.is_empty() {
        design_changed(&mut image, copied)?;
    }
    Ok(DesignUpdate {
        image: image.finish()?,
        elements: done,
    })
}

/// Where the header of the file has the ID of the default element of a class.
fn default_place(class: u16) -> usize {
    let number = (class & !CLASS_DEFAULT).trailing_zeros() as usize - 1;
    HEADER_DEFAULTS + 4 * number
}

/// Make a form or view the default one of the database, or no longer. In the end,
/// [`clear_marks`] has to follow.
pub(crate) fn set_default(image: &mut Image<'_>, record: &mut Record, class: u16, on: bool) {
    let place = default_place(class);
    let id = record.id();
    record.mark_default(on);
    match on {
        true => put_u32(&mut image.bytes, place, id),
        // Another one can have become it in the meantime.
        false if u32_of(&image.bytes, place) == id => put_u32(&mut image.bytes, place, 0),
        false => {}
    }
}

/// Take the mark of the default element from all notes of this class that are not it.
///
/// Notes leaves it in the former one, and only goes by the header of the file. But when it
/// saves that note again, the mark makes it the default one once more.
pub(crate) fn clear_marks(bytes: Vec<u8>, class: u16) -> Result<Vec<u8>> {
    let db = Database::open(&bytes)?;
    let notes = db.enumerate_notes()?.notes;
    let is_marked = |n: &&ResolvedNote| {
        n.header.note_class.0 == class | CLASS_DEFAULT && !is_deleted(n) && !db.is_default(n)
    };
    let marked: Vec<&ResolvedNote> = notes.iter().filter(is_marked).collect();
    if marked.is_empty() {
        return Ok(bytes);
    }
    // This is no new version of these notes.
    let mut image = Image::new(&db, None)?;
    for note in marked {
        let mut record = Record::read(&db, note, "design")?;
        record.mark_default(false);
        store_in(&mut image, note, record)?;
    }
    image.finish()
}

/// Whether these options make an element the default one.
pub(crate) fn has_default(option: &str, options: &[(String, String)]) -> bool {
    options.iter().any(|o| o.0 == option && o.1 == "yes")
}

/// Whether at most one element is to become the default one. `new` are the changed options
/// of each.
pub(crate) fn check_defaults<'a>(
    option: &str,
    new: impl Iterator<Item = &'a [(String, String)]>,
) -> Result<()> {
    match new.filter(|options| has_default(option, options)).count() {
        0 | 1 => Ok(()),
        _ => Err(refuse(
            option,
            "only one can be it, but several get this option",
        )),
    }
}

/// The class of an element. That of others than the default one is without a mark, which
/// Notes leaves in those that were it once.
fn class_of(db: &Database, note: &ResolvedNote) -> u16 {
    let class = note.header.note_class.0;
    match db.is_default(note) {
        true => class,
        false => class & !CLASS_DEFAULT,
    }
}

/// Note in the database that its design has changed.
pub(crate) fn design_changed(image: &mut Image<'_>, time: Timedate) -> Result<()> {
    design_index::add_missing(image, time)?;
    for place in HEADER_DESIGN_TIMES {
        mark_time(&mut image.bytes, place, time)?;
    }
    invalidate_names(image)
}

/// What is needed to replace notes of the database.
struct Here<'a> {
    db: &'a Database,
    names: Option<Bdb>,
    notes: HashMap<u32, ResolvedNote>,
    /// How many items refer to an object.
    uses: HashMap<u32, usize>,
}

impl<'a> Here<'a> {
    fn new(db: &'a Database) -> Result<Self> {
        let notes = db.enumerate_notes()?.notes;
        let names = db.bucket_descriptor_block()?;
        let mut uses = HashMap::new();
        for id in notes.iter().flat_map(|n| object_ids(db, names.as_ref(), n)) {
            *uses.entry(id).or_default() += 1;
        }
        Ok(Self {
            db,
            names,
            notes: notes.into_iter().map(|n| (n.rrv_identifier, n)).collect(),
            uses,
        })
    }
}

/// The elements of `db` that Notes removes when it refreshes the design from
/// `source`: all that `source` does not have, whether they came from there or
/// not. Protected elements stay. Unlike Notes, this also leaves out views and
/// folders of single users.
///
/// Elements are compared as in [`update_design`]. If both are wanted, delete
/// first: then a new default view can take the place of a deleted one. Returns
/// an error if `source` has no design at all.
pub fn obsolete_design(db: &Database, source: &Database) -> Result<Vec<DesignElement>> {
    let old = design_elements(db)?;
    let new: Vec<u32> = design_elements(source)?.iter().map(|e| e.note_id).collect();
    if new.is_empty() {
        return Err(refuse(TITLE, "the source has no design elements"));
    }
    let matches = Matches::new(db, source, &old, &new)?;
    if !matches.unclear.is_empty() {
        return Err(refuse(
            TITLE,
            "several design elements have the same name and kind",
        ));
    }
    let present: HashSet<usize> = matches.found.into_values().collect();
    let stays = [FLAG_PROTECTED, FLAG_PRIVATE, FLAG_AGENT_DATA];
    let old = old.into_iter().enumerate();
    // Notes without a title are no elements, but settings for programs.
    let obsolete = old
        .filter(|(at, e)| !present.contains(at) && !e.flags.contains(stays) && !e.title.is_empty());
    Ok(obsolete.map(|(_, e)| e).collect())
}

/// Delete design elements, given by their note IDs in [`design_elements`].
///
/// As with documents, a deletion stub remains for replication. The index of a
/// view and all other objects are removed too. Documents in a folder stay in
/// the database. Protected elements are deleted as well, as they were named.
///
/// It is not checked whether other elements or documents need the element.
pub fn delete_design(db: &Database, elements: &[u32], deleted: Timedate) -> Result<Vec<u8>> {
    check_version(db, "deletion")?;
    if elements.is_empty() {
        return reencode_nibble_layer(db, None);
    }
    let mut deleted = next_time(db, deleted)?;
    let here = Here::new(db)?;
    let known = design_elements(db)?;
    let mut image = Image::new(db, Some(deleted))?;
    let index = IdIndex::locate(&image)?;
    let mut seen = HashSet::new();
    for &id in elements {
        if id == u32_of(db.bytes(), HEADER_NOTE) {
            let name = DatabaseProperties::NAME;
            return Err(refuse(
                name,
                "the properties of a database cannot be deleted",
            ));
        }
        let found = known.iter().find(|e| e.note_id == id);
        let (e, note) = found
            .zip(here.notes.get(&id))
            .ok_or_else(|| refuse(TITLE, format!("note {id:X} is no design element")))?;
        if !seen.insert(id) {
            return Err(refuse(&e.title, "is given twice"));
        }
        if seen.len() > 1 {
            deleted = image.tick().unwrap_or(deleted);
        }
        let mut record = Record::read(db, note, &e.title)?;
        for (kind, object) in record.typed_objects(&DESIGN_OBJECTS)? {
            if here.uses.get(&object) != Some(&1) {
                return Err(refuse(
                    &e.title,
                    "shares an attached file or object with another note",
                ));
            }
            if kind == CONTAINER_OBJECT {
                release_container(&mut image, object)?;
            } else {
                release_file(&mut image, object)?;
            }
        }
        record.delete(&mut image, deleted)?;
        remove_folder(&mut image, &record.universal_id())?;
        let stub = record.stub()?;
        image.store_record(id, &stub)?;
        image.log(&stub, LOG_DESIGN | LOG_DELETED, None)?;
        index.mark_deleted(
            &mut image,
            &stub[ORIGINATOR..ORIGINATOR + ORIGINATOR_LEN],
            id,
        )?;
    }
    for place in HEADER_DESIGN_TIMES {
        mark_time(&mut image.bytes, place, deleted)?;
    }
    invalidate_names(&mut image)?;
    image.finish()
}

/// Take a folder off the list of folders, if it is there.
fn remove_folder(image: &mut Image<'_>, unid: &[u8; 16]) -> Result<()> {
    let list = &mut image.body[image.layout.folder_directory.clone()];
    if list.is_empty() {
        return Ok(());
    }
    let count = list.get(4..8).map_or(usize::MAX, |c| u32_of(c, 0) as usize);
    let end = count
        .checked_mul(FOLDER_ENTRY)
        .and_then(|len| len.checked_add(FOLDER_ENTRIES))
        .filter(|&end| list[..4] == FOLDERS && end <= list.len())
        .ok_or_else(|| refuse(TITLE, "the list of folders has an unknown layout"))?;
    let mut entries = list[FOLDER_ENTRIES..end].chunks_exact(FOLDER_ENTRY);
    if let Some(at) = entries.position(|e| e[..16] == *unid) {
        let start = FOLDER_ENTRIES + at * FOLDER_ENTRY;
        list.copy_within(start + FOLDER_ENTRY..end, start);
        list[end - FOLDER_ENTRY..end].fill(0);
        put_u32(list, 4, count as u32 - 1);
        image.body_changed = true;
    }
    Ok(())
}

/// Give a note the items of another one. The rest stays, like the index of a
/// view and the list of documents in a folder.
fn replace(
    image: &mut Image<'_>,
    index: &IdIndex,
    source: &Database,
    here: &Here<'_>,
    (id, copy): (u32, &Copy<'_>),
    time: Timedate,
    numbers: &mut impl Iterator<Item = (u16, bool)>,
) -> Result<()> {
    let refuse = |detail: &str| refuse(&copy.title, detail);
    let note = here.notes.get(&id);
    let note = note.ok_or_else(|| refuse("does not exist"))?;
    let mut record = Record::read(here.db, note, &copy.title)?;
    let kept = record.take_items(&LOCAL_OBJECTS);
    let files = record.objects(&ALL_OBJECTS)?;
    if files.iter().any(|id| here.uses.get(id) != Some(&1)) {
        return Err(refuse(
            "shares an attached file or object with another note",
        ));
    }
    for file in files {
        release_file(image, file)?;
    }
    let sequence = record.renew(copy.flags, KEPT_FLAGS, time)?;
    copy.add_items(image, source, &mut record, Some(sequence), numbers)?;
    record.put_items(kept, sequence);
    let record = record.write(image)?;
    image.store_record(id, &record)?;
    image.log_change(&record, false, None)?;
    index.update(image, &record[ORIGINATOR..ORIGINATOR + ORIGINATOR_LEN], id)
}

/// A name, a type, flags and a value.
pub(crate) type OwnItem<'a> = (&'a str, u16, u16, Vec<u8>);

/// Add a design note that is made here.
pub(crate) fn insert_own_note(
    image: &mut Image<'_>,
    class: u16,
    items: &[OwnItem<'_>],
    created: Timedate,
) -> Result<u32> {
    let unid = new_universal_id(image, &IdIndex::locate(image)?, created)?;
    insert_known_note(image, (class, false), items, created, &unid)
}

/// The same with a new universal ID that is known before. `class` also tells whether the note
/// becomes the default one of its class.
pub(crate) fn insert_known_note(
    image: &mut Image<'_>,
    (class, is_default): (u16, bool),
    items: &[OwnItem<'_>],
    created: Timedate,
    unid: &[u8; 16],
) -> Result<u32> {
    let mut index = IdIndex::locate(image)?;
    let mut originator = [0; ORIGINATOR_LEN];
    originator[..16].copy_from_slice(unid);
    put_u32(&mut originator, 16, 1);
    put_time(&mut originator, 20, created);
    let id = take_data_id(image)?;
    if NoteClass(class).of_element() == NoteClass::FILTER {
        image.bytes[HEADER_NO_AGENTS] &= !NO_AGENTS;
    }
    let mark = if is_default { CLASS_DEFAULT } else { 0 };
    let mut record = Record::copy(id, &originator, class | mark, 0, created)?;
    add_own_items(image, &mut record, items, 1)?;
    insert(image, &mut index, id, &originator, record)?;
    if is_default {
        put_u32(&mut image.bytes, default_place(class), id);
    }
    Ok(id)
}

/// Append items to a note. Items of the same name are numbered.
pub(crate) fn add_own_items(
    image: &mut Image<'_>,
    record: &mut Record,
    items: &[OwnItem<'_>],
    sequence: u8,
) -> Result<()> {
    // The table of names stays as it is if there are no new ones.
    if items.is_empty() {
        return Ok(());
    }
    let fields: Vec<_> = items.iter().map(|i| (i.0, i.1)).collect();
    let numbers = image.typed_name_numbers(&fields)?;
    for (i, (name, word, flags, data)) in items.iter().enumerate() {
        let (number, same_type) = numbers[i];
        let same_name = items[..i].iter().filter(|other| other.0 == *name).count();
        let duplicate = u8::try_from(same_name).map_err(|_| refuse(name, "occurs too often"))?;
        let (value, flag) = if same_type {
            (data.clone(), ITEM_NO_TYPE_WORD)
        } else {
            ([&word.to_le_bytes()[..], data].concat(), 0)
        };
        record
            .add_raw(number, flags | flag, duplicate, sequence, value)
            .ok_or_else(|| refuse(name, "is too long"))?;
    }
    Ok(())
}

fn insert(
    image: &mut Image<'_>,
    index: &mut IdIndex,
    id: u32,
    originator: &[u8],
    record: Record,
) -> Result<()> {
    let record = record.write(image)?;
    let (bucket, slot) = image.insert_record(&record, None)?;
    image.count_record(0, record.len());
    image.set_rrv_entry(id, None, bucket, slot)?;
    image.log_change(&record, true, None)?;
    index.insert(image, originator, id)
}

/// Copy an attached file. Also returns whether it still has the encoding of the
/// source; files of older databases are stored without compression.
fn copy_file(
    image: &mut Image<'_>,
    source: &Database,
    file: &FileObject,
    class: u16,
) -> Result<(u32, bool)> {
    let class = class & !CLASS_DEFAULT;
    // Reading it checks that it is complete.
    let contents = source.read_file_object(file);
    let contents = contents.map_err(|e| refuse("$FILE", e.to_string()))?;
    if let Some(record) = source.object_record(file.object_identifier) {
        let mut header = record.to_vec();
        header[OBJECT_CLASS..OBJECT_CLASS + 2].copy_from_slice(&class.to_le_bytes());
        return Ok((put_object(image, &header, &[])?, true));
    }
    Ok((store_object(image, class, &contents)?, false))
}

/// Copy an object that is no file, for a note of this class.
fn copy_object(image: &mut Image<'_>, source: &Database, id: u32, class: u16) -> Result<u32> {
    let object = source.object_record(id);
    let object = object.ok_or_else(|| refuse("object", "is missing or damaged"))?;
    let mut object = object.to_vec();
    let class = class & !CLASS_DEFAULT;
    object[OBJECT_CLASS..OBJECT_CLASS + 2].copy_from_slice(&class.to_le_bytes());
    put_object(image, &object, &[])
}

/// What is taken over from a note.
struct Copy<'a> {
    title: String,
    class: u16,
    flags: u16,
    originator: [u8; ORIGINATOR_LEN],
    items: Vec<CopiedItem<'a>>,
}

struct CopiedItem<'a> {
    name: &'a str,
    /// Type of the value.
    word: u16,
    /// Without the flag that depends on the table of names.
    flags: u16,
    duplicate: u8,
    sequence: u8,
    /// Without the type.
    data: Vec<u8>,
    file: Option<FileObject>,
    /// ID in the source of an object that is no file.
    object: Option<u32>,
}

impl<'a> Copy<'a> {
    /// Let references to other elements lead to those of this database.
    fn localize(
        &mut self,
        db: &Database,
        source: &Database,
        known: Option<&HashMap<[u8; 16], [u8; 16]>>,
    ) {
        for item in &mut self.items {
            if item.word != type_word(FieldKind::NoteRefList) {
                continue;
            }
            // A number of entries and as many universal IDs.
            for entry in item
                .data
                .get_mut(2..)
                .unwrap_or_default()
                .chunks_exact_mut(16)
            {
                let mut unid = [0; 16];
                unid.copy_from_slice(entry);
                let here = known.and_then(|k| k.get(&unid)).copied();
                entry.copy_from_slice(&here.unwrap_or_else(|| local_id(db, source, &unid)));
            }
        }
    }

    /// Does the note `id` of the database have the same items?
    fn is_same(&self, source: &Database, here: &Here<'_>, id: u32) -> bool {
        let db = here.db;
        let old = here.notes.get(&id).zip(here.names.as_ref());
        let old = old.and_then(|(note, names)| Copy::read(db, names, note, String::new()).ok());
        let Some(old) = old else {
            return false;
        };
        fn version<'c>(copy: &'c Copy<'_>) -> Option<&'c [u8]> {
            let item = copy.items.iter().find(|i| i.name == AGENT_VERSION);
            item.map(|i| &i.data[..])
        }
        if let (Some(mine), Some(other)) = (version(self), version(&old)) {
            return mine == other;
        }
        let same = |a: &CopiedItem<'_>, b: &CopiedItem<'_>| {
            (a.name, a.word, a.flags, a.duplicate) == (b.name, b.word, b.flags, b.duplicate)
                && match (&a.file, &b.file) {
                    // Where the contents are and how they are encoded may differ.
                    (Some(x), Some(y)) => {
                        x.name == y.name
                            && a.data.get(12..) == b.data.get(12..)
                            && matches!(
                                (source.read_file_object(x), db.read_file_object(y)),
                                (Ok(x), Ok(y)) if x == y
                            )
                    }
                    (None, None) if a.object.is_some() => {
                        let object = |db: &Database, id: Option<u32>| {
                            // The class at the start may differ.
                            let object = db.object_record(id?)?.get(OBJECT_CLASS + 2..)?;
                            Some(object.to_vec())
                        };
                        b.object.is_some() && object(source, a.object) == object(db, b.object)
                    }
                    (None, None) => a.data == b.data,
                    _ => false,
                }
        };
        // The order says nothing except among items of the same name.
        fn sorted(items: &[CopiedItem<'_>]) -> Vec<usize> {
            let mut order: Vec<usize> = (0..items.len()).collect();
            order.sort_by_key(|&i| (items[i].name, items[i].duplicate));
            order
        }
        let (mine, others) = (sorted(&self.items), sorted(&old.items));
        mine.len() == others.len()
            && mine
                .iter()
                .zip(others)
                .all(|(&a, b)| same(&self.items[a], &old.items[b]))
    }

    /// Append the items to the record of a note. With `sequence` they all count
    /// as changed in this version of the note.
    fn add_items(
        &self,
        image: &mut Image<'_>,
        source: &Database,
        record: &mut Record,
        sequence: Option<u8>,
        numbers: &mut impl Iterator<Item = (u16, bool)>,
    ) -> Result<()> {
        for (item, (name, same_type)) in self.items.iter().zip(numbers) {
            let mut data = item.data.clone();
            if let Some(file) = &item.file {
                let (object, kept) = copy_file(image, source, file, self.class)
                    .map_err(|e| refuse(&self.title, format!("file '{}': {e}", file.name)))?;
                put_u32(&mut data, 2, object);
                if !kept {
                    let encoding = u16_of(&data, 10) & !0x000F;
                    put_u16(&mut data, 10, encoding, "file")?;
                }
            }
            if let Some(object) = item.object {
                let object = copy_object(image, source, object, self.class);
                let object = object.map_err(|e| refuse(&self.title, format!("{}: {e}", item.name)));
                put_u32(&mut data, 2, object?);
            }
            // Objects always have their type in the value.
            let (value, flag) = if same_type && item.word != type_word(FieldKind::Object) {
                (data, ITEM_NO_TYPE_WORD)
            } else {
                ([&item.word.to_le_bytes()[..], &data].concat(), 0)
            };
            let sequence = sequence.unwrap_or(item.sequence);
            record
                .add_raw(name, item.flags | flag, item.duplicate, sequence, value)
                .ok_or_else(|| refuse(&self.title, format!("'{}' is too long", item.name)))?;
        }
        Ok(())
    }

    fn read(db: &Database, names: &'a Bdb, note: &ResolvedNote, title: String) -> Result<Self> {
        let refuse = |detail: String| refuse(&title, detail);
        let walk = db.note_items_walk(note);
        let record = db.note_record(note).unwrap_or_default();
        if walk.stop != ItemWalkStop::Complete
            || !walk.unreached.is_empty()
            || walk.header_count_adjusted
        {
            return Err(refuse("is not completely readable".into()));
        }
        let header = &note.header;
        let mut originator = [0; ORIGINATOR_LEN];
        // At the same place in all versions.
        let stored = record.get(ORIGINATOR..ORIGINATOR + ORIGINATOR_LEN);
        originator.copy_from_slice(stored.ok_or_else(|| refuse("is damaged".into()))?);
        let mut items = Vec::new();
        for (i, item) in walk.items.iter().enumerate() {
            let name = names.name(item.name_id);
            let name = name.ok_or_else(|| refuse("has a field without a name".into()))?;
            let descriptor = usize::from(header.header_len) + 8 * i;
            let descriptor = record.get(descriptor..descriptor + 8);
            let descriptor = descriptor.ok_or_else(|| refuse("is damaged".into()))?;
            if item.type_flags & ITEM_SEALED != 0 {
                return Err(refuse(format!("'{name}' is encrypted")));
            }
            if item.is_damaged() {
                return Err(refuse(format!("'{name}' is damaged")));
            }
            let id = usize::from(item.name_id);
            let of_name = names
                .unk_class_bytes
                .get(id)
                .zip(names.unk_type_bytes.get(id));
            let word = if item.type_flags & ITEM_NO_TYPE_WORD != 0 {
                of_name.map(|(&class, &kind)| u16::from_be_bytes([class, kind]))
            } else if item.value.is_empty() && item.type_flags & ITEM_PLACEHOLDER != 0 {
                Some(0)
            } else {
                item.type_word()
            };
            let word = word.ok_or_else(|| refuse(format!("'{name}' is of unknown type")))?;
            let data = item.data().to_vec();
            let (mut file, mut object) = (None, None);
            if word == type_word(FieldKind::Object) {
                if LOCAL_OBJECTS.contains(&name) {
                    continue;
                }
                let value = [&word.to_le_bytes()[..], &data].concat();
                match data.get(..2).map(|kind| u16_of(kind, 0) & 0x1FFF) {
                    Some(FILE_OBJECT) => {
                        file = FileObject::parse(&value, false).filter(|_| data.len() >= 12);
                    }
                    Some(kind) if ALL_OBJECTS.contains(&kind) && data.len() >= 6 => {
                        object = Some(u32_of(&data, 2));
                    }
                    _ => {}
                }
                if file.is_none() && object.is_none() {
                    return Err(refuse(format!("'{name}' is an object of unknown type")));
                }
            }
            // Older databases may have the same number twice.
            let count = items
                .iter()
                .filter(|i: &&CopiedItem<'_>| i.name == name)
                .count();
            let duplicate =
                u8::try_from(count).map_err(|_| refuse(format!("'{name}' occurs too often")))?;
            items.push(CopiedItem {
                name,
                word,
                flags: item.type_flags & !(ITEM_COMPRESSED | ITEM_NO_TYPE_WORD),
                duplicate,
                sequence: descriptor[7],
                data,
                file,
                object,
            });
        }
        Ok(Self {
            class: class_of(db, note),
            flags: header.status_flags & KEPT_FLAGS,
            title,
            originator,
            items,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_database, create_document, FieldValue};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const LATER: Timedate = Timedate {
        inner_0: 6_100_000,
        inner_1: 2_470_000,
    };
    const SUMMARY: u16 = nsf_core::ITEM_SUMMARY;

    type Items = Vec<(&'static str, FieldKind, Vec<u8>)>;

    /// A new database with these design notes, given by class and items. The
    /// last eight bytes of their universal IDs are their number.
    fn database(notes: &[(u16, Items)]) -> Database {
        let raw = create_database("Design", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut image = Image::new(&db, Some(TIME)).unwrap();
        let mut index = IdIndex::locate(&image).unwrap();
        for (number, (class, items)) in notes.iter().enumerate() {
            let fields: Vec<_> = items.iter().map(|i| (i.0, type_word(i.1))).collect();
            let names = image.typed_name_numbers(&fields).unwrap();
            let id = take_data_id(&mut image).unwrap();
            let mut originator = [0x5A; ORIGINATOR_LEN];
            originator[8..16].copy_from_slice(&(number as u64 + 1).to_le_bytes());
            originator[16..20].copy_from_slice(&3u32.to_le_bytes());
            let mut record = Record::copy(id, &originator, *class, 0x4000, TIME).unwrap();
            for ((_, kind, data), (name, _)) in items.iter().zip(names) {
                let mut data = data.clone();
                if data == RUN_DATA || data == DONE {
                    let size = crate::attach::OBJECT_HEADER + data.len();
                    let header = crate::attach::object_header(*class, size);
                    let object = put_object(&mut image, &header, &data).unwrap();
                    put_u32(&mut data, 2, object);
                }
                if data == CONTAINER {
                    let object = view_index(&mut image);
                    put_u32(&mut data, 2, object);
                }
                if data == FILE_NOTE {
                    let object = store_object(&mut image, *class, b"contents").unwrap();
                    put_u32(&mut data, 2, object);
                }
                let value = [&type_word(*kind).to_le_bytes()[..], &data].concat();
                record.add_raw(name, SUMMARY, 0, 3, value).unwrap();
            }
            insert(&mut image, &mut index, id, &originator, record).unwrap();
            if class & CLASS_DEFAULT != 0 {
                put_u32(&mut image.bytes, default_place(*class), id);
            }
        }
        Database::open(&image.finish().unwrap()).unwrap()
    }

    /// The descriptor of the object that lists the pages of a view's index.
    const CONTAINER: [u8; 6] = [4, 0xC0, 0, 0, 0, 0];

    /// An index of two pages, 8 and 32 KB, as Notes creates it.
    fn view_index(image: &mut Image<'_>) -> u32 {
        let mut table = vec![0; 0x113 + 4 * 12];
        let size = table.len() as u32;
        table[0] = 0x1B;
        for (at, value) in [(2, size), (0x10B, 2), (0x10F, 4)] {
            put_u32(&mut table, at, value);
        }
        for (number, size) in [0x2000, 0x8000].into_iter().enumerate() {
            let at = image.allocate(size).unwrap();
            put_u32(&mut image.bytes, at, 0xFF00_0000 | number as u32);
            put_u32(&mut image.bytes, at + 4, size as u32);
            put_u32(&mut table, 0x113 + 12 * number, (at / 256) as u32);
        }
        put_object(image, &table, &[]).unwrap()
    }

    /// The descriptor of an attached file of eight bytes, "a.txt".
    const FILE_NOTE: [u8; 42] = {
        let mut out = [0; 42];
        out[6] = 5;
        out[16] = 8;
        let name = *b"a.txt";
        let mut i = 0;
        while i < 5 {
            out[36 + i] = name[i];
            i += 1;
        }
        out
    };

    fn text(name: &'static str, value: &str) -> (&'static str, FieldKind, Vec<u8>) {
        (name, FieldKind::Text, value.as_bytes().to_vec())
    }

    fn view(title: &str, flags: &str) -> Items {
        vec![text("$TITLE", title), text("$Flags", flags)]
    }

    fn source() -> Database {
        let mut form = view("Kunde", "");
        let reference = [&[1, 0][..], &[0x5A; 8], &2u64.to_le_bytes()].concat();
        form.push(("$Verweis", FieldKind::NoteRefList, reference));
        form.push(("$FILE", FieldKind::Object, FILE_NOTE.to_vec()));
        let mut folder = view("Ablage|Kurz", "FY");
        // Objects that stay behind. Their contents do not matter.
        for name in ["$Collection", "$FolderObject", "$FolderIDTable"] {
            folder.push((name, FieldKind::Object, vec![9, 0, 1, 1, 0, 0]));
        }
        database(&[
            (NoteClass::FORM, form),
            (NoteClass::VIEW | CLASS_DEFAULT, view("Alle", "Y")),
            (NoteClass::VIEW, folder),
            (NoteClass::FILTER, view("Daten", "X")),
            (NoteClass::FILTER, view("Bibliothek", "s")),
        ])
    }

    /// The descriptor of an object that is no file.
    const RUN_DATA: [u8; 8] = [8, 0, 0, 0, 0, 0, 0x65, 0x78];
    const DONE: [u8; 6] = [3, 0, 0, 0, 0, 0];

    fn agent(flags: &str, version: u8) -> (u16, Items) {
        let mut items = view("Aufgabe", flags);
        items.push(text(
            "$AssistFlags",
            if version % 2 == 0 { "s" } else { "Es" },
        ));
        items.push(("$AssistVersion", FieldKind::Time, vec![version; 8]));
        items.push(("$AssistRunInfo", FieldKind::Object, RUN_DATA.to_vec()));
        items.push(("$LeftToDo", FieldKind::Object, DONE.to_vec()));
        items.push(text("$AssistAction_Ex\0", "a name with a zero byte"));
        (NoteClass::FILTER, items)
    }

    /// Contents of the object of an item, without its header.
    fn object<'a>(db: &'a Database, id: u32, name: &str) -> &'a [u8] {
        let object = u32_of(&values(db, id, name)[0], 2);
        let object = db.object_record(object).unwrap();
        assert_eq!(u16_of(object, OBJECT_CLASS), usize::from(NoteClass::FILTER));
        &object[crate::attach::OBJECT_HEADER..]
    }

    #[test]
    fn agents_get_a_copy_with_their_objects() {
        let outline = (NoteClass::FILTER, view("Gliederung", "m34"));
        let source = database(&[agent("f3S", 1), outline]);
        let target = open(&create_database("Ziel", LATER).unwrap());
        assert_ne!(target.bytes()[HEADER_NO_AGENTS] & NO_AGENTS, 0);
        let db = open(&copy_design(&target, &source, &ids(&source), LATER).unwrap());
        assert_eq!(db.bytes()[HEADER_NO_AGENTS] & NO_AGENTS, 0);
        let copies = design_elements(&db).unwrap();
        assert_eq!(copies.len(), 2);
        let id = copies[0].note_id;
        assert_eq!(values(&db, id, "$AssistFlags"), [b"Es"]);
        assert_eq!(object(&db, id, "$AssistRunInfo"), RUN_DATA);
        assert_eq!(object(&db, id, "$LeftToDo"), DONE);
        assert_eq!(values(&db, id, "$AssistAction_Ex\0").len(), 1);
        // Notes is told to build the index of names anew.
        let mut image = Image::new(&db, None).unwrap();
        invalidate_names(&mut image).unwrap();
        assert_eq!(image.bytes, db.bytes());
        // Another language makes no other agent.
        let other = database(&[agent("fL3S", 3)]);
        assert!(copy_design(&db, &other, &ids(&other), LATER).is_err());
    }

    #[test]
    fn an_agent_is_replaced_if_its_version_differs() {
        use DesignAction::{Replaced, Unchanged};
        let target = database(&[agent("f3S", 1)]);
        let id = ids(&target)[0];
        let update = |mut new: (u16, Items)| {
            // Switched on or off, but the version is the same.
            new.1.push(text("$Neu", &"x".repeat(5000)));
            let new = database(&[new]);
            update_design(&target, &new, &ids(&new), false, LATER).unwrap()
        };
        let same = update(agent("fL3S", 1));
        assert_eq!(same.elements, [(id, Unchanged)]);
        let newer = update(agent("fL3S", 2));
        assert_eq!(newer.elements, [(id, Replaced)]);
        let db = open(&newer.image);
        assert_eq!(values(&db, id, "$AssistFlags"), [b"s"]);
        assert_eq!(object(&db, id, "$AssistRunInfo"), RUN_DATA);
        // The old objects are gone.
        for name in ["$AssistRunInfo", "$LeftToDo"] {
            let old = u32_of(&values(&target, id, name)[0], 2);
            assert!(db.object_record(old).is_none(), "{name}");
        }
    }

    #[test]
    fn a_database_has_one_script() {
        let old = database(&[(NoteClass::FILTER, view("Database Script", "t34Q"))]);
        let new = database(&[
            (NoteClass::FORM, view("Kunde", "")),
            (NoteClass::FILTER, view("Datenbankskript", "t34Q")),
        ]);
        let script = &ids(&new)[1..];
        assert!(copy_design(&old, &new, script, LATER).is_err());
        let update = update_design(&old, &new, script, false, LATER).unwrap();
        assert_eq!(actions(&update), [DesignAction::Replaced]);
    }

    fn ids(db: &Database) -> Vec<u32> {
        let elements = design_elements(db).unwrap();
        elements.iter().map(|e| e.note_id).collect()
    }

    fn item_names(db: &Database, id: u32) -> Vec<String> {
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        let items = db.note_items(note);
        let name = |i: &NoteItem<'_>| names.name(i.name_id).unwrap().to_owned();
        items.iter().map(name).collect()
    }

    #[test]
    fn forms_and_views_get_a_copy() {
        let source = source();
        let found = design_elements(&source).unwrap();
        let titles: Vec<_> = found.iter().map(|e| &e.title[..]).collect();
        assert_eq!(titles, ["Kunde", "Alle", "Ablage|Kurz", "Bibliothek"]);

        let raw = create_database("Ziel", LATER).unwrap();
        let empty = Database::open(&raw).unwrap();
        let fields = [("Form", FieldValue::Text("Kunde"))];
        let with_document = create_document(&empty, &fields, LATER).unwrap().image;
        let target = Database::open(&with_document).unwrap();
        let raw = copy_design(&target, &source, &ids(&source), LATER).unwrap();
        let db = Database::open(&raw).unwrap();

        let copies = design_elements(&db).unwrap();
        let of = |e: &DesignElement| (e.title.clone(), e.flags.clone(), e.class);
        assert_eq!(
            copies.iter().map(of).collect::<Vec<_>>(),
            found.iter().map(of).collect::<Vec<_>>()
        );
        // The view is the default one, and known as such in the file header.
        assert_eq!(u32_of(&raw, HEADER_DEFAULTS + 8), copies[1].note_id);
        assert_eq!(
            item_names(&db, copies[2].note_id),
            ["$TITLE", "$Flags"],
            "a folder without its documents"
        );

        // In another database the first half of the universal ID changes, also
        // where one element refers to another. The version stays.
        let notes = db.enumerate_notes().unwrap().notes;
        let form = notes.iter().find(|n| n.rrv_identifier == copies[0].note_id);
        let form = form.unwrap();
        let record = db.note_record(form).unwrap();
        let unid = &record[ORIGINATOR..ORIGINATOR + 16];
        assert_eq!(unid[..8], raw[HEADER_DATABASE_ID]);
        assert_eq!(unid[8..], 1u64.to_le_bytes());
        assert_eq!(form.header.sequence_number, 3);
        let items = db.note_items(form);
        let reference = items[2].data();
        assert_eq!(reference[2..10], raw[HEADER_DATABASE_ID]);
        assert_eq!(reference[10..18], 2u64.to_le_bytes());

        let files = db.file_objects(form);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "a.txt");
        assert_eq!(db.read_file_object(&files[0]).unwrap(), b"contents");
        assert_eq!(notes.len(), 6, "the document is still there");
    }

    #[test]
    fn a_replica_keeps_the_universal_ids() {
        let source = source();
        let mut raw = create_database("Ziel", LATER).unwrap();
        raw[HEADER_REPLICA_ID].copy_from_slice(&source.bytes()[HEADER_REPLICA_ID]);
        let target = Database::open(&raw).unwrap();
        let raw = copy_design(&target, &source, &ids(&source)[..1], LATER).unwrap();
        let db = Database::open(&raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let record = db.note_record(&notes[0]).unwrap();
        assert_eq!(record[ORIGINATOR..ORIGINATOR + 8], [0x5A; 8]);
    }

    #[test]
    fn a_default_view_stays_the_default() {
        let own = (NoteClass::VIEW | CLASS_DEFAULT, view("Eigene", "Y"));
        let source = source();
        let target = Database::open(&create_database("Ziel", LATER).unwrap()).unwrap();
        let first = database(&[own]);
        let raw = copy_design(&target, &first, &ids(&first), LATER).unwrap();
        let place = u32_of(&raw, HEADER_DEFAULTS + 8);
        assert_ne!(place, 0);
        let target = Database::open(&raw).unwrap();
        let raw = copy_design(&target, &source, &ids(&source), LATER).unwrap();
        assert_eq!(u32_of(&raw, HEADER_DEFAULTS + 8), place);
        let db = Database::open(&raw).unwrap();
        let default = |e: &&DesignElement| e.class.0 & CLASS_DEFAULT != 0;
        let elements = design_elements(&db).unwrap();
        assert_eq!(elements.iter().filter(default).count(), 1);
    }

    #[test]
    fn unsuitable_elements_are_refused() {
        let source = source();
        let target = Database::open(&create_database("Ziel", LATER).unwrap()).unwrap();
        let all = ids(&source);
        let copy = |db: &Database, ids: &[u32]| copy_design(db, &source, ids, LATER);
        assert!(copy(&target, &[all[0], all[0]]).is_err(), "given twice");
        assert!(copy(&target, &[0x8F6]).is_err(), "no such note");
        let notes = source.enumerate_notes().unwrap().notes;
        let data = notes.iter().find(|n| !all.contains(&n.rrv_identifier));
        assert!(copy(&target, &[data.unwrap().rrv_identifier]).is_err());

        let once = Database::open(&copy(&target, &all).unwrap()).unwrap();
        assert!(copy(&once, &all[..1]).is_err(), "the same title");

        let unknown = vec![text("$TITLE", "X"), ("$Neu", FieldKind::Object, vec![7; 6])];
        let unknown = database(&[(NoteClass::FORM, unknown)]);
        let error = copy_design(&target, &unknown, &ids(&unknown), LATER).unwrap_err();
        assert!(error.to_string().contains("$Neu"), "{error}");
    }

    fn open(raw: &[u8]) -> Database {
        Database::open(raw).unwrap()
    }

    fn values(db: &Database, id: u32, name: &str) -> Vec<Vec<u8>> {
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        let items = db.note_items(note).into_iter();
        items
            .filter(|i| names.name(i.name_id) == Some(name))
            .map(|i| i.data().to_vec())
            .collect()
    }

    fn header(db: &Database, id: u32) -> nsf_core::NoteHeader {
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id);
        note.unwrap().header
    }

    fn actions(update: &DesignUpdate) -> Vec<DesignAction> {
        update.elements.iter().map(|e| e.1).collect()
    }

    #[test]
    fn an_element_is_replaced_in_its_place() {
        use DesignAction::{Added, Replaced, Unchanged};
        let first = source();
        let target = open(&create_database("Ziel", LATER).unwrap());
        let target = open(&copy_design(&target, &first, &ids(&first), LATER).unwrap());
        let before = design_elements(&target).unwrap();

        // The second version: another alias, a long value instead of the file, a
        // folder with other settings, and a new view that the form refers to.
        let mut form = view("Kunde|Neu", "");
        let reference = [&[2, 0][..], &[0x5A; 8], &2u64.to_le_bytes()].concat();
        let reference = [&reference[..], &[0x5A; 8], &5u64.to_le_bytes()].concat();
        form.push(("$Verweis", FieldKind::NoteRefList, reference));
        form.push(text("$Lang", &"x".repeat(9000)));
        let second = database(&[
            (NoteClass::FORM, form),
            (NoteClass::VIEW | CLASS_DEFAULT, view("Alle", "Y")),
            (NoteClass::VIEW, view("ABLAGE|Kurz", "FYT")),
            (NoteClass::FILTER, view("Bibliothek", "s")),
            (NoteClass::VIEW, view("Neue Ansicht", "Y")),
        ]);
        let free = |db: &Database| {
            let bitmap = Image::new(db, None).unwrap().bitmap;
            bitmap.iter().map(|b| b.count_ones()).sum::<u32>()
        };
        let update = update_design(&target, &second, &ids(&second), false, TIME).unwrap();
        assert_eq!(
            actions(&update),
            [Replaced, Unchanged, Replaced, Unchanged, Added]
        );
        let db = open(&update.image);
        let after = design_elements(&db).unwrap();
        assert_eq!(after.len(), 5);
        let old = |i: usize| before[i].note_id;
        assert_eq!(update.elements[0].0, old(0));
        assert_eq!(update.elements[2].0, old(2));
        assert_eq!(update.elements[4].0, after[4].note_id);
        assert_eq!(after[0].title, "Kunde|Neu");

        let (was, is) = (header(&target, old(0)), header(&db, old(0)));
        assert_eq!(is.unid_hex(), was.unid_hex());
        assert_eq!(is.sequence_number, was.sequence_number + 1);
        assert_eq!(is.added_to_file, was.added_to_file);
        assert_eq!(
            header(&db, old(1)).sequence_number,
            header(&target, old(1)).sequence_number
        );
        assert_eq!(
            item_names(&db, old(0)),
            ["$TITLE", "$Flags", "$Verweis", "$Lang"]
        );
        assert_eq!(values(&db, old(0), "$Lang")[0].len(), 9000);
        // Its file is gone; the long value needs more pages than that.
        assert!(free(&db) < free(&target));
        let known = values(&target, old(0), "$Verweis")[0][2..18].to_vec();
        assert_eq!(values(&db, old(0), "$Verweis")[0][2..18], known);

        // Back to the first version, and nothing more to do after that.
        let update = update_design(&db, &first, &ids(&first), false, LATER).unwrap();
        assert_eq!(actions(&update), [Replaced, Unchanged, Replaced, Unchanged]);
        let db = open(&update.image);
        let form = db.enumerate_notes().unwrap().notes;
        let form = form.iter().find(|n| n.rrv_identifier == old(0)).unwrap();
        let files = db.file_objects(form);
        assert_eq!(db.read_file_object(&files[0]).unwrap(), b"contents");
        let update = update_design(&db, &first, &ids(&first), false, LATER).unwrap();
        assert_eq!(actions(&update), [Unchanged; 4]);
    }

    #[test]
    fn index_and_documents_of_a_folder_stay() {
        // The test database keeps these objects; `copy_design` would not.
        let mut folder = view("Ablage", "FY");
        for name in ["$Collection", "$FolderObject", "$FolderIDTable"] {
            folder.push((name, FieldKind::Object, vec![9, 0, 1, 1, 0, 0]));
        }
        let target = database(&[(NoteClass::VIEW, folder)]);
        let new = database(&[(NoteClass::VIEW, view("Ablage", "FYT"))]);
        let id = ids(&target)[0];
        let update = update_design(&target, &new, &ids(&new), false, LATER).unwrap();
        let db = open(&update.image);
        assert_eq!(update.elements, [(id, DesignAction::Replaced)]);
        assert_eq!(values(&db, id, "$Flags"), [b"FYT"]);
        for name in ["$Collection", "$FolderObject", "$FolderIDTable"] {
            assert_eq!(values(&db, id, name), values(&target, id, name));
        }
    }

    fn free_pages(db: &Database) -> u32 {
        let map = db.allocation_map().unwrap().unwrap();
        map.as_bytes().iter().map(|b| b.count_ones()).sum()
    }

    #[test]
    fn deleting_nothing_changes_nothing() {
        let raw = create_database("Test", TIME).unwrap();
        let db = Database::open(&raw).unwrap();
        assert_eq!(delete_design(&db, &[], TIME).unwrap(), raw);
    }

    #[test]
    fn deleted_elements_leave_a_stub_and_free_their_space() {
        let mut form = view("Kunde", "");
        form.push(("$FILE", FieldKind::Object, FILE_NOTE.to_vec()));
        let mut indexed = view("Kunden", "Y");
        indexed.push(("$ViewContainer", FieldKind::Object, CONTAINER.to_vec()));
        let default = NoteClass::VIEW | CLASS_DEFAULT;
        let db = database(&[
            (NoteClass::FORM, form),
            (default, indexed),
            agent("f3S", 1),
            (NoteClass::FORM, view("Bleibt", "P")),
        ]);
        let all = ids(&db);
        // One page each for the file and the two objects of the agent, two for
        // the list of pages with its 323 bytes; 8 and 32 KB for the index.
        let cases = [(0, 1), (1, 2 + 32 + 128), (2, 2)];
        for (at, pages) in cases {
            let raw = delete_design(&db, &all[at..=at], LATER).unwrap();
            let after = open(&raw);
            assert_eq!(free_pages(&after), free_pages(&db) + pages, "{at}");
            let mut left = all.clone();
            left.remove(at);
            assert_eq!(ids(&after), left);
            let find = |db: &Database| {
                let notes = db.enumerate_notes().unwrap().notes;
                *notes.iter().find(|n| n.rrv_identifier == all[at]).unwrap()
            };
            let (old, new) = (find(&db).header, find(&after).header);
            assert_eq!((new.header_len, new.status_flags), (64, 3));
            assert_eq!(new.note_class, old.note_class);
            assert_eq!(new.unid_hex(), old.unid_hex());
            assert_eq!(new.sequence_number, old.sequence_number + 1);
            for place in HEADER_DESIGN_TIMES {
                let time = Timedate::from_bytes(&raw[place..place + 8]).unwrap();
                assert_eq!(time.inner_0, LATER.inner_0 + 1);
            }
            assert!(delete_design(&after, &all[at..=at], LATER).is_err());
        }
        let raw = delete_design(&db, &all, LATER).unwrap();
        assert!(ids(&open(&raw)).is_empty());
        assert!(delete_design(&db, &[all[0], all[0]], LATER).is_err());
        assert!(delete_design(&db, &[0xFFF0], LATER).is_err());
    }

    #[test]
    fn a_damaged_view_index_is_refused() {
        let mut indexed = view("Kunden", "Y");
        indexed.push(("$ViewContainer", FieldKind::Object, CONTAINER.to_vec()));
        let db = database(&[(NoteClass::VIEW, indexed)]);
        let id = ids(&db)[0];
        let object = u32_of(&values(&db, id, "$ViewContainer")[0], 2);
        let table = db.object_record(object).unwrap();
        let table = table.as_ptr() as usize - db.bytes().as_ptr() as usize;
        let first = u32_of(db.bytes(), table + 0x113);
        // Signature, size, number of pages, a page used twice, one outside.
        for (at, value) in [
            (0, 0x1C),
            (2, 5),
            (0x10B, 5),
            (0x10B, u32::MAX),
            (0x113 + 12, first),
            (0x113, u32::MAX),
        ] {
            let mut raw = db.bytes().to_vec();
            put_u32(&mut raw, table + at, value);
            assert!(delete_design(&open(&raw), &[id], LATER).is_err(), "{at:X}");
        }
    }

    #[test]
    fn a_deleted_element_can_be_copied_back() {
        let db = database(&[(NoteClass::FORM, view("Kunde", ""))]);
        let all = ids(&db);
        assert!(copy_design(&db, &db, &all, LATER).is_err());
        let deleted = open(&delete_design(&db, &all, LATER).unwrap());
        let after = open(&copy_design(&deleted, &db, &all, LATER).unwrap());
        let elements = design_elements(&after).unwrap();
        assert_eq!(elements.len(), 1);
        assert_eq!(elements[0].title, "Kunde");
        let unid = |db: &Database| universal_ids(db).unwrap()[&ids(db)[0]];
        assert_ne!(unid(&after), unid(&db));
    }

    #[test]
    fn a_folder_is_taken_off_the_list_of_folders() {
        let db = database(&[]);
        let mut image = Image::new(&db, None).unwrap();
        remove_folder(&mut image, &[1; 16]).unwrap();
        let start = image.body.len();
        image.body.extend([0xF1, 0xF1, 1, 0, 3, 0, 0, 0]);
        for number in 1..=3 {
            image.body.extend([number; FOLDER_ENTRY]);
        }
        image.body.extend([0; 10]);
        image.layout.folder_directory = start..image.body.len();
        image.body_changed = false;
        remove_folder(&mut image, &[4; 16]).unwrap();
        assert!(!image.body_changed);
        remove_folder(&mut image, &[2; 16]).unwrap();
        assert!(image.body_changed);
        let list = &image.body[start..];
        assert_eq!(list[4], 2);
        assert_eq!(list[8..34], [1; FOLDER_ENTRY]);
        assert_eq!(list[34..60], [3; FOLDER_ENTRY]);
        assert!(list[60..].iter().all(|&b| b == 0));
        for (at, value) in [(0, 0), (4, 200), (7, 0xFF)] {
            let old = std::mem::replace(&mut image.body[start + at], value);
            assert!(remove_folder(&mut image, &[1; 16]).is_err());
            image.body[start + at] = old;
        }
    }

    #[test]
    fn a_refresh_removes_what_the_source_does_not_have() {
        let default = NoteClass::VIEW | CLASS_DEFAULT;
        let filler = || (NoteClass::FILTER, view("Daten", "X"));
        let old = database(&[
            (NoteClass::FORM, view("Kunde", "")),
            (NoteClass::FORM, view("Alt", "")),
            (NoteClass::FORM, view("Eigene", "P")),
            (NoteClass::VIEW, view("Privat", "YV")),
            (NoteClass::FORM, view("", "")),
            (default, view("Alte Ansicht", "Y")),
        ]);
        // Copied, because this also enters the default view in the header.
        let empty = open(&create_database("Ziel", TIME).unwrap());
        let old = open(&copy_design(&empty, &old, &ids(&old), TIME).unwrap());
        let mut notes: Vec<_> = (0..6).map(|_| filler()).collect();
        assert!(obsolete_design(&old, &database(&notes)).is_err());
        notes.push((NoteClass::FORM, view("kunde", "D")));
        notes.push((default, view("Neue Ansicht", "Y")));
        let new = database(&notes);
        let obsolete = obsolete_design(&old, &new).unwrap();
        let titles: Vec<_> = obsolete.iter().map(|e| &e.title[..]).collect();
        assert_eq!(titles, ["Alt", "Alte Ansicht"]);
        let obsolete: Vec<_> = obsolete.iter().map(|e| e.note_id).collect();

        let raw = delete_design(&old, &obsolete, LATER).unwrap();
        // As with Notes, the header still names the deleted view.
        assert_eq!(u32_of(&raw, HEADER_DEFAULTS + 8), obsolete[1]);
        let update = update_design(&open(&raw), &new, &ids(&new), true, LATER).unwrap();
        let db = open(&update.image);
        let added = update.elements[1].0;
        assert_eq!(u32_of(&update.image, HEADER_DEFAULTS + 8), added);
        let elements = design_elements(&db).unwrap();
        let added = elements.iter().find(|e| e.note_id == added).unwrap();
        assert_eq!(added.class.0, default);
        assert!(obsolete_design(&db, &new).unwrap().is_empty());
    }

    #[test]
    fn each_element_gets_a_time_of_its_own() {
        let elements = ["Eins", "Zwei", "Drei"].map(|t| (NoteClass::FORM, view(t, "D")));
        let source = database(&elements);
        let new = copy_design(&database(&[]), &source, &ids(&source), LATER).unwrap();
        let times = |image: &[u8]| {
            let db = open(image);
            let notes = db.enumerate_notes().unwrap().notes;
            let is_index =
                |n: &&ResolvedNote| n.header.note_class.of_element() == NoteClass::DESIGN;
            let mut times: Vec<_> = notes
                .iter()
                .filter(|n| !is_index(n))
                .map(|n| n.header.modification_time.sort_key())
                .filter(|&t| t >= LATER.sort_key())
                .collect();
            times.sort();
            let last = Timedate::from_bytes(&image[HEADER_DESIGN_TIMES[0]..][..8]).unwrap();
            assert_eq!(times.last(), Some(&last.sort_key()));
            times.dedup();
            times.len()
        };
        assert_eq!(times(&new), 3);
        let db = open(&new);
        let deleted = delete_design(&db, &ids(&db), LATER).unwrap();
        assert_eq!(times(&deleted), 3);
    }

    #[test]
    fn protected_elements_stay_on_request() {
        let target = database(&[(NoteClass::FORM, view("Kunde", "P"))]);
        let new = database(&[(NoteClass::FORM, view("Kunde", "D"))]);
        let update =
            |keep| actions(&update_design(&target, &new, &ids(&new), keep, LATER).unwrap());
        assert_eq!(update(true), [DesignAction::Kept]);
        assert_eq!(update(false), [DesignAction::Replaced]);
    }

    #[test]
    fn only_elements_of_the_same_kind_are_replaced() {
        use DesignAction::{Added, Replaced};
        // The databases have different IDs in common; a number says which note
        // it is. Here every element of the new one has a number of its own.
        let filler = || (NoteClass::FILTER, view("Daten", "X"));
        let old = database(&[
            (NoteClass::FORM, view("A", "")),
            (NoteClass::FORM, view("B", "Cn")),
            (NoteClass::FORM, view("Doppelt|x", "")),
            (NoteClass::FORM, view("Doppelt|y", "")),
        ]);
        let update = |flags: &str, title: &str| {
            let notes = [
                filler(),
                filler(),
                filler(),
                filler(),
                (NoteClass::FORM, view(title, flags)),
            ];
            let new = database(&notes);
            update_design(&old, &new, &ids(&new), false, LATER).map(|u| actions(&u))
        };
        assert_eq!(update("U", "a").unwrap(), [Added], "a subform");
        assert_eq!(update("34D", "a").unwrap(), [Replaced]);
        assert_eq!(update("Cw", "B").unwrap(), [Added], "for browsers");
        assert_eq!(update("Dn", "B").unwrap(), [Replaced]);
        assert_eq!(update("", "Doppelt|Y").unwrap(), [Replaced]);
        assert!(update("", "Doppelt").is_err(), "one of two");

        // Two with the same title are only replaced together.
        let twice = |flags| (0..2).map(move |_| (NoteClass::FORM, view("Gleich", flags)));
        let old = database(&twice("").collect::<Vec<_>>());
        let second = [filler(), filler()].into_iter().chain(twice("D"));
        let second = database(&second.collect::<Vec<_>>());
        let new = ids(&second);
        assert!(update_design(&old, &second, &new[..1], false, LATER).is_err());
        let update = update_design(&old, &second, &new, false, LATER).unwrap();
        assert_eq!(actions(&update), [Replaced, Replaced]);
        assert_eq!(ids(&open(&update.image)).len(), 2);
    }

    #[test]
    fn a_damaged_source_does_not_panic() {
        let mut notes = vec![agent("f3S", 1), agent("fL3", 2)];
        notes[1].1[0] = text("$TITLE", "Andere");
        notes.push((NoteClass::FORM, {
            let mut form = view("Kunde", "");
            let reference = [&[1, 0][..], &[0x5A; 8], &2u64.to_le_bytes()].concat();
            form.push(("$Verweis", FieldKind::NoteRefList, reference));
            form.push(("$FILE", FieldKind::Object, FILE_NOTE.to_vec()));
            form
        }));
        notes.push((NoteClass::VIEW, view("Alle", "Y")));
        let source = database(&notes);
        let target = Database::open(&create_database("Ziel", LATER).unwrap()).unwrap();
        let notes = source.enumerate_notes().unwrap().notes;
        let bytes = source.bytes();
        let records: Vec<usize> = notes
            .iter()
            .map(|n| source.note_record(n).unwrap().as_ptr() as usize - bytes.as_ptr() as usize)
            .collect();
        let mut state = 1u32;
        let mut next = |limit: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as usize % limit
        };
        let all = ids(&source);
        let mut copied = 0;
        for round in 0..50 {
            let mut raw = bytes.to_vec();
            for _ in 0..1 + round % 4 {
                let at = records[next(records.len())] + next(400);
                raw[at] ^= 1 << next(8);
            }
            let Ok(db) = Database::open(&raw) else {
                continue;
            };
            let Ok(elements) = design_elements(&db) else {
                continue;
            };
            let _ = update_design(&db, &source, &all, false, LATER);
            for e in elements {
                let _ = update_design(&source, &db, &[e.note_id], false, LATER);
                if let Ok(raw) = copy_design(&target, &db, &[e.note_id], LATER) {
                    let copy = Database::open(&raw).unwrap();
                    assert_eq!(design_elements(&copy).unwrap().len(), 1);
                    copied += 1;
                }
            }
        }
        assert!(copied > 20, "{copied}");
    }

    /// A database with forms, each with a title and a language.
    fn forms(first: u8, forms: &[(&str, &str)]) -> Database {
        let notes = forms.iter().enumerate().map(|(at, (title, language))| {
            let mut items = view(title, "");
            items.push(("$Number", FieldKind::Number, vec![first + at as u8; 8]));
            if !language.is_empty() {
                items.push(text(LANGUAGE, language));
            }
            (NoteClass::FORM, items)
        });
        // Other universal IDs in each database.
        let skipped = (0..first).map(|_| (NoteClass::FILTER, view("Daten", "X")));
        database(&skipped.chain(notes).collect::<Vec<_>>())
    }

    /// The titles and languages, and the value of `$Number`.
    fn variants(db: &Database) -> Vec<(String, String, u8)> {
        let all = design_elements(db).unwrap().into_iter();
        let number = |id| values(db, id, "$Number")[0][0];
        let mut all: Vec<_> = all
            .map(|e| (e.title, e.language, number(e.note_id)))
            .collect();
        all.sort();
        all
    }

    fn expected(all: &[(&str, &str, u8)]) -> Vec<(String, String, u8)> {
        let all = all.iter();
        all.map(|(a, b, c)| ((*a).to_owned(), (*b).to_owned(), *c))
            .collect()
    }

    #[test]
    fn elements_in_other_languages_are_copied() {
        let target = forms(10, &[("A", "de"), ("B", "")]);
        let copy = |source: &Database| copy_design(&target, source, &ids(source), LATER);
        let new = open(&copy(&forms(20, &[("A", "en"), ("A", "fr")])).unwrap());
        let all = [
            ("A", "de", 10),
            ("A", "en", 20),
            ("A", "fr", 21),
            ("B", "", 11),
        ];
        assert_eq!(variants(&new), expected(&all));
        for (title, language) in [("A", "de"), ("A", "DE"), ("A", ""), ("B", "de"), ("B", "")] {
            let error = copy(&forms(20, &[(title, language)])).unwrap_err();
            assert!(error.to_string().contains("of this name"), "{error}");
        }
    }

    #[test]
    fn elements_are_replaced_by_those_in_the_same_language() {
        use DesignAction::{Added, Replaced};
        let update = |target: &Database, source: &Database, full| {
            let new = update_design(target, source, &ids(source), full, LATER).unwrap();
            (actions(&new), variants(&open(&new.image)))
        };
        // In another order, and with one more.
        let target = forms(10, &[("A", "de"), ("A", "en"), ("B", "de")]);
        let source = forms(20, &[("A", "EN"), ("A", "fr"), ("A", "de")]);
        let (done, new) = update(&target, &source, false);
        assert_eq!(done, [Replaced, Added, Replaced]);
        let all = [
            ("A", "EN", 20),
            ("A", "de", 22),
            ("A", "fr", 21),
            ("B", "de", 12),
        ];
        assert_eq!(new, expected(&all));

        // Another language is another element.
        let source = forms(20, &[("B", "en")]);
        let (done, new) = update(&target, &source, false);
        assert_eq!(done, [Added]);
        assert_eq!(new.len(), 4);

        // One got its language later, or lost it.
        for (old, language) in [("", "de"), ("de", "")] {
            let target = forms(10, &[("A", old)]);
            let (done, new) = update(&target, &forms(20, &[("A", language)]), false);
            assert_eq!(done, [Replaced], "{old} -> {language}");
            assert_eq!(new, expected(&[("A", language, 20)]));
        }
        // It is not known which of the two the one without a language is.
        let source = forms(20, &[("A", "")]);
        let (done, new) = update(&target, &source, false);
        assert_eq!(done, [Added]);
        assert_eq!(new.len(), 4);
    }
}

//! Write the stored index of a view.
//!
//! An index consists of pages with B-trees, a table that says where the pages
//! are, and an object with the state of the index. All trees are built anew from
//! the calculated contents of the view. The pages keep their places as far as
//! possible. If there is no index for the current design of the view, an empty
//! one is stored first and then filled.
//!
//! See `docs/format-notes.md` for the layout.

use std::collections::{HashMap, HashSet};

use nsf_core::{
    Database, Error, FieldKind, IndexDocument, IndexGroup, IndexRow, IndexSorting, IndexValues,
    NoteClass, ResolvedNote, Result, Settings, Timedate, ViewContents, ViewIndex, ViewValue,
    ITEM_SUMMARY,
};

use crate::attach::put_object;
use crate::edit::{
    advance_time, check_version, damaged, find_note, put_time, put_u16, put_u32, store, u16_of,
    u32_of, with_zone, Image, HEADER_DOCUMENT_TIME,
};
use crate::index::view_pages;
use crate::names::type_word;
use crate::pages::PAGE;
use crate::record::Record;

const PAGE_SIZE: usize = 0x2000;
const VALUE_PAGE_SIZE: usize = 0x8000;
const PAGE_HEADER: usize = 0x20;
const SECTOR: usize = 512;
/// Room for data in a page that is one single node or piece of data.
const BODY: usize = PAGE_SIZE - PAGE_HEADER;
/// The largest object in a page with slots.
const MAX_OBJECT: usize = BODY - 4;
/// A reference has 8 bits for the slot. Notes uses fewer than 200.
const MAX_SLOTS: usize = 192;
/// How many of the last pages are searched for free space.
const OPEN_PAGES: usize = 4;

/// The page with values that several rows share: where the values start and
/// end, and the end of the table of their places, which grows downwards.
const VALUES: usize = 0x58;
const FIRST_VALUE: usize = 0x17;
const VALUES_END: usize = VALUE_PAGE_SIZE - VALUES;
const MAX_SHARED: usize = 34;

const ROOT: usize = 0x2C;
const NODE_HEADER: usize = 16;
const ENTRY: usize = 28;
/// In a leaf of the tree of note IDs.
const SHORT_ENTRY: usize = 24;
/// Larger trees have more than one node, each in its own page. They are not
/// filled completely, so that Notes can add rows without dividing them.
const MAX_SMALL_NODE: usize = 4000;
const NODE_FILL: usize = 7300;
/// Rows that are larger than this have their data outside the node.
const MAX_INLINE: usize = 480;
const NOWHERE: u32 = u32::MAX;

const CATEGORY: u32 = 0x8000_0000;
/// Numbers of categories are multiples of 4 below the bits for the level.
const MAX_CATEGORIES: u32 = 0x00FF_FFFF / 4;
/// Columns with a bit in the mask of a record. Later ones always have a size.
const MASKED_COLUMNS: usize = 24;

/// Offsets in the object of `$Collection`.
const SORTINGS: usize = 0x7B;
const SORTINGS_SIZE: usize = 0x7D;
const FORMULA_SIZE: usize = 0x7F;
const TOTALS_SIZE: usize = 0x81;
const ID_TABLE_SIZE: usize = 0x87;
/// Position of the names of the columns in the formula, then the class of the
/// notes that the view shows.
const NAMES: usize = 0x8B;
const LAST_CATEGORY: usize = 0x8F;
const NOTE_ID_SLOT: usize = 0x93;
const RESPONSE_SLOT: usize = 0x97;
const UPDATED: [usize; 2] = [0x9F, 0xA7];
/// Version of the library that sorts by the rules of Unicode. Only views with
/// that sorting have it.
const COLLATOR_VERSION: usize = 0xC9;
const UNICODE_VERSION: [u8; 4] = [0x00, 0x3A, 0x31, 0x06];
/// The language of the sorting and its kind.
const LANGUAGE: usize = 0xCF;
const MAX_LANGUAGE: usize = 32;
/// Notes removes an index that nobody has used until this time.
const EXPIRES: usize = 0xF7;
/// How many days after its last use that is, unless the design says otherwise.
const DAYS: u32 = 45;
const TICKS_PER_HOUR: u64 = 360_000;
/// Notes builds an index anew if it has this flag and another checksum.
const FLAGS: usize = 0x77;
const HAS_CHECKSUM: u8 = 0x40;
const CHECKSUM: usize = 0x103;
const OPTIONS: usize = 0x119;
/// The view has a document that is a conflict.
const HAS_CONFLICT: u8 = 0x01;
const VIEW_CHANGED: usize = 0x11B;
/// The sum of all bytes of the formula of the view.
const SELECTION_SUM: usize = 0x12B;
const FORMULA: usize = 0x153;
/// A table of note IDs without entries.
const EMPTY_TABLE: [u8; 18] = [4, 0, 0, 0, 0, 0, 0, 0, 0x41, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const OBJECT_HEADER: usize = 0x73;
const OBJECT_TYPE: usize = 0x63;
const STATE_HEAD: [u8; 11] = [0x1B, 0, 0, 0, 0, 0, 8, 0, 0, 0, 4];
/// Such objects grow in steps of this size.
const COLLECTION_STEP: usize = 0x400;

/// Offsets in the object of `$ViewContainer`.
const TABLE_COUNT: usize = 0x10B;
const TABLE_CAPACITY: usize = 0x10F;
const TABLE_ENTRIES: usize = 0x113;
const TABLE_ENTRY: usize = 12;
const TABLE_HEAD: [u8; 11] = [0x1B, 0, 0, 0, 0, 0, 8, 0, 0, 0, 10];
/// Values that are the same in all tables.
const TABLE_CONSTANTS: usize = 0x93;
const TABLE_VALUES: [u8; 13] = [0xDE, 0xFA, 0x10, 0, 0, 0x20, 0, 0x20, 1, 0, 0, 0, 1];
const FIRST_CAPACITY: usize = 8;

const COLLECTION: &str = "$Collection";
const CONTAINER: &str = "$ViewContainer";
/// The column that Notes adds to those of the formula.
const ADDED: &[u8] = b"$C1$";
/// Size of what comes first for each sorting, with the reference to its tree.
const SORTING_HEAD: usize = 16;
/// In the flags of a sorting: Notes builds it when it is used for the first time.
const ON_DEMAND: u8 = 0x02;
const HEADER_REPLICA_ID: usize = 0xB4;
const HEADER_TEMPLATE_TIME: usize = 0xC0;
/// Flags in the design of a view.
const NOT_HIERARCHICAL: u8 = 0x02;
const PARTIAL: u8 = 0x20;
/// How many entries a new table has more than it needs.
const TABLE_STEP: usize = 16;

fn refuse(detail: impl Into<String>) -> Error {
    Error::Unsupported {
        what: "view index",
        detail: detail.into(),
    }
}

/// Bring the stored index of a view up to date, as Notes does when it opens or
/// refreshes the view. If the view has no index yet, or one for another version
/// of its design, a new one is created. `updated` is the time of the update.
///
/// The columns and the selection are calculated with `settings`. Neither the
/// design of the view nor any document changes.
///
/// Returns an error, and never a partial result, for everything that
/// [`Database::calculate_index`] cannot calculate, such as folders, and for
/// views that show responses in a hierarchy without their parents. Only ODS 55
/// is supported.
pub fn update_view_index(
    db: &Database,
    view: u32,
    settings: &Settings,
    updated: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "view index")?;
    let note = find_note(db, view, "$Collection")?;
    if !fits_design(db, &note)? {
        let image = add_empty_index(db, &note)?;
        return update_view_index(&Database::open(&image)?, view, settings, updated);
    }
    let index = db.view_index(&note)?;
    let index = index.ok_or_else(|| refuse("the view has none yet"))?;
    let mut contents = db.calculate_index(&note, settings)?;
    if usize::from(index.sortings) != contents.sortings.len() {
        return Err(refuse("the design has other sortings"));
    }
    if !index.is_built(0) {
        return Err(refuse("its first sorting is missing"));
    }
    // Sortings that nobody has used yet stay without a tree.
    let built: Vec<bool> = (0..index.sortings).map(|s| index.is_built(s)).collect();
    let mut is_built = built.iter();
    contents.sortings.retain(|_| is_built.next() == Some(&true));

    let objects = objects(db, &note)?;
    let (collection, container) = objects.ok_or_else(|| refuse("the view has none yet"))?;
    let mut image = Image::new(db, None)?;
    let state = Object::find(&mut image, collection)?;
    let table = Object::find(&mut image, container)?;
    set_trees(&mut image, &state, &built)?;

    let columns = stored_columns(&index)?;
    let mut writer = Writer::new(&contents, columns);
    let pages = writer.build()?;
    let last_category = writer.categories;
    store_pages(&mut image, &table, pages)?;

    // Notes looks for documents that were changed after this time.
    let newest = Timedate::from_bytes(&image.bytes[HEADER_DOCUMENT_TIME..][..8])?;
    let updated = with_zone(db, updated);
    let updated = std::cmp::max_by_key(updated, newest, Timedate::sort_key);
    let options = item(db, &note, "$Index")?.unwrap_or_default();
    let expires = expiry(updated, &options);
    store_state(
        &mut image,
        state,
        &contents,
        last_category,
        [updated, expires],
    )?;
    image.finish()
}

/// A database in which views have got an index.
#[derive(Debug)]
pub struct CreatedIndexes {
    pub image: Vec<u8>,
    /// The note IDs of the views that have a new index.
    pub created: Vec<u32>,
    /// The other views without an index, and why they still have none.
    pub refused: Vec<(u32, Error)>,
}

/// Create the index of all views that have none, or one for another version of
/// their design, as [`update_view_index`] does for one of them. This is the case
/// for views that [`copy_design`](crate::copy_design) or
/// [`update_design`](crate::update_design) has copied.
///
/// Views that cannot be calculated stay as they are and are reported. All other
/// indexes stay as they are too, even if they are out of date. Folders are left
/// out: without an index, they are empty.
pub fn create_view_indexes(
    db: &Database,
    settings: &Settings,
    updated: Timedate,
) -> Result<CreatedIndexes> {
    check_version(db, "indexes of views")?;
    let mut result = CreatedIndexes {
        image: db.bytes().to_vec(),
        created: Vec::new(),
        refused: Vec::new(),
    };
    let mut latest: Option<Database> = None;
    for note in db.enumerate_notes()?.notes {
        if note.header.note_class.0 & NoteClass::VIEW == 0
            || item(db, &note, "$ViewFormat")?.is_none()
            || item(db, &note, "$Flags")?.is_some_and(|flags| flags.contains(&b'F'))
            || matches!(fits_design(db, &note), Ok(true))
        {
            continue;
        }
        let view = note.rrv_identifier;
        match update_view_index(latest.as_ref().unwrap_or(db), view, settings, updated) {
            Ok(image) => {
                latest = Some(Database::open(&image)?);
                result.image = image;
                result.created.push(view);
            }
            Err(error) => result.refused.push((view, error)),
        }
    }
    Ok(result)
}

/// The contents of an item.
fn item(db: &Database, note: &ResolvedNote, name: &str) -> Result<Option<Vec<u8>>> {
    let names = db.bucket_descriptor_block()?;
    let is_wanted = |id| Some(names.as_ref()?.name(id)?.eq_ignore_ascii_case(name));
    let items = db.note_items(note);
    let item = items.iter().find(|i| is_wanted(i.name_id) == Some(true));
    Ok(item.map(|i| i.data().to_vec()))
}

/// The IDs of the two objects of the index. `None` if the view has no index.
fn objects(db: &Database, note: &ResolvedNote) -> Result<Option<(u32, u32)>> {
    let object = |name| -> Result<Option<u32>> {
        let descriptor = item(db, note, name)?;
        let id = descriptor.and_then(|d| d.get(2..6).map(|id| u32_of(id, 0)));
        Ok(id.filter(|id| *id != 0))
    };
    Ok(object(COLLECTION)?.zip(object(CONTAINER)?))
}

/// Has the view an index that was built for its current design?
fn fits_design(db: &Database, note: &ResolvedNote) -> Result<bool> {
    let Some((collection, _)) = objects(db, note)? else {
        return Ok(false);
    };
    let state = db.object_record(collection);
    let changed = state.and_then(|s| s.get(VIEW_CHANGED..VIEW_CHANGED + 8));
    let changed = changed.ok_or_else(|| refuse("its object cannot be read"))?;
    let changed = Timedate::from_bytes(changed)?;
    Ok(changed.sort_key() == note.header.modification_time.sort_key())
}

/// Gives the view an index without rows for its current design.
fn add_empty_index(db: &Database, note: &ResolvedNote) -> Result<Vec<u8>> {
    let state = empty_state(db, note)?;
    let mut image = Image::new(db, None)?;
    if let Some((collection, _)) = objects(db, note)? {
        // The version, before anything is replaced.
        db.view_index(note)?;
        Object::find(&mut image, collection)?.store(&mut image, state)?;
        return image.finish();
    }

    let collection = put_object(&mut image, &state, &[])?;
    let mut table = vec![0; TABLE_ENTRIES + FIRST_CAPACITY * TABLE_ENTRY];
    let size = table.len() as u32;
    table[..TABLE_HEAD.len()].copy_from_slice(&TABLE_HEAD);
    table[OBJECT_TYPE..OBJECT_TYPE + 2].copy_from_slice(&[4, 0xC0]);
    table[TABLE_CONSTANTS..][..TABLE_VALUES.len()].copy_from_slice(&TABLE_VALUES);
    table[0x81] = 2;
    for (at, value) in [
        (2, size),
        (TABLE_COUNT, 2),
        (TABLE_CAPACITY, FIRST_CAPACITY as u32),
    ] {
        put_u32(&mut table, at, value);
    }
    for (number, size) in [PAGE_SIZE, VALUE_PAGE_SIZE].into_iter().enumerate() {
        let start = image.allocate(size)?;
        image.bytes[start..start + PAGE_HEADER].fill(0);
        put_u32(&mut image.bytes, start, 0xFF00_0000 | number as u32);
        put_u16(&mut image.bytes, start + 4, size, "page")?;
        let entry = TABLE_ENTRIES + TABLE_ENTRY * number;
        put_u32(&mut table, entry, (start / PAGE) as u32);
    }
    let container = put_object(&mut image, &table, &[])?;

    let mut record = Record::read(db, note, COLLECTION)?;
    record.take_items(&[COLLECTION, CONTAINER]);
    let kind = FieldKind::Object;
    let names = image.typed_name_numbers(&[COLLECTION, CONTAINER].map(|n| (n, type_word(kind))))?;
    let objects = [([1, 0], collection), ([4, 0xC0], container)];
    for ((number, _), (kind_of_object, id)) in names.into_iter().zip(objects) {
        let value = [
            &type_word(kind).to_le_bytes()[..],
            &kind_of_object,
            &id.to_le_bytes(),
        ];
        record
            .add_raw(number, ITEM_SUMMARY, 0, 1, value.concat())
            .ok_or_else(|| refuse("the view note is too large"))?;
    }
    record.mark_changed();
    store(image, note, record)
}

/// The object that describes an index without rows.
fn empty_state(db: &Database, note: &ResolvedNote) -> Result<Vec<u8>> {
    let incomplete = || refuse("the view has no complete design");
    let format = item(db, note, "$ViewFormat")?.ok_or_else(incomplete)?;
    let head = format.get(..10).ok_or_else(incomplete)?;
    if head[8] & PARTIAL != 0 {
        return Err(refuse("it shows responses without their parents"));
    }
    let hierarchical = head[6] & NOT_HIERARCHICAL == 0;
    let mut totals = Vec::new();
    for column in 0..u16_of(head, 2) {
        let kind = format.get(10 + 32 * column + 18);
        totals.extend([kind.ok_or_else(incomplete)? >> 2 & 0x0F, 0]);
    }
    if totals.iter().all(|kind| *kind == 0) {
        totals.clear();
    }

    let selection = item(db, note, "$Formula")?.ok_or_else(incomplete)?;
    let (formula, names) = index_formula(&selection)?;
    let mut collations = Vec::new();
    loop {
        let name = match collations.len() {
            0 => "$Collation".to_string(),
            n => format!("$Collation{n}"),
        };
        match item(db, note, &name)? {
            Some(collation) => collations.push(collation),
            None => break,
        }
    }
    let count = collations.len().max(1);
    let sortings = index_sortings(&collations)?;
    let further = collations.iter().skip(1).filter(|c| !is_on_demand(c));
    let trees = 1 + further.count() as u32;
    let flags = item(db, note, "$Flags")?.unwrap_or_default();

    let mut state = vec![0; FORMULA];
    state[..STATE_HEAD.len()].copy_from_slice(&STATE_HEAD);
    state[OBJECT_TYPE] = 1;
    state[OBJECT_HEADER..OBJECT_HEADER + 4].copy_from_slice(&[0xCC, 0xCC, 0x72, 0x03]);
    if flags.contains(&b'a') {
        state[FLAGS] |= 0x20; // documents that are in no folder
    }
    state[FLAGS + 1] = if flags.contains(&b'l') { 0x48 } else { 0x40 };
    for (at, value) in [
        (SORTINGS, count),
        (SORTINGS_SIZE, sortings.len()),
        (FORMULA_SIZE, formula.len()),
        (TOTALS_SIZE, totals.len()),
        (ID_TABLE_SIZE, EMPTY_TABLE.len()),
        (NAMES, names + 4),
        (NAMES + 2, usize::from(NoteClass::DOCUMENT)),
    ] {
        put_u16(&mut state, at, value, "design")?;
    }
    put_u32(&mut state, NOTE_ID_SLOT, (2 * trees + 2) << 24);
    put_u32(&mut state, RESPONSE_SLOT, (2 * trees) << 24);
    for (at, header) in [(0xAF, HEADER_REPLICA_ID), (0xBB, HEADER_TEMPLATE_TIME)] {
        state[at..at + 8].copy_from_slice(&db.bytes()[header..header + 8]);
    }
    state[0xB7..0xB9].fill(0xFF);
    state[0xC7..0xC9].copy_from_slice(&[0x2F, 0x03]);
    let kind = item(db, note, "$CollationType")?.unwrap_or_default();
    if !kind.starts_with(b"@") {
        state[LANGUAGE..LANGUAGE + 2].copy_from_slice(b"en");
    } else {
        let mut language = item(db, note, "$VIEWCOLLATION")?.unwrap_or_default();
        language.extend(kind);
        if language.len() > MAX_LANGUAGE {
            return Err(refuse("the name of its sorting is too long"));
        }
        state[COLLATOR_VERSION..COLLATOR_VERSION + 4].copy_from_slice(&UNICODE_VERSION);
        state[LANGUAGE..LANGUAGE + language.len()].copy_from_slice(&language);
    }
    state[0x107] = 1;
    state[0x117] = 0x0F;
    state[OPTIONS] = if hierarchical { 0x32 } else { 0x22 };
    let changed = note.header.modification_time;
    put_time(&mut state, VIEW_CHANGED, changed);
    let sum = selection.iter().map(|b| u32::from(*b)).sum();
    put_u32(&mut state, SELECTION_SUM, sum);

    state.extend(formula);
    state.extend(sortings);
    state.extend(totals);
    state.extend(EMPTY_TABLE);
    state.resize(state.len().max(OBJECT_HEADER + COLLECTION_STEP), 0);
    let size = state.len() as u32;
    put_u32(&mut state, 2, size);
    Ok(state)
}

/// The formula of the view with one more stored column, `$C1$`, and the
/// position of the part with the names of the columns.
fn index_formula(selection: &[u8]) -> Result<(Vec<u8>, usize)> {
    let unknown = || refuse("the formula of the view has an unknown layout");
    let word = |at: usize| {
        let bytes = selection.get(at..at + 2);
        bytes.map(|b| u16_of(b, 0)).ok_or_else(unknown)
    };
    let mut at = 2;
    while word(at)? != 5 {
        at += word(at + 2)?.max(4);
    }
    let end = at + word(at + 2)?;
    let count = word(at + 6)?;
    let sizes = at + 8..at + 8 + 2 * count;
    let mut text = 0;
    for size in sizes.clone().step_by(2) {
        text += word(size)?;
    }
    let text = sizes.end..sizes.end + text;
    if word(0)? != selection.len() || text.end > end || end > selection.len() {
        return Err(unknown());
    }

    let mut names = ((count + 1) as u16).to_le_bytes().to_vec();
    names.extend(&selection[sizes]);
    names.extend([ADDED.len() as u8, 0]);
    names.extend(&selection[text]);
    names.extend(ADDED);
    let used = names.len() + 2;
    names.resize(names.len().next_multiple_of(2), 0);
    let mut formula = selection[..at].to_vec();
    formula.extend([5, 0, 0, 0, 0, 0]);
    put_u16(
        &mut formula,
        at + 2,
        names.len() + 6,
        "names of the columns",
    )?;
    put_u16(&mut formula, at + 4, used, "names of the columns")?;
    formula.extend(names);
    formula.extend(&selection[end..]);
    let size = formula.len();
    put_u16(&mut formula, 0, size, "formula")?;
    Ok((formula, at))
}

/// The references to the trees of all sortings, for those that are built.
fn tree_references(built: &[bool]) -> Vec<u32> {
    let mut slots = (0..).step_by(2);
    let mut next = || slots.next().map_or(NOWHERE, |slot: u32| slot << 24);
    let references = built.iter().map(|b| if *b { next() } else { NOWHERE });
    references.collect()
}

/// Stores the places of all trees: first those of the sortings in their order,
/// then the one of the responses and the one by note ID.
fn set_trees(image: &mut Image<'_>, state: &Object, built: &[bool]) -> Result<()> {
    let start = FORMULA + u16_of(state.part(image, FORMULA_SIZE, 2)?, 0);
    let heads = state
        .part(image, start, SORTING_HEAD * built.len())?
        .to_vec();
    let heads = heads.chunks_exact(SORTING_HEAD).enumerate();
    for ((number, head), reference) in heads.zip(tree_references(built)) {
        let mut head = head.to_vec();
        put_u32(&mut head, 4, reference);
        let at = state.start + start + SORTING_HEAD * number;
        image.bytes[at..at + SORTING_HEAD].copy_from_slice(&head);
    }
    let trees = built.iter().filter(|b| **b).count() as u32;
    put_u32(
        &mut image.bytes,
        state.start + RESPONSE_SLOT,
        (2 * trees) << 24,
    );
    let by_id = (2 * trees + 2) << 24;
    put_u32(&mut image.bytes, state.start + NOTE_ID_SLOT, by_id);
    Ok(())
}

/// Are the rows in this sorting only needed when somebody chooses it?
fn is_on_demand(collation: &[u8]) -> bool {
    collation.get(4).is_some_and(|flags| flags & ON_DEMAND != 0)
}

/// The sortings of the view: first the size and the tree of each, then their
/// contents, whose columns have one more byte each than in the view.
fn index_sortings(collations: &[Vec<u8>]) -> Result<Vec<u8>> {
    const HEAD: usize = 6;
    const COLUMN: usize = 7;
    let (mut sizes, mut contents) = (Vec::new(), Vec::new());
    for collation in collations {
        let unknown = || refuse("a sorting has an unknown layout");
        let head = collation.get(..HEAD).ok_or_else(unknown)?;
        let names = HEAD + COLUMN * u16_of(head, 2);
        let columns = collation.get(HEAD..names).ok_or_else(unknown)?;
        let start = contents.len();
        contents.extend(head);
        for column in columns.chunks(COLUMN) {
            contents.extend(&column[..3]);
            contents.push(0);
            contents.extend(&column[3..]);
        }
        contents.extend(&collation[names..]);
        sizes.push(contents.len() - start);
    }
    if sizes.is_empty() {
        sizes.push(0);
    }
    let mut built: Vec<bool> = collations.iter().map(|c| !is_on_demand(c)).collect();
    built.resize(sizes.len(), true);
    built[0] = true;
    let mut all = Vec::new();
    for (size, reference) in sizes.into_iter().zip(tree_references(&built)) {
        let mut entry = [0; SORTING_HEAD];
        put_u16(&mut entry, 0, size, "sorting")?;
        entry[2] = 1;
        put_u32(&mut entry, 4, reference);
        all.extend(entry);
    }
    all.extend(contents);
    Ok(all)
}

/// When Notes may remove an index that nobody uses: after 45 days, or after the
/// hours in the options of the view, such as `/P=720`.
fn expiry(updated: Timedate, options: &[u8]) -> Timedate {
    let options = String::from_utf8_lossy(options);
    let hours = options.split('/').find_map(|o| o.strip_prefix("P="));
    let hours = hours.and_then(|h| h.trim().parse::<u16>().ok());
    let hours = hours.map_or(24 * u64::from(DAYS), u64::from);
    let ticks = u64::from(updated.inner_0) + hours * TICKS_PER_HOUR;
    let day = 24 * TICKS_PER_HOUR;
    Timedate {
        inner_0: (ticks % day) as u32,
        inner_1: updated.inner_1 + (ticks / day) as u32,
    }
}

/// An object with its own pages in the file.
struct Object {
    id: u32,
    start: usize,
    size: usize,
}

impl Object {
    fn find(image: &mut Image<'_>, id: u32) -> Result<Self> {
        let mut position = 0;
        image.change_rrv_entry(id, |entry, low| {
            position = entry as usize;
            (entry < 0x7FFF_FFFF && low == 0).then_some((entry, low))
        })?;
        let start = position * PAGE;
        let head = image.bytes.get(start..start + OBJECT_HEADER);
        let size = head
            .filter(|h| h[..2] == [0x1B, 0])
            .map(|h| u32_of(h, 2) as usize)
            .filter(|&size| size >= OBJECT_HEADER && start + size <= image.bytes.len())
            .ok_or_else(|| damaged(start, "object of a view index", "has no header"))?;
        Ok(Self { id, start, size })
    }

    fn part<'a>(&self, image: &'a Image<'_>, at: usize, len: usize) -> Result<&'a [u8]> {
        let end = at.checked_add(len).filter(|&end| end <= self.size);
        end.map(|end| &image.bytes[self.start + at..self.start + end])
            .ok_or_else(|| damaged(self.start + at, "object of a view index", "is too short"))
    }

    /// Replaces the contents, whose header is updated. A larger object moves.
    fn store(self, image: &mut Image<'_>, mut contents: Vec<u8>) -> Result<()> {
        let size = contents.len() as u32;
        put_u32(&mut contents, 2, size);
        let mut start = self.start;
        if contents.len() != self.size {
            image.release_object(self.start, self.size)?;
            start = image.allocate_object(contents.len())?;
            let new = ((start / PAGE) as u32, 0);
            image.change_rrv_entry(self.id, |_, _| Some(new))?;
        }
        image.bytes[start..start + contents.len()].copy_from_slice(&contents);
        Ok(())
    }
}

/// What a column of the records of the index contains.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stored {
    /// A column of the view.
    Column(usize),
    Conflict,
    Parent,
    /// Notes calculates it when it shows the view.
    Unread,
}

fn stored_columns(index: &ViewIndex) -> Result<Vec<Stored>> {
    let mut columns = Vec::new();
    for (name, column) in index.stored_columns() {
        columns.push(match (name, column) {
            (_, Some(column)) => Stored::Column(column),
            ("$Conflict", None) => Stored::Conflict,
            ("$REF", None) => Stored::Parent,
            ("$C1$", None) => Stored::Unread,
            _ => return Err(refuse(format!("it has the unknown column {name}"))),
        });
    }
    for (at, column) in index.columns.iter().enumerate() {
        if column.constant.is_none() && !columns.contains(&Stored::Column(at)) {
            return Err(refuse(format!("it has no column {}", column.name)));
        }
    }
    if index.hierarchical != columns.contains(&Stored::Parent) {
        return Err(refuse("the design has another hierarchy"));
    }
    Ok(columns)
}

/// A page before it is stored.
struct Page {
    /// By slot; free slots are empty.
    objects: Vec<Vec<u8>>,
    /// The page is one single object without slots.
    single: bool,
}

impl Page {
    /// Bytes between the last object and the table of slots.
    fn free(&self) -> usize {
        let used = self.objects.iter().map(|o| o.len().next_multiple_of(4));
        (PAGE_SIZE - PAGE_HEADER).saturating_sub(used.sum::<usize>() + 4 * self.objects.len())
    }

    fn bytes(&self) -> Result<Vec<u8>> {
        let mut page = vec![0; PAGE_SIZE];
        put_u16(&mut page, 4, PAGE_SIZE, "page")?;
        page[0x0E] = 2;
        if self.single {
            let object = &self.objects[0];
            page[PAGE_HEADER..PAGE_HEADER + object.len()].copy_from_slice(object);
            return Ok(page);
        }
        put_u16(&mut page, 6, self.free(), "page")?;
        page[0x0A] = 1;
        put_u16(&mut page, 0x0C, self.objects.len(), "page")?;
        page[0x0F] = 1;
        let mut at = PAGE_HEADER;
        for (slot, object) in self.objects.iter().enumerate() {
            if object.is_empty() {
                continue;
            }
            let entry = PAGE_SIZE - 4 * (slot + 1);
            page[at..at + object.len()].copy_from_slice(object);
            put_u16(&mut page, entry, at, "slot")?;
            put_u16(&mut page, entry + 2, object.len(), "slot")?;
            at += object.len().next_multiple_of(4);
        }
        Ok(page)
    }
}

/// An entry of a node: a row, or in the nodes above a node with its last row.
struct Entry {
    /// The number of rows in that node.
    rows: u32,
    /// That node, or the tree below a row.
    below: u32,
    key: Vec<u8>,
    data: Vec<u8>,
    /// Data outside the node.
    separate: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Rows,
    NoteIds,
}

struct Writer<'a> {
    contents: &'a ViewContents,
    columns: Vec<Stored>,
    /// The page with shared values has its own number, 1, and is empty here.
    pages: Vec<Page>,
    /// Places of the shared values.
    shared: HashMap<Vec<u8>, usize>,
    value_page: Vec<u8>,
    /// The responses to each document.
    responses: HashMap<[u8; 16], u32>,
    /// How many rows refer to a tree or to separate data, by reference.
    uses: HashMap<u32, u32>,
    /// The number of the last category, over all sortings.
    categories: u32,
}

impl<'a> Writer<'a> {
    fn new(contents: &'a ViewContents, columns: Vec<Stored>) -> Self {
        Self {
            contents,
            columns,
            pages: Vec::new(),
            shared: HashMap::new(),
            value_page: Vec::new(),
            responses: HashMap::new(),
            uses: HashMap::new(),
            categories: 0,
        }
    }

    /// All pages as they are in the file, except for their number and the marks
    /// in their sectors.
    fn build(&mut self) -> Result<Vec<Vec<u8>>> {
        let contents = self.contents;
        self.share_values()?;
        let slotted = || Page {
            objects: Vec::new(),
            single: false,
        };
        self.pages = vec![slotted(), slotted()];
        let sums = contents.sortings[0].groups[0].sums.len();
        let root = ROOT + 8 * sums;
        // Page 0 starts with the sortings, then the trees of responses and IDs.
        for slot in 0..=2 * contents.sortings.len() + 2 {
            let empty = vec![0; if slot % 2 == 0 { root } else { 0 }];
            self.pages[0].objects.push(empty);
        }
        if self.pages[0].objects.len() > MAX_SLOTS || self.pages[0].free() == 0 {
            return Err(refuse("it has too many sortings"));
        }

        for (parent, _) in &contents.responses {
            let root = self.place(vec![0; root])?;
            self.responses.insert(*parent, root);
            self.uses.insert(root, 1);
        }
        for (at, sorting) in contents.sortings.iter().enumerate() {
            let mut once = HashSet::new();
            let rows = sorting.groups.iter().flat_map(|g| &g.rows);
            let several = rows.filter_map(|row| match row {
                IndexRow::Document { document, .. } => {
                    (!once.insert(*document)).then_some((*document, None))
                }
                IndexRow::Category(_) => None,
            });
            let mut several = several.collect();
            self.group(sorting, 0, (at as u32 * 2) << 24, &mut several)?;
        }
        let key = &contents.sortings[0].key;
        let mut parents = Vec::new();
        for (parent, group) in &contents.responses {
            let root = self.responses[parent];
            let entries = group.rows.iter().map(|row| match row {
                IndexRow::Document { document, .. } => {
                    self.document(&contents.documents[*document], key, &[], None)
                }
                IndexRow::Category(_) => Err(refuse("responses in categories")),
            });
            let entries = entries.collect::<Result<Vec<_>>>()?;
            self.tree(root, entries, Kind::Rows, &group.sums)?;
            parents.push(Entry {
                rows: 0,
                below: root,
                key: parent.to_vec(),
                data: Vec::new(),
                separate: NOWHERE,
            });
        }
        let last = contents.sortings.len() as u32 * 2;
        // Its totals are those of all responses.
        let mut all = vec![0.0; sums];
        for (_, group) in &contents.responses {
            all.iter_mut().zip(&group.sums).for_each(|(a, b)| *a += b);
        }
        self.tree(last << 24, parents, Kind::Rows, &all)?;

        let mut ids = Vec::new();
        for document in &contents.documents {
            let sorted = &contents.sortings[0].sorted;
            let values = self.columns.iter().map(|&stored| match stored {
                Stored::Column(at) if !sorted.contains(&at) => None,
                Stored::Conflict | Stored::Unread => None,
                stored => Some(value_of(document, stored)),
            });
            let mut data = self.record(&values.collect::<Vec<_>>())?;
            data.extend(1u32.to_le_bytes());
            ids.push(Entry {
                rows: 0,
                below: 0,
                key: document.note_id.to_le_bytes().to_vec(),
                data,
                separate: NOWHERE,
            });
        }
        // This root has no room for totals.
        self.object(0)?[last as usize + 2].truncate(ROOT);
        self.tree((last + 2) << 24, ids, Kind::NoteIds, &[])?;

        for (reference, uses) in std::mem::take(&mut self.uses) {
            let object = self.at(reference)?;
            if object[..2] == [0xEB, 0xBB] {
                put_u16(object, 0x0E, uses as usize, "tree")?;
            } else {
                put_u32(object, 8, uses);
            }
        }
        let mut pages = Vec::new();
        for (number, page) in self.pages.iter().enumerate() {
            pages.push(match number {
                1 => std::mem::take(&mut self.value_page),
                _ => page.bytes()?,
            });
        }
        pages[0][0x0F] = 2;
        Ok(pages)
    }

    fn object(&mut self, page: usize) -> Result<&mut Vec<Vec<u8>>> {
        let page = self.pages.get_mut(page).map(|p| &mut p.objects);
        page.ok_or_else(|| refuse("a page is missing"))
    }

    fn at(&mut self, reference: u32) -> Result<&mut Vec<u8>> {
        let slot = (reference >> 24) as usize;
        let objects = self.object((reference & 0xFF_FFFF) as usize)?;
        objects
            .get_mut(slot)
            .ok_or_else(|| refuse("an object is missing"))
    }

    /// Texts that several rows have are stored once in a page of their own.
    fn share_values(&mut self) -> Result<()> {
        let mut counts: HashMap<&[u8], usize> = HashMap::new();
        let mut count = |value: &'a ViewValue| {
            let value = value.as_bytes();
            if value.len() <= MAX_SHARED && value.starts_with(&[0x00, 0x05]) {
                *counts.entry(value).or_default() += 1;
            }
        };
        for document in &self.contents.documents {
            let values = document.values.iter().chain([&document.conflict]);
            values.flatten().for_each(&mut count);
        }
        let mut texts: Vec<_> = counts.into_iter().filter(|(_, n)| *n > 1).collect();
        texts.sort_by_key(|(text, n)| (std::cmp::Reverse(n * text.len()), *text));

        let mut page = vec![0; VALUE_PAGE_SIZE];
        let body = &mut page[VALUES..];
        let (mut next, mut end) = (FIRST_VALUE, 0);
        for (text, _) in texts {
            let table = VALUES_END - 2 * (self.shared.len() + 1);
            if next + 1 + text.len() > table || next > 0x7FFF {
                continue;
            }
            body[next] = text.len() as u8;
            body[next + 1..next + 1 + text.len()].copy_from_slice(text);
            self.shared.insert(text.to_vec(), next);
            end = next + 1 + text.len() - 0x16;
            // Each value starts one byte before a multiple of 8.
            next = (next + 1 + text.len() + 1).next_multiple_of(8) - 1;
        }
        body[..4].copy_from_slice(&[0xAA, 0xAD, 0x01, 0x00]);
        put_u16(body, 4, self.shared.len(), "shared values")?;
        put_u16(body, 6, end, "shared values")?;
        put_u32(body, 8, VALUES_END as u32);
        put_u32(body, 12, VALUES_END as u32);
        let mut sorted: Vec<_> = self.shared.iter().collect();
        sorted.sort_unstable();
        for (i, (_, at)) in sorted.into_iter().enumerate() {
            put_u16(body, VALUES_END - 2 * (i + 1), *at, "shared values")?;
        }
        put_u16(&mut page, 4, VALUE_PAGE_SIZE, "page")?;
        page[0x0B] = 0x80;
        page[0x0E] = 2;
        page[0x0F] = u8::from(!self.shared.is_empty());
        self.value_page = page;
        Ok(())
    }

    /// Puts an object into a page with slots, or into a page of its own.
    fn place(&mut self, object: Vec<u8>) -> Result<u32> {
        if object.len() > MAX_OBJECT {
            return self.add_page(object, true);
        }
        let fits = |p: &Page| {
            let needed = object.len().next_multiple_of(4) + 4;
            !p.single && p.objects.len() < MAX_SLOTS && p.free() >= needed
        };
        let slotted = self.pages.iter().enumerate().rev();
        let mut open = slotted.filter(|(n, p)| *n != 1 && !p.single);
        let mut found = open.by_ref().take(OPEN_PAGES).find(|(_, p)| fits(p));
        if self.pages.len() <= OPEN_PAGES {
            found = found.or_else(|| Some((0, &self.pages[0])).filter(|(_, p)| fits(p)));
        }
        let Some((number, _)) = found else {
            return self.add_page(object, false);
        };
        let objects = &mut self.pages[number].objects;
        objects.push(object);
        Ok((objects.len() as u32 - 1) << 24 | number as u32)
    }

    fn add_page(&mut self, object: Vec<u8>, single: bool) -> Result<u32> {
        let number = self.pages.len();
        if number >= 0xFF_FFFF {
            return Err(refuse("it is too large"));
        }
        self.pages.push(Page {
            objects: vec![object],
            single,
        });
        Ok(number as u32)
    }

    /// Stores data outside of a node. `next` is what follows them.
    fn separate(&mut self, data: &[u8], next: u32, total: usize) -> Result<u32> {
        let mut pieces = Vec::new();
        for piece in data.chunks(BODY) {
            pieces.extend(self.place(piece.to_vec())?.to_le_bytes());
            pieces.extend((piece.len() as u16).to_le_bytes());
        }
        let mut head = Vec::new();
        head.extend(((pieces.len() / 6) as u16).to_le_bytes());
        // The lower half of the total size.
        head.extend((total as u16).to_le_bytes());
        head.extend(next.to_le_bytes());
        head.extend(1u32.to_le_bytes());
        head.extend((total as u32).to_le_bytes());
        head.extend(pieces);
        let reference = self.place(head)?;
        Ok(reference)
    }

    /// The tree of a sorting or of a category, with everything below it.
    /// `several` has the documents with several rows, which share their data.
    fn group(
        &mut self,
        sorting: &IndexSorting,
        group: usize,
        root: u32,
        several: &mut HashMap<usize, Option<u32>>,
    ) -> Result<()> {
        let contents = self.contents;
        let IndexGroup { rows, sums } = &sorting.groups[group];
        let mut entries = Vec::new();
        for row in rows {
            match row {
                IndexRow::Document { document, shown } => {
                    let several = several.get_mut(document);
                    let document = &contents.documents[*document];
                    entries.push(self.document(document, &sorting.key, shown, several)?);
                }
                IndexRow::Category(category) => {
                    if self.categories == MAX_CATEGORIES {
                        return Err(refuse("it has too many categories"));
                    }
                    self.categories += 1;
                    let id = CATEGORY | u32::from(category.level) << 24 | (self.categories * 4);
                    let below = self.place(vec![0; ROOT + 8 * sums.len()])?;
                    self.uses.insert(below, 1);
                    let (key, mut data) = self.category(&category.values, &sorting.sorted)?;
                    data.extend([0; 16]);
                    data.extend(1u32.to_le_bytes());
                    entries.push(Entry {
                        rows: 0,
                        below,
                        key: [&id.to_le_bytes()[..], &key].concat(),
                        data,
                        separate: NOWHERE,
                    });
                    self.group(sorting, category.group, below, several)?;
                }
            }
        }
        self.tree(root, entries, Kind::Rows, sums)
    }

    fn document(
        &mut self,
        document: &IndexDocument,
        key: &[usize],
        shown: &[(usize, Option<ViewValue>)],
        several: Option<&mut Option<u32>>,
    ) -> Result<Entry> {
        let is_key = |stored: &Stored| matches!(stored, Stored::Column(at) if key.contains(at));
        let (mut keys, mut others) = (Vec::new(), Vec::new());
        for &stored in &self.columns {
            let own = match stored {
                Stored::Column(at) => shown.iter().find(|(column, _)| *column == at),
                _ => None,
            };
            let own = own.map(|(_, value)| value.as_ref().map(|v| v.as_bytes().to_vec()));
            let sorts = is_key(&stored);
            let value = own.unwrap_or_else(|| value_of(document, stored));
            keys.push(sorts.then(|| value.clone()));
            others.push((!sorts).then_some(value));
        }
        let mut data = self.record(&others)?;
        data.extend(document.unid);
        data.extend(1u32.to_le_bytes());
        let id = document.note_id.to_le_bytes();
        let key = [&id[..], &self.record(&keys)?].concat();

        let mut separate = NOWHERE;
        if let Some(shared) = several {
            if key.len() > MAX_INLINE {
                let detail = "a document with several rows has a very long sort key";
                return Err(refuse(detail));
            }
            separate = match *shared {
                Some(reference) => reference,
                None => self.separate(&data, NOWHERE, data.len())?,
            };
            *shared = Some(separate);
            data = Vec::new();
        }
        let responses = self.responses.get(&document.unid);
        let below = responses.copied().unwrap_or(NOWHERE);
        if below != NOWHERE {
            *self.uses.entry(below).or_default() += 1;
        }
        Ok(Entry {
            rows: 0,
            below,
            key,
            data,
            separate,
        })
    }

    /// The two records of a category. They end with its column. The first one has
    /// all columns that sort the view since the last category, and further ones
    /// without a value.
    fn category(&self, values: &IndexValues, sorted: &[usize]) -> Result<(Vec<u8>, Vec<u8>)> {
        let first = values.first().map(|(column, _)| column);
        let since = sorted.iter().position(|column| Some(column) == first);
        let since = &sorted[since.unwrap_or(sorted.len())..];
        let mut placed = Vec::new();
        for (column, value) in values {
            let at = self
                .columns
                .iter()
                .position(|c| *c == Stored::Column(*column));
            let at = at.ok_or_else(|| refuse("it has a category without a stored column"))?;
            placed.push((at, value.as_ref()));
        }
        let last = placed.iter().filter(|(_, value)| value.is_some());
        let count = last.map(|(at, _)| at + 1).max().unwrap_or(0);
        let (mut keys, mut others) = (Vec::new(), Vec::new());
        for (at, stored) in self.columns.iter().enumerate().take(count) {
            let own = placed.iter().find(|(column, _)| *column == at);
            let own = own.and_then(|(_, value)| value.map(|v| v.as_bytes().to_vec()));
            let sorts = since.iter().any(|c| *stored == Stored::Column(*c));
            keys.push(sorts.then_some(own));
            others.push((!sorts).then_some(None));
        }
        Ok((
            record(&keys, &HashMap::new())?,
            record(&others, &HashMap::new())?,
        ))
    }

    fn record(&self, values: &[Option<Option<Vec<u8>>>]) -> Result<Vec<u8>> {
        record(values, &self.shared)
    }

    /// Puts the rows into nodes and completes the root of the tree.
    fn tree(&mut self, root: u32, rows: Vec<Entry>, kind: Kind, sums: &[f64]) -> Result<()> {
        let count = rows.len() as u32;
        let mut entries = Vec::with_capacity(rows.len());
        for mut row in rows {
            let size = row.key.len() + row.data.len();
            if row.separate == NOWHERE && size > MAX_INLINE {
                let data = self.separate(&row.data, NOWHERE, row.data.len())?;
                row.separate = self.separate(&row.key, data, size)?;
                (row.key, row.data) = (Vec::new(), Vec::new());
            }
            entries.push(row);
        }
        let entry = match kind {
            Kind::Rows => ENTRY,
            Kind::NoteIds => SHORT_ENTRY,
        };
        let size = |e: &Entry| entry + e.key.len() + e.data.len();
        let total: usize = entries.iter().map(size).sum();
        let end = match kind {
            Kind::Rows => NOWHERE,
            Kind::NoteIds => 0,
        };
        let mut height = 0;
        let top = if NODE_HEADER + entry + total <= MAX_SMALL_NODE {
            self.count_separate(&entries);
            let node = node(0, kind, &entries, Some((0, end)), false)?;
            self.place(node)?
        } else {
            let mut nodes = Vec::new();
            for (leaf, last) in divide(entries, size) {
                let rows = leaf.len() as u32 + u32::from(last);
                nodes.push(self.node(0, kind, leaf, last.then_some((0, end)), rows)?);
            }
            while nodes.len() > 1 {
                height += 1;
                let size = |e: &Entry| ENTRY + e.key.len();
                let mut above = Vec::new();
                for (mut group, last) in divide(nodes, size) {
                    let rows = group.iter().map(|e| e.rows).sum();
                    // The end stands for the last node, whose key is not needed.
                    let end = if last { group.pop() } else { None };
                    let end = end.map(|e| (e.rows, e.below));
                    above.push(self.node(height, kind, group, end, rows)?);
                }
                nodes = above;
            }
            nodes[0].below
        };

        let mut head = vec![0xEB, 0xBB, 0x0E, u8::from(kind == Kind::NoteIds)];
        head.extend(root.to_le_bytes());
        head.extend(top.to_le_bytes());
        head.extend((BODY as u16).to_le_bytes());
        head.extend([0, 0, 1, height + 1, 0, 0, 0, 0]);
        head.extend((8 * sums.len() as u16).to_le_bytes());
        head.extend([0, u8::from(kind == Kind::NoteIds), 0, 0]);
        head.extend(count.to_le_bytes());
        head.extend([0; 12]);
        head.extend(sums.iter().flat_map(|sum| sum.to_le_bytes()));
        let place = self.at(root)?;
        if place.len() != head.len() {
            return Err(refuse("its totals have different sizes"));
        }
        *place = head;
        Ok(())
    }

    /// Stores a node of a larger tree. Returns its entry in the node above.
    fn node(
        &mut self,
        height: u8,
        kind: Kind,
        mut entries: Vec<Entry>,
        end: Option<(u32, u32)>,
        rows: u32,
    ) -> Result<Entry> {
        self.count_separate(&entries);
        let below = self.add_page(node(height, kind, &entries, end, true)?, true)?;
        let last = entries.pop();
        let (key, separate) = last.map_or((Vec::new(), NOWHERE), |e| (e.key, e.separate));
        Ok(Entry {
            rows: if kind == Kind::Rows { rows } else { 0 },
            below,
            key,
            data: Vec::new(),
            separate,
        })
    }

    fn count_separate(&mut self, entries: &[Entry]) {
        for entry in entries.iter().filter(|e| e.separate != NOWHERE) {
            *self.uses.entry(entry.separate).or_default() += 1;
        }
    }
}

/// Entries for one node after the other. The last group is marked.
fn divide(entries: Vec<Entry>, size: impl Fn(&Entry) -> usize) -> Vec<(Vec<Entry>, bool)> {
    let mut groups: Vec<(Vec<Entry>, bool)> = Vec::new();
    let mut used = usize::MAX;
    for entry in entries {
        let own = size(&entry);
        used = used.saturating_add(own);
        if used > NODE_FILL {
            groups.push((Vec::new(), false));
            used = own;
        }
        if let Some((group, _)) = groups.last_mut() {
            group.push(entry);
        }
    }
    // No node above has only one entry.
    if let [.., (before, _), (last, _)] = &mut groups[..] {
        if last.len() == 1 && before.len() > 2 {
            last.splice(0..0, before.pop());
        }
    }
    if let Some((_, last)) = groups.last_mut() {
        *last = true;
    }
    groups
}

/// The bytes of a node. `end` is its last entry, without a key: the number of
/// rows and the node that it stands for. Only the last node of each height has
/// one. A node that is a whole page is filled from both sides.
fn node(
    height: u8,
    kind: Kind,
    entries: &[Entry],
    end: Option<(u32, u32)>,
    page: bool,
) -> Result<Vec<u8>> {
    let short = height == 0 && kind == Kind::NoteIds;
    let entry_size = if short { SHORT_ENTRY } else { ENTRY };
    let count = entries.len() + usize::from(end.is_some());
    // The last entry is stored without its last four bytes, which are unused.
    let table = NODE_HEADER - 4 + entry_size * count;
    let heap: usize = entries.iter().map(|e| e.key.len() + e.data.len()).sum();
    let used = table + heap;
    let size = if page { BODY } else { used };
    if table + 4 + heap > BODY {
        return Err(refuse("a node is too large"));
    }
    let mut bytes = vec![0; size.max(table + 4)];
    bytes[0] = height;
    bytes[1] = match kind {
        Kind::Rows => 1,
        Kind::NoteIds => 3,
    };
    put_u16(&mut bytes, 2, used, "node")?;
    put_u16(&mut bytes, 4, count, "node")?;
    let mut next = if page { BODY } else { table };
    if page {
        put_u16(&mut bytes, 8, BODY - heap, "node")?;
    }
    let mut at = NODE_HEADER;
    let mut put = |bytes: &mut Vec<u8>, e: [u32; 2], last: bool, sizes: [usize; 3], far: u32| {
        // The entries of leaves with note IDs have nothing below them.
        let place = at + if short { 0 } else { 4 };
        if !short {
            put_u32(bytes, at, e[0]);
            put_u32(bytes, at + 4, e[1]);
        }
        put_u32(bytes, place + 4, last.into());
        for (i, size) in sizes.into_iter().enumerate() {
            put_u16(bytes, place + 8 + 2 * i, size, "node")?;
        }
        put_u32(bytes, at + if short { 16 } else { 18 }, far);
        at += entry_size;
        Ok::<_, Error>(())
    };
    for e in entries {
        let size = e.key.len() + e.data.len();
        let place = if page { next - size } else { next };
        put(
            &mut bytes,
            [e.rows, e.below],
            false,
            [place, e.key.len(), size],
            e.separate,
        )?;
        bytes[place..place + e.key.len()].copy_from_slice(&e.key);
        bytes[place + e.key.len()..place + size].copy_from_slice(&e.data);
        next = if page { place } else { place + size };
    }
    if let Some((rows, below)) = end {
        let place = if page { BODY } else { table };
        put(&mut bytes, [rows, below], true, [place, 0, 0], NOWHERE)?;
    }
    bytes.truncate(size);
    Ok(bytes)
}

/// The value of a column that Notes does not calculate with a formula, or the
/// complete one of a document.
fn value_of(document: &IndexDocument, stored: Stored) -> Option<Vec<u8>> {
    let bytes = |value: &Option<ViewValue>| value.as_ref().map(|v| v.as_bytes().to_vec());
    match stored {
        Stored::Column(at) => bytes(&document.values[at]),
        Stored::Conflict => bytes(&document.conflict),
        Stored::Parent => {
            let parent = document.parent.as_ref()?;
            Some([&[0x04, 0x00, 0x01, 0x00][..], parent].concat())
        }
        Stored::Unread => Some(vec![0x00, 0x02]),
    }
}

/// Values of some columns: size, number of columns, a mask of those that are
/// there with their number, their sizes, then the values. A value in the page
/// with shared values has its place instead of a size.
fn record(values: &[Option<Option<Vec<u8>>>], shared: &HashMap<Vec<u8>, usize>) -> Result<Vec<u8>> {
    let mut mask = 0u32;
    let (mut sizes, mut data) = (Vec::new(), Vec::new());
    for (at, value) in values.iter().enumerate() {
        if value.is_none() && at < MASKED_COLUMNS {
            continue;
        }
        if at < MASKED_COLUMNS {
            mask += 1 << at | 1 << 24;
        }
        let value = value.iter().flatten().next();
        let size = match value.and_then(|v| shared.get(v)) {
            Some(place) => place | 0x8000,
            None => {
                let value = value.map_or(&[][..], |v| v);
                data.extend_from_slice(value);
                value.len()
            }
        };
        if value.is_some_and(|v| v.len() > 0x7FFF) {
            return Err(refuse("a value is too long"));
        }
        sizes.extend((size as u16).to_le_bytes());
    }
    let mut record = vec![0; 4];
    record.extend(mask.to_le_bytes());
    record.extend(sizes);
    record.extend(data);
    record.resize(record.len().next_multiple_of(2), 0);
    let size = record.len();
    put_u16(&mut record, 0, size, "row")?;
    put_u16(&mut record, 2, values.len(), "row")?;
    Ok(record)
}

/// Writes the pages to the places of the old ones and the table of pages.
fn store_pages(image: &mut Image<'_>, table: &Object, pages: Vec<Vec<u8>>) -> Result<()> {
    let old = view_pages(&image.bytes, table.start)
        .ok_or_else(|| damaged(table.start, "index of a view", "unknown layout"))?;
    let usual = |(at, page): (usize, &(usize, usize))| match at {
        1 => page.1 == VALUE_PAGE_SIZE,
        _ => page.1 == PAGE_SIZE,
    };
    if old.len() < 2 || !old.iter().enumerate().all(usual) {
        return Err(refuse("its pages have unusual sizes"));
    }
    let mut entries = Vec::new();
    for (number, mut page) in pages.into_iter().enumerate() {
        let start = match old.get(number) {
            Some(&(start, _)) => start,
            None => image.allocate(PAGE_SIZE)?,
        };
        put_u32(&mut page, 0, 0xFF00_0000 | number as u32);
        entries.extend(((start / PAGE) as u32).to_le_bytes());
        entries.extend([0xFF, 0xFF, page[6], page[7], page[0x0A], page[0x0B]]);
        entries.extend([page[0x0F], 0]);
        mark_sectors(&mut page);
        image.bytes[start..start + page.len()].copy_from_slice(&page);
    }
    let count = entries.len() / TABLE_ENTRY;
    for &(start, size) in old.iter().skip(count) {
        image.release(start, size)?;
    }

    let mut contents = image.bytes[table.start..table.start + table.size].to_vec();
    let mut capacity = u32_of(&contents, TABLE_CAPACITY) as usize;
    if count > capacity {
        capacity = count + TABLE_STEP;
    }
    contents.truncate(TABLE_ENTRIES);
    put_u32(&mut contents, TABLE_COUNT, count as u32);
    put_u32(&mut contents, TABLE_CAPACITY, capacity as u32);
    contents.extend(entries);
    for _ in count..capacity {
        contents.extend([0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
    }
    let table = Object { ..*table };
    table.store(image, contents)
}

/// Each sector starts with the same half byte, which shows whether the page was
/// written completely. What was there goes to the head.
fn mark_sectors(page: &mut [u8]) {
    const MARK: u8 = 1;
    page[0x18] = MARK << 4;
    for sector in 1..page.len() / SECTOR {
        let half = page[sector * SECTOR] & 0x0F;
        page[0x18 + sector / 2] |= if sector % 2 == 0 { half << 4 } else { half };
        page[sector * SECTOR] = page[sector * SECTOR] & 0xF0 | MARK;
    }
}

/// Updates the time, the last category and the table of all note IDs.
fn store_state(
    image: &mut Image<'_>,
    state: Object,
    contents: &ViewContents,
    last_category: u32,
    [updated, expires]: [Timedate; 2],
) -> Result<()> {
    let head = state.part(image, 0, FORMULA)?;
    let sizes = [FORMULA_SIZE, SORTINGS_SIZE, TOTALS_SIZE].map(|at| u16_of(head, at));
    let start = FORMULA + sizes.iter().sum::<usize>();
    let old_table = u16_of(head, ID_TABLE_SIZE);
    let old = state.part(image, start, old_table)?;
    if old.get(..4) != Some(&EMPTY_TABLE[..4]) {
        return Err(refuse("its table of note IDs has an unknown layout"));
    }

    // Runs of IDs with the distance 4: their number less 1 and the first one.
    let mut runs: Vec<(u8, u32)> = Vec::new();
    for document in &contents.documents {
        let id = document.note_id;
        match runs.last_mut() {
            Some((more, first)) if *more < 0xFE && *first + 4 * (u32::from(*more) + 1) == id => {
                *more += 1;
            }
            _ => runs.push((0, id)),
        }
    }
    let count = |n: usize| {
        let n = u16::try_from(n).map_err(|_| refuse("it has too many documents"));
        n.map(u16::to_le_bytes)
    };
    let mut table = vec![4, 0, 0, 0];
    table.extend(count(contents.documents.len())?);
    table.extend(count(runs.len())?);
    table.extend([0x41, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    for (more, first) in runs {
        table.push(more);
        table.extend(first.to_le_bytes());
    }

    let mut new = state.part(image, 0, start)?.to_vec();
    put_u16(&mut new, ID_TABLE_SIZE, table.len(), "table of note IDs")?;
    put_u32(&mut new, LAST_CATEGORY, last_category);
    let has_conflict = contents.documents.iter().any(|d| d.conflict.is_some());
    new[OPTIONS] = new[OPTIONS] & !HAS_CONFLICT | u8::from(has_conflict);
    for at in UPDATED {
        put_time(&mut new, at, updated);
    }
    advance_time(&mut new, EXPIRES, expires)?;
    new.extend(table);
    // The sum of all bytes behind the object header, without flag and checksum.
    new[FLAGS] &= !HAS_CHECKSUM;
    put_u32(&mut new, CHECKSUM, 0);
    let sum = new[OBJECT_HEADER..].iter().map(|b| u32::from(*b)).sum();
    new[FLAGS] |= HAS_CHECKSUM;
    put_u32(&mut new, CHECKSUM, sum);
    let mut size = state.size;
    while size < new.len() {
        size += COLLECTION_STEP;
    }
    new.resize(size, 0);
    state.store(image, new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create::take_data_id;
    use crate::index::IdIndex;
    use crate::{create_database, create_document, create_response, delete_document, FieldValue};
    use nsf_core::{Locale, ViewEntry, ViewRow};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const LATER: Timedate = Timedate {
        inner_0: 6_100_000,
        inner_1: 2_470_000,
    };

    /// A column of the test view: its field, and flags and type of its sorting.
    type Column = (&'static str, Option<(u8, u8)>);

    /// The end of the columns, then `SELECT Form = "T"`.
    const SELECTION: &[u8] = b"\x04\0\x04\0\0\0\x16\0\x05\0\x04\0Form\x01\0\x01\0T\0\x0A\x02\x03\0";

    const SORTED: Option<(u8, u8)> = Some((0, 0));
    const CATEGORIES: Option<(u8, u8)> = Some((0, 7));
    const COLUMNS: [Column; 4] = [
        ("Cat", CATEGORIES),
        ("Subject", SORTED),
        ("Num", None),
        ("Long", None),
    ];

    fn open(raw: &[u8]) -> Database {
        Database::open(raw).unwrap()
    }

    fn settings() -> Settings {
        Settings {
            locale: Locale::us(),
            now: TIME,
            user_name: String::new(),
        }
    }

    fn view_format(columns: &[Column], hierarchical: bool) -> Vec<u8> {
        let mut format = vec![0; 10 + 32 * columns.len()];
        format[0] = 1;
        format[2] = columns.len() as u8;
        format[6] = if hierarchical { 0 } else { 2 };
        for (at, (name, _)) in columns.iter().enumerate() {
            let column = &mut format[10 + 32 * at..];
            column[..2].copy_from_slice(b"VC");
            column[4] = name.len() as u8;
            // The numbers are added.
            column[18] = if *name == "Num" { 1 << 2 } else { 0 };
        }
        format.extend(columns.iter().flat_map(|(name, _)| name.bytes()));
        format
    }

    fn collation(columns: &[Column]) -> Vec<u8> {
        let sorted = || {
            columns
                .iter()
                .filter_map(|(name, how)| Some((name, (*how)?)))
        };
        let mut collation = vec![0, 0, sorted().count() as u8, 0, 0, 0x44];
        let mut at = 0u16;
        for (name, (flags, kind)) in sorted() {
            collation.extend([flags, 0x66, kind]);
            collation.extend(at.to_le_bytes());
            collation.extend((name.len() as u16).to_le_bytes());
            at += name.len() as u16;
        }
        collation.extend(sorted().flat_map(|(name, _)| name.bytes()));
        collation
    }

    fn database(columns: &[Column], hierarchical: bool) -> (Vec<u8>, u32) {
        database_with(columns, hierarchical, &[])
    }

    /// A database with a view of all documents, which has no index yet.
    /// `second` is a further sorting.
    fn database_with(columns: &[Column], hierarchical: bool, second: &[Column]) -> (Vec<u8>, u32) {
        database_of(columns, hierarchical, second, false)
    }

    /// `uses_time`: the view has the mark of those with the current time.
    fn database_of(
        columns: &[Column],
        hierarchical: bool,
        second: &[Column],
        uses_time: bool,
    ) -> (Vec<u8>, u32) {
        let raw = create_database("Views", TIME).unwrap();
        let db = open(&raw);
        let mut image = Image::new(&db, Some(TIME)).unwrap();

        let mut names: Vec<&str> = columns.iter().map(|c| c.0).collect();
        names.push("$Conflict");
        names.extend(hierarchical.then_some("$REF"));
        let mut part = (names.len() as u16).to_le_bytes().to_vec();
        for name in &names {
            part.extend((name.len() as u16).to_le_bytes());
        }
        part.extend(names.concat().bytes());
        // Two unknown bytes follow the size of this part.
        let size = part.len() as u8 + 6;
        let formula = [&[0, 0, 5, 0, size, 0, 0, 0][..], &part, SELECTION].concat();
        let size = formula.len() as u8;
        let formula = [&[size], &formula[1..]].concat();

        let mut items = vec![
            ("$TITLE", FieldKind::Text, b"Alle".to_vec()),
            ("$FormulaClass", FieldKind::Text, b"1".to_vec()),
            ("$Formula", FieldKind::Text, formula),
            (
                "$ViewFormat",
                FieldKind::Text,
                view_format(columns, hierarchical),
            ),
            ("$Collation", FieldKind::Text, collation(columns)),
        ];
        if !second.is_empty() {
            items.push(("$Collation1", FieldKind::Text, collation(second)));
        }
        if uses_time {
            items.push(("$FormulaTV", FieldKind::Text, Vec::new()));
        }
        let fields: Vec<_> = items.iter().map(|i| (i.0, type_word(i.1))).collect();
        let numbers = image.typed_name_numbers(&fields).unwrap();
        let id = take_data_id(&mut image).unwrap();
        let originator = [&[0x5A; 16][..], &[1, 0, 0, 0], &[0x5A; 8]].concat();
        let originator = originator.try_into().unwrap();
        let mut record = Record::copy(id, &originator, NoteClass::VIEW, 0x4000, TIME).unwrap();
        for ((_, kind, data), (number, _)) in items.iter().zip(numbers) {
            let value = [&type_word(*kind).to_le_bytes()[..], data].concat();
            record.add_raw(number, ITEM_SUMMARY, 0, 1, value).unwrap();
        }
        let record = record.write(&mut image).unwrap();
        let (bucket, slot) = image.insert_record(&record, None).unwrap();
        image.set_rrv_entry(id, None, bucket, slot).unwrap();
        let mut index = IdIndex::locate(&image).unwrap();
        index.insert(&mut image, &originator, id).unwrap();
        (image.finish().unwrap(), id)
    }

    fn update(raw: &[u8], view: u32) -> Vec<u8> {
        update_view_index(&open(raw), view, &settings(), LATER).unwrap()
    }

    fn note(db: &Database, id: u32) -> ResolvedNote {
        find_note(db, id, "").unwrap()
    }

    /// The stored rows, which must be the calculated ones.
    fn rows(raw: &[u8], view: u32) -> Vec<ViewRow> {
        let db = open(raw);
        let note = note(&db, view);
        let index = db.view_index(&note).unwrap().unwrap();
        assert!(!index.outdated);
        let rows = index.rows(0).unwrap();
        for sorting in (0..index.sortings).filter(|s| index.is_built(*s)) {
            let rows = index.rows(sorting).unwrap();
            let calculated = db.calculate_view(&note, sorting, &settings()).unwrap();
            assert_eq!(rows.len(), calculated.rows.len());
            for (stored, calculated) in rows.iter().zip(&calculated.rows) {
                assert_eq!(stored.entry, calculated.entry);
            }
            assert_eq!(lines(&rows), lines(&calculated.rows));
        }
        rows
    }

    fn free_pages(raw: &[u8]) -> u32 {
        let map = open(raw).allocation_map().unwrap().unwrap();
        map.as_bytes().iter().map(|b| b.count_ones()).sum()
    }

    /// The contents of the object that a field of the view refers to.
    fn object(raw: &[u8], view: u32, name: &str) -> Vec<u8> {
        let db = open(raw);
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let note = note(&db, view);
        let items = db.note_items(&note);
        let item = items.iter().find(|i| names.name(i.name_id) == Some(name));
        let id = u32_of(item.unwrap().data(), 2);
        db.object_record(id).unwrap().to_vec()
    }

    /// The place of the table with the note IDs in the state of an index.
    fn id_table(state: &[u8]) -> usize {
        let sizes = [FORMULA_SIZE, SORTINGS_SIZE, TOTALS_SIZE].map(|at| u16_of(state, at));
        FORMULA + sizes.iter().sum::<usize>()
    }

    fn add(raw: &[u8], parent: Option<u32>, fields: &[(&str, FieldValue)]) -> (Vec<u8>, u32) {
        let fields = [&[("Form", FieldValue::Text("T"))], fields].concat();
        let db = open(raw);
        let new = match parent {
            Some(parent) => create_response(&db, parent, &fields, TIME),
            None => create_document(&db, &fields, TIME),
        };
        let new = new.unwrap();
        (new.image, new.note_id)
    }

    fn lines(rows: &[ViewRow]) -> Vec<String> {
        let line = |row: &ViewRow| {
            let position: Vec<_> = row.position.iter().map(u32::to_string).collect();
            let values = row.values.iter().flatten();
            let values = values.map(|v| v.item().render(FieldKind::Unknown));
            let values: Vec<_> = values
                .map(|v| v.chars().take(9).collect::<String>())
                .collect();
            format!("{} {}", position.join("."), values.join("|"))
        };
        rows.iter().map(line).collect()
    }

    #[test]
    fn an_empty_index_gets_all_rows() {
        let (raw, view) = database(&COLUMNS, true);
        assert!(open(&raw)
            .view_index(&note(&open(&raw), view))
            .unwrap()
            .is_none());
        let raw = update(&raw, view);
        assert_eq!(rows(&raw, view).len(), 1);

        let subject = |text| ("Subject", FieldValue::Text(text));
        let cats = ["B", "A\\x"];
        // Texts of this size are in several pieces.
        let long = "z".repeat(20_000);
        let (raw, first) = add(
            &raw,
            None,
            &[
                subject("eins"),
                ("Cat", FieldValue::TextList(&cats)),
                ("Num", FieldValue::Number(2.0)),
            ],
        );
        let (raw, _) = add(
            &raw,
            Some(first),
            &[subject("re 1"), ("Num", FieldValue::Number(1.5))],
        );
        let fields = [subject("zwei"), ("Long", FieldValue::Text(&long))];
        let (raw, second) = add(&raw, None, &fields);
        let (raw, answer) = add(&raw, Some(second), &[subject("re 2")]);
        let (raw, _) = add(&raw, Some(answer), &[subject("re re 2")]);
        let raw = update(&raw, view);
        let expected = [
            "1 A|2",
            "1.1 x|2",
            "1.1.1 B; A\\x|eins|2",
            "1.1.1.1 re 1|1.5",
            "2 B|2",
            "2.1 B; A\\x|eins|2",
            "2.1.1 re 1|1.5",
            "3 0",
            "3.1 zwei|zzzzzzzzz",
            "3.1.1 re 2",
            "3.1.1.1 re re 2",
            "4 4",
        ];
        assert_eq!(lines(&rows(&raw, view)), expected);
        // The same again changes nothing but the marks of the pages.
        let again = update(&raw, view);
        assert_eq!(
            object(&again, view, "$Collection"),
            object(&raw, view, "$Collection")
        );
        assert_eq!(free_pages(&again), free_pages(&raw));

        // A response without its parent is not shown, but in the index.
        let raw = delete_document(&open(&raw), second, TIME).unwrap();
        let raw = update(&raw, view);
        assert_eq!(rows(&raw, view).len(), 8);
        let state = object(&raw, view, "$Collection");
        assert_eq!(u16_of(&state, id_table(&state) + 4), 4);
    }

    #[test]
    fn all_sortings_have_the_same_responses() {
        let columns = [("Subject", SORTED), ("Num", None)];
        let (raw, view) = database_with(&columns, true, &[("Subject", Some((1, 0)))]);
        let subject = |text| [("Subject", FieldValue::Text(text))];
        let (raw, first) = add(&raw, None, &subject("a"));
        let (raw, _) = add(&raw, None, &subject("b"));
        let (raw, _) = add(&raw, Some(first), &subject("y"));
        let (raw, _) = add(&raw, Some(first), &subject("x"));
        let raw = update(&raw, view);
        assert_eq!(
            lines(&rows(&raw, view)),
            ["1 a", "1.1 x", "1.2 y", "2 b", "3 0"]
        );
        let db = open(&raw);
        let index = db.view_index(&note(&db, view)).unwrap().unwrap();
        let second = index.rows(1).unwrap();
        assert_eq!(lines(&second), ["1 b", "2 a", "2.1 x", "2.2 y", "3 0"]);
    }

    #[test]
    fn elements_of_lists_stay_lists() {
        let columns = [("Cat", CATEGORIES), ("Subject", Some((8, 0)))];
        let (raw, view) = database(&columns, false);
        let fields = [
            ("Cat", FieldValue::TextList(&["K"])),
            ("Subject", FieldValue::TextList(&["b", "a"])),
        ];
        let (raw, _) = add(&raw, None, &fields);
        let single = [
            ("Subject", FieldValue::Text("c")),
            ("Cat", FieldValue::Text("K")),
        ];
        let (raw, _) = add(&raw, None, &single);
        let rows = rows(&update(&raw, view), view);
        assert_eq!(lines(&rows), ["1 K", "1.1 K|a", "1.2 K|b", "1.3 K|c"]);
        let bytes = |row: usize, column: usize| {
            let value = rows[row].values[column].as_ref();
            value.unwrap().as_bytes().to_vec()
        };
        assert_eq!(bytes(0, 0), b"\0\x05K");
        assert_eq!(bytes(1, 0), b"\x01\x05\x01\0\x01\0K");
        assert_eq!(bytes(1, 1), b"\x01\x05\x01\0\x01\0a");
        assert_eq!(bytes(3, 0), b"\0\x05K");
        assert_eq!(bytes(3, 1), b"\0\x05c");
    }

    #[test]
    fn an_index_grows_and_shrinks_with_its_documents() {
        let columns = [("Cat", CATEGORIES), ("Subject", SORTED), ("Long", None)];
        let (raw, view) = database(&columns, false);
        let raw = update(&raw, view);
        let before = object(&raw, view, "$ViewContainer").len();
        let mut large = raw.clone();
        let mut ids = Vec::new();
        for i in 0..120 {
            let subject = format!("{:03}{}", i * 37 % 120, "x".repeat(i % 90));
            let long = "y".repeat(if i % 3 == 0 { 700 } else { 90 });
            let fields = [
                ("Subject", FieldValue::Text(&subject)),
                ("Long", FieldValue::Text(&long)),
                ("Cat", FieldValue::Text("K")),
            ];
            let id;
            (large, id) = add(&large, None, &fields);
            ids.push(id);
        }
        let used = free_pages(&large);
        let large = update(&large, view);
        assert_eq!(rows(&large, view).len(), 121);
        assert!(free_pages(&large) < used);
        let table = object(&large, view, "$ViewContainer");
        assert!(table.len() > before);
        assert_eq!(table.len(), u32_of(&table, 2) as usize);

        let mut small = large;
        for id in ids.into_iter().skip(3) {
            small = delete_document(&open(&small), id, TIME).unwrap();
        }
        let used = free_pages(&small);
        let small = update(&small, view);
        assert_eq!(rows(&small, view).len(), 4);
        // All pages but the first two can be used again.
        assert_eq!(
            u32_of(&object(&small, view, "$ViewContainer"), TABLE_COUNT),
            2
        );
        assert!(free_pages(&small) > used);
    }

    #[test]
    fn many_rows_need_several_levels_of_nodes() {
        let contents = ViewContents {
            documents: Vec::new(),
            sortings: Vec::new(),
            responses: Vec::new(),
        };
        let mut writer = Writer::new(&contents, Vec::new());
        writer.pages.push(Page {
            objects: vec![vec![0; ROOT]],
            single: false,
        });
        let entry = |i: u32| Entry {
            rows: 0,
            below: NOWHERE,
            key: [&i.to_be_bytes()[..], &[0; 396]].concat(),
            data: Vec::new(),
            separate: NOWHERE,
        };
        let rows: Vec<_> = (0..1000).map(entry).collect();
        writer.tree(0, rows, Kind::Rows, &[]).unwrap();
        let root = writer.at(0).unwrap().clone();
        assert_eq!((root[0x10], root[0x11], u32_of(&root, 0x1C)), (1, 3, 1000));
        // Rows by their first four bytes, and the entries above by the last row.
        fn keys(writer: &mut Writer, reference: u32, height: u8, last: bool) -> Vec<u32> {
            let node = writer.at(reference).unwrap().clone();
            assert_eq!((node.len(), node[0]), (BODY, height));
            let mut all = Vec::new();
            let count = u16_of(&node, 4);
            for i in 0..count {
                let entry = &node[NODE_HEADER + i * ENTRY..][..ENTRY];
                let key = &node[u16_of(entry, 12)..][..u16_of(entry, 16)];
                let key = key
                    .get(..4)
                    .map(|k| u32::from_be_bytes(k.try_into().unwrap()));
                let end = entry[8] == 1;
                assert_eq!(end, last && i + 1 == count);
                assert_eq!(end, key.is_none());
                if height == 0 {
                    all.extend(key);
                    continue;
                }
                let below = keys(writer, u32_of(entry, 4), height - 1, end);
                assert_eq!(u32_of(entry, 0) as usize, below.len() + usize::from(end));
                if !end {
                    assert_eq!(key.as_ref(), below.last());
                }
                all.extend(below);
            }
            all
        }
        let top = u32_of(&root, 8);
        assert_eq!(
            keys(&mut writer, top, 2, true),
            (0..1000).collect::<Vec<_>>()
        );
    }

    #[test]
    fn notes_accepts_the_state_only_with_its_checksum() {
        let (raw, view) = database(&COLUMNS, true);
        let (raw, _) = add(&raw, None, &[("Subject", FieldValue::Text("a"))]);
        let mut state = object(&update(&raw, view), view, "$Collection");
        for at in UPDATED {
            assert_eq!(u32_of(&state, at), LATER.inner_0);
        }
        assert_eq!(
            u32_of(&state, EXPIRES + 4) & 0xFF_FFFF,
            LATER.inner_1 + DAYS
        );
        assert_eq!(u32_of(&state, LAST_CATEGORY), 1);
        let sum = u32_of(&state, CHECKSUM);
        put_u32(&mut state, CHECKSUM, 0);
        let all: u32 = state[OBJECT_HEADER..].iter().map(|b| u32::from(*b)).sum();
        assert_eq!(sum, all - u32::from(HAS_CHECKSUM));
    }

    #[test]
    fn records_keep_missing_values_and_long_lists_of_columns() {
        let shared = HashMap::from([(b"\0\x05ab".to_vec(), 23)]);
        let text = |t: &[u8]| Some(Some([&[0, 5], t].concat()));
        let short = record(&[text(b"abc"), None, Some(None), text(b"ab")], &shared).unwrap();
        let expected = b"\x14\0\x04\0\x0D\0\0\x03\x05\0\0\0\x17\x80\0\x05abc\0";
        assert_eq!(short, expected);
        // From the 25th column on, the size is always there.
        let mut values = vec![None; 26];
        values[25] = text(b"x");
        let long = record(&values, &shared).unwrap();
        assert_eq!(long, b"\x10\0\x1A\0\0\0\0\0\0\0\x03\0\0\x05x\0");
        assert!(record(&[Some(Some(vec![0; 0x8000]))], &shared).is_err());
        assert!(record(&vec![Some(Some(vec![0; 0x7000])); 3], &shared).is_err());
    }

    #[test]
    fn a_new_index_describes_the_design() {
        let second = [("Num", Some((1, 0)))];
        let (raw, view) = database_with(&COLUMNS, true, &second);
        let before = open(&raw);
        let state = object(&update(&raw, view), view, "$Collection");
        let sizes = [FORMULA_SIZE, SORTINGS_SIZE, TOTALS_SIZE].map(|at| u16_of(&state, at));
        let ends = [sizes[0], sizes[0] + sizes[1], sizes.iter().sum()].map(|n| FORMULA + n);
        let formula = &state[FORMULA..ends[0]];
        assert_eq!(formula[..12], [84, 0, 5, 0, 56, 0, 52, 0, 7, 0, 3, 0]);
        assert_eq!(
            formula[24..62],
            *b"CatSubjectNumLong$Conflict$REF$C1$\x04\0\x04\0"
        );
        let sortings = &state[ends[0]..ends[1]];
        assert_eq!(sortings[..8], [32, 0, 1, 0, 0, 0, 0, 0]);
        assert_eq!(sortings[16..24], [17, 0, 1, 0, 0, 0, 0, 2]);
        assert_eq!(
            sortings[32..][..14],
            [0, 0, 2, 0, 0, 0x44, 0, 0x66, 7, 0, 0, 0, 3, 0]
        );
        assert_eq!(state[ends[1]..ends[2]], [0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(state[OPTIONS], 0x32);

        // The view note is the same but for the two objects.
        let after = open(&update(&raw, view));
        let [before, after] = [&before, &after].map(|db| note(db, view).header);
        assert_eq!(
            after.modification_time.sort_key(),
            before.modification_time.sort_key()
        );
        assert_eq!(after.sequence_number, before.sequence_number);
        assert_eq!(after.number_of_note_items, before.number_of_note_items + 2);
    }

    #[test]
    fn sortings_on_demand_are_left_out() {
        let columns = [("Subject", SORTED), ("Num", None)];
        let second = [("Subject", Some((1, 0)))];
        let (mut raw, view) = database_with(&columns, true, &second);
        let (first, second) = (collation(&columns), collation(&second));
        let place = |raw: &[u8], bytes: &[u8]| {
            let mut places = raw.windows(bytes.len());
            places.position(|w| w == bytes).unwrap()
        };
        let (first, second) = (place(&raw, &first), place(&raw, &second));
        // The first one is always needed.
        raw[first + 4] |= ON_DEMAND;
        raw[second + 4] |= ON_DEMAND;
        let (raw, _) = add(&raw, None, &[("Subject", FieldValue::Text("a"))]);
        let new = update(&raw, view);
        let index = |raw: &[u8]| {
            let db = open(raw);
            db.view_index(&note(&db, view)).unwrap().unwrap()
        };
        let built = |raw: &[u8]| [0, 1, 2].map(|s| index(raw).is_built(s));
        assert_eq!(built(&new), [true, false, false]);
        assert_eq!(index(&new).sortings, 2);
        assert!(index(&new).rows(1).is_err());
        let state = object(&new, view, "$Collection");
        assert_eq!(u32_of(&state, RESPONSE_SLOT), 2 << 24);
        assert_eq!(u32_of(&state, NOTE_ID_SLOT), 4 << 24);

        // It stays like this until somebody has used the sorting.
        let (more, _) = add(&new, None, &[("Subject", FieldValue::Text("b"))]);
        let mut more = update(&more, view);
        assert_eq!(built(&more), [true, false, false]);
        assert_eq!(rows(&more, view).len(), 3);
        let state = object(&more, view, "$Collection");
        let heads = FORMULA + u16_of(&state, FORMULA_SIZE);
        let at = place(&more, &state) + heads + SORTING_HEAD + 4;
        assert_eq!(u32_of(&more, at), NOWHERE);
        put_u32(&mut more, at, 6 << 24);
        let used = update(&more, view);
        assert_eq!(built(&used), [true, true, false]);
        assert_eq!(rows(&used, view).len(), 3);
    }

    #[test]
    fn views_with_the_current_time_are_marked() {
        for uses_time in [false, true] {
            let (raw, view) = database_of(&COLUMNS, true, &[], uses_time);
            let db = open(&update(&raw, view));
            let index = db.view_index(&note(&db, view)).unwrap().unwrap();
            assert_eq!((index.outdated, index.uses_time), (false, uses_time));
        }
    }

    #[test]
    fn the_options_say_how_long_an_index_is_kept() {
        let after = |options: &[u8]| {
            let time = expiry(TIME, options);
            (time.inner_1 - TIME.inner_1, time.inner_0)
        };
        for default in [&b""[..], b"/O", b"/P=", b"/P=x", b"/P=99999"] {
            assert_eq!(after(default), (DAYS, TIME.inner_0));
        }
        assert_eq!(after(b"/P=720"), (30, TIME.inner_0));
        assert_eq!(after(b"/C/P=7"), (0, TIME.inner_0 + 2_520_000));
        assert_eq!(after(b"/P=8/O"), (1, 240_000));
    }

    #[test]
    fn a_new_design_gets_a_new_index() {
        let (raw, view) = database(&COLUMNS, true);
        let (raw, _) = add(&raw, None, &[("Subject", FieldValue::Text("a"))]);
        let mut raw = update(&raw, view);
        let state = object(&raw, view, "$Collection");
        let place = |raw: &[u8], bytes: &[u8]| {
            let mut places = raw.windows(bytes.len()).step_by(PAGE);
            places.position(|w| w == bytes).unwrap() * PAGE
        };
        // An index for an older design, with other columns.
        let at = place(&raw, &state);
        raw[at + VIEW_CHANGED] ^= 1;
        raw[at + FORMULA + 26] = b'x';
        let used = free_pages(&raw);
        let raw = update(&raw, view);
        assert_eq!(object(&raw, view, "$Collection"), state);
        assert_eq!(free_pages(&raw), used);
        assert_eq!(rows(&raw, view).len(), 3);
    }

    #[test]
    fn only_views_without_an_index_get_one() {
        let (raw, view) = database(&COLUMNS, true);
        let create = |raw: &[u8]| create_view_indexes(&open(raw), &settings(), LATER).unwrap();
        let first = create(&raw);
        assert_eq!(first.created, [view]);
        assert!(first.refused.is_empty());
        assert_eq!(first.image, update(&raw, view));

        // An index that is out of date is not the business of this function.
        let (raw, _) = add(&first.image, None, &[("Subject", FieldValue::Text("a"))]);
        let again = create(&raw);
        assert!(again.created.is_empty() && again.refused.is_empty());
        assert_eq!(open(&again.image).bytes(), open(&raw).bytes());

        // A view with an unknown sorting is reported and stays as it is.
        let find = |raw: &[u8], bytes: &[u8]| {
            let mut found = raw.windows(bytes.len());
            found.position(|w| w == bytes).unwrap()
        };
        let (mut raw, view) = database(&COLUMNS, true);
        let at = find(&raw, &collation(&COLUMNS));
        raw[at + 5] ^= 1;
        let refused = create(&raw);
        assert!(refused.created.is_empty());
        assert_eq!(refused.refused.len(), 1);
        assert_eq!(refused.refused[0].0, view);
        assert_eq!(open(&refused.image).bytes(), open(&raw).bytes());
    }

    #[test]
    fn documents_with_the_same_key_are_not_in_the_index() {
        let (raw, view) = database(&COLUMNS, true);
        let mut raw = raw;
        let bytes = collation(&COLUMNS);
        let at = raw.windows(bytes.len()).position(|w| w == bytes);
        raw[at.unwrap() + 4] |= 1;
        let documents = |raw: &[u8]| {
            let db = open(raw);
            let index = db.calculate_index(&note(&db, view), &settings());
            let is_document = |row: &ViewRow| matches!(row.entry, ViewEntry::Document { .. });
            let shown = rows(raw, view).iter().filter(|r| is_document(r)).count();
            assert_eq!(index.unwrap().documents.len(), shown);
            shown
        };
        let raw = update(&raw, view);
        let before = documents(&raw);
        let subject = [("Subject", FieldValue::Text("twice"))];
        let (raw, _) = add(&raw, None, &subject);
        let (raw, _) = add(&raw, None, &subject);
        assert_eq!(documents(&update(&raw, view)), before + 1);
    }

    #[test]
    fn unknown_designs_are_refused() {
        let formula = |bytes: &[u8]| index_formula(bytes).is_ok();
        let good = [
            &[40, 0, 5, 0, 12, 0, 8, 0, 1, 0, 2, 0, b'A', b'B'][..],
            SELECTION,
        ]
        .concat();
        assert_eq!(good.len(), 40);
        assert!(formula(&good));
        for (at, value) in [(0, 41), (2, 4), (4, 90), (4, 10), (8, 3), (10, 3)] {
            let mut bad = good.clone();
            bad[at] = value;
            assert!(!formula(&bad), "{at} {value}");
        }
        assert!((0..good.len()).all(|end| !formula(&good[..end])));
        let sorting = collation(&COLUMNS);
        assert!(index_sortings(std::slice::from_ref(&sorting)).is_ok());
        assert!(index_sortings(&[sorting[..15].to_vec()]).is_err());
        assert!(index_sortings(&[vec![0; 5]]).is_err());
    }

    #[test]
    fn what_is_not_understood_is_refused() {
        let (raw, view) = database(&COLUMNS, true);
        let (raw, document) = add(&raw, None, &[("Subject", FieldValue::Text("a"))]);
        let run = |raw: &[u8], id| update_view_index(&open(raw), id, &settings(), LATER);
        assert!(run(&raw, document).is_err());
        assert!(run(&raw, 0x7FF2).is_err());
        let raw = run(&raw, view).unwrap();
        let place = |name| {
            let object = object(&raw, view, name);
            let mut places = raw.windows(object.len()).step_by(PAGE);
            places.position(|w| w == object).unwrap() * PAGE
        };
        let (state, table) = (place("$Collection"), place("$ViewContainer"));
        let ids = id_table(&raw[state..]);
        // Another version, sorting or tree, and other pages.
        for at in [
            state + OBJECT_HEADER + 2,
            state + SORTINGS,
            state + ids,
            table + TABLE_COUNT,
            table + TABLE_CAPACITY,
        ] {
            let mut raw = raw.clone();
            raw[at] ^= 1;
            assert!(run(&raw, view).is_err(), "{at:X}");
        }
        // Damage must not lead to more than an error.
        for i in 0..600 {
            let mut raw = raw.clone();
            raw[[state + OBJECT_HEADER, table][i % 2] + i / 2] ^= 1 << (i % 8) | 0x80;
            let _ = run(&raw, view);
        }
        let stored = rows(&raw, view);
        assert!(
            matches!(stored[1].entry, ViewEntry::Document { note_id, .. } if note_id == document)
        );
    }
}

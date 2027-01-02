//! The container of a compiled script: names, declarations, code and the
//! check value. The layout is described in `docs/format-notes.md`.

use std::collections::HashMap;

use super::classes::{self, Kind, Slot, OBJECT};
use super::constants::stored;
use super::libraries::{Export, FIXED};
use super::syntax::Shape;
use super::types::{Type, Value};

/// Names that are in every script, behind that of the script itself.
const FIXED_NAMES: [&str; 6] = ["NEW", "DELETE", "INITIALIZE", "TERMINATE", "OBJECT", ""];
/// Kind that fills the space up to the next aligned declaration.
const FILLER: u16 = 0x19;

/// The version of a script without newer parts of the language.
const OLDEST: (u8, u8) = (3, 0);
const NAME_BUCKETS: usize = 7;
pub const SCOPE_BUCKETS: usize = 13;
/// Count, first and last symbol, and the first and last one of each bucket.
pub const SCOPE_LEN: usize = 8 + 4 * SCOPE_BUCKETS;

/// Offsets in the header.
const NAME_TABLE: usize = 0x2C;
pub const LAST_USE: usize = 0x22;
pub const MODULE_SCOPE: usize = 0x40;
const IMPORT_SCOPE: usize = 0x7C;
pub const CLASS_SCOPE: usize = 0xB8;
pub const IMPORTED_CLASS_SCOPE: usize = 0xF4;
const CHECKED_END: usize = 0x130;
pub const HEADER_LEN: usize = 0x204;
/// Notes divides larger declarations, too, but this is not known enough.
const MAX_DECLARATIONS: usize = 0xFF00;
/// Scripts with more code have the newer version and a mark for it.
const OLD_MAX_CODE: usize = 0xFC00;
/// The most bytes in a part behind the header.
const PART_LEN: usize = 0xFF8;

/// Kinds of the parts behind the header.
pub const CODE_END: u16 = 2;
pub const NAMES: u16 = 3;
pub const CODE: u16 = 4;
pub const DECLARATIONS: u16 = 5;
pub const NAMES_SIZE: u16 = 8;
pub const NAMES_TABLE: u16 = 9;
const END: u16 = 0x0A;
const GLOBALS_SIZE: u16 = 0x0B;
pub const DECLARATIONS_SIZE: u16 = 0x0D;
pub const DECLARATIONS_TABLE: u16 = 0x0E;
const FORMULAS: u16 = 7;
const SECTIONS: u16 = 0x11;

/// More does not fit into the numbers of the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

/// The hash of names in both tables.
fn hash(name: &str) -> u16 {
    name.encode_utf16()
        .fold(0u16, |hash, unit| hash.rotate_left(1) ^ unit)
}

/// The most bytes in a block of names. Notes begins another one then.
const MAX_BLOCK: usize = 0xFF20;
/// The first means that a part of the source has no own name, and the other one
/// would look like the end in the links between the names.
const RESERVED_NUMBERS: [u16; 2] = [0, 3];

/// All names and texts of a script. Each is there only once.
///
/// The number of a name is its position. Those behind the first block do not fit
/// into 16 bits. They get the free numbers from 1, and a table has the block and
/// the position for each.
pub struct Names {
    blocks: Vec<Vec<u8>>,
    table: Vec<u32>,
    /// The numbers of the names in the first block.
    positions: Vec<u16>,
    numbers: HashMap<String, u16>,
    /// The block and position of the last name of each bucket.
    last: [Option<(usize, usize)>; NAME_BUCKETS],
    first: [u16; NAME_BUCKETS],
    too_large: bool,
}

impl Names {
    pub fn new(module: &str) -> Self {
        let mut names = Self {
            blocks: vec![Vec::new()],
            table: Vec::new(),
            positions: Vec::new(),
            numbers: HashMap::new(),
            last: [None; NAME_BUCKETS],
            first: [0xFFFF; NAME_BUCKETS],
            too_large: false,
        };
        names.add(module);
        for name in FIXED_NAMES {
            names.add(name);
        }
        names
    }

    /// The number of the name in the code and in the declarations.
    pub fn add(&mut self, name: &str) -> u16 {
        if let Some(&number) = self.numbers.get(name) {
            return number;
        }
        let units: Vec<u16> = name.encode_utf16().collect();
        let len = (4 + 2 * units.len() + 2 + 3) & !3;
        if len > MAX_BLOCK || self.table.len() > 0xF000 {
            self.too_large = true;
            return 0;
        }
        // A short name can still fit into a block that had no room for a long one.
        let fits = |block: &Vec<u8>| block.len() + len <= MAX_BLOCK;
        let block = self.blocks.iter().position(fits).unwrap_or_else(|| {
            self.blocks.push(Vec::new());
            self.blocks.len() - 1
        });
        let position = self.blocks[block].len();
        let number = match block {
            0 => {
                self.positions.push(position as u16 + 4);
                position as u16 + 4
            }
            _ => self.new_number(((block << 16) + position + 4) as u32),
        };
        let link = number.wrapping_sub(4);

        let bytes = &mut self.blocks[block];
        put(bytes, 0xFFFF);
        put(bytes, units.len() as u16);
        for unit in units {
            put(bytes, unit);
        }
        bytes.resize(position + len, 0);

        let bucket = usize::from(hash(name)) % NAME_BUCKETS;
        match self.last[bucket] {
            Some((block, position)) => set(&mut self.blocks[block], position, link),
            None => self.first[bucket] = link,
        }
        self.last[bucket] = Some((block, position));
        self.numbers.insert(name.to_string(), number);
        number
    }

    /// Adds a name behind the first block to the table.
    fn new_number(&mut self, position: u32) -> u16 {
        loop {
            let number = self.table.len() as u16;
            if RESERVED_NUMBERS.contains(&number) {
                self.table.push(position);
            } else if self.positions.binary_search(&number).is_ok() {
                self.table.push(number.into());
            } else {
                self.table.push(position);
                return number;
            }
        }
    }
}

/// The symbols of a script, of a procedure or of a class.
#[derive(Default)]
struct Scope {
    /// Position and hash of each symbol.
    symbols: Vec<(u16, u16)>,
}

impl Scope {
    /// Connects the symbols with each other and returns the table.
    fn finish(&self, declarations: &mut [u8]) -> Vec<u8> {
        let mut table = vec![0; SCOPE_LEN];
        let (Some(first), Some(last)) = (self.symbols.first(), self.symbols.last()) else {
            return table;
        };
        table[..4].copy_from_slice(&(self.symbols.len() as u32).to_le_bytes());
        set(&mut table, 4, first.0);
        set(&mut table, 6, last.0);
        for pair in self.symbols.windows(2) {
            set(declarations, usize::from(pair[0].0) + 4, pair[1].0);
        }
        for bucket in 0..SCOPE_BUCKETS {
            let mut last = None;
            for &(position, _) in self
                .symbols
                .iter()
                .filter(|(_, hash)| usize::from(*hash) % SCOPE_BUCKETS == bucket)
            {
                match last {
                    Some(last) => set(declarations, usize::from(last) + 6, position),
                    None => set(&mut table, 8 + 4 * bucket, position),
                }
                set(&mut table, 10 + 4 * bucket, position);
                last = Some(position);
            }
        }
        table
    }
}

/// Where a symbol is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Module,
    /// The variables of the procedure with this number.
    Locals(usize),
    /// The labels of the procedure with this number.
    Labels(usize),
    /// The classes of Notes.
    Classes,
    /// The members of the class with this number among those that are used.
    Members(usize),
    /// What comes from script libraries.
    Imports,
    /// The classes and types that come from them.
    ImportedClasses,
    /// The members of the class or `Type` with this number among those of the
    /// script and of its libraries.
    Own(usize),
}

/// A class or a `Type`, of the script or of a library.
#[derive(Default)]
struct OwnClass {
    position: u16,
    members: Scope,
    /// The positions of `New` and `Delete`.
    ends: [u16; 2],
}

/// The declarations: a list of records, which refer to each other by position.
pub struct Declarations {
    /// Begins with the check value.
    bytes: Vec<u8>,
    module: Scope,
    /// Position, variables and labels of each procedure.
    procedures: Vec<(u16, Scope, Scope)>,
    /// Number and position of the used classes, and their members.
    classes: Vec<(u8, u16, Scope)>,
    /// The declared members of these: the class, the place in it, and the position.
    members: Vec<(u8, usize, u16)>,
    class_scope: Scope,
    own_classes: Vec<OwnClass>,
    /// Where the position of an own class is needed.
    class_uses: Vec<(usize, u16)>,
    /// What comes from script libraries, and the last of these.
    imports: Scope,
    imported_classes: Scope,
    last_use: u16,
    /// The last item of each bucket.
    items: [Option<u16>; SCOPE_BUCKETS],
    /// The libraries of Notes with classes, and their positions.
    libraries: Vec<(classes::Library, u16)>,
    /// The name of the extension with the classes for Java, as it is written.
    pub java: Option<String>,
    last_library: u16,
    /// The functions of other libraries, with the names of these.
    externals: Vec<(u16, u16)>,
    /// The names of these libraries, and their positions.
    external_libraries: Vec<(u16, u16)>,
    /// The class that was completed last.
    last_class: u16,
    pub count: u32,
    /// The last constant without a name.
    last_constant: u16,
    /// The compiled formulas of `Evaluate`.
    formulas: Vec<u8>,
    pub initialize: u16,
    pub terminate: u16,
    /// How texts are compared.
    pub comparison: u8,
    /// The version of the language that the code needs.
    version: (u8, u8),
    too_large: bool,
}

/// Parts of the record of a procedure.
pub const LOCALS: usize = 0x10;
pub const PARAMETERS: usize = 0x4C;
const STACK: usize = 0x50;
const CODE_START: usize = 0x54;
const LOCALS_SIZE: usize = 0x58;
const LABELS: usize = 0x5C;
pub const PROCEDURE_LEN: usize = 0x98;

/// The end of the GUIDs of the classes, behind the byte of their library.
const ARRAY: u16 = 0x0E;
/// It is a parameter by value, or the value of a property.
const BY_VALUE: u16 = 0x0800;
const OWN_RECORD: u16 = 0x0A;
const RECORD_LEN: usize = 0x54;
const OWN_CLASS: u16 = 0x0B;
const OWN_CLASS_LEN: usize = 0x5C;
pub const PROPERTY: u16 = 9;
/// The flags of both parts of a property.
const GET: u16 = 0x400;
const SET: u16 = 0x600;
/// Parts of the record of a class.
pub const MEMBERS: usize = 0x10;
const CLASS_LEN: usize = 0x90;
pub const CLASS_LIBRARY: usize = 0x7E;
/// The last event of a class.
const CLASS_EVENTS: usize = 0x82;
const EVENT: u16 = 0x13;
/// There is no name.
pub const NO_NAME: u16 = 0xFFFF;

impl Declarations {
    pub fn new() -> Self {
        Self {
            bytes: vec![0; 4],
            module: Scope::default(),
            procedures: Vec::new(),
            classes: Vec::new(),
            members: Vec::new(),
            class_scope: Scope::default(),
            own_classes: Vec::new(),
            class_uses: Vec::new(),
            imports: Scope::default(),
            imported_classes: Scope::default(),
            last_use: 0,
            items: [None; SCOPE_BUCKETS],
            libraries: Vec::new(),
            java: None,
            last_library: 0,
            externals: Vec::new(),
            external_libraries: Vec::new(),
            last_class: 0,
            count: 0,
            last_constant: 0,
            formulas: Vec::new(),
            initialize: 0,
            terminate: 0,
            comparison: 0,
            version: OLDEST,
            too_large: false,
        }
    }

    /// Adds a record with a name, a type and up to two more numbers.
    pub fn add(
        &mut self,
        place: Place,
        kind: u16,
        flags: u16,
        name: (u16, &str),
        rest: [u16; 3],
    ) -> u16 {
        let position = self.start(place, kind, flags, name);
        put(&mut self.bytes, rest[0]);
        put(&mut self.bytes, rest[1]);
        put(&mut self.bytes, rest[2]);
        position
    }

    /// Makes room for the numbers of own classes, whose declarations follow.
    pub fn expect_classes(&mut self, count: usize) {
        self.own_classes.resize_with(count, Default::default);
    }

    /// Adds the declaration of an own class or of a `Type`. Its members follow
    /// it.
    pub fn add_class(
        &mut self,
        class: usize,
        is_record: bool,
        flags: u16,
        name: (u16, &str),
    ) -> u16 {
        self.start_class(Place::Classes, class, is_record, flags, name)
    }

    fn start_class(
        &mut self,
        place: Place,
        class: usize,
        is_record: bool,
        flags: u16,
        name: (u16, &str),
    ) -> u16 {
        let kind = if is_record { OWN_RECORD } else { OWN_CLASS };
        let position = self.start(place, kind, flags, name);
        let len = if is_record { RECORD_LEN } else { OWN_CLASS_LEN };
        self.bytes.resize(usize::from(position) + len - 2, 0);
        put(&mut self.bytes, FILLER);
        self.own_classes[class].position = position;
        position
    }

    /// Adds a class or a `Type` of a library: the positions of the library and
    /// of the class in it, its size, and how a `Type` is aligned.
    pub fn add_imported_class(
        &mut self,
        class: usize,
        from: (u16, u16),
        is_record: bool,
        flags: u16,
        name: (u16, &str),
        (size, alignment): (u16, u16),
    ) -> u16 {
        self.put_origin(if is_record { 0x25 } else { 0x26 }, from);
        let position = self.start_class(Place::ImportedClasses, class, is_record, flags, name);
        let start = usize::from(position);
        set(&mut self.bytes, start + 0x4C, size);
        if is_record {
            set(&mut self.bytes, start + 0x4E, alignment);
        }
        position
    }

    fn put_origin(&mut self, header: u16, from: (u16, u16)) {
        for value in [header, from.0, from.1, 0] {
            put(&mut self.bytes, value);
        }
    }

    /// Sets the last parts of the declaration of an own class: its size, the
    /// position of the base class, those of `New` and `Delete`, and the number
    /// of parameters of `New`.
    pub fn finish_class(&mut self, class: usize, size: u16, parts: [u16; 4]) {
        self.own_classes[class].ends = [parts[1], parts[2]];
        let start = usize::from(self.own_classes[class].position);
        set(&mut self.bytes, start + 0x4C, size);
        for (index, part) in parts.into_iter().enumerate() {
            set(&mut self.bytes, start + 0x52 + 2 * index, part);
        }
    }

    /// The same for a `Type`: its size, how it is aligned, the size without the
    /// space for that, and flags for what is in it.
    pub fn finish_record(&mut self, class: usize, sizes: [u16; 3], flags: u16) {
        let start = usize::from(self.own_classes[class].position);
        for (index, size) in sizes.into_iter().enumerate() {
            set(&mut self.bytes, start + 0x4C + 2 * index, size);
        }
        self.bytes[start + 2] |= flags as u8;
    }

    /// Remembers that a variable has the type of an own class.
    pub fn use_class(&mut self, variable: u16, class: u16) {
        let place = usize::from(variable) + 0x0E;
        self.class_uses.push((place, class));
    }

    /// Writes the positions of the own classes where they are needed.
    pub fn finish_class_uses(&mut self) {
        for (place, class) in std::mem::take(&mut self.class_uses) {
            let position = self.own_class(class);
            set(&mut self.bytes, place, position);
        }
    }

    pub fn own_class(&self, class: u16) -> u16 {
        self.own_classes[usize::from(class)].position
    }

    /// The positions of `New` and `Delete` of an own class.
    pub fn ends_of_class(&self, class: u16) -> [u16; 2] {
        self.own_classes[usize::from(class)].ends
    }

    /// The position of `Property Set`, from that of an imported `Property Get`.
    pub fn imported_set(&self, get: u16) -> u16 {
        let start = usize::from(get) + 0x0E;
        u16::from_le_bytes([self.bytes[start], self.bytes[start + 1]])
    }

    pub fn set_place(&mut self, place: usize, position: u16) {
        set(&mut self.bytes, place, position);
    }

    /// Adds the declarations for both parts of a property and returns their
    /// numbers and positions.
    pub fn add_property(
        &mut self,
        place: Place,
        flags: u16,
        name: (u16, &str),
        type_: u16,
    ) -> [(usize, u16); 2] {
        let get = self.add_procedure(place, PROPERTY, flags | GET, name, type_);
        let position = self.position();
        // Only the first one can be found and counts.
        self.start_hidden(PROPERTY, flags | SET);
        self.count = self.count.saturating_sub(1);
        put(&mut self.bytes, name.0);
        let set_ = self.finish_procedure(position, 0);
        self.set_parameters(set_.0, 1);
        if let Place::Own(class) = place {
            let class = self.own_classes[class].position;
            for (_, position) in [get, set_] {
                set(&mut self.bytes, usize::from(position) + 0x0C, class);
            }
        }
        [get, set_]
    }

    /// Marks a part of a property that is there, and whether it has parameters.
    pub fn use_property(&mut self, position: u16, has_parameters: bool) {
        let place = usize::from(position) + 2;
        self.bytes[place] |= 8;
        self.bytes[place + 1] |= if has_parameters { 8 } else { 0 };
    }

    /// Sets the number of parameters of `Property Get` where only `Property Set`
    /// is there yet.
    pub fn expect_parameters(&mut self, get: (usize, u16), count: u16) {
        self.set_parameters(get.0, count);
        self.bytes[usize::from(get.1) + 3] |= if count > 0 { 8 } else { 0 };
    }

    /// Adds a procedure and returns its number and position.
    pub fn add_procedure(
        &mut self,
        place: Place,
        kind: u16,
        flags: u16,
        name: (u16, &str),
        result: u16,
    ) -> (usize, u16) {
        let position = self.start(place, kind, flags, name);
        let procedure = self.finish_procedure(position, result);
        if let Place::Own(class) = place {
            let class = self.own_classes[class].position;
            set(&mut self.bytes, usize::from(position) + 0x0C, class);
        }
        procedure
    }

    /// Adds a function of a library that is not one of Notes. The numbers are
    /// its type, its name there, and that of the library.
    pub fn add_external(
        &mut self,
        flags: u16,
        name: (u16, &str),
        (type_, alias, library): (u16, u16, u16),
        types: &[(u16, u16)],
    ) -> u16 {
        let position = self.start(Place::Module, 0x0F, flags, name);
        self.externals.push((position, library));
        let count = types.len() + types.iter().filter(|(_, class)| *class != 0).count();
        for value in [type_, 0, 0, 0, 0, alias, 0, 0, 0, 0, 0] {
            put(&mut self.bytes, value);
        }
        for value in [count as u16, types.len() as u16 - 1, 0] {
            put(&mut self.bytes, value);
        }
        for &(type_, class) in types {
            put(&mut self.bytes, type_);
            if class != 0 {
                put(&mut self.bytes, class);
            }
        }
        if self.bytes.len() % 4 != 0 {
            put(&mut self.bytes, FILLER);
        }
        position
    }

    /// Adds a function of the script language that is like these.
    pub fn add_runtime(&mut self, name: (u16, &str), number: u16, types: &[(u16, u16)]) -> u16 {
        let position = self.add_external(0x0C, name, (types[0].0, 0, 0), types);
        self.externals.pop();
        set(&mut self.bytes, usize::from(position) + 0x16, NO_NAME);
        set(&mut self.bytes, usize::from(position) + 0x10, number);
        position
    }

    /// The position of the library of such functions, which is added if needed.
    fn external_library(&mut self, name: u16) -> u16 {
        let known = self.external_libraries.iter();
        if let Some((_, position)) = known.clone().find(|(known, _)| *known == name) {
            return *position;
        }
        let position = self.add_library(name, NO_NAME);
        self.external_libraries.push((name, position));
        position
    }

    /// Adds the library of the function that was declared first or last, of those
    /// that have none yet.
    pub fn finish_external(&mut self, first: bool) {
        let index = if first { 0 } else { self.externals.len() - 1 };
        let (function, name) = self.externals.remove(index);
        let position = self.external_library(name);
        set(&mut self.bytes, usize::from(function) + 0x18, position);
    }

    fn finish_procedure(&mut self, position: u16, result: u16) -> (usize, u16) {
        put(&mut self.bytes, result);
        let len = usize::from(position) + PROCEDURE_LEN;
        self.bytes.resize(len, 0);
        self.procedures
            .push((position, Scope::default(), Scope::default()));
        (self.procedures.len() - 1, position)
    }

    /// Adds a constant that has a name. Returns the position of its value.
    pub fn add_constant(
        &mut self,
        place: Place,
        flags: u16,
        name: (u16, &str),
        type_: u16,
        value: ([u8; 8], u32),
    ) -> u16 {
        self.align();
        let position = self.start(place, 4, flags, name);
        put(&mut self.bytes, type_);
        self.bytes.extend([0; 4]);
        self.put_value(value);
        position + 0x10
    }

    /// Adds a label. Its place in the code is set later.
    pub fn add_label(&mut self, procedure: usize, name: (u16, &str)) -> u16 {
        let position = self.start(Place::Labels(procedure), 0x0D, 8, name);
        for value in [0, 0, FILLER] {
            put(&mut self.bytes, value);
        }
        position
    }

    /// The place for the bounds of an array, behind its variable.
    pub fn add_array_place(&mut self) {
        put(&mut self.bytes, 0);
        put(&mut self.bytes, FILLER);
    }

    /// Adds the bounds of an array to a variable: the type and size of its
    /// elements, and the first index and the length of each dimension.
    pub fn add_array(&mut self, variable: u16, size: u16, bounds: &[(i16, u16)]) {
        let position = self.position();
        self.count = self.count.saturating_add(1);
        let start = usize::from(variable);
        let part = |offset| u16::from_le_bytes([self.bytes[offset], self.bytes[offset + 1]]);
        let (type_, class) = (part(start + 0x0A), part(start + 0x0E));
        let dimensions = bounds.len() as u16;
        for value in [ARRAY, 0, dimensions, size, type_, class, 0, 0] {
            put(&mut self.bytes, value);
        }
        for &(first, count) in bounds {
            put(&mut self.bytes, first as u16);
            put(&mut self.bytes, count);
        }
        if bounds.is_empty() {
            self.bytes.extend([0; 4]);
        }
        set(&mut self.bytes, start + 0x10, position);
    }

    /// Sets the class of a variable that is there already.
    pub fn set_class(&mut self, variable: u16, class: u16) {
        set(&mut self.bytes, usize::from(variable) + 0x0E, class);
    }

    /// Adds only the number of dimensions to an array of a library.
    pub fn add_imported_array(&mut self, variable: u16, dimensions: usize) {
        let position = self.position();
        put(&mut self.bytes, ARRAY);
        put(&mut self.bytes, 0);
        put(&mut self.bytes, dimensions as u16);
        let pairs = dimensions.max(1);
        self.bytes.resize(self.bytes.len() + 10 + 4 * pairs, 0);
        set(&mut self.bytes, usize::from(variable) + 0x10, position);
    }

    pub fn set_label(&mut self, label: u16, place: u16) {
        set(&mut self.bytes, usize::from(label) + 0x0C, place);
    }

    pub fn need_version(&mut self, version: (u8, u8)) {
        self.version = self.version.max(version);
    }

    /// Notes also counts the constants that are only needed to calculate others.
    pub fn count_value(&mut self) {
        self.count = self.count.saturating_add(1);
    }

    /// Adds a constant without a name, which must have been counted. Returns the
    /// position of its value.
    pub fn add_value(&mut self, value: ([u8; 8], u32)) -> u16 {
        self.align();
        let position = self.position();
        // Each refers to the one before.
        for value in [2, self.last_constant, 0, 0] {
            put(&mut self.bytes, value);
        }
        self.last_constant = position;
        self.put_value(value);
        position + 8
    }

    pub fn set_parameters(&mut self, procedure: usize, count: u16) {
        self.set_part(procedure, PARAMETERS, count);
    }

    pub fn set_locals_size(&mut self, procedure: usize, size: u16) {
        self.set_part(procedure, LOCALS_SIZE, size);
    }

    pub fn set_code(&mut self, procedure: usize, start: u16, stack: u16) {
        self.set_part(procedure, CODE_START, start);
        self.set_part(procedure, STACK, stack);
    }

    fn set_part(&mut self, procedure: usize, part: usize, value: u16) {
        let position = usize::from(self.procedures[procedure].0) + part;
        set(&mut self.bytes, position, value);
    }

    fn start(&mut self, place: Place, kind: u16, flags: u16, name: (u16, &str)) -> u16 {
        let position = self.position();
        let scope = match place {
            Place::Module => &mut self.module,
            Place::Locals(procedure) => &mut self.procedures[procedure].1,
            Place::Labels(procedure) => &mut self.procedures[procedure].2,
            Place::Classes => &mut self.class_scope,
            Place::Imports => &mut self.imports,
            Place::ImportedClasses => &mut self.imported_classes,
            Place::Members(class) => &mut self.classes[class].2,
            Place::Own(class) => &mut self.own_classes[class].members,
        };
        scope.symbols.push((position, hash(name.1)));
        self.start_hidden(kind, flags);
        put(&mut self.bytes, name.0);
        position
    }

    /// Adds a script library. The one that uses it is there if the script does
    /// not do so itself: its number, and the position of the library in it.
    pub fn add_use(&mut self, name: u16, number: u16, through: (u16, u16)) -> u16 {
        let position = self.position();
        self.count = self.count.saturating_add(1);
        for value in [0x18, 0, self.last_use, name, number, 0, through.0, 0] {
            put(&mut self.bytes, value);
        }
        put(&mut self.bytes, through.1);
        put(&mut self.bytes, 0);
        self.last_use = position;
        position
    }

    /// Adds a variable, a procedure or a property of a library: `from` has the
    /// positions of the library or class and of the declaration in it. Returns
    /// where the positions of classes are missing, too.
    pub fn add_import(
        &mut self,
        names: &mut Names,
        (place, flags): (Place, u16),
        from: (u16, u16),
        name: (u16, &str),
        export: &Export,
        dimensions: usize,
    ) -> (u16, Vec<(usize, Type)>) {
        let mut classes = Vec::new();
        let start = |this: &mut Self, header, kind, flags, type_: u16| {
            this.put_origin(header, from);
            let position = this.start(place, kind, flags, name);
            put(&mut this.bytes, type_);
            position
        };
        let position = match export {
            Export::Constant(value) => self.add_imported_constant(names, name, value),
            Export::Variable {
                type_,
                shape,
                is_dynamic,
                length,
                ..
            } => {
                let has_class = type_.has_class();
                let fixed = if *length > 0 { FIXED } else { 0 };
                let header = match shape {
                    Shape::Array(_) => 0x20,
                    _ if has_class || *length > 0 => 0x1D,
                    _ => 0x1C,
                };
                let flags = flags | if *is_dynamic { 8 } else { 0 };
                let position = start(self, header, 3, flags, shape.number(*type_) | fixed);
                if header != 0x1C {
                    put(&mut self.bytes, 0);
                    if has_class {
                        classes.push((self.bytes.len(), *type_));
                    }
                    put(&mut self.bytes, *length);
                }
                if header == 0x20 {
                    self.add_array_place();
                    set(&mut self.bytes, usize::from(position) + 0x12, 0);
                    self.add_imported_array(position, dimensions);
                }
                position
            }
            Export::Procedure {
                is_static,
                result,
                parameters,
                types,
            } => {
                let kind = if result.is_some() { 7 } else { 8 };
                let flags = flags | if *is_static { 0x20 } else { 0 };
                let type_ = result.unwrap_or(Type::Variant).number();
                let position = start(self, 0x21, kind, flags, type_);
                self.bytes.resize(usize::from(position) + PARAMETERS, 0);
                put(&mut self.bytes, parameters.len() as u16);
                self.put_types(types, FILLER, &mut classes);
                position
            }
            Export::External {
                types,
                alias,
                library,
                ..
            } => {
                let library = names.add(library);
                let alias = names.add(alias);
                self.external_library(library);
                let own: Vec<(u16, u16)> = types
                    .iter()
                    .map(|(number, class)| (*number, u16::from(class.is_some())))
                    .collect();
                // The type of the result is not by value there.
                let type_ = types.first().map_or(0, |(number, _)| number & !BY_VALUE);
                let position = self.add_external(0, name, (type_, alias, library), &own);
                self.finish_external(false);
                let mut place = usize::from(position) + 0x26;
                for (_, class) in types {
                    place += 2;
                    if let Some(class) = class {
                        classes.push((place, *class));
                        place += 2;
                    }
                }
                position
            }
            Export::Property {
                type_,
                parameters,
                types,
                flags: [own, _],
                ..
            } => {
                let type_ = type_.number() | BY_VALUE;
                let position = start(self, 0x23, PROPERTY, own & !0x10 | flags, type_);
                self.need_version((3, 1));
                self.put_property(place, 0, parameters.len());
                self.put_types(types, 0, &mut classes);
                position
            }
            Export::Other => 0,
        };
        (position, classes)
    }

    /// Adds the second part of an imported property and links it with the first
    /// one.
    pub fn add_imported_set(
        &mut self,
        (place, get): (Place, u16),
        from: (u16, u16),
        name: (u16, &str),
        export: &Export,
    ) -> Vec<(usize, Type)> {
        let mut classes = Vec::new();
        let Export::Property {
            type_,
            parameters,
            types,
            flags: [_, flags],
            ..
        } = export
        else {
            return classes;
        };
        self.put_origin(0x23, from);
        let position = self.start(place, PROPERTY, flags & !0x10 | 0x40, name);
        put(&mut self.bytes, type_.number() | BY_VALUE);
        self.put_property(place, get, parameters.len() + 1);
        self.put_types(types, 0, &mut classes);
        set(&mut self.bytes, usize::from(get) + 0x0E, position);
        classes
    }

    /// The class of a part of a property, the other part, and the number of
    /// parameters.
    fn put_property(&mut self, place: Place, other: u16, parameters: usize) {
        let class = match place {
            Place::Own(class) => self.own_classes[class].position,
            _ => 0,
        };
        for value in [class, other, parameters as u16] {
            put(&mut self.bytes, value);
        }
    }

    /// The types of all names of a procedure. The positions of the classes
    /// follow later.
    fn put_types(
        &mut self,
        types: &[(u16, Option<Type>)],
        filler: u16,
        classes: &mut Vec<(usize, Type)>,
    ) {
        let objects = types.iter().filter(|(_, class)| class.is_some());
        let count = types.len() + objects.count();
        put(&mut self.bytes, count as u16);
        for (type_, class) in types {
            put(&mut self.bytes, *type_);
            if let Some(class) = class {
                classes.push((self.bytes.len(), *class));
                put(&mut self.bytes, 0);
            }
        }
        if count % 2 != 0 {
            put(&mut self.bytes, filler);
        }
    }

    /// Constants of a library are copied. Returns the position of the value.
    /// Adds a constant of a library or of the classes of Notes.
    pub fn add_imported_constant(
        &mut self,
        names: &mut Names,
        name: (u16, &str),
        value: &Value,
    ) -> u16 {
        self.align();
        let type_ = value.type_().number();
        let value = stored(names, value);
        self.add_constant(Place::Module, 0, name, type_, value)
    }

    /// Adds the state of a loop, which is not in a scope.
    pub fn add_loop(&mut self, flags: u16, offset: u16) -> u16 {
        let position = self.position();
        self.start_hidden(6, flags);
        for value in [0, 0, offset, 0] {
            put(&mut self.bytes, value);
        }
        position
    }

    /// Adds an `Evaluate`, with its formula if that is constant.
    pub fn add_formula(&mut self, formula: &[u8]) -> u16 {
        let position = self.position();
        self.too_large |= self.formulas.len() + formula.len() > 0xFFF0;
        let start = match formula {
            [] => 0,
            _ => self.formulas.len() as u16,
        };
        self.formulas.extend(formula);
        self.formulas
            .resize(self.formulas.len().next_multiple_of(4), 0);
        self.count += 1;
        for value in [0x14, start, formula.len() as u16, 0x0A00] {
            put(&mut self.bytes, value);
        }
        position
    }

    /// The position of a class, which is added when it is used first.
    pub fn class(&mut self, names: &mut Names, index: u8) -> u16 {
        if let Some((_, position, _)) = self.classes.iter().find(|(known, ..)| *known == index) {
            return *position;
        }
        let class = classes::class(index);
        let name = names.add(class.name);
        let library = self.class_library(names, class.library);
        let control_name = class.control_name().map(|name| names.add(name));
        let position = self.start(Place::Classes, 0x10, class.flags(), (name, class.name));
        self.classes.push((index, position, Scope::default()));
        let start = usize::from(position);
        self.bytes.resize(start + CLASS_LEN, 0);
        for (offset, first) in [(0x4C, class.guid), (0x5C, class.base)] {
            if first != 0 {
                let guid = &mut self.bytes[start + offset..start + offset + 16];
                guid[0] = first;
                guid[1..].copy_from_slice(&class.library.guid());
            }
        }
        let new = if class.new.is_some() {
            start + CLASS_LEN
        } else {
            0
        };
        let numbers = match control_name {
            Some(name) => [0, 1, name, 0],
            None => [0x64, 2, class.number, 1],
        };
        for (offset, value) in [
            (0x6C, numbers[0]),
            (0x7C, numbers[1]),
            (CLASS_LIBRARY, library),
            (0x80, new as u16),
            (0x88, numbers[2]),
            (0x8A, numbers[3]),
            (0x8C, NO_NAME),
        ] {
            set(&mut self.bytes, start + offset, value);
        }
        if let Some((number, parameters)) = class.new {
            self.start_hidden(0x12, 0x14);
            put(&mut self.bytes, NO_NAME);
            let result = Slot {
                number: OBJECT,
                class: Some(index),
            };
            self.signature(names, index, number, result, parameters);
        }
        if let Some(element) = class.element() {
            let element = self.class(names, element);
            for (offset, value) in [(0x74, OBJECT), (0x76, element), (0x78, 1)] {
                set(&mut self.bytes, start + offset, value);
            }
        }
        set(&mut self.bytes, start + 0x84, self.last_class);
        self.last_class = position;
        position
    }

    /// The position of a library of Notes with classes. Each refers to the one
    /// before.
    fn class_library(&mut self, names: &mut Names, library: classes::Library) -> u16 {
        let known = self.libraries.iter().find(|(known, _)| *known == library);
        if let Some((_, position)) = known {
            return *position;
        }
        let name = names.add(library.name());
        let extension = match &self.java {
            Some(java) if library == classes::Library::Java => names.add(java),
            _ => NO_NAME,
        };
        let position = self.add_library(name, extension);
        self.libraries.push((library, position));
        position
    }

    /// Adds a library, which refers to the one before, and has the name of the
    /// extension behind `UseLSX`.
    fn add_library(&mut self, name: u16, extension: u16) -> u16 {
        let position = self.position();
        let last = std::mem::replace(&mut self.last_library, position);
        self.count = self.count.saturating_add(1);
        for value in [0x1A, last, name, extension, 0, 0] {
            put(&mut self.bytes, value);
        }
        position
    }

    /// The first declaration of a member of a class.
    pub fn find_member(&self, index: u8, member: usize) -> Option<u16> {
        let is_wanted = |(class, found, _): &&(u8, usize, u16)| (*class, *found) == (index, member);
        self.members
            .iter()
            .find(is_wanted)
            .map(|(.., position)| *position)
    }

    /// The same for the member of a class that others extend. Notes only finds
    /// it through classes that the script has declared, and declares the member
    /// again if one of them is missing.
    pub fn find_inherited(&self, index: u8, base: u8, member: usize) -> Option<u16> {
        let mut class = index;
        while class != base {
            class = classes::base(class)?;
            self.classes.iter().find(|(known, ..)| *known == class)?;
        }
        self.find_member(base, member)
    }

    /// Adds a property or a method of a class.
    pub fn add_member(&mut self, names: &mut Names, index: u8, number: usize) -> u16 {
        let class = self.class(names, index);
        let member = &classes::class(index).members[number];
        let name = (names.add(member.name), member.name);
        let place = self.classes.iter().position(|(known, ..)| *known == index);
        let place = Place::Members(place.unwrap_or_default());
        let mark = if member.is_marked { 0x8000 } else { 0 };
        let flags = match member.kind {
            Kind::Method => {
                let flags = 0x14 | mark;
                let position = self.start(place, 0x12, flags, name);
                self.members.push((index, number, position));
                self.signature(
                    names,
                    index,
                    member.number,
                    member.result,
                    member.parameters,
                );
                return position;
            }
            Kind::Read => 0x510,
            Kind::Property => 0x410,
        };
        let position = self.start(place, 0x11, flags | mark, name);
        self.members.push((index, number, position));
        debug_assert_ne!(class, 0);
        put(&mut self.bytes, member.result.number);
        put(&mut self.bytes, member.number);
        self.bytes.extend([0; 22]);
        if let Some(class) = member.result.class {
            let class = self.class(names, class);
            set(&mut self.bytes, usize::from(position) + 0x22, class);
        }
        position
    }

    /// The rest of the record of a method. Classes that it uses first follow it.
    fn signature(
        &mut self,
        names: &mut Names,
        class: u8,
        number: u16,
        result: Slot,
        parameters: &[Slot],
    ) {
        let own = Slot {
            number: OBJECT,
            class: Some(class),
        };
        let first = Slot {
            number: if result.class.is_some() {
                OBJECT
            } else {
                result.number
            },
            class: result.class,
        };
        let types: Vec<_> = [first, own].iter().chain(parameters).copied().collect();
        let count = types.len() + types.iter().filter(|slot| slot.class.is_some()).count();
        let library = self.class_library(names, classes::class(class).library);
        let class = self.class(names, class);
        for value in [
            result.number,
            0,
            0,
            number,
            0,
            0,
            class,
            library,
            NO_NAME,
            0,
            0,
            count as u16,
            parameters.len() as u16 + 1,
            0,
        ] {
            put(&mut self.bytes, value);
        }
        let mut positions = Vec::new();
        for slot in types {
            put(&mut self.bytes, slot.number);
            if let Some(class) = slot.class {
                positions.push((self.bytes.len(), class));
                put(&mut self.bytes, 0);
            }
        }
        if count % 2 == 0 {
            put(&mut self.bytes, FILLER);
        }
        for (position, class) in positions {
            let class = self.class(names, class);
            set(&mut self.bytes, position, class);
        }
    }

    /// Adds an event of a class. Each refers to the one before.
    pub fn add_event(&mut self, names: &mut Names, class: u8, number: usize) -> u16 {
        let event = classes::events::event(number);
        let from = usize::from(self.class(names, class)) + CLASS_EVENTS;
        let name = names.add(event.name);
        let last = u16::from_le_bytes([self.bytes[from], self.bytes[from + 1]]);
        let position = self.position();
        self.count = self.count.saturating_add(1);
        set(&mut self.bytes, from, position);
        let slots: Vec<Slot> = event.parameters.iter().map(|slot| slot.slot()).collect();
        let objects = slots.iter().filter(|slot| slot.class.is_some()).count();
        let count = slots.len() + objects;
        for value in [EVENT, last, name, 0, event.number, 0, slots.len() as u16, 0] {
            put(&mut self.bytes, value);
        }
        if count > 0 {
            for value in [count as u16, 0, 0] {
                put(&mut self.bytes, value);
            }
        }
        for slot in slots {
            put(&mut self.bytes, slot.number);
            if let Some(class) = slot.class {
                let class = self.class(names, class);
                put(&mut self.bytes, class);
            }
        }
        if count > 0 && count % 2 == 0 {
            put(&mut self.bytes, FILLER);
        }
        position
    }

    /// Adds the name of an item, which is used like a property. Those in the
    /// same bucket refer to each other, but there is no table of the buckets.
    pub fn add_item(&mut self, (id, name): (u16, &str), suffix: Option<Type>) -> u16 {
        let type_ = suffix.map_or(0, Type::number);
        let position = self.position();
        let bucket = usize::from(hash(name)) % SCOPE_BUCKETS;
        if let Some(last) = self.items[bucket].replace(position) {
            set(&mut self.bytes, usize::from(last) + 2, position);
        }
        self.count = self.count.saturating_add(1);
        for value in [0x16, 0, id, hash(name), type_, FILLER] {
            put(&mut self.bytes, value);
        }
        position
    }

    fn start_hidden(&mut self, kind: u16, flags: u16) {
        self.count = self.count.saturating_add(1);
        for value in [kind, flags, 0, 0] {
            put(&mut self.bytes, value);
        }
    }

    fn put_value(&mut self, (value, type_): ([u8; 8], u32)) {
        self.bytes.extend(value);
        self.bytes.extend(type_.to_le_bytes());
        self.bytes.extend([0; 4]);
    }

    /// Values begin at a multiple of 8.
    fn align(&mut self) {
        while self.bytes.len() % 8 != 0 {
            put(&mut self.bytes, FILLER);
        }
    }

    /// If the numbers become too large, they wrap around, so that they still
    /// are inside of the declarations. `write` then returns an error.
    fn position(&mut self) -> u16 {
        self.too_large |= self.bytes.len() > MAX_DECLARATIONS;
        self.bytes.len() as u16
    }
}

/// Puts the parts together. `sections` are the names and lines of the parts of
/// the source.
pub fn write(
    names: &Names,
    mut declarations: Declarations,
    code: &[u8],
    globals_size: u16,
    sections: &[(u16, u16)],
) -> Result<Vec<u8>, TooLarge> {
    if names.too_large || declarations.too_large || code.len() > 0xFFF0 {
        return Err(TooLarge);
    }
    for (position, locals, labels) in &declarations.procedures {
        for (scope, part) in [(locals, LOCALS), (labels, LABELS)] {
            let table = scope.finish(&mut declarations.bytes);
            let start = usize::from(*position) + part;
            declarations.bytes[start..start + SCOPE_LEN].copy_from_slice(&table);
        }
    }
    for (_, position, members) in &declarations.classes {
        let table = members.finish(&mut declarations.bytes);
        let start = usize::from(*position) + MEMBERS;
        declarations.bytes[start..start + SCOPE_LEN].copy_from_slice(&table);
    }
    for class in &declarations.own_classes {
        if class.position > 0 {
            let table = class.members.finish(&mut declarations.bytes);
            let start = usize::from(class.position) + MEMBERS;
            declarations.bytes[start..start + SCOPE_LEN].copy_from_slice(&table);
        }
    }
    if declarations.bytes.len() > MAX_DECLARATIONS {
        return Err(TooLarge);
    }
    if names.blocks.len() > 1 || code.len() > OLD_MAX_CODE {
        declarations.need_version((4, 0));
    }
    let blocks: Vec<u32> = names.blocks.iter().map(|b| b.len() as u32).collect();
    let name_bytes = names.blocks.concat();
    let count = u16::try_from(declarations.count).map_err(|_| TooLarge)?;
    let module = declarations.module.finish(&mut declarations.bytes);
    let classes = declarations.class_scope.finish(&mut declarations.bytes);
    let imports = declarations.imports.finish(&mut declarations.bytes);
    let imported = declarations
        .imported_classes
        .finish(&mut declarations.bytes);

    let mut out = vec![0; HEADER_LEN];
    out[..0x10].copy_from_slice(b"\x01\0\0\x02LSOB\x03\0\x14\x08en\0\0");
    (out[8], out[9]) = declarations.version;
    if code.len() > OLD_MAX_CODE {
        out[0x0B] |= 4;
    }
    let sizes = [
        code.len() as u16,
        declarations.bytes.len() as u16,
        // Notes only keeps the lower half here.
        name_bytes.len() as u16,
    ];
    for (offset, value) in [
        (0x10, 4),
        (0x12, count),
        (0x14, sizes[0]),
        (0x16, globals_size),
        (0x18, declarations.formulas.len() as u16),
        (0x1A, sizes[1]),
        (0x1C, sizes[2]),
        (0x1E, declarations.initialize),
        (0x20, declarations.terminate),
        (LAST_USE, declarations.last_use),
        (0x24, declarations.last_library),
        (0x26, declarations.last_class),
        (0x28, declarations.last_constant),
        (0x3C, declarations.comparison.into()),
    ] {
        set(&mut out, offset, value);
    }
    for (bucket, &first) in names.first.iter().enumerate() {
        set(&mut out, NAME_TABLE + 2 * bucket, first);
    }
    out[IMPORTED_CLASS_SCOPE..IMPORTED_CLASS_SCOPE + SCOPE_LEN].copy_from_slice(&imported);
    out[MODULE_SCOPE..MODULE_SCOPE + SCOPE_LEN].copy_from_slice(&module);
    out[CLASS_SCOPE..CLASS_SCOPE + SCOPE_LEN].copy_from_slice(&classes);
    out[IMPORT_SCOPE..IMPORT_SCOPE + SCOPE_LEN].copy_from_slice(&imports);

    set(&mut out, 0x130, 1);
    set(&mut out, 0x132, 5);
    out[0x134..0x141].copy_from_slice(b"Lotus Product");
    out[0x144..0x148].copy_from_slice(b"V0.0");
    for (offset, value) in [
        (0x158, globals_size),
        (0x15C, sizes[0]),
        (0x164, sizes[1]),
        (0x168, sizes[2]),
        (0x16A, (name_bytes.len() >> 16) as u16),
        (0x170, names.table.len() as u16),
        (0x174, names.blocks.len() as u16),
        (0x17C, u16::from(globals_size > 0)),
        (0x184, 1),
        (0x190, sections.len() as u16),
        (0x198, 0x0325),
    ] {
        set(&mut out, offset, value);
    }
    out[0x194..0x198].copy_from_slice(b"W32?");

    let check = [
        &out[4..CHECKED_END],
        &name_bytes,
        &declarations.bytes[4..],
        code,
        &declarations.formulas,
    ]
    .iter()
    .fold(0, |check, part| crc32(check, part));
    declarations.bytes[..4].copy_from_slice(&check.to_le_bytes());

    // Newer scripts have the sizes once more, with 32 bits.
    let numbers = |numbers: &[u32]| -> Vec<u8> {
        let bytes = numbers.iter().flat_map(|number| number.to_le_bytes());
        bytes.collect()
    };
    let size = |out: &mut Vec<u8>, kind, sizes: &[u32]| {
        if declarations.version.0 > OLDEST.0 {
            part(out, kind, &numbers(sizes));
        }
    };
    size(&mut out, NAMES_SIZE, &blocks);
    part(&mut out, NAMES_TABLE, &numbers(&names.table));
    for (index, block) in names.blocks.iter().enumerate() {
        block_part(&mut out, NAMES, index << 16, block);
    }
    size(&mut out, DECLARATIONS_SIZE, &[sizes[1].into()]);
    part(&mut out, DECLARATIONS, &declarations.bytes);
    part(&mut out, CODE, code);
    part(&mut out, FORMULAS, &declarations.formulas);
    if globals_size > 0 {
        size(&mut out, GLOBALS_SIZE, &[globals_size.into()]);
    }
    put(&mut out, CODE_END);
    put(&mut out, 0);
    let mut lines = Vec::new();
    for &(name, line) in sections {
        put(&mut lines, name);
        put(&mut lines, line);
    }
    part(&mut out, SECTIONS, &lines);
    put(&mut out, END);
    put(&mut out, 0);
    Ok(out)
}

/// Larger contents are divided. Each piece has its length and its offset.
fn part(out: &mut Vec<u8>, kind: u16, contents: &[u8]) {
    block_part(out, kind, 0, contents);
}

fn block_part(out: &mut Vec<u8>, kind: u16, start: usize, contents: &[u8]) {
    for (index, piece) in contents.chunks(PART_LEN).enumerate() {
        put(out, kind);
        put(out, piece.len() as u16 + 4);
        out.extend(((start + index * PART_LEN) as u32).to_le_bytes());
        out.extend(piece);
    }
}

/// CRC-32 with the usual polynomial, but it begins with 0 and is not inverted.
fn crc32(start: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(start, |mut crc, &byte| {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
        crc
    })
}

pub fn put(out: &mut Vec<u8>, value: u16) {
    out.extend(value.to_le_bytes());
}

pub fn set(out: &mut [u8], position: usize, value: u16) {
    out[position..position + 2].copy_from_slice(&value.to_le_bytes());
}

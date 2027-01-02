//! Reads what a compiled script library offers to other scripts, and finds the
//! libraries behind `Use`.

use std::collections::{HashMap, HashSet};

use super::classes;
use super::constants::upper_text as upper;
use super::object::{
    Declarations, Names, Place, CLASS_LIBRARY, CLASS_SCOPE, DECLARATIONS, DECLARATIONS_SIZE,
    DECLARATIONS_TABLE, HEADER_LEN, IMPORTED_CLASS_SCOPE, LOCALS, MEMBERS, MODULE_SCOPE, NAMES,
    NAMES_SIZE, NAMES_TABLE, PARAMETERS, PROCEDURE_LEN, PROPERTY,
};
use super::parser::external::{ANY, LMBCS, NO_RESULT, UNICODE};
use super::syntax::{Parameter, Shape};
use super::types::{Type, Value, COMPARED, NULL};

const USE: u16 = 0x18;
/// The instructions for `Use` and `UseLSX`.
pub const LOAD: u8 = 0xD2;
pub const LOAD_EXTENSION: u8 = 0xD3;
const RECORD: u16 = 0x0A;
const CLASS: u16 = 0x0B;
/// What comes from another library.
const IMPORTED: u16 = 0x40;
/// It is a member of a class.
const MEMBER: u16 = 3;
/// A part of a property that is there.
pub const DEFINED: u16 = 8;
const PUBLIC: u16 = 0x10;
/// All variables of the procedure keep their values.
const STATIC: u16 = 0x20;
/// A string with a fixed length, in the number of its type.
pub const FIXED: u16 = 0x1000;
const BY_VALUE: u16 = 0x0800;
/// An array without bounds.
const DYNAMIC: u16 = 8;
/// Libraries can use each other; Notes has a similar limit.
const MAX_LIBRARIES: usize = 500;

/// Finds the compiled form of a library by its name, if it is there.
pub type Find<'a> = dyn Fn(&str) -> Option<Vec<u8>> + 'a;

/// A public declaration of a library.
#[derive(Debug, Clone, PartialEq)]
pub enum Export {
    Variable {
        type_: Type,
        shape: Shape,
        /// Those of an array, or nothing if they are not known yet.
        dimensions: usize,
        is_dynamic: bool,
        /// That of strings with a fixed length, or 0.
        length: u16,
    },
    Constant(Value),
    Procedure {
        is_static: bool,
        result: Option<Type>,
        parameters: Vec<Parameter>,
        /// The types of its result, parameters and other names, with the class
        /// of an object. Notes copies all of them.
        types: Vec<(u16, Option<Type>)>,
    },
    /// A function of a library that is not one of Notes. Notes copies it.
    External {
        result: Option<Type>,
        parameters: Vec<Parameter>,
        /// The types of the result and of the parameters.
        types: Vec<(u16, Option<Type>)>,
        /// Its name there, and that of the library.
        alias: String,
        library: String,
    },
    /// Both parts of a property of a class.
    Property {
        type_: Type,
        parameters: Vec<Parameter>,
        types: Vec<(u16, Option<Type>)>,
        /// The flags of both, and the position of `Property Set`.
        flags: [u16; 2],
        set: u16,
    },
    /// Others that this compiler does not know.
    Other,
}

impl Export {
    /// The types with classes that it refers to.
    pub fn types(&self) -> Vec<Type> {
        match self {
            Export::Variable { type_, .. } => vec![*type_],
            Export::Procedure { types, .. }
            | Export::External { types, .. }
            | Export::Property { types, .. } => {
                types.iter().filter_map(|(_, type_)| *type_).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// A class or a `Type` of a library. In the types of a library, the number of
/// a class is its position there.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryClass {
    Own {
        name: String,
        is_record: bool,
        flags: u16,
        base: Option<u16>,
        /// Its size, and how a `Type` is aligned.
        size: u16,
        alignment: u16,
        members: Vec<LibraryMember>,
    },
    /// The name of another library with the position of its `Use`, and the
    /// position there.
    Imported((String, u16), u16),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LibraryMember {
    pub name: String,
    pub is_public: bool,
    position: u16,
    pub export: Export,
}

/// What a library loads, in this order.
#[derive(Debug, Clone, PartialEq)]
enum Load {
    /// A library with LotusScript, by its name in upper case.
    Script(String),
    /// One with Java code.
    Java,
    Extension(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Library {
    /// The names of the libraries that it uses, with their positions.
    pub uses: Vec<(String, u16)>,
    /// The names of those that are extensions, as they are written behind
    /// `UseLSX`.
    loads: Vec<Load>,
    /// The name of an extension. Notes treats it like a library without public
    /// names.
    extension: Option<String>,
    /// The public declarations with their positions.
    pub exports: HashMap<String, (u16, Export)>,
    /// The names of its public classes and types with their positions.
    class_names: HashMap<String, u16>,
    classes: HashMap<u16, LibraryClass>,
}

/// The parameters of a procedure behind its result, and the types of all names.
type Signature = (Vec<Parameter>, Vec<(u16, Option<Type>)>);

/// The parts of a compiled script, all of which can be damaged.
struct Object<'a> {
    header: &'a [u8],
    names: Blocks,
    declarations: Blocks,
    code: Vec<u8>,
}

/// The contents of a part, which can be larger than the numbers in it allow.
#[derive(Default)]
struct Blocks {
    bytes: Vec<u8>,
    /// The size of each block.
    sizes: Vec<u8>,
    /// The block and the position for each of the first numbers.
    table: Vec<u8>,
}

impl Blocks {
    /// The place in the bytes that a number means.
    fn place(&self, number: u16) -> Option<usize> {
        let Some(position) = read_u32(&self.table, usize::from(number)) else {
            return Some(number.into());
        };
        let mut start = position & 0xFFFF;
        for block in 0..position >> 16 {
            start += read_u32(&self.sizes, block)?;
        }
        Some(start)
    }
}

fn read_u32(numbers: &[u8], index: usize) -> Option<usize> {
    let bytes = numbers.get(4 * index..4 * index + 4)?;
    usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

fn read_u16(bytes: &[u8], position: usize) -> Option<u16> {
    let bytes = bytes.get(position..position + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

impl<'a> Object<'a> {
    fn read(object: &'a [u8]) -> Option<Self> {
        let header = object.get(..HEADER_LEN)?;
        if &header[4..8] != b"LSOB" {
            return None;
        }
        let (mut names, mut declarations) = (Blocks::default(), Blocks::default());
        let mut code = Vec::new();
        let mut position = HEADER_LEN;
        while let (Some(kind), Some(len)) =
            (read_u16(object, position), read_u16(object, position + 2))
        {
            let into = match kind {
                NAMES => Some(&mut names.bytes),
                NAMES_SIZE => Some(&mut names.sizes),
                NAMES_TABLE => Some(&mut names.table),
                DECLARATIONS => Some(&mut declarations.bytes),
                DECLARATIONS_SIZE => Some(&mut declarations.sizes),
                DECLARATIONS_TABLE => Some(&mut declarations.table),
                super::object::CODE => Some(&mut code),
                super::object::CODE_END => break,
                _ => None,
            };
            let end = position + 4 + usize::from(len);
            let contents = object.get(position + 8..end)?;
            if let Some(into) = into {
                into.extend(contents);
            }
            position = end;
        }
        Some(Self {
            header,
            names,
            declarations,
            code,
        })
    }

    /// Whether the script loads this library itself: `1A`, the line, the
    /// instruction and the name as it is written there.
    fn loads(&self, library: &str) -> bool {
        self.code.windows(6).any(|code| {
            code[0] == 0x1A
                && matches!(code[3], LOAD | LOAD_EXTENSION)
                && self
                    .name(u16::from_le_bytes([code[4], code[5]]))
                    .is_some_and(|name| upper(&name) == library)
        })
    }

    /// The instructions and names at the beginning of the code, which load
    /// libraries.
    fn all_loads(&self) -> Vec<(u8, String)> {
        let mut out = Vec::new();
        let mut code = &self.code[..];
        loop {
            code = code.strip_prefix(&[0x3A, 0, 0]).unwrap_or(code);
            let [0x1A, _, _, instruction @ (LOAD | LOAD_EXTENSION), low, high, rest @ ..] = code
            else {
                return out;
            };
            let Some(name) = self.name(u16::from_le_bytes([*low, *high])) else {
                return out;
            };
            out.push((*instruction, name));
            code = rest;
        }
    }

    fn u16(&self, position: usize) -> Option<u16> {
        read_u16(&self.declarations.bytes, position)
    }

    fn name(&self, id: u16) -> Option<String> {
        let start = self.names.place(id)?;
        let len = usize::from(read_u16(&self.names.bytes, start.checked_sub(2)?)?);
        let units: Vec<u16> = self
            .names
            .bytes
            .get(start..start + 2 * len)?
            .chunks_exact(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect();
        String::from_utf16(&units).ok()
    }

    /// The names of a scope with their positions, and whether they are public.
    fn names(&self, first: u16) -> Option<Vec<(String, u16, bool)>> {
        let mut names = Vec::new();
        let mut position = first;
        let mut count = self.declarations.bytes.len() / 12;
        while position != 0 {
            let start = self.declarations.place(position)?;
            count = count.checked_sub(1)?;
            let is_public = self.u16(start + 2)? & PUBLIC != 0;
            names.push((self.name(self.u16(start + 8)?)?, position, is_public));
            position = self.u16(start + 4)?;
        }
        Some(names)
    }

    /// The type of a variable, and whether it is a parameter by value.
    fn variable(&self, position: usize) -> Option<Parameter> {
        let number = self.u16(position + 10)?;
        let shape = match number & 0x6000 {
            0 => Shape::Single,
            0x2000 => Shape::Array(0),
            0x4000 => Shape::List,
            _ => return None,
        };
        let mut number = number & !0x6000;
        if self.length(position)? > 0 {
            number &= !FIXED;
        }
        let type_ = match number & !0x0800 {
            plain if plain & 0xFF == classes::OBJECT & 0xFF => self.class_of(position)?,
            plain => Type::from_number(plain)?,
        };
        Some(Parameter {
            type_,
            shape,
            by_value: number & 0x0800 != 0,
        })
    }

    /// The length of the strings in a variable, or 0 if it is not fixed.
    fn length(&self, position: usize) -> Option<u16> {
        let number = self.u16(position + 10)? & !0x6000;
        match number == Type::String.number() | FIXED {
            true => self.u16(position + 14),
            false => Some(0),
        }
    }

    /// The class of an object, or of those in an array or list.
    fn class_of(&self, position: usize) -> Option<Type> {
        self.class_at(position + 14)
    }

    fn class_at(&self, place: usize) -> Option<Type> {
        let number = self.u16(place)?;
        let class = self.declarations.place(number)?;
        Some(match self.u16(class)? {
            RECORD => Type::Record(number),
            CLASS => Type::Own(number),
            0x10 if self.u16(class + CLASS_LIBRARY)? != 0 => {
                Type::Object(classes::find(&self.name(self.u16(class + 8)?)?)?)
            }
            _ => return None,
        })
    }

    /// The types of all names of a procedure, and the first ones with a number
    /// of parameters and the result.
    fn signature(&self, position: usize, count: usize) -> Option<Signature> {
        let mut parameters = Vec::new();
        let first = self.u16(position + LOCALS + 4)?;
        let mut next = first;
        while parameters.len() < count {
            let position = self.declarations.place(next)?;
            if next == 0 || self.u16(position)? != 3 {
                return None;
            }
            parameters.push(self.variable(position)?);
            next = self.u16(position + 4)?;
        }
        let mut types = Vec::new();
        next = first;
        while next != 0 {
            if types.len() > self.declarations.bytes.len() / 12 {
                return None;
            }
            types.push(self.local(self.declarations.place(next)?)?);
            next = self.u16(self.declarations.place(next)? + 4)?;
        }
        Some((parameters, types))
    }

    /// Both parts of a property. If both are there, the types are those of
    /// `Property Get`.
    fn property(&self, position: usize, number: u16) -> Option<Export> {
        let set = number.checked_add(PROCEDURE_LEN as u16)?;
        let other = self.declarations.place(set)?;
        if self.u16(other)? != PROPERTY {
            return None;
        }
        let flags = [self.u16(position + 2)?, self.u16(other + 2)?];
        let from = if flags[0] & DEFINED != 0 {
            position
        } else {
            other
        };
        let count = usize::from(self.u16(position + PARAMETERS)?);
        let (mut parameters, types) = self.signature(from, count + 1)?;
        Some(Export::Property {
            type_: parameters.remove(0).type_,
            parameters,
            types,
            flags,
            set,
        })
    }

    fn class(&self, number: u16) -> Option<LibraryClass> {
        let position = self.declarations.place(number)?;
        let flags = self.u16(position + 2)?;
        let is_record = match self.u16(position)? {
            RECORD => true,
            CLASS => false,
            _ => return None,
        };
        if flags & IMPORTED != 0 {
            let use_ = self.u16(position.checked_sub(6)?)?;
            let library = self.declarations.place(use_)?;
            let name = self.name(self.u16(library + 6)?)?;
            let position = self.u16(position - 4)?;
            return Some(LibraryClass::Imported((name, use_), position));
        }
        let members = self.names(self.u16(position + MEMBERS + 4)?)?;
        let members = members.into_iter().map(|(name, number, is_public)| {
            let export = self.declarations.place(number).and_then(|position| {
                let flags = self.u16(position + 2)?;
                match self.u16(position)? {
                    PROPERTY => self.property(position, number),
                    _ => self.export_with(position, flags & !MEMBER),
                }
            });
            LibraryMember {
                name,
                is_public,
                position: number,
                export: export.unwrap_or(Export::Other),
            }
        });
        let base = match is_record {
            true => 0,
            false => self.u16(position + 0x52)?,
        };
        Some(LibraryClass::Own {
            name: self.name(self.u16(position + 8)?)?,
            is_record,
            flags,
            base: Some(base).filter(|base| *base != 0),
            size: self.u16(position + 0x4C)?,
            alignment: self.u16(position + 0x4E)?,
            members: members.collect(),
        })
    }

    /// The type of a name of a procedure, which can be of any kind.
    fn local(&self, position: usize) -> Option<(u16, Option<Type>)> {
        let type_ = self.u16(position + 10)?;
        match self.u16(position)? {
            // Variables; types with members have a number of this kind.
            3 | 5 if type_ & 0xFF == classes::OBJECT & 0xFF => {
                Some((type_, Some(self.class_of(position)?)))
            }
            // Constants, and the names of `ForAll`.
            3..=5 => Some((type_, None)),
            _ => None,
        }
    }

    fn external(&self, position: usize) -> Option<Export> {
        let count = usize::from(self.u16(position + 0x22)?);
        let mut types = Vec::new();
        let mut parameters = Vec::new();
        let mut next = position + 0x26;
        while types.len() <= count {
            let number = self.u16(next)?;
            next += 2;
            let plain = number & !(0x6000 | BY_VALUE);
            let has_class = plain & 0xFF == classes::OBJECT & 0xFF;
            let class = match has_class {
                true => {
                    next += 2;
                    // The class stands behind the type here.
                    Some(self.class_at(next - 2)?)
                }
                false => None,
            };
            types.push((number, class));
            let type_ = match (class, plain) {
                (Some(class), _) => class,
                (None, NO_RESULT) if parameters.is_empty() => continue,
                (None, ANY) => Type::Variant,
                (None, LMBCS | UNICODE) => Type::String,
                (None, plain) => Type::from_number(plain)?,
            };
            let shape = match number & 0x6000 {
                0 => Shape::Single,
                0x2000 => Shape::Array(0),
                _ => return None,
            };
            parameters.push(Parameter {
                type_,
                shape,
                by_value: number & BY_VALUE != 0,
            });
        }
        let result = match parameters.len() > count {
            true => Some(parameters.remove(0).type_),
            false => None,
        };
        let library = self.declarations.place(self.u16(position + 0x18)?)?;
        Some(Export::External {
            result,
            parameters,
            types,
            alias: self.name(self.u16(position + 0x14)?)?,
            library: self.name(self.u16(library + 4)?)?,
        })
    }

    fn export(&self, position: usize, number: u16) -> Option<Export> {
        match self.u16(position)? {
            PROPERTY => self.property(position, number),
            _ => self.export_with(position, self.u16(position + 2)?),
        }
    }

    fn export_with(&self, position: usize, flags: u16) -> Option<Export> {
        if flags & !(PUBLIC | STATIC | DYNAMIC) != 0 {
            return None;
        }
        Some(match self.u16(position)? {
            3 => {
                let Parameter { type_, shape, .. } = self.variable(position)?;
                let dimensions = match shape {
                    Shape::Array(_) => {
                        let array = self.declarations.place(self.u16(position + 16)?)?;
                        usize::from(self.u16(array + 4)?)
                    }
                    _ => 0,
                };
                Export::Variable {
                    type_,
                    shape,
                    dimensions,
                    is_dynamic: flags & DYNAMIC != 0,
                    length: self.length(position)?,
                }
            }
            0x0F => self.external(position)?,
            4 => {
                let value = self
                    .declarations
                    .bytes
                    .get(position + 0x10..position + 0x18)?;
                let value = value.try_into().ok()?;
                let stored = u32::from(self.u16(position + 0x18)?);
                Export::Constant(match Type::from_number(self.u16(position + 10)?)? {
                    Type::String => Value::String(self.name(self.u16(position + 0x10)?)?),
                    Type::Boolean if stored == COMPARED => Value::Compared(value != [0; 8]),
                    Type::Variant if stored == NULL => Value::Null,
                    type_ => Value::from_bytes(type_, value)?,
                })
            }
            kind @ (7 | 8) => {
                let count = usize::from(self.u16(position + PARAMETERS)?);
                // The result of a function is in front of its parameters.
                let count = count + usize::from(kind == 7);
                let (mut parameters, types) = self.signature(position, count)?;
                let result = (kind == 7).then(|| parameters.remove(0).type_);
                Export::Procedure {
                    is_static: flags & STATIC != 0,
                    result,
                    parameters,
                    types,
                }
            }
            _ => return None,
        })
    }
}

impl Library {
    fn new(extension: Option<String>) -> Self {
        Self {
            uses: Vec::new(),
            loads: Vec::new(),
            extension,
            exports: HashMap::new(),
            class_names: HashMap::new(),
            classes: HashMap::new(),
        }
    }

    /// Reads a compiled library. There is none if it is damaged.
    pub fn read(object: &[u8]) -> Option<Self> {
        let object = Object::read(object)?;
        let mut library = Self::new(None);
        let mut position = read_u16(object.header, super::object::LAST_USE)?;
        while position != 0 {
            let start = object.declarations.place(position)?;
            let name = object.name(object.u16(start + 6)?)?;
            if object.u16(start)? != USE || library.uses.len() > MAX_LIBRARIES {
                return None;
            }
            // Others are only there because of the names that come from them.
            if object.u16(start + 12)? == 0 || object.loads(&name) {
                library.uses.push((name, position));
            }
            position = object.u16(start + 4)?;
        }
        library.uses.reverse();
        for (instruction, name) in object.all_loads() {
            let upper = upper(&name);
            // Nothing is declared for libraries with Java code.
            let is_script = library.uses.iter().any(|(used, _)| *used == upper);
            library.loads.push(match instruction {
                LOAD_EXTENSION => Load::Extension(name),
                _ if is_script => Load::Script(upper),
                _ => Load::Java,
            });
        }

        for (name, position, is_public) in
            object.names(read_u16(object.header, MODULE_SCOPE + 4)?)?
        {
            if !is_public {
                continue;
            }
            let export = object
                .declarations
                .place(position)
                .and_then(|place| object.export(place, position))
                .unwrap_or(Export::Other);
            library.exports.insert(name, (position, export));
        }
        let mut names = object.names(read_u16(object.header, CLASS_SCOPE + 4)?)?;
        // Those of other libraries.
        let imported = read_u16(object.header, IMPORTED_CLASS_SCOPE + 4)?;
        names.extend(object.names(imported)?);
        for (name, number, is_public) in names {
            if let Some(class) = object.class(number) {
                library.classes.insert(number, class);
            }
            if is_public {
                library.class_names.insert(name, number);
            }
        }
        Some(library)
    }
}

/// A library that the script uses, or one of those that these use.
pub struct Linked {
    pub name: String,
    library: Library,
    /// Notes counts the libraries in the order in which it links them.
    pub number: u16,
    /// The number of the library that uses this one, and the position of this
    /// there.
    pub through: Option<(u16, u16)>,
    /// The position in the script, as soon as it has one.
    pub position: Option<u16>,
    /// Whether the `Use` of another library was read after that of the script.
    is_used_later: bool,
    /// Whether the `Use` was read. Its classes are known before that.
    is_used: bool,
    /// Whether a script before this one has loaded it.
    is_loaded: bool,
}

/// All libraries behind the `Use` of a script.
#[derive(Default)]
pub struct Libraries {
    pub linked: Vec<Linked>,
    /// The numbers of their classes in the script. Each has its library, and
    /// the position there.
    numbers_of: HashMap<(usize, u16), u16>,
    classes: HashMap<u16, (usize, u16)>,
    numbers: u16,
    /// Whether the script itself has a number, as the first one gets it.
    has_number: bool,
    /// The number of the script itself, if it has one.
    number: u16,
    /// Whether anything in the script loads the classes for Java, also if that
    /// comes later.
    pub has_java: bool,
    /// Whether they were loaded already, and by which name.
    java_name: Option<Option<String>>,
    /// The same for the scripts before this one.
    loaded_java: Option<Option<String>>,
    /// The libraries that were followed for that.
    followed: HashSet<usize>,
    /// What the scripts before this one have loaded.
    loaded: Vec<LoadedLibrary>,
}

/// What stays loaded between the scripts of a design element.
#[derive(Debug, Clone, Default)]
pub struct Loaded {
    numbers: u16,
    /// The name by which the classes for Java were loaded.
    java_name: Option<Option<String>>,
    libraries: Vec<LoadedLibrary>,
}

#[derive(Debug, Clone)]
struct LoadedLibrary {
    name: String,
    number: u16,
    through: Option<(u16, u16)>,
    /// The globals have a number before a script uses them.
    is_loaded: bool,
}

impl Loaded {
    /// After the globals, which can have a number of their own.
    pub fn keep_script(&mut self, module: &str, libraries: &Libraries) {
        self.keep_all(libraries);
        for library in &mut self.libraries {
            library.through = None;
            library.is_loaded = false;
        }
        if libraries.has_number {
            self.libraries.push(LoadedLibrary {
                name: module.to_string(),
                number: libraries.number,
                through: None,
                is_loaded: false,
            });
        }
    }

    /// After a script that stays loaded itself, so that the libraries belong to
    /// it.
    pub fn keep_all(&mut self, libraries: &Libraries) {
        self.numbers = libraries.numbers;
        self.keep_java(libraries);
        let used = libraries.linked.iter().filter(|linked| linked.is_used);
        self.libraries = used
            .map(|linked| LoadedLibrary {
                name: linked.name.clone(),
                number: linked.number,
                // The last one that has used it counts.
                through: match linked.position {
                    Some(position) if !linked.is_used_later => Some((libraries.number, position)),
                    _ => linked.through,
                },
                is_loaded: true,
            })
            .collect();
    }

    fn keep_java(&mut self, libraries: &Libraries) {
        if self.java_name.is_none() {
            self.java_name.clone_from(&libraries.java_name);
        }
    }

    /// After another script. Only the libraries that use others stay loaded,
    /// and those that they use.
    pub fn keep_some(&mut self, libraries: &Libraries) {
        self.numbers = libraries.numbers;
        self.keep_java(libraries);
        let users = libraries.linked.iter();
        let users = users.filter(|linked| linked.is_used && !linked.library.uses.is_empty());
        let mut kept: Vec<String> = Vec::new();
        for user in users {
            let uses = user.library.uses.iter();
            kept.extend(uses.map(|(name, _)| upper(name)));
            kept.push(user.name.clone());
        }
        for linked in libraries.linked.iter().filter(|linked| linked.is_used) {
            let mut known = self.libraries.iter_mut();
            if let Some(known) = known.find(|known| known.name == linked.name) {
                known.through = linked.through;
                known.is_loaded = true;
            } else if kept.contains(&linked.name) {
                self.libraries.push(LoadedLibrary {
                    name: linked.name.clone(),
                    number: linked.number,
                    through: linked.through,
                    is_loaded: true,
                });
            }
        }
    }
}

impl Libraries {
    pub fn new(loaded: &Loaded) -> Self {
        Self {
            numbers: loaded.numbers,
            loaded_java: loaded.java_name.clone(),
            loaded: loaded.libraries.clone(),
            ..Self::default()
        }
    }

    fn next_number(&mut self) -> u16 {
        self.numbers += 1;
        self.numbers
    }

    /// Adds a library that the script uses. Returns its place.
    pub fn add(&mut self, find: &Find<'_>, name: &str) -> Result<usize, String> {
        let index = self.load(find, name, 0)?;
        self.use_loaded(index)
    }

    /// Adds an extension behind `UseLSX`. Returns its place.
    pub fn add_extension(&mut self, name: &str) -> Result<usize, String> {
        let index = self.load_extension(name)?;
        self.use_loaded(index)
    }

    fn use_loaded(&mut self, index: usize) -> Result<usize, String> {
        self.follow(index);
        self.count_uses(index);
        if !self.has_number {
            self.has_number = true;
            self.number = self.next_number();
        }
        self.count(index);
        Ok(index)
    }

    fn count(&mut self, index: usize) {
        if self.linked[index].number == 0 {
            self.linked[index].number = self.next_number();
        }
    }

    /// Whether the classes for Java were loaded already.
    pub fn uses_java(&self) -> bool {
        self.java_name.is_some()
    }

    /// Follows the script when it loads a library with Java code, which also
    /// loads the classes.
    pub fn load_java(&mut self) {
        self.load_java_classes(None);
    }

    fn load_java_classes(&mut self, name: Option<String>) {
        if self.java_name.is_none() {
            self.java_name = Some(self.loaded_java.clone().unwrap_or(name));
        }
    }

    /// Follows the script when it loads a library or an extension with all that
    /// these load.
    fn follow(&mut self, index: usize) {
        if !self.followed.insert(index) {
            return;
        }
        let library = &self.linked[index].library;
        let loads = library.loads.clone();
        if let Some(name) = library.extension.clone() {
            self.load_java_classes(Some(name));
        }
        for load in loads {
            let name = match load {
                Load::Java => {
                    self.load_java();
                    continue;
                }
                Load::Script(name) => name,
                Load::Extension(name) => {
                    self.load_java_classes(Some(name));
                    continue;
                }
            };
            if let Some(index) = self.linked.iter().position(|known| known.name == name) {
                self.follow(index);
            }
        }
    }

    /// The name of the extension with the classes for Java as it is written
    /// where it is loaded first. There is none if a library with Java code did
    /// that.
    pub fn java_name(&self) -> Option<&str> {
        self.java_name.as_ref()?.as_deref()
    }

    fn load_extension(&mut self, name: &str) -> Result<usize, String> {
        let upper = upper(name);
        if upper != classes::JAVA {
            return Err(format!("the extension \"{name}\" cannot be compiled yet"));
        }
        let is_known = |linked: &Linked| linked.name == upper;
        if let Some(index) = self.linked.iter().position(is_known) {
            return Ok(index);
        }
        Ok(self.link(upper, Library::new(Some(name.to_string()))))
    }

    fn load(&mut self, find: &Find<'_>, name: &str, depth: usize) -> Result<usize, String> {
        let upper = upper(name);
        if let Some(index) = self.linked.iter().position(|known| known.name == upper) {
            return Ok(index);
        }
        if depth > 50 || self.linked.len() > MAX_LIBRARIES {
            return Err("too many libraries use each other".into());
        }
        let object = find(name).ok_or_else(|| format!("there is no library \"{name}\""))?;
        let library = Library::read(&object)
            .ok_or_else(|| format!("the compiled form of the library \"{name}\" cannot be read"))?;
        self.check_names(&upper, &library)?;
        let uses = library.uses.clone();
        let loads = library.loads.clone();
        let index = self.link(upper, library);
        for (used, _) in uses {
            let extension = loads.iter().find_map(|load| match load {
                Load::Extension(name) if self::upper(name) == used => Some(name),
                _ => None,
            });
            match extension {
                Some(name) => self.load_extension(name)?,
                None => self.load(find, &used, depth + 1)?,
            };
        }
        Ok(index)
    }

    /// Adds a library that is not there yet. Returns its place.
    fn link(&mut self, upper: String, library: Library) -> usize {
        let index = self.linked.len();
        let is_java = |load: &Load| !matches!(load, Load::Script(_));
        self.has_java |= library.extension.is_some() || library.loads.iter().any(is_java);
        let loaded = self.loaded.iter().find(|known| known.name == upper);
        self.linked.push(Linked {
            library,
            number: loaded.map_or(0, |known| known.number),
            through: loaded.and_then(|known| known.through),
            position: None,
            is_used_later: false,
            is_used: false,
            is_loaded: loaded.is_some_and(|known| known.is_loaded),
            name: upper,
        });
        index
    }

    /// Counts what a library uses, in the same order in which it was loaded.
    fn count_uses(&mut self, index: usize) {
        if std::mem::replace(&mut self.linked[index].is_used, true) {
            return;
        }
        for (name, position) in self.linked[index].library.uses.clone() {
            let upper = upper(&name);
            let Some(used) = self.linked.iter().position(|known| known.name == upper) else {
                continue;
            };
            self.count_uses(used);
            self.count(index);
            self.count(used);
            if !self.linked[index].is_loaded {
                let through = (self.linked[index].number, position);
                let used = &mut self.linked[used];
                used.through = Some(through);
                used.is_used_later = used.position.is_some();
            }
        }
    }

    /// Reads a library before its `Use`, as its classes are needed.
    pub fn prepare(&mut self, find: &Find<'_>, name: &str) -> Result<(), String> {
        self.load(find, name, 0).map(|_| ())
    }

    /// The same for an extension.
    pub fn prepare_extension(&mut self, name: &str) -> Result<(), String> {
        self.load_extension(name).map(|_| ())
    }

    /// Notes refuses two public declarations with the same name. Classes and
    /// types can be called like a declaration of another kind.
    fn check_names(&self, name: &str, library: &Library) -> Result<(), String> {
        for other in &self.linked {
            let names = library.exports.keys();
            let same = names.filter(|n| other.library.exports.contains_key(*n));
            let classes = library.class_names.keys();
            let same_classes = classes.filter(|n| other.library.class_names.contains_key(*n));
            if let Some(twice) = same.chain(same_classes).min() {
                let library = &other.name;
                return Err(format!(
                    "{twice} is public in the libraries {library} and {name}"
                ));
            }
        }
        Ok(())
    }

    fn find(&self, name: &str) -> Option<(usize, u16, &Export)> {
        let mut linked = self.linked.iter().enumerate();
        linked.find_map(|(index, linked)| {
            if !linked.is_used {
                return None;
            }
            let (position, export) = linked.library.exports.get(name)?;
            Some((index, *position, export))
        })
    }

    /// What a public name of the libraries is.
    pub fn export(&self, name: &str) -> Option<&Export> {
        self.find(name).map(|(_, _, export)| export)
    }

    /// The library of a public name.
    pub fn origin(&self, name: &str) -> Option<usize> {
        self.find(name).map(|(index, ..)| index)
    }

    /// The library of a public class or `Type`, its position there, and whether
    /// the `Use` was read.
    pub fn find_class(&self, name: &str) -> Option<(usize, u16, bool)> {
        self.linked.iter().enumerate().find_map(|(index, linked)| {
            let position = linked.library.class_names.get(name)?;
            Some((index, *position, linked.is_used))
        })
    }

    /// The library that a class comes from, and the position there.
    pub fn resolve(&self, library: usize, position: u16) -> Option<(usize, u16)> {
        let (mut library, mut position) = (library, position);
        for _ in 0..MAX_LIBRARIES {
            match self.linked.get(library)?.library.classes.get(&position)? {
                LibraryClass::Own { .. } => return Some((library, position)),
                LibraryClass::Imported((name, _), other) => {
                    let upper = upper(name);
                    let index = self.linked.iter().position(|known| known.name == upper);
                    (library, position) = (index?, *other);
                }
            }
        }
        None
    }

    /// The number of a class that a declaration of a library refers to. Notes
    /// links what the library itself does not load only now, so the library of
    /// the class is reached from here.
    fn referred(&mut self, library: usize, position: u16) -> Option<u16> {
        let from = &self.linked.get(library)?.library;
        if let LibraryClass::Imported((name, use_), _) = from.classes.get(&position)? {
            if !from.uses.iter().any(|(_, loaded)| loaded == use_) {
                let (upper, use_) = (upper(name), *use_);
                let index = self.linked.iter().position(|known| known.name == upper)?;
                self.linked[index].through = Some((self.linked[library].number, use_));
            }
        }
        let at = self.resolve(library, position)?;
        self.number_of(at)
    }

    /// The number of a class in the script, if it has one.
    pub fn number_of(&self, at: (usize, u16)) -> Option<u16> {
        self.numbers_of.get(&at).copied()
    }

    /// Gives a class a number in the script. Returns the class itself.
    pub fn add_class(&mut self, at: (usize, u16), number: u16) -> Option<LibraryClass> {
        self.numbers_of.insert(at, number);
        self.classes.insert(number, at);
        self.linked[at.0].library.classes.get(&at.1).cloned()
    }

    /// The position of a class. It is declared when it is used first, with its
    /// base class, `New` and `Delete`.
    pub fn class(
        &mut self,
        names: &mut Names,
        declarations: &mut Declarations,
        number: u16,
    ) -> u16 {
        let position = declarations.own_class(number);
        let Some(&(library, at)) = self.classes.get(&number) else {
            return position;
        };
        if position > 0 {
            return position;
        }
        let Some(LibraryClass::Own {
            name,
            is_record,
            flags,
            base,
            size,
            alignment,
            members,
        }) = self.linked[library].library.classes.get(&at).cloned()
        else {
            return 0;
        };
        let id = (names.add(&name), &name[..]);
        self.declare(names, declarations, library);
        let from = (self.linked[library].position.unwrap_or_default(), at);
        let place = usize::from(number);
        let flags = flags & !PUBLIC | IMPORTED;
        let sizes = (size, alignment);
        let position = declarations.add_imported_class(place, from, is_record, flags, id, sizes);
        if is_record {
            return position;
        }
        let base = base.and_then(|base| self.referred(library, base));
        let base = base.map_or(0, |base| self.class(names, declarations, base));
        let mut parts = [base, 0, 0, 0];
        for (part, name) in [(1, "NEW"), (2, "DELETE")] {
            if let Some(index) = members.iter().position(|member| member.name == name) {
                parts[part] = self.import_member(names, declarations, (number, index), 0);
                if let (Export::Procedure { parameters, .. }, 1) = (&members[index].export, part) {
                    parts[3] = parameters.len() as u16;
                }
            }
        }
        declarations.finish_class(number.into(), size, parts);
        position
    }

    /// Adds a member of a class to the declarations of the script.
    pub fn import_member(
        &mut self,
        names: &mut Names,
        declarations: &mut Declarations,
        (number, member): (u16, usize),
        dimensions: usize,
    ) -> u16 {
        let class = self.class(names, declarations, number);
        let Some(&(library, at)) = self.classes.get(&number) else {
            return 0;
        };
        let Some(LibraryClass::Own { members, .. }) = self.linked[library].library.classes.get(&at)
        else {
            return 0;
        };
        let member = members[member].clone();
        let flags = MEMBER | IMPORTED | if member.is_public { PUBLIC } else { 0 };
        let place = (Place::Own(number.into()), flags);
        let name = (names.add(&member.name), &member.name[..]);
        let from = (class, member.position);
        let export = &member.export;
        let (position, classes) =
            declarations.add_import(names, place, from, name, export, dimensions);
        self.finish(names, declarations, library, classes);
        if let Export::Property { set, .. } = member.export {
            let classes =
                declarations.add_imported_set((place.0, position), (class, set), name, export);
            self.finish(names, declarations, library, classes);
        }
        position
    }

    /// Adds the classes that a declaration refers to, and sets their positions.
    fn finish(
        &mut self,
        names: &mut Names,
        declarations: &mut Declarations,
        library: usize,
        classes: Vec<(usize, Type)>,
    ) {
        for (place, type_) in classes {
            let position = match type_ {
                Type::Object(class) => declarations.class(names, class),
                Type::Own(at) | Type::Record(at) => {
                    let number = self.referred(library, at);
                    number.map_or(0, |number| self.class(names, declarations, number))
                }
                _ => 0,
            };
            declarations.set_place(place, position);
        }
    }

    /// Adds a library to the declarations of the script.
    pub fn declare(&mut self, names: &mut Names, declarations: &mut Declarations, index: usize) {
        if self.linked[index].position.is_some() {
            return;
        }
        let linked = &self.linked[index];
        let through = linked.through.unwrap_or_default();
        let name = names.add(&linked.name);
        let position = declarations.add_use(name, linked.number, through);
        self.linked[index].position = Some(position);
    }

    /// Adds a public name of a library to the declarations of the script.
    pub fn import(
        &mut self,
        names: &mut Names,
        declarations: &mut Declarations,
        name: &str,
        dimensions: usize,
    ) -> u16 {
        let Some((index, position, export)) = self.find(name) else {
            return 0;
        };
        let export = export.clone();
        // Constants and functions of others are copied, so nothing refers to their library.
        if !matches!(export, Export::Constant(_) | Export::External { .. }) {
            self.declare(names, declarations, index);
        }
        let library = self.linked[index].position.unwrap_or_default();
        let id = names.add(name);
        let place = (Place::Imports, IMPORTED);
        let from = (library, position);
        let name = (id, name);
        let (position, classes) =
            declarations.add_import(names, place, from, name, &export, dimensions);
        self.finish(names, declarations, index, classes);
        if let Export::Property { set, .. } = export {
            let (place, _) = place;
            let classes =
                declarations.add_imported_set((place, position), (library, set), name, &export);
            self.finish(names, declarations, index, classes);
        }
        position
    }
}

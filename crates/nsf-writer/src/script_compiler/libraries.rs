//! Reads what a compiled script library offers to other scripts, and finds the
//! libraries behind `Use`.

use std::collections::HashMap;

use super::classes;
use super::object::{
    Declarations, Names, CLASS_LIBRARY, CLASS_SCOPE, DECLARATIONS, DECLARATIONS_SIZE,
    DECLARATIONS_TABLE, HEADER_LEN, LOCALS, MODULE_SCOPE, NAMES, NAMES_SIZE, NAMES_TABLE,
    PARAMETERS,
};
use super::syntax::{Parameter, Shape};
use super::types::{Type, Value};

const USE: u16 = 0x18;
const PUBLIC: u16 = 0x10;
/// All variables of the procedure keep their values.
const STATIC: u16 = 0x20;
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
    },
    Constant(Value),
    Procedure {
        is_static: bool,
        result: Option<Type>,
        parameters: Vec<Parameter>,
        /// The types of its result, parameters and other names, with the class
        /// of an object. Notes copies all of them.
        types: Vec<(u16, Option<u8>)>,
    },
    /// Classes, arrays and others that this compiler does not know.
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Library {
    /// The names of the libraries that it uses, with their positions.
    pub uses: Vec<(String, u16)>,
    /// The public declarations with their positions.
    pub exports: HashMap<String, (u16, Export)>,
    /// The names of its public classes and types.
    classes: Vec<String>,
}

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

    /// Whether the script loads this library itself: `1A`, the line, `D2` and
    /// the name as it is written there.
    fn loads(&self, library: &str) -> bool {
        self.code.windows(6).any(|code| {
            code[0] == 0x1A
                && code[3] == 0xD2
                && self
                    .name(u16::from_le_bytes([code[4], code[5]]))
                    .is_some_and(|name| name.to_uppercase() == library)
        })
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

    /// The public names of a scope with their positions.
    fn public_names(&self, scope: usize) -> Option<Vec<(String, u16)>> {
        let mut names = Vec::new();
        let mut position = read_u16(self.header, scope + 4)?;
        let mut count = self.declarations.bytes.len() / 12;
        while position != 0 {
            let start = self.declarations.place(position)?;
            count = count.checked_sub(1)?;
            if self.u16(start + 2)? & PUBLIC != 0 {
                names.push((self.name(self.u16(start + 8)?)?, position));
            }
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
        let type_ = match number & !0x6800 {
            classes::OBJECT => Type::Object(self.class_of(position)?),
            number => Type::from_number(number)?,
        };
        Some(Parameter {
            type_,
            shape,
            by_value: number & 0x0800 != 0,
        })
    }

    /// The class of an object, or of those in an array or list.
    fn class_of(&self, position: usize) -> Option<u8> {
        let class = self.declarations.place(self.u16(position + 14)?)?;
        // Own classes and types of the library have no library with classes.
        if self.u16(class)? != 0x10 || self.u16(class + CLASS_LIBRARY)? == 0 {
            return None;
        }
        classes::find(&self.name(self.u16(class + 8)?)?)
    }

    /// The type of a name of a procedure, which can be of any kind.
    fn local(&self, position: usize) -> Option<(u16, Option<u8>)> {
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

    fn export(&self, position: usize) -> Option<Export> {
        let flags = self.u16(position + 2)?;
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
                }
            }
            4 => {
                let value = self
                    .declarations
                    .bytes
                    .get(position + 0x10..position + 0x18)?;
                let value = value.try_into().ok()?;
                let compared = self.u16(position + 0x18)? == 0x800B;
                Export::Constant(match Type::from_number(self.u16(position + 10)?)? {
                    Type::String => Value::String(self.name(self.u16(position + 0x10)?)?),
                    Type::Boolean if compared => Value::Compared(value != [0; 8]),
                    type_ => Value::from_bytes(type_, value)?,
                })
            }
            kind @ (7 | 8) => {
                let mut parameters = Vec::new();
                let count = usize::from(self.u16(position + PARAMETERS)?);
                // The result of a function is in front of its parameters.
                let count = count + usize::from(kind == 7);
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
                let result = (kind == 7).then(|| parameters.remove(0).type_);
                let mut types = Vec::new();
                next = first;
                while next != 0 {
                    if types.len() > self.declarations.bytes.len() / 12 {
                        return None;
                    }
                    types.push(self.local(self.declarations.place(next)?)?);
                    next = self.u16(self.declarations.place(next)? + 4)?;
                }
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
    /// Reads a compiled library. There is none if it is damaged.
    pub fn read(object: &[u8]) -> Option<Self> {
        let object = Object::read(object)?;
        let mut library = Self {
            uses: Vec::new(),
            exports: HashMap::new(),
            classes: Vec::new(),
        };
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

        for (name, position) in object.public_names(MODULE_SCOPE)? {
            let export = object
                .declarations
                .place(position)
                .and_then(|position| object.export(position))
                .unwrap_or(Export::Other);
            library.exports.insert(name, (position, export));
        }
        let classes = object.public_names(CLASS_SCOPE)?;
        library.classes = classes.into_iter().map(|(name, _)| name).collect();
        Some(library)
    }
}

/// A library that the script uses, or one of those that these use.
pub struct Linked {
    pub name: String,
    library: Library,
    /// Notes counts the libraries in the order in which it links them.
    pub number: u16,
    /// The library that uses this one, and the position of this there.
    pub through: Option<(usize, u16)>,
    /// The position in the script, as soon as it has one.
    pub position: Option<u16>,
}

/// All libraries behind the `Use` of a script.
#[derive(Default)]
pub struct Libraries {
    pub linked: Vec<Linked>,
    numbers: u16,
    /// Whether the script itself has a number, as the first one gets it.
    has_number: bool,
}

impl Libraries {
    fn next_number(&mut self) -> u16 {
        self.numbers += 1;
        self.numbers
    }

    /// Adds a library that the script uses. Returns its place.
    pub fn add(&mut self, find: &Find<'_>, name: &str) -> Result<usize, String> {
        let index = self.load(find, name, 0)?;
        if !self.has_number {
            self.has_number = true;
            self.next_number();
        }
        self.count(index);
        Ok(index)
    }

    fn count(&mut self, index: usize) {
        if self.linked[index].number == 0 {
            self.linked[index].number = self.next_number();
        }
    }

    fn load(&mut self, find: &Find<'_>, name: &str, depth: usize) -> Result<usize, String> {
        let upper = name.to_uppercase();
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
        let index = self.linked.len();
        self.linked.push(Linked {
            name: upper,
            library,
            number: 0,
            through: None,
            position: None,
        });
        for (name, position) in uses {
            let used = self.load(find, &name, depth + 1)?;
            self.count(index);
            self.count(used);
            self.linked[used].through = Some((index, position));
        }
        Ok(index)
    }

    /// Notes refuses two public declarations with the same name. Classes and
    /// types can be called like a declaration of another kind.
    fn check_names(&self, name: &str, library: &Library) -> Result<(), String> {
        for other in &self.linked {
            let names = library.exports.keys();
            let same = names.filter(|n| other.library.exports.contains_key(*n));
            let classes = library.classes.iter();
            let same_classes = classes.filter(|n| other.library.classes.contains(n));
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
        self.linked.iter().enumerate().find_map(|(index, linked)| {
            let (position, export) = linked.library.exports.get(name)?;
            Some((index, *position, export))
        })
    }

    /// What a public name of the libraries is.
    pub fn export(&self, name: &str) -> Option<&Export> {
        self.find(name).map(|(_, _, export)| export)
    }

    /// Adds a library to the declarations of the script.
    pub fn declare(&mut self, names: &mut Names, declarations: &mut Declarations, index: usize) {
        if self.linked[index].position.is_some() {
            return;
        }
        let linked = &self.linked[index];
        let through = linked.through.map_or((0, 0), |(user, position)| {
            (self.linked[user].number, position)
        });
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
        // Constants are copied, so nothing refers to their library.
        if !matches!(export, Export::Constant(_)) {
            self.declare(names, declarations, index);
        }
        let library = self.linked[index].position.unwrap_or_default();
        let id = names.add(name);
        declarations.add_import(names, (library, position), (id, name), &export, dimensions)
    }
}

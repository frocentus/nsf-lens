//! The classes of Notes, as far as scripts with them can be compiled.
//!
//! The numbers were found by compiling own scripts that use each member, and
//! reading the declarations in the result.

use super::types::Type;
use table::CLASSES;

pub mod events;
mod table;

/// The type of a result or of a parameter in a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// The number of the type and its flags.
    pub number: u16,
    /// The class of an object.
    pub class: Option<u8>,
}

/// Flags of a type.
const BY_VALUE: u16 = 0x0800;
pub const OPTIONAL: u16 = 0x0080;
/// A string for which other values are passed without a conversion.
const ANY_TEXT: u16 = 0x26;
/// The number of the type of objects.
pub const OBJECT: u16 = 0x0209;
/// Methods have this if they return an object of their own.
const NEW_OBJECT: u16 = 0x8209;
/// The result of methods that have none.
const NO_RESULT: u16 = 0x0A;

impl Slot {
    /// The type, or none if a method has no result.
    pub fn type_(self) -> Option<Type> {
        if let Some(class) = self.class {
            return Some(Type::Object(class));
        }
        match self.number & 0x7F {
            0 => Some(Type::Variant),
            1 => Some(Type::Integer),
            2 => Some(Type::Long),
            3 => Some(Type::Single),
            4 => Some(Type::Double),
            6 | ANY_TEXT => Some(Type::String),
            0x0D => Some(Type::Boolean),
            _ => None,
        }
    }

    pub fn is_by_value(self) -> bool {
        self.number & BY_VALUE != 0
    }

    pub fn is_optional(self) -> bool {
        self.number & OPTIONAL != 0
    }

    pub fn is_any_text(self) -> bool {
        self.number & 0x7F == ANY_TEXT
    }
}

/// A library of Notes with classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Library {
    /// Databases, documents and others that every script can use.
    Data,
    /// The windows of the client.
    Client,
    /// What the events of a design element are about.
    Design,
    /// Java, for scripts with `UseLSX` only.
    Java,
}

/// The extension with the classes for Java, in upper case.
pub const JAVA: &str = "*JAVACON";

impl Library {
    pub fn name(self) -> &'static str {
        match self {
            Self::Data => "%LSXBE",
            Self::Client => "%LSXUI",
            Self::Design => "%LSIDE",
            Self::Java => "njavacon.dll",
        }
    }

    /// What follows the first byte of the GUIDs of its classes.
    pub fn guid(self) -> [u8; 15] {
        let second = match self {
            Self::Data => 0x14,
            Self::Client => 0x15,
            Self::Design => 0x16,
            Self::Java => {
                let mut guid = [0; 15];
                guid[..2].copy_from_slice(&[0x6A, 0x01]);
                return guid;
            }
        };
        [
            second, 0x13, 0x29, 0xED, 0x2E, 0x69, 0x10, 0xBF, 0x5D, 0x00, 0xDD, 0x01, 0x11, 0x86,
            0xB7,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A property that can only be read.
    Read,
    /// One that can also be set.
    Property,
    Method,
}

/// A property or a method.
#[derive(Debug)]
pub struct Member {
    pub kind: Kind,
    pub name: &'static str,
    pub number: u16,
    pub result: Slot,
    pub parameters: &'static [Slot],
    /// Has one more flag, whose meaning is not known.
    pub is_marked: bool,
}

#[derive(Debug)]
pub struct Class {
    pub name: &'static str,
    pub library: Library,
    /// Begins its GUID. The rest is the same for all classes of the library.
    pub guid: u8,
    /// The same for the class that it extends, or 0.
    pub base: u8,
    /// A number whose meaning is not known. Those for Java have none.
    pub number: u16,
    /// Whether names that are not members are items.
    pub has_items: bool,
    /// Has one more flag, whose meaning is not known.
    pub is_marked: bool,
    /// The number and parameters of `New`.
    pub new: Option<(u16, &'static [Slot])>,
    pub members: &'static [Member],
}

/// The class with a name in upper case.
pub fn find(name: &str) -> Option<u8> {
    let index = CLASSES.iter().position(|class| class.name == name)?;
    u8::try_from(index).ok()
}

pub fn all() -> impl Iterator<Item = &'static Class> {
    CLASSES.iter()
}

pub fn class(index: u8) -> &'static Class {
    &CLASSES[usize::from(index)]
}

/// The class that a class extends.
pub fn base(index: u8) -> Option<u8> {
    let class = class(index);
    let is_base = |other: &Class| other.guid == class.base && other.library == class.library;
    let index = CLASSES.iter().position(is_base)?;
    u8::try_from(index).ok()
}

/// A class and all those that it extends.
pub fn bases(index: u8) -> impl Iterator<Item = u8> {
    std::iter::successors(Some(index), |index| base(*index))
}

/// Whether a member of a class or of one that it extends is known.
pub fn has_members(index: u8) -> bool {
    bases(index).any(|index| !class(index).members.is_empty())
}

/// Whether a class is another one, or extends it.
pub fn comes_from(index: u8, other: u8) -> bool {
    bases(index).any(|base| base == other)
}

/// The member of a class with a name in upper case, and the class that declares
/// it.
pub fn find_member(index: u8, name: &str) -> Option<(u8, usize)> {
    bases(index).find_map(|index| class(index).member(name).map(|member| (index, member)))
}

impl Class {
    /// The flags of its declaration.
    pub fn flags(&self) -> u16 {
        let mark = if self.is_marked { 0x8000 } else { 0 };
        let collection = if self.element().is_some() { 8 } else { 0 };
        mark | collection | if self.has_items { 4 } else { 0 }
    }

    /// The class of its objects, if `ForAll` can go through them.
    pub fn element(&self) -> Option<u8> {
        find(match self.name {
            "JAVAMETHODCOLLECTION" => "JAVAMETHOD",
            "JAVAPROPERTYCOLLECTION" => "JAVAPROPERTY",
            _ => return None,
        })
    }

    /// A second name, which only the classes for Java have.
    pub fn control_name(&self) -> Option<&'static str> {
        Some(match self.name {
            "JAVASESSION" => "JavaSessionADT_ClassControl",
            "JAVACLASS" => "JavaClassADT_ClassControl",
            "JAVAOBJECT" => "JavaObjectADT_ClassControl",
            "JAVAPROPERTY" => "JavaPropertyADT_ClassControl",
            "JAVAMETHOD" => "JavaMethodADT_ClassControl",
            "JAVAMETHODCOLLECTION" => "JavaMethodCollectionADT_ClassControl",
            "JAVAPROPERTYCOLLECTION" => "JavaPropertyCollectionADT_ClassControl",
            "JAVAERROR" => "JavaErrorADT_ClassControl",
            _ => return None,
        })
    }

    pub fn member(&self, name: &str) -> Option<usize> {
        self.members.iter().position(|member| member.name == name)
    }
}

const fn slot(number: u16) -> Slot {
    Slot {
        number,
        class: None,
    }
}

const fn object(class: u8) -> Slot {
    Slot {
        number: OBJECT,
        class: Some(class),
    }
}

const fn object_value(class: u8) -> Slot {
    Slot {
        number: OBJECT | BY_VALUE,
        class: Some(class),
    }
}

const fn opt_object(class: u8) -> Slot {
    Slot {
        number: OBJECT | OPTIONAL,
        class: Some(class),
    }
}

const fn opt_object_value(class: u8) -> Slot {
    Slot {
        number: OBJECT | BY_VALUE | OPTIONAL,
        class: Some(class),
    }
}

const fn new_object(class: u8) -> Slot {
    Slot {
        number: NEW_OBJECT,
        class: Some(class),
    }
}

const fn read(name: &'static str, number: u16, result: Slot) -> Member {
    Member {
        kind: Kind::Read,
        name,
        number,
        result,
        parameters: &[],
        is_marked: false,
    }
}

const fn property(name: &'static str, number: u16, result: Slot) -> Member {
    Member {
        kind: Kind::Property,
        name,
        number,
        result,
        parameters: &[],
        is_marked: false,
    }
}

const fn method(
    name: &'static str,
    number: u16,
    result: Slot,
    parameters: &'static [Slot],
) -> Member {
    Member {
        kind: Kind::Method,
        name,
        number,
        result,
        parameters,
        is_marked: false,
    }
}

const fn marked(member: Member) -> Member {
    Member {
        is_marked: true,
        ..member
    }
}

const NOTHING: Slot = slot(NO_RESULT);
const V: Slot = slot(0);
const INTEGER: Slot = slot(1);
const LONG: Slot = slot(2);
const STRING: Slot = slot(6);
const SINGLE: Slot = slot(3);
const DOUBLE: Slot = slot(4);
const BOOLEAN: Slot = slot(0x0D);
const OPT_INTEGER: Slot = slot(1 | OPTIONAL);
const OPT_STRING: Slot = slot(6 | OPTIONAL);
const OPT_BOOLEAN: Slot = slot(0x0D | OPTIONAL);
const B: Slot = slot(0x0D | BY_VALUE);
const OPT_B: Slot = slot(0x0D | BY_VALUE | OPTIONAL);
const OPT_V: Slot = slot(OPTIONAL);
const VAL_V: Slot = slot(BY_VALUE);
const I: Slot = slot(1 | BY_VALUE);
const L: Slot = slot(2 | BY_VALUE);
const S: Slot = slot(6 | BY_VALUE);
const OPT_I: Slot = slot(1 | BY_VALUE | OPTIONAL);
const OPT_S: Slot = slot(6 | BY_VALUE | OPTIONAL);
const OPT_L: Slot = slot(2 | BY_VALUE | OPTIONAL);
const OPT_D: Slot = slot(4 | BY_VALUE | OPTIONAL);
const OPT_VAL_V: Slot = slot(BY_VALUE | OPTIONAL);
const TEXT: Slot = slot(ANY_TEXT | BY_VALUE);
const OPT_TEXT: Slot = slot(ANY_TEXT | BY_VALUE | OPTIONAL);

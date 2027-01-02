//! The functions of the language that can be compiled.

use super::types::Type;
use Pass::{As, Date, Plain, Reference, Text};

/// How an argument is passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// As it is.
    Plain,
    /// Always converted to a variant.
    Text,
    /// Converted if it has another type.
    As(Type),
    /// The value, also if a variant holds a reference.
    Date,
    /// Variables by reference, and everything else as it is.
    Reference,
    /// The same, but a variant in parentheses can still be a reference.
    Address,
    /// The same, but without parentheses.
    Characters,
    /// Always converted to a string.
    Message,
    /// The same, but a reference is not replaced.
    Title,
    /// A variant with an array.
    Array,
}

/// The result of a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Returns {
    Is(Type),
    /// A string if the name has a `$`, and a variant otherwise.
    Text,
    /// A number of the type of the argument.
    SameNumber,
}

#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: &'static str,
    pub instructions: &'static [u8],
    /// Each with the instructions that replace it. They are empty if the
    /// argument is required.
    pub arguments: &'static [(Pass, &'static [u8])],
    pub returns: Returns,
    /// Whether it is also called if all arguments are constants. Others can
    /// be calculated by the compiler of Notes.
    pub runs: bool,
}

/// The function with a name for a number of arguments.
pub fn find(name: &str, arguments: usize) -> Option<&'static Function> {
    let mut found = FUNCTIONS.iter().filter(|function| function.name == name);
    let first = found.next()?;
    match found.next() {
        Some(second) if arguments > 0 => Some(second),
        _ => Some(first),
    }
}

/// Whether there is a function with the name, also if it is not supported.
pub fn is_function(name: &str) -> bool {
    find(name, 0).is_some() || OTHERS.contains(&name)
}

/// Whether a procedure cannot have the name, as it stands for a function or a
/// statement.
pub fn is_statement_or_function(name: &str) -> bool {
    is_function(name) || matches!(name, "MESSAGEBOX" | "MSGBOX")
}

/// Notes does not accept these as names either.
const OTHERS: &[&str] = &[
    "ACTIVATEAPP",
    "APPACTIVATE",
    "BEEP",
    "CBOOL",
    "CBYTE",
    "CCUR",
    "CDBL",
    "CHDIR",
    "CHDRIVE",
    "CINT",
    "CLNG",
    "CSNG",
    "CSTR",
    "CVAR",
    "DOEVENTS",
    "FILECOPY",
    "MKDIR",
    "RANDOMIZE",
    "RMDIR",
    "SETATTR",
    "SETFILEATTR",
    "SLEEP",
];

const NOTHING: &[u8] = &[];
const MISSING: &[u8] = &[0x80];
/// How texts are compared. `Option Compare` can change it.
pub const COMPARISON: &[u8] = &[0x90, 0, 0];

const INTEGER: Pass = As(Type::Integer);
const LONG: Pass = As(Type::Long);
const DOUBLE: Pass = As(Type::Double);
const STRING: Pass = As(Type::String);

type Arguments = &'static [(Pass, &'static [u8])];

const fn new(
    name: &'static str,
    instructions: &'static [u8],
    arguments: Arguments,
    returns: Returns,
) -> Function {
    Function {
        name,
        instructions,
        arguments,
        returns,
        runs: false,
    }
}

/// A function that is always called when the script runs.
const fn runs(
    name: &'static str,
    instructions: &'static [u8],
    arguments: Arguments,
    returns: Returns,
) -> Function {
    Function {
        name,
        instructions,
        arguments,
        returns,
        runs: true,
    }
}

const ONE_DOUBLE: Arguments = &[(DOUBLE, NOTHING)];
const ONE_LONG: Arguments = &[(LONG, NOTHING)];
const ONE_INTEGER: Arguments = &[(INTEGER, NOTHING)];
const ONE_TEXT: Arguments = &[(Text, NOTHING)];
const ONE_STRING: Arguments = &[(STRING, NOTHING)];
const ONE_VALUE: Arguments = &[(Date, NOTHING)];
const ONE_PLAIN: Arguments = &[(Plain, NOTHING)];
const ONE_REFERENCE: Arguments = &[(Reference, NOTHING)];
const ONE_ADDRESS: Arguments = &[(Pass::Address, NOTHING)];
const TEXT_AND_LENGTH: Arguments = &[(Text, NOTHING), (LONG, NOTHING)];
const LENGTH_AND_TEXT: Arguments = &[(LONG, NOTHING), (Date, NOTHING)];
const PART: Arguments = &[(Text, NOTHING), (LONG, NOTHING), (LONG, MISSING)];
const POSITION: Arguments = &[
    (LONG, MISSING),
    (Date, NOTHING),
    (Date, NOTHING),
    (INTEGER, COMPARISON),
];
const FROM_FILE: Arguments = &[(LONG, NOTHING), (INTEGER, NOTHING)];
const THREE_INTEGERS: Arguments = &[(INTEGER, NOTHING), (INTEGER, NOTHING), (INTEGER, NOTHING)];
const BOUND: Arguments = &[(Pass::Array, NOTHING), (INTEGER, MISSING)];
const JOIN: Arguments = &[(Reference, NOTHING), (STRING, MISSING)];
const MESSAGE: Arguments = &[
    (Pass::Message, NOTHING),
    (INTEGER, MISSING),
    (Pass::Title, MISSING),
];
const FIND: Arguments = &[
    (STRING, NOTHING),
    (STRING, NOTHING),
    (INTEGER, COMPARISON),
    (LONG, MISSING),
];

const VARIANT: Returns = Returns::Is(Type::Variant);
const IS_INTEGER: Returns = Returns::Is(Type::Integer);
const IS_LONG: Returns = Returns::Is(Type::Long);
const IS_SINGLE: Returns = Returns::Is(Type::Single);
const IS_DOUBLE: Returns = Returns::Is(Type::Double);
const IS_STRING: Returns = Returns::Is(Type::String);

/// Two entries with the same name are for no argument and for others.
#[rustfmt::skip]
const FUNCTIONS: &[Function] = &[
    new("ABS", &[0xA1], ONE_PLAIN, Returns::SameNumber),
    new("ACOS", &[6, 0x0C], ONE_DOUBLE, IS_DOUBLE),
    runs("ARRAYAPPEND", &[6, 0x7E], &[(Reference, NOTHING), (Reference, NOTHING)], VARIANT),
    runs("ARRAYGETINDEX", &[6, 0x80], &[(Reference, NOTHING), (Date, NOTHING), (INTEGER, COMPARISON)], VARIANT),
    runs("ARRAYREPLACE", &[6, 0x7F], &[(Reference, NOTHING), (Reference, NOTHING), (Reference, NOTHING)], VARIANT),
    runs("ARRAYUNIQUE", &[6, 0x73], &[(Reference, NOTHING), (INTEGER, COMPARISON)], VARIANT),
    runs("ASC", &[6, 0x0D], ONE_STRING, IS_LONG),
    new("ASIN", &[6, 0x0E], ONE_DOUBLE, IS_DOUBLE),
    new("ATN", &[6, 0x0F], ONE_DOUBLE, IS_DOUBLE),
    new("ATN2", &[6, 0x10], &[(DOUBLE, NOTHING), (DOUBLE, NOTHING)], IS_DOUBLE),
    new("BIN", &[6, 0x41], ONE_LONG, Returns::Text),
    runs("CDAT", &[0x9A], ONE_PLAIN, VARIANT),
    runs("CHR", &[6, 0x42], ONE_LONG, Returns::Text),
    runs("CODELOCK", &[6, 0x77], ONE_LONG, VARIANT),
    runs("CODELOCKCHECK", &[6, 0x79], ONE_LONG, IS_LONG),
    runs("CODEUNLOCK", &[6, 0x78], ONE_LONG, VARIANT),
    runs("COMMAND", &[6, 0x43], &[], Returns::Text),
    new("COS", &[6, 0x11], ONE_DOUBLE, IS_DOUBLE),
    runs("CREATELOCK", &[6, 0x75], ONE_STRING, IS_INTEGER),
    runs("CURDIR", &[5, 0x21], &[(STRING, MISSING)], Returns::Text),
    runs("CURDRIVE", &[5, 0x22], &[], Returns::Text),
    runs("CVDATE", &[0x9A], ONE_PLAIN, VARIANT),
    new("DATATYPE", &[6, 0x3E], ONE_REFERENCE, IS_INTEGER),
    runs("DATE", &[6, 0x44], &[], Returns::Text),
    runs("DATENUMBER", &[6, 0x12], THREE_INTEGERS, VARIANT),
    runs("DATESERIAL", &[6, 0x12], THREE_INTEGERS, VARIANT),
    runs("DATEVALUE", &[6, 0x13], ONE_STRING, VARIANT),
    runs("DAY", &[6, 0x14], ONE_VALUE, VARIANT),
    runs("DESTROYLOCK", &[6, 0x76], ONE_INTEGER, VARIANT),
    runs("DIR", &[5, 0x23], &[(STRING, MISSING), (INTEGER, MISSING)], Returns::Text),
    runs("EOF", &[5, 0x16], ONE_INTEGER, IS_INTEGER),
    runs("ENVIRON", &[6, 0x45], ONE_VALUE, Returns::Text),
    runs("ERL", &[0x15], &[], IS_LONG),
    runs("ERR", &[0x14], &[], IS_INTEGER),
    runs("ERROR", &[0x16], &[], Returns::Text),
    runs("ERROR", &[0x17], &[(INTEGER, NOTHING)], Returns::Text),
    new("EXP", &[6, 0x16], ONE_DOUBLE, IS_DOUBLE),
    runs("FILEATTR", &[5, 0x17], &[(INTEGER, NOTHING), (INTEGER, NOTHING)], IS_LONG),
    runs("FILEDATETIME", &[5, 0x18], ONE_STRING, VARIANT),
    runs("FILELEN", &[5, 0x19], ONE_STRING, IS_LONG),
    new("FIX", &[0xA3], ONE_PLAIN, Returns::SameNumber),
    runs("FORMAT", &[6, 0x46], &[(Date, NOTHING), (STRING, MISSING)], Returns::Text),
    new("FRACTION", &[0xA4], ONE_PLAIN, Returns::SameNumber),
    runs("FREEFILE", &[5, 0x1A], &[], IS_INTEGER),
    runs("FULLTRIM", &[6, 0x81], ONE_REFERENCE, VARIANT),
    runs("GETATTR", &[5, 0x1B], ONE_STRING, IS_INTEGER),
    runs("GETFILEATTR", &[5, 0x1B], ONE_STRING, IS_INTEGER),
    runs("GETTHREADINFO", &[6, 0x72], &[(Date, NOTHING)], IS_INTEGER),
    runs("LSI_INFO", &[0xD6], ONE_PLAIN, Returns::Is(Type::Variant)),
    new("HEX", &[6, 0x47], ONE_LONG, Returns::Text),
    runs("HOUR", &[6, 0x17], ONE_VALUE, VARIANT),
    runs("IMPLODE", &[6, 0xAD], JOIN, IS_STRING),
    runs("IMESETMODE", &[6, 0x84], &[(INTEGER, NOTHING)], IS_INTEGER),
    runs("IMESTATUS", &[6, 0x18], &[], IS_INTEGER),
    runs("INPUT", &[5, 0x1F], FROM_FILE, Returns::Text),
    runs("INPUTB", &[5, 0x20], FROM_FILE, Returns::Text),
    runs("INPUTBP", &[5, 0x24], FROM_FILE, Returns::Text),
    runs("INPUTBOX", &[6, 0x48], &[(STRING, NOTHING), (STRING, MISSING), (STRING, MISSING), (INTEGER, MISSING), (INTEGER, MISSING)], Returns::Text),
    new("INSTR", &[6, 0x19], POSITION, IS_LONG),
    new("INSTRB", &[6, 0x1A], POSITION, IS_LONG),
    runs("INSTRBP", &[6, 0x70], POSITION, IS_LONG),
    runs("INSTRC", &[6, 0x83], POSITION, IS_LONG),
    new("INT", &[0xA2], ONE_PLAIN, Returns::SameNumber),
    runs("ISARRAY", &[6, 0x1B], ONE_REFERENCE, IS_INTEGER),
    runs("ISDATE", &[6, 0x1C], ONE_REFERENCE, IS_INTEGER),
    runs("ISEMPTY", &[6, 0x1D], ONE_REFERENCE, IS_INTEGER),
    runs("ISLIST", &[6, 0x1E], ONE_REFERENCE, IS_INTEGER),
    runs("ISNULL", &[6, 0x1F], ONE_REFERENCE, IS_INTEGER),
    runs("ISNUMERIC", &[6, 0x20], ONE_REFERENCE, IS_INTEGER),
    runs("ISOBJECT", &[6, 0x21], ONE_REFERENCE, IS_INTEGER),
    runs("ISSCALAR", &[6, 0x22], ONE_REFERENCE, IS_INTEGER),
    runs("ISUNKNOWN", &[6, 0x23], ONE_REFERENCE, IS_INTEGER),
    runs("JOIN", &[6, 0xAD], JOIN, IS_STRING),
    runs("LBOUND", &[6, 0x24], BOUND, IS_INTEGER),
    new("LCASE", &[6, 0x49], ONE_TEXT, Returns::Text),
    new("LEFT", &[6, 0x4A], TEXT_AND_LENGTH, Returns::Text),
    new("LEFTB", &[6, 0x4B], TEXT_AND_LENGTH, Returns::Text),
    runs("LEFTBP", &[6, 0xA3], TEXT_AND_LENGTH, Returns::Text),
    runs("LEFTC", &[6, 0xAA], TEXT_AND_LENGTH, Returns::Text),
    new("LEN", &[6, 0x25], ONE_ADDRESS, VARIANT),
    new("LENB", &[6, 0x26], ONE_ADDRESS, VARIANT),
    runs("LENBP", &[6, 0x27], ONE_ADDRESS, VARIANT),
    runs("LENC", &[6, 0x82], &[(Pass::Characters, NOTHING)], VARIANT),
    runs("LOC", &[5, 0x1C], ONE_INTEGER, IS_LONG),
    runs("LOF", &[5, 0x1D], ONE_INTEGER, IS_LONG),
    new("LOG", &[6, 0x28], ONE_DOUBLE, IS_DOUBLE),
    new("LTRIM", &[6, 0x4C], ONE_TEXT, Returns::Text),
    runs("MESSAGEBOX", &[6, 0x2B], MESSAGE, IS_INTEGER),
    new("MID", &[6, 0x4D], PART, Returns::Text),
    new("MIDB", &[6, 0x4E], PART, Returns::Text),
    runs("MIDBP", &[6, 0xA4], PART, Returns::Text),
    runs("MIDC", &[6, 0xAB], PART, Returns::Text),
    runs("MINUTE", &[6, 0x29], ONE_VALUE, VARIANT),
    runs("MONTH", &[6, 0x2A], ONE_VALUE, VARIANT),
    runs("NOW", &[6, 0x2C], &[], VARIANT),
    runs("MSGBOX", &[6, 0x2B], MESSAGE, IS_INTEGER),
    new("OCT", &[6, 0x4F], ONE_LONG, Returns::Text),
    runs("REPLACE", &[6, 0x74], &[(Reference, NOTHING), (Reference, NOTHING), (Reference, NOTHING), (LONG, MISSING), (LONG, MISSING), (INTEGER, COMPARISON)], VARIANT),
    new("RIGHT", &[6, 0x50], TEXT_AND_LENGTH, Returns::Text),
    new("RIGHTB", &[6, 0x51], TEXT_AND_LENGTH, Returns::Text),
    runs("RIGHTBP", &[6, 0xA5], TEXT_AND_LENGTH, Returns::Text),
    runs("RIGHTC", &[6, 0xAC], TEXT_AND_LENGTH, Returns::Text),
    runs("RND", &[6, 0x2D], &[(As(Type::Single), MISSING)], IS_SINGLE),
    new("ROUND", &[6, 0x2E], &[(DOUBLE, NOTHING), (INTEGER, NOTHING)], IS_DOUBLE),
    new("RTRIM", &[6, 0x52], ONE_TEXT, Returns::Text),
    runs("SECOND", &[6, 0x2F], ONE_VALUE, VARIANT),
    runs("SEEK", &[5, 0x1E], ONE_INTEGER, IS_LONG),
    new("SGN", &[6, 0x30], ONE_DOUBLE, IS_INTEGER),
    runs("SHELL", &[6, 0x31], &[(Pass::Message, NOTHING), (INTEGER, MISSING)], IS_INTEGER),
    runs("SHELLID", &[6, 0x7B, 0x93], &[(Date, NOTHING), (Plain, MISSING)], VARIANT),
    new("SIN", &[6, 0x32], ONE_DOUBLE, IS_DOUBLE),
    runs("SPACE", &[6, 0x53], ONE_LONG, Returns::Text),
    runs("SPLIT", &[6, 0x7A], &[(STRING, NOTHING), (STRING, MISSING), (LONG, MISSING), (INTEGER, COMPARISON)], VARIANT),
    new("SQR", &[6, 0x33], ONE_DOUBLE, IS_DOUBLE),
    new("STR", &[6, 0x54], ONE_VALUE, Returns::Text),
    runs("STRCOMP", &[6, 0x34], &[(Date, NOTHING), (Date, NOTHING), (INTEGER, COMPARISON)], VARIANT),
    runs("STRCOMPARE", &[6, 0x34], &[(Date, NOTHING), (Date, NOTHING), (INTEGER, COMPARISON)], VARIANT),
    runs("STRCONV", &[6, 0x71, 0x93], &[(Text, NOTHING), (INTEGER, NOTHING)], VARIANT),
    runs("STRING", &[6, 0x55], LENGTH_AND_TEXT, Returns::Text),
    runs("STRLEFT", &[6, 0xA6], FIND, IS_STRING),
    runs("STRLEFTBACK", &[6, 0xA8], FIND, IS_STRING),
    runs("STRRIGHT", &[6, 0xA7], FIND, IS_STRING),
    runs("STRRIGHTBACK", &[6, 0xA9], FIND, IS_STRING),
    runs("STRTOKEN", &[6, 0xAE], &[(STRING, NOTHING), (STRING, NOTHING), (LONG, NOTHING), (INTEGER, COMPARISON)], IS_STRING),
    new("TAN", &[6, 0x35], ONE_DOUBLE, IS_DOUBLE),
    runs("TIME", &[6, 0x56], &[], Returns::Text),
    new("TIMENUMBER", &[6, 0x37], THREE_INTEGERS, VARIANT),
    runs("TIMER", &[6, 0x36], &[], IS_SINGLE),
    new("TIMESERIAL", &[6, 0x37], THREE_INTEGERS, VARIANT),
    runs("TIMEVALUE", &[6, 0x38], ONE_STRING, VARIANT),
    runs("TODAY", &[6, 0x39], &[], VARIANT),
    new("TRIM", &[6, 0x57], ONE_TEXT, Returns::Text),
    new("TYPENAME", &[6, 0x3A], ONE_REFERENCE, IS_STRING),
    runs("UBOUND", &[6, 0x3B], BOUND, IS_INTEGER),
    new("UCASE", &[6, 0x58], ONE_TEXT, Returns::Text),
    new("UCHR", &[6, 0x59], ONE_LONG, Returns::Text),
    new("UNI", &[6, 0x3C], ONE_STRING, IS_LONG),
    new("USTRING", &[6, 0x5A], LENGTH_AND_TEXT, Returns::Text),
    new("VAL", &[6, 0x3D], ONE_STRING, IS_DOUBLE),
    new("VARTYPE", &[6, 0x3E], ONE_REFERENCE, IS_INTEGER),
    runs("WEEKDAY", &[6, 0x3F], ONE_VALUE, VARIANT),
    runs("YEAR", &[6, 0x40], ONE_VALUE, VARIANT),
];

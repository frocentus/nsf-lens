//! Values of formulas and the errors formulas can result in.

use std::fmt;

use super::Function;
use crate::{FieldKind, TimeEntry, Timedate};

/// What an expression calculates: always a list, often with one element.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(Vec<String>),
    /// `inf` stands for the result of an impossible calculation such as `1/0`.
    Number(Vec<f64>),
    Time(Vec<TimeEntry>),
    Error(FormulaError),
    /// The value of `@Unavailable` and `@DeleteField`. Whatever is calculated
    /// with it is unavailable, too. A missing field is an empty text instead.
    Unavailable,
    /// Universal IDs, rich text and objects, with the data of the item. Notes
    /// compares them only as a whole and with their own kind.
    Other(FieldKind, Vec<u8>),
    /// The value of `@Nothing`, which `@Transform` leaves out.
    Nothing,
}

/// An error within a formula, by the number Notes uses for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormulaError(pub u16);

impl FormulaError {
    pub const PATTERN: Self = Self(0x403);
    pub const NOT_A_NUMBER: Self = Self(0x405);
    pub const NOT_A_TIME: Self = Self(0x40C);
    pub const TIME_LIST: Self = Self(0x410);
    pub const TIME_STRUCTURE: Self = Self(0x429);
    pub const TIME_FORMAT: Self = Self(0x42A);
    pub const NUMBER_FORMAT: Self = Self(0x42B);
    pub const INCOMPLETE: Self = Self(0x50A);
    pub const OPERATOR_EXPECTED: Self = Self(0x50B);
    pub const MISSING_SEMICOLON: Self = Self(0x513);
    pub const NO_MAIN_EXPRESSION: Self = Self(0x515);
    pub const UNKNOWN_FUNCTION: Self = Self(0x51B);
    pub const UNKNOWN_KEYWORD: Self = Self(0x521);
    pub const NOT_IMPLEMENTED: Self = Self(0x532);
    pub const INCORRECT_TYPE: Self = Self(0x534);
    /// The value of `@Error`.
    pub const ERROR: Self = Self(0x536);
    pub const SUBSET_ZERO: Self = Self(0x53A);
    pub const TEXT_EXPECTED: Self = Self(0x53C);
    pub const NUMBER_EXPECTED: Self = Self(0x53D);
    pub const TIME_EXPECTED: Self = Self(0x53E);
    pub const LIST_EXPECTED: Self = Self(0x53F);
    pub const DIFFERENT_TYPES: Self = Self(0x541);
    pub const NO_CONVERSION_TO_TIME: Self = Self(0x549);
    pub const NO_CONVERSION_TO_NUMBER: Self = Self(0x54B);
    pub const OUT_OF_BOUNDS: Self = Self(0x55F);
}

impl FormulaError {
    /// The text Notes shows for the error, which is also what `@Text` makes
    /// of it.
    pub fn message(self) -> Option<&'static str> {
        Some(match self {
            Self::PATTERN => "Invalid text pattern",
            Self::NOT_A_NUMBER => "Cannot convert text to a number",
            Self::NOT_A_TIME => "Unable to interpret Time or Date",
            Self::TIME_STRUCTURE => "Unrecognized date/time STRUCTURE format specifier",
            Self::TIME_FORMAT => "Unrecognized date/time format specifier",
            Self::NUMBER_FORMAT => "Unrecognized number format specifier",
            Self::INCOMPLETE => "Formula incomplete",
            Self::OPERATOR_EXPECTED => {
                "An operator or semicolon was expected but none was encountered"
            }
            Self::MISSING_SEMICOLON => "Missing semicolon",
            Self::NO_MAIN_EXPRESSION => "No main or selection expression in formula",
            Self::UNKNOWN_FUNCTION => "Unknown @Function",
            Self::UNKNOWN_KEYWORD => "Unknown [KeyWord] for @Function",
            Self::NOT_IMPLEMENTED => "Invalid formula: unknown function/operator",
            Self::INCORRECT_TYPE => "Incorrect data type for operator or @Function",
            Self::ERROR => "@ERROR\n",
            Self::SUBSET_ZERO => "The second argument to @Subset must not be zero",
            Self::TEXT_EXPECTED => "Incorrect data type for operator or @Function: Text expected",
            Self::NUMBER_EXPECTED => {
                "Incorrect data type for operator or @Function: Number expected"
            }
            Self::TIME_EXPECTED => {
                "Incorrect data type for operator or @Function: Time/Date expected"
            }
            Self::LIST_EXPECTED => "Incorrect data type: Text, Number, or Time/Date expected",
            Self::DIFFERENT_TYPES => {
                "Comparison operators must be supplied two values of the same data type."
            }
            Self::NO_CONVERSION_TO_TIME => "The value cannot be converted to a Time/Date.",
            Self::NO_CONVERSION_TO_NUMBER => "The value cannot be converted to a Number.",
            Self::OUT_OF_BOUNDS => "Array index out of bounds",
            _ => return None,
        })
    }
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.message() {
            Some(text) => f.write_str(text),
            None => write!(f, "error 0x{:04X}", self.0),
        }
    }
}

/// Why a formula could not be calculated at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvaluationError {
    /// This library does not calculate the function, or not with these
    /// arguments.
    Unsupported(Function),
    /// A field that the formula reads is damaged or has a type that this library
    /// does not pass on to formulas.
    UnsupportedItem,
    /// The formula needs too many steps or too much memory.
    TooExpensive,
    /// The formula has no main expression.
    NoMainExpression,
}

impl fmt::Display for EvaluationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(function) => match function.name() {
                Some(name) => write!(f, "@{name} is not supported"),
                None => write!(f, "function {} is not supported", function.number()),
            },
            Self::UnsupportedItem => f.write_str("the formula reads a field that is not supported"),
            Self::TooExpensive => f.write_str("the calculation takes too long"),
            Self::NoMainExpression => f.write_str("the formula has no main expression"),
        }
    }
}

impl std::error::Error for EvaluationError {}

/// Largest size of a value in bytes. Notes itself ends far below.
pub(super) const MAX_SIZE: usize = 1 << 22;

/// Why a function has no result.
#[derive(Debug)]
pub(super) enum Problem {
    Error(FormulaError),
    Unsupported,
    TooExpensive,
}

impl From<FormulaError> for Problem {
    fn from(error: FormulaError) -> Self {
        Self::Error(error)
    }
}

pub(super) type Outcome = Result<Value, Problem>;

impl Value {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(vec![text.into()])
    }

    pub fn number(number: f64) -> Self {
        Self::Number(vec![number])
    }

    pub fn time(time: Timedate) -> Self {
        Self::Time(vec![TimeEntry::One(time)])
    }

    /// A universal ID of 32 digits, as `@DocumentUniqueID` returns it.
    pub fn universal_id(id: &str) -> Option<Self> {
        let numbers = |at: usize| {
            let part = |at: usize| u32::from_str_radix(id.get(at..at + 8)?, 16).ok();
            Some([part(at + 8)?.to_le_bytes(), part(at)?.to_le_bytes()].concat())
        };
        let data = [vec![1, 0], numbers(0)?, numbers(16)?].concat();
        (id.len() == 32).then_some(Self::Other(FieldKind::NoteRefList, data))
    }

    pub(super) fn truth(value: bool) -> Self {
        Self::number(f64::from(u8::from(value)))
    }

    /// The value as an operand: without `@Nothing` and empty lists.
    pub(super) fn settle(self) -> Self {
        match self {
            Self::Nothing => Self::text(""),
            Self::Text(list) if list.is_empty() => Self::text(""),
            Self::Number(list) if list.is_empty() => Self::text(""),
            Self::Time(list) if list.is_empty() => Self::text(""),
            value => value,
        }
    }

    /// Errors and unavailable values, which are also the result of everything
    /// that is calculated with them.
    pub(super) fn is_error(&self) -> bool {
        matches!(self, Self::Error(_) | Self::Unavailable)
    }

    pub(super) fn is_empty_text(&self) -> bool {
        matches!(self, Self::Text(list) if matches!(&list[..], [text] if text.is_empty()))
    }

    /// The text that stands for the value in a document. Lists are separated by
    /// commas, and for a formula that failed there is none.
    pub(crate) fn displayed(&self, locale: &super::Locale) -> String {
        let list: Vec<String> = match self {
            Self::Text(list) => list.clone(),
            Self::Number(list) => list.iter().map(|n| locale.number(*n)).collect(),
            Self::Time(list) => list.iter().map(|t| locale.entry(*t)).collect(),
            Self::Error(FormulaError::ERROR) => vec!["@ERROR".to_owned()],
            _ => Vec::new(),
        };
        list.join(", ")
    }

    /// Is a condition with this value met? One element other than 0 is enough,
    /// and Notes also selects or hides something for `@Error`.
    pub fn is_true(&self) -> bool {
        match self {
            Self::Number(list) => list.iter().any(|n| *n != 0.0),
            value => *value == Self::Error(FormulaError::ERROR),
        }
    }

    /// Does it have the result of an impossible calculation such as `1/0`?
    pub(super) fn is_impossible(&self) -> bool {
        matches!(self, Self::Number(list) if list.iter().any(|n| !n.is_finite()))
    }

    /// The number of elements.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Text(list) => list.len(),
            Self::Number(list) => list.len(),
            Self::Time(list) => list.len(),
            _ => 1,
        }
    }

    /// Approximate size in bytes.
    pub(super) fn size(&self) -> usize {
        match self {
            Self::Text(list) => list.iter().map(|t| t.len() + 24).sum(),
            Self::Number(list) => list.len() * 8,
            Self::Time(list) => list.len() * 20,
            Self::Other(_, data) => data.len(),
            _ => 0,
        }
    }

    pub(super) fn texts(&self) -> Result<&[String], FormulaError> {
        match self {
            Self::Text(list) => Ok(list),
            _ => Err(FormulaError::TEXT_EXPECTED),
        }
    }

    pub(super) fn numbers(&self) -> Result<&[f64], FormulaError> {
        match self {
            Self::Number(list) => Ok(list),
            _ => Err(FormulaError::NUMBER_EXPECTED),
        }
    }

    /// The times of a list. Ranges count as empty times, as in Notes.
    pub(super) fn times(&self) -> Result<Vec<Timedate>, FormulaError> {
        match self {
            Self::Time(list) => Ok(list.iter().map(single).collect()),
            _ => Err(FormulaError::TIME_EXPECTED),
        }
    }

    /// The elements as values of their own.
    pub(crate) fn elements(self) -> Vec<Self> {
        match self {
            Self::Text(list) => list.into_iter().map(Self::text).collect(),
            Self::Number(list) => list.into_iter().map(Self::number).collect(),
            Self::Time(list) => list.into_iter().map(|t| Self::Time(vec![t])).collect(),
            other => vec![other],
        }
    }

    pub(super) fn first_text(&self) -> Result<&str, FormulaError> {
        self.texts().map(|list| list.first().map_or("", |t| t))
    }

    pub(super) fn first_number(&self) -> Result<f64, FormulaError> {
        self.numbers()
            .map(|list| list.first().copied().unwrap_or(0.0))
    }

    /// The first number as a count. Notes rounds it. The limit is far above all
    /// sizes and leaves room to calculate.
    pub(super) fn count(&self) -> Result<i64, FormulaError> {
        const LIMIT: f64 = 1e9;
        self.first_number().map(|n| match n.is_finite() {
            true => n.round().clamp(-LIMIT, LIMIT) as i64,
            false => 0,
        })
    }
}

pub(super) fn single(entry: &TimeEntry) -> Timedate {
    match entry {
        TimeEntry::One(time) => *time,
        TimeEntry::Range(..) => Timedate::EMPTY,
    }
}

/// Combines two lists element by element. The last element of the shorter one
/// is used for the rest of the other.
pub(super) fn pairs<'a, A, B>(a: &'a [A], b: &'a [B]) -> impl Iterator<Item = (&'a A, &'a B)> {
    let count = match a.is_empty() || b.is_empty() {
        true => 0,
        false => a.len().max(b.len()),
    };
    (0..count).map(|i| (&a[i.min(a.len() - 1)], &b[i.min(b.len() - 1)]))
}

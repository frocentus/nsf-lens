//! The formula language: reading, showing and calculating formulas.
//!
//! Notes stores formulas compiled, as a list of statements whose expressions
//! are tokens for a stack machine. [`Formula::from_compiled`] turns them into
//! a tree, [`Formula::parse`] does the same with source text, and
//! [`Formula::source`] writes the text the way Notes shows it.

mod collate;
mod compile;
mod compiled;
mod constants;
mod document;
mod evaluate;
mod functions;
mod locale;
mod names;
mod parser;
mod source;
mod tables;
#[cfg(test)]
mod tests;
mod text;
mod times;
mod unicode;
mod value;

pub(crate) use collate::Collation;
pub(crate) use evaluate::{evaluate_columns, Column};
pub(crate) use names::{abbreviate, canonicalize};
pub(crate) use unicode::unknown_character;

pub(crate) use document::item_value;
pub use document::NoteDocument;
pub use evaluate::{Evaluation, FormulaDocument, Settings};
pub use locale::{DateOrder, Locale, SummerTime, Zone};
pub use parser::SyntaxError;
pub use value::{EvaluationError, FormulaError, Value};

use crate::TimeEntry;

/// Expressions may contain each other this deep; the deepest one in the
/// databases of Notes 14.5 has 16 levels. Chains such as `a + b + c` count as
/// one level.
const MAX_DEPTH: usize = 60;

/// A formula as a list of statements.
///
/// ```
/// use nsf_core::{Formula, Locale, Settings, Timedate};
///
/// let locale = Locale::us();
/// let formula = Formula::parse("@ProperCase(\"anna\" + \" berg\")", &locale)?;
/// let settings = Settings {
///     locale,
///     now: Timedate::from_iso8601("2024-05-01T10:30:00Z").unwrap(),
///     user_name: "CN=Anna Berg/O=Acme".into(),
/// };
/// // `()` is a document without fields; see also `Database::formula_document`.
/// let result = formula.evaluate(&(), &settings)?;
/// assert_eq!(result.value, nsf_core::Value::text("Anna Berg"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Formula {
    /// Column values that Notes compiles into the selection formula of a view.
    pub columns: Vec<Statement>,
    pub statements: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Statement {
    pub kind: StatementKind,
    /// White space of the original text, if Notes stored it.
    layout: Option<Layout>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StatementKind {
    /// An expression whose value is not used.
    Expression(Expr),
    /// The expression that gives the formula its value. `name` is the item a
    /// view column calculates.
    Main { name: Option<String>, value: Expr },
    /// `x := …`, also with `FIELD`, `DEFAULT` or `ENVIRONMENT` in front.
    Assign {
        target: Target,
        name: String,
        value: Expr,
    },
    /// `REM {…}`
    Remark(String),
}

/// What an assignment writes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A variable that exists while the formula runs.
    Variable,
    Field,
    Default,
    Environment,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Time(TimeEntry),
    /// A constant such as `[Tomorrow]` or `[1.2]`, without its brackets. It
    /// counts from the day on which the formula is calculated.
    RelativeTime(String),
    Keyword(Keyword),
    Variable(String),
    /// An expression in parentheses.
    Group(Box<Expr>),
    Unary(Unary, Box<Expr>),
    /// Operators applied from left to right.
    Chain(Box<Expr>, Vec<(Operator, Expr)>),
    /// `x := …` within an expression; `field` for `FIELD x := …`.
    Assign {
        field: bool,
        name: String,
        value: Box<Expr>,
    },
    Call(Function, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Minus,
    Plus,
    Not,
}

/// Operators between two values. The permuted ones (`*+`, `*=` …) combine
/// every element of one list with every element of the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Equal,
    NotEqual,
    LessEqual,
    GreaterEqual,
    Less,
    Greater,
    PermutedAdd,
    PermutedSubtract,
    PermutedMultiply,
    PermutedDivide,
    PermutedEqual,
    PermutedNotEqual,
    PermutedLessEqual,
    PermutedGreaterEqual,
    PermutedLess,
    PermutedGreater,
    And,
    Or,
    List,
    /// `list[n]`
    Element,
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// Operators by their number in compiled formulas, their text and how tightly
/// they bind.
const OPERATORS: &[(u8, Operator, &str, u8)] = &[
    (0x0A, Operator::Equal, "=", 3),
    (0x0B, Operator::NotEqual, "!=", 3),
    (0x0C, Operator::LessEqual, "<=", 3),
    (0x0D, Operator::GreaterEqual, ">=", 3),
    (0x0E, Operator::Less, "<", 3),
    (0x0F, Operator::Greater, ">", 3),
    (0x12, Operator::PermutedAdd, "*+", 4),
    (0x13, Operator::PermutedSubtract, "*-", 4),
    (0x14, Operator::PermutedMultiply, "**", 5),
    (0x15, Operator::PermutedDivide, "*/", 5),
    (0x16, Operator::PermutedEqual, "*=", 3),
    (0x17, Operator::PermutedNotEqual, "*!=", 3),
    (0x18, Operator::PermutedLessEqual, "*<=", 3),
    (0x19, Operator::PermutedGreaterEqual, "*>=", 3),
    (0x1A, Operator::PermutedLess, "*<", 3),
    (0x1B, Operator::PermutedGreater, "*>", 3),
    (0x1C, Operator::And, "&", 2),
    (0x1D, Operator::Or, "|", 2),
    (0x1F, Operator::List, ":", 6),
    (0x20, Operator::Element, "[", 7),
    (0x22, Operator::Add, "+", 4),
    (0x23, Operator::Subtract, "-", 4),
    (0x24, Operator::Multiply, "*", 5),
    (0x25, Operator::Divide, "/", 5),
];

impl Operator {
    /// The operator as text; `[` for [`Operator::Element`].
    pub fn text(self) -> &'static str {
        let entry = OPERATORS.iter().find(|o| o.1 == self);
        entry.map_or("?", |o| o.2)
    }
}

/// A function by its number in compiled formulas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Function(u16);

impl Function {
    pub fn number(self) -> u16 {
        self.0
    }

    /// The name without `@`; `None` for a number Notes 14.5 does not know.
    pub fn name(self) -> Option<&'static str> {
        let index = tables::FUNCTIONS.binary_search_by_key(&self.0, |f| f.0);
        index.ok().map(|i| tables::FUNCTIONS[i].1)
    }

    /// Looks up a name without `@`, in any case.
    pub fn from_name(name: &str) -> Option<Self> {
        // `@Yes` and `@No` compile to `@True` and `@False`.
        let name = match name.to_ascii_lowercase().as_str() {
            "yes" => "True",
            "no" => "False",
            _ => name,
        };
        let mut all = tables::FUNCTIONS.iter();
        all.find(|f| f.1.eq_ignore_ascii_case(name))
            .map(|f| Self(f.0))
    }
}

/// A keyword in brackets, such as `[CN]`, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Keyword(u32);

impl Keyword {
    pub fn number(self) -> u32 {
        self.0
    }

    /// The name without brackets; `None` for a number Notes 14.5 does not know.
    pub fn name(self) -> Option<&'static str> {
        let index = tables::KEYWORDS.binary_search_by_key(&self.0, |k| k.0);
        index.ok().map(|i| tables::KEYWORDS[i].1)
    }

    /// Looks up a name without brackets, in any case.
    pub fn from_name(name: &str) -> Option<Self> {
        let mut all = tables::KEYWORDS.iter();
        all.find(|k| k.1.eq_ignore_ascii_case(name))
            .map(|k| Self(k.0))
    }
}

/// White space in front of the tokens of a statement.
#[derive(Debug, Clone, PartialEq, Default)]
struct Layout {
    /// Token numbers in ascending order, with the white space before them.
    spaces: Vec<(usize, String)>,
    /// The statement starts with `SELECT`.
    select: bool,
}

impl Layout {
    fn is_empty(&self) -> bool {
        self.spaces.is_empty() && !self.select
    }
}

impl Formula {
    /// Is there an expression with this property in the formula?
    pub(crate) fn any(&self, property: &mut dyn FnMut(&Expr) -> bool) -> bool {
        self.statements.iter().any(|s| match &s.kind {
            StatementKind::Expression(value)
            | StatementKind::Main { value, .. }
            | StatementKind::Assign { value, .. } => value.any(property),
            StatementKind::Remark(_) => false,
        })
    }

    /// Does the formula call this function? The name is without `@`.
    pub fn calls(&self, name: &str) -> bool {
        self.any(&mut |e| matches!(e, Expr::Call(f, _) if f.name() == Some(name)))
    }
}

impl Statement {
    fn new(kind: StatementKind) -> Self {
        Self { kind, layout: None }
    }

    /// Does it have the word `SELECT`?
    pub(crate) fn selects(&self) -> bool {
        self.layout.as_ref().is_some_and(|l| l.select)
    }
}

impl Expr {
    pub(crate) fn any(&self, property: &mut dyn FnMut(&Expr) -> bool) -> bool {
        property(self)
            || match self {
                Self::Group(value) | Self::Unary(_, value) | Self::Assign { value, .. } => {
                    value.any(property)
                }
                Self::Chain(first, rest) => {
                    first.any(property) || rest.iter().any(|(_, value)| value.any(property))
                }
                Self::Call(_, arguments) => arguments.iter().any(|value| value.any(property)),
                _ => false,
            }
    }

    /// `left operator right`, joined to an existing chain on the left.
    fn chain(left: Expr, operator: Operator, right: Expr) -> Self {
        match left {
            Self::Chain(first, mut rest) => {
                rest.push((operator, right));
                Self::Chain(first, rest)
            }
            left => Self::Chain(Box::new(left), vec![(operator, right)]),
        }
    }
}

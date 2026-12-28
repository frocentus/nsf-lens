//! The parts of a script after it was read.

use super::builtins::Function;
use super::lexer::Position;
use super::types::{Operator, Type, Value};

/// How the code reaches a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// At an offset in the memory of the script.
    Module(u16),
    /// At an offset in the memory of the procedure.
    Local(u16),
    /// The parameter with this number, by reference. It is also used for the
    /// result of a function.
    Reference(u16),
    /// A parameter by value.
    Copy,
    /// In the memory of a script library.
    Library,
    /// The variable of a `ForAll`, which stands for an element, and whether that
    /// is one of a variant that was passed by value.
    Element(bool),
}

/// Whether a variable has one value or several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Single,
    /// An array, with its number among those of the script.
    Array(usize),
    List,
}

impl Shape {
    /// The number in declarations for values of a type.
    pub fn number(self, type_: Type) -> u16 {
        type_.number()
            | match self {
                Self::Single => 0,
                Self::Array(_) => 0x2000,
                Self::List => 0x4000,
            }
    }

    /// Whether an argument with the other shape can be passed. The number of
    /// dimensions is only compared when the script runs.
    pub fn is_like(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Single, Self::Single)
                | (Self::Array(_), Self::Array(_))
                | (Self::List, Self::List)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variable {
    /// The type of the value, or of each element.
    pub type_: Type,
    pub shape: Shape,
    pub storage: Storage,
    pub symbol: Symbol,
}

impl Variable {
    /// Whether it is a parameter by value, or stands for a part of one.
    pub fn is_by_value(&self) -> bool {
        matches!(self.storage, Storage::Copy | Storage::Element(true))
    }
}

/// A variable, or an element of the array or list in it.
#[derive(Debug, Clone)]
pub struct Target {
    pub variable: Variable,
    /// They are empty for the variable itself.
    pub indexes: Vec<Expression>,
}

impl std::ops::Deref for Target {
    type Target = Variable;

    fn deref(&self) -> &Variable {
        &self.variable
    }
}

impl From<Variable> for Target {
    fn from(variable: Variable) -> Self {
        Self {
            variable,
            indexes: Vec::new(),
        }
    }
}

/// The declaration of a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    /// Its position.
    At(u16),
    /// Its number among those that come behind all others.
    Late(usize),
}

#[derive(Debug, Clone)]
pub enum Expression {
    Constant(Value),
    /// A constant with a name, and the position of its value.
    Named(Value, Symbol),
    Variable(Target),
    /// A whole array or list.
    Whole(Variable),
    /// In parentheses. A variable is then passed by value.
    Group(Box<Expression>),
    Binary(Operator, Box<Expression>, Box<Expression>),
    Negate(Box<Expression>),
    Not(Box<Expression>),
    /// `CInt` and similar
    Convert(Type, Box<Expression>),
    /// A function of the language. The type is missing if it is that of the
    /// argument.
    Builtin(&'static Function, Vec<Option<Expression>>, Option<Type>),
    /// The name of a function in the script.
    Call(String, Vec<Expression>),
    /// `Nothing`, which is no object.
    Nothing,
    /// A new object of a class, only behind `Set` and in `Dim`.
    New(u8, Vec<Expression>),
    /// An argument of a method that is left out between others.
    Missing,
    /// A property or method of an object.
    Member(Box<Access>),
    /// An item of a document, by its name.
    Item(Box<Item>),
    /// An element of the array in a variant.
    Element(Variable, Vec<Expression>),
    /// An element of the array that a member returns.
    Indexed(Box<Expression>, Vec<Expression>),
    /// Whether two objects are the same.
    Is(Box<Expression>, Box<Expression>),
    /// Whether a list has an element.
    IsElement(Box<Expression>),
    /// The name of the element in the variable of a `ForAll`.
    ListTag(Variable),
}

#[derive(Debug, Clone)]
pub struct Access {
    pub object: Expression,
    pub class: u8,
    /// The number of the member in the class.
    pub member: usize,
    /// The number of its declaration among those that come behind all others.
    pub symbol: usize,
    pub arguments: Vec<Expression>,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub object: Expression,
    pub symbol: usize,
    /// Whether there are parentheses, which can be empty.
    pub is_indexed: bool,
    pub arguments: Vec<Expression>,
}

pub enum Condition {
    While(Expression),
    Until(Expression),
}

pub enum Case {
    Equal(Expression),
    Range(Expression, Expression),
    Is(Operator, Expression),
}

/// The statements behind a line, and the line that ends them.
pub struct Block {
    pub statements: Vec<Statement>,
    pub end: Position,
}

pub struct Statement {
    /// Statements in the same line as the one before have none.
    pub line: Option<Position>,
    pub kind: StatementKind,
}

pub struct If {
    pub condition: Expression,
    pub then: Block,
    /// The line, condition and statements of each `ElseIf`.
    pub else_ifs: Vec<(Expression, Block)>,
    pub otherwise: Option<Block>,
}

pub struct For {
    pub variable: Variable,
    pub from: Expression,
    pub to: Expression,
    pub step: Option<Expression>,
    pub body: Block,
    /// The number of the loop in the script.
    pub number: usize,
}

pub struct ForAll {
    /// It stands for one element after the other.
    pub variable: Variable,
    pub values: Expression,
    pub body: Block,
}

/// What `ReDim` does with a variable.
pub struct Resize {
    pub variable: Variable,
    pub preserve: bool,
    /// The first and the last index of each dimension.
    pub bounds: Vec<(Expression, Expression)>,
    /// The type behind `As`, for an array in a variant.
    pub type_: Option<Type>,
}

pub struct Do {
    pub head: Option<Condition>,
    pub body: Block,
    pub tail: Option<Condition>,
}

pub struct Select {
    pub value: Expression,
    /// The line, conditions and statements of each `Case`.
    pub cases: Vec<(Position, Vec<Case>, Vec<Statement>)>,
    pub otherwise: Vec<Statement>,
}

pub enum StatementKind {
    Let(Target, Expression),
    /// `Set` with an object that is there already.
    Set(Target, Expression),
    LetMember(Access, Expression),
    /// `Beep`, `Randomize` or `Sleep`: the instructions, and the argument.
    Builtin(&'static [u8], Option<(Expression, Type)>),
    /// All objects that a `Dim` creates.
    NewObjects(Vec<StatementKind>),
    LetItem(Item, Expression),
    SetItem(Item, Expression),
    /// `Set object.property = object`
    SetMember(Access, Expression),
    LetElement(Variable, Vec<Expression>, Expression),
    SetElement(Variable, Vec<Expression>, Expression),
    CallMember(Access),
    /// A call of a member that is only known while the script runs.
    CallItem(Item),
    /// The name of a procedure in the script.
    Call(String, Vec<Expression>),
    If(If),
    /// In one line.
    ShortIf(Expression, Vec<Statement>, Option<Vec<Statement>>),
    For(For),
    ForAll(ForAll),
    ReDim(Vec<Resize>),
    /// Each is an array, a list, an element of one, or a variant.
    Erase(Vec<Expression>),
    Do(Do),
    Select(Select),
    /// The number of a label in the procedure.
    Label(usize),
    GoTo(usize),
    GoSub(usize),
    Return,
    /// `On ... GoTo` or, with `true`, `On ... GoSub`
    OnValue(Expression, bool, Vec<usize>),
    /// The number of the error, or 0 for all.
    OnError(u16, Handler),
    Resume(Resume),
    /// The number and the text of an error.
    Error(Expression, Option<Expression>),
    /// `Err = ...`
    SetErr(Expression),
    Exit(Loop),
    ExitProcedure,
    End,
    /// The values, whether a comma is in front of each, and whether the line
    /// is not ended.
    Print(Vec<PrintItem>, bool),
    MessageBox(Vec<Option<Expression>>),
}

/// The loops that `Exit` can end.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Loop {
    For,
    ForAll,
    Do,
}

/// What happens at an error. The number is the offset of the state, which each
/// statement has in the memory of the procedure.
pub enum Handler {
    GoTo(usize, u16),
    Next(u16),
    Off,
}

pub enum Resume {
    Same,
    Next,
    Label(usize),
}

pub enum PrintItem {
    Value(Expression),
    Tab(Expression),
    Comma,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parameter {
    pub type_: Type,
    pub shape: Shape,
    pub by_value: bool,
}

pub struct Procedure {
    /// Number and position in the declarations.
    pub number: usize,
    pub symbol: u16,
    pub result: Option<Type>,
    pub parameters: Vec<Parameter>,
    /// The positions of the labels in the declarations.
    pub labels: Vec<u16>,
    pub body: Block,
}

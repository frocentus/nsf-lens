//! The parts of a script after it was read.

use std::cell::Cell;

use super::builtins::{Function, Pass};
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
    /// In an object, or in the values of a `Type`.
    Member,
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
    /// What the variable is a member of, if that is not the object whose method
    /// is running.
    pub owner: Option<Box<Expression>>,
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
            owner: None,
            variable,
            indexes: Vec::new(),
        }
    }
}

/// The declaration of a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Symbol {
    /// Its position.
    At(u16),
    /// Its number among those that come behind all others.
    Late(usize),
    /// The number of a class, and that of the member in it.
    Member(u16, usize),
}

/// A class or a `Type`, of the script or of a library.
#[derive(Debug, Clone)]
pub struct Class {
    pub name: String,
    pub is_record: bool,
    pub is_public: bool,
    /// Whether its end was read.
    pub is_complete: bool,
    /// Whether it is one of a library.
    pub is_linked: bool,
    /// Its place in the declarations, or 0 if it is not there yet.
    pub position: u16,
    pub base: Option<u16>,
    pub members: Vec<ClassMember>,
    /// The bytes of its variables, also of those of the base class, and those
    /// without what is only there to align them.
    pub size: u32,
    pub packed: u32,
    pub alignment: u16,
}

#[derive(Debug, Clone)]
pub struct ClassMember {
    pub name: String,
    pub kind: MemberKind,
    /// It is missing as long as the member is not declared.
    pub symbol: Option<Symbol>,
    pub is_private: bool,
}

#[derive(Debug, Clone)]
pub enum MemberKind {
    /// Its type is missing if it was not possible to read it before the
    /// declaration. The offset is not known in a library.
    Variable {
        type_: Option<(Type, Shape)>,
        offset: Option<u16>,
    },
    /// What a function returns, and the parameters as soon as they are known.
    Method {
        result: Option<Type>,
        parameters: Option<Vec<Parameter>>,
    },
    Property(Property),
}

#[derive(Debug, Clone, Default)]
pub struct Property {
    pub type_: Option<Type>,
    pub can_get: bool,
    pub can_set: bool,
    pub is_indexed: bool,
    /// Those of `Property Get`, and those of `Property Set`.
    pub parameters: [Option<Vec<Parameter>>; 2],
    /// Numbers and positions of the declarations of both parts.
    pub places: [(usize, u16); 2],
}

/// Whose member is used.
#[derive(Debug, Clone)]
pub enum Owner {
    Me,
    /// The base class of the class whose method is running.
    Base,
    Object(Expression),
}

/// The use of a method or a property of an own class.
#[derive(Debug, Clone)]
pub struct Use {
    pub owner: Owner,
    pub class: u16,
    pub member: usize,
    pub arguments: Vec<Expression>,
}

#[derive(Debug, Clone)]
pub enum Expression {
    Constant(Value),
    /// A constant with a name, and the position of its value.
    Named(Value, Symbol),
    Variable(Target),
    /// A whole array or list.
    Whole(Target),
    /// The object whose method is running.
    Me(u16),
    Use(Box<Use>),
    /// In parentheses. A variable is then passed by value.
    Group(Box<Expression>),
    Binary(Box<Binary>),
    Negate(Box<Expression>),
    Not(Box<Expression>),
    /// `CInt` and similar
    Convert(Type, Box<Expression>),
    /// A function of the language. The type is missing if it is that of the
    /// argument.
    Builtin(&'static Function, Vec<Option<Expression>>, Option<Type>),
    /// The name of a function in the script.
    Call(String, Vec<Expression>),
    /// `Bind` with the name of an object, only behind `Set`.
    Bind(u8, Box<Expression>),
    /// `Nothing`, which is no object.
    Nothing,
    /// A new object of a class, only behind `Set` and in `Dim`.
    New(Type, Vec<Expression>),
    /// How a function compares texts, if that is not said in its arguments.
    Implied(u8),
    /// An argument of a method that is left out between others.
    Missing,
    /// A property or method of an object.
    Member(Box<Access>),
    /// An item of a document, by its name.
    Item(Box<Item>),
    /// An element of the array in a variant.
    Element(Target, Vec<Expression>),
    /// An element of the array that a member returns.
    Indexed(Box<Expression>, Vec<Expression>),
    Evaluate(Box<Evaluate>),
    /// `Execute` with the text of a script
    Execute(Box<Expression>),
    /// Whether two objects are the same.
    Is(Box<Expression>, Box<Expression>),
    /// Whether the class of an object, or one below it, has a name.
    IsA(Box<Expression>, Box<Expression>),
    /// Whether a list has an element.
    IsElement(Box<Expression>),
    /// The name of the element in the variable of a `ForAll`.
    ListTag(Variable),
}

/// An operator between two values.
///
/// Long expressions are deep, and what is known about an operator depends on
/// everything below it. It is remembered here, as it is needed at each of them.
#[derive(Debug, Clone)]
pub struct Binary {
    pub operator: Operator,
    pub left: Expression,
    pub right: Expression,
    /// Whether it was found that this is not constant.
    pub is_variable: Cell<bool>,
    /// The type of the result, as soon as it is known.
    pub type_: Cell<Option<Type>>,
}

impl Binary {
    pub fn new(operator: Operator, left: Expression, right: Expression) -> Self {
        Self {
            operator,
            left,
            right,
            is_variable: Cell::new(false),
            type_: Cell::new(None),
        }
    }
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

/// `Evaluate` with a formula.
#[derive(Debug, Clone)]
pub struct Evaluate {
    pub formula: Formula,
    pub document: Option<Expression>,
}

#[derive(Debug, Clone)]
pub enum Formula {
    /// A constant one is compiled together with the script.
    Compiled(Vec<u8>),
    Text(Expression),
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
    pub variable: Target,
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
    pub variable: Target,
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
    /// `Evaluate` or `Execute` without use of the result
    Run(Expression),
    /// All objects that a `Dim` creates.
    NewObjects(Vec<(Position, StatementKind)>),
    LetItem(Item, Expression),
    SetItem(Item, Expression),
    /// `Set object.property = object`
    SetMember(Access, Expression),
    LetElement(Target, Vec<Expression>, Expression),
    SetElement(Target, Vec<Expression>, Expression),
    /// `property = value`, and the same with `Set`.
    LetProperty(Use, Expression),
    SetProperty(Use, Expression),
    /// The same with a property that is in no class: its name, the parameters,
    /// the value, and whether `Set` stands in front.
    PutProperty(String, Vec<Expression>, Expression, bool),
    UseMethod(Use),
    Delete(Expression),
    /// `On Event` with the object, the number of the event, and the
    /// procedure. Without `true`, it is removed.
    OnEvent(Expression, usize, Option<String>, bool),
    CallMember(Access),
    /// A call of a member that is only known while the script runs.
    CallItem(Item),
    /// The name of a procedure in the script.
    Call(String, Vec<Expression>),
    If(If),
    /// In one line.
    ShortIf(
        Expression,
        Vec<Statement>,
        Option<(Position, Vec<Statement>)>,
    ),
    For(For),
    ForAll(ForAll),
    /// The hidden variable for the object, the object, and the statements.
    With(Target, Expression, Block),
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
    /// `Mid(text, start, length) = text`, `LSet` or `RSet`: the function, the
    /// text to change, where it changes, and the new text.
    ChangeText(u8, Expression, Vec<Option<Expression>>, Expression),
    /// `Err = ...`
    SetErr(Expression),
    Exit(Loop),
    ExitProcedure,
    End(Option<Expression>),
    /// The values, whether a comma is in front of each, and whether the line
    /// is not ended. The number of a file can come first.
    Print(Option<Part>, Vec<PrintItem>, bool),
    MessageBox(Vec<Option<Expression>>),
    /// Functions without a result, each with its values and instructions.
    Functions(Vec<(Vec<Part>, Vec<u8>)>),
}

impl StatementKind {
    /// One function with a number.
    pub fn run(values: Vec<Part>, function: [u8; 2]) -> Self {
        Self::Functions(vec![(values, function.to_vec())])
    }
}

/// What a function can store in a variable.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stores {
    Text,
    /// Also numbers.
    Value,
    /// Also all values of a `Type`.
    Record,
}

/// What a function without a result gets.
pub enum Part {
    Value(Expression, Pass),
    /// Where a value is stored.
    Address(Expression, Stores),
    /// Where the value of a variable is, or a reference to an element.
    Stored(Expression),
    /// A number that is always written with two bytes.
    Integer(u16),
    Missing,
    /// The same, but Notes does not count it when it finds out how much the
    /// code needs on the stack.
    Default,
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
    /// `Spc`
    Spaces(Expression),
    Comma,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parameter {
    pub type_: Type,
    pub shape: Shape,
    pub by_value: bool,
}

/// The call of `New` of the base class. If it has no arguments, those of the
/// procedure are passed: their declarations, and whether each is an array or a
/// list.
pub type Passed = (Use, Vec<(u16, bool)>);

pub struct Procedure {
    /// The calls of `New` and `Delete` of the base class. The first one can
    /// pass parameters, whose places are given then.
    pub first: Option<Passed>,
    pub last: Option<Use>,
    /// Number and position in the declarations.
    pub number: usize,
    pub symbol: u16,
    pub result: Option<Type>,
    pub parameters: Vec<Parameter>,
    /// The positions of the labels in the declarations.
    pub labels: Vec<u16>,
    /// It is missing for a `New` or `Delete` that the class does not have.
    pub body: Option<Block>,
}

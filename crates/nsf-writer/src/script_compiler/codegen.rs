//! Writes the instructions. The code is for a machine with a stack.

use std::collections::HashMap;

use super::builtins::{Pass, Returns};
use super::classes::{self, Kind, Slot, OPTIONAL};
use super::constants::Calculator;
use super::lexer::Position;
use super::libraries::LOAD;
use super::object::{self, Declarations, Names};
use super::parser::external::{Runtime, ANY, LMBCS};
use super::parser::{fold, property_set, Late, Script};
use super::syntax::*;
use super::types::{Operator, Type, Value};

type Result<T> = std::result::Result<T, String>;

/// Instructions, as far as they are not in the tables of types and operators.
mod op {
    pub const PROPERTY: u8 = 0x2D;
    pub const SET_PROPERTY: u8 = 0x2E;
    pub const METHOD: u8 = 0x2C;
    pub const NEW: u8 = 0x2B;
    pub const DO_NEW: u8 = 0x24;
    pub const DO_SET: u8 = 0x21;
    pub const DO_SET_OBJECT: u8 = 0x22;
    /// An own method, that of the base class, a new object of an own class, and
    /// the end of an object.
    pub const OWN_METHOD: u8 = 0x2F;
    pub const BASE_METHOD: u8 = 0x30;
    pub const NEW_OWN: u8 = 0x2A;
    pub const DELETE: u8 = 0xD1;
    pub const ME: u8 = 0x45;
    pub const OBJECT: u8 = 0x4B;
    /// The object in a variable of the object that is on the stack.
    pub const OBJECT_OF_OBJECT: u8 = 0x4C;
    /// The object of a member that is only known while the script runs.
    pub const OBJECT_OF_VARIANT: u8 = 0x4E;
    pub const OBJECT_OF_ITEM: u8 = 0x4F;
    pub const CALL_ITEM: u8 = 0x54;
    pub const DO_CALL_ITEM: u8 = 0x27;
    pub const ITEM: u8 = 0x50;
    pub const SET_ITEM: u8 = 0x51;
    pub const ITEM_ADDRESS: u8 = 0x52;
    pub const SET_INDEXED_ITEM: u8 = 0xD9;
    pub const DO_SET_ITEM: u8 = 0x28;
    pub const INDEXED_ITEM: u8 = 0x53;
    pub const DO_ITEM: u8 = 0x25;
    /// These are followed by the type that is wanted.
    pub const ITEM_AS: u8 = 0x55;
    pub const DO_ITEM_AS: u8 = 0x26;
    pub const INDEXED: u8 = 0x64;
    pub const ELEMENT: u8 = 0x65;
    pub const ELEMENT_ADDRESS: u8 = 0x66;
    /// Makes a reference to an element. The type follows.
    pub const REFERENCE: u8 = 0x9D;
    /// The number of dimensions and the type or class follow the last four.
    pub const REDIM: u8 = 0x71;
    pub const REDIM_PRESERVE: u8 = 0x72;
    pub const REDIM_VARIANT: u8 = 0x73;
    pub const REDIM_OBJECTS: u8 = 0x74;
    pub const REDIM_VARIANT_PRESERVE: u8 = 0x75;
    pub const REDIM_OBJECTS_PRESERVE: u8 = 0x76;
    pub const ERASE: u8 = 0x77;
    pub const IS_ELEMENT: u8 = 0x78;
    pub const LIST_TAG: u8 = 0x79;
    pub const FOR_ALL: u8 = 0x35;
    pub const NEXT_ELEMENT: u8 = 0x37;
    pub const OBJECT_REFERENCE: u8 = 0x9E;
    pub const NOTHING: u8 = 0x81;
    pub const MISSING_ARGUMENT: u8 = 0x8B;
    pub const MISSING_OBJECT: u8 = 0x8C;
    pub const STORE_OBJECT: u8 = 0xA6;
    pub const IS: u8 = 0xC5;
    pub const IS_A: u8 = 0xD8;
    pub const LINE: u8 = 0x1A;
    pub const NEXT_STATEMENT: u8 = 0x1B;
    pub const EXIT: u8 = 0x1C;
    pub const END_PROCEDURE: u8 = 0x1D;
    pub const END: u8 = 0x00;
    pub const END_WITH_RESULT: u8 = 0x04;
    /// Functions for files, and others. The number follows.
    pub const FILE: u8 = 0x05;
    pub const FUNCTION: u8 = 0x06;
    pub const DO_CALL: u8 = 0x23;
    pub const CALL: u8 = 0x29;
    pub const DROP: u8 = 0x31;
    pub const COPY: u8 = 0x32;
    pub const COPY_BELOW: u8 = 0x33;
    pub const FOR: u8 = 0x34;
    pub const NEXT: u8 = 0x36;
    pub const JUMP_IF_FALSE: u8 = 0x38;
    pub const JUMP_IF_TRUE: u8 = 0x39;
    pub const JUMP: u8 = 0x3A;
    pub const ON_GOTO: u8 = 0x3B;
    pub const GOSUB: u8 = 0x3C;
    pub const ON_GOSUB: u8 = 0x3D;
    pub const RETURN: u8 = 0x3E;
    /// The number of the error follows, and the state for the last two.
    pub const NO_HANDLER: u8 = 0x0A;
    pub const HANDLER: u8 = 0x0B;
    pub const IGNORE_ERRORS: u8 = 0x0C;
    /// Follows `HANDLER`, and a jump follows it.
    pub const HANDLER_JUMP: u8 = 0x09;
    pub const RESUME_NEXT: u8 = 0x0D;
    pub const RESUME: u8 = 0x0E;
    pub const RESUME_LABEL: u8 = 0x0F;
    pub const ERROR_WITH_TEXT: u8 = 0x11;
    pub const ERROR: u8 = 0x12;
    pub const SET_ERR: u8 = 0x13;
    pub const PRINT_LINE: u8 = 0x3F;
    pub const PRINT: u8 = 0x40;
    pub const TAB: u8 = 0x41;
    pub const SPACES: u8 = 0x42;
    pub const COMMA: u8 = 0x43;
    pub const TEXT: u8 = 0x7D;
    pub const VALUE: u8 = 0x7E;
    pub const MISSING: u8 = 0x80;
    pub const INTEGER: u8 = 0x90;
    pub const EVALUATE: u8 = 0xD4;
    pub const EXECUTE: u8 = 0xD5;
    pub const CONTENT: u8 = 0x9C;
    pub const NEGATE: u8 = 0x9F;
    pub const NOT: u8 = 0xA0;
    pub const STORE: u8 = 0xA5;
    pub const STORE_AS: u8 = 0xA7;
    pub const BIND: u8 = 0xCA;
    pub const ON_EVENT: u8 = 0xCB;
    pub const REMOVE_EVENT: u8 = 0xCD;
}

/// The number of `MsgBox` as a statement.
const MESSAGE_BOX: u8 = 7;
/// What a call takes from the stack, in addition to its arguments.
const CALL_STACK: u16 = 7;
const WHOLE: &str = "a whole array or list cannot be used here";
const NO_TYPE: &str = "a parameter of this type cannot be compiled yet";

/// The type of a procedure, for those who call it.
struct Signature {
    symbol: Symbol,
    result: Option<Type>,
    parameters: Vec<Parameter>,
}

/// The flag of the types of values that are passed.
const BY_VALUE: u16 = 0x0800;

fn without_group(expression: &Expression) -> &Expression {
    match expression {
        Expression::Group(inner) => without_group(inner),
        _ => expression,
    }
}

/// The item that an expression is, also in parentheses.
fn as_item(expression: &Expression) -> Option<&Item> {
    match without_group(expression) {
        Expression::Item(item) => Some(item),
        _ => None,
    }
}

/// Whether a value comes from a member of the base class, or from one of an
/// object that such a member returns.
fn is_of_base(expression: &Expression) -> bool {
    match expression {
        Expression::Use(use_) => begins_with_base(use_),
        Expression::Variable(Target {
            owner: Some(owner), ..
        }) => is_of_base(owner),
        Expression::Member(access) => is_of_base(&access.object),
        _ => false,
    }
}

fn begins_with_base(use_: &Use) -> bool {
    match &use_.owner {
        Owner::Me => false,
        Owner::Base => true,
        Owner::Object(object) => is_of_base(object),
    }
}

fn comes_from_object(expression: &Expression) -> bool {
    match expression {
        Expression::Member(_) => true,
        Expression::Use(use_) => matches!(use_.owner, Owner::Object(_)),
        Expression::Variable(target) => target.owner.is_some(),
        // Notes only converts the values of an own procedure once.
        Expression::Indexed(array, _) => match &**array {
            Expression::Call(..) => false,
            Expression::Use(_) => comes_from_object(array),
            _ => !is_item_element(expression),
        },
        _ => false,
    }
}

/// Whether this is a value of the array that an own procedure returns.
fn is_of_own_procedure(expression: &Expression) -> bool {
    matches!(expression, Expression::Indexed(array, _)
        if matches!(**array, Expression::Call(..) | Expression::Use(_)))
}

/// Whether a method of a class of Notes returns a value, or the array with it.
fn is_of_method(expression: &Expression) -> bool {
    let value = match expression {
        Expression::Indexed(array, _) => array,
        value => value,
    };
    matches!(value, Expression::Member(access)
        if classes::class(access.class).members[access.member].kind == Kind::Method)
}

/// Whether this is an element of the array that an element of an item has.
fn is_item_element(expression: &Expression) -> bool {
    matches!(expression, Expression::Indexed(array, _) if matches!(**array, Expression::Item(_)))
}

/// The parameter of an item.
const VARIANT: Slot = Slot {
    number: 0,
    class: None,
};

/// Whether an object can be stored in a variable.
fn check_objects(classes: &[Class], variable: Type, object: Option<Type>) -> Result<()> {
    let can_have = variable == Type::Variant || variable.is_object();
    let found = match object {
        None | Some(Type::Variant) => can_have,
        Some(object) if variable == Type::Variant => object.is_object(),
        Some(Type::Own(object)) => matches!(variable, Type::Own(variable)
            if comes_from(classes, object, variable) || comes_from(classes, variable, object)),
        Some(object) => {
            object.is_object() && (object == variable || is_other_object(object, variable))
        }
    };
    match found {
        true => Ok(()),
        false => Err("the variable is not for this object".into()),
    }
}

/// Whether an object of one class of Notes can be used as one of another.
fn is_other_object(object: Type, wanted: Type) -> bool {
    match (object, wanted) {
        (Type::Object(object), Type::Object(wanted)) => {
            object != wanted
                && (classes::comes_from(object, wanted) || classes::comes_from(wanted, object))
        }
        _ => false,
    }
}

/// Whether a class is another one, or derived from it.
fn comes_from(classes: &[Class], class: u16, base: u16) -> bool {
    std::iter::successors(Some(class), |class| classes[usize::from(*class)].base)
        .any(|class| class == base)
}

/// What the first of some arguments is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum First {
    Argument,
    /// The new value of a property.
    Value,
    /// The new object of a property.
    Object,
}

/// What is done with a method or a property of an own class.
#[derive(Clone, Copy)]
enum Action<'a> {
    Call,
    Let(&'a Expression),
    Set(&'a Expression),
}

/// What was written for an expression.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Pushed {
    type_: Type,
    /// The value of a variable or a call without any changes.
    variable: bool,
    /// The same, but also in parentheses.
    reference: bool,
}

const NO_OBJECT: &str = "the result of Evaluate is no object";

/// The type of an object of any class, by value.
const ANY_OBJECT: u16 = 0x0E09;

struct Generator<'a> {
    names: &'a mut Names,
    declarations: &'a mut Declarations,
    classes: &'a [Class],
    signatures: HashMap<String, Signature>,
    /// The types of the parameters of functions of other libraries.
    externals: HashMap<String, Vec<u16>>,
    code: Vec<u8>,
    depth: u16,
    max_depth: u16,
    /// What each `Evaluate` in this statement leaves behind, in addition.
    left: u16,
    /// The last line in the code.
    line: u16,
    /// Whether no statement of the procedure is written yet.
    is_new: bool,
    /// The statement that is being written.
    place: Position,
    /// The hidden variables of all `With` so far.
    withs: Vec<Symbol>,
    /// The jumps out of the loops around the current statement.
    exits: Vec<(Loop, Vec<usize>)>,
    /// Where the labels of the procedure are, and the jumps to them.
    labels: Vec<usize>,
    label_jumps: Vec<(usize, usize)>,
    /// The declarations that are created now.
    late: Vec<u16>,
}

/// Returns the code of the script. The positions of the code are written into
/// the declarations.
pub fn generate(
    script: &mut Script,
    names: &[String],
) -> std::result::Result<Vec<u8>, (Position, String)> {
    let mut signatures: HashMap<_, _> = script
        .procedures
        .iter()
        .zip(names)
        .map(|(procedure, name)| {
            let parameters = procedure.parameters.iter();
            let signature = Signature {
                symbol: Symbol::At(procedure.symbol),
                result: procedure.result,
                parameters: parameters.copied().collect(),
            };
            (name.clone(), signature)
        })
        .collect();
    for (name, symbol, result, parameters) in std::mem::take(&mut script.imported) {
        let signature = Signature {
            symbol,
            result,
            parameters,
        };
        signatures.insert(name, signature);
    }
    let libraries = &mut script.libraries;
    let names = &mut script.names;
    let declarations = &mut script.declarations;
    declarations.finish_class_uses();
    let mut late = Vec::new();
    for declaration in std::mem::take(&mut script.late) {
        let position = match declaration {
            Late::Loop(flags, offset) => declarations.add_loop(flags, offset),
            Late::Member(class, member) => match declarations.find_member(class, member) {
                Some(position) => position,
                None => declarations.add_member(names, class, member),
            },
            Late::Inherited(class, base, member) => {
                match declarations.find_inherited(class, base, member) {
                    Some(position) => position,
                    None => declarations.add_member(names, base, member),
                }
            }
            Late::Import(name, dimensions) => {
                libraries.import(names, declarations, &name, dimensions)
            }
            Late::Constant(id, name, value) => {
                declarations.add_imported_constant(names, (id, &name), &value)
            }
            Late::Linked(class, member, dimensions) => {
                libraries.import_member(names, declarations, (class, member), dimensions)
            }
            Late::Imported(position) => position,
            Late::Library => {
                declarations.finish_external(true);
                0
            }
            Late::Runtime(id, function) => {
                declarations.add_runtime((id, function.name), function.number, &function.types())
            }
            Late::Event(class, event) => declarations.add_event(names, class, event),
            Late::Item(id, name, suffix) => declarations.add_item((id, &name), suffix),
            Late::Array(array) => {
                match array.variable {
                    Symbol::At(variable) => {
                        declarations.add_array(variable, array.size, &array.bounds);
                    }
                    Symbol::Late(import) => {
                        declarations.count_value();
                        declarations.add_imported_array(late[import], array.bounds.len());
                    }
                    Symbol::Member(..) => {}
                }
                0
            }
            Late::Variable {
                kind,
                place,
                flags,
                id,
                name,
                rest,
            } => {
                let name = (id, &name[..]);
                declarations.add(place, kind, flags, name, rest)
            }
        };
        late.push(position);
    }
    for (variable, class) in std::mem::take(&mut script.elements) {
        let class = match class {
            Type::Object(class) => declarations.class(names, class),
            Type::Own(class) | Type::Record(class) => declarations.own_class(class),
            _ => continue,
        };
        declarations.set_class(late[variable], class);
    }
    // The code of the script itself, which only loads the libraries.
    let mut code = Vec::new();
    match script.globals {
        // Notes writes nothing for them, except an end that is not reached.
        Some(_) if !script.uses.is_empty() => {
            code.extend([op::JUMP, 3, 0, op::END_PROCEDURE, 0, 0]);
        }
        Some(name) => {
            code.push(LOAD);
            object::put(&mut code, name);
        }
        None => {}
    }
    for (index, &(line, instruction, name)) in script.uses.iter().enumerate() {
        if index > 0 || script.globals.is_none() {
            code.extend([op::JUMP, 0, 0]);
        }
        code.push(op::LINE);
        object::put(&mut code, line);
        code.push(instruction);
        object::put(&mut code, name);
    }
    code.extend([op::END_PROCEDURE, 0, 0]);
    let mut generator = Generator {
        late,
        names: &mut script.names,
        declarations: &mut script.declarations,
        classes: &script.classes,
        signatures,
        externals: std::mem::take(&mut script.externals),
        code,
        depth: 0,
        max_depth: 0,
        left: 0,
        line: script.uses.last().map_or(0, |&(line, ..)| line),
        is_new: false,
        place: Position::START,
        exits: Vec::new(),
        withs: Vec::new(),
        labels: Vec::new(),
        label_jumps: Vec::new(),
    };
    for procedure in &script.procedures {
        let start = generator.code.len() as u16;
        // Notes counts on in a New or Delete that it adds itself.
        if procedure.body.is_some() {
            generator.max_depth = 0;
        }
        generator.labels = vec![0; procedure.labels.len()];
        let result = generator.procedure(procedure);
        result.map_err(|message| (generator.place, message))?;
        let calls_base = procedure.first.is_some() || procedure.last.is_some();
        let calls_base = calls_base && procedure.body.is_none();
        let stack = match procedure.body {
            None if !calls_base => 0,
            _ => generator.max_depth,
        };
        let number = procedure.number;
        generator.declarations.set_code(number, start, stack);
        if calls_base {
            generator.max_depth = 0;
        }
    }
    Ok(generator.code)
}

/// The number of a reference `As Any` to an item.
const ANY_ITEM: u16 = 0x8700;
/// The type of a value with all members of a `Type`.
const RECORD_VALUE: u8 = 0x0C;

impl Generator<'_> {
    fn procedure(&mut self, procedure: &Procedure) -> Result<()> {
        self.is_new = true;
        if let Some((first, passed)) = &procedure.first {
            match passed.is_empty() {
                true => drop(self.use_member(first, Action::Call)?),
                false => {
                    let member = self.use_symbols(first)?.0;
                    self.put(op::BASE_METHOD, Some(member), CALL_STACK as i16);
                    for &(parameter, is_whole) in passed {
                        self.put(if is_whole { 0x6E } else { 0x5D }, Some(parameter), 1);
                    }
                    self.code.push(op::DO_CALL);
                    self.depth = 0;
                }
            }
        }
        if let Some(body) = &procedure.body {
            // The call of the base class is not counted.
            self.max_depth = 0;
            self.block(body)?;
            self.finish_labels(&procedure.labels)?;
            self.mark(body.end);
        }
        if let Some(last) = &procedure.last {
            self.use_member(last, Action::Call)?;
        }
        self.code.push(op::END_PROCEDURE);
        Ok(())
    }

    /// Begins a statement. All statements of an included file are in one line.
    fn mark(&mut self, place: Position) {
        self.left = 0;
        self.place = place;
        // The first line of a procedure is written, unless it is in a file.
        let is_new = std::mem::take(&mut self.is_new) && place.included.is_none();
        let known = self.line == place.number && !is_new || place.nested;
        self.line = place.number;
        if known {
            self.code.push(op::NEXT_STATEMENT);
            return;
        }
        self.code.push(op::LINE);
        object::put(&mut self.code, place.number);
    }

    /// Writes an instruction with a number. `change` is the change of the stack.
    /// The declaration of a procedure for an event, whose parameters have to be
    /// those of the event. `ByVal` makes no difference for them.
    fn handler(&self, name: &str, event: usize) -> Result<u16> {
        let event = classes::events::event(event);
        let known = self.signatures.get(name);
        let known = known.ok_or_else(|| format!("{name} is not a procedure of the script"))?;
        let slots = event.parameters.iter().map(|slot| slot.slot().type_());
        let is_same = match &known.parameters[..] {
            [source, others @ ..] => {
                let source_type = classes::find(event.class).map(Type::Object);
                Some(source.type_) == source_type
                    && !source.by_value
                    && source.shape == Shape::Single
                    && others.iter().all(|other| other.shape == Shape::Single)
                    && others.iter().map(|other| Some(other.type_)).eq(slots)
            }
            [] => false,
        };
        match is_same && known.result.is_none() {
            true => Ok(self.symbol(known.symbol)),
            false => Err(format!("{name} has not the parameters of this event")),
        }
    }

    fn put(&mut self, instruction: u8, number: Option<u16>, change: i16) {
        self.code.push(instruction);
        if let Some(number) = number {
            object::put(&mut self.code, number);
        }
        self.change_stack(change);
    }

    fn change_stack(&mut self, change: i16) {
        self.depth = self.depth.saturating_add_signed(change);
        self.max_depth = self.max_depth.max(self.depth + self.left);
    }

    /// Writes a jump whose target is set later.
    fn jump(&mut self, instruction: u8) -> usize {
        let change = -i16::from(instruction != op::JUMP);
        self.put(instruction, Some(0), change);
        self.code.len()
    }

    /// Lets a jump end here.
    fn land(&mut self, jump: usize) -> Result<()> {
        self.set_jump(jump, self.code.len())
    }

    fn set_jump(&mut self, jump: usize, target: usize) -> Result<()> {
        let distance = i16::try_from(target as i64 - jump as i64)
            .map_err(|_| "a jump over so much code cannot be compiled yet")?;
        object::set(&mut self.code, jump - 2, distance as u16);
        Ok(())
    }

    fn jump_back(&mut self, instruction: u8, target: usize) -> Result<()> {
        let jump = self.jump(instruction);
        self.set_jump(jump, target)
    }

    fn finish_labels(&mut self, symbols: &[u16]) -> Result<()> {
        for (jump, label) in std::mem::take(&mut self.label_jumps) {
            self.set_jump(jump, self.labels[label])?;
        }
        for (&symbol, &place) in symbols.iter().zip(&self.labels) {
            self.declarations.set_label(symbol, place as u16);
        }
        Ok(())
    }

    /// Writes the distance to a label, which is counted from behind it.
    fn jump_to_label(&mut self, label: usize) {
        object::put(&mut self.code, 0);
        self.label_jumps.push((self.code.len(), label));
    }

    fn block(&mut self, block: &Block) -> Result<()> {
        self.statements(&block.statements)
    }

    fn statements(&mut self, statements: &[Statement]) -> Result<()> {
        for (index, statement) in statements.iter().enumerate() {
            if let StatementKind::Label(label) = statement.kind {
                self.labels[label] = self.code.len();
            }
            match statement.line {
                Some(line) => self.mark(line),
                None if index > 0 => self.code.push(op::NEXT_STATEMENT),
                None => {}
            }
            self.left = 0;
            self.statement(&statement.kind)?;
        }
        Ok(())
    }

    fn statement(&mut self, statement: &StatementKind) -> Result<()> {
        match statement {
            StatementKind::Let(variable, value) => self.assign(variable, value),
            StatementKind::Set(variable, value) => {
                self.address(variable)?;
                let type_ = match variable.type_ {
                    Type::Variant => self.object_or_null(value)?,
                    _ if matches!(value, Expression::Evaluate(_)) => {
                        return Err(NO_OBJECT.into());
                    }
                    _ => self.object(value)?,
                };
                check_objects(self.classes, variable.type_, type_)?;
                self.put(op::STORE_OBJECT, None, -2);
                Ok(())
            }
            StatementKind::OnEvent(object, event, handler, is_on) => {
                self.object(object)?;
                let handler = match handler {
                    Some(name) => self.handler(name, *event)?,
                    None => 0,
                };
                let instruction = match is_on {
                    true => op::ON_EVENT,
                    false => op::REMOVE_EVENT,
                };
                let number = classes::events::event(*event).number;
                self.put(instruction, Some(number), -1);
                object::put(&mut self.code, 0);
                object::put(&mut self.code, handler);
                Ok(())
            }
            StatementKind::Builtin(instructions, argument) => {
                let before = self.depth;
                match argument {
                    Some((argument, type_)) => self.typed(argument, *type_)?,
                    // One function for the argument of the other.
                    None if instructions.len() > 2 => self.change_stack(1),
                    None => {}
                }
                if instructions == &[op::FUNCTION, 0x5E] {
                    self.declarations.need_version((4, 0));
                }
                self.code.extend(*instructions);
                self.depth = before;
                Ok(())
            }
            StatementKind::Run(value) => {
                self.value(value)?;
                self.put(op::DROP, None, -1);
                Ok(())
            }
            StatementKind::NewObjects(objects) => {
                for (index, (line, object)) in objects.iter().enumerate() {
                    if index > 0 {
                        self.mark(*line);
                    }
                    self.statement(object)?;
                }
                Ok(())
            }
            StatementKind::LetMember(access, value) | StatementKind::SetMember(access, value) => {
                let is_set = matches!(statement, StatementKind::SetMember(..));
                let before = self.depth;
                self.member_owner(&access.object)?;
                let member = &classes::class(access.class).members[access.member];
                let type_ = member.result.type_();
                let type_ = type_.ok_or_else(|| format!("{} has no value", member.name))?;
                let symbol = self.late[access.symbol];
                self.put(op::SET_PROPERTY, Some(symbol), CALL_STACK as i16);
                match (as_item(value), type_) {
                    (Some(item), Type::Object(class)) => {
                        let class = self.declarations.class(self.names, class);
                        self.item(item, Some((classes::OBJECT, class)))?;
                    }
                    (None, Type::Object(_)) => {
                        let object = self.object(value)?;
                        check_objects(self.classes, type_, object)?;
                    }
                    (Some(item), _) if matches!(value, Expression::Group(_)) => {
                        let converted = (type_ != Type::Variant).then_some(type_);
                        self.item_as(item, member.result.number | BY_VALUE, converted)?;
                    }
                    (Some(item), _) => self.item(item, Some((member.result.number, 0)))?,
                    (None, _) if is_item_element(value) => drop(self.value(value)?),
                    (None, _) => drop(self.converted_once(value, type_)?),
                }
                self.code.push(match is_set {
                    true => op::DO_SET_OBJECT,
                    false => op::DO_SET,
                });
                if !is_set && type_ != Type::Variant && is_of_base(&access.object) {
                    self.convert(type_);
                }
                self.depth = before;
                Ok(())
            }
            StatementKind::LetItem(item, value) | StatementKind::SetItem(item, value) => {
                let is_set = matches!(statement, StatementKind::SetItem(..));
                let before = self.depth;
                if is_of_base(&item.object) {
                    return Err("this member cannot be compiled yet".into());
                }
                self.owner(&item.object)?;
                let symbol = self.late[item.symbol];
                if !item.is_indexed {
                    self.put(op::SET_ITEM, Some(symbol), CALL_STACK as i16 + 1);
                } else {
                    self.put(op::SET_INDEXED_ITEM, Some(symbol), CALL_STACK as i16 + 1);
                    self.declarations.need_version((3, 1));
                    for argument in &item.arguments {
                        self.any_argument(argument)?;
                    }
                    self.code.push(op::DO_SET_ITEM);
                }
                self.depth = before + 1;
                let is_converted = matches!(without_group(value), Expression::Convert(..));
                if let (true, false, Expression::Group(_)) = (is_set, is_converted, value) {
                    return Err("this is no object, or cannot be compiled as one yet".into());
                }
                self.store_content(value, is_set)?;
                self.depth = before;
                Ok(())
            }
            StatementKind::LetElement(variable, indexes, value)
            | StatementKind::SetElement(variable, indexes, value) => {
                let is_set = matches!(statement, StatementKind::SetElement(..));
                let before = self.depth;
                if !is_set && !matches!(without_group(value), Expression::Whole(_)) {
                    self.type_of_value(value)?;
                }
                self.element(op::ELEMENT_ADDRESS, variable, indexes)?;
                self.code.push(1);
                self.store_content(value, is_set)?;
                self.depth = before;
                Ok(())
            }
            StatementKind::CallMember(access) => {
                let result = self.access_member(access)?;
                if is_of_base(&access.object) {
                    self.depth -= u16::from(result.is_some());
                } else if result.is_some() {
                    self.put(op::DROP, None, -1);
                }
                Ok(())
            }
            StatementKind::LetProperty(use_, value) => {
                self.use_member(use_, Action::Let(value)).map(drop)
            }
            StatementKind::SetProperty(use_, value) => {
                self.use_member(use_, Action::Set(value)).map(drop)
            }
            StatementKind::PutProperty(name, arguments, value, is_set) => {
                let action = match is_set {
                    true => Action::Set(value),
                    false => Action::Let(value),
                };
                self.put_property(name, arguments, action)
            }
            StatementKind::UseMethod(use_) => {
                let is_base = begins_with_base(use_);
                let result = self.use_member(use_, Action::Call)?;
                if is_base {
                    self.depth -= u16::from(result.is_some());
                } else if result.is_some() {
                    self.put(op::DROP, None, -1);
                }
                Ok(())
            }
            StatementKind::Delete(object) => {
                let type_ = self.type_of(object)?;
                if !matches!(type_, Type::Variant) && !type_.is_object() {
                    return Err("this is no object".into());
                }
                match object {
                    Expression::Variable(target) => self.address(target)?,
                    Expression::Element(variable, indexes) => {
                        self.element(op::ELEMENT_ADDRESS, variable, indexes)?;
                        self.code.push(0);
                    }
                    _ => return Err("this cannot be deleted".into()),
                }
                self.put(op::DELETE, None, -1);
                Ok(())
            }
            StatementKind::CallItem(item) => {
                let before = self.depth;
                if is_of_base(&item.object) {
                    return Err("this member cannot be compiled yet".into());
                }
                self.owner(&item.object)?;
                let symbol = self.late[item.symbol];
                self.put(op::CALL_ITEM, Some(symbol), CALL_STACK as i16 + 1);
                for argument in &item.arguments {
                    self.any_argument(argument)?;
                }
                self.code.push(op::DO_CALL_ITEM);
                self.depth = before;
                Ok(())
            }
            StatementKind::Call(name, arguments) => {
                if self.call(name, arguments)?.is_some() {
                    self.put(op::DROP, None, -1);
                }
                Ok(())
            }
            StatementKind::If(statement) => self.if_(statement),
            StatementKind::ShortIf(condition, then, otherwise) => {
                self.value(condition)?;
                let skip = self.jump(op::JUMP_IF_FALSE);
                self.statements(then)?;
                let Some((line, otherwise)) = otherwise else {
                    return self.land(skip);
                };
                self.mark(*line);
                let end = self.jump(op::JUMP);
                self.land(skip)?;
                self.statements(otherwise)?;
                self.land(end)
            }
            StatementKind::For(statement) => self.for_(statement),
            StatementKind::ForAll(statement) => self.for_all(statement),
            StatementKind::With(variable, object, body) => {
                self.address(variable)?;
                match object {
                    Expression::Me(_) => self.put(op::ME, None, 1),
                    object => drop(self.object_or_null(object)?),
                }
                self.put(op::STORE_OBJECT, None, -2);
                self.withs.push(variable.symbol);
                self.block(body)?;
                self.address(variable)?;
                self.put(op::NOTHING, None, 1);
                self.put(op::STORE_OBJECT, None, -2);
                Ok(())
            }
            StatementKind::ReDim(resized) => resized.iter().try_for_each(|r| self.resize(r)),
            StatementKind::Erase(erased) => {
                for value in erased {
                    match value {
                        Expression::Whole(variable) => self.address_of(variable)?,
                        Expression::Variable(target)
                            if target.shape == Shape::List
                                || matches!(target.storage, Storage::Element(_))
                                || target.type_ == Type::Variant && target.indexes.is_empty() =>
                        {
                            self.address(target)?;
                        }
                        Expression::Element(variable, indexes) => {
                            self.element(op::ELEMENT_ADDRESS, variable, indexes)?;
                            self.code.push(0);
                        }
                        _ => return Err("this cannot be erased, or not yet".into()),
                    }
                    self.put(op::ERASE, None, -1);
                }
                Ok(())
            }
            StatementKind::Do(statement) => self.do_(statement),
            StatementKind::Select(statement) => self.select(statement),
            StatementKind::Label(_) => Ok(()),
            StatementKind::GoTo(label) | StatementKind::GoSub(label) => {
                self.code.push(match statement {
                    StatementKind::GoTo(_) => op::JUMP,
                    _ => op::GOSUB,
                });
                self.jump_to_label(*label);
                Ok(())
            }
            StatementKind::Return => {
                self.code.push(op::RETURN);
                Ok(())
            }
            StatementKind::OnValue(value, returns, labels) => {
                self.typed(value, Type::Integer)?;
                let instruction = if *returns { op::ON_GOSUB } else { op::ON_GOTO };
                self.put(instruction, None, -1);
                self.code.push(labels.len() as u8);
                labels.iter().for_each(|&label| self.jump_to_label(label));
                Ok(())
            }
            StatementKind::OnError(number, handler) => {
                let (instruction, state) = match handler {
                    Handler::GoTo(_, state) => (op::HANDLER, Some(*state)),
                    Handler::Next(state) => (op::IGNORE_ERRORS, Some(*state)),
                    Handler::Off => (op::NO_HANDLER, None),
                };
                self.put(instruction, Some(*number), 0);
                if let Some(state) = state {
                    object::put(&mut self.code, state);
                }
                if let Handler::GoTo(label, _) = handler {
                    self.code.extend([op::HANDLER_JUMP, op::JUMP]);
                    self.jump_to_label(*label);
                }
                Ok(())
            }
            StatementKind::Resume(resume) => {
                match resume {
                    Resume::Same => self.code.push(op::RESUME),
                    Resume::Next => self.code.push(op::RESUME_NEXT),
                    Resume::Label(label) => {
                        self.code.push(op::RESUME_LABEL);
                        self.jump_to_label(*label);
                    }
                }
                Ok(())
            }
            StatementKind::Error(number, text) => {
                self.typed(number, Type::Integer)?;
                match text {
                    Some(text) => {
                        self.typed(text, Type::String)?;
                        self.put(op::ERROR_WITH_TEXT, None, -2);
                    }
                    None => self.put(op::ERROR, None, -1),
                }
                Ok(())
            }
            StatementKind::ChangeText(function, target, numbers, value) => {
                let before = self.depth;
                self.text_address(target)?;
                for number in numbers {
                    match number {
                        Some(number) => self.typed(number, Type::Long)?,
                        None => self.put(op::MISSING, None, 1),
                    }
                }
                self.typed(value, Type::String)?;
                self.code.extend([op::FUNCTION, *function]);
                self.depth = before;
                Ok(())
            }
            StatementKind::SetErr(number) => {
                self.typed(number, Type::Integer)?;
                self.put(op::SET_ERR, None, -1);
                Ok(())
            }
            StatementKind::Exit(loop_) => {
                let jump = self.jump(op::JUMP);
                self.exits
                    .iter_mut()
                    .rev()
                    .find(|(kind, _)| kind == loop_)
                    .ok_or("there is no loop here")?
                    .1
                    .push(jump);
                Ok(())
            }
            StatementKind::ExitProcedure => {
                self.code.push(op::EXIT);
                Ok(())
            }
            StatementKind::End(Some(result)) => {
                self.typed(result, Type::Integer)?;
                self.put(op::END_WITH_RESULT, None, -1);
                Ok(())
            }
            StatementKind::End(None) => {
                self.code.push(op::END);
                Ok(())
            }
            StatementKind::Functions(functions) => {
                for (values, instructions) in functions {
                    let before = self.depth;
                    for value in values {
                        self.part_of_statement(value)?;
                    }
                    if instructions == &[op::FILE, 0x25] {
                        self.declarations.need_version((5, 0));
                    }
                    self.code.extend(instructions);
                    self.depth = before;
                }
                Ok(())
            }
            StatementKind::Print(file, items, open) => {
                let before = self.depth;
                if let Some(file) = file {
                    self.part_of_statement(file)?;
                }
                for item in items {
                    match item {
                        PrintItem::Value(value) => {
                            self.value(value)?;
                        }
                        PrintItem::Tab(value) => {
                            self.typed(value, Type::Integer)?;
                            self.put(op::TAB, None, 0);
                        }
                        PrintItem::Spaces(value) => {
                            self.typed(value, Type::Integer)?;
                            self.put(op::SPACES, None, 0);
                        }
                        PrintItem::Comma => self.put(op::COMMA, None, 1),
                    }
                }
                match (file, *open) {
                    (None, true) => self.code.push(op::PRINT),
                    (None, false) => self.code.push(op::PRINT_LINE),
                    (Some(_), true) => self.code.extend([op::FILE, 4]),
                    (Some(_), false) => self.code.extend([op::FILE, 3]),
                }
                self.code.push(items.len() as u8);
                self.depth = before;
                Ok(())
            }
            StatementKind::MessageBox(arguments) => {
                for (index, argument) in arguments.iter().enumerate() {
                    match argument {
                        None => self.put(op::MISSING, None, 1),
                        Some(argument) if index == 1 => self.typed(argument, Type::Integer)?,
                        Some(argument) => {
                            match as_item(argument) {
                                Some(item) => self.item_as(item, BY_VALUE, Some(Type::Variant))?,
                                None => {
                                    self.type_of_value(argument)?;
                                    self.content(argument)?;
                                }
                            }
                            self.convert(Type::String);
                        }
                    }
                }
                self.code.extend([op::FUNCTION, MESSAGE_BOX]);
                self.change_stack(-3);
                Ok(())
            }
        }
    }

    /// Writes a value for a function without a result.
    fn part_of_statement(&mut self, part: &Part) -> Result<()> {
        match part {
            Part::Value(value, pass) => self.argument(value, *pass, 0)?,
            Part::Address(target, stores) => {
                let is_possible = |target: &Target| {
                    (target.shape == Shape::Single || !target.indexes.is_empty())
                        && match target.type_ {
                            Type::Record(_) => *stores == Stores::Record,
                            type_ => *stores != Stores::Text && !type_.is_object(),
                        }
                };
                match target {
                    Expression::Variable(target) if is_possible(target) => self.address(target)?,
                    _ => self.text_address(target)?,
                }
            }
            Part::Stored(target) => match target {
                Expression::Variable(record) if matches!(record.type_, Type::Record(_)) => {
                    self.address(record)?;
                    if matches!(record.storage, Storage::Element(_)) {
                        self.code.extend([op::REFERENCE, RECORD_VALUE, 0]);
                    }
                }
                _ => self.argument(target, Pass::Address, 0)?,
            },
            Part::Integer(value) => {
                self.code.push(op::INTEGER);
                object::put(&mut self.code, *value);
                self.change_stack(1);
            }
            Part::Missing => self.put(op::MISSING, None, 1),
            Part::Default => self.code.push(op::MISSING),
        }
        Ok(())
    }

    /// Stores a value or an object in an item or an element.
    fn store_content(&mut self, value: &Expression, is_set: bool) -> Result<()> {
        if let (Expression::Whole(array), false) = (without_group(value), is_set) {
            self.load_from(array)?;
            self.code.push(op::STORE);
            return Ok(());
        }
        if is_set {
            self.object_or_null(value)?;
            self.code.push(op::STORE_OBJECT);
        } else {
            if let Expression::Group(_) | Expression::Nothing = value {
                self.type_of_value(value)?;
            }
            self.plain_value(value)?;
            self.code.push(op::STORE);
        }
        Ok(())
    }

    /// Writes what `Set` stores in a variant. Constants that are variants are
    /// allowed there, such as `Null`.
    fn object_or_null(&mut self, value: &Expression) -> Result<Option<Type>> {
        if fold(value)?.is_some_and(|value| value.type_() == Type::Variant) {
            self.any_value(value)?;
            return Ok(Some(Type::Variant));
        }
        // This is refused for objects, but it can hide any other value.
        if let Expression::Convert(Type::Variant, _) = without_group(value) {
            self.any_value(value)?;
            return Ok(Some(Type::Variant));
        }
        self.object(without_group(value))
    }

    /// Writes the address of a text or a variant that a statement changes.
    fn text_address(&mut self, target: &Expression) -> Result<()> {
        match target {
            Expression::Variable(target)
                if matches!(target.type_, Type::String | Type::Variant)
                    && (target.shape == Shape::Single || !target.indexes.is_empty()) =>
            {
                self.address(target)
            }
            Expression::Element(variable, indexes) => {
                self.element(op::ELEMENT_ADDRESS, variable, indexes)?;
                self.code.push(0);
                Ok(())
            }
            Expression::Item(item) if !is_of_base(&item.object) => {
                let before = self.depth;
                self.owner(&item.object)?;
                let symbol = self.late[item.symbol];
                let instruction = match item.is_indexed {
                    true => op::INDEXED_ITEM,
                    false => op::ITEM_ADDRESS,
                };
                self.put(instruction, Some(symbol), CALL_STACK as i16 + 1);
                if item.is_indexed {
                    for argument in &item.arguments {
                        self.any_argument(argument)?;
                    }
                    self.code.push(op::DO_SET_ITEM);
                }
                self.depth = before + 1;
                Ok(())
            }
            _ => Err("this text cannot be changed in its place, or not yet".into()),
        }
    }

    fn assign(&mut self, variable: &Target, value: &Expression) -> Result<()> {
        self.address(variable)?;
        if let Type::Record(_) = variable.type_ {
            let Expression::Variable(record) = value else {
                return Err("only values of the same Type can be stored here".into());
            };
            if record.type_ != variable.type_ {
                return Err("only values of the same Type can be stored here".into());
            }
            self.load(record)?;
            self.put(op::STORE, None, -2);
            return Ok(());
        }
        if let Expression::Whole(array) = without_group(value) {
            if variable.type_ != Type::Variant {
                return Err("only a variant can have an array or a list".into());
            }
            self.load_from(array)?;
            self.put(op::STORE, None, -2);
            return Ok(());
        }
        if variable.type_ == Type::Variant && as_item(value).is_some() {
            self.plain_value(value)?;
            self.put(op::STORE, None, -2);
            return Ok(());
        }
        if matches!(value, Expression::Item(_)) || is_item_element(value) {
            if variable.type_.is_object() {
                return Err("Set is missing".into());
            }
            self.value(value)?;
            self.put(op::STORE, None, -2);
            return Ok(());
        }
        let pushed = self.converted_once(value, variable.type_)?;
        let direct = matches!(
            variable.storage,
            Storage::Module(_) | Storage::Local(_) | Storage::Library | Storage::Member
        );
        let simple =
            variable.type_.is_direct() || matches!(variable.type_, Type::Boolean | Type::Byte);
        // A variable or constant that had to be converted is stored in the
        // general way.
        let named = matches!(value, Expression::Named(constant, _) if constant.plain().type_() != variable.type_);
        let same = !named && (!pushed.variable || pushed.type_ == variable.type_);
        if direct && simple && same {
            self.put(op::STORE_AS, None, -2);
            self.code.push(variable.type_.code());
        } else {
            self.put(op::STORE, None, -2);
        }
        Ok(())
    }

    fn if_(&mut self, statement: &If) -> Result<()> {
        let mut ends = Vec::new();
        self.value(&statement.condition)?;
        let mut next = Some(self.jump(op::JUMP_IF_FALSE));
        self.block(&statement.then)?;
        let mut line = statement.then.end;
        for (condition, block) in &statement.else_ifs {
            self.code.push(op::NEXT_STATEMENT);
            ends.push(self.jump(op::JUMP));
            if let Some(next) = next {
                self.land(next)?;
            }
            self.mark(line);
            self.value(condition)?;
            next = Some(self.jump(op::JUMP_IF_FALSE));
            self.block(block)?;
            line = block.end;
        }
        if let Some(block) = &statement.otherwise {
            self.mark(line);
            ends.push(self.jump(op::JUMP));
            if let Some(next) = next.take() {
                self.land(next)?;
            }
            self.block(block)?;
            line = block.end;
        }
        if let Some(next) = next {
            self.land(next)?;
        }
        self.mark(line);
        for end in ends {
            self.land(end)?;
        }
        Ok(())
    }

    fn for_(&mut self, statement: &For) -> Result<()> {
        let type_ = statement.variable.type_;
        let state = self.late[statement.number];
        self.address_of(&statement.variable)?;
        self.converted(&statement.from, type_)?;
        self.converted(&statement.to, type_)?;
        match &statement.step {
            Some(step) => {
                self.converted(step, type_)?;
            }
            None if type_ == Type::Variant => {
                self.constant(&Value::Integer(1))?;
            }
            None => {
                self.code.extend([0x8D, type_.code()]);
                self.change_stack(1);
            }
        }
        self.put(0x5E, Some(state), 1);
        self.put(op::FOR, Some(0), -5);
        let start = self.code.len();
        self.exits.push((Loop::For, Vec::new()));
        self.block(&statement.body)?;
        self.mark(statement.body.end);
        self.put(0x5E, Some(state), 1);
        self.put(op::NEXT, Some(0), -1);
        self.set_jump(self.code.len(), start)?;
        self.land(start)?;
        self.end_loop()
    }

    fn for_all(&mut self, statement: &ForAll) -> Result<()> {
        match &statement.values {
            Expression::Whole(variable) => self.load_from(variable)?,
            values => {
                let is_collection = match self.type_of(values)? {
                    Type::Object(class) => classes::class(class).element().is_some(),
                    _ => false,
                };
                if is_collection {
                    self.object(values)?;
                } else if self.value(values)?.type_ != Type::Variant {
                    return Err("ForAll needs an array, a list or a variant".into());
                }
            }
        }
        let element = self.symbol(statement.variable.symbol);
        self.put(op::FOR_ALL, Some(element), -1);
        object::put(&mut self.code, 0);
        let start = self.code.len();
        self.exits.push((Loop::ForAll, Vec::new()));
        self.block(&statement.body)?;
        self.mark(statement.body.end);
        self.put(op::NEXT_ELEMENT, Some(element), 0);
        object::put(&mut self.code, 0);
        self.set_jump(self.code.len(), start)?;
        self.land(start)?;
        self.end_loop()
    }

    fn resize(&mut self, resize: &Resize) -> Result<()> {
        let before = self.depth;
        for (first, last) in &resize.bounds {
            self.typed(first, Type::Integer)?;
            self.typed(last, Type::Integer)?;
        }
        self.address_of(&resize.variable)?;
        if resize.variable.shape != Shape::Single {
            let symbol = self.symbol(resize.variable.symbol);
            let instruction = match resize.preserve {
                true => op::REDIM_PRESERVE,
                false => op::REDIM,
            };
            self.put(instruction, Some(symbol), 0);
        } else {
            let (values, objects) = match resize.preserve {
                true => (op::REDIM_VARIANT_PRESERVE, op::REDIM_OBJECTS_PRESERVE),
                false => (op::REDIM_VARIANT, op::REDIM_OBJECTS),
            };
            let dimensions = resize.bounds.len() as u8;
            match resize.type_ {
                Some(Type::Object(class)) => {
                    let class = self.declarations.class(self.names, class);
                    self.code.extend([objects, dimensions]);
                    object::put(&mut self.code, class);
                }
                Some(Type::Own(class)) => {
                    let class = self.declarations.own_class(class);
                    self.code.extend([objects, dimensions]);
                    object::put(&mut self.code, class);
                }
                Some(Type::Record(_)) => return Err("a variant has no values of a Type".into()),
                // Without a type, the array keeps the one that it has.
                type_ => {
                    let number = type_.map_or(8, Type::number);
                    self.code.extend([values, dimensions, number as u8]);
                }
            }
        }
        self.depth = before;
        Ok(())
    }

    fn end_loop(&mut self) -> Result<()> {
        for exit in self.exits.pop().map_or(Vec::new(), |(_, exits)| exits) {
            self.land(exit)?;
        }
        Ok(())
    }

    fn do_(&mut self, statement: &Do) -> Result<()> {
        let start = self.code.len();
        self.code.push(op::NEXT_STATEMENT);
        let mut end = None;
        if let Some(head) = &statement.head {
            end = Some(self.condition(head, false)?);
        }
        self.exits.push((Loop::Do, Vec::new()));
        self.block(&statement.body)?;
        self.mark(statement.body.end);
        match &statement.tail {
            Some(tail) => {
                let jump = self.condition(tail, true)?;
                self.set_jump(jump, start)?;
            }
            None => self.jump_back(op::JUMP, start)?,
        }
        if let Some(end) = end {
            self.land(end)?;
        }
        self.end_loop()
    }

    /// Jumps if the loop has to be repeated, or if it has to end.
    fn condition(&mut self, condition: &Condition, repeat: bool) -> Result<usize> {
        let (value, while_) = match condition {
            Condition::While(value) => (value, true),
            Condition::Until(value) => (value, false),
        };
        self.value(value)?;
        Ok(self.jump(match while_ == repeat {
            true => op::JUMP_IF_TRUE,
            false => op::JUMP_IF_FALSE,
        }))
    }

    fn select(&mut self, statement: &Select) -> Result<()> {
        // The value is calculated behind the cases, but its type is needed now.
        let type_ = self.type_of(&statement.value)?;
        self.code.push(op::NEXT_STATEMENT);
        let to_value = self.jump(op::JUMP);
        let start = self.code.len();
        self.change_stack(1);
        let mut ends = Vec::new();
        for (line, conditions, statements) in &statement.cases {
            self.mark(*line);
            let mut found = Vec::new();
            for condition in &conditions[..conditions.len() - 1] {
                self.case(condition, type_)?;
                found.push(self.jump(op::JUMP_IF_TRUE));
            }
            self.case(&conditions[conditions.len() - 1], type_)?;
            let next = self.jump(op::JUMP_IF_FALSE);
            for jump in found {
                self.land(jump)?;
            }
            self.put(op::DROP, None, -1);
            self.statements(statements)?;
            self.code.push(op::NEXT_STATEMENT);
            ends.push(self.jump(op::JUMP));
            self.land(next)?;
            self.change_stack(1);
        }
        self.put(op::DROP, None, -1);
        self.statements(&statement.otherwise)?;
        self.code.push(op::NEXT_STATEMENT);
        ends.push(self.jump(op::JUMP));
        self.land(to_value)?;
        self.code.push(op::NEXT_STATEMENT);
        self.value(&statement.value)?;
        self.jump_back(op::JUMP, start)?;
        self.change_stack(-1);
        for end in ends {
            self.land(end)?;
        }
        Ok(())
    }

    fn case(&mut self, case: &Case, type_: Type) -> Result<()> {
        let (first, operator) = match case {
            Case::Equal(value) => (value, Operator::Equal),
            Case::Range(value, _) => (value, Operator::GreaterOrEqual),
            Case::Is(operator, value) => (value, *operator),
        };
        self.put(op::COPY, None, 1);
        self.compare(first, type_, operator)?;
        if let Case::Range(_, last) = case {
            self.put(op::COPY_BELOW, None, 1);
            self.compare(last, type_, Operator::LessOrEqual)?;
            self.put(0xC4, None, -1);
        }
        Ok(())
    }

    fn compare(&mut self, value: &Expression, type_: Type, operator: Operator) -> Result<()> {
        match (as_item(value), type_) {
            (Some(_), Type::Variant) => self.plain_value(value)?,
            _ => self.converted(value, type_)?,
        };
        // Two fractions are compared here as other numbers are.
        let instruction = operator.rule(type_, type_).instruction;
        let fraction = matches!(type_, Type::Single | Type::Double | Type::Currency);
        let plain = operator.rule(Type::Integer, Type::Integer).instruction;
        self.put(if fraction { plain } else { instruction }, None, -1);
        Ok(())
    }

    /// Writes the address of a variable or an element.
    fn address(&mut self, target: &Target) -> Result<()> {
        if target.indexes.is_empty() {
            return self.address_of(target);
        }
        self.part(target, [0x6C, 0x6F, 0x6E])
    }

    fn load(&mut self, target: &Target) -> Result<()> {
        if target.indexes.is_empty() {
            return self.load_from(target);
        }
        self.part(target, [0x67, 0x6A, 0x69])
    }

    /// Writes an element, which can be an object.
    fn element_of(&mut self, element: &Expression) -> Result<()> {
        match element {
            Expression::Variable(target) => self.load(target),
            element => self.value(element).map(|_| ()),
        }
    }

    /// Writes an address where only a reference with a type is possible.
    fn refer_to(&mut self, target: &Target) -> Result<()> {
        self.address(target)?;
        if matches!(target.storage, Storage::Element(_)) {
            self.reference(target.type_);
        }
        Ok(())
    }

    /// The instructions for elements of arrays and lists of the script, of the
    /// procedure, and of parameters.
    fn part(&mut self, target: &Target, instructions: [u8; 3]) -> Result<()> {
        let index_type = match target.shape {
            Shape::List => Type::String,
            _ => Type::Integer,
        };
        let mut instructions = instructions;
        let mut change = 0;
        if target.storage == Storage::Member {
            let is_address = instructions[0] == 0x6C;
            instructions[0] = match (&target.owner, is_address) {
                (None, true) => 0x6D,
                (None, false) => 0x68,
                (Some(_), true) => 0x70,
                (Some(_), false) => 0x6B,
            };
            if let Some(owner) = &target.owner {
                self.member_owner(owner)?;
                change = -1;
            }
        }
        for index in &target.indexes {
            self.type_of_value(index)?;
            if self.plain_value(index)?.type_ != index_type {
                self.convert(index_type);
            }
        }
        let instruction = match target.storage {
            Storage::Module(_) | Storage::Library | Storage::Member => instructions[0],
            Storage::Local(_) => instructions[1],
            Storage::Reference(_) | Storage::Copy => instructions[2],
            Storage::Element(_) => return Err("this element cannot be compiled yet".into()),
        };
        let symbol = self.symbol(target.symbol);
        let change = change + 1 - target.indexes.len() as i16;
        self.put(instruction, Some(symbol), change);
        Ok(())
    }

    /// Writes the address of a whole variable.
    fn address_of(&mut self, variable: &Target) -> Result<()> {
        self.access(
            variable,
            [0x60, 0x62, 0x61, 0x63, 0x5B, 0x5E, 0x5D, 0x5C, 0x5A, 0x5F],
        )
    }

    /// The same, but with its declaration also for numbers.
    fn address_of_value(&mut self, target: &Target) -> Result<()> {
        let instruction = match target.variable.storage {
            Storage::Module(_) if target.owner.is_none() => 0x5B,
            Storage::Local(_) if target.owner.is_none() => 0x5E,
            Storage::Reference(_) if target.owner.is_none() => 0x5D,
            _ => return self.address_of(target),
        };
        let symbol = self.symbol(target.variable.symbol);
        self.put(instruction, Some(symbol), 1);
        Ok(())
    }

    fn load_from(&mut self, variable: &Target) -> Result<()> {
        self.access(
            variable,
            [0x56, 0x58, 0x57, 0x59, 0x47, 0x4A, 0x49, 0x48, 0x46, 0x4D],
        )
    }

    /// The instructions for variables with a direct type, and those for the
    /// others: of the script, of the procedure, parameters, and those of the
    /// object whose method is running. Then those of a `ForAll`, and those of
    /// another object.
    fn access(&mut self, target: &Target, instructions: [u8; 10]) -> Result<()> {
        let variable = &target.variable;
        if let Some(owner) = &target.owner {
            self.member_owner(owner)?;
            let symbol = self.symbol(variable.symbol);
            self.put(instructions[9], Some(symbol), 0);
            return Ok(());
        }
        let (index, number) = match variable.storage {
            Storage::Module(offset) => (0, Some(offset)),
            Storage::Local(offset) => (1, Some(offset)),
            Storage::Reference(number) => (2, Some(number)),
            Storage::Copy => (2, None),
            Storage::Library => (0, None),
            Storage::Member => (3, self.offset(variable.symbol)),
            Storage::Element(_) => (4, None),
        };
        match number {
            Some(number) if variable.type_.is_direct() && variable.shape == Shape::Single => {
                self.code
                    .extend([instructions[index], variable.type_.code()]);
                object::put(&mut self.code, number);
                self.change_stack(1);
            }
            _ => {
                let symbol = self.symbol(variable.symbol);
                self.put(instructions[4 + index], Some(symbol), 1);
            }
        }
        Ok(())
    }

    /// Where a variable is in the memory of an object, if it is known.
    fn offset(&self, symbol: Symbol) -> Option<u16> {
        match symbol {
            Symbol::Member(class, member) => match self.member(class, member).kind {
                MemberKind::Variable { offset, .. } => offset,
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether one of two classes is derived from the other, or both are the
    /// same.
    fn are_related(&self, one: u16, other: u16) -> bool {
        comes_from(self.classes, one, other) || comes_from(self.classes, other, one)
    }

    fn member(&self, class: u16, member: usize) -> &ClassMember {
        &self.classes[usize::from(class)].members[member]
    }

    fn symbol(&self, symbol: Symbol) -> u16 {
        match symbol {
            Symbol::At(position) => position,
            Symbol::Late(number) => self.late[number],
            Symbol::Member(class, member) => {
                let own = self.member(class, member);
                match (own.symbol, &own.name[..]) {
                    (Some(symbol), _) => self.symbol(symbol),
                    (None, "NEW") => self.declarations.ends_of_class(class)[0],
                    (None, "DELETE") => self.declarations.ends_of_class(class)[1],
                    _ => 0,
                }
            }
        }
    }

    /// Writes a value and converts it if necessary. Notes converts what comes
    /// from an object twice here.
    fn converted(&mut self, expression: &Expression, type_: Type) -> Result<Pushed> {
        let pushed = self.converted_once(expression, type_)?;
        let is_other = pushed.type_ != type_ && type_ != Type::Variant;
        if is_other && comes_from_object(expression) {
            self.convert(type_);
        }
        Ok(pushed)
    }

    /// Writes a value to be stored, where parentheses around an item make no
    /// difference.
    fn plain_value(&mut self, expression: &Expression) -> Result<Pushed> {
        let Some(item) = as_item(expression) else {
            return self.any_value(expression);
        };
        self.item(item, None)?;
        let variable = matches!(expression, Expression::Item(_));
        Ok(Pushed {
            type_: Type::Variant,
            variable,
            reference: true,
        })
    }

    fn converted_once(&mut self, expression: &Expression, type_: Type) -> Result<Pushed> {
        if type_.is_object() || matches!(type_, Type::Record(_)) {
            return Err("an object cannot be used here".into());
        }
        if fold(expression)?.is_some() {
            // Parentheses around a constant with a name make no difference.
            let inner = without_group(expression);
            if let Expression::Named(value, _) = inner {
                if value.plain().type_() == type_ || type_ == Type::Variant {
                    return self.value(inner);
                }
            }
            let (value, new) = self.calculator().calculate(expression)?;
            let value = self.calculator().settle(value, new, type_)?;
            return self.constant(&value);
        }
        let pushed = self.operand(expression, type_)?;
        if type_ != Type::Variant && is_of_base(expression) {
            self.convert(type_);
        }
        if pushed.type_ != type_ && type_ != Type::Variant {
            // Parentheses around what comes from an object, or an element.
            let inner = without_group(expression);
            let is_group = matches!(expression, Expression::Group(_));
            let is_other = comes_from_object(inner) || is_of_base(inner);
            if is_group && (is_other || matches!(inner, Expression::Element(..))) {
                self.convert(type_);
            }
        }
        Ok(pushed)
    }

    /// Writes a value and converts it once if necessary, as for an operator.
    fn operand(&mut self, expression: &Expression, type_: Type) -> Result<Pushed> {
        if fold(expression)?.is_some() {
            return self.converted_once(expression, type_);
        }
        let pushed = match type_ {
            Type::Variant => self.value(expression)?,
            _ => {
                self.type_of_value(expression)?;
                self.plain_value(expression)?
            }
        };
        if pushed.type_ != type_ && type_ != Type::Variant {
            self.convert(type_);
        }
        Ok(pushed)
    }

    fn calculator(&mut self) -> Calculator<'_> {
        Calculator {
            names: self.names,
            declarations: self.declarations,
        }
    }

    fn convert(&mut self, type_: Type) {
        self.calculator().need_version(type_);
        self.code.push(type_.conversion());
    }

    fn constant(&mut self, value: &Value) -> Result<Pushed> {
        let small = |value: i32| i8::try_from(value).ok();
        match value {
            Value::Integer(-1) => self.code.push(0x84),
            Value::Integer(0) => self.code.push(0x85),
            Value::Integer(1) => self.code.push(0x86),
            Value::Integer(value) => match small(i32::from(*value)) {
                Some(value) => self.code.extend([0x8E, value as u8]),
                None => {
                    self.code.push(op::INTEGER);
                    object::put(&mut self.code, *value as u16);
                }
            },
            Value::Long(-1) => self.code.push(0x87),
            Value::Long(0) => self.code.push(0x88),
            Value::Long(1) => self.code.push(0x89),
            Value::Long(value) => match (small(*value), i16::try_from(*value)) {
                (Some(value), _) => self.code.extend([0x8F, value as u8, 3]),
                (None, Ok(value)) => {
                    self.code.push(0x91);
                    object::put(&mut self.code, value as u16);
                    self.code.push(3);
                }
                _ => self.stored_constant(Value::Long(*value)),
            },
            Value::Boolean(true) => self.code.push(0x82),
            Value::Boolean(false) => self.code.push(0x83),
            Value::Byte(value) => self.code.extend([0x8F, *value, Type::Byte.code()]),
            Value::String(text) => {
                let name = self.names.add(text);
                self.code.push(op::TEXT);
                object::put(&mut self.code, name);
            }
            Value::Variant(text) if !value.is_stored() => {
                self.constant(text)?;
                self.code.push(Type::Variant.conversion());
                self.depth -= 1;
            }
            Value::Single(_)
            | Value::Double(_)
            | Value::Currency(_)
            | Value::Compared(_)
            | Value::Null
            | Value::Date(_)
            | Value::Marked(_)
            | Value::Variant(_) => {
                self.stored_constant(value.clone());
            }
        }
        self.change_stack(1);
        Ok(Pushed {
            type_: value.type_(),
            variable: false,
            reference: false,
        })
    }

    fn stored_constant(&mut self, value: Value) {
        let position = self
            .declarations
            .add_value((value.bytes(), value.stored_type()));
        self.code.push(op::VALUE);
        object::put(&mut self.code, position);
    }

    fn value(&mut self, expression: &Expression) -> Result<Pushed> {
        self.type_of_value(expression)?;
        self.any_value(expression)
    }

    /// Writes a value, which can also be an object.
    fn any_value(&mut self, expression: &Expression) -> Result<Pushed> {
        if let Expression::Named(value @ Value::String(_), _) = expression {
            return self.constant(value);
        }
        if let Expression::Named(value, position) = expression {
            let position = self.symbol(*position);
            self.put(op::VALUE, Some(position), 1);
            return Ok(Pushed {
                type_: value.plain().type_(),
                variable: false,
                reference: false,
            });
        }
        if fold(expression)?.is_some() {
            return self.converted(expression, Type::Variant);
        }
        let mut result = Pushed {
            type_: self.type_of(expression)?,
            variable: false,
            reference: false,
        };
        match expression {
            Expression::Constant(_) | Expression::Named(..) => {}
            Expression::Variable(variable) => {
                self.load(variable)?;
                result.variable = true;
                // The procedure has its own copy, and an array its own values.
                result.reference = !variable.is_by_value() && variable.indexes.is_empty();
            }
            Expression::Me(_) => self.put(op::ME, None, 1),
            Expression::Use(use_) => {
                self.use_member(use_, Action::Call)?;
                result.variable = true;
                result.reference = true;
            }
            Expression::New(..) => return Err("a new object needs Set".into()),
            Expression::Bind(..) => return Err("Bind needs Set".into()),
            Expression::Whole(_) => return Err(WHOLE.into()),
            Expression::IsElement(element) => {
                self.element_of(element)?;
                self.code.push(op::IS_ELEMENT);
            }
            Expression::ListTag(variable) => {
                let symbol = self.symbol(variable.symbol);
                self.put(op::LIST_TAG, Some(symbol), 1);
            }
            Expression::Group(inner) => {
                result.reference = self.any_value(inner)?.reference;
                let is_whole = |item: &Item| !item.is_indexed;
                if matches!(&**inner, Expression::Item(item) if is_whole(item)) {
                    self.code.push(op::CONTENT);
                }
            }
            Expression::Binary(binary) => {
                let Binary {
                    operator,
                    left,
                    right,
                    ..
                } = &**binary;
                let rule = operator.rule(self.type_of(left)?, self.type_of(right)?);
                let variant = rule.result == Type::Variant;
                let sides = [
                    (left, rule.left, right, true),
                    (right, rule.right, left, false),
                ];
                for (side, type_, other, first) in sides {
                    let type_ = match fold(side)? {
                        Some(value) if variant || operator.is_whole() => {
                            value.next_to(self.type_of(other)?, *operator, first)?
                        }
                        Some(_) => rule.constant,
                        None => type_,
                    };
                    self.operand(side, type_)?;
                }
                self.put(rule.instruction, None, -1);
            }
            Expression::Negate(inner) => {
                self.value(inner)?;
                self.code.push(op::NEGATE);
            }
            Expression::Not(inner) => {
                self.value(inner)?;
                self.code.push(op::NOT);
            }
            Expression::Convert(type_, inner) => {
                self.value(inner)?;
                self.convert(*type_);
            }
            Expression::Builtin(function, arguments, type_) => {
                if let ("STR", Some(Some(argument))) = (function.name, arguments.first()) {
                    if self.type_of(argument)? == Type::String {
                        return Err("STR needs a number".into());
                    }
                }
                let last = |index| arguments.get(index).is_some_and(Option::is_some);
                if function.name == "SHELLID"
                    && matches!(arguments.get(1), Some(Some(argument)) if as_item(argument).is_some())
                {
                    return Err("an item cannot be compiled here yet".into());
                }
                if function.name == "INPUTBOX" && last(3) != last(4) {
                    return Err("INPUTBOX needs both positions".into());
                }
                let before = self.depth;
                for (index, (pass, default)) in function.arguments.iter().enumerate() {
                    match arguments.get(index).and_then(Option::as_ref) {
                        Some(argument) => {
                            // An argument that can be missing has another type,
                            // but not in `MsgBox`.
                            let flags = match *default {
                                [] => 0,
                                _ if function.instructions == [op::FUNCTION, 0x2B] => 0,
                                [op::MISSING] => 0x10,
                                _ => 0x90,
                            };
                            self.argument(argument, *pass, flags)?;
                        }
                        None if default.is_empty() => {
                            return Err(format!("{} needs more arguments", function.name))
                        }
                        None => {
                            self.code.extend(*default);
                            self.change_stack(1);
                        }
                    }
                }
                self.code.extend(function.instructions);
                // Later functions have higher numbers.
                match function.instructions {
                    [op::FUNCTION, 0x7B, ..] => self.declarations.need_version((5, 0)),
                    [op::FUNCTION, 0xA3..=0xA5] => {}
                    [op::FUNCTION, 0x72..=0xFF, ..] => self.declarations.need_version((4, 0)),
                    [op::FUNCTION, 0x70 | 0x71, ..] | [op::FILE, 0x24] => {
                        self.declarations.need_version((3, 1))
                    }
                    _ => {}
                }
                // The text of an error is a string without a conversion.
                let raw = function.instructions.len() == 1 && *type_ == Some(Type::String);
                if matches!(function.returns, Returns::Text) && !raw {
                    self.convert(type_.unwrap_or(Type::Variant));
                }
                self.depth = before;
                self.change_stack(1);
            }
            Expression::Call(name, arguments) => {
                self.call(name, arguments)?;
                result.variable = true;
                result.reference = true;
            }
            Expression::Implied(value) => {
                self.code.push(op::INTEGER);
                object::put(&mut self.code, u16::from(*value));
                self.change_stack(1);
            }
            Expression::Missing => return Err("an argument is missing".into()),
            Expression::Nothing => self.put(op::NOTHING, None, 1),
            Expression::Member(access) => {
                self.access_member(access)?;
                result.variable = true;
                result.reference = true;
            }
            Expression::Item(item) => {
                self.item(item, None)?;
                result.variable = true;
                result.reference = true;
            }
            Expression::Element(variable, indexes) => {
                let before = self.depth;
                self.element(op::ELEMENT, variable, indexes)?;
                self.depth = before;
                self.change_stack(1);
                result.variable = true;
            }
            Expression::Indexed(array, indexes) => {
                let before = self.depth;
                self.value(array)?;
                if let Expression::Item(item) = &**array {
                    // Notes counts as if the item were still being read.
                    self.depth = before + CALL_STACK + 2 + item.arguments.len() as u16;
                }
                for index in indexes {
                    self.value(index)?;
                }
                self.code.extend([op::INDEXED, indexes.len() as u8]);
                self.depth = before + 1;
                result.variable = true;
                result.reference = true;
            }
            Expression::Evaluate(evaluate) => {
                let before = self.depth;
                let formula = match &evaluate.formula {
                    Formula::Compiled(formula) => &formula[..],
                    Formula::Text(text) => {
                        self.typed(text, Type::String)?;
                        &[]
                    }
                };
                match &evaluate.document {
                    None => self.put(op::MISSING, None, 1),
                    Some(Expression::Group(_) | Expression::Evaluate(_)) => {
                        return Err("this is no document".into())
                    }
                    Some(document) => match as_item(document) {
                        Some(item) => self.item(item, Some((ANY_OBJECT, 0)))?,
                        None => drop(self.object(document)?),
                    },
                }
                let symbol = self.declarations.add_formula(formula);
                self.put(op::EVALUATE, Some(symbol), 1);
                // Notes does not count that the arguments are gone.
                self.left += self.depth - before - 1;
                self.depth = before + 1;
            }
            Expression::Execute(script) => {
                self.typed(script, Type::String)?;
                self.put(op::EXECUTE, None, 0);
            }
            Expression::Is(left, right) => {
                self.side_of_is(left)?;
                self.side_of_is(right)?;
                self.put(op::IS, None, -1);
            }
            Expression::IsA(object, class) => {
                if matches!(
                    **object,
                    Expression::Group(_) | Expression::Me(_) | Expression::New(..)
                ) {
                    return Err("IsA needs an object in a variable or from a member".into());
                }
                match &**object {
                    Expression::Whole(variable) => self.load_from(variable)?,
                    object => self.side_of_is(object)?,
                }
                match &**class {
                    Expression::Nothing => {
                        self.object(class)?;
                        self.convert(Type::String);
                    }
                    // Notes does not convert these.
                    Expression::Element(..) => drop(self.any_value(class)?),
                    Expression::Group(inner)
                        if fold(inner)?.is_none()
                            && !matches!(&**inner, Expression::Variable(v) if v.owner.is_none())
                            && self.type_of(inner)? != Type::String =>
                    {
                        return Err("IsA cannot be compiled with parentheses here yet".into());
                    }
                    _ => drop(self.converted_once(class, Type::String)?),
                }
                self.declarations.need_version((3, 1));
                self.put(op::IS_A, None, -1);
            }
        }
        Ok(result)
    }

    /// Writes an object, `Nothing` or a variant that can have an object, and
    /// returns its type. There is none for `Nothing`.
    fn object(&mut self, expression: &Expression) -> Result<Option<Type>> {
        let type_ = match expression {
            Expression::Nothing => None,
            Expression::New(type_ @ Type::Own(class), arguments) => {
                let before = self.depth;
                let symbol = self.declarations.own_class(*class);
                self.put(op::NEW_OWN, Some(symbol), CALL_STACK as i16 + 1);
                let members = &self.classes[usize::from(*class)].members;
                let new = members.iter().find(|member| member.name == "NEW");
                let parameters = match new.map(|member| &member.kind) {
                    Some(MemberKind::Method {
                        parameters: Some(parameters),
                        ..
                    }) => parameters,
                    _ => return Err("the class has no New".into()),
                };
                self.check_by_value("New", arguments, parameters)?;
                self.arguments("New", arguments, parameters)?;
                self.code.push(op::DO_CALL);
                self.depth = before + 1;
                return Ok(Some(*type_));
            }
            Expression::New(type_, arguments) => {
                let Type::Object(class) = type_ else {
                    return Err("this is no class".into());
                };
                let (_, parameters) = classes::class(*class).new.ok_or("the class has no New")?;
                let before = self.depth;
                let symbol = self.declarations.class(self.names, *class);
                self.put(op::NEW, Some(symbol), CALL_STACK as i16 + 2);
                self.member_arguments(arguments, parameters)?;
                self.code.push(op::DO_NEW);
                self.depth = before + 1;
                return Ok(Some(*type_));
            }
            Expression::Bind(class, name) => {
                self.typed(name, Type::String)?;
                let symbol = self.declarations.class(self.names, *class);
                self.put(op::BIND, Some(symbol), 0);
                return Ok(Some(Type::Object(*class)));
            }
            Expression::Variable(_)
            | Expression::Me(_)
            | Expression::Use(_)
            | Expression::Call(..)
            | Expression::Member(_)
            | Expression::Item(_)
            | Expression::Evaluate(_)
            | Expression::Element(..) => Some(self.type_of(expression)?),
            Expression::Indexed(..) => Some(Type::Variant),
            _ => return Err("this is no object, or cannot be compiled as one yet".into()),
        };
        if type_.is_some_and(|type_| type_ != Type::Variant && !type_.is_object()) {
            return Err("this is no object".into());
        }
        self.any_value(expression)?;
        Ok(type_)
    }

    /// Writes an object for `Is` or `IsA`.
    fn side_of_is(&mut self, side: &Expression) -> Result<()> {
        if matches!(side, Expression::Evaluate(_)) {
            return Err(NO_OBJECT.into());
        }
        if is_of_base(side) {
            return Err("a value of the base class cannot be compared here".into());
        }
        match as_item(side) {
            Some(item) => self.item(item, None),
            None => self.object(side).map(drop),
        }
    }

    /// Writes the object whose member follows.
    fn owner(&mut self, object: &Expression) -> Result<()> {
        match object {
            Expression::Variable(variable)
                if variable.indexes.is_empty()
                    && !matches!(variable.storage, Storage::Element(_)) =>
            {
                let symbol = self.symbol(variable.symbol);
                if let Some(owner) = &variable.owner {
                    if is_of_base(owner) {
                        // Notes looks for a method with this name instead.
                        return Err("a variable of this object has no members here".into());
                    }
                    self.member_owner(owner)?;
                    self.put(op::OBJECT_OF_OBJECT, Some(symbol), 0);
                    return Ok(());
                }
                let instruction = match variable.type_ {
                    Type::Variant => op::OBJECT_OF_VARIANT,
                    _ => op::OBJECT,
                };
                self.put(instruction, Some(symbol), 1);
            }
            Expression::Item(item) if !item.is_indexed => {
                let before = self.depth;
                self.owner(&item.object)?;
                self.put(op::OBJECT_OF_ITEM, Some(self.late[item.symbol]), 0);
                self.depth = before + 1;
            }
            _ => drop(self.any_value(object)?),
        }
        Ok(())
    }

    /// The object is an address if it is an element of an array, and the class
    /// of the member is known.
    fn member_owner(&mut self, object: &Expression) -> Result<()> {
        match object {
            Expression::Variable(target) if !target.indexes.is_empty() => {
                match self.begins_in_with(object) {
                    true => self.load(target),
                    false => self.address(target),
                }
            }
            _ => self.owner(object),
        }
    }

    /// Whether the first object is that of `With`.
    fn begins_in_with(&self, mut object: &Expression) -> bool {
        loop {
            object = match object {
                Expression::Variable(target) => match &target.owner {
                    Some(owner) => owner,
                    None => return self.withs.contains(&target.symbol),
                },
                Expression::Member(access) => &access.object,
                Expression::Item(item) => &item.object,
                Expression::Indexed(array, _) => array,
                Expression::Use(use_) => match &use_.owner {
                    Owner::Object(object) => object,
                    _ => return false,
                },
                _ => return false,
            }
        }
    }

    /// Reads a property or calls a method. Returns the type of the result.
    fn access_member(&mut self, access: &Access) -> Result<Option<Type>> {
        let member = &classes::class(access.class).members[access.member];
        let result = member.result.type_();
        let before = self.depth;
        self.member_owner(&access.object)?;
        let symbol = self.late[access.symbol];
        if member.kind == classes::Kind::Method {
            let change = CALL_STACK + u16::from(result.is_some());
            self.put(op::METHOD, Some(symbol), change as i16);
            self.member_arguments(&access.arguments, member.parameters)?;
        } else {
            self.put(op::PROPERTY, Some(symbol), CALL_STACK as i16);
        }
        self.code.push(op::DO_CALL);
        self.depth = before + u16::from(result.is_some());
        Ok(result)
    }

    /// The positions of a method, or of both parts of a property.
    fn use_symbols(&self, use_: &Use) -> Result<(u16, u16)> {
        let member = self.member(use_.class, use_.member);
        let symbol = self.symbol(Symbol::Member(use_.class, use_.member));
        if symbol == 0 {
            return Err("this member cannot be compiled yet".into());
        }
        Ok(match &member.kind {
            MemberKind::Property(_) if self.classes[usize::from(use_.class)].is_linked => {
                (symbol, self.declarations.imported_set(symbol))
            }
            MemberKind::Property(property) => (symbol, property.places[1].1),
            _ => (symbol, 0),
        })
    }

    /// Calls a method of an own class, or reads or sets a property. Returns the
    /// type of the result.
    fn use_member(&mut self, use_: &Use, action: Action) -> Result<Option<Type>> {
        let member = self.member(use_.class, use_.member);
        let name = member.name.clone();
        let set = matches!(action, Action::Let(_) | Action::Set(_));
        let (result, parameters) = match &member.kind {
            MemberKind::Method { result, parameters } => (*result, parameters.clone()),
            MemberKind::Property(property) => (
                property.type_,
                property.parameters[usize::from(set)].clone(),
            ),
            MemberKind::Variable { .. } => return Err(format!("{name} cannot be called")),
        };
        let is_property = matches!(member.kind, MemberKind::Property(_));
        let parameters = parameters.ok_or_else(|| match set {
            true => format!("{name} cannot be set"),
            false => format!("{name} has no value"),
        })?;
        let (get_symbol, set_symbol) = self.use_symbols(use_)?;
        let symbol = if set { set_symbol } else { get_symbol };
        let before = self.depth;
        let instruction = match &use_.owner {
            Owner::Me => op::OWN_METHOD,
            Owner::Base => op::BASE_METHOD,
            Owner::Object(object) => {
                self.member_owner(object)?;
                match (is_property, set) {
                    (false, _) => op::METHOD,
                    (true, false) => op::PROPERTY,
                    (true, true) => op::SET_PROPERTY,
                }
            }
        };
        // The object is not counted.
        self.depth = before;
        self.put(instruction, Some(symbol), CALL_STACK as i16);
        if result.is_some() && !set {
            self.change_stack(1);
        }
        self.pass(&name, &use_.arguments, (parameters, result), action)?;
        if set {
            if let (true, Some(type_), Action::Let(_)) = (begins_with_base(use_), result, action) {
                if type_ != Type::Variant {
                    self.convert(type_);
                }
            }
            self.depth = before;
            return Ok(None);
        }
        self.depth = before + u16::from(result.is_some());
        Ok(result)
    }

    /// Sets a property of the script that is in no class.
    fn put_property(&mut self, name: &str, arguments: &[Expression], action: Action) -> Result<()> {
        let signature = self.signatures.get(&property_set(name));
        let signature = signature.ok_or_else(|| format!("{name} cannot be set"))?;
        let (symbol, result) = (self.symbol(signature.symbol), signature.result);
        let symbol = match signature.symbol {
            // One of a library is found through the other part.
            Symbol::Late(_) => self.declarations.imported_set(symbol),
            _ => symbol,
        };
        let parameters = signature.parameters.clone();
        let before = self.depth;
        self.put(op::CALL, Some(symbol), CALL_STACK as i16);
        self.pass(name, arguments, (parameters, result), action)?;
        self.depth = before;
        Ok(())
    }

    /// Writes the arguments of a method or a property, the value in front if it
    /// is set, and the call itself.
    fn pass(
        &mut self,
        name: &str,
        own: &[Expression],
        (mut parameters, result): (Vec<Parameter>, Option<Type>),
        action: Action,
    ) -> Result<()> {
        self.check_by_value(name, own, &parameters)?;
        let mut arguments = Vec::new();
        if let (Action::Let(value) | Action::Set(value), Some(type_)) = (action, result) {
            let is_set = matches!(action, Action::Set(_));
            if is_set && type_ != Type::Variant && matches!(value, Expression::Evaluate(_)) {
                return Err(NO_OBJECT.into());
            }
            let is_nothing = matches!(value, Expression::Nothing);
            if type_ != Type::Variant && is_set != type_.is_object() || is_nothing && !is_set {
                return Err(format!("{name} cannot be set like this"));
            }
            if matches!(value, Expression::New(..)) && !own.is_empty() {
                // Notes forgets the parameters.
                return Err(format!("{name} with parameters cannot be set to New"));
            }
            arguments.push(value.clone());
            parameters.insert(
                0,
                Parameter {
                    type_,
                    shape: Shape::Single,
                    by_value: true,
                },
            );
        }
        arguments.extend(own.iter().cloned());
        let first = match action {
            Action::Call => First::Argument,
            Action::Let(_) => First::Value,
            Action::Set(_) => First::Object,
        };
        self.all_arguments(name, &arguments, &parameters, first, 0)?;
        self.code.push(match action {
            Action::Call => op::DO_CALL,
            Action::Let(_) => op::DO_SET,
            Action::Set(_) => op::DO_SET_OBJECT,
        });
        Ok(())
    }

    fn member_arguments(&mut self, arguments: &[Expression], parameters: &[Slot]) -> Result<()> {
        if arguments.len() > parameters.len() {
            return Err("there are too many arguments".into());
        }
        let mut class = 0;
        for (index, &parameter) in parameters.iter().enumerate() {
            class = self.last_class(parameter.type_(), class);
            match arguments.get(index) {
                Some(argument) if !matches!(argument, Expression::Missing) => {
                    self.member_argument(argument, parameter, class)?;
                }
                _ if parameter.is_optional() && parameter.class.is_some() => {
                    self.put(op::MISSING_OBJECT, Some(class), 1);
                }
                _ if parameter.is_optional() => {
                    let type_ = match parameter.type_() {
                        Some(Type::Variant) | None => 0,
                        Some(type_) => type_.code(),
                    };
                    self.put(op::MISSING_ARGUMENT, None, 1);
                    self.code.push(type_);
                }
                _ => return Err("an argument is missing".into()),
            }
        }
        Ok(())
    }

    /// Writes an argument of an item or of a member that is only known while
    /// the script runs. An object can also stand in parentheses here.
    fn any_argument(&mut self, argument: &Expression) -> Result<()> {
        if let (Expression::Group(_), None) = (argument, as_item(argument)) {
            if self.type_of(argument)?.is_object() {
                return self.object(without_group(argument)).map(drop);
            }
        }
        self.member_argument(argument, VARIANT, 0)
    }

    fn member_argument(
        &mut self,
        argument: &Expression,
        parameter: Slot,
        class: u16,
    ) -> Result<()> {
        let type_ = parameter.type_().ok_or(NO_TYPE)?;
        if let Some(item) = as_item(argument) {
            let is_group = matches!(argument, Expression::Group(_));
            return self.item_argument(item, parameter, is_group, class);
        }
        if let Expression::Whole(variable) = argument {
            if type_ != Type::Variant || parameter.is_by_value() {
                return Err(WHOLE.into());
            }
            return self.address_of(variable);
        }
        if !parameter.is_by_value() && is_item_element(argument) {
            return self.refer(argument, type_);
        }
        if let (Expression::Group(_), false) = (argument, parameter.is_by_value()) {
            if self.type_of(argument)?.is_object() {
                return Err("an object cannot be passed in parentheses here".into());
            }
        }
        match (type_, argument) {
            (Type::Object(_), Expression::Variable(variable)) if variable.type_ == type_ => {
                match parameter.is_by_value() {
                    true => self.load(variable)?,
                    false => self.refer_to(variable)?,
                }
            }
            (Type::Object(_), Expression::Variable(variable))
                if is_other_object(variable.type_, type_)
                    || variable.type_ == Type::Variant && parameter.is_by_value() =>
            {
                match parameter.is_by_value() {
                    true => self.load(variable)?,
                    false => self.address(variable)?,
                }
                let is_plain = match variable.type_ {
                    Type::Variant => parameter.is_optional() || !variable.indexes.is_empty(),
                    _ => parameter.is_by_value() && matches!(variable.storage, Storage::Element(_)),
                };
                if !is_plain {
                    self.reference(type_);
                }
            }
            (
                Type::Object(_),
                Expression::Nothing
                | Expression::Member(_)
                | Expression::Call(..)
                | Expression::Use(_),
            ) => match self.object(argument)? {
                Some(found)
                    if is_other_object(found, type_)
                        || found == Type::Variant && parameter.is_by_value() =>
                {
                    if found != Type::Variant || !parameter.is_optional() {
                        self.reference(type_);
                    }
                }
                Some(found) if found != type_ => {
                    return Err("the argument is another object".into())
                }
                _ => {}
            },
            (Type::Object(_), Expression::Indexed(..)) if parameter.is_by_value() => {
                self.any_value(argument)?;
                if !parameter.is_optional() {
                    self.reference(type_);
                }
            }
            (Type::Object(_), Expression::Element(..)) if parameter.is_by_value() => {
                self.value(argument)?;
            }
            (Type::Object(_), Expression::Element(variable, indexes)) => {
                self.element_reference(variable, indexes, type_)?;
            }
            (Type::Object(_), _) => return Err("this argument cannot be compiled yet".into()),
            (Type::Variant, Expression::Nothing) => drop(self.any_value(argument)?),
            (Type::Variant, Expression::Missing) => {
                self.put(op::MISSING_ARGUMENT, None, 1);
                self.code.push(0);
            }
            (Type::String, _) if parameter.is_any_text() => drop(self.any_value(argument)?),
            (Type::Variant, _) if parameter.is_by_value() && parameter.is_optional() => {
                self.any_value(argument)?;
            }
            (Type::Variant, _) if parameter.is_by_value() => self.content(argument)?,
            (Type::Variant, Expression::Element(variable, indexes)) => {
                self.element_reference(variable, indexes, type_)?;
            }
            (Type::Variant, Expression::Variable(variable)) => {
                self.refer_as_variant(variable)?;
            }
            (Type::Variant, Expression::Group(_)) if !parameter.is_optional() => {
                self.content(argument)?;
            }
            (Type::Variant, _) => drop(self.any_value(argument)?),
            (_, Expression::Element(variable, indexes)) if !parameter.is_by_value() => {
                self.element_reference(variable, indexes, type_)?;
            }
            (_, Expression::Variable(variable)) if !parameter.is_by_value() => {
                if variable.type_ != type_ {
                    return Err("a parameter is a reference with another type".into());
                }
                self.refer_to(variable)?;
            }
            (_, Expression::Member(_) | Expression::Indexed(..))
                if !parameter.is_by_value() && type_ != self.type_of(argument)? =>
            {
                return Err("a parameter is a reference with another type".into());
            }
            _ => drop(self.converted(argument, type_)?),
        }
        Ok(())
    }

    /// Writes the value of an item. Where a type is given, for example for the
    /// argument of a method, its number and the position of its class follow.
    fn item(&mut self, item: &Item, wanted: Option<(u16, u16)>) -> Result<()> {
        let before = self.depth;
        if is_of_base(&item.object) {
            return Err("this member of a value of the base class cannot be compiled yet".into());
        }
        self.owner(&item.object)?;
        let symbol = self.late[item.symbol];
        let instruction = match (!item.is_indexed, wanted) {
            (true, None) => op::ITEM,
            (true, Some(_)) => op::ITEM_AS,
            (false, _) => op::INDEXED_ITEM,
        };
        self.put(instruction, Some(symbol), CALL_STACK as i16 + 1);
        for argument in &item.arguments {
            self.any_argument(argument)?;
        }
        match wanted {
            Some(_) if !item.is_indexed => {}
            Some(_) => self.code.push(op::DO_ITEM_AS),
            None if !item.is_indexed => {}
            None => self.code.push(op::DO_ITEM),
        }
        if let Some((number, class)) = wanted {
            object::put(&mut self.code, number);
            object::put(&mut self.code, class);
        }
        self.depth = before + 1;
        Ok(())
    }

    /// Writes the value of an item for an argument, and converts it.
    fn item_as(&mut self, item: &Item, number: u16, type_: Option<Type>) -> Result<()> {
        self.item(item, Some((number, 0)))?;
        match type_ {
            Some(Type::Variant) => self.code.push(op::CONTENT),
            Some(type_) => self.convert(type_),
            None => {}
        }
        Ok(())
    }

    /// Writes a value of a type for a statement of the language.
    fn typed(&mut self, expression: &Expression, type_: Type) -> Result<()> {
        match as_item(expression) {
            Some(item) => self.item_as(item, type_.number() | BY_VALUE, Some(type_)),
            None => self.converted(expression, type_).map(drop),
        }
    }

    /// Writes an item as the argument of a procedure or method. Behind an
    /// object, the class of this object is also there for the next items.
    fn item_argument(
        &mut self,
        item: &Item,
        parameter: Slot,
        is_group: bool,
        class: u16,
    ) -> Result<()> {
        let type_ = parameter.type_().ok_or(NO_TYPE)?;
        if let Type::Object(_) = type_ {
            if is_group {
                return Err("an object cannot be passed in parentheses here".into());
            }
            self.item(item, Some((parameter.number, class)))?;
            if parameter.is_by_value() && !parameter.is_optional() {
                self.reference(type_);
            }
            return Ok(());
        }
        if parameter.is_any_text() {
            // Without the number of a string.
            let number = parameter.number & !Type::String.number();
            return self.item(item, Some((number, class)));
        }
        let by_value = parameter.is_by_value() || is_group;
        let number = parameter.number | if by_value { BY_VALUE } else { 0 };
        self.item(item, Some((number, class)))?;
        match type_ {
            _ if !by_value => {}
            Type::Variant if parameter.is_optional() => {}
            Type::Variant => self.code.push(op::CONTENT),
            _ => self.convert(type_),
        }
        Ok(())
    }

    /// The position of the class of a parameter, or that of the last one.
    fn last_class(&mut self, type_: Option<Type>, last: u16) -> u16 {
        match type_ {
            Some(Type::Object(class)) => self.declarations.class(self.names, class),
            Some(Type::Own(class)) => self.declarations.own_class(class),
            _ => last,
        }
    }

    /// Writes a reference to an element of the array that is in an item.
    fn refer(&mut self, element: &Expression, type_: Type) -> Result<()> {
        self.any_value(element)?;
        self.reference(type_);
        Ok(())
    }

    /// Writes a reference to a variable for a variant.
    fn refer_as_variant(&mut self, target: &Target) -> Result<()> {
        if let Type::Record(_) = target.type_ {
            return Err("the values of a Type cannot be used here".into());
        }
        self.refer_to_part(target)
    }

    fn refer_to_part(&mut self, target: &Target) -> Result<()> {
        self.address(target)?;
        if matches!(target.storage, Storage::Element(_)) {
            self.reference(Type::Variant);
        }
        Ok(())
    }

    fn reference(&mut self, type_: Type) {
        if let Type::Object(class) = type_ {
            let class = self.declarations.class(self.names, class);
            self.code.extend([op::OBJECT_REFERENCE, 0x23, 0]);
            object::put(&mut self.code, class);
        } else if let Type::Own(class) | Type::Record(class) = type_ {
            let kind = if matches!(type_, Type::Own(_)) {
                0x22
            } else {
                0x21
            };
            let class = self.declarations.own_class(class);
            self.code.extend([op::OBJECT_REFERENCE, kind, 0]);
            object::put(&mut self.code, class);
        } else {
            self.code.extend([op::REFERENCE, type_.code(), 0]);
        }
    }

    fn element_reference(
        &mut self,
        variable: &Target,
        indexes: &[Expression],
        type_: Type,
    ) -> Result<()> {
        self.element(op::ELEMENT_ADDRESS, variable, indexes)?;
        self.code.push(0);
        self.reference(type_);
        Ok(())
    }

    fn element(
        &mut self,
        instruction: u8,
        variable: &Target,
        indexes: &[Expression],
    ) -> Result<()> {
        let before = self.depth;
        match &variable.owner {
            Some(owner) => self.member_owner(owner)?,
            None if variable.storage == Storage::Member => self.code.push(op::ME),
            None => {}
        }
        for index in indexes {
            self.value(index)?;
        }
        let symbol = self.symbol(variable.symbol);
        self.put(instruction, Some(symbol), 0);
        self.code.push(indexes.len() as u8);
        self.depth = before;
        self.change_stack(1);
        Ok(())
    }

    /// The argument of a function of the language.
    fn argument(&mut self, argument: &Expression, pass: Pass, flags: u16) -> Result<()> {
        if pass == Pass::Characters {
            if let Expression::Group(_) = argument {
                return Err("a value in parentheses cannot be used here".into());
            }
            return match as_item(argument) {
                Some(item) => self.item_as(item, 0x100, None),
                None => self.argument(argument, Pass::Address, flags),
            };
        }
        if let (Some(item), false) = (as_item(argument), pass == Pass::Plain) {
            let is_group = matches!(argument, Expression::Group(_));
            return self.item_for(item, pass, flags, is_group);
        }
        if let Expression::Element(variable, indexes) = argument {
            if let Pass::Reference | Pass::Address = pass {
                return self.element_reference(variable, indexes, Type::Variant);
            }
        }
        if let Expression::Whole(variable) = argument {
            match pass {
                Pass::Reference => self.address_of(variable)?,
                Pass::Array if variable.shape != Shape::List => self.load_from(variable)?,
                _ => return Err(WHOLE.into()),
            }
            return Ok(());
        }
        if let (Pass::Address, Expression::Variable(target)) = (pass, argument) {
            if let Type::Record(_) = target.type_ {
                return self.refer_to_part(target);
            }
        }
        if matches!(argument, Expression::Group(_)) || pass == Pass::Address {
            self.type_of_value(argument)?;
        }
        match (pass, argument) {
            (Pass::Reference | Pass::Address, _) if is_item_element(argument) => {
                self.refer(argument, Type::Variant)?;
            }
            (Pass::Reference | Pass::Address, Expression::Variable(variable)) => {
                self.refer_as_variant(variable)?;
            }
            (Pass::Address, Expression::Group(_))
                if !matches!(self.type_of(argument)?, Type::String | Type::Variant) =>
            {
                return Err("a number in parentheses has no length".into());
            }
            (
                Pass::Reference,
                Expression::Call(..)
                | Expression::Use(_)
                | Expression::Member(_)
                | Expression::Indexed(..),
            ) => drop(self.any_value(argument)?),
            (Pass::Plain | Pass::Address | Pass::Characters, _) => drop(self.value(argument)?),
            (Pass::Reference, _) => self.content(argument)?,
            (Pass::Date, _) => {
                self.type_of_value(argument)?;
                self.content(argument)?;
            }
            (Pass::As(type_), _) => {
                self.converted(argument, type_)?;
            }
            (Pass::Text, _) => {
                self.value(argument)?;
                self.convert(Type::Variant);
            }
            (Pass::Message | Pass::Title, _) => {
                match pass {
                    Pass::Message => {
                        self.type_of_value(argument)?;
                        self.content(argument)?;
                    }
                    _ => drop(self.value(argument)?),
                }
                self.convert(Type::String);
            }
            (Pass::Array, _) => {
                let value = matches!(
                    argument,
                    Expression::Variable(_)
                        | Expression::Call(..)
                        | Expression::Use(_)
                        | Expression::Member(_)
                        | Expression::Element(..)
                );
                if !value || self.value(argument)?.type_ != Type::Variant {
                    return Err("this is not an array".into());
                }
            }
        }
        Ok(())
    }

    /// Writes an item as the argument of a function of the language.
    fn item_for(&mut self, item: &Item, pass: Pass, flags: u16, is_group: bool) -> Result<()> {
        let (number, type_) = match pass {
            Pass::Reference if is_group => (BY_VALUE, Type::Variant),
            Pass::Reference | Pass::Plain => return self.item_as(item, 0, None),
            Pass::Address | Pass::Characters => return self.item_as(item, 8, None),
            Pass::Array if is_group => return Err("this is not an array".into()),
            Pass::Array => return self.item_as(item, 0x2800, None),
            Pass::Text => {
                self.item(item, Some((0x20 | BY_VALUE, 0)))?;
                self.convert(Type::Variant);
                return Ok(());
            }
            Pass::Message | Pass::Title => {
                self.item_as(item, BY_VALUE, Some(Type::Variant))?;
                self.convert(Type::String);
                return Ok(());
            }
            Pass::Date => (BY_VALUE, Type::Variant),
            Pass::As(type_) => (type_.number() | BY_VALUE, type_),
        };
        self.item_as(item, number | flags, Some(type_))
    }

    /// Writes a value. A variant that could be a reference is replaced with
    /// what it refers to.
    fn content(&mut self, expression: &Expression) -> Result<()> {
        let pushed = self.any_value(expression)?;
        if pushed.reference && pushed.type_ == Type::Variant {
            self.code.push(op::CONTENT);
        }
        Ok(())
    }

    /// Calls a procedure of the script and returns the type of its result.
    fn call(&mut self, name: &str, arguments: &[Expression]) -> Result<Option<Type>> {
        let signature = self
            .signatures
            .get(name)
            .ok_or_else(|| format!("{name} is not known"))?;
        let (symbol, result) = (self.symbol(signature.symbol), signature.result);
        let parameters = signature.parameters.clone();
        let before = self.depth;
        self.put(op::CALL, Some(symbol), CALL_STACK as i16);
        if result.is_some() {
            self.change_stack(1);
        }
        self.check_by_value(name, arguments, &parameters)?;
        match self.externals.get(name).cloned() {
            Some(numbers) => self.external_arguments(name, arguments, &parameters, &numbers)?,
            None => self.arguments(name, arguments, &parameters)?,
        }
        self.code.push(op::DO_CALL);
        self.depth = before + u16::from(result.is_some());
        Ok(result)
    }

    /// Writes the arguments of a function of another library.
    fn external_arguments(
        &mut self,
        name: &str,
        arguments: &[Expression],
        parameters: &[Parameter],
        numbers: &[u16],
    ) -> Result<()> {
        let needed = numbers.iter().filter(|&number| number & OPTIONAL == 0);
        if arguments.len() > parameters.len() || arguments.len() < needed.count() {
            return Err(format!("{name} has another number of parameters"));
        }
        let mut class = 0;
        for (index, parameter) in parameters.iter().enumerate() {
            let number = numbers[index];
            let argument = match arguments.get(index) {
                None | Some(Expression::Missing) if number & OPTIONAL != 0 => {
                    self.put(op::MISSING_ARGUMENT, None, 1);
                    self.code.push(parameter.type_.code());
                    continue;
                }
                Some(argument) => argument,
                None => return Err("an argument is missing".into()),
            };
            let is_text = parameter.type_ == Type::String && parameter.shape == Shape::Single;
            let is_runtime = Runtime::find(name).is_some();
            if parameter.by_value && is_text && !is_runtime {
                self.external_text(argument, number)?;
            } else if number == Type::String.number() && self.is_variant_value(argument)? {
                // Notes passes the variant itself.
                self.value(argument)?;
            } else if number == ANY {
                self.any_reference(name, argument, *parameter)?;
            } else {
                let parameter = std::slice::from_ref(parameter);
                let argument = std::slice::from_ref(argument);
                self.all_arguments(name, argument, parameter, First::Argument, class)?;
            }
            class = self.last_class(Some(parameter.type_), class);
        }
        Ok(())
    }

    /// Whether an argument is the variant result of a calculation or call.
    fn is_variant_value(&self, argument: &Expression) -> Result<bool> {
        let is_place = as_item(argument).is_some()
            || matches!(
                argument,
                Expression::Variable(_) | Expression::Element(..) | Expression::Whole(_)
            );
        Ok(!is_place && self.type_of(argument)? == Type::Variant)
    }

    /// Writes a text by value. The function can change a variable, and so gets
    /// its address.
    fn external_text(&mut self, argument: &Expression, number: u16) -> Result<()> {
        let converts = number != LMBCS | BY_VALUE;
        if let Some(item) = as_item(argument) {
            // Without the number of a string.
            let wanted = match converts {
                true => number,
                false => number & !Type::String.number(),
            };
            self.item(item, Some((wanted, 0)))?;
            if converts {
                self.convert(Type::String);
            }
            return Ok(());
        }
        let type_ = self.type_of_value(argument)?;
        match argument {
            Expression::Variable(target) if target.indexes.is_empty() => {
                self.address_of_value(target)?;
                if converts && !matches!(type_, Type::String | Type::Variant) {
                    self.convert(Type::String);
                    if comes_from_object(argument) {
                        self.convert(Type::String);
                    }
                }
            }
            Expression::Element(..) if converts => {
                self.value(argument)?;
                self.convert(Type::String);
            }
            _ if !converts || type_ == Type::Variant => drop(self.value(argument)?),
            _ => drop(self.converted(argument, Type::String)?),
        }
        Ok(())
    }

    /// Writes a value for a reference `As Any`.
    fn any_reference(
        &mut self,
        name: &str,
        argument: &Expression,
        parameter: Parameter,
    ) -> Result<()> {
        if let Some(item) = as_item(argument) {
            return self.item(item, Some((ANY_ITEM, 0)));
        }
        match argument {
            Expression::Variable(target) if matches!(target.type_, Type::Record(_)) => {
                self.address(target)
            }
            Expression::Group(inner) if matches!(self.type_of(inner)?, Type::Record(_)) => {
                match without_group(inner) {
                    Expression::Variable(target) => self.load(target),
                    _ => Err("this value of a Type cannot be used here".into()),
                }
            }
            Expression::Group(_) if self.type_of_value(argument)? == Type::Variant => {
                self.value(argument).map(drop)
            }
            _ => self.arguments(
                name,
                std::slice::from_ref(argument),
                std::slice::from_ref(&parameter),
            ),
        }
    }

    /// Notes has no own objects in a parameter by value, but in the value of a
    /// property.
    fn check_by_value(
        &self,
        name: &str,
        arguments: &[Expression],
        parameters: &[Parameter],
    ) -> Result<()> {
        for (argument, parameter) in arguments.iter().zip(parameters) {
            let is_value = parameter.by_value && parameter.type_ == Type::Variant;
            let is_variable = matches!(
                argument,
                Expression::Variable(_) | Expression::Use(_) | Expression::Call(..)
            );
            if is_value && is_variable && !is_of_base(argument) {
                if let Type::Own(_) = self.type_of(argument)? {
                    return Err(format!("{name} cannot take an object by value"));
                }
            }
        }
        Ok(())
    }

    /// Writes the arguments of a procedure or of a method.
    fn arguments(
        &mut self,
        name: &str,
        arguments: &[Expression],
        parameters: &[Parameter],
    ) -> Result<()> {
        self.all_arguments(name, arguments, parameters, First::Argument, 0)
    }

    /// Writes arguments, of which the first can be the value of a property.
    fn all_arguments(
        &mut self,
        name: &str,
        arguments: &[Expression],
        parameters: &[Parameter],
        first: First,
        mut class: u16,
    ) -> Result<()> {
        if parameters.len() != arguments.len() {
            return Err(format!("{name} has another number of parameters"));
        }
        for (index, (argument, &parameter)) in arguments.iter().zip(parameters).enumerate() {
            let Parameter {
                type_,
                shape,
                by_value,
            } = parameter;
            class = self.last_class(Some(type_), class);
            if let Expression::Whole(variable) = argument {
                let same = shape.is_like(variable.shape) && type_ == variable.type_;
                let variant = shape == Shape::Single && type_ == Type::Variant;
                if variant && index == 0 && first == First::Value {
                    self.load_from(variable)?;
                    continue;
                }
                let variant = variant && !by_value;
                if !same && !variant {
                    return Err(format!("a parameter of {name} is no such array or list"));
                }
                self.address_of(variable)?;
                continue;
            }
            if shape != Shape::Single {
                return Err(format!("a parameter of {name} is an array or a list"));
            }
            let first = if index == 0 { first } else { First::Argument };
            // It is converted as in an assignment.
            if first == First::Value && as_item(argument).is_none() {
                self.converted_once(argument, type_)?;
                continue;
            }
            if first == First::Object && !matches!(type_, Type::Own(_)) {
                self.set_argument(argument, type_, class)?;
                continue;
            }
            if let (Type::Own(_), Some(item)) = (type_, as_item(argument)) {
                if let Expression::Group(_) = argument {
                    return Err("an object cannot be passed in parentheses here".into());
                }
                let number = type_.number() | if by_value { BY_VALUE } else { 0 };
                self.item(item, Some((number, class)))?;
                continue;
            }
            if let Type::Own(_) = type_ {
                self.own_argument(name, argument, parameter)?;
                continue;
            }
            if let Some(item) = as_item(argument) {
                let parameter = Slot {
                    number: type_.number() | if by_value { BY_VALUE } else { 0 },
                    class: match type_ {
                        Type::Object(class) => Some(class),
                        _ => None,
                    },
                };
                let is_group = matches!(argument, Expression::Group(_));
                self.item_argument(item, parameter, is_group, class)?;
                if first == First::Value && type_ == Type::Variant {
                    self.code.pop();
                }
                continue;
            }
            match argument {
                Expression::Indexed(..) if !by_value && is_item_element(argument) => {
                    self.refer(argument, type_)?;
                }
                Expression::Element(variable, indexes) if !by_value => {
                    self.element_reference(variable, indexes, type_)?;
                }
                Expression::Variable(variable)
                    if !by_value && is_other_object(variable.type_, type_) =>
                {
                    self.address(variable)?;
                    self.reference(type_);
                }
                Expression::Variable(variable) if !by_value => {
                    if variable.type_ != type_ && type_ != Type::Variant {
                        return Err(format!(
                            "a parameter of {name} is a reference with another type"
                        ));
                    }
                    match type_ {
                        Type::Variant => self.refer_as_variant(variable)?,
                        _ => self.refer_to(variable)?,
                    }
                    let is_value = !type_.is_object() && !matches!(type_, Type::Record(_));
                    if is_value && type_ != Type::Variant && is_of_base(argument) {
                        self.convert(type_);
                    }
                }
                Expression::Member(_) | Expression::Nothing | Expression::Me(_)
                    if !by_value && type_ == Type::Variant =>
                {
                    self.any_value(argument)?;
                }
                Expression::Nothing if type_.is_object() => {
                    self.any_value(argument)?;
                }
                Expression::Member(_) | Expression::Call(..) | Expression::Use(_)
                    if !by_value && is_other_object(self.type_of(argument)?, type_) =>
                {
                    self.any_value(argument)?;
                    self.reference(type_);
                }
                _ if !by_value
                    && (is_of_method(argument) || is_of_own_procedure(argument))
                    && type_ != self.type_of(argument)? =>
                {
                    self.converted(argument, type_)?;
                }
                Expression::Member(_) | Expression::Indexed(..)
                    if !by_value && type_ != self.type_of(argument)? =>
                {
                    return Err(format!(
                        "a parameter of {name} is a reference with another type"
                    ));
                }
                Expression::Member(_) if type_.is_object() => {
                    self.any_value(argument)?;
                }
                Expression::Call(..) | Expression::Use(_)
                    if !by_value && self.type_of(argument)?.is_object() =>
                {
                    let object = self.type_of(argument)?;
                    if type_ != Type::Variant && type_ != object {
                        return Err(format!("a parameter of {name} is another object"));
                    }
                    self.any_value(argument)?;
                }
                Expression::Group(inner)
                    if !by_value && type_ == Type::Variant && self.type_of(inner)?.is_object() =>
                {
                    return Err("an object cannot be passed in parentheses".into());
                }
                _ if type_ == Type::Variant
                    && (by_value || matches!(argument, Expression::Group(_))) =>
                {
                    if let Type::Record(_) = self.type_of(argument)? {
                        return Err("the values of a Type cannot be used here".into());
                    }
                    self.content(argument)?;
                }
                _ => {
                    self.converted(argument, type_)?;
                }
            }
        }
        Ok(())
    }

    /// Writes an object for a parameter that has the type of an own class.
    /// Writes the object that `Set` stores in a property.
    fn set_argument(&mut self, argument: &Expression, type_: Type, class: u16) -> Result<()> {
        if type_ == Type::Variant {
            return match as_item(argument) {
                Some(item) => self.item(item, Some((BY_VALUE, 0))),
                None => self.object_or_null(argument).map(drop),
            };
        }
        if let Expression::Group(_) = argument {
            return Err("an object cannot be passed in parentheses here".into());
        }
        if let Some(item) = as_item(argument) {
            return self.item(item, Some((type_.number() | BY_VALUE, class)));
        }
        let found = self.object(argument)?;
        check_objects(self.classes, type_, found)?;
        if found.is_some_and(|found| is_other_object(found, type_)) {
            self.reference(type_);
        }
        Ok(())
    }

    fn own_argument(
        &mut self,
        name: &str,
        argument: &Expression,
        parameter: Parameter,
    ) -> Result<()> {
        let other = || format!("a parameter of {name} is another object");
        if let (Expression::Element(variable, indexes), false) = (argument, parameter.by_value) {
            return self.element_reference(variable, indexes, parameter.type_);
        }
        let found = match argument {
            Expression::Nothing => None,
            _ => Some(self.type_of(argument)?),
        };
        match (argument, parameter.by_value) {
            (Expression::Variable(target), false) => self.address(target)?,
            _ => drop(self.object(argument)?),
        }
        let is_element = matches!(argument, Expression::Variable(target)
            if matches!(target.storage, Storage::Element(_)));
        match (found, parameter.type_) {
            (Some(Type::Own(found)), Type::Own(wanted)) => {
                if !self.are_related(found, wanted) {
                    return Err(other());
                }
                let is_plain = matches!(argument, Expression::Me(_));
                if (found != wanted || is_element)
                    && !is_plain
                    && !(is_element && parameter.by_value)
                {
                    self.reference(parameter.type_);
                }
            }
            (None, _) => {}
            (Some(Type::Variant), _) if parameter.by_value => {}
            _ => return Err(other()),
        }
        Ok(())
    }

    /// The type of a value that is no object.
    fn type_of_value(&self, expression: &Expression) -> Result<Type> {
        match self.type_of(expression)? {
            Type::Record(_) => Err("the values of a Type cannot be used here".into()),
            type_ if type_.is_object() => Err("an object cannot be used here".into()),
            type_ => Ok(type_),
        }
    }

    fn type_of(&self, expression: &Expression) -> Result<Type> {
        if let Expression::Binary(binary) = expression {
            if let Some(type_) = binary.type_.get() {
                return Ok(type_);
            }
        }
        if let Expression::Named(value, _) = expression {
            return Ok(value.plain().type_());
        }
        if let Some(value) = fold(expression)? {
            return Ok(value.type_());
        }
        Ok(match expression {
            Expression::Constant(value) | Expression::Named(value, _) => value.type_(),
            Expression::Variable(variable) => variable.type_,
            Expression::Group(inner) => self.type_of(inner)?,
            Expression::Binary(binary) => {
                let left = self.type_of_value(&binary.left)?;
                let right = self.type_of_value(&binary.right)?;
                let type_ = binary.operator.rule(left, right).result;
                binary.type_.set(Some(type_));
                type_
            }
            Expression::Negate(inner) | Expression::Not(inner) => {
                let not = matches!(expression, Expression::Not(_));
                match self.type_of_value(inner)? {
                    type_ @ (Type::Integer | Type::Long | Type::Variant) => type_,
                    type_ @ (Type::Boolean | Type::Byte) if not => type_,
                    _ if not => Type::Long,
                    Type::Boolean | Type::Byte => Type::Integer,
                    Type::String => Type::Double,
                    type_ => type_,
                }
            }
            Expression::Convert(type_, inner) => {
                self.type_of_value(inner)?;
                *type_
            }
            Expression::Missing => return Err("an argument is missing".into()),
            Expression::Implied(_) => Type::Integer,
            // It is only valid where an object is.
            Expression::Nothing => Type::Object(u8::MAX),
            Expression::Bind(class, _) => Type::Object(*class),
            Expression::Member(access) => {
                let member = &classes::class(access.class).members[access.member];
                let type_ = member.result.type_();
                type_.ok_or_else(|| format!("{} has no value", member.name))?
            }
            Expression::Item(_) | Expression::Element(..) | Expression::Indexed(..) => {
                Type::Variant
            }
            Expression::Is(..) | Expression::IsA(..) => Type::Boolean,
            Expression::Evaluate(_) => Type::Variant,
            Expression::Execute(_) => Type::Integer,
            Expression::Whole(_) => return Err(WHOLE.into()),
            Expression::New(type_, _) => *type_,
            Expression::Me(class) => Type::Own(*class),
            Expression::Use(use_) => {
                let member = self.member(use_.class, use_.member);
                let type_ = match &member.kind {
                    MemberKind::Method { result, .. } => *result,
                    MemberKind::Property(property) => property.type_,
                    MemberKind::Variable { .. } => None,
                };
                type_.ok_or_else(|| format!("{} has no value", member.name))?
            }
            Expression::IsElement(_) => Type::Integer,
            Expression::ListTag(_) => Type::String,
            Expression::Builtin(_, _, Some(type_)) => *type_,
            Expression::Builtin(_, arguments, None) => {
                let argument = arguments.first().and_then(Option::as_ref);
                match self.type_of(argument.ok_or("an argument is missing")?)? {
                    Type::String => Type::Double,
                    Type::Boolean => Type::Integer,
                    type_ => type_,
                }
            }
            Expression::Call(name, _) => self
                .signatures
                .get(name)
                .and_then(|signature| signature.result)
                .ok_or_else(|| format!("{name} has no value"))?,
        })
    }
}

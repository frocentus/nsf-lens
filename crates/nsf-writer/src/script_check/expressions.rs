//! Reads expressions, names and arguments.

use std::rc::Rc;

use super::lexer::Kind;
use super::objects::{Object, Origin};
use super::scope::{
    Checker, ClassOf, Constant, Meaning, Named, Parameter, Procedure, Reported, Result, Role,
    Shape, Type, Variable,
};
use super::suggest::Need;
use super::words;
use crate::script_compiler::{class_constants, classes};

/// What a value is, as far as this matters where it is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// It is passed to procedures by reference, so the types have to be the same.
    Variable,
    /// A property that can be set.
    Property,
    /// A property that can only be read.
    ReadOnly,
    /// A name without the arguments that it needs.
    Procedure,
    /// The result of a method or function.
    Call,
    Other,
}

/// A procedure or method without its arguments.
#[derive(Debug, Clone)]
pub enum Callee {
    Own(Rc<Procedure>),
    Notes(&'static [classes::Slot]),
}

#[derive(Debug, Clone)]
pub struct Value {
    pub variable: Variable,
    pub source: Source,
    pub constant: Option<Constant>,
    /// What needs arguments that are not there.
    pub callee: Option<Callee>,
    /// The first token, and the one with the name.
    pub from: usize,
    pub name: usize,
    /// What else is known of an object, only for suggestions.
    pub origin: Option<Box<Origin>>,
}

impl Value {
    pub fn new(type_: Type, at: usize) -> Self {
        Self {
            variable: Variable::new(type_),
            source: Source::Other,
            constant: None,
            callee: None,
            from: at,
            name: at,
            origin: None,
        }
    }

    pub fn is_one(&self) -> bool {
        self.variable.shape == Shape::One
    }

    fn with(self, variable: Variable, source: Source) -> Self {
        Self {
            variable,
            source,
            constant: None,
            callee: None,
            ..self
        }
    }
}

const TOO_LARGE: &str = "this number is too large for the type";
const NO_NUMBER: &str = "this text is no number";

/// The operators from those that are applied last to the first ones.
const LEVELS: [&[&str]; 12] = [
    &["IMP"],
    &["EQV"],
    &["XOR"],
    &["OR"],
    &["AND"],
    &["="],
    &["&"],
    &["+", "-"],
    &["MOD"],
    &["\\"],
    &["*", "/"],
    &["^"],
];
const NOT: usize = 5;
const SIGN: usize = 8;

/// Each parenthesis counts for about ten.
const DEEPEST: usize = 500;

impl Checker<'_> {
    pub fn expression(&mut self) -> Result<Value> {
        let value = self.level(0);
        self.find_operator();
        value
    }

    fn operator(&self, level: usize) -> Option<&'static str> {
        let found = match self.kind() {
            Kind::Symbol(symbol) => *symbol,
            Kind::Word(word, None) => word,
            _ => return None,
        };
        if level == NOT {
            const COMPARISONS: [&str; 12] = [
                "=", "<>", "><", "<", ">", "<=", "=<", ">=", "=>", "LIKE", "IS", "ISA",
            ];
            return COMPARISONS.into_iter().find(|c| *c == found);
        }
        LEVELS[level].iter().copied().find(|o| *o == found)
    }

    fn level(&mut self, level: usize) -> Result<Value> {
        self.nested(|checker| checker.operation(level))
    }

    /// Reads something that can contain itself. What is too deep is not checked.
    pub fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth == DEEPEST {
            return Err(Reported);
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    fn operation(&mut self, level: usize) -> Result<Value> {
        let from = self.at;
        if level == LEVELS.len() {
            return self.signed();
        }
        if level == NOT && self.take_word("NOT") {
            let value = self.level(NOT)?;
            self.plain(&value);
            return Ok(Value::new(Type::Scalar, from));
        }
        let mut left = self.level(level + 1)?;
        while let Some(operator) = self.operator(level) {
            self.at += 1;
            // `a = Not b` and `a * -b` are possible.
            let right = match level >= NOT && self.word() == "NOT" {
                true => self.level(NOT)?,
                false => self.level(level + 1)?,
            };
            match operator {
                "IS" => {
                    for side in [&left, &right] {
                        self.has_result(side);
                        if side.is_one() && side.variable.type_.is_scalar() {
                            self.note(side.from, "'Is' compares objects only");
                        }
                    }
                }
                "ISA" => {
                    if left.is_one() && left.variable.type_.is_scalar() {
                        self.note(left.from, "this is no object");
                    }
                }
                _ => {
                    self.plain(&left);
                    self.plain(&right);
                    self.text_with_number(operator, &left, &right);
                }
            }
            left = Value::new(Type::Scalar, from);
        }
        Ok(left)
    }

    /// A text that is no number cannot be compared with a number or added to one.
    fn text_with_number(&mut self, operator: &str, left: &Value, right: &Value) {
        if matches!(operator, "&" | "LIKE") {
            return;
        }
        for (text, other) in [(left, right), (right, left)] {
            let is_no_number = matches!(&text.constant,
                Some(Constant::Text(text)) if is_no_number(text));
            let needs_number = match operator {
                "*" | "/" | "\\" | "MOD" | "^" => other.variable.type_ != Type::Unknown,
                _ => other.variable.type_.is_number(),
            };
            if is_no_number && needs_number && other.is_one() {
                self.note(text.name, NO_NUMBER);
                return;
            }
        }
    }

    /// An operator cannot be used with objects, arrays and lists.
    fn plain(&mut self, value: &Value) {
        self.has_result(value);
        if self.is_object(&value.variable.type_) && value.is_one() {
            self.note(value.name, "an object cannot be used with this operator");
        } else if !value.is_one() && value.source == Source::Variable {
            self.note(
                value.name,
                "an array or list cannot be used with an operator",
            );
        } else if value.variable.type_ == Type::Nothing {
            self.note(value.name, "Nothing can only be compared with 'Is'");
        }
    }

    fn signed(&mut self) -> Result<Value> {
        let from = self.at;
        if self.take("-") {
            let mut value = match self.word() == "NOT" {
                true => self.level(NOT)?,
                false => self.level(SIGN)?,
            };
            self.plain(&value);
            value.constant = match value.constant {
                Some(Constant::Number(number)) => Some(Constant::Number(-number)),
                _ => None,
            };
            value.from = from;
            value.source = Source::Other;
            if !value.variable.type_.is_number() {
                value.variable = Variable::new(Type::Scalar);
            }
            return Ok(value);
        }
        if self.take("+") {
            return self.level(SIGN);
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Value> {
        let from = self.at;
        match self.kind() {
            Kind::Number(number) => {
                self.at += 1;
                let mut value = Value::new(Type::Double, from);
                value.constant = number.map(Constant::Number);
                Ok(value)
            }
            Kind::Text(text) => {
                self.at += 1;
                let mut value = Value::new(Type::String, from);
                value.constant = Some(Constant::Text(text.clone()));
                Ok(value)
            }
            Kind::Symbol("(") => {
                self.at += 1;
                let value = self.expression()?;
                self.expect(")")?;
                Ok(Value {
                    from,
                    source: Source::Other,
                    ..value
                })
            }
            Kind::Symbol(".") => self.reference(),
            Kind::Word(word, _) => match word.as_str() {
                "NOTHING" => self.known(Type::Nothing),
                "NULL" => self.known(Type::Null),
                "TRUE" | "FALSE" => self.known(Type::Boolean),
                "PI" => self.known(Type::Double),
                "NEW" => {
                    self.at += 1;
                    self.new_object()
                }
                _ => self.reference(),
            },
            _ => self.missing("a value"),
        }
    }

    fn known(&mut self, type_: Type) -> Result<Value> {
        self.at += 1;
        Ok(Value::new(type_, self.at - 1))
    }

    /// The class and arguments after `New`.
    pub fn new_object(&mut self) -> Result<Value> {
        let from = self.at;
        let name = self.word();
        if name.is_empty() {
            return self.missing("the name of a class");
        }
        self.find_new();
        self.at += 1;
        if self.is("(") {
            self.find_call_of_new(self.at + 1, name);
        }
        let arguments = match self.is("(") {
            true => self.arguments()?,
            false => Vec::new(),
        };
        let mut value = Value::new(Type::Named(name.to_string()), from);
        value.source = Source::Call;
        match self.class_of(name) {
            ClassOf::Own(class) if class.is_record => {
                self.note(from, "this is a type and no class");
            }
            ClassOf::Own(_) => match self.member(name, "NEW") {
                Ok(Some(Named {
                    meaning: Meaning::Procedure(new),
                    ..
                })) => self.check_arguments(from, &new, &arguments),
                Ok(_) if !arguments.is_empty() => {
                    self.note(from, "Sub New of this class has no arguments");
                }
                _ => {}
            },
            ClassOf::Notes(class) => match class.new {
                Some((_, slots)) => self.check_slots(from, slots, &arguments),
                None => self.note(from, "objects of this class cannot be created with New"),
            },
            ClassOf::Opaque => {}
            ClassOf::Missing => self.unknown_class(from),
        }
        Ok(value)
    }

    pub fn unknown_class(&mut self, at: usize) {
        let message = match classes::find(self.word_at(at)) {
            Some(_) => "this class needs UseLSX \"*javacon\"",
            None => "there is no class or type with this name",
        };
        self.note(at, message);
    }

    /// A name with its members and arguments.
    pub fn reference(&mut self) -> Result<Value> {
        let from = self.at;
        let mut value;
        if self.is(".") {
            // Notes does not mind if there is no `With`.
            let (type_, object) = self.with.last().cloned().unwrap_or((Type::Unknown, None));
            value = Value::new(type_, from);
            value.set_origin(object, None);
        } else {
            let is_function = words::is_function(self.word());
            value = self.name()?;
            self.follow_name(&mut value);
            if !is_function {
                self.index_result(&mut value)?;
            }
        }
        value.from = from;
        while self.is(".") && !self.is_stopped() {
            self.at += 1;
            value = match self.search.is_some() {
                true => self.followed_member(value)?,
                false => self.member_of(value)?,
            };
            self.index_result(&mut value)?;
        }
        Ok(value)
    }

    /// The index of an element behind the arguments of a property or function:
    /// `item.Values(1)(0)`
    fn index_result(&mut self, value: &mut Value) -> Result<()> {
        let can_have = matches!(value.variable.type_, Type::Variant | Type::Unknown)
            && value.is_one()
            && value.source != Source::Variable;
        let is_behind = self.at > 0 && self.is_at(self.at - 1, ")");
        if can_have && is_behind && self.has_arguments() {
            self.arguments()?;
            let name = value.name;
            *value = Value::new(Type::Unknown, value.from);
            value.name = name;
        }
        Ok(())
    }

    fn is_stopped(&self) -> bool {
        self.stop.is_some_and(|stop| self.at >= stop)
    }

    /// The parentheses of a name, if there are any.
    fn has_arguments(&self) -> bool {
        self.is("(") && !self.is_stopped()
    }

    fn name(&mut self) -> Result<Value> {
        let at = self.at;
        let Kind::Word(name, suffix) = self.kind() else {
            return self.missing("a value");
        };
        self.find_name(Need::Value);
        self.at += 1;
        let value = Value::new(Type::Unknown, at);
        if name == "ME" {
            let Some(class) = self.class.clone() else {
                return self.fail(at, "'Me' is only possible in a class");
            };
            return Ok(value.with(Variable::new(Type::Named(class)), Source::Other));
        }
        if self.is("..") && !self.is_stopped() {
            // The method of the class that this one extends.
            self.at += 1;
            let member = self.at;
            if self.word().is_empty() {
                return self.missing("the name of a method");
            }
            self.at += 1;
            let object = Value::new(Type::Named(name.clone()), member);
            self.find_member(&object, member, true);
            return self.member_named(object, member);
        }
        if let Some(body) = &self.body {
            let is_own = body.procedure.as_ref().is_some_and(|p| &p.name == name);
            if is_own && !body.names.contains_key(name) {
                return self.own_name(value);
            }
        }
        if let Some(meaning) = self.meaning(name) {
            return self.apply(value, &meaning);
        }
        if words::is_function(name) {
            return self.function(value, name, *suffix);
        }
        if words::is_reserved(name) {
            self.at = at;
            return self.missing("a value");
        }
        if name == "EMPTY" {
            return Ok(value.with(Variable::new(Type::Variant), Source::Variable));
        }
        if class_constants::find(name).is_some() && !self.has_arguments() {
            return Ok(value.with(Variable::new(Type::Unknown), Source::Other));
        }
        let is_class = !matches!(self.class_of(name), ClassOf::Missing | ClassOf::Opaque)
            || words::is_class(name);
        let has_arguments = self.has_arguments();
        if has_arguments {
            // Other mistakes can be in them.
            self.arguments()?;
        }
        if self.is_complete {
            let is_alias = self
                .body
                .as_ref()
                .is_some_and(|body| body.aliases.contains(name));
            if has_arguments {
                self.note(at, "there is no function, array or list with this name");
            } else if is_alias {
                self.note(at, "this name only has a meaning in its 'ForAll'");
            } else if self.own.needs_declarations && class_constants::has_similar(name) {
                self.inform(
                    at,
                    "this name is not declared, unless it is a constant of Notes",
                );
            } else if self.own.needs_declarations && !is_class {
                self.note(at, "this name is not declared");
            } else if let (Some(body), false) = (&mut self.body, self.own.has_letters) {
                let type_ = suffix.map_or(Type::Variant, Type::from_suffix);
                let variable = Variable::new(type_);
                body.names
                    .insert(name.clone(), Meaning::Variable(variable.clone()));
                return Ok(value.with(variable, Source::Variable));
            }
        }
        Ok(value.with(Variable::new(Type::Unknown), Source::Variable))
    }

    /// The name of the function that is read: its result, or another call.
    fn own_name(&mut self, value: Value) -> Result<Value> {
        let procedure = self.body.as_ref().and_then(|b| b.procedure.clone());
        let Some(procedure) = procedure else {
            return Ok(value);
        };
        if procedure.role == Role::Sub || self.has_arguments() && !procedure.parameters.is_empty() {
            return self.apply(value, &Meaning::Procedure(procedure));
        }
        let variable = procedure.result.clone();
        if self.has_arguments() {
            // An element of the result, or a call.
            self.arguments()?;
            return Ok(value);
        }
        Ok(value.with(variable, Source::Variable))
    }

    /// Reads the arguments after a name and returns what it stands for then.
    fn apply(&mut self, value: Value, meaning: &Meaning) -> Result<Value> {
        let at = value.name;
        match meaning {
            Meaning::Constant(type_, constant) => {
                if self.has_arguments() {
                    self.arguments()?;
                    self.note(at, "this is a constant, so it cannot have parentheses");
                }
                let mut value = value.with(Variable::new(type_.clone()), Source::Other);
                value.constant.clone_from(constant);
                Ok(value)
            }
            Meaning::Variable(variable) => {
                if let (Kind::Word(_, Some(suffix)), true) =
                    (&self.tokens[at].kind, variable.type_ != Type::Unknown)
                {
                    if Type::from_suffix(*suffix) != variable.type_ {
                        self.note(at, "this variable has another type than its suffix says");
                    }
                }
                self.elements(value, variable, Source::Variable)
            }
            Meaning::Property(property) => {
                let source = match property.can_set {
                    true => Source::Property,
                    false => Source::ReadOnly,
                };
                if property.has_parameters && self.has_arguments() {
                    self.arguments()?;
                    return Ok(value.with(property.variable.clone(), source));
                }
                self.elements(value, &property.variable, source)
            }
            Meaning::Procedure(procedure) => {
                let mut value = value;
                if self.has_arguments() {
                    self.find_call_of_procedure(self.at + 1, procedure);
                    let arguments = self.arguments()?;
                    self.check_arguments(at, procedure, &arguments);
                    value = value.with(procedure.result.clone(), Source::Call);
                    if self.is("(") && !self.is_stopped() {
                        // An element of the result.
                        self.arguments()?;
                        value.variable = Variable::new(Type::Unknown);
                    }
                    return Ok(value);
                }
                let source = match procedure.parameters.is_empty() {
                    true => Source::Call,
                    false => Source::Procedure,
                };
                let mut value = value.with(procedure.result.clone(), source);
                value.callee = Some(Callee::Own(procedure.clone()));
                Ok(value)
            }
        }
    }

    /// A variable, or an element of it if there are parentheses.
    fn elements(&mut self, value: Value, variable: &Variable, source: Source) -> Result<Value> {
        let at = value.name;
        if !self.has_arguments() {
            return Ok(value.with(variable.clone(), source));
        }
        let arguments = self.arguments()?;
        let element = Variable::new(variable.type_.clone());
        match variable.shape {
            _ if arguments.is_empty() => return Ok(value.with(variable.clone(), source)),
            Shape::Array(Some(count)) if count != arguments.len() => {
                let message = match count {
                    1 => "this array has 1 dimension".to_string(),
                    _ => format!("this array has {count} dimensions"),
                };
                self.note(at, &message);
            }
            Shape::Array(_) => {}
            Shape::List if arguments.len() != 1 => {
                self.note(at, "an element of a list has one tag");
            }
            Shape::List => {}
            Shape::One => {
                let is_user_class = match &variable.type_ {
                    Type::Named(name) => matches!(self.class_of(name), ClassOf::Own(_)),
                    _ => false,
                };
                if variable.type_.is_scalar() || is_user_class {
                    self.note(at, "this is no array, list or function");
                }
                return Ok(value.with(Variable::new(Type::Unknown), source));
            }
        }
        Ok(value.with(element, source))
    }

    fn followed_member(&mut self, object: Value) -> Result<Value> {
        let at = self.at;
        self.find_member(&object, at, false);
        let value = self.member_of(object.clone());
        let java = self.follow_member(&object, at);
        let mut value = value?;
        value.set_origin(java.map(Object::Java), None);
        self.follow_own_member(&object, &mut value, at);
        Ok(value)
    }

    /// The member after a point.
    fn member_of(&mut self, object: Value) -> Result<Value> {
        let at = self.at;
        if self.word().is_empty() {
            return self.missing("the name of a property or method");
        }
        self.at += 1;
        if object.source == Source::Procedure && !self.is_result(&object) {
            self.note(object.name, "arguments are missing");
        }
        if object.is_one() && object.variable.type_.is_scalar() {
            self.note(object.name, "this is no object");
        }
        self.member_named(object, at)
    }

    fn member_named(&mut self, object: Value, at: usize) -> Result<Value> {
        let name = self.word_at(at);
        let value = Value {
            name: at,
            ..object.clone()
        };
        let class = match &object.variable.type_ {
            Type::Named(class) if object.is_one() => class.clone(),
            _ => return self.any(value),
        };
        match self.class_of(&class) {
            ClassOf::Own(_) => match self.member(&class, name) {
                Ok(Some(member)) => {
                    let is_public = member
                        .is_public
                        .unwrap_or(!matches!(member.meaning, Meaning::Variable(_)));
                    if !is_public && self.class.is_none() {
                        self.note(at, "this member is private in its class");
                    }
                    self.apply(value, &member.meaning)
                }
                Ok(None) if self.is_late(object.name) => self.any(value),
                Ok(None) => {
                    self.any(value.clone())?;
                    self.fail(at, "there is no such member in this class")
                }
                Err(()) => self.any(value),
            },
            ClassOf::Notes(class) => self.member_of_notes(value, class),
            ClassOf::Opaque | ClassOf::Missing => self.any(value),
        }
    }

    /// Whether a member of the class that is read is declared further below.
    /// Notes does not know its class yet.
    fn is_late(&self, at: usize) -> bool {
        let Some(class) = &self.class else {
            return false;
        };
        let member = self.member(class, self.word_at(at));
        matches!(member, Ok(Some(member)) if member.at > at)
    }

    /// Something of which nothing is known.
    fn any(&mut self, value: Value) -> Result<Value> {
        while self.has_arguments() {
            self.arguments()?;
        }
        Ok(value.with(Variable::new(Type::Unknown), Source::Property))
    }

    fn member_of_notes(&mut self, value: Value, class: &'static classes::Class) -> Result<Value> {
        let at = value.name;
        let name = self.word_at(at);
        let found = classes::find(class.name).and_then(|class| classes::find_member(class, name));
        let Some((declaring, index)) = found else {
            if class.name == "NOTESDOCUMENT" {
                self.uses_item(at);
            }
            let value = self.any(value)?;
            // Nothing is known of what a class without members adds to its base.
            if !class.has_items && !class.members.is_empty() {
                match words::is_well_known(class.name) {
                    true => self.note(at, "there is no such property or method in this class"),
                    false => self.inform(at, "this property or method is not known in this class"),
                }
            }
            return Ok(value);
        };
        let member = &classes::class(declaring).members[index];
        let type_ = match (member.result.class, member.result.type_()) {
            (Some(class), _) => Type::Named(classes::class(class).name.to_string()),
            (None, Some(classes_type)) => type_of(classes_type),
            (None, None) if member.kind == classes::Kind::Method => Type::None,
            (None, None) => Type::Unknown,
        };
        let variable = Variable::new(type_);
        match member.kind {
            classes::Kind::Method => {
                let slots = member.parameters;
                if !self.has_arguments() {
                    let source = match slots.iter().all(|s| s.is_optional()) {
                        true => Source::Call,
                        false => Source::Procedure,
                    };
                    let mut value = value.with(variable, source);
                    value.callee = Some(Callee::Notes(slots));
                    return Ok(value);
                }
                self.find_call_of_method(self.at + 1, member);
                let arguments = self.arguments()?;
                self.check_slots(at, slots, &arguments);
                let mut value = value.with(variable, Source::Call);
                if self.has_arguments() {
                    self.arguments()?;
                    value.variable = Variable::new(Type::Unknown);
                }
                Ok(value)
            }
            kind => {
                let source = match kind {
                    classes::Kind::Read => Source::ReadOnly,
                    _ => Source::Property,
                };
                // Empty parentheses mean nothing, also with commas.
                let commas = (self.at + 1..).take_while(|&at| self.is_at(at, ","));
                let end = self.at + 1 + commas.count();
                if self.has_arguments() && self.is_at(end, ")") {
                    self.at = end + 1;
                }
                if self.has_arguments() && variable.type_.is_scalar() {
                    self.arguments()?;
                    self.note(at, "this property has no arguments");
                    return Ok(value.with(Variable::new(Type::Unknown), source));
                }
                if self.has_arguments() {
                    self.arguments()?;
                    return Ok(value.with(Variable::new(Type::Unknown), source));
                }
                Ok(value.with(variable, source))
            }
        }
    }

    /// Reads arguments in parentheses. Those left out are none.
    pub fn arguments(&mut self) -> Result<Vec<Option<Value>>> {
        let stop = self.stop.take();
        let result = self.arguments_inside();
        self.stop = stop;
        result
    }

    fn arguments_inside(&mut self) -> Result<Vec<Option<Value>>> {
        self.expect("(")?;
        if self.take(")") {
            return Ok(Vec::new());
        }
        let arguments = self.values(")")?;
        if !self.take(")") {
            let what = match self.is_end() {
                true => "')'",
                false => "an operator, ',' or ')'",
            };
            return self.missing(what);
        }
        Ok(arguments)
    }

    /// Values with commas between them, up to a symbol or the end.
    pub fn values(&mut self, end: &str) -> Result<Vec<Option<Value>>> {
        let mut values = Vec::new();
        loop {
            if self.is(",") || self.is(end) || self.is_end() {
                values.push(None);
            } else {
                self.take_word("BYVAL");
                // `Input$(5, #1)`
                self.take("#");
                let value = self.expression()?;
                self.has_result(&value);
                values.push(Some(value));
            }
            if !self.take(",") {
                return Ok(values);
            }
        }
    }

    /// One of the functions of the language.
    fn function(&mut self, value: Value, name: &str, suffix: Option<char>) -> Result<Value> {
        let at = value.name;
        if suffix.is_some_and(|s| s != '$') || suffix.is_some() && !words::has_text_form(name) {
            self.note(at, "this function has no form with this suffix");
        }
        let counts = words::function(name).unwrap_or("9");
        let mut count = 0;
        if name == "BIND" && !self.word().is_empty() {
            // The name of a class can be in front of the value.
            self.at += 1;
        }
        if self.has_arguments() {
            self.find_call_of_function(self.at + 1, name);
            // An alias or element has to be there as it is.
            let arguments = self.arguments()?;
            count = arguments.len();
            if arguments.iter().any(Option::is_none) && counts.len() == 1 {
                self.note(at, "an argument is missing");
                count = 9;
            }
            if name == "LISTTAG" {
                count = 1;
            }
        }
        self.check_count(at, counts, count);
        let type_ = match name {
            _ if words::returns_anything(name) => Type::Unknown,
            _ => Type::Scalar,
        };
        let mut value = value.with(Variable::new(type_), Source::Call);
        if self.has_arguments() && words::returns_anything(name) {
            self.arguments()?;
            value.variable = Variable::new(Type::Unknown);
        }
        Ok(value)
    }

    /// `counts` has a digit for each number of arguments that is right.
    pub fn check_count(&mut self, at: usize, counts: &str, count: usize) {
        let digit = |count: usize| char::from_digit(count.min(9) as u32, 10).unwrap_or('9');
        if counts.contains('9') || counts.contains(digit(count)) || count == 9 {
            return;
        }
        let least = counts.chars().next().and_then(|c| c.to_digit(10));
        let most = counts.chars().last().and_then(|c| c.to_digit(10));
        self.wrong_count(
            at,
            least.unwrap_or(0) as usize,
            most.unwrap_or(0) as usize,
            count,
        );
    }

    fn wrong_count(&mut self, at: usize, least: usize, most: usize, count: usize) {
        let needed = match (least, most) {
            (0, 0) => "no arguments".to_string(),
            (1, 1) => "1 argument".to_string(),
            (a, b) if a == b => format!("{a} arguments"),
            (a, b) => format!("{a} to {b} arguments"),
        };
        self.note(at, &format!("this needs {needed}, but here are {count}"));
    }

    /// Compares arguments with the parameters of a procedure of the user.
    pub fn check_arguments(
        &mut self,
        at: usize,
        procedure: &Procedure,
        arguments: &[Option<Value>],
    ) {
        let count = procedure.parameters.len();
        if arguments.len() != count || arguments.iter().any(Option::is_none) {
            let given = arguments.iter().flatten().count();
            let is_member = at > 0 && self.tokens[at - 1].is(".") || self.is(".");
            if is_member && self.is_running(at) {
                // Notes takes this for the result, not for a call.
            } else if given == count {
                self.note(at, "an argument is missing");
            } else {
                self.wrong_count(at, count, count, given);
            }
            return;
        }
        if procedure.is_foreign {
            return;
        }
        for (parameter, argument) in procedure.parameters.iter().zip(arguments) {
            if let Some(argument) = argument {
                if !parameter.is_by_value {
                    self.check_parentheses(argument);
                }
                self.check_argument(parameter, argument);
            }
        }
    }

    fn check_argument(&mut self, parameter: &Parameter, argument: &Value) {
        let (wanted, given) = (&parameter.variable, &argument.variable);
        let at = argument.name;
        if given.type_ == Type::Unknown || wanted.type_ == Type::Unknown {
            return;
        }
        match (wanted.shape, given.shape) {
            (Shape::One, Shape::One) => {}
            // A variant can have an array in it, but is none.
            (Shape::One, _) if wanted.type_ == Type::Variant => return,
            (Shape::One, _) => return self.note(at, "an array or list cannot be passed here"),
            (Shape::Array(_), Shape::Array(_)) | (Shape::List, Shape::List) => {
                if wanted.type_ != given.type_ {
                    self.note(at, "the parameter has elements of another type");
                }
                return;
            }
            (Shape::Array(_), _) => return self.note(at, "the parameter is an array"),
            (Shape::List, _) => return self.note(at, "the parameter is a list"),
        }
        let is_exact = argument.source == Source::Variable && !parameter.is_by_value;
        if is_exact && wanted.type_ != Type::Variant {
            let is_plain = |t: &Type| t.is_scalar() || *t == Type::Variant;
            if is_plain(&wanted.type_) && is_plain(&given.type_) && wanted.type_ != given.type_ {
                let message = format!(
                    "this is passed by reference, so its type has to be {} and not {}",
                    name_of(&wanted.type_),
                    name_of(&given.type_)
                );
                return self.note(at, &message);
            }
        }
        self.check_store(&wanted.type_, argument, false);
    }

    /// Compares arguments with the parameters of a method of Notes.
    pub fn check_slots(
        &mut self,
        at: usize,
        slots: &'static [classes::Slot],
        arguments: &[Option<Value>],
    ) {
        let least = slots.iter().filter(|s| !s.is_optional()).count();
        let given = arguments.len();
        if given < least || given > slots.len() {
            return self.wrong_count(at, least, slots.len(), given);
        }
        for (slot, argument) in slots.iter().zip(arguments) {
            let Some(argument) = argument else {
                if !slot.is_optional() {
                    self.note(at, "an argument is missing");
                }
                continue;
            };
            if !slot.is_by_value() {
                self.check_parentheses(argument);
            }
            // Some methods of the client take each value, also objects.
            if !argument.is_one() || slot.is_any_text() {
                continue;
            }
            let type_ = match (slot.class, slot.type_()) {
                (Some(class), _) => Type::Named(classes::class(class).name.to_string()),
                (None, Some(type_)) => type_of(type_),
                (None, None) => continue,
            };
            self.check_store(&type_, argument, false);
        }
    }

    /// Parentheses pass a value and no reference, which objects cannot do.
    fn check_parentheses(&mut self, argument: &Value) {
        let is_open = |index: usize| self.tokens.get(index).is_some_and(|t| t.is("("));
        // Without `Call`, there can be two of them.
        let is_in_parentheses = is_open(argument.from) && !is_open(argument.from + 1);
        if is_in_parentheses
            && argument.is_one()
            && argument.source == Source::Other
            && self.is_object(&argument.variable.type_)
        {
            self.note(
                argument.name,
                "an object cannot be passed in parentheses, or 'Call' is missing",
            );
        }
    }

    /// Whether a value can be in a variable of a type. With `Set`, both have to
    /// be objects.
    pub fn check_store(&mut self, wanted: &Type, value: &Value, is_set: bool) {
        let given = &value.variable.type_;
        let at = value.name;
        let is_mismatch = match (wanted, given) {
            (Type::Unknown | Type::Variant, _) | (_, Type::Unknown) => false,
            (Type::Named(wanted_name), Type::Named(given_name)) => {
                (self.is_object(wanted) || self.is_object(given))
                    && !self.are_related(wanted_name, given_name)
            }
            (Type::Named(_), given) => self.is_object(wanted) && given.is_scalar(),
            (_, Type::Named(_)) => self.is_object(given),
            (_, Type::Nothing) => !is_set,
            _ => false,
        };
        if is_mismatch {
            let message = match (wanted, given) {
                (Type::Named(wanted), _) => format!("an object of the class {wanted} is needed"),
                (_, Type::Named(_)) => "an object cannot be used here".to_string(),
                _ => "a number or text is needed".to_string(),
            };
            return self.note(at, &message);
        }
        self.check_constant(wanted, value);
    }

    fn check_constant(&mut self, wanted: &Type, value: &Value) {
        if value.variable.type_ == Type::Null && wanted.is_scalar() {
            return self.note(value.name, "Null can only be in a variant");
        }
        match &value.constant {
            Some(Constant::Text(text)) if wanted.is_number() => {
                let is_truth = ["True", "False"]
                    .iter()
                    .any(|t| text.eq_ignore_ascii_case(t));
                if is_no_number(text) && !(is_truth && *wanted == Type::Boolean) {
                    self.note(value.name, NO_NUMBER);
                }
            }
            Some(Constant::Number(number)) => {
                let (least, most) = match wanted {
                    Type::Byte => (-0.5, 255.5),
                    Type::Integer => (-32_768.5, 32_767.5),
                    Type::Long => (-2_147_483_648.5, 2_147_483_647.5),
                    _ => return,
                };
                if *number < least || *number > most {
                    self.note(value.from, TOO_LARGE);
                }
            }
            _ => {}
        }
    }
}

/// Whether a text can be no number, such as `abc`, but unlike `&HFF`.
fn is_no_number(text: &str) -> bool {
    let has_digits = |digits: &str| {
        let radix = crate::script_compiler::types::radix(digits);
        radix.is_some_and(|radix| digits[1..].starts_with(|c: char| c.is_digit(radix)))
    };
    !text.contains(|c: char| c.is_ascii_digit()) && !text.strip_prefix('&').is_some_and(has_digits)
}

pub fn type_of(type_: crate::script_compiler::types::Type) -> Type {
    use crate::script_compiler::types::Type as Compiled;
    match type_ {
        Compiled::Integer => Type::Integer,
        Compiled::Long => Type::Long,
        Compiled::String => Type::String,
        Compiled::Boolean => Type::Boolean,
        _ => Type::Unknown,
    }
}

pub fn name_of(type_: &Type) -> &'static str {
    match type_ {
        Type::Integer => "Integer",
        Type::Long => "Long",
        Type::Single => "Single",
        Type::Double => "Double",
        Type::Currency => "Currency",
        Type::String => "String",
        Type::Boolean => "Boolean",
        Type::Byte => "Byte",
        _ => "Variant",
    }
}

//! Reads the declarations and statements of a script.

use std::collections::HashMap;
use std::rc::Rc;

use super::expressions::{Callee, Source, Value};
use super::lexer::Kind;
use super::scope::{
    Body, Checker, Class, ClassOf, Constant, Meaning, Named, Parameter, Procedure, Property,
    Reported, Result, Role, Shape, Type, Variable,
};
use super::suggest::Need;
use super::words;
use crate::script_compiler::class_constants;
use crate::script_compiler::classes::{self, events};

/// A block that needs an end, and where it begins.
struct Block {
    kind: BlockKind,
    at: usize,
    /// Its first line has a mistake, so an end can be missing or too much.
    is_doubtful: bool,
    /// The variable of `For`, or the alias of `ForAll`.
    name: Option<String>,
    /// `Else` or `Case Else` was there.
    is_last: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    If,
    Select,
    For,
    ForAll,
    Do,
    While,
    With,
}

impl BlockKind {
    fn names(self) -> (&'static str, &'static str) {
        match self {
            BlockKind::If => ("If", "End If"),
            BlockKind::Select => ("Select Case", "End Select"),
            BlockKind::For => ("For", "Next"),
            BlockKind::ForAll => ("ForAll", "End ForAll"),
            BlockKind::Do => ("Do", "Loop"),
            BlockKind::While => ("While", "Wend"),
            BlockKind::With => ("With", "End With"),
        }
    }
}

/// Where names are declared.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Module,
    Body,
    Class,
    Record,
}

const TWICE: &str = "this name is already declared";
const IN_PROCEDURE: &str = "this statement is only possible in a procedure";
const NOT_IN_PROCEDURE: &str = "this statement is not possible in a procedure";
const FOREIGN_TYPE: &str = "this type is only possible in a declaration with 'Lib'";
/// The most characters of a string with a length.
const LONGEST_TEXT: f64 = 16383.0;

impl Checker<'_> {
    /// Reads the whole script.
    pub fn check_module(&mut self) {
        let mut names = HashMap::new();
        while self.at < self.tokens.len() {
            if self.is_end() {
                self.at += 1;
                continue;
            }
            let from = self.at;
            if self.module_statement(&mut names).is_ok() {
                self.finish(false);
            }
            self.skip_statement(from);
        }
    }

    /// Goes on after a mistake at the end of the line.
    fn skip_statement(&mut self, from: usize) {
        // A procedure or class can end in front of a word that is not in it.
        if self.at == from || !matches!(self.kind(), Kind::Word(..)) || !self.begins_line() {
            while self.at < self.tokens.len() && !self.is_end() {
                self.at += 1;
            }
        }
    }

    fn begins_line(&self) -> bool {
        self.at == 0 || self.tokens[self.at - 1].is_end()
    }

    /// Nothing may follow a statement.
    fn finish(&mut self, in_line: bool) {
        if in_line {
            self.could_be(&["Else"]);
        }
        if !self.is_end() && !self.begins_line() && !(in_line && self.word() == "ELSE") {
            self.note(self.at, "the statement should end here");
            while !self.is_end() {
                self.at += 1;
            }
        }
    }

    /// A public name must not be public in a library, too.
    fn is_in_library(&mut self, name: &str, at: usize) {
        let own = self.own.names.get(name);
        let is_public = own.is_some_and(|own| self.own.is_visible(own.is_public));
        if self.is_quiet || self.is_part || self.class.is_some() || !is_public {
            return;
        }
        if let Some(library) = self.in_libraries.get(name) {
            let message = format!("this name is public in the script library \"{library}\", too");
            self.note(at, &message);
        }
    }

    fn declare_name(
        &mut self,
        names: &mut HashMap<String, Role>,
        name: &str,
        role: Role,
        at: usize,
    ) {
        // Both halves of a property have the same name.
        let is_other_half = |known: &Role| {
            matches!(
                (known, role),
                (Role::PropertyGet, Role::PropertySet) | (Role::PropertySet, Role::PropertyGet)
            )
        };
        if names.get(name).is_some_and(|known| !is_other_half(known)) {
            self.note(at, TWICE);
        }
        self.is_in_library(name, at);
        names.insert(name.to_string(), role);
    }

    fn module_statement(&mut self, names: &mut HashMap<String, Role>) -> Result<()> {
        let from = self.at;
        let mut is_public = None;
        let mut is_static = false;
        let mut static_at = None;
        let mut is_foreign = false;
        loop {
            match self.word() {
                "PUBLIC" => is_public = Some(true),
                "PRIVATE" => is_public = Some(false),
                "STATIC" => {
                    is_static = true;
                    static_at = static_at.or(Some(self.at));
                }
                "DECLARE" => is_foreign = true,
                _ => break,
            }
            self.at += 1;
        }
        let has_prefix = self.at != from;
        if self.is_here(self.at) {
            match is_foreign {
                true => self.could_be(&["Function", "Sub"]),
                false => self.find_declaration(has_prefix),
            }
        }
        // Designer writes `Declare Static Sub name` itself.
        let is_declared = self.word_at(from) == "DECLARE" && self.word_at(self.at + 2) != "LIB";
        let right = from + usize::from(is_declared);
        if let Some(at) = static_at.filter(|at| *at != right) {
            self.note(at, "'Static' has to be the first word");
        }
        if is_foreign {
            return match self.word() {
                "CLASS" | "TYPE" => self.declare_class(from),
                _ => self.declare(is_public, names),
            };
        }
        match self.word() {
            "OPTION" if !has_prefix => self.option(),
            "USE" if !has_prefix => {
                self.at += 1;
                self.use_library()
            }
            "USELSX" if !has_prefix => {
                self.at += 1;
                self.find_extension();
                match self.kind() {
                    Kind::Text(name) => {
                        match name.to_uppercase() == classes::JAVA {
                            true => self.own.has_java = true,
                            false => self.own.has_extensions = true,
                        }
                        self.at += 1;
                        Ok(())
                    }
                    // The name of a constant.
                    Kind::Word(..) => {
                        self.own.has_extensions = true;
                        self.at += 1;
                        Ok(())
                    }
                    _ => self.missing("the name of an extension as a text"),
                }
            }
            "CONST" => {
                self.at += 1;
                self.constants(is_public, Place::Module, names)
            }
            "SUB" | "FUNCTION" | "PROPERTY" => self.procedure(is_public, None, names),
            "CLASS" => self.class(is_public, names),
            "TYPE" => self.record(is_public, names),
            "DIM" if !has_prefix => {
                self.at += 1;
                self.variables(None, Place::Module, names)
            }
            word if !has_prefix && word.starts_with("DEF") && words::is_reserved(word) => {
                self.own.has_letters = true;
                while !self.is_end() {
                    self.at += 1;
                }
                Ok(())
            }
            _ if has_prefix && !is_static => self.variables(is_public, Place::Module, names),
            _ if has_prefix => self.missing("Sub, Function or Property"),
            "END" => {
                let what = self.word_at(self.at + 1);
                match matches!(what, "SUB" | "FUNCTION" | "PROPERTY" | "CLASS" | "TYPE") {
                    true => self.fail(from, "this ends nothing, as its beginning is missing"),
                    false => self.fail(from, IN_PROCEDURE),
                }
            }
            _ => self.fail(from, IN_PROCEDURE),
        }
    }

    fn option(&mut self) -> Result<()> {
        self.at += 1;
        let at = self.at;
        self.at += 1;
        match self.word_at(at) {
            "PUBLIC" => self.own.is_public = true,
            "DECLARE" | "EXPLICIT" => self.own.needs_declarations = true,
            "BASE" => match self.kind() {
                Kind::Number(Some(number)) if *number == 0.0 || *number == 1.0 => self.at += 1,
                _ => return self.missing("0 or 1"),
            },
            "COMPARE" => loop {
                match self.word() {
                    "BINARY" | "TEXT" | "CASE" | "NOCASE" | "PITCH" | "NOPITCH" => self.at += 1,
                    _ => return self.missing("Binary, Text, Case, NoCase, Pitch or NoPitch"),
                }
                if !self.take(",") {
                    break;
                }
            },
            _ => {
                self.at = at;
                return self.missing("Declare, Public, Explicit, Base or Compare");
            }
        }
        Ok(())
    }

    fn use_library(&mut self) -> Result<()> {
        let at = self.at;
        self.find_library();
        match self.kind() {
            Kind::Text(name) => {
                if self.is_quiet {
                    let place = self.tokens[at].clone();
                    self.own.uses.push((name.clone(), place));
                }
                self.at += 1;
                Ok(())
            }
            // The name of a constant.
            Kind::Word(..) => {
                self.own.has_extensions = true;
                self.at += 1;
                Ok(())
            }
            _ => self.missing("the name of a script library as a text"),
        }
    }

    fn add(&mut self, name: &str, is_public: Option<bool>, meaning: Meaning) {
        if self.is_quiet {
            // `Option Public` does not mean these.
            let is_public = match name {
                "INITIALIZE" | "TERMINATE" => Some(false),
                _ => is_public,
            };
            let known = self.own.names.get(name).map(|n| n.meaning.clone());
            let meaning = joined(known, meaning);
            self.own.names.insert(
                name.to_string(),
                Named {
                    meaning,
                    is_public,
                    at: self.at,
                },
            );
        }
    }

    /// `Declare Class name As base` or `Declare Type name`, which mean nothing.
    fn declare_class(&mut self, from: usize) -> Result<()> {
        if self.word_at(from) != "DECLARE" {
            return self.fail(from, "Declare must stand in front of Public and Private");
        }
        let is_class = self.word() == "CLASS";
        self.at += 1;
        self.new_name()?;
        if is_class && self.take_word("AS") {
            self.new_name()?;
        }
        Ok(())
    }

    /// `Declare Function name Lib "library" Alias "other" (...) As type`, or a
    /// procedure that follows later.
    fn declare(
        &mut self,
        is_public: Option<bool>,
        names: &mut HashMap<String, Role>,
    ) -> Result<()> {
        let role = self.role()?;
        let at = self.at;
        let (name, suffix) = self.new_name()?;
        let mut is_foreign = false;
        if self.take_word("LIB") {
            is_foreign = true;
            self.text_of_library()?;
            if self.take_word("ALIAS") {
                self.text_of_library()?;
            }
            if !self.is("(") {
                return self.missing("'('");
            }
        }
        // Declarations of own procedures can use types that follow.
        let declared = self.declared.clone();
        if !is_foreign {
            self.declared.extend(self.own.classes.keys().cloned());
        }
        let parameters = self.parameters(is_foreign);
        let result = self.result(role, suffix);
        self.declared = declared;
        let (parameters, result) = (parameters?, result?);
        if is_foreign {
            let is_possible = match &result.type_ {
                Type::None => role == Role::Sub,
                Type::Variant | Type::Currency => false,
                Type::Named(_) => self.is_object(&result.type_),
                _ => true,
            };
            if !is_possible {
                self.note(at, "a function of another library cannot return this type");
            }
            self.declare_name(names, &name, role, at);
        } else if self.own.names.contains_key(&name) && self.is_quiet {
            // The procedure itself is already known.
            return Ok(());
        }
        let procedure = Rc::new(Procedure {
            role,
            name: name.clone(),
            parameters,
            is_foreign,
            result,
        });
        self.add(&name, is_public, Meaning::Procedure(procedure));
        Ok(())
    }

    /// The name of another library or of a function there: a text or a constant.
    fn text_of_library(&mut self) -> Result<()> {
        let is_text = match self.kind() {
            Kind::Text(_) => true,
            Kind::Word(name, _) => !words::is_reserved(name),
            _ => false,
        };
        if !is_text {
            return self.missing("a text");
        }
        self.at += 1;
        Ok(())
    }

    /// The length of a string behind `*`: a number or a constant.
    fn length(&mut self) -> Result<()> {
        let at = self.at;
        let length = match self.kind() {
            Kind::Number(number) => *number,
            Kind::Word(name, _) if !words::is_reserved(name) => match self.meaning(name) {
                Some(Meaning::Constant(_, Some(Constant::Number(number)))) => Some(number),
                Some(Meaning::Constant(..)) | None => None,
                Some(_) => return self.fail(at, "this is no constant"),
            },
            _ => return self.missing("a number or a constant"),
        };
        self.at += 1;
        let is_possible =
            |length: f64| length.fract() == 0.0 && (1.0..=LONGEST_TEXT).contains(&length);
        if length.is_some_and(|length| !is_possible(length)) {
            self.note(at, "a string cannot have this length");
        }
        Ok(())
    }

    fn role(&mut self) -> Result<Role> {
        self.at += 1;
        match self.word_at(self.at - 1) {
            "SUB" => Ok(Role::Sub),
            "FUNCTION" => Ok(Role::Function),
            "PROPERTY" => {
                self.at += 1;
                match self.word_at(self.at - 1) {
                    "GET" => Ok(Role::PropertyGet),
                    "SET" => Ok(Role::PropertySet),
                    _ => {
                        self.at -= 1;
                        self.missing("Get or Set")
                    }
                }
            }
            _ => {
                self.at -= 1;
                self.missing("Sub or Function")
            }
        }
    }

    /// The name in a declaration.
    fn new_name(&mut self) -> Result<(String, Option<char>)> {
        let at = self.at;
        match self.kind() {
            Kind::Word(word, _) if words::is_reserved(word) => self.fail(
                at,
                "this word belongs to the language, so it cannot be a name",
            ),
            Kind::Word(word, suffix) => {
                self.at += 1;
                Ok((word.clone(), *suffix))
            }
            _ => self.missing("a name"),
        }
    }

    fn parameters(&mut self, is_foreign: bool) -> Result<Vec<Parameter>> {
        let mut parameters: Vec<Parameter> = Vec::new();
        if !self.take("(") || self.take(")") {
            return Ok(parameters);
        }
        loop {
            self.could_be(&["ByVal"]);
            let is_by_value = self.take_word("BYVAL");
            let at = self.at;
            let (name, suffix) = self.new_name()?;
            let mut variable = Variable::new(Type::Variant);
            if self.take("(") {
                self.expect(")")?;
                variable.shape = Shape::Array(None);
            } else if self.take_word("LIST") {
                if is_foreign {
                    self.note(at, "a list is not possible here");
                }
                variable.shape = Shape::List;
            } else {
                self.could_be(&["List"]);
            }
            variable.type_ = self.type_of_name(suffix, true)?.0;
            let is_special = matches!(self.word_at(self.at - 2), "LMBCS" | "UNICODE");
            if is_foreign && is_by_value && variable.shape != Shape::One {
                self.note(at, "'ByVal' is not possible with arrays");
            } else if is_special && !is_by_value {
                self.note(at, "'ByVal' is needed in front, because of the type");
            }
            if !is_foreign && parameters.iter().any(|p| p.name == name) {
                self.note(at, TWICE);
            }
            if is_by_value && !is_foreign && !self.can_be_value(&variable) {
                self.note(
                    at,
                    "'ByVal' is not possible with objects, types, arrays and lists",
                );
            }
            parameters.push(Parameter {
                name,
                variable,
                is_by_value,
            });
            if !self.take(",") {
                break;
            }
        }
        if !self.take(")") {
            return self.missing("',' or ')'");
        }
        Ok(parameters)
    }

    fn can_be_value(&self, variable: &Variable) -> bool {
        let is_whole = !matches!(variable.shape, Shape::One);
        let is_record = matches!(&variable.type_, Type::Named(name)
            if matches!(self.class_of(name), ClassOf::Own(_)));
        !is_whole && !is_record && !self.is_object(&variable.type_)
    }

    fn result(&mut self, role: Role, suffix: Option<char>) -> Result<Variable> {
        if role == Role::Sub {
            return Ok(Variable::new(Type::None));
        }
        Ok(Variable::new(self.type_of_name(suffix, false)?.0))
    }

    /// The type after a name, and whether `New` is in front of it.
    fn type_of_name(&mut self, suffix: Option<char>, can_be_any: bool) -> Result<(Type, bool)> {
        let from_name = suffix.map(Type::from_suffix);
        let at = self.at;
        self.could_be(&["As"]);
        if !self.take_word("AS") {
            let other = match self.own.has_letters {
                true => Type::Unknown,
                false => Type::Variant,
            };
            return Ok((from_name.unwrap_or(other), false));
        }
        if from_name.is_some() {
            self.note(at, "the suffix of the name already is the type");
        }
        if can_be_any && self.word() == "ANY" {
            if !self.is_foreign() {
                self.note(self.at, FOREIGN_TYPE);
            }
            self.at += 1;
            return Ok((Type::Unknown, false));
        }
        self.find_type(self.body.is_some() && !can_be_any);
        if self.word() == "NEW" {
            self.at += 1;
            let value = self.new_object()?;
            return Ok((value.variable.type_, true));
        }
        Ok((self.type_name()?, false))
    }

    /// Whether this is a declaration with `Lib`.
    fn is_foreign(&self) -> bool {
        let line = (0..self.at)
            .rev()
            .take_while(|&at| !self.tokens[at].is_end());
        line.into_iter().any(|at| self.word_at(at) == "LIB")
    }

    fn type_name(&mut self) -> Result<Type> {
        let at = self.at;
        let word = self.word();
        if let Some(type_) = Type::from_word(word) {
            self.at += 1;
            return Ok(type_);
        }
        match word {
            "LMBCS" | "UNICODE" => {
                if !self.is_foreign() {
                    self.note(at, FOREIGN_TYPE);
                }
                self.at += 1;
                self.expect_word("STRING")?;
                return Ok(Type::String);
            }
            "" => return self.missing("a type"),
            _ if words::is_reserved(word) => return self.missing("a type"),
            _ => self.at += 1,
        }
        // Whether it is there is known when all declarations are.
        if !self.is_quiet && matches!(self.class_of(word), ClassOf::Missing) {
            self.unknown_class(at);
            return Ok(Type::Unknown);
        }
        self.is_declared_before(at, word, false);
        Ok(Type::Named(word.to_string()))
    }

    /// The variables after `Dim` or `Public`, or one member of a class.
    fn variables(
        &mut self,
        is_public: Option<bool>,
        place: Place,
        names: &mut HashMap<String, Role>,
    ) -> Result<()> {
        loop {
            let at = self.at;
            let name;
            let suffix;
            if place == Place::Record || place == Place::Class {
                // Members can be called like words of the language.
                let Kind::Word(word, after) = self.kind() else {
                    return self.missing("a name");
                };
                self.at += 1;
                (name, suffix) = (word.clone(), *after);
            } else {
                (name, suffix) = self.new_name()?;
            }
            let mut variable = Variable::new(Type::Variant);
            let was_list = self.take_word("LIST");
            if was_list {
                variable.shape = Shape::List;
            } else if self.is("(") {
                variable = self.bounds(true)?;
            } else if !words::is_reserved(&name) {
                self.could_be(&["List"]);
            }
            let has_type = self.word() == "AS" || was_list || variable.shape != Shape::One;
            if matches!(place, Place::Record | Place::Class) && !has_type {
                return match self.is("=") || !self.is_end() {
                    true => self.missing("'As' and a type"),
                    false => self.missing("a type with 'As'"),
                };
            }
            let (type_, is_new) = self.type_of_name(suffix, false)?;
            variable.type_ = type_;
            if is_new && variable.shape != Shape::One {
                self.note(at, "'New' is not possible with an array or list");
            } else if is_new && place != Place::Body {
                self.note(at, "'New' is only possible in a procedure");
            }
            if variable.type_ == Type::String
                && self.word_at(self.at - 1) == "STRING"
                && self.take("*")
            {
                variable.has_length = true;
                self.length()?;
            }
            self.add_variable(at, &name, is_public, variable, place, names);
            if !self.take(",") {
                return Ok(());
            }
            if matches!(place, Place::Record | Place::Class) {
                return self.fail(self.at - 1, "each member needs a line of its own");
            }
        }
    }

    fn add_variable(
        &mut self,
        at: usize,
        name: &str,
        is_public: Option<bool>,
        variable: Variable,
        place: Place,
        names: &mut HashMap<String, Role>,
    ) {
        let meaning = Meaning::Variable(variable);
        if place == Place::Body {
            self.add_local(at, name, meaning);
            return;
        }
        self.declare_name(names, name, Role::Sub, at);
        if place == Place::Module {
            self.add(name, is_public, meaning);
        } else {
            self.add_member(name, is_public, meaning);
        }
    }

    fn add_local(&mut self, at: usize, name: &str, meaning: Meaning) {
        let Some(body) = &mut self.body else { return };
        let is_result = body
            .procedure
            .as_ref()
            .is_some_and(|p| p.role != Role::Sub && p.name == name);
        if body.names.insert(name.to_string(), meaning).is_some() || is_result {
            self.note(at, TWICE);
        }
    }

    fn add_member(&mut self, name: &str, is_public: Option<bool>, meaning: Meaning) {
        let Some(class) = self.class.clone() else {
            return;
        };
        if let (true, Some(class)) = (self.is_quiet, self.own.classes.get_mut(&class)) {
            if let Some(class) = Rc::get_mut(class) {
                let known = class.members.get(name).map(|n| n.meaning.clone());
                let meaning = joined(known, meaning);
                class.members.insert(
                    name.to_string(),
                    Named {
                        meaning,
                        is_public,
                        at: self.at,
                    },
                );
            }
        }
    }

    /// The bounds of an array in parentheses.
    fn bounds(&mut self, have_to_be_constant: bool) -> Result<Variable> {
        let at = self.at;
        self.expect("(")?;
        let mut variable = Variable::new(Type::Variant);
        variable.shape = Shape::Array(None);
        if self.take(")") {
            return Ok(variable);
        }
        let mut count = 0;
        loop {
            let first = self.expression()?;
            let mut sides = vec![first];
            if self.take_word("TO") {
                sides.push(self.expression()?);
            }
            for side in &sides {
                // A function of the language can be calculated for constants.
                let is_function = words::is_function(self.word_at(side.name));
                let is_variable = !matches!(side.source, Source::Other) && !is_function;
                if have_to_be_constant && is_variable && !self.is_quiet && self.is_complete {
                    self.note(side.name, "the bounds have to be constants, or use ReDim");
                }
            }
            if let [Some(Constant::Number(from)), Some(Constant::Number(to))] =
                [&sides[0].constant, &sides[sides.len() - 1].constant]
            {
                // `ReDim` finds this out while the script runs.
                if from > to && have_to_be_constant {
                    self.note(at + 1, "the lower bound is larger than the upper bound");
                }
            }
            count += 1;
            if !self.take(",") {
                break;
            }
        }
        if !self.take(")") {
            return self.missing("',', 'To' or ')'");
        }
        variable.shape = Shape::Array(Some(count));
        variable.is_fixed = have_to_be_constant;
        Ok(variable)
    }

    fn constants(
        &mut self,
        is_public: Option<bool>,
        place: Place,
        names: &mut HashMap<String, Role>,
    ) -> Result<()> {
        loop {
            let at = self.at;
            let (name, suffix) = self.new_name()?;
            if self.word() == "AS" {
                return self.fail(self.at, "a constant gets its type from its value");
            }
            self.expect("=")?;
            let value = self.expression()?;
            let is_calculated = words::is_calculated(self.word_at(value.name));
            let is_known = value.variable.type_ != Type::Unknown && !is_calculated;
            if value.source != Source::Other && is_known && !self.is_quiet && self.is_complete {
                self.note(value.name, "this is no constant");
            }
            let type_ = match (suffix, &value.constant) {
                (Some(suffix), _) => Type::from_suffix(suffix),
                (None, Some(Constant::Text(_))) => Type::String,
                _ => Type::Scalar,
            };
            let meaning = Meaning::Constant(type_, value.constant);
            if place == Place::Body {
                self.add_local(at, &name, meaning);
            } else {
                self.declare_name(names, &name, Role::Sub, at);
                self.add(&name, is_public, meaning);
            }
            if !self.take(",") {
                return Ok(());
            }
        }
    }

    /// `Type name ... End Type`
    fn record(&mut self, is_public: Option<bool>, names: &mut HashMap<String, Role>) -> Result<()> {
        let from = self.at;
        self.at += 1;
        let at = self.at;
        let (name, _) = self.new_name()?;
        self.begin_class(&name, None, is_public, true);
        // Classes have names of their own, so a variable can be called the same.
        self.is_in_library(&name, at);
        if names.insert(format!("Class {name}"), Role::Sub).is_some() {
            self.note(at, TWICE);
        }
        self.finish(false);
        let outer = self.class.replace(name);
        let mut members = HashMap::new();
        loop {
            while self.at < self.tokens.len() && self.is_end() {
                self.at += 1;
            }
            let line = self.at;
            if self.at >= self.tokens.len() || self.begins_procedure() {
                self.note(from, "this Type has no End Type");
                break;
            }
            self.could_be(&["End Type"]);
            self.find_behind("END", &["Type"]);
            if self.word() == "END" && self.word_at(self.at + 1) == "TYPE" {
                self.at += 2;
                break;
            }
            let is_public = match self.word() {
                "PUBLIC" if self.word_at(line + 1) != "AS" => {
                    self.at += 1;
                    Some(true)
                }
                _ => Some(true),
            };
            if self
                .variables(is_public, Place::Record, &mut members)
                .is_ok()
            {
                self.finish(false);
            }
            self.skip_statement(line);
        }
        self.class = outer;
        Ok(())
    }

    /// What can follow a word, such as `End`.
    fn find_behind(&mut self, word: &str, words: &[&str]) {
        if self.word() == word && self.is_here(self.at + 1) {
            self.at += 1;
            self.could_be(words);
            self.at -= 1;
        }
    }

    fn begin_class(
        &mut self,
        name: &str,
        base: Option<String>,
        is_public: Option<bool>,
        is_record: bool,
    ) {
        self.declared.insert(name.to_string());
        if self.is_quiet {
            let class = Class {
                base,
                is_record,
                members: HashMap::new(),
                is_public,
                at: self.at,
            };
            self.own.classes.insert(name.to_string(), Rc::new(class));
        }
    }

    /// Notes reads a type and the base of a class only if they are declared
    /// further above. Objects can have a class that follows.
    fn is_declared_before(&mut self, at: usize, name: &str, is_base: bool) {
        let class = self.own.classes.get(name);
        let follows = class.is_some_and(|class| class.is_record || is_base);
        if !self.is_quiet && follows && !self.declared.contains(name) {
            self.note(at, "this has to be declared further above");
        }
    }

    /// Whether a procedure or class begins here.
    fn begins_procedure(&self) -> bool {
        let mut at = self.at;
        while matches!(self.word_at(at), "PUBLIC" | "PRIVATE" | "STATIC") {
            at += 1;
        }
        let next = self.word_at(at + 1);
        match self.word_at(at) {
            // `Sub As Integer` is a member, and `Sub As(i)` a method.
            "SUB" | "FUNCTION" if next == "AS" => self.word_at(at + 2).is_empty(),
            "SUB" | "FUNCTION" | "CLASS" => !next.is_empty() && next != "AS",
            "PROPERTY" => matches!(next, "GET" | "SET"),
            _ => false,
        }
    }

    /// `Class name As other ... End Class`
    fn class(&mut self, is_public: Option<bool>, names: &mut HashMap<String, Role>) -> Result<()> {
        let from = self.at;
        self.at += 1;
        let at = self.at;
        let (name, _) = self.new_name()?;
        let mut base = None;
        self.could_be(&["As"]);
        if self.take_word("AS") {
            self.find_base();
            let at = self.at;
            let word = self.word().to_string();
            if word.is_empty() {
                return self.missing("the name of a class");
            }
            self.at += 1;
            if !self.is_quiet && matches!(self.class_of(&word), ClassOf::Missing) {
                self.unknown_class(at);
            }
            self.is_declared_before(at, &word, true);
            base = Some(word);
        }
        self.begin_class(&name, base, is_public, false);
        // Classes have names of their own, so a variable can be called the same.
        self.is_in_library(&name, at);
        if names.insert(format!("Class {name}"), Role::Sub).is_some() {
            self.note(at, TWICE);
        }
        self.finish(false);
        let outer = self.class.replace(name);
        let mut members = HashMap::new();
        loop {
            while self.at < self.tokens.len() && self.is_end() {
                self.at += 1;
            }
            let line = self.at;
            if self.at >= self.tokens.len()
                || self.word() == "CLASS" && !self.word_at(line + 1).is_empty()
            {
                self.note(from, "this Class has no End Class");
                break;
            }
            if self.word() == "END" && self.word_at(line + 1) == "CLASS" {
                self.at += 2;
                break;
            }
            if self.class_statement(&mut members).is_ok() {
                self.finish(false);
            }
            self.skip_statement(line);
        }
        self.class = outer;
        Ok(())
    }

    fn class_statement(&mut self, members: &mut HashMap<String, Role>) -> Result<()> {
        let from = self.at;
        let mut is_public = None;
        // `Public As Integer` is a member with this name.
        let is_name = |s: &Self| s.word_at(s.at + 1) == "AS" && s.word_at(s.at + 2) != "AS";
        while !is_name(self) {
            match self.word() {
                "PUBLIC" => is_public = Some(true),
                "PRIVATE" => is_public = Some(false),
                "STATIC" => self.note(self.at, "nothing can be static in a class"),
                _ => break,
            }
            self.at += 1;
        }
        let has_prefix = self.at != from;
        match has_prefix {
            true => self.could_be(&["Function", "Property", "Sub"]),
            false => self.could_be(&[
                "End Class",
                "Function",
                "Private",
                "Property",
                "Public",
                "Sub",
            ]),
        }
        self.find_behind("END", &["Class"]);
        if self.word() == "PROPERTY" && self.is_here(self.at + 1) {
            self.at += 1;
            return self.missing("Get or Set");
        }
        if self.begins_procedure() {
            return self.procedure(is_public, Some(()), members);
        }
        match self.word() {
            "DECLARE" if self.word_at(self.at + 1) != "AS" => {
                // The method itself follows.
                while !self.is_end() {
                    self.at += 1;
                }
                Ok(())
            }
            "DIM" | "CONST" | "TYPE" | "OPTION" | "USE" if self.word_at(self.at + 1) != "AS" => {
                self.fail(from, "this statement is not possible in a class")
            }
            "END" if self.word_at(self.at + 1) != "AS" => {
                self.fail(from, "this ends nothing, as its beginning is missing")
            }
            _ => self.variables(is_public, Place::Class, members),
        }
    }

    /// A procedure with its lines.
    fn procedure(
        &mut self,
        is_public: Option<bool>,
        in_class: Option<()>,
        names: &mut HashMap<String, Role>,
    ) -> Result<()> {
        let from = self.at;
        while matches!(self.word(), "PUBLIC" | "PRIVATE" | "STATIC") {
            self.at += 1;
        }
        let keyword = self.at;
        let role = self.role()?;
        self.find_new_procedure(role, in_class.is_some());
        let at = self.at;
        let word = self.word();
        let header = self.header(role, in_class.is_some());
        let (procedure, is_right) = match header {
            Ok(procedure) => (procedure, true),
            Err(Reported) => {
                let procedure = Procedure {
                    role,
                    name: word.to_string(),
                    parameters: Vec::new(),
                    is_foreign: true,
                    result: Variable::new(Type::Unknown),
                };
                (procedure, false)
            }
        };
        let procedure = Rc::new(procedure);
        let name = procedure.name.clone();
        if !name.is_empty() {
            self.declare_name(names, &name, role, at);
        }
        let meaning = match role {
            Role::PropertyGet | Role::PropertySet => Meaning::Property(Property {
                variable: procedure.result.clone(),
                can_get: role == Role::PropertyGet,
                can_set: role == Role::PropertySet,
                has_parameters: !procedure.parameters.is_empty(),
            }),
            _ if is_right => Meaning::Procedure(procedure.clone()),
            _ => Meaning::Variable(Variable::new(Type::Unknown)),
        };
        match in_class {
            Some(()) => self.add_member(&name, is_public, meaning),
            None => self.add(&name, is_public, meaning),
        }
        if is_right {
            self.finish(false);
        }
        while !self.is_end() {
            self.at += 1;
        }
        let mut body = Body {
            procedure: Some(procedure.clone()),
            begin: keyword,
            ..Body::default()
        };
        for parameter in &procedure.parameters {
            let meaning = Meaning::Variable(parameter.variable.clone());
            body.names.insert(parameter.name.clone(), meaning);
        }
        let _ = from;
        self.lines(body, keyword, role);
        Ok(())
    }

    fn header(&mut self, role: Role, in_class: bool) -> Result<Procedure> {
        let (name, suffix) = match self.kind() {
            // Methods can be called like words of the language.
            Kind::Word(name, suffix) if in_class => {
                self.at += 1;
                (name.clone(), *suffix)
            }
            _ => self.new_name()?,
        };
        let parameters = self.parameters(false)?;
        let result = self.result(role, suffix)?;
        // `Sub New(a), Base(a)`
        if in_class && name == "NEW" && self.take(",") {
            self.at += 1;
            if self.is("(") {
                let mut depth = 0;
                while !self.is_end() {
                    depth += i32::from(self.is("(")) - i32::from(self.is(")"));
                    self.at += 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
        }
        Ok(Procedure {
            role,
            name,
            parameters,
            is_foreign: false,
            result,
        })
    }

    /// The lines of a procedure up to its end.
    fn lines(&mut self, mut body: Body, keyword: usize, role: Role) {
        let (name, end) = match role {
            Role::Sub => ("Sub", "SUB"),
            Role::Function => ("Function", "FUNCTION"),
            _ => ("Property", "PROPERTY"),
        };
        if self.is_quiet {
            while self.at < self.tokens.len() {
                let is_end = self.word() == "END"
                    && matches!(self.word_at(self.at + 1), "SUB" | "FUNCTION" | "PROPERTY");
                if self.begins_line() && (is_end || self.begins_other(self.at)) {
                    self.at += 2 * usize::from(is_end);
                    return;
                }
                self.at += 1;
            }
            return;
        }
        self.find_labels(&mut body);
        self.forget_objects();
        self.body = Some(body);
        let mut blocks: Vec<Block> = Vec::new();
        loop {
            while self.at < self.tokens.len() && self.is_end() {
                self.at += 1;
            }
            let from = self.at;
            let is_over = self.at >= self.tokens.len();
            if is_over || self.begins_other(from) {
                self.close_all(&mut blocks);
                self.note(keyword, &format!("this {name} has no End {name}"));
                break;
            }
            let after = self.word_at(from + 1);
            if self.word() == "END" && matches!(after, "SUB" | "FUNCTION" | "PROPERTY") {
                self.close_all(&mut blocks);
                if after != end {
                    self.note(from + 1, &format!("End {name} is expected here"));
                }
                self.at += 2;
                break;
            }
            self.find_part_of_block(&blocks, name);
            if self.statement(&mut blocks, false).is_ok() {
                self.finish(false);
            }
            self.skip_statement(from);
        }
        self.with.clear();
        self.body = None;
    }

    /// What can stand at the beginning of a line, and behind `End` and `Exit`.
    fn find_part_of_block(&mut self, blocks: &[Block], procedure: &str) {
        if self.search.is_none() {
            return;
        }
        let end = blocks.last().map_or("End", |b| b.kind.names().1);
        let end_of_procedure = format!("End {procedure}");
        let words: &[&str] = match blocks.last() {
            None => &[&end_of_procedure],
            Some(block) => match block.kind {
                BlockKind::If if !block.is_last => &["Else", "ElseIf", end],
                BlockKind::Select if !block.is_last => &["Case", "Case Else", end],
                _ => &[end],
            },
        };
        let is_in_select = blocks
            .last()
            .is_some_and(|b| b.kind == BlockKind::Select && b.name.is_none());
        self.find_statement(words, is_in_select);
        let end = end.strip_prefix("End ").unwrap_or(procedure);
        self.find_behind("END", &[end]);
        let kinds = [
            (BlockKind::Do, "Do"),
            (BlockKind::For, "For"),
            (BlockKind::ForAll, "ForAll"),
        ];
        let has = |kind: BlockKind| blocks.iter().any(|b| b.kind == kind);
        let words = kinds.iter().filter(|(kind, _)| has(*kind));
        let words: Vec<_> = words.map(|k| k.1).chain([procedure]).collect();
        self.find_behind("EXIT", &words);
    }

    /// Whether another procedure begins, as the end of this one is missing.
    fn begins_other(&self, at: usize) -> bool {
        let is_class = self.word_at(at) == "CLASS";
        let ends_class = self.word_at(at) == "END" && self.word_at(at + 1) == "CLASS";
        ends_class || self.begins_line() && !is_class && self.begins_procedure()
    }

    fn close_all(&mut self, blocks: &mut Vec<Block>) {
        while let Some(block) = blocks.pop() {
            if !block.is_doubtful {
                let (begin, end) = block.kind.names();
                self.note(block.at, &format!("this {begin} has no {end}"));
            }
            self.leave(&block);
        }
    }

    fn leave(&mut self, block: &Block) {
        if block.kind == BlockKind::With {
            self.with.pop();
        }
        if let (BlockKind::ForAll, Some(name), Some(body)) =
            (block.kind, &block.name, &mut self.body)
        {
            body.names.remove(name);
            body.aliases.insert(name.clone());
        }
    }

    /// Whether a label is here.
    fn label(&self, at: usize) -> Option<&str> {
        let is_first = at == 0 || self.tokens[at - 1].is_end();
        let word = self.word_at(at);
        let has_colon = matches!(self.tokens.get(at + 1)?.kind, Kind::Colon);
        let is_label = is_first && has_colon && !word.is_empty() && !words::is_reserved(word);
        is_label.then_some(word)
    }

    fn find_labels(&mut self, body: &mut Body) {
        for at in self.at..self.tokens.len() {
            let is_end = matches!(self.word_at(at + 1), "SUB" | "FUNCTION" | "PROPERTY");
            if self.word_at(at) == "END" && self.tokens[at - 1].is_end() && is_end {
                break;
            }
            if let Some(label) = self.label(at) {
                if !body.labels.insert(label.to_string()) {
                    self.note(at, "this label is already there");
                }
            }
        }
    }

    fn label_name(&mut self) -> Result<()> {
        let at = self.at;
        let word = self.word();
        if word.is_empty() || words::is_reserved(word) {
            return self.missing("the name of a label");
        }
        self.find_label();
        self.at += 1;
        if !self.body.as_ref().is_some_and(|b| b.labels.contains(word)) {
            self.note(at, "there is no such label in this procedure");
        }
        Ok(())
    }

    /// The statements in one line after `Then` or `Else`.
    fn in_line(&mut self) -> Result<()> {
        let mut blocks = Vec::new();
        loop {
            while matches!(self.kind(), Kind::Colon) {
                self.at += 1;
            }
            if matches!(self.kind(), Kind::End) || self.word() == "ELSE" {
                break;
            }
            let from = self.at;
            if self.word() == "END" && blocks.is_empty() {
                let after = self.word_at(from + 1);
                if matches!(after, "IF" | "SUB" | "FUNCTION") {
                    break;
                }
            }
            self.nested(|checker| checker.statement(&mut blocks, true))?;
            self.finish(true);
            if self.at == from {
                break;
            }
        }
        self.close_all(&mut blocks);
        Ok(())
    }

    fn statement(&mut self, blocks: &mut Vec<Block>, in_line: bool) -> Result<()> {
        let from = self.at;
        if in_line {
            self.find_statement(&[], false);
        }
        if self.label(from).is_some() {
            self.at += 2;
            return Ok(());
        }
        self.stop = None;
        let Kind::Word(word, _) = self.kind() else {
            if self.is(".") {
                return self.assign_or_call();
            }
            return self.missing("a statement");
        };
        let is_in_select = blocks
            .last()
            .is_some_and(|b| b.kind == BlockKind::Select && b.name.is_none());
        if is_in_select && !matches!(word.as_str(), "CASE" | "END") {
            blocks.last_mut().expect("there is one").name = Some(String::new());
            self.note(from, "Case is expected here");
        }
        match word.as_str() {
            "IF" => self.if_(blocks, in_line),
            "ELSEIF" => {
                self.at += 1;
                self.part_of_if(blocks, from, false)?;
                let condition = self.condition();
                self.could_be(&["Then"]);
                condition?;
                self.expect_word("THEN")
            }
            "ELSE" => {
                self.at += 1;
                self.part_of_if(blocks, from, true)?;
                match self.word() == "IF" {
                    true => self.fail(self.at, "ElseIf in one word is needed here"),
                    false => Ok(()),
                }
            }
            "SELECT" => {
                self.at += 1;
                self.open(blocks, BlockKind::Select, from, |s| {
                    s.expect_word("CASE")?;
                    let value = s.expression()?;
                    s.number_or_text(&value);
                    Ok(None)
                })
            }
            "CASE" => self.case(blocks),
            "FOR" => {
                self.at += 1;
                let result = self.open(blocks, BlockKind::For, from, Self::for_);
                if let Some((last, outer)) = blocks.split_last() {
                    let is_same = |b: &Block| {
                        b.kind == BlockKind::For && b.name == last.name && b.name.is_some()
                    };
                    if result.is_ok() && outer.iter().any(is_same) {
                        self.note(
                            from + 1,
                            "this variable is already used by a 'For' around this",
                        );
                    }
                }
                result
            }
            "FORALL" => {
                self.at += 1;
                self.open(blocks, BlockKind::ForAll, from, Self::for_all)
            }
            "NEXT" => self.next(blocks),
            "DO" => {
                self.at += 1;
                self.open(blocks, BlockKind::Do, from, |s| {
                    let has = s.until()?;
                    Ok(has.then(String::new))
                })
            }
            "LOOP" => {
                self.at += 1;
                let has_condition = blocks.last().is_some_and(|b| b.name.is_some());
                self.close(blocks, BlockKind::Do, from)?;
                if self.is_end() || has_condition {
                    return Ok(());
                }
                self.until().map(|_| ())
            }
            "WHILE" => {
                self.at += 1;
                self.open(blocks, BlockKind::While, from, |s| {
                    s.condition().map(|()| None)
                })
            }
            "WEND" => {
                self.at += 1;
                self.close(blocks, BlockKind::While, from)
            }
            "WITH" => {
                self.at += 1;
                self.with.push((Type::Unknown, None));
                self.open(blocks, BlockKind::With, from, |s| {
                    let value = s.expression()?;
                    if value.variable.type_.is_scalar() && value.is_one() {
                        s.note(value.name, "this is no object");
                    }
                    s.with.pop();
                    let object = s.object_of(&value);
                    s.with.push((value.variable.type_, object));
                    Ok(None)
                })
            }
            "END" => {
                let kind = match self.word_at(from + 1) {
                    "IF" => BlockKind::If,
                    "SELECT" => BlockKind::Select,
                    "FORALL" => BlockKind::ForAll,
                    "WITH" => BlockKind::With,
                    "TYPE" | "CLASS" => {
                        return self.fail(from, "this ends nothing, as its beginning is missing")
                    }
                    _ => {
                        self.at += 1;
                        return self.command(from, "01");
                    }
                };
                self.at += 2;
                self.close(blocks, kind, from)
            }
            _ => self.simple(from, word, blocks),
        }
    }

    fn open(
        &mut self,
        blocks: &mut Vec<Block>,
        kind: BlockKind,
        at: usize,
        read: impl FnOnce(&mut Self) -> Result<Option<String>>,
    ) -> Result<()> {
        let result = read(self);
        let (name, is_doubtful, result) = match result {
            Ok(name) => (name, false, Ok(())),
            Err(Reported) => (Some(String::new()), false, Err(Reported)),
        };
        blocks.push(Block {
            kind,
            at,
            is_doubtful,
            name,
            is_last: false,
        });
        result
    }

    fn close(&mut self, blocks: &mut Vec<Block>, kind: BlockKind, at: usize) -> Result<()> {
        let (begin, end) = kind.names();
        if !blocks.iter().any(|b| b.kind == kind) {
            // The beginning can be a line with a mistake.
            let message = format!("this {end} has no {begin}");
            return self.fail(at, &message);
        }
        while let Some(block) = blocks.pop() {
            self.leave(&block);
            if block.kind == kind {
                break;
            }
            if !block.is_doubtful {
                let (begin, end) = block.kind.names();
                self.note(block.at, &format!("this {begin} has no {end}"));
            }
        }
        Ok(())
    }

    fn condition(&mut self) -> Result<()> {
        let value = self.expression()?;
        self.number_or_text(&value);
        Ok(())
    }

    fn number_or_text(&mut self, value: &Value) {
        if value.is_one() && self.is_object(&value.variable.type_) {
            self.note(value.name, "a number or text is needed, and no object");
        }
        self.has_result(value);
    }

    /// `While` or `Until` and a condition, if they are there.
    fn until(&mut self) -> Result<bool> {
        self.could_be(&["Until", "While"]);
        if self.take_word("WHILE") || self.take_word("UNTIL") {
            self.condition()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn if_(&mut self, blocks: &mut Vec<Block>, in_line: bool) -> Result<()> {
        let from = self.at;
        self.at += 1;
        let condition = self.condition();
        self.could_be(&["Then"]);
        let result = condition.and_then(|()| match self.word() {
            "GOTO" => Ok(()),
            "THEN" => {
                self.at += 1;
                Ok(())
            }
            _ => self.missing("Then"),
        });
        if result.is_err() {
            // The last word of the line tells whether a block begins.
            while !matches!(self.kind(), Kind::End) {
                self.at += 1;
            }
            let ends_so = self.word_at(self.at - 1) == "THEN";
            let has_then = (from..self.at).any(|at| self.word_at(at) == "THEN");
            if ends_so || !has_then {
                blocks.push(Block {
                    kind: BlockKind::If,
                    at: from,
                    is_doubtful: !ends_so,
                    name: None,
                    is_last: false,
                });
            }
            return Err(Reported);
        }
        if matches!(self.kind(), Kind::End) {
            if in_line {
                return self.fail(from, "an If with several lines cannot begin in another If");
            }
            blocks.push(Block {
                kind: BlockKind::If,
                at: from,
                is_doubtful: false,
                name: None,
                is_last: false,
            });
            return Ok(());
        }
        self.in_line()?;
        if self.take_word("ELSE") {
            self.in_line()?;
        }
        Ok(())
    }

    fn part_of_if(&mut self, blocks: &mut Vec<Block>, at: usize, is_else: bool) -> Result<()> {
        if !blocks.iter().any(|b| b.kind == BlockKind::If) {
            let name = if is_else { "Else" } else { "ElseIf" };
            return self.fail(at, &format!("this {name} has no If"));
        }
        while blocks.last().is_some_and(|b| b.kind != BlockKind::If) {
            if let Some(block) = blocks.pop() {
                let (begin, end) = block.kind.names();
                self.note(block.at, &format!("this {begin} has no {end}"));
                self.leave(&block);
            }
        }
        if let Some(block) = blocks.last_mut() {
            if block.is_last {
                return self.fail(at, "this If already has an Else");
            }
            block.is_last = is_else;
        }
        Ok(())
    }

    fn case(&mut self, blocks: &mut Vec<Block>) -> Result<()> {
        let from = self.at;
        self.at += 1;
        if !blocks.iter().any(|b| b.kind == BlockKind::Select) {
            return self.fail(from, "this Case has no Select Case");
        }
        while blocks.last().is_some_and(|b| b.kind != BlockKind::Select) {
            if let Some(block) = blocks.pop() {
                let (begin, end) = block.kind.names();
                self.note(block.at, &format!("this {begin} has no {end}"));
                self.leave(&block);
            }
        }
        if self.is_here(self.at) {
            self.find_name(Need::Value);
            self.could_be(&["Else", "Is"]);
        }
        let is_else = self.word() == "ELSE";
        if let Some(block) = blocks.last_mut() {
            block.name = Some(String::new());
            if block.is_last {
                self.note(from, "Case Else has to be the last one");
            } else {
                block.is_last = is_else;
            }
        }
        if is_else {
            self.at += 1;
            return Ok(());
        }
        loop {
            if self.take_word("IS") {
                match self.kind() {
                    Kind::Symbol("<" | ">" | "=" | "<=" | ">=" | "=<" | "=>" | "<>" | "><") => {
                        self.at += 1;
                    }
                    _ if self.word() == "LIKE" => self.at += 1,
                    _ => return self.missing("a comparison"),
                }
                self.expression()?;
            } else {
                self.expression()?;
                self.could_be(&["To"]);
                if self.take_word("TO") {
                    self.expression()?;
                }
            }
            if !self.take(",") {
                return Ok(());
            }
        }
    }

    fn for_(&mut self) -> Result<Option<String>> {
        let at = self.at;
        let name = self.word().to_string();
        if name.is_empty() || words::is_reserved(&name) {
            return self.missing("a variable");
        }
        let value = self.reference()?;
        // Notes accepts strings with a length.
        let is_text = value.variable.type_ == Type::String && !value.variable.has_length;
        let is_wrong = is_text || self.is_object(&value.variable.type_) || !value.is_one();
        if is_wrong {
            self.note(at, "the variable of 'For' has to be a number");
        }
        self.expect("=")?;
        self.condition()?;
        self.expect_word("TO")?;
        self.condition()?;
        self.could_be(&["Step"]);
        if self.take_word("STEP") {
            self.condition()?;
        }
        Ok(Some(name))
    }

    fn for_all(&mut self) -> Result<Option<String>> {
        let at = self.at;
        let (name, _) = self.new_name()?;
        self.expect_word("IN")?;
        let value = self.expression()?;
        self.has_result(&value);
        let type_ = &value.variable.type_;
        let is_user_object = match type_ {
            Type::Named(class) => {
                matches!(self.class_of(class), ClassOf::Own(_)) || class == "NOTESDOCUMENT"
            }
            _ => type_.is_scalar(),
        };
        if value.is_one() && is_user_object {
            self.note(value.name, "this is no array, list or collection");
        }
        let collection = match type_ {
            Type::Named(class) => classes::find(class),
            _ => None,
        };
        let object = collection.and_then(|class| classes::class(class).element());
        let element = match (value.variable.shape, object) {
            (Shape::One, Some(object)) => Type::Named(classes::class(object).name.to_string()),
            (Shape::One, None) => self.elements_of(&value),
            _ => value.variable.type_,
        };
        let is_known = self
            .body
            .as_ref()
            .is_some_and(|b| b.names.contains_key(&name));
        if is_known {
            self.note(at, "the name after 'ForAll' has to be a new one");
            return Ok(Some(String::new()));
        }
        if let Some(body) = &mut self.body {
            let mut element = Variable::new(element);
            element.is_fixed = true;
            body.names.insert(name.clone(), Meaning::Variable(element));
        }
        Ok(Some(name))
    }

    fn next(&mut self, blocks: &mut Vec<Block>) -> Result<()> {
        let from = self.at;
        self.at += 1;
        loop {
            let at = self.at;
            let name = self.word().to_string();
            let wanted = blocks.last().filter(|b| b.kind == BlockKind::For);
            let wanted = wanted.and_then(|b| b.name.clone()).unwrap_or_default();
            if !name.is_empty() && name != "ELSE" {
                self.reference()?;
                if name != wanted && !wanted.is_empty() {
                    self.note(at, "this is not the variable of the innermost 'For'");
                }
            }
            self.close(blocks, BlockKind::For, from)?;
            if name.is_empty() || !self.take(",") {
                return Ok(());
            }
        }
    }

    /// Statements that begin no block.
    fn simple(&mut self, from: usize, word: &str, blocks: &[Block]) -> Result<()> {
        // `date(1)` and such cannot be here, but some words can be set.
        let follows_equals = self.tokens.get(from + 1).is_some_and(|t| t.is("="));
        if follows_equals && matches!(word, "DATE" | "TIME" | "ERR") {
            self.at += 2;
            return self.condition();
        }
        if let (Some(counts), None) = (words::command(word), self.meaning(word)) {
            self.at += 1;
            return self.command(from, counts);
        }
        match word {
            "ME" => self.assign_or_call(),
            "DIM" => {
                self.at += 1;
                self.variables(None, Place::Body, &mut HashMap::new())
            }
            "STATIC" => {
                if self.class.is_some() {
                    self.note(from, "a method cannot have static variables");
                }
                self.at += 1;
                self.variables(None, Place::Body, &mut HashMap::new())
            }
            "CONST" => {
                self.at += 1;
                self.constants(None, Place::Body, &mut HashMap::new())
            }
            "REDIM" => {
                self.at += 1;
                self.redim()
            }
            "SET" => {
                self.at += 1;
                self.set()
            }
            "CALL" => {
                self.at += 1;
                self.call()
            }
            "LET" => {
                self.at += 1;
                self.assign()
            }
            "GOTO" | "GOSUB" => {
                self.at += 1;
                self.label_name()
            }
            "RETURN" => {
                self.at += 1;
                Ok(())
            }
            "EXIT" => {
                self.at += 1;
                self.exit(blocks)
            }
            "ON" => {
                self.at += 1;
                self.on()
            }
            "RESUME" => {
                self.at += 1;
                self.find_label();
                self.could_be(&["Next"]);
                match self.kind() {
                    Kind::Number(Some(number)) if *number == 0.0 => self.at += 1,
                    Kind::Number(_) => return self.fail(self.at, "only 0 is possible here"),
                    _ if self.word() == "NEXT" => self.at += 1,
                    _ if self.is_end() || self.word() == "ELSE" => {}
                    _ => return self.label_name(),
                }
                Ok(())
            }
            "ERASE" => {
                self.at += 1;
                self.erase()
            }
            "DELETE" => {
                self.at += 1;
                let value = self.reference()?;
                if value.is_one() && value.variable.type_.is_scalar() {
                    self.note(value.name, "only objects can be deleted");
                }
                Ok(())
            }
            "PRINT" | "WRITE" | "INPUT" | "LINE" | "OPEN" | "CLOSE" | "GET" | "PUT" | "SEEK"
            | "LOCK" | "UNLOCK" | "WIDTH" | "NAME" => {
                self.at += 1;
                self.with_file(word)
            }
            "LSET" | "RSET" => {
                self.at += 1;
                self.assign()
            }
            "MID" | "MIDB" | "MIDC" | "MIDBP" => {
                self.at += 1;
                let arguments = self.arguments()?;
                self.check_count(from, "23", arguments.len());
                self.expect("=")?;
                self.condition()
            }
            "PUBLIC" | "PRIVATE" | "DECLARE" | "OPTION" | "USE" | "USELSX" | "TYPE" | "CLASS"
            | "SUB" | "FUNCTION" | "PROPERTY" => self.fail(from, NOT_IN_PROCEDURE),
            "ISDEFINED" | "CREATEOBJECT" | "GETOBJECT"
                if !follows_equals && !self.has_member_behind(from) =>
            {
                self.at += 1;
                self.command(from, "9")
            }
            "ISDEFINED" | "CREATEOBJECT" | "GETOBJECT" | "TEXT" => self.assign_or_call(),
            _ if words::is_function(word) => {
                self.fail(from, "the result of this function has to be used")
            }
            _ if words::is_reserved(word) => self.missing("a statement"),
            _ => self.assign_or_call(),
        }
    }

    /// Whether a member of the result of a function follows.
    fn has_member_behind(&self, from: usize) -> bool {
        let (end, _) = self.chain(from);
        (from..end).any(|at| self.is_at(at, "."))
    }

    fn command(&mut self, at: usize, counts: &str) -> Result<()> {
        let mut count = 0;
        // Notes takes everything in the parentheses behind it.
        let is_message = matches!(self.word_at(at), "MSGBOX" | "MESSAGEBOX");
        let begin = self.at + usize::from(is_message && self.is("("));
        self.find_call_of_function(begin, self.word_at(at));
        if !self.is_end() && self.word() != "ELSE" {
            let values = self.values("")?;
            count = values.len();
            let is_checked = !(is_message && self.tokens[at + 1].is("("));
            for value in values.iter().flatten().take(1).filter(|_| is_checked) {
                self.number_or_text(value);
            }
        }
        self.check_count(at, counts, count);
        Ok(())
    }

    fn exit(&mut self, blocks: &[Block]) -> Result<()> {
        let at = self.at;
        let word = self.word();
        self.at += 1;
        let kind = match word {
            "FOR" => BlockKind::For,
            "FORALL" => BlockKind::ForAll,
            "DO" => BlockKind::Do,
            "SUB" | "FUNCTION" | "PROPERTY" => {
                let role = self
                    .body
                    .as_ref()
                    .and_then(|b| b.procedure.as_ref())
                    .map(|p| p.role);
                let (is_right, name) = match role {
                    Some(Role::Sub) => (word == "SUB", "Sub"),
                    Some(Role::Function) => (word == "FUNCTION", "Function"),
                    _ => (word == "PROPERTY", "Property"),
                };
                return match is_right {
                    true => Ok(()),
                    false => self.fail(at, &format!("Exit {name} is needed here")),
                };
            }
            _ => {
                self.at = at;
                return self.missing("Sub, Function, Property, Do, For or ForAll");
            }
        };
        // In one line with `If`, the blocks around it are not known.
        let is_inside = blocks.iter().any(|b| b.kind == kind) || self.is_inside(at, kind);
        match is_inside {
            true => Ok(()),
            false => {
                let name = kind.names().0;
                self.fail(at, &format!("this is only possible in '{name}'"))
            }
        }
    }

    /// Whether the word of a block is in front of a place in this procedure.
    fn is_inside(&self, at: usize, kind: BlockKind) -> bool {
        let word = kind.names().0.to_uppercase();
        let mut at = at - 1;
        while at > 0 {
            at -= 1;
            let begins = at == 0 || self.tokens[at - 1].is_end();
            let is_end = begins && self.word_at(at) == "END";
            if is_end && matches!(self.word_at(at + 1), "SUB" | "FUNCTION" | "PROPERTY") {
                return false;
            }
            let has_line = self.tokens[at].line == self.tokens[at + 1].line || begins;
            if self.word_at(at) == word && has_line {
                return true;
            }
        }
        false
    }

    fn on(&mut self) -> Result<()> {
        if self.is_here(self.at) {
            self.find_name(Need::Value);
            self.could_be(&["Error", "Event"]);
        }
        match self.word() {
            "ERROR" => {
                self.at += 1;
                if self.is_here(self.at) {
                    self.find_name(Need::Value);
                    self.could_be(&["GoTo", "Resume Next"]);
                }
                if !matches!(self.word(), "GOTO" | "GOSUB" | "RESUME") {
                    let value = self.expression()?;
                    let is_variable = value.source != Source::Other;
                    if is_variable && value.variable.type_ != Type::Unknown && self.is_complete {
                        self.note(value.name, "the number of the error has to be a constant");
                    }
                }
                if self.take_word("RESUME") {
                    return self.expect_word("NEXT");
                }
                self.could_be(&["GoTo", "Resume Next"]);
                if !self.take_word("GOTO") && !self.take_word("GOSUB") {
                    return self.missing("GoTo or Resume");
                }
                if matches!(self.kind(), Kind::Number(Some(number)) if *number == 0.0) {
                    self.at += 1;
                    return Ok(());
                }
                self.label_name()
            }
            "EVENT" => {
                self.at += 1;
                self.find_event();
                let event = self.word();
                if event.is_empty() {
                    return self.missing("the name of an event");
                }
                self.at += 1;
                self.expect_word("FROM")?;
                let value = self.reference()?;
                if value.is_one() && value.variable.type_.is_scalar() {
                    self.note(value.name, "this is no object");
                }
                let is_remove = self.word() == "REMOVE";
                if !is_remove && self.word() != "CALL" {
                    return self.missing("Call or Remove");
                }
                self.at += 1;
                if is_remove && self.is_end() {
                    return Ok(());
                }
                self.find_name(Need::Call);
                let at = self.at;
                let name = self.word();
                if name.is_empty() {
                    return self.missing("the name of a Sub");
                }
                self.at += 1;
                let class = match &value.variable.type_ {
                    Type::Named(class) if value.is_one() => class.as_str(),
                    _ => "",
                };
                match self.meaning(name) {
                    None if self.is_complete => self.note(at, "there is no Sub with this name"),
                    Some(Meaning::Procedure(procedure)) => {
                        // The first parameter is the object itself.
                        let count = events::find(class, event)
                            .map(|index| events::event(index).parameters.len() + 1);
                        if procedure.role != Role::Sub {
                            self.note(at, "this has to be a Sub");
                        } else if count.is_some_and(|count| count != procedure.parameters.len()) {
                            self.note(at, "the Sub has not the parameters of this event");
                        }
                    }
                    _ => {}
                }
                Ok(())
            }
            _ => {
                self.condition()?;
                if !self.take_word("GOTO") && !self.take_word("GOSUB") {
                    return self.missing("GoTo or GoSub");
                }
                loop {
                    self.label_name()?;
                    if !self.take(",") {
                        return Ok(());
                    }
                }
            }
        }
    }

    fn erase(&mut self) -> Result<()> {
        loop {
            let value = self.reference()?;
            // An element of a list can be erased, too.
            let is_variable = matches!(self.tokens[self.at - 1].kind, Kind::Word(..));
            // So can the element of a `ForAll`.
            let is_element = value.variable.is_fixed;
            let is_scalar = value.is_one() && value.variable.type_.is_scalar();
            if is_variable && is_scalar && !is_element {
                self.note(value.name, "only arrays and lists can be erased");
            }
            if !self.take(",") {
                return Ok(());
            }
        }
    }

    fn redim(&mut self) -> Result<()> {
        self.take_word("PRESERVE");
        loop {
            let at = self.at;
            let is_member =
                self.last_parenthesis(at) != at + 1 || self.word() == "ME" || self.is(".");
            let mut known = None;
            if is_member {
                // The bounds are the arguments after the last name.
                self.stop = Some(self.last_parenthesis(at));
                let value = self.reference();
                self.stop = None;
                known = Some(value?.variable);
            } else {
                let (name, _) = self.new_name()?;
                if let Some(meaning) = self.meaning(&name) {
                    match meaning {
                        Meaning::Variable(variable) => known = Some(variable),
                        _ => self.note(at, "this is no array"),
                    }
                }
            }
            if !self.is("(") {
                return self.fail(at, "ReDim needs the bounds in parentheses");
            }
            let mut variable = self.bounds(false)?;
            if variable.shape == Shape::Array(None) {
                self.note(at, "ReDim needs the bounds in parentheses");
            }
            let has_type = self.word() == "AS";
            let type_ = self.type_of_name(None, false)?.0;
            if self.take("*") {
                self.length()?;
            }
            match known {
                Some(known) => {
                    let can_change = match known.shape {
                        Shape::Array(_) => !known.is_fixed,
                        Shape::List => false,
                        Shape::One => matches!(known.type_, Type::Variant | Type::Unknown),
                    };
                    let is_other = known.shape != Shape::One
                        && known.type_ != Type::Unknown
                        && type_ != Type::Unknown
                        && has_type
                        && known.type_ != type_;
                    if !can_change {
                        self.note(at, "this is no array whose size can be changed");
                    } else if is_other {
                        self.note(at, "the array is declared with another type");
                    }
                }
                None => {
                    let name = self.word_at(at).to_string();
                    variable.type_ = type_;
                    variable.shape = Shape::Array(None);
                    if let Some(body) = &mut self.body {
                        body.names.insert(name, Meaning::Variable(variable));
                    }
                }
            }
            if !self.take(",") {
                return Ok(());
            }
        }
    }

    /// The last parenthesis that belongs to a name with its members.
    fn last_parenthesis(&self, from: usize) -> usize {
        self.chain(from).1.unwrap_or(from)
    }

    /// The end of a name with its members and parentheses, and where the last
    /// parenthesis begins if it ends with one.
    fn chain(&self, from: usize) -> (usize, Option<usize>) {
        let mut at = from;
        let mut last = None;
        while let Some(token) = self.tokens.get(at) {
            match &token.kind {
                Kind::Word(..) if at == from || last_is_point(self, at) => last = None,
                // `Name .member` is a call with a member of the object of `With`.
                Kind::Symbol(".") if at > from && token.is_apart => break,
                Kind::Symbol("." | "..") => last = None,
                Kind::Symbol("(") => {
                    let begin = at;
                    let mut depth = 0;
                    while let Some(token) = self.tokens.get(at) {
                        depth += i32::from(token.is("(")) - i32::from(token.is(")"));
                        if depth == 0 || matches!(token.kind, Kind::End) {
                            break;
                        }
                        at += 1;
                    }
                    last = Some(begin);
                }
                _ => break,
            }
            at += 1;
        }
        (at, last)
    }

    /// The target of `=`.
    fn target(&mut self) -> Result<Value> {
        if !matches!(self.kind(), Kind::Word(..)) && !self.is(".") {
            return self.missing("a variable");
        }
        let value = self.reference()?;
        if !self.is("=") {
            return self.missing("'='");
        }
        match value.source {
            Source::Variable | Source::Property => {}
            // Its value is set where it is read.
            Source::ReadOnly if self.is_result(&value) => {}
            Source::ReadOnly => self.note(value.name, "this property can only be read"),
            // An element of an array that a function returns.
            Source::Call if value.variable.type_ == Type::Unknown => {}
            Source::Call if matches!(value.variable.type_, Type::Variant) => {}
            // `Me.f` in the function `f`.
            Source::Call | Source::Procedure if self.is_result(&value) => {}
            _ => self.note(value.name, "only a variable or property can get a value"),
        }
        Ok(value)
    }

    fn set(&mut self) -> Result<()> {
        self.find_name(Need::Target);
        let target = self.target()?;
        self.at += 1;
        let value = self.expression()?;
        self.has_result(&value);
        self.keep_object(&target, &value);
        let is_scalar = |v: &Value| v.is_one() && v.variable.type_.is_scalar();
        // What is calculated with variants is possible here, also with constants
        // that are variants.
        let is_variant = (value.from..self.at).any(|at| {
            let word = self.word_at(at);
            word == "NULL"
                || words::is_calculated(word)
                || match self.meaning(word) {
                    Some(Meaning::Constant(..)) => true,
                    Some(Meaning::Variable(variable)) => !variable.type_.is_scalar(),
                    _ => false,
                }
        });
        if is_scalar(&target) || is_scalar(&value) && !is_variant {
            let place = if is_scalar(&target) { &target } else { &value };
            self.note(place.name, "'Set' is only for objects");
            return Ok(());
        }
        if value.is_one() && target.is_one() {
            self.check_store(&target.variable.type_, &value, true);
        }
        Ok(())
    }

    /// A method or Sub has no result that could be used.
    pub fn has_result(&mut self, value: &Value) {
        if value.source == Source::Procedure {
            // Notes takes `x.f` in the function `f` for its result.
            if self.is_result(value) {
                return;
            }
            self.note(value.name, "arguments are missing");
        } else if value.variable.type_ == Type::None && !self.is_at(value.from, ".") {
            // Notes does not notice it in `With`.
            self.note(value.name, "this has no result");
        }
    }

    fn assign(&mut self) -> Result<()> {
        let target = self.target()?;
        self.at += 1;
        let value = self.expression()?;
        self.has_result(&value);
        let wanted = &target.variable;
        if !target.is_one() {
            let is_own = target.source == Source::Variable;
            if is_own && wanted.type_ != Type::Unknown {
                self.note(target.name, "an array or list cannot be set as a whole");
            }
            return Ok(());
        }
        let is_variable = target.source == Source::Variable;
        if is_variable && self.is_object(&wanted.type_) {
            self.note(
                target.from,
                "'Set' is needed in front, as this is an object",
            );
            return Ok(());
        }
        if !value.is_one() {
            if wanted.type_.is_scalar() {
                self.note(value.name, "an array or list cannot be used here");
            }
            return Ok(());
        }
        let is_object =
            self.is_object(&value.variable.type_) || value.variable.type_ == Type::Nothing;
        if is_object && is_variable && wanted.type_ == Type::Variant {
            self.note(
                target.from,
                "'Set' is needed in front, as the value is an object",
            );
            return Ok(());
        }
        self.check_store(&wanted.type_.clone(), &value, false);
        Ok(())
    }

    /// The name after `Call` with its arguments in parentheses.
    fn call(&mut self) -> Result<()> {
        let at = self.at;
        let word = self.word();
        let is_command = words::is_reserved(word) && word != "ME";
        if word.is_empty() && !self.is(".") || is_command && self.meaning(word).is_none() {
            return self.missing("the name of a Sub, Function or method");
        }
        self.find_name(Need::Call);
        let count = self.problems.len();
        // The class of a method of the base class is found below.
        let is_known = self.is_known_name(word)
            || self.tokens.get(at + 1).is_some_and(|t| t.is(".."))
            || class_constants::find(word).is_some();
        let value = self.reference()?;
        if self.is("=") {
            return self.fail(self.at, "a value cannot be set after 'Call'");
        }
        if !self.is_end() && self.word() != "ELSE" {
            return self.fail(self.at, "arguments after 'Call' have to be in parentheses");
        }
        if self.problems.len() == count {
            match is_known {
                true => self.is_callable(at, &value),
                // The form that shares the action can have it.
                false if self.is_part => {
                    self.inform(at, "there is no Sub or object with this name here");
                }
                false => self.note(at, "there is no Sub or object with this name"),
            }
        }
        Ok(())
    }

    fn is_callable(&mut self, from: usize, value: &Value) {
        if self.is_own_name(value) {
            return;
        }
        let is_plain = self.at == from + 1 && !self.tokens[from].is(".");
        match value.source {
            Source::Procedure => self.note(value.name, "arguments are missing"),
            Source::Variable if value.variable.type_ == Type::Unknown && !self.is_complete => {}
            Source::Variable if is_plain || value.variable.type_ != Type::Unknown => {
                self.note(
                    value.name,
                    "there is no Sub, Function or method with this name",
                );
            }
            Source::ReadOnly | Source::Property if value.variable.type_ != Type::Unknown => {
                self.note(value.name, "this is a property and no method");
            }
            _ => {}
        }
    }

    /// Whether a value is the name of the function that is read, which can also
    /// call itself.
    fn is_own_name(&self, value: &Value) -> bool {
        value.name == value.from && self.is_result(value)
    }

    /// Whether a value has the name of the procedure that is read.
    pub fn is_result(&self, value: &Value) -> bool {
        self.is_running(value.name)
    }

    /// Whether a word is the name of the procedure that is read.
    pub fn is_running(&self, at: usize) -> bool {
        let procedure = self.body.as_ref().and_then(|b| b.procedure.as_ref());
        procedure.is_some_and(|p| p.name == self.word_at(at))
    }

    /// A statement that begins with a name.
    fn assign_or_call(&mut self) -> Result<()> {
        let from = self.at;
        let (end, last) = self.chain(from);
        let next = self.tokens.get(end);
        if next.is_some_and(|t| t.is("=")) {
            return self.assign();
        }
        let is_over = next.map_or(true, super::lexer::Token::is_end) || self.word_at(end) == "ELSE";
        let count = self.problems.len();
        if let (Some(at), true) = (last, is_over) {
            if self.count_arguments(at) != 1 {
                let value = self.reference()?;
                let is_element = value.source == Source::Variable;
                if self.problems.len() == count && !is_element {
                    self.note(at, "'Call' is needed in front, or no parentheses");
                }
                return Ok(());
            }
        }
        // Parentheses around the only argument are a part of it.
        self.stop = Some(last.unwrap_or(end));
        let is_known = self.is_known(from);
        let value = self.reference();
        self.stop = None;
        let mut value = value?;
        if self.problems.len() != count {
            return Err(Reported);
        }
        if !is_known {
            return self.fail(from, "there is no Sub or statement with this name");
        }
        if is_over && last.is_none() {
            self.is_callable(from, &value);
            return Ok(());
        }
        let is_variable = value.source == Source::Variable && !self.is_own_name(&value);
        if is_variable && value.variable.type_ != Type::Unknown {
            return self.fail(self.at, "'=' is expected here");
        }
        if let Some(callee) = &value.callee {
            self.find_call_of_callee(self.at, value.name, callee);
        }
        let arguments = self.values("")?;
        if self.is_own_name(&value) {
            // A procedure can call itself.
            let procedure = self.body.as_ref().and_then(|b| b.procedure.clone());
            value.callee = procedure.map(Callee::Own);
        }
        match &value.callee {
            Some(Callee::Own(procedure)) => {
                self.check_arguments(value.name, &procedure.clone(), &arguments);
            }
            Some(Callee::Notes(slots)) => self.check_slots(value.name, slots, &arguments),
            None => {}
        }
        Ok(())
    }

    /// Whether the name that a statement begins with has a meaning.
    fn is_known(&self, at: usize) -> bool {
        let word = self.word_at(at);
        let is_alone = !self
            .tokens
            .get(at + 1)
            .is_some_and(|t| t.is(".") || t.is(".."));
        !is_alone || self.is_known_name(word)
    }

    fn is_known_name(&self, word: &str) -> bool {
        !self.is_complete || word == "ME" || word.is_empty() || {
            let is_own = self.body.as_ref().and_then(|b| b.procedure.as_ref());
            is_own.is_some_and(|p| p.name == word)
                || self.meaning(word).is_some()
                || words::is_function(word)
        }
    }

    fn count_arguments(&self, at: usize) -> usize {
        let (mut depth, mut count) = (0, 1);
        if self.tokens.get(at + 1).is_some_and(|t| t.is(")")) {
            return 0;
        }
        for token in &self.tokens[at..] {
            depth += i32::from(token.is("(")) - i32::from(token.is(")"));
            count += usize::from(depth == 1 && token.is(","));
            if depth == 0 || matches!(token.kind, Kind::End) {
                break;
            }
        }
        count
    }

    /// Statements that read or write files, and `Print`.
    fn with_file(&mut self, word: &str) -> Result<()> {
        let has_number = self.is("#");
        match word {
            "PRINT" | "WRITE" => {
                if has_number {
                    self.number_of_file()?;
                    if word == "PRINT" || !self.is_end() {
                        self.expect(",")?;
                    }
                } else if word == "WRITE" {
                    return self.missing("'#' and the number of a file");
                }
                while !self.is_end() && self.word() != "ELSE" {
                    if self.take(",") || word == "PRINT" && self.take(";") {
                        continue;
                    }
                    if matches!(self.word(), "TAB" | "SPC") {
                        self.at += 1;
                        self.arguments()?;
                        continue;
                    }
                    self.condition()?;
                }
                Ok(())
            }
            "INPUT" | "LINE" => {
                if word == "LINE" {
                    self.expect_word("INPUT")?;
                }
                if !self.is("#") {
                    // The suffix can be the sign in front of the number.
                    let is_suffix =
                        matches!(self.tokens[self.at - 1].kind, Kind::Word(_, Some('#')));
                    if !is_suffix {
                        return self.missing("'#' and the number of a file");
                    }
                }
                self.number_of_file()?;
                self.expect(",")?;
                loop {
                    self.reference()?;
                    if word == "LINE" || !self.take(",") {
                        return Ok(());
                    }
                }
            }
            "OPEN" => self.open_file(),
            "CLOSE" => {
                while !self.is_end() && self.word() != "ELSE" {
                    self.number_of_file()?;
                    if !self.take(",") {
                        break;
                    }
                }
                Ok(())
            }
            "GET" | "PUT" => {
                self.number_of_file()?;
                self.expect(",")?;
                if !self.is(",") {
                    self.condition()?;
                }
                self.expect(",")?;
                self.reference().map(|_| ())
            }
            "LOCK" | "UNLOCK" => {
                self.number_of_file()?;
                if self.take(",") {
                    if self.word() != "TO" {
                        self.condition()?;
                    }
                    if self.take_word("TO") {
                        self.condition()?;
                    }
                }
                Ok(())
            }
            "NAME" => {
                self.condition()?;
                self.expect_word("AS")?;
                self.condition()
            }
            _ => {
                self.number_of_file()?;
                self.expect(",")?;
                self.condition()
            }
        }
    }

    fn number_of_file(&mut self) -> Result<()> {
        self.take("#");
        self.condition()
    }

    fn open_file(&mut self) -> Result<()> {
        self.condition()?;
        if self.take_word("FOR") {
            match self.word() {
                "INPUT" | "OUTPUT" | "APPEND" | "BINARY" | "RANDOM" => self.at += 1,
                _ => return self.missing("Input, Output, Append, Binary or Random"),
            }
        }
        if self.take_word("ACCESS") {
            if !self.take_word("READ") && self.word() != "WRITE" {
                return self.missing("Read or Write");
            }
            self.take_word("WRITE");
        }
        if self.take_word("LOCK") {
            if !self.take_word("READ") && self.word() != "WRITE" {
                return self.missing("Read or Write");
            }
            self.take_word("WRITE");
        } else {
            self.take_word("SHARED");
        }
        self.expect_word("AS")?;
        self.number_of_file()?;
        while matches!(self.word(), "LEN" | "CHARSET") {
            self.at += 1;
            self.expect("=")?;
            self.condition()?;
        }
        Ok(())
    }
}

fn last_is_point(checker: &Checker<'_>, at: usize) -> bool {
    at > 0 && matches!(checker.tokens[at - 1].kind, Kind::Symbol("." | ".."))
}

/// A property can have a part to read it and one to set it.
fn joined(known: Option<Meaning>, new: Meaning) -> Meaning {
    match (known, new) {
        (Some(Meaning::Property(known)), Meaning::Property(new)) => Meaning::Property(Property {
            can_get: known.can_get || new.can_get,
            can_set: known.can_set || new.can_set,
            ..new
        }),
        (_, new) => new,
    }
}

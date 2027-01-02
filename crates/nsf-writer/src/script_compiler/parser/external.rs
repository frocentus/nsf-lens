//! `Declare` for a function of a library of the operating system.

use super::*;

impl Parser<'_> {
    /// Reads `Declare Function Name Lib "file" Alias "name" (...) As ...`.
    pub(super) fn read_external(
        &mut self,
        public: bool,
        is_function: bool,
        name: &str,
        suffix: Option<Type>,
    ) -> Result<()> {
        if builtins::is_statement_or_function(name) {
            return Err(format!("{name} is the name of a function already"));
        }
        if self.known(name).is_some() || self.undeclared.contains(name) {
            return Err(format!("{name} is used for something else already"));
        }
        let id = self.script.names.add(name);
        self.expect_word("LIB")?;
        let library = self.constant_text()?;
        let library_id = self.script.names.add(&library);
        let alias = match self.accept_word("ALIAS") {
            true => {
                let alias = self.constant_text()?;
                Some(self.script.names.add(&alias))
            }
            false => None,
        };
        self.expect("(")?;
        let mut parameters = Vec::new();
        let mut types: Vec<(u16, u16)> = Vec::new();
        if !self.accept(")") {
            loop {
                let by_value = self.accept_word("BYVAL");
                let (name, suffix) = self.name()?;
                self.script.names.add(&name);
                let shape = match self.accept("(") {
                    true => {
                        self.expect(")")?;
                        Shape::Array(0)
                    }
                    false => Shape::Single,
                };
                let (type_, number) = self.external_type(&name, suffix, by_value, false)?;
                if by_value
                    && (shape != Shape::Single || matches!(type_, Type::Record(_) | Type::Own(_)))
                {
                    return Err("this cannot be passed by value".into());
                }
                let number = number | shape.number(type_) & !type_.number();
                let class = self.class_of(type_);
                types.push((number | if by_value { BY_VALUE } else { 0 }, class));
                parameters.push(Parameter {
                    type_,
                    shape,
                    by_value,
                });
                if !self.accept(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        let mut number = NO_RESULT;
        let mut result = None;
        if is_function {
            let (type_, found) = self.external_type(name, suffix, true, true)?;
            if matches!(type_, Type::Variant | Type::Currency | Type::Record(_)) {
                return Err("a function of another library cannot return this".into());
            }
            number = found;
            result = Some(type_);
        } else if suffix.is_some() {
            return Err("a Sub has no type".into());
        }
        let by_value = if result == Some(Type::String) {
            BY_VALUE
        } else {
            0
        };
        let class = result.map_or(0, |type_| self.class_of(type_));
        let numbers = types.iter().map(|(number, _)| *number).collect();
        types.insert(0, (number | by_value, class));
        // Without another name it is the one that the source has.
        let alias = alias.unwrap_or_else(|| match self.spelled.get(name) {
            Some(name) => self.script.names.add(name),
            None => id,
        });
        let flags = if public { PUBLIC } else { 0 };
        let symbol = self.script.declarations.add_external(
            flags,
            (id, name),
            (number, alias, library_id),
            &types,
        );
        self.script.late.push(super::Late::Library);
        let returned = result.map_or(Returned::Nothing, Returned::Value);
        self.procedures.insert(name.to_string(), returned);
        let imported = (name.to_string(), Symbol::At(symbol), result, parameters);
        self.script.externals.insert(name.to_string(), numbers);
        self.script.imported.push(imported);
        Ok(())
    }

    /// Reads a text, or the name of a constant for one.
    fn constant_text(&mut self) -> Result<String> {
        if let Some(Token::Word(name, None)) = self.peek() {
            self.import(name)?;
        }
        let text = match self.peek() {
            Some(Token::Text(text)) => Some(text.clone()),
            Some(Token::Word(name, None)) => match self.known(name) {
                Some(Known::Constant(Value::String(text), _)) => Some(text.clone()),
                _ => None,
            },
            _ => None,
        };
        self.position += 1;
        text.ok_or_else(|| "the name of a library or function is missing".into())
    }

    /// Reads a type, and returns its number. Some are only possible here.
    fn external_type(
        &mut self,
        name: &str,
        suffix: Option<Type>,
        by_value: bool,
        is_result: bool,
    ) -> Result<(Type, u16)> {
        let word = |index: usize| match self.tokens().get(self.position + index) {
            Some(Token::Word(word, None)) => word.as_str(),
            _ => "",
        };
        let special = match (word(0), word(1), word(2)) {
            ("AS", "ANY", _) if !is_result => Some((2, Type::Variant, ANY)),
            ("AS", "LMBCS", "STRING") if by_value => Some((3, Type::String, LMBCS)),
            ("AS", "UNICODE", "STRING") if by_value => Some((3, Type::String, UNICODE)),
            _ => None,
        };
        if let Some((count, type_, number)) = special {
            if suffix.is_some() {
                return Err("the name already has a type".into());
            }
            self.position += count;
            return Ok((type_, number));
        }
        let has_type = suffix.is_some() || self.peek_word() == Some("AS");
        if !has_type && self.default_type(name) != Type::Variant {
            return Err("a parameter needs a type behind DefInt and similar".into());
        }
        let type_ = self.type_of("", suffix)?;
        Ok((type_, type_.number()))
    }
}

/// The types that only these functions have, and that of a Sub.
pub const ANY: u16 = 8;
pub const UNICODE: u16 = 0x16;
pub const LMBCS: u16 = 0x26;
pub const NO_RESULT: u16 = 0x0A;

/// A function of the script language that Notes declares like these. Their
/// names can also belong to something else.
pub struct Runtime {
    pub name: &'static str,
    result: Type,
    pub number: u16,
    pub parameters: &'static [u16],
}

const TEXT: u16 = 0x0806;
const RUNTIME: [Runtime; 3] = [
    Runtime {
        name: "CREATEOBJECT",
        result: Type::Variant,
        number: 0,
        parameters: &[TEXT],
    },
    Runtime {
        name: "GETOBJECT",
        result: Type::Variant,
        number: 1,
        parameters: &[TEXT | OPTIONAL, TEXT | OPTIONAL],
    },
    Runtime {
        name: "ISDEFINED",
        result: Type::Integer,
        number: 3,
        parameters: &[TEXT],
    },
];

impl Runtime {
    pub fn find(name: &str) -> Option<&'static Self> {
        RUNTIME.iter().find(|function| function.name == name)
    }

    /// The types of the result and of the parameters.
    pub fn types(&self) -> Vec<(u16, u16)> {
        let mut types = vec![(self.result.number(), 0)];
        types.extend(self.parameters.iter().map(|&number| (number, 0)));
        types
    }
}

impl Parser<'_> {
    /// Declares such a function if a call follows.
    pub(super) fn import_runtime(&mut self, name: &str) {
        let Some(function) = Runtime::find(name) else {
            return;
        };
        let id = self.script.names.add(name);
        let symbol = Symbol::Late(self.script.late.len());
        self.script.late.push(Late::Runtime(id, function));
        self.procedures
            .insert(name.to_string(), Returned::Value(function.result));
        let numbers = function.parameters.to_vec();
        self.script.externals.insert(name.to_string(), numbers);
        let parameter = Parameter {
            type_: Type::String,
            shape: Shape::Single,
            by_value: true,
        };
        let parameters = vec![parameter; function.parameters.len()];
        let imported = (name.to_string(), symbol, Some(function.result), parameters);
        self.script.imported.push(imported);
    }
}

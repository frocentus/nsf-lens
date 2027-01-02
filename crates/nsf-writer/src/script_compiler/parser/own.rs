//! Reads own classes and types, and the use of their members.

use super::*;

const NEW: &str = "NEW";
const DELETE: &str = "DELETE";

/// The names that Notes also allows for the methods of a class.
const METHOD_NAMES: [&str; 2] = [NEW, DELETE];

fn word_of(token: Option<&Token>) -> &str {
    match token {
        Some(Token::Word(word, _)) => word,
        _ => "",
    }
}

/// Whether a name is a word of the language. A member can have it, but it stands
/// for the member only behind a dot.
fn is_word(name: &str) -> bool {
    RESERVED.contains(&name) || builtins::is_function(name) || Type::from_name(name).is_some()
}

fn is_same(left: &Parameter, right: &Parameter) -> bool {
    left.type_ == right.type_ && left.shape.is_like(right.shape) && left.by_value == right.by_value
}

fn are_same(left: &[Parameter], right: &[Parameter]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| is_same(left, right))
}

impl Parser<'_> {
    /// Finds the classes and their members, which can be used before they are
    /// declared.
    pub(super) fn find_classes(&mut self) {
        let mut public = self.public;
        // Those with a base class that can come from a library.
        let mut linked = Vec::new();
        for line in self.lines {
            if let [Token::Word(option, _), Token::Word(kind, _), ..] = &line.tokens[..] {
                public |= option == "OPTION" && kind == "PUBLIC";
            }
            if let Some((name, is_class)) = class_line(&line.tokens) {
                let is_public = match word_of(line.tokens.first()) {
                    "PUBLIC" => true,
                    "PRIVATE" => false,
                    _ => public,
                };
                let number = self.script.classes.len() as u16;
                let base = match &line.tokens[..] {
                    [.., Token::Word(as_, None), Token::Word(base, None)] if as_ == "AS" => {
                        let known = self.classes.get(base).copied();
                        if known.is_none() {
                            linked.push((usize::from(number), base.clone()));
                        }
                        known
                    }
                    _ => None,
                };
                self.classes.insert(name.to_string(), number);
                self.script.classes.push(Class {
                    name: name.to_string(),
                    is_record: !is_class,
                    is_public,
                    is_complete: false,
                    is_linked: false,
                    position: 0,
                    base,
                    members: Vec::new(),
                    size: 0,
                    packed: 0,
                    alignment: 0,
                });
            }
        }
        let count = self.script.classes.len();
        self.script.declarations.expect_classes(count);
        for (class, base) in linked {
            if let Ok(Some(Type::Own(base))) = self.linked_type(&base, true) {
                self.script.classes[class].base = Some(base);
            }
        }
        let mut class = 0;
        let mut inside = false;
        let mut in_procedure = false;
        for line in self.lines {
            let tokens = &line.tokens[..];
            if class_line(tokens).is_some() {
                inside = true;
            } else if inside && ends_class(tokens) {
                inside = false;
                class += 1;
            } else if inside {
                if word_of(tokens.first()) == "END" {
                    let word = word_of(tokens.get(1));
                    if matches!(word, "SUB" | "FUNCTION" | "PROPERTY") {
                        in_procedure = false;
                    }
                } else if !in_procedure && word_of(tokens.first()) != "DECLARE" {
                    in_procedure = self.find_member_line(class, tokens);
                }
            }
        }
    }

    /// Remembers the member that a line declares. Returns whether it begins a
    /// procedure.
    fn find_member_line(&mut self, class: usize, tokens: &[Token]) -> bool {
        let (word, rest) = match tokens {
            [Token::Word(word, _), rest @ ..] if word == "PUBLIC" || word == "PRIVATE" => {
                (word.as_str(), rest)
            }
            _ => ("", tokens),
        };
        let is_record = self.script.classes[class].is_record;
        let procedure = match word_of(rest.first()) {
            "SUB" | "FUNCTION" => 1,
            "PROPERTY" => 2,
            _ => 0,
        };
        let Some(Token::Word(name, suffix)) = rest.get(procedure) else {
            return false;
        };
        let returned = match self.returned(&rest[procedure.saturating_sub(1)..]) {
            Returned::Value(type_) => Some(type_),
            _ => None,
        };
        let old = &self.script.classes[class].members;
        let known = old.iter().position(|member| member.name == *name);
        let kind = match procedure {
            0 => MemberKind::Variable {
                type_: self.found_variable(rest, *suffix),
                offset: None,
            },
            1 => MemberKind::Method {
                result: returned.filter(|_| word_of(rest.first()) == "FUNCTION"),
                parameters: None,
            },
            _ => {
                let mut property = match known.map(|known| &old[known].kind) {
                    Some(MemberKind::Property(property)) => property.clone(),
                    _ => Property::default(),
                };
                match word_of(rest.get(1)) {
                    "GET" => property.can_get = true,
                    _ => property.can_set = true,
                }
                property.type_ = property.type_.or(returned);
                property.is_indexed |= matches!(
                    rest.get(3..5),
                    Some([Token::Symbol("("), second]) if *second != Token::Symbol(")")
                );
                MemberKind::Property(property)
            }
        };
        let member = ClassMember {
            name: name.clone(),
            kind,
            symbol: None,
            is_private: match procedure {
                0 => word != "PUBLIC" && !is_record,
                _ => word == "PRIVATE",
            },
        };
        match known {
            Some(known) => self.script.classes[class].members[known] = member,
            None => self.script.classes[class].members.push(member),
        }
        procedure > 0
    }

    /// The type of a variable, from the line that declares it.
    fn found_variable(&mut self, tokens: &[Token], suffix: Option<Type>) -> Option<(Type, Shape)> {
        let tokens = match tokens {
            [first @ .., Token::Symbol("*"), _] => first,
            _ => tokens,
        };
        let [.., Token::Word(as_, None), Token::Word(name, None)] = tokens else {
            return None;
        };
        if as_ != "AS" || suffix.is_some() {
            return None;
        }
        let type_ = self.found_type(name)?;
        let shape = match tokens.get(1) {
            Some(Token::Symbol("(")) => {
                let mut depth = 0;
                let mut dimensions = usize::from(tokens.get(2) != Some(&Token::Symbol(")")));
                let is_dynamic = dimensions == 0;
                for token in &tokens[1..] {
                    match token {
                        Token::Symbol("(") => depth += 1,
                        Token::Symbol(")") => depth -= 1,
                        Token::Symbol(",") if depth == 1 => dimensions += 1,
                        _ => {}
                    }
                }
                self.arrays.push(KnownArray {
                    late: usize::MAX,
                    dimensions,
                    is_dynamic,
                });
                Shape::Array(self.arrays.len() - 1)
            }
            Some(Token::Word(word, None)) if word == "LIST" => Shape::List,
            _ => Shape::Single,
        };
        Some((type_, shape))
    }

    fn found_type(&mut self, name: &str) -> Option<Type> {
        if let Some(&class) = self.classes.get(name) {
            return Some(match self.script.classes[usize::from(class)].is_record {
                true => Type::Record(class),
                false => Type::Own(class),
            });
        }
        if let Ok(Some(type_)) = self.linked_type(name, true) {
            return Some(type_);
        }
        let class = self.class_of_notes(name);
        class.map_or_else(|| Type::from_name(name), |c| Some(Type::Object(c)))
    }

    /// What a function returns, from the line that begins it.
    pub(super) fn returned(&mut self, tokens: &[Token]) -> Returned {
        let type_ = match tokens {
            [.., Token::Word(word, None), Token::Word(name, None)] if word == "AS" => {
                self.found_type(name)
            }
            _ => tokens.iter().find_map(|token| match token {
                Token::Word(word, _)
                    if matches!(
                        word.as_str(),
                        "PUBLIC" | "PRIVATE" | "STATIC" | "FUNCTION" | "GET" | "SET"
                    ) =>
                {
                    None
                }
                Token::Word(name, suffix) => Some(suffix.unwrap_or(self.default_type(name))),
                _ => None,
            }),
        };
        type_.map_or(Returned::Unknown, Returned::Value)
    }

    /// The own class or `Type` with a name.
    pub(super) fn own_type(&mut self, name: &str) -> Result<Option<Type>> {
        let Some(&number) = self.classes.get(name) else {
            let linked = self.linked_type(name, false)?;
            if linked.is_some() {
                self.script.names.add(name);
            }
            return Ok(linked);
        };
        self.script.names.add(name);
        let class = &self.script.classes[usize::from(number)];
        Ok(Some(match (class.is_record, class.is_complete) {
            (true, false) => return Err(format!("{name} is used before its declaration")),
            (true, true) => Type::Record(number),
            (false, _) => Type::Own(number),
        }))
    }

    /// Refuses a private class or `Type` for a variable that is public.
    pub(super) fn check_public_type(&self, type_: Type) -> Result<()> {
        match type_ {
            Type::Own(class) | Type::Record(class) if !self.class(class).is_public => {
                Err(format!("{} is private", self.class(class).name))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn class(&self, class: u16) -> &Class {
        &self.script.classes[usize::from(class)]
    }

    /// The class and those that it comes from.
    fn chain(&self, class: u16) -> impl Iterator<Item = u16> + '_ {
        std::iter::successors(Some(class), |class| self.class(*class).base)
    }

    /// The class that declares a member, and the number of the member in it.
    fn find_member(&self, class: u16, name: &str) -> Option<(u16, usize)> {
        self.chain(class).find_map(|class| {
            let members = &self.class(class).members;
            let member = members.iter().position(|member| member.name == name)?;
            Some((class, member))
        })
    }

    pub(super) fn member_mut(&mut self, class: u16, name: &str) -> Result<&mut ClassMember> {
        let class = &mut self.script.classes[usize::from(class)];
        let member = class.members.iter_mut().find(|member| member.name == name);
        member.ok_or_else(|| "this declaration cannot be compiled".into())
    }

    /// A variable of the class whose method is read, if it is declared.
    pub(super) fn field(&self, class: u16, name: &str) -> Option<&Known> {
        if is_word(name) {
            return None;
        }
        self.chain(class)
            .find_map(|class| self.fields.get(&(class, name.to_string())))
    }

    /// Whether the class whose method is read has a member with the name.
    pub(super) fn has_member(&self, name: &str) -> bool {
        let class = self.current.as_ref().and_then(|current| current.class);
        class
            .filter(|_| !is_word(name))
            .and_then(|class| self.find_member(class, name))
            .is_some_and(|(found, member)| self.is_visible(found, member))
    }

    /// The name of a member in its declaration.
    pub(super) fn member_name(&mut self) -> Result<(String, Option<Type>)> {
        match self.peek() {
            // It can also be a word of the language.
            Some(Token::Word(word, suffix)) => {
                let name = (word.clone(), *suffix);
                self.position += 1;
                Ok(name)
            }
            _ => self.name(),
        }
    }

    fn begin_class(&mut self, public: bool) -> Result<(u16, String)> {
        self.position += 1;
        let (name, suffix) = self.name()?;
        let number = self.classes.get(&name).copied();
        let number = number.filter(|_| suffix.is_none() && self.current.is_none());
        let number = number.ok_or("this class cannot be compiled")?;
        // Those for Java are hidden by own ones.
        let known = classes::find(&name).map(|class| classes::class(class).library);
        if known.is_some_and(|library| library != classes::Library::Java)
            || Type::from_name(&name).is_some()
        {
            return Err(format!("{name} is a type already"));
        }
        if self.class(number).position > 0 || self.found_twice(&name) {
            return Err(format!("{name} is declared twice"));
        }
        if public {
            let linked = self.script.libraries.find_class(&name);
            if linked.is_some_and(|(.., is_used)| is_used) {
                return Err(public_twice(&name));
            }
            self.public_classes.push(name.clone());
        }
        let id = self.script.names.add(&name);
        // A base class of a library is declared in front of it.
        if let [.., Token::Word(as_, None), Token::Word(base, None)] = self.tokens() {
            if as_ == "AS" && !self.classes.contains_key(base) {
                if let Some(base) = self.linked_type(base, false)? {
                    self.class_of(base);
                }
            }
        }
        let flags = if public { PUBLIC } else { 0 };
        let is_record = self.class(number).is_record;
        let declarations = &mut self.script.declarations;
        let position = declarations.add_class(number.into(), is_record, flags, (id, &name));
        let class = &mut self.script.classes[usize::from(number)];
        class.position = position;
        class.is_public = public;
        Ok((number, name))
    }

    fn found_twice(&self, name: &str) -> bool {
        let classes = self.script.classes.iter();
        classes.filter(|class| class.name == name).count() > 1
    }

    pub(super) fn read_class(&mut self, public: bool) -> Result<()> {
        let (number, name) = self.begin_class(public)?;
        if self.accept_word("AS") {
            let base = self.word()?;
            let base = match self.own_type(&base)? {
                Some(Type::Own(base)) if self.class(base).is_complete => base,
                _ => return Err(format!("{base} is no class that is declared already")),
            };
            if public && !self.class(base).is_public {
                return Err("a public class needs a public base class".into());
            }
            let size = self.class(base).size;
            let class = &mut self.script.classes[usize::from(number)];
            class.base = Some(base);
            class.size = size;
        }
        loop {
            self.next_line()?;
            let private = match self.peek_word() {
                Some("PUBLIC") => Some(false),
                Some("PRIVATE") => Some(true),
                _ => None,
            };
            if private.is_some() {
                self.position += 1;
            }
            match self.peek_word() {
                Some("END") if private.is_none() => {
                    self.position += 1;
                    self.expect_word("CLASS")?;
                    break;
                }
                Some("DECLARE") if private.is_none() => self.skip_member()?,
                Some("SUB" | "FUNCTION" | "PROPERTY") => {
                    self.read_procedure(!private.unwrap_or(false), false, Some(number))?;
                }
                Some(_) => self.read_field(number, !private.unwrap_or(true))?,
                None => return Err(format!("the end of the class {name} is missing")),
            }
        }
        for name in [NEW, DELETE] {
            if self.member_mut(number, name).is_err() {
                self.add_missing(number, name)?;
            }
        }
        let class = &mut self.script.classes[usize::from(number)];
        class.size = class.size.next_multiple_of(4);
        class.is_complete = true;
        let size = small(class.size).ok_or("the class is too large")?;
        let base = class.base;
        let place = |name| {
            let member = class.members.iter().find(|member| member.name == name);
            match member.and_then(|member| member.symbol) {
                Some(Symbol::At(position)) => position,
                _ => 0,
            }
        };
        let (new, delete) = (place(NEW), place(DELETE));
        let base = base.map_or(0, |base| self.script.declarations.own_class(base));
        let count = self.new_parameters(number).len() as u16;
        let parts = [base, new, delete, count];
        self.script
            .declarations
            .finish_class(number.into(), size, parts);
        Ok(())
    }

    /// The parameters of `New` in a class.
    fn new_parameters(&self, class: u16) -> Vec<Parameter> {
        let mut members = self.class(class).members.iter();
        match members.find(|member| member.name == NEW).map(|m| &m.kind) {
            Some(MemberKind::Method { parameters, .. }) => parameters.clone().unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Adds `New` or `Delete` to a class that does not have it.
    fn add_missing(&mut self, class: u16, name: &str) -> Result<()> {
        let base = self.class(class).base;
        if name == NEW && base.is_some_and(|base| !self.new_parameters(base).is_empty()) {
            return Err("the base class needs arguments, and so this one needs Sub New".into());
        }
        let use_ = self.base_use(class, name, Vec::new());
        let id = self.script.names.add(name);
        let place = Place::Own(class.into());
        let flags = MEMBER | PUBLIC;
        let declarations = &mut self.script.declarations;
        let (number, symbol) =
            declarations.add_procedure(place, PROCEDURE + 1, flags, (id, name), 0);
        let members = &mut self.script.classes[usize::from(class)].members;
        members.push(ClassMember {
            name: name.to_string(),
            kind: MemberKind::Method {
                result: None,
                parameters: Some(Vec::new()),
            },
            symbol: Some(Symbol::At(symbol)),
            is_private: false,
        });
        self.script.procedure_names.push(format!("{class}.{name}"));
        let (first, last) = match name {
            NEW => (use_.map(|use_| (use_, Vec::new())), None),
            _ => (None, use_),
        };
        self.script.procedures.push(Procedure {
            first,
            last,
            number,
            symbol,
            result: None,
            parameters: Vec::new(),
            labels: Vec::new(),
            body: None,
        });
        Ok(())
    }

    /// The call of `New` or `Delete` of the base class.
    pub(super) fn base_use(
        &self,
        class: u16,
        name: &str,
        arguments: Vec<Expression>,
    ) -> Option<Use> {
        let base = self.class(class).base?;
        let mut members = self.class(base).members.iter();
        Some(Use {
            owner: Owner::Base,
            class: base,
            member: members.position(|member| member.name == name)?,
            arguments,
        })
    }

    /// Reads the arguments for the base class behind those of `Sub New`. Without
    /// them, the parameters are passed on, whose places are returned.
    pub(super) fn read_base_call(&mut self, class: u16) -> Result<Option<Passed>> {
        let Some(base) = self.class(class).base else {
            return Ok(None);
        };
        if self.accept(",") {
            let name = self.word()?;
            if name != self.class(base).name {
                return Err(format!("{name} is not the base class"));
            }
            let arguments = self.new_arguments()?;
            return Ok(self
                .base_use(class, NEW, arguments)
                .map(|use_| (use_, Vec::new())));
        }
        let own = self.new_parameters(class);
        let needed = self.new_parameters(base);
        if !needed.is_empty() && !are_same(&own, &needed) {
            return Err("the base class needs other arguments than this New has".into());
        }
        let passed = match needed.is_empty() {
            true => Vec::new(),
            false => {
                let places = self.current.iter().flat_map(|current| &current.parameters);
                let is_whole = own.iter().map(|parameter| parameter.shape != Shape::Single);
                places.copied().zip(is_whole).collect()
            }
        };
        let use_ = self.base_use(class, NEW, Vec::new());
        Ok(use_.map(|use_| (use_, passed)))
    }

    pub(super) fn read_record(&mut self, public: bool) -> Result<()> {
        let (number, name) = self.begin_class(public)?;
        loop {
            self.next_line()?;
            match self.peek_word() {
                Some("END") if self.tokens().len() == 2 => {
                    self.position += 1;
                    self.expect_word("TYPE")?;
                    break;
                }
                Some(_) => self.read_field(number, true)?,
                None => return Err(format!("the end of the type {name} is missing")),
            }
        }
        let class = &mut self.script.classes[usize::from(number)];
        if class.members.is_empty() {
            return Err(format!("{name} is empty"));
        }
        class.size = class.size.next_multiple_of(class.alignment.max(1).into());
        class.is_complete = true;
        let sizes = [class.size, class.alignment.into(), class.packed];
        let mut flags = 0;
        let members = class.members.clone();
        for member in &members {
            if let MemberKind::Variable {
                type_: Some((type_, _)),
                ..
            } = member.kind
            {
                flags |= match type_ {
                    Type::String => HAS_TEXT,
                    Type::Record(other) => HAS_RECORDS | self.record_flags(other),
                    _ => 0,
                };
            }
        }
        self.record_flags.insert(number, flags);
        let mut numbers = [0; 3];
        for (number, size) in numbers.iter_mut().zip(sizes) {
            *number = small(size).ok_or("the type is too large")?;
        }
        self.script
            .declarations
            .finish_record(number.into(), numbers, flags);
        Ok(())
    }

    fn record_flags(&self, class: u16) -> u16 {
        self.record_flags.get(&class).copied().unwrap_or_default()
    }

    /// Reads the declaration of a method or property that comes later. Notes does
    /// not need it.
    fn skip_member(&mut self) -> Result<()> {
        self.position += 1;
        if matches!(self.peek_word(), Some("PUBLIC" | "PRIVATE")) {
            self.position += 1;
        }
        match self.word()?.as_str() {
            "SUB" | "FUNCTION" => {}
            "PROPERTY" if matches!(self.word()?.as_str(), "GET" | "SET") => {}
            _ => return Err("this declaration cannot be compiled yet".into()),
        }
        self.member_name()?;
        self.skip_parameters()
    }

    /// Reads a variable of a class or of a `Type`.
    fn read_field(&mut self, class: u16, public: bool) -> Result<()> {
        let (name, suffix) = self.member_name()?;
        if suffix.is_some() {
            return Err("a variable in a class needs As".into());
        }
        if matches!(
            name.as_str(),
            "NEW" | "DELETE" | "GET" | "SET" | "PUBLIC" | "PRIVATE" | "STATIC"
        ) {
            return Err(format!("{name} is no name for a variable"));
        }
        let id = self.script.names.add(&name);
        let is_record = self.class(class).is_record;
        let bounds = match self.accept("(") {
            true => Some(self.bounds()?),
            false => None,
        };
        let is_list = bounds.is_none() && self.accept_word("LIST");
        if self.peek_word() != Some("AS") {
            return Err("AS is missing".into());
        }
        let type_ = self.type_and_length(&name, None)?;
        if self.peek().is_some() {
            return Err("the end of this line cannot be compiled".into());
        }
        if public && !is_record && self.class(class).is_public {
            self.check_public_type(type_)?;
        }
        let is_dynamic = bounds.as_ref().is_some_and(Vec::is_empty);
        if is_record && (is_list || is_dynamic || type_.is_object()) {
            return Err(format!("{name} is not valid in a Type"));
        }
        if self.member_mut(class, &name)?.symbol.is_some() {
            return Err(format!("{name} is declared twice"));
        }
        if self
            .class(class)
            .base
            .is_some_and(|base| self.find_member(base, &name).is_some())
        {
            return Err(format!("{name} is in the base class already"));
        }
        let Some((found, shape)) = (match &self.member_mut(class, &name)?.kind {
            MemberKind::Variable { type_, .. } => *type_,
            _ => return Err(format!("{name} is declared twice")),
        }) else {
            return Err("this declaration cannot be compiled yet".into());
        };
        if found != type_ {
            return Err("this declaration cannot be compiled yet".into());
        }
        let mut element = 0;
        let (size, alignment) = match &bounds {
            Some(bounds) => {
                let (size, layout) = self.array_layout(type_, bounds, is_dynamic)?;
                element = size;
                layout
            }
            None if is_list => (4, 4),
            None => self.layout(type_),
        };
        let packed = match type_ {
            Type::Record(other) => {
                let counts = bounds.iter().flatten().map(|(_, count)| u32::from(*count));
                counts.fold(self.class(other).packed, u32::saturating_mul)
            }
            _ => size,
        };
        // Only a Type has the values of another one without more space.
        let doubled = matches!(type_, Type::Record(_)) && !is_record && !is_list;
        let used = if doubled {
            size.saturating_mul(2)
        } else {
            size
        };

        let length = std::mem::take(&mut self.length);
        let own_class = self.class_of(type_).max(length);
        let this = &mut self.script.classes[usize::from(class)];
        let offset = this.size.next_multiple_of(alignment.max(1).into());
        this.size = offset.saturating_add(used);
        this.packed = this.packed.saturating_add(packed);
        this.alignment = this.alignment.max(alignment);
        let offset = small(offset).filter(|_| this.size < 0xFF00);
        let offset = offset.ok_or("the class is too large")?;

        let flags = MEMBER | if public { PUBLIC } else { 0 } | if is_dynamic { DYNAMIC } else { 0 };
        let fixed = if length > 0 { FIXED } else { 0 };
        let rest = [shape.number(type_) | fixed, offset, own_class];
        let place = Place::Own(class.into());
        let declarations = &mut self.script.declarations;
        let symbol = declarations.add(place, VARIABLE, flags, (id, &name), rest);
        if let Type::Own(own) | Type::Record(own) = type_ {
            declarations.use_class(symbol, own);
        }
        if let (Shape::Array(array), Some(bounds)) = (shape, bounds) {
            declarations.add_array_place();
            self.arrays[array].late = self.script.late.len();
            self.script.late.push(Late::Array(Array {
                variable: Symbol::At(symbol),
                size: element,
                bounds,
            }));
        }
        let members = &mut self.script.classes[usize::from(class)].members;
        let index = members.iter().position(|member| member.name == name);
        let index = index.ok_or("this member cannot be compiled yet")?;
        members[index].symbol = Some(Symbol::At(symbol));
        members[index].kind = MemberKind::Variable {
            type_: Some((type_, shape)),
            offset: Some(offset),
        };
        let variable = Variable {
            type_,
            shape,
            storage: Storage::Member,
            symbol: Symbol::Member(class, index),
        };
        if length > 0 {
            self.lengths.insert(variable.symbol, length);
        }
        self.fields.insert((class, name), Known::Variable(variable));
        Ok(())
    }

    /// Compares a method with one of the same name in the base classes.
    pub(super) fn check_method(
        &mut self,
        class: u16,
        name: &str,
        kind: Procedural,
        result: Option<Type>,
        parameters: &[Parameter],
    ) -> Result<()> {
        if METHOD_NAMES.contains(&name) {
            return match kind {
                Procedural::Sub if name == NEW || parameters.is_empty() => Ok(()),
                _ => Err(format!("{name} cannot be declared like this")),
            };
        }
        let base = self.class(class).base;
        let Some((base, member)) = base.and_then(|base| self.find_member(base, name)) else {
            return Ok(());
        };
        self.use_linked(base, member);
        let same = match &self.class(base).members[member].kind {
            MemberKind::Method {
                result: other,
                parameters: Some(others),
            } => {
                matches!(kind, Procedural::Sub | Procedural::Function)
                    && *other == result
                    && are_same(others, parameters)
            }
            MemberKind::Property(property) => {
                let mut others = property.parameters.iter().flatten();
                matches!(kind, Procedural::Get | Procedural::Set)
                    && property.type_ == result
                    && others.all(|others| are_same(others, parameters))
            }
            _ => false,
        };
        match same {
            true => Ok(()),
            false => Err(format!(
                "{name} is declared in another way in the base class"
            )),
        }
    }

    /// Declares one part of a property. The other one gets its place, too.
    pub(super) fn add_property(
        &mut self,
        class: u16,
        (id, name): (u16, &str),
        kind: Procedural,
        flags: u16,
        type_: Option<Type>,
        parameters: Vec<Parameter>,
    ) -> Result<(usize, u16)> {
        let is_private = flags & PUBLIC == 0;
        let member = self.member_mut(class, name)?;
        let was_private = member.symbol.map(|_| member.is_private);
        let MemberKind::Property(mut property) = member.kind.clone() else {
            return Err(format!("{name} is declared twice"));
        };
        if was_private.is_some_and(|was_private| was_private != is_private) {
            return Err(format!("both parts of {name} must be declared alike"));
        }
        let is_new = was_private.is_none();
        let place = Place::Own(class.into());
        let part = (kind, type_, parameters);
        let symbol = self.add_part(&mut property, is_new, place, flags, (id, name), part)?;
        let member = self.member_mut(class, name)?;
        member.symbol = Some(Symbol::At(property.places[0].1));
        member.is_private = is_private;
        member.kind = MemberKind::Property(property);
        Ok(symbol)
    }

    /// The same for a property that is in no class.
    pub(super) fn add_script_property(
        &mut self,
        name: (u16, &str),
        kind: Procedural,
        flags: u16,
        type_: Option<Type>,
        parameters: Vec<Parameter>,
    ) -> Result<(usize, u16)> {
        let known = self.properties.get(name.1);
        let known = known.and_then(|property| property.parts.clone());
        let is_new = known.is_none();
        let (mut property, was) = known.unwrap_or_default();
        if !is_new && was != flags {
            return Err(format!("both parts of {} must be declared alike", name.1));
        }
        let part = (kind, type_, parameters);
        let symbol = self.add_part(&mut property, is_new, Place::Module, flags, name, part)?;
        if let Some(known) = self.properties.get_mut(name.1) {
            known.parts = Some((property, flags));
        }
        Ok(symbol)
    }

    /// Declares one part of a property, and both if it is the first one.
    fn add_part(
        &mut self,
        property: &mut Property,
        is_new: bool,
        place: Place,
        flags: u16,
        (id, name): (u16, &str),
        (kind, type_, parameters): (Procedural, Option<Type>, Vec<Parameter>),
    ) -> Result<(usize, u16)> {
        let type_ = type_.ok_or("a property needs a type")?;
        if is_new {
            property.type_ = Some(type_);
            let declarations = &mut self.script.declarations;
            property.places = declarations.add_property(place, flags, (id, name), type_.number());
        } else if property.type_ != Some(type_) {
            return Err(format!("both parts of {name} must be declared alike"));
        }
        let index = usize::from(kind == Procedural::Set);
        if let Some(others) = &property.parameters[1 - index] {
            if !are_same(others, &parameters) {
                return Err(format!("both parts of {name} need the same parameters"));
            }
        }
        let has_parameters = !parameters.is_empty();
        let count = parameters.len() as u16;
        property.parameters[index] = Some(parameters);
        let property_get_is_missing = property.parameters[0].is_none();
        let property_places = property.places;
        let place = property.places[index];
        let declarations = &mut self.script.declarations;
        declarations.use_property(place.1, has_parameters);
        if kind == Procedural::Set && property_get_is_missing {
            declarations.expect_parameters(property_places[0], count);
        }
        Ok(place)
    }

    /// Whether a name stands for a property of the script that is in no class.
    pub(super) fn is_script_property(&self, name: &str) -> bool {
        self.properties.contains_key(name)
            && self.known(name).is_none()
            && !self.is_use(name, false)
    }

    /// Whether a name stands for a method or a property of the class whose
    /// method is read. In a function, its own name is its result, but not with
    /// parentheses.
    pub(super) fn is_use(&self, name: &str, open: bool) -> bool {
        let Some(current) = &self.current else {
            return false;
        };
        let Some(class) = current.class else {
            return false;
        };
        if is_word(name) {
            return false;
        }
        let calls_itself = current.name == name
            && (open && current.kind == Procedural::Function || self.is_behind_call(name));
        if current.known.contains_key(name) && !calls_itself {
            return false;
        }
        self.find_member(class, name)
            .is_some_and(|(class, member)| {
                let kind = &self.class(class).members[member].kind;
                !matches!(kind, MemberKind::Variable { .. })
            })
    }

    /// Whether a name is the first behind `Call`, where that of the function
    /// that is read does not stand for its result. This is so only for the
    /// first `Call` of a script.
    pub(super) fn is_behind_call(&self, name: &str) -> bool {
        let is_function = self.current.as_ref().is_some_and(|current| {
            !self.has_call && current.name == name && current.kind == Procedural::Function
        });
        // The name is the next token, or the one that was read last.
        let is_call = |end: usize| {
            let start = end.checked_sub(2);
            let words = start.and_then(|start| self.tokens().get(start..end));
            words.is_some_and(|words| {
                word_of(words.first()) == "CALL" && word_of(words.last()) == name
            })
        };
        is_function && (is_call(self.position + 1) || is_call(self.position))
    }

    /// Reads a call of the function of a class whose code is read. It has no
    /// `Call`, and arguments unless there are no parameters.
    pub(super) fn read_recursion(&mut self, name: &str) -> Result<Option<StatementKind>> {
        let Some(current) = &self.current else {
            return Ok(None);
        };
        let (Some(class), Procedural::Function) = (current.class, current.kind) else {
            return Ok(None);
        };
        let own = current.name.clone();
        let has_parameters = !current.parameters.is_empty();
        let tokens = self.tokens().get(self.position..).unwrap_or_default();
        let length = match tokens {
            [Token::Word(me, None), Token::Symbol("."), Token::Word(word, None), next, ..]
                if me == "ME" && *word == own && *next != Token::Symbol("=") =>
            {
                3
            }
            [Token::Word(..), rest @ ..]
                if name == own && rest.first() != Some(&Token::Symbol("=")) =>
            {
                1
            }
            _ => return Ok(None),
        };
        let is_part = matches!(tokens.get(length), Some(Token::Symbol("." | "(")));
        if is_part || has_parameters == (tokens.len() == length) {
            return Ok(None);
        }
        let Some((class, member)) = self.find_member(class, &own) else {
            return Ok(None);
        };
        self.position += length;
        self.is_from_me = length > 1;
        self.script.names.add(&own);
        let arguments = match self.is_at_end() {
            true => Vec::new(),
            false => self.method_arguments("")?,
        };
        self.is_from_me = false;
        let use_ = Use {
            owner: Owner::Me,
            class,
            member,
            arguments,
        };
        self.use_method(use_).map(Some)
    }

    /// The class whose name stands in front of `..`, which begins at a token.
    /// This can be the base class or the class itself.
    pub(super) fn named_class(&self, name: &str, at: usize) -> Option<u16> {
        let dots = [Token::Symbol("."), Token::Symbol(".")];
        if self.tokens().get(at..at + 2) != Some(&dots[..]) {
            return None;
        }
        let current = self.current.as_ref()?.class?;
        let classes = [Some(current), self.class(current).base];
        let mut classes = classes.into_iter().flatten();
        classes.find(|&class| self.class(class).name == name)
    }

    fn is_visible(&self, class: u16, member: usize) -> bool {
        let member = &self.class(class).members[member];
        let current = self.current.as_ref().and_then(|current| current.class);
        !member.is_private
            || current.is_some_and(|current| self.chain(current).any(|own| own == class))
    }

    /// Reads the name of a member and what belongs to it. Returns the type of
    /// the value, unless nothing can follow it.
    pub(super) fn own_member(
        &mut self,
        owner: Owner,
        class: u16,
    ) -> Result<(Expression, Option<Type>)> {
        let Some(Token::Word(name, suffix)) = self.peek().cloned() else {
            return Err("the name of a member is missing".into());
        };
        self.position += 1;
        self.script.names.add(&name);
        let Some((found, member)) = self.find_member(class, &name) else {
            return Err(format!("{name} is not in {}", self.class(class).name));
        };
        if METHOD_NAMES.contains(&name.as_str()) || !self.is_visible(found, member) {
            return Err(format!("{name} cannot be used here"));
        }
        self.use_linked(found, member);
        let is_unread = self.is_unread(found, member);
        let (value, type_) = self.own_value(owner, (found, member), &name)?;
        if suffix.is_some() && suffix != self.type_of_member(found, member) {
            return Err(format!("{name} has another type"));
        }
        if let (true, Some(Type::Own(of)), Some(Token::Symbol("."))) =
            (is_unread, type_, self.peek())
        {
            // Notes looks into the class that is just read instead. The
            // offsets would be wrong when the script runs.
            let current = self.current.as_ref().and_then(|current| current.class);
            let is_only_read = matches!(&self.class(found).members[member].kind,
                MemberKind::Property(property) if !property.can_set);
            let is_safe = !is_only_read && self.class(of).is_complete;
            // The name of the function itself means its result there.
            if let (Some(Token::Word(next, _)), Some(current), true) = (
                self.tokens().get(self.position + 1),
                &self.current,
                is_only_read,
            ) {
                if current.kind != Procedural::Sub && current.name == *next {
                    return Err(format!(
                        "Notes takes {next} for the result of this function here"
                    ));
                }
            }
            if (is_only_read || current != Some(of)) && !is_safe {
                let class = &self.class(of).name;
                return Err(format!(
                    "Notes does not find the members of {class} as {name} is declared later"
                ));
            }
        }
        Ok((value, type_))
    }

    /// The type of a member, also of an array. A `Sub` has none.
    fn type_of_member(&self, class: u16, member: usize) -> Option<Type> {
        match &self.class(class).members[member].kind {
            MemberKind::Variable { type_, .. } => type_.map(|(type_, _)| type_),
            MemberKind::Method { result, .. } => *result,
            MemberKind::Property(property) => property.type_,
        }
    }

    /// Whether the declaration of a member was not read yet.
    fn is_unread(&self, class: u16, member: usize) -> bool {
        if self.class(class).is_linked {
            return false;
        }
        match &self.class(class).members[member].kind {
            MemberKind::Variable { offset, .. } => offset.is_none(),
            MemberKind::Method { parameters, .. } => parameters.is_none(),
            MemberKind::Property(property) => property.parameters.iter().all(Option::is_none),
        }
    }

    fn own_value(
        &mut self,
        owner: Owner,
        (found, member): (u16, usize),
        name: &str,
    ) -> Result<(Expression, Option<Type>)> {
        let start = self.position;
        if let Some(result) = self.own_result(name)? {
            return match owner {
                Owner::Me => Ok((Expression::Variable(result.into()), Some(result.type_))),
                // It would write code that fails in the script.
                _ => Err(format!(
                    "Notes takes {name} for the result of this function here"
                )),
            };
        }
        let (type_, takes_arguments) = match &self.class(found).members[member].kind {
            MemberKind::Variable { type_, .. } => {
                let (type_, shape) = type_.ok_or("this member cannot be compiled yet")?;
                let variable = Variable {
                    type_,
                    shape,
                    storage: Storage::Member,
                    symbol: Symbol::Member(found, member),
                };
                let owner = match owner {
                    Owner::Me => None,
                    Owner::Object(object) => Some(Box::new(object)),
                    Owner::Base => return Err(format!("{name} is no method or property")),
                };
                return self.field_part(owner, variable);
            }
            MemberKind::Method { result, .. } => (*result, true),
            MemberKind::Property(property) => {
                let type_ = property
                    .type_
                    .ok_or("this property cannot be compiled yet")?;
                (Some(type_), property.is_indexed)
            }
        };
        let empty = [Token::Symbol("("), Token::Symbol(")")];
        let is_empty = self.tokens().get(self.position..self.position + 2) == Some(&empty[..]);
        let arguments = match (takes_arguments || is_empty) && self.accept("(") {
            true => self.arguments(")")?,
            false => Vec::new(),
        };
        self.last_arguments = Some((start, self.position));
        let use_ = Use {
            owner,
            class: found,
            member,
            arguments,
        };
        Ok((Expression::Use(Box::new(use_)), type_))
    }

    /// Behind `Me`, Notes takes the name of a function for its result, unless
    /// there are arguments.
    fn own_result(&mut self, name: &str) -> Result<Option<Variable>> {
        let Some(current) = self.current.as_ref().filter(|current| current.name == name) else {
            return Ok(None);
        };
        let next = |offset| self.tokens().get(self.position + offset);
        let is_open = next(0) == Some(&Token::Symbol("("));
        let is_empty = is_open && next(1) == Some(&Token::Symbol(")"));
        let has_arguments = !current.parameters.is_empty() && is_open && !is_empty;
        let is_part =
            self.position > 1 && self.tokens().get(self.position - 2) == Some(&Token::Symbol("."));
        if !self.is_from_me || !is_part || current.kind == Procedural::Sub || has_arguments {
            return Ok(None);
        }
        let result = match current.known.get(name) {
            Some(Known::Variable(variable)) => Ok(Some(*variable)),
            _ => Err(format!("{name} cannot be compiled here yet")),
        };
        if is_open && !is_empty {
            return Err(format!("{name} has no parameters"));
        }
        if is_empty {
            self.position += 2;
        }
        result
    }

    /// Reads the indexes behind a variable of a class.
    fn field_part(
        &mut self,
        owner: Option<Box<Expression>>,
        variable: Variable,
    ) -> Result<(Expression, Option<Type>)> {
        let mut target = Target {
            owner,
            variable,
            indexes: Vec::new(),
        };
        if variable.shape != Shape::Single {
            let has_indexes = self.bounds_at != Some(self.position) && self.accept("(");
            if has_indexes {
                target.indexes = self.arguments(")")?;
            }
            if target.indexes.is_empty() {
                // Notes fails, or stops.
                if let (Symbol::Member(class, member), Type::Own(_)) =
                    (variable.symbol, variable.type_)
                {
                    if self.is_unread(class, member) {
                        return Err("this array is used before its declaration".into());
                    }
                }
                if has_indexes && self.in_bounds {
                    return Err("a whole array cannot be used in ReDim".into());
                }
                return Ok((Expression::Whole(target), None));
            }
            if let (Symbol::Member(class, member), Shape::Array(_)) =
                (variable.symbol, variable.shape)
            {
                if self.is_unread(class, member) {
                    let name = &self.class(class).members[member].name;
                    return Err(format!("the array {name} is used before its declaration"));
                }
            }
            match variable.shape {
                Shape::Array(index) => self.check_dimensions(index, target.indexes.len())?,
                _ if target.indexes.len() > 1 => return Err("a list has one index".into()),
                _ => {}
            }
        }
        Ok((Expression::Variable(target), Some(variable.type_)))
    }

    pub(super) fn use_method(&self, use_: Use) -> Result<StatementKind> {
        let member = &self.class(use_.class).members[use_.member];
        match member.kind {
            MemberKind::Method { .. } => Ok(StatementKind::UseMethod(use_)),
            _ => Err(format!("{} cannot be called", member.name)),
        }
    }

    pub(super) fn set_property(&self, use_: Use) -> Result<Use> {
        let member = &self.class(use_.class).members[use_.member];
        match member.kind {
            MemberKind::Property(_) => Ok(use_),
            _ => Err(format!("{} cannot be set", member.name)),
        }
    }

    /// Reads the variable of a class in front of the bounds in a `ReDim`, if it
    /// is one of an object.
    pub(super) fn resized_member(&mut self) -> Result<Option<Target>> {
        let mut depth = 0;
        let mut bounds = None;
        let mut is_member = false;
        for (index, token) in self.tokens().iter().enumerate().skip(self.position) {
            match token {
                Token::Symbol("(") => {
                    if depth == 0 {
                        bounds = Some(index);
                    }
                    depth += 1;
                }
                Token::Symbol(")") => depth -= 1,
                Token::Symbol(".") if depth == 0 => is_member = true,
                Token::Symbol(",") if depth == 0 => break,
                Token::Word(word, _) if depth == 0 && word == "AS" => break,
                _ => {}
            }
        }
        if !is_member {
            return Ok(None);
        }
        if let Some(word) = self.peek_word() {
            self.import(word)?;
            // If it is one of a library, it is declared at once, but not its
            // members.
            if let Some(Known::Variable(variable)) = self.known(word) {
                self.import_now(*variable);
            }
        }
        let first = self.peek_word().and_then(|word| self.known(word));
        if matches!(first, Some(Known::Element(..))) {
            return Err("Notes does not take a member of a ForAll element here".into());
        }
        self.bounds_at = bounds;
        let target = self.operand()?;
        self.bounds_at = None;
        match target {
            Expression::Whole(target) => Ok(Some(target)),
            Expression::Variable(target) if target.indexes.is_empty() => Ok(Some(target)),
            _ => Err("this is not an array".into()),
        }
    }
}

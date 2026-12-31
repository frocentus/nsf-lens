//! The classes and types of script libraries.

use super::*;
use crate::script_compiler::libraries::LibraryClass;

impl Parser<'_> {
    /// Reads the libraries before their `Use`, as the first pass needs their
    /// classes. A library that is missing is an error only later.
    pub(super) fn prepare_libraries(&mut self) {
        for line in self.lines {
            if let [Token::Word(use_, _), Token::Text(name), ..] = &line.tokens[..] {
                let libraries = &mut self.script.libraries;
                let prepared = match use_.as_str() {
                    "USE" if (self.java)(name) => {
                        libraries.has_java = true;
                        Ok(())
                    }
                    "USE" => libraries.prepare(self.find, name),
                    "USELSX" => libraries.prepare_extension(name),
                    _ => Ok(()),
                };
                if prepared.is_err() {
                    return;
                }
            }
        }
    }

    /// The public class or `Type` of a library. Its `Use` is not read yet if
    /// `early` is set.
    pub(super) fn linked_type(&mut self, name: &str, early: bool) -> Result<Option<Type>> {
        match self.script.libraries.find_class(name) {
            Some((library, position, is_used)) if early || is_used => {
                self.linked_class(library, position).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// The class at a position of a library, which gets a number in the script.
    /// So do all those that its members need.
    fn linked_class(&mut self, library: usize, position: u16) -> Result<Type> {
        let mut found = None;
        let mut missing = vec![(library, position)];
        let mut new = Vec::new();
        while let Some((library, position)) = missing.pop() {
            let libraries = &mut self.script.libraries;
            let unknown = || "a class of a library cannot be compiled yet".to_string();
            let at = libraries.resolve(library, position).ok_or_else(unknown)?;
            if let Some(number) = libraries.number_of(at) {
                found = found.or(Some(number));
                continue;
            }
            let number = self.script.classes.len() as u16;
            found = found.or(Some(number));
            let LibraryClass::Own {
                name,
                is_record,
                flags,
                base,
                size,
                alignment,
                members,
                ..
            } = libraries.add_class(at, number).ok_or_else(unknown)?
            else {
                return Err(unknown());
            };
            let types = members.iter().flat_map(|member| member.export.types());
            for type_ in types.chain(base.map(Type::Own)) {
                if let Type::Own(position) | Type::Record(position) = type_ {
                    missing.push((at.0, position));
                }
            }
            if is_record {
                let flags = flags & (HAS_TEXT | HAS_RECORDS);
                self.record_flags.insert(number, flags);
            }
            self.script.classes.push(Class {
                name,
                is_record,
                is_public: flags & PUBLIC != 0,
                is_complete: true,
                is_linked: true,
                position: 0,
                base: None,
                members: Vec::new(),
                size: size.into(),
                packed: size.into(),
                alignment,
            });
            let count = self.script.classes.len();
            self.script.declarations.expect_classes(count);
            new.push((number, at.0, base, members));
        }
        // Now all of them have their numbers.
        for (number, library, base, members) in new {
            let base = base.and_then(|base| self.linked(library, Type::Own(base)));
            let mut own = Vec::new();
            for (index, member) in members.into_iter().enumerate() {
                if let Export::Variable {
                    length: length @ 1..,
                    ..
                } = member.export
                {
                    self.lengths.insert(Symbol::Member(number, index), length);
                }
                own.push(ClassMember {
                    kind: self.linked_member(library, member.export),
                    name: member.name,
                    symbol: None,
                    is_private: !member.is_public,
                });
            }
            let class = &mut self.script.classes[usize::from(number)];
            if let Some(Type::Own(base)) = base {
                class.base = Some(base);
            }
            for (member, own) in own.iter().enumerate() {
                if let MemberKind::Variable {
                    type_: Some((type_, shape)),
                    ..
                } = own.kind
                {
                    let variable = Variable {
                        type_,
                        shape,
                        storage: Storage::Member,
                        symbol: Symbol::Member(number, member),
                    };
                    let place = (number, own.name.clone());
                    self.fields.insert(place, Known::Variable(variable));
                }
            }
            class.members = own;
        }
        let number = found.ok_or("a class of a library cannot be compiled yet")?;
        Ok(match self.class(number).is_record {
            true => Type::Record(number),
            false => Type::Own(number),
        })
    }

    /// The type in the script for one in a library.
    fn linked(&self, library: usize, type_: Type) -> Option<Type> {
        let number = |position| {
            let at = self.script.libraries.resolve(library, position)?;
            self.script.libraries.number_of(at)
        };
        Some(match type_ {
            Type::Own(position) => Type::Own(number(position)?),
            Type::Record(position) => Type::Record(number(position)?),
            _ => type_,
        })
    }

    /// A declaration of a library with the classes of the script.
    pub(super) fn linked_export(&mut self, library: usize, export: &Export) -> Result<Export> {
        for type_ in export.types() {
            if let Type::Own(position) | Type::Record(position) = type_ {
                self.linked_class(library, position)?;
            }
        }
        let mut export = export.clone();
        self.link(library, &mut export)
            .ok_or("a declaration of a library cannot be compiled yet")?;
        Ok(export)
    }

    /// Changes the types of the value and of the parameters.
    fn link(&self, library: usize, export: &mut Export) -> Option<()> {
        let mut own = Vec::new();
        match export {
            Export::Variable { type_, .. } => own.push(type_),
            Export::Procedure {
                result, parameters, ..
            }
            | Export::External {
                result, parameters, ..
            } => {
                own.extend(result);
                own.extend(parameters.iter_mut().map(|parameter| &mut parameter.type_));
            }
            Export::Property {
                type_, parameters, ..
            } => {
                own.push(type_);
                own.extend(parameters.iter_mut().map(|parameter| &mut parameter.type_));
            }
            _ => {}
        }
        for type_ in own {
            *type_ = self.linked(library, *type_)?;
        }
        Some(())
    }

    fn linked_member(&mut self, library: usize, mut export: Export) -> MemberKind {
        let unknown = MemberKind::Variable {
            type_: None,
            offset: None,
        };
        if self.link(library, &mut export).is_none() {
            return unknown;
        }
        match export {
            Export::Variable {
                type_,
                mut shape,
                dimensions,
                is_dynamic,
                ..
            } => {
                if let Shape::Array(index) = &mut shape {
                    *index = self.arrays.len();
                    self.arrays.push(KnownArray {
                        late: usize::MAX,
                        dimensions,
                        is_dynamic,
                    });
                }
                MemberKind::Variable {
                    type_: Some((type_, shape)),
                    offset: None,
                }
            }
            Export::Procedure {
                result, parameters, ..
            } => MemberKind::Method {
                result,
                parameters: Some(parameters),
            },
            Export::Property {
                type_,
                parameters,
                flags,
                ..
            } => MemberKind::Property(Property {
                type_: Some(type_),
                can_get: flags[0] & 8 != 0,
                can_set: flags[1] & 8 != 0,
                is_indexed: !parameters.is_empty(),
                parameters: [Some(parameters.clone()), Some(parameters)],
                places: Default::default(),
            }),
            _ => unknown,
        }
    }

    /// Remembers that a member of a class of a library is used. It is declared
    /// behind all others.
    pub(super) fn use_linked(&mut self, class: u16, member: usize) {
        let own = &self.script.classes[usize::from(class)];
        if !own.is_linked || own.members[member].symbol.is_some() {
            return;
        }
        let late = self.script.late.len();
        let mut dimensions = 0;
        if let MemberKind::Variable {
            type_: Some((_, Shape::Array(index))),
            ..
        } = own.members[member].kind
        {
            self.has_arrays = true;
            self.arrays[index].late = late;
            dimensions = self.arrays[index].dimensions;
        }
        self.script
            .late
            .push(Late::Linked(class, member, dimensions));
        self.script.classes[usize::from(class)].members[member].symbol = Some(Symbol::Late(late));
    }
}

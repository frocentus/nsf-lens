//! Follows objects through a script, whose variables do not say what is in them.
//!
//! This is only for suggestions. What an object is has to follow from the script:
//! a variable is set to an object whose class is known.

use std::collections::HashMap;

use super::expressions::{Source, Value};
use super::java::JavaValue;
use super::scope::{Checker, ClassOf, Meaning, Shape, Type};

/// An object, as far as the type of its variable does not tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Object {
    Java(JavaValue),
    /// Of a class of Notes or of the user, by its name in upper case.
    Script(String),
}

/// Variables, functions and members by their names. Nothing is known of an
/// object if several procedures set it to different ones.
pub type Variables = HashMap<String, Option<Object>>;

/// What is known of a value.
#[derive(Debug, Clone)]
pub struct Origin {
    pub object: Option<Object>,
    /// The name of the variable, function or member that it is from.
    pub key: Option<String>,
}

impl Value {
    pub fn set_origin(&mut self, object: Option<Object>, key: Option<String>) {
        let has_no_type = matches!(self.variable.type_, Type::Variant | Type::Unknown);
        if let (Some(Object::Script(class)), true) = (&object, has_no_type && self.is_one()) {
            self.variable.type_ = Type::Named(class.clone());
        }
        let is_known = object.is_some() || key.is_some();
        // There can be many values at once, so they are small.
        self.origin = is_known.then(|| Box::new(Origin { object, key }));
    }
}

impl Checker<'_> {
    /// Another procedure begins.
    pub fn forget_objects(&mut self) {
        if let Some(search) = &mut self.search {
            search.now.clear();
        }
    }

    /// What a value is, by the way that led to it or by its type.
    pub fn object_of(&self, value: &Value) -> Option<Object> {
        if let Some(java) = self.java_of(value) {
            return Some(Object::Java(java));
        }
        self.search.as_ref()?;
        let Type::Named(name) = &value.variable.type_ else {
            return None;
        };
        let is_class = matches!(self.class_of(name), ClassOf::Own(_) | ClassOf::Notes(_));
        (is_class && value.is_one()).then(|| Object::Script(name.clone()))
    }

    /// Adds what is known of a variable or function.
    pub fn follow_name(&self, value: &mut Value) {
        if self.search.is_none() || value.from != value.name {
            return;
        }
        let key = self.key_of_name(value.name);
        self.follow_key(value, key);
    }

    /// The name of a variable or function, with its class if it is in one. The
    /// elements of arrays and lists are not followed.
    fn key_of_name(&self, at: usize) -> Option<String> {
        let name = self.word_at(at);
        let body = self.body.as_ref()?;
        let is_running = self.is_running(at);
        if !(is_running && !body.names.contains_key(name)) {
            match self.meaning(name)? {
                Meaning::Variable(v) if v.shape != Shape::One || self.is_at(at + 1, "(") => {
                    return None
                }
                Meaning::Constant(..) => return None,
                _ => {}
            }
            if body.names.contains_key(name) {
                return Some(format!(".{name}"));
            }
        }
        if let Some(class) = &self.class {
            if let Ok(Some(_)) = self.member(class, name) {
                return Some(format!("{class}.{name}"));
            }
        }
        self.own.names.contains_key(name).then(|| name.to_owned())
    }

    fn follow_key(&self, value: &mut Value, key: Option<String>) {
        let known = self
            .search
            .as_ref()
            .zip(key.as_ref())
            .and_then(|(search, key)| {
                let known = search.now.get(key);
                let known = known.or_else(|| search.everywhere.get(key));
                known.cloned().flatten()
            });
        value.set_origin(known, key);
    }

    /// Remembers what `Set` puts into a variable.
    pub fn keep_object(&mut self, target: &Value, value: &Value) {
        let found = self.object_of(value);
        let key = target.origin.as_ref().and_then(|o| o.key.as_ref());
        let (Some(search), Some(key)) = (&mut self.search, key) else {
            return;
        };
        if value.variable.type_ == Type::Nothing {
            return;
        }
        if !key.starts_with('.') {
            let known = search.found.entry(key.clone());
            let known = known.or_insert_with(|| found.clone());
            if *known != found {
                *known = None;
            }
        }
        search.now.insert(key.clone(), found);
    }

    /// The class of the objects in a property that is an array. The declarations
    /// of Notes do not tell it.
    pub fn elements_of(&self, value: &Value) -> Type {
        let is_member = value.name > 0 && self.is_at(value.name - 1, ".");
        if self.search.is_none() || !is_member || value.source == Source::Call {
            return Type::Unknown;
        }
        let class = match self.word_at(value.name) {
            "ADDRESSBOOKS" => "NOTESDATABASE",
            "AGENTS" => "NOTESAGENT",
            "COLUMNS" => "NOTESVIEWCOLUMN",
            "EMBEDDEDOBJECTS" => "NOTESEMBEDDEDOBJECT",
            "FORMS" => "NOTESFORM",
            "HEADEROBJECTS" => "NOTESMIMEHEADER",
            "ITEMS" => "NOTESITEM",
            "VIEWS" => "NOTESVIEW",
            _ => return Type::Unknown,
        };
        Type::Named(class.to_owned())
    }

    /// The member of an object of an own class is followed, too.
    pub fn follow_own_member(&self, object: &Value, value: &mut Value, at: usize) {
        let class = match &object.variable.type_ {
            Type::Named(class) if object.is_one() => class,
            _ => return,
        };
        if let Ok(Some(member)) = self.member(class, self.word_at(at)) {
            let is_followed = match member.meaning {
                Meaning::Variable(v) => v.shape == Shape::One && !self.is_at(at + 1, "("),
                _ => true,
            };
            let key = is_followed.then(|| format!("{class}.{}", self.word_at(at)));
            self.follow_key(value, key);
        }
    }
}

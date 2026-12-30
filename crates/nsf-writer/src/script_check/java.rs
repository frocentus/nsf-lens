//! Follows Java classes and objects through a script, to find out what could be
//! written at a place.
//!
//! For this, the word or text at the place gets another name. The check reads the
//! script as always, and remembers what it knows when it comes to that name.
//! The class of an object is only known if the script says it: with a fixed text
//! in `GetClass`, or as the result of a method of a known class.

use std::collections::HashMap;
use std::ops::Range;

use super::expressions::Value;
use super::lexer::{self, Kind, Tokens};
use super::scope::{Checker, ClassOf, Constant, Known, Meaning, Module, Shape, Type};
use super::{is_script_of_globals, Scripts, Sources};

/// An object for work with Java. The names of classes are like `java/util/List`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JavaValue {
    Session,
    Class(Option<String>),
    Object(Option<String>),
    /// A method, with the class of the objects that it returns.
    Method(Option<String>),
    /// A property, with the class of its values.
    Property(Option<String>),
    Methods,
    Properties,
    Error,
}

/// What could be written at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JavaPlace {
    /// The member of an object, after a point.
    Member(JavaValue),
    /// The text in `GetClass`.
    ClassName,
    /// The text in `CreateObject` for objects of a class.
    Constructor(String),
    /// The first text in `GetMethod` of a class.
    MethodName(String),
    /// The second text in `GetMethod`: the types of the method with a name.
    Signature(String, String),
    /// The text in `GetProperty` of a class.
    PropertyName(String),
}

/// A place in a line, with the word or text that is there already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaSpot {
    pub place: JavaPlace,
    /// In units of UTF-16, without quotation marks.
    pub start: usize,
    pub end: usize,
}

/// What is known of a value.
#[derive(Debug, Clone)]
pub struct JavaOrigin {
    value: Option<JavaValue>,
    /// The name of the variable, function or member that it is from.
    key: Option<String>,
}

impl Value {
    pub fn set_java(&mut self, value: Option<JavaValue>, key: Option<String>) {
        let is_known = value.is_some() || key.is_some();
        // There can be many values at once, so they are small.
        self.java = is_known.then(|| Box::new(JavaOrigin { value, key }));
    }
}

/// Knows the members of Java classes.
pub trait JavaTypes {
    /// The class of the objects that a method returns, if this is certain. The
    /// method belongs to the class itself if `is_static`, else to an object.
    fn result(&self, class: &str, method: &str, count: usize, is_static: bool) -> Option<String>;
    /// The class of the objects in a property.
    fn property(&self, class: &str, name: &str) -> Option<String>;
}

/// The name that the place gets.
const HERE: &str = "ZZ_NSF_LENS_IS_HERE";

type Variables = HashMap<String, Option<JavaValue>>;

/// Functions can return what other procedures have set, and so on.
const MOST_ROUNDS: usize = 5;

/// What is known of the variables so far.
pub struct Followed<'a> {
    types: &'a dyn JavaTypes,
    /// By their names, only those that were set in the procedure that is read.
    now: Variables,
    /// Those outside of procedures, as the last time that the script was read.
    everywhere: Variables,
    /// The same for this time. If two differ, it is not known.
    found: Variables,
    place: Option<JavaPlace>,
}

/// Finds out what could be written at a place of a script.
pub fn spot(
    source: &str,
    line: usize,
    character: usize,
    sources: &dyn Sources,
    known: &Known,
    types: &dyn JavaTypes,
) -> Option<JavaSpot> {
    let mut lines: Vec<&str> = source.split('\n').collect();
    let (text, start, end) = marked(lines.get(line)?, character)?;
    lines[line] = &text;
    let read = lexer::read(&lines.join("\n"));
    let mut everywhere = Variables::new();
    let mut place = None;
    for _ in 0..MOST_ROUNDS {
        // Now it is known what is set further below.
        let followed = follow(&read, sources, known, types, everywhere);
        place = followed.place;
        if followed.found == followed.everywhere {
            break;
        }
        everywhere = followed.found;
    }
    place.map(|place| JavaSpot { place, start, end })
}

/// The same for the text of a form or similar element.
pub fn spot_in_design(
    text: &str,
    line: usize,
    character: usize,
    sources: &dyn Sources,
    known: &Known,
    types: &dyn JavaTypes,
) -> Option<JavaSpot> {
    let scripts = Scripts::read(text);
    let (name, from, script) = scripts.list.iter().rev().find(|s| s.1 <= line)?;
    let line = line - from;
    if line >= script.split('\n').count() {
        return None;
    }
    let part = scripts.part(sources);
    let sources = match is_script_of_globals(name) {
        true => sources,
        false => &part,
    };
    spot(script, line, character, sources, known, types)
}

fn follow<'a>(
    read: &'a Tokens,
    sources: &dyn Sources,
    known: &Known,
    types: &'a dyn JavaTypes,
    everywhere: Variables,
) -> Followed<'a> {
    let mut checker = Checker::new(&read.tokens);
    checker.own = Module::read(&read.tokens);
    checker.load(&read.includes, sources, known);
    checker.java = Some(Box::new(Followed {
        types,
        now: Variables::new(),
        everywhere,
        found: Variables::new(),
        place: None,
    }));
    checker.check_module();
    *checker.java.expect("it was set above")
}

/// The line with the other name, and the place of the word or text that it
/// replaces. `None` where neither a member nor a text can be.
fn marked(line: &str, character: usize) -> Option<(String, usize, usize)> {
    let mut units = 0;
    let mut chars = line.char_indices();
    let cursor = chars.find_map(|(at, char)| {
        let is_here = units >= character;
        units += char.len_utf16();
        is_here.then_some(at)
    });
    let cursor = cursor.unwrap_or(line.trim_end_matches('\r').len());
    let before = &line[..cursor];

    let mut open = None;
    for (at, char) in before.char_indices() {
        match open {
            Some((_, end)) if char == end => open = None,
            Some(_) => {}
            None if char == '\'' => return None,
            None if char == '{' => open = Some((at + 1, '}')),
            None if matches!(char, '"' | '|') => open = Some((at + 1, char)),
            None => {}
        }
    }
    let is_letter = |c: char| c.is_alphanumeric() || c == '_';
    let (start, end, text) = match open {
        Some((start, quote)) => {
            let close = line[cursor..].find(quote).map(|at| cursor + at);
            // Without an end, what follows is not a part of the text.
            let rest = close.map_or("", |at| &line[at..]);
            let end = if close.is_some() { "" } else { "\"" };
            let text = format!("{}{HERE}{end}{rest}", &line[..start]);
            (start, close.unwrap_or(cursor), text)
        }
        None => {
            let start = before.trim_end_matches(is_letter).len();
            if !before[..start].ends_with('.') {
                return None;
            }
            let rest = line[cursor..].trim_start_matches(is_letter);
            let text = format!("{}{HERE}{rest}", &line[..start]);
            (start, line.len() - rest.len(), text)
        }
    };
    let units = |at: usize| line[..at].encode_utf16().count();
    Some((text, units(start), units(end)))
}

/// The class in a signature, such as `Ljava/util/List;`. Text and numbers come
/// back as such, not as objects.
pub fn class_in(descriptor: &str) -> Option<String> {
    let class = descriptor.strip_prefix('L')?.strip_suffix(';')?;
    (class != "java/lang/String").then(|| class.to_owned())
}

impl Checker<'_> {
    /// Another procedure begins.
    pub fn forget_java(&mut self) {
        if let Some(java) = &mut self.java {
            java.now.clear();
        }
    }

    /// What a value is, by the way that led to it or by its type.
    pub fn java_of(&self, value: &Value) -> Option<JavaValue> {
        self.java.as_ref()?;
        let known = value.java.as_ref().and_then(|java| java.value.clone());
        if known.is_some() || !value.is_one() {
            return known;
        }
        let Type::Named(name) = &value.variable.type_ else {
            return None;
        };
        if !matches!(self.class_of(name), ClassOf::Notes(_)) {
            return None;
        }
        Some(match name.as_str() {
            "JAVASESSION" => JavaValue::Session,
            "JAVACLASS" => JavaValue::Class(None),
            "JAVAOBJECT" => JavaValue::Object(None),
            "JAVAMETHOD" => JavaValue::Method(None),
            "JAVAPROPERTY" => JavaValue::Property(None),
            "JAVAMETHODCOLLECTION" => JavaValue::Methods,
            "JAVAPROPERTYCOLLECTION" => JavaValue::Properties,
            "JAVAERROR" => JavaValue::Error,
            _ => return None,
        })
    }

    /// Adds what is known of a variable or function.
    pub fn follow_name(&self, value: &mut Value) {
        if self.java.is_none() || value.from != value.name {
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
            .java
            .as_ref()
            .zip(key.as_ref())
            .and_then(|(java, key)| {
                let known = java.now.get(key).or_else(|| java.everywhere.get(key));
                known.cloned().flatten()
            });
        value.set_java(known, key);
    }

    /// Remembers what `Set` puts into a variable.
    pub fn keep_java(&mut self, target: &Value, value: &Value) {
        let found = self.java_of(value);
        let key = target.java.as_ref().and_then(|java| java.key.as_ref());
        let (Some(java), Some(key)) = (&mut self.java, key) else {
            return;
        };
        if value.variable.type_ == Type::Nothing {
            return;
        }
        if !key.starts_with('.') {
            let known = java.found.entry(key.clone());
            let known = known.or_insert_with(|| found.clone());
            if *known != found {
                *known = None;
            }
        }
        java.now.insert(key.clone(), found);
    }

    /// Whether the place is this member, which is known before its arguments.
    pub fn find_java_member(&mut self, object: &Value, at: usize) {
        if self.java.is_some() && self.word_at(at) == HERE {
            let place = self.java_of(object).map(JavaPlace::Member);
            self.is_java_place(place);
        }
    }

    fn is_java_place(&mut self, place: Option<JavaPlace>) {
        if let Some(java) = &mut self.java {
            java.place = java.place.take().or(place);
        }
    }

    /// Finds the place in the arguments of a member, and what the member returns.
    /// The arguments can have mistakes.
    pub fn follow_member(&mut self, object: &Value, at: usize) -> Option<JavaValue> {
        let object = self.java_of(object)?;
        let arguments = self.places_of_arguments(at + 1);
        let texts: Vec<_> = arguments.into_iter().map(|a| self.fixed_text(a)).collect();
        let here = texts.iter().position(|t| t.as_deref() == Some(HERE));
        let count = texts.len();
        let mut texts = texts.into_iter();
        let (first, second) = (texts.next().flatten(), texts.next().flatten());
        let name = self.word_at(at);
        match (object, name) {
            (JavaValue::Session, "GETCLASS") => {
                if here == Some(0) {
                    self.is_java_place(Some(JavaPlace::ClassName));
                    return None;
                }
                // Notes takes `java.util.List`, too.
                Some(JavaValue::Class(first.map(|name| name.replace('.', "/"))))
            }
            (JavaValue::Class(class), "CREATEOBJECT") => {
                if here == Some(0) {
                    self.is_java_place(class.clone().map(JavaPlace::Constructor));
                }
                Some(JavaValue::Object(class))
            }
            (JavaValue::Class(class), "GETMETHOD") => {
                let place = match here {
                    Some(0) => class.map(JavaPlace::MethodName),
                    Some(1) => class.zip(first).map(|(c, m)| JavaPlace::Signature(c, m)),
                    _ => None,
                };
                self.is_java_place(place);
                let result = second
                    .as_deref()
                    .and_then(|s| class_in(s.split_once(')')?.1));
                Some(JavaValue::Method(result))
            }
            (JavaValue::Class(class), "GETPROPERTY") => {
                if here == Some(0) {
                    self.is_java_place(class.map(JavaPlace::PropertyName));
                    return None;
                }
                let java = self.java.as_ref()?;
                let class = java.types.property(&class?, &first?);
                Some(JavaValue::Property(class))
            }
            (JavaValue::Method(class), "INVOKE") | (JavaValue::Property(class), "GETVALUE") => {
                class.map(|class| JavaValue::Object(Some(class)))
            }
            (JavaValue::Class(Some(class)), _) if !is_member_of_class(name) => {
                self.member_of_java(&class, name, count, true)
            }
            (JavaValue::Object(Some(class)), _) => self.member_of_java(&class, name, count, false),
            _ => None,
        }
    }

    fn member_of_java(
        &self,
        class: &str,
        name: &str,
        count: usize,
        is_static: bool,
    ) -> Option<JavaValue> {
        let types = self.java.as_ref()?.types;
        let result = types.result(class, name, count, is_static);
        let result = result.or_else(|| types.property(class, name).filter(|_| count == 0));
        result.map(|class| JavaValue::Object(Some(class)))
    }

    /// The tokens of each argument in parentheses.
    fn places_of_arguments(&self, at: usize) -> Vec<Range<usize>> {
        let mut places = Vec::new();
        if !self.is_at(at, "(") || self.is_at(at + 1, ")") {
            return places;
        }
        let (mut depth, mut from) = (0, at + 1);
        for (place, token) in self.tokens.iter().enumerate().skip(at + 1) {
            let is_last = token.is_end() || depth == 0 && token.is(")");
            if is_last || depth == 0 && token.is(",") {
                places.push(from..place);
                from = place + 1;
            }
            if is_last {
                break;
            }
            depth += i32::from(token.is("(")) - i32::from(token.is(")"));
        }
        places
    }

    /// A text, also as a constant with a name.
    fn fixed_text(&self, place: Range<usize>) -> Option<String> {
        if place.len() != 1 {
            return None;
        }
        match &self.tokens[place.start].kind {
            Kind::Text(text) => Some(text.clone()),
            Kind::Word(name, _) => match self.meaning(name)? {
                Meaning::Constant(_, Some(Constant::Text(text))) => Some(text),
                _ => None,
            },
            _ => None,
        }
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

/// The members that each `JavaClass` has.
fn is_member_of_class(name: &str) -> bool {
    matches!(name, "CLASSNAME" | "GETCLASSMETHODS" | "GETCLASSPROPERTIES")
}

#[cfg(test)]
mod tests {
    use super::super::{Found, ScriptChecker};
    use super::*;

    /// The classes `Shape`, whose method `self` returns another one, and `Text`.
    struct Shapes;

    impl JavaTypes for Shapes {
        fn result(&self, class: &str, method: &str, count: usize, fixed: bool) -> Option<String> {
            let found = matches!(
                (class, method, count, fixed),
                ("a/Shape", "SELF", 0, false) | ("a/Shape", "OF", 2, _)
            );
            found.then(|| "a/Shape".to_owned())
        }

        fn property(&self, class: &str, name: &str) -> Option<String> {
            ((class, name.to_uppercase().as_str()) == ("a/Shape", "NEXT")).then(|| "b/Text".into())
        }
    }

    struct Library;

    impl Sources for Library {
        fn library(&self, _name: &str) -> Found {
            Found::Java
        }
    }

    /// What is suggested at the `^`, and what would be replaced.
    fn found(script: &str) -> Option<(JavaPlace, String)> {
        let at = script.find('^').unwrap();
        let before = &script[..at];
        let line = before.matches('\n').count();
        let from = before.rfind('\n').map_or(0, |at| at + 1);
        let place = (line, before[from..].encode_utf16().count());
        let script = script.replace('^', "");
        let checker = ScriptChecker::default();
        let spot = match script.starts_with("title: ") {
            true => checker.java_in_design(&script, place, &Library, &Shapes),
            false => checker.java_in_script(&script, place, &Library, &Shapes),
        }?;
        let line: Vec<u16> = script.split('\n').nth(line)?.encode_utf16().collect();
        let old = String::from_utf16(&line[spot.start..spot.end]).unwrap();
        Some((spot.place, old))
    }

    /// The same behind some declarations.
    fn at(lines: &str) -> Option<JavaPlace> {
        let script = format!(
            "Use \"Java\"\nDim common As JavaObject\nConst SHAPE_NAME = \"a/Shape\"\n\
             Class Holder\nPublic shape As JavaObject\nPrivate kind As Variant\n\
             Sub New(session As JavaSession)\nSet kind = session.GetClass(\"a.Shape\")\n\
             Set Me.shape = kind.CreateObject(\"()V\")\nEnd Sub\n\
             Function Kinds\nSet Kinds = kind\nEnd Function\nEnd Class\n\
             Function Made As JavaObject\nSet Made = common.next\nEnd Function\n\
             Sub Initialize\nDim s As New JavaSession, c As JavaClass, o As JavaObject\n\
             Dim parts(3) As JavaObject, h As Holder, v As Variant\n{lines}\nEnd Sub\n\
             Sub Other(js As JavaSession)\n\
             Set common = js.GetClass(SHAPE_NAME).CreateObject(\"()V\")\nEnd Sub\n"
        );
        found(&script).map(|(place, _)| place)
    }

    fn object(class: &str) -> Option<JavaPlace> {
        Some(JavaPlace::Member(JavaValue::Object(Some(class.into()))))
    }

    #[test]
    fn finds_what_a_text_stands_for() {
        let shape = || "a/Shape".to_owned();
        let class = "Set c = s.GetClass(\"a/Shape\")\n";
        let at = |line: &str| at(&format!("{class}{line}"));
        assert_eq!(at("Set c = s.GetClass(\"^\")"), Some(JavaPlace::ClassName));
        assert_eq!(at("Set c = s.GetClass(\"a/^"), Some(JavaPlace::ClassName));
        let constructor = Some(JavaPlace::Constructor(shape()));
        assert_eq!(at("Set o = c.CreateObject(\"^\", 1)"), constructor);
        assert_eq!(at("Set o = c.CreateObject(\"^"), constructor);
        assert_eq!(
            at("Print c.GetMethod(\"^\", \"\").MethodName"),
            Some(JavaPlace::MethodName(shape()))
        );
        assert_eq!(
            at("Set v = c.GetMethod(\"area\", \"(^)I\")"),
            Some(JavaPlace::Signature(shape(), "area".into()))
        );
        assert_eq!(
            at("If c.GetProperty(\"w^\").Type = 1 Then"),
            Some(JavaPlace::PropertyName(shape()))
        );
        for nothing in [
            "Print \"^\"",
            "Print c.GetMethod(\"a\", \"b\", \"^\")",
            "Set c = s.GetClass(\"a\" & \"^\")",
            "Set o = v.CreateObject(\"^\")",
            "' s.GetClass(\"^\")",
            "Set c = s.GetClass(\"a\")^",
        ] {
            assert_eq!(at(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn follows_objects() {
        let make = "Set o = s.GetClass(\"a/Shape\").CreateObject(\"()V\")\n";
        let after = |line: &str| at(&format!("{make}{line}"));
        for line in [
            "o.^",
            "Print 1 + o.ar^ea(2)",
            "Set v = o\nv.^",
            "With o\nPrint .^\nEnd With",
            "Print o.self().Self().^",
            "Print s.GetClass(SHAPE_NAME).of(1, f(2, 3)).^",
            "Set v = s.GetClass(SHAPE_NAME)\nPrint v.GetMethod(\"a\", \"(I)La/Shape;\").Invoke(o).^",
            "common.^",
            "Set h = New Holder(s)\nh.shape.^",
            "Set h = New Holder(s)\nPrint h.Kinds().CreateObject(\"()V\").^",
            "Set o = Nothing\no.^",
        ] {
            assert_eq!(after(line), object("a/Shape"), "{line}");
        }
        for line in [
            "o.next.^",
            "Set o = o.next\no.^",
            "Made.^",
            "Print s.GetClass(SHAPE_NAME).GetProperty(\"next\").GetValue(o).^",
        ] {
            assert_eq!(after(line), object("b/Text"), "{line}");
        }
        // It is an object, but nobody knows of what.
        let some = Some(JavaPlace::Member(JavaValue::Object(None)));
        for line in [
            "Set o = s.GetClass(x).CreateObject(\"()V\")\no.^",
            "Set o = v\no.^",
        ] {
            assert_eq!(after(line), some, "{line}");
        }
        for line in [
            "o.of(1).^",
            "Set parts(1) = o\nparts(1).^",
            "Print o.width.^",
            "1.^",
        ] {
            assert!(!matches!(
                after(line),
                Some(JavaPlace::Member(JavaValue::Object(Some(_))))
            ));
        }
    }

    #[test]
    fn knows_the_classes_of_lotusscript() {
        let member = |value| Some(JavaPlace::Member(value));
        assert_eq!(at("s.^"), member(JavaValue::Session));
        assert_eq!(at("c.^"), member(JavaValue::Class(None)));
        let class = "Set c = s.GetClass(\"a/Shape\")\n";
        assert_eq!(
            at(&format!("{class}c.^")),
            member(JavaValue::Class(Some("a/Shape".into())))
        );
        assert_eq!(
            at("ForAll m In c.GetClassMethods()\nPrint m.^\nEnd ForAll"),
            member(JavaValue::Method(None))
        );
        assert_eq!(
            at("Print c.GetClassMethods().^"),
            member(JavaValue::Methods)
        );
        assert_eq!(at("Print s.GetLastJavaError().^"), member(JavaValue::Error));
        // Without Java, there are no such classes.
        let other = "Sub Initialize\nDim s As New JavaSession\ns.^\nEnd Sub\n";
        assert_eq!(found(other), None);
    }

    #[test]
    fn replaces_words_and_texts() {
        let old = |line: &str| {
            let start = "UseLSX \"*javacon\"\nSub Initialize\nDim s As New JavaSession\n";
            found(&format!("{start}{line}\nEnd Sub\n")).map(|(_, old)| old)
        };
        assert_eq!(old("Print \"\u{1F600}\", s.Get^Class").unwrap(), "GetClass");
        assert_eq!(
            old("Print s.GetClass(\"java/^util/List\")").unwrap(),
            "java/util/List"
        );
        // The end of the text is missing.
        assert_eq!(old("Print s.GetClass(\"java/^").unwrap(), "java/");
        assert_eq!(old("Print s.GetClass(\"java/^)").unwrap(), "java/");
    }

    #[test]
    fn every_place_can_be_asked_for() {
        let source = "title: \u{e4}\u{1F600}\n---- LotusScript ----\nUseLSX \"*javacon\"\r\n\
                      %REM\n s.\n%END REM\nSub Click\nDim s As New JavaSession, \u{e4} As JavaObject\n\
                      Set \u{e4} = s.GetClass(|a/Shape|).CreateObject({()V}, \"\u{1F600}\"\"\")\n\
                      With \u{e4}\nPrint .self.of(1, _\n\"2\").next, \"' s.\n Rem s.\nEnd With\nEnd Sub";
        let checker = ScriptChecker::default();
        let mut count = 0;
        for line in 0..=source.split('\n').count() {
            for character in 0..70 {
                let place = (line, character);
                let in_design = checker.java_in_design(source, place, &Library, &Shapes);
                let in_script = checker.java_in_script(source, place, &Library, &Shapes);
                count += usize::from(in_design.is_some());
                for spot in in_design.iter().chain(&in_script) {
                    assert!(spot.start <= spot.end, "{place:?}");
                }
            }
        }
        assert!(count > 30);
    }

    #[test]
    fn finds_places_in_a_design_file() {
        let form = |place: &str| {
            format!(
                "title: Order\n\n---- globals (LotusScript) ----\nUseLSX \"*javacon\"\n\
                 Public s As JavaSession\n\n---- form, onLoad (JavaScript) ----\ns.{}\n\n\
                 ---- LotusScript ----\nSub Click\ns.{}\nEnd Sub\n",
                if place == "js" { "^" } else { "" },
                if place == "ls" { "^" } else { "" },
            )
        };
        let session = JavaPlace::Member(JavaValue::Session);
        assert_eq!(found(&form("ls")), Some((session, String::new())));
        assert_eq!(found(&form("js")), None);
        assert_eq!(found("title: s.^\n"), None);
    }
}

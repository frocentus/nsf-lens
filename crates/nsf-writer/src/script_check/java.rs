//! Follows Java classes and objects through a script, to find out what could be
//! written at a place.
//!
//! The class of an object is only known if the script says it: with a fixed text
//! in `GetClass`, or as the result of a method of a known class.

use std::ops::Range;

use super::expressions::Value;
use super::lexer::Kind;
use super::objects::Object;
use super::scope::{Checker, ClassOf, Constant, Meaning, Type};
use super::suggest::{Suggestions, HERE};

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

/// Knows the members of Java classes.
pub trait JavaTypes {
    /// The class of the objects that a method returns, if this is certain. The
    /// method belongs to the class itself if `is_static`, else to an object.
    fn result(&self, class: &str, method: &str, count: usize, is_static: bool) -> Option<String>;
    /// The class of the objects in a property.
    fn property(&self, class: &str, name: &str) -> Option<String>;
}

/// The class in a signature, such as `Ljava/util/List;`. Text and numbers come
/// back as such, not as objects.
pub fn class_in(descriptor: &str) -> Option<String> {
    let class = descriptor.strip_prefix('L')?.strip_suffix(';')?;
    (class != "java/lang/String").then(|| class.to_owned())
}

impl Checker<'_> {
    /// What a value is, by the way that led to it or by its type.
    pub fn java_of(&self, value: &Value) -> Option<JavaValue> {
        self.search.as_ref()?;
        let known = value.origin.as_ref().and_then(|o| o.object.as_ref());
        if let Some(Object::Java(known)) = known {
            return Some(known.clone());
        }
        if !value.is_one() {
            return None;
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

    fn is_java_place(&mut self, place: Option<JavaPlace>) {
        if let Some(place) = place {
            self.is_place(Suggestions::Java(place), false);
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
                let search = self.search.as_ref()?;
                let class = search.types.property(&class?, &first?);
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
        let types = self.search.as_ref()?.types;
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
}

/// The members that each `JavaClass` has.
fn is_member_of_class(name: &str) -> bool {
    matches!(name, "CLASSNAME" | "GETCLASSMETHODS" | "GETCLASSPROPERTIES")
}

#[cfg(test)]
mod tests {
    use super::super::{Found, ScriptChecker, Sources};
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
            true => checker.suggest_in_design(&script, place, &Library, &Shapes),
            false => checker.suggest_in_script(&script, place, &Library, &Shapes),
        }?;
        let Suggestions::Java(found) = spot.place else {
            return None;
        };
        let line: Vec<u16> = script.split('\n').nth(line)?.encode_utf16().collect();
        let old = String::from_utf16(&line[spot.start..spot.end]).unwrap();
        Some((found, old))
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
                let in_design = checker.suggest_in_design(source, place, &Library, &Shapes);
                let in_script = checker.suggest_in_script(source, place, &Library, &Shapes);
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

//! What an editor can suggest in LotusScript that uses Java.

use std::collections::HashMap;

use nsf_writer::{class_in, JavaPlace, JavaValue};

use crate::java_classes::{readable, types_of, JavaClasses, Member};

/// A name in LotusScript cannot be longer.
const LONGEST_NAME: usize = 40;

/// The kinds of the Language Server Protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Method = 2,
    Function = 3,
    Constructor = 4,
    Field = 5,
    Variable = 6,
    Class = 7,
    Module = 9,
    Property = 10,
    Keyword = 14,
    Reference = 18,
    Constant = 21,
    Struct = 22,
    Event = 23,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub text: String,
    pub kind: Kind,
    pub detail: String,
    /// All forms of a method, if there are more than one.
    pub forms: Vec<String>,
    /// Lower ones come first.
    pub rank: usize,
}

impl Suggestion {
    pub fn new(
        text: impl Into<String>,
        kind: Kind,
        detail: impl Into<String>,
        rank: usize,
    ) -> Self {
        Self {
            text: text.into(),
            kind,
            detail: detail.into(),
            forms: Vec::new(),
            rank,
        }
    }
}

/// The members of the classes for Java in LotusScript. Methods have parentheses.
const SESSION: &[&str] = &["GetClass(name)", "GetLastJavaError()", "ClearJavaError()"];
const CLASS: &[&str] = &[
    "ClassName",
    "CreateObject(signature, arguments\u{2026})",
    "GetMethod(name, signature)",
    "GetProperty(name)",
    "GetClassMethods()",
    "GetClassProperties()",
];
const METHOD: &[&str] = &[
    "Invoke(object, arguments\u{2026})",
    "JClass",
    "MethodName",
    "Modifier",
    "Signature",
];
const PROPERTY: &[&str] = &[
    "GetValue(object)",
    "SetValue(value, object)",
    "JClass",
    "PropertyName",
    "Modifier",
    "Type",
];
const COLLECTION: &[&str] = &[
    "Count",
    "Current",
    "GetFirst()",
    "GetNext()",
    "GetNth(place)",
];
const ERROR: &[&str] = &["ErrorMsg", "StackTrace"];

/// The suggestions for a place, where `before` was written already.
pub fn suggest(place: &JavaPlace, classes: &JavaClasses, before: &str) -> Vec<Suggestion> {
    match place {
        JavaPlace::ClassName => {
            let with_points = before.contains('.');
            let names = classes.names().into_iter();
            let suggest = |(name, is_own): (&str, bool)| {
                let is_usual = name.starts_with("java/lang/") || name.starts_with("java/util/");
                let rank = if is_own { 0 } else { 2 - usize::from(is_usual) };
                let text = match with_points {
                    true => name.replace('/', "."),
                    false => name.to_owned(),
                };
                Suggestion::new(text, Kind::Class, "", rank)
            };
            names.map(suggest).collect()
        }
        JavaPlace::Constructor(class) => {
            let list = classes.constructors(class).into_iter().enumerate();
            let name = readable(&format!("L{class};"));
            let suggest = |(rank, m): (usize, Member)| {
                let detail = format!("{name}{}", parameters(&m));
                Suggestion::new(m.descriptor, Kind::Constructor, detail, rank)
            };
            list.map(suggest).collect()
        }
        JavaPlace::MethodName(class) => by_name(&classes.methods(class, false), |m| m.name.clone()),
        JavaPlace::Signature(class, name) => {
            let list = classes.methods(class, false).into_iter();
            let list = list.filter(|m| &m.name == name).enumerate();
            let suggest = |(rank, m): (usize, Member)| {
                let detail = form(&m);
                Suggestion::new(m.descriptor, Kind::Method, detail, rank)
            };
            list.map(suggest).collect()
        }
        JavaPlace::PropertyName(class) => fields(classes, class, |_| true),
        JavaPlace::Member(value) => match value {
            JavaValue::Session => fixed(SESSION),
            JavaValue::Class(class) => {
                let mut list = fixed(CLASS);
                if let Some(class) = class {
                    let is_new =
                        |m: &Member| !list.iter().any(|s| s.text.eq_ignore_ascii_case(&m.name));
                    let found = members(classes, class, false, is_new);
                    list.extend(found);
                }
                list
            }
            JavaValue::Object(Some(class)) => members(classes, class, true, |_| true),
            JavaValue::Object(None) => Vec::new(),
            JavaValue::Method(_) => fixed(METHOD),
            JavaValue::Property(_) => fixed(PROPERTY),
            JavaValue::Methods | JavaValue::Properties => fixed(COLLECTION),
            JavaValue::Error => fixed(ERROR),
        },
    }
}

fn fixed(members: &[&str]) -> Vec<Suggestion> {
    let suggest = |member: &&str| match member.split_once('(') {
        Some((name, _)) => Suggestion::new(name, Kind::Method, *member, 1),
        None => Suggestion::new(*member, Kind::Property, "", 1),
    };
    members.iter().map(suggest).collect()
}

/// The members that a script can write after a point.
fn members(
    classes: &JavaClasses,
    class: &str,
    of_object: bool,
    is_new: impl Fn(&Member) -> bool,
) -> Vec<Suggestion> {
    let is_wanted = |m: &Member| (of_object || m.is_static) && is_new(m);
    let mut methods = classes.methods(class, of_object);
    methods.retain(|m| is_wanted(m) && is_name(&m.name));
    // LotusScript does not distinguish capital letters.
    let mut list = by_name(&methods, |m| m.name.to_lowercase());
    list.extend(fields(classes, class, |m| is_wanted(m) && is_name(&m.name)));
    list
}

fn fields(
    classes: &JavaClasses,
    class: &str,
    is_wanted: impl Fn(&Member) -> bool,
) -> Vec<Suggestion> {
    let mut fields = classes.fields(class);
    fields.retain(is_wanted);
    let suggest = |m: Member| {
        let detail = format!("{}{}", word_static(&m), readable(&m.descriptor));
        Suggestion::new(m.name, Kind::Field, detail, 0)
    };
    fields.into_iter().map(suggest).collect()
}

/// One suggestion for all methods with the same name.
fn by_name(methods: &[Member], key: impl Fn(&Member) -> String) -> Vec<Suggestion> {
    let mut places = HashMap::new();
    let mut list: Vec<Suggestion> = Vec::new();
    for method in methods {
        let at = *places.entry(key(method)).or_insert(list.len());
        if at == list.len() {
            list.push(Suggestion::new(&method.name, Kind::Method, "", 0));
        }
        list[at].forms.push(form(method));
    }
    for suggestion in &mut list {
        suggestion.detail.clone_from(&suggestion.forms[0]);
        match suggestion.forms.len() - 1 {
            0 => suggestion.forms.clear(),
            more => suggestion.detail += &format!(" (+{more})"),
        }
    }
    list
}

/// A method as in the source, such as `boolean add(Object)`.
fn form(method: &Member) -> String {
    let result = types_of(&method.descriptor).map(|(_, result)| readable(result));
    let (word, result) = (word_static(method), result.unwrap_or_default());
    format!("{word}{result} {}{}", method.name, parameters(method))
}

fn word_static(member: &Member) -> &'static str {
    match member.is_static {
        true => "static ",
        false => "",
    }
}

fn parameters(method: &Member) -> String {
    let types = types_of(&method.descriptor).map(|(types, _)| types);
    let types: Vec<_> = types.iter().flatten().map(|t| readable(t)).collect();
    format!("({})", types.join(", "))
}

/// Whether LotusScript can have the name after a point.
fn is_name(name: &str) -> bool {
    name.len() <= LONGEST_NAME
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The class of the objects that a method returns, if all methods that could be
/// meant return the same.
pub fn result(
    classes: &JavaClasses,
    class: &str,
    name: &str,
    count: usize,
    is_static: bool,
) -> Option<String> {
    let methods = classes.methods(class, !is_static);
    let is_meant = |m: &&Member| {
        let types = types_of(&m.descriptor);
        m.name.eq_ignore_ascii_case(name)
            && (m.is_static || !is_static)
            && types.is_some_and(|(types, _)| types.len() == count)
    };
    let meant = methods.iter().filter(is_meant);
    same(meant.map(|m| types_of(&m.descriptor).map_or("", |(_, result)| result)))
}

/// The class of the objects in a field.
pub fn property(classes: &JavaClasses, class: &str, name: &str) -> Option<String> {
    let fields = classes.fields(class);
    let meant = fields.iter().filter(|f| f.name.eq_ignore_ascii_case(name));
    same(meant.map(|f| f.descriptor.as_str()))
}

fn same<'a>(mut types: impl Iterator<Item = &'a str>) -> Option<String> {
    let first = types.next()?;
    types.all(|t| t == first).then(|| class_in(first)).flatten()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::java_classes::tests::SHAPES;
    use crate::java_classes::ClassFiles;

    fn shapes() -> JavaClasses {
        let files = ClassFiles::of_archive(SHAPES.to_vec()).unwrap();
        JavaClasses {
            own: vec![Rc::new(files)],
            machine: None,
        }
    }

    /// The suggestions with their details, in alphabetical order.
    fn shown(place: &JavaPlace, before: &str) -> Vec<String> {
        let list = suggest(place, &shapes(), before).into_iter();
        let mut list: Vec<_> = list
            .map(|s| format!("{}: {}", s.text, s.detail).trim_end().to_owned())
            .collect();
        list.sort();
        list
    }

    fn shape() -> String {
        "Shape".into()
    }

    #[test]
    fn suggests_texts() {
        assert_eq!(
            shown(&JavaPlace::ClassName, ""),
            ["Shape$Corner:", "Shape:"]
        );
        assert_eq!(
            shown(&JavaPlace::Constructor(shape()), ""),
            ["()V: Shape()", "(I)V: Shape(int)"]
        );
        assert_eq!(
            shown(&JavaPlace::Signature(shape(), "area".into()), ""),
            ["()I: int area()", "(I)I: int area(int)"]
        );
        assert_eq!(
            shown(&JavaPlace::Signature(shape(), "Area".into()), "").len(),
            0
        );
        assert_eq!(
            shown(&JavaPlace::PropertyName(shape()), ""),
            ["CORNERS: static int", "next: Shape", "width: int"]
        );
        let names = shown(&JavaPlace::MethodName(shape()), "");
        assert_eq!(names.len(), 5);
        assert_eq!(names[1], "name: String name()");
    }

    #[test]
    fn suggests_members() {
        let object = |class: Option<&str>| {
            let class = class.map(str::to_owned);
            shown(&JavaPlace::Member(JavaValue::Object(class)), "")
        };
        assert_eq!(
            object(Some("Shape")),
            [
                "CORNERS: static int",
                "area: int area(int) (+1)",
                "name: String name()",
                "next: Shape",
                "of: static Shape of(String, long[], Map.Entry, Shape[][])",
                "runner: Runnable runner()",
                "self: Shape self()",
                "width: int",
            ]
        );
        assert_eq!(object(Some("Missing")).len(), 0);
        assert_eq!(object(None).len(), 0);
        let class = JavaPlace::Member(JavaValue::Class(Some(shape())));
        let class = shown(&class, "");
        assert!(class.contains(&"CORNERS: static int".to_owned()));
        assert!(class.contains(&"GetProperty: GetProperty(name)".to_owned()));
        assert!(!class.iter().any(|s| s.starts_with("area")));
        assert_eq!(class.len(), 8);
        let session = shown(&JavaPlace::Member(JavaValue::Session), "");
        assert_eq!(session[1], "GetClass: GetClass(name)");
    }

    #[test]
    fn knows_the_classes_of_results() {
        let result =
            |name: &str, count, is_static| result(&shapes(), "Shape", name, count, is_static);
        assert_eq!(result("SELF", 0, false).as_deref(), Some("Shape"));
        assert_eq!(result("of", 4, true).as_deref(), Some("Shape"));
        assert_eq!(
            result("runner", 0, false).as_deref(),
            Some("java/lang/Runnable")
        );
        // A text, a number, a method of objects only, and too many arguments.
        assert_eq!(result("name", 0, false), None);
        assert_eq!(result("area", 1, false), None);
        assert_eq!(result("self", 0, true), None);
        assert_eq!(result("self", 1, false), None);
        assert_eq!(
            property(&shapes(), "Shape", "Next").as_deref(),
            Some("Shape")
        );
        assert_eq!(property(&shapes(), "Shape", "width"), None);
    }

    #[test]
    fn leaves_out_what_is_no_name() {
        for name in ["_own", "a$b", "gr\u{fc}n", &"a".repeat(41), ""] {
            assert!(!is_name(name), "{name}");
        }
        assert!(is_name("to_String2"));
    }
}

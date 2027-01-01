//! The tags that XPages can have, with their properties: from the files `.xsp-config`
//! in plugins, and from those of the custom controls of a database.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use crate::plugins::{properties, Plugin};
use crate::xml::Node;

pub const CORE: &str = "http://www.ibm.com/xsp/core";
const MAX_DEPTH: usize = 100;
/// All controls are such ones, also if the files do not say so.
const COMPONENT: &str = "javax.faces.Component";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A control, which can be in the page itself.
    Component,
    /// The value of a property, such as a data source or an action.
    Complex,
    Converter,
    Validator,
    /// Properties that others have in common.
    Group,
}

/// The names of the elements for a kind: itself, its name, its class, its details and
/// the name of the kind on which it is based.
const KINDS: [(Kind, [&str; 5]); 5] = [
    (
        Kind::Component,
        [
            "component",
            "component-type",
            "component-class",
            "component-extension",
            "base-component-type",
        ],
    ),
    (
        Kind::Complex,
        [
            "complex-type",
            "complex-id",
            "complex-class",
            "complex-extension",
            "base-complex-id",
        ],
    ),
    (
        Kind::Converter,
        [
            "converter",
            "converter-id",
            "converter-class",
            "converter-extension",
            "base-converter-id",
        ],
    ),
    (
        Kind::Validator,
        [
            "validator",
            "validator-id",
            "validator-class",
            "validator-extension",
            "base-validator-id",
        ],
    ),
    (
        Kind::Group,
        ["group", "group-type", "", "group-extension", ""],
    ),
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    /// Of Java, or a word such as `string` in custom controls.
    pub class: String,
    /// The class of one value, if it can have several.
    pub item_class: String,
    pub title: String,
    pub description: String,
    /// The last part of the name, such as `PagePicker`.
    pub editor: String,
    /// Values that Designer suggests.
    pub values: Vec<String>,
    pub is_required: bool,
    pub is_collection: bool,
    pub is_deprecated: bool,
    /// An expression `#{…}` is not possible.
    pub is_fixed: bool,
    /// Only an expression is possible.
    pub needs_expression: bool,
    /// It has no method in Java, and its value is checked at once.
    pub is_attribute: bool,
    /// The tag for a value of this property has these properties.
    pub inner: Option<Rc<Properties>>,
}

pub type Properties = BTreeMap<String, Rc<Property>>;

#[derive(Debug)]
pub struct Tag {
    pub kind: Kind,
    pub title: String,
    pub description: String,
    /// Where it is from, such as the name of a plugin.
    pub origin: String,
    pub properties: Properties,
    /// Its own class and those on which it is based.
    pub classes: Vec<String>,
    /// The places for other controls that are known.
    pub facets: Vec<String>,
    /// The property with the values that are in the tag itself.
    pub usual: Option<String>,
}

struct Definition {
    kind: Kind,
    class: String,
    base: Option<String>,
    groups: Vec<String>,
    properties: Vec<Rc<Property>>,
    tag: Option<(String, String)>,
    title: String,
    description: String,
    facets: Vec<String>,
    usual: Option<String>,
    plugin: String,
}

/// All tags of some plugins or controls.
#[derive(Default)]
pub struct Tags {
    /// By the address of the namespace and the name.
    pub list: BTreeMap<String, BTreeMap<String, Rc<Tag>>>,
    /// The usual prefix of each namespace.
    pub prefixes: BTreeMap<String, String>,
    /// Java classes that tags have.
    classes: HashSet<String>,
    /// What every control can have.
    pub component: Properties,
}

impl Tags {
    pub fn of_plugins<'a>(plugins: impl IntoIterator<Item = &'a Plugin>) -> Self {
        let mut all = HashMap::new();
        let mut tags = Self::default();
        for plugin in plugins {
            let is_wanted = |n: &str| n.ends_with(".xsp-config");
            let mut files = plugin.files(is_wanted);
            if files.is_empty() {
                continue;
            }
            // Copies from which the others were made come last, as the first one counts.
            let is_copy = |name: &str| name.contains("/raw");
            files.sort_by(|a, b| (is_copy(&a.0), &a.0).cmp(&(is_copy(&b.0), &b.0)));
            let wanted: HashSet<_> = files.iter().map(|(name, _)| text_file(name)).collect();
            let texts = plugin.files(|n| wanted.contains(n)).into_iter();
            let texts: HashMap<_, _> = texts
                .map(|(name, data)| {
                    // Such files are in Latin-1.
                    let text: String = data.into_iter().map(char::from).collect();
                    (name, properties(&text))
                })
                .collect();
            let none = HashMap::new();
            for (name, data) in &files {
                let texts = texts.get(&text_file(name)).unwrap_or(&none);
                let Some(root) = Node::of(&String::from_utf8_lossy(data)) else {
                    continue;
                };
                tags.add(&root, texts, &plugin.name, &mut all);
            }
        }
        tags.component = properties_of((Kind::Component, COMPONENT.to_owned()), &all).0;
        for (key, definition) in &all {
            let Some((namespace, name)) = &definition.tag else {
                continue;
            };
            let (mut own, mut classes) = properties_of(key.clone(), &all);
            if definition.kind == Kind::Component {
                for (name, property) in &tags.component {
                    own.entry(name.clone()).or_insert_with(|| property.clone());
                }
            }
            tags.classes.extend(classes.iter().cloned());
            classes.dedup();
            let tag = Tag {
                kind: definition.kind,
                title: definition.title.clone(),
                description: definition.description.clone(),
                origin: definition.plugin.clone(),
                properties: own,
                classes,
                facets: definition.facets.clone(),
                usual: definition.usual.clone(),
            };
            let list = tags.list.entry(namespace.clone()).or_default();
            list.insert(name.clone(), Rc::new(tag));
        }
        tags
    }

    fn add(
        &mut self,
        root: &Node,
        texts: &HashMap<String, String>,
        plugin: &str,
        all: &mut HashMap<(Kind, String), Definition>,
    ) {
        let namespace = root.get("faces-config-extension/namespace-uri");
        let Some(namespace) = namespace else {
            return;
        };
        if let Some(prefix) = root.get("faces-config-extension/default-prefix") {
            let prefixes = &mut self.prefixes;
            prefixes
                .entry(namespace.to_owned())
                .or_insert(prefix.to_owned());
        }
        let text = |text: Option<&str>| said(text, texts);
        for (kind, [element, id, class, extension, base]) in KINDS {
            for node in root.all(element) {
                let Some(id) = node.get(id) else {
                    continue;
                };
                let more = |name: &str| node.get(&format!("{extension}/{name}"));
                let owned = |text: Option<&str>| text.unwrap_or_default().to_owned();
                let tag = more("tag-name").map(|t| (namespace.to_owned(), t.to_owned()));
                let texts_of = |name| node.all(name).map(|n| n.text.trim().to_owned());
                let facets = node.all("facet").filter_map(|f| f.get("facet-name"));
                let definition = Definition {
                    kind,
                    class: owned(node.get(class)),
                    base: more(base).map(str::to_owned),
                    groups: texts_of("group-type-ref").collect(),
                    properties: own_properties(node, texts),
                    tag,
                    title: text(node.get("display-name")),
                    description: text(node.get("description")),
                    facets: facets.map(str::to_owned).collect(),
                    usual: more("default-property").map(str::to_owned),
                    plugin: plugin.to_owned(),
                };
                all.entry((kind, id.to_owned())).or_insert(definition);
            }
        }
    }

    /// Adds the custom control in a file `.xsp-config`. `general` has what every
    /// control can have. Returns its namespace and name.
    pub fn add_control(
        &mut self,
        text: &str,
        general: Option<&Self>,
        facets: Vec<String>,
    ) -> Option<(String, String)> {
        let root = Node::of(text)?;
        let namespace = root.get("faces-config-extension/namespace-uri")?;
        if let Some(prefix) = root.get("faces-config-extension/default-prefix") {
            let prefixes = &mut self.prefixes;
            prefixes.insert(namespace.to_owned(), prefix.to_owned());
        }
        let node = root.all("composite-component").next()?;
        let name = node.get("composite-name")?;
        let none = HashMap::new();
        let mut own = general.map_or_else(Properties::new, |g| g.component.clone());
        own.extend(by_name(own_properties(node, &none)));
        let tag = Tag {
            kind: Kind::Component,
            title: node.get("display-name").unwrap_or_default().to_owned(),
            description: node.get("description").unwrap_or_default().to_owned(),
            origin: "this database".to_owned(),
            properties: own,
            classes: Vec::new(),
            facets,
            usual: None,
        };
        let list = self.list.entry(namespace.to_owned()).or_default();
        list.insert(name.to_owned(), Rc::new(tag));
        Some((namespace.to_owned(), name.to_owned()))
    }

    pub fn find(&self, namespace: &str, name: &str) -> Option<&Rc<Tag>> {
        self.list.get(namespace)?.get(name)
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether a tag can be the value of a property; `None` if this is not known.
    pub fn fits(&self, tag: &Tag, property: &Property) -> Option<bool> {
        let class = property.item_or_class();
        match class {
            _ if property.is_simple() => return Some(false),
            "java.lang.Object" if tag.kind == Kind::Component => return Some(false),
            "javax.faces.convert.Converter" if tag.kind == Kind::Converter => return Some(true),
            "javax.faces.validator.Validator" if tag.kind == Kind::Validator => return Some(true),
            // The actions of XPages are such ones in their own way.
            "javax.faces.el.MethodBinding" => {
                let is_action = |c: &String| c.ends_with(".MethodBindingEx");
                return tag.classes.iter().any(is_action).then_some(true);
            }
            _ => {}
        }
        if tag.classes.iter().any(|c| c == class) {
            return Some(true);
        }
        // Classes of Java can be based on others that no file names.
        let is_known = self.classes.contains(class)
            || matches!(
                class,
                "javax.faces.convert.Converter" | "javax.faces.validator.Validator"
            );
        is_known.then_some(false)
    }

    /// Whether text that is no expression can be the value of a property.
    pub fn can_be_text(&self, property: &Property) -> bool {
        !property.needs_expression && !self.classes.contains(property.item_or_class())
    }
}

impl Property {
    fn item_or_class(&self) -> &str {
        match self.item_class.as_str() {
            "" => &self.class,
            class => class,
        }
    }

    /// Whether its values are texts, numbers and the like.
    pub fn is_simple(&self) -> bool {
        let class = self.item_or_class();
        self.inner.is_none()
            && (self.is_boolean()
                || self.is_number()
                || matches!(class, "java.lang.String" | "string" | "char"))
    }

    pub fn is_boolean(&self) -> bool {
        matches!(self.class.as_str(), "boolean" | "java.lang.Boolean")
    }

    pub fn is_number(&self) -> bool {
        let names = ["int", "long", "short", "byte", "double", "float"];
        let class = self.class.as_str();
        let classes = ["Integer", "Long", "Short", "Byte", "Double", "Float"];
        names.contains(&class)
            || class
                .strip_prefix("java.lang.")
                .is_some_and(|c| classes.contains(&c))
    }
}

/// The file with the texts for another one.
fn text_file(name: &str) -> String {
    let base = name.strip_suffix(".xsp-config").unwrap_or(name);
    format!("{base}.properties")
}

/// A text, or the one that is in another file under this name.
fn said(text: Option<&str>, texts: &HashMap<String, String>) -> String {
    let text = text.unwrap_or_default();
    let name = text.strip_prefix('%').and_then(|t| t.strip_suffix('%'));
    let text = match name {
        Some(name) => texts.get(name).map_or("", String::as_str),
        None => text,
    };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    without_markup(&text)
}

/// Some texts have codes of HTML.
fn without_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        let inner = &rest[at + 1..];
        let end = inner.find('>').filter(|_| {
            let inner = inner.trim_start_matches('/');
            inner.starts_with(|c: char| c.is_ascii_alphabetic())
        });
        out += &rest[..at];
        match end {
            Some(end) => rest = &inner[end + 1..],
            None => {
                out.push('<');
                rest = inner;
            }
        }
    }
    out + rest
}

fn by_name(list: Vec<Rc<Property>>) -> impl Iterator<Item = (String, Rc<Property>)> {
    list.into_iter().map(|p| (p.name.clone(), p))
}

fn own_properties(node: &Node, texts: &HashMap<String, String>) -> Vec<Rc<Property>> {
    let mut found = Vec::new();
    for element in ["property", "attribute", "property-type"] {
        // Those of custom controls are written like `property`.
        let word = if element == "attribute" {
            "attribute"
        } else {
            "property"
        };
        for node in node.all(element) {
            let Some(name) = node.get(&format!("{word}-name")) else {
                continue;
            };
            let more = |name: &str| node.get(&format!("{word}-extension/{name}"));
            let is = |name: &str| more(name) == Some("true");
            let is_not = |name: &str| more(name) == Some("false");
            let owned = |text: Option<&str>| text.unwrap_or_default().to_owned();
            let inner = (element == "property-type")
                .then(|| Rc::new(by_name(own_properties(node, texts)).collect()));
            let editor = more("designer-extension/editor").unwrap_or_default();
            let values = more("designer-extension/editor-parameter").unwrap_or_default();
            let values = values.lines().map(str::trim).filter(|v| !v.is_empty());
            found.push(Rc::new(Property {
                name: name.to_owned(),
                class: owned(node.get(&format!("{word}-class"))),
                item_class: owned(more("property-item-class")),
                title: said(node.get("display-name"), texts),
                description: said(node.get("description"), texts),
                editor: editor.rsplit('.').next().unwrap_or_default().to_owned(),
                values: values.map(str::to_owned).collect(),
                is_required: is("required"),
                is_collection: is("collection-property") || is("array-property"),
                is_deprecated: is("is-deprecated"),
                is_fixed: is_not("allow-run-time-binding"),
                needs_expression: is_not("allow-non-binding"),
                is_attribute: element == "attribute",
                inner,
            }));
        }
    }
    found
}

/// The properties of a definition and of all on which it is based, and the classes.
fn properties_of(
    key: (Kind, String),
    all: &HashMap<(Kind, String), Definition>,
) -> (Properties, Vec<String>) {
    let (mut found, mut classes) = (Properties::new(), Vec::new());
    let mut known = HashSet::new();
    let mut open = vec![key];
    // The own properties count more than those of the bases.
    while let Some(key) = open.pop() {
        if known.len() > MAX_DEPTH || !known.insert(key.clone()) {
            continue;
        }
        let Some(definition) = all.get(&key) else {
            continue;
        };
        for property in &definition.properties {
            let name = property.name.clone();
            found.entry(name).or_insert_with(|| property.clone());
        }
        if !definition.class.is_empty() {
            classes.push(definition.class.clone());
        }
        open.extend(definition.base.clone().map(|b| (key.0, b)));
        let groups = definition.groups.iter().cloned();
        open.extend(groups.map(|g| (Kind::Group, g)));
    }
    (found, classes)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::plugins::tests::{of_archive, zip};

    fn property(name: &str, class: &str, more: &str) -> String {
        format!(
            "<property><description>%{name}%</description><property-name>{name}</property-name>\
             <property-class>{class}</property-class>\
             <property-extension>{more}</property-extension></property>"
        )
    }

    fn component(name: &str, more: &str, properties: &[String]) -> String {
        let properties = properties.concat();
        format!(
            "<component><component-type>t.{name}</component-type>\
             <component-class>c.{name}</component-class>{properties}\
             <component-extension><tag-name>{name}</tag-name>{more}</component-extension></component>"
        )
    }

    /// Some tags of a plugin.
    pub fn of_plugin() -> Tags {
        let string = "java.lang.String";
        let (required, fixed) = (
            "<required>true</required>",
            "<allow-run-time-binding>false</allow-run-time-binding>",
        );
        let several = "<collection-property>true</collection-property>\
                       <property-item-class>c.Source</property-item-class>";
        let values =
            "<designer-extension><editor>x.comboParameterEditor</editor><editor-parameter>\
                      div\n  span </editor-parameter></designer-extension>";
        let general = [
            property("id", string, fixed),
            property("rendered", "boolean", ""),
            property("loaded", "boolean", fixed),
            property(
                "binding",
                "c.Binding",
                "<allow-non-binding>false</allow-non-binding>",
            ),
        ];
        let general = format!(
            "<component><component-type>{COMPONENT}</component-type>{}</component>",
            general.concat()
        );
        let parts = [
            general,
            component(
                "view",
                "<base-component-type>t.panel</base-component-type>",
                &[],
            ),
            component("panel", "", &[property("data", "java.util.List", several)]),
            component(
                "text",
                "",
                &[
                    property("value", "java.lang.Object", ""),
                    property("tagName", string, values),
                    property("rows", "int", ""),
                ],
            ),
            component(
                "repeat",
                "",
                &[
                    property("value", "java.lang.Object", required),
                    property("var", string, fixed),
                ],
            ),
        ];
        let source = [
            property("var", string, required),
            property("formName", string, ""),
        ];
        let text = format!(
            "<faces-config><faces-config-extension><namespace-uri>{CORE}</namespace-uri>\
             <default-prefix>xp</default-prefix></faces-config-extension>{}\
             <complex-type><complex-id>s</complex-id><complex-class>c.Source</complex-class>{}\
             <complex-extension><tag-name>dominoDocument</tag-name></complex-extension>\
             </complex-type></faces-config>",
            parts.concat(),
            source.concat()
        );
        let texts = b"value=What is\\u0020 <b>shown</b>\nvar=Its name\n";
        let manifest = b"Manifest-Version: 1.0\nBundle-SymbolicName: a\nBundle-Version: 1.0.0\n";
        let plugin = zip(&[
            ("META-INF/MANIFEST.MF", manifest),
            ("x/a.xsp-config", text.as_bytes()),
            ("x/a.properties", texts),
        ]);
        Tags::of_plugins(&of_archive(&[("plugins/a.jar", &plugin)]).list)
    }

    /// A custom control.
    pub fn of_control(general: &Tags) -> Tags {
        let text = format!(
            "<faces-config><faces-config-extension>\
             <namespace-uri>http://www.ibm.com/xsp/custom</namespace-uri>\
             <default-prefix>xc</default-prefix></faces-config-extension>\
             <composite-component><composite-name>menu</composite-name>{}\
             <property-type><property-name>links</property-name>{}</property-type>\
             </composite-component></faces-config>",
            property("caption", "string", "<required>true</required>"),
            property("target", "string", ""),
        );
        let mut tags = Tags::default();
        let name = tags.add_control(&text, Some(general), vec!["left".into(), "right".into()]);
        assert_eq!(name.unwrap().1, "menu");
        tags
    }

    #[test]
    fn reads_tags() {
        let tags = of_plugin();
        let view = tags.find(CORE, "view").unwrap();
        let names: Vec<_> = view.properties.keys().map(String::as_str).collect();
        assert_eq!(names, ["binding", "data", "id", "loaded", "rendered"]);
        let text = tags.find(CORE, "text").unwrap();
        assert_eq!(text.properties["value"].description, "What is shown");
        assert_eq!(text.properties["tagName"].values, ["div", "span"]);
        let source = tags.find(CORE, "dominoDocument").unwrap();
        assert_eq!(source.kind, Kind::Complex);
        assert_eq!(tags.fits(source, &view.properties["data"]), Some(true));
        assert_eq!(tags.fits(text, &view.properties["data"]), Some(false));
        let controls = of_control(&tags);
        let menu = controls
            .find("http://www.ibm.com/xsp/custom", "menu")
            .unwrap();
        assert!(menu.properties["caption"].is_required && menu.properties.contains_key("id"));
        let links = menu.properties["links"].inner.as_ref().unwrap();
        assert!(links.contains_key("target"));
    }

    #[test]
    fn leaves_out_codes() {
        assert_eq!(without_markup("a <i>b</i> < c <d"), "a b < c <d");
    }
}

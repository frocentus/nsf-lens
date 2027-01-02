//! Checks XPages and custom controls while they are written, and suggests tags,
//! properties and values. The rules are those of the XPages compiler of Notes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use nsf_writer::{ScriptProblem, Severity};

use crate::expressions;
use crate::java_classes::{readable, types_of, JavaClasses, Member};
use crate::java_suggestions::Kind as Look;
use crate::xml::{self, decoded, is_name, End, Part, Token};
use crate::xsp_tags::{Kind, Properties, Property, Tag, Tags, CORE};

/// What an XPage can use besides its own tags.
pub struct Site<'a> {
    /// From the plugins; empty if they are not known.
    pub tags: &'a Tags,
    /// The custom controls of the database.
    pub controls: &'a Tags,
    /// Libraries that the database names, and that were not found.
    pub missing: &'a [String],
    /// The library with a tag that this database does not use.
    pub elsewhere: &'a dyn Fn(&str, &str) -> Option<String>,
    /// The properties of the custom control itself, if it is one.
    pub own: Option<&'a Tag>,
    pub names: &'a Names,
    /// It uses a library that can have its own language for expressions.
    pub has_other_language: bool,
    pub beans: &'a [Bean],
    /// The classes of beans.
    pub classes: &'a dyn Fn() -> JavaClasses,
    /// The fields of a form, or of all.
    pub fields: &'a dyn Fn(Option<&str>) -> Vec<String>,
}

/// The names of elements of the design, as XPages write them.
#[derive(Debug, Default)]
pub struct Names {
    /// Such as `home.xsp`.
    pub pages: Vec<String>,
    pub views: Vec<String>,
    pub forms: Vec<String>,
    /// Images, style sheets, script libraries and other files.
    pub files: Vec<String>,
}

/// An object that expressions can use by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bean {
    pub name: String,
    /// Such as `org/example/Demo`.
    pub class: String,
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub look: Look,
    pub detail: String,
    pub documentation: String,
    /// What is written instead of `part`.
    pub text: String,
    /// The text has places for the cursor such as `$1`.
    pub is_snippet: bool,
    /// Another suggestion follows.
    pub again: bool,
    pub part: Part,
    /// Something that has to be added elsewhere.
    pub also: Option<(usize, String)>,
    /// Lower ones come first.
    pub rank: usize,
}

/// A tag in the page, in the order of their beginnings.
struct Element {
    tag: xml::Tag,
    /// The address of its namespace; nothing for tags of HTML.
    namespace: Option<String>,
    /// The name without the prefix.
    name: String,
    parent: Option<usize>,
    children: Vec<usize>,
    texts: Vec<Part>,
}

#[derive(Default)]
struct Page {
    elements: Vec<Element>,
    /// Those that have no end yet.
    open: Vec<usize>,
    fault: Option<(Part, String)>,
    /// The addresses of the prefixes at the end.
    prefixes: HashMap<String, String>,
}

enum Role<'a> {
    Tag(&'a Rc<Tag>),
    /// `xp:this.data` and the like.
    Property(&'a str),
    /// HTML, or what nobody knows here.
    Other,
    Unknown,
}

fn split(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or(("", name))
}

/// The local name of an attribute, if it sets a property.
fn property_of(name: &str) -> Option<&str> {
    let (prefix, local) = split(name);
    let is_other = name == "xmlns"
        || matches!(prefix, "xmlns" | "xml")
        || local == "key" && !prefix.is_empty();
    (!is_other).then_some(local)
}

impl Page {
    fn of(text: &str, xml: &xml::Xml) -> Self {
        let mut page = Self {
            fault: xml.fault.clone(),
            ..Self::default()
        };
        let mut outer: Vec<HashMap<String, String>> = Vec::new();
        for token in &xml.tokens {
            match token {
                Token::Open(tag) => {
                    let before = page.prefixes.clone();
                    page.add_prefixes(text, tag);
                    page.element(text, tag);
                    match tag.is_empty {
                        true => page.prefixes = before,
                        false => {
                            outer.push(before);
                            page.open.push(page.elements.len() - 1);
                        }
                    }
                }
                Token::Close(name) => {
                    let Some(at) = page.open.pop() else {
                        let message = "no tag with this name is open".to_owned();
                        page.fault.get_or_insert((name.clone(), message));
                        continue;
                    };
                    page.prefixes = outer.pop().unwrap_or_default();
                    let begin = page.elements[at].tag.name.clone();
                    if text[begin.clone()] == text[name.clone()] {
                        continue;
                    }
                    // Perhaps only the end of an inner tag is missing.
                    let is_it = |&at: &usize| {
                        let begin = page.elements[at].tag.name.clone();
                        text[begin] == text[name.clone()]
                    };
                    let fault = match page.open.iter().rposition(is_it) {
                        Some(outside) => {
                            page.open.truncate(outside);
                            page.prefixes = outer.drain(outside..).next().unwrap_or_default();
                            let message = format!("the end </{}> is missing", &text[begin.clone()]);
                            (begin, message)
                        }
                        None => {
                            let message = format!("</{}> is expected here", &text[begin]);
                            (name.clone(), message)
                        }
                    };
                    page.fault.get_or_insert(fault);
                }
                Token::Text(part) | Token::Data(part) => {
                    if let Some(&at) = page.open.last() {
                        page.elements[at].texts.push(part.clone());
                    }
                }
            }
        }
        page
    }

    fn add_prefixes(&mut self, text: &str, tag: &xml::Tag) {
        for attribute in &tag.attributes {
            let address = decoded(&text[attribute.value.clone()]);
            match split(&text[attribute.name.clone()]) {
                ("xmlns", prefix) => self.prefixes.insert(prefix.to_owned(), address),
                ("", "xmlns") => self.prefixes.insert(String::new(), address),
                _ => None,
            };
        }
    }

    fn element(&mut self, text: &str, tag: &xml::Tag) {
        let (prefix, name) = split(&text[tag.name.clone()]);
        let namespace = self.prefixes.get(prefix).cloned();
        if namespace.is_none() && !prefix.is_empty() {
            let message =
                format!("the prefix {prefix} has no address, such as xmlns:{prefix}=\"…\"");
            self.fault.get_or_insert((tag.name.clone(), message));
        }
        let parent = self.open.last().copied();
        if let Some(parent) = parent {
            let number = self.elements.len();
            self.elements[parent].children.push(number);
        }
        self.elements.push(Element {
            tag: tag.clone(),
            namespace: namespace.filter(|_| !prefix.is_empty()),
            name: name.to_owned(),
            parent,
            children: Vec::new(),
            texts: Vec::new(),
        });
    }
}

impl Site<'_> {
    fn find(&self, namespace: &str, name: &str) -> Option<&Rc<Tag>> {
        let plugins = self.tags.find(namespace, name);
        plugins.or_else(|| self.controls.find(namespace, name))
    }

    fn role<'a>(&'a self, element: &'a Element) -> Role<'a> {
        let Some(namespace) = &element.namespace else {
            return Role::Other;
        };
        if let Some(name) = element.name.strip_prefix("this.") {
            return Role::Property(name);
        }
        if let Some(tag) = self.find(namespace, &element.name) {
            return Role::Tag(tag);
        }
        let lists = [&self.tags.list, &self.controls.list];
        let prefixes = &self.tags.prefixes;
        match lists.iter().any(|l| l.contains_key(namespace)) || prefixes.contains_key(namespace) {
            true => Role::Unknown,
            false => Role::Other,
        }
    }

    /// What can be set in a tag, if it is known. Groups of properties of a custom control
    /// have tags with the name of the property.
    fn properties<'a>(&'a self, page: &'a Page, number: usize) -> Option<&'a Properties> {
        let element = &page.elements[number];
        match self.role(element) {
            Role::Tag(tag) => Some(&tag.properties),
            Role::Unknown => self.property(page, element.parent?)?.inner.as_deref(),
            _ => None,
        }
    }

    /// The property that a tag such as `xp:this.data` sets.
    fn property<'a>(&'a self, page: &'a Page, number: usize) -> Option<&'a Rc<Property>> {
        let element = &page.elements[number];
        let name = element.name.strip_prefix("this.")?;
        self.properties(page, element.parent?)?.get(name)
    }
}

/// The mistakes in an XPage or custom control.
pub fn check(text: &str, site: &Site) -> Vec<ScriptProblem> {
    let xml = xml::read(text);
    let page = Page::of(text, &xml);
    let mut found = Check {
        text,
        site,
        page: &page,
        found: Vec::new(),
        ids: HashMap::new(),
    };
    let missing_end = || {
        let (name, message) = match (&xml.end, page.open.last()) {
            (End::Text, None) => return None,
            (End::Text, Some(&at)) => {
                let name = page.elements[at].tag.name.clone();
                let message = format!("the end </{}> is missing", &text[name.clone()]);
                (name, message)
            }
            (End::AttributeName(tag, _) | End::Value(tag, ..), _) => {
                (tag.name.clone(), "this tag has no end".to_owned())
            }
            (End::TagName(at) | End::CloseName(at), _) => {
                (*at..text.len(), "this tag has no end".to_owned())
            }
            _ => (
                text.trim_end().len().saturating_sub(1)..text.len(),
                "the end of the text comes too early".to_owned(),
            ),
        };
        Some((name, message))
    };
    // What follows would often be wrong, too.
    if let Some((part, message)) = page.fault.clone().or_else(missing_end) {
        found.add(part, message);
    } else if !site.tags.is_empty() {
        for number in 0..page.elements.len() {
            found.element(number);
        }
    }
    let mut list = found.found;
    list.sort_by_key(|p| (p.line, p.start));
    list
}

struct Check<'a> {
    text: &'a str,
    site: &'a Site<'a>,
    page: &'a Page,
    found: Vec<ScriptProblem>,
    ids: HashMap<String, ()>,
}

impl<'a> Check<'a> {
    fn text(&self, part: &Part) -> &'a str {
        &self.text[part.clone()]
    }

    fn add(&mut self, part: Part, message: impl Into<String>) {
        self.add_with(part, message.into(), Severity::Error);
    }

    fn add_with(&mut self, part: Part, message: String, severity: Severity) {
        let (line, start) = position(self.text, part.start);
        // Only the first line is marked.
        let inner = self.text(&part).lines().next().unwrap_or_default();
        let end = start + inner.encode_utf16().count().max(1);
        self.found.push(ScriptProblem {
            line,
            start,
            end,
            message,
            severity,
        });
    }

    fn element(&mut self, number: usize) {
        let (site, page) = (self.site, self.page);
        let element = &page.elements[number];
        let name = element.tag.name.clone();
        let full = self.text(&name);
        let parent = element.parent.map(|p| &page.elements[p]);
        let role = parent.map(|p| site.role(p));
        match site.role(element) {
            Role::Other => {
                // Notes writes such tags into the page as they are, without a word.
                let namespace = element.namespace.as_deref().unwrap_or_default();
                let library = match namespace {
                    "" => None,
                    _ => (site.elsewhere)(namespace, &element.name),
                };
                if let Some(library) = library {
                    self.add_with(name, not_named(full, &library), Severity::Information);
                }
            }
            Role::Unknown => {
                let namespace = element.namespace.as_deref().unwrap_or_default();
                if site.properties(page, number).is_some() {
                    return;
                }
                if let Some(library) = (site.elsewhere)(namespace, &element.name) {
                    self.add(name, not_named(full, &library));
                } else if let Some(library) = site.missing.first() {
                    let message =
                        format!("{full} is not known, and the library {library} was not found");
                    self.add_with(name, message, Severity::Information);
                } else {
                    self.add(name, format!("there is no tag {full}"));
                }
            }
            Role::Property(property) => match role {
                Some(Role::Tag(tag)) => self.property_tag(number, property, tag),
                Some(Role::Unknown) => {}
                _ => self.add(name, format!("{full} can only be in a control or its like")),
            },
            Role::Tag(tag) => {
                let is_value = match role {
                    Some(Role::Property(_)) => true,
                    Some(Role::Tag(outer)) => outer.usual.is_some(),
                    _ => false,
                };
                if tag.kind != Kind::Component && !is_value {
                    let message =
                        format!("{full} can only be in a property, such as <xp:this.data>");
                    self.add(name, message);
                }
                self.tag(number, tag);
            }
        }
    }

    fn tag(&mut self, number: usize, tag: &Rc<Tag>) {
        let page = self.page;
        let element = &page.elements[number];
        let full = self.text(&element.tag.name);
        let mut set = BTreeSet::new();
        for attribute in &element.tag.attributes {
            let Some(name) = property_of(self.text(&attribute.name)) else {
                continue;
            };
            set.insert(name);
            let value = decoded(self.text(&attribute.value));
            match tag.properties.get(name) {
                Some(property) => self.value(property, &value, &attribute.value),
                // All tags can have these.
                None if matches!(name, "loaded" | "key") => {}
                None => {
                    let part = attribute.name.clone();
                    self.add(part, format!("{full} has no property {name}"));
                }
            }
            if name == "id" && tag.kind == Kind::Component {
                self.id(&value, &attribute.value);
            }
        }
        for &child in &element.children {
            let child = &page.elements[child];
            let Some(name) = child.name.strip_prefix("this.") else {
                continue;
            };
            let has_text = child.texts.iter().any(|t| !self.text(t).trim().is_empty());
            let has_value = has_text || !child.children.is_empty();
            let can_repeat = name == "facets" || child.namespace.is_none();
            if !set.insert(name) && !can_repeat {
                let part = child.tag.name.clone();
                self.add(part, format!("{name} was already set for this {full}"));
            } else if !has_value {
                set.remove(name);
            }
        }
        let required = tag.properties.values().filter(|p| p.is_required);
        let missing: Vec<_> = required
            .map(|p| p.name.as_str())
            .filter(|name| !set.contains(name))
            .collect();
        if !missing.is_empty() {
            let message = format!("{full} needs the property {}", missing.join(", "));
            self.add(element.tag.name.clone(), message);
        }
    }

    fn id(&mut self, value: &str, part: &Part) {
        let mut letters = value.chars();
        let is_first = letters
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_');
        let is_valid = is_first && letters.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'));
        if value.contains("#{") || value.contains("${") {
            return;
        }
        if !is_valid {
            let message = "an id begins with a letter, and has only letters, digits, _ and -";
            self.add(part.clone(), message);
        } else if self.ids.insert(value.to_owned(), ()).is_some() {
            self.add(
                part.clone(),
                format!("there is another control with the id {value}"),
            );
        }
    }

    /// Checks a text as the value of a property.
    fn value(&mut self, property: &Property, value: &str, part: &Part) {
        let name = &property.name;
        let is_expression = value.contains("#{") || value.contains("${");
        if property.is_fixed && is_dynamic(value) {
            let message =
                format!("{name} cannot have an expression #{{…}}, which changes while the page runs; ${{…}} is possible");
            self.add(part.clone(), message);
        } else if is_expression {
            self.expressions(property, value, part);
        } else if value.trim().is_empty() {
        } else if !self.site.tags.can_be_text(property) {
            let message = match property.needs_expression {
                true => format!("{name} needs an expression such as #{{…}}"),
                false => format!("{name} needs a tag or an expression as its value, not a text"),
            };
            self.add(part.clone(), message);
        } else if property.is_boolean() && !is_boolean(value) {
            // Notes takes other texts as false, except here.
            let severity = match property.is_attribute && name != "loaded" {
                true => Severity::Error,
                false => Severity::Information,
            };
            self.add_with(part.clone(), format!("{name} is true or false"), severity);
        } else if property.is_number() && value.trim().parse::<f64>().is_err() {
            let message = format!("{name} is a number");
            self.add_with(part.clone(), message, Severity::Information);
        }
    }

    /// Checks the expressions in a value, as far as they are not in another language such as
    /// JavaScript.
    fn expressions(&mut self, property: &Property, value: &str, part: &Part) {
        if self.site.has_other_language {
            return;
        }
        let mut at = 0;
        while let Some(open) = next_expression(value, at) {
            at = open + 2;
            if value[..open].ends_with('\\') {
                continue;
            }
            let inner = &value[at..];
            let Some(end) = inner.find('}') else {
                let message = "this is no expression but a text, as it has no end }";
                let place = self.place(part, value, open, open..value.len());
                self.add_with(place, message.into(), Severity::Information);
                return;
            };
            match prefix_of(inner) {
                Some("id") => at += end,
                // The code can have such signs, too.
                Some(_) => return,
                None => match expressions::read(value, at) {
                    Ok(expression) => {
                        at = expression.end;
                        for path in &expression.paths {
                            if let Some((found, message)) = self.unknown_property(property, path) {
                                let place = self.place(part, value, open, found);
                                self.add_with(place, message, Severity::Information);
                            }
                        }
                    }
                    Err(fault) => {
                        let place = self.place(part, value, open, fault.part);
                        self.add(place, fault.message);
                        return;
                    }
                },
            }
        }
    }

    /// The place in the page for one in the value, whose expression begins at `open`. It is
    /// the whole value if the page has it in another form, such as with `&lt;`.
    fn place(&self, part: &Part, value: &str, open: usize, found: Part) -> Part {
        let raw = self.text(part);
        let mut places = raw.match_indices(&value[open..found.end]);
        match (places.next(), places.next()) {
            _ if raw == value => part.start + found.start..part.start + found.end,
            (Some((at, _)), None) => {
                let start = part.start + at;
                start + found.start - open..start + found.end - open
            }
            _ => part.clone(),
        }
    }

    /// A property that the class of a managed bean does not have.
    fn unknown_property(
        &self,
        property: &Property,
        path: &expressions::Path,
    ) -> Option<(Part, String)> {
        // These name a method instead.
        if path.len() < 2 || property.class == "javax.faces.el.MethodBinding" {
            return None;
        }
        let bean = self.site.beans.iter().find(|b| b.name == path[0].0)?;
        if variables(self.text, self.site).contains_key(&bean.name) {
            return None;
        }
        let classes = (self.site.classes)();
        let mut class = bean.class.clone();
        for (name, start) in &path[1..] {
            if !classes.has_only_getters(&class) {
                return None;
            }
            let found = getters(&classes, &class);
            let Some((_, result)) = found.get(*name) else {
                let is_method = classes
                    .methods(&class, true)
                    .iter()
                    .any(|m| m.name == *name);
                let message = format!(
                    "{} had no property {name} in the last build, for which it needs a public \
                     method such as get{}()",
                    class.replace('/', "."),
                    capitalized(name),
                );
                let is_wrong = *name != "class" && !is_method;
                return is_wrong.then(|| (*start..start + name.len(), message));
            };
            class = result.strip_prefix('L')?.strip_suffix(';')?.to_owned();
        }
        None
    }

    /// Checks a tag such as `xp:this.data` in the tag `outer`.
    fn property_tag(&mut self, number: usize, name: &str, outer: &Rc<Tag>) {
        let (site, page) = (self.site, self.page);
        let element = &page.elements[number];
        let full = self.text(&element.tag.name);
        if name == "facets" && outer.kind == Kind::Component {
            self.facets(element);
            return;
        }
        let Some(property) = outer.properties.get(name) else {
            if name != "loaded" {
                let parent = element.parent.map(|p| &page.elements[p].tag.name);
                let parent = parent.map_or("", |p| self.text(p));
                let message = format!("{parent} has no property {name}");
                self.add(element.tag.name.clone(), message);
            }
            return;
        };
        for part in &element.texts {
            // Expressions are often in <![CDATA[…]]>, where nothing is a code.
            let text = decoded(self.text(part));
            let trimmed = self.text(part).trim_start();
            let start = part.end - trimmed.len();
            if !trimmed.is_empty() {
                self.value(property, &text, &(start..part.end));
            }
        }
        for (place, &child) in element.children.iter().enumerate() {
            let child = &page.elements[child];
            let part = child.tag.name.clone();
            let child_name = self.text(&part);
            if place > 0 && !property.is_collection && !property.is_simple() {
                self.add(part, format!("{full} can only have one value"));
                break;
            }
            let fits = match site.role(child) {
                Role::Tag(tag) => site.tags.fits(tag, property),
                Role::Property(_) => Some(false),
                Role::Other | Role::Unknown => property.is_simple().then_some(false),
            };
            if fits == Some(false) {
                self.add(part, format!("{child_name} cannot be a value of {name}"));
            }
        }
    }

    fn facets(&mut self, element: &Element) {
        let page = self.page;
        for part in &element.texts {
            let trimmed = self.text(part).trim_start();
            if !trimmed.is_empty() {
                let start = part.end - trimmed.len();
                self.add(start..part.end, "only controls can be here, no text");
            }
        }
        let mut keys = HashSet::new();
        for &child in &element.children {
            let child = &page.elements[child];
            let part = child.tag.name.clone();
            if child.namespace.is_none() {
                self.add(part, "only controls can be here, for example xp:panel");
                continue;
            }
            let mut attributes = child.tag.attributes.iter();
            let key = attributes.find(|a| {
                let (prefix, name) = split(self.text(&a.name));
                name == "key" && !prefix.is_empty()
            });
            match key {
                None => self.add(
                    part,
                    "xp:key is missing, the name of the place for this control",
                ),
                Some(key) if !keys.insert(self.text(&key.value)) => {
                    self.add(key.value.clone(), "another control has this place already");
                }
                Some(_) => {}
            }
        }
    }
}

fn not_named(tag: &str, library: &str) -> String {
    format!(
        "{tag} is in the XPages library {library}, which WEB-INF/xsp.properties does not \
         name in xsp.library.depends"
    )
}

/// The place of the next `#{` or `${`.
fn next_expression(value: &str, from: usize) -> Option<usize> {
    let places = ["#{", "${"].iter().filter_map(|s| value[from..].find(s));
    places.min().map(|at| from + at)
}

/// The language of an expression that names it, as in `javascript:…`.
fn prefix_of(inner: &str) -> Option<&str> {
    let inner = inner.trim_start();
    let end = inner.find(|c: char| !c.is_alphanumeric())?;
    (end > 0 && inner[end..].starts_with(':')).then(|| &inner[..end])
}

/// Whether the first expression of a text is calculated again and again.
fn is_dynamic(value: &str) -> bool {
    let once = value.find("${").unwrap_or(value.len());
    value.find("#{").is_some_and(|at| at < once)
}

fn is_boolean(value: &str) -> bool {
    let value = value.trim();
    ["true", "false"]
        .iter()
        .any(|v| v.eq_ignore_ascii_case(value))
}

/// The line and the place in it, in units of UTF-16.
pub fn position(text: &str, at: usize) -> (usize, usize) {
    let before = &text[..at];
    let start = before.rfind('\n').map_or(0, |n| n + 1);
    let line = before.matches('\n').count();
    (line, before[start..].encode_utf16().count())
}

/// The opposite of [`position`].
pub fn offset(text: &str, (line, character): (usize, usize)) -> Option<usize> {
    let mut start = 0;
    for _ in 0..line {
        start += text[start..].find('\n')? + 1;
    }
    let mut left = character;
    for (at, c) in text[start..].char_indices() {
        if left == 0 || c == '\n' {
            return Some(start + at);
        }
        left = left.saturating_sub(c.len_utf16());
    }
    Some(text.len())
}

/// What could be written at a place.
pub fn suggest(text: &str, at: usize, site: &Site) -> Vec<Item> {
    let before = xml::read(&text[..at]);
    let mut list = Suggest {
        text,
        at,
        site,
        page: Page::of(text, &before),
        list: Vec::new(),
    };
    match before.end {
        End::TagName(start) => list.tags(start),
        End::CloseName(start) => list.end(start),
        End::AttributeName(tag, start) => list.attributes(&tag, start),
        End::Value(tag, name, start) => list.values(&tag, &name, start),
        End::Data(start) => {
            list.in_expression(start);
        }
        End::Text => {
            if let Some(Token::Text(part)) = before.tokens.last() {
                list.in_expression(part.start);
            }
        }
        End::AfterName | End::Other => {}
    }
    list.list
}

/// What a tag or property at a place means.
pub fn describe(text: &str, at: usize, site: &Site) -> Option<(Part, String)> {
    let xml = xml::read(text);
    let page = Page::of(text, &xml);
    let is_at = |part: &Part| part.start <= at && at <= part.end;
    let titled = |title: &str, description: &str, origin: &str| {
        let origin = match origin {
            "" => String::new(),
            origin => format!("From {origin}"),
        };
        let parts = [title, description, &origin];
        let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        parts.join("\n\n")
    };
    for (number, element) in page.elements.iter().enumerate() {
        if is_at(&element.tag.name) {
            let text = match site.role(element) {
                Role::Tag(tag) => titled(&tag.title, &tag.description, &tag.origin),
                Role::Property(_) => of_property(site.property(&page, number)?),
                _ => return None,
            };
            return Some((element.tag.name.clone(), text)).filter(|t| !t.1.is_empty());
        }
        let mut attributes = element.tag.attributes.iter();
        if let Some(attribute) = attributes.find(|a| is_at(&a.name)) {
            let name = property_of(&text[attribute.name.clone()])?;
            let text = of_property(site.properties(&page, number)?.get(name)?);
            return Some((attribute.name.clone(), text));
        }
    }
    None
}

fn of_property(property: &Property) -> String {
    let mut head = format!("{}: {}", property.name, type_of(property));
    if property.is_required {
        head += ", required";
    }
    if property.is_deprecated {
        head += ", deprecated";
    }
    match property.description.as_str() {
        "" => head,
        text => format!("{head}\n\n{text}"),
    }
}

/// Such as `boolean` or `DataSource`.
fn type_of(property: &Property) -> String {
    let class = match property.item_class.as_str() {
        "" => &property.class,
        class => class,
    };
    let short = class.rsplit('.').next().unwrap_or_default();
    match property.is_collection {
        true => format!("several {short}"),
        false => short.to_owned(),
    }
}

struct Suggest<'a> {
    text: &'a str,
    at: usize,
    site: &'a Site<'a>,
    /// As far as it is written before the place.
    page: Page,
    list: Vec<Item>,
}

/// What an expression or a part of it stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    /// An object of this class of Java.
    Object(String),
    /// A data source with this form.
    Document(Option<String>),
    /// The properties of the custom control itself.
    Control,
    Unknown,
}

impl Suggest<'_> {
    fn item(&self, label: impl Into<String>, look: Look, start: usize) -> Item {
        let label = label.into();
        Item {
            text: label.clone(),
            label,
            look,
            detail: String::new(),
            documentation: String::new(),
            is_snippet: false,
            again: false,
            part: start..self.end_of_word(),
            also: None,
            rank: 1,
        }
    }

    /// The end of the name around the place.
    fn end_of_word(&self) -> usize {
        let rest = &self.text[self.at..];
        self.at + rest.find(|c| !is_name(c)).unwrap_or(rest.len())
    }

    /// Whether nothing of the tag follows.
    fn is_new(&self) -> bool {
        let rest = self.text[self.end_of_word()..].trim_start();
        rest.is_empty() || rest.starts_with('<')
    }

    fn end(&mut self, start: usize) {
        let Some(&open) = self.page.open.last() else {
            return;
        };
        let name = self.page.elements[open].tag.name.clone();
        let mut item = self.item(&self.text[name], Look::Keyword, start);
        let rest = self.text[item.part.end..].trim_start();
        if !rest.starts_with('>') {
            item.text.push('>');
        }
        self.list.push(item);
    }

    /// The tags that can follow `<`.
    fn tags(&mut self, start: usize) {
        let site = self.site;
        let Some(&number) = self.page.open.last() else {
            if self.page.elements.is_empty() && site.tags.find(CORE, "view").is_some() {
                let mut item = self.item("xp:view", Look::Struct, start);
                if self.is_new() {
                    item.text = format!("xp:view xmlns:xp=\"{CORE}\">\n\t$0\n</xp:view>");
                    item.is_snippet = true;
                }
                self.list.push(item);
            }
            return;
        };
        let parent = &self.page.elements[number];
        // Both forms are possible. Until a prefix is written, it is the one of the tag.
        let (written, _) = split(&self.text[start..self.at]);
        let (prefix, _) = match self.page.prefixes.contains_key(written) {
            true => (written, ""),
            false => split(&self.text[parent.tag.name.clone()]),
        };
        let mut wanted = None;
        let mut has_controls = true;
        let mut known = Vec::new();
        match site.role(parent) {
            Role::Property("facets") => {}
            Role::Property(name) => {
                let Some(property) = site.property(&self.page, number).cloned() else {
                    return;
                };
                if let Some(inner) = &property.inner {
                    let (prefix, _) = split(&self.text[parent.tag.name.clone()]);
                    let mut item = self.item(format!("{prefix}:{name}"), Look::Struct, start);
                    if self.is_new() {
                        item.text += &required(inner.values());
                        item.is_snippet = true;
                    }
                    self.list.push(item);
                    return;
                }
                wanted = Some(property);
            }
            Role::Tag(tag) => {
                let usual = tag.usual.as_ref().and_then(|u| tag.properties.get(u));
                wanted = usual.cloned();
                has_controls = tag.kind == Kind::Component;
                if has_controls {
                    known.push(Rc::new(Property {
                        name: "facets".into(),
                        description: "Controls for the places of this control, each with xp:key"
                            .into(),
                        ..Property::default()
                    }));
                }
            }
            Role::Unknown => has_controls = false,
            Role::Other => {}
        }
        let set = self.set_in(parent);
        let properties = site.properties(&self.page, number);
        known.extend(properties.into_iter().flat_map(|p| p.values().cloned()));
        known.retain(|p| !set.contains(&p.name));
        let prefix = prefix.to_owned();
        for property in known {
            let name = format!("{prefix}:this.{}", property.name);
            self.property_tag(&name, &property, start);
        }
        let lists = [&site.tags.list, &site.controls.list];
        for (namespace, tags) in lists.into_iter().flatten() {
            for (name, tag) in tags {
                let fits = match &wanted {
                    Some(property) => site.tags.fits(tag, property) == Some(true),
                    None => has_controls && tag.kind == Kind::Component,
                };
                if fits && name != "view" {
                    self.tag(namespace, name, tag, start);
                }
            }
        }
    }

    /// The names of the properties that a tag has already, as attributes or in tags.
    fn set_in(&self, element: &Element) -> BTreeSet<String> {
        let attributes = element.tag.attributes.iter();
        let attributes = attributes.filter_map(|a| property_of(&self.text[a.name.clone()]));
        let children = element.children.iter();
        let children = children.filter_map(|&c| self.page.elements[c].name.strip_prefix("this."));
        attributes.chain(children).map(str::to_owned).collect()
    }

    fn property_tag(&mut self, name: &str, property: &Property, start: usize) {
        let mut item = self.item(name, Look::Property, start);
        item.detail = type_of(property);
        item.documentation = of_property(property);
        // Texts and numbers are usually attributes.
        item.rank = if property.is_simple() { 4 } else { 3 };
        if self.is_new() {
            item.text = format!("{name}>$0</{name}>");
            item.is_snippet = true;
        }
        self.list.push(item);
    }

    fn tag(&mut self, namespace: &str, name: &str, tag: &Tag, start: usize) {
        let site = self.site;
        let mut prefixes: Vec<_> = self.page.prefixes.iter().collect();
        prefixes.sort();
        let declared = prefixes
            .iter()
            .find(|(p, n)| *n == namespace && !p.is_empty());
        let usual = site.tags.prefixes.get(namespace);
        let usual = usual.or_else(|| site.controls.prefixes.get(namespace));
        let Some(prefix) = declared.map(|(p, _)| *p).or(usual) else {
            return;
        };
        let mut item = self.item(format!("{prefix}:{name}"), Look::Class, start);
        item.detail.clone_from(&tag.title);
        item.documentation = match tag.description.as_str() {
            "" => format!("From {}", tag.origin),
            text => format!("{text}\n\nFrom {}", tag.origin),
        };
        item.rank = usize::from(namespace != CORE) + 1;
        if self.is_new() {
            let required = required(tag.properties.values());
            item.text += &required;
            item.is_snippet = !required.is_empty();
        }
        if declared.is_none() {
            let root = self.page.elements.first().map(|e| e.tag.name.end);
            item.also = root.map(|at| (at, format!(" xmlns:{prefix}=\"{namespace}\"")));
        }
        self.list.push(item);
    }

    fn attributes(&mut self, tag: &xml::Tag, start: usize) {
        let site = self.site;
        // The tag itself is not in the page yet, as it has no end.
        self.page.add_prefixes(self.text, tag);
        self.page.element(self.text, tag);
        let Some(element) = self.page.elements.last() else {
            return;
        };
        let number = self.page.elements.len() - 1;
        let parent = element.parent.map(|p| &self.page.elements[p]);
        let in_facets = parent.is_some_and(|p| p.name == "this.facets");
        let properties = site.properties(&self.page, number);
        let mut properties: Vec<_> = properties
            .into_iter()
            .flat_map(|p| p.values().cloned())
            .collect();
        // All tags can have this one, also those that do not say so.
        let is_other = matches!(site.role(element), Role::Tag(tag) if tag.kind != Kind::Component);
        if is_other && properties.iter().all(|p| p.name != "loaded") {
            properties.extend(site.tags.component.get("loaded").cloned());
        }
        let mut set = self.set_in(element);
        let after = attributes_after(&self.text[self.end_of_word()..]);
        let has_key = |name: &str| split(name).1 == "key" && name != "key";
        let names = tag.attributes.iter().map(|a| &self.text[a.name.clone()]);
        let is_keyed = names.chain(after.iter().copied()).any(has_key);
        set.extend(
            after
                .iter()
                .filter_map(|a| property_of(a))
                .map(str::to_owned),
        );
        let has_value = self.text[self.end_of_word()..]
            .trim_start()
            .starts_with('=');
        let add = |item: &mut Item| {
            if !has_value {
                item.text = format!("{}=\"$1\"", item.label);
                item.is_snippet = true;
            }
        };
        if in_facets && !is_keyed {
            let mut item = self.item("xp:key", Look::Keyword, start);
            item.documentation = "The name of the place for this control".into();
            item.rank = 0;
            item.again = true;
            add(&mut item);
            self.list.push(item);
        }
        for property in properties {
            if set.contains(&property.name) {
                continue;
            }
            let mut item = self.item(&property.name, Look::Property, start);
            item.detail = type_of(&property);
            item.documentation = of_property(&property);
            item.rank = match &property {
                p if p.is_required => 0,
                p if p.is_deprecated => 3,
                p if p.is_simple() => 1,
                _ => 2,
            };
            add(&mut item);
            item.again = !has_value
                && !self
                    .fixed_values(&property, element_name(self.text, tag))
                    .is_empty();
            self.list.push(item);
        }
    }

    /// The values that are known for a property, with their details.
    fn fixed_values(&self, property: &Property, tag: &str) -> Vec<(String, Look, String)> {
        let names = self.site.names;
        let files = |ends: &[&str]| {
            let lower = |f: &String| f.to_lowercase();
            let files = names.files.iter();
            let files =
                files.filter(|f| ends.is_empty() || ends.iter().any(|e| lower(f).ends_with(e)));
            files.map(|f| format!("/{f}")).collect::<Vec<_>>()
        };
        // Some tags do not say what kind of name it is.
        let editor = match (property.editor.as_str(), property.name.as_str()) {
            ("", "viewName") => "ViewNameEditor",
            ("", "formName") => "FormNameEditor",
            (editor, _) => editor,
        };
        let (list, look) = match editor {
            _ if property.is_boolean() => (vec!["true".into(), "false".into()], Look::Constant),
            "PagePicker" => (
                names.pages.iter().map(|p| format!("/{p}")).collect(),
                Look::Module,
            ),
            "ViewNameEditor" | "ViewAndFolderNameEditor" => (names.views.clone(), Look::Reference),
            "FormNameEditor" => (names.forms.clone(), Look::Reference),
            "ImagePicker" => (
                files(&[".png", ".gif", ".jpg", ".jpeg", ".svg", ".ico"]),
                Look::Module,
            ),
            "FilePicker" => match tag {
                "styleSheet" => (files(&[".css"]), Look::Module),
                "script" => (files(&[".js", ".jss"]), Look::Module),
                "bundle" => (files(&[".properties"]), Look::Module),
                _ => (files(&[]), Look::Module),
            },
            "idpicker" | "XPageControlIDEditor" | "controlPicker" => (self.ids(), Look::Reference),
            _ if property.is_simple() => (property.values.clone(), Look::Constant),
            _ => (Vec::new(), Look::Constant),
        };
        let plain = list.into_iter().filter(|v| !v.contains(['<', '&', '"']));
        // Such as `0x0001:NoteID`.
        plain
            .map(|v| match v.split_once(':') {
                Some((number, name)) if number.starts_with("0x") => {
                    (number.to_owned(), look, name.to_owned())
                }
                _ => (v, look, String::new()),
            })
            .collect()
    }

    /// The names of the controls in the whole page.
    fn ids(&self) -> Vec<String> {
        let all = xml::read(self.text);
        let mut found = BTreeSet::new();
        for token in &all.tokens {
            let Token::Open(tag) = token else {
                continue;
            };
            let ids = tag
                .attributes
                .iter()
                .filter(|a| &self.text[a.name.clone()] == "id");
            found.extend(ids.map(|a| self.text[a.value.clone()].to_owned()));
        }
        found.into_iter().filter(|id| !id.is_empty()).collect()
    }

    fn values(&mut self, tag: &xml::Tag, name: &Part, start: usize) {
        if self.in_expression(start) {
            return;
        }
        let site = self.site;
        self.page.add_prefixes(self.text, tag);
        self.page.element(self.text, tag);
        let name = &self.text[name.clone()];
        let Some(local) = property_of(name) else {
            if split(name).1 == "key" {
                self.keys(start);
            }
            return;
        };
        let number = self.page.elements.len() - 1;
        let properties = site.properties(&self.page, number);
        let Some(property) = properties.and_then(|p| p.get(local)).cloned() else {
            return;
        };
        let values = self.fixed_values(&property, element_name(self.text, tag));
        for (rank, (value, look, detail)) in values.into_iter().enumerate() {
            let mut item = self.value_item(&value, look, start);
            item.detail = detail;
            item.rank = rank;
            self.list.push(item);
        }
        if !property.is_fixed {
            self.begin(
                start,
                "#{",
                "An expression, whose value can change while the page runs",
            );
        }
        self.begin(
            start,
            "${",
            "An expression that is calculated once, when the page is loaded",
        );
    }

    /// An item for the whole value.
    fn value_item(&self, value: &str, look: Look, start: usize) -> Item {
        let mut item = self.item(value, look, start);
        let rest = &self.text[start..];
        let end = rest
            .find(['"', '\'', '<', '\n', '\r'])
            .map_or(self.text.len(), |e| start + e);
        item.part.end = end.max(self.at);
        item
    }

    /// Offers the beginning of an expression.
    fn begin(&mut self, start: usize, mark: &str, about: &str) {
        if self.text[start..self.at].trim().len() > 1 {
            return;
        }
        let mut item = self.value_item(mark, Look::Keyword, start);
        item.label = format!("{mark}…}}");
        item.text = format!("{}$1}}", mark.replace('$', "\\$"));
        item.documentation = about.to_owned();
        item.is_snippet = true;
        item.again = true;
        item.rank = 900;
        self.list.push(item);
    }

    /// The names of the places for other controls.
    fn keys(&mut self, start: usize) {
        let outer = self.page.elements.last().and_then(|e| e.parent);
        let outer = outer.and_then(|p| self.page.elements[p].parent);
        let Some(outer) = outer.map(|p| self.site.role(&self.page.elements[p])) else {
            return;
        };
        if let Role::Tag(tag) = outer {
            for name in &tag.facets {
                let item = self.value_item(name, Look::Reference, start);
                self.list.push(item);
            }
        }
    }

    /// The names in an expression that is not in JavaScript. Returns whether the place
    /// is in an expression.
    fn in_expression(&mut self, start: usize) -> bool {
        let text = &self.text[start..self.at];
        let Some(open) = text.rfind("#{").max(text.rfind("${")) else {
            return false;
        };
        let inner = &text[open + 2..];
        if inner.contains('}') {
            return false;
        }
        // Other languages have a prefix, as in `#{javascript:…}`.
        let word = inner.trim_start();
        let language = word.find(|c: char| !c.is_alphanumeric());
        if language.is_some_and(|at| at > 0 && word[at..].starts_with(':')) {
            if let Some(id) = word.strip_prefix("id:") {
                let start = self.at - id.len();
                for id in self.ids() {
                    let item = self.item(id, Look::Reference, start);
                    self.list.push(item);
                }
            }
            return true;
        }
        if in_quotes(inner) {
            return true;
        }
        let is_part =
            |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '[' | ']' | '\'');
        let begin = inner.rfind(|c| !is_part(c)).map_or(0, |at| {
            at + inner[at..].chars().next().map_or(1, char::len_utf8)
        });
        let path = &inner[begin..];
        let (before, last) = match path.rsplit_once('.') {
            Some((before, last)) => (Some(before), last),
            None => (None, path),
        };
        let start = self.at - last.len();
        match before {
            Some(before) => self.members(before, start),
            None => {
                self.names(start);
                if inner.trim_start() == last {
                    for (word, about) in [
                        ("javascript:", "An expression in JavaScript of the server"),
                        (
                            "id:",
                            "The id of a control as it is in the page of the browser",
                        ),
                    ] {
                        let mut item = self.word(word, Look::Keyword, start);
                        item.documentation = about.to_owned();
                        item.again = word == "id:";
                        item.rank = 3;
                        self.list.push(item);
                    }
                }
            }
        }
        true
    }

    /// An item for a name in an expression, which has no points.
    fn word(&self, label: &str, look: Look, start: usize) -> Item {
        let mut item = self.item(label, look, start);
        let rest = &self.text[self.at..];
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        item.part.end = self.at + rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        item
    }

    fn names(&mut self, start: usize) {
        for (name, (value, about)) in variables(self.text, self.site) {
            let mut item = self.word(&name, Look::Variable, start);
            item.detail = about;
            item.rank = match value {
                Value::Document(_) => 0,
                _ => 1,
            };
            self.list.push(item);
        }
        for bean in self.site.beans {
            let mut item = self.word(&bean.name, Look::Variable, start);
            item.detail = bean.class.replace('/', ".");
            if !bean.scope.is_empty() {
                item.documentation = format!("Managed bean, scope: {}", bean.scope);
            }
            self.list.push(item);
        }
        for (name, about) in IMPLICIT {
            let is_control = *name == "compositeData";
            if is_control && self.site.own.is_none() {
                continue;
            }
            let mut item = self.word(name, Look::Variable, start);
            item.documentation = (*about).to_owned();
            item.rank = 2 - usize::from(is_control);
            self.list.push(item);
        }
    }

    fn members(&mut self, path: &str, start: usize) {
        const SCOPES: [&str; 5] = [
            "viewScope",
            "requestScope",
            "sessionScope",
            "applicationScope",
            "param",
        ];
        if SCOPES.contains(&path) {
            for name in used_names(self.text, path, start) {
                let item = self.word(&name, Look::Property, start);
                self.list.push(item);
            }
            return;
        }
        let mut names = path.split('.');
        let first = names.next().unwrap_or_default();
        let mut value = self.value_of(first);
        let classes = (self.site.classes)();
        for name in names {
            value = match &value {
                Value::Object(class) => {
                    let found = getters(&classes, class);
                    let result = found.get(name).map(|m| m.1.as_str()).unwrap_or_default();
                    let class = result.strip_prefix('L').and_then(|r| r.strip_suffix(';'));
                    class.map_or(Value::Unknown, |c| Value::Object(c.to_owned()))
                }
                _ => Value::Unknown,
            };
        }
        match value {
            Value::Object(class) => {
                for (name, (form, result)) in getters(&classes, &class) {
                    let mut item = self.word(&name, Look::Property, start);
                    item.detail = readable(&result);
                    item.documentation = form;
                    self.list.push(item);
                }
            }
            Value::Document(form) => {
                for name in (self.site.fields)(form.as_deref()) {
                    let item = self.word(&name, Look::Field, start);
                    self.list.push(item);
                }
            }
            Value::Control => {
                let own = self.site.own.map(|t| &t.properties);
                let general = &self.site.tags;
                let general = general.find(CORE, "panel").map(|t| &t.properties);
                for property in own.into_iter().flat_map(|p| p.values()) {
                    // Those that all controls have are not here.
                    let is_general = general.and_then(|g| g.get(&property.name));
                    if is_general.is_some_and(|g| Rc::ptr_eq(g, property)) {
                        continue;
                    }
                    let mut item = self.word(&property.name, Look::Property, start);
                    item.detail = type_of(property);
                    item.documentation = of_property(property);
                    self.list.push(item);
                }
            }
            Value::Unknown => {}
        }
    }

    fn value_of(&self, name: &str) -> Value {
        if let Some((value, _)) = variables(self.text, self.site).remove(name) {
            return value;
        }
        if let Some(bean) = self.site.beans.iter().find(|b| b.name == name) {
            return Value::Object(bean.class.clone());
        }
        match name {
            "compositeData" => Value::Control,
            "database" => Value::Object("lotus/domino/Database".into()),
            "session" | "sessionAsSigner" | "sessionAsSignerWithFullAccess" => {
                Value::Object("lotus/domino/Session".into())
            }
            "facesContext" => Value::Object("javax/faces/context/FacesContext".into()),
            "view" => Value::Object("com/ibm/xsp/component/UIViewRootEx2".into()),
            _ => Value::Unknown,
        }
    }
}

/// The names that tags in the whole page set, such as `var` of a data source.
fn variables(text: &str, site: &Site) -> BTreeMap<String, (Value, String)> {
    let all = xml::read(text);
    let page = Page::of(text, &all);
    let mut found = BTreeMap::new();
    for element in &page.elements {
        let Role::Tag(tag) = site.role(element) else {
            continue;
        };
        let attributes = element.tag.attributes.iter();
        let attributes: HashMap<_, _> = attributes
            .map(|a| (&text[a.name.clone()], decoded(&text[a.value.clone()])))
            .collect();
        for (name, value) in &attributes {
            let property = tag.properties.get(*name);
            let is_name = property.is_some_and(|p| p.editor == "VarNameEditor")
                || matches!(*name, "var" | "indexVar" | "varStatus");
            if !is_name || value.is_empty() || value.contains("{") {
                continue;
            }
            let is_document = element.name == "dominoDocument" && *name == "var";
            let value_of = match is_document {
                true => Value::Document(attributes.get("formName").cloned()),
                false => Value::Unknown,
            };
            let about = match attributes.get("formName").or(attributes.get("viewName")) {
                Some(source) => format!("{}: {source}", &text[element.tag.name.clone()]),
                None => text[element.tag.name.clone()].to_owned(),
            };
            found.entry(value.clone()).or_insert((value_of, about));
        }
    }
    found
}

/// The names that the page has after a name such as `viewScope`, except at one place.
fn used_names(text: &str, scope: &str, except: usize) -> BTreeSet<String> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let mut found = BTreeSet::new();
    for (at, _) in text.match_indices(scope) {
        let rest = &text[at + scope.len()..];
        if text[..at].ends_with(|c| is_part(c) || c == '.') {
            continue;
        }
        let starts = [".get(\"", ".get('", ".put(\"", ".put('", "[\"", "['"];
        let quoted = starts.iter().find_map(|s| rest.strip_prefix(s));
        let Some(after) = quoted.or_else(|| rest.strip_prefix('.')) else {
            continue;
        };
        let name = &after[..after.find(|c| !is_part(c)).unwrap_or(after.len())];
        let is_call = quoted.is_none() && after[name.len()..].starts_with('(');
        let is_here = text.len() - after.len() == except;
        if !is_call && !is_here && name.starts_with(|c: char| !c.is_numeric()) {
            found.insert(name.to_owned());
        }
    }
    found
}

/// The names that every page has.
const IMPLICIT: &[(&str, &str)] = &[
    (
        "viewScope",
        "Values that are kept as long as the page is open",
    ),
    ("requestScope", "Values for one request of the browser"),
    ("sessionScope", "Values for the session of one user"),
    ("applicationScope", "Values for all users of the database"),
    ("compositeData", "The properties of this custom control"),
    ("param", "The parameters in the address of the page"),
    ("database", "The database with this page"),
    ("session", "The Domino session of the user"),
    (
        "sessionAsSigner",
        "A session with the rights of the signer of the page",
    ),
    (
        "sessionAsSignerWithFullAccess",
        "The same, with full access to databases",
    ),
    (
        "context",
        "The XPages runtime, such as the user and the browser",
    ),
    ("facesContext", "The request in JavaServer Faces"),
    ("view", "The page itself, the root of its controls"),
    ("cookie", "The cookies of the browser"),
    ("header", "The head of the request"),
    ("headerValues", "The same, with all values of each name"),
    (
        "paramValues",
        "The parameters in the address, with all values of each name",
    ),
    (
        "initParam",
        "The parameters with which the application was started",
    ),
];

/// The properties of an object, with the method and the type of each.
fn getters(classes: &JavaClasses, class: &str) -> BTreeMap<String, (String, String)> {
    let mut found = BTreeMap::new();
    let getter = |m: &Member| {
        let (types, result) = types_of(&m.descriptor)?;
        let name = match m.name.strip_prefix("get") {
            Some(name) => name,
            None => m.name.strip_prefix("is").filter(|_| result == "Z")?,
        };
        let is_property = types.is_empty() && !m.is_static && result != "V" && !name.is_empty();
        let form = format!("{} {}()", readable(result), m.name);
        is_property.then(|| (decapitalized(name), (form, result.to_owned())))
    };
    for method in classes.methods(class, true) {
        if let Some((name, about)) = getter(&method) {
            if name != "class" {
                found.entry(name).or_insert(about);
            }
        }
    }
    found
}

fn capitalized(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// The name of a property as in Java: `URL` stays as it is.
pub fn decapitalized(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters.next();
    if letters.next().is_some_and(char::is_uppercase) && first.is_some_and(char::is_uppercase) {
        return name.to_owned();
    }
    let first = first.into_iter().flat_map(char::to_lowercase);
    first.chain(name.chars().skip(1)).collect()
}

fn in_quotes(text: &str) -> bool {
    let mut open = None;
    for c in text.chars() {
        match open {
            None if matches!(c, '"' | '\'') => open = Some(c),
            Some(quote) if quote == c => open = None,
            _ => {}
        }
    }
    open.is_some()
}

fn element_name<'a>(text: &'a str, tag: &xml::Tag) -> &'a str {
    split(&text[tag.name.clone()]).1
}

/// The attributes that a tag has to have, with a place for each value.
fn required<'a>(properties: impl Iterator<Item = &'a Rc<Property>>) -> String {
    let required = properties.filter(|p| p.is_required).enumerate();
    required
        .map(|(n, p)| format!(" {}=\"${}\"", p.name, n + 1))
        .collect()
}

/// The names of the attributes that follow in the same tag.
fn attributes_after(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['=', '>', '<']) {
        if !rest[at..].starts_with('=') {
            break;
        }
        let name = rest[..at].trim();
        found.push(name.rsplit(char::is_whitespace).next().unwrap_or(name));
        let value = rest[at + 1..].trim_start();
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            break;
        };
        let Some(end) = value[1..].find(quote) else {
            break;
        };
        rest = &value[end + 2..];
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xsp_tags::tests::{of_control, of_plugin};

    /// Does something with the tags of the tests.
    fn with_site<T>(act: impl FnOnce(&Site) -> T) -> T {
        let tags = of_plugin();
        let controls = of_control(&tags);
        let own = controls.find("http://www.ibm.com/xsp/custom", "menu");
        let names = Names {
            pages: vec!["home.xsp".into()],
            forms: vec!["Order".into()],
            ..Names::default()
        };
        let bean = Bean {
            name: "orders".into(),
            class: "org/example/Orders".into(),
            scope: "session".into(),
        };
        act(&Site {
            tags: &tags,
            controls: &controls,
            missing: &[],
            elsewhere: &|_, name| (name == "chart").then(|| "org.example.charts".into()),
            own: own.map(|t| &**t),
            names: &names,
            beans: &[bean],
            has_other_language: false,
            classes: &JavaClasses::default,
            fields: &|form| vec![format!("field of {}", form.unwrap_or("all"))],
        })
    }

    fn page(inner: &str) -> String {
        format!("<xp:view xmlns:xp=\"{CORE}\" xmlns:xc=\"http://www.ibm.com/xsp/custom\">{inner}</xp:view>")
    }

    /// The marked texts, with `?` for hints.
    fn marked(inner: &str) -> Vec<String> {
        let text = page(inner);
        let found = with_site(|site| check(&text, site));
        let part = |p: ScriptProblem| {
            let start = offset(&text, (p.line, p.start)).unwrap();
            let end = offset(&text, (p.line, p.end)).unwrap();
            let mark = if p.severity == Severity::Error {
                ""
            } else {
                "?"
            };
            format!("{mark}{}", &text[start..end])
        };
        found.into_iter().map(part).collect()
    }

    #[test]
    fn accepts_what_is_right() {
        for inner in [
            "<xp:text id=\"a\" value=\"x\" rows=\"2\" rendered=\"#{a.b}\" loaded=\"${c}\"/>",
            "<p class=\"x\"><xp:text>&#160;</xp:text></p><!-- <xp:no/> -->",
            "<xp:this.data><xp:dominoDocument var=\"d\"/><xp:dominoDocument var=\"e\"/></xp:this.data>",
            "<xp:repeat><xp:this.value><![CDATA[#{a < b}]]></xp:this.value></xp:repeat>",
            "<xc:menu caption=\"a\"><xp:this.facets><xp:text xp:key=\"left\"/></xp:this.facets></xc:menu>",
            "<xc:menu caption=\"a\"><xc:this.links><xc:links target=\"b\"/></xc:this.links></xc:menu>",
            "<other:tag xmlns:other=\"x\" a=\"b\"/>",
        ] {
            assert_eq!(marked(inner), [] as [&str; 0], "{inner}");
        }
    }

    #[test]
    fn finds_mistakes() {
        for (inner, expected) in [
            ("<xp:nothing/>", "xp:nothing"),
            ("<xp:chart/>", "xp:chart"),
            ("<o:chart xmlns:o=\"other\"/>", "?o:chart"),
            ("<xp:text Value=\"a\"/>", "Value"),
            ("<xp:text rendered=\"maybe\"/>", "?maybe"),
            ("<xp:text rows=\"many\"/>", "?many"),
            ("<xp:text id=\"a b\"/>", "a b"),
            ("<xp:text id=\"a\"/><xp:panel id=\"a\"/>", "a"),
            ("<xp:text binding=\"a\"/>", "a"),
            ("<xp:text loaded=\"#{a}\"/>", "#{a}"),
            ("<xp:repeat/>", "xp:repeat"),
            (
                "<xp:repeat><xp:this.value></xp:this.value></xp:repeat>",
                "xp:repeat",
            ),
            ("<xp:dominoDocument var=\"a\"/>", "xp:dominoDocument"),
            ("<xp:this.data><xp:text/></xp:this.data>", "xp:text"),
            ("<xp:this.data>abc</xp:this.data>", "abc"),
            ("<xp:this.nothing/>", "xp:this.nothing"),
            ("<p><xp:this.data/></p>", "xp:this.data"),
            (
                "<xp:text value=\"a\"><xp:this.value>b</xp:this.value></xp:text>",
                "xp:this.value",
            ),
            ("<xc:menu/>", "xc:menu"),
            (
                "<xp:panel><xp:this.facets><xp:text/></xp:this.facets></xp:panel>",
                "xp:text",
            ),
            (
                "<xp:panel><xp:this.facets><p/></xp:this.facets></xp:panel>",
                "p",
            ),
            ("<zz:tag/>", "zz:tag"),
            ("<xp:text>&nbsp;</xp:text>", "&nbsp;"),
            // Only the first mistake counts if it is no XML.
            ("<xp:panel><xp:nothing></xp:panel>", "xp:nothing"),
            ("</xp:panel>", "xp:panel"),
        ] {
            assert_eq!(marked(inner), [expected], "{inner}");
        }
        // Without plugins, only the rules of XML count.
        let text = page("<xp:nothing/>");
        let none = with_site(|site| {
            let tags = Tags::default();
            check(
                &text,
                &Site {
                    tags: &tags,
                    ..*site
                },
            )
            .len()
        });
        assert_eq!(none, 0);
    }

    #[test]
    fn names_the_library_of_a_tag() {
        let text = page("<xp:chart/>");
        let found = with_site(|site| check(&text, site));
        assert!(found[0].message.contains("org.example.charts"));
    }

    #[test]
    fn checks_expressions() {
        let marked = |value: &str| marked(&format!("<xp:text value=\"{value}\"/>"));
        for right in [
            "#{a.b ? 'x:y' : c}",
            "a#{b} ${c['d']}}",
            "#{javascript:a.b()} ${",
            " #{id:a} #{ id : 'b' }",
            "#{other:a.b()}",
            "\\#{a b}",
            "#{a &lt; b}",
            "#{orders.unknown}",
        ] {
            let expected: &[&str] = match right.contains("id :") {
                true => &[":"],
                false => &[],
            };
            assert_eq!(marked(right), expected, "{right}");
        }
        for (wrong, part) in [
            ("#{a.b()}", "("),
            ("#{a} #{a b}", "b"),
            ("#{id:a}-${a = 1}", "="),
            ("#{a", "?#{a"),
            ("#{a &lt; }", "#{a &lt; }"),
            ("#{a &lt; b} #{c d}", "d"),
        ] {
            assert_eq!(marked(wrong), [part], "{wrong}");
        }
        let inner = "<xp:text><xp:this.value><![CDATA[#{a\n  b}]]></xp:this.value></xp:text>";
        assert_eq!(super::tests::marked(inner), ["b"]);
        let text = page("<xp:text value=\"#{a.b()}\"/>");
        let other = with_site(|site| {
            let site = Site {
                has_other_language: true,
                ..*site
            };
            check(&text, &site).len()
        });
        assert_eq!(other, 0);
    }

    #[test]
    fn suggests_names_of_scopes() {
        let used = "<xp:text value=\"#{viewScope.one}\"/><xp:text value=\"#{javascript:\
                    viewScope.put('two', 1); viewScope.size(); sessionScope.three}\"/>";
        let found = labels(&format!("{used}<xp:text value=\"#{{viewScope.f|}}\"/>"));
        assert_eq!(found, ["one", "two"]);
    }

    /// The suggestions at `|`, with what they write.
    fn suggested(inner: &str) -> Vec<(String, String)> {
        let text = page(inner);
        let at = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        let items = with_site(|site| suggest(&text, at, site));
        items.into_iter().map(|i| (i.label, i.text)).collect()
    }

    fn labels(inner: &str) -> Vec<String> {
        suggested(inner).into_iter().map(|i| i.0).collect()
    }

    #[test]
    fn suggests_tags() {
        let found = suggested("<|");
        let text = |label: &str| {
            let item = found.iter().find(|i| i.0 == label);
            item.map(|i| i.1.as_str())
        };
        assert_eq!(text("xp:text"), Some("xp:text"));
        assert_eq!(text("xp:repeat"), Some("xp:repeat value=\"$1\""));
        assert_eq!(text("xc:menu"), Some("xc:menu caption=\"$1\""));
        assert_eq!(text("xp:this.data"), Some("xp:this.data>$0</xp:this.data>"));
        assert_eq!(text("xp:dominoDocument"), None);
        assert_eq!(
            labels("<xp:this.data><|</xp:this.data>"),
            ["xp:dominoDocument"]
        );
        assert_eq!(suggested("<xp:panel><p></|")[0].1, "p>");
        let links = labels("<xc:menu><xc:this.links><|");
        assert_eq!(links, ["xc:links"]);
        let inner = labels("<xc:menu><xc:this.links><xc:links><|");
        assert_eq!(inner, ["xc:this.target"]);
        let inner = labels("<xp:this.data><xp:dominoDocument><|");
        assert_eq!(inner, ["xp:this.formName", "xp:this.var"]);
        // Both prefixes are right.
        assert!(labels("<xc:menu><|").contains(&"xc:this.caption".into()));
        assert!(labels("<xc:menu><xp:|").contains(&"xp:this.caption".into()));
        // Behind the name, something follows that stays.
        let found = suggested("<xp:re| value=\"a\"/>");
        assert!(found.contains(&("xp:repeat".into(), "xp:repeat".into())));
    }

    #[test]
    fn adds_a_missing_prefix() {
        let text = format!("<xp:view xmlns:xp=\"{CORE}\"><");
        let items = with_site(|site| suggest(&text, text.len(), site));
        let menu = items.iter().find(|i| i.label == "xc:menu").unwrap();
        let added = " xmlns:xc=\"http://www.ibm.com/xsp/custom\"".to_owned();
        assert_eq!(menu.also, Some(("<xp:view".len(), added)));
    }

    #[test]
    fn suggests_properties_and_values() {
        let names = labels("<xp:text id=\"a\" | rows=\"1\"/>");
        assert_eq!(names, ["binding", "loaded", "rendered", "tagName", "value"]);
        for (rest, expected) in [("/>", "tagName=\"$1\""), ("=\"a\"/>", "tagName")] {
            let found = suggested(&format!("<xp:text ta|{rest}"));
            assert!(found.contains(&("tagName".into(), expected.into())));
        }
        let names = labels("<xc:menu><xc:this.links><xc:links |/>");
        assert_eq!(names, ["target"]);
        let names = labels("<xp:this.data><xp:dominoDocument |/>");
        assert_eq!(names, ["formName", "var", "loaded"]);
        let both = ["#{…}", "${…}"];
        let values = |inner: &str| {
            labels(inner)
                .into_iter()
                .filter(|l| !both.contains(&l.as_str()))
        };
        let all = |inner: &str| values(inner).collect::<Vec<_>>();
        assert_eq!(all("<xp:text tagName=\"|\"/>"), ["div", "span"]);
        assert_eq!(all("<xp:text rendered=\"|\"/>"), ["true", "false"]);
        assert_eq!(
            all("<xp:this.data><xp:dominoDocument formName=\"|\""),
            ["Order"]
        );
        let keys = "<xc:menu><xp:this.facets><xp:text xp:key=\"|\"";
        assert_eq!(labels(keys), ["left", "right"]);
        assert_eq!(labels("<xp:text loaded=\"|\"/>").last().unwrap(), "${…}");
    }

    #[test]
    fn suggests_names_in_expressions() {
        let source =
            "<xp:this.data><xp:dominoDocument var=\"doc\" formName=\"Order\"/></xp:this.data>";
        let names = labels(&format!("{source}<xp:text value=\"#{{|}}\"/>"));
        for name in ["doc", "orders", "viewScope", "compositeData", "javascript:"] {
            assert!(names.iter().any(|n| n == name), "{name}");
        }
        let fields = labels(&format!("{source}<xp:text value=\"#{{empty doc.|}}\"/>"));
        assert_eq!(fields, ["field of Order"]);
        let own = labels("<xp:text><xp:this.value><![CDATA[${compositeData.|");
        assert_eq!(own, ["caption", "links"]);
        assert_eq!(labels("<xp:text id=\"t1\" value=\"#{id:|}\"/>"), ["t1"]);
        for other in ["#{javascript:doc.|}", "#{a == 'b|'}", "#{a} |"] {
            let found = labels(&format!("<xp:text value=\"{other}\"/>"));
            assert_eq!(found, [] as [&str; 0], "{other}");
        }
    }

    #[test]
    fn describes() {
        let text = page("<xp:text value=\"a\"/>");
        let about = |word: &str| {
            let at = text.find(word).unwrap() + 1;
            with_site(|site| describe(&text, at, site)).map(|d| d.1)
        };
        assert_eq!(about("value=").unwrap(), "value: Object\n\nWhat is shown");
        assert_eq!(about("xp:text").unwrap(), "From a");
        assert_eq!(about("a\"/>"), None);
    }

    #[test]
    fn stays_calm_while_typing() {
        let text = page("<xc:menu caption=\"ä😀\"><xp:this.links>#{a.b}</xp:this.links></xc:menu>");
        with_site(|site| {
            for (at, _) in text.char_indices() {
                check(&text[..at], site);
                suggest(&text, at, site);
                describe(&text[..at], at, site);
                let (line, character) = position(&text, at);
                assert_eq!(offset(&text, (line, character)), Some(at));
            }
        });
    }

    #[test]
    fn names_properties_as_java_does() {
        let names = ["Name", "URL", "X", "aB"].map(decapitalized);
        assert_eq!(names, ["name", "URL", "x", "aB"]);
    }
}

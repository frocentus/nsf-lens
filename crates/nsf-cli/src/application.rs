//! What XPages of a database can use: its libraries, custom controls, beans and the
//! names of its elements; and the same from the plugins of Eclipse.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;

use nsf_core::{CodeLanguage, DesignKind, DesignSource};

use crate::java_classes::{ClassFiles, JavaClasses};
use crate::plugins::{Classes, Needs, Plugins};
use crate::xml::{read, Node, Token};
use crate::xpages::{decapitalized, Bean, Names};
use crate::xsp_tags::Tags;

/// The custom controls with the addresses of their tags.
pub struct Controls {
    pub tags: Tags,
    /// The namespace and name of each, by the title such as `menu.xsp`.
    pub by_title: HashMap<String, (String, String)>,
}

/// A database with XPages.
pub struct Application {
    pub libraries: Vec<String>,
    pub names: Names,
    pub beans: Vec<Bean>,
    /// Title, source and properties of each custom control.
    controls: Vec<(String, String, String)>,
    with_tags: OnceCell<Controls>,
    /// Its compiled classes and archives.
    classes: Vec<Rc<ClassFiles>>,
}

impl Application {
    pub fn of(elements: &[DesignSource]) -> Self {
        let mut names = Names::default();
        let (mut controls, mut beans, mut classes) = (Vec::new(), Vec::new(), Vec::new());
        let mut compiled = HashMap::new();
        for element in elements {
            let title = element.title.clone();
            let text = |at: usize| {
                let file = element.files.get(at);
                file.map_or_else(String::new, |(_, data)| {
                    String::from_utf8_lossy(data).into_owned()
                })
            };
            match element.kind {
                // The others are translations of their texts.
                DesignKind::XPage if title.ends_with(".xsp") => names.pages.push(title),
                DesignKind::CustomControl => controls.push((title, text(0), text(1))),
                // The name by which programs find it comes last.
                DesignKind::View | DesignKind::Folder => {
                    names
                        .views
                        .push(element.aliases.last().cloned().unwrap_or(title));
                }
                DesignKind::Form => {
                    names
                        .forms
                        .push(element.aliases.last().cloned().unwrap_or(title));
                }
                DesignKind::Image | DesignKind::StyleSheet => names.files.push(title),
                DesignKind::File if title.ends_with(".jar") => {
                    let data = element.files.first().map(|f| f.1.clone());
                    classes.extend(data.and_then(ClassFiles::of_archive).map(Rc::new));
                }
                DesignKind::File if title == "WEB-INF/faces-config.xml" => {
                    beans.extend(beans_in(&text(0)));
                }
                DesignKind::File => {
                    let is_hidden = ["WEB-INF/", "META-INF/", "."];
                    let is_setting = matches!(
                        title.as_str(),
                        "plugin.xml" | "build.properties" | "AppProperties/database.properties"
                    );
                    if !is_setting && !is_hidden.iter().any(|h| title.starts_with(h)) {
                        names.files.push(title);
                    }
                }
                DesignKind::ScriptLibrary => {
                    let end = element.codes.iter().find_map(|c| match c.language {
                        CodeLanguage::JavaScript => Some("js"),
                        CodeLanguage::ServerJavaScript => Some("jss"),
                        _ => None,
                    });
                    names.files.extend(end.map(|end| format!("{title}.{end}")));
                }
                DesignKind::Java => beans.extend(bean_of_class(&title, &text(0))),
                _ => {}
            }
            for (path, data) in &element.classes {
                let path = path.strip_prefix("WEB-INF/classes/").unwrap_or(path);
                if let Some(name) = path.strip_suffix(".class") {
                    compiled.insert(name.to_owned(), data.clone());
                }
            }
        }
        classes.insert(0, Rc::new(ClassFiles::of_list(compiled)));
        for list in [
            &mut names.pages,
            &mut names.views,
            &mut names.forms,
            &mut names.files,
        ] {
            list.sort_by_cached_key(|n| n.to_lowercase());
            list.dedup();
            list.retain(|n| !n.is_empty());
        }
        Self {
            libraries: Needs::of(elements).libraries,
            names,
            beans,
            controls,
            with_tags: OnceCell::new(),
            classes,
        }
    }

    /// The custom controls, where `general` has what every control can have.
    pub fn controls(&self, general: &Tags) -> &Controls {
        self.with_tags.get_or_init(|| {
            let mut controls = Controls {
                tags: Tags::default(),
                by_title: HashMap::new(),
            };
            for (title, source, properties) in &self.controls {
                let added = controls
                    .tags
                    .add_control(properties, Some(general), places(source));
                controls
                    .by_title
                    .extend(added.map(|name| (title.clone(), name)));
            }
            controls
        })
    }
}

/// The names of the places for other controls in a custom control.
fn places(source: &str) -> Vec<String> {
    let xml = read(source);
    let mut found = Vec::new();
    for token in &xml.tokens {
        let Token::Open(tag) = token else {
            continue;
        };
        if !source[tag.name.clone()].ends_with(":callback") {
            continue;
        }
        let mut attributes = tag.attributes.iter();
        let name = attributes.find(|a| &source[a.name.clone()] == "facetName");
        found.extend(name.map(|a| source[a.value.clone()].to_owned()));
    }
    found.retain(|n| !n.is_empty());
    found
}

/// The managed beans in a file `faces-config.xml`.
fn beans_in(text: &str) -> Vec<Bean> {
    let Some(root) = Node::of(text) else {
        return Vec::new();
    };
    let bean = |node: &Node| {
        Some(Bean {
            name: node.get("managed-bean-name")?.to_owned(),
            class: node.get("managed-bean-class")?.replace('.', "/"),
            scope: node
                .get("managed-bean-scope")
                .unwrap_or_default()
                .to_owned(),
        })
    };
    root.all("managed-bean").filter_map(bean).collect()
}

/// The bean that a class is with `@Named`, as in Jakarta EE.
fn bean_of_class(title: &str, source: &str) -> Option<Bean> {
    let class = title.strip_suffix(".java")?;
    let simple = class.rsplit('/').next()?;
    let at = source.match_indices("@Named").find(|(at, word)| {
        let line = source[..*at]
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .trim_start();
        let is_comment = ["//", "*", "/*"].iter().any(|c| line.starts_with(c));
        let next = source[at + word.len()..].chars().next();
        !is_comment && !next.is_some_and(|c| c.is_alphanumeric())
    })?;
    let rest = source[at.0 + at.1.len()..].trim_start();
    let inner = rest
        .strip_prefix('(')
        .and_then(|r| Some(r.split_once(')')?.0));
    // Another kind of value would be a constant, which is not looked for.
    let name = match inner.map(str::trim).filter(|i| !i.is_empty()) {
        Some(inner) => inner.split('"').nth(1)?.to_owned(),
        None => decapitalized(simple),
    };
    let scopes = [
        "RequestScoped",
        "SessionScoped",
        "ApplicationScoped",
        "ViewScoped",
    ];
    let scope = scopes.iter().find(|s| source.contains(&format!("@{s}")));
    let scope = scope.map_or("", |s| s.trim_end_matches("Scoped"));
    Some(Bean {
        name,
        class: class.to_owned(),
        scope: scope.to_lowercase(),
    })
}

/// What the plugins offer to a database that names these libraries.
pub struct Offer {
    pub tags: Tags,
    /// Libraries that were not found.
    pub missing: Vec<String>,
    pub beans: Vec<Bean>,
    /// The archives of the plugins, which are opened when they are needed.
    archives: Vec<PathBuf>,
    classes: OnceCell<Vec<Rc<ClassFiles>>>,
}

/// The plugins with the tags for XPages.
pub struct Eclipse {
    plugins: Plugins,
    offers: RefCell<HashMap<Vec<String>, Rc<Offer>>>,
    /// Each tag with the library that it is in.
    libraries: OnceCell<BTreeMap<(String, String), String>>,
    machine: OnceCell<Option<Rc<ClassFiles>>>,
}

impl Eclipse {
    pub fn new(plugins: Plugins) -> Self {
        Self {
            plugins,
            offers: RefCell::default(),
            libraries: OnceCell::new(),
            machine: OnceCell::new(),
        }
    }

    pub fn offer(&self, libraries: &[String]) -> Rc<Offer> {
        if let Some(known) = self.offers.borrow().get(libraries) {
            return known.clone();
        }
        let seen = self.plugins.with_tags(libraries);
        let is_found = |l: &&String| !seen.libraries.iter().any(|(id, _)| id == *l);
        let missing = libraries.iter().filter(is_found).cloned().collect();
        let (mut beans, mut archives) = (Vec::new(), Vec::new());
        for plugin in &seen.plugins {
            let is_wanted = |n: &str| n.ends_with(".xml") && n.contains("faces-config");
            for (_, data) in plugin.files(is_wanted) {
                beans.extend(beans_in(&String::from_utf8_lossy(&data)));
            }
            let classes = plugin.classes(&mut Vec::new()).into_iter();
            archives.extend(classes.filter_map(|c| match c {
                Classes::Path(path) if path.is_file() => Some(path),
                _ => None,
            }));
        }
        let offer = Rc::new(Offer {
            tags: Tags::of_plugins(seen.plugins.iter().copied()),
            missing,
            beans,
            archives,
            classes: OnceCell::new(),
        });
        let mut offers = self.offers.borrow_mut();
        offers.insert(libraries.to_vec(), offer.clone());
        offer
    }

    /// The library with a tag.
    pub fn library_with(&self, namespace: &str, name: &str) -> Option<String> {
        let all = self.libraries.get_or_init(|| {
            let mut found = BTreeMap::new();
            let libraries = self.plugins.list.iter().flat_map(|p| &p.libraries);
            for id in libraries.filter_map(|l| l.id.clone()) {
                let seen = self.plugins.needed_by(&Needs {
                    plugins: Vec::new(),
                    libraries: vec![id.clone()],
                });
                let tags = Tags::of_plugins(seen.plugins);
                for (namespace, tags) in &tags.list {
                    for name in tags.keys() {
                        let key = (namespace.clone(), name.clone());
                        found.entry(key).or_insert(id.clone());
                    }
                }
            }
            found
        });
        all.get(&(namespace.to_owned(), name.to_owned())).cloned()
    }

    /// The classes of a database and of the plugins that it can use.
    pub fn classes(&self, application: &Application, offer: &Offer) -> JavaClasses {
        let plugins = offer.classes.get_or_init(|| {
            let files = offer.archives.iter();
            files
                .filter_map(|p| ClassFiles::of_file(p))
                .map(Rc::new)
                .collect()
        });
        let machine = self.machine.get_or_init(|| {
            let machine = self.plugins.machine.as_ref()?;
            ClassFiles::of_machine(machine).map(Rc::new)
        });
        let own = application.classes.iter().chain(plugins);
        JavaClasses {
            own: own.cloned().collect(),
            machine: machine.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_beans() {
        let bean =
            |source: &str| bean_of_class("org/example/OrderList.java", source).map(|b| b.name);
        assert_eq!(bean("@Named\npublic class"), Some("orderList".into()));
        assert_eq!(
            bean("@RequestScoped @Named(\"orders\")"),
            Some("orders".into())
        );
        assert_eq!(bean("@Named( value = \"orders\" )"), Some("orders".into()));
        assert_eq!(bean("@Named(NAME)"), None);
        assert_eq!(bean("// @Named\n@NamedQuery"), None);
        let text = "<faces-config><managed-bean><managed-bean-name>a</managed-bean-name>\
                    <managed-bean-class>b.C</managed-bean-class></managed-bean></faces-config>";
        let beans = beans_in(text);
        assert_eq!((&beans[0].name[..], &beans[0].class[..]), ("a", "b/C"));
    }

    #[test]
    fn finds_places() {
        let source = "<a><xp:callback facetName=\"left\"/><xp:callback/><b facetName='no'/></a>";
        assert_eq!(places(source), ["left"]);
    }
}

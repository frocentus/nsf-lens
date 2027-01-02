//! Reads the plugins of Eclipse that XPages and Java code can use, without running
//! them: from a Notes client or Domino server, from update sites in directories and ZIP
//! archives, and from databases with an update site (`updatesite.ntf`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use nsf_core::{Database, DesignKind, DesignSource};
use serde_json::{json, Value};

mod comparison;

pub use comparison::Comparison;

use crate::java_classes::constant_result;
use crate::zip::Archive;

/// Larger files are not read.
const MAX_SIZE: usize = 256 << 20;
const MANIFEST: &str = "META-INF/MANIFEST.MF";
/// What Designer writes into the `plugin.xml` of each database.
const USUAL: [&str; 14] = [
    "org.eclipse.ui",
    "org.eclipse.core.runtime",
    "com.ibm.commons",
    "com.ibm.commons.xml",
    "com.ibm.commons.vfs",
    "com.ibm.jscript",
    "com.ibm.designer.runtime.directory",
    "com.ibm.designer.runtime",
    "com.ibm.xsp.core",
    "com.ibm.xsp.extsn",
    "com.ibm.xsp.designer",
    "com.ibm.xsp.domino",
    "com.ibm.notes.java.api",
    "com.ibm.xsp.rcp",
];

/// Such as `3.8.0.v2026`, in the order of OSGi.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u32, u32, u32, String);

impl Version {
    fn of(text: &str) -> Self {
        let mut parts = text.trim().splitn(4, '.');
        let mut number = || parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let (major, minor, micro) = (number(), number(), number());
        let rest = parts.next().unwrap_or_default().to_owned();
        Self(major, minor, micro, rest)
    }
}

/// Such as `3.0.0`, which also allows all later ones, or `[3.0.0,4.0.0)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Range {
    text: String,
    from: Version,
    /// Whether the first one is allowed.
    with_from: bool,
    to: Option<(Version, bool)>,
}

impl Range {
    fn of(text: &str) -> Self {
        let inner = text.trim_matches(['[', ']', '(', ')']);
        let (from, to) = match inner.split_once(',') {
            Some((from, to)) => (from, Some((Version::of(to), text.ends_with(']')))),
            None => (inner, None),
        };
        Self {
            text: text.to_owned(),
            from: Version::of(from),
            with_from: !text.starts_with('('),
            to,
        }
    }

    fn allows(&self, version: &Version) -> bool {
        let from = match version.cmp(&self.from) {
            Ordering::Less => false,
            Ordering::Equal => self.with_from || self.text.is_empty(),
            Ordering::Greater => true,
        };
        let to = self.to.as_ref().map_or(true, |(to, with_to)| {
            version < to || *with_to && version == to
        });
        from && to
    }
}

/// A plugin that another one needs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Require {
    name: String,
    versions: Range,
    /// Whether those who need the one also see the other.
    is_passed_on: bool,
    is_optional: bool,
}

/// A package that others can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub package: String,
    version: Version,
    /// Others better do not use it.
    pub is_internal: bool,
}

/// What XPages can use when it is named in `xsp.library.depends`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub id: Option<String>,
    pub class: String,
}

enum Contents {
    Folder(PathBuf),
    Jar(PathBuf),
    /// From an archive or a database.
    Data(Vec<u8>, Archive),
}

impl Contents {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        match self {
            Self::Folder(folder) => std::fs::read(below(folder, path)?).ok(),
            Self::Jar(jar) => Archive::of_file(jar)?.read(path, MAX_SIZE),
            Self::Data(_, archive) => archive.read(path, MAX_SIZE),
        }
    }
}

/// A path in a directory. It must not lead out of it.
fn below(folder: &Path, path: &str) -> Option<PathBuf> {
    let is_safe = path
        .split(['/', '\\'])
        .all(|p| p != ".." && !p.contains(':'));
    (is_safe && !path.starts_with(['/', '\\'])).then(|| folder.join(path))
}

fn files_in(
    folder: &Path,
    before: &str,
    is_wanted: &impl Fn(&str) -> bool,
    found: &mut Vec<(String, Vec<u8>)>,
) {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        let name = format!("{before}{}", entry.file_name().to_string_lossy());
        // A link could lead to a folder around this one.
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                files_in(&entry.path(), &format!("{name}/"), is_wanted, found);
            }
            Ok(kind) if kind.is_file() && is_wanted(&name) => {
                found.extend(std::fs::read(entry.path()).ok().map(|data| (name, data)));
            }
            _ => {}
        }
    }
}

/// Where the classes of a plugin are.
pub enum Classes {
    /// A file `.jar`, or a directory.
    Path(PathBuf),
    /// The contents of a file `.jar`, and a name for it.
    Data(String, Vec<u8>),
}

pub struct Plugin {
    pub name: String,
    pub version: String,
    order: Version,
    /// A fragment is a part of another plugin.
    host: Option<String>,
    requires: Vec<Require>,
    /// The packages that it takes from any plugin that has them.
    imports: Vec<Require>,
    pub exports: Vec<Export>,
    class_path: Vec<String>,
    pub libraries: Vec<Library>,
    contents: Contents,
    /// The number of the source it is from.
    pub source: usize,
}

impl Plugin {
    fn read(contents: Contents, source: usize) -> Option<Self> {
        // It is opened only once.
        let opened = match &contents {
            Contents::Jar(path) => Some(Archive::of_file(path)?),
            _ => None,
        };
        let read = |path: &str| match &opened {
            Some(archive) => archive.read(path, MAX_SIZE),
            None => contents.read(path),
        };
        let head = head(&String::from_utf8_lossy(&read(MANIFEST)?));
        let get = |name: &str| head.get(name).map_or("", String::as_str);
        let name = clauses(get("Bundle-SymbolicName")).next()?.name();
        if name.is_empty() {
            return None;
        }
        let class_path = match get("Bundle-ClassPath") {
            "" => vec![".".to_owned()],
            text => clauses(text).map(|c| c.name()).collect(),
        };
        let requires = clauses(get("Require-Bundle")).map(|clause| Require {
            name: clause.name(),
            versions: Range::of(clause.value("bundle-version")),
            is_passed_on: clause.value("visibility") == "reexport",
            is_optional: clause.value("resolution") == "optional",
        });
        let exports = clauses(get("Export-Package")).flat_map(|clause| {
            let is_internal =
                clause.value("x-internal") == "true" || !clause.value("x-friends").is_empty();
            let export = |package| Export {
                package,
                version: Version::of(clause.value("version")),
                is_internal,
            };
            let names = clause.names.iter().cloned();
            names.map(export).collect::<Vec<_>>()
        });
        let imports = clauses(get("Import-Package")).flat_map(|clause| {
            let import = |name| Require {
                name,
                versions: Range::of(clause.value("version")),
                is_passed_on: false,
                is_optional: clause.value("resolution") == "optional",
            };
            let names = clause.names.iter().cloned();
            names.map(import).collect::<Vec<_>>()
        });
        let host = clauses(get("Fragment-Host")).next();
        let host = host.map(|h| h.name()).filter(|h| !h.is_empty());
        let version = get("Bundle-Version").trim().to_owned();
        let about = read("plugin.xml").or_else(|| read("fragment.xml"));
        let about = about.map(|a| String::from_utf8_lossy(&a).into_owned());
        let mut plugin = Self {
            order: Version::of(&version),
            requires: requires.collect(),
            imports: imports.collect(),
            exports: exports.collect(),
            libraries: Vec::new(),
            name,
            version,
            host,
            class_path,
            contents,
            source,
        };
        for (name, values) in about.iter().flat_map(|a| tags(a)) {
            let is_library = values
                .get("type")
                .is_some_and(|t| t == "com.ibm.xsp.Library");
            if let ("service", true, Some(class)) = (name, is_library, values.get("class")) {
                plugin.libraries.push(Library {
                    id: plugin.library_id(class),
                    class: class.clone(),
                });
            }
        }
        Some(plugin)
    }

    /// Files of the plugin, also of the archives in it that are on its class path.
    pub fn files(&self, is_wanted: impl Fn(&str) -> bool) -> Vec<(String, Vec<u8>)> {
        let of_archive = |archive: &Archive| {
            let names = archive.names().filter(|n| is_wanted(n));
            let read = |name: &str| Some((name.to_owned(), archive.read(name, MAX_SIZE)?));
            names.filter_map(read).collect::<Vec<_>>()
        };
        let mut found = match &self.contents {
            Contents::Folder(folder) => {
                let mut found = Vec::new();
                files_in(folder, "", &is_wanted, &mut found);
                found
            }
            Contents::Jar(path) => Archive::of_file(path).map_or_else(Vec::new, |a| of_archive(&a)),
            Contents::Data(_, archive) => of_archive(archive),
        };
        let archives = self.class_path.iter().filter(|p| p.ends_with(".jar"));
        let archives = archives.filter_map(|p| Archive::of_bytes(self.contents.read(p)?));
        for archive in archives {
            found.extend(of_archive(&archive));
        }
        found
    }

    /// The name of a library is the result of a method of its class.
    fn library_id(&self, class: &str) -> Option<String> {
        let path = format!("{}.class", class.replace('.', "/"));
        let mut places = self.class_path.iter();
        let class = places.find_map(|place| match place.as_str() {
            "." => self.contents.read(&path),
            jar if jar.ends_with(".jar") => {
                Archive::of_bytes(self.contents.read(jar)?)?.read(&path, MAX_SIZE)
            }
            folder => self
                .contents
                .read(&format!("{}/{path}", folder.trim_end_matches('/'))),
        })?;
        constant_result(&class, "getLibraryId")
    }

    /// Its directory or file, if it is not inside of something else.
    pub fn path(&self) -> Option<&Path> {
        match &self.contents {
            Contents::Folder(path) | Contents::Jar(path) => Some(path),
            Contents::Data(..) => None,
        }
    }

    /// A plugin from an archive or a database as a file, with its name.
    pub fn archive(&self) -> Option<(String, &[u8])> {
        match &self.contents {
            Contents::Data(data, _) => Some((format!("{}_{}.jar", self.name, self.version), data)),
            _ => None,
        }
    }

    /// Like `classes`, and always with the plugin itself, as `plugin.xml` is in there.
    pub fn contents_and_classes(&self) -> Vec<Classes> {
        let itself = self.archive();
        let itself = itself.map(|(name, data)| Classes::Data(name, data.to_vec()));
        let others = self.classes(&mut Vec::new()).into_iter();
        let is_other = |classes: &Classes| match (classes, &itself) {
            (Classes::Data(name, _), Some(Classes::Data(own, _))) => name != own,
            _ => true,
        };
        let others: Vec<_> = others.filter(is_other).collect();
        itself.into_iter().chain(others).collect()
    }

    /// Where its classes are. What cannot be used from outside is named in `missed`.
    pub fn classes(&self, missed: &mut Vec<String>) -> Vec<Classes> {
        let full = format!("{}_{}", self.name, self.version);
        let mut found = Vec::new();
        for place in &self.class_path {
            let classes = match (&self.contents, place.as_str()) {
                (Contents::Folder(folder), ".") => Some(Classes::Path(folder.clone())),
                (Contents::Folder(folder), place) => {
                    let path = below(folder, place.trim_end_matches('/'));
                    path.filter(|p| p.exists()).map(Classes::Path)
                }
                (Contents::Jar(path), ".") => Some(Classes::Path(path.clone())),
                (Contents::Data(data, _), ".") => {
                    Some(Classes::Data(format!("{full}.jar"), data.clone()))
                }
                (contents, jar) => {
                    let name = jar.replace(['/', '\\', ':'], "-");
                    let data = contents.read(jar).filter(|_| jar.ends_with(".jar"));
                    data.map(|d| Classes::Data(format!("{full}-{name}"), d))
                }
            };
            match classes {
                Some(classes) => found.push(classes),
                // Many name files that only other systems have.
                None if matches!(self.contents, Contents::Folder(_)) => {}
                None => missed.push(format!("{full}: {place}")),
            }
        }
        found
    }
}

/// The names of a clause such as `a;b;version="1"`, and its values.
struct Clause {
    names: Vec<String>,
    values: HashMap<String, String>,
}

impl Clause {
    fn name(&self) -> String {
        self.names.first().cloned().unwrap_or_default()
    }

    fn value(&self, name: &str) -> &str {
        self.values.get(name).map_or("", String::as_str)
    }
}

fn clauses(text: &str) -> impl Iterator<Item = Clause> + '_ {
    let clauses = split(text, ',')
        .into_iter()
        .filter(|c| !c.trim().is_empty());
    clauses.map(|clause| {
        let (mut names, mut values) = (Vec::new(), HashMap::new());
        for part in split(clause, ';') {
            match part.split_once('=') {
                Some((name, value)) => {
                    let name = name.trim().trim_end_matches(':').trim_end();
                    let value = value.trim().trim_matches('"');
                    values.insert(name.to_owned(), value.to_owned());
                }
                None => names.push(part.trim().to_owned()),
            }
        }
        Clause { names, values }
    })
}

/// The parts between a character that is not in quotation marks.
fn split(text: &str, by: char) -> Vec<&str> {
    let mut is_quoted = false;
    let parts = text.split(move |c| {
        is_quoted ^= c == '"';
        c == by && !is_quoted
    });
    parts.collect()
}

/// The values of the main part of a manifest. Long lines go on in the next one
/// behind a space.
fn head(text: &str) -> HashMap<String, String> {
    let text = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace("\n ", "");
    let lines = text.lines().take_while(|l| !l.is_empty());
    let values = lines.filter_map(|l| l.split_once(':'));
    let values = values.map(|(name, value)| (name.to_owned(), value.trim().to_owned()));
    values.collect()
}

/// The beginnings of the elements in an XML file with their attributes.
pub fn tags(text: &str) -> Vec<(&str, HashMap<String, String>)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let end = match rest {
            _ if rest.starts_with("!--") => "-->",
            _ if rest.starts_with("![CDATA[") => "]]>",
            _ if rest.starts_with(['!', '?', '/']) => ">",
            _ => "",
        };
        if !end.is_empty() {
            rest = rest.find(end).map_or("", |at| &rest[at + end.len()..]);
            continue;
        }
        let is_end = |c: char| c.is_whitespace() || matches!(c, '/' | '>');
        let (name, mut inner) = rest.split_at(rest.find(is_end).unwrap_or(rest.len()));
        let mut values = HashMap::new();
        loop {
            inner = inner.trim_start();
            let Some(at) = inner
                .find(['=', '>'])
                .filter(|&at| inner[at..].starts_with('='))
            else {
                break;
            };
            let key = inner[..at].trim();
            let value = inner[at + 1..].trim_start();
            let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
                break;
            };
            let Some(end) = value[1..].find(quote) else {
                break;
            };
            values.insert(key.to_owned(), unescaped(&value[1..=end]));
            inner = &value[end + 2..];
        }
        rest = inner;
        found.push((name, values));
    }
    found
}

fn unescaped(text: &str) -> String {
    let marks = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ];
    let replace = |text: String, (from, to): &(&str, &str)| text.replace(from, to);
    marks.iter().fold(text.to_owned(), replace)
}

/// The names and values in a file such as `xsp.properties`. The last value of a name
/// counts, as in Java.
pub fn properties(text: &str) -> HashMap<String, String> {
    let text = text.replace("\r\n", "\n");
    let mut lines = text.split('\n');
    let mut found = HashMap::new();
    while let Some(line) = lines.next() {
        let mut line = line.trim_start().to_owned();
        if line.starts_with(['#', '!']) {
            continue;
        }
        while line.ends_with('\\') {
            line.pop();
            line += lines.next().unwrap_or_default().trim_start();
        }
        if let Some((name, value)) = line.split_once(['=', ':']) {
            found.insert(name.trim().to_owned(), without_codes(value.trim()));
        }
    }
    found
}

/// The value of a property without codes such as `\n` and `\u00E4`.
fn without_codes(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut letters = value.chars();
    while let Some(c) = letters.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match letters.next() {
            Some('u') => {
                let code = letters.as_str().get(..4);
                let code = code.and_then(|c| u32::from_str_radix(c, 16).ok());
                out.extend(code.and_then(char::from_u32));
                if code.is_some() {
                    letters = letters.as_str()[4..].chars();
                }
            }
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => {}
            other => out.extend(other),
        }
    }
    out
}

/// Plugins from one or more places.
#[derive(Default)]
pub struct Plugins {
    pub sources: Vec<PathBuf>,
    pub list: Vec<Plugin>,
    /// By name, the newest one first.
    by_name: BTreeMap<String, Vec<usize>>,
    /// The names of the fragments of each plugin.
    fragments: HashMap<String, BTreeSet<String>>,
    /// The Java virtual machine of the first Notes client or Domino server.
    pub machine: Option<PathBuf>,
}

impl Plugins {
    pub fn read(sources: &[PathBuf]) -> Result<Self, String> {
        let mut plugins = Self::default();
        for source in sources {
            let number = plugins.sources.len();
            plugins.sources.push(source.clone());
            let before = plugins.list.len();
            if source.is_dir() {
                plugins.add_folder(source, number);
            } else {
                plugins.add_file(source, number)?;
            }
            if plugins.list.len() == before {
                return Err(format!("{} has no plugins", source.display()));
            }
        }
        // The same one can be at several places; the first one counts.
        let mut seen = BTreeSet::new();
        let is_new = |p: &Plugin| seen.insert((p.name.clone(), p.version.clone()));
        plugins.list.retain(is_new);
        for (at, plugin) in plugins.list.iter().enumerate() {
            let same = plugins.by_name.entry(plugin.name.clone()).or_default();
            same.push(at);
            if let Some(host) = &plugin.host {
                let names = plugins.fragments.entry(host.clone()).or_default();
                names.insert(plugin.name.clone());
            }
        }
        let list = &plugins.list;
        for same in plugins.by_name.values_mut() {
            same.sort_by(|&a, &b| list[b].order.cmp(&list[a].order));
        }
        Ok(plugins)
    }

    fn add(&mut self, contents: Contents, source: usize) {
        self.list.extend(Plugin::read(contents, source));
    }

    fn add_folder(&mut self, folder: &Path, source: usize) {
        for folder in places(folder) {
            let Ok(entries) = std::fs::read_dir(folder) else {
                continue;
            };
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                if path.is_dir() {
                    self.add(Contents::Folder(path), source);
                } else if is_named(&path.to_string_lossy(), ".jar") {
                    self.add(Contents::Jar(path), source);
                }
            }
        }
        let machine = folder.join("jvm");
        if self.machine.is_none() && machine.join("lib").is_dir() {
            self.machine = Some(machine);
        }
    }

    fn add_file(&mut self, path: &Path, source: usize) -> Result<(), String> {
        let error = |e: String| format!("{}: {e}", path.display());
        let name = path.to_string_lossy();
        if [".nsf", ".ntf"].iter().any(|end| is_named(&name, end)) {
            let bytes = std::fs::read(path).map_err(|e| error(e.to_string()))?;
            return self.add_database(&bytes, source).map_err(error);
        }
        std::fs::metadata(path).map_err(|e| error(e.to_string()))?;
        let archive = Archive::of_file(path);
        let archive = archive.ok_or_else(|| error("this is no ZIP archive".into()))?;
        if archive.has(MANIFEST) {
            self.add(Contents::Jar(path.to_owned()), source);
        }
        self.add_archive(&archive, source, true);
        Ok(())
    }

    /// The plugins of an update site in an archive, which can be in another one.
    fn add_archive(&mut self, archive: &Archive, source: usize, with_archives: bool) {
        for name in archive.names() {
            let folder = name.rsplit_once('/').map_or("", |n| n.0);
            let is_plugin = folder == "plugins" || folder.ends_with("/plugins");
            let is_archive = with_archives && is_named(name, ".zip");
            if !is_archive && !(is_plugin && is_named(name, ".jar")) {
                continue;
            }
            let Some(data) = archive.read(name, MAX_SIZE) else {
                continue;
            };
            let Some(inner) = Archive::of_bytes(data.clone()) else {
                continue;
            };
            match is_archive {
                true => self.add_archive(&inner, source, false),
                false => self.add(Contents::Data(data, inner), source),
            }
        }
    }

    /// The plugins attached to the documents of an update site.
    fn add_database(&mut self, bytes: &[u8], source: usize) -> Result<(), String> {
        let db = Database::open(bytes).map_err(|e| e.to_string())?;
        for note in db.enumerate_notes().map_err(|e| e.to_string())?.notes {
            let is_document = note.header.note_class.is_document();
            if !is_document || note.in_trash || note.header.is_likely_deletion_stub() {
                continue;
            }
            for file in db.file_objects(&note) {
                if !is_named(&file.name, ".jar") {
                    continue;
                }
                let data = db.read_file_object(&file);
                let data = data.map_err(|e| format!("{}: {e}", file.name))?;
                if let Some(archive) = Archive::of_bytes(data.clone()) {
                    self.add(Contents::Data(data, archive), source);
                }
            }
        }
        Ok(())
    }

    /// Each plugin in its newest version.
    pub fn newest(&self) -> impl Iterator<Item = &Plugin> {
        self.by_name.values().map(|same| &self.list[same[0]])
    }

    /// The newest one that fits.
    fn find(&self, name: &str, versions: &Range) -> Option<usize> {
        let same = self.by_name.get(name)?;
        let mut fitting = same
            .iter()
            .filter(|&&p| versions.allows(&self.list[p].order));
        fitting.next().copied()
    }

    /// The plugin with a library for XPages.
    pub fn with_library(&self, id: &str) -> Option<&Plugin> {
        let has_it = |p: &&Plugin| p.libraries.iter().any(|l| l.id.as_deref() == Some(id));
        let found = self.list.iter().filter(has_it);
        found.max_by(|a, b| a.order.cmp(&b.order))
    }

    /// The plugins with the tags that XPages can have, if these libraries are named.
    pub fn with_tags(&self, libraries: &[String]) -> Seen<'_> {
        self.needed_by(&Needs {
            plugins: USUAL.map(|name| (name.to_owned(), true)).to_vec(),
            libraries: libraries.to_vec(),
        })
    }

    /// The plugins that an application sees, with those that they pass on.
    pub fn needed_by(&self, needs: &Needs) -> Seen<'_> {
        let mut seen = Seen::default();
        let mut open = Vec::new();
        for id in &needs.libraries {
            match self.with_library(id) {
                Some(plugin) => {
                    seen.libraries.push((id.clone(), plugin));
                    open.push((plugin.name.clone(), Range::default(), String::new()));
                }
                None => seen.missing.push(format!("the XPages library {id}")),
            }
        }
        for (name, _) in &needs.plugins {
            open.push((name.clone(), Range::default(), String::new()));
        }
        // The order of the class path is the one of the application.
        open.reverse();
        let mut numbers = BTreeSet::new();
        let mut missing = BTreeSet::new();
        while let Some((name, versions, by)) = open.pop() {
            let Some(at) = self.find(&name, &versions) else {
                if missing.insert(name.clone()) {
                    let newest = self
                        .by_name
                        .get(&name)
                        .map(|same| &self.list[same[0]].version);
                    let text = described(&name, &versions, &by, newest);
                    let is_optional = by.is_empty() && needs.plugins.contains(&(name, true));
                    match is_optional {
                        true => seen.optional.push(text),
                        false => seen.missing.push(text),
                    }
                }
                continue;
            };
            if !numbers.insert(at) {
                continue;
            }
            let plugin = &self.list[at];
            seen.plugins.push(plugin);
            let fragments = self.fragments.get(&name).into_iter().flatten();
            let fragments = fragments.filter_map(|f| self.find(f, &Range::default()));
            for at in fragments {
                if numbers.insert(at) {
                    seen.plugins.push(&self.list[at]);
                }
            }
            let passed_on = plugin.requires.iter().filter(|r| r.is_passed_on);
            for require in passed_on.rev() {
                let is_there = self.find(&require.name, &require.versions).is_some();
                if is_there || !require.is_optional {
                    open.push((require.name.clone(), require.versions.clone(), name.clone()));
                }
            }
        }
        seen
    }

    /// The packages that others can use from a plugin and all of its fragments.
    pub fn exports(&self, plugin: &Plugin) -> Vec<&Export> {
        let host = plugin.host.as_ref().unwrap_or(&plugin.name);
        let parts = self.fragments.get(host).into_iter().flatten();
        let parts = std::iter::once(host).chain(parts);
        let parts = parts.filter_map(|name| self.find(name, &Range::default()));
        let mut all: Vec<_> = parts.flat_map(|at| &self.list[at].exports).collect();
        all.sort_by(|a, b| (&a.package, a.is_internal).cmp(&(&b.package, b.is_internal)));
        all.dedup_by(|a, b| a.package == b.package);
        all
    }
}

/// The output of `nsf-lens plugins`.
impl Plugins {
    fn source_of(&self, plugin: &Plugin) -> String {
        self.sources[plugin.source].display().to_string()
    }

    fn lines<'a>(&self, plugins: impl Iterator<Item = &'a Plugin>) -> String {
        let line = |p: &Plugin| {
            let source = match self.sources.len() {
                1 => String::new(),
                _ => format!("  ({})", self.source_of(p)),
            };
            let host = p.host.as_ref();
            let host = host.map(|h| format!(", part of {h}")).unwrap_or_default();
            format!("  {} {}{host}{source}\n", p.name, p.version)
        };
        plugins.map(line).collect()
    }

    pub fn as_text(&self) -> String {
        let mut text = format!("{} plugin(s)\n", self.list.len());
        let same = self.by_name.values().flatten();
        text += &self.lines(same.map(|&at| &self.list[at]));
        text += "\nlibraries for XPages:\n";
        for plugin in &self.list {
            for library in &plugin.libraries {
                let id = library.id.as_deref().unwrap_or("(name unknown)");
                text += &format!("  {id}: {}, {}\n", plugin.name, library.class);
            }
        }
        text
    }

    pub fn as_json(&self) -> Value {
        let same = self.by_name.values().flatten();
        let plugins = same.map(|&at| self.plugin_as_json(&self.list[at]));
        json!({ "plugins": plugins.collect::<Vec<_>>() })
    }

    fn plugin_as_json(&self, plugin: &Plugin) -> Value {
        let library = |l: &Library| json!({ "id": l.id, "class": l.class });
        json!({
            "name": plugin.name,
            "version": plugin.version,
            "part_of": plugin.host,
            "libraries": plugin.libraries.iter().map(library).collect::<Vec<_>>(),
            "source": self.source_of(plugin),
        })
    }

    pub fn seen_as_text(&self, seen: &Seen) -> String {
        let mut text = String::new();
        if !seen.libraries.is_empty() {
            text += "libraries for XPages:\n";
        }
        for (id, plugin) in &seen.libraries {
            text += &format!("  {id}: {} {}\n", plugin.name, plugin.version);
        }
        text += &format!("{} plugin(s) can be used:\n", seen.plugins.len());
        text += &self.lines(seen.plugins.iter().copied());
        if !seen.missing.is_empty() {
            text += "missing:\n";
        }
        for missing in &seen.missing {
            text += &format!("  {missing}\n");
        }
        if !seen.optional.is_empty() {
            text += "not found, but optional for the database:\n";
        }
        for missing in &seen.optional {
            text += &format!("  {missing}\n");
        }
        text
    }

    pub fn seen_as_json(&self, seen: &Seen) -> Value {
        let library = |(id, plugin): &(String, &Plugin)| json!({ "id": id, "plugin": plugin.name });
        let plugins = seen.plugins.iter().map(|p| self.plugin_as_json(p));
        json!({
            "libraries": seen.libraries.iter().map(library).collect::<Vec<_>>(),
            "plugins": plugins.collect::<Vec<_>>(),
            "missing": seen.missing,
            "missing_optional": seen.optional,
        })
    }
}

fn described(name: &str, versions: &Range, by: &str, newest: Option<&String>) -> String {
    let mut text = format!("the plugin {name}");
    if !versions.text.is_empty() {
        text += &format!(" {}", versions.text);
    }
    if !by.is_empty() {
        text += &format!(", which {by} needs");
    }
    if let Some(newest) = newest {
        text += &format!("; there is only version {newest}");
    }
    text
}

fn is_named(name: &str, end: &str) -> bool {
    let from = name.len().checked_sub(end.len());
    from.and_then(|at| name.get(at..))
        .is_some_and(|e| e.eq_ignore_ascii_case(end))
}

/// Where a Notes client or Domino server keeps what was installed later on.
fn workspaces(folder: &Path) -> Vec<PathBuf> {
    let data = std::fs::read(folder.join("notes.ini")).ok();
    let data = data.and_then(|ini| {
        let ini = String::from_utf8_lossy(&ini).into_owned();
        let mut lines = ini.lines().filter_map(|l| l.split_once('='));
        let line = lines.find(|(name, _)| name.trim().eq_ignore_ascii_case("directory"))?;
        Some(PathBuf::from(line.1.trim()))
    });
    let is_client = folder.join("framework").is_dir();
    let names: &[&str] = match is_client {
        true => &["workspace"],
        false => &["workspace", "domino/workspace"],
    };
    let data = data.iter().map(PathBuf::as_path).chain([folder]);
    data.flat_map(|data| names.iter().map(move |name| data.join(name)))
        .collect()
}

/// The directories with plugins of a Notes client, a Domino server or an update site.
pub fn places(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut add = |path: PathBuf| {
        if path.is_dir() && !found.contains(&path) {
            found.push(path);
        }
    };
    let client = folder.join("framework");
    // A client also has the plugins of its small web server, in `osgi`.
    let programs = if client.is_dir() {
        client
    } else {
        folder.join("osgi")
    };
    for part in ["rcp", "shared"] {
        add(programs.join(part).join("eclipse/plugins"));
    }
    for workspace in workspaces(folder) {
        add(workspace.join("applications/eclipse/plugins"));
    }
    add(folder.join("eclipse/plugins"));
    add(folder.join("plugins"));
    if found.is_empty() {
        // The directory of a package, with the update site in it.
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let sites = entries.map(|e| e.path().join("plugins"));
        found.extend(sites.filter(|s| s.is_dir()));
        found.sort();
    }
    if found.is_empty() {
        found.push(folder.to_owned());
    }
    found
}

/// What an application needs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// Their names, and whether the application also works without them.
    pub plugins: Vec<(String, bool)>,
    /// The names of libraries for XPages.
    pub libraries: Vec<String>,
}

impl Needs {
    /// Reads `plugin.xml` and `WEB-INF/xsp.properties` of a database.
    pub fn of(elements: &[DesignSource]) -> Self {
        let plugins = file(elements, "plugin.xml").map(|text| {
            let imports = tags(&text)
                .into_iter()
                .filter(|(name, _)| *name == "import");
            let names = imports.filter_map(|(_, mut values)| {
                let is_optional = values.get("optional").is_some_and(|o| o == "true");
                Some((values.remove("plugin")?, is_optional))
            });
            names.collect::<Vec<_>>()
        });
        let plugins = plugins.filter(|p| !p.is_empty());
        let plugins = plugins.unwrap_or_else(|| USUAL.map(|name| (name.to_owned(), true)).to_vec());
        let settings = file(elements, "WEB-INF/xsp.properties");
        let libraries = settings.and_then(|s| properties(&s).remove("xsp.library.depends"));
        let libraries = libraries.unwrap_or_default();
        let libraries = libraries.split(',').map(str::trim);
        Self {
            plugins,
            libraries: libraries
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }
}

/// The text of a file in the design.
pub fn file(elements: &[DesignSource], name: &str) -> Option<String> {
    let mut files = elements.iter().filter(|e| e.kind == DesignKind::File);
    let element = files.find(|e| e.title.eq_ignore_ascii_case(name))?;
    let (_, data) = element.files.first()?;
    Some(String::from_utf8_lossy(data).into_owned())
}

/// The plugins that an application can use.
#[derive(Default)]
pub struct Seen<'a> {
    pub plugins: Vec<&'a Plugin>,
    pub libraries: Vec<(String, &'a Plugin)>,
    /// What was not found, as a text.
    pub missing: Vec<String>,
    /// The same for what the application can do without.
    pub optional: Vec<String>,
}

#[cfg(test)]
pub mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// An archive with files that are not packed.
    pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let size = (data.len() as u32).to_le_bytes();
            let length = (name.len() as u16).to_le_bytes();
            let at = (out.len() as u32).to_le_bytes();
            // The check value is not looked at.
            let rest = [&[0; 12][..], &size, &size, &length, &[0, 0]].concat();
            out.extend([b"PK\x03\x04\x0A\0", &rest[..], name.as_bytes(), data].concat());
            let head = [b"PK\x01\x02\x0A\0\x0A\0", &rest[..], &[0; 10], &at].concat();
            list.extend([&head, name.as_bytes()].concat());
        }
        let count = (files.len() as u16).to_le_bytes();
        let (at, size) = (out.len() as u32, list.len() as u32);
        out.extend(list);
        out.extend([b"PK\x05\x06\0\0\0\0", &count[..], &count].concat());
        out.extend([&size.to_le_bytes()[..], &at.to_le_bytes(), &[0, 0]].concat());
        out
    }

    /// A plugin with these lines in its manifest.
    pub fn jar(name: &str, version: &str, lines: &str) -> Vec<u8> {
        let manifest = format!(
            "Manifest-Version: 1.0\r\nBundle-SymbolicName: {name};singl\r\n eton:=true\r\n\
             Bundle-Version: {version}\r\n{lines}"
        );
        zip(&[(MANIFEST, manifest.as_bytes()), ("A.class", b"x")])
    }

    pub fn of_archive(files: &[(&str, &[u8])]) -> Plugins {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let exe = std::env::current_exe().unwrap();
        let path = exe.with_file_name(format!("plugins-{}-{number}.zip", std::process::id()));
        std::fs::write(&path, zip(files)).unwrap();
        let plugins = Plugins::read(std::slice::from_ref(&path));
        std::fs::remove_file(path).unwrap();
        plugins.unwrap()
    }

    #[test]
    fn follows_what_plugins_pass_on() {
        let app = jar(
            "app",
            "1.0.0",
            "Require-Bundle: api;bundle-version=\"[1.0,2.0)\";visibility:=reexport,hidden,\r\n  \
             gone;visibility:=reexport;resolution:=optional,lost;visibility:=reexport\r\n\
             Export-Package: a.b;c.d;version=\"1\";uses:=\"x,y\",in;x-internal:=true\r\n",
        );
        let old = jar("api", "1.9.0", "Export-Package: api\r\n");
        let new = jar("api", "1.10.0", "Export-Package: api\r\n");
        let other = jar("api", "2.0.0", "");
        let part = jar(
            "part",
            "1.0.0",
            "Fragment-Host: api;bundle-version=\"1\"\r\nExport-Package: more\r\n",
        );
        let hidden = jar("hidden", "1.0.0", "");
        let plugins = of_archive(&[
            ("site/plugins/app.jar", &app),
            ("site/plugins/api_1.9.0.jar", &old),
            ("site/plugins/api_1.10.0.jar", &new),
            ("site/plugins/api_2.0.0.jar", &other),
            ("site/plugins/part.jar", &part),
            ("site/plugins/hidden.jar", &hidden),
            ("site/features/hidden.jar", &hidden),
            ("site/plugins/broken.jar", b"PK"),
        ]);
        assert_eq!(plugins.list.len(), 6);
        let needs = Needs {
            plugins: vec![
                ("app".into(), false),
                ("api".into(), false),
                ("absent".into(), false),
                ("extra".into(), true),
            ],
            libraries: vec!["my.library".into()],
        };
        let seen = plugins.needed_by(&needs);
        let names = seen
            .plugins
            .iter()
            .map(|p| format!("{} {}", p.name, p.version));
        assert_eq!(
            names.collect::<Vec<_>>(),
            ["app 1.0.0", "api 1.10.0", "part 1.0.0", "api 2.0.0"]
        );
        assert_eq!(
            seen.missing,
            [
                "the XPages library my.library",
                "the plugin lost, which app needs",
                "the plugin absent"
            ]
        );
        assert_eq!(seen.optional, ["the plugin extra"]);
        let exports = |at: usize| {
            let exports = plugins.exports(seen.plugins[at]).into_iter();
            exports
                .map(|e| format!("{}{}", e.package, if e.is_internal { "!" } else { "" }))
                .collect::<Vec<_>>()
        };
        assert_eq!(exports(0), ["a.b", "c.d", "in!"]);
        assert_eq!(exports(2), ["more"]);
    }

    #[test]
    fn compares_versions() {
        let allows = |range: &str, version: &str| Range::of(range).allows(&Version::of(version));
        assert!(allows("", "0.0.0") && allows("1.2", "1.2.0.v1") && allows("1.2", "3.0"));
        assert!(!allows("1.2", "1.1.9") && !allows("(1.2,2)", "1.2.0"));
        assert!(allows("[1.2,2]", "2.0.0") && !allows("[1.2,2)", "2.0.0"));
        assert!(Version::of("1.10.0") > Version::of("1.9.9.z"));
    }

    #[test]
    fn reads_settings() {
        let text = "# xsp.library.depends=no\r\nxsp.library.depends = a.b,\\\r\n   c.d\r\nx=1";
        let values = properties(text);
        assert_eq!(values["xsp.library.depends"], "a.b,c.d");
        assert_eq!(values.get("y"), None);
        let text = "a=\\u00e4\\u20AC\\n\\:x\\uD800y\\u12\nb = 1\nb=2";
        let values = properties(text);
        assert_eq!(
            (&values["a"][..], &values["b"][..]),
            ("\u{e4}\u{20ac}\n:xy12", "2")
        );
        let xml = "<?xml version='1.0'?><a><!-- <b c='1'/> --><b c = '1&amp;2' d=\"/>\"/></a><e";
        let tags = tags(xml);
        let names: Vec<_> = tags.iter().map(|t| t.0).collect();
        assert_eq!(names, ["a", "b", "e"]);
        assert_eq!((&tags[1].1["c"][..], &tags[1].1["d"][..]), ("1&2", "/>"));
    }

    #[test]
    fn paths_stay_in_their_directory() {
        for path in ["../a.jar", "a/../../b", "C:/a", "/a", "a\\..\\b"] {
            assert_eq!(below(Path::new("x"), path), None, "{path}");
        }
        assert!(below(Path::new("x"), "lib/a.jar").is_some());
    }

    #[test]
    fn finds_an_update_site_in_a_package() {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.with_file_name(format!("package-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("UpdateSite/plugins")).unwrap();
        std::fs::create_dir_all(folder.join("docs")).unwrap();
        let path = folder.join("UpdateSite/plugins/a.jar");
        std::fs::write(path, jar("a", "1.0.0", "")).unwrap();
        let found = ["", "UpdateSite", "UpdateSite/plugins"].map(|below| {
            let plugins = Plugins::read(&[folder.join(below)]);
            plugins.map(|p| p.list.len())
        });
        let none = Plugins::read(&[folder.join("docs")]).is_err();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, [Ok(1), Ok(1), Ok(1)]);
        assert!(none);
    }
}

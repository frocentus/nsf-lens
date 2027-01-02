//! Compiles Java files, XPages and custom controls with an installed Notes client.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::error::Error;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use nsf_core::{Database, DesignKind, DesignSource, Locale, ResolvedNote, Timedate};

use crate::files::{replace_compiled_source, CompiledSource};
use crate::{create_design, NewDesign, NewKind};

/// The program that does it. It is compiled first, with the same compiler.
const PROGRAM: &str = include_str!("build/XPagesBuild.java");

/// Plugins of the client that the libraries need, besides the XPages themselves.
const PLUGINS: [&str; 8] = [
    "org.eclipse.jdt.core.compiler.batch_",
    "org.eclipse.osgi",
    "org.eclipse.core.runtime_",
    "org.eclipse.core.jobs_",
    "org.eclipse.equinox.common_",
    "org.eclipse.equinox.registry_",
    "org.eclipse.equinox.preferences_",
    "com.ibm.pvc.servlet",
];

/// The ending of files with the texts of a page.
pub(crate) const TEXTS: &str = ".properties";

/// The settings with the languages of the XPages.
const LANGUAGES: &str = "AppProperties/xspdesign.properties";

/// The settings of the compiler.
const SETTINGS: &str = ".settings/org.eclipse.jdt.core.prefs";

pub type Classes = Vec<(String, Vec<u8>)>;

/// An element of the design with its present contents and the new ones.
pub struct Element {
    pub id: u32,
    pub source: DesignSource,
    /// New contents of the files, if it was edited. None at all if it was deleted.
    pub edited: Option<Vec<Vec<u8>>>,
    /// What the files had when the classes were built, if `source` is newer already. None
    /// at all if the element is new.
    pub before: Option<Vec<Vec<u8>>>,
}

/// The result of [`build`].
#[derive(Debug, Default)]
pub struct Built {
    /// The classes of all elements that have to be written.
    pub classes: Vec<(u32, Classes)>,
    /// How many of the classes in the database are the same when they are built without the
    /// edits, and how many there are. Nothing if all sources were edited.
    pub same: Option<(usize, usize)>,
    /// New contents for files with the texts of pages, which the classes have as well.
    pub languages: Vec<LanguageFile>,
    /// What the user should know.
    pub notes: Vec<String>,
}

/// The texts of a page in a language, such as `home_de.properties`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageFile {
    /// The element, if it exists already.
    pub id: Option<u32>,
    pub kind: NewKind,
    pub title: String,
    pub contents: Vec<u8>,
}

impl Element {
    fn folder(&self) -> &'static str {
        match self.source.kind {
            DesignKind::XPage => "xpages",
            DesignKind::CustomControl => "custom-controls",
            DesignKind::Java => "java",
            _ => "files",
        }
    }

    /// Such as `java/org/example/Demo.java`.
    pub fn name(&self) -> String {
        format!("{}/{}", self.folder(), self.source.title)
    }

    /// The language and the page, such as `de` and `xpages/home.xsp`, if it has the texts of
    /// a page. Without a language, these are the ones of the page itself.
    fn language(&self) -> Option<(&str, String)> {
        if !matches!(self.folder(), "xpages" | "custom-controls") {
            return None;
        }
        let name = self.source.title.strip_suffix(TEXTS)?;
        let (page, language) = split_language(name);
        Some((language, format!("{}/{page}.xsp", self.folder())))
    }

    /// Whether it has classes. Files with the texts of a language are next to the pages.
    pub fn is_compiled(&self) -> bool {
        let title = self.source.title.to_lowercase();
        self.folder() != "files" && [".xsp", ".java"].iter().any(|end| title.ends_with(end))
    }

    fn is_deleted(&self) -> bool {
        self.edited.as_ref().is_some_and(Vec::is_empty)
    }

    fn present(&self) -> Vec<Vec<u8>> {
        self.source.files.iter().map(|f| f.1.clone()).collect()
    }
}

/// Mark what was edited, added and deleted since the database was as in `before`.
pub fn mark_changes(elements: &mut Vec<Element>, before: Vec<Element>) {
    let mut before: BTreeMap<String, Element> = before.into_iter().map(|e| (e.name(), e)).collect();
    for element in &mut *elements {
        let (old, new) = (before.remove(&element.name()), element.present());
        // With other classes, it was built in between, perhaps from another source.
        let is_same = |old: &Element| {
            old.present() == new && is_same(&old.source.classes, &element.source.classes)
        };
        if !old.as_ref().is_some_and(is_same) {
            element.before = Some(old.map(|o| o.present()).unwrap_or_default());
            element.edited = Some(new);
        }
    }
    elements.extend(before.into_values().map(|element| Element {
        edited: Some(Vec::new()),
        ..element
    }));
}

/// All elements that are necessary to compile the design.
pub fn elements(
    db: &Database,
    notes: &[ResolvedNote],
    edits: &HashMap<u32, Vec<Vec<u8>>>,
) -> Vec<Element> {
    let live = |n: &&ResolvedNote| !n.header.is_likely_deletion_stub() && !n.in_trash;
    let mut elements = Vec::new();
    // A file can be there twice, such as after a replaced design. The newer one counts.
    let mut files: HashMap<String, (usize, (u32, u32))> = HashMap::new();
    for note in notes.iter().filter(live) {
        let Some(source) = db.design_source(note) else {
            continue;
        };
        let kinds = [
            DesignKind::XPage,
            DesignKind::CustomControl,
            DesignKind::Java,
        ];
        let settings = ["WEB-INF/", ".settings/", LANGUAGES];
        let is_setting =
            source.kind == DesignKind::File && settings.iter().any(|s| source.title.starts_with(s));
        if kinds.contains(&source.kind) || is_setting {
            let id = note.rrv_identifier;
            let edited = edits.get(&id).cloned();
            let element = Element {
                id,
                source,
                edited,
                before: None,
            };
            if is_setting {
                let time = note.header.sequence_time;
                let time = (time.inner_1 & 0xFF_FFFF, time.inner_0);
                let name = element.source.title.to_lowercase();
                match files.get(&name) {
                    Some((_, other)) if *other >= time => continue,
                    Some(&(at, _)) => {
                        elements[at] = element;
                        files.insert(name, (at, time));
                        continue;
                    }
                    None => files.insert(name, (elements.len(), time)),
                };
            }
            elements.push(element);
        }
    }
    elements
}

/// `home_pt_BR` is `home` and `pt_BR`.
pub(crate) fn split_language(name: &str) -> (&str, &str) {
    let is = |part: &str, test: fn(&u8) -> bool| part.len() == 2 && part.bytes().all(|b| test(&b));
    let parts: Vec<&str> = name.split('_').collect();
    let count = match parts[..] {
        [_, .., a, b] if is(a, u8::is_ascii_lowercase) && is(b, u8::is_ascii_uppercase) => 5,
        [_, .., a] if is(a, u8::is_ascii_lowercase) => 2,
        _ => return (name, ""),
    };
    let at = name.len() - count;
    (&name[..at - 1], &name[at..])
}

#[derive(Default)]
struct Outcome {
    /// For each source, its classes.
    classes: HashMap<String, Classes>,
    /// Source, line and message.
    errors: Vec<(String, u32, String)>,
    /// Source, name of the file and its contents.
    languages: Vec<(String, String, Vec<u8>)>,
}

/// Compile the design as it is in the database and as it was edited, in the new
/// directory `work`. Has the classes of all elements that have to be written: those
/// that were edited and those whose classes change with them.
///
/// An installed Notes client is necessary. Each of `plugins` is a plugin, or a folder with
/// plugins. Code of the application can run.
pub fn build(
    elements: &[Element],
    notes: &Path,
    plugins: &[PathBuf],
    work: &Path,
) -> Result<Built, Box<dyn Error>> {
    // The compiler runs in another directory.
    let here = std::env::current_dir()?;
    let notes = &here.join(notes);
    let plugins: &Vec<_> = &plugins.iter().map(|p| here.join(p)).collect();
    // A server can have an older version of Java than the Notes client.
    let has_settings = elements
        .iter()
        .any(|e| e.source.title.eq_ignore_ascii_case(SETTINGS));
    let stored = elements.iter().flat_map(|e| &e.source.classes);
    let version = stored.filter_map(|(_, class)| version_of(class)).max();
    let version = version.filter(|_| !has_settings);
    let work = Work::new(work)?;
    // What the edits change in other elements is only known with the state before.
    let has_others = elements
        .iter()
        .any(|e| e.is_compiled() && e.edited.is_none());
    let before = match has_others {
        true => Some(stage(elements, &work.0.join("before"), false)?),
        false => None,
    };
    let after = stage(elements, &work.0.join("after"), true)?;
    let folders = if has_others { "before\nafter" } else { "after" };
    run(notes, plugins, &work.0, version, folders)?;
    let before = before.map(|names| read(&work.0.join("before"), names));
    let after = read(&work.0.join("after"), after)?;
    decide(elements, before.transpose()?.as_ref(), &after)
}

/// The version of Java for which a class was compiled, such as 8.
fn version_of(class: &[u8]) -> Option<u16> {
    let head = class
        .get(..8)
        .filter(|h| h.starts_with(b"\xCA\xFE\xBA\xBE"))?;
    u16::from_be_bytes([head[6], head[7]]).checked_sub(44)
}

fn decide(
    elements: &[Element],
    before: Option<&Outcome>,
    after: &Outcome,
) -> Result<Built, Box<dyn Error>> {
    let with_before = before.is_some();
    let nothing = Outcome::default();
    let before = before.unwrap_or(&nothing);
    let edited: HashSet<String> = elements
        .iter()
        .filter(|e| e.edited.is_some())
        .map(Element::name)
        .collect();
    let mut built = Built::default();
    let mut failed = Vec::new();
    let mut broken = HashSet::new();
    for error in &after.errors {
        let (source, line, message) = error;
        let place = match line {
            0 => source.clone(),
            _ => format!("{source}:{line}"),
        };
        // What could not be compiled before does not prevent other changes.
        let old = !edited.contains(source)
            && (before.errors.iter()).any(|e| (&e.0, &e.2) == (source, message));
        if old {
            let note = format!("could not be compiled before either, stays: {place}: {message}");
            built.notes.push(note);
            broken.insert(source);
        } else {
            failed.push(format!("{place}: {message}\n"));
        }
    }
    if !failed.is_empty() {
        let count = failed.len();
        let failed = failed.concat();
        return Err(
            format!("{failed}{count} error(s) in the build, so nothing was written").into(),
        );
    }

    let (mut same, mut all) = (0, 0);
    let mut stale = Vec::new();
    let present = elements.iter().filter(|e| e.is_compiled());
    for element in present.filter(|e| !e.is_deleted()) {
        let name = element.name();
        let stored = &element.source.classes;
        let old = before.classes.get(&name);
        for class in stored {
            all += 1;
            same += usize::from(old.is_some_and(|old| old.contains(class)));
        }
        let Some(new) = after.classes.get(&name) else {
            if edited.contains(&name) {
                return Err(format!("{name}: the build has no class for it").into());
            }
            continue;
        };
        let was_broken = before.errors.iter().any(|e| e.0 == name);
        let changed = match old {
            Some(old) if !was_broken => !is_same(old, new),
            _ => !is_same(stored, new),
        };
        if edited.contains(&name) || (changed && !broken.contains(&name)) {
            // Classes that were there keep their place.
            let mut new = new.clone();
            let place = |path: &str| stored.iter().position(|s| s.0 == path);
            new.sort_by_key(|c| place(&c.0).unwrap_or(usize::MAX));
            built.classes.push((element.id, new));
            let files = after.languages.iter().filter(|file| file.0 == name);
            for (_, file, contents) in files {
                built
                    .languages
                    .extend(language_file(elements, file, contents));
            }
        } else if old.is_some_and(|old| !is_same(old, stored)) {
            stale.push(name);
        }
    }
    built.same = with_before.then_some((same, all));
    built.notes.extend(unused_languages(elements));
    // With another compiler, all differ, and that says nothing about an element.
    if stale.len() <= 10 && same > 0 {
        for name in stale {
            let note = format!("its classes are not those of its present source, stay: {name}");
            built.notes.push(note);
        }
    }
    Ok(built)
}

/// The file, if it gets other contents.
fn language_file(elements: &[Element], name: &str, contents: &[u8]) -> Option<LanguageFile> {
    let (folder, title) = name.split_once('/')?;
    let kind = match folder {
        "xpages" => NewKind::XPageTexts,
        _ => NewKind::CustomControlTexts,
    };
    let mut present = elements.iter().filter(|e| !e.is_deleted());
    let old = present.find(|e| e.name() == name);
    if old.is_some_and(|old| old.present().first().is_some_and(|c| c == contents)) {
        return None;
    }
    Some(LanguageFile {
        id: old.map(|e| e.id),
        kind,
        title: title.to_owned(),
        contents: contents.to_vec(),
    })
}

/// Edited files with texts that no class gets.
fn unused_languages(elements: &[Element]) -> Vec<String> {
    let settings = elements
        .iter()
        .find(|e| e.source.title == LANGUAGES && !e.is_deleted());
    let settings = settings.map(|e| e.edited.clone().unwrap_or_else(|| e.present()).concat());
    let settings = settings.unwrap_or_default();
    let settings = String::from_utf8_lossy(&settings);
    let value = |name: &str| {
        let mut lines = settings.lines().filter_map(|line| line.split_once('='));
        lines
            .find(|(key, _)| key.trim() == name)
            .map_or("", |v| v.1.trim())
    };
    let is_on = value("xsp.localize") == "1";
    let languages: Vec<&str> = value("xsp.supportedLocales")
        .split(',')
        .map(str::trim)
        .collect();
    let mut notes = Vec::new();
    for element in elements
        .iter()
        .filter(|e| e.edited.is_some() && !e.is_deleted())
    {
        let Some((language, page)) = element.language() else {
            continue;
        };
        if is_on && (language.is_empty() || languages.contains(&language)) {
            continue;
        }
        let name = element.name();
        let why = match () {
            () if !elements.iter().any(|e| e.name() == page) => format!("there is no {page}"),
            () if !is_on => format!("files/{LANGUAGES} has no line `xsp.localize=1`"),
            () => format!("`xsp.supportedLocales` in files/{LANGUAGES} does not have {language}"),
        };
        notes.push(format!("{name} is not used: {why}"));
    }
    notes
}

/// Write the files with texts that a build made.
pub fn write_languages(
    db: &Database,
    files: &[LanguageFile],
    changed: Timedate,
) -> nsf_core::Result<Vec<u8>> {
    let edited: Vec<_> = files
        .iter()
        .filter_map(|file| {
            let new = CompiledSource {
                source: &file.contents,
                config: None,
                classes: &[],
            };
            Some((file.id?, new))
        })
        .collect();
    let image = replace_compiled_source(db, &edited, changed)?;
    let new = files.iter().filter(|file| file.id.is_none());
    let new: Vec<_> = new
        .map(|file| NewDesign {
            kind: file.kind,
            title: &file.title,
            contents: &file.contents,
        })
        .collect();
    if new.is_empty() {
        return Ok(image);
    }
    let db = Database::open(&image)?;
    Ok(create_design(&db, &new, &Locale::us(), changed)?.0)
}

fn is_same(a: &Classes, b: &Classes) -> bool {
    a.len() == b.len() && a.iter().all(|class| b.contains(class))
}

/// A folder for the time of the build.
struct Work(PathBuf);

impl Work {
    fn new(path: &Path) -> Result<Self, Box<dyn Error>> {
        std::fs::create_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self(path.canonicalize()?))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("{}: {e}", self.0.display());
        }
    }
}

/// Write the sources to a folder. Returns the names of those with classes.
fn stage(
    elements: &[Element],
    folder: &Path,
    edited: bool,
) -> Result<HashSet<String>, Box<dyn Error>> {
    let mut names = HashSet::new();
    let mut seen = HashSet::new();
    std::fs::create_dir(folder)?;
    for element in elements {
        let name = element.name();
        let normal = |c| matches!(c, Component::Normal(_));
        let title = &element.source.title;
        if title.is_empty()
            || title.contains([':', '\\', '\t', '\n'])
            || !Path::new(title).components().all(normal)
        {
            return Err(format!("the name of {name} cannot be used as a file name").into());
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("the database has two elements {name}").into());
        }
        let present = element.source.files.iter().map(|f| &f.1);
        let files: Vec<&Vec<u8>> = match &element.edited {
            Some(new) if edited => new.iter().collect(),
            _ => match &element.before {
                Some(before) if !edited => before.iter().collect(),
                _ => present.collect(),
            },
        };
        let path = folder.join(&name);
        std::fs::create_dir_all(path.parent().unwrap_or(folder))?;
        for (file, end) in files.iter().zip(["", "-config"]) {
            let mut path = path.clone().into_os_string();
            path.push(end);
            std::fs::write(path, file)?;
        }
        if element.is_compiled() {
            names.insert(name);
        }
    }
    Ok(names)
}

fn run(
    notes: &Path,
    plugins: &[PathBuf],
    work: &Path,
    version: Option<u16>,
    folders: &str,
) -> Result<(), Box<dyn Error>> {
    let java = notes.join("jvm/bin/java.exe");
    let shared = notes.join("framework/shared/eclipse/plugins");
    let mut jars = Vec::new();
    for folder in [&shared, &notes.join("jvm/lib/ext"), &notes.join("ndext")] {
        find_jars(folder, true, &mut jars)?;
    }
    let mut client = Vec::new();
    let folder = notes.join("framework/rcp/eclipse/plugins");
    find_jars(&folder, false, &mut client)?;
    client.retain(|jar| {
        let name = jar.file_name().unwrap_or_default().to_string_lossy();
        PLUGINS.iter().any(|p| name.starts_with(p))
    });
    let has_compiler = client
        .iter()
        .any(|jar| jar.to_string_lossy().contains(PLUGINS[0]));
    if !java.exists() || !has_compiler {
        let folder = notes.display();
        return Err(format!("{folder} has no Notes client with Java and its compiler").into());
    }
    jars.extend(client);
    for plugin in plugins {
        match is_plugin(plugin) {
            true => jars.push(plugin.clone()),
            false => find_unpacked(plugin, &mut jars)?,
        }
        find_jars(plugin, true, &mut jars)?;
    }
    let paths: Vec<String> = jars.iter().map(|j| text(j)).collect();

    std::fs::create_dir(work.join("program"))?;
    std::fs::write(work.join("program/XPagesBuild.java"), PROGRAM)?;
    std::fs::write(work.join("jars.txt"), paths.join("\n"))?;
    let jars = format!("-cp\n\"{}\"\n", paths.join(";"));
    let compiler = "org.eclipse.jdt.internal.compiler.batch.Main";
    let options = "-source 11 -target 11 -proc:none -nowarn -encoding UTF-8 -d program";
    let compile = format!(
        "{jars}{compiler}\n{options}\n-classpath\n\"{}\"\nprogram/XPagesBuild.java\n",
        paths.join(";")
    );
    start(&java, work, "compile.txt", &compile)?;
    let places: Vec<String> = std::iter::once(&shared)
        .chain(plugins)
        .map(|p| text(p))
        .collect();
    let version = match version {
        // The compiler does not know older ones any more.
        Some(version @ 0..=8) => format!("1.{}", version.max(8)),
        Some(version) => version.to_string(),
        None => "own".to_owned(),
    };
    // Without the library path, nothing starts Notes itself.
    let options = "-Djava.library.path=program\n-Duser.language=en\n-Djava.awt.headless=true";
    let build = format!(
        "{options}\n-cp\nprogram\nStart\n\"{}\"\njars.txt\n{version}\n{folders}\n",
        places.join(";")
    );
    start(&java, work, "build.txt", &build)
}

fn start(java: &Path, work: &Path, name: &str, args: &str) -> Result<(), Box<dyn Error>> {
    // The command line would be too long.
    std::fs::write(work.join(name), args)?;
    let done = Command::new(java)
        .arg(format!("@{name}"))
        .current_dir(work)
        .output()?;
    if !done.status.success() {
        let out = [done.stdout, done.stderr].concat();
        let out = String::from_utf8_lossy(&out);
        let end: Vec<&str> = out.lines().collect();
        let end = &end[end.len().saturating_sub(30)..];
        return Err(format!("the build failed:\n{}", end.join("\n")).into());
    }
    Ok(())
}

fn text(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    path.trim_start_matches("//?/").to_owned()
}

/// Whether it is a plugin itself, and not a folder with some.
fn is_plugin(path: &Path) -> bool {
    path.is_file() || path.join("META-INF/MANIFEST.MF").is_file()
}

/// Notes unpacks most plugins that are installed later on, so their classes are files.
fn find_unpacked(folder: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if folder.is_dir() {
        let entries = std::fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
        let paths = entries.into_iter().map(|e| e.path());
        let mut plugins: Vec<_> = paths.filter(|p| p.is_dir() && is_plugin(p)).collect();
        plugins.sort();
        found.append(&mut plugins);
    }
    Ok(())
}

fn find_jars(folder: &Path, below: bool, jars: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    let mut entries = std::fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            if below {
                find_jars(&path, below, jars)?;
            }
        } else if path.extension().is_some_and(|e| e == "jar") {
            jars.push(path);
        }
    }
    Ok(())
}

fn read(folder: &Path, names: HashSet<String>) -> Result<Outcome, Box<dyn Error>> {
    let mut outcome = Outcome::default();
    for line in std::fs::read_to_string(folder.join("result.txt"))?.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["class", source, path] if names.contains(source) => {
                let class = std::fs::read(folder.join("classes").join(path))?;
                let classes = outcome.classes.entry(source.to_owned()).or_default();
                classes.push((format!("WEB-INF/classes/{path}"), class));
            }
            ["error", source, line, message] => {
                let error = (source.to_owned(), line.parse()?, message.to_owned());
                outcome.errors.push(error);
            }
            ["language", source, path] => {
                let contents = std::fs::read(folder.join(path))?;
                let name = path.trim_start_matches("languages/").to_owned();
                outcome.languages.push((source.to_owned(), name, contents));
            }
            _ => return Err(format!("unexpected result of the build: {line}").into()),
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_plugins_that_are_unpacked() {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.with_file_name(format!("unpacked-{}", std::process::id()));
        for (path, is_plugin) in [("b_1", true), ("a_1", true), ("other", false)] {
            let path = folder.join(path).join("META-INF");
            std::fs::create_dir_all(&path).unwrap();
            if is_plugin {
                std::fs::write(path.join("MANIFEST.MF"), "").unwrap();
            }
        }
        std::fs::write(folder.join("a_1/inner.jar"), "").unwrap();
        let mut found = Vec::new();
        find_unpacked(&folder, &mut found).unwrap();
        find_jars(&folder, true, &mut found).unwrap();
        find_unpacked(&folder.join("missing"), &mut found).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let expected = ["a_1", "b_1", "a_1/inner.jar"].map(|p| folder.join(p));
        assert_eq!(found, expected);
    }

    fn element(title: &str, text: &str, class: &str) -> Element {
        let kind = match title.ends_with(".java") {
            true => DesignKind::Java,
            false => DesignKind::CustomControl,
        };
        let classes = match class {
            "" => Vec::new(),
            _ => vec![("WEB-INF/classes/A.class".to_owned(), class.into())],
        };
        let source = DesignSource {
            files: vec![(title.into(), text.into())],
            classes,
            ..DesignSource::empty(kind, title.into())
        };
        Element {
            id: 1,
            source,
            edited: None,
            before: None,
        }
    }

    #[test]
    fn marks_what_was_changed() {
        let before = vec![
            element("same.xsp", "a", "1"),
            element("edited.xsp", "a", "1"),
            element("built.xsp", "a", "1"),
            element("deleted.xsp", "a", "1"),
        ];
        let mut now = vec![
            element("same.xsp", "a", "1"),
            element("edited.xsp", "b", "1"),
            element("built.xsp", "a", "2"),
            element("New.java", "b", ""),
        ];
        mark_changes(&mut now, before);
        let text = |files: &Option<Vec<Vec<u8>>>| files.as_ref().map(|f| f.concat());
        let found = now
            .iter()
            .map(|e| (&e.source.title[..], text(&e.before), text(&e.edited)));
        let some = |text: &str| Some(text.as_bytes().to_vec());
        let expected = [
            ("same.xsp", None, None),
            ("edited.xsp", some("a"), some("b")),
            ("built.xsp", some("a"), some("a")),
            ("New.java", some(""), some("b")),
            ("deleted.xsp", None, some("")),
        ];
        assert_eq!(found.collect::<Vec<_>>(), expected);
        let deleted = now.iter().map(Element::is_deleted);
        assert_eq!(
            deleted.collect::<Vec<_>>(),
            [false, false, false, false, true]
        );
    }

    #[test]
    fn only_pages_and_java_have_classes() {
        let has = |title: &str| element(title, "", "").is_compiled();
        assert!(has("a.xsp") && has("org/A.java"));
        assert!(!has("a_de.properties"));
    }

    #[test]
    fn splits_the_language_off() {
        for (name, page, language) in [
            ("home", "home", ""),
            ("home_de", "home", "de"),
            ("my_page_pt_BR", "my_page", "pt_BR"),
            ("my_Page", "my_Page", ""),
            ("de", "de", ""),
            ("home_BR", "home_BR", ""),
        ] {
            assert_eq!(split_language(name), (page, language));
        }
    }

    #[test]
    fn names_texts_without_an_effect() {
        let edited = |mut element: Element| {
            element.edited = Some(element.present());
            element
        };
        let mut settings = element(
            LANGUAGES,
            "a=b\nxsp.localize=1\nxsp.supportedLocales=de, fr",
            "",
        );
        settings.source.kind = DesignKind::File;
        let mut elements = vec![
            element("a.xsp", "", "1"),
            edited(element("a.properties", "", "")),
            edited(element("a_fr.properties", "", "")),
            edited(element("a_it.properties", "", "")),
            edited(element("b_de.properties", "", "")),
            element("a_es.properties", "", ""),
        ];
        let notes = unused_languages(&elements);
        assert!(notes.len() == 4 && notes[0].ends_with("`xsp.localize=1`"));
        elements.push(settings);
        let notes = unused_languages(&elements);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("a_it.properties") && notes[0].ends_with("not have it"));
    }

    #[test]
    fn tells_the_version_of_a_class() {
        let class = |major| [b"\xCA\xFE\xBA\xBE\0\0\0".as_slice(), &[major]].concat();
        assert_eq!(version_of(&class(52)), Some(8));
        assert_eq!(version_of(&class(65)), Some(21));
        assert_eq!(version_of(&class(3)), None);
        assert_eq!(version_of(b"PK\x03\x04\0\0\0\x34"), None);
        assert_eq!(version_of(b"\xCA\xFE"), None);
    }
}

//! Compiles Java files, XPages and custom controls with an installed Notes client.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use nsf_core::{Database, DesignKind, DesignSource, ResolvedNote};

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

/// The settings of the compiler.
const SETTINGS: &str = ".settings/org.eclipse.jdt.core.prefs";

pub type Classes = Vec<(String, Vec<u8>)>;

/// An element of the design with its present contents and the new ones.
pub struct Element {
    pub id: u32,
    pub source: DesignSource,
    /// New contents of the files, if it was edited.
    pub edited: Option<Vec<Vec<u8>>>,
    /// What the files had when the classes were built, if `source` is newer already.
    pub before: Option<Vec<Vec<u8>>>,
}

/// The result of [`build`].
#[derive(Debug, Default)]
pub struct Built {
    /// The classes of all elements that have to be written.
    pub classes: Vec<(u32, Classes)>,
    /// What the user should know.
    pub notes: Vec<String>,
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

    fn is_compiled(&self) -> bool {
        self.folder() != "files"
    }
}

/// All elements that are necessary to compile the design.
pub fn elements(
    db: &Database,
    notes: &[ResolvedNote],
    edits: &HashMap<u32, Vec<Vec<u8>>>,
) -> Vec<Element> {
    let live = |n: &&ResolvedNote| !n.header.is_likely_deletion_stub() && !n.in_trash;
    let mut elements = Vec::new();
    for note in notes.iter().filter(live) {
        let Some(source) = db.design_source(note) else {
            continue;
        };
        let kinds = [
            DesignKind::XPage,
            DesignKind::CustomControl,
            DesignKind::Java,
        ];
        let settings = ["WEB-INF/", ".settings/"];
        let is_setting =
            source.kind == DesignKind::File && settings.iter().any(|s| source.title.starts_with(s));
        if kinds.contains(&source.kind) || is_setting {
            let id = note.rrv_identifier;
            let edited = edits.get(&id).cloned();
            elements.push(Element {
                id,
                source,
                edited,
                before: None,
            });
        }
    }
    elements
}

#[derive(Default)]
struct Outcome {
    /// For each source, its classes.
    classes: HashMap<String, Classes>,
    /// Source, line and message.
    errors: Vec<(String, u32, String)>,
}

/// Compile the design as it is in the database and as it was edited, in the new
/// directory `work`. Has the classes of all elements that have to be written: those
/// that were edited and those whose classes change with them.
///
/// An installed Notes client is necessary. Code of the application can run.
pub fn build(
    elements: &[Element],
    notes: &Path,
    plugins: &[PathBuf],
    work: &Path,
) -> Result<Built, Box<dyn Error>> {
    // A server can have an older version of Java than the Notes client.
    let has_settings = elements
        .iter()
        .any(|e| e.source.title.eq_ignore_ascii_case(SETTINGS));
    let stored = elements.iter().flat_map(|e| &e.source.classes);
    let version = stored.filter_map(|(_, class)| version_of(class)).max();
    let version = version.filter(|_| !has_settings);
    let work = Work::new(work)?;
    let before = stage(elements, &work.0.join("before"), false)?;
    let after = stage(elements, &work.0.join("after"), true)?;
    run(notes, plugins, &work.0, version)?;
    let before = read(&work.0.join("before"), before)?;
    let after = read(&work.0.join("after"), after)?;
    decide(elements, &before, &after)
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
    before: &Outcome,
    after: &Outcome,
) -> Result<Built, Box<dyn Error>> {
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
    for element in elements.iter().filter(|e| e.is_compiled()) {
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
        } else if old.is_some_and(|old| !is_same(old, stored)) {
            stale.push(name);
        }
    }
    let note =
        format!("without the edits, {same} of {all} classes are built as they are in the database");
    built.notes.push(note);
    // With another compiler, all differ, and that says nothing about an element.
    if stale.len() <= 10 && same > 0 {
        for name in stale {
            let note = format!("its classes are not those of its present source, stay: {name}");
            built.notes.push(note);
        }
    }
    Ok(built)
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
    for folder in plugins {
        find_unpacked(folder, &mut jars)?;
        find_jars(folder, true, &mut jars)?;
    }
    let paths: Vec<String> = jars.iter().map(|j| text(j)).collect();

    std::fs::create_dir(work.join("program"))?;
    std::fs::write(work.join("program/XPagesBuild.java"), PROGRAM)?;
    std::fs::write(work.join("jars.txt"), paths.join("\n"))?;
    let class_path = |more: &str| format!("-cp\n\"{more};{}\"\n", paths.join(";"));
    let jars = class_path("program");
    let compiler = "org.eclipse.jdt.internal.compiler.batch.Main";
    let options = "-source 11 -target 11 -proc:none -nowarn -encoding UTF-8 -d program";
    let compile = format!(
        "{jars}{compiler}\n{options}\n-classpath\n\"{}\"\nprogram/XPagesBuild.java\n",
        paths.join(";")
    );
    start(&java, work, "compile.txt", &compile)?;
    let folders: Vec<String> = std::iter::once(&shared)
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
        "{options}\n{jars}XPagesBuild\n\"{}\"\njars.txt\n{version}\nbefore\nafter\n",
        folders.join(";")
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

/// Notes unpacks most plugins that are installed later on, so their classes are files.
fn find_unpacked(folder: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if folder.is_dir() {
        let entries = std::fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
        let paths = entries.into_iter().map(|e| e.path());
        let mut plugins: Vec<_> = paths
            .filter(|p| p.join("META-INF/MANIFEST.MF").is_file())
            .collect();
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

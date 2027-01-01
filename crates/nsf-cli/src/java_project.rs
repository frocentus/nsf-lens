//! `nsf-lens java-project`: the Java files of a database as a project that editors
//! with the Java tools of Eclipse understand, such as Visual Studio Code.
//!
//! The files have the paths that they have in the design. `.nsf-lens/project.json`
//! says from which database they are, and what they had there. So nothing that was
//! edited is lost, neither in the directory nor in the database.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use nsf_core::{Database, DesignKind, DesignSource, ResolvedNote};
use nsf_writer::build::{self, Built};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::attachments::{self, printable};
use crate::design::{directory, element_files, FilePaths};
use crate::plugins::{places, tags, Classes, Needs, Plugin, Plugins};

/// The files of this program in a project.
const OWN: &str = ".nsf-lens";
const STATE: &str = "project.json";
/// The sources of which the database has old classes, as they were then.
const BEFORE: &str = "before";
const LIBRARIES: &str = "plugins";
const SETTINGS: &str = ".settings/org.eclipse.jdt.core.prefs";
const CONTAINER: &str = "org.eclipse.jdt.launching.JRE_CONTAINER";
const TYPE: &str = "org.eclipse.jdt.internal.debug.ui.launcher.StandardVMType";

/// What is known about a project.
#[derive(Debug, Default)]
struct State {
    database: PathBuf,
    from: Vec<PathBuf>,
    /// The check values of the contents in the database.
    files: BTreeMap<String, String>,
}

impl State {
    fn read(folder: &Path) -> Result<Option<Self>, String> {
        let path = folder.join(OWN).join(STATE);
        let wrong = |e: String| format!("cannot read {}: {e}", path.display());
        let data = match std::fs::read(&path) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(wrong(e.to_string())),
        };
        let value: Value = serde_json::from_slice(&data).map_err(|e| wrong(e.to_string()))?;
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let database = text(&value["database"]).ok_or_else(|| wrong("no database".into()))?;
        let from = value["from"].as_array().into_iter().flatten();
        let files = value["files"].as_object().into_iter().flatten();
        Ok(Some(Self {
            database: database.into(),
            from: from.filter_map(text).map(PathBuf::from).collect(),
            files: files
                // Nobody should be able to name files of others here.
                .filter(|(path, _)| is_inside(path))
                .filter_map(|(path, sum)| Some((path.clone(), text(sum)?)))
                .collect(),
        }))
    }

    fn write(&self, folder: &Path) -> Result<(), String> {
        let from: Vec<_> = self.from.iter().map(|p| shown(p)).collect();
        let value = json!({ "database": shown(&self.database), "from": from, "files": self.files });
        let data = serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?;
        put(&folder.join(OWN).join(STATE), &data)
    }
}

/// What was done, for the user.
#[derive(Debug, Default)]
pub struct Summary {
    pub sources: usize,
    pub libraries: usize,
    /// What does not fit, or has to be decided by the user.
    pub notes: Vec<String>,
}

fn is_inside(path: &str) -> bool {
    let is_known = ["java/", "files/"].iter().any(|f| path.starts_with(f));
    let is_plain = |part: &str| !part.is_empty() && part != ".." && !part.contains(['\\', ':']);
    is_known && path.split('/').all(is_plain)
}

fn sum(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

/// A path as other programs expect it, without the prefix of Windows for long ones.
fn shown(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.trim_start_matches(r"\\?\").replace('\\', "/")
}

fn full(path: &Path) -> Result<PathBuf, String> {
    let full = path.canonicalize();
    full.map_err(|e| format!("cannot use {}: {e}", path.display()))
}

/// Writes a file if it has other contents. Programs can have opened the old one.
fn put(path: &Path, data: &[u8]) -> Result<(), String> {
    if std::fs::read(path).is_ok_and(|old| old == data) {
        return Ok(());
    }
    let error = |e| format!("cannot write {}: {e}", path.display());
    std::fs::create_dir_all(path.parent().unwrap_or(path)).map_err(error)?;
    std::fs::write(path, data).map_err(error)
}

/// The same path as in `nsf-lens design`, with the contents.
type Files = Vec<(String, Vec<u8>)>;

/// The files that a project needs. A name cannot lead out of the directory.
fn files_of(db: &Database, elements: &[(ResolvedNote, DesignSource)]) -> Files {
    let mut paths = FilePaths::default();
    let mut found = Vec::new();
    for (note, element) in elements {
        let kind = directory(element.kind);
        for (names, data) in element_files(db, note, element, &mut Vec::new()) {
            let path = format!("{kind}/{}", paths.next(kind, &names).join("/"));
            let is_archive = path.starts_with("files/WEB-INF/lib/") && path.ends_with(".jar");
            let is_source = path.ends_with(".java");
            if matches!(element.kind, DesignKind::Java | DesignKind::File)
                && (is_archive || is_source)
            {
                found.push((path, data));
            }
        }
    }
    found
}

/// Creates a project, or brings an existing one up to date.
pub fn create(database: &Path, folder: &Path, from: &[PathBuf]) -> Result<Summary, String> {
    let database = full(database)?;
    let old = State::read(folder)?;
    let mut state = match old {
        Some(state) if shown(&state.database) == shown(&database) => state,
        Some(state) => {
            let (folder, other) = (folder.display(), shown(&state.database));
            return Err(format!(
                "{folder} is the project of another database, {other}"
            ));
        }
        None => {
            attachments::prepare_target(folder)?;
            State::default()
        }
    };
    if !from.is_empty() {
        state.from = from.iter().map(|p| full(p)).collect::<Result<_, _>>()?;
    }
    if state.from.is_empty() {
        return Err("with --from, name a Notes client or an update site".into());
    }
    state.database = database;
    let plugins = Plugins::read(&state.from)?;
    let bytes = std::fs::read(&state.database)
        .map_err(|e| format!("cannot read {}: {e}", shown(&state.database)))?;
    let db = Database::open(&bytes).map_err(|e| e.to_string())?;
    let elements = crate::design::elements(&db)?;
    let files = files_of(&db, &elements);
    let mut summary = Summary::default();
    update(folder, &files, &mut state, &mut summary.notes)?;
    // Before anything else can fail, so that no file is without its check value.
    state.write(folder)?;

    let elements: Vec<_> = elements.into_iter().map(|e| e.1).collect();
    let entries = tags_of(&elements);
    let sources = source_folders(&entries, &files);
    summary.sources = files.iter().filter(|f| f.0.ends_with(".java")).count();
    let machine = plugins.machine.as_deref().and_then(version_of);
    let mut class_path = String::new();
    for source in &sources {
        class_path += &format!(
            "\t<classpathentry kind=\"src\" path=\"{}\"/>\n",
            escaped(source)
        );
    }
    let container = match machine {
        Some(version) => format!("{CONTAINER}/{TYPE}/{}", environment(version)),
        None => CONTAINER.to_owned(),
    };
    class_path += &format!("\t<classpathentry kind=\"con\" path=\"{container}\"/>\n");
    // Java tools refuse a class path that names something twice. The database comes first.
    let mut named = BTreeSet::new();
    let mut add = |path: &str, rules: &str| {
        if named.insert(path.to_lowercase()) {
            class_path += &library(path, rules);
        }
    };
    for (path, _) in files.iter().filter(|f| f.0.ends_with(".jar")) {
        add(path, "");
    }
    for (name, values) in &entries {
        let get = |name: &str| values.get(name).map_or("", String::as_str);
        let path = Path::new(get("path"));
        if *name != "classpathentry" || get("kind") != "lib" || !path.is_absolute() {
            continue;
        }
        if path.exists() {
            add(&shown(path), "");
        } else {
            let note = format!("the class path of the database has {}", get("path"));
            summary.notes.push(format!("{note}, which is not there"));
        }
    }
    let seen = plugins.needed_by(&Needs::of(&elements));
    let missing = seen.missing.iter().map(|m| format!("not found: {m}"));
    summary.notes.extend(missing);
    let optional = seen.optional.iter();
    summary
        .notes
        .extend(optional.map(|m| format!("not found, but optional: {m}")));
    let mut unpacked = BTreeSet::new();
    for plugin in &seen.plugins {
        let rules = rules(&plugins, plugin);
        let mut missed = Vec::new();
        for classes in plugin.classes(&mut missed) {
            let path = match classes {
                Classes::Path(path) => shown(&path),
                Classes::Data(name, data) => {
                    let name = attachments::safe_path(&[name]).concat();
                    put(&folder.join(OWN).join(LIBRARIES).join(&name), &data)?;
                    let path = format!("{OWN}/{LIBRARIES}/{name}");
                    unpacked.insert(name);
                    path
                }
            };
            add(&path, &rules);
        }
    }
    summary.libraries = named.len();
    remove_others(&folder.join(OWN).join(LIBRARIES), &unpacked);
    let class_path = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<classpath>\n{class_path}\
         \t<classpathentry kind=\"output\" path=\"bin\"/>\n</classpath>\n"
    );
    put(&folder.join(".classpath"), class_path.as_bytes())?;
    write_settings(folder, &elements, &plugins, machine)?;
    Ok(summary)
}

/// Brings the files up to date. What was edited in the directory stays.
fn update(
    folder: &Path,
    files: &Files,
    state: &mut State,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    let mut old = std::mem::take(&mut state.files);
    for (path, data) in files {
        let target = folder.join(path);
        let (new, known) = (sum(data), old.remove(path));
        let present = std::fs::read(&target).ok().map(|data| sum(&data));
        let is_edited = present.is_some() && present != known && present.as_ref() != Some(&new);
        if !is_edited {
            put(&target, data)?;
            state.files.insert(path.clone(), new);
            continue;
        }
        notes.push(match known == Some(new) {
            true => format!("{path} was edited here, and is not in the database yet"),
            false => format!("{path} was edited here and in the database, and stays as it is here"),
        });
        // Whoever saves it is asked, as the database has something else.
        state.files.insert(path.clone(), known.unwrap_or_default());
    }
    for (path, known) in old {
        let target = folder.join(&path);
        match std::fs::read(&target) {
            Ok(data) if sum(&data) == known => {
                std::fs::remove_file(&target).map_err(|e| format!("{path}: {e}"))?;
                notes.push(format!(
                    "{path} was removed, as it is not in the database any more"
                ));
            }
            Ok(_) => {
                notes.push(format!(
                    "{path} was edited here, but is not in the database any more"
                ));
            }
            Err(_) => {}
        }
    }
    Ok(())
}

/// Removes archives of this program that a former class path had.
fn remove_others(folder: &Path, used: &BTreeSet<String>) {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".jar") && !used.contains(&name) {
            // It may be open. Then it is still there the next time.
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

type Tags = Vec<(String, HashMap<String, String>)>;

/// The elements in the file `.classpath` of the database.
fn tags_of(elements: &[DesignSource]) -> Tags {
    let text = crate::plugins::file(elements, ".classpath").unwrap_or_default();
    let tags = tags(&text).into_iter();
    tags.map(|(name, values)| (name.to_owned(), values))
        .collect()
}

/// The directories with packages: the one of Designer for Java files, and those that
/// the class path of the database names.
fn source_folders(entries: &Tags, files: &Files) -> Vec<String> {
    let mut folders = vec!["java".to_owned()];
    for (name, values) in entries {
        let is_source = name == "classpathentry" && values.get("kind").is_some_and(|k| k == "src");
        let path = values.get("path").filter(|_| is_source);
        if let Some(path) = path.and_then(|p| p.strip_prefix("WebContent/")) {
            folders.push(format!("files/{}", path.trim_end_matches('/')));
        }
    }
    let has_source = |folder: &String| {
        let mut sources = files.iter().filter(|f| f.0.ends_with(".java"));
        sources.any(|f| {
            f.0.strip_prefix(folder.as_str())
                .is_some_and(|f| f.starts_with('/'))
        })
    };
    folders.retain(has_source);
    folders.dedup();
    folders
}

fn escaped(text: &str) -> String {
    let marks = [
        ("&", "&amp;"),
        ("<", "&lt;"),
        (">", "&gt;"),
        ("\"", "&quot;"),
    ];
    let replace = |text: String, (from, to): &(&str, &str)| text.replace(from, to);
    marks.iter().fold(text.to_owned(), replace)
}

fn library(path: &str, rules: &str) -> String {
    let path = escaped(path);
    match rules {
        "" => format!("\t<classpathentry kind=\"lib\" path=\"{path}\"/>\n"),
        _ => format!(
            "\t<classpathentry kind=\"lib\" path=\"{path}\">\n\t\t<accessrules>\n{rules}\
             \t\t</accessrules>\n\t</classpathentry>\n"
        ),
    }
}

/// Which packages can be used, as in Designer.
fn rules(plugins: &Plugins, plugin: &Plugin) -> String {
    let rule = |kind: &str, pattern: &str| {
        let pattern = escaped(pattern);
        format!("\t\t\t<accessrule kind=\"{kind}\" pattern=\"{pattern}\"/>\n")
    };
    let exports = plugins.exports(plugin).into_iter().map(|export| {
        let kind = if export.is_internal {
            "discouraged"
        } else {
            "accessible"
        };
        rule(kind, &format!("{}/*", export.package.replace('.', "/")))
    });
    exports.collect::<String>() + &rule("nonaccessible", "**/*")
}

/// The version of a Java virtual machine, such as 21.
fn version_of(machine: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(machine.join("release")).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("JAVA_VERSION="))?;
    let version = line.trim().trim_matches('"');
    let version = version.strip_prefix("1.").unwrap_or(version);
    version.split(['.', '_', '-']).next()?.parse().ok()
}

/// The version as the compiler calls it.
fn compliance(version: u32) -> String {
    match version {
        0..=8 => format!("1.{version}"),
        _ => version.to_string(),
    }
}

fn environment(version: u32) -> String {
    format!("JavaSE-{}", compliance(version))
}

/// The settings of the compiler are those of the database. What is there stays.
fn write_settings(
    folder: &Path,
    elements: &[DesignSource],
    plugins: &Plugins,
    machine: Option<u32>,
) -> Result<(), String> {
    let put_new = |name: &str, data: &[u8]| match folder.join(name).exists() {
        true => Ok(()),
        false => put(&folder.join(name), data),
    };
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let project = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<projectDescription>\n\t<name>{}</name>\n\
         \t<buildSpec>\n\t\t<buildCommand>\n\t\t\t<name>org.eclipse.jdt.core.javabuilder</name>\n\
         \t\t</buildCommand>\n\t</buildSpec>\n\t<natures>\n\
         \t\t<nature>org.eclipse.jdt.core.javanature</nature>\n\t</natures>\n\
         </projectDescription>\n",
        escaped(&name)
    );
    put_new(".project", project.as_bytes())?;
    let prefs = crate::plugins::file(elements, SETTINGS).unwrap_or_else(|| {
        // As in the build of this program.
        let version = machine.map(compliance);
        let names = ["codegen.targetPlatform", "compliance", "source"];
        let line = |v: &String| names.map(|n| format!("org.eclipse.jdt.core.compiler.{n}={v}\n"));
        let lines = version.as_ref().map(line).unwrap_or_default();
        format!("eclipse.preferences.version=1\n{}", lines.concat())
    });
    put_new(SETTINGS, prefs.as_bytes())?;
    let encoding = ".settings/org.eclipse.core.resources.prefs";
    if let Some(text) = crate::plugins::file(elements, encoding) {
        put_new(encoding, text.as_bytes())?;
    }
    let mut settings = json!({
        "files.exclude": { "bin": true, OWN: true },
        "java.import.gradle.enabled": false,
        "java.import.maven.enabled": false,
    });
    if let (Some(path), Some(version)) = (&plugins.machine, machine) {
        let machine = json!({ "name": environment(version), "path": shown(path) });
        settings["java.configuration.runtimes"] = json!([machine]);
    }
    let settings = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    put_new(".vscode/settings.json", &settings)
}

/// The project of a directory, for its build.
pub struct Project {
    folder: PathBuf,
    pub database: PathBuf,
    from: Vec<PathBuf>,
    before: BTreeMap<String, Vec<u8>>,
}

impl Project {
    pub fn open(folder: &Path) -> Result<Self, String> {
        let state = State::read(folder)?;
        let state = state.ok_or_else(|| {
            let folder = folder.display();
            format!("{folder} is no project of nsf-lens; create one with java-project")
        })?;
        let mut before = BTreeMap::new();
        read_below(&folder.join(OWN).join(BEFORE), "", &mut before)?;
        Ok(Self {
            folder: full(folder)?,
            database: state.database,
            from: state.from,
            before,
        })
    }

    /// Whether the database has newer sources than classes.
    pub fn is_open(&self) -> bool {
        !self.before.is_empty()
    }

    /// Compiles the sources in the database that were written since the last build.
    pub fn build(&self, db: &Database) -> Result<(Built, Vec<build::Element>), String> {
        let client = self.from.iter().find(|f| f.join("jvm/bin").is_dir());
        let client = client.ok_or("the project has no Notes client, which the build needs")?;
        let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
        let mut elements = build::elements(db, &notes, &HashMap::new());
        let mut left: BTreeSet<&String> = self.before.keys().collect();
        for element in &mut elements {
            let Some((name, before)) = self.before.get_key_value(&element.name()) else {
                continue;
            };
            if element.source.kind != DesignKind::Java {
                continue;
            }
            left.remove(name);
            let files = element.source.files.iter().map(|f| f.1.clone());
            element.edited = Some(files.collect());
            element.before = Some(vec![before.clone()]);
        }
        if let Some(name) = left.first() {
            let name = printable(name);
            return Err(format!(
                "{name} cannot be built here, as only files in java/ have their classes with \
                 them; build the database in Designer"
            ));
        }
        let mut folders = vec![self.folder.join(OWN).join(LIBRARIES)];
        // The build finds those that came with the client itself.
        let own = client.join("framework");
        let sites = self.from.iter().filter(|f| f.is_dir());
        folders.extend(
            sites
                .flat_map(|f| places(f))
                .filter(|f| !f.starts_with(&own)),
        );
        folders.retain(|f| f.is_dir());
        let work = self
            .folder
            .join(OWN)
            .join(format!("build-{}", std::process::id()));
        let built = build::build(&elements, client, &folders, &work);
        Ok((built.map_err(|e| e.to_string())?, elements))
    }

    /// The classes in the database are those of the sources now.
    pub fn built(&self) -> Result<(), String> {
        for path in self.before.keys() {
            let path = self.folder.join(OWN).join(BEFORE).join(path);
            std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(())
    }
}

fn read_below(
    folder: &Path,
    above: &str,
    found: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let error = |e: std::io::Error| format!("cannot read {}: {e}", folder.display());
    if !folder.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(folder).map_err(error)? {
        let path = entry.map_err(error)?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = format!("{above}{name}");
        match path.is_dir() {
            true => read_below(&path, &format!("{name}/"), found)?,
            false => {
                found.insert(name, std::fs::read(&path).map_err(error)?);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.with_file_name(format!("java-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir(&folder).unwrap();
        folder
    }

    fn file(path: &str, data: &str) -> (String, Vec<u8>) {
        (path.to_owned(), data.into())
    }

    #[test]
    fn what_was_edited_stays() {
        let folder = folder("update");
        let mut state = State::default();
        let names = ["same", "here", "there", "both", "gone", "gone-edited"];
        let path = |name: &str| format!("java/{name}.java");
        let first: Files = names.iter().map(|n| file(&path(n), "1")).collect();
        update(&folder, &first, &mut state, &mut Vec::new()).unwrap();
        state.write(&folder).unwrap();
        for name in ["here", "both", "gone-edited"] {
            std::fs::write(folder.join(path(name)), "mine").unwrap();
        }
        let mut state = State {
            files: state.files,
            ..State::default()
        };
        let second = [("same", "1"), ("here", "1"), ("there", "2"), ("both", "2")];
        let second: Files = second.iter().map(|(n, d)| file(&path(n), d)).collect();
        let mut notes = Vec::new();
        update(&folder, &second, &mut state, &mut notes).unwrap();
        let read = |name: &str| std::fs::read_to_string(folder.join(path(name))).ok();
        let now = names.map(|n| read(n).unwrap_or_default());
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(now, ["1", "mine", "2", "mine", "", "mine"]);
        let known = |name: &str| state.files.get(&path(name)).cloned();
        assert_eq!(known("there"), Some(sum(b"2")));
        // The next one who saves it is asked.
        assert_eq!(known("both"), Some(sum(b"1")));
        assert_eq!(known("gone"), None);
        assert_eq!(
            notes,
            [
                "java/here.java was edited here, and is not in the database yet",
                "java/both.java was edited here and in the database, and stays as it is here",
                "java/gone-edited.java was edited here, but is not in the database any more",
                "java/gone.java was removed, as it is not in the database any more",
            ]
        );
    }

    #[test]
    fn names_stay_in_the_project() {
        for path in [
            "../a",
            "java/../../a",
            "java/C:/a",
            "java//a",
            "java/a\\..\\b",
            ".project",
        ] {
            assert!(!is_inside(path), "{path}");
        }
        assert!(is_inside("java/org/A.java") && is_inside("files/WEB-INF/src/A.java"));
    }

    #[test]
    fn finds_the_folders_with_packages() {
        let text = r#"<classpath><classpathentry kind="src" path="Local"/>
            <classpathentry kind="src" path="WebContent/WEB-INF/src"/>
            <classpathentry kind="src" path="WebContent/WEB-INF/none"/></classpath>"#;
        let entries = tags(text)
            .into_iter()
            .map(|(n, v)| (n.to_owned(), v))
            .collect();
        let files = vec![
            file("java/A.java", ""),
            file("files/WEB-INF/src/B.java", ""),
        ];
        assert_eq!(
            source_folders(&entries, &files),
            ["java", "files/WEB-INF/src"]
        );
        assert_eq!(
            source_folders(&entries, &files[1..].to_vec()),
            ["files/WEB-INF/src"]
        );
    }

    #[test]
    fn knows_versions_of_java() {
        let folder = folder("version");
        let mut versions = Vec::new();
        for version in ["21.0.10", "1.8.0_402", "17"] {
            let text = format!("IMPLEMENTOR=\"x\"\nJAVA_VERSION=\"{version}\"\n");
            std::fs::write(folder.join("release"), text).unwrap();
            versions.push(environment(version_of(&folder).unwrap()));
        }
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(versions, ["JavaSE-21", "JavaSE-1.8", "JavaSE-17"]);
    }
}

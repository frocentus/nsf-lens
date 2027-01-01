//! `nsf-lens build`: compiles the XPages, custom controls and Java files that were edited
//! in a working copy, and everything whose classes change with them.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use nsf_core::Database;
use nsf_writer::build::{self, Built, Element};

use crate::attachments::safe_path;
use crate::plugins::{Classes, Needs, Plugin, Plugins};

/// What the build needs to know besides the database.
#[derive(Default)]
pub struct Request<'a> {
    /// The Notes client that compiles, and other places with plugins.
    pub from: &'a [PathBuf],
    /// The database as it was when its classes were built. Without it, everything is
    /// compiled.
    pub original: Option<&'a Database>,
    /// What single files had at the last build. New ones had nothing.
    pub before: BTreeMap<String, Vec<u8>>,
}

/// The new classes with the elements, or nothing if the classes are up to date.
pub fn build(
    db: &Database,
    request: &Request<'_>,
) -> Result<Option<(Built, Vec<Element>)>, String> {
    let client = request.from.iter().find(|f| f.join("jvm/bin").is_dir());
    let client = client.ok_or(
        "the build needs a Notes client: name its program directory with --from, together with \
         other places with plugins",
    )?;
    let elements_of = |db: &Database| -> Result<Vec<Element>, String> {
        let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
        Ok(build::elements(db, &notes, &HashMap::new()))
    };
    let mut elements = elements_of(db)?;
    let files_of = |element: &Element| -> Vec<Vec<u8>> {
        element.source.files.iter().map(|f| f.1.clone()).collect()
    };
    if let Some(original) = request.original {
        build::mark_changes(&mut elements, elements_of(original)?);
    }
    for element in elements.iter_mut().filter(|e| e.edited.is_none()) {
        if let Some(before) = request.before.get(&element.name()) {
            element.edited = Some(files_of(element));
            let before = Some(before.clone()).filter(|b| !b.is_empty());
            element.before = Some(before.into_iter().collect());
        } else if request.original.is_none() && element.is_compiled() {
            element.edited = Some(files_of(element));
        }
    }
    if elements.iter().all(|e| e.edited.is_none()) {
        return Ok(None);
    }
    let work = Work::new()?;
    let sources: Vec<_> = crate::design::elements(db)?
        .into_iter()
        .map(|e| e.1)
        .collect();
    let plugins = Plugins::read(request.from)?;
    let plugins = others(&plugins, &Needs::of(&sources), client, &work.0)?;
    let built = build::build(&elements, client, &plugins, &work.0.join("build"));
    Ok(Some((built.map_err(|e| e.to_string())?, elements)))
}

/// The plugins that the application uses, and the newest version of each other one that did
/// not come with the client. Those in archives and databases are unpacked.
fn others(
    plugins: &Plugins,
    needs: &Needs,
    client: &Path,
    work: &Path,
) -> Result<Vec<PathBuf>, String> {
    let is_below = |plugin: &Plugin, folder: &str| {
        let folder = client.join(folder);
        plugin.path().is_some_and(|path| path.starts_with(folder))
    };
    let needed = plugins.needed_by(needs).plugins;
    let more = plugins.newest().filter(|p| {
        let is_known = needed.iter().any(|n| n.name == p.name);
        !is_known && !is_below(p, "framework")
    });
    let folder = work.join("plugins");
    let mut found = Vec::new();
    // The build finds the shared ones on its own.
    let all = needed.iter().copied().chain(more);
    for plugin in all.filter(|p| !is_below(p, "framework/shared")) {
        found.extend(plugin.path().map(Path::to_owned));
        // What is left out here, the build of Designer does not see either.
        for classes in plugin.contents_and_classes() {
            match classes {
                Classes::Path(path) => found.push(path),
                Classes::Data(name, data) => {
                    let path = folder.join(safe_path(&[name]).concat());
                    let error = |e| format!("cannot write {}: {e}", path.display());
                    std::fs::create_dir_all(&folder).map_err(error)?;
                    std::fs::write(&path, data).map_err(error)?;
                    found.push(path);
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|path| seen.insert(path.clone()));
    Ok(found)
}

/// Writes the plugins of update sites into a directory, for other programs.
pub fn unpack(plugins: &Plugins, folder: &Path) -> Result<usize, String> {
    let mut count = 0;
    for plugin in plugins.newest() {
        let Some((name, data)) = plugin.archive() else {
            continue;
        };
        let path = folder.join(safe_path(&[name]).concat());
        std::fs::write(&path, data).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        count += 1;
    }
    Ok(count)
}

/// A directory for the time of the build.
struct Work(PathBuf);

impl Work {
    fn new() -> Result<Self, String> {
        // The language server and tests can build several databases at once.
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nsf-lens-build-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("{}: {e}", self.0.display());
        }
    }
}

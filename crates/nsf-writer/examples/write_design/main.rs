//! Writes edited design files into a copy of a database: images, style sheets,
//! themes, other files, XPages, custom controls and Java files from a folder that
//! `nsf-lens design` has written. In the text files of forms, pages, views and
//! similar elements, the formulas and scripts can be edited, for views
//! also those of the selection and the columns. Views can get other columns. In
//! forms, the lines and fields can be changed, added and removed. Script libraries
//! and agents can be edited as well, and what starts an agent. Changed LotusScript is compiled. What the compiler here
//! does not know is named, and Notes has to compile it, which `sign_design` does with
//! `compile=new`.
//!
//! `write_design <source.nsf> <new.nsf> <folder> [<option>]... [<file>]...`
//!
//! - `by=<user>`: who changed or created the elements.
//! - `classes=keep`: write XPages, custom controls and Java files with the classes
//!   that they have, to build them later on.
//! - `build=<Notes folder>`: compile them with this installed Notes client.
//! - `new=add`: create elements for new files: images, style sheets, themes, other
//!   files, XPages, custom controls, Java files, script libraries (`.lss`, `.js`, `.jss`) and agents (`.lss`,
//!   `.formula`, or `.txt` with simple actions), forms, subforms, pages, views, folders,
//!   shared columns and fields, framesets, outlines, the help documents and the database
//!   script. The user starts new agents in the menu if a file `.txt` with the
//!   same name does not say something else.
//! - `includes=<folder>`: files for `%INCLUDE` in LotusScript, such as the program
//!   folder of Notes; can be given several times.
//! - `missing=delete`: delete the elements whose files are missing.
//! - `plugins=<folder>`: a folder with more plugins for the build, or a single plugin; can
//!   be given several times.
//!
//! Without files, all that were edited since the export are written. Nothing is
//! written if one of them cannot be, or if the element was changed in the
//! database in the meantime. Files that are given by name, such as
//! `style-sheets/main.css`, replace the element in any case; with `build=`, their
//! classes are compiled even if the source is the same. Texts of another version of
//! `nsf-lens` are refused if they do not show the same as those of this one. The source database is only
//! read and an existing output file is never overwritten. Mistakes in the syntax of
//! JavaScript are shown, but the file is written.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use nsf_core::{
    CodeLanguage, Database, DesignKind, DesignSource, Locale, ResolvedNote, TEXT_FORMAT,
};
use nsf_writer::build;
use nsf_writer::edit::now;
use nsf_writer::{
    add_events, change_actions, change_agents, change_form_options, change_forms, change_framesets,
    change_heads, change_item_codes, change_outlines, change_properties, change_styles,
    change_tables, check_file_javascript, compile_scripts, create_design, delete_design,
    design_text_changes, has_other_tables, record_author, reencode_nibble_layer, replace_code,
    replace_compiled_source, replace_design_codes, replace_design_files, replace_element_file,
    replace_view_formulas, views_with_shared_column, ColumnPlace, CompiledSource, IncludeFolders,
    NewDesign, NewKind, RefusedScript, TextChanges,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Folders with the files that can be written.
const FOLDERS: [&str; 7] = [
    "files",
    "images",
    "style-sheets",
    "themes",
    "xpages",
    "custom-controls",
    "java",
];
/// Those that are a text with several formulas and scripts.
const TEXTS: [&str; 12] = [
    "forms",
    "subforms",
    "pages",
    "framesets",
    "outlines",
    "shared-fields",
    "shared-actions",
    "views",
    "folders",
    "shared-columns",
    "database",
    "help",
];
/// Those that have columns.
const VIEWS: [&str; 3] = ["views", "folders", "shared-columns"];
/// Those that are a single file with code.
const CODES: [&str; 2] = ["agents", "script-libraries"];
/// Agents can have two files: their code and their options.
const AGENTS: &str = "agents";
/// Has two files as well: its LotusScript and its formulas.
const DATABASE_SCRIPT: &str = "database-script";
/// Those with compiled classes.
const COMPILED: [&str; 3] = ["xpages", "custom-controls", "java"];

/// An element of the index.
struct Entry {
    /// Each file with its hash.
    files: Vec<(String, String)>,
    folder: String,
    title: String,
    unid: String,
    /// Whether another version of the program wrote texts that can show less.
    has_other_format: bool,
}

/// What to do with the classes of edited sources.
enum Mode {
    Refuse,
    Keep,
    Build(PathBuf),
}

struct Options {
    user: Option<String>,
    mode: Mode,
    plugins: Vec<PathBuf>,
    includes: Vec<PathBuf>,
    /// Whether new files become new elements.
    add: bool,
    /// Whether elements without their files are deleted.
    delete: bool,
}

/// A file that becomes an element.
struct Added {
    kind: NewKind,
    title: String,
    contents: Vec<u8>,
    /// The properties of a custom control, if there is a file with them.
    config: Option<Vec<u8>>,
}

impl Added {
    fn is_compiled(&self) -> bool {
        matches!(
            self.kind,
            NewKind::XPage | NewKind::CustomControl | NewKind::Java
        )
    }
}

/// An element with its new contents.
struct Change {
    id: u32,
    source: DesignSource,
    /// Empty for those that are a text, except when its tables get other rows or columns.
    files: Vec<Vec<u8>>,
    /// For a text.
    changes: TextChanges,
    /// Which file of the element it is, for those that are written on their own.
    number: usize,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut options = Options {
        user: None,
        mode: Mode::Refuse,
        plugins: Vec::new(),
        includes: Vec::new(),
        add: false,
        delete: false,
    };
    let mut args = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.split_once('=') {
            Some(("by", user)) => options.user = Some(user.to_owned()),
            Some(("classes", "keep")) => options.mode = Mode::Keep,
            Some(("new", "add")) => options.add = true,
            Some(("missing", "delete")) => options.delete = true,
            Some(("build", folder)) => options.mode = Mode::Build(folder.into()),
            Some(("includes", folder)) if Path::new(folder).is_dir() => {
                options.includes.push(folder.into());
            }
            Some(("includes", folder)) => return Err(format!("there is no folder {folder}").into()),
            Some(("plugins", folder)) => options.plugins.push(folder.into()),
            _ => args.push(arg),
        }
    }
    let [source, output, folder, names @ ..] = &args[..] else {
        return Err(
            "usage: write_design <source> <new file> <folder> [by=<user>] \
             [classes=keep | build=<Notes folder>] [plugins=<folder>]... \
             [includes=<folder>]... [new=add] [missing=delete] [<file>]..."
                .into(),
        );
    };
    let folder = Path::new(folder);
    let names: Vec<String> = names.iter().map(|n| n.replace('\\', "/")).collect();
    let entries = read_index(folder)?;
    let known: HashSet<&str> = (entries.iter())
        .flat_map(|e| e.files.iter().map(|f| &f.0[..]))
        .collect();
    let mut files = Vec::new();
    let folders = FOLDERS.into_iter().chain(TEXTS).chain(CODES);
    for kind in folders.chain([DATABASE_SCRIPT]) {
        new_files(folder, kind, &known, &mut files)?;
    }
    for name in &names {
        if !known.contains(name.as_str()) && !(options.add && files.contains(name)) {
            return Err(format!("index.json has no file '{name}'").into());
        }
    }
    if Path::new(output).exists() {
        return Err(format!("{output} exists already").into());
    }
    let db = Database::open(&std::fs::read(source)?)?;
    let notes = db.enumerate_notes()?.notes;

    let mut changes = Vec::new();
    let mut deleted = Vec::new();
    let mut refused = 0;
    for entry in &entries {
        let is_missing = |f: &(String, String)| {
            let is_meant = names.is_empty() || names.contains(&f.0);
            is_meant && !folder.join(&f.0).exists()
        };
        if options.delete && !entry.files.is_empty() && entry.files.iter().all(is_missing) {
            match to_delete(&db, &notes, entry) {
                Ok(id) => deleted.push(id),
                Err(reason) => {
                    eprintln!("{}: {reason}", entry.files[0].0);
                    refused += 1;
                }
            }
            continue;
        }
        let edited = match &entry.folder[..] {
            AGENTS => edited_agent(&db, &notes, folder, entry, &names),
            DATABASE_SCRIPT => edited_script(&db, &notes, folder, entry, &names),
            _ => edited(&db, &notes, folder, entry, &names, &options.mode)
                .map(|change| change.into_iter().collect()),
        };
        match edited {
            Ok(edited) => {
                if !edited.is_empty() {
                    entry.files.iter().for_each(|f| show_mistakes(folder, &f.0));
                }
                changes.extend(edited);
            }
            Err(reason) => {
                eprintln!("{reason}");
                refused += 1;
            }
        }
    }
    let mut added = Vec::new();
    for file in &files {
        if !options.add {
            println!("is new, new=add would create it: {file}");
        } else if names.is_empty() || names.contains(file) {
            let page = file.strip_suffix("-config").map(str::to_owned);
            if page.is_some_and(|page| files.contains(&page)) {
                // It is added with its custom control.
                continue;
            }
            match NewKind::of_file(file) {
                Some((kind, title)) => {
                    show_mistakes(folder, file);
                    let config = folder.join(format!("{file}-config"));
                    let has_config = kind == NewKind::CustomControl && config.exists();
                    let new = Added {
                        kind,
                        title,
                        contents: std::fs::read(folder.join(file))?,
                        config: has_config.then(|| std::fs::read(config)).transpose()?,
                    };
                    if new.is_compiled() && matches!(options.mode, Mode::Refuse) {
                        eprintln!("{file}: {NEEDS_MODE}");
                        refused += 1;
                    }
                    added.push(new);
                }
                None => {
                    eprintln!("such an element cannot be created: {file}");
                    refused += 1;
                }
            }
        }
    }
    if refused > 0 {
        return Err(
            format!("{refused} element(s) cannot be written, so nothing was written").into(),
        );
    }
    if changes.is_empty() && added.is_empty() && deleted.is_empty() {
        println!("nothing to write");
        return Ok(());
    }

    let image = write(&db, &notes, changes, &deleted, &added, &options, output)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("written to {output}");
    Ok(())
}

/// Shows mistakes in JavaScript, which do not keep the file from being written.
fn show_mistakes(folder: &Path, file: &str) {
    let text = std::fs::read_to_string(folder.join(file)).unwrap_or_default();
    for mistake in check_file_javascript(file, &text) {
        let (line, column) = (mistake.line + 1, mistake.start + 1);
        eprintln!("warning: {file}:{line}:{column}: {}", mistake.message);
    }
}

fn write(
    db: &Database,
    notes: &[ResolvedNote],
    changes: Vec<Change>,
    deleted: &[u32],
    added: &[Added],
    options: &Options,
    output: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    // The build needs new sources and settings, so these are created first. All others keep
    // their note IDs.
    let is_source = |a: &&Added| {
        let texts = [NewKind::XPageTexts, NewKind::CustomControlTexts];
        a.is_compiled() || a.kind == NewKind::File || texts.contains(&a.kind)
    };
    let (new_sources, added): (Vec<&Added>, Vec<&Added>) = added.iter().partition(is_source);
    let (mut base, mut new_ids) = (None, Vec::new());
    if !new_sources.is_empty() {
        let (image, ids) = create(reencode_nibble_layer(db, None)?, &new_sources, options)?;
        base = Some(Database::open(&image)?);
        new_ids = ids;
    }
    let base = base.as_ref().unwrap_or(db);
    let base_notes = match new_ids.is_empty() {
        true => notes.to_vec(),
        false => base.enumerate_notes()?.notes,
    };
    let is_compiled = |c: &Change| COMPILED.contains(&folder_of(c.source.kind));
    let mut classes: HashMap<u32, build::Classes> = HashMap::new();
    let mut files: HashMap<u32, Vec<Vec<u8>>> = HashMap::new();
    let mut codes: Vec<Change> = Vec::new();
    let mut sources: Vec<Change> = Vec::new();
    let mut simple: Vec<Change> = Vec::new();
    let (texts, changes): (Vec<_>, Vec<_>) = changes.into_iter().partition(|c| c.files.is_empty());
    let is_text = |c: &Change| {
        let folder = folder_of(c.source.kind);
        TEXTS.contains(&folder) || folder == DATABASE_SCRIPT
    };
    let (reshaped, changes): (Vec<_>, Vec<_>) = changes.into_iter().partition(is_text);
    for change in changes {
        if CODES.contains(&folder_of(change.source.kind)) {
            codes.push(change);
            continue;
        }
        if is_compiled(&change) {
            classes.insert(change.id, change.source.classes.clone());
        }
        files.insert(change.id, change.files.clone());
        match is_compiled(&change) {
            true => sources.push(change),
            false => simple.push(change),
        }
    }
    let mut languages = Vec::new();
    if let Mode::Build(client) = &options.mode {
        let mut elements = build::elements(base, &base_notes, &files);
        for element in &mut elements {
            if new_ids.contains(&element.id) {
                let files = element.source.files.iter().map(|f| f.1.clone());
                element.edited = Some(files.collect());
                element.before = Some(Vec::new());
            } else if deleted.contains(&element.id) {
                element.edited = Some(Vec::new());
            }
        }
        let work = PathBuf::from(format!("{output}.build"));
        let built = build::build(&elements, client, &options.plugins, &work)?;
        if let Some((same, all)) = built.same {
            println!(
                "without the edits, {same} of {all} classes are built as they are in the database"
            );
        }
        for note in built.notes {
            println!("{note}");
        }
        for file in &built.languages {
            let what = if file.id.is_none() { "new" } else { "changed" };
            println!("{} ({what} texts of its page)", file.title);
        }
        languages = built.languages;
        for (id, new) in built.classes {
            if classes.insert(id, new).is_none() {
                let element = elements.iter().find(|e| e.id == id);
                let source = element.ok_or("unknown element")?.source.clone();
                if !new_ids.contains(&id) {
                    println!("{id:X} {} (only its classes change)", source.title);
                }
                let files = source.files.iter().map(|f| f.1.clone()).collect();
                sources.push(Change {
                    id,
                    source,
                    files,
                    changes: TextChanges::default(),
                    number: 0,
                });
            }
        }
    }

    let compiled: Vec<(u32, CompiledSource<'_>)> = sources
        .iter()
        .map(|c| {
            let new = CompiledSource {
                source: &c.files[0],
                config: c.files.get(1).map(|f| &f[..]),
                classes: &classes[&c.id],
            };
            (c.id, new)
        })
        .collect();
    let mut image = replace_compiled_source(base, &compiled, now()?)?;
    if !languages.is_empty() {
        image = build::write_languages(&Database::open(&image)?, &languages, now()?)?;
    }
    let new: Vec<(u32, &[u8])> = simple.iter().map(|c| (c.id, &c.files[0][..])).collect();
    if !new.is_empty() {
        image = replace_design_files(&Database::open(&image)?, &new, now()?)?;
    }
    if !codes.is_empty() {
        let mut new = Vec::new();
        for change in &codes {
            let text = std::str::from_utf8(&change.files[0])?;
            new.push((change.id, text.trim_start_matches('\u{FEFF}')));
        }
        image = replace_code(&Database::open(&image)?, &new, &Locale::us(), now()?)?;
        if codes.iter().any(|c| c.source.kind == DesignKind::Agent) {
            println!("agents only run after they were signed again");
        }
    }
    // Views can use new shared columns, forms new shared fields, and both new shared actions.
    // A column of a view can also open a new view, which can open another new one.
    let opened = texts.iter().flat_map(|c| c.changes.view.opened_views());
    let opened: HashSet<&str> = opened.collect();
    let is_view = |a: &Added| matches!(a.kind, NewKind::View | NewKind::Folder);
    let is_opened = added.iter().any(|a| is_view(a) && has_name(a, &opened));
    let is_first = |a: &&Added| {
        use NewKind::*;
        matches!(a.kind, SharedColumn | SharedField | SharedActions) || is_opened && is_view(a)
    };
    let (first, added): (Vec<&Added>, Vec<&Added>) = added.iter().copied().partition(is_first);
    if !first.is_empty() {
        image = create(image, &first, options)?.0;
    }
    if texts.iter().any(|c| !c.changes.view.is_empty()) {
        let new: Vec<_> = (texts.iter().map(|c| (c.id, c.changes.view.clone()))).collect();
        let before = Database::open(&image)?;
        image = replace_view_formulas(&before, &new, &Locale::us(), now()?)?;
        report_names(&before, &Database::open(&image)?, &texts)?;
    }
    if texts.iter().any(|c| !c.changes.codes.is_empty()) {
        let new: Vec<_> = (texts.iter().map(|c| (c.id, c.changes.codes.clone()))).collect();
        image = replace_design_codes(&Database::open(&image)?, &new, &Locale::us(), now()?)?;
    }
    if texts.iter().any(|c| !c.changes.form.is_empty()) {
        let new: Vec<_> = (texts.iter().map(|c| (c.id, c.changes.form.clone()))).collect();
        image = change_forms(&Database::open(&image)?, &new, &Locale::us(), now()?)?;
        for change in &texts {
            for note in change.changes.form.notes() {
                println!("{}: {note}", change.source.title);
            }
        }
    }
    let styles = texts.iter();
    let styles = styles.filter_map(|c| Some((c.id, c.changes.styles.clone()?)));
    let styles: Vec<_> = styles.collect();
    if let Some(new) = change_styles(&Database::open(&image)?, &styles, &Locale::us(), now()?)? {
        image = new;
    }
    let tables = texts.iter().map(|c| (c.id, c.changes.tables.clone()));
    let tables: Vec<_> = tables.collect();
    if let Some(new) = change_tables(&Database::open(&image)?, &tables, now()?)? {
        image = new;
    }
    if texts.iter().any(|c| !c.changes.options.is_empty()) {
        let new: Vec<_> = (texts.iter().map(|c| (c.id, c.changes.options.clone()))).collect();
        image = change_form_options(&Database::open(&image)?, &new, &Locale::us(), now()?)?;
    }
    // Before the actions: a shared action can only be removed when nothing uses it any more.
    if !deleted.is_empty() {
        image = delete_design(&Database::open(&image)?, deleted, now()?)?;
        println!("{} element(s) deleted", deleted.len());
    }
    let actions = texts.iter();
    let actions = actions.filter_map(|c| Some((c.id, c.changes.actions.clone()?)));
    let actions: Vec<_> = actions.collect();
    if !actions.is_empty() {
        image = change_actions(&Database::open(&image)?, &actions, &Locale::us(), now()?)?;
    }
    if texts.iter().any(|c| !c.changes.events.is_empty()) {
        let new: Vec<_> = (texts.iter().map(|c| (c.id, c.changes.events.clone()))).collect();
        image = add_events(&Database::open(&image)?, &new, now()?)?;
    }
    if texts.iter().any(|c| !c.changes.items.is_empty()) {
        let new: Vec<_> = (texts.iter().map(|c| (c.id, c.changes.items.clone()))).collect();
        image = change_item_codes(&Database::open(&image)?, &new, &Locale::us(), now()?)?;
    }
    let frames = texts.iter();
    let frames = frames.filter_map(|c| Some((c.id, c.changes.frames.clone()?)));
    let frames: Vec<_> = frames.collect();
    if !frames.is_empty() {
        image = change_framesets(&Database::open(&image)?, &frames, &Locale::us(), now()?)?;
    }
    let entries = texts.iter();
    let entries = entries.filter_map(|c| Some((c.id, c.changes.entries.clone()?)));
    let entries: Vec<_> = entries.collect();
    if !entries.is_empty() {
        image = change_outlines(&Database::open(&image)?, &entries, &Locale::us(), now()?)?;
    }
    let agents = texts.iter();
    let agents = agents.filter_map(|c| Some((c.id, c.changes.agent.clone()?)));
    let agents: Vec<_> = agents.collect();
    if !agents.is_empty() {
        image = change_agents(&Database::open(&image)?, &agents, &Locale::us(), now()?)?;
        if !codes.iter().any(|c| c.source.kind == DesignKind::Agent) {
            println!("agents only run after they were signed again");
        }
    }
    let heads = texts.iter();
    let heads = heads.filter_map(|c| Some((c.id, c.changes.head.clone()?)));
    let heads: Vec<_> = heads.collect();
    if !heads.is_empty() {
        let (new, notes) = change_heads(&Database::open(&image)?, &heads, now()?)?;
        for (id, note) in notes {
            let change = texts.iter().find(|c| c.id == id);
            println!("{}: {note}", change.map_or("", |c| &c.source.title));
        }
        image = new;
    }
    for text in texts.iter().filter_map(|c| c.changes.properties.as_ref()) {
        let (new, notes) = change_properties(&Database::open(&image)?, text, now()?)?;
        for note in notes {
            println!("Properties: {note}");
        }
        image = new.unwrap_or(image);
    }
    // Other rows and columns take several steps.
    for change in &reshaped {
        let db = Database::open(&image)?;
        let new = replace_element_file(
            &db,
            change.id,
            change.number,
            &change.files[0],
            &Locale::us(),
            now()?,
        )?;
        for note in new.notes {
            println!("{}: {note}", change.source.title);
        }
        image = new.bytes.unwrap_or(image);
    }
    // An element can have several changes, such as the code and the options of an agent.
    let all = sources.iter().chain(&simple).chain(&codes);
    let all: BTreeSet<u32> = all.chain(&texts).chain(&reshaped).map(|c| c.id).collect();
    if let Some(user) = &options.user {
        for &id in &all {
            image = record_author(&Database::open(&image)?, id, user, Some(db))?;
        }
    }
    let changed = all.iter().filter(|id| !new_ids.contains(id)).count();
    println!("{changed} element(s) changed");
    if !added.is_empty() {
        image = create(image, &added, options)?.0;
    }
    let includes = IncludeFolders::new(options.includes.clone());
    let include = |name: &str| includes.read(name);
    let scripts = compile_scripts(&Database::open(&image)?, db, &include, now()?)?;
    if !scripts.compiled.is_empty() {
        println!("LotusScript compiled: {}", scripts.compiled.join(", "));
    }
    for script in &scripts.refused {
        println!("not compiled: {script}");
    }
    let is_missing = |r: &RefusedScript| r.message.contains("for %INCLUDE is missing");
    if scripts.refused.iter().any(is_missing) {
        println!("includes=<folder> names a folder with files for %INCLUDE");
    }
    if !scripts.refused.is_empty() {
        println!("Notes has to compile this LotusScript, for instance by sign_design compile=new");
    }
    image = scripts.bytes.unwrap_or(image);
    if matches!(options.mode, Mode::Keep) {
        if !sources.is_empty() {
            println!("the classes are still the old ones: build them with `nsf-lens build` or in Designer");
        }
        if new_sources.iter().any(|a| a.is_compiled()) {
            println!(
                "new XPages and Java files have no classes yet: build them with `nsf-lens build` or in Designer"
            );
        }
    }
    Ok(image)
}

/// Whether the new element has one of these names as its title or alias.
fn has_name(element: &Added, names: &HashSet<&str>) -> bool {
    let text = String::from_utf8_lossy(&element.contents);
    let head = text.lines().take_while(|l| !l.starts_with("----"));
    let given = head.filter_map(|l| l.strip_prefix("title:").or(l.strip_prefix("alias:")));
    names.contains(&element.title[..]) || given.map(str::trim).any(|name| names.contains(name))
}

/// Add new elements to a database.
fn create(
    image: Vec<u8>,
    added: &[&Added],
    options: &Options,
) -> Result<(Vec<u8>, Vec<u32>), Box<dyn std::error::Error>> {
    // The options of an agent whose code is new, too, and the same for the database script.
    let is_code = |a: &Added| {
        matches!(
            a.kind,
            NewKind::LotusScriptAgent | NewKind::FormulaAgent | NewKind::DatabaseScript
        )
    };
    let is_second = |a: &Added| matches!(a.kind, NewKind::SimpleAgent | NewKind::DatabaseFormulas);
    let of_code = |a: &&Added| {
        let same = |c: &&Added| is_code(c) && c.title.eq_ignore_ascii_case(&a.title);
        is_second(a) && added.iter().any(same)
    };
    let (texts, added): (Vec<&Added>, Vec<&Added>) = added.iter().copied().partition(of_code);
    let new: Vec<_> = (added.iter())
        .map(|a| NewDesign {
            kind: a.kind,
            title: &a.title,
            contents: &a.contents,
        })
        .collect();
    let (mut image, ids) = create_design(&Database::open(&image)?, &new, &Locale::us(), now()?)?;
    for (&id, element) in ids.iter().zip(added) {
        if let Some(config) = &element.config {
            let new = CompiledSource {
                source: &element.contents,
                config: Some(config),
                classes: &[],
            };
            image = replace_compiled_source(&Database::open(&image)?, &[(id, new)], now()?)?;
        }
        let same = |t: &&&Added| is_code(element) && t.title.eq_ignore_ascii_case(&element.title);
        if let Some(text) = texts.iter().find(same) {
            // The code is the first file.
            let before = Database::open(&image)?;
            let new = replace_element_file(&before, id, 1, &text.contents, &Locale::us(), now()?)?;
            image = new.bytes.unwrap_or(image);
        }
        if let Some(user) = &options.user {
            // The source does not have this element.
            image = record_author(&Database::open(&image)?, id, user, None)?;
        }
        println!("{id:X} {} is new", element.title);
    }
    Ok((image, ids))
}

/// Name the columns that are new or gone, and those that got another name with
/// their new formula.
fn report_names(
    before: &Database,
    after: &Database,
    views: &[Change],
) -> Result<(), Box<dyn std::error::Error>> {
    let columns = |db: &Database, id: u32| -> nsf_core::Result<Vec<String>> {
        let notes = db.enumerate_notes()?.notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id && !n.in_trash);
        let design = note.map(|n| db.view_design(n)).transpose()?.flatten();
        Ok(design.map_or(Vec::new(), |d| {
            d.columns.into_iter().map(|c| c.name).collect()
        }))
    };
    let formula = |db: &Database, id: u32, column: usize| -> nsf_core::Result<Option<String>> {
        let notes = db.enumerate_notes()?.notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id && !n.in_trash);
        let design = note.map(|n| db.view_design(n)).transpose()?.flatten();
        let formula = design.and_then(|d| d.columns.get(column)?.formula());
        Ok(formula.transpose()?.map(|f| f.source(&Locale::us())))
    };
    let title_of = |id: u32| -> nsf_core::Result<Option<String>> {
        let notes = before.enumerate_notes()?.notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id && !n.in_trash);
        let source = note.and_then(|n| before.design_source(n));
        Ok(source.map(|s| s.title))
    };
    let mut changed: Vec<(u32, String)> = Vec::new();
    for view in views.iter().filter(|v| !v.changes.view.is_empty()) {
        changed.push((view.id, view.source.title.clone()));
        let has_formula = !view.changes.view.columns.is_empty();
        // The views that use a shared column are changed as well.
        for usage in views_with_shared_column(before, view.id)? {
            if usage.formula_only && !has_formula {
                continue;
            }
            let (id, column) = (usage.note_id, usage.column);
            let title = title_of(id)?.unwrap_or_default();
            let same = formula(before, id, column)? == formula(before, view.id, 0)?;
            let note = if same {
                ""
            } else {
                ", which had another formula"
            };
            println!("also changed: column {} of {title}{note}", column + 1);
            if !changed.iter().any(|c| c.0 == id) {
                changed.push((id, title));
            }
        }
    }
    for (id, title) in changed {
        let (old, new) = (columns(before, id)?, columns(after, id)?);
        let view = views.iter().find(|v| v.id == id);
        let order = view.and_then(|v| v.changes.view.order.clone());
        let order = order.unwrap_or_else(|| (0..old.len()).map(ColumnPlace::Present).collect());
        for (i, (place, new)) in order.iter().zip(&new).enumerate() {
            match place {
                ColumnPlace::Present(at) if old[*at] == *new => {}
                ColumnPlace::Present(at) => println!(
                    "{title}: the name of column {} is now {new}, it was '{}'",
                    i + 1,
                    old[*at]
                ),
                ColumnPlace::New(_) => println!("{title}: column {} is new: {new}", i + 1),
            }
        }
        for (at, name) in old.iter().enumerate() {
            if !order.contains(&ColumnPlace::Present(at)) {
                println!("{title}: the column {name} was removed");
            }
        }
    }
    Ok(())
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn read_index(folder: &Path) -> Result<Vec<Entry>, Box<dyn std::error::Error>> {
    let index: Value = serde_json::from_slice(&std::fs::read(folder.join("index.json"))?)?;
    let mut entries = Vec::new();
    for element in index.as_array().ok_or("index.json is no list")? {
        let text = |name: &str| element[name].as_str().unwrap_or_default().to_owned();
        let list = |name: &str| element[name].as_array().cloned().unwrap_or_default();
        let (names, hashes) = (list("files"), list("sha256"));
        if names.len() != hashes.len() {
            return Err("index.json is from an older version; export the design again".into());
        }
        let mut files = Vec::new();
        for (file, hash) in names.iter().zip(&hashes) {
            let file = file.as_str().unwrap_or_default();
            let normal = |c| matches!(c, Component::Normal(_));
            if file.is_empty() || !Path::new(file).components().all(normal) {
                return Err(format!("index.json has the wrong path '{file}'").into());
            }
            files.push((
                file.to_owned(),
                hash.as_str().unwrap_or_default().to_owned(),
            ));
        }
        entries.push(Entry {
            files,
            folder: text("kind"),
            title: text("title"),
            unid: text("unid"),
            has_other_format: element["text_format"].as_u64() != Some(TEXT_FORMAT.into()),
        });
    }
    Ok(entries)
}

fn folder_of(kind: DesignKind) -> &'static str {
    match kind {
        DesignKind::File => "files",
        DesignKind::Image => "images",
        DesignKind::StyleSheet => "style-sheets",
        DesignKind::Theme => "themes",
        DesignKind::XPage => "xpages",
        DesignKind::CustomControl => "custom-controls",
        DesignKind::Java => "java",
        DesignKind::View => "views",
        DesignKind::Folder => "folders",
        DesignKind::SharedColumn => "shared-columns",
        DesignKind::Form => "forms",
        DesignKind::Subform => "subforms",
        DesignKind::Page => "pages",
        DesignKind::Frameset => "framesets",
        DesignKind::Outline => "outlines",
        DesignKind::SharedField => "shared-fields",
        DesignKind::SharedActions => "shared-actions",
        DesignKind::Agent => "agents",
        DesignKind::ScriptLibrary => "script-libraries",
        DesignKind::Properties => "database",
        DesignKind::Help => "help",
        DesignKind::DatabaseScript => DATABASE_SCRIPT,
        _ => "",
    }
}

/// The note of an element whose files are missing.
fn to_delete(db: &Database, notes: &[ResolvedNote], entry: &Entry) -> Result<u32, String> {
    let (note, source) = find(db, notes, entry)?;
    entry.check(0, &first_file(db, note, &source)?, false)?;
    println!("{:X} {} is deleted", note.rrv_identifier, entry.files[0].0);
    Ok(note.rrv_identifier)
}

const CHANGED: &str = "the element was changed in the database after the export";
const NEEDS_MODE: &str = "has compiled classes; give classes=keep to build them later on, or \
     build=<Notes folder> to build them here";
const OTHER_FORMAT: &str = "another version of nsf-lens wrote this text, and it is no longer the same \
     as that of the database; export the design again and edit the new text, as all that the old one \
     does not show would be removed";

impl Entry {
    /// Whether a file can replace what the element has now. One that is named can
    /// also do so if the element was changed after the export.
    fn check(&self, at: usize, present: &[u8], is_named: bool) -> Result<(), &'static str> {
        let (file, old) = &self.files[at];
        if hash(present) == *old {
            return Ok(());
        }
        let is_text = file.ends_with(".txt") && !FOLDERS.contains(&self.folder.as_str());
        match self.has_other_format && is_text {
            true => Err(OTHER_FORMAT),
            false if is_named => Ok(()),
            false => Err(CHANGED),
        }
    }
}

/// The note of an element in the index.
fn find<'a>(
    db: &Database,
    notes: &'a [ResolvedNote],
    entry: &Entry,
) -> Result<(&'a ResolvedNote, DesignSource), &'static str> {
    let live = |n: &&ResolvedNote| !n.header.is_likely_deletion_stub() && !n.in_trash;
    let mut live = notes.iter().filter(live);
    let note = live.find(|n| n.header.unid_hex() == entry.unid);
    let note = note.ok_or("the database does not have the element")?;
    let source = db.design_source(note);
    let source = source.ok_or("the element is of another kind in the database")?;
    let kind = folder_of(source.kind);
    if (!kind.is_empty() && kind != entry.folder) || source.title != entry.title {
        return Err("the element has another name or kind in the database");
    }
    Ok((note, source))
}

/// The first file of an element, as the export writes it.
fn first_file(
    db: &Database,
    note: &ResolvedNote,
    source: &DesignSource,
) -> Result<Vec<u8>, String> {
    let kind = folder_of(source.kind);
    if let Some((_, data)) = source.files.first() {
        return Ok(data.clone());
    }
    if let Some(code) = own_script(source) {
        return Ok(code.into_bytes());
    }
    match &source.codes[..] {
        // The export writes the code with a line break at its end.
        [code] if CODES.contains(&kind) => Ok(format!("{}\n", code.source).into_bytes()),
        _ => {
            let design = match VIEWS.contains(&kind) {
                true => db.view_design(note).map_err(|e| e.to_string())?,
                false => None,
            };
            Ok(source.text(design.as_ref()).into_bytes())
        }
    }
}

fn is_code(entry: &Entry, file: &str) -> bool {
    let extensions = [".js", ".jss", ".formula", ".lss"];
    CODES.contains(&entry.folder.as_str()) && extensions.iter().any(|e| file.ends_with(e))
}

/// The new code and the new options of an agent.
fn edited_agent(
    db: &Database,
    notes: &[ResolvedNote],
    folder: &Path,
    entry: &Entry,
    names: &[String],
) -> Result<Vec<Change>, String> {
    let mut out = Vec::new();
    for (at, (file, old)) in entry.files.iter().enumerate() {
        let fail = |reason: &str| Err(format!("{file}: {reason}"));
        let is_named = names.contains(file);
        if !names.is_empty() && !is_named {
            continue;
        }
        let path = folder.join(file);
        if !path.exists() && !is_named {
            println!("is missing, the element stays: {file}");
            continue;
        }
        let new = std::fs::read(&path).map_err(|e| format!("{file}: {e}"))?;
        if !is_named && hash(&new) == *old {
            continue;
        }
        let (note, source) = find(db, notes, entry).map_err(|e| format!("{file}: {e}"))?;
        let id = note.rrv_identifier;
        let has_code = is_code(entry, &entry.files[0].0);
        let present = match (at, has_code, &source.codes[..]) {
            (0, true, [code]) => format!("{}\n", code.source),
            (0, false, codes) if codes.len() != 1 => source.text(None),
            (1, true, [_]) => source.text(None),
            _ => return fail("this file cannot be written yet"),
        };
        if let Err(reason) = entry.check(at, present.as_bytes(), is_named) {
            return fail(reason);
        }
        let Ok(text) = std::str::from_utf8(&new) else {
            return fail("is not in UTF-8");
        };
        let is_same = present.trim_end() == text.replace("\r\n", "\n").trim_end();
        let change = match (at == 0 && has_code, is_same) {
            (_, true) => None,
            (true, false) => Some(Change {
                id,
                source,
                files: vec![new],
                changes: TextChanges::default(),
                number: 0,
            }),
            (false, false) => {
                let text = text.trim_start_matches('\u{FEFF}');
                let changes = design_text_changes(&source, None, text);
                let changes = changes.map_err(|e| format!("{file}: {e}"))?;
                (!changes.is_empty()).then_some(Change {
                    id,
                    source,
                    files: Vec::new(),
                    changes,
                    number: 0,
                })
            }
        };
        match change {
            Some(change) => {
                println!("{id:X} {file}");
                out.push(change);
            }
            None => println!("has no changes that can be written: {file}"),
        }
    }
    Ok(out)
}

/// The file with the LotusScript of the database script.
fn own_script(source: &DesignSource) -> Option<String> {
    let mut codes = source.codes.iter();
    let code = codes.find(|c| c.language == CodeLanguage::LotusScript)?;
    (source.kind == DesignKind::DatabaseScript).then(|| format!("{}\n", code.source))
}

/// The new LotusScript and the new formulas of the database script.
fn edited_script(
    db: &Database,
    notes: &[ResolvedNote],
    folder: &Path,
    entry: &Entry,
    names: &[String],
) -> Result<Vec<Change>, String> {
    let mut out = Vec::new();
    for (number, (file, old)) in entry.files.iter().enumerate() {
        let fail = |reason: &str| Err(format!("{file}: {reason}"));
        let is_named = names.contains(file);
        let path = folder.join(file);
        if !names.is_empty() && !is_named {
            continue;
        }
        if !path.exists() && !is_named {
            println!("is missing, the element stays: {file}");
            continue;
        }
        let new = std::fs::read(&path).map_err(|e| format!("{file}: {e}"))?;
        if !is_named && hash(&new) == *old {
            continue;
        }
        let (note, source) = find(db, notes, entry).map_err(|e| format!("{file}: {e}"))?;
        let present = match own_script(&source) {
            Some(code) if number == 0 => code,
            _ => source.text(None),
        };
        if let Err(reason) = entry.check(number, present.as_bytes(), is_named) {
            return fail(reason);
        }
        let id = note.rrv_identifier;
        // Mistakes are found before anything is written.
        let time = now().map_err(|e| e.to_string())?;
        let result = replace_element_file(db, id, number, &new, &Locale::us(), time);
        if result.map_err(|e| format!("{file}: {e}"))?.bytes.is_none() {
            println!("has no changes that can be written: {file}");
            continue;
        }
        println!("{id:X} {file}");
        out.push(Change {
            id,
            source,
            files: vec![new],
            changes: TextChanges::default(),
            number,
        });
    }
    Ok(out)
}

/// The new contents of an element, or `None` if it stays as it is.
fn edited(
    db: &Database,
    notes: &[ResolvedNote],
    folder: &Path,
    entry: &Entry,
    names: &[String],
    mode: &Mode,
) -> Result<Option<Change>, String> {
    let compiled = COMPILED.contains(&entry.folder.as_str());
    let mut new: Vec<Option<Vec<u8>>> = Vec::new();
    let mut edited = None;
    for (file, old) in &entry.files {
        let named = names.contains(file);
        let path = folder.join(file);
        if !names.is_empty() && !named {
            new.push(None);
            continue;
        }
        if !path.exists() && !named {
            println!("is missing, the element stays: {file}");
            new.push(None);
            continue;
        }
        let data = std::fs::read(&path).map_err(|e| format!("{file}: {e}"))?;
        if !named && hash(&data) == *old {
            new.push(None);
            continue;
        }
        if compiled && file.ends_with(".class") {
            return Err(format!(
                "{file}: classes are only written with their source"
            ));
        }
        edited = Some(file);
        new.push(Some(data));
    }
    let Some(file) = edited else {
        return Ok(None);
    };
    let fail = |reason: &str| Err(format!("{file}: {reason}"));
    let is_text = TEXTS.contains(&entry.folder.as_str());
    let is_code = is_code(entry, file) && entry.files.len() == 1;
    if !is_text && !is_code && !FOLDERS.contains(&entry.folder.as_str()) {
        return fail(&format!("{} cannot be written yet", entry.folder));
    }

    let (note, source) = find(db, notes, entry).map_err(|e| format!("{file}: {e}"))?;
    if is_text {
        // Attached files come after the text.
        let [Some(new), others @ ..] = &new[..] else {
            return fail("only the text of this element can be written");
        };
        if others.iter().any(Option::is_some) {
            return fail("only the text of this element can be written");
        }
        let design = match VIEWS.contains(&entry.folder.as_str()) {
            true => db.view_design(note).map_err(|e| format!("{file}: {e}"))?,
            false => None,
        };
        let present = source.text(design.as_ref());
        if let Err(reason) = entry.check(0, present.as_bytes(), names.contains(file)) {
            return fail(reason);
        }
        let Ok(new) = std::str::from_utf8(new) else {
            return fail("is not in UTF-8");
        };
        let new = new.trim_start_matches('\u{FEFF}');
        let has_tables = has_other_tables(&source, new).map_err(|e| format!("{file}: {e}"))?;
        if has_tables {
            println!("{:X} {file}", note.rrv_identifier);
            return Ok(Some(Change {
                id: note.rrv_identifier,
                source,
                files: vec![new.as_bytes().to_vec()],
                changes: TextChanges::default(),
                number: 0,
            }));
        }
        let changes = design_text_changes(&source, design.as_ref(), new)
            .map_err(|e| format!("{file}: {e}"))?;
        if changes.is_empty() {
            println!("has no changes that can be written: {file}");
            return Ok(None);
        }
        let id = note.rrv_identifier;
        println!("{id:X} {file}");
        return Ok(Some(Change {
            id,
            source,
            files: Vec::new(),
            changes,
            number: 0,
        }));
    }
    let mut files = Vec::new();
    let mut changed = false;
    // The export writes the code with a line break at its end.
    let code = source.codes.first().map(|c| format!("{}\n", c.source));
    let code = code.filter(|_| is_code).map(String::into_bytes);
    let present: Vec<&[u8]> = match &code {
        Some(code) => vec![code],
        None => source.files.iter().map(|f| &f.1[..]).collect(),
    };
    for (i, present) in present.into_iter().enumerate() {
        let (file, old) = entry.files.get(i).ok_or("the index does not fit")?;
        match new.get_mut(i).and_then(Option::take) {
            Some(data) if data != present => {
                if !names.contains(file) && hash(present) != *old {
                    return fail(CHANGED);
                }
                println!("{:X} {file}", note.rrv_identifier);
                changed = true;
                files.push(data);
            }
            Some(_) if compiled && matches!(mode, Mode::Build(_)) => {
                // Named without an edit: only the classes are built.
                println!("{:X} {file}", note.rrv_identifier);
                changed = true;
                files.push(present.to_vec());
            }
            Some(_) => {
                println!("is in the database already: {file}");
                files.push(present.to_vec());
            }
            None => files.push(present.to_vec()),
        }
    }
    if !changed {
        return Ok(None);
    }
    if compiled && matches!(mode, Mode::Refuse) {
        return fail(NEEDS_MODE);
    }
    let id = note.rrv_identifier;
    Ok(Some(Change {
        id,
        source,
        files,
        changes: TextChanges::default(),
        number: 0,
    }))
}

/// The files that the index does not have.
fn new_files(
    folder: &Path,
    below: &str,
    known: &HashSet<&str>,
    out: &mut Vec<String>,
) -> std::io::Result<()> {
    let dir = folder.join(below);
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = format!("{below}/{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            new_files(folder, &path, known, out)?;
        } else if !known.contains(path.as_str()) && !path.ends_with(".class") {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_core::{FormulaDocument as _, Value as FieldContents};

    #[test]
    fn refuses_texts_of_another_format() {
        let entry = |folder: &str, file: &str, has_other_format| Entry {
            files: vec![(file.to_owned(), hash(b"old"))],
            folder: folder.to_owned(),
            title: String::new(),
            unid: String::new(),
            has_other_format,
        };
        let form = entry("forms", "forms/a.txt", false);
        assert_eq!(form.check(0, b"old", false), Ok(()));
        assert_eq!(form.check(0, b"new", false), Err(CHANGED));
        assert_eq!(form.check(0, b"new", true), Ok(()));
        // What both versions show in the same way can be written.
        let form = entry("forms", "forms/a.txt", true);
        assert_eq!(form.check(0, b"old", true), Ok(()));
        assert_eq!(form.check(0, b"new", false), Err(OTHER_FORMAT));
        assert_eq!(form.check(0, b"new", true), Err(OTHER_FORMAT));
        // These are not in the text format.
        for (folder, file) in [("files", "files/a.txt"), ("agents", "agents/a.lss")] {
            let entry = entry(folder, file, true);
            assert_eq!(entry.check(0, b"new", false), Err(CHANGED));
            assert_eq!(entry.check(0, b"new", true), Ok(()));
        }
    }

    const JANE: &str = "CN=Jane Doe/O=Acme";

    fn options_of_jane() -> Options {
        Options {
            user: Some(JANE.to_owned()),
            mode: Mode::Refuse,
            plugins: Vec::new(),
            includes: Vec::new(),
            add: true,
            delete: false,
        }
    }

    #[test]
    fn code_and_options_of_an_agent_are_one_change() {
        let start = now().unwrap();
        let empty = nsf_writer::create_database("Test", start).unwrap();
        let agent = NewDesign {
            kind: NewKind::FormulaAgent,
            title: "Mark",
            contents: b"@All",
        };
        let db = Database::open(&empty).unwrap();
        let (image, ids) = create_design(&db, &[agent], &Locale::us(), start).unwrap();

        let db = Database::open(&image).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == ids[0]).unwrap();
        let source = || db.design_source(note).unwrap();
        let text = source().text(None);
        let text = text.replacen("title: Mark\n", "title: Mark\ncomment: Marks all\n", 1);
        let change = |files, changes| Change {
            id: ids[0],
            source: source(),
            files,
            changes,
            number: 0,
        };
        let changes = design_text_changes(&source(), None, &text).unwrap();
        assert!(!changes.is_empty());
        let both = vec![
            change(vec![b"SELECT @True".to_vec()], TextChanges::default()),
            change(Vec::new(), changes),
        ];
        let image = write(&db, &notes, both, &[], &[], &options_of_jane(), "").unwrap();

        let new = Database::open(&image).unwrap();
        let notes = new.enumerate_notes().unwrap().notes;
        let changed = notes.iter().find(|n| n.rrv_identifier == ids[0]).unwrap();
        let source = new.design_source(changed).unwrap();
        assert_eq!(source.codes[0].source.trim_end(), "SELECT @True");
        assert!(source.text(None).contains("comment: Marks all"));
        let fields = new.formula_document(changed);
        assert_eq!(fields.item("$UpdatedBy"), Some(FieldContents::text(JANE)));
        // Only the time of the state before.
        let before = FieldContents::time(note.header.sequence_time);
        assert_eq!(fields.item("$Revisions"), Some(before));
    }

    #[test]
    fn new_elements_record_their_user() {
        let start = now().unwrap();
        let empty = nsf_writer::create_database("Test", start).unwrap();
        let add = |kind, title: &str, contents: &str| Added {
            kind,
            title: title.to_owned(),
            contents: contents.as_bytes().to_vec(),
            config: None,
        };
        let added = [
            add(NewKind::Form, "Contact", "title: Contact\n"),
            add(NewKind::StyleSheet, "main.css", "a {}"),
            // These two are one element.
            add(NewKind::FormulaAgent, "Mark", "@All"),
            add(
                NewKind::SimpleAgent,
                "Mark",
                "title: Mark\ncomment: Marks all\n",
            ),
            // It is compiled after the user was recorded.
            add(
                NewKind::LotusScriptAgent,
                "Hello",
                "Sub Initialize\n  Print 1\nEnd Sub\n",
            ),
            // This one comes before the others.
            add(
                NewKind::SharedField,
                "Name",
                "---- fields ----\nName: text, editable\n",
            ),
        ];
        let db = Database::open(&empty).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let image = write(&db, &notes, Vec::new(), &[], &added, &options_of_jane(), "").unwrap();

        let db = Database::open(&image).unwrap();
        let mut titles = Vec::new();
        for note in &db.enumerate_notes().unwrap().notes {
            let Some(source) = db.design_source(note) else {
                continue;
            };
            let fields = db.formula_document(note);
            let user = Some(FieldContents::text(JANE));
            assert_eq!(fields.item("$UpdatedBy"), user, "{}", source.title);
            // There was no change before.
            assert_eq!(fields.item("$Revisions"), None, "{}", source.title);
            titles.push(source.title);
        }
        titles.sort();
        assert_eq!(titles, ["Contact", "Hello", "Mark", "Name", "main.css"]);
    }
}

//! Signs design elements with the Notes ID of the user, in a copy of a database,
//! and compiles their LotusScript.
//!
//! `sign_design <source.nsf> <new.nsf> notes=<Notes folder> [<option>]... [<name>]...`
//!
//! - `ini=<file>`: the `notes.ini` of the client, if it is not in its folder.
//! - `elements=all`: also renew signatures that are valid.
//! - `compile=new`: first compile the LotusScript without compiled code.
//!   `compile=all`: compile every element with LotusScript.
//! - `ask=no`: sign without asking first.
//!
//! An installed Notes client signs, through its C API and with the ID that it uses
//! at the moment. If the ID has a password, Notes asks for it; this program neither
//! asks for the password nor accepts it. Without names, all elements that have no
//! signature are signed, and those that were changed after they were signed.
//! The source is only read and an existing output file is never overwritten.

#[cfg(windows)]
mod notes;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("sign_design needs Windows with an installed Notes client");
    std::process::exit(1);
}

#[cfg(windows)]
mod windows {
    use std::io::Write as _;
    use std::path::{Path, PathBuf};

    use nsf_core::{
        CodeLanguage, Database, DesignCode, DesignKind, NoteClass, NoteItem, ResolvedNote,
    };

    use super::notes::{Mode, Notes, OpenDatabase, Signature};

    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    /// The bit for the default form or view.
    const CLASS_DEFAULT: u16 = 0x8000;
    /// `$Flags` of the notes in which agents keep their data.
    const AGENT_DATA: char = 'X';
    const DELETED: u16 = 0x0001;

    struct Options {
        client: PathBuf,
        ini: PathBuf,
        all: bool,
        compile: Compile,
        ask: bool,
        names: Vec<String>,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Compile {
        No,
        New,
        All,
    }

    struct Element {
        id: u32,
        kind: String,
        /// Name and aliases.
        title: String,
        /// The mode in which Notes signs it.
        mode: Mode,
        has_script: bool,
        /// Its script cannot run yet.
        is_new: bool,
    }

    impl Element {
        fn name(&self) -> String {
            // The title of the icon has more lines with settings.
            let end = self.title.find(['|', '\n', '\r']);
            let title = &self.title[..end.unwrap_or(self.title.len())];
            format!("{} '{title}'", self.kind)
        }
    }

    pub fn main() -> Result<()> {
        let mut client = None;
        let mut ini = None;
        let mut all = false;
        let mut compile = Compile::No;
        let mut ask = true;
        let mut args = Vec::new();
        for arg in std::env::args().skip(1) {
            match arg.split_once('=') {
                Some(("notes", folder)) => client = Some(PathBuf::from(folder)),
                Some(("ini", file)) => ini = Some(PathBuf::from(file)),
                Some(("elements", "all")) => all = true,
                Some(("compile", "new")) => compile = Compile::New,
                Some(("compile", "all")) => compile = Compile::All,
                Some(("ask", "no")) => ask = false,
                _ => args.push(arg),
            }
        }
        let ([source, output, names @ ..], Some(client)) = (&args[..], client) else {
            return Err(
                "usage: sign_design <source> <new file> notes=<Notes folder> \
                        [ini=<notes.ini>] [elements=all] [compile=new|all] [ask=no] \
                        [<name>]..."
                    .into(),
            );
        };
        let options = Options {
            ini: ini.unwrap_or_else(|| client.join("notes.ini")),
            client,
            all,
            compile,
            ask,
            names: names.to_vec(),
        };
        if !options.ini.is_file() {
            let file = options.ini.display();
            return Err(format!("there is no file {file}; name it with ini=<notes.ini>").into());
        }

        let mut image = std::fs::read(source)?;
        // Older databases are signed as they are.
        let repaired = Database::open(&image).ok().and_then(|db| {
            let now = nsf_writer::edit::now().ok()?;
            nsf_writer::repair_imported_agents(&db, now).ok()?
        });
        if let Some((repaired, ids)) = repaired {
            println!("{} agent(s) from DXL repaired", ids.len());
            image = repaired;
        }
        let elements = elements(&Database::open(&image)?, &options.names)?;
        let output: PathBuf = std::env::current_dir()?.join(output).components().collect();
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)
            .map_err(|e| format!("{}: {e}", output.display()))?;
        let result = (file.write_all(&image).map_err(Into::into)).and_then(|()| {
            drop(file);
            sign(&output, elements, &options)
        });
        // An unfinished copy is of no use.
        if !matches!(result, Ok(true)) {
            std::fs::remove_file(&output)?;
        }
        result.map(|_| ())
    }

    /// Returns whether anything was signed.
    fn sign(output: &Path, elements: Vec<Element>, options: &Options) -> Result<bool> {
        let notes = Notes::start(&options.client, &options.ini)?;
        let user = notes.user()?;
        let db = notes.open(output)?;
        compile(&db, &elements, options.compile)?;
        let mut chosen = Vec::new();
        let mut unknown = 0;
        for element in elements {
            let signature = signature(&db, &element)?;
            let named = !options.names.is_empty();
            let (wanted, state) = match signature {
                Signature::None => (true, "not signed".to_owned()),
                Signature::Broken => (true, "changed after it was signed".to_owned()),
                Signature::Valid(signer) => (options.all || named, format!("signed by {signer}")),
                Signature::Unknown(reason) => {
                    unknown += usize::from(!options.all && !named);
                    (options.all || named, reason)
                }
            };
            if wanted {
                println!("{}: {state}", element.name());
                chosen.push(element);
            }
        }
        if unknown > 0 {
            println!("Notes cannot check the signatures of {unknown} other element(s); they stay");
        }
        if chosen.is_empty() {
            println!("there is nothing to sign");
            return Ok(false);
        }
        println!("A signature lets this code run with the rights of {user}.");
        if options.ask && !confirmed(&format!("Sign these {} element(s)?", chosen.len()))? {
            println!("nothing was signed");
            return Ok(false);
        }

        for element in &chosen {
            db.sign(element.id, element.mode)
                .map_err(|e| format!("{}: {e}", element.name()))?;
        }
        db.close()?;
        let db = notes.open(output)?;
        for element in &chosen {
            let state = signature(&db, element)?;
            if state != Signature::Valid(user.clone()) {
                let name = element.name();
                return Err(format!("the new signature of {name} is not valid: {state:?}").into());
            }
        }
        db.close()?;
        println!("{} element(s) signed: {}", chosen.len(), output.display());
        Ok(true)
    }

    fn compile(db: &OpenDatabase<'_>, elements: &[Element], wanted: Compile) -> Result<()> {
        let new = elements.iter().filter(|e| e.is_new);
        let mut left: Vec<&Element> = match wanted {
            Compile::No => {
                for element in new {
                    println!("{} is not compiled: use compile=new", element.name());
                }
                return Ok(());
            }
            Compile::New => new.collect(),
            Compile::All => elements.iter().filter(|e| e.has_script).collect(),
        };
        let count = left.len();
        // Libraries can use each other, so those that fail get another try.
        left.sort_by_key(|e| e.kind != "script library");
        while !left.is_empty() {
            let before = left.len();
            let mut errors = Vec::new();
            left.retain(|element| match db.compile(element.id) {
                Ok(()) => false,
                // As in the designer, the others are compiled.
                Err(e) if element.kind == "shared actions" => {
                    let name = element.name();
                    let e = e.to_string();
                    let errors: Vec<&str> = e.split("; ").collect();
                    println!(
                        "{name}: not compiled because of {} error(s), which is normal for \
                         scripts that use code of a form: {}",
                        errors.len(),
                        errors[..errors.len().min(5)].join("; ")
                    );
                    false
                }
                Err(e) => {
                    errors.push(format!("{}: {e}", element.name()));
                    true
                }
            });
            if left.len() == before {
                for error in errors {
                    eprintln!("{error}");
                }
                return Err(
                    "not all of the LotusScript can be compiled; nothing was written".into(),
                );
            }
        }
        println!("{count} element(s) compiled");
        Ok(())
    }

    /// The signature is only valid if it is so in both modes.
    fn signature(db: &OpenDatabase<'_>, element: &Element) -> Result<Signature> {
        let read = |mode| {
            db.signature(element.id, mode)
                .map_err(|e| format!("{}: {e}", element.name()))
        };
        let signature = read(Mode::Expanded)?;
        Ok(match signature {
            Signature::Valid(_) => read(Mode::Plain)?,
            other => other,
        })
    }

    fn confirmed(question: &str) -> Result<bool> {
        print!("{question} (y/n) ");
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        Ok(answer.trim().eq_ignore_ascii_case("y"))
    }

    /// All elements that can have code, or those with one of the names.
    fn elements(db: &Database, names: &[String]) -> Result<Vec<Element>> {
        let notes = db.enumerate_notes()?.notes;
        let elements: Vec<Element> = notes.iter().filter_map(|n| element(db, n)).collect();
        if names.is_empty() {
            return Ok(elements);
        }
        let is_named = |element: &Element, name: &str| {
            let name = name.to_lowercase();
            let title = element.title.to_lowercase();
            title == name || title.split('|').any(|t| t.trim() == name)
        };
        for name in names {
            if !elements.iter().any(|e| is_named(e, name)) {
                return Err(format!("there is no element '{name}'").into());
            }
        }
        let named = elements.into_iter();
        Ok(named
            .filter(|e| names.iter().any(|n| is_named(e, n)))
            .collect())
    }

    fn element(db: &Database, note: &ResolvedNote) -> Option<Element> {
        let class = note.header.note_class.0 & !CLASS_DEFAULT;
        let known = [
            NoteClass::INFO,
            NoteClass::FORM,
            NoteClass::VIEW,
            NoteClass::ICON,
            NoteClass::HELP,
            NoteClass::FILTER,
            NoteClass::FIELD,
        ];
        if note.in_trash || note.header.status_flags & DELETED != 0 || !known.contains(&class) {
            return None;
        }
        let bdb = db.bucket_descriptor_block().ok()??;
        let items = db.note_items(note);
        let text = |name: &str| {
            let item = items.iter().find(|i| bdb.name(i.name_id) == Some(name))?;
            Some(match item.as_text_list() {
                Some(list) => list.join("|"),
                None => item.as_text(),
            })
        };
        if class == NoteClass::FILTER && text("$Flags").is_some_and(|f| f.contains(AGENT_DATA)) {
            return None;
        }
        let source = db.design_source(note);
        let kind = match (class, &source) {
            (NoteClass::ICON, _) => "database icon".to_owned(),
            (_, Some(source)) => words(&format!("{:?}", source.kind)),
            _ => "element".to_owned(),
        };
        let is_compiled = |i: &&NoteItem<'_>| {
            let name = bdb.name(i.name_id).unwrap_or_default();
            name.starts_with("$SCRIPTOBJ_") || name.starts_with('$') && name.ends_with("_O")
        };
        let compiled_scripts = items.iter().filter(is_compiled).count();
        let codes = source.iter().flat_map(|s| &s.codes);
        let is_script = |c: &&DesignCode| c.language == CodeLanguage::LotusScript;
        let scripts = codes.filter(is_script).count();
        let has_script = scripts > 0;
        let compiled = |name: &str| {
            let mut items = items.iter().filter(|i| bdb.name(i.name_id) == Some(name));
            // The compiled code of an agent has a header.
            items.any(|i| i.data().len() > 2)
        };
        let is_new = has_script
            && match source.as_ref().map(|s| s.kind) {
                Some(DesignKind::ScriptLibrary) => !compiled("$ScriptLib_O"),
                Some(DesignKind::Agent) => !compiled("$AssistAction_Ex"),
                // Each of them has compiled code of its own.
                Some(DesignKind::SharedActions) => compiled_scripts < scripts,
                _ => compiled_scripts == 0,
            }
            // `write_design` has compiled what it can.
            && !nsf_writer::has_compiled_scripts(db, note).unwrap_or(false);
        Some(Element {
            id: note.rrv_identifier,
            kind,
            title: text("$TITLE").unwrap_or_default(),
            // Notes itself signs agents and libraries without expanding them.
            mode: match class {
                NoteClass::FILTER => Mode::Plain,
                _ => Mode::Expanded,
            },
            has_script,
            is_new,
        })
    }

    /// `ScriptLibrary` as "script library", `XPage` as "xpage".
    fn words(name: &str) -> String {
        let mut words = String::new();
        let mut after_small = false;
        for c in name.chars() {
            if c.is_uppercase() && after_small {
                words.push(' ');
            }
            after_small = c.is_lowercase();
            words.extend(c.to_lowercase());
        }
        words
    }
}

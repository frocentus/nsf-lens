//! Signing with an installed client.

use std::io::Write as _;
use std::path::Path;

use nsf_core::{CodeLanguage, Database, DesignCode, DesignKind, NoteClass, NoteItem, ResolvedNote};

use super::notes::{Mode, Notes, OpenDatabase, Signature};
use super::{Compile, Request, Result};

/// `$Flags` of the notes in which agents keep their data.
const AGENT_DATA: char = 'X';
const DELETED: u16 = 0x0001;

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

pub fn sign_copy(
    image: &[u8],
    output: &Path,
    request: &Request<'_>,
    say: &mut dyn FnMut(&str),
    confirm: &mut dyn FnMut(usize) -> bool,
) -> Result<usize> {
    let own = std::env::var_os("LOCALAPPDATA").map(Into::into);
    let ini = match &request.ini {
        Some(ini) => ini.clone(),
        None => super::settings(request.client, own).ok_or_else(|| {
            let folder = request.client.display();
            format!("there is no notes.ini in {folder}; the option ini names another place")
        })?,
    };
    if !ini.is_file() {
        return Err(format!("there is no file {}", ini.display()).into());
    }
    // Older databases are signed as they are.
    let repaired = Database::open(image).ok().and_then(|db| {
        let now = crate::edit::now().ok()?;
        crate::repair_imported_agents(&db, now).ok()?
    });
    if let Some((_, ids)) = &repaired {
        say(&format!("{} agent(s) from DXL repaired", ids.len()));
    }
    let image = repaired.as_ref().map_or(image, |(image, _)| image);
    let elements = elements(&Database::open(image)?, request.names)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| format!("{}: {e}", output.display()))?;
    let result = (file.write_all(image).map_err(Into::into)).and_then(|()| {
        drop(file);
        sign(output, elements, request, &ini, say, confirm)
    });
    // An unfinished copy is of no use.
    if !matches!(result, Ok(1..)) {
        std::fs::remove_file(output)?;
    }
    result
}

/// Returns how many elements were signed.
fn sign(
    output: &Path,
    elements: Vec<Element>,
    request: &Request<'_>,
    ini: &Path,
    say: &mut dyn FnMut(&str),
    confirm: &mut dyn FnMut(usize) -> bool,
) -> Result<usize> {
    let notes = Notes::start(request.client, ini)?;
    let user = notes.user()?;
    let db = notes.open(output)?;
    compile(&db, &elements, request, say)?;
    let mut chosen = Vec::new();
    let mut unknown = 0;
    for element in elements {
        let signature = signature(&db, &element)?;
        let named = !request.names.is_empty();
        let (wanted, state) = match signature {
            Signature::None => (true, "not signed".to_owned()),
            Signature::Broken => (true, "changed after it was signed".to_owned()),
            Signature::Valid(signer) => (request.all || named, format!("signed by {signer}")),
            Signature::Unknown(reason) => {
                unknown += usize::from(!request.all && !named);
                (request.all || named, reason)
            }
        };
        if wanted {
            say(&format!("{}: {state}", element.name()));
            chosen.push(element);
        }
    }
    if unknown > 0 {
        say(&format!(
            "Notes cannot check the signatures of {unknown} other element(s); they stay"
        ));
    }
    if chosen.is_empty() {
        say("there is nothing to sign");
        return Ok(0);
    }
    say(&format!(
        "A signature lets this code run with the rights of {user}."
    ));
    if !confirm(chosen.len()) {
        say("nothing was signed");
        return Ok(0);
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
    Ok(chosen.len())
}

fn compile(
    db: &OpenDatabase<'_>,
    elements: &[Element],
    request: &Request<'_>,
    say: &mut dyn FnMut(&str),
) -> Result<()> {
    let new = elements.iter().filter(|e| e.is_new);
    let mut left: Vec<&Element> = match request.compile {
        Compile::No => {
            for element in new {
                say(&format!(
                    "{} is not compiled: use compile=new",
                    element.name()
                ));
            }
            return Ok(());
        }
        Compile::New => new.collect(),
        Compile::All => elements.iter().filter(|e| e.has_script).collect(),
    };
    let mut count = left.len();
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
                say(&format!(
                    "{name}: not compiled because of {} error(s), which is normal for \
                     scripts that use code of a form: {}",
                    errors.len(),
                    errors[..errors.len().min(5)].join("; ")
                ));
                false
            }
            Err(e) => {
                errors.push(format!("{}: {e}", element.name()));
                true
            }
        });
        if left.len() == before {
            for error in errors {
                say(&error);
            }
            if !request.keep_errors {
                return Err(
                    "not all of the LotusScript can be compiled; nothing was written".into(),
                );
            }
            say(&format!(
                "{before} element(s) cannot run, as their LotusScript has errors"
            ));
            count -= before;
            break;
        }
    }
    if count > 0 || !request.keep_errors {
        say(&format!("{count} element(s) compiled"));
    }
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
    let class = note.header.note_class.of_element();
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
        && !crate::has_compiled_scripts(db, note).unwrap_or(false);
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

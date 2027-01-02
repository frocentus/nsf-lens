//! `nsf-lens lsp`: a language server, with which editors show mistakes in
//! LotusScript, JavaScript and XPages while they are written, and suggest names, members
//! and arguments in LotusScript, and tags and properties in XPages. The messages are
//! those of the Language Server Protocol 3.17, on the standard input and output.
//!
//! Script libraries are looked for in the database of an address such as
//! `nsf:/C:/Databases/orders.nsf/agents/Clean.lss`, or next to a file.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use nsf_core::{CodeLanguage, Database, DesignKind, NoteClass};
use nsf_writer::{
    check_design_javascript, check_file_javascript, include_path, FormField, Found, IncludeFolders,
    JavaTypes, ScriptCall, ScriptChecker, ScriptProblem, ScriptSpot, Severity, Sources,
    Suggestions,
};
use serde_json::{json, Value};

use crate::application::{Application, Eclipse};
use crate::attachments::safe_path;
use crate::design::{directory, element_files, elements_of, FilePaths};
use crate::form_fields::{merge, names_of, Form, KINDS};
use crate::java_classes::{ClassFiles, JavaClasses};
use crate::java_suggestions::{property, result, suggest, Suggestion};
use crate::plugins::Plugins;
use crate::script_suggestions;
use crate::xml;
use crate::xpages::{self, Item, Site};
use crate::xsp_tags::Tags;

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const UNKNOWN_METHOD: i32 = -32601;
const NOT_INITIALIZED: i32 = -32002;

/// Nobody wants to see a mistake in a word that is not finished.
const PAUSE: Duration = Duration::from_millis(300);
/// Longer messages and files are not read.
const MAX_SIZE: usize = 64 << 20;
/// Mistakes in deep expressions are found by calling functions in functions.
const STACK: usize = 16 << 20;

/// Answers an editor until it ends.
pub fn serve(
    input: impl BufRead + Send + 'static,
    output: impl Write + Send,
    includes: IncludeFolders,
    plugins: Vec<PathBuf>,
) -> Result<(), String> {
    let (sender, messages) = channel();
    std::thread::spawn(move || {
        let mut input = input;
        while let Some(message) = read_message(&mut input) {
            if sender.send(message).is_err() {
                break;
            }
        }
    });
    std::thread::scope(|scope| {
        let server = std::thread::Builder::new().stack_size(STACK);
        let server = server.spawn_scoped(scope, move || {
            Server::new(output, includes, plugins).run(&messages)
        });
        let server = server.map_err(|e| e.to_string())?;
        server.join().map_err(|_| "the server has an error")?
    })
}

/// The next message, or `None` at the end of the input.
fn read_message(input: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            match length {
                Some(length) if length <= MAX_SIZE => {
                    let mut message = vec![0; length];
                    input.read_exact(&mut message).ok()?;
                    return Some(message);
                }
                Some(_) => return None,
                None => continue,
            }
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse().ok()?);
            }
        }
    }
}

/// A text that is open in the editor.
struct Document {
    uri: String,
    place: Place,
    contents: Contents,
    text: String,
    version: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Contents {
    LotusScript,
    /// The text of a form, view or similar element with scripts.
    Design,
    JavaScript,
    /// An XPage or custom control, which can have scripts.
    XPage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    /// A database, and the path of a file of its design.
    Database(PathBuf, String),
    File(PathBuf),
    Unknown,
}

struct Library {
    /// The title and the aliases.
    names: Vec<String>,
    /// Such as `script-libraries/Tools.lss`.
    path: String,
    /// Nothing for libraries in another language.
    source: Option<String>,
    is_java: bool,
    /// The compiled classes of Java.
    classes: Vec<Rc<ClassFiles>>,
}

/// When a file was changed, and its size.
type State = (Option<SystemTime>, u64);

struct Libraries {
    state: State,
    list: Rc<Vec<Library>>,
    /// The elements with fields, if they were looked for.
    forms: Rc<OnceCell<Vec<Form>>>,
    /// What its XPages can use, if it was looked for.
    application: Rc<OnceCell<Option<Application>>>,
}

/// The texts of forms on the disk.
type FormTexts = RefCell<HashMap<PathBuf, (State, Rc<Form>)>>;

/// Where classes of Java are from.
#[derive(Default)]
struct Java {
    /// The Java virtual machine of Notes, if it was looked for.
    machine: OnceCell<Option<Rc<ClassFiles>>>,
    /// Files `.jar` on the disk.
    archives: RefCell<HashMap<PathBuf, (State, Rc<ClassFiles>)>>,
}

struct Server<W> {
    output: W,
    /// Where files for `%INCLUDE` are, too.
    includes: IncludeFolders,
    is_initialized: bool,
    is_shut_down: bool,
    documents: Vec<Document>,
    /// The addresses of documents that have to be checked.
    waiting: VecDeque<String>,
    checker: ScriptChecker,
    databases: RefCell<HashMap<PathBuf, Libraries>>,
    forms: FormTexts,
    java: Java,
    /// Where the plugins are.
    plugins: Vec<PathBuf>,
    /// The plugins, if they were looked for.
    eclipse: OnceCell<Option<Eclipse>>,
    /// Why one of the places could not be read.
    fault: OnceCell<String>,
}

impl<W: Write> Server<W> {
    fn new(output: W, includes: IncludeFolders, mut plugins: Vec<PathBuf>) -> Self {
        if plugins.is_empty() {
            let folders = includes.folders().iter();
            let has = |f: &&PathBuf| ["framework", "osgi"].iter().any(|n| f.join(n).is_dir());
            let mut notes = folders.filter(has);
            plugins.extend(notes.next().cloned());
        }
        Self {
            output,
            includes,
            is_initialized: false,
            is_shut_down: false,
            documents: Vec::new(),
            waiting: VecDeque::new(),
            checker: ScriptChecker::default(),
            databases: RefCell::default(),
            forms: RefCell::default(),
            java: Java::default(),
            plugins,
            eclipse: OnceCell::new(),
            fault: OnceCell::new(),
        }
    }

    fn run(&mut self, messages: &Receiver<Vec<u8>>) -> Result<(), String> {
        let mut begin = Instant::now();
        loop {
            let message = match self.waiting.is_empty() {
                true => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
                false => messages.recv_timeout(begin.saturating_duration_since(Instant::now())),
            };
            match message {
                Ok(message) => {
                    let Some(wait) = self.receive(&message).map_err(|e| e.to_string())? else {
                        return match self.is_shut_down {
                            true => Ok(()),
                            false => Err("the editor has ended without 'shutdown'".into()),
                        };
                    };
                    begin = begin.max(Instant::now() + wait);
                }
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(uri) = self.waiting.pop_front() {
                        self.check(&uri).map_err(|e| e.to_string())?;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    while let Some(uri) = self.waiting.pop_front() {
                        self.check(&uri).map_err(|e| e.to_string())?;
                    }
                    return Ok(());
                }
            }
        }
    }

    /// Returns how long to wait for more messages, or `None` at the end.
    fn receive(&mut self, message: &[u8]) -> std::io::Result<Option<Duration>> {
        let now = Duration::ZERO;
        let Ok(message) = serde_json::from_slice::<Value>(message) else {
            self.refuse(&Value::Null, PARSE_ERROR, "this is no JSON")?;
            return Ok(Some(now));
        };
        // Answers are not expected, as the server asks nothing.
        let Some(method) = message["method"].as_str() else {
            return Ok(Some(now));
        };
        let params = &message["params"];
        if let Some(id) = message.get("id") {
            match method {
                "initialize" => {
                    self.is_initialized = true;
                    let result = json!({
                        "capabilities": {
                            "positionEncoding": "utf-16",
                            "textDocumentSync": { "openClose": true, "change": 1, "save": true },
                            "completionProvider": {
                                "triggerCharacters": [".", "\"", "/", "<", ":", " ", "{"]
                            },
                            "hoverProvider": true,
                            "signatureHelpProvider": { "triggerCharacters": ["(", ","] },
                        },
                        "serverInfo": { "name": "nsf-lens", "version": env!("CARGO_PKG_VERSION") },
                    });
                    self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))?;
                }
                _ if !self.is_initialized => {
                    self.refuse(
                        id,
                        NOT_INITIALIZED,
                        "the first request has to be 'initialize'",
                    )?;
                }
                _ if self.is_shut_down => {
                    self.refuse(id, INVALID_REQUEST, "the server was shut down")?;
                }
                "shutdown" => {
                    self.is_shut_down = true;
                    self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": null }))?;
                }
                "textDocument/completion" => {
                    let result = self.complete(params).unwrap_or_default();
                    self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))?;
                }
                "textDocument/hover" => {
                    let result = self.describe(params);
                    self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))?;
                }
                "textDocument/signatureHelp" => {
                    let result = self.arguments(params);
                    self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))?;
                }
                _ => self.refuse(id, UNKNOWN_METHOD, "there is no such method")?,
            }
            return Ok(Some(now));
        }
        if method == "exit" {
            return Ok(None);
        }
        if !self.is_initialized || self.is_shut_down {
            return Ok(Some(now));
        }
        let document = &params["textDocument"];
        let Some(uri) = document["uri"].as_str() else {
            return Ok(Some(now));
        };
        let known = self.documents.iter().position(|d| d.uri == uri);
        match (method, known) {
            ("textDocument/didOpen", _) => {
                self.documents.retain(|d| d.uri != uri);
                let text = document["text"].as_str().unwrap_or_default();
                self.open(
                    uri,
                    document["languageId"].as_str(),
                    text,
                    &document["version"],
                );
                Ok(Some(now))
            }
            ("textDocument/didChange", Some(at)) => {
                let changes = params["contentChanges"].as_array();
                let text = changes.and_then(|c| c.last()?["text"].as_str());
                if let Some(text) = text {
                    self.documents[at].text = text.to_owned();
                    self.documents[at].version = document["version"].clone();
                }
                self.wait_for(uri);
                Ok(Some(PAUSE))
            }
            ("textDocument/didSave", _) => {
                // Script libraries in a database can be other ones now.
                for at in 0..self.documents.len() {
                    let uri = self.documents[at].uri.clone();
                    self.wait_for(&uri);
                }
                Ok(Some(now))
            }
            ("textDocument/didClose", Some(at)) => {
                self.documents.remove(at);
                self.waiting.retain(|u| u != uri);
                self.publish(uri, &Value::Null, &[])?;
                Ok(Some(now))
            }
            _ => Ok(Some(now)),
        }
    }

    fn open(&mut self, uri: &str, language: Option<&str>, text: &str, version: &Value) {
        let place = place(uri);
        let contents = match language {
            Some("lotusscript") => Contents::LotusScript,
            Some("nsf-design") => Contents::Design,
            _ if uri.to_ascii_lowercase().ends_with(".lss") => Contents::LotusScript,
            _ if place.path().to_ascii_lowercase().ends_with(".xsp") => Contents::XPage,
            _ if has_javascript(&place) => Contents::JavaScript,
            _ => return,
        };
        if let (Place::Database(_, inside), Contents::LotusScript) = (&place, contents) {
            // Other elements have scripts of objects of Windows, whose classes
            // are not known.
            let kinds = [
                DesignKind::Agent,
                DesignKind::ScriptLibrary,
                DesignKind::DatabaseScript,
            ];
            let mut kinds = kinds.into_iter().map(directory);
            if !kinds.any(|kind| inside.split('/').next() == Some(kind)) {
                return;
            }
        }
        self.documents.push(Document {
            uri: uri.to_owned(),
            place,
            contents,
            text: text.to_owned(),
            version: version.clone(),
        });
        self.wait_for(uri);
    }

    /// Checks a document soon, and those that can use it.
    fn wait_for(&mut self, uri: &str) {
        let mut add = |uri: &str| {
            if !self.waiting.iter().any(|u| u == uri) {
                self.waiting.push_back(uri.to_owned());
            }
        };
        add(uri);
        let is_library = |d: &&Document| match &d.place {
            Place::Database(_, inside) => inside.starts_with("script-libraries/"),
            Place::File(_) => true,
            Place::Unknown => false,
        };
        let is_library = |d: &&Document| d.contents == Contents::LotusScript && is_library(d);
        if self
            .documents
            .iter()
            .filter(is_library)
            .any(|d| d.uri == uri)
        {
            self.documents.iter().for_each(|d| add(&d.uri));
        }
    }

    fn neighbours<'a>(&'a self, document: &'a Document) -> Neighbours<'a> {
        Neighbours {
            place: &document.place,
            documents: &self.documents,
            databases: &self.databases,
            forms: &self.forms,
            includes: &self.includes,
            java: &self.java,
            classes: None,
        }
    }

    /// The plugins with tags for XPages, if it is known where they are.
    fn eclipse(&self) -> Option<&Eclipse> {
        let read = || {
            let has_any = !self.plugins.is_empty();
            let plugins = has_any.then(|| Plugins::read(&self.plugins))?;
            let plugins = plugins.or_else(|message| {
                self.fault.get_or_init(|| message.clone());
                // Perhaps only one of the places is wrong.
                let can_read = |p: &&PathBuf| Plugins::read(std::slice::from_ref(*p)).is_ok();
                let good: Vec<_> = self.plugins.iter().filter(can_read).cloned().collect();
                match good.is_empty() {
                    true => Err(message),
                    false => Plugins::read(&good),
                }
            });
            plugins.ok().map(Eclipse::new)
        };
        self.eclipse.get_or_init(read).as_ref()
    }

    /// Does something with all that an XPage can use.
    fn with_site<T>(&self, document: &Document, act: impl FnOnce(&Site) -> T) -> T {
        let sources = self.neighbours(document);
        let application = match &document.place {
            Place::Database(database, _) => sources.application(database),
            _ => None,
        };
        let application = application.as_deref().and_then(OnceCell::get);
        let application = application.and_then(Option::as_ref);
        let none = Tags::default();
        let empty = Site {
            tags: &none,
            controls: &none,
            missing: &[],
            elsewhere: &|_, _| None,
            own: None,
            names: &xpages::Names::default(),
            beans: &[],
            has_other_language: false,
            classes: &JavaClasses::default,
            fields: &|_| Vec::new(),
        };
        let (Some(application), Some(eclipse)) = (application, self.eclipse()) else {
            return act(&empty);
        };
        let offer = eclipse.offer(&application.libraries);
        let controls = application.controls(&offer.tags);
        let title = document.place.path().strip_prefix("custom-controls/");
        let own = title.and_then(|title| controls.by_title.get(title));
        let own = own.and_then(|(namespace, name)| controls.tags.find(namespace, name));
        let beans = [&application.beans[..], &offer.beans].concat();
        let is_other = |library: &String| !library.starts_with("com.ibm.xsp.");
        act(&Site {
            has_other_language: application.libraries.iter().any(is_other),
            tags: &offer.tags,
            controls: &controls.tags,
            missing: &offer.missing,
            elsewhere: &|namespace, name| eclipse.library_with(namespace, name),
            own: own.map(|tag| &**tag),
            names: &application.names,
            beans: &beans,
            classes: &|| eclipse.classes(application, &offer),
            fields: &|form| {
                let forms = sources.forms();
                names_of(&forms.iter().collect::<Vec<_>>(), form)
            },
        })
    }

    /// What a tag or property of an XPage means.
    fn describe(&self, params: &Value) -> Option<Value> {
        self.find(params, |document, position, _| {
            let text = &document.text;
            let at = xpages::offset(text, position)?;
            if document.contents != Contents::XPage {
                return None;
            }
            let (part, about) =
                self.with_site(document, |site| xpages::describe(text, at, site))?;
            Some(json!({
                "contents": { "kind": "plaintext", "value": about },
                "range": range(text, &part),
            }))
        })
    }

    /// What could be written at a place of a document.
    fn complete(&self, params: &Value) -> Option<Vec<Value>> {
        self.find(params, |document, position, sources| {
            if document.contents == Contents::XPage {
                let text = &document.text;
                let at = xpages::offset(text, position)?;
                let items = self.with_site(document, |site| xpages::suggest(text, at, site));
                return Some(items.iter().map(|item| for_editor(text, item)).collect());
            }
            // Editors also ask after these in the other languages.
            let typed = params["context"]["triggerCharacter"].as_str();
            if matches!(typed, Some("<" | ":" | " " | "{")) {
                return None;
            }
            let (checker, text) = (&self.checker, &document.text);
            let spot = match document.contents {
                Contents::LotusScript => {
                    checker.suggest_in_script(text, position, sources, sources)
                }
                Contents::Design => checker.suggest_in_design(text, position, sources, sources),
                Contents::JavaScript | Contents::XPage => None,
            }?;
            let line = text.split('\n').nth(position.0)?;
            Some(suggestions(spot, line, position, &sources.java_classes()))
        })
    }

    /// The arguments of the procedure or method that is called at a place.
    fn arguments(&self, params: &Value) -> Option<Value> {
        self.find(params, |document, position, sources| {
            let (checker, text) = (&self.checker, &document.text);
            let call = match document.contents {
                Contents::LotusScript => checker.call_in_script(text, position, sources, sources),
                Contents::Design => checker.call_in_design(text, position, sources, sources),
                Contents::JavaScript | Contents::XPage => None,
            };
            call.as_ref().map(signature_help)
        })
    }

    /// Looks for something at the place in a request.
    fn find<T>(
        &self,
        params: &Value,
        find: impl FnOnce(&Document, (usize, usize), &Neighbours) -> Option<T>,
    ) -> Option<T> {
        let uri = params["textDocument"]["uri"].as_str()?;
        let document = self.documents.iter().find(|d| d.uri == uri)?;
        let number = |name: &str| usize::try_from(params["position"][name].as_u64()?).ok();
        let position = (number("line")?, number("character")?);
        let sources = Neighbours {
            classes: Some(RefCell::default()),
            ..self.neighbours(document)
        };
        let find = || find(document, position, &sources);
        catch_unwind(AssertUnwindSafe(find)).ok()?
    }

    fn check(&mut self, uri: &str) -> std::io::Result<()> {
        let Some(document) = self.documents.iter().find(|d| d.uri == uri) else {
            return Ok(());
        };
        let sources = self.neighbours(document);
        // An unexpected mistake of the program must not end it.
        let text = &document.text;
        let found = catch_unwind(AssertUnwindSafe(|| match document.contents {
            Contents::LotusScript => self.checker.check_script(text, &sources),
            Contents::JavaScript => check_file_javascript(document.place.path(), text),
            Contents::XPage => {
                let mut found = check_file_javascript(document.place.path(), text);
                found.extend(self.with_site(document, |site| xpages::check(text, site)));
                found.extend(self.fault.get().map(|fault| ScriptProblem {
                    line: 0,
                    start: 0,
                    end: text.lines().next().map_or(0, |l| l.encode_utf16().count()),
                    message: format!("plugins for XPages were not read: {fault}"),
                    severity: Severity::Information,
                }));
                found.sort_by_key(|p| (p.line, p.start));
                found
            }
            Contents::Design => {
                let mut found = self.checker.check_design(text, &sources);
                found.extend(check_design_javascript(text));
                found.sort_by_key(|p| (p.line, p.start));
                found
            }
        }));
        let version = document.version.clone();
        self.publish(uri, &version, &found.unwrap_or_default())
    }

    fn publish(
        &mut self,
        uri: &str,
        version: &Value,
        problems: &[ScriptProblem],
    ) -> std::io::Result<()> {
        let diagnostics = problems.iter().map(|p| {
            json!({
                "range": {
                    "start": { "line": p.line, "character": p.start },
                    "end": { "line": p.line, "character": p.end },
                },
                "severity": match p.severity {
                    Severity::Error => 1,
                    Severity::Information => 3,
                },
                "source": "NSF-Lens",
                "message": p.message,
            })
        });
        let mut params = json!({ "uri": uri, "diagnostics": diagnostics.collect::<Vec<_>>() });
        if version.is_number() {
            params["version"] = version.clone();
        }
        let method = "textDocument/publishDiagnostics";
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    fn refuse(&mut self, id: &Value, code: i32, message: &str) -> std::io::Result<()> {
        let error = json!({ "code": code, "message": message });
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": error }))
    }

    fn send(&mut self, message: &Value) -> std::io::Result<()> {
        let message = message.to_string();
        write!(
            self.output,
            "Content-Length: {}\r\n\r\n{message}",
            message.len()
        )?;
        self.output.flush()
    }
}

impl Place {
    /// The path of the file, in the database if it is in one.
    fn path(&self) -> &str {
        match self {
            Self::Database(_, inside) => inside,
            Self::File(path) => path.to_str().unwrap_or_default(),
            Self::Unknown => "",
        }
    }
}

/// Whether a file has JavaScript for Notes. Other files with the ending `.js` can
/// have more than browsers know, such as the elements of React.
fn has_javascript(place: &Place) -> bool {
    let path = place.path().replace('\\', "/").to_ascii_lowercase();
    let is_library = path.split('/').any(|p| p == "script-libraries");
    path.ends_with(".jss") || path.ends_with(".js") && is_library
}

/// Finds the scripts that another one uses.
struct Neighbours<'a> {
    place: &'a Place,
    documents: &'a [Document],
    databases: &'a RefCell<HashMap<PathBuf, Libraries>>,
    forms: &'a FormTexts,
    includes: &'a IncludeFolders,
    java: &'a Java,
    /// The classes in the script libraries that were found, if they matter.
    classes: Option<RefCell<Vec<Rc<ClassFiles>>>>,
}

impl Neighbours<'_> {
    /// The text in the editor, which can be newer than the stored one.
    fn text_of(&self, place: &Place) -> Option<String> {
        let mut same = self.documents.iter();
        let same = same.find(|d| is_same(&d.place, place));
        same.map(|d| d.text.clone())
    }

    fn library_of(&self, database: &Path, name: &str) -> Found {
        let Some(libraries) = self.libraries(database) else {
            return Found::Unknown;
        };
        let name = name.to_lowercase();
        let is_it = |l: &&Library| l.names.iter().any(|n| n.to_lowercase() == name);
        let Some(library) = libraries.iter().find(is_it) else {
            return Found::Missing;
        };
        if library.is_java {
            self.add_classes(&library.classes);
            return Found::Java;
        }
        let place = Place::Database(database.to_owned(), library.path.clone());
        let source = self.text_of(&place).or_else(|| library.source.clone());
        source.map_or(Found::Unknown, Found::Source)
    }

    /// The script libraries of a database, read again if the file was changed.
    fn libraries(&self, database: &Path) -> Option<Rc<Vec<Library>>> {
        let state = std::fs::metadata(database).ok()?;
        let state = (state.modified().ok(), state.len());
        if let Some(known) = self.databases.borrow().get(database) {
            if known.state == state {
                return Some(known.list.clone());
            }
        }
        let list = Rc::new(read_libraries(database)?);
        let libraries = Libraries {
            state,
            list: list.clone(),
            forms: Rc::default(),
            application: Rc::default(),
        };
        let mut databases = self.databases.borrow_mut();
        databases.insert(database.to_owned(), libraries);
        Some(list)
    }

    /// What XPages of a database can use, read again if the file was changed.
    fn application(&self, database: &Path) -> Option<Rc<OnceCell<Option<Application>>>> {
        // This also looks whether the file was changed.
        self.libraries(database)?;
        let known = self.databases.borrow().get(database)?.application.clone();
        known.get_or_init(|| read_application(database));
        Some(known)
    }

    /// The elements with fields in the same database or next to the file, as they
    /// are in the editor or stored.
    fn forms(&self) -> Vec<Form> {
        let mut list = match self.place {
            Place::Database(database, _) => {
                // This also looks whether the file was changed.
                let is_there = self.libraries(database).is_some();
                let databases = self.databases.borrow();
                let known = databases.get(database).filter(|_| is_there);
                let forms = known.map(|known| known.forms.clone());
                drop(databases);
                let forms = forms.unwrap_or_default();
                let read = || read_forms(database).unwrap_or_default();
                forms.get_or_init(read).clone()
            }
            Place::File(file) => {
                let root = file.parent().and_then(Path::parent);
                let root = root.unwrap_or(Path::new(""));
                let forms = KINDS
                    .iter()
                    .flat_map(|k| self.forms_in(root, directory(*k)));
                forms.map(|form| (*form).clone()).collect()
            }
            Place::Unknown => Vec::new(),
        };
        for document in self.documents {
            if let Some(directory) = self.directory_of_form(&document.place) {
                let new = Form::of_text(directory, &document.text);
                let is_it = |f: &Form| f.directory == directory && f.title == new.title;
                list.retain(|f| !is_it(f));
                list.push(new);
            }
        }
        list
    }

    /// The directory of a form or similar element in the same database or directory.
    fn directory_of_form(&self, place: &Place) -> Option<&'static str> {
        let path = match (place, self.place) {
            (Place::Database(a, path), Place::Database(b, _)) if is_same_path(a, b) => {
                Path::new(path)
            }
            (Place::File(a), Place::File(b)) => {
                let (root, other) = (a.parent()?.parent()?, b.parent()?.parent()?);
                is_same_path(root, other).then_some(a.as_path())?
            }
            _ => return None,
        };
        let is_text = path.extension().is_some_and(|e| e == "txt");
        let parent = path.parent()?.file_name()?;
        let mut all = KINDS.iter().map(|k| directory(*k));
        all.find(|name| is_text && parent == *name)
    }

    /// The texts of elements in a directory, read again if they were changed.
    fn forms_in(&self, root: &Path, directory: &'static str) -> Vec<Rc<Form>> {
        let files = std::fs::read_dir(root.join(directory));
        let mut list = Vec::new();
        let mut forms = self.forms.borrow_mut();
        for file in files.into_iter().flatten().flatten() {
            let path = file.path();
            let is_text = path.extension().is_some_and(|e| e == "txt");
            let Some(state) = file.metadata().ok().filter(|_| is_text) else {
                continue;
            };
            if !state.is_file() || state.len() > MAX_SIZE as u64 {
                continue;
            }
            let state = (state.modified().ok(), state.len());
            let known = forms.get(&path).filter(|(known, _)| *known == state);
            if let Some((_, form)) = known {
                list.push(form.clone());
            } else if let Ok(text) = std::fs::read(&path) {
                let form = Rc::new(Form::of_text(directory, &String::from_utf8_lossy(&text)));
                forms.insert(path, (state, form.clone()));
                list.push(form);
            }
        }
        list
    }

    fn add_classes(&self, new: &[Rc<ClassFiles>]) {
        if let Some(classes) = &self.classes {
            let mut classes = classes.borrow_mut();
            for files in new {
                if !classes.iter().any(|c| Rc::ptr_eq(c, files)) {
                    classes.push(files.clone());
                }
            }
        }
    }

    /// The files `.jar` in a directory, read again if they were changed.
    fn archives(&self, directory: &Path) -> Vec<Rc<ClassFiles>> {
        let files = std::fs::read_dir(directory).into_iter().flatten().flatten();
        let mut paths: Vec<_> = files.map(|f| f.path()).collect();
        paths.retain(|p| p.extension().is_some_and(|e| e == "jar"));
        paths.sort();
        let read = |path: PathBuf| {
            let state = std::fs::metadata(&path).ok()?;
            if !state.is_file() || state.len() > MAX_SIZE as u64 {
                return None;
            }
            let state = (state.modified().ok(), state.len());
            let mut archives = self.java.archives.borrow_mut();
            if let Some((known, files)) = archives.get(&path) {
                if *known == state {
                    return Some(files.clone());
                }
            }
            let files = Rc::new(ClassFiles::of_archive(std::fs::read(&path).ok()?)?);
            archives.insert(path, (state, files.clone()));
            Some(files)
        };
        paths.into_iter().filter_map(read).collect()
    }

    /// The classes that the script can use, as far as it is read.
    fn java_classes(&self) -> JavaClasses {
        let machine = self.java.machine.get_or_init(|| {
            // Scripts often include files from the program folder of Notes.
            let folders = self.includes.folders().iter();
            let mut found = folders.filter_map(|f| ClassFiles::of_machine(&f.join("jvm")));
            found.next().map(Rc::new)
        });
        let own = self.classes.as_ref().map(|c| c.borrow().clone());
        JavaClasses {
            own: own.unwrap_or_default(),
            machine: machine.clone(),
        }
    }

    fn read(&self, path: PathBuf) -> Option<String> {
        let place = Place::File(path);
        if let Some(text) = self.text_of(&place) {
            return Some(text);
        }
        let Place::File(path) = place else {
            return None;
        };
        let state = std::fs::metadata(&path).ok()?;
        if !state.is_file() || state.len() > MAX_SIZE as u64 {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        Some(text.trim_start_matches('\u{FEFF}').to_owned())
    }
}

impl Sources for Neighbours<'_> {
    fn library(&self, name: &str) -> Found {
        match self.place {
            Place::Database(database, _) => self.library_of(database, name),
            Place::File(file) => {
                let java = safe_path(&[name.to_owned()]).concat();
                let name = safe_path(&[format!("{name}.lss")]).concat();
                let mut directories = directories_of_libraries(file).into_iter();
                let find = |directory: PathBuf| match self.read(directory.join(&name)) {
                    Some(source) => Some(Found::Source(source)),
                    None => {
                        let directory = directory.join(&java);
                        let found = has_java(&directory).then_some(Found::Java)?;
                        if self.classes.is_some() {
                            self.add_classes(&self.archives(&directory));
                        }
                        Some(found)
                    }
                };
                directories.find_map(find).unwrap_or(Found::Unknown)
            }
            Place::Unknown => Found::Unknown,
        }
    }

    fn include(&self, name: &str) -> Found {
        let file = match self.place {
            Place::File(file) => file.parent(),
            _ => None,
        };
        let near = file.and_then(|folder| self.read(include_path(folder, name)?));
        let source = near.or_else(|| {
            // Notes reads the character set of Windows, whose letters look alike here.
            let bytes = self.includes.read(name)?;
            Some(bytes.into_iter().map(char::from).collect())
        });
        source.map_or(Found::Unknown, Found::Source)
    }

    fn fields(&self) -> Vec<FormField> {
        let forms = self.forms();
        let own = self.directory_of_form(self.place).and_then(|directory| {
            let text = self.text_of(self.place)?;
            Some((directory, Form::of_text(directory, &text).title))
        });
        let own = own
            .as_ref()
            .map(|(directory, title)| (*directory, title.as_str()));
        merge(&forms.iter().collect::<Vec<_>>(), own)
    }

    fn libraries(&self) -> Vec<String> {
        match self.place {
            Place::Database(database, inside) => {
                let libraries = self.libraries(database);
                let libraries = libraries.iter().flat_map(|list| list.iter());
                let can_be_used = libraries.filter(|l| l.is_java || l.source.is_some());
                let others = can_be_used.filter(|l| l.path != *inside);
                let title = |l: &Library| l.names.last().cloned();
                others.filter_map(title).collect()
            }
            Place::File(file) => {
                let found = directories_of_libraries(file);
                let found = found.iter().flat_map(|d| std::fs::read_dir(d).ok());
                let name = |path: PathBuf| {
                    let is_script = path.extension().is_some_and(|e| e == "lss");
                    let is_library = path.parent()?.file_name()? == "script-libraries";
                    let name = match is_script {
                        true => path.file_stem()?,
                        false => path.file_name()?,
                    };
                    let is_it = is_script && is_library || has_java(&path);
                    (is_it && path != *file).then(|| name.to_str().map(str::to_owned))?
                };
                let names = found.flatten().flatten().filter_map(|f| name(f.path()));
                let mut names: Vec<_> = names.collect();
                names.sort();
                names.dedup();
                names
            }
            Place::Unknown => Vec::new(),
        }
    }
}

/// Where the script libraries for a script in a file are.
fn directories_of_libraries(file: &Path) -> Vec<PathBuf> {
    let directory = file.parent();
    // `nsf-lens design` writes them to a directory of their own.
    let other = directory.and_then(Path::parent);
    let other = other.map(|d| d.join("script-libraries"));
    directory
        .map(Path::to_owned)
        .into_iter()
        .chain(other)
        .collect()
}

impl JavaTypes for Neighbours<'_> {
    fn result(&self, class: &str, method: &str, count: usize, is_static: bool) -> Option<String> {
        result(&self.java_classes(), class, method, count, is_static)
    }

    fn property(&self, class: &str, name: &str) -> Option<String> {
        property(&self.java_classes(), class, name)
    }
}

/// The suggestions for a place as the protocol wants them.
fn suggestions(
    spot: ScriptSpot,
    line: &str,
    (at, character): (usize, usize),
    classes: &JavaClasses,
) -> Vec<Value> {
    let units = line.encode_utf16().skip(spot.start);
    let before: Vec<u16> = units.take(character.saturating_sub(spot.start)).collect();
    let before = String::from_utf16_lossy(&before);
    let list = match spot.place {
        Suggestions::Java(place) => suggest(&place, classes, &before),
        Suggestions::Names(names) => {
            let names = names.into_iter();
            names.map(script_suggestions::suggestion).collect()
        }
    };
    let item = |s: Suggestion| {
        let mut item = json!({
            "label": s.text,
            "kind": s.kind as u8,
            "sortText": format!("{:03}{}", s.rank, s.text.to_lowercase()),
            "textEdit": {
                "range": {
                    "start": { "line": at, "character": spot.start },
                    "end": { "line": at, "character": spot.end },
                },
                "newText": s.text,
            },
        });
        if !s.detail.is_empty() {
            item["detail"] = s.detail.into();
        }
        if !s.forms.is_empty() {
            item["documentation"] = s.forms.join("\n").into();
        }
        item
    };
    list.into_iter().map(item).collect()
}

/// A place in a text as the protocol wants it.
fn range(text: &str, part: &xml::Part) -> Value {
    let place = |at: usize| {
        let (line, character) = xpages::position(text, at);
        json!({ "line": line, "character": character })
    };
    json!({ "start": place(part.start), "end": place(part.end) })
}

fn for_editor(text: &str, item: &Item) -> Value {
    let mut out = json!({
        "label": item.label,
        "kind": item.look as u8,
        "sortText": format!("{:03}{}", item.rank, item.label.to_lowercase()),
        "textEdit": { "range": range(text, &item.part), "newText": item.text },
    });
    if !item.detail.is_empty() {
        out["detail"] = item.detail.as_str().into();
    }
    if !item.documentation.is_empty() {
        out["documentation"] = item.documentation.as_str().into();
    }
    if item.is_snippet {
        out["insertTextFormat"] = 2.into();
    }
    if item.again {
        out["command"] = json!({ "title": "Next", "command": "editor.action.triggerSuggest" });
    }
    if let Some((at, new)) = &item.also {
        out["additionalTextEdits"] = json!([{ "range": range(text, &(*at..*at)), "newText": new }]);
    }
    out
}

fn signature_help(call: &ScriptCall) -> Value {
    let forms = call.forms.iter().map(|form| {
        let parameters = form.parameters.iter();
        let parameters = parameters.map(|(start, end)| json!({ "label": [start, end] }));
        json!({ "label": form.text, "parameters": parameters.collect::<Vec<_>>() })
    });
    json!({
        "signatures": forms.collect::<Vec<_>>(),
        "activeSignature": call.form,
        "activeParameter": call.argument,
    })
}

/// Whether this is a directory with the files of a library with Java code.
fn has_java(directory: &Path) -> bool {
    let is_java = |path: PathBuf| path.extension().is_some_and(|e| e == "jar" || e == "java");
    let files = std::fs::read_dir(directory);
    files.is_ok_and(|mut files| files.any(|f| f.is_ok_and(|f| is_java(f.path()))))
}

fn read_libraries(database: &Path) -> Option<Vec<Library>> {
    let bytes = std::fs::read(database).ok()?;
    let read = catch_unwind(AssertUnwindSafe(|| {
        let db = Database::open(&bytes).ok()?;
        let kind = directory(DesignKind::ScriptLibrary);
        let mut paths = FilePaths::default();
        let mut list = Vec::new();
        // Agents are such notes, too, but most of the others take longer to read.
        let is_script = |class: u16| NoteClass(class).of_element() == NoteClass::FILTER;
        for (note, element) in elements_of(&db, is_script).ok()? {
            if element.kind != DesignKind::ScriptLibrary {
                continue;
            }
            let files = element_files(&db, &note, &element, &mut Vec::new());
            let is_archive = |names: &[String]| names.last().is_some_and(|n| n.ends_with(".jar"));
            let archives = files.iter().filter(|(names, _)| is_archive(names));
            let classes = archives.filter_map(|(_, data)| ClassFiles::of_archive(data.clone()));
            let classes = classes.map(Rc::new).collect();
            let files: Vec<_> = files
                .iter()
                .map(|(names, _)| paths.next(kind, names))
                .collect();
            let mut codes = element.codes.iter();
            let code = codes.find(|c| c.language == CodeLanguage::LotusScript);
            let mut names = element.aliases.clone();
            names.push(element.title.clone());
            list.push(Library {
                names,
                path: files
                    .first()
                    .map_or(String::new(), |f| format!("{kind}/{}", f.join("/"))),
                source: code.map(|c| c.source.clone()),
                is_java: element.flags.contains('j'),
                classes,
            });
        }
        Some(list)
    }));
    read.ok()?
}

fn read_application(database: &Path) -> Option<Application> {
    let bytes = std::fs::read(database).ok()?;
    let read = catch_unwind(AssertUnwindSafe(|| {
        let db = Database::open(&bytes).ok()?;
        let elements = elements_of(&db, |class| !NoteClass(class).is_document()).ok()?;
        let elements: Vec<_> = elements.into_iter().map(|(_, element)| element).collect();
        Some(Application::of(&elements))
    }));
    read.ok()?
}

/// The elements of a database that have fields.
fn read_forms(database: &Path) -> Option<Vec<Form>> {
    let bytes = std::fs::read(database).ok()?;
    let read = catch_unwind(AssertUnwindSafe(|| {
        let db = Database::open(&bytes).ok()?;
        let has_fields = |class: u16| {
            let class = NoteClass(class).of_element();
            class == NoteClass::FORM || class == NoteClass::FIELD
        };
        let elements = elements_of(&db, has_fields).ok()?;
        let forms = elements.iter().map(|(_, element)| element);
        let forms = forms.filter(|e| KINDS.contains(&e.kind));
        Some(forms.map(Form::of_element).collect())
    }));
    read.ok()?
}

/// What an address means, such as `file:///c%3A/scripts/a.lss`.
fn place(uri: &str) -> Place {
    let Some((scheme, rest)) = uri.split_once(':') else {
        return Place::Unknown;
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let rest = decoded(rest);
    let path = match rest.strip_prefix("//") {
        // After an empty name of a computer, there is a path on this one.
        Some(path) if path.starts_with('/') => path,
        Some(_) => &rest,
        None => &rest,
    };
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &path[1..],
        _ => path,
    };
    match scheme.to_ascii_lowercase().as_str() {
        "file" => Place::File(PathBuf::from(path)),
        "nsf" => {
            let lower = path.to_ascii_lowercase();
            let ends = lower
                .match_indices(".nsf/")
                .chain(lower.match_indices(".ntf/"));
            let Some(end) = ends.map(|(at, _)| at + 4).min() else {
                return Place::Unknown;
            };
            Place::Database(PathBuf::from(&path[..end]), path[end + 1..].to_owned())
        }
        _ => Place::Unknown,
    }
}

fn is_same_path(a: &Path, b: &Path) -> bool {
    a == b || cfg!(windows) && slashes(a).to_lowercase() == slashes(b).to_lowercase()
}

fn is_same(a: &Place, b: &Place) -> bool {
    match (a, b) {
        (Place::Database(a, inside), Place::Database(b, other)) => {
            is_same_path(a, b) && inside == other
        }
        (Place::File(a), Place::File(b)) => is_same_path(a, b),
        _ => false,
    }
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A part of an address without its `%` codes.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        let code = code.filter(|c| c.iter().all(u8::is_ascii_hexdigit));
        let code = code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_core::{Locale, Timedate};
    use nsf_writer::{create_database, create_design, NewDesign, NewKind};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Output(Arc<Mutex<Vec<u8>>>);

    impl Write for Output {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The answers to messages after `initialize`, and how the server ended.
    fn talk(messages: &[Value]) -> (Vec<Value>, Result<(), String>) {
        talk_with(messages, IncludeFolders::default())
    }

    fn talk_with(messages: &[Value], includes: IncludeFolders) -> (Vec<Value>, Result<(), String>) {
        let begin = json!({ "id": 0, "method": "initialize", "params": {} });
        let all = std::iter::once(&begin).chain(messages);
        let input: String = all
            .map(Value::to_string)
            .map(|m| format!("Content-Length: {}\r\nContent-Type: x\r\n\r\n{m}", m.len()))
            .collect();
        let output = Output::default();
        let input = std::io::Cursor::new(input);
        let ended = serve(input, output.clone(), includes, Vec::new());
        let bytes = output.0.lock().unwrap().clone();
        let mut answers = &bytes[..];
        let answers = std::iter::from_fn(|| read_message(&mut answers));
        let answers: Vec<Value> = answers
            .map(|a| serde_json::from_slice(&a).unwrap())
            .collect();
        assert_eq!(
            answers[0]["result"]["capabilities"]["textDocumentSync"]["change"],
            1
        );
        (answers[1..].to_vec(), ended)
    }

    fn open(uri: &str, language: &str, text: &str) -> Value {
        let document = json!({ "uri": uri, "languageId": language, "version": 1, "text": text });
        json!({ "method": "textDocument/didOpen", "params": { "textDocument": document } })
    }

    fn change(uri: &str, version: u32, text: &str) -> Value {
        json!({ "method": "textDocument/didChange", "params": {
            "textDocument": { "uri": uri, "version": version },
            "contentChanges": [{ "text": text }],
        } })
    }

    /// The last mistakes of an address: line, place and severity.
    fn mistakes(answers: &[Value], uri: &str) -> Vec<(u64, u64, u64, u64)> {
        let mut shown = answers.iter().rev();
        let shown = shown.find(|a| a["params"]["uri"] == uri).expect(uri);
        let list = shown["params"]["diagnostics"].as_array().unwrap();
        let number = |v: &Value| v.as_u64().unwrap();
        let all = list.iter().map(|d| {
            let (start, end) = (&d["range"]["start"], &d["range"]["end"]);
            assert_eq!(start["line"], end["line"]);
            let (from, to) = (number(&start["character"]), number(&end["character"]));
            (number(&start["line"]), from, to, number(&d["severity"]))
        });
        all.collect()
    }

    const SCRIPT: &str = "Option Declare\nUse \"Tools\"\nSub Initialize\n    Call Twice(1)\n    \
                          Call Twise(1)\nEnd Sub\n";
    const TOOLS: &str = "Option Public\nSub Twice(n As Integer)\nEnd Sub\n";

    /// A directory, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let exe = std::env::current_exe().unwrap();
            let dir = exe.with_file_name(format!("nsf-lens-{name} \u{e4}-{}", std::process::id()));
            std::fs::create_dir_all(dir.join("agents")).unwrap();
            std::fs::create_dir_all(dir.join("script-libraries")).unwrap();
            Self(dir)
        }

        /// The address as an editor writes it.
        fn uri(&self, scheme: &str, path: &str) -> String {
            let whole = format!("{}/{path}", slashes(&self.0));
            let mut uri = format!("{scheme}:");
            uri += if scheme == "file" { "//" } else { "" };
            uri += if whole.starts_with('/') { "" } else { "/" };
            for byte in whole.bytes() {
                match byte {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' => {
                        uri.push(byte.into());
                    }
                    _ => uri += &format!("%{byte:02X}"),
                }
            }
            uri
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn answers_as_the_protocol_demands() {
        let (answers, ended) = talk(&[
            json!({ "method": "initialized", "params": {} }),
            json!({ "id": "a", "method": "textDocument/rename", "params": {} }),
            json!({ "method": "$/setTrace", "params": { "value": "off" } }),
            json!({ "id": 2, "method": "shutdown" }),
            json!({ "id": 3, "method": "shutdown" }),
            json!({ "method": "exit" }),
            json!({ "id": 4, "method": "shutdown" }),
        ]);
        assert_eq!(ended, Ok(()));
        assert_eq!(answers.len(), 3);
        assert_eq!(
            (&answers[0]["id"], &answers[0]["error"]["code"]),
            (&json!("a"), &json!(UNKNOWN_METHOD))
        );
        assert_eq!(
            answers[1],
            json!({ "jsonrpc": "2.0", "id": 2, "result": null })
        );
        assert_eq!(answers[2]["error"]["code"], INVALID_REQUEST);
        assert!(talk(&[json!({ "method": "exit" })]).1.is_err());
    }

    #[test]
    fn checks_while_the_user_types() {
        let uri = "untitled:Untitled-1";
        let wrong = "Sub Initialize\n    x = = 1\nEnd Sub\n";
        let (answers, _) = talk(&[
            open(uri, "lotusscript", "Sub Initialize\n"),
            change(uri, 2, "Sub Initialize\n    x\n"),
            change(uri, 3, wrong),
        ]);
        assert_eq!(answers.last().unwrap()["params"]["version"], 3);
        assert_eq!(mistakes(&answers, uri), [(1, 8, 9, 1)]);
        let close = json!({ "method": "textDocument/didClose", "params": { "textDocument": { "uri": uri } } });
        let (answers, _) = talk(&[open(uri, "lotusscript", wrong), close]);
        assert_eq!(mistakes(&answers, uri), []);
        let (answers, _) = talk(&[open(uri, "javascript", wrong)]);
        assert_eq!(answers, [] as [Value; 0]);
    }

    #[test]
    fn checks_javascript() {
        let shown = |uri: &str, language: &str, text: &str| {
            let (answers, _) = talk(&[open(uri, language, text)]);
            (!answers.is_empty()).then(|| mistakes(&answers, uri))
        };
        let library = "nsf:/C%3A/a.nsf/script-libraries/Tools.js";
        let wrong = "var a = 1;\nvar b = (1;\n";
        assert_eq!(
            shown(library, "javascript", wrong),
            Some(vec![(1, 10, 11, 1)])
        );
        assert_eq!(shown(library, "javascript", "var a = 1;"), Some(vec![]));
        let server = "file:///c%3A/design/Tools.jss";
        let typed = "var doc:NotesDocument = null;\n@UserName(";
        assert_eq!(shown(server, "x", typed), Some(vec![(1, 9, 10, 1)]));
        let page = "file:///c%3A/design/xpages/Home.xsp";
        let text = "<xp:text xmlns:xp=\"a\"\n  value=\"#{javascript:a b}\"/>";
        assert_eq!(shown(page, "xml", text), Some(vec![(1, 24, 25, 1)]));
        // It is no XML, and there can be no other mistakes of this kind.
        let text = "<xp:text>\n</xp:panel>";
        assert_eq!(shown(page, "xml", text), Some(vec![(0, 1, 8, 1)]));
        // Files that have nothing to do with Notes.
        assert_eq!(shown("file:///c%3A/web/App.js", "javascript", wrong), None);

        let form = "nsf:/C%3A/a.nsf/forms/Order.txt";
        let text = "title: Order\n\n---- form, onLoad (JavaScript) ----\nif (a {\n\n\
                    ---- LotusScript ----\nSub Click\n    x = = 1\nEnd Sub\n";
        let found = vec![(3, 6, 7, 1), (7, 8, 9, 1)];
        assert_eq!(shown(form, "nsf-design", text), Some(found));
    }

    #[test]
    fn finds_libraries_next_to_a_file() {
        let folder = Folder::new("lsp-files");
        let uri = folder.uri("file", "agents/a.lss");
        let library = folder.uri("file", "script-libraries/Tools.lss");
        // Without the library, unknown names are no mistakes.
        let (answers, _) = talk(&[open(&uri, "lotusscript", SCRIPT)]);
        assert_eq!(mistakes(&answers, &uri), [(1, 4, 11, 3)]);
        std::fs::write(folder.0.join("script-libraries/Tools.lss"), TOOLS).unwrap();
        let (answers, _) = talk(&[open(&uri, "lotusscript", SCRIPT)]);
        assert_eq!(mistakes(&answers, &uri), [(4, 9, 14, 1)]);
        // Of one with Java code, only the files of Java are there.
        let shapes = folder.0.join("script-libraries/Shapes");
        std::fs::create_dir(&shapes).unwrap();
        let script = "Option Declare\nUse \"Shapes\"\nSub Initialize\n    \
                      Dim s As New JavaSession\n    Print x\nEnd Sub\n";
        let (answers, _) = talk(&[open(&uri, "lotusscript", script)]);
        assert_eq!(mistakes(&answers, &uri)[0], (1, 4, 12, 3));
        std::fs::write(shapes.join("%%source%%.jar"), "").unwrap();
        let (answers, _) = talk(&[open(&uri, "lotusscript", script)]);
        assert_eq!(mistakes(&answers, &uri), [(4, 10, 11, 1)]);
        // What is open in the editor is newer than the file.
        let new = TOOLS.replace("Twice", "Twise");
        let both = [
            open(&library, "lotusscript", TOOLS),
            open(&uri, "lotusscript", SCRIPT),
        ];
        let (answers, _) = talk(&[&both[..], &[change(&library, 2, &new)]].concat());
        assert_eq!(mistakes(&answers, &uri), [(3, 9, 14, 1)]);
    }

    /// The suggestions at the `^` of a script, in their order.
    fn suggested(uri: &str, script: &str, includes: IncludeFolders) -> Vec<Value> {
        let before = &script[..script.find('^').unwrap()];
        let line = before.matches('\n').count();
        let character = before.rsplit('\n').next().unwrap().len();
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let ask = json!({ "id": 7, "method": "textDocument/completion", "params": params });
        let document = open(uri, "lotusscript", &script.replace('^', ""));
        let (answers, _) = talk_with(&[document, ask], includes);
        let answer = answers.iter().find(|a| a["id"] == 7).unwrap();
        let mut list = answer["result"].as_array().unwrap().clone();
        list.sort_by_key(|i| i["sortText"].as_str().unwrap().to_owned());
        list
    }

    fn labels(list: &[Value]) -> Vec<&str> {
        let labels = list.iter().map(|i| i["label"].as_str().unwrap());
        labels.collect()
    }

    #[test]
    fn suggests_java() {
        use crate::java_classes::tests::{corner, module_info, modules, SHAPES};

        let folder = Folder::new("lsp-java");
        let shapes = folder.0.join("script-libraries/Shapes");
        std::fs::create_dir(&shapes).unwrap();
        std::fs::write(shapes.join("%%object%%.jar"), SHAPES).unwrap();
        // Like the program folder of Notes.
        std::fs::create_dir_all(folder.0.join("jvm/lib")).unwrap();
        let (info, class) = (module_info(), corner());
        let machine = modules(&[
            ("m", "", "module-info", "class", &info),
            ("m", "open", "Corner", "class", &class),
        ]);
        std::fs::write(folder.0.join("jvm/lib/modules"), machine).unwrap();
        // The library with Java is used by another one.
        let tools = "Option Public\nUse \"Shapes\"\n";
        std::fs::write(folder.0.join("script-libraries/Tools.lss"), tools).unwrap();

        let uri = folder.uri("file", "agents/a.lss");
        let ask = |line: &str| {
            let script = format!(
                "Use \"Tools\"\nSub Initialize\nDim s As New JavaSession, o As JavaObject\n\
                 Set o = s.GetClass(\"Shape\").CreateObject(\"()V\")\n{line}\nEnd Sub\n"
            );
            suggested(&uri, &script, IncludeFolders::new(vec![folder.0.clone()]))
        };
        let classes = ask("Print s.GetClass(\"Sh^ip\").ClassName");
        assert_eq!(labels(&classes), ["Shape", "Shape$Corner", "open/Corner"]);
        assert_eq!(
            classes[0]["textEdit"],
            json!({
                "range": {
                    "start": { "line": 4, "character": 18 },
                    "end": { "line": 4, "character": 22 },
                },
                "newText": "Shape",
            })
        );
        assert_eq!(classes[0]["kind"], 7);
        assert_eq!(
            labels(&ask("Print s.GetClass(\"open.^\")"))[2],
            "open.Corner"
        );
        let members = ask("Print o.next.self().^");
        assert_eq!(members[0]["label"], "area");
        assert_eq!(members[0]["documentation"], "int area(int)\nint area()");
        assert_eq!(
            labels(&ask(
                "Print s.GetClass(\"open/Corner\").CreateObject(\"^\")"
            )),
            ["()V"]
        );
        assert_eq!(ask("Print x.^"), [] as [Value; 0]);
        assert!(!labels(&ask("Print ^")).contains(&"area"));
        // An unknown document, or a place that does not exist.
        for params in [
            json!({ "textDocument": { "uri": "x" }, "position": { "line": 0, "character": 0 } }),
            json!({ "textDocument": { "uri": &uri }, "position": { "line": 99, "character": 9 } }),
            json!({}),
        ] {
            let ask = json!({ "id": 7, "method": "textDocument/completion", "params": params });
            let (answers, _) = talk(&[open(&uri, "lotusscript", "s.\n"), ask]);
            // The mistakes in the document can come first.
            let answer = answers.iter().find(|a| a["id"] == 7).unwrap();
            assert_eq!(answer["result"], json!([]));
        }
    }

    #[test]
    fn suggests_names_and_arguments() {
        let folder = Folder::new("lsp-names");
        let tools = "Option Public\nFunction Twice(Number As Integer) As Long\nEnd Function\n";
        std::fs::write(folder.0.join("script-libraries/Tools.lss"), tools).unwrap();
        std::fs::write(folder.0.join("agents/b.lss"), "").unwrap();
        let uri = folder.uri("file", "agents/a.lss");
        let ask = |line: &str| {
            let script = format!(
                "Use \"Tools\"\nSub Initialize\nDim s As New NotesSession\n{line}\nEnd Sub\n"
            );
            suggested(&uri, &script, IncludeFolders::default())
        };
        let names = ask("Print Tw^");
        let twice = names.iter().find(|n| n["label"] == "Twice").unwrap();
        assert_eq!(twice["kind"], 3);
        assert_eq!(twice["detail"], "Function Twice(Number As Integer) As Long");
        assert_eq!(twice["documentation"], "From Tools");
        assert_eq!(names[0]["label"], "s");
        assert!(labels(&ask("s.^")).contains(&"CurrentDatabase"));
        let library = suggested(&uri, "Use \"^\"", IncludeFolders::default());
        assert_eq!(labels(&library), ["Tools"]);

        let script = "Use \"Tools\"\nSub Initialize\nPrint Twice(\nEnd Sub\n";
        let ask = |character: usize| {
            let params = json!({
                "textDocument": { "uri": uri },
                "position": { "line": 2, "character": character },
            });
            let ask = json!({ "id": 7, "method": "textDocument/signatureHelp", "params": params });
            let (answers, _) = talk(&[open(&uri, "lotusscript", script), ask]);
            answers.iter().find(|a| a["id"] == 7).unwrap()["result"].clone()
        };
        assert_eq!(
            ask(12),
            json!({
                "signatures": [{
                    "label": "Function Twice(Number As Integer) As Long",
                    "parameters": [{ "label": [15, 32] }],
                }],
                "activeSignature": 0,
                "activeParameter": 0,
            })
        );
        assert_eq!(ask(5), Value::Null);
    }

    #[test]
    fn suggests_fields_of_forms() {
        let folder = Folder::new("lsp-fields");
        std::fs::create_dir(folder.0.join("forms")).unwrap();
        let form = |title: &str, field: &str| {
            format!("title: {title}\n\n---- text ----\n[{field}]\n\n---- fields ----\n{field}: text, editable\n")
        };
        std::fs::write(folder.0.join("forms/Order.txt"), form("Order", "Customer")).unwrap();
        std::fs::write(folder.0.join("forms/Memo.txt"), form("Memo", "Topic")).unwrap();
        let script = "Sub Initialize\nDim d As NotesDocument\nPrint d.^\nEnd Sub\n";
        let agent = folder.uri("file", "agents/a.lss");
        let in_file = suggested(&agent, script, IncludeFolders::default());
        let customer = in_file.iter().find(|i| i["label"] == "Customer").unwrap();
        assert_eq!(
            (&customer["kind"], &customer["detail"]),
            (&json!(5), &json!("text"))
        );
        assert_eq!(customer["documentation"], "From Order");
        assert!(labels(&in_file).contains(&"Topic"));

        // The same from a database.
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let raw = create_database("Test", now).unwrap();
        let texts = [("Order", "Customer"), ("Memo", "Topic")].map(|(t, f)| (t, form(t, f)));
        let new = texts.each_ref().map(|(title, text)| NewDesign {
            kind: NewKind::Form,
            title,
            contents: text.as_bytes(),
        });
        let db = Database::open(&raw).unwrap();
        let (raw, _) = create_design(&db, &new, &Locale::us(), now).unwrap();
        std::fs::write(folder.0.join("a.nsf"), raw).unwrap();
        let agent = folder.uri("nsf", "a.nsf/agents/a.lss");
        let stored = suggested(&agent, script, IncludeFolders::default());
        assert_eq!(labels(&stored), labels(&in_file));

        // The form in the editor has another field, which comes first in its own script.
        let text = form("Order", "Number");
        let text = format!("{text}\n---- LotusScript ----\n{}", script.replace('^', ""));
        let line = text.lines().position(|l| l == "Print d.").unwrap();
        let uri = folder.uri("nsf", "a.nsf/forms/Order.txt");
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": 8 },
        });
        let ask = json!({ "id": 7, "method": "textDocument/completion", "params": params });
        let (answers, _) = talk(&[open(&uri, "nsf-design", &text), ask]);
        let answer = answers.iter().find(|a| a["id"] == 7).unwrap();
        let mut list = answer["result"].as_array().unwrap().clone();
        list.retain(|i| i["kind"] == 5);
        list.sort_by_key(|i| i["sortText"].as_str().unwrap().to_owned());
        assert_eq!(labels(&list)[..2], ["Number", "Topic"]);
        assert!(!labels(&list).contains(&"Customer"));
    }

    #[test]
    fn finds_libraries_in_the_database() {
        let folder = Folder::new("lsp-database");
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let raw = create_database("Test", now).unwrap();
        let new = NewDesign {
            kind: NewKind::LotusScriptLibrary,
            title: "Tools",
            contents: TOOLS.as_bytes(),
        };
        let db = Database::open(&raw).unwrap();
        let (raw, _) = create_design(&db, &[new], &Locale::us(), now).unwrap();
        std::fs::write(folder.0.join("a.nsf"), raw).unwrap();

        let agent = folder.uri("nsf", "a.nsf/agents/Clean up.lss");
        let libraries = suggested(&agent, "Use \"^", IncludeFolders::default());
        assert_eq!(labels(&libraries), ["Tools"]);
        let (answers, _) = talk(&[open(&agent, "lotusscript", SCRIPT)]);
        assert_eq!(mistakes(&answers, &agent), [(4, 9, 14, 1)]);
        let library = folder.uri("nsf", "a.nsf/script-libraries/Tools.lss");
        let new = TOOLS.replace("Twice", "Twise");
        let both = [
            open(&agent, "lotusscript", SCRIPT),
            open(&library, "lotusscript", &new),
        ];
        let (answers, _) = talk(&both);
        assert_eq!(mistakes(&answers, &agent), [(3, 9, 14, 1)]);
        // A database has all its libraries, so another one is a mistake.
        let (answers, _) = talk(&[open(
            &agent,
            "lotusscript",
            &SCRIPT.replace("Tools", "Took"),
        )]);
        assert_eq!(mistakes(&answers, &agent), [(1, 4, 10, 1)]);

        let form = folder.uri("nsf", "a.nsf/forms/Order.txt");
        let text = format!(
            "title: Order\n\n---- LotusScript ----\n{SCRIPT}\n---- form (formula) ----\n1 +\n"
        );
        let (answers, _) = talk(&[open(&form, "nsf-design", &text)]);
        assert_eq!(mistakes(&answers, &form), [(7, 9, 14, 1)]);
    }

    #[test]
    fn includes_come_from_near_only() {
        let folder = Folder::new("lsp-include");
        std::fs::write(folder.0.join("agents/constants.lss"), "Const NEAR = 1\n").unwrap();
        std::fs::write(folder.0.join("far.lss"), "Const NEAR = 1\n").unwrap();
        let uri = folder.uri("file", "agents/a.lss");
        let script = |name: &str| {
            format!("Option Declare\n%INCLUDE \"{name}\"\nSub Initialize\n    Print NEAR, FAR\nEnd Sub\n")
        };
        let (answers, _) = talk(&[open(&uri, "lotusscript", &script("constants.lss"))]);
        assert_eq!(mistakes(&answers, &uri), [(3, 16, 19, 1)]);
        for name in ["../far.lss", "//computer/share/far.lss", "none.lss"] {
            let (answers, _) = talk(&[open(&uri, "lotusscript", &script(name))]);
            let found = mistakes(&answers, &uri);
            assert_eq!(found.len(), 1, "{name}");
            assert_eq!((found[0].0, found[0].3), (1, 3), "{name}");
        }
        // The directories of the user come after that, also for databases.
        let includes = || IncludeFolders::new(vec![folder.0.clone()]);
        for uri in [&uri, &folder.uri("nsf", "a.nsf/agents/a.lss")] {
            let document = open(uri, "lotusscript", &script("far"));
            let (answers, _) = talk_with(&[document], includes());
            assert_eq!(mistakes(&answers, uri), [(3, 16, 19, 1)]);
        }
    }

    #[test]
    fn reads_addresses() {
        let database = |path: &str, inside: &str| Place::Database(path.into(), inside.into());
        assert_eq!(
            place("file:///c%3A/a%20b/x.lss"),
            Place::File("c:/a b/x.lss".into())
        );
        assert_eq!(
            place("file:///home/x.lss"),
            Place::File("/home/x.lss".into())
        );
        assert_eq!(
            place("file://server/share/x.lss"),
            Place::File("//server/share/x.lss".into())
        );
        assert_eq!(
            place("nsf:/C%3A/d/a.nsf/forms/A.nsf/b.txt"),
            database("C:/d/a.nsf", "forms/A.nsf/b.txt")
        );
        assert_eq!(
            place("nsf:/d/A.NTF/agents/x.lss"),
            database("/d/A.NTF", "agents/x.lss")
        );
        assert_eq!(place("nsf:/d/a.txt"), Place::Unknown);
        assert_eq!(place("untitled:a.lss"), Place::Unknown);
        assert_eq!(decoded("%c3%a4%zz%"), "\u{e4}%zz%");
    }
}

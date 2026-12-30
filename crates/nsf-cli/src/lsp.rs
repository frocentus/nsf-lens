//! `nsf-lens lsp`: a language server, with which editors show mistakes in
//! LotusScript and JavaScript while they are written. The messages are those of the Language
//! Server Protocol 3.17, on the standard input and output.
//!
//! Script libraries are looked for in the database of an address such as
//! `nsf:/C:/Databases/orders.nsf/agents/Clean.lss`, or next to a file.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use nsf_core::{CodeLanguage, Database, DesignKind, NoteClass};
use nsf_writer::{
    check_design_javascript, check_file_javascript, include_path, Found, IncludeFolders,
    ScriptChecker, ScriptProblem, Severity, Sources,
};
use serde_json::{json, Value};

use crate::attachments::safe_path;
use crate::design::{directory, element_files, elements_of, FilePaths};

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
        let server =
            server.spawn_scoped(scope, move || Server::new(output, includes).run(&messages));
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
    /// A script, or an XPage with scripts.
    JavaScript,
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
}

struct Libraries {
    state: (Option<SystemTime>, u64),
    list: Rc<Vec<Library>>,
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
}

impl<W: Write> Server<W> {
    fn new(output: W, includes: IncludeFolders) -> Self {
        Self {
            output,
            includes,
            is_initialized: false,
            is_shut_down: false,
            documents: Vec::new(),
            waiting: VecDeque::new(),
            checker: ScriptChecker::default(),
            databases: RefCell::default(),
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

    fn check(&mut self, uri: &str) -> std::io::Result<()> {
        let Some(document) = self.documents.iter().find(|d| d.uri == uri) else {
            return Ok(());
        };
        let sources = Neighbours {
            place: &document.place,
            documents: &self.documents,
            databases: &self.databases,
            includes: &self.includes,
        };
        // An unexpected mistake of the program must not end it.
        let text = &document.text;
        let found = catch_unwind(AssertUnwindSafe(|| match document.contents {
            Contents::LotusScript => self.checker.check_script(text, &sources),
            Contents::JavaScript => check_file_javascript(document.place.path(), text),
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
    path.ends_with(".jss") || path.ends_with(".xsp") || path.ends_with(".js") && is_library
}

/// Finds the scripts that another one uses.
struct Neighbours<'a> {
    place: &'a Place,
    documents: &'a [Document],
    databases: &'a RefCell<HashMap<PathBuf, Libraries>>,
    includes: &'a IncludeFolders,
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
        };
        let mut databases = self.databases.borrow_mut();
        databases.insert(database.to_owned(), libraries);
        Some(list)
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
                let directory = file.parent();
                // `nsf-lens design` writes them to a directory of their own.
                let other = directory.and_then(Path::parent);
                let other = other.map(|d| d.join("script-libraries"));
                let mut directories = directory.map(Path::to_owned).into_iter().chain(other);
                let find = |directory: PathBuf| match self.read(directory.join(&name)) {
                    Some(source) => Some(Found::Source(source)),
                    None => has_java(&directory.join(&java)).then_some(Found::Java),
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
        let is_script = |class: u16| class & 0x7FFF == NoteClass::FILTER;
        for (note, element) in elements_of(&db, is_script).ok()? {
            if element.kind != DesignKind::ScriptLibrary {
                continue;
            }
            let files = element_files(&db, &note, &element, &mut Vec::new());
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
            });
        }
        Some(list)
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

fn is_same(a: &Place, b: &Place) -> bool {
    let is_same_path = |a: &Path, b: &Path| {
        a == b || cfg!(windows) && slashes(a).to_lowercase() == slashes(b).to_lowercase()
    };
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
        let ended = serve(std::io::Cursor::new(input), output.clone(), includes);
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
            json!({ "id": "a", "method": "textDocument/hover", "params": {} }),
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
        let text = "<xp:text\n  value=\"#{javascript:a b}\"/>";
        assert_eq!(shown(page, "xml", text), Some(vec![(1, 24, 25, 1)]));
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

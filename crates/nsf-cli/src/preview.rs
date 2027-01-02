//! `nsf-lens preview`: shows a database in the browser, with the web server that is a part of
//! the Notes client, and without Notes or Designer.
//!
//! The server gets a data directory of its own, in which it finds copies of the database, of the
//! web files and plugins of the client, and an empty address book. So nothing changes in the
//! data directory of Notes, nor in the database itself.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use nsf_core::{
    AccessControlList, AccessLevel, AclEntry, Database, DesignKind, DesignSource, EntryKind,
    ResolvedNote,
};

use crate::attachments::printable;
use crate::design::{directory, element_files, elements, FilePaths};
use crate::html::percent_encoded;

/// The first port to try. That of the preview of Designer is the one before.
const PORT: u16 = 8193;
const PORTS: u16 = 20;
const START: Duration = Duration::from_secs(180);
/// How long an earlier server can take to end.
const PATIENCE: Duration = Duration::from_secs(5);
/// Whoever has not logged in has this name.
const VISITOR: &str = "Anonymous";
/// A file that says to whom the data directory belongs.
const MARK: &str = "nsf-lens-preview.txt";
const MARK_TEXT: &str = "This data directory belongs to the command `preview` of nsf-lens, which \
                         makes it again when it is missing.\r\n";
const COPIES: &str = "copies";
const WEB_FILES: [&str; 6] = ["html", "icons", "js", "java", "jakarta", "template"];
const PLUGINS: &str = "domino/workspace/applications/eclipse";
/// What the server takes from the settings of the client, by the start of the name.
const SETTINGS: [&str; 5] = [
    "Timezone",
    "DST",
    "HTTPJVMMaxHeap",
    "ContentLanguage",
    "Region",
];

pub struct Request<'a> {
    pub path: &'a Path,
    pub from: &'a [PathBuf],
    pub ini: Option<PathBuf>,
    /// A file of the design or an address, or the page that is likely the first one.
    pub page: Option<&'a str>,
    pub access: Option<AccessLevel>,
    pub port: Option<u16>,
    pub data: Option<PathBuf>,
    pub browser: bool,
}

type Element = (ResolvedNote, DesignSource);

enum Event {
    /// The user wants to see the current state, perhaps of another page.
    Enter(String),
    /// A line of the server, or the start of one that waits for an answer.
    Line(String),
    Question(String),
}

pub fn run(request: &Request<'_>) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("the preview needs Windows with an installed Notes client".into());
    }
    let client = request.from.iter().find(|f| f.join("nhttp.exe").is_file());
    let client = client.ok_or(
        "the preview needs a Notes client with its web server nhttp.exe: name its program \
         directory with --from",
    )?;
    // Before anything is started, in case that something is wrong with it.
    let mut page = request.page.map(str::to_owned);
    let mut shown = Shown::read(request, page.as_deref())?;
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let client = &here.join(client);
    let data = match &request.data {
        Some(data) => here.join(data),
        None => default_data()?,
    };
    let _lock = prepare(&data)?;
    let ini = match &request.ini {
        Some(ini) => ini.clone(),
        None => nsf_writer::signing::settings(client, local_data())
            .ok_or("the client has no notes.ini: name it with --ini")?,
    };
    let settings = Settings::read(&ini)?;
    let port = free_port(request.port)?;
    println!("Preparing the web server in {}", data.display());
    settings.copy_files(&data)?;
    settings.write(&data, client, port)?;
    let name = copy_name(request.path);
    let mut number = 1;
    shown.write(&data, number, &name)?;

    let (send, events) = channel();
    let job = Job::new()?;
    println!("Starting the web server of Notes, which can take a minute");
    let mut server = start(client, &data, &job, send.clone())?;
    wait(&mut server, port, &events, &data)?;
    std::thread::spawn(move || read_enter(&send));
    let address =
        |number: u32, page: &str| format!("http://localhost:{port}/{COPIES}/{number}/{name}{page}");
    let mut current = address(number, &shown.page);
    tell(&current, request.browser);
    println!(
        "Enter shows the current state of the database, and with the path of a file before it, \
         that page. Ctrl+C ends the preview."
    );
    loop {
        match events.recv_timeout(Duration::from_millis(500)) {
            Ok(Event::Enter(other)) => {
                if !other.is_empty() {
                    page = Some(other);
                }
                match Shown::read(request, page.as_deref()) {
                    Ok(new) => {
                        // The server still has the former copy open.
                        if new.source != shown.source {
                            number += 1;
                            new.write(&data, number, &name)?;
                        }
                        shown = new;
                        current = address(number, &shown.page);
                        tell(&current, request.browser);
                    }
                    // The database can be written right now, for instance.
                    Err(e) => eprintln!("nsf-lens: {}", printable(&e)),
                }
            }
            Ok(Event::Line(line)) => {
                if let Some(line) = worth_reading(&line) {
                    println!("{}", printable(line));
                }
            }
            Ok(Event::Question(text)) => ask(&text),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
        if let Some(status) = server.try_wait().map_err(|e| e.to_string())? {
            return Err(format!(
                "the web server ended with {status}; {}",
                log_hint(&data)
            ));
        }
    }
}

fn tell(address: &str, browser: bool) {
    println!("{address}");
    if !browser {
        return;
    }
    // Unlike `start`, this takes every address as it is.
    let opened = Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", address])
        .spawn();
    if let Err(e) = opened {
        eprintln!("nsf-lens: the browser cannot be opened: {e}");
    }
}

fn ask(text: &str) {
    print!("{}", printable(text));
    let _ = std::io::stdout().flush();
}

fn read_enter(send: &Sender<Event>) {
    let mut line = String::new();
    while matches!(std::io::stdin().read_line(&mut line), Ok(length) if length > 0) {
        let page = line.trim().to_owned();
        line.clear();
        if send.send(Event::Enter(page)).is_err() {
            return;
        }
    }
}

/// The database as it goes to the web server.
struct Shown {
    /// As it is in the file.
    source: Vec<u8>,
    /// With what the preview needs.
    bytes: Vec<u8>,
    /// What follows the name of the database in the address.
    page: String,
}

impl Shown {
    fn read(request: &Request<'_>, page: Option<&str>) -> Result<Self, String> {
        let name = request.path.display();
        let error = |e: nsf_core::Error| format!("{name}: {e}");
        let source = fs::read(request.path).map_err(|e| format!("cannot read {name}: {e}"))?;
        let db = Database::open(&source).map_err(error)?;
        let elements = elements(&db)?;
        let page = match page {
            Some(page) => page_of(&db, &elements, page)?,
            None => first_page(&db, &elements).unwrap_or_default(),
        };
        let unsigned = unsigned(&db, &elements).map_err(error)?;
        if unsigned > 0 {
            println!(
                "Note: {unsigned} XPage(s), custom control(s) or Java file(s) have no signature. \
                 The web server refuses them with the error 403 until you sign the database."
            );
        }
        let list = db.access_control_list().map_err(error)?;
        let changed = match (list, request.access) {
            (Some(list), Some(level)) => Some(with_access(list, level)),
            (Some(list), None) => {
                if access_of_visitors(&list) < AccessLevel::Reader {
                    println!(
                        "Note: visitors without a name may not read this database. With --access \
                         reader, they may do so in the preview."
                    );
                }
                None
            }
            (None, _) => None,
        };
        let now = nsf_writer::edit::now().map_err(error)?;
        let changed = changed.map(|list| nsf_writer::set_access_control_list(&db, &list, now));
        let changed = changed.transpose().map_err(error)?;
        let bytes = changed.unwrap_or_else(|| source.clone());
        let db = Database::open(&bytes).map_err(error)?;
        let complete = nsf_writer::add_design_index(&db, now).map_err(error)?;
        Ok(Self {
            bytes: complete.unwrap_or(bytes),
            source,
            page,
        })
    }

    fn write(&self, data: &Path, number: u32, name: &str) -> Result<(), String> {
        let folder = data.join(COPIES).join(number.to_string());
        make_folder(&folder)?;
        let path = folder.join(name);
        fs::write(&path, &self.bytes).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// The name of the copy: short, and without characters that mean something in an address.
fn copy_name(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let stem = stem.strip_suffix(".work").unwrap_or(&stem);
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let name: String = stem
        .chars()
        .map(|c| if is_plain(c) { c } else { '-' })
        .take(40)
        .collect();
    match name.is_empty() {
        true => "database.nsf".into(),
        false => format!("{name}.nsf"),
    }
}

/// The address of an element within its database, if browsers can show it.
fn address_of(element: &DesignSource) -> Option<String> {
    let command = match element.kind {
        DesignKind::XPage if element.title.ends_with(".xsp") => {
            return Some(format!("/{}", percent_encoded(&element.title)));
        }
        DesignKind::Form => "OpenForm",
        DesignKind::Page => "OpenPage",
        DesignKind::View | DesignKind::Folder => "OpenView",
        DesignKind::Frameset => "OpenFrameset",
        DesignKind::Agent => "OpenAgent",
        DesignKind::Image | DesignKind::StyleSheet | DesignKind::File => "OpenFileResource",
        _ => return None,
    };
    let name = element.aliases.last().unwrap_or(&element.title);
    Some(format!("/{}?{command}", percent_encoded(name)))
}

/// `page` is the path of a file as in the exported design, or what follows the name of the
/// database in the address.
fn page_of(db: &Database, elements: &[Element], page: &str) -> Result<String, String> {
    let wanted = page.replace('\\', "/");
    let mut paths = FilePaths::default();
    let kinds: Vec<_> = elements.iter().map(|e| directory(e.1.kind)).collect();
    let is_file = |p: &str| {
        p.split_once('/')
            .is_some_and(|(kind, _)| kinds.contains(&kind))
    };
    if !is_file(&wanted) {
        let page = page.trim_start_matches('/');
        let is_plain = page.chars().all(|c| c.is_ascii_graphic());
        return match is_plain {
            true => Ok(format!("/{page}")),
            false => Err(format!(
                "{page} is no address: it needs %20 for a space and so on"
            )),
        };
    }
    for ((note, element), kind) in elements.iter().zip(&kinds) {
        for (names, _) in element_files(db, note, element, &mut Vec::new()) {
            let path = format!("{kind}/{}", paths.next(kind, &names).join("/"));
            if path.to_lowercase() == wanted.to_lowercase() {
                return Ok(address_of(element)
                    .or_else(|| first_page(db, elements))
                    .unwrap_or_default());
            }
        }
    }
    Err(format!("the design has no file {page}"))
}

/// The element that the database opens in browsers, as its properties say: such as
/// `XPage "start.xsp"`.
fn launched<'a>(elements: &'a [Element], properties: &str) -> Option<&'a DesignSource> {
    let value = |name: &str| properties.lines().find_map(|l| l.strip_prefix(name));
    let browsers = value("open in browsers: ").filter(|v| *v != "as in Notes");
    let (kind, name) = browsers
        .or_else(|| value("open in Notes: "))?
        .split_once(" \"")?;
    let name = name.strip_suffix('"')?;
    let kind = match kind {
        "XPage" => DesignKind::XPage,
        "page" => DesignKind::Page,
        "frameset" => DesignKind::Frameset,
        _ => return None,
    };
    let is_named = |e: &&DesignSource| {
        let mut names = e.aliases.iter().chain([&e.title]);
        e.kind == kind && names.any(|n| n.eq_ignore_ascii_case(name))
    };
    elements.iter().map(|e| &e.1).find(is_named)
}

/// What people most likely want to see: what the database opens, or else an XPage with a usual
/// name, any XPage, or a view.
fn first_page(db: &Database, elements: &[Element]) -> Option<String> {
    let of = |kind: DesignKind| elements.iter().filter(move |e| e.1.kind == kind);
    let properties = of(DesignKind::Properties).flat_map(|(note, element)| {
        let files = element_files(db, note, element, &mut Vec::new());
        files.into_iter().map(|f| f.1)
    });
    let properties: Vec<String> = properties
        .map(|data| String::from_utf8_lossy(&data).into_owned())
        .collect();
    let launched = properties.iter().find_map(|p| launched(elements, p));
    let of = |kind: DesignKind| of(kind).map(|e| &e.1);
    let usual = [
        "home.xsp",
        "index.xsp",
        "default.xsp",
        "main.xsp",
        "start.xsp",
    ];
    let usual = usual
        .iter()
        .find_map(|name| of(DesignKind::XPage).find(|e| e.title.eq_ignore_ascii_case(name)));
    let found = launched
        .or(usual)
        .or_else(|| of(DesignKind::XPage).find(|e| e.title.ends_with(".xsp")))
        .or_else(|| of(DesignKind::View).find(|e| !e.title.starts_with('(')))
        .or_else(|| of(DesignKind::View).next());
    found.and_then(address_of)
}

/// How many elements with code for the web server have no signature.
fn unsigned(db: &Database, elements: &[Element]) -> nsf_core::Result<usize> {
    let names = db.bucket_descriptor_block()?;
    let is_signed = |note: &ResolvedNote| {
        let items = db.note_items(note);
        let mut items = items.iter();
        let name = |id| names.as_ref().and_then(|names| names.name(id));
        items.any(|i| name(i.name_id).is_some_and(|n| n == "$Signature"))
    };
    let runs = |element: &DesignSource| match element.kind {
        DesignKind::XPage | DesignKind::CustomControl | DesignKind::Java => {
            !element.classes.is_empty()
        }
        _ => false,
    };
    let unsigned = elements.iter().filter(|(n, e)| runs(e) && !is_signed(n));
    Ok(unsigned.count())
}

fn is_visitor(entry: &AclEntry) -> bool {
    entry.name.eq_ignore_ascii_case(VISITOR)
}

fn access_of_visitors(list: &AccessControlList) -> AccessLevel {
    let own = list.entries.iter().find(|e| is_visitor(e));
    own.unwrap_or(&list.default).level
}

fn with_access(mut list: AccessControlList, level: AccessLevel) -> AccessControlList {
    list.entries.retain(|e| !is_visitor(e));
    let entry = AclEntry::new(VISITOR, level, EntryKind::Unspecified);
    list.entries.push(entry);
    list
}

fn default_data() -> Result<PathBuf, String> {
    let local = local_data().ok_or("there is no LOCALAPPDATA: name a directory with --data")?;
    Ok(local.join("nsf-lens").join("preview"))
}

fn local_data() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").filter(|l| !l.is_empty());
    local.map(Into::into)
}

fn make_folder(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Makes the data directory, or takes the one of an earlier preview. It stays locked as long as
/// the file is open.
fn prepare(data: &Path) -> Result<fs::File, String> {
    let error = |e: std::io::Error| format!("{}: {e}", data.display());
    make_folder(data)?;
    let mark = data.join(MARK);
    if !mark.is_file() {
        // Never the data directory of Notes, or another one with files.
        if fs::read_dir(data).map_err(error)?.next().is_some() {
            return Err(format!(
                "{} has other files: the preview needs a directory of its own",
                data.display()
            ));
        }
        fs::write(&mark, MARK_TEXT).map_err(error)?;
    }
    // One that was ended just now may need a moment.
    let lock = patiently(|| locked(&data.join("preview.lock"))).map_err(|e| {
        format!(
            "another preview is running with {}: end it first, or name another directory with \
             --data ({e})",
            data.display()
        )
    })?;
    let copies = data.join(COPIES);
    if copies.is_dir() {
        patiently(|| fs::remove_dir_all(&copies)).map_err(|e| {
            format!("the copies of the last preview cannot be removed, is its server running? {e}")
        })?;
    }
    Ok(lock)
}

fn patiently<T>(mut action: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let started = Instant::now();
    loop {
        match action() {
            Err(_) if started.elapsed() < PATIENCE => {
                std::thread::sleep(Duration::from_millis(200));
            }
            result => return result,
        }
    }
}

#[cfg(windows)]
fn locked(path: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    options.share_mode(0).open(path)
}

#[cfg(not(windows))]
fn locked(path: &Path) -> std::io::Result<fs::File> {
    fs::File::create(path)
}

fn free_port(wanted: Option<u16>) -> Result<u16, String> {
    let is_free = |port: &u16| TcpListener::bind((Ipv4Addr::UNSPECIFIED, *port)).is_ok();
    match wanted {
        Some(port) if is_free(&port) => Ok(port),
        Some(port) => Err(format!("another program uses the port {port}")),
        None => (PORT..PORT + PORTS)
            .find(is_free)
            .ok_or_else(|| "no port is free: name one with --port".into()),
    }
}

/// What the preview needs from the settings of the client.
struct Settings {
    /// As they are stored.
    lines: Vec<Vec<u8>>,
    data: PathBuf,
    id: PathBuf,
}

impl Settings {
    fn read(ini: &Path) -> Result<Self, String> {
        let bytes = fs::read(ini).map_err(|e| {
            format!(
                "cannot read {}: {e}; name the file with --ini",
                ini.display()
            )
        })?;
        let lines = bytes
            .split(|&b| b == b'\n')
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l));
        let lines: Vec<&[u8]> = lines.collect();
        let value = |name: &str| {
            let named = |line: &&&[u8]| {
                let start = line.get(..name.len() + 1);
                start.is_some_and(|s| s.eq_ignore_ascii_case(format!("{name}=").as_bytes()))
            };
            let line = lines.iter().find(named)?;
            Some(PathBuf::from(from_ini(&line[name.len() + 1..])))
        };
        let missing = |name: &str| format!("{} has no {name}", ini.display());
        let data = value("Directory").ok_or_else(|| missing("Directory"))?;
        let id = value("KeyFileName").ok_or_else(|| missing("KeyFileName, the Notes ID"))?;
        let is_wanted = |line: &&&[u8]| SETTINGS.iter().any(|s| line.starts_with(s.as_bytes()));
        Ok(Self {
            lines: lines.iter().filter(is_wanted).map(|l| l.to_vec()).collect(),
            id: data.join(id),
            data,
        })
    }

    /// Copies what is missing or has changed.
    fn copy_files(&self, data: &Path) -> Result<(), String> {
        for name in WEB_FILES {
            let from = self.data.join("domino").join(name);
            copy_folder(&from, &data.join("domino").join(name))?;
        }
        // Only those of the web server. The client and Designer have others.
        for name in ["features", "plugins"] {
            let [from, to] = [&self.data, data].map(|d| d.join(PLUGINS).join(name));
            remove_others(&from, &to)?;
            copy_folder(&from, &to)?;
        }
        copy_file(&self.data.join("httpd.cnf"), &data.join("httpd.cnf"))?;
        for (template, name) in [("pernames.ntf", "names.nsf"), ("log.ntf", "log.nsf")] {
            // The server changes them.
            if !data.join(name).is_file() {
                copy_file(&self.data.join(template), &data.join(name))?;
            }
        }
        Ok(())
    }

    fn write(&self, data: &Path, client: &Path, port: u16) -> Result<(), String> {
        let mut text = b"[Notes]\r\nKitType=1\r\nInstallType=2\r\n".to_vec();
        let mut add = |line: &[u8]| {
            text.extend_from_slice(line);
            text.extend_from_slice(b"\r\n");
        };
        let program = format!("{}\\", client.display().to_string().trim_end_matches('\\'));
        for (name, path) in [
            ("Directory", data.display().to_string()),
            ("NotesProgram", program),
            ("KeyFileName", self.id.display().to_string()),
        ] {
            add(&[name.as_bytes(), b"=", &to_ini(&path)?].concat());
        }
        self.lines.iter().for_each(|line| add(line));
        add(format!("HTTPPreviewPort={port}").as_bytes());
        add(b"Log=log.nsf, 1, 0, 7, 40000");
        let path = data.join("notes.ini");
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// The file has the code page of Windows. Of its characters, those of Western Europe are known
/// here.
fn from_ini(value: &[u8]) -> String {
    value
        .iter()
        .map(|&b| char::from(b))
        .collect::<String>()
        .trim()
        .to_owned()
}

fn to_ini(value: &str) -> Result<Vec<u8>, String> {
    let bytes = value.chars().map(|c| u8::try_from(c).ok());
    bytes.collect::<Option<_>>().ok_or_else(|| {
        format!("the Notes settings cannot have the path {value}: name another one with --data")
    })
}

fn copy_folder(from: &Path, to: &Path) -> Result<(), String> {
    // Not every version has all of them.
    let Ok(entries) = fs::read_dir(from) else {
        return Ok(());
    };
    make_folder(to)?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
        let [from, to] = [from, to].map(|folder| folder.join(entry.file_name()));
        match from.is_dir() {
            true => copy_folder(&from, &to)?,
            false => copy_file(&from, &to)?,
        }
    }
    Ok(())
}

fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    let error = |e: std::io::Error| format!("cannot copy {}: {e}", from.display());
    let source = from.metadata().map_err(error)?;
    let is_same = |target: fs::Metadata| {
        let times = (source.modified().ok(), target.modified().ok());
        target.len() == source.len() && times.1 >= times.0
    };
    if !to.metadata().is_ok_and(is_same) {
        fs::copy(from, to).map_err(error)?;
    }
    Ok(())
}

/// Removes the plugins that the client no longer has.
fn remove_others(from: &Path, to: &Path) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(to) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if from.join(entry.file_name()).exists() {
            continue;
        }
        let removed = match path.is_dir() {
            true => fs::remove_dir_all(&path),
            false => fs::remove_file(&path),
        };
        removed.map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

fn start(client: &Path, data: &Path, job: &Job, send: Sender<Event>) -> Result<Child, String> {
    let mut path = client.as_os_str().to_owned();
    if let Some(old) = std::env::var_os("PATH") {
        path.push(";");
        path.push(old);
    }
    let mut settings = std::ffi::OsString::from("=");
    settings.push(data.join("notes.ini"));
    let mut server = Command::new(client.join("nhttp.exe"))
        .arg(settings)
        // With this word, it only answers to this computer.
        .arg("preview")
        .current_dir(data)
        .env("PATH", path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("the web server cannot be started: {e}"))?;
    if let Err(e) = job.add(&server) {
        let _ = server.kill();
        return Err(e);
    }
    let output = server.stdout.take().ok_or("the web server has no output")?;
    let log = fs::File::create(data.join("server.log"));
    let log = log.map_err(|e| format!("server.log: {e}"))?;
    std::thread::spawn(move || read_output(output, log, &send));
    Ok(server)
}

/// Passes on what the server writes. A line without an end is a question, such as the one for
/// the password of the Notes ID.
fn read_output(mut output: impl Read, mut log: impl Write, send: &Sender<Event>) {
    let mut line = Vec::new();
    let mut buffer = [0; 4096];
    while let Ok(length @ 1..) = output.read(&mut buffer) {
        let _ = log.write_all(&buffer[..length]);
        line.extend_from_slice(&buffer[..length]);
        while let Some(end) = line.iter().position(|&b| b == b'\n') {
            let whole: Vec<u8> = line.drain(..=end).collect();
            let text = String::from_utf8_lossy(&whole).trim_end().to_owned();
            if send.send(Event::Line(text)).is_err() {
                return;
            }
        }
        let text = String::from_utf8_lossy(&line);
        if text.trim_end().ends_with([':', '?']) && !text.starts_with('[') {
            let _ = send.send(Event::Question(text.into_owned()));
            line.clear();
        }
    }
}

/// The message of a line, without the numbers of processes. Nothing for the many lines that
/// say where in the program something happened.
fn worth_reading(line: &str) -> Option<&str> {
    let message = match line.strip_prefix('[') {
        Some(rest) => rest.split_once(']')?.1.trim_start(),
        None => line,
    };
    let is_part = message.trim().is_empty() || line.contains("\tat ");
    (!is_part).then_some(message)
}

fn log_hint(data: &Path) -> String {
    let log = data.join("server.log");
    let text = fs::read(&log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text).into_owned();
    let last: Vec<&str> = text.lines().filter_map(worth_reading).collect();
    let last = last[last.len().saturating_sub(5)..].join("\n");
    format!("the end of {}:\n{}", log.display(), last)
}

/// Waits until the server answers.
fn wait(
    server: &mut Child,
    port: u16,
    events: &Receiver<Event>,
    data: &Path,
) -> Result<(), String> {
    let started = Instant::now();
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    while started.elapsed() < START {
        // What it says until then has no meaning for users, but for its questions.
        while let Ok(event) = events.try_recv() {
            if let Event::Question(text) = event {
                ask(&text);
            }
        }
        if let Some(status) = server.try_wait().map_err(|e| e.to_string())? {
            return Err(format!(
                "the web server ended with {status}; {}",
                log_hint(data)
            ));
        }
        if TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(format!(
        "the web server does not answer after {} seconds; {}",
        START.as_secs(),
        log_hint(data)
    ))
}

/// Ends the server together with this program, however that ends.
#[cfg(windows)]
struct Job(*mut std::ffi::c_void);

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;

    /// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`, of which only the flags matter here.
    #[repr(C)]
    #[derive(Default)]
    pub struct Limits {
        pub times: [i64; 2],
        pub flags: u32,
        pub sizes: [usize; 2],
        pub processes: u32,
        pub affinity: usize,
        pub classes: [u32; 2],
        pub counters: [u64; 6],
        pub memory: [usize; 4],
    }

    pub const EXTENDED_LIMITS: i32 = 9;
    pub const KILL_ON_CLOSE: u32 = 0x2000;

    extern "system" {
        pub fn CreateJobObjectW(security: *const c_void, name: *const u16) -> *mut c_void;
        pub fn SetInformationJobObject(
            job: *mut c_void,
            kind: i32,
            value: *const c_void,
            size: u32,
        ) -> i32;
        pub fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        pub fn CloseHandle(handle: *mut c_void) -> i32;
    }
}

#[cfg(windows)]
impl Job {
    fn new() -> Result<Self, String> {
        let limits = windows::Limits {
            flags: windows::KILL_ON_CLOSE,
            ..Default::default()
        };
        // SAFETY: both pointers may be null.
        let job = unsafe { windows::CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(Self::error());
        }
        let job = Self(job);
        let size = std::mem::size_of_val(&limits) as u32;
        // SAFETY: the structure has the layout for this kind of information, and this size.
        let set = unsafe {
            windows::SetInformationJobObject(
                job.0,
                windows::EXTENDED_LIMITS,
                (&limits as *const windows::Limits).cast(),
                size,
            )
        };
        (set != 0).then_some(job).ok_or_else(Self::error)
    }

    fn add(&self, process: &Child) -> Result<(), String> {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: both handles are open.
        let added =
            unsafe { windows::AssignProcessToJobObject(self.0, process.as_raw_handle().cast()) };
        (added != 0).then_some(()).ok_or_else(Self::error)
    }

    fn error() -> String {
        let reason = std::io::Error::last_os_error();
        format!("the web server could not be tied to this program: {reason}")
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle is open, and nothing else closes it.
        unsafe { windows::CloseHandle(self.0) };
    }
}

#[cfg(not(windows))]
struct Job;

#[cfg(not(windows))]
impl Job {
    fn new() -> Result<Self, String> {
        Ok(Self)
    }

    fn add(&self, _process: &Child) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_have_plain_names() {
        let name = |path: &str| copy_name(Path::new(path));
        assert_eq!(name("a/Orders.work.nsf"), "Orders.nsf");
        assert_eq!(name("Aufträge 2027.nsf"), "Auftr-ge-2027.nsf");
        assert_eq!(name(".nsf"), "-nsf.nsf");
    }

    #[test]
    fn only_messages_of_the_server_are_shown() {
        let line = "[32F518:0002-32FB84] 02.01.2027 16:57:22   HTTP Server: Started";
        assert_eq!(
            worth_reading(line),
            Some("02.01.2027 16:57:22   HTTP Server: Started")
        );
        assert_eq!(
            worth_reading("[1:2-3] x HTTP JVM: \tat java.lang.Class.newInstance"),
            None
        );
        assert_eq!(worth_reading("[1:2-3] "), None);
    }

    #[test]
    fn a_line_without_an_end_is_a_question() {
        let (send, events) = channel();
        let mut log = Vec::new();
        read_output(&b"[1:2-3] Start\r\nEnter password: "[..], &mut log, &send);
        drop(send);
        let found: Vec<String> = events
            .iter()
            .map(|event| match event {
                Event::Enter(text) => format!("enter {text}"),
                Event::Line(text) => format!("line {text}"),
                Event::Question(text) => format!("question {text}"),
            })
            .collect();
        assert_eq!(found, ["line [1:2-3] Start", "question Enter password: "]);
        assert_eq!(log, b"[1:2-3] Start\r\nEnter password: ");
    }

    #[test]
    fn visitors_get_the_access_for_the_preview() {
        let mut list = AccessControlList::new(AccessLevel::None);
        assert_eq!(access_of_visitors(&list), AccessLevel::None);
        list.default.level = AccessLevel::Editor;
        assert_eq!(access_of_visitors(&list), AccessLevel::Editor);
        for level in [AccessLevel::None, AccessLevel::Reader] {
            list = with_access(list, level);
            assert_eq!(access_of_visitors(&list), level);
            assert_eq!(list.entries.len(), 1);
        }
    }

    #[test]
    fn the_server_gets_its_own_settings() {
        let folder = std::env::temp_dir().join(format!("nsf-lens-preview-{}", std::process::id()));
        make_folder(&folder).unwrap();
        // Not in a directory with other files.
        fs::write(folder.join("notes.ini"), b"[Notes]\r\n").unwrap();
        assert!(prepare(&folder).unwrap_err().contains("has other files"));

        let ini = folder.join("notes.ini");
        fs::write(
            &ini,
            b"[Notes]\r\nDirectory=C:\\D\xE4ta\r\nkeyfilename=user.id\r\nDST=1\r\nMailFile=x\r\n",
        )
        .unwrap();
        let settings = Settings::read(&ini).unwrap();
        assert_eq!(settings.data, Path::new("C:\\D\u{e4}ta"));
        assert_eq!(settings.lines, [b"DST=1".to_vec()]);
        let own = folder.join("own");
        drop(prepare(&own).unwrap());
        drop(prepare(&own).unwrap());
        settings.write(&own, Path::new("C:\\Notes"), 8200).unwrap();
        let text = from_ini(&fs::read(own.join("notes.ini")).unwrap());
        for line in ["NotesProgram=C:\\Notes\\", "HTTPPreviewPort=8200", "DST=1"] {
            assert!(text.lines().any(|l| l == line), "{line} in {text}");
        }
        assert!(!text.contains("MailFile"));
        assert!(to_ini("C:\\\u{17c}").is_err());

        fs::write(&ini, b"[Notes]\r\nDirectory=C:\\Data\r\n").unwrap();
        assert!(Settings::read(&ini).is_err_and(|e| e.contains("KeyFileName")));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn plugins_that_are_gone_are_removed() {
        let folder = std::env::temp_dir().join(format!("nsf-lens-plugins-{}", std::process::id()));
        let [from, to] = ["from", "to"].map(|name| folder.join(name));
        make_folder(&from.join("a")).unwrap();
        fs::write(from.join("a").join("x.jar"), b"1").unwrap();
        copy_folder(&from, &to).unwrap();
        fs::write(to.join("old.jar"), b"2").unwrap();
        make_folder(&to.join("b")).unwrap();
        remove_others(&from, &to).unwrap();
        assert!(to.join("a").join("x.jar").is_file());
        assert!(!to.join("old.jar").exists() && !to.join("b").exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_first_page_is_the_one_that_the_database_opens() {
        let now = nsf_writer::edit::now().unwrap();
        let empty = nsf_writer::create_database("Preview", now).unwrap();
        let db = Database::open(&empty).unwrap();
        let elements = elements(&db).unwrap();
        assert_eq!(first_page(&db, &elements), None);
        let page = |text: &str| page_of(&db, &elements, text);
        assert_eq!(page("home.xsp?id=7").unwrap(), "/home.xsp?id=7");
        assert_eq!(page("/Orders?OpenView").unwrap(), "/Orders?OpenView");
        assert!(page("a b").is_err());
    }
}

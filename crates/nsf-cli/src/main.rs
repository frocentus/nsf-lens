use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Parser, Subcommand, ValueEnum};
use nsf_core::{
    AccessLevel, AddressBook, AttachmentKind, ContainerStatus, Database, FieldKind, Inspection,
    Locale, ResolvedNote, Settings, Timedate,
};
use nsf_writer::IncludeFolders;
use serde_json::json;

use attachments::{printable, printable_text, Selection};

mod access;
mod application;
mod attachments;
mod building;
mod compare;
mod csv;
mod design;
mod eml;
mod export;
mod expressions;
mod form_fields;
mod html;
mod java_classes;
mod java_project;
mod java_suggestions;
mod lsp;
mod mail;
mod mcp;
mod overview;
mod plugins;
mod preview;
mod script_suggestions;
mod search;
mod tools;
mod views;
mod xml;
mod xpages;
mod xsp_tags;
mod zip;

#[derive(Debug, Parser)]
#[command(
    name = "nsf-lens",
    version,
    about = "Reads Lotus Notes NSF databases without Notes"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// For whom formulas are calculated.
#[derive(Debug, Args)]
struct Reader {
    /// Regional settings for formulas that convert numbers and times.
    #[arg(long, value_enum, default_value_t = Region::Us)]
    region: Region,
    /// The name that `@UserName` returns, such as `CN=Anna Berg/O=Acme`.
    #[arg(long, default_value = "")]
    user: String,
}

impl Reader {
    /// The surroundings of formulas at this moment.
    fn settings(&self) -> Result<Settings, String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok();
        let now = now.and_then(|now| Timedate::from_unix_seconds(now.as_secs() as i64));
        Ok(Settings {
            locale: match self.region {
                Region::Us => Locale::us(),
                Region::German => Locale::german(),
            },
            now: now.ok_or("the clock of the computer is wrong")?,
            user_name: self.user.clone(),
        })
    }
}

/// Where files for LotusScript are.
#[derive(Debug, Args)]
struct Includes {
    /// A directory with files for `%INCLUDE` in LotusScript, such as the program
    /// directory of Notes. Can be given several times.
    #[arg(long = "include", value_name = "DIRECTORY")]
    folders: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Region {
    /// `1.5`, `12/24/2026`, times in UTC
    Us,
    /// `1,5`, `24.12.2026`, Central European Time
    German,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Show container layers, integrity counts and parser status.
    Inspect {
        path: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Inspect many databases and print one compact row per file.
    Check {
        paths: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// List identity-verified notes.
    Notes {
        path: PathBuf,
        #[arg(long, default_value_t = 30)]
        limit: usize,
        /// Only notes whose class has the DOCUMENT bit (0x0001).
        #[arg(long)]
        documents_only: bool,
        #[arg(long)]
        json: bool,
    },
    /// Show one note's named summary fields, and its rich-text content.
    Show {
        path: PathBuf,
        /// RRV identifier / NoteID-like identifier, decimal or 0x-prefixed hex.
        note: String,
        #[arg(long)]
        json: bool,
        /// Maximum characters per rendered field value (0 = unlimited).
        #[arg(long, default_value_t = 240)]
        max_chars: usize,
        /// Print the full rich-text body instead of a preview.
        #[arg(long)]
        full_body: bool,
    },
    /// List the field-name table (Unique Name Keys) from the BDB.
    Fields { path: PathBuf },
    /// Show the access control list.
    Acl {
        path: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// List views and folders, and the state of their stored index.
    Views {
        path: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Show the rows of a view or folder.
    ///
    /// These are the rows and column values that Notes stored at the last
    /// update. A warning says when something was changed later. If there are
    /// none, the rows of a view are calculated.
    View {
        path: PathBuf,
        /// Name or alias, or the note ID as 0x-prefixed hex.
        view: String,
        /// 0 is the sorting of the design, higher numbers are those that users
        /// can choose by clicking a column title.
        #[arg(long, default_value_t = 0)]
        sorting: u16,
        #[command(flatten)]
        reader: Reader,
        /// Calculate the rows from the design and the documents, even if Notes
        /// stored them.
        #[arg(long)]
        calculate: bool,
        /// Show the selection and the columns with their formulas instead of the
        /// rows.
        #[arg(long, conflicts_with_all = ["calculate", "sorting", "region", "user", "csv"])]
        design: bool,
        #[arg(long)]
        json: bool,
        /// Write the documents as a table for spreadsheets into this new file.
        #[arg(long, value_name = "FILE", conflicts_with = "json")]
        csv: Option<PathBuf>,
    },
    /// Compare two databases: documents, design and access control list.
    ///
    /// Documents belong together if they have the same universal ID, as in
    /// replicas and copies of the file, and design elements if they have the
    /// same name. Exits with 1 if there are differences, and with 2 if there is an
    /// error.
    Compare {
        old: PathBuf,
        new: PathBuf,
        /// A field whose changes do not matter. Can be repeated.
        #[arg(long, value_name = "FIELD")]
        ignore: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// List the documents for which a formula is true.
    ///
    /// The formula is that of a selection, such as `Form = "Order" & Total > 5`.
    /// Profile documents and those in the trash are not searched.
    Search {
        path: PathBuf,
        /// The formula; `SELECT` can be left out.
        formula: String,
        /// A field or formula to show for each document, also with a title as in
        /// `Net price := Total / 1.2`. Can be repeated; without it, the form is
        /// shown.
        #[arg(long, value_name = "FORMULA")]
        column: Vec<String>,
        #[command(flatten)]
        reader: Reader,
        #[arg(long)]
        json: bool,
        /// Write the documents as a table for spreadsheets into this new file.
        #[arg(long, value_name = "FILE", conflicts_with = "json")]
        csv: Option<PathBuf>,
    },
    /// Export live documents (or all verified notes) as versioned JSON.
    ///
    /// The default selects non-deleted, DOCUMENT-class notes. This JSON is
    /// consumed by the reimport through the Notes API and by the field-level comparison with Notes.
    Export {
        path: PathBuf,
        /// Write the JSON to this file instead of stdout.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Include design notes, special notes and likely deletion stubs.
        #[arg(long)]
        all_notes: bool,
        /// Write only the values of the fields, to edit them and bring them back.
        ///
        /// The program `import_documents` of the writer reads this form.
        #[arg(long, conflicts_with = "all_notes")]
        plain: bool,
        /// Only documents for which this formula is true.
        #[arg(long, requires = "plain", value_name = "FORMULA")]
        select: Option<String>,
        /// Only profile documents, which hold settings of the application.
        #[arg(long, requires = "plain", conflicts_with = "select")]
        profiles: bool,
        #[command(flatten)]
        reader: Reader,
    },
    /// Write documents as HTML pages, with an overview in index.html.
    ///
    /// Contains rich text with its pictures, links and tables, and the message
    /// text of mails. Attached files are only listed without `--attachments`.
    Html {
        path: PathBuf,
        /// Directory for the pages. It must be new or empty.
        output: PathBuf,
        /// Only this note: RRV identifier, decimal or 0x-prefixed hex.
        #[arg(long)]
        note: Option<String>,
        /// Save the attached files too, in the folder `files`, and link them.
        #[arg(long)]
        attachments: bool,
        #[command(flatten)]
        reader: Reader,
    },
    /// Write mails as `.eml` files, which other mail programs can open.
    ///
    /// Mails from the internet are written as they were received. The text of
    /// those written in Notes becomes HTML. Exits with an error when something
    /// is missing in a mail.
    Mails {
        path: PathBuf,
        /// Directory for the files. It must be new or empty.
        output: PathBuf,
        /// Address book such as `names.nsf`, for names whose internet address is
        /// not in the mail. Can be repeated; the first one has precedence.
        #[arg(long, value_name = "FILE")]
        address_book: Vec<PathBuf>,
        /// Only this note, also if it is no mail: RRV identifier, decimal or
        /// 0x-prefixed hex.
        #[arg(long)]
        note: Option<String>,
        #[command(flatten)]
        reader: Reader,
    },
    /// Write the design as files: formulas, scripts, images and so on.
    ///
    /// There is a directory for each kind of element, and `index.json` lists
    /// all elements. Exits with an error when something cannot be read.
    Design {
        path: PathBuf,
        /// Directory for the files. It must be new or empty.
        output: PathBuf,
        /// Also write the compiled classes of XPages and Java files.
        #[arg(long)]
        classes: bool,
    },
    /// Show the Eclipse plugins that the XPages and Java code of a database can use.
    ///
    /// Without a database, lists all plugins with the libraries for XPages. Exits with
    /// an error when the database needs something that is not there.
    ///
    /// With `--compare`, shows the versions at each place next to each other.
    Plugins {
        path: Option<PathBuf>,
        /// Where plugins are: the program directory of a Notes client or Domino server,
        /// an update site as a directory or ZIP archive, or a database with an update
        /// site. Can be given several times.
        #[arg(long = "from", value_name = "PATH", required = true)]
        from: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
        /// Write the plugins of archives and databases as files into this directory. It
        /// must be new or empty.
        #[arg(long, value_name = "DIRECTORY", conflicts_with_all = ["json", "path"])]
        unpack: Option<PathBuf>,
        /// Show what the places have of all that the database needs to run, or of all
        /// plugins without a database. What Notes does not load is marked.
        #[arg(long, conflicts_with = "unpack")]
        compare: bool,
    },
    /// Compile the XPages, custom controls and Java files that were edited in a working
    /// copy, and write the classes into it. This needs a Notes client.
    ///
    /// Code of the application can run, as in Designer. If something is wrong, its file
    /// and line are shown, and nothing is written.
    Build {
        /// The working copy, with the ending `.work.nsf`.
        path: PathBuf,
        /// A Notes client, and other places with plugins as for `plugins`.
        #[arg(long = "from", value_name = "PATH", required = true)]
        from: Vec<PathBuf>,
        /// The database before the changes. Without it, this is the one next to the working
        /// copy, and if there is none, everything is compiled.
        #[arg(long, value_name = "PATH")]
        original: Option<PathBuf>,
    },
    /// Sign the changed elements of a working copy with your Notes ID, and let Notes compile
    /// the LotusScript that is not compiled yet. This needs a Notes client on Windows.
    ///
    /// Shows the elements first and asks. If the ID has a password, Notes asks for it. A
    /// signature lets code run with your rights, so only sign what you know.
    Sign {
        /// The working copy, with the ending `.work.nsf`.
        path: PathBuf,
        /// The program directory of Notes. Other places, such as those for `build`, do not
        /// matter.
        #[arg(long = "from", value_name = "PATH", required = true)]
        from: Vec<PathBuf>,
        /// The `notes.ini` of the client, if it is not in its program directory.
        #[arg(long, value_name = "FILE")]
        ini: Option<PathBuf>,
        /// Also renew signatures that are valid, such as those of others.
        #[arg(long)]
        all: bool,
        /// Do not ask before signing.
        #[arg(long)]
        yes: bool,
        /// For a terminal that closes at the end: if the user was not asked, wait until they
        /// have read why. Then an error is no longer one at the end.
        #[arg(long, hide = true, conflicts_with = "yes")]
        wait: bool,
    },
    /// Show a database in the browser, with the web server of a Notes client on Windows, and
    /// without Notes or Designer.
    ///
    /// The server shows a copy, and has a data directory of its own. It only answers to this
    /// computer. Enter shows the current state of the database, Ctrl+C ends the preview. If the
    /// Notes ID has a password, Notes asks for it.
    Preview {
        /// The database, or its working copy.
        path: PathBuf,
        /// The program directory of Notes. Other places, such as those for `build`, do not
        /// matter.
        #[arg(long = "from", value_name = "PATH", required = true)]
        from: Vec<PathBuf>,
        /// What to show: a file as `design` writes it, such as `xpages/home.xsp` or
        /// `forms/Order.txt`, or an address in the database, such as `home.xsp?id=7`.
        #[arg(long, value_name = "FILE")]
        page: Option<String>,
        /// The access of visitors without a name in the preview: reader, author, editor and so
        /// on. Without it, the access control list decides.
        #[arg(long, value_name = "LEVEL", value_parser = access_level)]
        access: Option<AccessLevel>,
        /// The port of the web server. Without it, this is the first free one from 8193 on.
        #[arg(long)]
        port: Option<u16>,
        /// The `notes.ini` of the client, if it is not in its program directory.
        #[arg(long, value_name = "FILE")]
        ini: Option<PathBuf>,
        /// The data directory of the web server, if it should not be the one in the local
        /// application data of the user.
        #[arg(long, value_name = "DIR")]
        data: Option<PathBuf>,
        /// Only print the address, and do not open the browser.
        #[arg(long)]
        no_browser: bool,
        /// For a terminal that closes at the end: after an error, wait until the user has read
        /// it.
        #[arg(long, hide = true)]
        wait: bool,
    },
    /// Write the Java files of a database as a project for Visual Studio Code or
    /// Eclipse, with the plugins as its class path.
    ///
    /// For an existing project, brings it up to date. What was edited there stays.
    JavaProject {
        path: PathBuf,
        /// Directory of the project. It must be new, empty or a project of this database.
        output: PathBuf,
        /// Where plugins are, as for `plugins`. An existing project knows it.
        #[arg(long = "from", value_name = "PATH")]
        from: Vec<PathBuf>,
    },
    /// Like `build`, for the working copy of a project and with its plugins. This needs a
    /// Notes client among them.
    ///
    /// Code of the application can run, as in Designer.
    JavaBuild {
        /// Directory of a project of `java-project`.
        project: PathBuf,
    },
    /// Let AI programs and editors read databases, with the Model Context
    /// Protocol (MCP) on the standard input and output.
    ///
    /// Such a program starts this command itself.
    Mcp {
        /// Databases, or directories with databases. Nothing else can be read.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Also offer tools that write. They only change working copies, which
        /// they create next to a database with the ending `.work.nsf`.
        #[arg(long)]
        write: bool,
        #[command(flatten)]
        includes: Includes,
        #[command(flatten)]
        reader: Reader,
    },
    /// Check LotusScript and JavaScript while they are written in an editor, with the
    /// Language Server Protocol (LSP) on the standard input and output.
    ///
    /// The editor starts this command itself.
    Lsp {
        /// Many editors add this. There is no other way to talk to the server.
        #[arg(long)]
        stdio: bool,
        #[command(flatten)]
        includes: Includes,
        /// Where the plugins for XPages are: a Notes client, a Domino server or an update
        /// site. Without it, a folder of `--include` counts if Notes is there.
        #[arg(long, value_name = "PATH")]
        from: Vec<PathBuf>,
    },
    /// List the files attached to notes, or extract them.
    ///
    /// Every file is read and checked against the size and check values stored
    /// with it. Exits with an error when a file cannot be read.
    Attachments {
        path: PathBuf,
        /// Only this note: RRV identifier, decimal or 0x-prefixed hex.
        #[arg(long)]
        note: Option<String>,
        /// Only notes whose class has the DOCUMENT bit (0x0001).
        #[arg(long)]
        documents_only: bool,
        /// Write the files to DIR/<note id>/<name>. DIR must be new or empty.
        #[arg(long, value_name = "DIR")]
        extract: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// List the images embedded in rich text, or extract them.
    ///
    /// Includes the images of design elements unless --documents-only is given.
    Images {
        path: PathBuf,
        /// Only this note: RRV identifier, decimal or 0x-prefixed hex.
        #[arg(long)]
        note: Option<String>,
        /// Only notes whose class has the DOCUMENT bit (0x0001).
        #[arg(long)]
        documents_only: bool,
        /// Write the images to DIR/<note id>/<name>. DIR must be new or empty.
        #[arg(long, value_name = "DIR")]
        extract: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// List the MIME parts of notes, or extract them.
    ///
    /// Text parts are written in their original character set; `export` and
    /// `show` convert them to UTF-8.
    Mime {
        path: PathBuf,
        /// Only this note: RRV identifier, decimal or 0x-prefixed hex.
        #[arg(long)]
        note: Option<String>,
        /// Only notes whose class has the DOCUMENT bit (0x0001).
        #[arg(long)]
        documents_only: bool,
        /// Write the parts to DIR/<note id>/<name>. DIR must be new or empty.
        #[arg(long, value_name = "DIR")]
        extract: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

impl Command {
    /// The exit code for errors. `compare` already uses 1 for differences.
    fn error_code(&self) -> u8 {
        match self {
            Command::Compare { .. } => 2,
            _ => 1,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let error_code = cli.command.error_code();
    ExitCode::from(run(cli).unwrap_or_else(|e| {
        eprintln!("nsf-lens: {e}");
        error_code
    }))
}

/// Returns the exit code if there was no error.
fn run(cli: Cli) -> Result<u8, String> {
    let done: Result<(), String> = match cli.command {
        Command::Inspect { path, json } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let inspection = db.inspect();
            if json {
                print_json(&json!({
                    "path": path.display().to_string(),
                    "inspection": inspection,
                }))
            } else {
                print_inspection(&path, &inspection);
                Ok(())
            }
        }
        Command::Check { paths, json } => {
            if paths.is_empty() {
                return Err("check requires at least one path".into());
            }
            let mut rows = Vec::new();
            let mut failed = false;
            for path in paths {
                let result: Result<Inspection, String> = (|| {
                    let bytes = read_file(&path)?;
                    let db =
                        Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                    Ok(db.inspect())
                })();
                match result {
                    Ok(inspection) => {
                        if !json {
                            print_check_row(&path, &inspection);
                        }
                        rows.push(json!({
                            "path": path.display().to_string(),
                            "inspection": inspection,
                        }));
                    }
                    Err(e) => {
                        failed = true;
                        if json {
                            rows.push(json!({
                                "path": path.display().to_string(),
                                "error": e,
                            }));
                        } else {
                            println!("{}\tERROR\t{}", path.display(), e);
                        }
                    }
                }
            }
            if json {
                print_json(&json!(rows))?;
            }
            if failed {
                return Err("at least one file could not be opened".into());
            }
            Ok(())
        }
        Command::Notes {
            path,
            limit,
            documents_only,
            json,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let en = db
                .enumerate_notes()
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let bdb = db.bucket_descriptor_block().ok().flatten();
            let selected: Vec<&ResolvedNote> = en
                .notes
                .iter()
                .filter(|n| !documents_only || n.header.note_class.is_document())
                .take(limit)
                .collect();
            if json {
                let notes: Vec<_> = selected
                    .iter()
                    .map(|n| {
                        let walk = db.note_fields_walk(n);
                        json!({
                            "rrv_identifier": n.rrv_identifier,
                            "file_offset": n.file_offset,
                            "note_class": n.header.note_class,
                            "note_class_name": n.header.note_class.name(),
                            "unid": n.header.unid_hex(),
                            "size": n.header.size,
                            "status_flags": n.header.status_flags,
                            "declared_items": n.header.number_of_note_items,
                            "items_read": walk.items.len(),
                            "header_count_adjusted": walk.header_count_adjusted,
                            "likely_deletion_stub": n.header.is_likely_deletion_stub(),
                            "in_trash": n.in_trash,
                            "modified": time_json(n.header.modification_time),
                            "created": db.created(n).and_then(time_json),
                            "added_to_file": n.header.added_to_file.and_then(time_json),
                            "form": field_value(&db, bdb.as_ref(), n, "Form"),
                            "subject": field_value(&db, bdb.as_ref(), n, "Subject"),
                        })
                    })
                    .collect();
                print_json(&json!({
                    "path": path.display().to_string(),
                    "verified_notes": en.notes.len(),
                    "unresolved": en.unresolved,
                    "shown": notes.len(),
                    "notes": notes,
                }))
            } else {
                println!(
                    "{}: {} verified notes, {} unresolved",
                    path.display(),
                    en.notes.len(),
                    en.unresolved
                );
                println!(
                    "{:>10}  {:<9} {:<8} {:>5} {:>5} {:<24}  FORM / SUBJECT",
                    "RRV", "OFFSET", "CLASS", "ITEMS", "READ", "MODIFIED"
                );
                for n in selected {
                    let walk = db.note_fields_walk(n);
                    let form = field_value(&db, bdb.as_ref(), n, "Form").unwrap_or_default();
                    let subject = field_value(&db, bdb.as_ref(), n, "Subject").unwrap_or_default();
                    println!(
                        "0x{:08X}  0x{:06X} {:<9} {:>5} {:>5} {:<24}  {}",
                        n.rrv_identifier,
                        n.file_offset,
                        if n.header.is_likely_deletion_stub() {
                            format!("{}*", n.header.note_class.name())
                        } else if n.in_trash {
                            "TRASH".to_owned()
                        } else {
                            n.header.note_class.name().to_owned()
                        },
                        n.header.number_of_note_items,
                        walk.items.len(),
                        fmt_time(n.header.modification_time),
                        note_label(form, subject)
                    );
                }
                Ok(())
            }
        }
        Command::Show {
            path,
            note,
            json,
            max_chars,
            full_body,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let en = db
                .enumerate_notes()
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let want = parse_id(&note)?;
            let found = en
                .notes
                .iter()
                .find(|n| n.rrv_identifier == want)
                .ok_or_else(|| {
                    format!("no identity-verified note with RRV identifier 0x{want:08X}")
                })?;
            let bdb = db.bucket_descriptor_block().ok().flatten();
            let walk = db.note_fields_walk(found);
            let content = db.rich_text(found);
            let files = db.file_objects(found);
            let mime = db.mime_content(found);
            if json {
                let items: Vec<_> = walk
                    .items
                    .iter()
                    .map(|it| {
                        let kind = bdb
                            .as_ref()
                            .map(|b| b.field_kind(it.name_id))
                            .unwrap_or(FieldKind::Unknown);
                        json!({
                            "name_id": it.name_id,
                            "name": bdb.as_ref().and_then(|b| b.name(it.name_id)),
                            "declared_kind": kind,
                            "effective_kind": it.effective_kind(kind),
                            "flags": it.type_flags,
                            "type_word": it.type_word(),
                            "value_length": it.value.len(),
                            "rendered": clip(&it.render(kind), max_chars),
                        })
                    })
                    .collect();
                print_json(&json!({
                    "path": path.display().to_string(),
                    "rrv_identifier": found.rrv_identifier,
                    "file_offset": found.file_offset,
                    "header": found.header,
                    "unid": found.header.unid_hex(),
                    "items": items,
                    "item_walk_stop": walk.stop,
                    "unreached": walk.unreached,
                    "non_summary_object_resolved": db.non_summary_object(found).is_some(),
                    "rich_text": content,
                    "mime": attachments::mime_json(&db, found),
                    "attached_files": files.iter().map(attachments::describe).collect::<Vec<_>>(),
                }))
            } else {
                println!("DB: {}", path.display());
                println!(
                    "RRV: 0x{:08X} at file offset 0x{:X}",
                    found.rrv_identifier, found.file_offset
                );
                println!("UNID: {}", found.header.unid_hex());
                println!(
                    "Note class: 0x{:04X} ({}) | size {} | declared items {} | read {}",
                    found.header.note_class.0,
                    found.header.note_class.name(),
                    found.header.size,
                    found.header.number_of_note_items,
                    walk.items.len()
                );
                let absent = || "(absent)".to_string();
                println!(
                    "Modified: {} | Created: {} | Added to this file: {}",
                    fmt_time(found.header.modification_time),
                    db.created(found).map_or_else(absent, fmt_time),
                    found.header.added_to_file.map_or_else(absent, fmt_time)
                );
                if walk.header_count_adjusted {
                    println!(
                        "Note: header declares {} items, but only {} have valid descriptors; parser recovered the usable count from the BDB name table.",
                        found.header.number_of_note_items,
                        walk.items.len() + walk.unreached.len()
                    );
                }
                let unexplained = walk
                    .unreached
                    .iter()
                    .filter(|u| u.reason == nsf_core::UnreachedReason::Unexplained)
                    .count();
                if !matches!(walk.stop, nsf_core::ItemWalkStop::Complete) || unexplained > 0 {
                    println!(
                        "WARNING: item walk incomplete: {:?}; unexplained unreached: {}; absent values: {}",
                        walk.stop,
                        unexplained,
                        walk.unreached.len().saturating_sub(unexplained)
                    );
                } else if !walk.unreached.is_empty() {
                    println!(
                        "Note: {} declared item(s) have no stored value or are non-summary values not resolved here.",
                        walk.unreached.len()
                    );
                }
                println!("\nFields:");
                for it in &walk.items {
                    let name = bdb
                        .as_ref()
                        .and_then(|b| b.name(it.name_id))
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("0x{:04X}", it.name_id));
                    let kind = bdb
                        .as_ref()
                        .map(|b| b.field_kind(it.name_id))
                        .unwrap_or(FieldKind::Unknown);
                    let rendered = clip(&it.render(kind), max_chars);
                    print!("{}", field_lines(&name, kind.label(), &rendered));
                }
                if let Some(ns) = db.non_summary_object(found) {
                    println!(
                        "\nNon-summary object: {} bytes (identity-verified)",
                        ns.len()
                    );
                } else if found.header.non_summary_data_size > 0 {
                    // Small values are stored behind the summary values.
                    let read = matches!(walk.stop, nsf_core::ItemWalkStop::Complete)
                        && walk.unreached.is_empty();
                    println!(
                        "\nNon-summary data: {} bytes, {}",
                        found.header.non_summary_data_size,
                        if read {
                            "stored in the note record"
                        } else {
                            "not resolved/verified"
                        }
                    );
                }
                if !files.is_empty() {
                    println!("\nAttached files:");
                    for f in &files {
                        println!(
                            "  {} ({} bytes, compression {}{})",
                            printable(&f.name),
                            f.size,
                            attachments::compression_label(f.compression),
                            if f.sealed { ", encrypted" } else { "" }
                        );
                    }
                }
                if !mime.entities.is_empty() || !mime.unreadable.is_empty() {
                    println!("\nMIME parts:");
                    for e in &mime.entities {
                        println!(
                            "  {:indent$}{} {}",
                            "",
                            printable(&e.content_type),
                            printable(e.file_name.as_deref().unwrap_or("")),
                            indent = e.depth * 2
                        );
                    }
                    for (item, error) in &mime.unreadable {
                        println!("  {}: NOT READ: {error}", printable(item));
                    }
                    if let Some((kind, text)) = attachments::message_text(&db, &mime.entities) {
                        let limit = if full_body { 0 } else { max_chars };
                        println!(
                            "Message text ({}):\n{}",
                            printable(&kind),
                            printable_text(&clip(&text, limit))
                        );
                    }
                }
                for field in &content {
                    println!(
                        "\nRich text {}: {} record(s)",
                        printable(&field.item_name),
                        field.record_count
                    );
                    if field.unread_bytes > 0 {
                        println!("  INCOMPLETE: {} bytes not read", field.unread_bytes);
                    }
                    for a in &field.attachments {
                        let name = printable(&a.name);
                        match a.kind {
                            AttachmentKind::Image => {
                                println!("  image: {name} ({} bytes)", a.data.len())
                            }
                            AttachmentKind::File => println!("  file: {name}"),
                        }
                    }
                    for link in &field.links {
                        println!("  link: {}", describe_link(link));
                    }
                    if !field.text.trim().is_empty() {
                        let limit = if full_body { 0 } else { max_chars };
                        let text = clip(field.text.trim_matches('\n'), limit);
                        println!("{}", printable_text(&text));
                    }
                }
                Ok(())
            }
        }
        Command::Fields { path } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let bdb = db
                .bucket_descriptor_block()
                .map_err(|e| format!("BDB: {e}"))?
                .ok_or("database has no readable BDB")?;
            println!("{:>5}  {:<12} NAME", "ID", "KIND");
            for id in 0..bdb.unk_names.len() {
                let id16 = u16::try_from(id).unwrap_or(u16::MAX);
                println!(
                    "{id:>5}  {:<12} {}",
                    bdb.field_kind(id16).label(),
                    printable(&bdb.unk_names[id])
                );
            }
            Ok(())
        }
        Command::Export {
            path,
            output,
            all_notes,
            plain,
            select,
            profiles,
            reader,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let (export, count) = if plain {
                let settings = reader.settings()?;
                let parse = |text: String| {
                    let formula = nsf_core::Formula::parse(&text, &settings.locale);
                    formula.map_err(|e| format!("the formula '{text}' is wrong: {e}"))
                };
                let select = select.map(parse).transpose()?;
                let documents = export::build_plain(&db, select.as_ref(), profiles, &settings)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let count = documents.len() as u64;
                (serde_json::Value::from(documents), count)
            } else {
                let export = export::build_export(&db, &path, all_notes)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let count = export["selected_notes"].as_u64().unwrap_or(0);
                (export, count)
            };
            let text = serde_json::to_string_pretty(&export).map_err(|e| e.to_string())?;
            if let Some(output) = output {
                std::fs::write(&output, text + "\n")
                    .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
                eprintln!("exported {} document(s) to {}", count, output.display());
                Ok(())
            } else {
                print_json(&export)
            }
        }
        Command::Acl { path, json } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let list = db.access_control_list();
            let list = list.map_err(|e| format!("{}: {e}", path.display()))?;
            if json {
                print_json(&json!({
                    "path": path.display().to_string(),
                    "acl": list.as_ref().map(access::json),
                }))?;
            } else if let Some(list) = &list {
                for line in access::lines(list) {
                    println!("{line}");
                }
            } else {
                println!("no access control list");
            }
            Ok(())
        }
        Command::Views { path, json } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let views = views::list(&db).map_err(|e| format!("{}: {e}", path.display()))?;
            let failed = views.iter().filter(|v| v.failed()).count();
            if json {
                print_json(&json!({
                    "path": path.display().to_string(),
                    "views": views.iter().map(views::Listed::json).collect::<Vec<_>>(),
                }))?;
            } else {
                for view in &views {
                    println!("{}", view.line());
                }
                println!("{} view(s), {failed} not read", views.len());
            }
            if failed > 0 {
                return Err(format!("{failed} view(s) could not be read"));
            }
            Ok(())
        }
        Command::View {
            path,
            view,
            sorting,
            reader,
            calculate,
            design,
            json,
            csv,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            if design {
                let design = views::design(&db, &view);
                let design = design.map_err(|e| format!("{}: {e}", path.display()))?;
                if json {
                    print_json(&design.json())?;
                } else {
                    print!("{}", design.text());
                }
                return Ok(0);
            }
            let rows = views::read(&db, &view, sorting, calculate, &reader)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            for warning in rows.warnings() {
                // It can have the title of a column.
                eprintln!("nsf-lens: {}", printable(warning));
            }
            if let Some(csv) = csv {
                rows.table(&reader.settings()?.locale).write(&csv)
            } else if json {
                print_json(&rows.json())
            } else {
                print!("{}", rows.text());
                Ok(())
            }
        }
        Command::Compare {
            old,
            new,
            ignore,
            json,
        } => {
            let bytes = [read_file(&old)?, read_file(&new)?];
            let open = |bytes: &[u8], path: &Path| {
                Database::open(bytes).map_err(|e| format!("{}: {e}", path.display()))
            };
            let dbs = [open(&bytes[0], &old)?, open(&bytes[1], &new)?];
            let comparison = compare::compare(&dbs[0], &dbs[1], &ignore)?;
            match json {
                true => print_json(&comparison.json())?,
                false => print!("{}", comparison.text()),
            }
            return Ok(u8::from(!comparison.is_same()));
        }
        Command::Search {
            path,
            formula,
            column,
            reader,
            json,
            csv,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let found = search::search(&db, &formula, &column, &reader.settings()?)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            for warning in &found.warnings {
                eprintln!("nsf-lens: {warning}");
            }
            if let Some(csv) = csv {
                found.table(&reader.settings()?.locale).write(&csv)
            } else if json {
                print_json(&found.json())
            } else {
                print!("{}", found.text());
                Ok(())
            }
        }
        Command::Html {
            path,
            output,
            note,
            attachments,
            reader,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let note = note.as_deref().map(parse_id).transpose()?;
            let summary = html::write_pages(&db, note, attachments, &reader.settings()?, &output)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            println!("wrote {} page(s) to {}", summary.pages, output.display());
            if attachments {
                println!("saved {} attached file(s)", summary.files);
            }
            if summary.incomplete > 0 {
                return Err(format!(
                    "{} of them could not be read completely",
                    summary.incomplete
                ));
            }
            Ok(())
        }
        Command::Mcp {
            paths,
            write,
            includes,
            reader,
        } => {
            let tools =
                tools::Tools::new(&paths, reader, write)?.with_includes(includes.folders)?;
            let (input, output) = (std::io::stdin().lock(), std::io::stdout().lock());
            let served = mcp::Server::new(tools).run(input, output);
            served.map_err(|e| e.to_string())
        }
        Command::Lsp {
            stdio: _,
            includes,
            from,
        } => {
            let input = std::io::BufReader::new(std::io::stdin());
            lsp::serve(
                input,
                std::io::stdout(),
                IncludeFolders::new(includes.folders),
                from,
            )
        }
        Command::Design {
            path,
            output,
            classes,
        } => {
            let bytes = read_file(&path)?;
            let summary = Database::open(&bytes)
                .map_err(|e| e.to_string())
                .and_then(|db| design::write_design(&db, &output, classes))
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let total: usize = summary.elements.values().sum();
            println!("wrote {total} design element(s) to {}", output.display());
            for (kind, count) in &summary.elements {
                let partial = summary.partial.get(kind).copied().unwrap_or_default();
                let note = match partial {
                    0 => String::new(),
                    _ => format!(", {partial} of them not completely (see index.json)"),
                };
                println!("  {kind}: {count}{note}");
            }
            if summary.incomplete > 0 {
                let count = summary.incomplete;
                return Err(format!("{count} element(s) could not be read completely"));
            }
            Ok(())
        }
        Command::JavaProject { path, output, from } => {
            let summary = java_project::create(&path, &output, &from)?;
            println!(
                "{} has {} Java file(s), and {} archive(s) or directories with classes",
                output.display(),
                summary.sources,
                summary.libraries
            );
            for note in &summary.notes {
                println!("Note: {}", printable(note));
            }
            Ok(())
        }
        Command::JavaBuild { project } => {
            let project = java_project::Project::open(&project)?;
            print!("{}", printable_text(&tools::build_java(&project)?));
            Ok(())
        }
        Command::Build {
            path,
            from,
            original,
        } => {
            let original = original.or_else(|| tools::original_of(&path));
            let result = tools::build(&path, &from, original.as_deref(), Default::default())?;
            print!("{}", printable_text(&result));
            Ok(())
        }
        Command::Sign {
            path,
            from,
            ini,
            all,
            yes,
            wait,
        } => {
            let mut is_read = false;
            let mut confirm = |count| {
                is_read = true;
                yes || confirmed(count)
            };
            let result = tools::sign(&path, &from, ini, all, &mut confirm);
            if !wait || is_read && result.is_ok() {
                return result.map(|()| 0);
            }
            if let Err(e) = result {
                eprintln!("nsf-lens: {}", printable_text(&e));
            }
            ask("Press Enter to close this terminal.");
            Ok(())
        }
        Command::Preview {
            path,
            from,
            page,
            access,
            port,
            ini,
            data,
            no_browser,
            wait,
        } => {
            let result = preview::run(&preview::Request {
                path: &path,
                from: &from,
                ini,
                page: page.as_deref(),
                access,
                port,
                data,
                browser: !no_browser,
            });
            if let (true, Err(e)) = (wait, &result) {
                eprintln!("nsf-lens: {}", printable_text(e));
                ask("Press Enter to close this terminal.");
                return Ok(1);
            }
            result
        }
        Command::Plugins {
            path,
            from,
            json,
            unpack,
            compare,
        } => {
            let needs = |path: &PathBuf| {
                let bytes = read_file(path)?;
                let elements = Database::open(&bytes)
                    .map_err(|e| e.to_string())
                    .and_then(|db| design::elements(&db))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let elements: Vec<_> = elements.into_iter().map(|e| e.1).collect();
                Ok::<_, String>(plugins::Needs::of(&elements))
            };
            let ended = |missing: usize| match missing {
                0 => Ok(()),
                count => Err(format!("{count} requirement(s) were not found")),
            };
            if compare {
                let needs = path.as_ref().map(needs).transpose()?;
                let comparison = plugins::Comparison::new(&from, needs.as_ref())?;
                match json {
                    true => print_json(&comparison.as_json())?,
                    false => print!("{}", printable_text(&comparison.as_text())),
                }
                return ended(comparison.missing()).map(|()| 0);
            }
            let plugins = plugins::Plugins::read(&from)?;
            if let Some(folder) = unpack {
                attachments::prepare_target(&folder)?;
                let count = building::unpack(&plugins, &folder)?;
                println!("{count} plugin(s) were written to {}", folder.display());
                return Ok(0);
            }
            let Some(path) = path else {
                match json {
                    true => print_json(&plugins.as_json())?,
                    false => print!("{}", printable_text(&plugins.as_text())),
                }
                return Ok(0);
            };
            let seen = plugins.needed_by(&needs(&path)?);
            match json {
                true => print_json(&plugins.seen_as_json(&seen))?,
                false => print!("{}", printable_text(&plugins.seen_as_text(&seen))),
            }
            ended(seen.missing.len())
        }
        Command::Mails {
            path,
            output,
            address_book,
            note,
            reader,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let note = note.as_deref().map(parse_id).transpose()?;
            let mut addresses = AddressBook::default();
            for path in &address_book {
                let bytes = read_file(path)?;
                Database::open(&bytes)
                    .and_then(|book| addresses.add(&book))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
            let summary = eml::write_mails(&db, note, &reader.settings()?, &addresses, &output)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            println!("wrote {} mail(s) to {}", summary.mails, output.display());
            if summary.others > 0 {
                println!("left out {} document(s) that are no mails", summary.others);
            }
            if !summary.unknown.is_empty() {
                let names = summary.unknown.len();
                println!("no internet address is known for {names} name(s):");
                for name in summary.unknown.iter().take(20) {
                    println!("  {}", printable(name));
                }
                if names > 20 {
                    println!("  and {} more", names - 20);
                }
            }
            if summary.incomplete > 0 {
                return Err(format!(
                    "something is missing in {} of them",
                    summary.incomplete
                ));
            }
            Ok(())
        }
        Command::Mime {
            path,
            note,
            documents_only,
            extract,
            json,
        } => {
            let bytes = read_file(&path)?;
            let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let note = note.as_deref().map(parse_id).transpose()?;
            let found = attachments::run(
                &db,
                Selection::MimeParts,
                note,
                documents_only,
                extract.as_deref(),
            )
            .map_err(|e| format!("{}: {e}", path.display()))?;
            let total = found.rows.len();
            let verb = done_with_files(extract.is_some());
            if json {
                print_json(&json!({
                    "path": path.display().to_string(),
                    "parts": found.rows,
                    "failed": found.failed,
                }))?;
            } else {
                for row in &found.rows {
                    let text = |key: &str| printable(row[key].as_str().unwrap_or(""));
                    let depth = row["depth"].as_u64().unwrap_or(0) as usize;
                    let detail = match (failure(row), row["size"].as_u64()) {
                        (Some(failure), _) => format!("  {}  {failure}", text("name")),
                        (None, Some(size)) => format!("  {}  {size} bytes", text("name")),
                        (None, None) => String::new(),
                    };
                    println!(
                        "0x{}  {}  {:indent$}{}{detail}",
                        text("note_id"),
                        text("item_name"),
                        "",
                        text("content_type"),
                        indent = depth * 2
                    );
                }
                println!("{total} MIME part(s), {} not {verb}", found.failed);
            }
            if found.failed > 0 {
                return Err(format!(
                    "{} of {total} MIME part(s) could not be {verb}",
                    found.failed
                ));
            }
            Ok(())
        }
        Command::Attachments {
            path,
            note,
            documents_only,
            extract,
            json,
        } => list_files(&path, Selection::Files, note, documents_only, extract, json),
        Command::Images {
            path,
            note,
            documents_only,
            extract,
            json,
        } => list_files(
            &path,
            Selection::Images,
            note,
            documents_only,
            extract,
            json,
        ),
    };
    done.map(|()| 0)
}

/// The form and subject of a note in one line. Both come from the database.
fn note_label(form: String, subject: String) -> String {
    let label = if subject.is_empty() {
        form
    } else if form.is_empty() {
        subject
    } else {
        format!("{form}: {subject}")
    };
    clip(&printable(&label.replace(['\n', '\t'], " ")), 80)
}

/// The lines of `show` for a field, whose name and value come from the database.
fn field_lines(name: &str, kind: &str, value: &str) -> String {
    let (name, value) = (printable(name), printable_text(value));
    if value.is_empty() {
        format!("  {name}: [{kind}]\n")
    } else if value.contains('\n') {
        let lines = value.lines().map(|line| format!("    {line}\n"));
        format!("  {name} [{kind}]:\n{}", lines.collect::<String>())
    } else {
        format!("  {name} [{kind}] = {value}\n")
    }
}

/// Why a file or part is not there: it has a hash as soon as it was read.
fn failure(row: &serde_json::Value) -> Option<String> {
    let error = printable(row["error"].as_str()?);
    Some(match row["sha256"].is_null() {
        true => format!("NOT READ: {error}"),
        false => format!("NOT WRITTEN: {error}"),
    })
}

/// Text and target of a link in one line.
fn describe_link(link: &nsf_core::Link) -> String {
    let target = match &link.target {
        nsf_core::LinkTarget::Url { url } => url.clone(),
        nsf_core::LinkTarget::Notes {
            database,
            view,
            document,
        } => {
            let ids = [
                ("document", document),
                ("view", view),
                ("database", database),
            ];
            let ids = ids
                .iter()
                .filter_map(|(kind, id)| Some((kind, id.as_ref()?)));
            let ids: Vec<_> = ids.map(|(kind, id)| format!("{kind} {id}")).collect();
            ids.join(", ")
        }
        nsf_core::LinkTarget::Unknown => "unknown target".to_owned(),
    };
    let text = match link.text.trim() {
        "" => link.description.trim(),
        text => text,
    };
    // Both come from the database and must stay in this line.
    let line = match text {
        "" => target,
        text => format!("{} -> {target}", text.replace('\n', " ")),
    };
    printable(&line)
}

fn done_with_files(extracts: bool) -> &'static str {
    match extracts {
        true => "saved",
        false => "read",
    }
}

/// The `attachments` and `images` commands.
fn list_files(
    path: &Path,
    selection: Selection,
    note: Option<String>,
    documents_only: bool,
    extract: Option<PathBuf>,
    json: bool,
) -> Result<(), String> {
    let (key, what) = match selection {
        Selection::Images => ("images", "image(s)"),
        _ => ("attachments", "attachment(s)"),
    };
    let bytes = read_file(path)?;
    let db = Database::open(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let note = note.as_deref().map(parse_id).transpose()?;
    let found = attachments::run(&db, selection, note, documents_only, extract.as_deref())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let total = found.rows.len();
    let verb = done_with_files(extract.is_some());
    if json {
        print_json(&json!({
            "path": path.display().to_string(),
            key: found.rows,
            "failed": found.failed,
        }))?;
    } else {
        for row in &found.rows {
            let text = |key: &str| row[key].as_str().unwrap_or("");
            println!(
                "0x{}  {:>12}  {}  {}",
                text("note_id"),
                row["size"],
                printable(text("name")),
                failure(row).unwrap_or_else(|| format!("sha256 {}", text("sha256")))
            );
        }
        println!("{total} {what}, {} not {verb}", found.failed);
    }
    if found.failed > 0 {
        return Err(format!(
            "{} of {total} {what} could not be {verb}",
            found.failed
        ));
    }
    Ok(())
}

/// Asks the user in the terminal whether to sign.
fn confirmed(count: usize) -> bool {
    let answer = ask(&format!("Sign these {count} element(s)? (y/n) "));
    answer.trim().eq_ignore_ascii_case("y")
}

fn access_level(text: &str) -> Result<AccessLevel, String> {
    AccessLevel::from_label(text).ok_or_else(|| {
        "the levels are none, depositor, reader, author, editor, designer and manager".into()
    })
}

/// The line that the user enters, or nothing if there is no terminal.
fn ask(question: &str) -> String {
    print!("{question}");
    let mut answer = String::new();
    let asked = std::io::stdout().flush();
    match asked.and_then(|()| std::io::stdin().read_line(&mut answer)) {
        Ok(_) => answer,
        Err(_) => String::new(),
    }
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn print_json(value: &serde_json::Value) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn print_inspection(path: &Path, i: &Inspection) {
    println!("File: {} ({} bytes)", path.display(), i.file_size);
    println!(
        "File header: LSIG {:02X} {:02X}, database header size {}",
        i.file_header.signature[0], i.file_header.signature[1], i.file_header.db_header_size
    );
    println!(
        "ODS: {} ({}) | database class 0x{:04X} | flags 0x{:04X} | DBID {}",
        i.header.ods,
        i.header.ods_label(),
        i.header.database_class,
        i.header.database_flags,
        i.header.database_id.hex_id()
    );
    if let Some(info2) = i.info2 {
        println!(
            "Info2: trailer 0x{:08X} | BDB slots {:?} | superblock slots {:?}",
            info2.trailer,
            info2.bdbs.map(|b| (b.position_pages, b.size_bytes)),
            info2.superblocks.map(|s| (s.position_pages, s.size_bytes))
        );
    }
    println!(
        "Superblocks: {} populated{}",
        i.superblocks.len(),
        i.freshest_superblock
            .map(|s| format!(
                " | freshest slot {} @ 0x{:X}, write_count {}, summary pages {}, body {} bytes",
                s.slot,
                s.file_offset,
                s.header.write_count,
                s.header.summary_descriptor_pages,
                i.superblock_body_bytes
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".into())
            ))
            .unwrap_or_default()
    );
    println!(
        "Summary bucket descriptors: {} | non-summary buckets: {}",
        i.summary_bucket_descriptors
            .map(|n| n.to_string())
            .unwrap_or_else(|| "unavailable".into()),
        i.non_summary_buckets
    );
    if let Some(bdb) = &i.bdb {
        println!(
            "BDB: write_count {}, {} RRV descriptors, {} UNK field names",
            bdb.write_count,
            bdb.rrv_buckets.len(),
            bdb.unk_names.len()
        );
    } else {
        println!("BDB: unavailable");
    }
    println!(
        "RRV buckets: {} (valid header {}, invalid {})",
        i.rrv_buckets.len(),
        i.valid_rrv_buckets,
        i.invalid_rrv_buckets
    );
    println!("Status: {}", status_name(i.status));
    if let Some(en) = &i.enumeration {
        println!(
            "Enumeration: {} entries = {} bucket-slot + {} file-position; verified {}; unresolved {}; DOCUMENT-class {} (likely deletion stubs {}, live-like {}); design {}",
            en.rrv_entries,
            en.bucket_slot_entries,
            en.file_position_entries,
            en.verified_notes,
            en.unresolved,
            en.document_notes,
            en.likely_deletion_stubs,
            en.live_document_notes,
            en.design_notes
        );
        println!("Class histogram: {:?}", en.class_histogram);
        println!("Withheld by reason: {:?}", en.withheld_by_reason);
    }
    if !i.diagnostics.is_empty() {
        println!("Diagnostics:");
        for d in &i.diagnostics {
            println!("  - {d}");
        }
    }
}

fn print_check_row(path: &Path, i: &Inspection) {
    let en = i.enumeration.as_ref();
    println!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("?"),
        i.header.ods,
        status_name(i.status),
        i.superblocks.len(),
        i.valid_rrv_buckets,
        en.map(|e| e.rrv_entries).unwrap_or(0),
        en.map(|e| e.verified_notes).unwrap_or(0),
        en.map(|e| e.live_document_notes).unwrap_or(0),
    );
}

fn status_name(s: ContainerStatus) -> &'static str {
    match s {
        ContainerStatus::Readable => "READABLE",
        ContainerStatus::Empty => "EMPTY",
        ContainerStatus::OpaqueOrEncrypted => "OPAQUE_OR_ENCRYPTED",
        ContainerStatus::UnsupportedOrCorrupt => "UNSUPPORTED_OR_CORRUPT",
    }
}

fn parse_id(s: &str) -> Result<u32, String> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).map_err(|e| format!("invalid hex identifier {s}: {e}"))
    } else if t.chars().any(|c| c.is_ascii_hexdigit())
        && t.chars().all(|c| c.is_ascii_hexdigit())
        && t.len() >= 6
    {
        u32::from_str_radix(t, 16).map_err(|e| format!("invalid hex identifier {s}: {e}"))
    } else {
        t.parse::<u32>()
            .map_err(|e| format!("invalid identifier {s} (use decimal or 0x... hex): {e}"))
    }
}

fn field_value(
    db: &Database,
    bdb: Option<&nsf_core::Bdb>,
    note: &ResolvedNote,
    wanted_name: &str,
) -> Option<String> {
    for it in db.note_items(note) {
        let Some(name) = bdb.and_then(|b| b.name(it.name_id)) else {
            continue;
        };
        if name.eq_ignore_ascii_case(wanted_name) {
            let kind = bdb
                .map(|b| b.field_kind(it.name_id))
                .unwrap_or(FieldKind::Unknown);
            return Some(it.render(kind));
        }
    }
    None
}

fn clip(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return s.to_string();
    }
    let mut chars = s.chars();
    let clipped: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{clipped}…")
    } else {
        clipped
    }
}

fn fmt_time(t: Timedate) -> String {
    t.as_clock()
        .map(|c| c.iso8601())
        .unwrap_or_else(|| format!("hex:{}", t.hex_id()))
}

fn time_json(t: Timedate) -> Option<serde_json::Value> {
    t.as_clock().map(|c| {
        json!({
            "iso": c.iso8601(),
            "unix_seconds_utc": c.unix_seconds_utc,
            "centiseconds": c.centiseconds,
            "tz_offset_minutes": c.tz_offset_minutes,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsf_writer::{create_database, create_document, FieldValue};

    #[test]
    fn differences_and_errors_have_their_own_exit_codes() {
        let exe = std::env::current_exe().unwrap();
        let dir = exe.with_file_name(format!("nsf-lens-compare-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
        let empty = create_database("Test", now).unwrap();
        let fields = [("Form", FieldValue::Text("A"))];
        let more = create_document(&Database::open(&empty).unwrap(), &fields, now).unwrap();
        std::fs::write(dir.join("a.nsf"), &empty).unwrap();
        std::fs::write(dir.join("b.nsf"), &more.image).unwrap();
        std::fs::write(dir.join("c.nsf"), b"text").unwrap();
        let exit = |command: &str, names: &[&str]| {
            let paths = names.iter().map(|name| dir.join(name).into_os_string());
            let start = ["nsf-lens", command].map(Into::into);
            let cli = Cli::parse_from(start.into_iter().chain(paths));
            let error_code = cli.command.error_code();
            run(cli).map_err(|_| error_code)
        };
        let codes = [
            exit("compare", &["a.nsf", "a.nsf"]),
            exit("compare", &["a.nsf", "b.nsf"]),
            exit("compare", &["a.nsf", "c.nsf"]),
            exit("compare", &["missing.nsf", "a.nsf"]),
            exit("notes", &["b.nsf"]),
            exit("notes", &["c.nsf"]),
        ];
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(codes, [Ok(0), Ok(1), Err(2), Err(2), Ok(0), Err(1)]);
    }

    #[test]
    fn texts_from_the_database_do_not_control_the_terminal() {
        // Notes stores control characters with the prefix 0x0F.
        let escape = nsf_core::decode_lmbcs(b"\x0F\x3B[2J\x0F\x9B2J");
        assert_eq!(escape, "\u{1B}[2J\u{9B}2J");
        let shown = "\u{FFFD}[2J\u{FFFD}2J";
        assert_eq!(
            note_label(escape.clone(), format!("a\n{escape}\tb")),
            format!("{shown}: a {shown} b")
        );
        assert_eq!(
            field_lines(&escape, "TEXT", &escape),
            format!("  {shown} [TEXT] = {shown}\n")
        );
        assert_eq!(
            field_lines("A", "TEXT", &format!("a\tb\r\n{escape}")),
            format!("  A [TEXT]:\n    a\tb\n    {shown}\n")
        );
        assert_eq!(field_lines("A", "TEXT", ""), "  A: [TEXT]\n");
    }
}

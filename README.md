# NSF-Lens

NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without needing Notes to be installed. It is
written in Rust and consists of a command line program and two libraries. One of them can also change databases.

> **Status:** prototype. Reading has been compared with Notes 14.5 on many databases. Writing is experimental and
> only meant for copies.

## Features

**Reading** (ODS 20, 43, 52 and 55)

- List documents and design elements, show fields
- Print rich text and MIME mails as text, with the targets of links
- Write documents as HTML pages, with fonts, colors, lists, tables, pictures and links
- Save attachments, images and MIME parts
- Write mails as `.eml` files, which other mail programs can open
- Export documents as JSON
- Show the rows of views and folders as Notes last stored them, or calculate the current rows of a view
- Find documents with a formula such as `Form = "Order" & Total > 1000`
- Write views and found documents as CSV tables for Excel
- Compare two databases: documents, fields, attached files, design and access control list
- Show the access control list
- Show the source text of formulas, also those of view columns; the library also calculates them
- Write the design as text files: formulas, scripts, fields, images and style sheets, for search, comparison and Git
- Show the Eclipse plugins that XPages and Java code need, compare those of a Notes client and of update sites, and edit Java files in Visual Studio Code with the classes of Notes and XPages
- Build changed and new XPages, custom controls and Java files with the files of a Notes client, without Designer, also with their texts in several languages
- Sign changed elements with your Notes ID, also from Visual Studio Code; this needs a Notes client on Windows
- Show XPages, forms and views in the browser with the web server of a Notes client, without Designer, also from Visual Studio Code
- Write XPages and custom controls in Visual Studio Code with suggestions, descriptions and checks for all tags, also those of other plugins
- Browse the design as a folder in Visual Studio Code, and edit it in working copies, with suggestions and
  underlined mistakes, also in LotusScript and JavaScript, with an [extension](editors/vscode/README.md)
- Let AI programs read databases, with a server for the Model Context Protocol (MCP), and change working copies

**Writing** (ODS 55 only, always to a new file)

- Create empty databases, set or change access control list and icon
- Copy forms, views and agents from another database, replace existing ones with a newer version, or delete them
- Bring the whole design to the state of a template
- Write edited files of the design back: images, style sheets, formulas, LotusScript and JavaScript, actions, simple actions, options,
  columns, fonts, formats and images of views, calendars, the properties of forms and their header area, and their lines, fonts, paragraph styles, fields, buttons, tables,
  computed texts, hotspots, links, sections, subforms, images, horizontal rules, embedded elements, framesets and outlines, schedules and conditions of agents
- Compile changed LotusScript without Notes, as far as the program knows what it uses; the rest is named, for Notes to compile
- Change the properties of a database: title, template names, what is opened first, all switches, replication and archiving
- Create forms, subforms, pages, views, folders, agents, script libraries, files, framesets, outlines, shared actions, columns and fields, XPages, custom controls, Java files and help documents from new text files, and delete elements
- Create documents and response documents
- Change and add fields: text, lists, numbers, dates, rich text with links, pictures and tables, MIME messages
- Change many documents with a formula, as an agent of Notes does
- Export documents as simple JSON, edit them and bring them back, or move them to another database
- Read, create and change profile documents
- Import mails from `.eml` files
- Attach files and remove them
- Delete documents, including the deletion stubs for replication
- Move documents to the trash and restore them
- Create the stored index of a view or bring it up to date

ODS is the version of the file format; `nsf-lens inspect` shows it.

## Installation

Download the program for Windows, Linux or macOS and the extension for Visual Studio Code from the page
[Releases](https://github.com/frocentus/nsf-lens/releases). The [installation guide](docs/installation.md) explains each step,
and how to build everything yourself.

With [Rust](https://www.rust-lang.org/tools/install) 1.75 or later, this builds and installs the command `nsf-lens`:

```powershell
cargo install --locked --git https://github.com/frocentus/nsf-lens nsf-lens
```

## Quick start

The [tutorial](docs/tutorial.md) shows step by step, with pictures, how to change a sample database and check the result in Notes.

Get an overview of a database:

```powershell
nsf-lens inspect database.nsf
```

List the documents and show one of them:

```powershell
nsf-lens notes database.nsf --documents-only
```

```powershell
nsf-lens show database.nsf 0x8FA
```

Export all documents as JSON and save the attachments:

```powershell
nsf-lens export database.nsf --output documents.json
```

```powershell
nsf-lens attachments database.nsf --extract attachments
```

List the views and show the rows of one of them:

```powershell
nsf-lens views database.nsf
```

```powershell
nsf-lens view database.nsf "Customers"
```

Calculate the rows from the documents instead of showing the ones Notes stored:

```powershell
nsf-lens view database.nsf "Customers" --calculate
```

Find documents with a formula:

```powershell
nsf-lens search database.nsf "Total > 1000" --column Customer --column Total
```

Write all documents with their attached files as pages for the browser, then open `pages\index.html`:

```powershell
nsf-lens html database.nsf pages --attachments
```

Create an empty database, and a document in it. The result is in `new.nsf`, the source stays unchanged:

```powershell
cargo run --release -p nsf-writer --example create_database -- source.nsf "My database"
```

```powershell
cargo run --release -p nsf-writer --example create_document -- source.nsf new.nsf Form text Customer Name text "Miller"
```

The [usage page](docs/usage.md) explains all commands, options and field types.

## Use as a library

```toml
[dependencies]
nsf-core = { git = "https://github.com/frocentus/nsf-lens" }
nsf-writer = { git = "https://github.com/frocentus/nsf-lens" }
```

```rust
use nsf_core::Database;
use nsf_writer::{create_document, edit::now, FieldValue};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("source.nsf")?;
    let db = Database::open(&bytes)?;

    // Print the note ID and universal ID of all documents
    for note in db.enumerate_notes()?.notes {
        let deleted = note.in_trash || note.header.is_likely_deletion_stub();
        if note.header.note_class.is_document() && !deleted {
            println!("{:X} {}", note.rrv_identifier, note.header.unid_hex());
        }
    }

    // Create a document and save it as a new file
    let fields = [
        ("Form", FieldValue::Text("Customer")),
        ("Revenue", FieldValue::Number(1200.0)),
    ];
    let created = create_document(&db, &fields, now()?)?;
    std::fs::write("new.nsf", created.image)?;
    Ok(())
}
```

Formulas can be calculated for a document. The result has the same type and value as in Notes:

```rust
use nsf_core::{Database, Formula, Locale, Settings, Timedate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("source.nsf")?;
    let db = Database::open(&bytes)?;
    let locale = Locale::us();
    let formula = Formula::parse(r#"Form + " of " + @Text(@Created; "D0S0")"#, &locale)?;
    let settings = Settings {
        locale,
        now: Timedate::from_iso8601("2024-05-01T10:30:00Z").ok_or("no time")?,
        user_name: "CN=Anna Berg/O=Acme".into(),
    };
    for note in &db.enumerate_notes()?.notes {
        let result = formula.evaluate(&db.formula_document(note), &settings)?;
        println!("{:?}", result.value);
    }
    Ok(())
}
```

`Formula::from_compiled` reads the formulas stored in a database, `source` returns their text, and `compile` brings a formula
into the form that Notes stores. The formula engine
started as a port of the Java engine in [domcouch](https://github.com/frocentus/domcouch).

## Limitations

- Encrypted databases and contents are detected but not decrypted.
- The command line program calculates formulas only for views and HTML pages, and not all of them. Forms, access rights and
  signatures are not evaluated.
- Only ODS 55 is written. Older databases have to be converted by Notes first.
- Signed fields cannot be changed.
- Forms can only be taken from another database. Their properties, text, actions, formulas, fonts, paragraph styles,
  fields and tables can be changed.

The usage page lists all limitations and size limits for [reading](docs/usage.md#limits-when-reading) and
[writing](docs/usage.md#limits-when-writing).

## Documentation

| Document | Contents |
|---|---|
| [Installation](docs/installation.md) | downloads, extension for VS Code, building from source |
| [Tutorial](docs/tutorial.md) | change a sample database in VS Code, with Git and with an AI program, step by step with pictures |
| [Sample CRM](docs/crm/README.md) | a small CRM for Notes built from text files, with the finished database |
| [Usage](docs/usage.md) | all commands, field types and limits |
| [Text format of the design](docs/design-text.md) | what the text files of forms, views and other elements contain, and what they do not |
| [Development](docs/development.md) | layout, tests, comparison with Notes |
| [Format notes](docs/format-notes.md) | how NSF files are structured |
| [Verification](docs/validation.md) | what was checked how, with results |
| [Knowledge gaps](docs/knowledge-gaps.md) | what is unknown, not checked or not implemented |

## License

NSF-Lens is licensed under the [Apache License 2.0](LICENSE-APACHE). The table for Unicode sorting is derived from Unicode
data under the [Unicode License V3](LICENSE-UNICODE). Parts of the reader are derived from the
[Sherlock NSF Parser](https://github.com/Sherlock-Forensics/sherlock-nsf-parser) (Apache-2.0).
[libnsfdb](https://github.com/libyal/libnsfdb) served as a format reference; none of its code was used. Details are in
[NOTICE.md](NOTICE.md).

"Lotus Notes", "Domino" and "HCL" are trademarks of their respective owners. This project is not affiliated with HCL.

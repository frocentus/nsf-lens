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
- Export documents as JSON
- Show the rows of views and folders as Notes last stored them

**Writing** (ODS 55 only, always to a new file)

- Create empty databases, set their access control list and icon
- Copy forms, views and agents from another database, replace existing ones with a newer version, or delete them
- Bring the whole design to the state of a template
- Create documents and response documents
- Change and add fields: text, lists, numbers, dates, rich text with links, pictures and tables
- Attach files and remove them
- Delete documents, including the deletion stubs for replication
- Move documents to the trash and restore them

ODS is the version of the file format; `nsf-lens inspect` shows it.

## Installation

[Rust](https://www.rust-lang.org/tools/install) 1.75 or later is required.

```powershell
git clone https://github.com/frocentus/nsf-lens.git
```

```powershell
cd nsf-lens
```

```powershell
cargo install --path crates/nsf-cli
```

After that, the command `nsf-lens` is available. If the linker is missing on Windows, see
[Build and test](docs/development.md#build-and-test).

## Quick start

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

## Limitations

- Encrypted databases and contents are detected but not decrypted.
- Formulas, forms, access rights and signatures are not evaluated. Views are shown as Notes last stored them.
- Only ODS 55 is written. Older databases have to be converted by Notes first.
- Signed fields cannot be changed.
- Forms, views and agents can only be taken from another database. An existing access control list or icon cannot be changed.

The usage page lists all limitations and size limits for [reading](docs/usage.md#limits-when-reading) and
[writing](docs/usage.md#limits-when-writing).

## Documentation

| Document | Contents |
|---|---|
| [Usage](docs/usage.md) | all commands, field types and limits |
| [Development](docs/development.md) | layout, tests, comparison with Notes |
| [Format notes](docs/format-notes.md) | how NSF files are structured |
| [Verification](docs/validation.md) | what was checked how, with results |
| [Knowledge gaps](docs/knowledge-gaps.md) | what is unknown, not checked or not implemented |

## License

NSF-Lens is licensed under the [Apache License 2.0](LICENSE-APACHE). Parts of the reader are derived from the
[Sherlock NSF Parser](https://github.com/Sherlock-Forensics/sherlock-nsf-parser) (Apache-2.0).
[libnsfdb](https://github.com/libyal/libnsfdb) served as a format reference; none of its code was used. Details are in
[NOTICE.md](NOTICE.md).

"Lotus Notes", "Domino" and "HCL" are trademarks of their respective owners. This project is not affiliated with HCL.

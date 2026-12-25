# Development

## Layout

```text
crates/nsf-core/    library for reading
crates/nsf-cli/     command line program nsf-lens
crates/nsf-writer/  library for writing (experimental)
editors/vscode/     extension for Visual Studio Code
scripts/            create test data, compare with Notes
docs/               documentation
```

`nsf-core` gets the contents of the file as `&[u8]` and never writes to a file. All lengths and addresses are
checked before they are used; damaged files lead to an `Error`, not to a crash. `nsf-writer` returns the contents
of a new file and does not change the source. It only writes ODS 55; Notes converts older databases
([how](usage.md#writing-with-nsf-writer)).

Besides the programs from the [usage page](usage.md), `crates/*/examples` contains small helpers for diagnosis and
tests. The first lines of each say what it is for.

## Build and test

Rust 1.75 or later is required.

```powershell
cargo test
```

```powershell
cargo clippy --all-targets -- -D warnings
```

```powershell
cargo fmt --check
```

On Windows, the usual MSVC toolchain needs the linker from the Visual Studio Build Tools. Without it, the GNU
toolchain works too; the project was developed with it:

```powershell
cargo +stable-x86_64-pc-windows-gnu test
```

The robustness test reads truncated and altered copies of all files in a folder:

```powershell
cargo run --release -p nsf-core --example robustness_smoke -- corpus/fixtures
```

## Test data

Real databases do not belong in the repository. `corpus/`, `out/` and `references/` are listed in `.gitignore`. The
documentation only contains counts and technical IDs, no names, texts or attachments; it calls two private databases
App-A and App-B.

`scripts/prepare-corpus.ps1` copies databases into the project folder. The scripts `create-*-seed.ps1` let Notes create
databases with known, invented contents.

## Compare with Notes

The benchmark is what an installed Notes reads from the same file. The scripts `*-oracle.ps1` query it through COM or the
C interface; `compare-oracle.ps1` and `check-edits.ps1` compare. COM access in Windows PowerShell looks like this:

```powershell
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDatabase('', 'C:\path\to\copy.nsf')
$db.AllDocuments.Count
```

- **Only open copies.** Notes writes to the file as soon as it opens it.
- The ProgID has to be `Lotus.NotesSession`. In our tests `Notes.NotesSession` returned an object without usable methods.
- Notes keeps changes in memory. Only use a file again once the Notes process has ended.
- Run Notes programs one after another, not at the same time.
- `nfixup.exe` and `ncompact.exe` need complete paths. They look for relative ones in the Notes data directory.

## Rules for the writer

1. Never change a database in place and never overwrite an existing file. Originals in the Notes data directory are only
   copied, not opened.
2. Notes must have closed the file while the writer reads it. Use a new Notes process to check the result.
3. Check every new operation with Notes itself: run `nfixup -F -V` on a copy of the result, compare with `check-edits.ps1`,
   and do both again after `ncompact -c`. The project's own reader is not enough.
4. Open everything that is visible in the Notes client as well: it checks more than the programming interface.
5. Refuse what is not understood instead of guessing.

## Further documents

- [format-notes.md](format-notes.md): structure of NSF files
- [validation.md](validation.md): what was checked how, with results
- [knowledge-gaps.md](knowledge-gaps.md): what is unknown, not checked or not implemented

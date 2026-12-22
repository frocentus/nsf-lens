# Development

## Layout

```text
crates/nsf-core/    library for reading
crates/nsf-cli/     command line program nsf-lens
crates/nsf-writer/  library for writing (experimental)
scripts/            create test data, compare with Notes
docs/               documentation
PLAN.md             original project plan and what became of it
```

`nsf-core` gets the contents of the file as `&[u8]` and never writes to a file. All lengths and addresses are
checked before they are used; damaged files lead to an `Error`, not to a crash. `nsf-writer` returns the contents
of a new file and does not change the source.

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

After changes to the writer, run `nfixup -F -V` on a copy of the result, compare with `check-edits.ps1`, and do both again
after `ncompact -c`.

## Further documents

- [format-notes.md](format-notes.md): structure of NSF files
- [validation.md](validation.md): measurement log with all experiments, numbers and bugs found
- [writer-roadmap.md](writer-roadmap.md): state of writing, decisions and open points
- [PLAN.md](../PLAN.md): the original plan and what became of its assumptions

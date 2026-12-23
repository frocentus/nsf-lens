# Writing NSF files: state and open points

`nsf-core` and the `nsf-lens` command are read-only by design. Everything that writes is in the separate,
experimental crate `nsf-writer`. It never changes a file in place but returns the contents of a new one.

**Decided:** only ODS 55 is written. Notes converts older databases first ([measurement log](validation.md),
section 24.4).

## What works

The work was planned in stages. Section numbers refer to the [measurement log](validation.md).

| Stage | Contents | State |
|---|---|---|
| W0 | export and re-import through the Notes API (`scripts/notes-import.ps1`, `scripts/verify-w0.ps1`) | done, section 9 |
| W1 | byte-exact round trip of the nibble layer, text changes of equal length | done, section 11 |
| W2 | new file from an embedded template created by Notes (`generate_minimal`) | done, sections 11.5 and 11.6 |
| W2 | new file from scratch, without a template | done, section 30 |
| W3 | changes to existing databases | done for the operations below |

Operations on existing databases (W3):

| Function | Purpose | Section |
|---|---|---|
| `set_field` | replace texts, text lists and numbers with values of any length | 21 |
| `create_document` | create documents | 22 |
| all | allocate space: buckets, map pages, bitmaps, RRV buckets, universal ID index | 23 |
| `add_field` | add fields, including new field names | 24 |
| `set_field`, `add_field`, `create_document` | dates, lists of dates and ranges | 25 |
| the same | long texts, rich text, first document of an empty database | 26 |
| `delete_document` | delete documents and leave deletion stubs for replication | 27 |
| `attach_file` | attach files | 28 |
| `create_response` | create response documents | 29 |

`create_database` creates an empty database without Notes (W2, section 30). `copy_design` copies forms, views, folders
and what belongs to them from another database (section 32). `set_access_control_list` and `set_icon` complete a
database that has no access control list or no icon (section 33).

Views, `nfixup`, `ncompact` and replication accept the results.

## Known gaps

The planned steps are done. These points are open, in no particular order:

- Change encrypted documents and signed fields.
- Compress attachments, remove single attachments, write MIME contents.
- Write images, tables, links and colors in rich text.
- Documents that Notes stores differently because of their size, for example with more than about 15,800
  responses.
- Change an existing access control list or icon; write the larger icon of newer versions.
- Copy agents; replace design elements that exist already; create forms and views without a source.
- `$UpdatedBy` and `$Revisions` are not maintained.

All limits for users are listed on the [usage page](usage.md#limits-when-writing).

Not verified:

- the full-text index,
- how a Domino server treats a database without an access control list, or one whose list has no signature,
- why the Notes interface does not find a copied folder by its short name before it was opened once (section 32.4),
- whether Notes still accepts the signature of a signed document after a file was attached,
- how Notes falls back to an older superblock copy if the newest one is damaged.

## What makes writing difficult

- Header, DBINFO, `Information2`, superblock copies, BDB, bucket map, RRV buckets, slot tables and note headers
  depend on each other. A new note is not an isolated append.
- A valid header does not mean that all notes can be reached. After encryption was switched off, Notes wrote the
  document RRV only with `db.Compact()` or when it closed completely.
- Notes writes too: opening a copy changes metadata and file hash, and a Notes process that is still running can
  show values that differ from the disk. Tests therefore need defined snapshots, hashes and a new Notes process.

## Safety rules

1. Never change a database in place and never overwrite an existing file. Originals in the Notes data directory are
   only copied, not opened.
2. Notes must have closed the file while the writer reads it. Use a new Notes process to check the result.
3. Check every new operation with Notes itself: number of documents, note IDs, fields, `nfixup`, and again after
   `ncompact`. The project's own reader is not enough. For everything that is visible, also open a document in the
   Notes client: it checks more than the programming interface (section 31 of the [measurement log](validation.md)).
4. Refuse what is not understood instead of guessing.

For work that Notes can do itself, the way through the Notes API (W0) is often more robust. The writer is for cases
in which Notes is not available, and for research.

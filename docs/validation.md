# Measurement log

This log records what was checked, how, and with which result. It is chronological: later
sections correct earlier ones, and a section describes the state at the time it was
written. For the current state see the [usage page](usage.md), the
[format notes](format-notes.md) and [writer-roadmap.md](writer-roadmap.md).

- Sections 1 to 15 were written on 2026-12-21, sections 16 to 29 on 2026-12-22,
  sections 30 to 33 on 2026-12-23.
- Local content (field values, names, body texts) stays in `corpus/` and `out/` and is not
  part of the repository. This document contains only counts, structural findings and
  example IDs. Two private databases are called App-A and App-B.
- Some example words were replaced before publication, so single examples do not match the
  described change byte by byte.

## 1. Corpus

`scripts/inventory.ps1` inventoried 50 files under `%NOTES_DATA_DIR%`:

| Property | Distribution |
|---|---|
| Extension | 10 × `.nsf`, 40 × `.ntf` |
| ODS | 20: 5 files, 43: 12, 52: 23, 55: 10 |
| File header size | 768: 5, 1024: 35, 2048: 10 |
| LSIG | `1A 00` in all of them |

The file header size is **not** the ODS version. For the tests, 18 files (183.5 MiB)
were copied to `corpus/fixtures`: all ten `.nsf` files from the root directory plus
eight templates that cover all four ODS variants. A SHA-256 manifest is kept locally in
`corpus/fixture-manifest.csv`. The remaining files were only inventoried, not copied.

## 2. Reference baseline (Sherlock NSF Parser 0.1.23)

Source: <https://github.com/Sherlock-Forensics/sherlock-nsf-parser>, commit
`5e3ee051e072d11f73677f2a65f35ed759aca5c3`, Apache-2.0. Built with the GNU Rust
toolchain, because no MSVC linker is configured on the machine.

A first baseline run overwrote outputs because of identical `BaseName` values (e.g.
`log.nsf` and `log.ntf`). The following corrected values come from a run with unique
file names.

| File | ODS | RRV entries | verified notes | live documents |
|---|---:|---:|---:|---:|
| AgentRunner.nsf | 55 | 29 | 19 | 0 |
| alog4.ntf | 43 | 21 | 14 | 0 |
| bookmark.nsf | 55 | 859 | 702 | 0 |
| bookmark.ntf | 52 | 794 | 677 | 0 |
| dba4.ntf | 20 | 14 | 12 | 0 |
| defaultdesigns.ntf | 52 | 234 | 222 | 0 |
| App-A.nsf (original state, encrypted) | 55 | 0 | 0 | 0 |
| headline.nsf | 55 | 132 | 123 | 0 |
| help145_admin.nsf | 55 | 2119 | 2072 | 2010 |
| help145_client.nsf | 55 | 616 | 579 | 507 |
| help145_designer.nsf | 55 | 99 | 72 | 0 |
| app-b.nsf (original state, encrypted) | 55 | 0 | 0 | 0 |
| imapcl5.ntf | 20 | 44 | 39 | 1 |
| log.nsf | 55 | 366 | 357 | 0 |
| log.ntf | 52 | 368 | 357 | 0 |
| mail145.ntf | 52 | 1432 | 1276 | 0 |
| mailbox.ntf | 52 | 253 | 231 | 0 |
| names.nsf | 55 | 480 | 432 | 0 |

Totals: **7,860 RRV entries**, **7,184 identity-checked notes**, **2,518 document-class
notes** (2,517 of them in the two help databases, one in `imapcl5.ntf`). The 0 for
App-A/app-b is not proof of empty databases; see section 5.

Sherlock itself documents that it does not detect encryption and returns no items or
bodies for the two files. That was the most important initial finding: the two
application databases that matter in practice were silent for the reference
implementation.

## 3. Own Rust parser: container level

The core (`crates/nsf-core`) reads:

- LSIG/file header, DBINFO core fields, Information2 with four superblock slots and
  two BDB slots;
- superblock header/footer, CX decompression (single streams and length-prefixed
  chains);
- BDB (modern compressed and pre-Notes-5 variant), RRV bucket descriptors, UNK field
  names and field types;
- global summary bucket descriptor map; RRV entries; bucket headers and the slot table
  stored backwards; note headers; identity check against the RRV identifier;
- legacy ODS 20 chain via `previous_bucket_position` and direct file offsets.

Result on the 18 initial fixtures: **all counts (RRV entries, verified notes, live
documents) match the corrected Sherlock baseline for every file** – total 7,860 / 7,184
/ 2,518. This is the differential proof for the container and resolution layer. In
addition, every file was checked via note headers, class histogram and bucket header
structure; the 17 readable files contain 7,184 verified records, and the remaining
entries are expected non-note objects (predominantly signature `0x001B`).

The two initial fixtures of App-A and app-b are classified as `OPAQUE_OR_ENCRYPTED`
instead of as an empty readable database:

- App-A: Info2 trailer `0x81010000`, the data RRV at page 1792 does not start with
  `06 20`; BDB/bucket areas are not readable as clear structures.
- app-b: the same trailer, the data RRV at page 2560 starts with `ED 60 ...`.
- In the entire 50-file inventory, `0x81010000` occurs only in these two files; all
  others have `0` there. This is a strong correlate, **not** a documented encryption
  flag. The code therefore gives the field the neutral name `trailer` and the
  classification the name `OpaqueOrEncrypted`.
- The check is structural: a non-zero Info2 trailer together with no valid RRV entries
  or with invalid RRV headers leads to this class. An encrypted container whose RRV
  structure happens to still look valid would not be detected reliably this way; the
  detection is therefore an evidence-based hint, not a decryption function.

An intermediate state after encryption was disabled showed that even a formally valid
container can be incomplete: in App-A the trailer was already 0 and the RRV header
valid, but the data RRV bucket was filled entirely with `FF`. The parser then saw 64
design notes and 0 documents, while Notes COM already listed 41 documents. Without an
oracle, this state cannot be distinguished from a database that intentionally has no
documents. This underlines the point: for critical extractions, the on-disk state must
be checked against Notes.

## 4. Field and content extraction

### 4.1 Why the naive item rule is not enough

The evaluation of the 7,184 notes revealed three real layout peculiarities:

1. **`ITEM_SUMMARY` is not a reliable indication of the storage location for every note.**
   In App-B contacts, `Form` with flags `0x0000` or `$UpdatedBy` with `0x0040` can
   still be stored inline; conversely, a duplicate sealed `Body` item with the summary
   bit can be located in the non-summary area. A naive flag walk returns shifted, and
   therefore wrong, fields there.
2. **Non-summary data can be located inside the note record.** The non-summary identifier
   is not always a page number (`identifier << 8` → object with a 68-byte header). For
   the contacts it points to a **relative offset in the note record**; the values follow
   the inline values. `non_summary_size` is then the length of exactly this area. The
   two forms are distinguished by means of the bounds and the verified header.
3. **The header can carry an item count that is too large.** For App-A note `0x90E`,
   the header stated 26 items, but only 21 valid descriptors actually followed; the
   values started directly after them. The parser detects the longest descriptor
   sequence whose name IDs all exist in the UNK table (falling back to the BDB name
   list) and marks the correction with `header_count_adjusted`. The 21 fields then
   match Notes COM (including `Form=FormExample`, `status=Abgelehnt`).

The modern item walk (`walk_items_adaptive`) therefore derives the number of inline
bytes from the record and the verified non-summary area, and uses subset sum to find an
assignment that has as few conflicts as possible with the `ITEM_SUMMARY` flags. Sizes
and header/RRV identity must match exactly; otherwise it falls back to the flag-based
walk and reports the rest as a gap. The tests in `crates/nsf-core/src/item.rs` cover the
three cases with synthetic records.

### 4.2 Coverage

The following numbers are the state **before** the nibble decoding described in
section 10. The current figure is 7,235/7,235 complete item walks; the other updated
totals are in section 10.3.

Aggregate over the 17 readable initial fixtures (with the current parser):

- **7,184 of 7,184 notes (100 %)** have a complete item walk; no
  `ValueOverrunsRecord`/`Unexplained` cases remain in the initial corpus.
- **2,555 notes** with a non-empty CD stream, **273,912 CD records**, **2,406 embedded
  images** with a total of approx. **12.48 MB** of extracted bytes.
- **0 `$FILE` attachments** were extracted; this evaluation was not yet implemented at
  that time (now section 17).
- The non-summary payload accounting (`external_bytes_used == available`) matches for
  all notes with non-summary data.

After decrypting and compacting (section 5):

| | App-A | App-B |
|---|---:|---:|
| File size | 2,101,248 | 1,290,240 |
| RRV entries | 153 | 146 |
| verified notes | 105 | 133 |
| `DOCUMENT` class, raw | 41 | 33 |
| of which probable deletion stubs (64-byte header, 0 items) | 0 | 13 |
| Live documents | **41** | **20** |
| Design notes | 62 | 98 |
| Notes with non-summary data | 75 | 71 |
| HTML fields | 0 | 0 |
| Rich text fields | 131 | 100 |
| CD notes / CD records | 6 / 43 | 3 / 19 |
| Image attachments / bytes | 5 / 3,314 | 2 / 1,305 |
| Item walk complete | 105/105 | 133/133 |

The 13 App-B "documents" with a 64-byte header and 0 items are not counted as live
documents; Notes COM `AllDocuments` also returns only the other 20. Classifying them as
deletion stubs is a heuristic based on their shape, not a documented flag.

### 4.3 Independent Notes COM oracle

The raw/API differences documented here and in the first part of section 8.1 were
explained by the nibble decoding described in section 10; the historical individual
examples are kept as the derivation.

The installed version is HCL Notes/Domino 14.5.100.26062. The decisive call in Windows
PowerShell is

```powershell
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDatabase('', 'C:\path\to\copy.nsf')
```

The ProgID `Notes.NotesSession`, which was also tried, returned a `System.__ComObject`
without usable Notes members in our environment. A first attempt to start Notes this way
had triggered read accesses to local files (Notes wrote startup metadata). The affected
originals and the fixture copy were restored from the previously hash-verified backups;
the restoration was checked against all 50 inventory hashes. Since then the rule has
been: open Notes only on separate copies, and open originals only when expressly
necessary and with a before/after hash.

`scripts/notes-oracle.ps1` uses `AllDocuments` to export NoteID, UNID, item count,
deleted flag, selected fields, views and entry counts as text or JSON. For the two
decrypted application databases (`corpus/final2`), the comparison gave:

| Check | App-A | App-B |
|---|---:|---:|
| Notes `AllDocuments.Count` | 41 | 20 |
| Parser live documents | 41 | 20 |
| NoteID set complete in the parser | 41/41 | 20/20 |
| UniversalID exact | 40/41 | 18/20 |
| `Form` field exact | 39/41 | 20/20 |
| of Notes `Items.Count` | 30/41 | 20/20 |

The three UNID differences observed at that time concerned individual low bits (specific
document IDs and UNID values are not listed here). The bytes were checked again on disk
and via COM. The differences were later fully explained by the nibble decoding described
in section 10; since then the UNID output has matched `NotesDocument.UniversalID`.

The text values that differed in single characters in two App-A documents at that time
(parser on-disk value vs. Notes COM) were also part of the same nibble layer and are
eliminated after decoding. The historical example values are not reproduced here for
privacy reasons.

The item count differences are not evidence of missing fields: Notes `Items.Count` hides
some internal/duplicate items. Example `0x8FE` has 27 descriptor values according to the
parser (including multiple occurrences of `history`, `letters`, `$FILE`), while Notes
`Items` lists 25 names and omits two `letters` entries. The identity check and the size
reconciliation work on the descriptors, not on this API view.

**Rich text cross-check:** For `help145_client.nsf`, note `0x8FA`, Notes
`GetFirstItem("Body").Text` returns 1,093 characters; the parser returns 1,233
characters (including the line breaks we inserted) from 723 CD records. After removing
all non-ASCII characters (Notes contains `®`, U+00AE, twice) and all whitespace, both
texts are **exactly equal (871 characters)**. This proves the CD text extraction for
this real document independently of the Sherlock parser. The image attachments have not
yet been checked byte by byte against Notes.

## 5. Disabling encryption and compacting – what actually happened

The user disabled the encryption of App-A and App-B in Notes. What was observed across
several snapshots:

1. Initial state: App-A (2.6 MB) and App-B (47.4 MB) are marked with `0x81010000`; RRV
   data unreadable. Notes COM already showed the databases with 41 and 20 documents
   respectively (after user login).
2. After the switch, App-B at first still appeared with `0x81030000` and flags
   `0xC240`; the parser classified it as `OPAQUE_OR_ENCRYPTED`. After that, both files
   became considerably smaller (App-A 2,101,248 bytes, App-B 1,290,240 bytes), the
   Info2 trailer was 0, RRV headers valid – but the data RRV bucket was still filled
   with `FF`. Parser: 64 and 98 design notes respectively, 0 documents; Notes COM:
   still 41 and 20 documents respectively.
3. Calling `db.Compact()` via Notes COM on both databases (return value 0 in each case)
   had the effect that the data RRV bucket contained the document references afterwards.
   Parser: App-A 105 verified notes / 41 live documents; App-B 133 / 20 live documents
   (13 additional, probable deletion stubs with a 64-byte header). The NoteID sets
   match Notes COM.
4. The user closed Notes completely; after that, `corpus/final2` was copied as the final
   on-disk snapshot. The App-A hash changed once more on closing; App-B stayed the
   same. All reports in section 4.3 refer to `corpus/final2`.

**Conclusion:** In this run, disabling encryption alone was not sufficient for an
independent reader to see the documents on disk. A `db.Compact()` on the Notes side (or
an equivalent complete rewrite) was necessary to fill the document RRV persistently.
File sizes alone or a valid header are not proof of completeness. An NSF writer would
have to establish the same consistency, not just copy bytes.

## 6. Status of assumptions and deliberate limits

> Largely superseded: UNID differences in section 10, LMBCS in 16.2, attachments in 17,
> images in 19.3, non-summary buckets in 20, the writer from section 21 on.

- **Confirmed:** header layouts, superblock/BDB/bucket resolution, ODS 20 special case,
  identity check, field names from UNK, typical text/number/date/list values, CD text
  for the checked document, COM oracle via `Lotus.NotesSession`.
- **Confirmed after correction:** `ITEM_SUMMARY` is a strong but not sufficient storage
  location heuristic; the non-summary identifier can point to an object relatively
  within the record or as a page offset; the header item count can be outdated.
- **Partial:** Embedded images are collected and named, but not checked byte by byte
  against Notes. `$FILE` attachments: see section 17. Text is ASCII-based; LMBCS special
  characters are not represented in `body_text` (in normal text fields, non-ASCII bytes
  are shown as `.`).
- **Not solved:** decoding encrypted DBs (requires Notes ID/key); hidden
  fields/semantics of forms and views; multiple non-summary objects per note; unknown
  UNID/form differences; writer.
- **No panics as a goal:** All lengths/offsets are checked. The deterministic smoke test
  `cargo run --release -p nsf-core --example robustness_smoke -- corpus/fixtures`
  checked 18 files with 684 variants, truncated or mutated at individual header bytes,
  through `Database::open` + `inspect`: **0 panics** (180 truncated variants still
  opened, the rest were cleanly refused). A coverage-guided fuzz run over all 50 files
  with random mutations and a time budget is still outstanding.

## 7. Reproduction

```powershell
cargo +stable-x86_64-pc-windows-gnu test
cargo +stable-x86_64-pc-windows-gnu build --release
.\target\release\nsf-lens.exe check (Get-ChildItem corpus\fixtures -File).FullName
.\target\release\nsf-lens.exe inspect corpus\final2\App-A.nsf
cargo +stable-x86_64-pc-windows-gnu run -q -p nsf-core --example corpus_probe -- corpus/final2

# Only on a copy; Notes opens/writes metadata!
powershell -NoProfile -STA -File scripts\notes-oracle.ps1 `
  -DatabasePath (Resolve-Path 'corpus\oracle-input\App-A.nsf').Path `
  -Fields 'Form,Subject,firstName,lastName' -Json
```

`corpus/`, `out/` and `references/` are in `.gitignore` and not part of the deliverable.
The local `corpus/final2` was the on-disk state after the controlled
decryption/compacting and was later changed by being opened with Notes again (see
section 8). The current immutable working snapshot is `corpus/v2/pristine`;
`corpus/fixtures` contains the unchanged initial copies (including the two files that
were encrypted at that time).

## 8. Addendum: field-level COM comparison and item gaps (continued)

New, separate copies were created for the second run: `corpus/v2/pristine` is the pure
parser snapshot (App-A SHA-256 `[local hash removed]`, App-B
`[local hash removed]`), `corpus/v2/oracle-start` the separate oracle copy.
`corpus/final2` has since been changed by a later Notes oracle run and is therefore no
longer the immutable reference snapshot. Notes mutates files when opening them – even if
you only read.

### 8.1 Automatic field comparison

New tools:

- `nsf-lens export <file> --output <json>` exports versioned JSON
  (`nsf-lens-export/v1`): documents, NoteID, UNID, fields with NameID, flags,
  declared/effective kind and typed value.
- `scripts/notes-oracle.ps1 -AllItems -Json` exports all Notes items (name, type,
  ValueLength, IsSummary, text) via `Lotus.NotesSession`.
- `scripts/compare-oracle.ps1` compares the two automatically and writes a JSON report
  (`out/oracle-diff-v2-*.json`).

Result on `corpus/v2/pristine` against `corpus/v2/oracle-start`:

| Metric | App-A | App-B |
|---|---:|---:|
| Documents oracle / export / missing | 41 / 41 / 0 | 20 / 20 / 0 |
| UNID exact | 41/41 | 20/20 |
| comparable business values matching (incl. ASCII folding) | 512 | 300 |
| business values differing | 0 | 0 |
| business values with missing field name | 6 | 0 |
| additional export fields that Notes `Items` does not list | 9 | 6 |
| types whose values cannot be compared (rich text, time, `$FILE`, …) | 96 fields | 40 fields |

"Business" here means: the field name does not start with `$`. Texts are CRLF/LF
normalized; non-ASCII characters are folded to `.` on the oracle side, as in the reader.
Duplicate field names that Notes cannot distinguish (e.g. `history`) are compared only
once, because `NotesDocument.Items` returns the first text for all entries of such a
name. `$MIMETrack`, `$UpdatedBy`, `$FILE`, `$NoteHasNativeMIME` etc. are counted
separately: Notes changes these metadata when opening, and `$FILE` is not returned as a
text item by the reader.

**Intermediate state before decoding:** Without the nibble recovery described in section
10, there were 793 matching values out of 818 business values, 19 value differences and
three UNID differences. Examples of the raw values at that time: `TERM?1` instead of
`TERM01`, `AuditExbmple` instead of `AuditExample`, `Beispieltexb` instead of
`Beispieltext`, `2026-11-13 02:46` instead of `22:46`. The differences were not random
bit errors, but the missing nibble layer. The pattern also appeared in a target NSF
freshly created by Notes; that was the decisive hint of an active format encoding.

(Explained in section 16.1.) Six App-A fields (`deaktiviert`, NameID 107) remain as a **name gap**: the value is
read, but the UNK name is empty in both BDB slots.

### 8.2 The last six item gaps are closed

After the item recovery, the 17 readable initial fixtures had **7,184 of 7,184** notes
with a complete item walk; after the nibble decoding it is **7,235 of 7,235**. The
causes of the last item gaps:

- In `bookmark.nsf`/`bookmark.ntf`/`mail145.ntf`/`names.nsf`, an outdated item count
  that was too large was followed by value bytes that looked like further descriptors.
  The item count is now not only checked for valid NameIDs; instead, a complete layout
  (inline/non-summary reconciliation + type plausibility) is tried for each candidate,
  and the largest candidate that fits cleanly wins.
- In `bookmark.ntf`, note `0x12A6`, the bucket slot was smaller, at 322 bytes, than the
  declared note size (332 bytes); the last ten value bytes were still within the bucket
  padding. The record window is now `max(slot_len,
  note.size)`, still limited by the
  file size.
- `deaktiviert` remains as a **name gap** (NameID 107), but is not a missing value: the
  raw value `2026-11-19 21:15` is read and exported.

## 9. W0: export/reimport based on the Notes API

Implemented in `scripts/notes-import.ps1` and `scripts/verify-w0.ps1`; exclusively on
copies. Procedure:

1. `nsf-lens export` creates JSON from `corpus/v2/pristine`.
2. Notes opens a copy of the source, creates an empty target NSF with `CreateCopy` and
   writes one new document per exported document via `CreateDocument`,
   `ReplaceItemValue` and `Save(true,false,false)`.
3. `db.Compact()` is part of the commit: without this step, the target was visible
   within the same Notes instance, but an independent parser did not yet see the new
   documents.
4. A **fresh** Notes COM oracle reads the target; `verify-w0.ps1` compares every
   imported field against the export, independently of the raw parser.

Supported scope in v0: unique business fields (name does not start with `$`) with the
effective type text, text list or number. Rich text, binary/object fields, time/ranges,
duplicate names and nameless fields are counted and not silently changed.

| | App-A | App-B |
|---|---:|---:|
| documents created | 41 | 20 |
| fields imported | 512 | 300 |
| of which text / text list / number | 397 / 6 / 109 | 202 / 0 / 98 |
| read back via Notes COM and compared exactly | **512/512** | **300/300** |
| save errors | 0 | 0 |
| skipped system fields (`$…`) | 89 | 43 |
| skipped unsupported types | 34 (32 rich text, 2 number range) | 13 (5 time, 6 unknown, 2 rich text) |
| skipped duplicate names | 20 | 11 |
| skipped nameless fields | 6 | 0 |

From the point of view of Notes, the targets are therefore complete for the imported
subset. After the decoder described in section 10, the raw parser output of these
targets also matches the Notes oracle: App-A 505 business values matched, 0 differences,
7 missing names; App-B 298 matched, 0 differences, 2 missing names. W0 remains a **Notes
API reimport**, not a byte-exact writer; but the field values are now also correct in
raw form.

Reproduction:

```powershell
$tool = '.\target\release\nsf-lens.exe'
& $tool export corpus\v2\pristine\App-A.nsf --output out\export-v2-App-A.json
Copy-Item corpus\v2\pristine\App-A.nsf corpus\v2\w0\source-App-A.nsf -Force

powershell -NoProfile -STA -File scripts\notes-import.ps1 `
  -ExportJson (Resolve-Path out\export-v2-App-A.json).Path `
  -SourceNsf (Resolve-Path corpus\v2\w0\source-App-A.nsf).Path `
  -TargetNsf (Join-Path $PWD 'out\w0\target-App-A.nsf') `
  -ReportJson (Join-Path $PWD 'out\w0-import-App-A.json')

# Open the target separately; Notes changes the oracle copy:
Copy-Item out\w0\target-App-A.nsf corpus\v2\w0-oracle\target-App-A.nsf -Force
powershell -NoProfile -STA -File scripts\notes-oracle.ps1 `
  -DatabasePath (Resolve-Path corpus\v2\w0-oracle\target-App-A.nsf).Path `
  -AllItems -Json | Set-Content out\oracle-w0-App-A.json -Encoding utf8

.\scripts\verify-w0.ps1 -SourceExport out\export-v2-App-A.json `
  -TargetOracle out\oracle-w0-App-A.json `
  -ImportReport out\w0-import-App-A.json
```

The file names in the example are to be replaced accordingly for App-B; the results of
the runs are kept locally in `out/` (`export-v2-*.json`, `oracle-v2-*.json`,
`w0-import-*.json`, `oracle-w0-*.json`, `w0-verify-*.json`).

## 10. Nibble layer: cause of the raw/API difference resolved

### 10.1 Controlled experiment

Using `Lotus.NotesSession`, a new ODS 55 database without design and without formulas was
created through `GetDbDirectory("").CreateDatabase(path, $true)`. One document was given
text, number and list fields with `ReplaceItemValue`, followed by
`Save(true,false,false)` and `db.Compact()`. Even this minimal NSF showed the effect: the
text `Sachbearbeiter` was stored raw in the file as `Safhbearbeiter`, but Notes COM, after a
**new process on a separate copy**, still read `Sachbearbeiter`. An identical second run gave
the same result.

A 12,000-byte pattern text produced 20 byte differences. All 20 were at
`absolute_offset % 512 == 0x42` (block size 512 bytes). A third, freshly written
12,000-byte field immediately showed the shift after an edit through Notes: the changed
value started eight bytes later, while the differences were still at absolute offsets
`k*512 + 0x42`. In a fresh text matrix NSF, all 23 affected blocks had the same new low
nibble value in byte `0x42`, while the high nibbles matched the original text. This is not
random bit corruption and not encryption of the whole value.

### 10.2 Rule and implementation

For each summary bucket (size `S` in bytes, `N = S / 512`):

- The first block is the normal bucket header. For every following block `p`
  (`1 <= p < N`), the high nibble at `base + p*512 + 0x42` is the original high nibble;
  the low nibble is the bucket-wide key value.
- The original nibbles are stored as a table in the last `ceil(N/2)` bytes of the bucket,
  **packed two per byte (high/low nibble) and in reverse block order**. For block `p`:
  `entry = bucket[S-1-(p>>1)]`; for even `p` the original comes from `entry >> 4`, for odd
  `p` from `entry & 0x0F`.
- The restored byte is `(stored & 0xF0) | original_low`.
- The table is covered by `footer_size` (e.g. 8 bytes for 8 KiB, a table share of 62 bytes
  for a 62 KiB bucket with `footer_size=64`); the slot table lies before it and stays
  unchanged.

Confirmations:

- For the pattern NSF, the table contained the expected 23 original nibbles, including the
  three positions where original and key happened to be equal (hence only 20 visible byte
  changes). After an edit by Notes, the table had been rewritten consistently.
- Targeted changes to other bytes in the same block (positions 0, 2, 60, 64, 65, 67, 68,
  70, 76, 81, 128, 256, 384, 510, 511) did not change the low nibble at `0x42`. This is
  incompatible with a block checksum over all bytes and fits the per-bucket table.
- Changing the original byte at position `0x42` changed the raw byte only in the high
  nibble; after the Notes edit, the table was written with the new original nibble. A
  manual change of the key nibble, by contrast, led to
  `DbMarkCorrupt(Bucket is corrupt), File=dbbktbuf.c`: Notes therefore checks the nibble
  layer as an integrity condition.

Implemented in `crates/nsf-core/src/bucket.rs`:
`descramble_bucket_nibbles(file, bucket_offset)` checks signature, size, footer and table
length, works only on a mutable copy and counts changed bytes. Since then,
`Database::open` has owned a private `Vec<u8>` copy of the input buffer and applies the
function to all `summary_bucket_offsets`; invalid buckets stay unchanged. The public API
remains read-only. Two new unit tests cover the restoration and the rejecting footer
check.

### 10.3 Measurement before/after decoding

| Metric | before | after |
|---|---:|---:|
| UNIDs exact (of 61) | 58 | **61** |
| Business values matched | 793 / 818 | **812 / 818** |
| Business values with a value difference | 19 | **0** |
| Business values with only the name missing | 6 | 6 |
| verified notes (17 readable fixtures) | 7,184 | **7,235** |
| Document-class notes | 2,518 | **2,539** |
| Notes with a complete item walk | 7,184 / 7,184 | **7,235 / 7,235** |
| CD notes / CD records | 2,555 / 273,912 | **2,609 / 284,893** |
| HTML fields / rich text fields | 2,351 / 8,498 | **2,451 / 8,698** |
| embedded images / bytes | 2,406 / 12,478,019 | **2,465 / 12,770,427** |

The 7 business values counted as ASCII fold matches are the known non-ASCII limit: Notes
returns one Unicode letter, the reader shows several replacement dots for its multibyte
bytes. They are no longer a raw/API difference. `compare-oracle.ps1` now reports
`ascii_fold_matches` separately for this. The 6 missing names remain the already known
BDB/UNK gap (`deaktiviert`, NameID 107). Three combined system field differences in App-A
and six in App-B concern `$MIMETrack`/`$UpdatedBy` metadata, which Notes adds or rewrites
on opening.

## 11. W1: nibble encoder, roundtrip and in-memory edit

### 11.1 Encoder

`scramble_bucket_nibbles` in `crates/nsf-core/src/bucket.rs` is the counterpart of
`descramble_bucket_nibbles`. From a decoded bucket:

1. the original nibble of each following block is written to the table, which is packed
   backwards;
2. the low nibble of each following block (and of the key placeholder in the first block)
   is set to the chosen key nibble;
3. high nibbles, header, footer and all other bytes stay unchanged.

The function validates the key (`0..=15`), size, footer and table length and changes
nothing on errors. New tests in `bucket.rs` check four blocks with different original
nibbles, table packing, the return to the initial state and the rejection of invalid keys.
The test run now comprises **21 unit tests**.

### 11.2 Byte-exact roundtrip

The new workspace crate `crates/nsf-writer` (separate from the stable `nsf-lens` CLI)
offers `reencode_nibble_layer`, an example `reencode` and the private function
`encode_buckets`. The input is the copy already decoded by `Database`; the output is a new
buffer.

Run with the release build:

- **22/22 raw inputs** gave a byte-identical file after decode → reencode (same SHA-256):
  16 readable fixtures, the two application snapshots and four minimal/experiment files.
- With **forced key 5** for `minimal1.nsf`: our parser reads `Sachbearbeiter` after decoding;
  a fresh Notes COM process on a copy returns the same field values and no corruption
  message.
- With **forced key 7** for the complete App-A (2,101,248 bytes, 7 summary buckets): a
  fresh Notes COM oracle opens 41 documents; the field comparison against the source oracle
  stays at 41/41 UNIDs, 512 business matches, 0 value differences and 6 missing names.
  Notes therefore accepts arbitrary key nibbles as long as they are consistent.
- Earlier cross-check: Notes answers a deliberately changed key nibble without a matching
  table with `DbMarkCorrupt(Bucket is corrupt)`.

### 11.3 In-memory edit and Notes cross-check

`nsf-writer::edit_text_field_same_length` looks for a unique text field in the decoded
copy, replaces ASCII bytes of equal length and then re-encodes the nibble layer. Tested
with `out/minimal/minimal1.nsf` (note `0x8F6`, field `TextF`):

| Change | changed bytes | our parser | Notes COM (fresh process, copy) |
|---|---:|---|---|
| `Sachbearbeiter` → `Xachbearbeiter` | 1 | `Xachbearbeiter` | `Xachbearbeiter` |
| `Sachbearbeiter` → `Saxhbearbeiter` | 2 | `Saxhbearbeiter` | `Saxhbearbeiter` |

The second change deliberately hits the byte at offset `0x42` of the block: besides the
data byte, the encoder changes the table nibble. Notes opens the copy, returns the new text
field and still returns the same value after reopening in another fresh process. The file
stays readable for the parser with 3 verified notes / 1 document.

### 11.4 Assessment

This is the W1 **roundtrip and editing layer** on a decoded copy: no new arbitrary content,
no change of lengths/descriptors, no independent serialization of Information2, superblock,
BDB, RRV bucket or new summary buckets. W2 (a new NSF from scratch, free buckets/bitmaps)
therefore remains the next step, not yet implemented. The existing `nsf-lens` CLI stays
read-only; the `nsf-writer` examples write only to new paths and never overwrite the
source.

### 11.5 W2a: seed-based minimal prototype

`scripts/create-minimal-seed.ps1` creates a small ODS 55 NSF with one document through
Notes COM (text fields, three numbers, one text list). This is deliberately only a **seed**
generated by Notes, not a container of our own. The example
`nsf-writer/examples/seed_variant.rs` applies several W1 operations to its decoded copy:

1. `TextA`: `Aktiv` → `Test1` (same length);
2. `TextE`: `Synthetic` stays unchanged (already in the anonymized seed);
3. `TextF`: `Sachbearbeiter` → `Testbearbeiter` (hits the table nibble);
4. `NumberA`: `2.0` → `42.0` through `edit_number_field` (8 IEEE 754 bytes).

327,680 seed bytes became 327,680 output bytes with **10 changed bytes**; our parser reads
the new file with 4 entries, 1 verified note and one document. A fresh Notes COM process
returns `TextA=Test1`, `TextE=Synthetic`, `TextF=Testbearbeiter`, `NumberA=42` without a
corruption message. A second fresh process on the same oracle copy still returns one
document and `TextF=Testbearbeiter`, `NumberA=42`.

**Assessment:** This validates the write chain on a copy and the nibble-correct
number/text edit. It is not a from-zero W2 container: the writer does not newly create any
superblocks, BDB, RRV buckets, summary buckets, slot tables or note records and does not
manage free buckets/bitmaps. Exactly this structural serialization remains open as W2. Text
lists and time values were not mutated either (the seed text list stays readable, but
unchanged).

### 11.6 W2b: embedded minimal template

The Notes COM seed from 11.5 is embedded in `crates/nsf-writer/templates/minimal1.rle.hex`
as a hexadecimal RLE file (18,048 characters; 9,024 packed bytes for 327,680 raw bytes).
The format is a trivial stream of our own: `0xFF, value, u32le length` for repetitions and
`literal_len (1..127), bytes` for literals. `nsf-writer::template::embedded_seed_bytes`
expands it with full length checks; `synthetic_minimal_database` applies the W1 text/number
operations in memory.

The example `generate_minimal <new-file.nsf>` needs **neither an external seed file nor a
Notes COM call at runtime**. The crate alone produces a 327,680-byte ODS 55 file with
SHA-256 prefix `ADA90393755465EE…`. Our parser reports 4 entries / 1 verified note /
1 document. A fresh Notes process opens the new file with one document and reads
`TextA=Test1`, `TextE=Synthetic`, `TextF=Testbearbeiter`, `NumberA=42`; no corruption
message. Two new tests in `nsf-writer` check expansion/parsing and determinism (23 tests in
total).

After a privacy audit, the template was regenerated: the previous Notes seed contained a
local path in the compressed superblock metadata and a user name in plain-text field data.
The current template was created through a temporary drive letter, the names were replaced
with generic test values, and it was checked for compressed metadata. The earlier Git
objects with the old template were removed from the `main` history.

**The limit remains:** the seed generated by Notes COM sits in the crate as a resource. The
generator does not write a container from scratch, but expands and mutates a validated
template. W2 in the narrower sense (newly serializing all container structures from typed
objects, creating allocations/bitmaps/RRV itself) is still open.

## 12. W2 from-zero: first building blocks

The first serializer of our own for the from-zero path is a **CX literal encoder** in
`crates/nsf-core/src/cx.rs`:

- `compress_cx_literals(data)` writes a valid CX stream in mode 7 with `0 + 8 bit` literals
  and the same end marker as the reader. It does not compress; the output is
  `9 bits per input byte + marker`.
- `compress_cx_chain_literals(data)` wraps it in the length-prefixed chain form for
  superblock and BDB bodies.
- Two new unit tests check roundtrips through `decompress_cx` and `decompress_cx_chain` for
  empty, short, binary and 1 KiB inputs.

The crate thus has 23 core tests plus 2 template tests. The encoder is only one building
block: **W2 from-zero has not been produced yet.** Missing next are the structural
serializers for file header/Info2, superblock body with summary bucket map, BDB/UNK, RRV
buckets, summary bucket with slot table and nibble layer, note record, and the bitmap/free
space management. Only when these create a new file from our own Rust data structures and
both Notes and our own parser accept it is this goal reached.

### 12.1 First header serializers

`crates/nsf-writer/src/container.rs` now serializes the header fields known to the reader
into buffers of its own:

- file header + DBINFO core (128 bytes) + Information2 (124 bytes) from `DbHeader`/`Info2`;
- the 100-byte superblock header from `Superblock`;
- parser roundtrips for all three are tested.

The superblock header of the fresh Notes seed is **byte-identical** with the serializer
(100/100 bytes). In the file/DBINFO header, **63 bytes** in the template remain unmodeled:
Notes stores further DBINFO extension fields there, outside the 128 core bytes read by the
reader. These bytes are explicitly **not** copied from the template; they must be defined
from the format and serialized in a next round. The header serializers are therefore an
intermediate state, not yet a finished from-zero file.

In addition, `serialize_rrv_bucket` serializes modern RRV buckets from
`initial_rrv_identifier` and a list of `RrvLocation` entries: 32-byte header, 8-byte
entries, safety/gap markers and an XOR-32 checksum over the entire entry area. A test feeds
both RRV buckets of the seed into the existing reader structures and compares the newly
generated entries with the parsed ones. The representation of empty slots is logically
equivalent here (null slots in the serializer vs. release markers in the grown template);
the checksum value is recalculated from the generated bytes and accepted by the reader.

Test status: 23 core tests plus 5 writer tests = **28 unit tests**.

### 12.2 BDB serializer

`serialize_bdb` generates a stored BDB of our own from a `Bdb` model: RRV bucket
descriptors, UNK entries (text offset, length, type, class), the text table of the field
names and a literal-only CX body. A test reads the seed's BDB, serializes it again and
parses it with `Bdb::parse_modern`; the model is equal including all UNK names and
descriptors, and the literal-compressed body fits into the 4096-byte slot. Additional
header fields (timestamps/checksums) that `Bdb` does not model deliberately stay zero in
it. Status: 23 core tests plus 6 writer tests = **29 unit tests**.

### 12.3 Simple run CX encoder

> Superseded by section 21.3: Notes does not read such streams. `compress_cx`
> replaces the run encoder.

`compress_cx_runs` and `compress_cx_chain_runs` in `nsf-core::cx` extend the literal
encoder with CX back-references at distance 1 for sequences of at least three equal bytes
(at most 257 bytes per run). The test covers empty, short and long zero and `0xAA` runs and
mixed data; all are read back exactly through `decompress_cx` or `decompress_cx_chain`.
This is not yet a general LZ compressor, but a useful building block for superblock/BDB
areas that are mostly filled with zeros. Status: 24 core tests plus 6 writer tests =
**30 unit tests**.

### 12.4 Complete superblock block

`serialize_superblock` assembles header, run-compressed CX body and footer (XOR-32
checksum) into a superblock from an uncompressed body. The test takes the body of the fresh
seed, rebuilds the block and reads it back with `Superblock::parse`, `decompress_cx_chain`
and `SuperblockFooter::parse`; body and checksum match. The test validates our own parser,
not whether Notes accepts a newly generated complete container (which is still missing). The
run CX encoder mainly shrinks zero regions, but is not yet a general LZ compressor. Status:
24 core tests + 7 writer tests = **31 unit tests**.

### 12.5 Note header serializer

`serialize_note_header` writes the fields modeled by the reader for a 64-byte compact or
100-byte full note header (signature, size, RRV ID, OIDs/times, flags, class, item/response
count, non-summary identifier/size and access/creation/parent/folder fields). A test
serializes the headers of the notes from the seed and compares them after
`NoteHeader::parse_modern`. Reserved gap bytes are deliberately set to zero. Status: 24 core
tests + 8 writer tests = **32 unit tests**.

## 13. Controlled C API diffs (Notes 9.0.1 SDK / Notes 14.5 runtime)

Native probes were built with portable MSVC, `NotesInitExtended(argc, argv)` and
`argv[1]=C:\HCL\Notes\notes.ini`. `NSFDbCreate(path, 0xFF01, TRUE)` created a 327,680-byte
ODS 55 file. `NSFNoteCreate` + `NSFItemSetText("TextA","Hallo")` +
`NSFItemSetNumber("NumberA",42)` + `NSFNoteUpdate(0)` ran without errors; the file
initially stayed at 327,680 bytes. Only a fresh Notes COM process flushed it to 458,752
bytes.

Three snapshots (A empty, B after the C API note, C after the Notes flush) were compared:

| Field | A | B | C |
|---|---:|---:|---:|
| fresh superblock slot | 0 @ 0x800 | 1 @ 0xF800 | 1 @ 0xF800 |
| write_count | 2 | 5 | 9 |
| summary_descriptor_pages | 0 | 1 | 1 |
| number_of_summary_buckets | 0 | 1 | 1 |
| body uncompressed | 22946 | 35248 | 35253 |
| data_note_identifier_table_size | 18 | 18 | 23 |
| data_rrv_position | 0 | 1232 | 1232 |
| BDB write_count | - | 3 | 6 |
| BDB UNK names | - | 3 | 12 |

Changed bytes: A->B 5,936 (204 runs), B->C 3,877 (649 runs), A->C 9,155 (793 runs). New
summary/BDB/RRV structures are already in place before the flush. After the flush, Notes
adds in particular UNK field names and the data note identifier table. Bitmap size (4096)
and number_of_bitmaps (1) stay constant.

Changed early header values (32-bit LE, offset 0x18 etc.) were recorded as raw values;
their assignment to named DBINFO extension fields is still open. After the flush, the C
API note carries class byte 0x0000/flags 0x0206; `NSFNoteSetInfo(_NOTE_CLASS)` and
`NSFNoteGetInfo` returned 1 in memory, but the stored class remained 0. A `"Form"` field
did not change this.

Snapshots and probes are kept, ignored, under `out/capi`; the repository tests stay
unchanged at 32.

### 13.1 Assignment of the changed DBINFO fields

Some of the early changed header values (file offset = DBINFO offset + 6) can be assigned
with certainty: `0x18` corresponds to DBINFO+18 `available_non_data_rrv_id` (A=274, B=278,
C=314); `0x3e` to DBINFO+56 `data_rrv_position` (0 -> 1232); `0x42` to DBINFO+60
`first_data_rrv_id` (0 -> 2294); `0x46` to DBINFO+64 `available_data_rrv_id` (0 -> 2298);
`0x68` to DBINFO+98, the number of allocated RRVs (3 -> 5 -> 14); `0x70` to DBINFO+106,
non-bucket allocations (13 -> 16 -> 24). The DWORDs at `0x22` and `0x88` are timedates and
correspond to the bucket modification time. Further changed words (`0xac`, `0x15c`,
`0x1c4`, `0x2ec`, `0x3b6`, `0x3d4`) are to be assigned to DBINFO extension fields that are
not yet named.

## 14. Summary bucket slot enumeration (parser fix)

The C API series with Notes flush showed: Notes COM reported three documents, our parser
only two. The note IDs 0x8F6/0x8FA/0x8FE were present as FFFFFFFF tombstones in the data
RRV bucket at 0x4D000. The summary bucket 0x4B000, however, contained five slots, among
them the three DOCUMENT records (class 0x0001), correctly. `Database::enumerate_notes` now
additionally searches the slot tables of all summary buckets from the descriptor map,
skips records already reported by means of their RRV identifier and classifies new records
as BucketSlot with bucket/slot index. Regression on the snapshot shared-3.nsf: enumeration
12 entries, 5 verified notes (3 DOCUMENT), Notes COM 3 documents. The seed stays at 4
entries/1 DOCUMENT. The public statistics `bucket_slot_entries` and `rrv_entries` include
the additionally discovered summary slots.

### 14.1 Allocation bitmap from the series experiment

> Resolved in section 21.2: the area is the allocation bitmap, its position
> follows from the superblock header.

In the flushed shared-1..3 bodies, there is a 4096-byte area at body offset 0x2032. Zero
bits (0 = used, 1 = free) grow with every flushed C API note: 316 -> 377 -> 437, with new
structured runs 193-222/224-225/227-255 and 257-286/289/291-319 respectively. The first
runs (0-7, 9-127, 129-158, 161-191) stay constant. This confirms the area as an allocation
bitmap candidate and the semantics 0=used/1=free. The exact assignment of the approx. 60
additional blocks per C API note to summary/RRV/log structures and the derivation of the
start address from general header fields remain open.

## 15. Systematic matrix of fresh C API databases

> Superseded by section 21.2: the allocation bitmap has been found and its position follows
> from the superblock header. The candidates below were steps on the way there.

For each case, a new database was created with NSFDbCreate, note(s) were set through the C
API, the database was opened/flushed by a fresh Notes COM and then compared. The variables
were the number of notes (0,1,2,3), TextA length (5,100,500,2000,5000,20000; 50000 was
refused by NSFNoteUpdate with error 561), NumberA and Form.

- Documents/verified notes grow with the number of notes as expected.
- The previous candidate at body offset 0x2032 is refuted: the flushed empty DB has 1419
  zero bits, with 1 note only 188; text length/Number/Form do not change the bits, only
  the number of notes does (188/249/309). This is not a general allocation bitmap.
- A second 2048-byte area from body offset 0x30B0, by contrast, correlates strongly with
  the amount of text: zero bits 427 (length 5/100/500), 459 (2000), 523 (5000), 643
  (20000). The growing zero-bit run ends at 431 -> 463 -> 527 -> 655; at 20000 it is split
  by free gaps 312-319. With 2/3 notes and an unchanged amount of text it stays at 427;
  Number/Form do not change it. This is a clearly better allocation bitmap candidate, but
  the mapping of the bit positions to file blocks is still open.

Raw data: out/capi/matrix/*.pre.nsf, *.post.nsf, *.sbbody and *.oracle.json (ignored).

### 15.1 Extended systematic matrix (field count, field name, fill byte, saves, update, delete)

Around 62 fresh C API databases in several families, each with its own path and Notes COM
flush:

- Text lengths 0..32000 (20 cases): all successful up to 32000; superblock body size,
  summary bucket count, non-summary count and log size stay constant.
- Field count 1/2/4/8/16/32 with the same total amount of text: UNK table grows 12->74,
  the zero-bit candidate 0x30B0 stays constant at 427; non-empty file blocks grow
  813->829.
- Field names TextA/Body/Subject/Form/Title/X/VeryLongCustomFieldName/$Body: 0x30B0 stays
  at 427.
- Fill bytes A/B/Space/FF at length 3000: 0x30B0 stays at 459 (only the amount of text
  counts).
- Saves 1/2/3/5: 0x30B0 stays at 427, although non-empty blocks increase.
- Notes 4/5 with text length 200: 0x30B0 stays at 427; Notes COM correctly counts 4/5
  documents.
- Update 1000->1000 / 5000->1000: z30b0 stays at 427 and 523 respectively (shrinking does
  not lower it). Update 1000->5000: 427 (although TextA has 5000 bytes stored). Update
  1000->20000: file grows to 524288, number_of_summary_buckets 1->2, body stays at 35253,
  z30b0=675.
- Delete of a 1000-byte note: docs=0, z30b0 stays at 427. Delete of a 10000-byte note:
  stays at 643.
- Summary descriptor free counters: largest_free/second_largest_free change with text
  length (e.g. 3/26 at 5, 4/50 at 2000, 5/106 at 4000, 6/116 at 32000), but not with field
  count (3/22 vs 3/19).

Conclusion: 0x30B0 is neither a simple global allocation bitmap (field count/notes
increase usage without a bit change) nor a pure text count (update 1000->5000 stays at
427, shrinking stays at 523). It could be a high-water/bucket allocation state. The exact
semantics remain open; the parser remains experimental.

### 15.2 Automated window search over the body and the entire file

A prefix-sum-based scan of all 2048-byte windows (step 1 in the superblock body, step 256
in the physical file) looked for zero-bit counts growing monotonically with text length
(lengths 5/1000/1500/2000/3000/4000/8000/12000/20000/32000). In the body, large areas
around 0x1000–0x1475 did give large spans, but non-monotonic values (text bytes or their
compression). No physical 2048-byte window of the file was monotonic over the four lengths
5/2000/5000/20000. The only clearly monotonically rising body candidate remains 0x30B0
(427/459/523/643). There was no new independent bitmap finding.

### 15.3 DBCLASS symbols from nsfdb.h and class experiment

The SDK header nsfdb.h contains, among others, DBCLASS_BY_EXTENSION=0,
DBCLASS_NOTEFILE=0xFF01, DBCLASS_TEMPLATEFILE=0xFF04, GIANTNOTEFILE=0xFF05,
HUGENOTEFILE=0xFF06, ONEDOCFILE=0xFF07, OBJSTORE=0xFF0C, V4NOTEFILE=0xFF0E,
V85NOTEFILE=0xFF12, V9NOTEFILE=0xFF13. Tested with NSFDbCreate(dbcclass): auto/FF01/FF04
create 327680-byte ODS55 with flags 0x4240; V85 -> ODS51, V9 -> ODS52; several old classes
(ONEDOC/GIANT/HUGE/V4) give ODS20/0x0240 with bdb_position=768; DBCLASS_OBJSTORE fails at
NSFDbOpen with error 5000. The class is therefore another driver of header flags, but does
not provide a new ODS55 constructor. DBCREATE_* flags also present in the header (e.g.
NO_FREE_OVERWRITE, FORM_BUCKET_OPT, DISABLE_TXN_LOGGING, MAINTAIN_LAST_ACCESSED,
IS_MAILBOX, LARGE_UNKTABLE) could set individual DBINFO flags selectively and are to be
tested in a further experiment.

### 15.4 DBCREATE_* flags

With NSFDbCreateExtended, fresh DBs were tested for DBCREATE_LOCALSECURITY,
OBJSTORE_NEVER, MAX_SPECIFIED, NORESPONSE_INFO, NOUNREAD, NO_FREE_OVERWRITE,
FORM_BUCKET_OPT, DISABLE_TXN_LOGGING, MAINTAIN_LAST_ACCESSED, IS_MAILBOX and
LARGE_UNKTABLE. Result: all successful variants gave 327680-byte ODS55 files with
database_class 0xFF01 and database_flags 0x4240 like the base; DBCREATE_LOCALSECURITY
failed with error 6402. The flags therefore do not directly change the parsed header
flags; whether they are stored in other DBINFO fields or take effect only after a Notes
flush remains open.

### 15.5 DBCREATE flags after the Notes flush

The empty databases created with NSFDbCreateExtended (11 successful flags) were then
opened/flushed by a fresh Notes. All became 458752 bytes in size, body 31152,
database_flags 0x4240, BDB write_count 4, summary_buckets 1, non_summary_buckets 0,
docs 0. After removing the timestamp/DBID noise, only 6 changed bytes in 3 small areas
(0x4,0xe,0xe4) occur between opt_none and each flag variant. No flag therefore leaves a
visible layout/body change in an empty DB; any effect would have to be checked with
note/template operations.

### 15.6 Systematic evaluation of the HCL C API documentation repo and NSFDbSpaceUsage

The official repo HCL-TECH-SOFTWARE/domino-c-api-docs was cloned to
references/domino-c-api-docs (2756 files). docs/reference contains Data, Func and Symb;
Symb has 767 Markdown pages. An automatic keyword scan (bitmap, bucket, alloc, free,
dbinfo, rrv, superblock, descriptor, block, summary, compress, note_class, noteid, space,
size, object, blockid, sequence) gave, for example, 16 bitmap, 5 bucket, 25 alloc, 23
free, 3 dbinfo, 8 rrv, 26 block, 29 summary, 25 space, 106 size and 74 object hits. Among
others, RRV_xxx (only RRV_ALIGNMENT/RRV_DELETED, no layout documentation), OBJECT_xxx, ODS
types, DBCREATE_xxx, DBCOMPACT_xxx, UPDATE_xxx, OPEN_xxx and NSF_INFO_SIZE were checked.
New promising function: NSFDbSpaceUsage (returns real allocation/free space figures).

Measurement with our own C program on Notes 14.5: alloc+free is always 458752. Example:
text length 5 alloc=393472 free=65280; length 1000 alloc=394496 free=64256; 5000
alloc=398592 free=60160; 20000 alloc=413696 free=45056; 32000 alloc=425728 free=33024.
Field count 1 alloc=394496, field count 32 alloc=395264. The values document real
allocated bytes, but none of the previous zero-bit counters (0x2032, 0x30B0) corresponds
to them directly (e.g. 427 zero bits vs. 393472/256=1537 used 256-byte blocks). Other
possible symbol levers: UPDATE_NOCOMMIT/UPDATE_NOSTUB, OPEN_SUMMARY/OPEN_CANONICAL,
DBCOMPACT_RECOVER_SPACE_ONLY/ENABLE_FORM_BKT_OPT, NSFDbSpaceUsageScaled.

### 15.7 NSFDbSpaceUsageScaled and window matching

NSFDbSpaceUsageScaled returns a granularity of 256 bytes. Measured allocated/free
granules: length 5 1537/255, 1000 1541/251, 2000 1545/247, 5000 1557/235, 20000 1616/176,
32000 1663/129, fields1 1541/251, fields32 1544/248; the sum is always 1792 (=458752/256).
A search over all start positions of the superblock body for windows of widths
224,256,512,1024,2048,4096 whose zero-bit count exactly matches the free or allocated
granules over six lengths found no hit. The previous body candidates are therefore not a
simple allocation bitmap with 1 bit per 256-byte granule.

### 15.8 DBCOMPACT symbol flags

NSFDbCompactExtended options were tested on copies of a 458752-byte DB with a deleted long
note: 0 (base), DBCOMPACT_RECOVER_SPACE_ONLY=0x400000,
DBCOMPACT_RECOVER_ALL_SPACE=0x4000000, ENABLE_FORM_BKT_OPT=0x20000, NO_INPLACE=0x100,
NO_INDEXES=1. base/RECOVER_ONLY/RECOVER_ALL stayed at 458752 (changes 0/18/27 bytes),
form_bkt and no_inplace reported a target size of 393216, but the file stayed at 458752
(many body changes), noindexes became 327680. RECOVER_SPACE_ONLY changed only 18 bytes:
among others DBINFO checksums/times, superblock header/body bytes at
0x25e0/0x115e0/0x40012/0x40038/0x400fc; RECOVER_ALL 27 bytes. The bitmap correction alone
therefore changes few bytes in several copies/places; not a complete understanding of the
bitmap, but a strongly narrowed-down difference case.

#### 15.8.1 RECOVER_SPACE_ONLY: decompressed bodies unchanged

The decompressed superblock bodies of base, recover_only and recover_all are
byte-identical (35248 bytes). The 18 and 27 changed raw bytes respectively therefore lie
only in superblock headers/version copies, DBINFO fields and a few BDB header/body bytes
(0x40012/0x40038/0x400fc). The bitmap correction alone does not change the actual
superblock body; earlier candidate windows in the body therefore cannot be the bitmap
corrected by DBCOMPACT_RECOVER_SPACE_ONLY. This changes the direction of the search: the
physical allocation bitmap could be a separate structure outside the superblock body that
is mirrored only in a few places (header/BDB) during a normal flush/compact.

### 15.8.2 Normalized RECOVER_SPACE_ONLY comparison over five DB states

Important: without OPTION=0 normalization of the baseline, large time/re-encoding diffs
arise. After both base and recover_only had been processed from the same source with
NSFDbCompactExtended(option0) and RECOVER_SPACE_ONLY respectively, each of the five states
(empty, len5000, del_short, del_long, grow20) shows exactly 26 changed bytes. Common
offsets include 0x2ec, 0x33a/0x33b, 0x37a-0x381, 0x802/0x803/0x83c, 0xf802/0xf803/0xf83c;
in addition there are a few state-dependent bytes in the compressed superblock areas (e.g.
0xad9/0xada, 0x2847/0x2848). A second recovery and RECOVER_ALL produce large diffs against
the baseline (re-encoding/time) and are therefore not directly usable as a bitmap signal.
The decompressed bodies stay unchanged for RECOVER_ONLY; the 26 bytes concern
header/compression bytes.

### 15.8.3 Byte interpretation of the 26 recovery difference bytes (empty, normalized)

Raw values base->recover_only: 0x2EC 0x10->0x0E (unnamed DBINFO counter); 0x33A/33B part
of a timedate; 0x37A-0x381 eight bytes of a timedate/reserved field set to zero; 0x802/803
and 0xF802/803 superblock modification time; 0x83C 0x10->0x0E and 0xF83C 0x0E->0x0C
superblock write_count copies; 0xAD9/ADA and 0xFAD9/FADA bytes in the compressed
superblock body. In BDB slot 0 at 0x3F000: header offset 0x12/13 timedate, header offset
0x38/39 value 0xB346->0xB4E6 (unnamed), compressed bytes 0xEB/EC. The remaining changes
are therefore time/copy/counter bytes, not a visible bitmap in the body. The unnamed
DBINFO counter 0x2EC and the BDB field 0x38 are concrete candidates for future header
parsers.

### 15.8.4 Cross-state validation of the unknown fields

In five states (empty, len5000, del_short, del_long, grow20), RECOVER_SPACE_ONLY changes:
header DWORD 0x2EC by -2 each time (16->14,21->19,17->15,17->15,18->16); superblock
write_count of the two copies likewise by -2 (the higher and the lower one in each case).
Header 0x2EC is therefore another write counter (offset by 2 from the highest superblock
copy). The BDB field at header offset 0x38 changes only in the BDB slot active in each
case: empty/grow20 slot 0 (0x3F000) from 45894->46310 and 45328->46532 respectively;
len5000/del_short/del_long slot 1 (0x40000) from 45323->46512,45536->46258,45153->46766.
It is a slot-local state/check value, not a global bitmap counter. Header timedate 0x33A
changes as expected. These fields are thus located for further parser modeling.

## 16. Corrections and COM comparison of all note classes (2026-12-22)

Snapshot: current files of App-A and App-B, copied and opened with Notes only as a copy.
Both have Info2 trailer 0 and valid RRV buckets; the compact done by Notes after encryption
was switched off is included, another one is not necessary. The SHA-256 of the originals
stayed unchanged.

### 16.1 The last field name was missing in every modern file

The "name gap" from sections 8 and 10 (`deaktiviert`, NameID 107) was **not a property of
the file, but a read error**: the text length in the BDB header does not include the four
prefix bytes, so the reader cut the text off four bytes too early. The last name was
affected in all modern BDBs checked, 848 field occurrences in the corpus. The BDB
serializer contained the same error, which is why our own roundtrip could not reveal it.
The new test reads the template written by Notes. Only NameID 707 in `bookmark.nsf/.ntf`
remains unnamed.

### 16.2 LMBCS

`scripts/lmbcs-oracle.ps1` has Notes itself (`nnotes.dll!OSTranslate`) translate the
Unicode characters up to U+1FFFF to LMBCS and back. The decoder agrees for
**129,023 of 129,023** characters (`lmbcs_check`). The single-byte tables are measured
values, the CJK groups come from `encoding_rs`; only the CP950 user-defined area is
calculated separately, because the web standard provides different characters there.
U+1FFFF is the limit of the measurement, not the limit of the decoder.

### 16.3 Shortened item lists

The previous statement "100% complete item walks" was **too optimistic**. If a value did
not fit the type heuristic, the reader tried shorter item tables until one looked
inconspicuous, and then reported `complete`. For 100 corpus notes, the correction changed
the item list, e.g. from 1 to 22 items.

Measurement over all notes (`walk_coverage`): after header, table and values, 0–3 or 8–11
bytes remain in modern records, occasionally 6–7. A shortened table is now accepted only if
it explains the record to that extent; the count given in the header applies if it does so,
even with unusual values.

### 16.4 Result

| Comparison with Notes COM | Result |
|---|---|
| App-A, values | 568/568, 7/7 times, 41/41 UNIDs |
| App-B, values | 333/333, 5/5 times, 20/20 UNIDs |
| Item names in the corpus, 8,622 notes | 8,271 identical |
| … COM hides object items / merges items of the same name | 338 |
| … reported by the reader as unresolved (`alog4.ntf`) | 13 |
| … unexplained | 0 |

The item comparison checks names and order, **not the values** of the design notes. Rich
text, MIME, object and range values are not value-compared either. The corpus now counts
8,625 notes instead of 7,235, because since section 14 slots that were missing through the
RRV entries are found as well.

The oracle itself had two errors: COM converts MIME on access and then reports items that
are not stored (now `ConvertMime = $false`), and the output went through the OEM code page
(now UTF-8). The ASCII tolerance in the comparison script has been removed.

## 17. Attachments (2026-12-22)

### 17.1 Test file with known content

`scripts/create-attachment-seed.ps1` has Notes attach 17 known files, once each with
compression 0, 1 and 2: empty, 1 and 2 bytes, 4,095–4,097 and 65,535–65,537 bytes, null
bytes, text, random data, mixed (2.7 MB), a program (3 MB) and a file name with umlauts.
Notes stores small and incompressible files uncompressed anyway. The reader returns
**51 of 51 byte-identical**.

### 17.2 Comparison with Notes

`scripts/attachments-oracle.ps1` has Notes (`NSFNoteExtractFile`) extract every `$FILE`
item of **all** notes in a copy and compares NoteID, size and SHA-256. Missed attachments
would therefore be noticed.

| Database | Notes | Reader | Equal |
|---|---:|---:|---:|
| Test file | 51 | 51 | 51 |
| App-A | 18 | 18 | 18 |
| App-B | 2 | 2 | 2 |
| `bookmark.nsf` | 65 | 65 | 65 |
| `bookmark.ntf` | 65 | 65 | 65 |
| `mail145.ntf` | 7 | 7 | 7 |
| 13 other fixtures | 0 | 0 | – |
| **Total** | **208** | **208** | **208** |

Outside the test file, LZ1 occurs four times (two each in App-A and App-B) and Huffman
three times (`mail145.ntf`).

The first run showed additional files from Notes: three for App-A and six for App-B. They
are **not stored as attachments**: Notes converts MIME items on opening and returns parts of
unknown type (here serialized Java objects and MessagePack) as `$FILE`. With
`OPEN_RAW_MIME` they disappear. Files that exist only in MIME parts are read by
`attachments` since section 18.

Notes does not open 50 notes (48 in App-B, one each in `bookmark.nsf` and `log.ntf`)
(status `0x0225`, deleted); the reader reports no attachments there.

### 17.3 Encrypted documents

After `Encrypt()` on a copy of the test file, the reader reports all **51 of 51** files as
encrypted. The first version took `ITEM_SEAL` for the indicator and therefore refused every
attachment; see `docs/format-notes.md`.

### 17.4 Robustness

A file is returned only if the SHA-1 and length of the stored data, the original size and,
for Huffman, the byte sum are correct. The 684 cases of the smoke test now also read all
attachments, plus 20,000 random inputs for the decoders: 0 panics.

### 17.5 Open

- ~~Files in MIME parts.~~ Done, see section 18.
- Object signature `0x0007` of older databases: no test case available.
- Attachments moved out to DAOS: no test case available.

## 18. MIME (2026-12-22)

### 18.1 Test file with known content

`scripts/create-mime-seed.py` generates 16 mails: three character sets, HTML, alternatives,
nested parts, files up to 3 MB (also empty and with umlauts), long texts, a forwarded mail,
identical file names, many header fields. `scripts/create-mime-seed.ps1` imports them with
Notes and creates five further documents via COM.

| Check | Result |
|---|---|
| Parts against the original mails (type, name, content) | 32/32 |
| Texts against the original mails (UTF-8, ISO-8859-1, Windows-1252) | 20/20 |
| Subject lines against the original mails | 16/16 |

For text parts, the comparison ignores line endings.

### 18.2 Comparison with Notes

`scripts/mime-oracle.ps1` has Notes walk through and decode the MIME parts. NoteID, item,
type, size and SHA-256 are compared.

| Database | Notes | Reader | Equal |
|---|---:|---:|---:|
| Test file | 50 | 50 | 50 |
| App-A | 3 | 3 | 3 |
| App-B | 6 | 6 | 6 |

The nine parts in App-A and App-B are program data (serialized Java objects, MessagePack),
not files. The other fixtures contain no MIME items.

The reader previously output mail header fields such as sender, subject and date as garbage
bytes. Now 190/190 values and 16/16 times in the test file match Notes. App-A (568/568),
App-B (333/333) and the attachments (208/208) are unchanged.

### 18.3 Encrypted mails and an error in item assignment

After `Encrypt()` on a copy, all 62 encrypted MIME items are reported as such. The run
uncovered two older errors through which **values were assigned to the wrong items** and the
notes were nevertheless reported as completely read:

- The non-summary object can end in unused bytes. The reader assumed that it is exactly as
  long as the values.
- A small page number was taken for a position in a long note.

After that, 190/190 values and 37/37 times match here too. If a layout cannot be confirmed,
the reader now reports `layout_not_confirmed`. This does not occur in the 8,625 notes of the
corpus, and no value has changed there.

### 18.4 Robustness

The smoke test now also reads MIME: 684 cases in the corpus and 76 with the two MIME files,
plus 20,000 damaged MIME items: 0 panics.

### 18.5 Open

- Shared objects (flag 8) and parts of type 4: no test case available.
- `export` outputs HTML items with 76 leading null bytes as a raw value.

## 19. Rich text (2026-12-22)

### 19.1 Errors found

- Paragraphs were never recognized: the reader looked for `0x6D` (`CDDECSFIELD`) instead of
  `0x81` and instead broke the line after every text run.
- It read the non-summary object as a single stream instead of per item.
- **Compressed values** (flag `0x8000`) were output as raw bytes without any message. In the
  corpus this affects only `mail145.ntf`. The format was confirmed on 1,230 pairs of values
  (stored and decompressed by Notes).
- `show` called values that had been read "not resolved" if they are located in the note
  record.

### 19.2 Test file with known content

`scripts/create-richtext-seed.ps1` creates ten documents: umlauts and other scripts, style
changes, line breaks, a table, a text of 4,000 paragraphs (seven items), an empty field and
four images (GIF, JPEG, PNG). A second copy was compressed with `ncompact -c -n -v`.

| Check | uncompressed | compressed |
|---|---:|---:|
| Texts against the specification | 10/10 | 10/10 |
| Images against the specification (SHA-256) | 4/4 | 4/4 |

Line breaks at the end of the text do not count in this comparison.

### 19.3 Comparison with Notes

`scripts/richtext-oracle.ps1` has Notes walk through the CD records of all rich text items
and convert the text. The comparison is per item, with SHA-256 over all records, in the 18
corpus files and both test files, for all note classes:

| Check | Items |
|---|---:|
| compared | 10,023 |
| CD records byte-identical | 10,023 |
| text identical character for character | 9,118 (1,631 of them not empty) |
| text differs only in whitespace | 905 |
| text differs otherwise | 0 |

All 905 differences concern fields with tables: 811 items contain table records themselves;
for the other 94 (15 forms) the table begins in another item of the same field. Notes pads
tables with additional tabs and line breaks; this is not reproduced.

Not compared: 50 notes that Notes does not open, and nine notes in `alog4.ntf` with values
that the reader reports as unread (section 16).

`scripts/images-oracle.ps1` exports the notes as DXL and compares every image:

| Check | Images |
|---|---:|
| contained in DXL | 2,761 |
| of these read byte-identical | 2,761 |
| additionally read | 513 |

The additional images are in items `$ImageData0000` to `$ImageData0007`, which the DXL
comparison does not cover. Their records are byte-identical with Notes, and size and segment
count match the header.

All 23 file references in the text name a file that is attached to the same note.

### 19.4 Regression

Values (568, 333, 190), attachments (208/208) and MIME (59/59) are unchanged. Of 8,863
notes, 294 differ from the previous state, all in `mail145.ntf` and only in compressed items
(1,422 values). Robustness: 684 cases in the corpus, 152 with the four test files and 20,000
damaged CD streams, 0 panics.

### 19.5 Open

- Styles, links, sections and old Notes bitmaps (`0x95` to `0x98`) are not evaluated.

## 20. Non-summary buckets and raw values of all items (2026-12-22)

### 20.1 Finding

In `alog4.ntf`, values of 13 notes were missing. They are located in a non-summary bucket;
the address names bucket and slot instead of a page. Among 148 local files, seven other HCL
templates (all ODS 43) have such buckets, 46 in total. They were copied as test data. All
163 slot addresses lead to an object with matching size and RRV ID.

Notes 14.5 does not create such buckets when downgrading (`ncompact -c -R`) to ODS 43. It
was therefore not possible to generate a file with a multi-page bucket map; this case is
reported and not guessed.

### 20.2 Raw values of all items

`scripts/items-raw-oracle.ps1` hashes every item value the way Notes holds it in memory.
This also covers formulas, actions and other types that the previous value comparison skips,
and all note classes.

| Check | Result |
|---|---:|
| Databases | 25 |
| notes compared | 9,042 |
| items byte-identical | 152,258 |
| items with a different value | 0 |
| present only in Notes | 0 |
| shown only by the reader | 164 |

The 164 items are object references that Notes hides (in the new files all of them
`$ViewContainer`). Notes does not open 51 notes.

The comparison showed a small error: for types without their own handling, the type word
remained on the value. This affected six items with compiled LotusScript (`0x0014`) and
placeholders without a value (`0x0000`). `export` therefore output 1,227 empty fields as
`00 00`; they are now empty.

### 20.3 Further checks

- Rich text of the seven new files: 353/353 items with identical CD records, text in eight
  items with tables differs only in whitespace; 62/62 images byte-identical. In `alog4.ntf`,
  too, all rich text items are now read and match.
- Of the 8,863 notes of the previous corpus, only the 13 from `alog4.ntf` and the empty
  fields mentioned above change. Values (568, 333, 190) and MIME are unchanged.
- The writer writes back the nibble layer for these buckets too: 28 of 28 readable files are
  byte-identical after the roundtrip.
- Robustness: 684 cases in the corpus, 266 with the new files, 152 with the earlier test
  files, 0 panics.

## 21. Writing: values of any length (2026-12-22)

`nsf_writer::set_field` replaces a text, a text list or a number in an existing document.
The result is always a new file. Only ODS 55 is verified; other versions are refused.

### 21.1 Text to LMBCS

`encode_lmbcs` produces the same bytes as Notes: **129,023 of 129,023** characters and
**60,000 of 60,000** randomly mixed strings are equal (`scripts/lmbcs-oracle.ps1`,
`scripts/lmbcs-strings-oracle.ps1`, `lmbcs_check`).

### 21.2 Management data

- **Allocation bitmap:** In 15 files, all known structures are marked as allocated.
  `set_field` does not allocate new pages; the bitmap stays the same.
- **Free space of the buckets:** The formula is correct for 578 buckets from 23 files.
- **Superblock body:** The division works out exactly in 24 files.
- **RRV:** The current data RRV bucket is recorded in the superblock. The reader now uses it;
  this changes nothing for the 8,863 notes of the corpus.

### 21.3 Superblock compression

Notes first reported "Super block corrupt" and "Bitmap checksum incorrect". The causes were
an end marker that Notes does not write, and back references that Notes reads differently
from our decoder. The three rules in the format notes hold for all 67,409 back references
from 50 real streams. Since then no message has appeared.

### 21.4 Views

Changed values were immediately readable correctly, but views showed the old ones. The
cross-check with a file changed by Notes showed the new ones; so the test was valid. What
was missing was the time of the newest document in the file header (`0x88`). In all 19 files
checked it matches the newest document time.

`nupdall` saw the changes even before that, provided the bucket times were correct. The log
of changed notes was not necessary for this, but is maintained as Notes does.

### 21.5 Comparison with Notes

Random changes in a test file with 120 documents (`scripts/create-edit-seed.ps1`,
`edit_many`, `scripts/check-edits.ps1`):

| Changes | moved to another bucket | no space | Values equal | old view entries |
|---:|---:|---:|---:|---:|
| 80 | 2 | 0 | 72/72 | 0 |
| 400 | 10 | 199 | 134/134 | 0 |
| 800 | 11 | 552 | 149/149 | 0 |

`nfixup -F -V` reports no error in any of the three files. Afterwards Notes was able to
create 50 documents and delete one in each; the changed values stayed the same. After
`ncompact -c` they matched as well. (For the first file, `ncompact` ran before the documents
were created, because Notes programs started in parallel interfered with each other.)

`edit_sample` changes text fields in copies of existing databases:

| Check | Result |
|---|---:|
| Databases | 5 |
| changed fields | 273 |
| notes in these files | 2,805 |
| other items changed (own reader) | 0 |
| items byte-identical between Notes and reader | 51,019 |
| items with a different value | 0 |
| shown only by the reader | 69 |

The 69 items are the object references from section 20.2, unchanged from the originals. One
note is not opened by Notes in the original either.

### 21.6 Regression

- 68 tests, `clippy` without warnings.
- 8,863 notes of the corpus: items and values unchanged. Raw values of the eight other
  templates likewise.
- Nibble roundtrip: 27 of 27 readable files byte-identical.
- Robustness: 988 cases, 0 panics.

### 21.7 Limits

- Without space in an existing bucket, the change was refused; in a full test file this
  affected more than half of the attempts. Fixed in section 23.
- Also refused are encrypted, signed, compressed and multiply occurring fields, as well as
  values outside the note record.
- Other field types and new fields are still missing (added in sections 24 to 26). New
  documents: section 22.
- `$UpdatedBy` and `$Revisions` are not updated. Replication and full-text index are not
  verified (replication: sections 27 to 29).
- Start Notes programs only one after another during checks. When started in parallel, one
  reported "Shared Memory from a previous Notes/Domino run" and aborted.

## 22. Writing: new documents (2026-12-22)

`nsf_writer::create_document` creates a document with texts, text lists and numbers. Here,
too, the result is always a new file, and only ODS 55 is accepted.

### 22.1 What Notes changes on creation

Comparison of a file before and after saving via COM:

- bucket, bucket map, RRV entry and log as in section 21,
- list of document IDs in the superblock,
- three counters and two times in the file header, plus the counter `0x336` (section 27),
- the universal ID index.

Our result changes the same places in the same way. Not reproduced is a counter (`0x2EC`)
that Notes increments in every session.

### 22.2 Universal ID index

The hash function was derived from 189 documents to which Notes gave specifically chosen
universal IDs. It is correct for **9,010 of 9,010** entries from 26 files. In nine files,
every entry also matches the originator ID in the note header.

This revealed an error in `set_field`: it left the sequence number and sequence time in the
index and the sequence number of the item at their old state. Both are now updated.

### 22.3 Comparison with Notes

`edit_many` creates documents and randomly changes fields in between, including in the new
documents. Values, view and lookup by universal ID are checked:

| Source file | created | Values equal | old view entries |
|---|---:|---:|---:|
| 120 documents | 28 of 40 | 196/196 | 0 |
| 60 of them deleted | 63 of 150 | 361/361 | 0 |
| same, then `ncompact` | 7 of 80 | 112/112 | 0 |
| two gaps in the ID list | 30 of 30 | 150/150 | 0 |

Refusals occurred only for lack of space in the bucket. `nfixup` found no errors. Notes then
created 50 documents, deleted one and compacted; the values stayed the same.

The first pass showed two wrong values: list entries that consist only of a line break.
Notes stores them differently; the writer now does too.

`edit_sample` in copies of seven existing databases:

| Check | Result |
|---|---:|
| changed fields | 250 |
| created documents | 113 |
| other items changed (own reader) | 0 |
| items byte-identical between Notes and reader | 55,088 |
| items with a different value | 0 |
| documents found by universal ID | 1,271 of 1,271 |

`nfixup` reported nothing. Notes does not open 49 notes, the same ones as in the originals;
the 83 items shown only by the reader are the known object references. The newest document in
each case could be changed and saved again in Notes.

74 tests pass, including one with randomly damaged files. The reader is unchanged in this
step.

### 22.4 Limits

- No pages were allocated in this step. Refusal occurred if no bucket had space, if the page
  of the universal ID index was full (eight of 25 attempts in `log.nsf`) or if the RRV
  bucket was full. Fixed in section 23.
- Field names had to occur in the database already (fixed in section 24). Names with `$` are
  blocked; new documents therefore have no `$UpdatedBy`.
- Date values (fixed in section 25), rich text (section 26), attachments (section 28)
  and response documents (section 29) are missing.
- A database that had never contained a document was refused (fixed in section 26).
- Replication and full-text index are not verified (replication: sections 27 to 29).

## 23. Writing: new space (2026-12-22)

`set_field` and `create_document` now allocate space themselves. The rules come from
files into which Notes wrote documents step by step until the respective structure was
full: summary buckets and their map, bitmaps, data RRV buckets with BDB, and pages in the
universal ID index. The result is in `docs/format-notes.md`.

### 23.1 Errors found

- **Checksum in the BDB header:** It was calculated incorrectly. Notes ignored the block
  and reported "RRV container header was invalid".
- **Second page of the bucket map (reader):** The reader calculated the map length
  correctly for one page only. In addition, the nibble layer of the page stored elsewhere
  was unknown; the reader guessed bucket positions from neighbouring entries. Both have
  been replaced.
- **Second page of the bucket map (writer):** The first attempt left out the nibble of the
  first sector. Notes opened the file with all 12,210 documents, but `nfixup` left only
  267 of them. Notes' own files remained complete in the process. After the correction,
  all 12,210 are kept.

### 23.2 Comparison with Notes

`edit_many` creates documents and randomly changes fields in between. After that come
`nfixup`, the value comparison and, where stated, the comparison of the view. Then Notes
creates 50 documents, deletes one and compacts, and everything is checked again:

| Source file | created | changes | values equal, before and after | stale view entries |
|---|---:|---:|---:|---:|
| 120 documents, new RRV buckets | 1,500 | 300 | 7,611/7,611 | 0 |
| half of the documents deleted | 700 | 200 | 3,565/3,565 | 0 |
| same, then `ncompact` | 80 | 300 | 517/517 | 0 |
| texts up to 12,000 characters, three bitmaps | 900 | 500 | 4,651/4,651 | not checked |
| 540 buckets, the map becomes full | 450 | 87 | 2,336/2,336 | not checked |
| map already has two pages | 200 | 198 | 1,194/1,194 | not checked |

No attempt was refused for lack of space any more.

`edit_sample` in copies of seven existing databases, 250 changed fields and 1,350 new
documents:

| Check | Result |
|---|---:|
| other items changed (own reader) | 0 |
| items byte-identical between Notes and reader | 86,247 |
| items with a different value | 0 |
| documents found via the universal ID | 2,508 of 2,508 |

`nfixup` reported nothing. The 83 items shown only by the reader are the known object
references, and there are 49 notes that Notes does not open, both as in section 22. The
newest document in each case could be saved again in Notes.

### 23.3 Size limits

Measured by saving via COM and compared with
[HCL's list of limits](https://help.hcl-software.com/notes/14.5.0/client/fram_limits_of_notes_r.html):

| Limit | measured | according to HCL |
|---|---|---|
| value of a field | 32,767 bytes including type identifier | 32 KB |
| summary data per document | 63 KB saved, 64,000 bytes refused | 64 KB |

HCL gives higher values for databases in which the limit for summary data has been raised
to 16 MB. The writer stays with the smaller ones there too.

### 23.4 Further checks

- 80 tests pass. One of them damages files at random, including in the structures that now
  grow along; there is no crash.
- Export of 18 test databases before and after the change to the reader: 8,863 notes,
  0 differences.
- Byte round trip: 16 of 18 files equal. The other two are old, encrypted versions of
  App-A and App-B whose buckets are not readable.

### 23.5 Limits

- The universal ID index grows up to 512 entries, which is enough for about 36,000 to
  50,000 documents (estimated). After that, the writer refuses.
- The superblock and the BDB block must fit into their existing space.
- Still applies: ODS 55 only. At that time only text, text lists and numbers worked, and
  the database had to have contained a document at least once (fixed in sections 24 to
  26).
- Replication and full-text index have not been checked (replication: sections 27 to 29).

## 24. Writing: new field names (2026-12-22)

`create_document` enters unknown field names in the name table (BDB). `add_field` adds a
field to an existing document.

### 24.1 Hash table of the names

For 130 specifically chosen names, which Notes entered into growing tables in six steps,
the full hash value could be calculated from the remainders for different table sizes. The
function derived from this produces all tables of the test databases exactly as Notes wrote
them. Before each entry, the writer rebuilds the existing table and refuses if it differs.

The reader did not understand two forms of very large name tables: several text blocks
(more than 64 KB of names) and uncompressed CX segments. Both have been added.

### 24.2 Comparison with Notes

`edit_many` creates documents with additional fields and adds fields to others, with
umlauts in the name and varying value types:

| Check | File 1 | File 2 |
|---|---:|---:|
| new field names | 40 | 502 |
| new documents / added fields | 300 / 70 | 500 / 51 |
| values equal in Notes | 1,965/1,965 | 3,154/3,154 |
| stale view entries | 0 | 0 |

After that, Notes wrote a document with all of these names in upper case and 30 of its
own. It found every existing name again: the table grew by exactly 30. All values were
still equal after `ncompact` as well.

`edit_sample` in copies of seven existing and six converted databases (24.4): 333 changed
and 332 added fields, 935 new documents.

| Check | Result |
|---|---:|
| other items changed (own reader) | 0 |
| items equal between Notes and reader | 627,287 |
| items with a different value | 1 |
| documents found via the universal ID | 4,773 of 4,773 |

The one different value (type `0x0100`) also differs in the unedited file. `nfixup`
reported nothing.

Two unnecessary refusals came to light in the process, both fixed: databases with
attachments have a second index with shorter keys, and in documents with responses the
response IDs come before the non-summary values. The response relationships were preserved.

### 24.3 Limits

Notes allows 250 characters per name and accepted just under 65,535 names in one database.
The writer refuses:

- names that begin with `$`, are empty or are longer than 250 characters,
- new names with characters other than those from CP850 (Western European script), because
  only their lower-casing has been compared with Notes,
- new names if all of them together need more than 64,918 bytes,
- new fields in profile documents if the modification time is written as well: they are not
  in the universal ID index.

87 tests pass. The export of the 18 test databases is unchanged (8,863 notes, 0
differences).

### 24.4 Converting older databases

The writer writes ODS 55 only. `ncompact -c` of the installed Notes version brings copies
of older databases to this level without any further setting. Checked with five files in
ODS 43, one in ODS 52 and one in ODS 20, read before and after with the project's own
reader:

| Check | Result |
|---|---:|
| notes before / after | 3,494 / 3,491 |
| same note ID and universal ID | 3,491 |
| same items | 551,108 |

The three missing entries did not have a single field. The only differences are `$Flags`,
`$Daos` and `$LargeSummary`, which Notes itself sets during conversion. The writer then
edited six of the seven results (24.2); the seventh contains no documents.

## 25. Writing: date values (2026-12-22)

`FieldValue::Time` writes a date, a time or a point in time, `FieldValue::TimeList` writes
lists and date ranges. The models were around 50 values that Notes itself saved, including
time zones, limits of the calendar and date ranges.

### 25.1 Comparison with Notes

`edit_many` produced two databases with random date values alongside texts and numbers:
dates 1753 to 2954, points in time 1980 to 2101, offset from UTC up to ±12:45 hours. The
comparison converts the expected points in time to local time with Windows, not with
`nsf-core`:

| Check | File 1 | File 2 |
|---|---:|---:|
| values equal in Notes | 1,971/1,971 | 2,541/2,541 |
| of which date fields | 191 | 217 |
| stale view entries | 0 | 0 |
| equal after work in Notes, `ncompact` and `nfixup` | 1,971 | 2,541 |

`nfixup` reported nothing. In a document with all forms, `@Year`, `@Hour`, `@Adjust`,
`@Date` and comparisons calculate correctly, the search by date finds it, and a view sorted
by date places it between documents from Notes.

`edit_sample` in copies of twelve existing databases, every third added field a date: 0
other items changed, 87,744 items equal between Notes and reader, 1 different (the same one
as in 24.2, also in the unedited file).

### 25.2 Reader

- Until now the reader output dates without a time, times without a date and empty values
  as bytes, and likewise points in time from 2269 onwards. They now appear as ISO 8601 in
  `show` and `export`.
- `export` also outputs date lists and date ranges. In the 18 test databases this adds
  5,279 values; the remaining 143,861 fields are unchanged.
- 29 February 2000 was output as 1 March. A test now checks every day from 1753 to 9999.
- 838 date fields remain `null` in the export: almost all of them consist of null bytes.

### 25.3 Limits

The writer refuses:

- points in time without an offset from UTC or with one that does not fall on a quarter of
  an hour,
- years before 1753, because Notes counts by the Julian calendar there,
- date ranges whose end lies before the start (except for times) or whose ends have
  different forms,
- empty entries in lists.

If a list also contains date ranges, they come after the single values, as in Notes.
`@Elements` does not count them there, not even in lists that Notes itself creates. A date
field cannot be changed into a list, because the field type stays.

91 tests pass.

## 26. Writing: long texts, rich text, empty databases (2026-12-22)

`FieldValue::LongText` stores a text outside the summary values, `FieldValue::RichText`
writes text with paragraphs, bold, italic, underline, strikethrough and font size. Storage
follows Notes: short values in the record, longer ones in an object with its own pages.
With this, `set_field` also changes values that are already outside the record.

### 26.1 Rules found

`nfixup` declared the first attempts damaged and deleted the documents. Three pieces of
information were missing; each has been verified against existing files:

| Rule | Evidence |
|---|---|
| flag `0x2000` in the note header for values in the record | all 341 such notes |
| checksum in the object, realigned for each value | 8,884 of 8,884 objects |
| byte 62 of the object equals byte 84 of the note | 8,702 of 8,702 objects |

As a cross-check, the writer reassembles every note of 21 files unchanged: 9,610 records
and all 8,884 objects are byte-identical, apart from their location and unused bytes at the
end of the record. In 292 notes, more than 400 bytes are in the record; for these the
writer creates an object, and Notes accepts that.

### 26.2 Comparison with Notes

`edit_many` with random texts of up to 1,000,000 characters per rich text field, mixed with
the previous field types:

| File | values equal in Notes | after work in Notes and `ncompact` |
|---|---:|---:|
| 200 new documents, 600 changes | 1,886/1,886 | 1,886 |
| 600 new documents, 1,500 changes | 5,342/5,342 | 5,342 |
| 60 new documents, rich text up to 1,000,000 characters | 583/583 | 583 |
| 700 new documents, previously only one view | 4,900/4,900 | 4,900 |
| 60 new documents, previously completely empty | 480/480 | 480 |

- `nfixup` reports nothing in any file.
- In the DXL export from Notes, all four styles and sizes from 10 to 250 points are
  correct.
- Notes added to the rich text in 200 documents and replaced the long text. `nfixup`
  reports nothing afterwards, and the reader finds all 200 additions.
- Views show no stale values.

`edit_sample` in copies of 13 existing databases, every third added field a long text or
rich text: 0 other items changed, 616,725 items equal between Notes and reader, 1 different
(the same one as in 24.2). `nfixup` reports nothing.

### 26.3 Reader

The reader considered notes not fully explained if there was free space for an object header
after values in the record or if the note had responses. Both are now taken into account; in
one converted file this affected 291 notes, which the writer refused for that reason. The
export of the 18 test databases is unchanged (8,863 notes).

### 26.4 Limits

- Views and search formulas do not see values outside the record. Texts for views therefore
  belong in `Text`, not in `LongText`. This is the same in Notes.
- A long text remains limited to 32 KB, a rich text field to about 7 MB.
- Rich text is replaced as a whole, including images and references to attachments. The
  attachments themselves remain in the note.
- Images, tables, links, colours and other fonts cannot be written.
- Signed, encrypted and compressed values are refused, as are changes to values in shared
  non-summary buckets.
- For the first document, Notes additionally reserves an RRV entry for design. The writer
  leaves this out; Notes nevertheless creates further documents afterwards without errors.

97 tests pass.

## 27. Deleting documents (2026-12-22)

`nsf_writer::delete_document` deletes a document and leaves a deletion stub behind so that
replication also deletes it in other replicas. A new file is always created, and only
ODS 55 is accepted.

### 27.1 What Notes changes when deleting

In copies of a test database, Notes deleted individual documents (simple, with values in
the record, with an object, with one and two attachments, parents and responses on three
levels) and several in succession, 16 cases in total. The structure of the stubs is
described in `docs/format-notes.md`.

The writer produces the same state in all 16 cases: stubs, response lists, RRV entries, ID
list, log, universal ID index, free pages and counters. What differs are the times, the
compression of the superblock, unused bytes at the end of records and the position in the
bucket: the writer closes gaps, Notes leaves them.

Three errors came to light in the process:

- The counter `0x336` counts pages, not documents. For documents of about 384 bytes or more
  and for new buckets, the writer had counted too few until now.
- In an empty log, the value for the highest entry remained unset.
- The **reader** took a deleted document with remaining responses for a live one without
  fields. It now recognises it by the flag. This did not occur in the 18 test databases;
  their export is unchanged (8,863 notes).

### 27.2 Comparison with Notes

`edit_many` deletes between random changes and new documents:

| File | deleted | checks equal in Notes | after work in Notes and `ncompact` |
|---|---:|---:|---:|
| 200 new documents, 600 changes, with responses and attachments | 120 | 1,463/1,463 | 1,463 |
| 500 new documents, 1,200 changes | 350 | 2,554/2,554 | 2,554 |
| 60 new documents, previously completely empty | 50 | 130/130 | 130 |

- `nfixup` reports nothing in any file, and views show no deleted or stale entries.
- **Replication:** Notes synchronised the first file with a copy of the initial state. All
  120 deleted documents are then gone there too, and 844 compared values of the remaining
  ones match. For this, Notes ran with its own, empty data directory.
- A folder loses the deleted documents, as it does after deletion by Notes.

`edit_sample` deleted 281 documents with 32 attachments in copies of 12 existing databases.
Notes no longer opens any of them and opens all other notes. 69,279 items are equal between
Notes and reader, 1 different (the same one as in 24.2). All remaining attachments are
byte-identical, `nfixup` reports nothing. In another copy, all 41 documents were deleted;
Notes creates new ones there afterwards.

### 27.3 Limits

- Responses are kept when the parent document is deleted, as in Notes.
- Only documents from the list of documents are deleted, no design and no profile
  documents.
- Documents are refused if they have objects of an unknown kind, an attachment that another
  note also uses, or values in shared non-summary buckets. In the ODS 55 files checked,
  this did not occur in any document.
- The content is not overwritten everywhere afterwards. Remnants can remain in unused parts
  of the file until Notes compacts it.
- The soft deletion (trash) of some databases is not reproduced; the writer deletes
  permanently.
- Notes removes stubs that are older than the purge interval of the database.

105 tests passed.

## 28. Adding attachments

`nsf_writer::attach_file` attaches a file to a document, with a reference in the rich text
if requested. It is stored uncompressed, which Notes itself does for files that compress
poorly.

### 28.1 Comparison with Notes

Notes attached 13 files of 0 to 300,000 bytes and three of 7 to 20 MB in copies. For the 10
uncompressed smaller ones, the writer produces **byte-identical objects**. ID assignment,
counters and allocation follow the same rules; the structure is described in
`docs/format-notes.md`.

Notes extracts every file with the correct content (SHA-256), also after `nfixup` and
`ncompact`: all sizes including 0 bytes and 20 MB, 600 files in three documents (which fills
up an ID page), umlauts and euro signs in the name, the first document of an empty database
and a rich text field created by Notes that already contained two files.

| File from `edit_many` | attached | checks equal in Notes | after `ncompact` |
|---|---:|---:|---:|
| 60 new documents, 400 changes, 15 deleted | 114 | 838/838 | 838 |
| 150 new documents, 1,200 changes, 60 deleted | 369 | 1,847/1,847 | 1,847 |
| 60 new documents, previously completely empty | 45 | 501/501 | 501 |

- **Continuing to work in Notes:** attaching another file, removing one and deleting a
  document with files works; `nfixup` reports nothing afterwards.
- **Replication:** After synchronisation with a copy of the initial state, all 104 files are
  present there and equal.

`edit_sample` attached 593 files in copies of 12 existing databases, half of them with a
reference. Notes returns all 593 correctly, before and after `ncompact`. 76,663 items are
equal between Notes and reader, 1 different (the same one as in 24.2). `nfixup` reports only
a duplicate universal ID, which the original already has as well.

### 28.2 Error in the reader: superblocks of the same age

In one of the 12 databases, `nfixup` at first considered five documents with new files
damaged and deleted them. The cause was the selection of the superblock. Both copies carried
the same time, but the write counters 41 and 39. Reader and writer took the older one, Notes
the other. The allocation bitmap for the part beyond 16 MB was missing there.

If the times are equal, the counter now decides. Equal times are common: they occur in 7 of
25 files checked, and in 6 of those the choice was correct only by chance. The error also
affected the earlier write functions. The export of the 18 test databases is unchanged
(8,863 notes).

### 28.3 Limits

- A document can contain up to 256 files, each under 2 GB. Checked up to 20 MB.
- Two files with the same name in one document are refused (upper and lower case do not
  count), as are encrypted documents.
- References only go into rich text fields, not into MIME content and signed fields. Without
  a reference, files can be attached there too. Whether Notes still accepts the signature of
  such a document afterwards has not been checked.
- The reference shows the file name as text, without the icon that Notes embeds. It has been
  checked via the Notes interface, not by clicking on it in the client. (The client did
  object to it; corrected in section 31.)
- The files are not compressed. Notes reads them; the database just becomes larger.

112 tests pass. Robustness: 2,062 cases, 0 panics.

## 29. Response documents

`nsf_writer::create_response` creates a response to a document, which can itself be a
response. The response gets `$REF`, the parent document gets an entry in its list.

### 29.1 Comparison with Notes

Notes and the writer created the same responses in copies of the same database: three to one
document and one to a response. The record of the parent document is **byte-identical** to
the one from Notes, except for unused bytes at the end, in which Notes leaves remnants. In
the response, only the universal ID, times and `$UpdatedBy`, which the writer does not
write, differ. One difference is that Notes keeps counting at `0x3D4` in the file header as
soon as a file is opened and written to again; the meaning is open.

In a Notes view, the hierarchy of both files is the same, also for a chain of 34 responses
(Notes shows 31 levels) and in a database without response lists.

| File from `edit_many` | responses | of which deleted | checks equal in Notes | after `ncompact` |
|---|---:|---:|---:|---:|
| 150 new documents, 400 changes, 40 deleted | 99 | 1 | 1,672/1,672 | 1,672 |
| 120 new documents, previously completely empty, 20 deleted | 83 | 8 | 1,039/1,039 | 1,039 |
| 600 new documents, 1,500 changes, 150 deleted | 404 | 20 | 5,579/5,579 | 5,579 |

For every response the parent document is checked, and for every document the list in both
directions. "Deleted" are responses that are still in a list because they have responses
themselves. Notes returns them as invalid documents and removes them when compacting; this
is just the same in files that only Notes has edited.

- **Continuing to work in Notes:** responding to our responses, changing them and deleting
  them works, also alternating with the writer. `nfixup` reports nothing afterwards.
- **Replication:** Two replicas were given different responses to the same document.
  Afterwards both have all four, in the same hierarchy.

`edit_sample` created 396 responses in copies of 12 existing databases and then deleted some
of the parent documents. `nfixup` reports nothing. No response is missing from the list of an
existing parent document. 70,155 items are equal between Notes and reader, 1 different (the
same one as in 24.2). The export of the 18 test databases is unchanged.

### 29.2 Limits

- A small document can have 15,793 responses, a large one fewer. Up to that point it has been
  checked in Notes. Beyond that, Notes stores the list differently; the writer refuses this.
  It also cannot change or delete such documents, nor delete their responses.
- Responses to profile documents, design and deleted documents are refused.
- Turning an existing document into a response afterwards is not possible.
- The writer does not take over fields from the parent document. In Notes, the form does
  that.

117 tests pass. Robustness: 1,086 cases, 0 panics.

## 30. New databases without Notes (2026-12-23)

`nsf_writer::create_database` puts an empty ODS 55 database together from its parts. No part
comes from a file of Notes.

### 30.1 What Notes writes

Notes created ten databases, five through `NSFDbCreate`, four through COM, and one through COM
without opening it.

- Three databases created one after another differ in seven places. All of them are times.
- Opened databases differ in their times as well, and in the checksums that cover a time.
- A title changes only the file header from `0xC8` on, whether it is set through
  `NSFDbInfoSet` or COM.
- `NSFDbCreate` only writes the file header and the superblocks. The rest is added when the
  database is opened. Our database is in the second state, because documents can only be
  added there.
- On opening, Notes puts the name of the current user into the second index. Our database
  has no such entry; Notes adds it.

The unit test compares our file with one from Notes that has the same creation time. The
entry for the user was removed from that file. Superblock headers and contents are equal, the
rest of the file is byte-identical. Exceptions are three times, which are a few hundredths of
a second later in Notes, the checksum over one of them, and the compressed form of the
superblock.

Some values in the file header and in the indexes have no known meaning. They were the same
in databases from three different days and are written as constants.

### 30.2 Comparison with Notes

- Notes 14.5 opens the databases, shows title, creation time and replica ID, adds documents
  and creates a view. `nfixup -F -V` and `ncompact -c` have nothing to object to.
- Titles with 96 bytes and with Cyrillic, Chinese and other characters arrive unchanged.
- A text, a number, a list, a date, rich text, a file and a response, written into a new
  database, are read correctly by Notes; a deleted document is gone.
- Replication: two copies of a new database got two and one document from our writer. After
  replicating, both have all three.
- In the window of the Notes client: a new database with four documents, to which Notes had
  added a view and two forms, opens normally. The view shows all documents with title,
  special characters, numbers and dates.
- The same database without view and forms: the client says "Database is not fully
  initialized yet. (It does not contain any views.)" and does not show the documents.
- Random changes with `edit_many`, starting from a new database with 60 documents:

| | 1 | 2 | 3 |
|---|---:|---:|---:|
| documents created / edits | 150 / 400 | 100 / 600 | 700 / 200 |
| new field names | 40 | 40 | 40 |
| documents at the end | 180 | 140 | 660 |
| values equal in Notes | 1,491 of 1,491 | 1,181 of 1,181 | 5,941 of 5,941 |
| old view entries | 0 | 0 | 0 |

After `ncompact -c` all values are equal as well. In the third database Notes removed four
deleted responses from the lists of their parent documents, as it always does (section 29).
Notes does not show responses to deleted documents in the view: 4, 2 and 26 documents, exactly
those below a deleted one.

### 30.3 Limits

- No access control list, no icon, no forms and no views. Without a view the Notes
  client does not show the contents. How a Domino server treats such a database has not been
  checked.
- The creation time is also the replica ID. Two databases must not have the same one, or
  Notes takes them for replicas. The function avoids this within a process, not between
  programs that run at the same time.
- The time zone of the IDs is UTC unless the caller gives another one.

## 31. Links to files in the Notes client (2026-12-23)

The first test in the window of the Notes client showed an error in the links from section
28. On opening the document, the client said "Notes has detected and repaired one or more
corrupted attachments" and showed the file name twice. The file itself could be opened and
had the correct content. The Notes interface, `nfixup` and `ncompact` had not reported anything.

The hotspot records were the same as in Notes. What was missing was the graphic between them:
all links written by Notes that were compared have one. One database with several forms of the
link was then opened in the client:

| Link | Message in the client |
|---|---|
| name only (previous form) | yes |
| graphic record without a picture, name | no |
| icon as GIF, without a name | no |
| two files, each with icon as GIF and name | no |
| no link, file below the document | no |

The writer now writes an icon and the name. The icon is a GIF of 216 bytes that was drawn for
this project. The records are identical to those tested in the client.

Two databases from `edit_many` with 184 attached files, 69 of them with a link in the final
state, were checked in Notes:

| | 1 | 2 (from `create_database`) |
|---|---:|---:|
| attached files at the end | 82 | 102 |
| values equal in Notes | 1,693 of 1,693 | 741 of 741 |
| after `ncompact -c` | 1,691 of 1,693 | 741 of 741 |

The two differences are deleted responses that Notes removes from the lists of their parent
documents (section 29). `nfixup -F -V` reports nothing.

Databases that were written earlier keep the old links. The client repairs them for display;
the files are not affected.

122 tests pass.

## 32. Copies of forms and views (2026-12-23)

`nsf_writer::copy_design` copies design elements from one database into another. The rules were
taken from copies that Notes made of the same elements.

### 32.1 Comparison with copies by Notes

All forms, views, folders, shared fields and script libraries of three templates that come with
Notes were copied into empty databases, once by Notes and once by the writer:

| | `log.ntf` | `bookmark.ntf` | `mail145.ntf` |
|---|---:|---:|---:|
| elements | 348 | 644 | 1,170 |
| items compared | 5,374 | 9,338 | 27,526 |
| differences | 0 | 0 | 0 |

- 9 elements of `mail145.ntf` are missing in this comparison. Their universal ID would occur
  twice in the new database, so both programs choose one at random.
- The writer leaves out the objects of folders, which Notes copies. They are not counted here.
- Notes opens all copies and refreshes all 22, 23 and 98 views without an error. The 22, 127 and
  286 forms have the same number of fields as in the copies by Notes.
- `alog4.ntf` (ODS 43) and `dba4.ntf` (ODS 20) work as sources too: 8 and 7 elements.
- Copied views show documents that were created before and after the copy.
- Replication: a database with a document and three copied elements was replicated with an older
  state of itself. The other one then has the elements, with the same default view.

`nfixup -F -V`, `ncompact -c` and again `nfixup` report nothing for these files.

### 32.2 An error in the table of field names

In the first copies of `mail145.ntf`, `nfixup` reported "Invalid document identifier" for new
documents, or could not open the database. Copies with 1,045, 1,055, 1,060 and 1,065 elements were
fine, those with 1,050, 1,070 and 1,075 were not.

The cause was the checksum of the descriptor block, and not the copy. Notes adds up every
compressed segment on its own, padded to whole words. The writer added up all of them in one go.
Both give the same result unless a segment other than the last has a length that is not a multiple
of 4. All 12 blocks from Notes that were compared follow the rule, 4 of them with two segments of
uneven length. The files that had failed have no error after the correction.

The error has existed since section 24. It affects databases whose table of field names is larger
than 64,918 bytes, about 2,200 names, and then three of four files. Notes ignores the block and uses
the older copy. The test helper contained the same error; a new test uses uneven segments and
fails with the old rule.

### 32.3 Folders

The first version left the folder objects out, and Notes could not put documents into most
folders through its interface: "A folder or view with this name already exists". Variants with
the folder objects, with an entry in the folder directory, and with both behaved the same. They
were removed again.

### 32.4 Open: folders with an alias

- Only folders with an alias are affected, for example `(Sent)|IMAPSent`, and only until they are
  opened for the first time. All 15 folders of `mail145.ntf` worked from the second run on.
- For copied folders the whole title including the alias works at once, and so does every name after `nfixup`,
  although `nfixup` does not change any of the notes.
- A folder with an alias that Notes creates in a database from `create_database` works at once, also
  with documents from the writer. In one database with several documents and responses it did not.
- The cause is not known. Single fields of the file header, the table of field names and the log of
  changed notes were ruled out.

### 32.5 Tests

Five new tests build their own design notes and cover copies with a file and a reference, replicas,
default views, refused elements and randomly damaged sources (400 rounds once, 50 in the
test suite). 128 tests pass.

### 32.6 In the window of the Notes client

A database made only by the writer, with two forms, a view and a folder from another database, three
documents, a response and an attached file, was opened in the client. The user checked the view, the
documents, the file and the folder and found no error. The view shows all four documents with
special characters and numbers. The folder in this test has no alias.

## 33. Access control list and icon (2026-12-23)

`set_access_control_list` and `set_icon` add what a new database lacks.

### 33.1 Structure

Notes wrote eleven copies of one database, each with a different list: levels, kinds, single rights, roles, enforced list,
web access, administration server, umlauts, and many names of different lengths. From these and one more database:

- The place in the table of names follows from the first eight bytes only. The sum of all bytes was wrong for 19 of 85
  different names; with the first eight bytes, all 86 places in the 12 lists are right.
- Notes creates a missing list as soon as a program asks for it, with `-Default-` as manager.
- `$ACLDigest` is none of the usual digests (MD5, SHA-1, SHA-256) of the list or of its parts.

### 33.2 Checks with Notes

| Check | Result |
|---|---|
| list with 748 entries and 75 roles: level, kind, roles, rights and `QueryAccess` of 747 names | no difference |
| Notes adds an entry and a role, changes a level, saves and opens the list again | correct |
| enforced list without the user | Notes refuses to open the database |
| enforced list with the default "reader" | access as reader |
| replication with a replica that has no list and no icon | both arrive, documents 1/1 become 2/2 |
| copy and replica by Notes, change of the title | icon unchanged |
| `nfixup`, `ncompact`, `nfixup` for five databases | no messages |

The first version did not pass the third check: Notes opened the database with full access. With a list that Notes had
written itself, it refused. The difference was a bit in the file header (`0x2C4`). With the
note of the list cut off, Notes still refused, so digest and signature play no role here.

`CreateReplica` with a full path reports "None of the selected databases has a replica on the server". It does so for
databases of Notes as well.

### 33.3 Colors of the icon in the Notes client

The first version numbered the colors in the order of Windows with red and blue exchanged, a guess from pictures of known
templates. The client showed the position, shape and transparent parts of a test icon correctly, but all four colors
wrong:

| Number stored | Meant | Shown |
|---|---|---|
| 2 | 0, 128, 0 | 255, 0, 0 |
| 9 | 0, 0, 255 | 0, 128, 0 |
| 12 | 255, 0, 0 | 128, 128, 0 |
| 14 | 255, 255, 0 | 128, 128, 128 |

This is the order of the color numbers in the Notes interface. With it, the icons of three templates have plausible colors
too. A second test icon with a field for each number then showed all 16 colors correctly in the client.

### 33.4 Open

A Domino server was not available.

Tests: 61 for `nsf-core`, 2 for the command line, 72 for `nsf-writer`; 135 tests pass.

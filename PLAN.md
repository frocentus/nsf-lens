# NSF-Lens: plan, assumptions and evidence

This is the plan the project started with on 2026-12-21, together with what became of it. Sections 1 to 8 are the
original plan, sections 9 to 13 the notes on the first prototypes. They are kept as a record and are partly
superseded. The current state is in [section 14](#14-current-state).

The plan does not promise full command of the format: every statement gets a probe, a source and, where possible, an
independent comparison.

## 1. Goal and scope of the first stage

The goal is a **library and command line program for reading HCL/IBM Notes NSF files**, written in Rust and safe to use,
checked first against the local Notes data. Writing is explicitly a later stage. This stage only lays down the data
structures and safety invariants it needs; it writes to **no** original database and creates no NSF file yet.

Guidelines:

- `%NOTES_DATA_DIR%` is only read. Parsing and testing is done on controlled copies in the workspace; hashes are
  compared before and after.
- No best-effort guessing about identity or types: a match is only accepted if note ID or RRV identifier and structure
  agree. What cannot be proven is reported as `Unsupported`/`Unresolved` with its offset, not returned as content.
- All file accesses are protected against overflows and excessive lengths. Faulty input must cause neither a panic nor
  huge allocations.
- No new dependencies without a concrete purpose. The core stays pure Rust and independent of an installed Notes.
- Local contents (names, mails, attachments) are test data, not public fixtures. Only code, documentation and synthetic
  or public fixtures go into the repository.

## 2. Starting point

Two complementary earlier projects are known:

| Source | Strength | What we have to check |
|---|---|---|
| [Sherlock NSF Parser](https://github.com/Sherlock-Forensics/sherlock-nsf-parser) | pure Rust reader, identity gating, items, CD stream, attachments | version and state, coverage of the local ODS versions, detection of encryption still open, read-only |
| [libyal/libnsfdb](https://github.com/libyal/libnsfdb) | format documentation and C reference for header, superblock, BDB, RRV, buckets, items, compression | partly documents older ODS versions; experimental status |

Both are used as a reference or for comparison, not as unchecked truth. The local HCL Notes installation can serve as an
independent oracle for database metadata, document counts and selected fields, if COM and Notes allow it. A Notes oracle is
worth more than another parser because it asks the proprietary implementation itself.

## 3. Hypotheses and how they are checked

Every hypothesis gets a status: `open`, `confirmed`, `restricted`, `refuted`. Measurements and the files used are recorded in
`docs/validation.md`.

| ID | Hypothesis | Small probe / stop criterion |
|---|---|---|
| H1 | The local NSF files have different ODS versions and container layouts, which can be described with the documents. | Read the headers of several `.nsf`/`.ntf`, tabulate version, file length, RRV and BDB positions. |
| H2 | The path `DBINFO → RRV → bucket/slot → note` finds the documents; the note ID at the target confirms the match. | Count data and non-data RRVs, measure the resolution rate, compare samples with Notes. Stop if identity cannot be checked. |
| H3 | Field names and types come from the unique name key table of the BDB, not from guessed IDs. | Resolve known fields (such as Form, Subject) in several databases; check against the field list in Notes. |
| H4 | Summary items are typed and mostly directly readable; long contents are in the non-summary stream and may be compressed. | Implement an item walk with length and end limits; check text, number, date and list values against the oracle. |
| H5 | Rich text and attachments can be reached through CD records and object items; not every compression or variant is covered right away. | Reconstruct a known text and an attachment from a test copy; compare SHA-1 and bytes; report unsupported cases clearly. |
| H6 | The installed Notes version provides an independent oracle (COM or CLI) without changing production data. | Only open copies; read metadata and document count. If not available: document the restriction and use other sources. |
| H7 | Reading and documentation are not enough for a later writer; allocation, free lists and transactions, rebuilding buckets and compatibility with Notes have to be proven separately. | Plan a writing spike on a throwaway file only; derive the first requirements (header flags, free blocks, journal) from the data. No writing in this stage. |

## 4. Architecture (proposal, adapted to measurements)

```
nsf-lens/
  crates/
    nsf-core/   library: bounded reader, structures, decoders, provenance
    nsf-cli/    CLI: inspect, notes, show, check, extract (read-only)
  docs/         plan, measurement log, format notes, writing roadmap
  scripts/      reproducible corpus and oracle runs (PowerShell)
  tests/        synthetic fixtures; local corpus runs only explicitly/ignored
  references/   cloned earlier projects (not part of the result; .gitignore)
```

Layers in the core:

1. **Bytes and slices**: checked little-endian reads, explicit limits, no panics.
2. **Container**: file header, database header, DBINFO extensions, superblock selection, BDB/BDT, RRV, bucket index and slot
   table.
3. **Records**: note header, item walk (summary), non-summary/CD stream, values and types.
4. **Application**: stable views (`Inspect`, `Notes`, `Show`, `Check`) with provenance (file offset, note ID/UNID, name ID) and
   explicit warnings.

The first prototypes are deliberately small and can be run one by one. They are only merged once their assumptions are proven:

- **P0 inventory**: hashes, sizes, magic/ODS, test copy.
- **P1 reference**: Sherlock on copies; output, errors and coverage as a baseline.
- **P2 raw structures**: our own Rust prototype reads header, Info2, superblock, BDB/UNK and RRV; compare the counts with
  Sherlock and the documentation.
- **P3 resolution**: bucket/slot → note; identity check; item names and values.
- **P4 contents**: non-summary/CD, rich text, attachment, compression; only as far as it can be verified. Variants not covered are
  reported with a reason.

## 5. Tests and evidence

- **Unit and property style**: handmade bytes for limits, overflows and truncated structures; the parser may only return
  `Result`.
- **Differential tests**: our results against Sherlock (Rust) and, where possible, libnsfdb and Notes COM; differences are
  explained, not smoothed over.
- **Corpus runs**: all readable `.nsf` in the test set; per file ODS, container sizes, RRV and bucket counts, note classes,
  resolution rate, errors. No personal contents in reports (only counts and field names).
- **A round trip does not apply to reading**: values have to be checked against the Notes oracle, and raw bytes and checksums
  as well. A later writer needs real tests of opening the file in Notes and is therefore a milestone of its own.
- **Safety**: `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check`; also truncation and mutation tests on the local
  copies (read-only).

## 6. Order of work and decision points

1. **Plan and inventory** (this step): data paths, hashes, copy, no changes in the Notes data directory. Result: overview of the
   corpus.
2. **Check earlier projects**: read both repositories for state and scope; build the Sherlock baseline and run it on copies.
   Decision: our own implementation against the documented structures (not just a wrapper crate), because writing and error
   control need our own code.
3. **P2/P3**: low-level Rust core and CLI skeleton; counts against baseline and documentation. Decision point: an ODS variant that
   is not understood is reported, not guessed at.
4. **P4**: items, values, text and attachments; Notes oracle or Sherlock as a cross-check. Decision point: this stage is done when
   metadata, field names and types, typical scalar values and at least one non-summary content are proven; the rest is reported as a
   clearly named gap.
5. **Hardening and documentation**: tests, example calls, measurement report, writing roadmap.

## 7. Writing: deliberately not implemented yet

An NSF writer is not a parser run backwards. It needs at least:

- knowledge of the target ODS and of the header and superblock redundancy that Notes expects,
- bucket and block allocation, free space, RRV and UNK updates, and valid lengths and checksums,
- behavior with open databases, journal and transactions, and replication metadata,
- validation by a real Notes or Domino (not only by our own parser).

Roadmap: first **export and re-import through the Notes API** (low risk, no NSF writing), then **new, minimal NSF in a throwaway
copy** with header, design and a few notes, and only then in-place changes to existing databases. Every step on copies only, with
hashes, backups and a test of opening the file in Notes.

## 8. Results of this sprint

- this plan with updated statuses,
- Rust workspace with `nsf-core` and `nsf-cli`,
- `docs/validation.md`: measurements, oracle comparisons, proven and refuted assumptions,
- `docs/writer-roadmap.md`: concrete next steps for writing,
- tests and a reproducible example call on a test copy.

## 9. Update after the prototypes (2026-12-21)

| Assumption | Result | Evidence |
|---|---|---|
| H1 different ODS and header sizes | **confirmed** | 50 files: ODS 20/43/52/55, database header 768/1024/2048 bytes; in the modern files checked, Info2 is still at offset 520. |
| H2 RRV → bucket/slot → note with identity check | **confirmed** | 17 readable original fixtures: after nibble decoding 7,235 verified notes from 7,860 RRV entries (Sherlock baseline without decoding: 7,184). After decryption another 41 + 20 live documents, sets of note IDs identical to Notes COM. |
| H3 field names from BDB/UNK | **confirmed** | 108 and 85 field names in the decrypted application databases; typical forms and values agree with COM. |
| H4 items typed and directly readable | **confirmed after a correction** | 7,235 of 7,235 notes (100 %) with a complete item walk. `ITEM_SUMMARY` alone is not enough: inline and non-summary layout has to be matched by offset and sizes; the item count in the header can be outdated. |
| H5 rich text and attachments through the CD stream | **confirmed** | 10,023 rich text items have the same CD records as in Notes, texts only differ in whitespace; 2,761/2,761 images are byte-identical. `$FILE` attachments (uncompressed, Huffman, LZ1) are **confirmed**: 208/208 by SHA-256 against Notes. |
| H6 Notes COM as an oracle | **confirmed with a correction** | Not `Notes.NotesSession` but `New-Object -Com 'Lotus.NotesSession'` + `.Initialize()` works in Windows PowerShell. |
| H7 writing separately | **confirmed** | No NSF writer implemented. After decryption, a `db.Compact()` by Notes was needed before the document RRV was complete on disk. See the writing roadmap. |

The detailed measurements are in [`docs/validation.md`](docs/validation.md), the requirements for writing in
[`docs/writer-roadmap.md`](docs/writer-roadmap.md).

## 10. Continued: field oracle and W0 (same day)

- **Package 1.1 done and explained:** `nsf-lens export` writes versioned JSON; `scripts/notes-oracle.ps1 -AllItems` exports all Notes
  items; `scripts/compare-oracle.ps1` automatically compares documents, UNIDs, field names, texts, text lists and numbers. After
  nibble decoding (section 11), 812 of 818 comparable business values agree and 0 values differ; 6 values are present but their BDB
  name is missing (`deaktiviert`).
- **Package 1.2 done:** all 7,235 verified notes of the 17 readable original fixtures now have a complete item walk, previously 7,178
  (then 7,184 after recovering the item count). Cause of the last gaps: an item count in the header that is too large, with value bytes
  behind it, and a slot that was smaller than the declared note.
- **W0 done:** `scripts/notes-import.ps1` creates an empty target NSF with `CreateCopy` and writes documents through Notes COM;
  `db.Compact()` is part of the commit. `scripts/verify-w0.ps1` checks the target independently with a new Notes COM oracle. App-A: 41
  documents, 512 fields, 512/512 correct. App-B: 20 documents, 300 fields, 300/300 correct. Unsupported, duplicate, nameless and system
  fields are counted and not changed silently.

## 11. Next step done: nibble layer explained

A controlled Notes COM experiment (`GetDbDirectory().CreateDatabase(...)`, new database, one document with text and number fields)
reproduced the difference: the word `Sachbearbeiter` was stored in the file as `Safhbearbeiter`, but Notes COM read `Sachbearbeiter`. The
difference occurs in **every 512-byte block at offset `0x42`**. There the low nibble is replaced by a key nibble that is the same for the
whole bucket; the original nibbles are packed in a table at the end of the bucket, in reverse block order. The table is covered by the
`footer_size` area; the slot table in front of it stays unchanged.

`crates/nsf-core/src/bucket.rs::descramble_bucket_nibbles` restores the nibbles in the private `Vec<u8>` copy of `Database`. This was
validated:

- Single experiments with a 12,000-byte pattern: 20 differences exactly at `offset % 512 == 0x42`; the table contained all 23 original
  nibbles, including the cases in which key and original happened to be equal.
- Targeted one-byte changes at other positions did not change the raw key nibble; a change of the original byte was read correctly by
  Notes, and the table was updated consistently when it was rewritten.
- Changing the key nibble by hand makes Notes report "Bucket is corrupt"; so the layer is a real check, not an arbitrary transformation.
- After decoding: 812/818 business values compared, 0 values differ, 6 only lack their BDB name; UNIDs 61/61 exact. The corpus goes from
  7,184 to **7,235 verified notes** and from 2,518 to **2,539 documents**; all 7,235 have a complete item walk, 0
  `items_stop`/`unexplained`.
- 18 unit tests (two new synthetic bucket tests), Clippy `-D warnings` clean.

The decoder takes effect in the checked files with a matching bucket table (ODS 52/55; the counts of the ODS 20/43 fixtures stayed the
same). Still open are only the 6 missing UNK names (`deaktiviert` in name ID 107) and the general ASCII display of multi-byte non-ASCII
characters.

## 12. W1: nibble encoder and in-memory round trip

- `scramble_bucket_nibbles` is the counterpart of `descramble_bucket_nibbles`. New unit tests check all blocks, the packing of the table, and
  that a second encoding returns the same raw bytes (21 tests in total).
- The experimental crate `crates/nsf-writer` (workspace member, not part of the stable `nsf-lens` CLI) contains `reencode_nibble_layer`. For
  22 raw inputs, decode → re-encode gives **byte-identical** files (same SHA-256). With forced keys (5 in the minimal case, 7 in App-A) a new
  Notes process opens the copy without bucket errors; the oracle values stay the same.
- `edit_text_field_same_length` changes a text field in the decoded copy and rebuilds the nibble table. Notes reads the changed values
  `Xachbearbeiter` (1 changed byte) and `Saxhbearbeiter` (2 bytes, including the table nibble) unchanged after a new process and opening the
  file again.
- **Limit:** W1 covers the byte-exact in-memory round trip and text changes of equal length. Serializing Information2, superblocks, BDB, RRV
  buckets and new summary buckets independently, and W2 (new NSF from scratch), stay open. W1 is not a byte-exact NSF writer from typed
  objects.
- **W2a, first step:** from the minimal seed created by Notes COM (`scripts/create-minimal-seed.ps1`), `seed_variant` creates a new file with
  synthetic text and number values (10 changed bytes). A new Notes process reads `TextA=Test1`, `TextE=Synthetic`, `TextF=Testbearbeiter`,
  `NumberA=42`, also after opening it a second time. This validates the writing chain on a copy but does not replace a container made from
  scratch.
- **W2b, embedded template:** `nsf-writer/templates/minimal1.rle.hex` (about 18 KB) contains the Notes COM seed with RLE compression (9,024
  bytes). Two new unit tests check expansion, parsing and determinism. `generate_minimal <target>` creates a new ODS 55 file with a synthetic
  document at run time, without an external source file and without Notes; SHA-256 prefix `ADA90393755465EE…`. A new Notes COM process reads all
  synthetic values. This is self-contained, but still based on a template and **not** a writer from scratch.

## 13. W2 from scratch: CX literal encoder as the first building block

`compress_cx_literals` and `compress_cx_chain_literals` in `nsf-core::cx` are the first serializers of our own: mode 7, `0 + 8 bit` literals,
standard end marker, optionally as a length-prefixed chain. Two round-trip tests with the reader's decompressor cover empty, short, binary and
1 KiB input. File header/Info2, superblock body, BDB/UNK, RRV buckets, summary bucket with slot and nibble tables, note record, and bitmaps and
free space are to follow. Only then can a new file be created without a template and checked with Notes.

In addition, `nsf-writer::container` serializes the known file, DBINFO and Info2 fields and the 100-byte superblock header; the parser round
trips are tested. Compared with the seed, the superblock header is byte-identical; in the file header, 63 extension bytes are not modeled and not
copied.

`serialize_rrv_bucket` creates modern RRV buckets (header, entries, logic codes, XOR-32 checksum) from lists of `RrvLocation`. The writer test
compares the parsed entries of both seed buckets after serializing and parsing them again.

`serialize_bdb` builds BDB descriptors, UNK table and field name texts and compresses the body with literals only; the parser round trip returns the
same `Bdb` model. Further BDB header fields outside the model are not serialized yet.

`compress_cx_runs` adds CX back-references for repeated single bytes; the round-trip test covers short and long runs of zeros and 0xAA, and mixed
data.

`serialize_superblock` builds a complete block from superblock header and uncompressed body, including run CX encoding and XOR-32 footer; the parser
round trip of header, body and footer is tested.

`serialize_note_header` writes the modeled fields of the compact 64-byte and the full 100-byte note header; the parser round trip is tested with the
seed notes.

## 14. Current state

As of 2026-12-22. Two statements above had to be corrected (evidence in `docs/validation.md`, section 16):

- **H3** was only almost true: the last field name of every modern file was missing. This also explains the missing name `deaktiviert`.
- **H4** was not true for 100 notes whose item list was silently shortened. The "100 %" in sections 9 to 11 is therefore superseded.

**H7** is outdated: `nsf-writer` now changes existing ODS 55 databases, always into a new file.

What was done since, with the sections of `docs/validation.md`:

| Step | Section |
|---|---|
| Decode and encode LMBCS; umlauts agree exactly with Notes | 16, 21 |
| Read attachments, including Huffman and LZ1 | 17 |
| Read MIME mails | 18 |
| Compare rich text and images with Notes | 19 |
| Read non-summary buckets; compare the raw values of all items | 20 |
| Change values to any length | 21 |
| Create documents, allocate space, add field names | 22, 23, 24 |
| Write dates, long texts and rich text; empty databases | 25, 26 |
| Delete documents, attach files, create responses | 27, 28, 29 |
| Create empty databases from scratch | 30 |
| Copy forms and views from another database | 32 |
| Set the access control list and the icon | 33 |

Everything planned is done. The open points for writing are in [`docs/writer-roadmap.md`](docs/writer-roadmap.md#known-gaps), the limits for users in
[`docs/usage.md`](docs/usage.md#limits-when-reading).

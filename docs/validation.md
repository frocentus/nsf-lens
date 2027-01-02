# Verification

This page shows what the statements in the [format notes](format-notes.md) and on the [usage page](usage.md) are based
on. What is unknown or was not checked is listed under [knowledge gaps](knowledge-gaps.md).

## How it was checked

- **Benchmark:** what HCL Notes 14.5 on Windows reads from the same file, through COM, the C interface or DXL. Notes
  only opened copies.
- **After writing:** `nfixup -F -V` and `ncompact -c` of Notes, a comparison of all values before and after, and further
  work on the result in Notes.
- **When:** in December 2026. The numbers come from the comparison made when a function was completed. Not every comparison
  with Notes was repeated after later changes; the tests of the project were.
- **Test data:** 25 readable databases, and databases with known, invented contents that Notes created for this purpose.

| ODS | Databases |
|---|---|
| 20 | 2 templates of Notes |
| 43 | 8 templates of Notes |
| 52 | 5 templates of Notes |
| 55 | 8 databases of a Notes installation, 2 private applications (App-A and App-B) |

The databases are not part of the repository. This page only contains counts.

## Reading

| Compared with Notes | Equal |
|---|---:|
| raw values of all items in 9,042 notes of the 25 databases | 152,258 of 152,258 |
| values of the documents in App-A and App-B, as text, number or list | 901 of 901 |
| universal IDs of these documents | 61 of 61 |
| time of creation and of the last change, and the parent document, in 9 databases | 3,982 of 3,982 |
| time when a note came into the file (`NSFNoteGetInfo`), in 8 databases | 3,262 of 3,262 |
| characters up to U+1FFFF, from LMBCS and to LMBCS | 129,023 of 129,023 |
| random mixed strings, to LMBCS | 60,000 of 60,000 |
| attached files (SHA-256), uncompressed, Huffman and LZ1 | 208 of 208 |
| MIME parts (type, size, SHA-256) | 59 of 59 |
| mail header fields and other values of the MIME test file | 190 of 190 |
| rich text items, all records byte by byte | 10,376 of 10,376 |
| images (compared with DXL) | 2,823 of 2,823 |
| links, target and text (compared with DXL) | 2,437 of 2,437 |
| documents as HTML, text and font of each character | 1,126 of 1,126 |
| rows of 114 views and folders in 15 databases: position, note ID, universal ID | 45,345 of 45,345 |
| column values in these rows, byte by byte | 117,271 of 117,271 |
| totals in these views, of all five kinds | 97 of 97 |
| rows of 214 views in 6 databases made for it, most with a partial hierarchy: position and note ID | 2,564 of 2,564 |
| rows of 380 calculated views, with position and note ID | 392,429 of 392,429 |
| column values and totals in these rows | 1,761,510 of 1,761,513 |
| rows of 238 calculated views in 6 databases made for lists in pairs, separate entries, categories and unique keys | 30,688 of 30,688 |
| column values and totals in these rows | 136,460 of 136,460 |
| documents that `search` finds with 27 formulas in 10 databases, compared with `NotesDatabase.Search` | same in 198 of 198 searches |
| values in the CSV files of 49 views, compared with the rows as JSON | same in 186,384 of 186,390; the others are dates before 1752, which JSON leaves as bytes |
| rows of 33 calculated views of documents that are in no folder, in 5 databases | 728 of 728 |
| functions about the place of a row (`@DocNumber`, `@DocChildren` and others) in seven views, compared with the Notes client: all values that it shows, also for categories | 756 of 756 |
| `@WhichFolders` in 8 views of 5 local databases, compared with the Notes client: empty in all rows | 209 of 209 |
| children, siblings, descendants and level of 3,009 documents, calculated from their positions | 12,036 of 12,036 |
| compiled formulas of the databases as source text (`NSFFormulaDecompile`) | 2,912 of 2,912 |
| compiled formulas from templates and test databases, compiled again: same bytes | 8,739 of 8,774 |
| the other 35 of them, read again: same formula. 26 have remains of other data after a name, 9 store the white space differently | 35 of 35 |
| texts of these formulas, with changes such as missing characters, compiled here and by Notes (`NSFFormulaCompile`): same bytes, or refused by both | 19,724 of 19,751 |
| formulas of all columns in the common formula of a view, in 446 views of templates and test databases: same statements | 446 of 446 |
| selection, columns and their formulas in the design of 188 views, compared with the interface of Notes | same in 160 selections and 1,379 columns, except for two formulas that Notes does not return |
| design as files: formulas of forms, pages, actions and agents in the mail template and a second one (compared with DXL) | 26,521 of 26,542 |
| LotusScript and JavaScript of these elements | 6,236 of 6,237 |
| hide formulas of view columns | 143 of 143 |
| type and choices of 5,954 fields | 11,908 of 11,908 |
| images, files and style sheets of the design (compared with DXL) | 788 of 788 |
| XPages, custom controls, themes, Java sources and other files, with the raw data in the DXL | 133 of 133 |
| properties of custom controls and compiled classes, in the same way | 80 of 80 |
| results of formulas (`NSFComputeEvaluate`) | 23,191 of 23,361 |
| date constants in formulas, in German notation, valid and invalid ones | 2,940 of 2,940 |
| `@Name` with 93 unusual names | 1,003 of 1,028 |
| functions about a document, for 179 documents | 5,419 of 5,545 |
| `@Author`, `@DocLength`, `@ModifiedInThisFile`, `@DbTitle`, `@ViewTitle` and others as columns, for 291 documents | 5,820 of 5,820 |
| `@Keywords` | 119 of 119 |
| column values calculated from the formulas of views | 176,916 of 177,285 |

- Of the 21 other formulas of the design, 6 are icons of actions that belong to the shared actions, where they are
  written, and 15 are in outlines. The other script has a control character that DXL leaves out. In the comparison, the
  notation of dates and decimal numbers and a semicolon at the end were ignored.
- Agents with each kind of start, documents and simple action, and two JavaScript libraries, one of 250 KB, were created by Notes
  for the comparison.
- 5,419 entries of 88 outlines agree with DXL, and so do their 867 formulas. 18 of them open something of Notes itself, for
  which DXL has a page "Other". Replaced by others, all the formulas were read by Notes as expected; put back, the outlines
  were the same as before, except for one formula that Notes had compiled in a different way.
- The arrangement of 367 framesets with 1,397 frames agrees with DXL. DXL leaves out margins and a spacing of 1 pixel, and the
  borders of framesets inside of others.
- The path of each of the 81 compiled classes in four databases agrees with the name in the class itself, and all XPages,
  properties and themes are well-formed XML.
- The sources of App-A and App-B were compiled without Designer, with the Eclipse compiler and the XPages libraries that Notes
  installs. All 49 classes of Java files are identical to those in the databases. The 14 XPages and custom controls became the
  same Java source as in Designer, and their 28 classes are identical as well.
- After three sources were edited in a copy of App-B, Designer built the same 36 classes from the sources in the database as
  were compiled without it. Only the class that Designer generates for the project differs; it contains the file name.
- `write_design` with `build=` returns the 77 classes of both databases unchanged, and for the three edited sources the classes
  that Designer built. 14 more cases have an error in Java, in an XPage, in properties, in the settings or in the call:
  nothing is written. In 10 others, properties of a custom control, constants, an archive, a library and a source that could
  not be compiled before were changed.
- `sign_design` signed 432 elements of an address book and 1,286 of the mail template, of all kinds. Only `$Signature` and
  `$UpdatedBy` change, and in the database icon the form in which Notes stores `$LANGUAGE`, as with `NotesDocument.Sign`.
  `NSFNoteVerifySignature` finds the new signatures valid, whether the element is opened with `OPEN_EXPAND` or not. An element
  that was changed after signing is found and signed again.
- Notes does not return 35 elements of App-B that were deleted, and the reader leaves them out.
- The design of 20 databases is written without an error, that of the mail template in three seconds.
- The reader shows 164 items more than Notes. They are references to objects, which Notes hides.
- The text of 913 rich text items differs from Notes in spaces and line breaks only. They belong to fields with tables,
  which Notes pads with additional tabs and line breaks.
- The HTML was compared with the one that Notes creates (`HTMLConvertItem`), for the help of the client and of Designer:
  1,489,419 characters, 4,892 table cells and 2,410 list entries. One empty list entry is missing in the HTML of Notes.
  Bold, italic, underlined, Courier and the color agree for every character outside of links. Notes additionally makes
  links of addresses in the text. Sizes were not compared, because Notes only uses seven steps.
- Lists of all kinds, merged and colored cells, nested tables, sections, pop-ups, lines, marked text and exact colors were
  compared with the HTML or DXL of Notes in 16 documents made for it. Notes shows sections, tabs and boxes to check
  differently in its HTML.
- Five pictures in three mails, made by Notes, are in the page byte by byte and at the right place: by content ID, by address
  (`Content-Location`), as a background, without a reference, and one of 330 KB. In the browser, a script in a mail did not
  run, and a picture from the internet was not loaded.
- Formulas in documents were compared with the HTML of Notes in 10 documents made for it: 58 conditions that hide
  paragraphs, 39 computed texts, titles of sections, pop-ups, links, lists and tables. The results agree except for functions
  that are not supported. `@ClientType` is `Notes` here and `Web` in the HTML of Notes. About 5,300 pages of 21 databases
  without such formulas are the same as before.
- 182 formulas with `@Error` or an impossible calculation were compared with the computed text that Notes shows, and 66 as
  columns of a view: 178 and all 66 agree.
- The colors that the design of a table gives to its cells are the same as in the HTML of Notes, in 34 tables made for it
  with all 9 designs and merged cells. Gradients, frames and shadows were compared with the DXL of Notes.
- 121 old Notes bitmaps with 1.29 million pixels, 112 from 23 databases and 9 made for it, have the same colors in the
  HTML pages as in the GIF pictures that Notes exports. 30 more with 10 × 2 pixels were not compared, because the GIF
  files of Notes could not be read.
- With `html --attachments`, 93 files from four databases are the same (name and SHA-256) as with `attachments`. All 150
  links to them, 57 of these in rich text, lead to the right place. 18 encrypted files are reported on the pages.
- In the overview of these 9 databases, 3,307 responses are below the same document as in Notes. All 636 lists in it are in
  the order of the creation.
- 47 of the 114 views show responses in a hierarchy, 67 do not. The largest one has 12,000 rows. Included are views with
  several sortings, documents in several categories and no documents at all. The rows of Notes were read with
  `NIFReadEntries` in copies. The columns that Notes adds itself were not compared, nor
  those with a constant, for which Notes returns no value.
- Of the formulas with another result, 109 contain a function that is not supported, and 61 give another value. Of these,
  35 are numbers from 10<sup>15</sup> on and most others sort equal elements. Not one of the formulas with extreme numbers
  (68,000) led to a crash.
- The 126 differences in functions about a document are from mails, which Notes converts when it opens them: it then has other
  attachments and items.
- The calculated column values are those of views that were up to date. In the 369 other cases, the column shows several
  values as separate entries, and the stored value is one of those calculated.
- Profile fields, the codes for the place of a row, and documents that Notes had shortened (`OPEN_ABSTRACT`) were compared in
  a database made for it.
- Of the calculated views, most are from test databases with all kinds of sorting, categories, lists, responses and totals.
  The others are all views of 9 real databases that Notes had just built, except those listed under
  [knowledge gaps](knowledge-gaps.md#not-implemented). The largest one has 150,144 rows. The 3 other values are
  categories that one document has in two spellings.
- 12 views of two of these databases had no stored rows. They were calculated before Notes built them.
- One of the two is in ODS 43 with the older header for objects. The 7,899 rows that Notes stored in it are also read
  correctly, and so are five files that Notes attached to a copy.
- Of the unusual names, 16 are reported as not supported, because Notes takes the organization from the user.
- After a document was added, changed or deleted, exactly those views are marked as outdated that Notes had not updated
  since. Notes updates a folder immediately when a document is put in or taken out.
- All 3,248 links between the pages of the client help lead to a page that exists.
- Another 513 images are in items that the DXL comparison does not cover. Their records are byte-identical with Notes.
- Known contents: 51 attached files from 0 bytes to 3 MB, 32 MIME parts, 20 mail texts in three character sets and ten rich
  text documents, also with compressed items, are read exactly as they were put in.
- After encrypting documents in Notes, all 51 files and 62 MIME items are reported as encrypted.
- The two private applications in their original, encrypted state, and one of them between switching encryption off and
  compacting, are reported as encrypted or damaged. The other databases of the test data are not.
- Notes does not open 51 of the notes, because they are deleted.

## Structures

These rules were checked against files that Notes wrote:

| Rule | Checked |
|---|---|
| nibble layer of the buckets | decoding and encoding again gives byte-identical files |
| division of the superblock body | 24 files |
| free space of a summary bucket | 578 buckets in 23 files |
| slot addresses of non-summary buckets | 163 addresses in 46 buckets |
| rules for CX back-references | 67,409 back-references in 50 streams |
| hash function and layout of the universal ID index | 9,010 entries in 26 files |
| hash table of the field names | all tables of the test databases |
| checksum of the descriptor block with several segments | 12 blocks |
| layout of note records and their objects | 9,610 records and 8,884 objects in 21 files, reassembled byte by byte |
| time of the newest document in the file header | 19 files |
| buckets of the names in the access control list | 86 names in 12 lists |

Changing the key nibble of a bucket without its table makes Notes report "Bucket is corrupt".

## Writing documents

`edit_many` makes random changes to a database. After that Notes reads every value:

| Checked | Databases | Values equal in Notes |
|---|---:|---:|
| new documents and changed fields, new buckets, bitmaps and ID pages | 6 | 19,874 of 19,874 |
| new field names, up to 502 | 2 | 5,119 of 5,119 |
| dates, times, lists of dates and ranges | 2 | 4,512 of 4,512 |
| long texts and rich text up to 1,000,000 characters | 5 | 13,191 of 13,191 |
| deleted documents | 3 | 4,147 of 4,147 |
| attached files | 3 | 3,186 of 3,186 |
| responses | 3 | 8,290 of 8,290 |
| starting from a database made by `create_database` | 3 | 8,613 of 8,613 |
| files with a link in the rich text | 2 | 2,434 of 2,434 |

`nfixup` reports nothing for these files. The values are also equal after `ncompact`. The one difference is intended by
Notes: it then removes deleted responses from the list of their parent document.

`edit_sample` makes changes in copies of existing databases and checks that everything else stays the same. In the largest
run, with 13 databases, 616,725 other items were equal between Notes and the reader.
[One item](knowledge-gaps.md#seen-but-not-explained) differs, in the unedited file as well.

Further checks:

- **Views** show the new values, no deleted documents, and the same hierarchy of responses as in a file written by Notes.
- **Who changed a document and when:** Notes and `set_field` with `by=` made the same change in 83 documents of 12 databases,
  with up to 80 names and with limits set. `$UpdatedBy` and `$Revisions` are the same, except for the order of the two in one
  document. `nfixup` reports nothing.
- **Many documents with a formula:** agents of Notes and `update_documents` ran the same 14 formulas on five documents. The
  documents are the same afterwards: values, types, properties and order of the fields, `$UpdatedBy` and `$Revisions`; only
  new field names differ in upper and lower case. All 3,887 documents of a database are changed in 1.6 seconds, and
  `nfixup` reports nothing.
- **Documents as JSON:** `export --plain` and `import_documents` leave every document of 22 databases unchanged, among them one
  with 50,010 documents. All 10,300 documents of five databases were also moved to empty ones: `nfixup` reports nothing, and
  apart from what the program lists as missing, the values are the same. Notes sees the hierarchy, and readers, authors and
  names as such. Texts up to 64,968 bytes were read and saved by Notes.
- **Profile documents:** Notes finds new and changed ones by name and user, also with umlauts, reads them with
  `@GetProfileField`, saves and deletes them. `nfixup` changes nothing.
- **Dates:** `@Year`, `@Hour`, `@Adjust`, `@Date`, comparisons, searching and sorting by date work.
- **Rich text:** bold, italic, underlined, struck through, and sizes from 10 to 250 points appear in DXL as written.
- **Links, pictures and tables:** the records are the ones that Notes writes for the same contents. In the DXL export of Notes
  addresses, targets, sizes and cells are as written and the pictures are byte for byte the same, up to a JPEG of 4.6 MB and a
  table of 255 × 64 cells. Links to documents lead to the right one. Notes can add text to these fields and rows to a
  table; `nfixup` reports nothing, and nothing changes after `ncompact`.
- **Merged cells and tables in tables:** for ten tables, with cells merged in rows, columns and blocks, with colors, and with
  up to three tables inside of each other, the DXL export is the same as for the tables that the DXL import of Notes creates.
  The records differ only in the edges of the cells. Notes can add text to these fields and to
  eight tables inside of each other; `nfixup` and `ncompact` report nothing.
- **Borders and gradients:** for eleven tables, without lines, with lines of up to 10 pixels, different ones on each side and
  gradients in both directions, the DXL export is the same as for the tables that the DXL import of Notes creates, also for
  merged cells and inner tables. `nfixup` and `ncompact` report nothing.
- **Color numbers:** the pages show all 256 numbers in the color that the DXL export of Notes gives.
- **Colors and sections:** the records are the ones that the DXL import of Notes writes. In the DXL export, colors, marked
  text, cells, titles and contents are as written, also sections inside of each other, in cells and around a table, and
  300 in one field. Notes can add text and sections; `nfixup` and `ncompact` report nothing.
- **Removed files:** for a link between text, a field with only the link, a field of several items and files without a
  link, the remaining rich text records and `$FILE` items are the ones that Notes leaves. Notes extracts the other files and
  a replaced one unchanged, adds and removes more, and replicates the removal; `nfixup` and `ncompact` report nothing.
  All 20 files in the documents of App-A and App-B can be removed, each with its link.
- **Attached files:** Notes extracts files of 0 bytes to 20 MB correctly, and 600 files in three documents. The objects
  of ten uncompressed files are byte-identical with those that Notes stores for the same files.
- **Written MIME messages:** Notes reads the same contents (size and SHA-256) from 60 parts of 21 messages: text, HTML, both,
  with pictures and files, texts of up to 94 KB, empty files, and file names with umlauts and of 204 characters. When Notes
  gets 20 of these messages as mails, it creates byte-identical MIME items and `$FILE` items, except for the times and IDs of
  the files. Notes converts all of them to rich text and finds all files; for the seven that were compared, the records are the
  same as for its own version of the message. `nfixup` and `ncompact` report nothing.
- **Frames and colored lines:** for all eight styles, the records of the frame are byte-identical with those that the DXL import
  of Notes creates. For 17 tables with all eight styles, shadows, distances, colored lines, merged cells and an inner table, the DXL
  export of Notes has the values that were written. `nfixup` reports nothing.
- **Imported mails:** Notes itself turned the same `.eml` files into documents, and the items of 122 mails were compared.
  All 16 mails of the usual kinds are byte-identical, except for times and IDs of the files: text and HTML in several
  character sets, attached files of up to 3 MB, nested containers and a forwarded message. The other 106 have rare or
  damaged contents; 71 of them are identical, among them two signed ones, one with an S/MIME signature and two encrypted ones,
  none with a real key. The others differ on purpose or in ways without effect: raw UTF-8 in names is read correctly, files
  without a name get an ending that fits their type, American summer time is not one hour off, a mail without contents can
  be opened, very long header fields are kept, and `DeliveredDate` is added.
- **Imported mails in Notes:** Notes reads the same contents (size and SHA-256) as this library from 205 of 206 parts of 125
  mails; the library does not decode the one in `x-uuencode`. Converted to rich text, 116 mails have the same text and files
  as Notes' own version, apart from the differences above. `nfixup` and `ncompact` report nothing.
- **Address book:** in seven mails that Notes wrote, names without an address got the one from a test address book that Notes
  had created. Names that are not in it, or with a different address in several entries, stay without one.
- **Exported mails:** the 122 mails above were written as `.eml` files again. In 111 of them, all header fields and the
  decoded contents of all parts are the same as in the original. The others lack what Notes does not keep, mainly repeated
  header fields and dates that cannot be read, or have containers without parts. From 52 documents that Notes itself had made of
  such mails, Notes and `nsf-lens` write the same header fields and parts, except that Notes adds a missing `Date` or
  `MIME-Version` and two lines of its own. When Notes imports the 16 usual mails from the written files, it creates the same
  documents as from the originals.
- **Signed and encrypted mails:** two mails with an S/MIME signature are byte-identical after the import, by Notes or by the
  library, and the export; OpenSSL confirms the signatures. An encrypted one can still be decrypted.
- **Exported rich text:** 1,418 documents of 18 databases were written as mails, 760 of them with HTML. The mail reader of
  Python finds no defect in them, and each of the 127 pictures in the texts is there.
- **Field names without a type:** in a copy of the mail template, of whose names 1,289 have no type yet, documents from the
  writer and from Notes set the same types for the same mails. The mail view of Notes then shows sender and subject of both.
- **Files of MIME messages:** in 11 messages, among them nested and forwarded ones, the parts, headers and files that Notes
  reads after a removal are the same as after `MIMEEntity.Remove`, except for the line in an empty container and the traces of
  the change. Notes replicates the removal, `nfixup` and `ncompact` report nothing, and 23 single removals leave all other
  parts and files unchanged.
- **Compressed files:** Notes extracts 52 files of all kinds from 0 bytes to 25 MB unchanged, also after `nfixup`,
  `ncompact` and changes to the document, and in a database without the option for LZ1. The same 28 files are compressed
  as by Notes, and take 16 % less space.
- **Deleting:** in 16 cases the deletion stubs, lists, IDs, free pages and counters are the same as after deleting in
  Notes.
- **Trash:** in six cases, documents in the trash were deleted for good by Notes and by the writer, with and without
  responses. Stubs, log, free pages and the list of the trash are the same except for the times. One difference: if the
  parent document is in the trash too, Notes leaves the deleted response in its list, and the writer removes it.
- **Moving to the trash and restoring:** in six cases, with and without responses and files, records, log, list of the trash
  and counters are the same as in Notes, except for the times and unused bytes at the end of records. Notes shows and hides
  the documents in views accordingly, restores, changes and deletes them. Both changes arrive in another replica.
- **Large trash:** Notes opens databases in which the writer moved 1,100, 1,500 and 1,700 documents to the trash, and
  restores documents from it. The reader finds all 1,800 and 2,010 documents that Notes put there. After changes to other
  documents in such a database, `nfixup` reports nothing.
- **Changes in databases with a filled trash:** the trash stays as it was after 300 new and 100 deleted documents, a changed
  field, an attached file and a design refresh. Notes then restores documents from it, deletes others for good and adds new
  ones. `nfixup` and `ncompact` report nothing. A deletion from the trash arrives in another replica.
- **Responses:** the record of the parent document is the same as in Notes, except for unused bytes at its end.
- **Working on in Notes:** creating, changing, responding to and deleting documents, adding and removing files.
- **Replication:** changes, deletions, files and responses arrive in the other replica.
- **Times:** after 1,500 documents that Notes created at once, the times of the database were 15 seconds in the future. Two
  changes and a deletion by the writer went on from there and arrived in the other replica at the next replication. Notes
  then went on from the time of the writer.

### Size limits

| Limit | Measured in Notes | [According to HCL][limits] |
|---|---|---|
| value of a field | 32,767 bytes including the type | 32 KB |
| summary data of a document | 63 KB saved, 64,000 bytes refused | 64 KB |
| responses in the record of a small document | 15,793 | – |
| field names | 250 characters each, just under 65,535 per database | – |
| access control list | – | 32,767 bytes, about 950 names, 75 roles |

[limits]: https://help.hcl-software.com/notes/14.5.0/client/fram_limits_of_notes_r.html

### Converting older databases

`ncompact -c` of Notes 14.5 converts copies to ODS 55. With seven databases (five ODS 43, one ODS 52, one ODS 20), 3,491
notes had the same note ID, universal ID and items before and after. Three entries without any field were gone. Notes sets `$Flags`,
`$Daos` and `$LargeSummary` itself.

## New databases

- `create_database` gives the same file as Notes with the same creation time, except for the compressed form of
  the superblock, three times that are a few hundredths of a second later in Notes, the checksum over one of them, and
  the entry of the current user.
- Notes shows title, creation time and replica ID, adds documents and creates views. Titles with 96 bytes and with
  Cyrillic and Chinese characters arrive unchanged.
- Two copies with different documents replicate; both then have all of them.

## Copied design

All forms, views, folders, agents, outlines, shared fields and script libraries of three templates were copied into empty
databases, once by Notes and once by `copy_design`:

| | `log.ntf` | `bookmark.ntf` | `mail145.ntf` |
|---|---:|---:|---:|
| elements | 351 | 676 | 1,283 |
| items compared | 5,410 | 9,857 | 29,816 |
| differences | 0 | 0 | 0 |

- Not compared are nine elements of `mail145.ntf`, which get a random universal ID in both cases, and the objects of
  folders, which `copy_design` leaves out.
- Notes opens the copies and refreshes all their views. `nfixup` and `ncompact` report nothing.
- Copied agents with a formula and with LotusScript run in Notes, and schedules can be switched on and off.
- Notes finds all 20 agents and 15 hidden views of `bookmark.ntf` and all 99 agents and 98 hidden views of `mail145.ntf`
  by every form of their names. The index of names that it builds has the same 1,119 and 2,084 entries for design elements
  as in a copy made by Notes.
- Sources with ODS 43 and ODS 20 work too.
- Copied elements and the default view arrive in another replica.

### Replaced design

Notes changed two thirds of the elements in copies of the three templates and the selection of up to 25 views. Two
databases that Notes had made from the old templates, and a copy of the third template converted by `ncompact`, got the
new version, once by the design refresh of Notes (`DesignRefresh`) and once by `update_design`:

| | `log.ntf` | `bookmark.ntf` | `mail145.ntf` |
|---|---:|---:|---:|
| replaced | 243 | 453 | 868 |
| unchanged | 108 | 223 | 415 |

- Note IDs, universal IDs, sequence numbers and values of these elements are the same as after the refresh by Notes, except
  for [`$POID`](knowledge-gaps.md#seen-but-not-explained). The order of the fields differs in some
  elements, and so does the sequence number of `$Collection` and `$ViewContainer`.
- In a small database, both leave the protected view and folder as they are, and also agents in which only the schedule
  was switched on or off.
- In databases with documents, filled folders and opened views, the folders keep their documents. Each of the 58 changed
  views has the number of entries that the new selection gives, the 85 other views and folders have as many as before.
  `nfixup` and `ncompact` report nothing.
- The new version arrives in a replica that still had the old one.
- After aliases have changed, Notes finds the elements by the new ones and no longer by the old ones.
- A second run finds no differences and changes nothing.

### Design files

- In eight databases, all 1,843 images, style sheets, themes and other files got new contents, with sizes from 0 to 40,000
  bytes. Afterwards the export has the new contents, and all other notes are the same as before.
- Notes returns the new contents of all 1,363 files in the six of them that were checked with it. `nfixup` reports nothing
  that it does not also report for the unchanged databases.
- After the old contents were written back, the records are the same as those of Notes in 1,804 of 1,843 elements. The others
  are divided differently, have another declared type or differ in unused bytes.

### Formulas of views

- 256 views and folders in 15 databases got their own formulas again, compiled from the text. The text of the design and the
  sortings stayed the same. `$Formula` was the same in 210 of them, apart from the times in the names of variables and from fill
  bytes. In the others, the layout of formulas from old versions differs, or a column had been renamed before.
- `nfixup` reports nothing about the changed copies of nine of these databases that it does not report about the originals.
- Four views and a folder with new formulas in 9 columns, two selections and more: renamed columns with categories and sortings,
  variables, constants, totals, `@Now`, a hidden column and a hierarchy. Notes imported the same formulas from DXL. `$Formula`,
  `$ViewFormat` and the sortings have the same bytes in both, except for the number in one new column name, and the
  formula of a column that shows a field, which the import leaves out.
- Notes shows the same rows in both, also without `nfixup`: it builds the index anew. The folder keeps its documents.
- **Properties of columns:** Notes imported a view from DXL in 20 variants, each with other titles, widths, sortings, categories,
  totals or alignments. Changing the first into each of the others and back gives the same bytes in all items.
- The sorting of 696 of 697 views in templates and other databases follows from the flags of their columns, byte by byte. So do
  the sortings after a click on a title in all but 35 of them, which are only kept if they do not have to change.
- **Columns added, removed and moved:** the columns of 491 views in 24 templates were turned round, one was removed and two were
  added. Notes returned all of them as expected, with fonts, formats, sorting and formulas. Turned round twice, all items were the same as
  before, byte by byte, except for comments that the common formula leaves out. 41 of 532 views were refused, most of them as their
  sorting does not follow from the columns.
- For a view with 24 documents, Notes wrote the same bytes as the writer for three other orders of the columns, except for the
  mark of a variable. Its rows were the same, too.
- 1,800 columns in 269 views of 7 templates got another title, width, sorting or alignment. The DXL export of Notes has these
  properties, and `nfixup` reports nothing new. Four views were refused, one because of its sorting, the others because their
  stored formulas do not fit the columns.

### Fonts and paragraph styles of forms

- In six templates, the DXL export of Notes has the same fonts for all 8,656 compared texts and the same properties for 12,779 of
  12,808 paragraph styles. The others differ in a margin (22) or in the formula that hides them (7).
- In 26 templates, each line of the section `styles` and each text with marks reads back as the same, and unchanged texts are written
  back as unchanged.
- About 2,200 random changes were read back as they were written: other looks, new fonts for lines and parts of
  lines, new paragraph styles, other names, and unused styles.
- All 1,674 styles in 128 forms, subforms and pages of four templates got another look. The DXL export of Notes then had the new
  look for all 2,058 compared texts and 2,282 paragraph styles, and `nfixup` reported nothing.
- Formulas that hide paragraphs, in 40 templates: in 457 forms, subforms and pages, all of them were removed and added again, which gave the same text, and
  formulas shared by several styles were divided. One subform was refused, as it has no text.
- The formulas that styles share are resolved like in the DXL export of Notes in all 278 compared forms of the mail template.
- In a form made from text, the client hides and shows lines and a table row at once when a choice changes, by an amount, for new documents and while editing.
  The DXL export has all of these formulas. Designer gave some paragraphs new numbers when it saved the form; their style names stayed.

### New lines and fields in forms

- Notes imported a form from DXL in 30 variants, each with one more line and other fields. In 23 of them, the form that the writer
  made from the first variant had the same bytes. The others have formats of numbers and dates, a list of choices or several values,
  which the writer does not write.
- 1,312 of 1,336 forms, subforms and pages in 26 templates got 4,391 lines, most with a field of one of six types, and a formula.
  The text read from them was the expected one, all old records were still there, in the same order, and no new line was in a table.
  The others were refused, as everything in them is enclosed, in mails for example by records `E6 FF` and `E7 FF`, which separate
  the header area from the rest. Lines in tables were not possible at that time; see [tables of forms](#tables-of-forms).
- The DXL export of Notes had all 3,992 lines in 25 of these templates. In the other one, it cannot export 6 elements in the
  original either.
- Notes calculated a document with a form that got five formulas for two new and two present fields: default values, translation and
  validation had the right results. `nfixup` reported nothing.

### Changed and removed lines and fields in forms

- The text of all forms, subforms and pages with suitable lines in 26 templates was changed in six ways: other words, text around fields, other
  names of fields, two fields that change their places, some lines removed, and all of them. These were about 45,000 lines in tables and outside
  of them. The text read afterwards was the expected one each time. If no field was removed, all other records had the same
  bytes; the definitions of styles were always complete.
- Changes were refused if they would have removed all text of a link or button.
- Notes exported the changed forms of 4 templates to DXL. No field and no paragraph was missing that was not removed, and nothing
  that it could read before had become raw data. `nfixup` reported nothing that it does not report for the originals.
- 1,202 changes from one type and kind of a field to another gave the same flags, types and separators that Notes writes for such a
  field. Fields with dates also get a format, as in Designer.
- All 402 references to shared fields in three templates have the flag `0x0800`, and none of the 7,732 other fields. Notes
  calculated a document with the shared field, not with its changed copy in the form.
- Notes calculated a document with a form in which texts, a type, choices, names and places of fields had been changed and a validation added: the
  default value was the new one, and an empty subject was refused.

### Options of views

- **Places:** Notes made 478 views from DXL, one for each option and value, and 320 of them for colors. The bytes that differ from a view
  without the option are the table in the [format notes](format-notes.md).
- **Reading:** 9,670 options of 262 views in six templates were compared with the DXL export of Notes. All are the same, except for 4 in three
  calendars, whose headings and colors are in the format of the calendar, and 3 where Notes exports 0 for one line of headings.
- **Writing:** 529 of 532 views and folders in 26 templates got random options, two thirds of the 37 each. Read again, all are as wanted, and the
  columns and formulas are the same as before. The three others were refused, as their formulas are not understood. The DXL export of Notes has the new options in 181 views of
  five templates (6,691 values), except for 12 in the same three calendars. `nfixup` reports nothing.
- 80 new views and folders made of texts with random options are exported by Notes with these options.
- Notes built the index of a view after its hierarchy was switched on, and again after it was switched off and unique keys were switched on. The
  rows are those that `nsf-lens view` calculates.

### Properties of forms

- **Places:** Notes made 122 forms, subforms and pages from DXL, each with another property or value. The bytes and items that differ from one without
  it are in the [format notes](format-notes.md#forms-subforms-and-pages).
- **Reading:** these and the 458 forms, subforms and pages of five templates have the same 11,600 properties as in the DXL export of Notes.
- **Writing:** in three rounds, about 1,700 elements of the test database and six templates got random properties. Read again, all 38,000 properties are
  as written, and the rest of the text is the same as before. The DXL exports of these files have the same 40,800 properties. `nfixup` reports nothing.
- All values that the extension suggests, 260 with those for each kind of element, were written and read again, except for eight about images in pages without one.
- **Images in the background, launching, frames and printing:** Designer set each of them in a form, and the new items have the same bytes. 1,072 forms and
  pages of 26 templates got random values and were read again as written. In the DXL export of Notes, 475 of them have the expected image: 142 with a
  name and 83 with a formula. `nfixup` reports nothing.
- In the window of Notes, a form showed the image that a formula selects, opened in its frame, launched an attachment, and had its header and footer in the
  print preview. Notes puts the ban on printing into new documents: it then refuses to copy, and has no command to print.
  Designer 14.5 shows the image, launch, frame, header, footer and ban of three such forms, and saved other values in them.
- **Header areas:** Designer added, changed and removed one in a copy of a form; the format notes describe the bytes that changed. The number of paragraphs is the same as in the
  records in 16 of 19 forms of templates. The others have more or fewer, so only the difference is written when lines change.
- All 12 header areas of the mail template were removed and added again. The texts were the same as before, and so were the records of 8 forms. In the
  other 4, an empty paragraph that the text does not show was in the other part afterwards.
- In three rounds, 310 forms of nine templates got a header area with a random look and end, then another one with new lines around it, and lost it again.
  Places in sections, hotspots and paragraphs with several lines were refused; the texts of all others were as written.
- `nfixup` reports nothing about a database with four forms that got theirs this way, and the DXL export of Notes shows both parts of each form.
- In the window of Notes, these headers stay while the rest scrolls, with the height, border and color of the text; one border could be moved, and a fixed one could not.
  Designer shows the same properties. After it added a line to a header with a subform, `$HeaderArea` was one more, as the program counts it.
- In Visual Studio Code, a header area was removed, added with a suggestion and given another look.

### Properties of fields

- **Places:** Notes made 230 fields from DXL, each with another property or value. The bytes that differ from a field without it are in the
  [format notes](format-notes.md#fields-of-forms).
- **Reading:** about 9,200 fields in six templates and these 230 have the same 43,500 properties as in the DXL export of Notes. The 29 others are peculiarities
  of the export: it leaves out own signs and currencies of numbers in fields, sometimes the kind, and shows another border for some fields with
  names. The control of a field can appear at the next one there.
- **Writing:** in three rounds, 9,500 fields of a test form and six templates got random properties, 330 of them another type, and 1,100 fields were
  added. Read again, all 63,800 properties were as written. The DXL exports of these files with 22,200 fields in all have the same 127,300
  properties, except for the peculiarities above. `nfixup` reports nothing.
- All 435 properties and words that the extension suggests for fields were written into a form and read again.
- **Fields with a control in cells:** version 0.6.0 wrote combo boxes that were alone in a cell without the empty text that Notes puts in front of them, and their
  control with 30 instead of 32 bytes. Notes 14.5.1 did not open such a form and told of "a feature from another version of Notes"; `nfixup` and the DXL export reported
  nothing. Combo boxes, list boxes, color and time zone fields and texts with a control now have the same records there as after a DXL import, in new forms, in new
  lines of present ones, and if a present field gets a control or loses the text in front of it. The next change of a form also adds the text in front of fields that an older version wrote.
  In the window of Notes, the forms of version 0.6.0 with any of these fields alone in a cell did not open. With the text they open, with 32 bytes alone they do not.

### Buttons

- **Places:** Notes made 65 buttons from DXL, each with another property, font or code. The bytes that differ are in the
  [format notes](format-notes.md#sections-pop-ups-and-lines).
- **Reading:** 61 of these buttons and 389 in four templates have the same 9,000 properties as in the DXL export of Notes.
- **Writing:** in five rounds, a test form and six templates got random changes: about 1,050 new buttons, 700 with other properties, and 600 renamed, moved
  or removed. The DXL exports with 2,900 buttons in all have the same 58,000 properties as wanted. Read again, texts, buttons and codes are as
  written, and `nfixup` reports nothing.
- Notes compiled the LotusScript of new and changed buttons.
- All 83 properties and words that the extension suggests for buttons were written into a form and read again.
- In the window of Notes, the buttons of a demo look and work as wanted.

### Computed texts and subforms

- **Records:** the records of 1,900 computed texts and 396 subforms in 26 templates were compared with those that Notes made from DXL. The usual ones
  are in the [format notes](format-notes.md#sections-pop-ups-and-lines). Each subform is alone in its paragraph.
- **Writing:** in three rounds, six templates got random changes: 1,150 new computed texts and subforms, 1,150 with another formula or name, and 1,500
  moved or removed. Read again, all texts, names and formulas are as written. The DXL exports of two of these rounds have the same names, formulas
  and order. Only the cells of a few rows with merged cells are in another order there, as in the unchanged templates. `nfixup` reports nothing.
- In two more rounds, rows, columns and tables with computed texts and subforms were added, moved and removed; all others stayed as they were.
- In the window of Notes, the computed texts and subforms of a demo look as wanted.

### Hotspots and links

- **Places:** in 40 templates, the records of all 4,000 action hotspots, pop-ups and links are as in the [format notes](format-notes.md#hotspots-in-forms).
- **Changes:** in all 309 elements of these templates with hotspots, one got another name, and one was removed and added again. Read again, 305 and 294 of them are as
  written. In 13, what was only in the hotspot went with it, such as the script of an image, or an empty line got another style. 6 changes were refused, each with a reason, such as an action that has a formula and JavaScript.
- **New elements:** 435 forms, subforms and pages were made from the texts of 20 databases, with 754 hotspots. The DXL export of Notes has the same kinds and borders, and
  `nfixup` reports nothing.
- **In the client:** all kinds were tried in a demo: actions with a formula, LotusScript and JavaScript, pop-ups on click, on mouse over and from a formula, and links to a page, a
  view, a form and an element from a formula. Links to addresses in the Internet were not opened.
- **In Designer:** the demo page shows the codes of its hotspots. After it was saved there, they have the same properties and codes. Hotspots inside of others do not survive
  this, and are therefore refused.

### Images and horizontal rules

- **Records:** the records of 1,500 images in 26 templates were compared with those that Notes made from DXL. They are in the
  [format notes](format-notes.md#sections-pop-ups-and-lines).
- **Writing:** in two rounds, eight templates got random changes: 800 new images and rules, 550 images with other properties, and 450 moved or
  removed. Read again, all texts, names, formulas and properties are as written.
- **Notes:** the DXL export of the second round has the same images and rules with the same resources, formulas, sizes, places, texts and colors. What
  differs is the same in the unchanged templates: three rows with merged cells in another order, empty captions, one image of another
  database, and texts of old images without the records around them. `nfixup` reports nothing.
- In the window of Notes, the images and rules of a demo look as wanted.

### Tables of forms

- **Places:** Notes made 114 forms from DXL, each with another property of a table or cell. The bytes that differ are in the
  [format notes](format-notes.md#tables).
- **Reading:** 2,200 tables with 13,000 cells in six templates have the same 187,000 properties as in the DXL export of Notes. Peculiarities of the
  export: left margins that belong to the paragraph with the table, frames made of an image as `solid`, and 3 columns
  with another width than the stored one.
- **Writing:** in several rounds, a form with many tables and six templates got random changes: all properties of tables, looks and contents of cells, names.
  Read again, texts, styles and tables are as written, the DXL exports have the same properties as wanted, and `nfixup` reports nothing. If a
  merged cell is in a column with a fixed width and the table is as wide as the window, the export has the width of the whole cell for this
  column. It is the same with tables that Notes made itself. If a column is made narrower than a table inside of it, the export has a larger
  width; the stored one is as written.
- **Other rows, columns and tables:** in several rounds, the same form and six templates got random changes: rows and columns added, removed and moved,
  cells merged and separated, lines added and removed in cells, tables added and removed, also in cells. More than 5,000 tables were
  read again; all had the wanted rows, cells, texts and formulas. The DXL exports of one of these rounds have the same properties, fields and words
  in all 14,000 cells, except for the peculiarities above and parts of pop-ups, and `nfixup` reports nothing. Elements were refused if a cell to be removed
  has something that the text does not show.
- All 145 properties and words that the extension suggests for tables and cells were written into a form and read again.
- In the window of Notes, the tables of two demos look as wanted, also after rows, columns and tables were added and removed.

### Calendars

- **Places:** Notes made 106 calendars from DXL, each with another property or value. The bytes that differ from a calendar without it are in the
  [format notes](format-notes.md#calendars).
- **Reading:** these calendars and the 3 in two templates have the same 3,486 properties as in the DXL export of Notes, among them all fonts and colors.
- **Writing:** 100 calendars got random properties and fonts, 9 became lists, and 80 lists in five templates became calendars. The DXL export of Notes has
  the 5,742 properties as wanted, and a second reading shows the same text. In the address book, Notes leaves out
  the name `Arial` for calendars and for columns with the same number of a typeface. `nfixup` reports nothing.
- Notes built the index of a list that became a calendar, with the same rows as before. In the window of Notes, the calendar of a demo looks as wanted.
- **Switches in the window of Notes 14.5:** a view for each switch shows what it does, see [calendars](usage.md#calendars). Three make no difference there.

### Images, names and links of views

- **Places:** Notes made 25 views from DXL, with images in the background and for twisties, all ways to repeat an image, a frame, formats of names and columns that open
  a view. Taken out of the text and put back, these parts have the same bytes as those from Notes.
- **In 39 templates,** 166 views have one of them. In 158, all of them were removed from the text and added again: the text is the same as before, and so are the bytes, except
  for a flag that one old view did not have. 8 views have them in copies of shared columns, which are changed in their own element. 142 of the views
  were created again from their texts with the same parts; the others have functions such as `@DocDescendants`.
- **DXL:** the export of Notes names the images, formulas, frames, formats of names and opened views of a demo as they are in its text. `nfixup` reports nothing.
- **In the window of Notes 14.5,** images appear once, tiled and centered, by name and by formula. Twisties change their image when a row is closed, and a click on a
  title opens the right view or folder. Designer shows the images too, and after changing and saving two views and a folder all of these lines are the same.
  The [frame of a view](usage.md#background-images-and-frames) had no effect there. Nobody checked the online status, as this needs a Sametime server.

### Looks of columns

- **Places:** Notes made 167 views from DXL, one for each option and value. The bytes that differ from a view without the option are the tables in the
  [format notes](format-notes.md).
- **Reading:** 2,067 columns of six templates and these views were compared with the DXL export of Notes: fonts, titles, formats of numbers and dates, and
  all properties. They are the same with two exceptions: in 32 columns, DXL names `colors of the user` without the flag for it, and in 185 columns it has
  `sans-serif` where the view has the typeface Arial with the family 0. 18 views and shared columns with another number of columns in DXL were left out.
- **Writing:** in 26 templates, 517 and 519 views with about 3,200 columns got random properties, fonts and formats, in two runs. Read again, all are as wanted. 15 and
  13 views were refused: last saved by an old version, or with sortings or formulas that do not fit their columns. The DXL export of Notes
  has the new looks in 2,363 columns of 11 templates, with the first exception in 28 of them, and `sans-serif` for the typeface `Default Sans Serif`. `nfixup` reports nothing.
- **New views:** 441 of 467 of these views in 25 templates were created in empty databases from their texts. The texts are the same again, except for names that two columns of a view
  shared. The others have functions such as `@DocNumber`. All 2,171 columns of 9 of these databases are the same in the DXL export of Notes.
- In a view with a second column for a click, Notes names the same columns and orders, and shows the same rows and totals as `nsf-lens view`. The order after
  the click itself was not compared.

### Actions

- **Reading:** 406 forms, views and other elements of six templates were compared with the DXL export of Notes: all 8,483 actions with their properties, and all 7,108
  options of their bars are the same. Of 13,929 formulas and scripts of actions, 13,912 are the same. In 144 test elements that Notes made from DXL, one for each option and value,
  all actions and 2,592 options are the same.
- **Not in the text:** 144 commands of old versions in 29 of the 406 elements. Notes ignores them, and does not export them either.
- **Writing:** in 26 templates, 1,103 forms, views and other elements with 11,699 actions got random changes: other titles, properties, options and formulas, actions added, removed and
  moved. Read again, all are as wanted. Two were refused, as several of their actions have the same title. The DXL export of Notes has the same 11,706 actions and
  19,393 options in these templates. `nfixup` reports nothing.
- **New views:** 312 of 408 views were made again from their columns and actions, with 2,358 actions. The texts and the export of Notes are the same. The others have actions with
  the same title or images by a formula, or use shared actions that do not exist.
- **Copies of shared actions:** in a test database, the shared actions were changed after their copies in a form, a page and a view had been made. In form and view, the client shows and runs
  the changed title, label, icon, formula and script, and hides an action by the changed formula. The menu in front of the title and its label come from the copy. Of 4,632 copies in the
  templates, 3,668 are the same as the shared action, and 479 have another title, 450 of them only another menu.
- **New elements with such copies:** 363 forms, views and other elements of 26 templates use shared actions. Made again in their own database, 58 have the same text, 20 differ in blanks,
  empty lines, names of columns or in the code of an old copy, and 285 were refused. Of these, 16 are refused because of a copy that is not like the shared action; most of the others have scripts of
  the view, images by a formula, shared fields, or several actions with one title that cannot be told apart.
- **A new form and a new view** with five copies, two of them in a menu with a label by a formula: they show and run the shared actions, also after a change of these. A form saved in Designer kept all of them.
- **Shared actions themselves:** the 21 elements with shared actions of 20 databases that come with Notes got another order and a new action. The numbers, texts and compiled scripts of all others stayed with their
  actions, 127 scripts in the mail template alone, and the way back gave the first text again. Only the code of an action that no longer has a script was dropped. Of the first 12 actions of each,
  those that a form or view uses cannot be removed, and all others can. As new elements in an empty database, 17 have the same text; the others have actions without code or with events
  that the Notes client does not know, which are refused.
- In a test database, moved, new and removed shared actions, also a new element with them, show and run in the client in a form and a view, with formulas and with LotusScript that this program
  had compiled. Designer lists them, and gave a new one the next number.
- In the template for monitoring (`events4.ntf`), Notes cannot export six elements, neither before nor after a change. These were left out.

### New views and folders

- 33 views and folders that Notes imported from DXL were created again from their text. All items have the same bytes, except
  for three things: the times in the names of variables, the build number of Notes, and that the user can change the width of
  each column. The actions for the menu, which `nsf-lens` adds, are the same bytes as after an import from DXL.
- 346 of 373 views and folders of 9 templates were created in an empty database from the text of their columns. This text is the
  same again, except that columns without a name got one in one of them. The others were refused: 25 have functions such as
  `@DocNumber` or `@WhichFolders`, one has no title, and one has the title of another. For 4 templates, the columns were also compared with the DXL export of
  Notes, and `nupdall` and `nfixup` reported nothing.
- Notes shows the same rows in a new view with a category, a formula and a total as `nsf-lens view` calculates. Documents can be put
  into a new folder and removed from it.

### Formulas and scripts of forms

- 99.5 % of 45,000 formulas in forms, pages, views and other elements of the test databases have exactly the stored bytes when their
  source is compiled again. The others were compiled by older versions.
- About 39,000 formulas and 1,000 scripts in 1,100 elements of 10 databases got other code, and then their own again. Each was
  read as written, and nothing else in the element was different.
- 1,748 formulas and 104 scripts of a template were edited in its text files. Notes exports exactly these changes to DXL; the
  other 101,000 pieces of the export are the same. `nfixup` reports nothing.
- 3,400 scripts in LotusScript of forms, views, fields, buttons and actions in 9 databases, divided into parts again, have the
  same parts as those that Designer stored. Single comments can be in another part.
- 3,400 scripts in 413 elements of 7 databases got one more function. `sign_design compile=new` compiled and signed
  all of these elements, except for shared actions that use code of a form: of those, the same 127 have compiled code as before.
  `nfixup` reports nothing.

### Shared fields and default elements

- 270 new shared fields with random types, kinds, properties and choices were created in three databases with three different seeds, and present
  ones were changed. All have the wanted texts when read again, apart from usual controls and options that the program adds. In the DXL export of Notes, 3,129
  properties are the same; 6 are number formats whose currency or separators the export leaves out. `nfixup` reports nothing.
- Four shared fields that Notes made from DXL were created again under another name. Their fields have the same bytes, apart from the name.
- Notes calculated documents with changed and new shared fields that forms refer to: default values, a computed field and a validation that refuses a value.
- Another form and another view became the default ones. Notes uses this form for documents without one, and `IsDefaultView` names the view. This
  stays so after Notes has saved the former ones again.
- **In the windows of Notes and Designer 14.5:** two forms show the same list, number and date of the shared fields, the validation refuses a wrong value, and a new choice is in
  both forms. Designer saves a shared field and a form with it without a fault, and the default form stays the same.

### Framesets and outlines

- 570 framesets and 121 outlines of the test databases and templates were created again from their texts. 643 have the same text, 5 differ only in
  spaces at the end of formulas. 43 were refused, 41 of them because of entries of Notes itself.
- 2,744 random changes (lines that were added, moved, removed or changed, also formulas) have the wanted text when read again. 2,734 were changed back and then
  had the original text.
- Notes exported 18 databases with new and randomly changed elements as DXL, in two runs with different changes. 953 elements agree with the wanted text. For the other 12, the
  export or the comparison leaves something out, also for the originals: entries of Notes itself, the own replica ID, and the captions of frames without a name. `nfixup` reports nothing.
- **In the windows of Notes and Designer 14.5:** a frameset with three frames, a new one with two views, and two outlines are shown as wanted: sizes, borders, captions,
  arrows, computed and hidden entries, targets and actions. The framesets and outlines were changed and saved in Designer; when read again, only the change is
  different, and Designer writes the usual distance of frames.
- Designer only keeps captions at borders between frames of the same set, and texts only at the top or bottom. This was found with 14 captions and arrows in three framesets, of which it
  kept 5 and moved or removed the others. All 58 captions of frames in 40 templates follow this rule. New captions at other places are refused since then.

### Embedded views and outlines

- The texts of 58 embedded elements of templates and own databases agree with the DXL export of Notes. Not compared were nine with a computed name and four outlines without a
  name, which the text does not show.
- 61 elements of 10 templates were changed at random, in four runs. All changes had the wanted text when read again, and all elements had the original text after they were
  changed back.
- **In the windows of Notes and Designer 14.5:** a page with an outline in a table, two views, and one with a computed name and a single category is shown as wanted: sizes,
  colors, fonts, borders, the color under the mouse, and the target frame. In a form, the list of an embedded view follows the choice in a field. Page and form were changed and
  saved in Designer; when read again, the embedded elements are the same.

### Sections, links and other embedded elements

65 files with templates of Notes were changed with a tool, one change at a time. Some templates are in several of these files. All results were read again, and most of the changes were then taken back.

- **New sections:** 3,120, around one to three lines in the text or in a cell. 2,801 have the wanted text; in 39, a line got another style or lost a tab in front; 280 were refused with a reason, mostly because the
  place is in a hotspot or a paragraph with HTML.
- **Sections that were there:** 1,270 of 1,276 changes of titles, borders and states, and 654 of 660 new lines at their marks are as written. The others were refused, all in one form where a section ends within
  a paragraph. All sections were removed from 91 elements, which kept their contents; in eight of them, a line has another place.
- **Names of fields:** in 514 changes, one or all fields with LotusScript of a form got other names, and their scripts belong to the new names.
- **Embedded elements:** none of 349 changes of elements and of links to documents, views and databases was refused. New elements were added at the end of 2,550 texts, and are as written.
- **With Notes:** `nfixup` reports nothing in a form with all kinds, and the DXL export of Notes has the same targets, IDs, sizes and states. DXL does not have embedded editors: Notes exports them as
  unnamed data.
- **In the windows of Notes and Designer 14.5:** links and icons open the two documents, the view and the database. The sections have the wanted titles, borders and states, an embedded editor shows the
  document that is selected in the view above it, and the script of a renamed field still runs. After the three forms and two pages were changed and saved in Designer, their texts are the same, except for
  the change, the actions of the system that Designer adds, and a section that it stores as it was open. Links in a page that Designer saved can be changed again. A folder pane and a control for uploading
  files are only gray boxes there.
- These tests found four mistakes: links by an ID without a database led to another one, editors had no name for the view, Designer lost the border of an editor whose name has an odd length, and links in
  forms and pages that Designer had saved were shown without their targets.

### Shared columns

- In the 7 templates with shared columns or copies of them, the names of all 51 columns in views fit an element. The order of
  the parts of `$ViewFormat` was checked with 402 of 404 formats, which are read to their last byte.
- All shared columns of 2 templates got other formulas. Notes exports them and all views that use them with the new
  formulas to DXL, and nothing else is different. `nfixup` reports nothing.
- **New ones:** Notes made 10 shared columns and 43 views from DXL, with copies, columns with only the formula, and the same columns without a shared one. All of
  them were created again from their texts. The items have the same bytes, except for flags without an effect, times, and one name that two columns of a view shared.
- 11 of 17 views with shared columns in three templates were created again in their databases, and their texts are the same, except that 4 name the shared column by its
  alias now and not by its title. The other 6 have functions such as `@DocNumber`.
- **Random changes:** in 290 runs, views of three templates and of these tests got new copies, their own columns became copies and copies their own columns,
  and shared columns were created and changed. 278 are as wanted when read again. 12 were refused: 10 had a column whose name another one has, and 2 a sorting
  with an unknown layout. After copies got the alias as their name, 96 of 101 other runs are as wanted, and 5 were refused.
- In 5 of these databases, the DXL export of Notes names the same 125 columns of 284 views as copies, with the same shared column. `nfixup` reports nothing.
- In a demo, Notes calculates the same rows, values and totals in a new view and two changed ones as `nsf-lens view`.
- **In the windows of Notes and Designer 14.5:** the categories, icons, fonts and totals of the three views are as wanted, also after changes in VS Code.
  Designer lists the shared columns and shows the copies as shared. When one of them is saved there, it updates all three views.
  In an earlier version, it left out two of them, which had the title of the shared column and not its alias.

### Scripts and agents

- 23 script libraries in JavaScript and 40 agents with a formula in 10 databases got other code and then their own again: the
  text is the same, except for spaces at the ends of lines in formulas.
- Notes exports an edited library with 145,000 characters and an edited formula agent to DXL with exactly the new code, and
  `nfixup` reports nothing about them.
- 330 scripts of libraries and agents, divided into parts again, have the same parts in the same order as those that Designer
  stored. Single comments and constants between two parts can be in the other one.
- 273 libraries and agents with LotusScript in 6 databases got one more function. `sign_design compile=new` compiled and signed
  all of them. Errors in the source are shown with their line.
- An agent and the library that it uses, both edited, and an edited agent with a formula run in Notes (through COM) with
  their new code.

- **JavaScript with the same text:** 24 libraries for the browser, 10 for the server and 3,619 events in 42 databases got another script and then their own again. All bytes
  are the same, except for blanks at the end of a script and an unused byte. In the same elements, 710 other scripts and texts stayed as they were.
- **Compared with Notes:** the DXL export of Notes has the same text as `nsf-lens design` for all 983 scripts of six templates that it exports as text. It shows
  libraries for the server only as raw data.
- New libraries for the browser and the server have the same flags, item names, types and record heads as those in templates. Notes exports new ones with their code.
- **New events:** 1,257 forms, subforms, pages, shared fields and views of 112 databases got JavaScript for 25,333 events that had none, one with 30,000 umlauts in each element. The
  text has all of them with their code afterwards, and everything else is unchanged.
- **New events compared with Notes:** the same events in the same form, page, subform and shared field were imported by Notes and written by `write_design`. The records are the same, except for
  their order, padding bytes, and languages that Notes lists twice. In four templates, the DXL export of Notes shows 18,602 of 19,166 events with the same code; the other 564 belong to fields
  that it leaves out, with and without the new events. `nfixup` reports nothing for eight databases with new events in every element.
- **New buttons and actions:** 319 forms, subforms, pages, views and folders of 50 databases got a new action with JavaScript, and those with a text a new button, too. The text
  has them with their code, and after they were removed again it is the same as before. The records have the kinds, flags and order of those that Designer stored in the templates.
  In five templates, the DXL export of Notes shows all 2,357 scripts of the exported elements with the same code, those of the new buttons and actions included, and `nfixup` reports nothing.
- **In the windows of Notes and Designer 14.5:** `onLoad`, `onSubmit`, `onBlur` and `onChange` of a form run in the client, and so do a new button and a new action of the form.
  Designer shows each script under `Client` or `Web` as wanted and saves the form and the view without an error. Afterwards, all scripts are the same; only the order of the
  records differs, some languages of events are gone, and usual settings of the fields and the action bar were added. The form still runs, and `write_design` can change it again.
  An event that was added in VS Code runs, and a new library for the server is there in Designer.
- **Actions of views:** Notes does not run their JavaScript. The button does nothing, and the menu shows `Cannot execute the specified command`. After Designer saved the view, it is the same.

### Schedules, conditions and simple actions of agents

- **Against Notes:** 166 agents were made by the DXL import of Notes, with each trigger, interval, condition, simple action and option. Eight of them have values that Designer
  does not offer, such as a weekday 0, and are shown as `unknown`. The others, written again from their text into an empty database, have the same items, except for values that Notes does not use, line breaks in mails, `$AssistType` of formulas and flags that follow
  Designer and not the import. Apart from this, the DXL export of Notes shows the same for both.
- **Against Designer:** agents with each trigger, a reply, a mail, an overview and fields by form were changed and saved in Designer 14.5. All of them are read, and written with
  the same bytes, except for bytes that only fill up a length. Before this test, line breaks were lost in Designer, and such agents were not read.
- **Random changes:** in several rounds, 210 agents in databases and templates got random settings and conditions, and then their own again. The texts are the same both times, and all other elements stay as they
  were. In most agents, all items are the same again; some got a usual value that was missing before.
- **Real agents:** all 619 agents of 37 databases are shown without unknown parts. They only use three triggers and have no conditions or simple actions, so for these,
  there are only the tests above.
- **In Notes:** signed agents with simple actions, a formula and conditions ran from the menu and through COM. They set and extended fields, made copies, and put exactly the documents
  that meet the conditions into a folder. `nfixup` reports nothing.
- **In actions, buttons and hotspots:** the DXL import of Notes made a form, a view and shared actions with each simple action in each of these places. All are read, and new ones have the same structure.
  In 76 databases and templates, 1,823 forms, pages, views and folders got a new button, hotspot and action with four simple actions; the text is the same after writing and reading, and `nfixup` reports nothing new for
  the 51 written files that were checked. In Notes, they set fields, run a formula, and put documents into a folder and remove them. Designer shows all of them, and after saving there, the text is the same.
- **Private agents:** new ones with simple actions, a formula and LotusScript ran from the menu of Notes, and Designer shows them as private. Changed from private to shared and back, an agent has the class of one made by
  Notes. Whether they stay hidden from other users was not tested.
- **Not tested:** running on a schedule, by mail or on a server; actions that send mail were only looked at in Designer. Designer does not open an agent without a signature.

### Compiled LotusScript

- **Same bytes:** 70,972 own test scripts, written for single rules or put together at random, were compiled by Notes 14.5 (import from DXL) and by
  `compile_script`. The compiled forms are the same, except for the padding at the end. Another 4,215 were refused, although Notes compiles them, and
  33,797 were refused by both. For 35 with a compiled form of 65,391 bytes or more, the import into Notes stored nothing or the compiler of Notes stopped, so there was nothing to compare.
  The random ones only use what the compiler is made for, so this says nothing about existing scripts.
- **Classes, types, arrays, lists and `Evaluate`:** 32,655 of these scripts were made for them. 17,996 are the same, 13,154 were refused by both and 1,505 only by
  `compile_script`. Notes refuses many random scripts with classes, as the place of each declaration matters.
- **Classes of libraries:** 1,779 random libraries and 1,424 agents with their classes, types and arrays, also through several libraries, are the same; 108 libraries and 25 agents were refused only by `compile_script`.
- **Existing scripts:** of 211 agents in 40 templates of Notes, 5 can be compiled without their libraries. The three of version 14.5 have the stored
  bytes. The other two were compiled by an older version, which writes some things in another way; Notes 14.5 makes the same bytes from them as `compile_script`.
- **In Notes:** three agents and a library were compiled without Notes, put into a test copy, signed and run there (through COM). They calculate, loop, search
  documents, read and set items, call themselves and save documents. All results are right. One agent and the library gave the result of their
  compiled form and not of the other text that was stored with it, so Notes ran these bytes.
- **Errors and items in Notes:** two more agents were run in the same way. One uses `On Error` with labels, `Resume Next` and numbers, all kinds of `Resume`, `GoSub`,
  `On … GoTo`, `Err`, `Erl` and `Error$`; the other uses items in functions, loops, conditions and arguments, and members of variants. All results are right.
  Notes refused one statement while it ran, `doc.Words(1) = "x"`, although it compiles it to the same bytes.
- **Errors through a library in Notes:** an agent and a library were compiled without Notes, put into a test copy, signed and run in the same way. An error in a function of the
  library goes to `On Error` of the agent, and `Erl` is the line of the call there. The library also handles an error itself, continues with `Resume`, and raises
  its own error with the number, line and text of the first one. All results are right, and texts in the scripts show that both ran from these bytes.
- **Classes of the client in the window of Notes:** five agents ran there from the bytes of `compile_script`, as texts in them show. They use the open document, the
  selected documents of a view, the open database and a dialog, also through a function that returns the document. One of them did not show the text that it had written into
  two fields before it changed the document behind the window. The compiled form is not the reason: the same script, compiled by Notes, does the same there. With the document changed first, all texts are right. The fifth agent
  has no open document, so a member of the function result fails: `On Error` gets error 91 with the right line, and the agent goes on.
- **With and without a window:** 16 of the agents of templates that were compiled again (see below) use classes of the client. They have the marks of Designer (`$DesignerVersion`,
  `$DesignerBuild`), and their stored bytes are the same as those of `compile_script` and of the import from DXL, which runs without a window. The bytes of 5 others are from older versions.
- **Classes and `Evaluate` in Notes:** an agent of 8,145 bytes and a library of 4,709 bytes were compiled without Notes, put into a test copy, signed and run there (through COM). They use
  arrays, lists, `ForAll`, classes with a base class, types, `ReDim Preserve`, `Evaluate` with and without a document, a formula in several lines, `Execute` with a statement that creates a
  document, `Delete`, and an error that a method raises. All results are right, and texts in the scripts show that both ran from these bytes.
- **In the windows of Notes and Designer 14.5:** two signed agents and a library from `compile_script` ran from the menu of the client. Designer opens and closes them without
  a question, and they still ran from these bytes. After a change of the library alone, the agent kept its bytes and used the new library. After changes of the agents, Designer had
  compiled them itself, with the same results. Two agents and a library that Notes had compiled did the same in each step.
  "Recompile All LotusScript" compiled all of them without an error. The bytes of `compile_script`, whose texts differ from the stored source on purpose, were replaced
  by others of the same length with the texts of the source. The elements that Notes had compiled kept their bytes, and
  all four agents still gave the same results.
- **Written by the program:** the design of a test database was exported, changed in its files and written with `write_design`: libraries that use each other, agents, a form with globals, events, a field, buttons and
  actions, a view and a shared action. After signing, a new agent, an edited one, and one of which only the library had changed ran in Notes (through COM) with the right results. `sign_design compile=all` made the same compiled code from the
  written file, except for the padding. The scripts of the form and view did not run in this test.
- **Compiled again in place:** the compiled code of 697 elements in copies of four databases of Notes was removed and made again in the same places. 368 elements were compiled. For the others, there were 333 messages, 303 of them
  because a library was not compiled, and 26 because of `%INCLUDE`. Most of the new objects are the same as the stored ones, except for the padding. Eleven have the same length, but another value in one or two declarations, with the check value that
  follows from it; for most of them, this value is 0 in all objects that the import from DXL makes. One database has 17 objects of older versions of Notes. Buttons were only compared by the length of `$Body`, which is
  divided at other places in three elements. The stored code of deleted fields and actions was not made again.
  With the program folder of Notes for `%INCLUDE`, 541 of the 697 elements were compiled. Of the other 156, 143 use a library that was not compiled.
- **`:` between statements:** two agents that differed led to two corrections. 28 agents with `:` in all kinds of statements, also in included files and behind `%If`, were written with
  `write_design` and compiled by Notes from this source: the code is the same, except for the padding. Results of methods and properties of own classes
  as arguments: 576 scripts, 539 are the same, and 37 were refused by both.
- **Java:** of 344 own agents and libraries with the classes for Java, 68 of them at random, 312 are the same, and 26 were refused by both. The other 6 use the classes in front of their `UseLSX`, a constant as its name, or
  `"njavacon"`, which only `compile_script` refuses. 17 forms and a view with several scripts are the same, too. A small Java library, a LotusScript library with a class around a Java object, and two agents were written with `write_design`, signed, and
  ran in Notes (through COM): methods with and without a signature, properties, a static method, a collection and an exception in Java, which `On Error` got with the right line. `sign_design compile=all` made the same code.
  In copies of four databases of Notes, 547 of the 697 elements are compiled now; 541 were before.
- **Properties outside of classes, hidden names and constants as texts:** 1,768 own scripts for them, and for the two classes `NotesCSEventParticipantDocument` and `NotesCSReservationDocument`, many of them at random: 1,452 are the
  same, 241 were refused by both and 75 only by `compile_script`, mostly texts that depend on the settings of Windows. About 100 libraries with such properties, and agents that use them, have no other bytes, either. A library and an agent were
  written with `write_design`, signed, and ran in Notes (through COM) with the right results; Notes made the same code from their source. In 58 installed databases and templates, nothing changed, as none of them seems to need this.
- **`IsA`, `DefInt`, blocks in one line and calculations with constants:** of 19,869 own scripts for them, many of them at random, 14,091 are the same, 2,753 were refused by both and 3,025 only by `compile_script`, mostly functions of
  constants and texts that depend on the settings of Windows. Another 4,100 random calculations with named constants have no difference, either. An agent with all of them was written with `write_design`, signed, and ran in Notes
  (through COM) with the right results; Notes made the same code from its source, and the same results. In 56 installed databases and templates, 6 elements are still refused if the files for `%INCLUDE` are there; 47 were before.
  Two older mistakes were found and are corrected: libraries of `Declare … Lib` behind an array of the script were in the wrong order, and `name(1) = 5` was compiled as a call if the name is a procedure, where Notes refuses it.
- **Objects for properties:** 430 scripts set properties of own classes with `Set`. Before, `compile_script` refused objects of Notes there, and its code was wrong for properties that are variants. Now 358 are the same, 66 were
  refused by both and 6 only by `compile_script`.
- **Files for `%INCLUDE`:** an agent with `lsconst.lss` was written with `includes=`, signed, and ran in Notes with the right values and the right line in `Erl`. `sign_design compile=all` made
  the same code. How Notes finds and reads such files was tried with own files: names, code pages, ends of lines, and files that include others.
- Not tested: other versions of Notes, and agents on a server.
- **`Use`:** 6,100 random agents used 61 groups of 4 to 8 libraries, which use each other and have variables, constants and procedures with local names of all
  kinds. The compiled forms are the same as those of Notes, except for 33 of the last 2,000, which were refused.
  Another 2,300 agents used libraries that also have classes of the client as parameters and results, and handle errors: 2,078 are the same, 150 were refused by both and 72
  only by `compile_script`. 219 such libraries, without arrays and lists, are the same, too.
- **Libraries in Notes:** an agent and two libraries, of which one uses the other, were compiled without Notes, put into a test copy and signed. The agent used a
  variable, a constant and six procedures of them. All results are right, and texts in the scripts show that the bytes of `compile_script` ran in all three.
- **Changed libraries:** eleven changes in a library were made and compiled, but the agent was not compiled again. It ran with the new library, or stopped with
  a message. The [format](format-notes.md#script-libraries) has the results.
- **Constants:** of 3,750 random scripts with texts, hexadecimal numbers and calculations in constants, 1,281 are the same as those of Notes, 809 were refused by both, and 1,660
  only by `compile_script`, mostly because of functions and operators with constants, or their conversion to text, that it does not know yet.
- **Included files:** of 3,750 random scripts whose lines were moved into files, also nested ones, 1,689 are the same, 1,133 were refused by both, and 928 only by
  `compile_script`.
- **Files of Notes:** scripts that include `lsconst.lss`, `lserr.lss`, `lsprcval.lss`, `lsxbeerr.lss`, `lsxuierr.lss` and `orgconst.lss` are the same as those of Notes, with each of these files
  alone and with several together. The largest one has 123,491 bytes. `lsxsd.lss` is refused at its first `%If`.
- **Large scripts:** 48 random ones with up to 320 KB are the same, and others at the limits of 64 KB.
- **Classes of Notes:** each of the 1,569 members found first was used in scripts of its own, as were related classes, inherited members and arguments that are left out. With random scripts that use all
  classes together, 14,007 are the same, 8,558 were refused by both and 603 only by `compile_script`. An agent of 14,512 bytes and a library of 6,281 bytes with rich text, `NotesLog`, dates, colors, a DOM parser, JSON, a note
  collection, an ACL and the DXL export were compiled without Notes, put into a test copy, signed and run there. All results are right, and texts in the scripts show that both ran from these bytes.
  Most of the other members were only compiled and never run.
- **`Option Compare`, `Null`, `With`, texts changed in place and several statements in one line:** of 7,996 scripts for these, 4,289 are the same, 3,189 were refused by both and 518 only by `compile_script`.
  An agent of 7,237 bytes and a library of 3,416 bytes with all of them were compiled without Notes, put into a test copy, signed and run there. All results are right, and texts in the scripts show that both ran from these bytes.
- **Files, strings with a fixed length, `Static`, `Declare … Lib` and `CreateObject`:** of 15,664 scripts, most of them for these, 8,393 are the same, 5,628 were refused by both and 1,639 only by `compile_script`. The source of the
  other 4 have the letter `€`, which the test did not read rightly. An agent and a library with all of them were compiled without Notes, put into a test copy, signed and run there. They write and read files in all
  modes, keep static values, call functions of Windows and use an object of `CreateObject`. All results are right, and texts in the scripts show that both ran from these bytes.
- **Scripts that stop Notes:** the compiler of Notes itself stopped at 4 random scripts of this round. In each of them, a method uses a member of a class through a property or method that is declared later.
  `compile_script` refuses all 4 for this reason. Whether it is the reason in Notes, too, was not examined; Notes refuses most of such scripts with a message.
- **All again:** the current `compile_script` was compared with the stored results of Notes for 99,237 scripts, among them those of the points above except whole elements. 62,306 are the same, 32,656 were refused by both and 4,217 only by
  `compile_script`. The other 58 cannot be compared: 35 are at the limit of 64 KB, and the source of 23 was not read rightly by the test.
- **Forms, views and database scripts:** 34 rounds of random elements with globals, events, fields, actions, buttons and libraries that use each other were compiled by Notes and by `ElementCompiler`. The first ones
  showed rules for the numbers of the libraries that were corrected since. In the last 14 rounds, with about 2,500 scripts, all are the same, except for fields in forms without globals: `ElementCompiler` compiles them, but
  the import from DXL does not. These scripts were not run in Notes separately, as the bytes are the same.
- **Scripts of the templates:** 3,984 scripts in forms, views, actions, fields and buttons of the templates were compared with their stored form. 2,055 are the same, and 848 are the same except for the numbers of the libraries, as
  Designer does not compile a whole element at once. 621 were compiled by an older version of Notes, 170 have no compiled form, and 265 were refused by `ElementCompiler`, most of them because they use names that are not
  in the globals today. 25 are different, 19 of them only in the numbers of their lines. Their stored source seems to be another one than the compiled one, but this is not certain.
- **Events, `%If` and letters:** of 873 scripts, most of which try events with each class, 116 are the same, 744 were refused by both and 13 only by `compile_script`. Of 565 scripts with `%If`, 390 of them at random and with included files,
  and of 222 with names beyond ASCII, none is different; many were refused.
- **Existing scripts with their libraries:** of the 211 agents, 210 can be compiled with the stored libraries and the files of Notes (201 before files and `Declare … Lib`, 62 before arrays, own classes and `Evaluate`).
  165 have the stored bytes, 15 of them except for random bytes in the padding. Notes 14.5 made the same bytes as `compile_script` from another 42. The remaining three
  use a library that the import from DXL does not compile, so there was nothing to compare. One agent was different at first, because a method had the name of a constant of Notes; this is corrected.
  The remaining one was refused because a class of its library is based on one of Java, which was not possible at that time.

### Check of LotusScript

- **Judged by Notes:** 101,711 scripts, own ones and changed ones of templates, were compiled by Notes 14.5 and checked by `ScriptChecker`. None of the 59,683 that Notes
  accepts has a reported mistake. Of the 42,028 that Notes refuses, 36,695 (87 %) have one. The share was 92 % before scripts with classes were added, where Notes refuses much because of the order of declarations.
- **Classes and arrays:** none of another 29,000 scripts with them, with all classes of Notes and with `With`, `Null` and `Option Compare`, which Notes accepts, has a reported mistake.
- **Two false messages:** the check reports `Print Date.x`, and `ReDim a(1)` in front of a later `Dim a` of the script, although Notes accepts both. No script of a template has this.
- **Events, `%If` and letters:** none of the 479 scripts for them that Notes accepts has a reported mistake.
- **`IsA`, `DefInt`, blocks in one line and constants:** of 19,831 scripts for them, the check reports one that Notes accepts, `v Is N` with the result of `TimeNumber` as the constant `N`.
- **Random damage:** in scripts of templates, single words and characters were removed, changed or added. Notes refused 3,545 of them, and the check 3,505 of these (99 %).
  About 88 % of the messages are in the changed line or next to it. No script that Notes still accepts was reported.
- **Existing scripts:** 1,154 design files of 33 databases went through `nsf-lens lsp`, with their libraries. No mistake was reported. Half of the answers took less than
  1 ms and the slowest one 50 ms, except for the first file of a database that uses libraries, with up to 0.2 seconds.
- 20,000 damaged scripts did not make the check fail.
- **In Visual Studio Code:** the test of the extension opens scripts, types a mistake, and gets it underlined; it disappears after the correction.
- Not tested: other editors, and scripts for older versions of Notes.

### Suggestions for LotusScript

- **Existing scripts:** at 41,243 words in 2,006 design files of 50 databases, the server was asked what can be there. At 10,956 of 11,231 words that begin a line, and at 9,987 of 10,025 types, the word itself was among
  the suggestions. Most of the others are words that the script declares there.
- **Members:** the same is true for 8,298 of 8,753 words behind a point. Of the others, 101 are fields of documents that no form has and that the script does not use as a field elsewhere, and for 351 the script does not say which object it is. Only 3 have another reason.
- **Fields in quotation marks:** of 6,660 names in calls such as `GetItemValue("Subject")`, 5,921 were suggested. 734 others are in no form, and the script does not use them as a field elsewhere; 5 are in scripts that are themselves a text in another script.
- **Suggestions that fit:** 6,200 suggested names were put into these scripts at random. The check knew all of them; it only reported names that do not fit there by their kind or type, such as a number where an object is needed.
- **Unfinished scripts:** in 1,400 files, 4,200 lines were cut off or got other characters at random. The server answered each time.
- **Time:** 4 ms on average, 95 % of the answers in 24 ms, and 0.31 seconds at most. The first list of fields in a database with 2,300 of them took 0.5 seconds.
- **In Visual Studio Code:** members, fields, names, types and arguments in an agent and in the script of a form were typed and accepted step by step, and the agent was saved.
- Not tested: other editors.

### Suggestions for Java

- **Members of classes:** Notes 14.5 listed the methods and properties of 80 classes with `GetClassMethods` and `GetClassProperties`: 78 of its Java, 70 of these at random, and two own ones. All 1,706 methods are suggested with the same signatures, and nothing else,
  apart from those that the Java compiler adds. The same is true for the 265 properties. Two further ones are left out on purpose: they are inherited from a class that is not public, and Notes cannot read them.
- **What Notes accepts:** agents showed that names of classes can have points, that capital letters do not matter, that objects have static and inherited methods, and that Notes looks at the class of the object itself. All 295 words of the
  language that were tried, such as `End`, can be methods behind a point.
- **Reading:** 1,468 classes of Java were packed into archives in five ways, and led to the same suggestions each time. Damaged archives and `modules` files do not make the reader fail.
- **Time:** the first list of all 5,233 classes of Java took less than 0.2 seconds, other suggestions up to 2 ms.
- **In Visual Studio Code:** `s.GetC` and `("ArrayLis` were typed, and the suggestions accepted: `s.GetClass("java/util/ArrayList")`.
- Not tested: other editors, and versions of Notes other than 14.5.

### Plugins and Java projects

- Designer 14.5.1 shows 1,085 plugins as its target platform. `nsf-lens plugins` finds the same number, and the names of the 7 libraries for XPages.
- In 52 copies of templates with a file `plugin.xml`, all plugins named there are found, except for three in two old templates. They are optional there, and Notes 14.5.1 does not have them.
- Eleven plugins, some with archives inside, gave the same result from a directory, a ZIP archive and the documents of an update site database.
- The projects of three applications with 3, 16 and 25 Java files were opened with the Java server of the extension by Red Hat (1.59.0): no errors, with up to 66 archives. In an
  earlier try without the plugins, there were 299.
- With the project [XPages Jakarta EE](https://github.com/OpenNTF/org.openntf.xsp.jakartaee) 3.8.0, all 145 plugins and 3 libraries were found in the package as a directory and ZIP archive, in an update
  site database, and after Designer had installed them. The four applications that come with it had no errors, each with another one of these sources (up to 124 archives), and an edited Java file was built in each. They had
  not been closed properly, so they had to be repaired with `nfixup` first; `nfixup` reported nothing after the build.
- `plugins --compare` shows the same 1,363 plugins and versions as a separate program in Python that reads the same files. For the four applications with Jakarta EE, between 323 and 336 plugins are needed, and this program found
  no requirement and no package that the comparison overlooks. 144 plugins were shown as switched off after three features had been disabled in Designer; the one left is also a part of Notes, which loads it from there.
- Some templates of Notes 14.5 without settings for the compiler have classes for Java 21, the version of that client. Others have older classes. What Designer does without settings was not tested.
- In Visual Studio Code with this extension, a Java file was edited with suggestions, saved and built. The class in the database had the change, and `nfixup` reported nothing new. Before the change,
  the build made all 35 classes of the application with the same bytes as in the database.
- A file that was changed in the database in the meantime was only replaced after the question, and an error in the code prevented the build.

### Build XPages and Java

- **New elements:** a database was made only from text files, with an XPage, a custom control, a Java class and the theme and a navigator of the Extension Library. `nfixup` reported nothing. Notes 14.5.1 shows the page, its
  button runs the Java class, and Designer opens all elements without a mistake. The same was done in Visual Studio Code: new files, a click on the button for the build, and the page runs in Notes.
- **Without a signature,** Notes showed a security alert for each class. The page worked after "Execute the action this one time".
- **Lines of mistakes:** in 24 cases, a mistake was put into a page at a random line. The build named that line each time.
- **Whole applications:** the team room with 87 elements, the discussion template and the four applications of XPages Jakarta EE were compiled completely. Before, some pages of the team room failed, as signed and unsigned archives with the same
  package did not fit together.
- **Places of plugins:** a library of its own, with its classes in an archive inside of the plugin, was found in a directory, a ZIP archive and an update site database. Without it, the build names what is missing.
- With XPages Jakarta EE 3.8.0 installed in the Notes client of the test computer, this client crashes as soon as any XPage is opened in it, also of applications that do not use it. The pages were therefore tested while it was disabled.
- **In the browser:** the web server of this Notes client shows the page of the new database, and its button works. With XPages Jakarta EE 3.8.0 in the plugin folder of this web server, a REST service that was made only from text and built with
  `nsf-lens build` answers with text and JSON. The larger example applications of Jakarta EE were only built, not run, and nothing was tried on a Domino server.

- **Pages in several languages:** the discussion template and the team room of Notes, with 21 and 87 elements in 27 languages, were built completely. In the first, all 58 classes are the same to the byte as those
  that Designer built, in the second 205 of 210. The other five had been built before their translations were last changed. None of the 3,100 files with translations would be changed. Up to version 0.7.1,
  such pages lost their translations.
- **Renamed:** in the discussion template, a custom control and two XPages got other names, with their languages. The build accepted all pages.
  In Visual Studio Code, files were renamed in the folder of a database and in a Java project, also a whole folder, and a class by the Java extension.

### XPages: expressions

- **Syntax:** of 120,000 expressions that were put together at random, the check accepts and refuses the same ones as the parser for expressions in Notes 14.5.1.
- **Existing pages:** in 144 XPages and custom controls, nothing was reported.

### XPages: tags and properties

- **Existing pages:** 158 XPages and custom controls of six databases went through `nsf-lens lsp`, among them those of App-A, App-B, the team room and an application with Jakarta EE. Nothing was reported.
- **Mistakes:** 129 small pages were built with the compiler of Notes 14.5.1, in which one thing each was wrong or unusual. The check reports an error for the same ones, except for one with wrong JavaScript, which
  this compiler does not look at.
- **Suggestions:** in 140 pages, 3,356 names of tags and properties were taken away at random. The missing name was among the suggestions, except for 17: most are in comments, the others are an `xp:key` outside of
  `xp:this.facets`, which has no effect.
- **Time:** the first answer takes up to 0.7 seconds, as the plugins are read. After that, it is 1 ms on average, and 5 ms for 99 of 100 answers.
- **Beans:** those with `@Named` in two applications with Jakarta EE are suggested.
- **In Visual Studio Code:** `<xp:inputTex` was typed and the suggestion accepted, then a property. A wrong property was underlined, and the description appeared.
- Not tested: whether Designer suggests the same tags at each place, pages with the prefixes of other plugins than the Extension Library, and other editors.

### Check of JavaScript

The check was compared with two engines: V8 (Node.js 22) for the browser, and the one for the server in Notes 14.5.

- **Existing scripts:** of 408 different libraries and events of 42 databases, the check and the engines accept 407. Both refuse the script of a template in which a quotation mark is missing.
- **Other scripts for the browser:** none of 9,352 files of programs on the test computer, 229 million characters, has a reported mistake that V8 does not report, too.
- **Random damage, browser:** 100,000 scripts were changed at random. None that V8 accepts was reported. Of 69,561 that it refuses, 278 were not found, most of them with a
  mistake in a regular expression.
- **Random damage, server:** none of 100,000 changed scripts that the engine accepts was reported. Of 68,463 that it refuses, 13 were not found.
- **XPages:** the engine accepts all 1,761 pieces of code for the server in 273 XPages and custom controls, and the check reports nothing in them. Of 10,000 pieces with random damage, 5,379 are
  refused by the engine. The check reports the same ones, except for one.
- **Suggestions in VS Code:** 451 names of classes, methods and functions for the server and their arguments were compared with the public names of the engine. In 24,000 places in existing scripts, a
  suggestion takes 4 ms on average and 23 ms at most.
- **All files:** 1,576 design files with JavaScript of 277 databases went through `nsf-lens lsp`. It reports only the script with the missing quotation mark.

### New design elements

- `write_design new=add` created 12 elements in a database made by Notes: 3 images, a style sheet, a theme, 2 other files, 3
  script libraries and 2 agents. Notes compiled and signed them. Its DXL export has the same files and code, `nfixup` reports
  nothing, and an agent with LotusScript that uses the new library ran.

- The texts of all forms, subforms, pages and help documents of 20 databases were used for new elements in an empty database. 449 of 980 have the same text
  afterwards, 110 differ in blanks and empty lines or in names of tables and styles, and 421 were refused, each with a reason: most have parts that cannot be
  added to a form yet, some have no title or one that is there twice. 436 of the new elements were written into one database; `nfixup` reports nothing.
- A database with a new form, subform, page, both help documents and the database script, all from text: Notes exports the same texts, codes, users and
  protection as DXL. In the client, the form, its subform, its button and its validation work, the about document is shown, and an event of the database prevents a deletion.
  Designer opens the elements completely, and a form saved there kept the names of its styles.

- **New views and folders with events:** the texts of all 205 views and folders of 26 templates that have formulas or scripts for their events were used for new ones in the same database. 114 have the
  same text, 21 differ, mostly because they get the usual actions of a new view, and 70 were refused, most because of functions in columns that are not supported or because of copies that differ from their shared action. In those that were made, the
  formulas are stored in the same bytes as in the original, also those for the images of bars and actions.
- A new view and a new folder were tried in the client: the formula for the form, `query close`, `query add to folder` and `post open` as formulas, and `Postopen` and `Queryopendocument` with a global
  variable in LotusScript run. Designer shows them, and after it saved the view, the text is the same.
- **Images by a formula:** in the client, a new form shows other images in the bar, behind the buttons and in an action for each status of the document. A new view and one that was
  changed show those of their bars and actions, too. Designer opened and saved the form and the new view, and the formulas stayed the same. The templates have such formulas for bars and
  actions, but not for buttons, so this one was only compared with what Notes shows.

### Names, access and events

- In 47 databases, 5,508 design elements got another title, comment, list of users and protection. All of them have these values and otherwise the same
  text and code. With the old values written back, nothing is different; in 10 databases, this was refused because two elements have the same name there.
- From 1,131 forms, subforms, pages, views and database scripts, all formulas and scripts for events were removed, and then added again. Each has the same text as before, except for
  an empty line in two scripts.
- A form with another title and the old name as alias opens its old documents in Notes. The programming interface of Notes returns the names, users and readers as written.

### Languages of design elements

- **Export:** in 40 templates with 9,964 files, the texts are the same as before the line `language` was added, apart from this line.
- **Changed:** 2,151 elements of 25 templates got `de` in place of `en`. Read again, all files are as written, and `nfixup` reports nothing for the 25 databases. The DXL exports of Notes for four of them
  have the new language in exactly these elements. All else is the same, except for times, signatures and line breaks.
- **Added:** in 8 templates, elements with a language were added once more in French under the same name: forms, views, subforms, pages, shared fields, shared actions and others. Most have the same text.
  The others were refused or differ for the [known reasons](#new-design-elements). `nfixup` reports nothing, and Notes exports both variants as DXL.
- **In Notes:** with elements imported as DXL, Notes kept `de`, `de-AT`, `xx` and `DE`. An element in another language became a new one, and one that differs only in upper and
  lower case was taken for the same. Variants of forms, pages and subforms were refreshed from a template with `DesignRefresh`.

### Deleted design

- A form, a view, a folder, an agent and a note with settings were deleted in copies of the same database, once by Notes
  and once by `delete_design`. Stubs, log, free pages, objects and the list of folders are the same, except for the times
  and unused bytes behind the list of folders.
- In eight databases with 1,769 design elements, all of them were deleted, and every second one in another copy. All other
  notes are unchanged. Notes opens the 16 files and refreshes the remaining views. `nfixup` reports nothing for the eight
  files examined, and `ncompact` leaves the same elements in all five.
- `write_design missing=delete` deleted 60 of 2,969 elements whose files had been removed. All others have the same files
  afterwards, and `nfixup` reports nothing.
- Notes no longer finds deleted elements by their names and aliases, but still finds the others.
- The deletions arrive in another replica, and all documents stay there.
- After a refresh from a template without six of the elements, one of them created in the database, the same elements are
  left as after `DesignRefresh` of Notes. A new default view of the template becomes the default view.
- When the 349 elements deleted from `bookmark.nsf` are copied back, the database has the same elements as before.

### Sign a working copy

- `nsf-lens sign` signed new XPages, a Java class, a form, a view, an agent and a script library. Notes found each signature valid, `nfixup` reported nothing, and a comparison showed no other difference than two values that Notes
  adds to the database properties.
- The working copy stayed the same, byte by byte, when the question was answered with no, when another program used the file, and when the terminal was closed before the answer.
- An agent with a type that does not exist was named with the line of the mistake, and signed.
- In Visual Studio Code, the same was done through the command of the extension in a real terminal, also after a change and a build.

### Show a database in the browser

- The web server of Notes 14.5.1 started with its own data directory, while neither Notes nor Designer was running. It showed a signed XPage with Java, its texts in German and English as the browser asked for them, a form and a view.
- With XPages Jakarta EE among the plugins of the web server, a page and a REST service of a database answered.
- In a browser, text was entered in an XPage and saved with its button, and a view was opened.
- It answered with the error 403 for XPages without a signature and 401 for visitors without access. Requests to the address of the computer in the network were refused.
- After a change, the same server showed the new state. In Visual Studio Code, this was tried with a form that was changed in the editor, with another page and with another database. No server was left when the terminal was closed.
- Databases that were created here had no design collection, so the web server found none of their XPages. Now they get it with the first change of the design. `NIFOpenCollection` of Notes opens it, and its formula has the same bytes as the one of Notes.

## Index of a view

`update_view_index` calculated 189 indexes of six databases anew that Notes had built: with categories in several levels,
lists, responses, totals and up to 8 sortings.

| Check | Result |
|---|---|
| rows, records, order and totals of indexes that Notes had built from the same documents | same, except for one category name each in two views, where upper and lower case differ |
| Notes opens the written indexes | it uses them without a change; only one view of an address book is updated, as with the original index |
| rows in Notes, compared with those after a complete rebuild by `nupdall -R` | same, except for these two names |
| 1,500 new documents and responses from the writer, then all indexes updated | Notes shows the same 31,521 rows as after a complete rebuild |
| Notes changes, deletes and adds several hundred documents and updates a written index | same rows as calculated, except for one view with stale rows, which it also gets with its own index |
| `nfixup` and `ncompact` | no messages |

A second run took the indexes away from the views and let the writer create them again:

| Check | Result |
|---|---|
| 156 created indexes in four databases, opened by Notes | it uses them without a change, except for the one view that it also updates in the original |
| description of the design in the index, compared with that of Notes in 14 databases | same in all indexes that could be compared |
| new database with 28 copied design elements and 80 documents, 19 indexes created | same rows as after a complete rebuild; Notes uses the indexes without a change when it opens each view by its name |
| four views with another selection since their index was built | same rows as after a complete rebuild, no change by Notes |
| creating compared with updating in eight databases | same contents |
| mail template of Notes with 144 messages, compared with the 89 indexes that Notes builds, 74 of them created by the writer | same sortings are built, same contents except for empty values of `@UserName`, and the same rows after a complete rebuild; Notes changes one of the created indexes, whose view depends on the date |
| six sortings of two views in it that Notes built later with `ResortView` | read in the same order as Notes returns; after an update by the writer, Notes leaves both indexes unchanged |
| 19 views with and without the current date or time, opened repeatedly in Notes | Notes changes the index each time in the 10 views with `$FormulaTV`, and only there; nine of these can be calculated, with the same rows as in Notes except for the time that `@Now` shows |
| 6954 single characters of all scripts in eight views without Unicode sorting, with and without case, accents and categories | same rows as in Notes |
| 12,831 random texts from these characters in the same views | same rows if case matters; otherwise the same except for texts for which Notes contradicts itself |
| 2638 pairs of texts with `@Compare`, `<` and `@Sort` | same results as in Notes |
| 19 views with unique keys in a database made for it | same contents as the indexes that Notes builds, no change by Notes, and the same rows after a complete rebuild |
| seven such views copied into a new database, with their first index | same rows as after a complete rebuild; Notes only sets the time of the last update, as with other views in this database |
| eight views with Unicode sorting and 2202 documents, ascending, descending and with categories | calculated rows same as those of Notes; Notes uses the created indexes without a change, and they have the same rows after a complete rebuild |
| 3995 random texts and 4625 single characters in three views with Unicode sorting | same order as in Notes; of separate entries that are equal in the sense of the sorting, Notes shows another spelling in some rows |
| views with Unicode sorting in the mail template and in an address book | four of five calculated with the same rows as in Notes, one refused because of `@IsVirtualizedDirectory` |
| copying, replacing or refreshing the design of three databases with `--index`, 19 indexes created | same rows as after a complete rebuild, no change by Notes to these indexes |

## Access control list and icon

| Check in Notes | Result |
|---|---|
| 747 names and 75 roles: level, kind, roles, rights and `QueryAccess` | as written |
| Notes adds an entry and a role, changes a level and saves | correct |
| enforced list without the user | Notes refuses to open the database |
| enforced list with the default "reader" | access as reader |
| replication with a replica without list and icon | both arrive |
| copy, replica and change of the title by Notes | icon unchanged |
| reading 14 lists with 93 entries | levels, kinds, roles and web access as in Notes; rights as well where the level leaves them open |
| dialog of the client with a list from the writer: 12 entries with all kinds and levels, each single right on its own, roles, history, administration server, web access | everything is shown as written; after a change in the dialog, `nsf-lens acl` shows it, together with the rights that Notes adds for the level |
| list and icon changed in 4 databases, 43 entries | as written, also after `nfixup` and `ncompact`; Notes makes further changes |
| larger icon as PNG, JPEG and GIF, from 1 to 56 KB | the same records as in the DXL import of Notes; the DXL export returns the same file |
| larger icon replaced in 4 databases | the DXL export returns the new picture, `nfixup` reports nothing, unchanged after `ncompact` |
| history of five changes to a list, made by the writer and by Notes | same lines, except for time and user; Notes reads them, adds its own, and `nfixup` finds nothing |
| replication of a changed list and icon | arrive in 2 databases; in a third one, changes made by Notes itself do not arrive either |
| `nfixup` and `ncompact` | no messages |

The access control list works without `$ACLDigest` and `$Signature`.

## Database properties

| Check | Result |
|---|---|
| properties of 40 templates of Notes and of 119 databases, each made by the DXL import with another property | same as in the DXL export; the theme for XPages is missing there, and proxies for IMAP and news cannot be told apart |
| the same properties written into 115 databases by the program | the DXL export is the same as for those made by Notes, except for the Domino data service, which the program stores like the dialog of Notes and not like the DXL import. The header and the items are the same, too, in 108 of 116 databases; the other seven differ in letters that change nothing in the export, such as the one for "never replicate unread marks", which Notes sometimes leaves out |
| title, launch settings and switches changed in copies of the 40 templates | 554 values as written |
| dialog of Notes with every switch set to its unusual value | everything is shown as written. Two fields are always gray and empty in local databases: external connections and single copy template. They were only compared with DXL. After the dialog is closed, nothing is different |
| changes made in this dialog | the program reads them. This showed one bit and two items that DXL does not have, and that the DXL import stores the Domino data service in a form that the dialog does not keep |
| a database with documents and every switch changed | views, new documents, responses and deletions work; the properties stay as they are |
| page and XPage to open, about document never or when changed, place of the preview pane | Notes does it |
| `nfixup` for 69 files | no messages |

What the properties cause on a server was not checked.

Settings for replication and archiving:

| Check | Result |
|---|---|
| seven states set in the dialogs of Notes, as text and written into a new database | same text, and the same items as in the notes of Notes |
| rules, criteria and a schedule written into 74 templates and databases, and removed again | read back as written; `nfixup` for 148 files finds nothing that it does not find in the original |
| local replication of a changed, a new and a deleted document into 14 databases with written rules | only the documents of the formula or of the view arrive, only the chosen fields, no documents with `elements: design, agents, access control list`, no deletion with `send deletions: no` or `receive deletions: no`, and nothing with `replication: no`. A rule for another computer changes nothing |
| the dialogs of Notes with the written settings | replication: all properties, both rules, views, formula, elements and fields are shown, and are the same after OK, except for an empty rule that Notes adds. Archiving: all four criteria, the log and the responses are shown; the schedule and the links in the log are not, [as with settings changed by a script](usage.md#replication-and-archiving) |
| a form changed and saved in Domino Designer | the text of the properties, rules and criteria stays the same |

`shorten documents` was only checked with small documents, where it has no visible effect. Archiving itself was not run: the programming interface of the client refuses it, also for a database whose settings Notes has stored. Schedules and replication with a server were not run either.

## In the window of the Notes client

The client checks more than the programming interface. A person looked at these databases in the client:

| Database | Result |
|---|---|
| from the writer, with a view and forms added by Notes | view, special characters, numbers and dates are correct |
| the same without a view | "Database is not fully initialized yet"; the documents are not shown |
| links to attached files with an icon | the document opens without a message, the file can be opened |
| forms, view and folder copied, documents, response and file from the writer | everything is correct |
| larger icon as PNG, JPEG and GIF, and one replaced | the workspace shows the larger icon, not the small one; a picture with 128 × 128 pixels appears in the same size as the others |
| all 255 images of the Notes log replaced by recolored ones | the navigation, the action bar and the database icon show the new images, with transparent parts as before |
| icon with a field for each of the 16 colors | position, transparent corners and all colors are correct |
| tables with cells merged over columns, rows and a block of both, with colors, also in inner tables and in a section | each one is shown as one cell with its color, with the text at the top left |
| tables inside of tables, up to eight, with colors and in a section | everything is correct |
| tables without borders and with borders of 1, 3 and 10 pixels, also inside of a table | everything is correct |
| borders of 1 to 4 pixels around single cells and a merged one, lines only below the rows | everything is correct, also the lines that only one of two neighbors was given |
| gradients downwards and to the right, also in a merged cell and an inner table | everything is correct |
| frames in all eight styles, with shadows and distances, colored lines, also with merged cells and an inner table | everything is correct; dotted and dashed frames of 6 pixels appear as a thin line next to the cells |
| ten exported mails, opened as `.eml` files: seven from the internet; three with rich text, among it pictures, merged cells, tables in three levels and attached files | text, pictures, files, fonts, borders and colors are correct |
| MIME messages with text, HTML, both, pictures, files, 1,500 paragraphs, and one that was replaced | everything is correct; the HTML is shown if there is also a text, and an attached text file opens |
| seven imported mails in a copy of the mail template: text, HTML, pictures, files, a forwarded message, twelve recipients, an old character set | everything is correct: the mails, and sender, subject, date and paper clip in the view |
| an XPage, a custom control and a Java file with edited sources and newly compiled classes | the page shows all three changes; Notes asks first whether code without a signature may run |
| edited sources of an XPage, a custom control and a Java file with the old classes | the page looks as before, also after the database was open in Designer without "Build Automatically": Designer shows the edited XPage and leaves the classes as they are. After a build in Designer and a restart of the client, all three changes appear |
| a form with a LotusScript button and a formula button that read a setting of Notes, and an agent that does the same, without signatures and signed by `sign_design` | without a signature, Notes shows a security alert with "-No Signature-" for the LotusScript button, and does not run the agent ("Document is not signed."); the signed button and the signed agent run. The formula button runs in both cases |
| a view and a folder with formulas and columns changed in text files: titles, widths, categories, sorting, alignment, totals | rows, categories, totals and the sorting by a click are correct, the folder keeps its documents; Designer opens and saves them |
| script libraries, agents and a form with LotusScript and formulas changed in text files, compiled and signed by `sign_design` | all changes work without a security alert; Designer shows the single procedures and saves them |
| new images, style sheet, theme, files, script libraries and agents made from files, and three of them deleted again | the picture is shown and the agents run; Designer opens all of them, and the deleted ones are missing |
| an outline with two formulas changed in its text file, in a frameset | the hidden entry is gone, the other one shows the new message; Designer opens the outline |
| a new view and a new folder made from text files | rows, totals and sorting are correct; a document can be put into the folder, and removed with the menu of the actions |
| documents changed by a formula | the view and the properties show the new values; the documents can be edited and saved |
| documents changed and created from a JSON file | rows and totals are correct, the properties show a date and a list; the new documents can be edited and saved |
| profile documents created from a file | a form shows their values with `@GetProfileField` |
| a copy that the server for AI programs changed: a document, an outline, a new view | everything is correct; the original is unchanged |
| a view with columns added, removed and moved in its text file | columns, categories, totals, fonts and the sorting by a click are correct; Designer opens the view |
| a form with new lines and fields from its text file, with default values, a computed field and a validation | look and values are correct, a document without the needed value is not saved; Designer opens and saves the form |
| a form with changed texts, also in a table, and with fields moved, renamed and removed, another type, one more choice and a validation | texts keep their font and color, new documents get the new default value, a missing value is refused, Designer opens and saves the form |
| new and changed forms with a combo box, list box, color or time zone field or a text with a control alone in a cell, and a form of version 0.6.0 after one change | all open without a warning; a value chosen in a combo box is saved and shown again |
| a working copy edited in Visual Studio Code: a selection formula, columns, a field with a default value, a new agent | everything is there, and a wrong formula was refused with its place |

## Robustness

- 409 tests pass, `clippy` has no warnings.
- Truncated and altered copies of all files: up to 2,062 cases, no crash.
- 20,000 random inputs each for the decoders of attachments, MIME and rich text: no crash.
- 4,800 copies of four databases with damage in the pages of view indexes: no crash, at most 0.1 seconds per copy.
- 6,000 updates of view indexes with damaged pages in four databases: no crash. Each one was refused or gave an index that
  can be read.
- 8,000 indexes created for views with damaged designs in four databases: no crash. Each view was refused or got an index
  that can be read.
- Copying design from randomly damaged sources, 400 rounds: no crash.
- Deleting all design elements in randomly damaged databases, 600 rounds: no crash.
- Replacing design files in randomly damaged databases, 300 rounds: no crash, and all new contents could be read.

## Speed

A test database of 108 MB with 50,000 documents of the same form, on one computer. The time of `view` includes
opening the file and writing the rows as text. `nupdall -R` also writes the index into the database; its own start takes
1.3 seconds of the time shown.

| View | Rows | `view --calculate` | `nupdall -T … -R` |
|---|---:|---:|---:|
| one sorted column | 50,000 | 0.6 s | 1.8 s |
| categories in three levels, totals | 50,944 | 2.1 s | 4.6 s |
| the same with a hierarchy of responses | 50,944 | 2.6 s | 5.0 s |
| each document in three categories | 150,144 | 2.2 s | 5.0 s |

## Comparison of databases

- Two databases and the replicas that Notes made of them: all 61 documents and 121 design elements are the same for `compare`.
- Ten templates in ODS 43 and 52, and copies that Notes made of their design in ODS 55: all 6,724 design elements
  are the same.
- After changes to a copy in Notes, exactly these are shown: a changed and a new field, a field for readers, an attached file, a
  deleted and a new document.

## Server for AI programs

- For five databases, the server listed the same 5,166 design files as `nsf-lens design` wrote, and each had the same bytes.
- Visual Studio Code 1.151 with the extension showed the same 3,064 files with the same bytes for the largest of them.
- All design files of two templates in ODS 55 were written back unchanged through the server. Those it can write counted as
  the same; it refused the others, such as the help documents and the script of the database.
- In a working copy, the server changed the formulas of a view and an outline, created a view, an agent and a style sheet,
  and changed and created a document. `nfixup` found no error, and Notes showed the rows of the views, the documents and
  the formulas as expected. It returned the new agent after the copy was signed.
- The suggestions of the extension were tested in Visual Studio Code: a field, its line in the list and the heading of its formula were made of
  suggestions only, and the form was saved with them. The keywords that belong to 20 functions contain all that 47,000 formulas
  in 26 templates use there.
- 872 forms, views and other elements of 26 templates were checked for mistakes as the extension does while typing. There was none in the unchanged
  texts. Of 2,600 texts with a random mistake or a missing line, exactly those were reported that cannot be written. For single
  mistakes, the marked line was the changed one in 94 % of the cases. In the mail template, a check took 3 ms, for the largest
  form 0.24 s.
- In Visual Studio Code, a wrong function was underlined while typing, and no longer after it was corrected. A person used the suggestions and
  the marks of mistakes in a form and a view, and found the new field in Notes after saving.
- In Visual Studio Code, a formula of a view was edited and saved, a wrong one was refused, and an agent was created and
  deleted. The original had the same bytes afterwards.
- A person asked an AI program about documents and the outline of a database through the server, and opened a database as a folder in Visual
  Studio Code, where files, colors and search worked.
- Its messages were compared with the specification of the protocol, also those of older versions. It was not tried with all
  programs that support the protocol.

## Repeating the checks

| Purpose | Tools |
|---|---|
| robustness | `robustness_smoke` |
| nibble layer | `reencode` |
| raw values of all items | `items_dump`, `scripts/items-raw-oracle.ps1` |
| values of documents | `nsf-lens export`, `scripts/notes-oracle.ps1`, `scripts/compare-oracle.ps1` |
| LMBCS | `lmbcs_check`, `scripts/lmbcs-oracle.ps1`, `scripts/lmbcs-strings-oracle.ps1` |
| attached files, MIME parts, images | `nsf-lens attachments`, `mime`, `images` with `scripts/attachments-oracle.ps1`, `mime-oracle.ps1`, `images-oracle.ps1` |
| rich text | `richtext_dump`, `scripts/richtext-oracle.ps1` |
| mails as `.eml` files | `nsf-lens mails`, `scripts/eml-oracle.ps1` |
| signatures | `sign_design` |
| writing | `scripts/create-edit-seed.ps1`, `edit_many`, `scripts/check-edits.ps1`, `edit_sample` |

Names without a path are examples in `crates/*/examples`. The first lines of each tool explain how to use it. The rules for
working with Notes are on the [development page](development.md#compare-with-notes).

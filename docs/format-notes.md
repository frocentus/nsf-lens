# Format notes

These notes describe the NSF structures that `nsf-core` reads and `nsf-writer` writes. They come from public
documentation and from measurements on files of Notes. [Verification](validation.md) shows how they were checked;
what is not known is listed under [knowledge gaps](knowledge-gaps.md).

All values are little-endian. `+N` is an offset within the structure being described.

## File and database header

- File header: 6 bytes; LSIG `1A 00`, then `db_header_size: u32` (768, 1024 or 2048 bytes in
  the files examined, regardless of the ODS version).
- DBINFO starts at file offset 6. `format_version` (ODS): `u32` at DBINFO+0. ODS 20 uses byte
  positions and the legacy layout; ODS 41 and later mostly use positions in pages of 256 bytes.
- Important DBINFO fields (offsets relative to DBINFO): `non_data_rrv_position` +14,
  `database_class` +36, `database_flags` +38, `bdb_size` +40, `bdb_position` +44,
  `data_rrv_position` +56, `rrv_bucket_size` +70, `summary_bucket_size` +72,
  `file_size_256` +82. In ODS 55 `bdb_position` can be 0; the valid BDB positions are then in
  Information2.
- In the modern files examined (including those with a 2048-byte header), Information2 is at
  file offset 520 and 124 bytes long. It holds four superblock slots and two BDB slots
  (`position` in units of 256 bytes, `size` in bytes). The last
  `u32` (`trailer`) is 0 in all readable databases examined.
- Further fields (file offsets): `0x0A` database ID, which is the creation time; `0x90` that time plus 30 days in new
  databases; `0xB4` replica ID, `0xBE` (`u16`) cutoff interval of the replication in days (90), `0xC0` [the cutoff date](#replication-and-archiving); `0xC8` title as LMBCS, in
  an area of 128 bytes, followed by the categories and the names of the templates, each after a line break; `0x1AC` and
  `0x1B8` the RRV IDs of the tables of the two indexes; `0x208` time of the last check for damage; `0x2EC` write count of
  the newest superblock.
- Default elements (file offsets, `u32` note IDs): `0x148` + 4 × the number of the bit of the note class: `0x14C` "about"
  document, `0x150` form, `0x154` view, `0x158` icon, `0x15C` design collection, `0x160` access control list, `0x168`
  help. `0xAC` and `0x342` hold the newest modification time of a design element, `0x1C4` the ID of a list of user names.
  Bit `0x02` of the byte at `0x2C5` is set until the database gets its first note of the class filter (agents, outlines,
  script libraries, database script).
- The design collection is a note of the class `0x8020` with the index of all design elements: `$DesignVersion` `4`, `$Version` `J`, `$Formula` (`DEFAULT $Modified := @Modified; SELECT !($Flags = "X")`, before it the names of 23 stored
  fields), `$FormulaClass` `20108`, `$Collation` by `$TITLE`. `NSFDbCreate` does not make it. The Notes client adds it when it opens the database. The web server does not, and then answers with the error 404 for every XPage. Without an index in it, the note
  is enough: Notes fills it.

### An empty database

`NSFDbCreate` writes 251,904 bytes: file header and two superblocks. Only when the database is opened for the first time
does Notes add the rest and enlarge it to 327,680 bytes. Positions in pages of 256 bytes:

| Page | Contents |
|---|---|
| `0x000` | file header |
| `0x008`, `0x0F8`, `0x1E8` | places for three superblocks; the third is filled with `AA` |
| `0x3C8` | allocation bitmap, an older state than the one in the superblock |
| `0x3D8`, `0x3DA` | tables of the two indexes, RRV IDs `0x106` and `0x10A` |
| `0x3E0` | RRV bucket for objects |
| `0x3F0`, `0x400` | places for the two copies of the BDB; only the first is in use |
| `0x410`, `0x450` | four pages each: universal ID index and index of names |

## Superblock

- Superblock header: 100 bytes, signature `0E 00`, `declared_size` at +64,
  `uncompressed_size` +10, `compression_type` +68, `summary_descriptor_pages` +70,
  `number_of_summary_buckets` +14, `write_count` +60. Footer: 12 bytes. The payload is a
  sequence of length-prefixed CX segments.
- Superblock block: 100-byte header, `u32` stream length, stream, 12-byte footer, without end
  mark or padding. Checksum: XOR over all `u32` of length and stream, the last word padded with
  zeros.
- A body that is too long has several segments of length and stream. Notes writes 62,862 bytes as one segment and 65,262 as
  two; it refuses the latter as one. The second begins with the entries of a block of the [trash](#trash). In the
  checksum, the last word of every segment is padded with zeros.
- Information2 names four superblock slots; uninitialized slots are empty or filled with `AA`.
  The copy with the highest `write_count` counts. Its TIMEDATE is no help: in a new database, the
  older copy can have a time that is some hundredths of a second later.
- Layout of the superblock body: summary map (14 bytes per map page, then 8192 bytes for the
  last page), non-summary map (8198, if present), one descriptor per bitmap (20), current copy
  of the data RRV bucket, last bitmap, `data_note_identifier_table`, log of changed notes,
  folder directory, [list of the trash](#trash). The sizes are in the superblock header.
- Folder directory: `F1 F1 01 00`, `u32` count, then 26 bytes per folder: universal ID (16), a TIMEDATE that is zero until
  the folder is used, and `u16` flags (0 or 2). It has room for a multiple of 39 entries (8 + 1014 × n bytes). It is
  missing as long as the database had no folder, and is empty after `nfixup` and `ncompact`; Notes enters folders
  again when they are used.

### Lists of documents and changes

- `data_note_identifier_table`: list of the documents that are not deleted. 18-byte header with
  the `u16` count (+4), the `u16` number of runs (+6) and `41` at +8. Then 5 bytes per run: length
  − 1 (at most `FE`) and first note ID; the IDs in a run increase by 4. Deleted documents are
  missing, which splits a run. Profile documents are never listed.
- Log of changed notes: `u32` capacity, `u32` next entry, `u32` highest entry used, then a ring
  buffer. Entry: TIMEDATE, note ID, `u16` kind (`02` existing document, `12` existing design
  note, without bit `02` new, `01` deleted, `09` deleted with responses remaining). In ODS 55 it
  is 94 bytes long, with `FFFF` at +62 and the originator ID at +66, in ODS 43 only 14 bytes.
  For responses, also when they are changed later, +46 holds the universal ID of the parent
  document; for deletions it does not.

### Allocation bitmap

- Allocation bitmap: one bit per 256-byte page, 0 = used, 1 = free. One bitmap (4096 bytes)
  covers 8 MB. Descriptor (20 bytes): page of the bitmap in the file, longest free run at +6,
  free run at the start +8, at the end +10 (`u16` each), XOR-32 of the bitmap +12. Only the last
  bitmap is in the body, earlier ones are in the file.
- When an 8 MB boundary is crossed, Notes allocates 16 pages for the next bitmap, still in the
  old range if there is room, otherwise at the start of the new one.

## CX compression

- CX is a bit-oriented LZ77 variant (LSB first, 3-bit mode, literal and back-reference tokens,
  `run`-coded lengths and offsets, end marker length ≥ `0x102`). The superblock body can
  consist of several CX segments; each is preceded by its length as a `u32`.
- For the superblock, Notes only reads streams that follow three rules: back-references are at
  most 256 bytes long, they do not overlap their target (distance ≥ length), and a literal
  precedes the end marker.
- A CX segment holds at most 64,918 bytes. If bit 31 of the length is set, the data follows
  uncompressed. The segments follow each other without padding, but the checksum in the footer
  counts each one, with its length, in whole words: XOR over the segments, the last word of each
  padded with zeros.

## RRV buckets

- RRV bucket: signature `06`, header size `0x20`, initial ID at +6, then 8-byte entries. Bit 31
  clear: direct file position in pages (empty: 0 or `0x7FFFFFFF`). Bit 31 set: bucket index in the
  low 24 bits, slot in the low 11 bits of the second word; the non-summary bits are split up. Empty
  bucket indexes: 0 or `0xFFFFFF`. The ID of an entry is `initial_id + index*4` (wrapping).
- Data RRV bucket: the copy in the body is authoritative. The bucket in the file at
  `data_rrv_position` can be outdated and then hold only `FFFFFFFF`. The checksum (+18, XOR of
  the entries) is only valid in the file; in the body it is 0.
- New data RRV bucket: only created when the next document needs an ID and none is free. It
  starts with the first ID above all RRV buckets (documents and design notes share the range),
  names its predecessor at +2 and is stored in the body. The old one moves into the file with a
  checksum; the BDB gets another RRV descriptor. The lowest bit of its position is set if the bucket belongs to objects.

## Times and counters in the file header

- Times in the file header: file offset 34 is the newest modification time of all buckets,
  offset `0x88` that of the newest document. Views only refresh if both are kept up to date.
- Every change has a time of its own. If the clock is not later than the newest of the times at `0x88` and `0xAC`, Notes
  goes on from there: this time becomes the sequence time, and 1/100 of a second more the modification time and the new
  value in the header; the superblock gets the one after that, where Notes goes on after opening the file again. Documents
  and design elements share this. A change whose modification time was the same as its sequence time did not arrive in a
  replica if the two had been replicated just before. After many changes in a short time, the times are
  therefore in the future: 3,000 new documents in 0.2 seconds had times up to 29 seconds ahead. HCL describes this in
  [KB0079290](https://support.hcl-software.com/csm?id=kb_article&sysparm_article=KB0079290) and
  [KB0031937](https://support.hcl-software.com/csm?id=kb_article&sysparm_article=KB0031937).
- Counters in the file header (file offsets): `0x46` next note ID for documents, `0x4A` (`u16`)
  free IDs from there to the end of their RRV bucket, `0x68` RRV entries used, `0x3E` page of the
  current data RRV bucket, `0x3C` (`u16`) number of bitmaps, `0x58` file length in pages, `0x3B6`
  summary buckets that have ever held a note. `0x70` increases when space is allocated, `0x6C`
  when it is released. `0x336` counts pages with data: summary buckets, objects and, in addition,
  the note records. Each change of a record adds the difference in size, divided by 256 and
  rounded. If it is 0, Notes does not count.
- Database without documents: `0x3E`, `0x42`, `0x46` and `0x4A` are 0, and the superblock lacks
  the data RRV bucket and its position. The first document creates the bucket as above, with
  predecessor 0; from then on `0x42` names the first note ID. Without any design, the summary map
  and all names in the BDB are missing as well, including the length in front of the UNK text.

## Field names (BDB)

- BDB (modern): 66-byte header, signature `01 00`, version 2, compression 1 (CX),
  `uncompressed_size` +6, `write_count` +10, `stored_size` +14, UNK count +26, UNK text size +34,
  RRV descriptor count +38; 12-byte footer. The decompressed body starts with the RRV descriptors
  (`u32 file_position | type_flag`, `u32 initial_rrv_identifier`), followed by the UNK table and
  text.
- There are two copies of the BDB; a new version replaces the older one. The time is at +18, the
  XOR of all `u32` of the header at +54 (the field itself counted as zero). The footer holds the
  time and the XOR of the stored body. If one of the two does not match, Notes ignores
  the copy.
- Sizes and positions of both copies are in the file header from `0x270` on. If there is not
  enough room, both move; `0x64` counts the moves.
- UNK entry (modern): 10 bytes, text offset `u32`, length `u16`, type and class bytes at +6/+7.
  Field name and `FieldKind` are derived from them.
- The UNK text is preceded by a `u32` with the same length as in the header (+34). Both count
  **only the bytes of the names**, not the four prefix bytes.
- New names are appended. A difference in case or in the value type does not create a new entry;
  the type and class bytes are the type word of the first value. For a name that so far only the design has, they are
  zero, until a document gets a field of this name. If they stay zero, formulas in views find the field empty.
- From 21 names on, a hash table follows the text, `u16` per slot, its size in the header at +42:
  number of the name starting at 1, 0 = free. Hash: name in lower case, as LMBCS split into `u32`
  (padded with zeros), XOR of these times `0x9E3779B1`. Slot = hash modulo size, or the next one
  if it is taken. If more than half is used, the table grows to the next prime from 3 × count.
- Names beyond about 64 KB: the text is divided into blocks, their number in the header at +30.
  Their lengths are stored together in front of the text; the text offsets count across all
  blocks.

## Text (LMBCS)

- Text is LMBCS with optimization group 1: bytes from `0x80` without a prefix are CP850.
  Prefixes: `01` CP850 supplement, `02` Greek, `03` CP1255, `04` CP1256, `05` CP1251, `06` CP852,
  `08` CP1254, `0B` Thai, `0F` control characters (+`0x20`), `10`/`11`/`12`/`13`
  CP932/949/950/936 (two bytes; a doubled prefix = one byte), `14` UTF-16BE (`14 F6 hh` stands for
  a low byte of zero). In Notes text `00` is a line break.
- When writing, Notes picks the group of a character in this order: CP850 byte without a prefix,
  then `01` to `06`, `08`, `0B`, `10` to `13`, otherwise `14`. Some symbols skip `02`, some
  characters are always in `14`. For Greek, Hebrew, Cyrillic, CP852 and the two-byte groups, the
  group of the previous character can also stay in effect. The exact rules are in `encode_lmbcs`.

## ODS 20

- ODS 20: BDB at the byte offset given in DBINFO, 32-byte header; RRV buckets have a 10-byte header
  with `previous_bucket_position` (byte offset), entries are direct byte offsets of notes. The
  buckets form lists linked backwards.

## Summary bucket map

One map page describes 567 buckets. The last one is in the decompressed superblock body, full
pages are in the file:

- The body starts with 14 bytes per map page: page number (0 for the last), newest time, largest
  free space at +12 (248 for the last).
- Contents of a map page: 21 groups of 10 bytes, then 567 entries of 14 bytes.
  `number_of_summary_buckets` only counts the entries of the last page.
- Map page in the file: 8192 bytes, signature `11 00`, contents from +40. The first byte of each of
  the 16 sectors (from +40, every 512 bytes) has the same low nibble, which changes with every
  write. The original nibbles are stored from +0x16. If one differs, `nfixup` discards all notes of
  the page.
- Slot table of a bucket: 66-byte header (`02`), `slot_count` +44, `footer_size` +50, `size` +6.
  Entries are stored backwards in front of the footer: `(offset: u16, size: u16)` relative to the
  bucket; RRV slots are 1-based.
- Further header fields: modification time +10, end of data +40, free bytes +42. Data starts at 68,
  records are aligned to 4 bytes, free slots are `(0, 0)`. Free = `size` − `footer_size` − 4 × slots
  − 68 − sum of the slot sizes.
- Map entry: page, TIMEDATE at +4, size class +12, free bytes / 256 at +13. Size classes:
  3 = 8192 bytes (footer 8), 4 = 16384 (16), 5 = 32768 (32), 6 = 63488 (64).
- Every 27 entries form a group: newest time, largest free space (+8), +9 zero, the same or the
  second largest value. The last group holds 248.
- A note is only accepted if its RRV identifier is exactly the expected one.

## Non-summary buckets

ODS 43 files often do not store non-summary objects on pages of their own but in shared buckets.

- If bit 31 of `non_summary_data_identifier` is set, it is a slot address: bits 0–23 bucket number
  starting at 1, bits 24–30 slot number starting at 1.
- The map is in the superblock body at 8206, behind the page of the summary map: 70 bytes of
  preamble, then 6 bytes per bucket (`u32` page number, two bytes of free space). The superblock
  header gives the number of buckets and pages (+18, +74).
- Layout, slot table and nibble layer are as in summary buckets; only buckets of 32 KB were observed.
- The slot holds the same object as a page of its own would (`10 00`, size, RRV ID, 68-byte header)
  and is padded to four bytes.

## Universal ID index

Extendible hashing in pages of 4096 bytes.

- Page header: `u32` page number with `FF` in the top byte, `u32` 4096. In sectors 1 to 7 (512 bytes
  each) a write counter replaces the low nibble of the first byte. Counter and original nibble are
  stored from +0x18, high nibble first.
- The contents start at +0x20; all offsets in them are relative to that. Page 2 is the directory
  (`u32` leaf numbers), page 3 the head (`03 EE`, depth +2, number of chains 31 at +3, entries per leaf
  +8, directory size +0x24). Pages 0 to 3 are consecutive, further leaves are elsewhere.
- Leaf: `AF 1E`, depth +2, count +4, from +8 the start and end of each chain (`u16`; chain 0 is
  unused), from +0x88 entries of 38 bytes: next, previous, zero (`u16` each), originator ID (28 bytes),
  note ID. For deleted notes, bit 31 of the ID is set.
- Hash of the four `u32` a, b, c, d of the universal ID (in the order of the note header):
  `a^b^c ^ a<<20 ^ c<<8 ^ c<<16 ^ c<<24 ^ d<<12 ^ d<<20`. The low bits select the directory entry.
  Chain = 1 + (hash without the low *depth* bits) mod 31.
- New entries go to the start of their chain. Notes also updates sequence number and time when a note
  is changed.
- A full leaf page is split by the next hash bit. If its depth already equals that of the head, the
  directory is doubled first.
- A table says where the pages are (RRV ID `0x106` in all test files): `1B 00`, size +2, count +0x10B,
  capacity +0x10F, from +0x113 on 12 bytes per page. If it becomes too small, it moves.
- Databases with attachments have another index of this kind with keys of 4 instead of 16 bytes
  (head +4).
- Profile documents, and notes of the class form with settings (without a title, seen in `names.nsf`), always have the bit
  `0x80000000` like deleted notes. If a profile document is not in the index, Notes reads it but cannot save it.
- A second index of this kind (`AF 2F`, head `04 EE`) has names as keys. Notes adds the name of the user who opens
  the database, so **every database opened in Notes contains a name**, even an empty one. It also holds names and aliases
  of forms, views, folders and agents, in lower case and for hidden elements without the brackets, each with note ID,
  originator ID, `$Flags` and language. Notes uses it to find elements by name; `nfixup` and `ncompact` build it anew.
- Notes also does so when it opens a database whose index has no valid signature in its head, and releases the old pages.
  With `FFFFFFFF` as the ID at `0x1B8` it creates and fills an index too, with 0 it creates one without the elements.

## Note header and items

- Modern note record: header, item table, summary values, 4 bytes per response document,
  non-summary values if any, and at most 11 unused bytes. If non-summary values are in the record,
  68 more zero bytes follow, and `non_summary_data_identifier` is an offset within the record.
- Last byte of an item descriptor: sequence number of the note when the item was last changed. The byte
  before it numbers items of the same name.
- Summary items whose type is that of the name table have no type word (flag `0008`); with a different
  type it is at the start of the value.
- If a text or list entry consists of a single line break only, Notes stores `0A`. It reads a single
  `00` there as empty.
- Note signature `04 00`. `size` +2, `rrv_identifier` +6, `note_class` +40, `number_of_note_items` +50,
  `non_summary_data_identifier` +56, `non_summary_data_size` +60. Modern notes can have a compact header
  of 64 bytes (only up to +64) or the full header of 100 bytes; ODS 20 uses 84 bytes. The declared
  `size` decides which header it is, not the slot length (slots can contain padding).
- Times in the header: last change +42, last access +64, and +72 when the note came into this file. The creation is not
  there: Notes takes it from the field `$Created`, or else from the second half of the universal ID.
- Status +38 (`u16`): `0x0001` deleted, `0x0010` shortened, `0x0040` in no view, `0x8000` in the trash.
  When Notes shortens a document, it leaves out attachments and large rich text, and the field `$DocBytesTruncated` has the
  missing size. Notes sets `0x0020` when it saves a changed document: the sequence numbers of the items are valid. If it is
  missing in a document that was changed before, Notes gives all items the previous sequence number at the next change.
  `0x0400` means that the last change added and removed no item.
- `$UpdatedBy` (text list, item flag `0x0040`) has the names of the users who saved the note, oldest first. Notes compares
  only the last entry, with upper and lower case, and adds the name if it differs. The same name can therefore occur
  several times. `$Revisions` is missing in a new document. Each change adds the time of the change before it; a single
  time has the type `0x0400`, several have `0x0401`. Notes keeps the last 499 times and puts both fields behind all
  others.
- The database properties that limit these entries are the numbers `$UpdatedByLimit` and `$RevisionsLimit` in the icon
  note; 0 means no limit. Notes drops the oldest entries, names only when it adds one.
- Profile documents have the field `$Name` with `$profile_`, the length of the name in bytes as three digits, the name,
  `_` and the user, in lower case: `$profile_004prof_cn=anna berg/o=acme`. Notes adds `$NoPurge` with a space and
  `$ConflictAction` with `2`. The status is `0x1240` and the kind in the log of changes has `0x0408` in addition. The index
  of names has them with note ID and time of the version; the list of documents does not have them.
- A descriptor (8 bytes): `name_id: u16`, `type_flags: u16`, `value_size: u16`, then the two bytes
  described above. The flag bits: `ITEM_SEAL=0x0002`, `ITEM_SUMMARY=0x0004`,
  `ITEM_NO_TYPE_WORD=0x0008`, `ITEM_PLACEHOLDER=0x0100`.
- Users and groups in an item: `0x0040` names, with `0x0400` in addition those who may read, with `0x0020` those who may change
  the document. Items from DXL and older ones can have the last two without `0x0040`.
- **Important:** `ITEM_SUMMARY` alone does not say where a value is. The actual inline area ends at
  `non_summary_data_identifier` if that is a **relative position within the record**; the non-summary
  bytes then follow there. If the identifier is a **page number** instead and points to an object
  (`10 00`, size, matching RRV ID, 68-byte header), the bytes come from its payload from +68 on. A small
  page number can look like a position in a long note; the object with the matching RRV ID decides. The
  payload can be longer than the values (68 unused bytes after small notes were encrypted); then the
  flags count if they explain the record. The parser derives the inline total from the record or the
  object size and finds the assignment with the fewest flag conflicts by subset sum.
- Such deviations occur: inline values without the flag (`Form` with flags 0, `$UpdatedBy` with 0x40), a
  flagged sealed `Body` item in the non-summary object, and an outdated item count in the header (26
  instead of 21 descriptors). The usable number of descriptors is therefore determined by layout fit and
  plausible types; after an outdated count, value bytes can follow directly.
- The record window is `max(declared note size, slot length)`, limited by the file size. A slot can be
  smaller than the declared note while the last value bytes are in the bucket's padding.
- **Nibble layer of the buckets:** in every 512-byte block of a summary bucket (except the header block)
  the byte at offset `0x42` is altered: its low four bits are the key nibble of the whole bucket, its high
  four bits keep the original value. The original low nibbles are packed two per byte, in reverse block
  order, at the end of the bucket (last `ceil(blocks/2)` bytes, covered by `footer_size`).
  `descramble_bucket_nibbles` restores them in the private `Vec<u8>` copy held by `Database`. A
  wrong key nibble makes Notes report "Bucket is corrupt".
- Text lists: `u16 count`, `count × u16` lengths, then the entries without separators. A value is only
  accepted as a list if the lengths fill it exactly. Numbers are little-endian IEEE 754 `f64`; a TIMEDATE
  is two `u32` (centiseconds since midnight UTC; the low 24 bits are the Julian day number, the rest time
  zone and DST bits).
- Date values (`0x0400`): a date only has `FFFFFFFF` as its first word and a top byte of 0. A time only has
  `FFFFFFFF` as its second word and counts without a time zone. Empty is eight bytes of `FF`. In design
  elements, eight zero bytes occur as well.
- Time zone in the top byte: bits 0–3 hours, 4–5 quarter hours, 6 east, 7 zone with daylight saving time.
  Bit 7 is also set in winter; the hours always give standard time. It does not change the moment.
- Before 14 September 1752 Notes counts in the Julian calendar.
- Date lists and ranges (`0x0401`): `u16` number of single values, `u16` number of ranges, then all single
  values of 8 bytes, followed by the ranges of 16 bytes.
- **Short non-summary values** are in the record, behind the response IDs. In small records this happened
  up to 408 bytes and no longer from 448 on, in records of about 20 KB up to 2,940 bytes.
  `non_summary_data_identifier` is then their position, the size only counts the values, and flag `0x2000`
  at +38 is set. Without this flag the note counts as damaged.
- **Non-summary object** with pages of its own: starts on any page. 68-byte header: `10 00`, size `u32`
  (+2, again at +46), RRV ID (+6), originator ID of the note (+10, 28 bytes), modification time (+38),
  checksum (+58), copy of the two bytes at +84 of the note header (+62, usually 2). All non-summary values
  follow in the order of the descriptors, without gaps.
- Checksum of the object: XOR of all `u32` of the values. Each value starts with a new word and is padded
  with zeros.
- If only summary values change, the object stays where it is; sequence number and times in its header are
  updated. Otherwise Notes creates a new one and releases the old one.
- Long HTML values (`0x0015`) are spread over several items of the same name; the first starts with 76 zero
  bytes, the last ends with one.

### Design notes

Forms, views and other design elements are notes like documents, with these differences:

- The ID comes from the range of the objects (`0x18` and `0x1C` in the file header), and the note is not in
  `data_note_identifier_table`. The log of changed notes has kind `10` for a new one and `12` for a changed one.
- The note class has the bit `0x8000` for the default element of its class. What counts is the file header: from `0x14C`, it has the note ID of the default
  element of each class (`u32`), at the number of the bit of the class minus 1: at `0x150` for forms and `0x154` for views. When another form becomes the default one, Notes changes the header and sets the bit
  there, but the former one keeps its bit. If Notes saves the former one later, this bit makes it the default form again. NSF-Lens therefore clears it.
- `$TITLE` holds the title and, after `|`, the aliases. `$Flags` says what the element is; `F` marks a folder, `U` a
  subform, `s` and `h` script libraries among the elements of class filter.
- `$Flags` also says what a refresh of the design does: with `P`, the element stays as it is; `r` gives its copies a `P` as well. Help documents stay
  unless they have an `R`. In views, `Y` is the last letter. `$Class` is the name of the template that the element comes from, and `$Comment` its comment.
- `$FormUsers` lists who may create documents with a form. `$Readers` lists who may read the documents created with a form, or who may use a view
  or an agent. Both are a text or a list of texts with full names (`CN=…`); without the item, it is everybody.
- `$FormatNote` and other values of type 4 refer to notes by universal ID: `u16` count, then 16 bytes each.
- Items of type 3 that are not files refer to objects with a type of their own: `$Collection` and `$ViewContainer`
  ([index of a view](#index-of-a-view)), `$FolderObject` (type 9) and `$FolderIDTable` (type 10). A folder that Notes creates
  gets the last two with its first document.

- `$LANGUAGE` has the language of an element, as a text such as `en` with the item flags `0x0005` or `0x000D`. Elements of one kind can have the same name if their languages
  are different; Notes does not distinguish `de` and `DE`. It stores any code as it is, also `xx`. DXL has it as `language` of the element. The setting for multilingual
  databases does not matter for this. The About and Using documents can have a language, but are there only once. In the note with the icon, `$LANGUAGE` has other item flags, and is a list in some databases.

Agents are notes of the class filter with `f` in `$Flags`. Outlines have an `m`, the database script a `t`; there is one
script per database and language.

- `$AssistFlags` has an `E` if the agent is switched on. `$AssistVersion` is the time of the last change in the designer.
- `$AssistRunInfo` refers to an object of type 8 with data of the last run, including its log: 131 bytes if the agent never
  ran, which are a header of 115 bytes and 16 bytes with a 1 at +4. Without the object, an agent runs, but Notes then reports
  an invalid structure of the database. In older agents, `$LeftToDo` refers to an object of type 3 with a table of the documents already processed.
- When Notes runs an agent, it can create notes of the same class with `X` in `$Flags`. They hold data and are not design.
- Agents imported as DXL have an item whose name ends with a zero byte (`$AssistAction_Ex`). Notes copies it like that.

When Notes copies a design element, version, signature and values stay the same. Only the note flags `0x4204` remain;
compressed values are unpacked. In a replica the universal ID stays; elsewhere its first 8 bytes become the database ID
(`0x0A`), also in values of type 4. A database that Notes creates from a template has the universal IDs of the template.

When Notes refreshes the design from a template, an element with the same universal ID is changed in its place: IDs,
time +72 and objects of its own such as `$Collection` stay, the sequence number goes up by 1, and the note flag
`0x0002` is set. Elements with `P` in `$Flags` are left alone, and so are agents with the same `$AssistVersion`, even
if other items differ. A copied or replaced agent gets the objects of its source. For elements with another universal
ID, see the [knowledge gaps](knowledge-gaps.md#seen-but-not-explained). If forms, pages and subforms are there in several languages, the database has the
same names and languages as the template afterwards.

### Source in design notes

**Events** of forms, subforms, pages, views and the database are items of their own. Formulas have the type formula, and LotusScript is text:

| Element | Items |
|---|---|
| form, subform, page | `$WINDOWTITLE`, `$AppHelpFormula`, `$HTMLHeadTag`, `$HTMLBodyTag`, `$WEBQueryOpen`, `$WEBQuerySave`; `$$FormAction` with 0 query open, 1 post open, 2 query close, 3 and 4 query and post mode change, 5 post recalc, 6 query save, 7 post save, 8 post send, 9 query recalc, A query send, C load, D unload, E submit; `$Script` (globals), `$$FormScript`, `$$` and the name of a field |
| view, folder | `$FormFormula`, `$AppHelpFormula`; `$ViewAction` with 0 query open, 1 post open, 2 region double click, 3 query open document, 4 query recalc, 5 query add to folder, 6 and 7 query and post paste, 8 and 9 query and post drag and drop, A query close, B and C query and post resize of an entry; `$ViewGlobalScript`, `$ViewScript` |
| database script | `$DBAction` with 0 query open, 1 post open, 2 post document delete, 3 query close, 4 query document delete, 5 query document undelete, 6 and 7 query and post drag and drop, 8 and 9 query and post drop to archive; `$DBScript` |

The formulas of a database script must have the item flag for signing. Without it, Notes says that the document was modified or corrupted since it was signed when it opens the
database, although the signature itself is valid for `NSFNoteVerifySignature`.

The text of a new form ends with a paragraph of its own; if nothing is in it, Notes shows it as an empty line, also where the form is used as a subform.

`$Flags` tells the elements of the class form apart: `#` frameset, `W` page, `i` image, `=` style sheet, `@` applet, `y`
shared actions, `K` XPage, `;` custom control, `[` Java source, `` ` `` theme, `g` another file, `:` and `|` files of composite applications, `U`
subform, none of them a form.

**Framesets** have rich text in `$FrameSet`: the record `EF FF` with the version 2 and the number of records that follow, then
for each area either a frameset or a frame. All offsets are behind signature and length.

- The body of `EF FF` has 20 bytes: `u16` version, `u16` number of records.
- `F0 FF` frameset: `u32` flags (1 border, 4 its width, 8 spacing, `0x40` color of the border), `u16` 1 at 4, `u16` width of the border at
  10, `u16` spacing at 14, `u16` number of rows at 30 and of columns at 32, color of the border at 38. From 46 on, two
  `u16` for each row and then for each column: 1 pixels, 2 percent, 3 relative, and the value. The areas follow row by row.
  Notes stops with an error if there are several rows and several columns in one frameset.
- `F1 FF` frame: `u32` flags (1 border, 2 margin width, 4 margin height, 8 color of the border, `0x10` scroll bars, `0x20`
  caption, `0x40` arrows, `0x80` opens to a percentage, `0x100` gets the focus), `u16` flags at 4, 3D border at 6, fixed size
  at 7, `u16` scroll bars at 8 (1 always, 2 never, 3 if necessary), `u16` margins at 10 and 12, `u16` length of the name at
  18 and of the target frame at 22, color of the border at 24. From 32 on: name, target, and what the second flags say:
  - `0x2000`: `u16` length, formula of the caption, `u16` side (top, bottom, left, right), `u16` 2 = centered, `u16` size when
    open
  - `0x4000`: color of the background, FONTID and color of the text
  - `0x1000`: `u16` length and name of the font
- `F6 FF` behind a frame has its contents: `u32` flags (1 formula, 2 with IDs, `0x80` a database that each user has), `u16` 1
  address, 2 IDs, 3 name, at 6 `u16` 2 view, 3 form, 5 database, 6 frameset, 7 page, 8 or 19 image, 20 folder, at 8 the
  length of the name, at 10 and 12 those of server and file, from 22 on server and file. With the flag `0x100`, `0x80000000` means no
  action bar, `0x40000000` no header and `0x10000000` a simple appearance. Then an address, or the replica ID
  (0 for the same database; with the flag, `0x0E00` mail file, `0x0E01` address book, `0x0E02` subscriptions) and the name,
  or replica ID and the universal IDs of view and document.

**Outlines** have their entries in one or more items `$SiteMapList` of the type `0x001A`; with `0x000A`, Notes reports a wrong length. The first has a header: byte 1, version
(0 to 6), at 4 `u16` number of items, at 6 of entries, at 8 `u16` 72, the size of an entry without its parts; from 74 on a
`u16` for each item with the number of its entries. Further items can be empty. An entry has 72 bytes, then its parts:

- `u16` 72, `u16` length of all parts, `u32` flags at 4 (1 opens something of the same database, 2 hidden in Notes, 4 private,
  `0x10` hidden on the web, `0x20` with a hide formula, `0x100` with entries below it, `0x200` keeps the focus, `0x400` without
  image, `0x800` with a fixed text, `0x1000` right to left), `u32` number at 8, `u16` level at 14.
- The `u16` lengths of the parts are at 16 label, 18 popup, 20 contents, 22 document of a bookmark, 24 image, 28 target
  frame, 32 hide formula, 36 alias, 56 and 58 toolbar. The parts are in the order 16, 20, 24, 28, 32, 36, 56, 58, 18, 22.
- `i16` kind at 38: 0 none, 1 address, 2 IDs, 3 name, 5 action, -3 other folders, -4 other views, less than that something of
  Notes itself. `u16` kind of the element at 40.
- A part begins with its type: `0x0500` text up to a zero byte, `0x0600` formula, 1 a record `F6 FF` as in framesets. An
  action has the kind 5 there, and its formula at 22. Behind the formula for a name can be one for the kind of the element;
  the length counts both.

**LotusScript** is text in `$ScriptLib`, `$DBScript`, `$Script` (globals of a form), `$$FormScript`, `$$` with the name of a
field, `$ViewGlobalScript` and `$ViewScript`. Long scripts are spread over several items. A line such as
`'++LotusScript Development Environment:2:5:(Options):0:74` begins each part: kind (1 function, 2 sub, 3 property get, 4 property
set, 5 other), name (`P Get` for a property), line of the cursor, flags (`0x01` hidden, `0x02` always
there, `0x04` event, `0x08` has contents, `0x40` options, `0x80` not to be edited). The parts are `(Options)`, `(Forward)`,
`(Declarations)` and then the procedures. `(Forward)` has declarations that Designer makes itself: `Declare` and the first line
of each class and procedure. The text ends with a zero byte, and an item has up to 61,310 bytes. Items with `_O` at the end hold the compiled script,
and `$SCRIPTOBJ_n` those of buttons, hotspots and actions. In shared actions, `n` is the place of the action, from 0, and not its fixed number.

The script of a form, view, field, button or database has a hidden procedure `BindEvents`, with a line such as
`On Event Click From Source Call Click` for each procedure of an event. It is not among the declarations of `(Forward)`.

**JavaScript libraries** are in `$JavaScriptLibrary` or `$ServerJavaScriptLibrary` as an event of kind 22 (see below). The text
ends with a zero byte. Its lines end with `0D 0A`, those of libraries of older versions with `0D` alone, as in events. The `$Flags` are
`h534Q` for the browser and `.5834Q` for the server. The DXL export of Notes shows a library for the server only as raw data. The records that follow (`DC FF`) have up to 20,000 bytes each: `F9 FF`, `u16` length, `u16` 20,000, 8
zero bytes, text. If a line break (`0D 0A`) is divided between two records, Notes reads two line breaks.

**Agents:** `$AssistInfo` has 102 bytes:

| Offset | Contents |
|---|---|
| 0 | `u16` 1, or 2 if there is `$OnBehalfOf` |
| 2 | `u16` what starts the agent: 1 schedule, 2 after new mail, 3 pasted documents, 4 user, 5 new or changed documents, 6 before new mail, 8 start of the server |
| 4 | `u16` documents: 1 all, 2 new, 3 new and changed, 4 selected, 5 all in the view, 6 unread in the view, 8 none; 0 if the trigger says it (2, 3, 5; in Designer also 6) |
| 6 | `u16` interval: 0 never, 1 minutes, 2 day, 3 week, 4 month |
| 8 | `u16` number of minutes; 1 for the others |
| 10 | `u32` local time in hundredths of a second: when it runs, or for minutes from when on |
| 14 | `u32` for minutes until when (8,640,000 = all day), for a week the day (1 = Sunday), for a month the day; not used for a day |
| 18, 26 | first and last day, as times without a time of day, or zeros |
| 34 | `u32` `0x01` not in the menu, `0x02` not on weekends, `0x04` store highlights, `0x10` choose the server when the agent is switched on |

After the settings of an agent for changed documents were open in Designer, its interval is 1 with 0 minutes.

| Item | Contents |
|---|---|
| `$AssistTrigger` | the number of the trigger as a text |
| `$MachineName` | the server, `*` for any, or the user in whose client the agent runs |
| `$AssistFlags` | `E` switched on, `H` in the list of agents and not in the menu, `s` or `u` with the rights of the signer or of the web user, `T` in a thread of its own, `R` remote debugging, `P` private |
| `$Flags` | `S` for the triggers 1, 2, 5, 6 and 8, `I` for 3; `q` in the menu of the search bar, `u` web user. The import from DXL leaves out `S` for 2 and 6, and `I` |
| `$FlagsExt` | `a` can be switched on by users, `F` profile |
| `$Restricted` | number: 0 may do restricted operations, 1 may not (also without the item), 2 full administration rights |
| `$PublicAccess` | text `1` |
| `$OnBehalfOf` | name |
| `$AssistType` | number: `0xFF00` and more is the kind of the first action as below, such as 65,413 for LotusScript. For simple actions, the import from DXL writes −1, for a formula 65,426 |

Notes does not change `$AssistVersion` when an agent is switched on or off. A private agent is a note of the class `0x1200`, and has `V` in `$Flags`.

`$AssistQuery` has the conditions for the documents, after the record `81 06` with four zeros:

| Record | Contents after the header |
|---|---|
| `82 FF` | words: `u32` 4 all, 8 any, `0x20` a text such as ` OR `; ten `u32` lengths, texts. Up to eight are used |
| `83 FF` | field: `u32` 0 text, 1 date, 2 author; `u16` type (`0x0500`, for dates `0x0400`), `u16` comparison (1 after, 2 before, 3 not on, 4 between, 5 not between, 6 on, 7 contains, 8 in the last, 9 in the next, 10 before the last, 11 after the next … days, 12 does not contain), two times, two `f64` with the number of days in the first one, `u16` lengths of name and value, both texts. The names are `_CreationDate`, `_RevisionDate` and `$UpdatedBy` for dates and authors |
| `87 FF` | like a form: as `89 FF` in the actions below |
| `88 FF` | in a folder: `u32` 0, `u16` length, name |
| `89 FF` | with a form: `u32` 0, `u16` number, `u16` length of each name, names |

`$AssistAction_Ex` has the compiled LotusScript, or only `81 02`. The DXL import of Notes 14.5 adds a zero byte to
this name in agents with a formula, and then no signature of the agent is valid. `$AssistAction` consists of records, `81 02`
first:

| Record | Contents after the header |
|---|---|
| `84 FF` | `u32` 0 = changes documents, 1 = selects, 2 = creates; `u16` length, compiled formula |
| `85 FF` | `u32` flags, `u32` length, LotusScript; in `$AssistAction_Ex` its [compiled form](#compiled-lotusscript) |
| `82 FF` | `u32` 1 = replace, 2 = append; `u16` lengths of field name and value, both texts |
| `87 FF` | copy to a database: `u32` 0, `u16` lengths of server and file, both texts |
| `8C FF`, `8D FF`, `8E FF`, `90 FF` | move to, copy to, remove from a folder, run an agent: `u32` 0, `u16` length, `u16` 0, name |
| `88 06`, `8A 06`, `8B 06`, `91 06` | delete, mark as read, mark as unread, send the document |
| `83 FF` | reply: `u32` flags (1 to all, 2 with the document, 8 not to mail from agents, `0x10` once per person), `u16` length, text |
| `86 FF` | send a mail: `u32` flags (1 with the document, 2 with a link; 8, `0x10`, `0x20`, `0x40`: to, cc, bcc, subject are formulas), five `u16` lengths, then to, cc, bcc, subject and text |
| `8F FF` | send an overview: `u32` flags (1 with a summary, 2 wait for a number of documents, 8 to `0x40` as above), `u32` this number, `u32` length of the view name, five lengths as above, view name, the five texts |
| `89 FF` | change fields by form: `u32` 0, `u16` number of fields, `u16` length of the form name; for each field `u16` size with these two bytes, `u16` 1, `u16` lengths of name and value, `u32` 0, name, value as a text list with its type, filled up to an even size; then the form name |
| `93 FF` | Java; the source is in attached files |

The five texts of a mail end with a zero byte and have an even length; in agents of Designer, the byte that fills them up can be `FF`. Designer ends the
lines of a text with `0D 0A` and shows nothing for a single `0A`. The import from DXL writes `0A`, or a zero byte for `<break/>`. In the value of
`82 FF`, `0A` separates lines, and after a zero byte Notes puts wrong characters into the field.

**Files:** `$FileData` has a header `61 00` (`u16` length of the file extension, `u32` size, `u32` number of segments, 8
zeros and the extension, which most files leave out) and segments `60 00` (`u16` size of the data, `u16` the same as an even
number, 8 zeros, data). A segment has up to 10,240 bytes, an item two segments. An empty file has one empty segment. The
length of the header counts the byte that fills up the extension, that of a segment does not count the one after the data.
`$FileSize` is the size as a number, `$FileModDT` a time.
`$FileNames` has the name, the title can have the path. The properties of a custom control are in `$ConfigData` in the same
way. Compiled classes are in `$ClassData0`, `$ClassData1` and so on; `$ClassIndexItem` lists their paths in this order,
as a text if there is only one, and `$ClassSize0` and so on are their sizes. An XPage or a custom control has two classes,
`xsp/Name` and `xsp/Name$NamePage`. The texts of an XPage in other languages are elements of the same kind, such as
`home.properties` (the language of the page) and `home_de.properties`, with the same flags but without classes. Each line has the path
to a property and its text, as in `buttonSave/@value=Save` or `/xp\:view[1]/@pageTitle=Home`, in Latin-1 with `\uXXXX`. The page
only uses what was compiled into its class from these files. The file `AppProperties/xspdesign.properties` says whether this is switched on. Images are in `$ImageData` nearly as in [rich text](#pictures):
the length of a segment does not count the byte that fills it up. `$ImagesWide` and `$ImagesHigh` tell how many states a
picture has next to each other. With the flag `v`, `$ImageData0000`, `$ImageData0001` and so on have them one by one for
browsers.

### Forms, subforms and pages

Their properties are in `$Info`, 24 bytes and the name of a field:

| Offset | Contents |
|---|---|
| 0 | `86`, then the length of all as a byte |
| 2 | `u16` number of the color of the background for old versions |
| 4 | `0x01` inherits values, `0x02` mail dialog on closing, `0x04` response to response, `0x08` response, `0x10` automatic refresh, `0x20` is stored in documents; `0x80` was always set |
| 5 | when something is launched: `0x01` creating, `0x02` editing, `0x04` reading; `0x20` hides the image in the background with 16 colors; `0x40` new versions become responses, `0x80` prior versions become responses |
| 8 | the lowest three bits: 1 link to the selected document, 3 its contents, 7 its contents collapsed; `0x08` opens in edit mode; `0x10` shows the document of a link below, `0x30` the parent; `0x40` versions only by the menu; `0x80` new versions become siblings |
| 9 | `0x01` anonymous, `0x08` no field exchange, `0x80` Designer hides the image in the background |
| 10 | `u16` length of the name of the field that gets the selected document; the name is at 24 |
| 12 | `u16` number of the color of the background, `u16` flags (1 exact color, 4 none, 8 color of the system), red, green, blue |
| 20 | `0x01` the header area is as high as its contents, `0x02` no focus on opening, `0x04` signs documents, `0x08` no focus with F6, `0x10` renders HTML in Notes, `0x20` fields are not in the index, `0x40` automatic saving, `0x80` theme of the operating system |
| 21 | `0x01` no theme of the operating system |

Others are in items of their own:

- `$Flags`: `C` not in the menu, `H` only in the dialog "Other", `D` not in the search builder; `A` a subform for the dialog for inserting, `N` for the one
  for new forms; `?` "Include in Print"; hidden on the web `w`, in Notes `n`, on mobile devices `1`
- `$WebFlags`: `H` treat as HTML, `F` HTML for all fields
- `$ConflictAction`: `1` merge, `2` do not create conflicts, `3` both. Without it, conflicts are created.
- `$PublicAccess`, `$NoBackgroundOverride`: `1`
- `$KeepPrivate`: `1` no printing, forwarding and copying, `2` the same, but sending again is possible. Notes copies it into documents when they are saved
- `$BackgroundR5`: the image in the background; the same records as for images in texts, between `DD 06` and `DE 06` with `01 00 99 00`. `$BackgroundRepeat`: `1` once, `2` vertically, `3` horizontally, `5` size to fit, `6` centered, none tiled
- `$HTMLCode`: colors of links in the record `77 FF`, 38 bytes. From 4 on, `u16` flags, red, green, blue and an unused byte for unvisited, active
  and visited links
- `$FrameInfo`: a text list with the names of a frameset and its frame
- `$AUTOLAUNCH`: the record `BF FF`. From 4 on, each as `u32`: what is launched (1 new object of an OLE class, 2 first OLE object, 4 first document
  link, 8 first attachment, `0x10` URL); when the document is hidden and when it launches (bits as in `$Info` at 5; `0x20` at closing after
  reading); flags for OLE; the field for the object. Then 8 bytes, the `u16` length of the name of a field, the ID of the OLE class and the name.
- `$Header`, `$Footer`: what is printed above and below each page, in the record `8E FF`: name of the typeface from 5 to 36, font at 37 (typeface,
  attributes, color, size), `u16` length of the text at 41, and the text. Behind the name of the typeface, there can be the rest of an older one.
- `$HFFlags`: `1` no header and footer on the first page

A form can have a header area that stays when people scroll. Then `$Body` has two parts, each between the records `E6 FF` (46 bytes) and
`E7 FF` (42 bytes) with its number (`u16`, at 8 and at 4): 1 the header, 2 all others. At 4 of `E6 FF`, there is `1`; the other bytes are 0.
Nothing is between the parts or behind the second one. A header never ends with a table: an empty paragraph follows. `$HeaderArea` is the
number of paragraphs `81` in the header that are not in tables; a subform counts with its own ones.

`$RegionFrameset` has the height and borders, as a frameset with the records `EF FF`, `F0 FF`, and `F1 FF` and `F6 FF` for each of the frames
`HeaderRegion` and `BodyRegion`. The places count from the beginning of the record:

| Record | Offset | Contents |
|---|---|---|
| `F0 FF` | 8 | `1` border in 3D |
| `F0 FF` | 14, 16 | width of the border in pixels |
| `F0 FF` | 50 | unit of the height: 1 pixels, 2 percent |
| `F0 FF` | 52 | height |
| `F1 FF` | 10 | `1` border in 3D |
| `F1 FF` | 11 | `1` people cannot move the border |
| `F1 FF` | 12 | scroll bars: 1 yes, 2 no, 3 if needed |
| `F1 FF` | 28 | color of the border: `1`, then red, green, blue |

If the area is as high as its contents (`$Info` at 20), the height stays stored.

### Fields of forms

They are records `8A FF` in `$Body`:

| Offset | Contents |
|---|---|
| 0 | `u16` flags: `0x0001` authors, `0x0002` can be edited, `0x0004` names, `0x0008` is stored, `0x0010` readers, `0x0100` computed, `0x0200` choices, `0x0800` refers to a shared field |
| 2 | `u16` type as in the table of field names; the lowest bit allows several values, except for rich text |
| 4 | `u16` separators of several values: `0x3000` by default, 0 for text, names and readers that are not editable, and for rich text. For entering: `1` space, `2` comma, `4` semicolon, `8` new line, `10` blank line. For showing, in the highest four bits: 1 to 5 in this order |
| 6 | format of numbers: decimals, kind, and `u16` flags, as in columns |
| 10 | format of dates, as in columns |
| 14 | font: typeface, attributes, color, size |
| 18, 20, 24 | `u16` lengths of the formulas for default value, input translation and validation |
| 22 | `u16` tab order |
| 26, 28, 30 | `u16` lengths of name, description and choices |
| 32 | these six in this order; the choices are a text list, or `u16` 0 and a formula |

A new field with text or numbers has 76 zeros in `FE FF`. In front of these records is `DD 06` and after them `DE 06`, both with
`00 00 8A FF`; for a text with other colors it is the same with `00 00 85 FF`, and the colors are records `D2 08` after the
text. Each paragraph begins with `81 02`, the definition of its style if it is the first with it, and `83 04` with the number of the style.

Further flags at 0: `0x0400` only for editors, `0x1000` signed, `0x2000` encrypted, `0x4000` check boxes, `0x8000` radio buttons, both of them for new
values. Rich text that is stored as MIME has the type `0x0019`. Authors with several values have the type `0x0501` and flag 1.

The records of a field are always between `DD 06` and `DE 06`, both with `00 00 F7 FF` if it has a control of its own. Between them are, in this
order and only if needed:

| Record | Contents |
|---|---|
| `F7 FF` | the control: `u32` style (1 several lines), +4 `u16` flags (`20` percent, `100` aligned with the text), +6 width and +8 height in 1/1440 inch, +18 percent |
| `FE FF` | the longer formats, 76 bytes and texts: up to 42 those for numbers, 43 to 67 those for dates, as in columns; +68 `1` if the `u16` at +70 is the width in characters |
| `B0 FF` | more flags, see below. Notes only shows a hint and a control if it is there |
| `8A FF` | the field |
| `F9 FF`, `DC FF` and `66 FF`, `65 FF` | JavaScript events in browsers and in the client |
| `7A FF` | for HTML: five `u16` lengths of ID, class, style, title and other attributes, from +22 on the texts |
| `5F FF` | [languages of the events](#languages-of-events) |
| `E9 FF` | the hint: `u16` length, `u16` flags, from +10 on the text. With flag 1 it is the help of a field of the type rich text lite |
| `D2 08` | the exact color of the font, then with a control that of its background. Flags 9 are the color of the system |

`B0 FF` has 16 bytes, then the texts of a database and a view, and a formula for HTML attributes. The flags are hexadecimal:

| Offset | Meaning |
|---|---|
| 0 | `u32`: `1'0000` names while typing, `2'0000` refresh on change, `4'0000` no button, `8'0000` calculated after validation, `10'0000` initial focus, `4000'0000` combo box, `8000'0000` list box; bits 25 to 27 number of columns minus 1; bits 28 and 29 the border |
| 4 | `u32`: 1 refresh choices, 2 formula for HTML attributes, 4 no brackets, `10` tab leaves the field, `20` password, `40` applet in browsers, `80` has a control, `100` fields as values, `200` grows, `400` exiting on change, `800` time zone, `4000` as high as the font, `1'0040` own control in browsers, `8'0000` rich text lite, `10'0000` color, `80'0000` names on refresh, `200'0000` online status |
| 8 | `u16` where values are chosen from: 1 address book, 2 access control list, 3 a view |
| 10, 12, 14 | `u16` lengths of the names of database and view, and the number of the column |

A combo box or list box with choices needs a control. Without `F7 FF` and the flag `80`, Notes shows it as check boxes, those of a combo box without the chosen
value. Designer always stores both, at first with 1440 × 360; all 309 in `mail145.ntf` and `doclbm7.ntf` have them. A color field and a
time zone field need them as well, otherwise Notes shows plain text without a choice. All 306 color fields in `mail145.ntf`, `mailbox.ntf` and
`notebook145.ntf` and all 24 time zone fields in `mail145.ntf` have them, most color fields with 1440 × 288 and style 1.

With a control, border 0 is a single line, 1 is inset and 2 is none. Choices without one have an inset border for 0 and a single line for 1. A combo box
always has an inset border, unless `40'0000` (single line) or `20'0000` (none) is there at +4.

`F7 FF` has 32 bytes behind its head, and a field with it is never the first thing in its paragraph: if nothing else is in front of it, there is an
empty text `85 FF`, also behind a shared formula `BC 06` or a border `FC FF` of the paragraph. Its font can be another one than that of the field. This is so for all 3,635 such fields in 40 templates and demos, most of them in cells of tables. Without that
text, Notes does not open a form with such a field in a cell; outside of tables it does, and also if the record has 30 bytes. Fields without `F7 FF` can be the first ones.

If a field gets another type, these records can keep parts of the old one, which Notes ignores.

Each cell of a table begins with a paragraph of its own. The definitions of a style, `82 FF` and `BB FF`, are only there once, between `81 02` and `83 04`
of any paragraph. `BC 06` comes after the `83 04` of the first paragraph with its style. If this paragraph is removed, all of them have to move to another one.

A form can have a copy of a shared field, or only its name (type 0). Notes calculates with the shared field in both cases: another
default value in the copy has no effect. In a reference with only the name, all other values of the field record are 0 except for the flag `0x0800`, and a record `FE FF`
with 80 zero bytes follows. `$Fields` of the form does not list it.

A shared field is a note of the class field with `$TITLE`, `$Info`, `$Flags` (empty), `$Fields` with its name, and `$Body` with the field in a single paragraph.

Designer also stores an item for each stored field, with its name and type but without a value; the import from DXL does not. LotusScript
of a field is in `$$<field>`.

`$Fields` lists the names of the fields. A single name can be a text instead of a list. Designer leaves out those for display and writes the last one of the form first; the
import from DXL writes all, in the order of the form. Names of fields that no document has are not in the table of field names.

A computed field that is not stored is one for display. One without the flag for "computed" that cannot be edited is
computed when the document is composed. In front of a field, `FE FF` has more about it: the `u16` at 74, 41 and 72 are the lengths of
formulas for the label of a group, the online name and "input enabled", which are at the end in this order. `B0 FF`
has a formula with HTML attributes at 20.

**Formulas in other records** of `$Body`, `$V5ACTIONS` and `$HTMLCode`:

| Record | Contents after the header |
|---|---|
| `BB FF` | hides paragraphs: `u16` number of the style, formula at 10 |
| `A9 FF`, `AD FF` | buttons and hotspots: `u16` type, `u32` flags (`0x10` formula, `0x80` simple actions as in `BE FF`, in `AD FF`, `0x100` LotusScript, `0x20'0000` JavaScript that follows in records of its own, `0x10000` signed), `u16` length, code at 8, `u16` length of the signature and the signature |
| `7E FF` | computed subform of older versions: the same |
| `BE FF` | action: `u16` type at 2 (1 formula, 2 LotusScript, 3 simple actions: `10 00`, then the same as in [`$AssistAction`](#source-in-design-notes), 4 and 5 commands of Notes, 7 JavaScript that follows), `u16` lengths of title and hide formula at 10 and 12, title at 18, code on an even position, hide formula at the end |
| `5E FF` | more about an action: `u16` 1 = checkbox, 2 = separator at 4, `u16` lengths at 6, 8 and 10 for value, label and label of the menu above; formulas from 24 |
| `F6 FF`, `71 FF`, `78 FF` | resource: `u16` 1 = formula, `u16` kind at 4, `u16` length at 8; formula at 22 for an address, else at 30 |
| `F2 FF` | target frame: `u16` length, `u16` 1 = formula, name or formula at 8 |
| `71 FF` with kind 2 or 0x16 at 6 | link to an embedded view or outline: `u16` length of the name with a zero at 8, name at 30. `AD FF` with the type 27 follows, with the name or the formula for it |
| `EA FF` | place of an embedded element, 58 bytes: `u16` flags at 2 (1 = width in percent, 8 = without scrollbars, `0x80` = as high as the window, `0x200` = horizontal, `0x1000` and `0x8000` = as wide and as high as the contents, `0x2000` and `0x4000` = fixed width and height), `u16` more flags at 4 (1 = width in characters, 4 = thin scrollbars), `u16` width at 6 and height at 8 in 1/1440 inch, fonts at 10, 22 and 26, `u16` width in characters at 14 |
| `ED FF` | look of an embedded view, 28 bytes: `u32` flags at 0 (1 = transparent, `0x20` = no header, `0x80` = action bar), `u16` lengths of the formula for a single category at 8 and of the name at 12, `u16` lines for browsers at 10; then the formula and the name |
| `EC FF` | look of an embedded outline, 266 bytes: `u32` flags at 0, places and heights of the entries, 6 bytes for each color from 88 to 165 and from 206 to 241, lengths of the texts at 20, 42, 44 and 242; then the texts for all images, the name, the target frame and the root entry |
| `92 FF` | icon of a link: 40 bytes with the replica ID of the database and the universal IDs of the view and the document, then comment, server and anchor, each with a zero byte. Around it are `DD` and `DE` with `00 00 92 FF`, or nothing; `F2 FF` with the frame can follow. `91 FF` has the number of an entry in `$FormLinks` instead of the IDs |
| `5D FF` | date picker, 58 bytes: `u32` flags (1 = color of the header, 2 = target frame), color at 4, `u16` length of the frame at 16; then its name |
| `F1 FF` | frame: `u32` flags at 2 (`0x20000000` = caption), `u16` lengths of name and target at 18 and 22, both texts from 32, `u16` length and formula of the caption |
| `B0 FF` | HTML attributes of the field that follows: `u16` length at 16, formula at 20 |
| `5F FF` | [language of an event](#languages-of-events) |
| `F9 FF`, `66 FF` | event in the browser, in the client: `u16` kind at 4, `u16` language at 6 (1 formula, 3 LotusScript, 4 JavaScript), `u32` length at 8; code at 28 or in the records that follow |
| `DC FF`, `65 FF` | their code: `u16` length at 2, text at 14 |

The kinds of events are 1 `onClick`, 2 `onDblClick`, 3 to 7 the mouse, 8 to 10 the keyboard, 11 `onFocus`, 12 `onBlur`, 13
`onLoad`, 14 `onUnload`, 15 "JS header", 16 `onSubmit`, 17 `onReset`, 18 `onChange`, 19 `onError`, 20 `onHelp`, 21
`onSelect` and 22 a library.

The type at the beginning of `AD FF` says what is embedded. All have `DD` and `DE` around them, as subforms:

| Type | Element | Records |
|---|---|---|
| 20 | folder pane | `AD FF` with the FONTID as its data, or without any |
| 21 | navigator | `71 FF` with kind 4 and the name without a zero byte, `AD FF` with the name. The replica ID of the database is at 22 in `71 FF`; with the flag `0x80` it is `0E00` for the mail file. A formula is in both records |
| 24 | control for uploading files | `AD FF`, `7A FF` with the attributes for HTML |
| 30 | date picker | `AD FF`, `EA FF`, `5D FF`, `FC FF` with the border |
| 31 | group scheduler | `AD FF` with LotusScript, `B1 FF`, `EA FF`, `FD FF`, `69 FF`, `FC FF`, `5B FF` |
| 34 | editor | `71 FF` with kind 3 and the name of the form, `AD FF`, `EA FF`, `FF FF` with 60 bytes and the name (`u32` flags, 1 = always set, 4 = without the action bar of the form; `u16` length of the name at 4; a zero byte fills it up to an even size, without which Designer loses the border), `FC FF` |

In `EA FF` of a date picker, the background is at 32 and the color of the text at 38, and the flag 2 at 4 says that the text fits the size.

#### Languages of events

`5F FF` (16 bytes) says in which language Designer shows an event: `u16` 1 = in the client, 2 = in browsers; `u16` event; `u16` language (1 formula, 2 LotusScript,
7 JavaScript, 8 common JavaScript); 6 zero bytes. In browsers, the numbers of the events are those above. In the client they are `C0` `onUnload`, `D5` `onClick`,
`EC` `onChange`, `F4` `onHelp`, `FD` "JS header", `FE` `onLoad`, `FF` `onSubmit`, `12C` `onBlur` and `12D` `onFocus` (hexadecimal).

- **Places:** those of forms, subforms and pages are in `$HTMLCode`: events, `F2 FF`, languages. In fields, both follow `8A FF`, with `7A FF` between them. In buttons and
  hotspots, the events follow `AD FF` or `A9 FF`, and the languages the end of the hotspot, `AE`.
- The events of a place are in the order in which they were made.
- `$Body` of a shared field is a summary item, unlike that of a form. Notes divides it between two records into items of less than 32 KB. If all are together longer than
  about 63 KB, it refuses them. `nfixup` deletes a note with a longer summary item as damaged.
- **Events that Notes accepts** in the import of DXL: forms 1 to 10, 13 to 17 and 20, in the client 13 to 16 and 20; subforms 13 to 15 and 20 in both; pages 1 to 10, 13 to 15 and
  20, in the client 13 to 15 and 20; fields 1 to 12, 18 and 21, in the client 11, 12 and 18; buttons, hotspots and actions 1 to 12 and 20, in the client 1. Views have none.

**Hidden columns:** behind the texts of the columns, `$ViewFormat` has a part whose size is its first `u16`, then 46 bytes per
column (`57 43`; at 26 and 28 the `u16` sizes of the hide formula and of an image), another part with its size in front, and
then the formula and the image of each column.

### Access control list and icon

The file header has the ID of the list object at `0x188` and the ID of its note at `0x160`. The note has the class
`0x8040`. Its items `$ACLDigest` (type `0x000E`, 16 bytes) and `$Signature` are not needed. If the list is enforced on
all replicas, bit `0x20` of the byte at `0x2C4` is set too. Without it, Notes does not enforce the list for local databases.

The object has the class `0x0040`; byte 10 of its header is `0x01`. The list after the 115 bytes of the header:

| Offset | Contents |
|---|---|
| 0 | `43 41 02 00` |
| 4 | `u16` length of the list |
| 6 | `u16` number of entries |
| 8 | `u16` lowest level of all entries |
| 12 | `u16` number of privileges (5) and roles |
| 14 | `u16` offset of their names, 16 bytes each with zeros at the end |
| 16 | `u16` number of buckets (16) |
| 18 | `u16` offset of the table of buckets |
| 20 | `u16` offset of the first entry |
| 26, 34 | `u16` offset of the history (40) |
| 28 | `u16` flags: 1 for a list enforced on all replicas, `0x4000` if an entry has this flag; 4 in lists of newer versions |
| 32 | `04`, then the highest level for access from the web with a password: 0 editor, `0x80` none, otherwise the level |
| 36 | `u16` length of the history, `u16` number of its lines |
| 40 | history: lines of text, each ending with a zero byte, the newest first; at most 20 |

The name of a removed role is empty. An entry begins at an even offset, in some older lists at a multiple of 4:

| Offset | Contents |
|---|---|
| 0 | `u16` offset of the next entry in the same bucket, or 0 |
| 2 | `45 41` |
| 4 | `u16` level, 0 none to 6 manager |
| 6 | 10 bytes with one bit for each privilege and role; the first role is bit 5 |
| 16 | `u16` flags, see below |
| 18 | `u16` length of the name, then the name in LMBCS and a zero byte |

Flags of an entry: `0x0001` no creating, `0x0002` server, `0x0004` no deleting, `0x0008` personal agents, `0x0010` personal
folders, `0x0020` person, `0x0040` group, `0x0080` shared folders, `0x0100` LotusScript agents, `0x0200` read public
documents, `0x0400` write public documents, `0x1000` no replicating or copying, `0x4000` the administration server changes
names in fields, `0x8000` administration server. Notes only looks at rights that the level leaves open.
`0x0060` is a group of persons, `0x0042` a group of servers.

`-Default-` is always the first entry and not in the table. The bucket of a name is the sum of its first eight bytes
modulo 16. The table has the last entry of each bucket, which leads to the earlier ones.

A line of the history has date, time, the user in the short form of the name, `added`, `updated` or `deleted`, and the name
of the entry, also in the short form, such as `24/12/2026 03:05:09 PM Jane Doe/Acme updated -Default-`. The day is in front
of the month or behind it, depending on the regional settings; the separators and the 12-hour clock are always the same.
For roles it is `updated role` for new and renamed ones and `deleted role`, followed by the name. A renamed entry has two
lines, `deleted` and `added`. There is no line for access from the web or for a list enforced on all replicas.

When the list is changed, the object and the note keep their IDs, and Notes signs the note anew.

The icon is the item `IconBitmap` (type `0x0006`, 646 bytes) in a note of the class `0x8010`, whose `$TITLE` repeats the
title from the file header. After `02 20 20` and three more bytes (`01 00 00` in new databases) come 128 bytes with one
bit per pixel, 1 for transparent, and 512 bytes with four bits per pixel. The rows go from bottom to top. Colors: 0 black,
1 white, 2 red, 3 green, 4 blue, 5 magenta, 6 yellow, 7 cyan, 8 to 13 the dark versions of 2 to 7, 14 gray, 15 light gray.

Notes 12.0.1 and newer show a larger icon instead, if there is one. It is an image resource: a note of the class `0x0004`
with the `$TITLE` `$DBIcon` and the `$Flags` `34Ci~Q`. `$ImageData` has the picture as rich text records: `99 00` with the
version 2 at +24 (1 in rich text), the header `7D 00`, and the segments `7C 00` with up to 10,240 bytes each, three in an
item. In image resources the header gives no width and height. A PNG picture is declared as JPEG (2) there and has a 1 at
+20, without a further record. `$ImagesWide`, `$ImagesHigh` (both 1), `$ImagesColorize` (0), `$FileSize` and `$MimeType`
describe the picture.

### Database properties

The properties of a database are in the note with the icon and in the file header. The header has its note ID at `0x158`. In the note, most of them are
letters in `$Flags`, or in `$FlagsNoRefresh` (below "own") for those that a design refresh does not replace. Many have a bit in the header as well. The DXL export
reads the letters, the dialog of Notes at least one bit (`e`). All items have the flags `0x000C`.

`$TITLE` has up to four lines, separated by `0A`: the title, the categories, `#1` and the name of the template, `#2` and the name of the template from which
the database inherits. The header repeats them at `0xC8`, with 127 bytes and a zero.

| Property | Letter or item | Header |
|---|---|---|
| no stored forms | `f` | |
| no background agents | | `0xBD`: `08` |
| modified documents are not unread | | `0xBC`: `08` |
| not in the catalog | | `0xBC`: `40` |
| not in the dialog for opening | | `0xBD`: `04` |
| multi-database index | | `0xBD`: `20` |
| images last | `i` | |
| JavaScript in pages | `J` | `0x2CA`: `08` |
| SSL required | `X` | `0x2CA`: `04` |
| no opening by URL | `8` | `0x2CB`: `80` |
| enhanced HTML | `$AllowPost8HTML` = `1` | |
| not in Client Application Access | `$DisallowOpenInNBP` = `1` | |
| Domino data service | `$AllowRESTDbAPI`, a number: 1 views, 2 views and documents | |
| design locking, document locking | `6`, `5` | `0x2C7`: `80`, `40` |
| external connections | `C` | `0x2CB`: `08` |
| advanced template, single copy template | own `t`, own `s` | |
| copy profile documents | `G` | |
| refresh on the administration server only | `e` | `0x2CC`: `08` |
| multilingual | `M` | `0x2CA`: `10` |
| default language | `$DefaultLanguage`, such as `de-AT` | `0x2CC`: `04` |
| default sort order | `$DefaultCollation` | |
| Unicode sorting | `$CollationType` = `@UCA` | |
| no unread marks | `z` | `0x2C8`: `20` |
| unread marks replicate: never, clustered servers, all servers | own `v`; `Q` and own `Q`; `QU` and own `QU` | `0x2CC`: `00`, `40`, `C0` |
| no response hierarchy | `1` | `0x2C8`: `80`, and `40` after the next compaction |
| response thread history | `H` | `0x2CD`: `08` |
| optimized document table | `2` | `0x2C9`: `08` |
| free space is not overwritten | | `0x2C8`: `10` |
| last access times | `3` | `0x2C9`: `10` |
| no transaction logging | | `0x2C9`: `20` |
| no headline monitoring | | `0x2C9`: `40` |
| soft deletions | `4`, `$SoftDeleteExpireHours` | `0x2CA`: `02`; the hours at `0x328`, 48 without the item |
| limits for `$Revisions`, `$UpdatedBy` | `$RevisionsLimit`, `$UpdatedByLimit` | `0x320`, `0x322` |
| more fields | `7` | `0x2CA`: `40` |
| LZ1 for attachments | `Z`, missing in new mailboxes | `0x2CC`: `02` |
| compressed design, compressed documents | `q`, `N` | `0x2CE`: `01`, `04` |
| no automatic view updates | `0` | `0x2CE`: `08` |
| no simple search | | `0x2CD`: `10` |
| Solr search | | `0x2D0`: `20` |
| out of office service | `O` | `0x2CD`: `04` |
| operating system theme | `I` | |
| replies and forwards are tracked, or not | own `f`, own `r`; inherited `h` | |
| no export of view data | `$DisableExport` = `1` | |
| DAOS | `$Daos` = `1` or `0` | `0x2CE`: `02` |
| theme for XPages | `$DBTheme` | |

The kind of the database:

| Kind | Letter | Header |
|---|---|---|
| library | `g` | `0x2C4`: `10` |
| personal journal | `j` | `0x2C5`: `08` |
| directory, light directory | `b`, `B` | `0x2C5`: `80`, `0x2C7`: `01` |
| multi-database search | `m` | `0x2C6`: `01` |
| portfolio | `u` | `0x2C6`: `08` |
| mailbox | `A` | `0x2CA`: `20` |
| mail file | `r` | `0x2CB`: `20` |
| subscriptions | | `0x2C7`: `20` |
| proxies for IMAP and for news | | `0x2C6`: `20` for both |

What is opened is only in the note, as a letter in `$Flags` and the name in an item:

| Opened | In Notes | In browsers |
|---|---|---|
| about document | `p` | `P` |
| frameset | `F`, `$DefaultFrameset` | `S`, `$DefaultWebFrameset` |
| navigator | `l`, `$DefaultNavigator`; empty for the folders | `L`, `$DefaultWebNavigator` |
| page | `l` and `W`, `$DefaultWebPage` | `E`, `$DefaultWebLaunchPage` |
| XPage | `?`, `$DefaultClientXPage` | `!`, `$DefaultXPage` |
| first link of the about document | `d` | `D` |
| first attachment of the about document | `a` | |
| composite application | `k` | |
| first document of a view | | `V`, `$LaunchWebViewName` |
| a chosen document | | `T`, `$LaunchWebDoclink` |

`s` gives a navigator a window of its own, `K` restores the last view. The about document is shown when it is new, with `c` also when it was changed, with `n` never.
The preview pane is at the bottom, with `w` at the bottom right, with `x` on the right. `y` is at the bottom, too: the DXL import stores it, the dialog no letter.
`$LaunchXPageRunOnServer` = `1` runs XPages on the server. Names of old items stay when something else is opened.

The DXL import stores `$AllowRESTDbAPI` as the text `1`. The dialog shows that as views and documents, but removes the item when it saves something else. The DXL export in turn does not know the number.
The header and footer that the dialog has for printing are not in the database.

### Replication and archiving

Flags of the replication, `u16` at `0xBC` in the header of the file:

| Bit | Meaning |
|---|---|
| `0x0004`, `0x0100` | replication is switched off; never possible |
| `0x0008` | changed documents do not become unread |
| `0x0010`, `0x1000` | deletions are not sent; not received |
| `0x0020` | the design is hidden |
| `0x0040`, `0x0400` | not in the catalog; not in the dialog to open databases |
| `0x0080` | documents before the cutoff date are deleted |
| `0x0200` | documents are shortened |
| `0x0800` | no background agents |
| `0x2000` | part of the index for several databases |
| `0xC000` | priority: `0x0000` medium, `0x4000` high, `0xC000` low |

- `0xBE` has the purge interval in days and `0xC0` the cutoff date, a time. When the deletion of old documents is switched on, Notes sets the date to that many days before now.
  Deletion stubs before the cutoff date are always removed, documents only with the bit `0x0080`. The C API describes that this happens after a third of the interval.
- Bit `0x20` of `0x2CF`: changes before the purge interval are not taken over.
- Without `$TITLE` in the icon note, changes of the title are not sent; the title is then only at `0xC8`. `$LSECFlags` with `c` sends changes of the local encryption.

Rules are notes of the class `0x0800`, one for each computer. The one for all computers also has the bit `0x8000`, and `0x174` has its ID. Replication ignores all rules
without the bit `0x10` at `0x2C` of the header, even if the functions of Notes read them. After the last rule is deleted, the bit and the ID remain. The index of names
has the rules with the names of their computers, but replication does not need this. All items have the flag for the summary:

| Item | Contents |
|---|---|
| `$ReplVersion` | `2` |
| `$TITLE` | name of the computer, `-` for all |
| `$ReplSrcServers` | list of the servers it gets documents from, first `-` for all |
| `$ReplFormula` | one for each server; `SELECT @All` without layout for all documents, `SELECT BY_VIEW_NOT_SUPPORTED` if views are chosen |
| `$ReplClassMasks` | classes of notes as decimal numbers: documents `0x0001`, access control list `0x0040`, agents `0x0200`, design `0x05BE`, rules `0x0800`. The dialog also sets `0x7000` |
| `$ReplForm` | `0`; can be missing |
| `$ReplView`, `$ReplFields` | names, each list in one text with `;` between them, for fields also at the end |
| `$ReplPrivateFolder` | empty |

The lists have one entry for each server.

Settings for archiving are in the profile document `archive profile`, and each set of criteria in a profile document with its name. `ArchivePrivatePolicyList` lists these names.
The dialog signs both. It reads criteria without a signature, too. Of `archive profile` it only takes over everything if it stored the document itself: it then also
sets `SignatureTime` to the time of the signature. In all other cases that were tried, even if only this item was removed or a script had signed the document again, opening the dialog is enough to
change the settings: `IncLnks` becomes `0`, `ArcSrcChcs` `3`, and the document is signed. The dialog then shows the schedule as switched off, although `ScheduleArchiveEnabled` is still `1`.
If `ArchiveModified`, which is meant for older versions, is `Yes`, it also adds the enabled criteria "Default for Last Modified".
`SourceDBReplicaID` has to be the replica ID of the database; otherwise, Notes reports an incorrect archive profile.

| Item of `archive profile` | Contents |
|---|---|
| `ScheduleArchiveEnabled` | `1` with a schedule |
| `Schedule`, `WeekDays` | a time without date; `1` Sunday to `7` Saturday |
| `NoDelPar`, `IgnoreChildren` | `1` and empty: documents stay if responses stay; otherwise `0` and `Yes` |
| `EnblArcLog`, `ArchiveLog`, `ArchiveLogDBPath` | `1`, `Yes` and the path, with a log |
| `IncLnks` | `1`: links in the log |
| `ArchiveOnClientOrServer`, `ArcSrcChcs`, `ArcLocChcs` | `1`: on this computer |

| Item of the criteria | Contents |
|---|---|
| `FullName`, `ArcEnbl` | the name; `1` enabled |
| `HowToArc`, `ArchivePath` | `1` copy to this database, `2` only delete; without a path, Notes chooses it |
| `HowToClean`, `PruneNoteOpts` | `1` and `0` delete; `2` and `1` keep the summary; `2` and `2` also 40 KB |
| `ArcSlctAge` | `2` not modified, `3` expired, `4` selected by hand, `5` by the date of creation |
| `ArcAgeNum`, `ArcAgeUnits` | how long; `1` days, `2` months, `3` years |
| `ArcSel`, `ArcBy` | `1` and `0` for documents selected by hand, otherwise `0` and `1` |
| `ArcFldr`, `ArchPubFolderList` | `1` and the names of views and folders |

When Notes writes a profile document, it sets the time at `0x372` of the header.

### Response documents

- The response has the item `$REF` (type `0x0004`, summary): `u16` count 1 and the 16 bytes of the parent
  document's universal ID. The parent's note ID is in the header of the response at +80.
- The parent document counts its responses at +54. Their note IDs (`u32`) are behind the summary values, the
  newest last. Notes uses the unused bytes at the end for this; if they are not enough, the record grows by
  12 bytes.
- A new response does not count as a change of the parent document. Version, times and sequence number stay,
  and it gets no entry in the log.
- When the record no longer fits into any bucket, the list moves to an object of its own: flag `0x0080` at
  +38, and the record holds the page of the object instead of the IDs. For a small document this happened
  with response 15,794.
- The database option "Don't support specialized response hierarchy" (38, `LARGE_UNKTABLE` in the message
  from Notes) sets bit `0x80` at `0x2C8` in the file header, and bit `0x40` at the next compact. Only then
  does Notes stop keeping lists: +54 and +80 stay 0, and `$REF` alone connects the documents.
- When compacting, Notes removes deleted responses from the lists.

### Deletion stubs

A deleted document leaves a record in its place, with the same note ID and universal ID. The sequence number
goes up by 1; sequence and modification time are those of the deletion. Items, values, object and attachments
are dropped.

- **Without responses:** 64 bytes, flags (+38) `0x0003`, class 1, only zeros from +50 on. Older files also have
  the flags `0x0001`.
- **With responses:** full header of 100 bytes followed by the response IDs, flags `0x0043`. The access time
  (+64) is the time of deletion; the time +72, the ID of the parent document (+80) and the number of
  responses (+54) stay.
- A deleted document without responses disappears from the list of its parent document. If that is deleted too
  and this was its last response, it shrinks to 64 bytes and in turn disappears from the list above it.
- The value at +84 of the full header goes up by 1 with every save and with the deletion.
- The RRV entry of the note stays. In the universal ID index its note ID gets the bit `0x80000000`.
- The RRV entry of an attachment becomes `7FFFFFFF 00000000`, and its pages are free again.

Deleted design elements leave the same stub of 64 bytes:

- It keeps the class, including the bit `0x8000` of a default element. The ID of the default element in the file header
  stays too, until another one takes its place.
- The log of changed notes has kind `11`. The two times of the design in the file header are set.
- All objects are released, for views also the pages of the index. `$ViewContainer` (type 4) lists them in the same way as
  the [universal ID index](#universal-id-index). The size of each page is at +4 of the page: 8 KB or 32 KB.
- A folder is taken off the folder directory; the entries after it move up.
- The index of names loses the names of the element.

### Index of a view

Views and folders have two objects. `$Collection` describes the index, `$ViewContainer` lists its pages. An item with the
object ID 0 means that there is no index. The following applies to version `0x0372` (`u16` at `0x75` of `$Collection`).

| `$Collection` | Meaning |
|---|---|
| `0x77` | flags; `0x02`: partial hierarchy, `0x04`: folder, `0x08`: unique keys, `0x20`: documents in no folder, `0x40`: `0x103` has the checksum |
| `0x78` | `40`, or `48` if the view shows the trash |
| `0x7B` | `u16` number of sortings, with those that are not built |
| `0x7D`, `0x7F`, `0x81` | `u16` sizes of the sortings, of the formula at `0x153`, and of the kinds of totals |
| `0x87` | `u16` size of the ID table |
| `0x8B` | `u16` position of the part of type 5 in the formula, plus 4 |
| `0x8D` | `u16` class of the notes from `$FormulaClass` |
| `0x8F` | `u32` number of the last category |
| `0x93`, `0x97` | references to the trees by note ID and of the responses |
| `0x9F`, `0xA7` | time of the last update |
| `0xAF`, `0xBB` | 8 bytes each from `0xB4` and `0xC0` of the file header |
| `0xC9`, `0xCF` | language: `de` at `0xCF` with `DE 02` at `0xC9` in German Notes, or `en` with zeros. Notes accepts an index with another one. With Unicode sorting: `$VIEWCOLLATION` and `$CollationType` as one text at `0xCF` with `00 3A 31 06` at `0xC9` |
| `0xF7` | time after which Notes removes the index if nobody uses it: 45 days after the last use, or the number of hours after `/P=` in `$Index` |
| `0x103` | `u32` checksum: sum of all bytes from `0x73` to the end of the ID table, with 0 for this field and the flag |
| `0x119` | `u16` flags; `0x01`: the view has a document that is a conflict, `0x02`: always set, `0x08`: views of design elements, `0x10`: responses in a hierarchy, `0x20`: view of documents |
| `0x11B` | time of the last change of the view note, as in its header |
| `0x12B` | `u32` sum of all bytes of `$Formula` |
| `0x153` | the formula: `u16` size, then parts with `u16` type and `u16` size. Type 5 has the names of the stored columns: at +6 `u16` count, `u16` sizes, names |

- Notes builds the index anew if the flag is set and the checksum is wrong.
- The formula is `$Formula` with one more name, `$C1$`, at the end of the part of type 5. Then follow the sortings, the
  kinds of totals and the ID table. The object has `0x473` bytes and grows in steps of `0x400`.
- The sortings start with 16 bytes for each: `u16` size, `u16` 1, `u32` reference to its tree, zeros. The reference is
  `FFFFFFFF` if Notes has not built the sorting yet. Then come the contents of `$Collation`, `$Collation1` and so on, with
  a zero byte after the kind of each entry. The size includes these bytes. A view without `$Collation` has one sorting of
  size 0 here.
- The kinds of totals are a `u16` per column of the view, 0 for none. They are missing if no column has a total.
- With the first index, Notes adds the two items to the view note as summary items and sets bit `0x0002` in its status. The
  time of the last change and the sequence number stay the same.
- The ID table lists the documents of the view: `04 00 00 00`, `u16` number of documents, `u16` number of runs, `41`, 9 zero
  bytes. Each run of IDs with the distance 4 has `u8` its length minus 1 and `u32` the first ID.
- The index is up to date if the time at `0x9F` is not before that of the newest document in the file header (`0x88`).
- The view has the empty item `$FormulaTV` if its selection or a column contains `@Now`, `@Today`, `@Yesterday`,
  `@Tomorrow` or `@Accessed`. Notes builds the index of such a view anew each time it is opened. `@TextToTime("Today")` does not count.
- The names have `$Conflict`, `$REF` (only for hierarchical views) and `$C1$` at the end. Columns with a constant are not
  stored.
- `$ViewFormat` has the design: flags at +6, 32 bytes per column from +10, then name, title, formula and constant of each.
  Flag `0x0002` is set if responses are *not* shown in a hierarchy. Flags at +2 of a column: `0x0001` sorted, `0x0002`
  category, `0x0004` descending, `0x0008` hidden, `0x0010` responses only. Bits 2 to 5 at +18 are its kind of total, and
  `0x0100` there means that several values get a row each. The formulas are [stored together](#formulas-of-a-view) as well.

**Pages.** The table is that of the [universal ID index](#universal-id-index): `u32` count at `0x10B`, 12 bytes per page from
`0x113`, starting with the file position in units of 256 bytes. Page 1 has 32 KB and holds shared values, the others 8 KB.

- The page size is at +4. At `0x18` is a counter in the upper 4 bits, followed by the original lower 4 bits of the first byte
  of each further sector (512 bytes). In the sectors themselves, the counter replaces them.
- `u16` at `0x0C` is the number of slots. Slot k is 4(k+1) bytes before the end of the page: `u16` position, `u16` size.
  With 0 slots, the page is one object from `0x20` on.
- `u16` at +6 is the free space between objects and slots. Objects start at multiples of 4.
- An entry of the table has at +6 the same free space, at +8 the bytes `0x0A` and `0x0B` of the page and at +10 its byte
  `0x0F`.
- A reference is a `u32`: page number in the lower 24 bits, slot in the upper 8. `FFFFFFFF` means none.

**Trees.** They are in page 0, and only the references say in which slot. In a new index, slot 2k is the tree of the k-th
sorting that is built. With n of them, slot 2n is a tree of the responses by the ID of their parent, slot 2n+2 one by
note ID. If Notes builds another sorting later, its tree gets a free slot, such as 1 or 10, and the others stay where they
are. The responses are in the order of sorting 0 in all sortings. A tree starts with `EB BB`:

| Tree | Meaning |
|---|---|
| +2 | `0E`, then 1 for the tree by note ID, otherwise 0 |
| +4 | reference to itself |
| +8 | top node |
| +0x0C | `u16` size of a node, 8160 |
| +0x0E | `u16` number of references to it: 0 for the trees of page 0, 1 for categories, for responses 1 more than their parent has rows |
| +0x10 | 1, then `u8` number of levels of nodes |
| +0x16 | `u16` size of the totals |
| +0x1C | `u32` number of rows |
| +0x2C | totals; in the tree of responses, those of all responses |

- A node has its height above the leaves at +0, its type at +1 (1 for rows) and `u16` count at +4. From `0x10` on follow
  entries of 28 bytes.
- An entry has the number of rows below it, at +4 a reference, at +8 flags (bit 0: last entry), at +12 `u16` position,
  size of the key, and size of key and data, at +18 a reference to separate data.
- The reference at +4 is the next node, or in a leaf the tree of the rows below this row: of a category or of the
  responses to a document. The last entry of a leaf has no row.
- The last entry of a leaf without a row counts as well in the entries above it. The tree by note ID has 0 there.
- The key is a `u32` note ID and a record. For a category it is 4 times its number, with bit 31 set and the level within the
  column in the bits from 24 on. The data are a record, the universal ID and a `u32`.
- A document in several categories has its responses below each of its rows. All these rows refer to the same tree.
- Separate data are used for rows with more than about 480 bytes and for documents with several rows: `u16` number of pieces,
  `u16` size, `u32` next part, `u32` number of uses, in some indexes `u32` size of this and the following parts, then per
  piece a reference and `u16` size (up to 8160). If the size of the key is 0, the first part is the key.

**Records.** `u16` size, `u16` number of columns, a mask of 24 bits for the columns that are there, their number, then a
`u16` for each of them and for every column from the 25th on. This is the size of the value; the values follow in this
order. With bit 15 set it is the position of the value in page 1, counted from `0x58`, where a byte with its size comes
first. A value starts with its type. The columns of the key take precedence over those of the data.

- The key has the sorted columns since the last category, the data all others. The record of a category ends with its last
  column that has a value.
- Lines of a text are divided by zero bytes. `$REF` has the type `04 00`, `u16` 1 and the ID of the parent, `$C1$` only the
  type `00 02`.
- A list with a single value stays a list if the field is one, and so does an element of a list in a row of its own. The
  category of a number or date is as in its first document. The levels of text categories are always single texts.

**Missing parents.** The rows for them in a partial hierarchy have the empty text `00 05` or nothing in each column. Their
records have at least 16 columns, or all but the last one if the view has more. In `$REF`, documents that are no response have
the type `00 02` instead.

**Totals.** Per column with a total, a sum as `f64`; for the average per document also the number of documents. Notes
calculates averages and percentages from them when it shows the view, with 0 instead of a division by 0.

### Rows of a view

The rows follow from the design of the view and the documents. These rules apply to views with `$FormulaClass` `1`.

**Documents.** Views do not show documents in the trash, nor those with bit `0x0040` in the status of the note header, which
profile documents have. With `l` in `$Flags`, a view shows the documents in the trash instead.

With `a` in `$Flags`, a view shows the documents that are in no folder. The selection formula does not matter. In a
hierarchy, or if the formula contains `@AllChildren` or `@AllDescendants`, this is only decided for documents that are no
responses. The direct responses or all descendants are added, whether they are in a folder or not. The header of a note
does not tell if it is in a folder; the rows of the folders do.

**Sorting.** `$Collation` describes sorting 0, `$Collation1` and so on the others: `u16` size, `u16` number of entries, `u8`
flags (1: unique keys, 2: Notes only builds the sorting when it is used for the first time), `0x44`, then 7 bytes per entry
and the names of the columns.

| Entry | Meaning |
|---|---|
| +0 | `u8` flags |
| +1 | `0x66` |
| +2 | `u8` kind: 0 column, 3 note ID, 6 position, 7 category |
| +3 | `u16` position and `u16` length of the name of the column |

| Flag | Meaning |
|---:|---|
| `0x01` | descending |
| `0x02` | ignore prefixes; without a list of prefixes, this changes nothing |
| `0x04` | obsolete |
| `0x08` | show multiple values as separate entries |
| `0x10` | with `0x08`: the values are combined in pairs with the list before it |
| `0x20` | category column without rows for the categories |
| `0x40` | case matters |
| `0x80` | accents matter |

- The order is: IDs, errors, numbers, times, texts, and the empty text last. A missing field is an empty text. Lists are
  compared element by element, and the shorter one comes first.
- Times are compared in UTC. A date without time comes after all times of its day, a time without date after all dates.
- `0x01` reverses all of this. Documents with equal keys are always in ascending order of their note IDs.
- Columns with a constant have no influence on the order.

**Order of texts.** Without Unicode sorting, texts are compared character by character. Formulas such as `@Sort`,
`@Compare` and `<` use the same order.

- Western characters, those of group 1 and of CP850, have a fixed order: apostrophes, dashes, spaces, digits, letters,
  symbols. Every letter is followed by its variants: `a`, `A`, `ª`, `á`, `Á` and so on. `š` and `Š` follow `S`.
- `ä`, `ö`, `ü` and `ß` count as `ae`, `oe`, `ue` and `ss`. Some characters are equal, such as `'` and `’` or `-` and `–`.
- All other characters come after them in the order of their codes in LMBCS: first the group, then the bytes behind it.
  The order of Chinese and Japanese characters follows from that, and `ł` or `Ж` come after all symbols.
- Without `0x40`, upper and lower case of the western letters are equal, and without `0x80` a letter and its variants.
  Other characters are never equal: not `Ж` and `ж`, nor `ł` and `l`.
- Behind a character of another group, the case of the letters from `A` to `Z` always counts, up to the next `c`, `l`, tab
  or western character that is not in ASCII.
- Only the first line of a text counts. Texts with the same first line are equal.

`crates/nsf-core/src/formula/collate.rs` has the complete order.

**Unicode sorting.** If the item `$CollationType` is `@UCA`, texts have the order of the Unicode Collation Algorithm with
the table of Unicode 6.1. An example is the view `($Users)` in the mail template.

- Spaces and punctuation count like letters. Nothing is changed for single languages: `ä` is an `a` with an accent.
- The letters of the whole text are compared first, then all accents, then all cases. With `0x40` all three count, even
  without `0x80`; with `0x80` alone letters and accents; without both only the letters.
- Characters without meaning, such as the soft hyphen, are ignored, and so are line breaks. Several accents on a letter
  are not put in order.
- Chinese characters are in the order of their numbers, those from U+3400 to U+4DB5 behind the others.
- Characters without a weight come last, by their numbers. Among them are some that have a weight in Unicode 6.1: `™`,
  `№`, `①` and `Ⅳ`, for example.
- Cyrillic letters such as `й`, `ї`, `ў` or `ӑ` are letters of their own directly behind the one without the accent.

`crates/nsf-core/src/formula/unicode.txt` has the weights of all characters that were compared with Notes.

**Categories.** A document is in the category of each element of its list. `\` divides a text into levels.

- Documents that are directly in a category come before its subcategories, also in descending order.
- Elements that are equal in the sense of the sorting are one category. Its row shows the text of the first document below
  it.
- Sorted columns to the left of a category column divide the categories as well, and their value is in the row.
- A missing value and an empty text are one category. In a sorted column to the left of the category column, they are
  different if the first document of the category has the missing value and a value in another column up to there. The
  category must not be a constant.

**Separate entries.** A document has a row for each combination of the elements of its lists.

- With `0x10`, a column has the element at the same place as in the last list with separate entries or categories to its
  left. If its own list is shorter, the value is missing, and a single value belongs to all. If there is no list to its
  left, it has the first element. Equal combinations give one row.
- Columns to the right of the last category column show the element of the row. All others look the same in all rows of
  the document: the whole list if the last list of the document is in a category column, and otherwise the element of the
  first row. The rows of the categories and the totals use the element of the row.

**Unique keys.** Only one document is shown for each key, the one with the lowest note ID when the index is built. The
columns of sorting 0 are the key for all sortings. The other documents are neither in the trees nor in the ID table.

**Responses** in a view with a hierarchy are only shown below their parent document. Without it in the view, they are
missing.

- They are sorted by the columns to the right of the last category column, and in those with separate entries by the first
  element.
- They are repeated wherever their parent is shown, and totals do not count them.
- `@AllChildren` and `@AllDescendants` return 0. If the selection contains one of them anywhere, the direct responses or all
  descendants of the selected documents are added.

**Partial hierarchy.** With `0x0020` in the second flags word of `$ViewFormat` (+8; `showhierarchies` in DXL), a view with a
hierarchy also shows responses whose parent is not in the database. With this flag, Notes does not show the rows of categories, also in
a view without hierarchy, and there no totals either. They are in the index, and `nsf-lens view` shows them.

- The parent has a row of its own with the note ID of its deletion stub, or of the empty note that Notes creates for a parent
  that never was there. It is a main document with an empty text in each column. Notes counts these rows, but does not show
  them.
- Responses to a document that exists and is not in the view are missing, as in other hierarchical views.
- If the parent is deleted while the index exists, its row is only there if it was in the view before. The next complete
  build of the index adds the others.

**Column values.** A field with the name of the column takes precedence over the formula of the column. A formula can use the
columns to its left by name, but not the variables of other formulas.

- `@GetProfileField` returns an empty text, and `@Responses` 0. `@ViewTitle` returns the name of the view and its aliases.
- Functions about the place of the row return a code that Notes replaces when it shows the row: `7F`, a letter, the number
  of arguments, for each argument `;`, its length, `=` and its text, and at the end a protected space.

| Code | Function | Code | Function |
|---|---|---|---|
| `A` | `@DocNumber` | `G` | `@IsExpandable` |
| `B` | `@DocSiblings` | `H` | `@DocLevel` |
| `C` | `@DocChildren` | `I` | `@IsCategory` |
| `D` | `@DocDescendants` | `J` | `@DocParentNumber` |
| `$` | `@WhichFolders` | | |

  Notes shows the following, here with all rows expanded. Rows of categories count as well, except in `@DocDescendants`:

| Function | Text |
|---|---|
| `@DocNumber` | position of the row, such as `2.1.3`; the argument replaces the dots, and an empty one leaves only the last number |
| `@DocParentNumber` | the same for the row above in the hierarchy; an empty text in rows at the top |
| `@DocLevel` | how many numbers the position has |
| `@DocSiblings` | rows of the same level below the same parent, with the row itself |
| `@DocChildren`, `@DocDescendants` | number of rows directly below, or of all documents below; the arguments are the texts for 0, 1, 2 and so on, the last one also for all larger numbers, with the number for each `%` |
| `@IsExpandable` | `-`, an empty text with one argument, or the second argument |
| `@WhichFolders` | an empty text in all databases examined, even if the document is in folders |
| `@IsCategory` | in the row of a category `*` or the first argument, otherwise an empty text or the second argument |

- If the value of a column with a code is a constant, it is not in the index. Notes also shows it in the rows of categories
  whose column is further to the right.
- Calculations with the code itself use its characters: `@Length(@DocNumber)` is 4. An impossible calculation such as
  `@TextToNumber(@DocChildren) + 1` is stored as an infinite number, and Notes shows `@ERROR`.

**Totals** count the first element of a list. A text counts if all of it is a number in the regional settings, and other
values are 0. The average per document counts only documents with a number. A document in several categories counts in each.

### Trash

With the database option for soft deletion (49), bit `0x02` at `0x2CA` in the file header, Notes moves deleted notes to the
trash first.

- The note keeps all its contents. Sequence number and times change as with every deletion, and the flags (+38) get
  `0x8001`. It stays in `data_note_identifier_table` and in the list of its parent document. In the universal ID index, its
  note ID gets the bit `0x80000000`.
- The log of changed notes gets an entry of kind `01` for documents or `11` for design elements, with `01` in the byte after
  the kind.
- The access time (+64) is the sequence time. The change counter (+84) and the record of the parent document stay the same.
- The list of the trash is at the end of the superblock body, and is missing if the trash is empty: `u32` number of blocks,
  then for each block `u32` count, `u32` 0 and 24 bytes per note: modification time (8), note ID, sequence time (8),
  sequence number. New notes are appended. The count of all is also at +78 of the superblock header.
- A block has at most 1,700 notes. With note 1,701 it is divided into 850 and 851, and the `0` in the header of each block
  becomes the ID of its first note.
- **The list decides, not the flag:** after `ncompact`, a document with responses had lost the flags `0x8001`. Notes still
  treated it as deleted.
- Restored notes (`@UndeleteDocument`) leave the list and lose the flags. The sequence number goes up by 1, the times are
  those of the restoration, the bit in the universal ID index goes, and the log gets an entry of kind `82`.
- Notes that are deleted for good leave the list and become a [stub](#deletion-stubs). The kind in the log has the bit
  `0x80` in addition. This happens to all of them when the option is switched off.

## Compressed values

With design or document compression, items have the flag `0x8000`. The stored value then consists of

- the type word (`u16`), unless flag `0x0008` rules it out,
- `u32` original size, including the type word if there is one,
- a CX stream as used by superblock and BDB.

If the size does not match after unpacking, the value counts as damaged.

## Compiled formulas

Items of type `0x0600`, the formulas of view columns in `$ViewFormat` and others have the same form: `u16` size of the whole
formula, then statements. A statement has a `u16` type, a `u16` size that includes these 4 bytes, and its contents.

| Type | Statement |
|---:|---|
| 0 | main expression, which gives the formula its value |
| 1 | `x := …` |
| 2 | `DEFAULT x := …`; as the last statement of a view column, the main expression with the name of the column |
| 3 | `FIELD x := …` |
| 4 | end of the columns; in `$Formula` of a view, the formulas of the columns come first |
| 5 | names of the items a view needs: `u16` size without padding, `u16` count, `u16` sizes, names |
| 6 | `ENVIRONMENT x := …` |
| 7 | `REM`, or the layout of the statement before |
| 8 | other expressions |
| 10 | the formula uses functions with the code `FB` |

Types 1, 2, 3 and 6 start with the name: `u16` length, the characters, and a zero byte if the length is odd. The expression
follows as tokens in postfix order. Each token has an even length and starts with a code and the number of arguments:

| Code | Token |
|---|---|
| `00` | number, 8 bytes |
| `01` | text: `u16` length, characters, padding; a zero byte is a line break |
| `02` | time, 8 bytes; or a keyword such as `[CN]`: its number as `u32`, then `u32` 0 |
| `03` | end of the expression |
| `04` | parentheses |
| `05` | variable or field, like a text; the name ends at the first zero byte |
| `06` | range of times, 16 bytes |
| `09`, `21` | `x := …` and `FIELD x := …` within an expression |
| `0A` to `25` | operators |
| `AE`, `AF` | jumps with 2 and 4 further bytes, over the branches that `@If` and others do not need |
| `FB` | function of the second group: a further `u16` has its number |
| others | function with this number |

**Layout.** A type 7 statement whose text starts with a tab has the white space of the statement before it: the number of a
token, counted from 0, and the characters before it as `S` (space), `T` (tab) and `R` (line break). `6RS3E` is a line
break and three spaces before token 6. `L` stands for `SELECT`. Notes shows this word in the selection of a view even if it
is missing here.

- `S2E` stands for two spaces, `0S0E` for a statement without white space. Spaces at the end of a line are left out.
- A formula of a single token has no layout. Older versions of Notes left it out for others too.
- An empty statement (`a;;b`) is stored as a layout of its own.

**Jumps.** In `@If`, each condition is followed by `AF 00`, the distance to the function `@If` at the end, and the distance
from here to the next condition or the last value. The first distance counts from the start of the token, the second one from
its own place. After each value, also the last one, is `AE 00` with the distance to `@If`.

**Compiling.** Notes checks the number of arguments of each function; `@If` needs an odd number. The main expression is the
one after `SELECT`, or else the last statement that is neither an assignment nor a comment. The type 10 statement is the first
one, in a view the first one after the formulas of the columns. A day such as `[Tomorrow]` is stored as the date it means
at that moment.

### Formulas of a view

Each formula of a column is in `$ViewFormat` for the designer. Notes calculates the view with `$Formula`, which has all of them:

1. the statements of the columns in their order; comments and layouts are often left out
2. the names of the columns, then `$Conflict` and, for hierarchical views, `$REF` (type 5)
3. the end of the columns (type 4)
4. the statements of the selection

- The value of a column is a `DEFAULT` with the name of the column. A column with a calculated value therefore must not have the
  name of a field, and Designer gives it a name such as `$5`. A column that shows a field has its name, and `DEFAULT Name :=
  Name` or no formula at all.
- **Constants:** if the formula is only a text, a number or a time, or a list of them, the column has the value in
  `$ViewFormat`: `01`, high byte of the type, `u16` number of values, then as in a list. It is then neither in the statements
  nor in the names. Columns with a total and those with a row for each of several values are always calculated.
- **Variables:** all columns share their variables, so Notes gives each one a name of its own. From its first assignment in the
  formula on, a zero byte and an 8-byte time follow the name, which is different for each variable. This goes for all places
  where the name is used, also in `FIELD` and `DEFAULT`, whether upper or lower case. A variable that is only assigned
  within an expression, as in `@For(i := 1; …)`, does not get one, and neither does the selection.
- Columns whose color the user can change (flag `0x0200` at +24 of the 46 bytes) are not in the statements, only in the names:
  Notes calculates them when it shows the view.
- **Shared columns** have the flag `0x2000` there. The view has a copy of the column and its formula, with nothing else that is different but the name of
  the column. If the view uses only the formula (`formulaonly` in DXL), the flag `0x4000` is set as well, and the other properties are those of the view.
  A shared column itself is a view with a single column and the flags `^Y`, without `$V5ACTIONS`. The end of `$ViewFormat`
  names the element, by its last alias, or by its title if it has none. When Designer saves a shared column, it updates only the views with this name.
  Some templates have the title in spite of an alias. With two aliases, Designer 14.5 updates none, not even its own copies. It has these parts, each only for the columns with the flag:
  1. `u16` size and the contents of a part for the whole view, then the image in the background, if there is one
  2. `0x0040`: format of times (`58 43`), 30 bytes and the separators, whose lengths are the bytes at +15 to +18
  3. `0x0080`: format of numbers (`59 43`), 52 bytes and the signs, with their lengths at +8, +12 and +33
  4. `0x0800`: names for awareness (`60 43`) with their size at +2
  5. `0x1000`: `u16` length and text of the hidden title
  6. `0x2000`: `u16` length and name of the shared column
  7. `0x8000`: more about the column (`61 43`) with its size at +2
- `$ViewFormat` starts with 10 bytes: `u16` 1, `u16` number of columns, `u16` number of the last name such as `$5` that Designer gave,
  which can be 0, and flags. The number can be higher than those of the names, as columns can be gone.
- **Properties of a column** in its 32 bytes: `u16` flags at +2, `u16` width in eighths of a character at +12, `u16` more flags at
  +18. Flags: `0x0001` sorted, `0x0002` category, `0x0004` descending, `0x0008` hidden, `0x0010` only responses, `0x0100` and
  `0x0200` sorting by a click, ascending and descending, `0x0800` the click opens another view, `0x1000` a second column is
  sorted after the click (its number is at +22 of the 46 bytes), `0x2000` descending, `0x4000` and `0x8000` upper and lower case
  or accents do not matter. More flags: bits 0 and 1 alignment (1 right, 2 center), bits 2 to 5 total (1 sum, 2 average per
  child, 3 percent of all, 4 percent of parent, 5 average per document), `0x0100` separate rows for several values. `0x0080` of the first flags: the user
  cannot change the width.
- **How a column looks** is in the same 32 bytes, in the 46 bytes and in the parts behind them. A part is only there for columns with its flag:

  | Place | Meaning |
  |---|---|
  | 32 bytes, +2, +3 | more flags: `20` no details, `40` icons; `04` twistie |
  | 32 bytes, +14 | font: typeface, attributes, color number, size |
  | 32 bytes, +18, +19 | `40` title right, `80` title centered; `20` links |
  | 32 bytes, +20 to +22 | old format of numbers: decimals, format (0 general, 1 fixed, 2 scientific, 3 currency), flags (`01` thousands, `02` parentheses, `04` percent, `08` any decimals, `10` bytes) |
  | 32 bytes, +24 to +28 | old format of dates: date (0 all, 2 month and day, 3 year and month, 4 four-digit year), time (0 with seconds, 1 without), zone, parts (0 date, 1 time, 2 both); kind (0 number, 1 date, 2 text) |
  | 32 bytes, +31 | upper 4 bits, separator of several values: 1 space, 2 comma, 3 semicolon, 4 new line, 5 blank line |
  | 46 bytes, +2 | font of the title |
  | 46 bytes, +24, +25 | `02` case and `04` accents matter, `08` hide formula, `20` colors; `01` editable, `02` colors of the user, `04` hidden only in Notes 5, `08` names, `10` hidden title, `80` part `61 43` |
  | `58 43` | +2 own format, +3 `04` time, `08` date, `40` 24 hours, `01` Hijri; +5 order (1 year month day weekday, 2 weekday month day year, 3 weekday day month year); +11 to +14 weekday, year, month, day; +15 sizes of the 4 separators; +19 parts of the date; +20 `01` today, `02` four-digit years, `04` if needed, `08` not this year; +21 parts of the time; +22 zone |
  | `59 43` | +2 decimals, format and flags as above; +6 own signs, +8 and +12 sizes of the decimal and thousands sign; +31 own currency, +32 `01` behind, `02` with space, +33 its size with a zero at the end. Notes ignores +31 and +32 if +6 is 0; with +6, it takes missing signs from the user |
  | `61 43` | +4 `01` second row below, `04` fills the window, `08` sorting on demand; +10 in narrow windows 1 wrap, 2 hide; +16 line of the row; +18 in tiles 1 bottom, 2 hide |

  The title of a column with a hidden title is not in the texts, but in a part of its own (`u16` length, text) in front of the name of the shared column. With
  the flag `10` at +24 of the 46 bytes, the column has an image for its twisties: a record `F6 FF`, as in the background, behind the formula that
  hides the column. Its size, rounded up to an even number, is the `u16` at +28 of the 46 bytes. If a click opens another view, the 16 bytes at +6 have its universal ID. A
  sorting on demand has the flag 2 at +4 of its `$Collation`. Keys of old versions can have the flags 2 and 4 where the column does not.
- In views, the item `$Fonts` is a list of texts: number, family and name of each typeface. It is not the record of rich text. With the family 0, the DXL
  export has `sans-serif` in place of the name.
- **Names of people** (`60 43`): flags at +4 (`01` a name, `02` online status; its place is `04` top, `08` middle, `10` bottom), `u16` length of the name of a
  column at +8, `u16` length of its second name at +10. The names follow at +28. This column has the name that belongs to the online status.
- **An image in the background of a view** has the flag `02` at +3 of the 66 bytes. Behind these are 8 bytes: `u16` 8, `u32` 0, and `u16` how it is repeated
  (1 once, 2 vertically, 3 horizontally, 4 tiled, 5 size to fit, 6 centered). Behind the formulas that hide columns is a record `F6 FF` with its `u16` size at +2
  and the name of an image resource or a formula. Some views have the 8 bytes with a 6, but neither flag nor image.
- **The frame that a view opens in** is in the item `$FrameInfo`, as with forms.
- A view needs these items: `$TITLE`, `$Flags` (`Y`, and `F3Y` for a folder), `$FormulaClass` (`1`), `$Formula`, `$ViewFormat`,
  `$Collation`, and the texts `$Index`, `$Comment` and `$DesignerVersion`. The index objects can be missing: Notes adds them.
- The items `$Collation`, `$Collation1` and so on have the sortings: `u16` size, `u16` number of keys, `00 44`, then 7 bytes per
  key: `u8` flags, `66`, `u8` kind (0, or 7 for a category), `u16` position and `u16` length of the name of the column. The names
  follow. Flags: 1 descending, 2 and 4 as `0x4000` and `0x8000` of the column, 8 separate rows, `10` separate rows without
  sorting, `20`, `40` and `80` as the bits 0 to 2 at +24 of the 46 bytes. `$Collation` has all columns that are sorted or have
  separate rows. For each order by a click, there is one more sorting with this column and maybe the second one.
- **Options of a view** are in the 10 bytes at the start of `$ViewFormat`, in the 38 bytes behind the texts of the columns, and in the 66
  bytes behind the data of the columns:

  | Place | Meaning |
  |---|---|
  | start +6 | `01` collapsed, `02` no hierarchy, `04` unread marks also for collapsed rows, `10` only for documents, `20` opens at the top, `40` at the bottom, `80` alternate rows have a color |
  | start +7 | `01` no headings, `02` no selection margin, `04` simple headings, `08` shrink rows, `10` refresh from the top, `20` from the bottom, `30` refresh, `40` extend the last column |
  | start +8 | `01` flat headings, `02` colored icons, `20` responses without their parents |
  | 38 bytes, +12, +16, +20, +26 | old color numbers: unread rows, totals, alternate rows, background |
  | 38 bytes, +24, +25, +28 | lines per row, row spacing (0 to 4 for 1 to 2 in quarters), lines of the headings |
  | 66 bytes, +2 | `01`, `02`, `04`, `08` grid solid, dashed, dotted, dashed and dotted; `10` no customizations, `20` evaluate actions, `40` no margin border, `80` bold unread rows |
  | 66 bytes, +3 | `01` new documents, `08` view switcher, `10` navigator, `20` conversations |
  | 66 bytes, +6, +12, +18, +32, +38, +46, +52 | colors of the background, alternate rows, grid, margin, headings, unread rows, totals: `u16` flags (1 exact color, 4 no color), then red, green and blue |
  | 66 bytes, +24, +26, +28, +30, +44 | `u16` margins at the top, left, right and bottom, and below the headings |

  A color without the flag 1 has the old number. `$Index` has the index settings: `/O` automatic, `/M` manual, `/R=5` every 5 hours, `/T`
  discarded after each use, `/P=240` after 240 hours without use, `/B` restricted first build, `/C` no empty categories, `/L` no index on the server. In `$Flags`, `Y` keeps
  the view out of the menu, and `d` makes it the model for new ones. The byte at +4 of `$Collation` is 1 for unique keys. `$LogViewUpdates` and
  `$PublicAccess` are `1` if they are switched on. With the hierarchy, `$Formula` has the name `$REF` behind `$Conflict`.
- The color of the background is in `$ViewFormat` three times. Behind the texts of the columns, there are 38 bytes (`26 00`), 46
  bytes per column and 66 bytes (`42 00`). Two old color numbers are at +2 and +26 of the 38 bytes (0 black, 1 white), and red,
  green and blue are at +8 of the 66 bytes. A view that is imported from DXL without `bgcolor` has 0 there: black text on black.
- The commands for documents in the menu of a view, such as "Remove from Folder", are actions of the view in `$V5ACTIONS`. They
  are records `BE FF` with the type 5: title at 18, and on an even position behind it the `u16` number of the action and the `u16` command:
  `7C4E` categorize, `0A02` edit, `0A03` send, `0A04` forward, `7C3D` move to a folder, `7C3E` remove from a folder. A view without
  them opens as well.
- `$V5ACTIONS` has the whole bar: `8B FF` typefaces (if the font needs them), `BD` the bar, `79 FF` more about it, `F6 FF` the image of the buttons, `71 FF` the
  image of the bar, `FC FF` its border. Then follow the actions in their order, each with
  `BE FF`, `F6 FF` image, `F2 FF` target frame, `5E FF` more about it, events, and `5F FF` for the [languages of the events](#languages-of-events). All but `BE FF` can be missing.
- `F6 FF` and `71 FF` have a head of 30 bytes and then the name of the image: `u16` flags at 0, `u16` 3 (an image) at 4, `u16` `0x13` at 6, and the `u16` length of the
  name at 8. With the flag `01`, a compiled formula of this length is there instead of the name.
- 108 views and forms of the templates have actions in front of the others that Notes 6 and later ignore, as the DXL export shows. They are between two
  records `59 1E`, with `u16` 1 (the version) at 0 and `u32` 1 (begin) or 2 (end) at 2. All are commands of Notes.
- **Action `BE FF`:** `u16` icon at 4, `u32` flags at 6, `u16` number of the shared action at 14. Flags: `01` in the menu, `02` in the bar, `04` shown in the
  preview, `08` when reading, `10` when editing, `80` hide formula switched off, `0100` when editing in the preview, `2000` hidden in Notes, `4000` hidden
  on the web, `010000` shared, `080000` icon at the right, `100000` has an image, `400000` has a target frame, `800000` only the icon, `01000000` right aligned, `04000000` hidden on
  mobile devices, `10000000` in the right-click menu, `20000000` split button, `40000000` new command (with the type 4).
- More commands: `7D0E` open, `7C7E` open in a new window, `7C8E` print, `7C9E` delete, `7CBE` cut, `7CCE` copy, `7CDE` copy as a link, `7CEE` copy as a table, `7CFE` paste,
  `7C5E` mark as read, `7C6E` mark as unread, `7CAE` show properties, `7D1E` add a bookmark. Old elements have `0A06` for categorize.
- **Numbers of shared actions:** the bar `BD` of the shared actions has at 14 the highest number (`u16`) that one of them ever had. A new action gets the next one, also if the last one was
  removed; Designer 14.5 does the same after a change by this program. A place in the list means nothing. In some templates, copies have numbers that no shared action has or that are
  higher than this one, so the program takes the highest of all.
- An element has a copy of each shared action that it uses. The client looks up the shared action by its number and takes the last part of the title, the label, the
  icon, the code and the formula to hide it from there. From the copy, it takes the menus in front of the title. The compiled code of an action is in `$SCRIPTOBJ_n`, where `n` is its place from 0; ignored actions count. `$ACTIONS` is a copy
  for Notes 4.
- If the bar of actions is imported from DXL without `<actionbuttonstyle bgcolor=…>`, its buttons have the color `system`. The Notes client shows them as black
  text on black. Designer gives a new bar, in forms and views, `#f0f0f0` for the bar and the buttons, a single black line and a border of 1 pixel at the bottom.
- `$Totals` is a list of texts with a digit per stored column, the kind of its total. It is missing if there is none.
- If the formulas change, the stored index is outdated, and Notes builds it anew when the view is opened. A folder keeps its
  documents.

**Priority of the operators**, from high to low: `[n]`; `:`; signs; `*` `/`; `+` `-`; comparisons; `!`; `&` `|`; `:=`. The
permuted operators such as `*+` have the priority of the plain ones, `**` and `*/` that of `*`.

**Calculation**, where the behavior of Notes is not obvious:

- A missing field is an empty text. `@Unavailable` makes everything unavailable that is calculated with it.
- `&` and `|` do not need both sides: 0 on one side of `&` is enough for 0, even if the other side is an error.
- An impossible calculation such as `1/0` is the number `inf`, and is stored as such in the index of a view. In a list it
  concerns only its own element. A comparison with it and `!` give `inf` again. `&`, `|` and `@If` treat it as true, and
  where a position or number of characters is needed, it is 0.
- Other errors have a number and spread to everything that is calculated with them, except with `@IfError`, `@IsError` and
  `@Text`, which turns them into their message. `@Error` is the error `0x0536`. Its compiled form is the constant `inf`, and
  its message is `@ERROR` with a line break.
- `SELECT @Error` selects all documents, and `@Error` hides a paragraph. Other errors, such as that of `"a"+1`, do not.
- Universal IDs, rich text and objects can only be compared with their own kind. `!=` is then always true.
- Permuted comparisons (`*=`) of times do not compare each with each, but pair by pair, for the elements on the left.
- `@Author` returns the first field of the type Authors that is not empty, or else `From`, or else `$UpdatedBy`, as
  abbreviated names.
- `@DocLength` is the size of all values, with two bytes each for the type, and of the attached files.
- `@Keywords` looks for whole words between `? . , ! ; : [ ] { } < > ( )` and spaces. With other separators as third
  argument, it does not find a word at the start of the text. An empty third argument finds parts of words, too.
- `@Version` is `505` in Notes 14.5.1, and `@Platform` is `Windows/64`.
- `@GetCurrentTimeZone` returns `Z=-1$DO=1$DL=3 -1 1 10 -1 1$ZX=137$ZN=W. Europe` for Germany and Austria: `Z` is the
  standard time as in `@Zone`, `DO` is 1 with summer time, and `DL` has month, week (-1 for the last) and day of the week
  (1 for Sunday) of its start and end. `ZN` is the key of the zone in the registry of Windows without `Standard Time`,
  `ZX` its position there. That differs between versions of Windows: a template of Notes has 224 for the same zone.
- `@TimeZoneToText` with the format `S` returns the standard time of such a text, even in summer: `GMT+01:00`, or
  `GMT-00:00` for UTC. If the computer does not know the zone, Notes returns that of the computer without an error. With
  other formats, the result is the name in the language of the user.
- `@Adjust` adds days, hours, minutes and seconds first, and then years and months. If the month is too short, the result is
  its last day.
- Days before 14 September 1752 are in the Julian calendar.
- Differences of times come from the stored values in UTC, comparisons from the local ones.
- The highest bit of a TIMEDATE says that its zone has summer time. Whether it applies on that day follows from the rules
  of the computer. In Central Europe, Notes ends summer time one hour too early: times between 1:00 and 2:00 on that day in
  October are already standard time.

**Date constants** are read when the formula is saved, and the result is stored. `[Tomorrow]` therefore always means the same
day afterwards. Notes reads a constant from left to right:

- It can contain a date, a clock time, `AM` or `PM` and a time zone, in any order. The first word that is none of these ends
  the constant, and the rest is ignored: `[1.2.2020 abc]` is valid. Names of months are such words, too.
- A date is `Today`, `Yesterday`, `Tomorrow` (also in German) or two or three numbers with the same separator, a period, `/`
  or `-`. Without a year it is this year.
- In a range such as `[1.2.2020 10:00 - 11:00]`, one side can lack the day or the time and takes it from the other. The
  earlier moment comes first.
- Not all time zones have a name here: `ZE1` or `ZW5` are ignored like other unknown words.

### Calendars

A view shows its documents in a calendar if `$Flags` has a `c`. The item `$CalendarFormat` (type `0x0018`, 118 bytes) has the properties. Views that
are lists again still have it, and the DXL export then leaves it out.

| Offset | Meaning |
|---|---|
| +0, +40 | version 1, minor version (Notes 14.5 writes 4; the colors from +42 on count only since 3, those from +46 on since 4) |
| +1 | formats: `01` two days, `02` one week, `04` two weeks, `08` one month, `10` one year, `20` one day, `40` work week (since minor version 2) |
| +2, +6, +10, +102 | fonts of the dates, the time slots, the headings and the dates of one week: typeface, attributes, color, size |
| +14, +16, +20 | `u16` old color numbers: day separators, today, busy times |
| +18 | `01` marks conflicts, `02` has time slots, `04` icons of time slots, `08` groups times, `10` people can change the time slots, `20` no month heading, `40` no button for today, `80` trash |
| +19 | `01` meetings, `02` no button for the format, `04`, `08`, `10` no tab for the day, the week, the month, `20` large numbers, `40` no name of the owner |
| +22, +24, +26 | `u16` minutes: start of the time slots, end, and length of each |
| +28, +34, +96 | exact colors of the day separators, busy times and today: `u16` flags (1 exact), then red, green and blue, 6 bytes in all |
| +41 | the first format as one bit of +1, or 0 for the last used one |
| +42, +46, +50, +54 | red, green, blue and 0: background of the grid, the work hours, the tasks, the headings |
| +58 | `23 03`, the second part |
| +60, +66, +72 | exact colors: background of the dates, background and text of other months |
| +78, +84, +90 | exact colors of the first three fonts; the DXL import does not set them |

The headings are in the start of `$ViewFormat`: `04` at +7 for tabs, otherwise `08` at +8 for none, otherwise plain ones. The first column has the date and
time, and the second one the length in minutes.

## Compiled LotusScript

`compile_script` in `nsf-writer` makes the compiled form of a part of the language. What follows was found by comparing own scripts with
what the DXL import of Notes 14.5 makes of them. The same source always gives the same bytes. [What is missing](knowledge-gaps.md).

A script library has the object in `$ScriptLib_O`. `$AssistAction_Ex` of an agent has `81 02` and the record `85 FF`: `u16` length, `u32` 0,
`u32` length of the object, object. Both lengths count the object with a padding to an even length; the padding can have any value.

An object of a library that is larger than 61,310 bytes is divided over several items with this name. For an agent whose object does not fit
into one item (about 65,390 bytes), `$AssistAction_Ex` has an empty object, and the items `$AgentHScript_O` have the real one, divided in the same way
and without the record. If the source is too long, too, it is in the items `$AgentHScript`, and `$AssistAction` is empty. In between, for objects of 65,391 to 65,403 bytes, the
import wrote neither item and gave no message.

The source is the text with the lines of the parts (`'++LotusScript Development Environment…`). All line numbers count from the first line of this text.

### Header

The header has `0x204` bytes. Positions are those in the declarations or in the code.

| Offset | Contents |
|---:|---|
| `0x00` | `01 00 00 02`, `LSOB` |
| `0x08` | version of the language, two bytes: 3.0; 3.1 with `StrConv`; 4.0 with `Split`, `Join`, `Implode`, `Replace`, `FullTrim`, `StrLeft`, `StrToken`, `ArrayAppend` and similar functions; 5.0 with a conversion to `Boolean` or `Byte`; `GetThreadInfo` needs 4.0, too. At least 4.0 with more than 64,512 bytes of code or more than one block of names |
| `0x0A` | `14 08`, `en`, two zero bytes; `14 0C` with more than 64,512 bytes of code |
| `0x10` | `u16` 4, `u16` number of symbols |
| `0x14` | `u16` sizes of the code and of the variables of the script |
| `0x18` | `u16` size of the formulas |
| `0x1A` | `u16` sizes of the declarations and of the names |
| `0x1E` | `u16` positions of `Initialize` and `Terminate` |
| `0x22` | `u16` position of the last library with `Use` |
| `0x24` | `u16` positions of the last library of classes, of the last class and of the last constant without a name |
| `0x2C` | 7 `u16`: first name of each bucket, or `FFFF` |
| `0x3C` | `Option Compare`: sum of 1 (`NoCase`, `Text`), 2 (`Binary`) and 4 (`NoPitch`); 0 for `Case` and `Pitch` |
| `0x40`, `0x7C`, `0xB8` | symbols of the script, names from libraries, and classes: `u32` count, `u16` first and last position, then `u16` first and last position for each of 13 buckets |
| `0x130` | `u16` 1, `u16` 5, `Lotus Product`; `V0.0` at `0x144` |
| `0x158`, `0x15C`, `0x164`, `0x168` | `u32` sizes of the variables, the code, the declarations and the names again; those above only have the lower 16 bits |
| `0x170`, `0x174` | length of the table of the names, and number of their blocks |
| `0x17C`, `0x184` | 1 if the script has variables; 1 |
| `0x190` | number of the parts of the source |
| `0x194` | `W32?`, `u16` `0x0325`; other values if an older version of Notes compiled the script |

The number of symbols also has the stored constants that Notes only needs to calculate others: `d = 1.5 + 2.5 + 3.25` counts five of them. This is the same in
the values of constants with a name.

### Parts

Parts follow, each with `u16` kind, `u16` length + 4, `u32` offset and contents. A part has at most 4,088 bytes. Larger contents are divided into parts of
the same kind, and the offset says where each one begins.

| Kind | Contents |
|---:|---|
| 8, `0x0D`, `0x0B` | only from version 4.0: `u32` size of the names, of the declarations, and of the variables if there are some. They stand in front of the names, in front of the declarations, and behind the code. With several blocks, one size for each |
| 9, `0x0E` | table of the names, and of the declarations, only with several blocks |
| 3 | names |
| 5 | declarations |
| 4 | code |
| 7 | [formulas](#evaluate-and-execute), behind the code |
| 2 | end of the code; only the kind and `u16` 0 |
| `0x11` | parts of the source: `u16` name and `u16` line each. The name is `FFFF` for `(Options)`, 3 for `(Forward)`, 0 for `(Declarations)`, or that of the procedure |
| `0x0A` | end, like 2 |

**Check value.** The first 4 bytes of the declarations are a CRC-32 (`EDB88320`, start value 0, not inverted at the end) of the bytes `4` to `0x130` of the
header, the names, the declarations behind this value, the code, and the formulas. The rest of the header and the table of the parts of the source are not in it.

**Names.** `u16` next one in the bucket, `u16` length, characters as UTF-16, `u16` 0, padding to 4 bytes. References point to the first
character. Names are in upper case. Texts are in the same table. Each is there once, in the order in which it is read. The first
ones are the name of the script (that of the library, or `$ASSISTACTION`), `NEW`, `DELETE`, `INITIALIZE`, `TERMINATE`, `OBJECT` and an empty one.

**Blocks.** A block of names has at most `0xFF20` bytes. A name goes into the first block that has room for it, so a short one can still follow in an earlier
block. Behind the first block, positions do not fit into 16 bits. Such a name gets the next free number from 1 instead, and the table
(kind 9) has a `u32` for each number: block × 65,536 + position. Numbers that are the position of a name in the first block are left out and
have this position in the table, 0 and 3 are left out, too, and have the position of the name that follows. The links in the buckets are 4 less than the number. In the parts
of kind 3, the offset of each block begins at block × 65,536. Declarations of more than `0xFF00` bytes are divided in a similar way with the
table `0x0E`; `compile_script` can read this in libraries, but does not write it.

**Hash.** `h = rotate_left(h, 1) ^ character` with 16 bits for all UTF-16 characters. The bucket is `h mod 7` for names and `h mod 13` for symbols.

### Declarations

Each begins with `u16` kind, `u16` flags, `u16` next in the scope, `u16` next in the bucket, `u16` name, except for those marked with *.

| Kind | Declaration |
|---:|---|
| 2* | constant without a name: `u16` position of the one before, 4 zero bytes, value (8 bytes), `u32` type, 4 zero bytes |
| 3 | variable: `u16` type, `u16` offset |
| 4 | constant with a name: `u16` type, 4 zero bytes, value (8 bytes), `u32` type, 4 zero bytes. A text has its position in the names as the value, and 0 as the second type. The result of a comparison has `0x800B` there |
| 6 | state of a loop, which has no name: offset of its 72 bytes in the variables |
| 7, 8 | function, sub: `0x98` bytes with the type of the result, the number of parameters, the table of the symbols, the size of the variables, the stack that is needed, the position of the code, and at `0x5C` the table of the labels |
| 9 | property of an own class or of the script: [two records](#classes-and-types), each like 7 |
| `0x0A`, `0x0B` | [own type, own class](#classes-and-types) |
| `0x0D` | label: `u16` place in the code, counted from its beginning, where the mark of its line stands; `u16` `0x19`. The flags are 8 |
| `0x0E`* | [bounds of an array](#arrays-lists-and-forall) |
| `0x10` | class: `0x90` bytes with the table of its members, the GUID of the interface, that of its base class at `0x5C` (or zeros), the library at `0x7E`, the class before it at `0x84`, also of another library, and its number at `0x88` |
| `0x0F` | [function of another library](#functions-of-other-libraries) |
| `0x11`, `0x12` | property, method: result, number, class; methods also have the types of the parameters |
| `0x13`* | [event](#events) of a class |
| `0x14`* | [`Evaluate`](#evaluate-and-execute) |
| `0x16`* | item of a document: `u16` next one in the bucket, `u16` name, `u16` hash, `u16` 0 or the number of the type if a sign such as `$` stands behind the name, `u16` `0x19`. No table has the first one of a bucket |
| `0x19`* | padding of 2 bytes |
| `0x1A`* | library of classes, or of functions with `Declare … Lib`: `u16` position of the one before, `u16` name, `u16` `FFFF` or the name of an [extension](#classes-for-java), 4 zero bytes |

Flags of variables: `0x10` public, 2 of a procedure, 1 parameter or result, 4 used without `Dim` but with a suffix, `0x20` [static](#static).
Types: 0 Variant, 1 Integer, 2 Long, 3 Single, 4 Double, 5 Currency, 6 String, 7 Byte, `0x0D` Boolean, `0x0209` object, with `0x0800` for `ByVal`. A string with a
fixed length has `0x1006`, and its length stands where others have the class. It takes two bytes for each letter in the variables, without any alignment.

- **Order.** First all variables with `Dim` and all parameters in the order of the source, then for one procedure after the other the variables without
  `Dim`, loops, members and items in the order in which they are used, then the constants without a name. A class stands in front of the
  first variable that needs it, and is followed by its method `New` and the classes of its parameters.
- **Items.** Notes looks for an unknown name behind a `NotesDocument` in the items: `doc.Subject`. Other classes do not have this.
- **Classes of the client.** The names of the libraries are `%LSXBE` for classes such as `NotesDocument`, `%LSXUI` for those of the client, and `%LSIDE` for `Button`,
  `Field` and `Navigator`. The second byte of the GUID is `0x14`, `0x15` and `0x16`. Only `NotesUIWorkspace` has a method `New`.
  It makes no difference whether Notes has a window when it compiles: the import from DXL runs without one, and gives the same bytes as those that Designer stored in
  the templates ([measured](validation.md#compiled-lotusscript)).
- **Members of base classes.** `NotesRichTextItem` has the members of `NotesItem`, and most classes of a DOM tree those of `NotesDOMNode`. The declaration of a class has the GUID
  of its base class, but this does not add the base class to the script. A member is declared with the class through which it is used. If the class that has it is
  also declared in the script, its declaration is used by all classes based on it; else the same member is declared again at each use.
- **A flag without a known meaning.** Some classes, such as `NotesCSParticipantTable`, and some methods, such as `Refresh` of `NotesUIScheduler`, have `0x8000` in the flags of their declaration.
- **Empty parentheses** behind a property of a class of Notes make no difference: `view.Name()` is `view.Name`, also where it is set.
- **Labels.** They are declared where they stand. The name is already added where the first `GoTo` mentions it.
- **Members of a variant** are declared like items, as nothing else is known about them. `doc.Subject` and `v.Subject` share one declaration.
- **Constants with a name.** All are there, also those that nothing uses. In the code, a text is written like one without a name, and the other
  ones with `7E` and their position. `&H8000` to `&HFFFF` are negative values of `Integer`, and larger ones of `Long`; with `&` at the end they are `Long`. `-&H8000` is an
  overflow, but `-(-32768)` is not, as `32768` is a `Long`.
- **Remarks.** Nothing in a `%REM` block counts, also no `%INCLUDE`. `%ENDREM` is the same as `%END REM`. Notes refuses a second `%REM` in the block. Only a space or the end of the line can
  follow these words; `%REM:` is no beginning.
- **Parts for other systems.** Only `WIN32` and `WINDOWS` are true behind `%If` and `%ElseIf`; every other word is false, also `WIN64`. The lines that are left out count as lines, but nothing else in them
  does, also no `%REM`. Notes refuses a `%If` in another one, `%EndIf` in one word, and more than one word behind `%If`.
- **Letters.** Notes takes each character that is not in ASCII for a letter of a name, such as `ß`, `€` or `·`. Each one is changed to upper case alone. `ß`, `µ`, `ŉ` and `ſ` stay as they are, so
  `Größe` and `GRÖßE` are the same name, but not `GRÖSSE`. In Greek, accents are lost. `compile_script` only knows the letters up to `U+017F` and the Cyrillic ones.
- **Included files.** The name behind `%INCLUDE` is added to the names as it is written, at its place in the source. Nothing else tells that there was
  a file. Its declarations and statements follow like others. Files can include others, 16 levels deep. The same file can be included
  several times, unless it declares the same names again. Notes adds `.lss` to a name without an extension when it looks for the file. It looks for a relative name in
  its program folder, also if the name is in an included file, and not next to that file. It reads the files in the ANSI code page of Windows: UTF-8 gives wrong letters, and a file
  with a byte order mark is refused.
- **Constants that are variants.** A constant with the value `Null`, or with the [result of a function](#calculations-with-constants) such as `Len("abc")`, has `0x8000` in its second type: `0x8001` for `Null`,
  `0x8003` for a `Long`, `0x800B` for a `Boolean`. A text of this kind is `7D` followed by `93` in the code.
- **Undeclared variables.** Without `Option Declare`, a name that is only read is a variant, too, and is declared like one that is set.
- **Forward declarations.** `Declare` in `(Forward)`, which Designer writes itself, only adds the names of the parameters. The name of a procedure is added
  where its part begins, in front of its parameters. A function without parameters is different: if it returns an object, `Declare` also adds the class.
  `Declare Class`, `Declare Type` and `Declare` in a class leave nothing behind except the names of parameters and the line that they take.
- **Functions that return an object.** The call stands where the object would be, both as an argument and in front of a member, without any
  conversion: `Current(ws).Save` is the call of `Current` and then that of `Save`.

### Script libraries

`Use` adds the name as it is written and in upper case to the names, and a library to the declarations. These are 20 bytes, which count as a symbol:

| Offset | Contents |
|---:|---|
| 0 | `u16` `0x18`, `u16` 0 |
| 4 | `u16` position of the library before, `u16` name in upper case |
| 8 | `u16` number, `u16` 0 |
| `0x0C` | `u16` number of the library that uses this one, `u16` 0, `u16` position of this one in the declarations there. All are 0 if only the script itself uses it |

- **Numbers.** Notes loads the libraries that a library uses first. Behind each of these, the one that uses it gets the next number if it has none, then the used one.
  The script itself takes one at its first `Use`.
- **Libraries of libraries.** Their public names are known, too. Such a library is added in front of the first name that comes from it.
- **Names.** Each public name is added when it is used first: `u16` `0x1C` (variable), `0x1D` (object) or `0x21` (procedure), `u16` position of the library,
  `u16` position of the declaration in the library, `u16` 0. A symbol with the flag `0x40` follows, which belongs to the names at `0x7C` in the header.
  Procedures have `0x50` bytes, with the number of the parameters at `0x4C` and the number of the following `u16` at `0x4E`: the types of the result, of the
  parameters and of all other names of the procedure in the library, also of its local variables. An object has its class as a second one. An odd number is
  followed by `0x19`. With `Static` in front of the procedure, the flag `0x20` is added.
- **Constants** are copied as if they were constants of the script. Nothing refers to their library.
- **Code.** For all `Use`: `3A 00 00`, `1A` and the line, `D2` and the name as it is written. `1D 00 00` ends them.

- **The same name twice.** Notes refuses a script if two of its libraries have the same public name, or if a library has one of its own public names. Classes and types
  are apart from the other names. Private names and names in procedures can be the same, and then hide those of the library. `Initialize` and `Terminate`
  are never public. The same library twice is loaded twice in the code, but is declared once.

**If the library changes.** Nothing in the script tells which version of the library it was compiled with. Notes connects both by the names when
the script runs, and compares the types; the positions do not have to be right any more. This was tested with an agent that was not compiled again:

| Change in the library | What the agent does |
|---|---|
| other statements in a procedure, other local variables, new declarations | runs with the new library |
| another value of a constant | keeps the old value until it is compiled again |
| other parameters of a procedure, or another type of a variable | "Type mismatch on external name" |
| a name that is private now, or not there any more | "Cannot find external name" |

### Forms, views and the database script

`ElementCompiler` in `nsf-writer` makes these. Each script is an object of its own, and Notes compiles them in this order:

| Script | Item | Name in the object |
|---|---|---|
| globals of a form or view | `$$Script_O`, `$ViewGlobalScript_O` | `(GLOBALS)` and the title in upper case, cut to 39 characters; in a view with the aliases |
| events of a form or subform | `$$$FormScript_O` | `$$$FORMSCRIPT_O` |
| events of a view | `$ViewScript_O` | `$VIEWSCRIPT_O` |
| database script | `$DBScript_O` | `$DBSCRIPT` |
| actions | `$SCRIPTOBJ_n` | `$V5ACTIONS` |
| events of a field | `$Name_O` | `$$` and the name of the field |
| buttons | in `$Body` | `$BODY` |

- **Globals** are like a script library that all other scripts of the element use without writing it. Its name for this is `(Globals)` and the title as it is written, also cut. Only public names can be used.
  In the declarations it is a library like others. The code begins with `D2` and its name, without a line in front, and `1D 00 00` follows. If the script has a `Use` itself, the code begins with
  `3A 03 00`, `1D 00 00`; then the libraries follow as usual, the first one without `3A 00 00`.
- **Numbers of libraries.** Notes counts them for the whole element and not for each script. The libraries of the globals and of the events of the form or view stay loaded and keep their numbers. Of those that an
  action, a field or a button uses, only libraries that use others stay. A library that is already loaded has the number and position of the last one that has used it, which can
  be the form or view itself or another library behind it. Designer compiles only the script that was changed, so its numbers can be others, also ones with 32 bits.
- **Without globals,** the import from DXL does not compile the scripts of forms and fields, but stores only their source. If the element also has an action or button with a script, it compiles all of them.
- **Names of the modules.** The last alias stands for a library, and in the name of the globals of a form. A view has its whole title there, with all aliases and `|` between them. Without an alias, it is the title.
- **Shared actions.** The copy of a shared action in a form or view has the compiled code of the current shared action, also if the source in the copy is an older one. It is compiled without the globals.
- **Places.** Objects in items such as `$$Script_O` or `$SCRIPTOBJ_n` are padded to an even length, those in `$ScriptLib_O` are not. In `$SCRIPTOBJ_n`, `n` counts all actions, also those without a script.
  The object of a button is in the record `B1 FF` behind that of the hotspot: `u16` length, `u32` size of the object, 4 zero bytes, object.
- **Fields that were deleted.** Their scripts and compiled code can stay in a form. Notes does not need them.
- Objects that Designer has stored can also have other names of this kind.

### Events

`BindEvents`, which Designer writes itself, connects an object with the procedures: `Set Source = Bind(Objectname_)`, then `On Event Click From Source Call Click`.

| Offset | Contents |
|---:|---|
| 0 | `u16` `0x13`, `u16` position of the event before it of the same class, `u16` name, `u16` 0 |
| 8 | `u16` number of the event, `u16` 0, `u16` number of parameters without the object itself, `u16` 0 |
| `0x10` | only with parameters: `u16` number of the following values without the padding, 4 zero bytes, then the types of the parameters, with the position of the class behind the type of an object. Then `0x19`, if needed for a multiple of 4 bytes |

The declaration of the class has the position of the last event at `0x82`. In the code, the object is followed by `CB`, `u16` number of the event, `u16` 0 and the position of the procedure. For `Remove`, it is `CD`, with 0 if no
procedure is named. `Bind` is the reference to the variable, the text, `CA`, the position of the class, and `A6`.

- The procedure has to be a `Sub` with the object and the parameters of the event. `ByVal` makes no difference.
- **A fault of Notes:** `On Event … From Me.member` in a class compiles, but the code has the position of the member where that of the procedure should be. `compile_script` refuses this.
- For a variant as the source, Notes writes `CC` with the name of the event. `compile_script` does not make this.

### Classes for Java

`UseLSX "*javacon"` loads the classes with which a script uses Java: `JavaSession`, `JavaClass`, `JavaObject`, `JavaProperty`, `JavaMethod`, `JavaMethodCollection`, `JavaPropertyCollection` and `JavaError`.

- **`UseLSX`** is compiled like `Use`, with `D3` instead of `D2` in the code. The declaration is that of a [library](#script-libraries) with the name `*JAVACON` and without public names, and it takes a number like others.
- **`Use`** of a script library with Java code is only `D2` and the name in the code. It has no declaration and no number, but the eight classes are there without `UseLSX`. Libraries with Java have a `j` in `$Flags`.
- **The library of the classes** is `njavacon.dll`. Behind its name is that of the extension, as it is written where it was loaded first, also in a used library or in a script of the same form or view before this one.
  It is `FFFF` if a library with Java code came first.
- **The classes** differ from those of Notes. The GUID is a byte from `C8` to `D0` (without `CD`), `6A 01` and zeros. The number at `0x6C` is 0 instead of `0x64`, that at `0x7C` is 1 instead of 2, and `0x88` has a second name
  such as `JavaSessionADT_ClassControl`.
- **Unknown members.** `JavaClass` and `JavaObject` have the flag 4: a name that is no member is compiled like an item of a document, and Notes looks for it when the script runs.
- **Collections** have the flag 8, `0x0209` at `0x74`, the class of the elements at `0x76` and 1 at `0x78`. This class is declared behind the collection, but is in front of it in the list at `0x84`. The variable of a
  `ForAll` has this class.

### Functions of other libraries

A function with `Declare … Lib` has 38 bytes and the types. The name for the script is in capital letters; the name in the library is the text behind `Alias`, or else the name as `Declare` writes it.

| Offset | Contents |
|---:|---|
| 0 | as for the other declarations, kind `0x0F` |
| `0x0A` | `u16` type of the result, `0x0A` for a `Sub` |
| `0x10` | `u16` number of the function; 0 here |
| `0x14` | `u16` name in the library |
| `0x18` | `u16` position of the library, a declaration of the kind `0x1A` that follows behind all others |
| `0x20` | `u16` number of the following values without the padding, `u16` number of parameters, `u16` 0 |
| `0x26` | type of the result and of each parameter; the position of the class follows a type with a class. Then `0x19`, if needed for a multiple of 4 bytes |

Types that only exist here: 8 `Any`, `0x16` `Unicode String`, `0x26` `Lmbcs String`. If a script uses such a function of a script library, it gets its own copy of the declaration, directly in front of which the library stands.

`CreateObject`, `GetObject` and `IsDefined` are declared in the same way when they are used first, with the flags `0x0C`, the numbers 0, 1 and 3, `FFFF` at `0x16` and without a library. The code calls all these functions with
`29` and `23` like own ones.

### Static

`Static` variables have the flag `0x20` instead of 2. They belong to the names of their procedure, but their offset is in the variables of the script, in the order of the source. In a `Static Sub`
all variables with `Dim` are like this. In Designer's own `Declare Static Sub`, the word has no meaning: only the procedure itself decides.

### Code

The code is for a machine with a stack. It begins with `1D 00 00`; the code of the procedures follows. `1A` with the `u16` line begins each statement, and `1D` ends a procedure. `1B` is
there instead of it if the line is the same as before. All statements of an included file are in the line of `%INCLUDE`. If this file includes others, the
statements behind the first of these `%INCLUDE` always have `1B`.

| Code | Instruction |
|---|---|
| `00`, `1C` | `End`, `Exit Sub` |
| `04` | `End` with a value, which is an `Integer` on the stack |
| `18` | `Stop` |
| `0A` to `17` | [handling of errors](#labels-and-errors) |
| `05` | function or statement for [files](#files), with its number |
| `06`, `23` | function of the language with its number, end of a call; also `Yield` and `DoEvents` (3) and the statements that [change a text](#texts-that-are-changed-in-place) |
| `29`, `2B`, `2C` | call a procedure, make an object, call a method; with the position of the declaration and the number of arguments |
| `2D`, `2E` | read and set a property |
| `34`, `36` | `For`, `Next` |
| `35`, `37` | `ForAll` and its end; the position of the variable, and the distance of the jump |
| `38`, `39`, `3A` | jump if false, if true, always; the distance has 16 bits |
| `3B` to `3E` | `On … GoTo`, `GoSub`, `On … GoSub`, `Return` |
| `3F` to `43` | `Print` |
| `47` to `62` | load a variable or its address; the codes differ for variables of the script, of a procedure, and parameters. `4B` loads an object to use its members, `4E` a variant for the same, and `4F` an item without arguments |
| `50`, `51`, `53`, `D9` | read an item, set it, read one of its values, set one |
| `54` … `27` | call a member of a variant or an unknown one of a document, which has no result |
| `55` | read an item where a type is needed |
| `64`, `65`, `66` | value of an array that a method returned or a variant has, its address |
| `7D`, `7E` | text, constant |
| `80` to `92` | constants: missing argument, `Nothing`, `True`, `False`, and small numbers with 1, 2 or 4 bytes |
| `8C` | missing argument that would be an object: `u16` position of the class |
| `93` to `9B`, `DB` | conversions to Variant, Byte, Integer, Long, Single, Double, Currency, date, String, Boolean |
| `9C` | the value a variant refers to |
| `9D`, `9E` | make a reference to an element for a parameter: `u16` type; for an object, `22 00` and the position of the class, or `23 00` for classes of Notes |
| `9F`, `A0`, `A1` to `A4` | minus, `Not`; `Abs`, `Int`, `Fix`, `Fraction` |
| `A5`, `A7` | store, store as a type |
| `A6` | `Set` |
| `A8` to `B5`, `BC` to `C6` | operators |
| `D4`, `D5` | `Evaluate`, `Execute` |
| `D8` | `IsA`, for an object and the name of a class as a text. The script then needs version 3.1 |

- **Items with a type.** Where a type is needed, as for an argument, an item is `55`, `u16` declaration, `u16` type, `u16` position of a class. With arguments, it is `53`,
  declaration, arguments, `26`, type and class. The type is that of the parameter, with `0x0800` if a conversion follows. The class is that of the parameter, or
  of the last parameter in front of it that has one. Where no type is needed, `53` ends with `25`.
- **Objects of Notes as arguments.** An object that is passed as its base class, or the other way round, needs `9E`, `23 00` and the position of the class of the parameter. So does a variant from a call, an
  item or an element, but not if the argument can be left out.
- **A space in front of a point.** At the beginning of a statement, it ends the name: `Show .Title` and `doc.Send .Title` are calls, whose argument is a member of the object of `With`, also without
  any `With` around them. So Notes refuses `doc .Subject = 1`, but not `x = doc .Subject(0)`.
- **Calls without `Call`.** Parentheses then belong to the first argument: `v.Add(x)` passes the value of `x`, `Call v.Add(x)` the variable. `v.Add()` and `v.Add(x, y)` are
  refused.
- An operator has another code if one side is a variant. Constants are calculated while compiling, with own rules for the type of the result.
- Values of members are converted twice in some places, for example as arguments: `9B 9B`. An element of an array that an own function, method or property returns, such as `f()(0)`, is only converted once, unless the method or property belongs to an object, as in `o.m()(0)`. In an assignment, this happens only if they are in parentheses, and for an operator such as `+` or `=` never.
- **`Next k, j, i`** is the same code as three times `Next`, in the same line.
- **Blocks in an `If` in one line.** `For`, `ForAll`, `Do`, `While`, `Select Case` and `With` can stand behind `Then` and `Else` if they also end there. So can `Dim` and `Static`.
- **`Len` of a variable of a `Type`** is the function `0x25` with the address of the variable, as for a text variable.
- **`DefInt A-C, X`** and the similar statements give a type to names without `As` and without a sign, by their first letter, also to functions and parameters.
  Notes only takes them in front of all declarations, and each letter once.
- **`name(…) = value`** is refused if the name is a procedure or a function such as `CreateObject`. `Run (1) < 2` is a call whose argument is the comparison.
- The exact rules for types, constants, missing arguments and references are in `types.rs`, `builtins.rs` and `codegen.rs`.

#### Calculations with constants

Notes calculates many functions of constants while it compiles, such as `Len`, `InStr`, `Val`, `Str`, `Round`, `Sqr`, `Log`, `TimeNumber` and `TimeSerial`.

- **Number or variant.** The result of a function is used like a number, but is stored as a variant, with `0x8000` in its type. A name that stands for a constant counts as a variant in the same way, also if its value is a
  plain number. What is calculated from it keeps this mark with `+`, `-` and `*` if it is the left side and is not converted, with `^`, `\`, `Mod` and the logical operators if it is on either side, and with `/` and comparisons never.
  Minus, `Not`, and functions such as `Abs`, `Sqr`, `Log` and `Round` keep the mark of their argument.
- **Texts next to them.** `"4" + Len("ab")` is the text `42`, but `1 + "4"` is the number 5. Texts such as `"&H10"` are numbers, too.
- **Exactness.** The results of `^` and `Log` are the nearest `Double`, as far as tested; `compile_script` refuses those that are almost in the middle between two. Those of `Sin`, `Cos`, `Tan`, `Atn` and `Exp` are not in all cases, so `compile_script` only takes the few values that were seen.

#### Labels and errors

Distances of jumps count from behind their 16 bits. Each `On Error` keeps its state in 24 bytes of the variables of the procedure, whose offset stands in the code.
The number of the error is an `Integer` constant, and 0 for all errors.

| Code | Statement |
|---|---|
| `0A` number | `On Error n GoTo 0`; 24 bytes are reserved for it, too |
| `0B` number, state, `09 3A` distance | `On Error n GoTo label` |
| `0C` number, state | `On Error n Resume Next` |
| `0D`, `0E`, `0F` distance | `Resume Next`, `Resume` or `Resume 0`, `Resume label` |
| `11`, `12` | `Error n, text`, `Error n` |
| `13` | `Err = n` |
| `14`, `15`, `16`, `17` | `Err`, `Erl` (a `Long`), `Error$`, `Error$(n)`; `Error` without `$` is followed by `93` |
| `3A`, `3C` distance | `GoTo`, `GoSub` |
| `3B`, `3D`, `u16` number, distances | `On n GoTo …`, `On n GoSub …`; each distance counts from behind itself |
| `3E` | `Return` |

A statement behind a label in the same line begins with `1B`.

Notes compiles `doc.Words(1) = "x"`, which sets one value of an item, but stops there with "Illegal use of PROPERTY" when the script runs.

#### Comparison of texts

`Option Compare` only stands in the header; operators and `Select Case` have the same code as without it. The functions that compare texts, such as `InStr`, `Replace`, `Split` and `StrLeft`, get the mode as
their last argument if the script does not give one: `90`, the sum of the header, `00`. For `Binary` this is 0, except for `StrComp` and `StrCompare`, which get 2.

#### Files

The values stand in front, then `05` and the number:

| Number | Statement or function |
|---|---|
| `00`, `25` | `Open` with name, mode, number of the file and length (`80` without one); `25` with `Charset` behind it |
| `01`, `02` | `Close` (`80` for all), `Reset` |
| `03`, `04`, `05` | `Print #`, `Print #` with `;` or `,` at the end, `Write #`; the number of the values follows |
| `06`, `12`, `13`, `14` | `Put`, `Get`, `Input #` with the number of the values, `Line Input #` |
| `07`, `09`, `0F`, `10` | `Width #`, `Seek`, `Lock`, `Unlock` (from 0 to 0 for the whole file) |
| `08`, `0A` to `0E`, `11`, `15` | `FileCopy`, `ChDir`, `ChDrive`, `MkDir`, `RmDir`, `Kill`, `Name`, `SetFileAttr` |
| `16` to `1E` | `EOF`, `FileAttr`, `FileDateTime`, `FileLen`, `FreeFile`, `GetFileAttr`, `Loc`, `LOF`, `Seek` |
| `1F`, `20`, `24` | `Input$`, `InputB$`, `InputBP$` |
| `21`, `22`, `23` | `CurDir$`, `CurDrive$`, `Dir$` |

The mode of `Open` is 1 `Random`, 2 `Binary`, 3 `Input`, 4 `Output`, 5 `Append`, or 0 if none is given; plus `0x10` for reading and `0x20` for writing with `Access`; plus `0x100` for `Shared`, `0x200` for `Lock Read`, `0x300`
for `Lock Write` and `0x400` for both.

#### Properties outside of classes

A `Property Get` or `Property Set` of the script has the same [two records of kind 9](#classes-and-types) as one in a class, in the scope of the procedures and with 0 instead of the position of the class. The flags are `0x408` and `0x608`,
with `0x10` more if it is public and `0x800` if it has parameters; the flag 8 is missing for a part that is not in the source. Both parts need the same flags, type and parameters.
Reading it is a call of a function with the position of the first record: `29` … `23`. Setting it is `29` with the position of the second record, the value, the parameters, and `21`, or `22` behind `Set`.
From a library, both have the record `23` with the position of the library instead of that of a class.

- Within both parts, the name is always the variable with the value, so Notes refuses `P()` and `P(1)` there.
- `P(0)` is the first value of a variant if `P` has no parameters. `Call P` is refused.
- If a property without `Property Set` stands behind the procedure that uses it, Notes does not know its class there. It refuses `P.Save` or makes other code for it. `compile_script` refuses this.

#### Names of procedures for variables

A variable, constant, parameter or `ForAll` in a procedure can have the name of another procedure and hides it there. Notes refuses it if the procedure is used in front of the declaration.

#### Texts that are changed in place

`Mid(t, 2, 3) = "x"` loads the address of the text, the start and the length as `Long` (`80` if there is no length) and the new text as a `String`; `06 05` follows. It is `06 06` for `MidB`. `LSet` and `RSet` only
load the address and the text, and have `06 04` and `06 09`. The text can be a variable, an element, a member of an object or type, or an item, whose address is `52`, or `53` … `28` for one of its values.
Notes refuses properties, constants and numbers.

#### Constants as texts

A constant that is used as a text is stored as that text. `True` and `False` are always written in English, and whole numbers without separators. All others follow the settings of Windows: with German ones, `1.5` is stored as `1,5`. From 10<sup>15</sup>
(`Single`: 10<sup>7</sup>) on, numbers have an exponent. `compile_script` refuses both.

Notes compiles `Set v = CVar(x)` if `v` is a variant and `x` is not declared as an object. When it runs, it is always error 13, also if `x` has an object.

#### With

`With` makes a variable of the procedure without a name (flags `0x8002`, name `FFFF`), with the type of the object, or a variant if this is not known; for `Me` it is always a variant. The code is that of `Set` of
this variable, of the statements, which use it like any other object, and of `Set` to `Nothing`. `End With` has no mark of its own. An element behind the object is loaded with `6B`, also where `70` would be used otherwise.

#### Lines that go on

Statements with `:` between them are in the same line, so the second one has `1B`. A `:` at the end of a line does nothing.
The import from DXL is different: it changes the source before it compiles it. It writes most of these statements in lines of their own, and removes a `:` at the end, so
the lines behind it have other numbers there, also those that `Erl` returns. The stored source always fits the numbers.
The first statement of a procedure always has its line, also if it is the same as before.
Behind `Case`, a word with `:` is no label, and an `If` in one line ends at the next `:`.

A statement in several lines has the number of the line of the token that follows it. At the end of the statement, this is the line of its last token. So most
statements have the number of their last line, but these do not:

- `If` in one line has the line of `Then`. The first statement behind `Then` and behind `Else` has no mark. All others have one, and `Else` has one with the line of the token behind it.
- `Do` and `Loop` have the line of the token behind them.
- `Dim` with several `New` has a mark for each new object, with the line of the token behind it.

A text in `{}` or `||` can have several lines. They are joined with a line feed (`0A`), and the line of the statement is the last one. Directives such as `%REM` have no meaning in such a text. Notes refuses it
behind the `Then` of an `If` in one line, but not in the condition.

#### Arrays, lists and ForAll

The type of a variable has `0x2000` for an array and `0x4000` for a list. An array has the position of its bounds at `0x10` of its variable:

| Offset | Bounds |
|---:|---|
| 0 | `u16` `0x0E`, `u16` 0 |
| 4 | `u16` number of dimensions, 0 for an array without bounds; `u16` size of an element |
| 8 | `u16` type and class of the elements, 4 zero bytes |
| `0x10` | for each dimension, `u16` first index and number of elements; 4 zero bytes without bounds |

`Option Base` changes the first index. The variable of an array without bounds has the flag 8. An array of a library only has the number of dimensions, and that is the number with which the script uses it first.

| Code | Instruction |
|---|---|
| `67`, `6A`, `69` | load an element: variables of the script, of a procedure, parameters. The indexes are in front, as `Integer` or, for a list, as `String`; the position of the variable follows |
| `6C`, `6F`, `6E` | its address |
| `68`, `6D` | element of an own variable of the class: value, address |
| `6B`, `70` | the same, of another object, which is on the stack |
| `71`, `72` | `ReDim`, `ReDim Preserve`: the first and the last index of each dimension, address, instruction, position of the variable |
| `73`, `75` | the same for a variant: `u8` number of dimensions and type. The type is 8 if none is given |
| `74`, `76` | the same with objects: `u8` number of dimensions, `u16` position of the class |
| `77` | `Erase` |
| `78`, `79` | `IsElement`, `ListTag` |
| `46`, `5A` | value and address of the variable of a `ForAll` |

`ForAll` loads the whole array, list or variant; `35`, the position of the variable and the distance behind the loop follow. At the end stand `37`, the position and the distance back to the beginning.

#### Classes and types

A `Type` has `0x54` bytes and a class `0x5C`. They are in the scope of the classes. Both begin like other declarations and have the scope of their members at `0x10`.

| Offset | Type | Class |
|---:|---|---|
| 0 | `0x0A`; flags: 4 with a `String` in it, 8 with another type in it, `0x10` public | `0x0B`; flag `0x10` public |
| `0x4C` | size, rounded up to the alignment | size, rounded up to 4 |
| `0x4E` | alignment of the largest member; a variant has 24 bytes and the alignment 8, `Currency` the alignment 4 | |
| `0x50` | size of the members without gaps | |
| `0x52` | | position of the base class; its size is the place of the first own variable |
| `0x54` | | positions of `New` and `Delete`, number of parameters of `New` |

- **Variables** have the flags `0x13`, or 3 if they are private; methods likewise. In a class, variables are private if nothing else is said, and methods are public.
- **Properties** have two records of kind 9, one directly behind the other: `Get` with `0x41B`, `Set` with `0x61B` (private: `0x40B`, `0x603`), and `0x800` more if they have parameters.
  Both are there, also if only one is in the source; the other one has no flag 8. Only `Get` is in the scope. `Set` has one more parameter, the value.
- **`New` and `Delete`** are always there. Without a source, they only consist of `1D`, or of a call of the method of the base class. An own `New` calls that of the base class first, with
  the arguments behind its parameters or with its own; an own `Delete` calls it at the end.

| Code | Instruction |
|---|---|
| `45` | `Me` |
| `59`, `63` | value and address of an own variable, with its type and offset; `48`, `5C` with its position |
| `4D`, `5F` | variable of the object on the stack: value, address; `4C` loads an object in it to use its members |
| `2A` | `New`, with the position of the class and the number of arguments |
| `2F`, `30`, `2C` | method of the same object, of the base class (`Base..Method`), of another object |
| `2D`, `2E` | read and set a property |
| `D1` | `Delete` |

- An object that is passed as its base class, or the other way round, needs `9E`, `22 00` and the position of the class. `Me` does not need this.
- **`Set` for a property** passes the object as the first argument. An object of a related class of Notes needs `9E`, `23 00` and the position of the class, and an item is read with the type of the property.
  If the property has parameters and the object comes from `New`, Notes leaves out the parameters. This looks like a fault of Notes, so `compile_script` refuses it.
- **The name of the class itself.** `C..Method` in the class `C` calls its own method, like the name of a base class calls that of the base class.
- **Names of results.** In `Function f`, `Me.f` and `Me.f()` are the variable of the result, and `Me.f(1)` is a call. Notes decides about `Call Me.f()` in another way
  the first time than later: the first `Call` of the whole script with this form is a call, and all later ones use the variable. This looks like a fault of Notes. `compile_script` makes the same bytes.
  A method can have the name of a function or statement of the language, such as `Left` or `Date`, but then it needs `Me` or an object in front, also where it sets its result.
  Outside of classes, Notes refuses such a name for a procedure or parameter. A member hides public names of libraries and constants of the classes of Notes in all methods, also in those in front of it. It also refuses `ReDim e.m(1)` if `e` is the element of a `ForAll`.
  If a `Property Get` without `Property Set` stands behind `Function f`, and its result is used there, Notes also takes `x.p.f` for the result of `f`. `compile_script` refuses this.
- **From libraries.** A class or type has `u16` `0x26` or `0x25`, the position of the library, the position of the class there and `u16` 0 in front. It has no flag `0x10`, but `0x40`, and belongs to the scope at `0xF4` of
  the header. It is added at its first use, followed by its base classes, `New` and `Delete`. Members are only added when they are used first: `1C`, `1D`, `20` (array), `21` (procedure) and `23` (property), each with the position of the class and of the member there.
- **Libraries behind libraries.** If a class or variable of a library needs a class of a library that this one does not load itself, the record of the
  library points to the one that needed the class.

#### Evaluate and Execute

A formula is compiled with the script if it stands there alone as a text: `Evaluate("@Now")`, but not `Evaluate(("@Now"))`, a constant or `"@N" & "ow"`. Notes refuses the script if this formula has a fault.
The compiled form is that of [items with formulas](#compiled-formulas). All of them are in part 7, each with a padding to 4 bytes. The padding has random values, so these objects are not
always the same; `compile_script` writes zeros.

Each `Evaluate` has a declaration of 8 bytes, which counts as a symbol, in the order of the code: `u16` `0x14`, `u16` offset in the part, `u16` length, `u16` `0x0A00`. Without a compiled formula, the offset and the length are 0.

The code is the text of the formula, but only if it is not compiled; then the document, `80` (none), `81` (`Nothing`) or `45` (`Me`); then `D4` and the position of the declaration. `Execute` is the text and `D5`. As
statements, both are followed by `31`. The result of `Evaluate` is a variant, and that of `Execute` an `Integer`.
Any object can stand in the place of the document. An item in this place is `55`, with the type `0x0E09` and without a class.

**What Notes does with it.** Notes runs the compiled form, also if it belongs to another text than the one that is stored. It refused a library with
"Error loading USE or USELSX module" whose names were in another order and whose header had a wrong number of parts. For an agent with these faults, it
did what the stored text says, without a message. So an agent that runs does not prove that its compiled form is right.

## Rich text / CD stream

- Every item of type `0x0001` holds a sequence of complete CD records of its own. Long fields are spread over
  several items of the same name; their records are concatenated. Tables can cross item boundaries, too.
- Record framing: `[sig:u8][0xFF][u16 len]` (4 bytes), `[sig:u8][0x00][u32 len]` (6 bytes) or
  `[sig:u8][len:u8]` (2 bytes). `len` includes the header; records are aligned to even boundaries.
- `CDTEXT` (`0x85`): 4-byte FONTID, then LMBCS. NUL stands for a line break. A record is a run of text in one
  style, not a paragraph.
- FONTID: typeface, attributes (1 bold, 2 italic, 4 underlined, 8 struck through, `0x10` superscript, `0x20`
  subscript), color, size in points. Default in Notes: `01 00 00 0A`. [Details](#fonts-and-colors).
- Notes writes records of at most 16,128 bytes and items of up to 30,908 bytes. The items have the flags
  `000B` and are numbered in the last but one byte of the descriptor.
- `CDPARAGRAPH` (`0x81`) starts a paragraph.
- Paragraph style `82 FF`: `u16` number, alignment, line spacing, space before and after, left margin, right margin (0 =
  edge of the window), margin of the first line, number of tab stops; 20 `u16` tab stops; `u16` flags, `u32` kinds of the
  tab stops (2 bits each: 0 left, 1 right, 2 decimal, 3 centered), `u16` further flags. Tab stops count from the same edge
  as the margins; decimal ones can be negative. `83 04` with the number applies the style from here on; number 0 needs no
  definition. Lengths are in twips (1/1440 inch). [Details](#paragraphs-and-lists).
- Tables: `0xA3` begin, `0xA4` cell, `0xA5` end; [details](#tables).
- Images: header `0x7D` (`u16` type, width, height; `u32` size, number of segments), segments `0x7C` (`u16`
  data size, `u16` segment size, data). Size and number of segments can both be zero although segments follow.
  Headers with size zero and no segments are common and contain no image. [Details](#pictures).
- File hotspots `0xA9` with type 4 only give a name; the bytes are in the `$FILE` object.
- Notes does not list empty placeholder items (flag `0x0100`) as rich text.

### Fonts and colors

- Typefaces: 0 Times, 1 Helvetica, 4 Courier. From 5 on, the number is looked up in the field `$Fonts`: record `8B FF`,
  `u16` count, then 34 bytes each: number, family, name filled up with zeros.
- Colors by number: 0 black, 1 white, 2 red, 3 green, 4 blue, 5 magenta, 6 yellow, 7 cyan, 8 to 13 the same from red on but
  dark, 14 gray, 15 light gray. The others up to 239 are in [colors.rs](../crates/nsf-core/src/colors.rs). Next to an exact
  color, Notes stores the number of the most similar one.
- Exact color: `D2 08` after the text it belongs to, both enclosed by `DD 06` and `DE 06`: `u16` flags, red, green, blue,
  0. Flags: 1 = color given, 4 = none, 8 = color of the system; `0x8000`, `0x4000` and `0x2000` mark the text in yellow,
  pink or blue. With `0x10`, a second color with the same structure follows, for a gradient.
- Shadow: `C3 FF` in front of the text it belongs to, 4 bytes like the font of a text, with these bits in the attributes:
  `0x80` shadow, `0x90` embossed, `0xA0` engraved.

### Paragraphs and lists

- Alignment: 0 left, 1 right, 2 justified, 3 centered, 4 without line breaks. Line spacing: 0 single, 1 one and a half,
  2 double. Space before and after is counted in half lines.
- A left margin of 1,440 stands for no indentation. In a table, margins count from the left edge of the cell.
- A definition with 78 bytes or more has a second word of flags at 66 that says how each margin is given: 4, `0x10`, `0x40` as a
  length and 8, `0x20`, `0x80` in percent, for left, first line and right; `0x100`, `0x200`, `0x400` stand for the default (one inch on the
  left, nothing on the right). Six words hold the values, length and percent for each. A new definition of Notes has `0x0794`.
- If the flags contain `0x8000`, more of them follow at 78: `u32` 1, then `u32` with 1 hidden when embedded and 2 hidden on
  mobile devices.
- Flags: 1 new page, `0x0010` hidden when reading, `0x0020` when editing, `0x0040` when printing, `0x0400` bullets,
  `0x0800` hidden by a formula, `0x1000` numbers, `0x2000` hidden in the preview, `0x8000` hidden in Notes.
- The formula that hides paragraphs is in the record `BB FF`: `u16` number of the style, 8 bytes, the compiled formula. It
  also exists without the flag `0x0800` and has no effect then. It comes directly after the definition `82 FF` of its style.
- Styles can share a formula: `BC 06`, `u16` number of the style with the formula, `u16` number of the style that uses it, too.
- Designer gives styles new numbers when it saves a form.
- Hidden paragraphs do not count in lists, and lists go on after them. A row of a table in which all cells have only
  hidden contents is not shown, nor is a table that has only such rows. The style of the paragraph with the table itself
  does not matter.
- Further flags: 1 hidden in the browser, 8 margins in percent. Together with bullets: 2 box with a check mark, `0x2000`
  empty box, `0x0800` circle, `0x1000` square. Together with numbers: `0x1800` A, `0x1802` a, `0x0802` I, `0x1002` i.
- Numbers go on at the same indentation, also over deeper paragraphs and with another kind of number. Any other
  paragraph that is not indented further makes them start at 1 again. The numbers are not stored.

### Sections, pop-ups and lines

- Section: `AD FF` with type 12, title `AC FF` (`u32` flags, 2 = expanded; FONTID; with the flag `0x04000000` a `u16`
  color; title with a zero byte, or a compiled formula with the flag `0x2000`), the exact color of the line in `D2 08`,
  the contents, `AE 02`. Bits 28 to 30 of the flags are the kind of the border: 0 shadow, 1 none, 2 single, 3 double, 4 triple, 5 two lines, 6 window title,
  7 gradient, or a tab or diagonal tab with 1 or 2 in `62`, which follows `D2 08`. Other flags: 4 only in the preview; `0x10`, `0x20`, `0x40`, `0x80` expanded and `0x100` to
  `0x800` collapsed when reading, in the preview, when editing and when printing; `0x4000` no title when expanded. The title and the
  contents are paragraphs of their own; the end is in the last paragraph, with `DE` and `00 00 AE 00`. Type 13 has controlled access, and the field for it behind the title. Sections can be nested. If the paragraph with the title is hidden, Notes shows the
  contents without a section.
- Pop-up: `A9 FF` with type 22 or 1 and the text to show, the visible text, `AA 02`. With the flag `0x0010` or
  `0x00040000` it is a formula.
- Computed text: `A9 FF` with type 1, the flag `0x00040000` and the compiled formula, an empty text whose font and color
  apply to the result, `AA 02`. Elements of a list are separated by a comma and a space.
  In forms, `DD` with `00 00 AD FF` is in front of it and `DE` with `00 00 AE 00` behind it. `7A FF` behind the empty text has the attributes
  for HTML as for buttons.
- Subform: an empty text, `DD` with `00 00 AD FF`, `71 FF` with the name (`u16` 3 at 4, `u16` `0x18` at 6, `u16` length at 8, name at 30), `AD FF`
  with type 14, the flags 8 and the name with a zero byte, `AE 02`, `DE` with `00 00 AE 00` and an empty text, all in a paragraph of
  its own. If a formula selects it, `71 FF` is missing and `AD FF` has the flags `0x18` and the formula. Older forms have `7E FF` and `7F 02`.
- Image: `DD` with `01 00 99 00`, `99 00` as in [pictures](#pictures), `7D 00`, `CA FF` alternate text, `76 FF` caption, `DF`, `E0`, `F6 FF`
  resource, `7A FF` attributes for HTML, and `DE` with `01 00 99 00`; all but the first two can be missing. Images with their own contents have
  `7C 00` behind `7D 00` instead of `F6 FF`. Older ones lack `DD` and `DE`; Notes ignores the attributes for HTML then.
  - `99 00`: the `u16` at 16 is 1 if the size counts, and the byte at 19 has `0x02` if text flows around the image.
  - `DF`: `u16` 1 middle, 2 top, 5 bottom. `E0`: `u16` 1 at the left, 2 at the right; without it, the text is at both sides, with `DF` 2.
  - `76 FF`: `u16` length, place at 2 (0 below, 1 center), font at 3, color at 7, text at 24.
  - `F6 FF`: flags at 0 (1 formula), `u16` 3 at 4, `u16` `0x13` at 6, `u16` length at 8, name or formula at 30.
  - Areas to click on: `DD` with `01 00 F4 FF` right behind the image, `F4 FF`, each area between `DD` and `DE` with `01 00 F5 FF`, and `DE`.
- Horizontal rule: `C9 FF` with `u32` flags (1 color, 2 second color, 4 width in percent, 8 without 3D shading), `u16` width, `u16` height in
  twips, and two `u16` color numbers. With a color, `DD` with `01 00 C9 FF` is in front of it, and `D2` with the exact colors and `DE` behind it. The usual
  height is 105.
- Button: `DD` with `00 00 AD FF`, `A9 FF` or `AD FF` with type 3 and the formula or LotusScript, `AB FF` with the button, records with its look,
  `AA 02` or `AE 02`, and `DE` with `00 00 AE 00`. Contents of `AB FF`:

  | Offset | Contents |
  |---|---|
  | 0 | `u16`: `0002` no wrapping, `0100` right to left, `1000` rounded, `2000` square; width: 0 at most, `0200` fixed, `0400` at least, `0800` as the label, `4800` characters |
  | 2 | `u16` width in twips or characters |
  | 4 | `u16` height when it was last shown; 0 for new ones |
  | 6 | `u16` greatest number of lines, if the width is `at most` |
  | 8 | FONTID of the label. The color of the system does not exist: DXL with it is imported as black |
  | 12 | label |

  Behind it are, if they are needed, `D2` with the exact color of the font, `72` with the background (`01 00`, red, green, blue, 0; `09` = color
  of the system, `05 00 FF FF FF 00` = none), `62` (at 8: 1 OK, 2 cancel, 4 help; at 9: bit 0 = default button) and `7A FF` with the HTML
  attributes: six `u16` lengths for ID, class, style, title, other attributes and name, the texts from 22.
  In some old forms, buttons have no `AA 02`, `AE 02` and `DE`. `B1 FF` has the compiled LotusScript. Scripts of events in JavaScript follow in their own records.
- Anchor: `CB FF`, `u16` length, `u32` 0, name. A link to it has the address `#name`.
- Line: `C9 FF`, `u32` flags (1 = has a color, 2 = gradient, 4 = width in percent, 8 = no shadow), `u16` width and height in
  twips. The exact color follows in `D2 08`.

### Hotspots in forms

Action hotspots, pop-ups and links in forms, subforms, pages and help documents have the same records around them: `DD 06` `0000 ADFF` in front, `DE 06` `0000 AE00` behind. In 40 templates of Notes, this is
so for all 4,000. In between, in this order:

| Hotspot | Begin | End |
|---|---|---|
| action | `AD FF` type 2, flags `0x1C` with a formula or without code, `0x10C` with LotusScript, `0x20000C` with JavaScript; `B1 FF` with the compiled script; events; `F2 FF` with the frame | `AE 02`, [languages](#languages-of-events) |
| pop-up | `A9 FF` type 1 (click) or 22 (mouse over), flags `0x0C`, or `0x1C` with a formula; then the text with a zero byte, lines end with `0A` | `AA 02` |
| link | `7E FF` type 32, flags 8; `F6 FF` with the target; `F2 FF` with the frame, 8 zeros without one | `7F 02` |
| link to a fixed address | the same, but with `AD FF` type 11, flags `0x1008`, with the address behind `F6 FF` | `AE 02` |

- Designer writes the frame of a link to a fixed address behind `AD FF`, the import of DXL in front of it. Without a frame, Designer leaves out `F2 FF`.
- Hotspots cannot be nested: when Designer saves, it ends the outer one in front of the inner one, and the text behind the inner one belongs to none.
- Flag 8 stands for "no border", `0x100000` for a highlighted pop-up.
- `7A FF` with the attributes for HTML is directly in front of the end.
- Links to documents, views and databases have the IDs in `F6 FF`: `u32` flags 2, `u16` 2, `u16` class (1 document, 2 view, 5 database), `u16` 0, `u16` lengths of server and comment at 10 and 12, both texts from 22, then
  the same 40 bytes as in `92 FF`. Designer writes them so, always with the database: without it, Notes looks for the document in another database.
- Designer keeps the IDs of links in the field `$FormLinks` of the form or page, built like `$Links` of documents.
- A link by its number in it has `DD 06` `0000 91FF`, `91 FF`, `F2 FF`, `DE 06` `0000 91FF` in front of its contents.
- The import of DXL refuses a highlighted action hotspot, and leaves out the attributes for HTML of pop-ups and links.

### Links

Link to an address, as Notes writes it when importing DXL. `len` is the length of the address without its zero byte:

| Record | Contents after the header |
|---|---|
| `DD 06` | `0000 ADFF`: begin of the link |
| `7E FF` | `20 00 08 00 00 00 00 00` |
| `F6 FF` | `u32` 0, `u32` 1, `u16` `len + 1`, 12 zeros, address, zero byte |
| `F2 FF` | 8 zeros |
| `AD FF` | `u16` type 11, `u32` flags `0x1008`, `u16` `len`, address, zero byte |
| `DD 06`, `85 FF`, `D2 08`, `DE 06` | begin (`0000 85FF`), text, color (`01 00`, red, green, blue, 0), end |
| `AE 02`, `DE 06` | end of the link (`0000 AE00`) |

The flag `0x0008` stands for "no border", `0x1000` for an address.

If a formula computes the address, the first `u32` of `F6 FF` is 1 and the compiled formula is in the place of the address.
There is no record `AD FF`, and the link ends with `7F 02`.

Link to a document, as `AppendDocLink` writes it: `AD FF` (type 11, no data), an empty text, `92 FF`, the text, `AE 02`. The
record `92 FF` contains the replica ID of the database (8 bytes), the universal IDs of the view and of the document (16 bytes
each, zero if there is none) and a comment with a zero byte. The DXL import writes `91 FF` instead, with a `u16` number and a
comment; the number selects an entry of the same 40 bytes in the field `$Links` (`u16` count, then the entries).

Links to documents can have a record `F6 FF` in front, too: `u32` 0, `u16` 2, `u16` 1, 4 zeros, `u16` length of the
comment @12, 8 zeros, comment, `u16` number in `$Links`. If the target in `F6 FF` differs from the one in the link itself,
Notes uses the one in `F6 FF`, for addresses as well.

### Pictures

An empty text, `99 00`, `7D 00`, the segments `7C 00` and another empty text.

- Graphic record `99 00`: `u16` width and height to show the picture in, in twips, or 0 for its own size; 12 zeros; `u16` 1
  if a size is given; `01 00 00 00`.
- A segment holds up to 10,240 bytes of the file. With an odd number a zero byte follows, which the second length and the
  length of the record include. Segments of one picture can be spread over several items.
- Type in the header: 1 GIF, 2 JPEG, 3 bitmap. PNG has type 3 as well and a further record `52 14` after the header:
  `u16` 4, `u32` size, `u32` number of segments, 8 zeros.
- Description: `CA FF` after the segments, `u16` length, 6 zeros, text.

**Old format.** After the graphic record there can be drawings for other systems (`9A 00` to `A0 00`), and then a bitmap:
`95 00`, `C5 00` (optional), the segments `96 00`, `97 00`, and `98 00` if there are patterns. The description can follow.

- `95 00`: 16 bytes that do not matter here, `u16` width and height in pixels, `u16` bits per pixel (1, 8 or 16), two
  `u16` about the samples, `u16` number of segments, colors and patterns.
- `97 00`: 3 bytes (red, green, blue) for each color. Without this table, 1 bit per pixel is black (0) and white (1). Notes
  shows numbers without a color in black.
- `98 00`: 24 bytes for each pattern. Only the first 8 count: the color numbers of 8 pixels.
- `C5 00`: 4 bytes, then the colors that are transparent, 3 bytes each.
- `96 00`: 8 zeros, `u16` number of lines, `u16` size, the packed lines. A line starts at a byte. The upper two bits of a
  code tell what follows, the others are a count: 0 = as many bytes as they are, 3 = one byte that is repeated. The code
  `40` is followed by the number of repetitions and the number of a pattern. Other codes did not occur.

### Tables

A paragraph `81 02` with a style of its own, then `FB FF`, `A3 0E`, the cells and `A5 06` with 4 zeros. A new
paragraph follows.

- `FB FF`: `u32` flags (1 = width by the columns, `0x40` = as wide as the window), `u8` rows, `u8` columns, 14 zeros, two
  colors, `01`, 11 zeros.
- `A3 0E`: `u16` left margin, space between cells horizontally and vertically, two zeros, flags (1 = columns have shares
  of the width, 2 = borders of version 4).
- `A4 12`: `u8` row, `u8` column, `u16` left and right edge, `u16` share of the width in 1/28,800, `u8` borders (2 bits per
  side), `u8` 2, `u16` borders (4 bits per side), `u8` rows and `u8` columns that the cell covers, `u16` color.
- The contents of a cell start with `81 02` and a paragraph style whose margins lie 15 twips inside the left and 20 inside
  the right edge. All cells of a column share it. An empty cell has an empty text.
- Flags of a cell, the second `u8` after the share: 1 = has a color, 2 = 4 bits per side for the borders, 4 and 8 = covered
  by a merged cell, `0x10` = gradient from top to bottom, with `0x40` from left to right, `0x20` = contents in the middle,
  `0x80` = at the bottom.
- The borders are in the order left, right, top, bottom, the left one in the lowest bits. They are widths in pixels up to
  10, 0 for no line; the 2 bits have at most 2. Of the lines between two cells, 99% have the same width in both cells in the
  local databases. The client does not show a line that only the left or the upper cell has.
- The contents of merged cells are in the last one, at the bottom right. It also has the number of rows and columns, and
  its left edge is the one of the first column that it covers, or of the last one if the table has a fixed width. The covered cells stay in the table with an empty text: those
  in the last row have the flag 4, those above it the flag 8. The client only shows them as one cell if the space between
  cells in `A3 0E` is large enough: 40 and 60 twips work, as in the tables of Notes; with 20 and 20 all cells of the grid
  appear, with the contents in the last one.
- The exact color of a cell, `D3 08`, follows its contents and is structured like `D2 08`, for a gradient with both colors
  in one record, `D3 0E`. `FB FF` has the color of the borders at offset 28 of its contents, which applies with the flag
  `0x20`.
- Colors of the whole table: the flags of `A3 0E` tell which cells have the first of the two colors in `FB FF` (3 bytes at
  offset 20 and 24): `0x6F80` all, `0x0800` every second row, `0x0400` every second column (both from the second one on),
  `0x0080` left column and top row, `0x0200` left column, `0x2000` right column and top row, `0x4000` right column,
  `0x0100` top row. The others have the second color. A color of the cell itself comes first. For merged cells, the last
  row and column that they cover count.
- Frame around a table: `DD 06`, `FB FF`, `FC FF`, `DE 06`, then `A3 0E`. `DD` and `DE` contain `01 00 FB FF`. `FC FF`:
  `u32` 0, `u16` style (0 none, 1 solid, 2 double, 3 inset, 4 outset, 5 ridge, 6 groove, 7 dotted, 8 dashed), `u16`
  width for each side, `u32` 0, `u16` 1 for a shadow, `u16` width of the shadow (12 if there is none), `u16` inner and
  `u16` outer distance for each side, color (`01 00`, red, green, blue, 0; all zeros for the default), 10 zeros. All
  sizes are in pixels. The order of the sides is top, left, bottom, right. A shadow without a frame has the style 0 and
  the width 0.
- Records in front of a table that needs more than `FB FF`, all between `DD 06` and `DE 06`: `FB FF`, `5C FF`, `FC FF`, `5B FF` (an image as the
  frame), `7A FF` (attributes for HTML).
- More in `FB FF`: flags 2 = text around it, 8 = a field selects the row, `0x10` = spacing of version 4, `0x80` = with tabs, `0x100`, `0x200`, `0x400` =
  tabs at the left, bottom, right. +6: a bit for each column with a fixed width; +14: `u16` how rows are shown (1 next row by a click, 2 by time,
  3 by time once, 4 tabs, 5 by a field, 6 by a click with a transition, 8 captions); +16: least height in twips; +34: length of the HTML ID, which
  follows at +40.
- More flags of `A3 0E`: `0x40` one row at a time, `0x1000` centered, `0x20` at the right, `0x8000` text goes on in the next cell, 8 and 4
  lines as a ridge and a groove. +6 and +8: the space between columns and rows, if it is not 40 and 60 twips.
- `5C FF`, 44, 52 or 58 bytes: +0 a bit for each column that is as wide as its contents, +8 tabs of equal width, +10 first tab in pixels,
  +36 size of the part with the font, +44 font of the tabs, +48 its RGB value, +52 its color in 6 bytes.
- Behind `A3 0E`: `E2`, the least height, then `E1 0C`, the time until the next row in milliseconds.
- Behind the contents of a cell, in this order: `E3 FF` name of the row, `E3 FF` label of the row or tab, `E8 FF` transition, `D3 08` color,
  `78 FF` image, `EE FF` how it is repeated, `57` header of a column (1) or row (2), `7B FF` attributes for HTML. `E3 FF` has 128 bytes with the
  text, and at +134 `u16` 1 for the name and 2 for the label. The names and labels are in the first cell of the row.
- A table inside of a table has the records `CF`, `D0` and `D1` instead of `A3`, `A4` and `A5`. Its left margin and the edges
  of its cells count from the edge of the window, as in the outer table. A text, if only an empty one, comes before it in
  the cell. The paragraph style in front of it has the edges of the table as its margins and the flags `86 01`, then 4
  zeros, `54 85`, 12 zeros, `01 00 00 00 04 00 00 00`. Without them, the DXL export gives the right edge as a margin. In the
  templates of Notes, up to 7 tables are inside of each other.

## Attachments

A `$FILE` item describes the file; its bytes are in an object of their own.

`$FILE` value: type word 3 @0, object type @2 (0 = file; the bits `0xE000` are flags), RRV ID of the object
`u32` @4, name length @8, host type @10 (mask `0x0F00`), compression @12 (mask `0x000F`: 0 none, 1 Huffman,
2 LZ1), file attribute @14, flags @16, original size `u32` @18, created and modified (TIMEDATE) @22 and @30,
name (LMBCS) @38. A `$FILE` item with a different type word does not describe a file.

**Encryption:** item flag `0x0010`, which is not in the SDK, means "encrypted". `ITEM_SEAL` (`0x0002`)
only means "seal along when encrypting" and is also set for every unencrypted attachment.

**Object record** (reached through the RRV entry as a file position): signature `0x001B` @0, total size `u32`
@2, SHA-1 as 40 hexadecimal digits @24, length as 8 hexadecimal digits @64, data from @115. SHA-1 and length
apply to the **stored**, that is possibly compressed, data. For empty files the field is zero. The other header
fields: the note class @6 (`u16`); `0x80` @10, with data `0x81`, with LZ1 `0x91`; 1
@22 if the record would be longer than a page without compression; 8 @97 if there is data; `FF FF` @99; otherwise
zero. Unlike summary buckets, these records have no nibble layer.

The record occupies whole consecutive pages, without alignment and also across 8 MB boundaries (observed up to
20 MB). Its ID comes from an RRV bucket of its own: file offset `0x14` is its page, `0x18` the next ID, `0x1C`
(`u16`) the number of free ones. When it is full, a new one follows with the next range behind all existing
ones, as for documents. Every file has an object of its own, even with the same contents. The `$FILE` item has
the flags `0x0007`, a padding byte follows the name, and the note has the flag `0x0004`.

**Link in rich text:** hotspot record `A9 FF`, `u16` length, `u16` type 4 (file), `u32` flags (`9`), `u16`
length of the names, then the name in the item and the displayed one, both with a zero byte. What is visible
follows, and `AA 02` as the end. Notes writes a graphic with an icon (`99 00`, then `95`, `96`, `97`, `98`) and the
name as text. The graphic record `99 00` is required: without it the Notes client reports a corrupted
attachment and inserts an icon itself. A GIF picture (`7D 00`, `7C 00`) as the icon works as well, and even a graphic record
without a picture. Without a link, Notes shows the file below the document.

**Older header:** databases that an old version of Notes created keep a shorter header for their objects, also for those
that a current Notes adds: 22 bytes, `07 00`, `u32` size +2, class +6, without a check value. The contents are the same.
Offsets in objects that are given in this document count from the start of the longer header (115 bytes).

**Removing a file:** the `$FILE` item goes, the RRV entry of the object becomes `7FFFFFFF 00000000`, and its pages are
free. The other `$FILE` items keep their numbers among items of the same name; a new file gets the highest number
plus 1. With the last file the note flag `0x0004` goes. If the file is removed through its rich text field, Notes also
removes everything from the hotspot record to its `AA 02`, but no paragraph record before or after it, and a field that is
then empty. If it is removed through the document, the link stays.

**Huffman:** `u32` sum of all original bytes, then blocks of a `u16` table size, the tree (`i16` pairs) and
code bits, most significant bit first. Node `n` has the entries `2n` (bit 1) and `2n+1` (bit 0); `-m` leads to
node `m`, 0–255 is a byte, 256 ends the block. The next block starts at the byte boundary.

**LZ1:** sequence of chunks of a `u32` stored size, `u32` original size, `u16` flags (1 compressed, 2 unchanged,
4 last chunk) and data. Chunks are independent and have 16,384 original bytes. Codes, most significant bit first:

| Bits | Meaning |
|---|---|
| `0` + 8 | byte |
| `10` + 7 | distance 1–128 |
| `11` + 11, first three bits not `111` | distance 129–1920 |
| `11111` + 12 | distance from 1921; twelve ones end the chunk |

The length follows every distance: 4 bits `k`. 0–7 means `k + 2`; for 8–11, 4 bits follow for
`10 + 16·(k−8)`, for 12–15, 8 bits follow for `74 + 256·(k−12)`. Repeated bytes can overlap the ones that they produce.

What Notes writes: a short rest at the end belongs to the chunk before it (up to 419 bytes observed, 1,616 are a chunk of
their own). A chunk is stored unchanged if compression saves less than about an eighth of it. The last byte of a chunk is
always a single byte, and distances are at most 4,766.

## MIME and mail header fields

- `TYPE_MIME_PART` is `0x0019`; `0x0018` is `TYPE_CALENDAR_FORMAT`.
- `MIME_PART` (20 bytes): `u16 version=2`, `u32 flags` +2 (1 boundary, 2 headers, 4 contents in the object, 8
  shared object), `u8 type` +6 (1 prolog, 2 body, 3 epilog, 4 retrieve info, 5 message), `u16` data length +8,
  boundary length +10, headers length +12. Boundary line, headers and data follow.
- Items of the same name form the message in their order: a prolog per multipart, a body per leaf, an epilog to
  close it. An embedded message (type 5) is followed by its parts without an end of its own.
- With flag 4 the data is only a file name; the contents are the `$FILE` of that name (for duplicates, for
  example, `x.002.bin`) and already decoded. Notes stores long texts as `mime.txt`, `mime.htm` or `mime.dat`. In signed
  messages, and for S/MIME, the file has the contents as they were sent, with their transfer encoding.
- Notes puts a part into a file if its boundary line, headers and data have 40,960 bytes or more together, and each
  attached file regardless of its size. Flags 4 and 8 are then both set. Pictures inside of the item are decoded as well:
  their transfer encoding is `binary`; that of a long text in a file is `8bit`.
- The boundary line of the first part in a container is `--` and the boundary with a line end. Those of the others and of
  the epilog begin with a line end, which ends the contents of the part before. The line end after the epilog is its data.
- In the `$FILE` item of a part, the value at +14 is 2, or 10 if the file is still encoded, and the name has no zero byte at its end. At +8 it has `0x0900` for
  texts and pictures of the message, and 0 for attached files. `@Attachments`, `@AttachmentNames`, `@AttachmentLengths` and
  `@AttachmentModifiedTimes` do not count files with `0x0900`.
- From a mail, Notes puts a part into a file if it is marked as `attachment`, if it has a name and is not marked as `inline`,
  or if it is too long. A part that is `inline` and has a name is decoded inside of the item. All others stay as sent.
- Notes sorts the headers of a part: the transfer encoding, unknown ones, then `Content-Type`, `-Disposition`, `-MD5`,
  `-Language`, `-Description`, `-ID`, `-Base` and `-Location`. In signed messages they keep their order.
- Text before the first part is the data of the prolog, text after the last one that of the epilog. A part without headers
  begins with an empty line. If the last boundary is missing, there is no epilog.
- A document with a message has the text `1` in `$NoteHasNativeMIME` if it was created through COM, and `1.0` in
  `MIME_Version`.
- When Notes converts a message to rich text, each picture of the HTML is also a file of the document; one without a name is
  called `C.png`.
- A file is removed by `MIMEEntity.Remove` with its part. `EmbeddedObject.Remove` only removes the `$FILE` item and leaves a
  part without contents. Notes can neither show nor convert a message that has no text and no file.
- `TYPE_RFC822_TEXT` (`0x0502`), 14-byte header: `u16 14`, `u32 flags` (mask 7: 0 address, 1 date, 2 text; 0x10
  list), `u16` lengths of the Notes value +6, the name +8, the delimiter +10 and the original text +12. The
  Notes value (LMBCS, TIMEDATE or text list), name, delimiter and original follow.
- Names of header fields: `-` becomes `_`, other special characters `$` and two hexadecimal digits. Known ones differ:
  `To` `SendTo`, `Cc` `CopyTo`, `Bcc` `BlindCopyTo`, `Reply-To` `ReplyTo`, `Date` `PostedDate`, `Expiry-Date` `ExpireDate`,
  `Reply-By` `ReplyDate`, `Message-ID` `$MessageID`, `X-Mailer` `$Mailer`, `X-Newsreader` `$Newsreader`, `X-Priority`
  `DeliveryPriority`, `Sensitivity` `$KeepPrivate`, `Body` `$BodyHeader`; `List-…` keeps its `-`. Only known ones are in the
  summary.
- Of repeated header fields, Notes keeps all addresses and `Received`, and the last one of others. Of
  `Authentication-Results`, `Received-SPF` and `DKIM-Signature` it keeps the first one, and the others as text in
  `ExtraHeaders00001`.
- A mail that is turned into a document has the text `1` in `$SMTPNotFromNotes`, and in `$NoteContainsIcal` if it has a
  `text/calendar` part.
- For the internet, Notes writes the header fields in the order of the items, with name, delimiter and original text. That of
  a date has no line end. The parts follow with boundary, headers and data; a part that is stored decoded is encoded again.
- In an address book, documents with `Type` `Person` have their names in `FullName`, those with `Group` in `ListName`. The
  internet address is in `InternetAddress`. In a personal address book, `MailAddress` can have the internet address, which
  Notes then copies to `InternetAddress`, or the name in Notes with its domain; `FullName` can be empty.
- Of the HTML in a mail from the internet, the Notes client ignores the style sheet in the head and shows the styles of the
  elements. When Notes converts such a mail to rich text, it takes the borders and colors of tables only from the attributes
  `border` and `bgcolor`. A `border-width` of 0 in the style of the table removes them.
- In a mail with rich text, `INetFrom`, `INetSendTo`, `INetCopyTo` and `INetBlindCopyTo` can have the internet addresses for
  the names, `.` if there is none. If `Principal` differs from `From`, it is the `From` of the internet, and `From` the
  `Sender`. `Importance` is `1` for high, `2` for normal and `3` for low.
- When encrypting, Notes replaces every MIME item with a `$SealData` item; the header fields stay readable.

## Encrypted databases

In the two encrypted databases that were examined, the Info2 `trailer` is `0x81010000`, the RRV buckets do not begin with
`06 20`, and the contents of the buckets are not readable. File header, superblock, bucket map and field names can still be
read. The reader takes a database for encrypted if no note can be read and one of the first two signs is there.

After encryption was switched off in Notes, the list of documents in the file was only complete after `ncompact -c` or
`db.Compact()`.

# Knowledge gaps

This page lists what is not known about the format, what was not checked, and what is missing. The
[format notes](format-notes.md) only contain what was measured, the [verification](validation.md) shows how.

- [Unknown parts of the format](#unknown-parts-of-the-format)
- [Seen but not explained](#seen-but-not-explained)
- [Not checked](#not-checked)
- [Not implemented](#not-implemented)

## Unknown parts of the format

| Structure | What is known | What is missing | Consequence |
|---|---|---|---|
| Last `u32` of Information2 (`trailer`) | 0 in all readable databases, `0x81010000` in two encrypted ones, once `0x81030000` after encryption was switched off and before the database was compacted | its meaning | an encrypted database cannot be told from a badly damaged one |
| Encryption of databases, documents and fields | which items and files are encrypted | method and keys | contents cannot be read |
| Constants in the file header and in the index tables | the same in all databases examined | their meaning | `create_database` writes them as they are |
| Counter at `0x3D4` in the file header | increases when Notes opens and writes to a file again | its meaning | the writer leaves it as it is; Notes accepts that |
| Index of names | position, structure of its pages, what its entries contain | hash function, which elements Notes enters | the writer does not add entries but has Notes build the index anew |
| Non-summary bucket map with several pages (very large ODS 43 files) | maps with one page | the layout; no file was available | such values are reported as unread |
| List of responses in an object of its own (from response 15,794 on) | when Notes creates it | its layout | the writer refuses such documents |
| Field names with characters outside CP850 | they can be read | how Notes converts them to lower case for its hash table | the writer refuses them as new names |
| `$ACLDigest` | 16 bytes, not MD5, SHA-1 or SHA-256 of the list or its parts | how it is computed | the writer leaves it out; Notes accepts that |
| Bytes 3 to 5 of `IconBitmap` | differ between databases | their meaning | the writer keeps them, and uses `01 00 00` for a new icon |
| Bytes 22 to 25 of the access control list | `01 00 00 00` or `01 06 00 00` if Notes saved the list | their meaning | the writer keeps them, and uses zeros for a new list |
| Header of an attachment object | the values for uncompressed files and for LZ1 | the meaning of most fields | files are never compressed with Huffman |
| Shared MIME parts and MIME parts of type 4 | how they are marked | their contents; no file was available | reported as not supported |
| Size up to which values stay in the note record | up to 408 bytes in small records, no longer from 448 on; more in large ones | the exact rule | the writer uses 400 bytes; Notes accepts that |
| Objects of views (`$Collection`, `$ViewContainer`) | rows, columns, sortings, totals, times, checksum and pages | some fields with the same value everywhere; how Notes changes single rows | an index is always written as a whole; Notes accepts that |
| Index of a view in version `0x0072` (seen in `AgentRunner.nsf` and `defaultdesigns.ntf`) | trees start with `EE BB`; positions in `$Collection` differ | the layout of the nodes | reported as not supported |
| Objects of folders (`$FolderObject`, `$FolderIDTable`) | their types | their contents | not copied; Notes creates them |

## Seen but not explained

- **One item of type `0x0100`** has a different value in Notes and in the reader. It is in a converted database, which
  was not edited before.
- **One field name** in `bookmark.nsf` and `bookmark.ntf` (number 707) is empty. Whether Notes shows a name there was not
  examined.
- **Databases for IMAP and for news** have the same bit in the file header. Where Notes stores the difference is not known. The program shows both as `type: proxy`.
- **Bit `01` at `0x2D1`** in the file header is set by the option 104 of `NotesDatabase.SetOption`, which has no description. `$LargeSummary` with the text `0` is written by the dialog of the
  database properties, which has no field for it.
- **"Allow more fields"** (`7` in `$Flags`): what Notes changes in the file when it is switched is not known, so it cannot be changed.
- **`$POID`** in script libraries, some agents and outlines is a time that Notes adds or sets anew when it refreshes the
  design. Its purpose is not known; the writer takes over the value of the source.
- **Design refresh with other universal IDs:** if the elements of a database have other universal IDs than those of the
  template, `DesignRefresh` of Notes replaced forms by new notes, but ended with the error `0x0242` (`ERR_SPECIAL_ID`) in
  all four databases tried. The cause is not known. The writer keeps the existing note in this case.
- **838 date fields** of the test databases have no value in the export. Almost all of them consist of zero bytes; what
  Notes means by that is not known.

- **Categories:** if a document has the same category in two spellings, such as `Contacts` and `contacts`, Notes shows
  sometimes the first and sometimes the last one. The calculation takes the last one. The same is true for separate
  entries that are equal in the sense of the sorting; there, the calculation takes the first one.
- **Unicode sorting:** the order of some characters is not known, among them emoji, all others above U+FFFF and Chinese
  characters from U+9FCD on. The calculation refuses views with such a character in a sorted column.
- **Sorting without prefixes:** the C API has a flag that ignores prefixes if there is a list of them. It changed nothing
  in any test, not even with `Re:` in the mail template of Notes. It is not known where such a list could be defined. The
  calculation ignores the flag.
- **Order of texts:** it was measured in German Notes only. Other languages can have another one.
- **Letters behind another script:** if case does not matter, Notes contradicts itself for `Жa` and `Жä`: it says that
  each of them is greater than the other one. The same happens with `Жa` and `Жá` if accents do not matter either. The
  place of such texts in a view depends on how Notes built it. The calculation takes `ä` as `ae` and `á` as `a`.
- **Line feeds:** some programs store the byte `0A` in a text instead of the line break `00`. Notes sorts it like a
  character, the calculation like a line break.
- **Columns with `@UserName`:** where the user name is empty, Notes stores a value without a type and the writer an empty
  text. Notes shows both in the same way.
- **Formulas:** `@Sort` in Notes changes the order of equal elements in a way that was not found out. `@Text` with the
  format `F` shows wrong digits for numbers from 10<sup>15</sup> on; the library shows the right ones.

## Not checked

Reading:

- Versions other than ODS 20, 43, 52 and 55. For ODS 20 only two small templates were available.
- Attachments moved out to DAOS.
- Files written by Notes on other systems than Windows.
- Formulas in Notes with other regional settings than German ones, and in other languages.
- `@GetCurrentTimeZone` on a computer that is set to UTC. The library returns the text that follows from the list of time
  zones in Windows 11.
- Views that several users see differently, such as private ones, and views with reader fields on a server.
- Whether the HTML pages look like the Notes client. They were compared with the HTML that Notes itself creates. For
  sections with a hidden title, this HTML is the only evidence.

- Many JavaScript libraries for the server. Only ten were available, all in templates.
- Design whose source was removed (hidden design).

Writing:

- **Other versions of Notes:** all checks were made with Notes 14.5 on Windows.
- **Domino servers:** none was available. This includes the replication with a server, and what a server does with a
  database without an access control list or with a list that has no signature.
- **Database properties** for servers, such as those for browsers, DAOS, transaction logging and automatic view updates: they are stored as Notes does, but what they cause was not seen.
- **Very large databases:** the largest one had 12,210 documents. The writer supports 512 directory entries in the index
  of universal IDs; how many documents fit into them was not measured.
- **Signed documents:** whether Notes still accepts the signature after a file was attached or removed.
- **Full-text index** and **unread marks** after changes.
- **Databases with a raised limit for summary data** (16 MB according to HCL). The writer keeps to the lower limits.
- **Expired notes in the trash:** when and how Notes removes them.
- **Damaged superblocks:** how Notes falls back to an older copy.
- **Privileges of old Notes versions** in the access control list. No list examined had any.

## Not implemented

These functions are missing. What the existing ones refuse is listed under
[limits when writing](usage.md#limits-when-writing).

- Show or change the publishing date for CD-ROMs, archiving on a server, the full-text index and "Move views out of database". A document that is opened in browsers can only be read, not chosen.
- Write the details of the simple actions for mails and for changing fields by form as files.
- Decrypt contents; change encrypted documents and signed fields.
- Write the index of a view with a partial hierarchy in which parents are missing.
- Calculate views of documents that are in no folder with a partial hierarchy if parents are missing. It is not known
  whether private folders of other users count for such views.
- Calculate views with unique keys that have responses in a hierarchy or documents with several keys. Notes shows other
  documents after it builds the same index again.
- Calculate views with a category column that is combined in pairs with a list, or with subcategories in front of a category
  that is a constant or in a column without rows for them (`0x20`).
- Calculate a partial hierarchy with responses to a response whose own parent is not in the database. Whether Notes shows
  them depends on the order in which the documents were saved; the exact rule is not known.
- Run the formulas of buttons, and those that hide fields and paragraphs of forms.
- Functions that need the client, the server or other documents, such as `@DbLookup`, `@Prompt`, `@Command`,
  `@Environment` or `@UserRoles`. Programs that use the library can supply them (`FormulaDocument`).
- Other functions without a calculation: `@Abstract`, `@Certificate`, `@Password`, `@Unique` without arguments, and those
  about the hierarchy in a view (`@AllDescendants`, `@DocLevel`) outside of view columns. The library reports each function
  that it does not support.
- `@Now` with keywords, such as `[ServerTime]`.
- `@GetCurrentTimeZone` for other zones than UTC and that of Germany, and `@TimeZoneToText` for other zones or with other
  formats than `S`.
- Names of folders for `@WhichFolders` in columns. Notes shows an empty text in local databases, with its mail template and
  with other designs, and so does this library. Not examined are databases on a server, and those with the mail template and
  folder references.
- Show right, centered and decimal tab stops, the borders of sections and the 3D shading of lines in the HTML pages. All tab
  stops are treated as left ones.
- Show old Notes bitmaps with 16 bits per pixel, and drawings (Windows metafiles and others) without a bitmap. No such bitmap
  was found, and Notes does not export one that was made as a test.
- In documents, write pictures in the background of tables, and frames that differ from side to side.
- Take over the fields that other Notes systems send in `X-Notes-Item`; the import leaves them out.
- Move design elements to the trash, restore or delete them there; change a trash with more than 1,700 notes.
- Show what a link leads to if Notes made it from DXL by a number without an entry in `$Links`, as in framesets.
- Remove JavaScript of an event of an action; show actions for swiping on mobile devices.
- In images of forms: their frames, areas to click on, images of other databases, adding embedded images, and attributes of horizontal rules
  for browsers.
- Show and change what the [text format of the design](design-text.md#what-the-text-does-not-contain) does not contain.
- Read and write private views and folders.
- Agents after an import from DXL and after saving in Designer differ in `$AssistType` and in letters of `$Flags`. Both run; what else Notes does with these
  values is not known.
- In the properties of forms: OLE objects of a certain class, and the data connection.
- `$HeaderArea` differs from the counted paragraphs of the header in two forms of the mail template and in one of `events4.ntf`. The reason is not known.
- Make folders calendars, and calculate the 16 old color numbers of views exactly as
  Notes does for every color. In 10 of 80 colors, another similar number is written. It only counts where the exact color is missing.
- In forms, add group schedulers and sections with controlled access, and change the look of group schedulers. Applets, OLE objects and the other elements of older versions are only kept.
- In fields of forms: what a field of the type rich text lite can contain, and the types `rich text lite` and `formula` for new fields.
- In tables of forms: change the image of a frame, and let a
  text go on in the next cell. In 3 of 1,500 tables of the mail
  template, Notes exports another width of a column than the one stored in the first row; the reason is not known.
- In the styles of forms: show text effects and highlighted text. In
  20 of 12,800 paragraphs of six templates, the margin of the first line differs from the DXL export of Notes; the reason is not known.
- [Suggest in LotusScript](usage.md#suggest-names-in-lotusscript) the members of OLE objects and the names of parameters in the classes of Notes; for [Java](usage.md#suggest-java-in-lotusscript), the classes in the directory `ndext` of Notes, those of Notes with Java 8, and the members of objects from other script libraries.
- Compile all of LotusScript without Notes. `compile_script` in `nsf-writer` makes the same bytes as Notes for a part of the language
  ([format](format-notes.md#compiled-lotusscript)), and the program [uses it](usage.md#compile-lotusscript) for changed scripts. All else is refused with the line and the reason:
  - directives except `%If`, `%REM` and `%INCLUDE`, and `%If Defined(…)`; `With` in a static procedure, which Notes compiles wrongly; an empty line behind a `Next a, b _` that goes on there; `IMESetMode 1` as a statement
  - `Sin`, `Cos`, `Tan`, `Atn`, `Exp` and similar functions of a constant, except for a few values such as 0 and 1, as the last digit that Notes stores cannot be foretold; with a variable, they are compiled
  - constants in `Atn2`, in some uses of `Int`, `Fix`, `Fraction` and `TypeName`, on both sides of `Like`, and as `Single` or `Currency` in calculations; some [comparisons of texts](format-notes.md#calculations-with-constants) with results of functions
  - `IsA` with some values in parentheses; a parameter without a type in `Declare … Lib` behind `DefInt` and similar statements; `.Member` as an argument without a `With` around it
  - constants as the document of `Evaluate`; a formula that the
    [formula compiler](format-notes.md#compiled-formulas) refuses
  - classes that other programs add with `UseLSX`, except for those of `"*javacon"`; also `UseLSX "njavacon"`, and classes for Java in front of the `UseLSX` or `Use` that brings them
  - an object from `New` for a property with parameters, where Notes forgets the parameters; members of a property that is in no class and has no `Property Set`, if it is used in front of its source, where Notes looks for them in the
    wrong place
  - in classes: a member that is used before the variable of its type is declared, and some calls through the name of the function that is running, where Notes takes the result instead
  - members of `Button`, `Field`, `Navigator` and other classes of design elements; events of a variant. The compiler knows 1,666 members of the classes of Notes 14.5, but there may
    be more, as Notes does not list them: they were found by their names. The meaning of the flag `0x8000` of some classes and methods is not known
  - `%INCLUDE` of a file with a full path or outside of the [given folders](usage.md#compile-lotusscript), or with letters beyond ASCII in its texts; constants that become a text as numbers with decimals or an exponent, dates and times, as they depend on the settings of
    Windows; jumps over more than 32,000 bytes of code
  - from script libraries: `ReDim` of an array with several dimensions, and procedures with a type that is not known, also if
    only one of their local variables has it; spaces around the name behind `Use`
  - names with letters beyond `U+017F` that are not Cyrillic, and with signs such as `€`; in texts, all letters are possible
  - more than 64 KB of code, declarations or variables in one script
- In JavaScript, find names that do not exist, and what only the older engine of the Notes client refuses. Mistakes in regular expressions are not found, either.
- Find all mistakes in LotusScript. The [check](usage.md#check-lotusscript-and-javascript-while-typing) reports about 87 % of what Notes refuses ([measured](validation.md#check-of-lotusscript)).
  It does not find, for example:
  - wrong types of arguments and assignments in many cases, such as an object of a wrong class behind a member that is not fully known
  - in classes: members and types that are used before their declaration, where Notes refuses the script. In rare cases the compiler of Notes itself stops there, and nothing warns of this
  - names of classes that other programs add with `UseLSX`; methods and properties of Java classes, which Notes only looks for when the script runs
  - constants that become too large in a calculation, and limits for the size of a script
- Which element Notes opens if there are [several with the same name](usage.md#elements-in-several-languages) in different languages, and which shared column or shared action it then takes for a view or form. This was not tried.
- [The preview](usage.md#show-a-database-in-the-browser) with a Notes ID that has a password, and with other versions of the client than 14.5.
- Change the language of images, files, style sheets and script libraries in the exported files, as these have no place for it.
- Check all names in expressions of XPages without `javascript:`, as the runtime takes an unknown one as empty. For a list, such as in a repeat control, it is not known what its rows are.
- Build Java files outside of `java/`, as their classes are design elements of their own.
- Read the plugins of an update site on a server that is only known by its address. Plugins that were installed on a Domino server were not there for a test; those of a client were.
- Compare the features of update sites, and see from a server which plugins its `notes.ini` or an update site database loads (`OSGI_HTTP_DYNAMIC_BUNDLES`). The comparison shows what the files have.
- In columns of views: own images for icons, the profile document with the colors of users, and colors of texts outside of the 240 of Notes. Whether Designer keeps the names of the fonts was not
  tested.
- Formulas with
  functions about the place of a row such as `@DocNumber` are refused.
- When a formula is compiled, empty statements (`a;;b`) are left out, and some unusual texts that Notes accepts are refused:
  `SELECT` within an expression, `(x) := 1` and `\` in a keyword.
- Build XPages with a Notes client before 14.5.1: this has not been tested. Neither has an archive that Designer stored; the one of the test was imported by Notes.
- Sign without an installed Notes client. The format of the ID file and the calculation of the signature are not documented.
- Sign the hotspots of a form one by one. How Notes asks for the password of an ID while `sign_design` or `nsf-lens sign` runs was not seen: in
  the tests, it did not have to. Neither was tested with a Notes client with 32 bits, or one that is installed for several users.
- Create the states of an image one by one for browsers (`$ImageData0000` and so on). Whether browsers show such an image
  correctly without them was not checked.
- Replace the larger icon (`$DBIcon`) if a database has several images of this name.
- The history of the access control list if the regional settings have the year first: the form of the date is not known.
  After a role is deleted, Notes also writes lines for entries that did not have it; the writer does not.
- Write formats other than ODS 55. This is a decision: Notes converts older databases
  ([how](usage.md#writing-with-nsf-writer)).

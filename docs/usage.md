# Usage

This page describes all commands for reading and writing, and their limits. For a quick start see
the [README](../README.md).

- [Reading with `nsf-lens`](#reading-with-nsf-lens)
- [Writing with `nsf-writer`](#writing-with-nsf-writer)
- [Limits when reading](#limits-when-reading)
- [Limits when writing](#limits-when-writing)

## Reading with `nsf-lens`

| Command | Purpose |
|---|---|
| `inspect <file>` | structure, version and state of a database |
| `check <file>...` | check several databases, one line per file |
| `notes <file>` | list notes |
| `show <file> <note-id>` | show the fields and rich text of a note |
| `fields <file>` | all field names of the database |
| `acl <file>` | show the access control list |
| `views <file>` | list views and folders |
| `view <file> <name>` | show the rows of a view or folder |
| `export <file>` | write documents as JSON |
| `html <file> <folder>` | write documents as pages for the browser |
| `attachments <file>` | list or save attached files |
| `images <file>` | list or save images from rich text |
| `mime <file>` | list or save the parts of MIME mails |
| `mails <file> <folder>` | write mails as `.eml` files for other mail programs |
| `design <file> <folder>` | write forms, views, agents and other design elements as text files |
| `plugins [<file>] --from <place>` | show the Eclipse plugins that the Java code of a database can use, or compare those of several places |
| `java-project <file> <folder>` | write the Java files as a project for Visual Studio Code or Eclipse |
| `java-build <folder>` | compile the changed Java files of such a project into the working copy |
| `build <file> --from <place>` | compile the changed XPages, custom controls and Java files of a working copy |
| `sign <file> --from <place>` | sign the changed elements of a working copy with your Notes ID |

`nsf-lens <command> --help` shows all options. All commands except `fields`, `export`, `html`,
`mails`, `design`, `java-project`, `java-build`, `build` and `sign` accept `--json`; `export` always writes JSON.

**Note IDs** are listed by `notes` in hexadecimal. `nsf-lens` expects them with `0x`, for example
`0x8FA`; without `0x` the number is decimal.

### List and show notes

```powershell
nsf-lens notes database.nsf --documents-only --limit 100
nsf-lens show database.nsf 0x8FA --full-body --max-chars 0
```

- Without `--limit`, `notes` shows 30 entries. `--documents-only` leaves out design elements.
- `show` shortens long values to 240 characters; `--max-chars 0` turns that off. `--full-body` prints
  the whole rich text instead of a preview.
- Formulas are shown as source text.
- In rich text, a tab separates the cells of a table and a line break its rows.
- For each link, `show` prints a line with its text and its target: an address, or the IDs of document, view and database.

### Views and folders

```powershell
nsf-lens views database.nsf
nsf-lens view database.nsf Customers
nsf-lens view database.nsf 0x14A --sorting 1 --json
nsf-lens view database.nsf Customers --calculate --region german
nsf-lens view database.nsf Customers --design
```

Notes stores the rows of a view when it is opened. `view` shows these rows with their column values. With `--calculate`, or
if there are no stored rows, it calculates them from the design of the view and the documents. The database is not changed.
The view is given by its name, an alias or its note ID.

- `views` shows for each view the number of rows, or `no stored index` if Notes has not opened it in this file.
- If documents or the view were changed after the last update, `views` shows `may be outdated`, and `view` prints a
  warning. Rows can then be missing or outdated; `--calculate` shows the current ones. The same applies to views with
  `@Now`, `@Today`, `@Yesterday` or `@Tomorrow` in a formula, whose rows change with the time.
- The output has a line for each row, with tabs between the columns: position, note ID and values. Categories have no note
  ID, the last row of a view with totals is marked `total`. Responses have positions below their document, such as `2.1`.
  `missing` marks the place of a parent that is not in the database; it has responses below it, but no values.
- `--sorting` chooses one of the sortings that users get by clicking a column title; 0 is the normal one. Notes stores the
  rows of some of them only after their first use. Until then, they are calculated.
- `--region` (`us` or `german`) says how calculated formulas convert numbers and times, and `--user` which name `@UserName`
  returns. Notes takes both from the user who opens the view. Without them, the American form, UTC and an empty name are used.
- If a column needs a function that is not supported, `view` prints a warning and the values are missing. If the selection
  or a sorted column needs it, the view is not calculated.
- `--design` shows the selection formula and, for each column, its name, title, order, other properties and formula, also the one that hides it, instead
  of the rows. This also works for folders and for views that cannot be calculated.
- Functions about the place of a row, such as `@DocNumber`, have the text that Notes shows if all rows are expanded.
- Hidden columns are only in the output of `--json` and `--design`. `--json` also has the universal IDs, the time of the last
  update and, for each column, name, title and kind of total. Percentages are parts of 1. Values that the formula could
  not calculate are `null`. `calculated` tells where the rows come from, and `warnings` has the texts of the warnings.

### Search with a formula

```powershell
nsf-lens search database.nsf 'Form = "Order" & Total > 1000'
nsf-lens search database.nsf 'Form = "Order"' --column Customer --column 'With tax := Total * 1.2' --column @Created
```

This lists the documents for which the formula is true, by note ID. The formula is that of the selection of a view; `SELECT` can
be left out. Windows PowerShell before version 7.3 needs `\"` in place of `"` within it. Each `--column` adds a field or a formula to the output, which can have a title and `:=` before
it; without it, the form is shown.

- Profile documents and documents in the trash are not searched, as in Notes.
- `@AllChildren` and `@AllDescendants` add responses: `SELECT Form = "Topic" | @AllDescendants`.
- Numbers and dates in the formula are written as in the USA, or with `--region german` as in Germany. This also decides how
  numbers and dates become text. `--user` gives the name that `@UserName` returns.
- If the formula uses a function that is not supported, there is no result. If a column does, a warning says so, and its values
  are missing.
- With `--json`, lists are arrays, and errors are `null`.

### Compare databases

```powershell
nsf-lens compare old.nsf new.nsf
nsf-lens compare old.nsf new.nsf --ignore '$Revisions' --ignore '$UpdatedBy' --json
```

This shows what was removed (`-`), added (`+`) or changed (`~`) from the first to the second database:

```text
documents: 1 removed, 1 added, 1 changed, 38 the same
- 0x8FE  Order  Garden chairs
+ 0x90A  Order  Desk
~ 0x8F6  Order  Shelves
    Total: 250 -> 270
    file offer.pdf: (missing) -> 7845 bytes
design: 0 removed, 0 added, 1 changed, 59 the same
~ 0x122  views  Orders
    Orders.txt: 223 bytes -> 319 bytes
    - column 1: Total "Total" (width 10)
    + column 1: Total "Sum" (width 14, right)
access control list: the same
```

- Documents belong together if they have the same universal ID. This is so in replicas and in copies of the file, but not in
  a copy that Notes makes with "New Copy". What is in the trash counts as removed.
- Design elements belong together if they have the same kind, name and language, so a database can also be compared with its template. The language is
  shown behind the name: `Order (de)`. If both databases have only one element with the name, it is the same one, even if its language was changed.
  For changed elements, the files that `nsf-lens design` writes are compared. If they are the same, the names of the other items
  that differ are shown, for example `$Body` for the layout of a form.
- Attached files are compared by their contents. `--ignore` leaves out a field.
- Times, signatures and who changed a design element do not count, nor do the indexes of views.
- The exit code is 0 if everything is the same, 1 if there are differences, and 2 if there is an error, for example if a file
  cannot be read. All other commands end with 1 if there is an error. Wrong arguments give 2 for every command.

### Tables for spreadsheets

```powershell
nsf-lens view database.nsf Customers --csv customers.csv --region german
nsf-lens search database.nsf 'Form = "Order"' --column Customer --column Total --csv orders.csv
```

`--csv` writes the documents of a view or a search into a new file that Excel and other programs open as a table.

- With `--region german`, there are semicolons between the columns and commas in numbers, as Excel expects it on a German
  computer. Without it, these are commas and points. Dates look like `2026-12-24 13:05:00` in both cases, which Excel recognizes.
  They are in the time zone of the region: UTC, or Central European Time.
- The first column has the note IDs. From a view, the file gets the columns that are not hidden. It has no rows for categories
  and totals, but each document has the values of its categories.
- Several values are in one cell with `; ` between them. Errors leave the cell empty.
- Excel would calculate a text that starts with `=`, `+`, `-` or `@`, also after spaces. Such texts and titles, and those that
  start with a tab or a carriage return, get a `'` in front, so `-5` as a text becomes `'-5`. Numbers and dates stay as they are.

### Export as JSON

```powershell
nsf-lens export database.nsf --output documents.json
```

This exports all documents that are not deleted and not in the trash. `--all-notes` adds these, design elements and
deletion stubs. `nsf-lens notes` marks what is in the trash with `TRASH`.
Rich text is listed per field under the key `rich_text`. Its `links` have the `text`, a `description` and a `kind`:

| `kind` | Further keys |
|---|---|
| `url` | `url` |
| `notes` | `database` (replica ID), `view` and `document` (universal IDs); missing ones are `null` |
| `unknown` | none; the target is computed or not in the note |

### Export documents to edit them

```powershell
nsf-lens export database.nsf --plain --output documents.json
nsf-lens export database.nsf --plain --select 'Form = "Customer"' --output customers.json
```

With `--plain`, the file has only the fields with their values, so that people and programs can change it:

```json
[
  {
    "@unid": "5742C79853F78E58C1258ED8005D0679",
    "Form": "Customer",
    "Name": "Miller",
    "Revenue": 1200.5,
    "Tags": ["new", "important"],
    "Since": {"time": "2024-07-15"},
    "Managers": {"readers": ["CN=Jane Doe/O=Acme", "[Admin]"]},
    "Notes": {"rich_text": "First line\nSecond line"}
  }
]
```

[`import_documents`](#create-and-change-documents-from-json) brings the documents back, or into another database. All values:

| JSON | Value |
|---|---|
| `"text"`, `["a", "b"]` | text, list of texts |
| `42.5`, `[1, 2]` | number, list of numbers |
| `{"time": "2024-07-15"}`, `{"time": "14:30"}`, `{"time": "2024-07-15T14:30:00+02:00"}` | date, time of day, moment |
| `{"time": "2024-08-01/2024-08-14"}` | range; an array of such objects is a list |
| `{"names": "..."}`, `{"readers": [...]}`, `{"authors": [...]}` | users and groups: names, who may read, who may change the document |
| `{"rich_text": "..."}` | the text of rich text; with `"incomplete": true` if the field also has pictures, tables, links or the like |
| `{"long_text": "..."}` | text that does not count towards the document size |

- `@unid` is the universal ID, `@response_to` the one of the document that this is a response to.
- `@profile` marks a profile document. It is the name, or the name and the user: `["settings", "cn=jane doe/o=acme"]`. Notes
  stores both in lower case. `--profiles` instead of `--select` writes only these documents.
- `@files` names the attached files and `@omitted` the fields that have no such form, for example MIME contents and encrypted
  fields. Fields whose name starts with `@` are only named there, too, because such names are reserved in this file. Fields of
  Notes itself, with `$`, are left out.
- A list with one entry is written as a single value. To Notes, both are the same.

### Write HTML pages

```powershell
nsf-lens html database.nsf pages
nsf-lens html database.nsf pages --attachments
nsf-lens html database.nsf page --note 0x8FA
```

This writes a page `<note-id>.html` for each document that is not deleted and not in the trash, and an overview
`index.html`. The folder must be new or empty. `--note` writes only the page of this note.

The overview lists the documents by form, the newest first, with the date of their creation. Responses are below the
document they belong to, the oldest first; threads with more than 20 responses are closed at first. Profile documents
and others that Notes does not show in views are listed too.

- A page shows the rich text with its fonts, colors, lists, tables, sections, pictures and links, the text of a mail
  with its pictures, the names of the attached files, and below that the other fields. Fields whose name starts with `$`
  are left out.
- With `--attachments`, the attached files are saved as `files\<note-id>\<name>`, and the page has links to them: in the list
  of the files, and where the rich text shows the file. The files are saved unchanged. Open them with the same caution
  as attachments of a mail; also an HTML file, which can run scripts then.
- Links between the documents of the database lead to their pages. Links to other documents open the Notes client.
- The pages need no other files. They run no scripts and load nothing from the internet. HTML that comes from the
  database, for example a mail, is shown in a closed frame. Links in it do not work.
- Of a mail with several versions of its text, the HTML is shown. Pictures that are part of the mail are at their place in
  the text, or below it if the text does not refer to them. Pictures that the mail would load from the internet are missing.
- Paragraphs that Notes hides when reading, or that a formula hides, are in the page but not visible.
- Computed texts, titles of sections, pop-ups and addresses of links have the result of their formula. `--region` and
  `--user` have the same meaning as for [`view`](#views-and-folders). If a formula needs a function that is not
  supported, the page says so, shows the paragraph and has a remark in place of the text.
- If something cannot be read or saved, the page says so, and the command ends with an error. Encrypted fields are named
  in the page.

In the library, the function is `Database::rich_text_html`.

### Save attachments, images and MIME parts

```powershell
nsf-lens attachments database.nsf
nsf-lens attachments database.nsf --extract attachments --note 0x8FA
nsf-lens images database.nsf --extract images --documents-only
nsf-lens mime mail.nsf --extract mails
```

- Without `--extract` the command only lists, with size and SHA-256.
- With `--extract` it writes files to `<folder>\<note-id>\<name>`. The folder must be new or empty.
- `--note` selects a single note, `--documents-only` only documents.
- `mime` saves texts in their original character set. `show` and `export` convert them to UTF-8.
- Long names are shortened to 120 characters and 240 bytes, without their beginning. Characters that file names cannot have,
  and invisible ones that hide text or change its order, become `_`.
- If something cannot be read or saved, the command says so for each file and ends with an error. The rest is written.

### Save mails for other mail programs

```powershell
nsf-lens mails mail.nsf mails
nsf-lens mails mail.nsf letter --note 0x8FA
nsf-lens mails mail.nsf mails --address-book names.nsf
```

This writes a file `<note-id>.eml` for each mail that is not deleted and not in the trash. The folder must be new or empty.
Other documents are left out and counted. `--note` writes only this document, also if it is no mail. If it has no `Body`, the
first field with rich text is taken.

- A mail from the internet is written as it was received, with everything that Notes kept of it: the header fields, the
  texts, pictures and attached files. Signatures stay valid. Files that Notes stored decoded are encoded again.
- For a mail that was written in Notes, the header is made from its fields: sender, recipients, subject, dates, importance
  and message ID. Without a date in `PostedDate`, it is the time of the last change. A name such as `Eva Muster/Acme` gets the
  internet address if Notes stored it in the mail. Without one, other programs show the name but cannot answer. The command
  lists these names at the end.
- `--address-book` looks for the missing addresses in an address book, which is only read. It finds people by their full name
  or their Notes address, and groups that have an internet address. If several entries with different addresses have the
  same name, none is taken. The option can be repeated; the first address book has precedence.
- Its rich text becomes HTML as with [`html`](#write-html-pages), with the pictures and the attached files.
  Paragraphs that Notes hides are left out. The styles are written to each element, because many mail programs, also the
  Notes client, ignore the style sheet of a mail. `--region` and `--user` are for the formulas in the text.
- `Bcc` is written too if the document has it.
- Fields that a mail does not have, such as categories and folders, are not written.
- If something is missing in a mail, for example because it is encrypted by Notes, the command says so for each mail and ends
  with an error. The rest of the mail is written.

In the library, the function is `Database::mail`, with the type `AddressBook`.

### Write the design as files

```powershell
nsf-lens design database.nsf design
nsf-lens design database.nsf design --classes
```

This writes all design elements to a folder, which must be new or empty. It is meant for searching, for comparing two
databases or versions, for Git and for analysis by other programs. Images, style sheets, themes, other files,
XPages and Java files can be [written back](#write-edited-design-files).

| Folder | Contents |
|---|---|
| `forms`, `subforms`, `pages`, `shared-fields`, `shared-actions` | a `.txt` file each: text, fields, formulas and scripts |
| `views`, `folders`, `shared-columns` | a `.txt` file each: selection, columns, actions and scripts |
| `framesets` | a `.txt` file each: the [arrangement of the frames](design-text.md#framesets) and their formulas |
| `outlines` | a `.txt` file each: the [entries](design-text.md#outlines) and their formulas |
| `agents` | a `.txt` file each: [what starts it, on which documents it runs](design-text.md#agents), simple actions; the code in `.lss` (LotusScript), `.formula`, or the files of a Java agent |
| `script-libraries`, `database-script` | `.lss`, `.js` or `.jss` (JavaScript for the server); the files of a Java library |
| `xpages`, `custom-controls` | `.xsp`, for custom controls also `.xsp-config` with their properties |
| `java`, `themes` | the source of Java classes and themes, with their folders |
| `images`, `style-sheets`, `files`, `applets` and others | the files as they are, with their folders |
| `help` | the documents "About" and "Using" |
| `database` | the [properties of the database](design-text.md#database-properties) |

- `index.json` lists all elements with title, aliases, comment, language, IDs and files, for agents also what starts them and on
  which documents they run. `not_written` says what is missing in the files.
- The [text format](design-text.md) of the `.txt` files has a page of its own, also with what these files do not contain.
- `--classes` also writes the compiled classes of XPages and Java files, below `WEB-INF/classes`. `index.json` always lists
  them.
- The files do not depend on where an element is in the database, so two exports of the same design are the same. Only
  `index.json` has note IDs. Its `sha256` has the hash of each file, in the order of `files`, and `text_format` the state of the [text format](design-text.md).
- If two elements have the same title, such as [those in several languages](#elements-in-several-languages), the second file gets a number: `Order (2).txt`. Characters that file names cannot have become `_`.
- If something cannot be read or written, the command says so for each element and ends with an error. The rest is written.

In the library, the function is `Database::design_source`.

### Browse the design in Visual Studio Code

The [extension](../editors/vscode/README.md) shows the design of a database as a folder in the explorer, without writing files
to the disk. Files of working copies can be edited and saved. It starts the server of the next section itself.

The sections of a form, view or similar element can be collapsed with the arrow beside their heading, and all at once with `Ctrl+K Ctrl+8`. `Ctrl+K Ctrl+J` opens them again.

The view "Outline" and `Ctrl+Shift+O` list its sections, fields, buttons, actions and procedures. `Ctrl+click` on a name leads to its properties, or opens the subform, view, image or other element with this name.
[More](../editors/vscode/README.md#find-your-way-in-a-design-text)

### Show the plugins for XPages and Java

```powershell
nsf-lens plugins database.nsf --from "C:\Program Files\HCL\Notes"
nsf-lens plugins --from "C:\Program Files\HCL\Notes"
nsf-lens plugins database.nsf --from "C:\Program Files\HCL\Notes" --from updatesite.nsf --from extension.zip
```

XPages and Java code use classes from Eclipse plugins, those of Notes and those that were installed later on. With a database, the
command lists the plugins that its code can use, and the libraries for XPages that it needs. If something is missing, it says what,
and ends with an error, unless the database marks it as optional. Designer marks most of its own plugins so. Without a database, it lists all plugins and libraries.

- **`--from`** names a place with plugins, and can be given several times:
  - the program directory of a Notes client or Domino server, including what was installed there later on
  - an update site as a directory or ZIP archive, also one inside of another ZIP archive or directory
  - a database with an update site (`updatesite.ntf`), with the plugins attached to its documents. If Notes has encrypted the file on the disk, as it can for new local
    databases, make a copy without encryption first
- **What is needed** comes from the files `plugin.xml` and `WEB-INF/xsp.properties` (`xsp.library.depends`) of the database. As in Designer, a
  plugin brings along those that it passes on (`visibility:=reexport`), and its fragments.
- If a plugin is there in several versions, the newest one that fits is used. If the same version is at several places, the first place counts.
- `--unpack <folder>` writes the plugins from archives and databases to an empty directory, for programs that only read files.
- Nothing of the plugins is run. The name of a library is read from its class; if the class calculates the name, it is shown as unknown.

#### Compare a Notes client with update sites

```powershell
nsf-lens plugins database.nsf --compare --from "C:\Program Files\HCL\Notes" --from updatesite.nsf
nsf-lens plugins --compare --from "C:\Program Files\HCL\Notes" --from updatesite.nsf
```

Shows the versions at each place next to each other, for example to see what a client lacks, or whether the update site of a server has something newer:

```text
[1] C:\Program Files\HCL\Notes
[2] updatesite.nsf

libraries for XPages:  [1]          [2]
  org.example.library  1.0.0 (off)  2.0.0

switched off in Notes:  [1]          [2]
  org.example.core      1.0.0 (off)  2.0.0

not at every place:  [1]  [2]
  org.example.ui     -    2.0.0

the same at every place: 3 plugin(s)
part of Notes: 241 plugin(s)
```

- **With a database,** it compares all that has to be there so that the application runs. This is more than its code can use: also the plugins that other plugins need (`Require-Bundle`), and those with the packages that they
  take (`Import-Package`). Plugins that are only looked for at run time are not among them. To see these, compare without a database, which shows all plugins.
- **`(off)`** means that the plugin was installed, but its feature was disabled in Notes, under "Application Management". Notes does not load it then. If it loads another version of the same plugin that fits, the plugin is under "different versions".
- **`(does not fit)`** means that another plugin needs a different version.
- **At no place:** what is missing everywhere. This is an error at the end, as without `--compare`. A package that no plugin has is not reported, as it can come from Java.
- Plugins of Notes itself are only counted if the update sites do not have them, and so are those with the same version everywhere. `--json` has them all, with the plugins that need them.
- Nothing is installed or changed.

### Edit Java in Visual Studio Code

```powershell
nsf-lens java-project orders.work.nsf orders.work-java --from "C:\Program Files\HCL\Notes"
nsf-lens java-build orders.work-java
```

The [extension](../editors/vscode/README.md#java) does both with its commands. The tools for Java only work with real files, so `java-project` writes
the Java files and archives (`WEB-INF/lib/*.jar`) of a database to a directory, together with the settings for Visual Studio Code and Eclipse:

- **The class path** has the [plugins](#show-the-plugins-for-xpages-and-java) that the database can use. Packages that a plugin does not export are refused, as in Designer.
- **The version of Java** is the one of the Notes client. The settings of the compiler are those of the database. If it has none, new classes are for the same version as those that are in the database. Without any classes, they are for the Java of this client, and a server with an older version cannot run them.
- **Plugins from archives and databases**, and archives inside of plugins, are unpacked to `.nsf-lens/plugins`. Those of an installed client are used where they are.
- If the directory is already the project of this database, it is brought up to date. Files that were edited there stay, and the command names them.
  `.classpath` is always written again, the other settings only if they are missing.

The extension writes the files into the working copy when they are saved. `java-build` then does the same as [`build`](#build-xpages-and-java) there, with the plugins of the project.

- A new `.java` file in the project becomes a new element when it is saved with contents. To delete one, do it in the folder of the database.
- If a file or folder gets another name in the project, also by "Rename" for a class, the extension [renames it in the database](#rename-xpages-and-java), too.
- Only files in `java/` (`Code/Java` in Designer) are built. Those in other source folders, such as `files/WEB-INF/src`, can be edited, but their classes are built by Designer.

### Build XPages and Java

```powershell
nsf-lens build orders.work.nsf --from "C:\Program Files\HCL\Notes"
nsf-lens build orders.work.nsf --from "C:\Program Files\HCL\Notes" --from updatesite.nsf
```

Notes runs the compiled classes of XPages, custom controls and Java files. This command compiles those that were edited or created in a [working copy](#let-ai-programs-write), and
writes the classes into it. Designer is not necessary, but a Notes client is, which is only read. The extension has a button for it.

- **What is compiled:** the working copy is compared with the database that it was made from, which is next to it, or named with `--original`. Elements that use something changed
  are compiled as well, such as the XPages with an edited custom control. Without that database, or if the design was never built, everything is compiled.
- **Plugins** come from the same places as for [`plugins`](#show-the-plugins-for-xpages-and-java). One of them has to be a Notes client, whose Java compiles.
- **A mistake** is reported with its file and line, such as `xpages/home.xsp:12: Unknown property …`. Then nothing is written.
- **Signatures:** the written elements have none. Until you [sign the database](#sign-a-working-copy), Notes shows a security alert for each class.
- If the working copy is changed while the build runs, nothing is written. Start it again.
- As in Designer, code of the application can run during the build. Only build applications that you trust.
- The Notes client keeps classes in memory: restart it to see the new ones.
- **Try it in the browser:** [`nsf-lens preview`](#show-a-database-in-the-browser) shows the pages without Designer, after you have signed the database.

#### Pages in several languages

An application can have the texts of its pages in several languages, and the browser of a user decides which one is shown. Designer calls this localization. It is switched on
in the file `files/AppProperties/xspdesign.properties`:

```properties
xsp.sourceLocale=en
xsp.supportedLocales=de,fr
xsp.localize=1
```

- **The build creates the files for the languages** next to each page: `home.properties` with the texts of the page itself, and `home_de.properties` with those to translate. A text without
  a translation is marked there, as in `buttonSave/@value=[de| Save ]`. Write `Speichern` instead, and build again.
- **When a page changes,** the build adds new texts and removes those that are gone. Translations stay, also if the text in the page is another one now, so check these yourself.
- `home.properties` always has the texts of the page. What is changed there is replaced.
- Letters such as `ä` can be written as they are. They are stored as `\u00E4`, as Java expects it.
- A language that is not in `xsp.supportedLocales` has no effect, and the build says so.

#### Rename XPages and Java

In Visual Studio Code, rename the file in the folder of the database. AI programs use `rename_design_file`.

- **An XPage** takes the files with its languages along.
- **A custom control** has its name also in its properties and as a tag. All XPages and custom controls with `<xc:oldName>` get the new one.
- **A Java file** only gets another name or folder. Its `package` and `class` stay, so change them in the text. In a [Java project](#edit-java-in-visual-studio-code), use "Rename Symbol" on the name of the class instead: the Java extension changes the text and the file, and NSF-Lens the database.
- **Not changed** are other places with the old name, such as links to `/home.xsp`, the page that opens with the database, and Java code. They are listed.
- The element has no compiled classes until the next build, and it has to be [signed](#sign-a-working-copy) again.

### Sign a working copy

```powershell
nsf-lens sign orders.work.nsf --from "C:\Program Files\HCL\Notes"
```

The client does not run agents without a valid signature, and it asks before it runs other code without one. This command signs what was changed or is new in a [working copy](#let-ai-programs-write), with the ID that Notes uses at the moment.
It needs Windows and an installed Notes client, which makes the signatures. The extension has a command and a button for it.

- It lists the elements and asks before it signs them. **A signature lets the code run with your rights,** so only sign what you know. `--yes` skips the question.
- If the ID has a password, Notes asks for it. The program does not take a password.
- LotusScript that is not compiled yet is compiled by Notes before. If Notes finds mistakes in it, they are shown with their lines. Such an element can be signed, but it does not run.
- `--all` also renews the signatures that are valid, such as those of others.
- Each change of an element makes its signature invalid, so sign at the end, and after the [build](#build-xpages-and-java).
- Close the copy in Notes before. If something goes wrong, it stays as it was. Notes signs a second file next to it, such as `orders.work.signing-1234.nsf`. If the terminal is closed in the meantime, this file stays; the next start removes it.
- `--ini` names the `notes.ini`, if it is neither in the program folder of Notes nor in `%LOCALAPPDATA%\HCL\Notes\Data`.
- AI programs cannot sign: [`nsf-lens mcp`](#use-databases-with-ai-programs) has no tool for it.

[`sign_design`](#sign-design-elements) writes the signed database into a new file instead, and can sign single elements.

### Show a database in the browser

```powershell
nsf-lens preview orders.work.nsf --from "C:\Program Files\HCL\Notes"
nsf-lens preview orders.work.nsf --from "C:\Program Files\HCL\Notes" --page forms/Order.txt
```

Starts the web server that is a part of the Notes client, and opens the database in the browser. Neither Notes nor Designer has to run. XPages, forms, views, pages, framesets and agents can be shown.
This needs Windows, an installed Notes client and its Notes ID. The [extension](../editors/vscode/README.md#show-it-in-the-browser) has a button for it.

- **After a change,** press Enter in the terminal. The browser then shows the current state of the database. Ctrl+C ends the web server.
- **Another page:** `--page` names a file as [`design`](#write-the-design-as-files) writes it, or an address in the database such as `home.xsp?id=7`. In the running preview, enter it before you press Enter. Without it, the page is the one that
  the database opens, or else an XPage such as `home.xsp`, or a view.
- **The server shows a copy.** What you enter in the browser is not in your database, and it is gone at the next start and after each change of the database.
- **Sign first:** the web server refuses XPages and Java without a signature, with the error 403. [`sign`](#sign-a-working-copy) makes the signatures.
- **Access:** the access control list counts. Visitors without a name are `Anonymous`, or `-Default-` if there is no such entry. `--access reader` or another level gives them this access, only in the preview. There is no login with other names.
- **Its own data directory:** the server uses `%LOCALAPPDATA%\nsf-lens\preview`, or the directory of `--data`, and not the one of Notes. It has copies of the web files of the client and an empty address book. Other databases, such as
  those that `@DbLookup` reads, are not there. The first start takes longer, as the files are copied.
- **Plugins** for XPages are those of the web server of the client, in `domino\workspace\applications\eclipse` of the data directory of Notes, as in the preview of Designer. Those that were installed in Notes or Designer alone are not used.
- **Only for this computer:** the server refuses requests from others. The port is the first free one from 8193 on, or the one of `--port`.
- If the Notes ID has a password, Notes asks for it in the terminal. This was not tried.
- What the server says about mistakes is in the terminal, and everything is in `server.log` in its data directory.

### Check LotusScript and JavaScript while typing

```powershell
nsf-lens lsp
```

This server also [suggests names](#suggest-names-in-lotusscript) and shows the arguments of calls. It is for the [Language Server Protocol](https://microsoft.github.io/language-server-protocol/). An editor starts it and talks to it on the standard
input and output; it uses no network and changes nothing. The extension for Visual Studio Code does this itself. In other editors, enter this
command as the server for `.lss` files, with the language `lotusscript`, and for `.js`, `.jss` and `.xsp` files. Only the extension was tested.
[XPages](#write-xpages-with-suggestions-and-checks) need to know where the plugins are: `nsf-lens lsp --from "C:\Program Files\HCL\Notes"`.

In LotusScript, it reports what Notes would refuse to compile, with the place: wrong syntax, missing `End If`, unknown names with `Option Declare`, unknown properties and methods of
the classes of Notes, a wrong number of arguments, types that do not fit, and much more.

- **`Use`:** The names of script libraries are known, also those of libraries that they use themselves. For a script in a database, they come from the same database;
  a library that is not there is a mistake. For a file, the server looks for `<name>.lss` in the same directory and in `../script-libraries`, as
  [`nsf-lens design`](#write-the-design-as-files) writes them. If a library is not found there, a hint says so, and unknown names are not reported.
- **Java:** With `UseLSX "*javacon"` or a script library with Java code behind `Use`, the classes such as `JavaSession` are known with their methods. What a `JavaObject`
  has is not checked, as Notes only looks for it when the script runs. For a file, such a library is a directory with a `.jar` file, as `nsf-lens design` writes it.
- **`%INCLUDE`:** For a script in a file, the server looks in the same directory and in those below it. Then come the directories of `--include`, which can be given
  several times: `nsf-lens lsp --include "C:\Program Files\HCL\Notes"`. If the file is not found, a hint says so.
- Libraries that are open in the editor count with their unsaved text.
- In a file of a form or view, all scripts know the public names of the globals. Behind `%If`, only the parts for Windows are checked, as Notes compiles only these there.
- Hints also mark names that the server does not know, but that Notes could accept.
- It does not find [every mistake](knowledge-gaps.md), so Notes can still refuse a script without a message here.

**JavaScript** is only checked for its syntax: missing parentheses, texts without an end, words that are not possible, and so on. The first mistake of each script is
reported. Unknown names are not, as pages and libraries can add them.

- In texts of forms, views and similar elements, each section with JavaScript is a script of its own. `.js` files are checked in a database and in
  directories with the name `script-libraries`, others can have more than browsers know.
- The browser has the JavaScript of today. The engine of the Notes client is older, so it can still refuse such a script.
- For the server (`.jss`), it is the language of the engine in Notes 14.5, with `@UserName()`, `var doc:NotesDocument` and `import Tools`. It has no `let`, `const`,
  `=>`, classes or templates, and `++` at the beginning of a line belongs to the line before.
- In XPages and custom controls (`.xsp`), the code in `#{javascript:…}` is checked, and the scripts for the browser in events and in `xp:scriptBlock`. What the server puts into such
  a script is not known. If that can be the reason for a mistake, none is reported.

In the library, the type for LotusScript is `ScriptChecker` of `nsf-writer`; `check_file_javascript` checks the JavaScript of a file.

#### Suggest names in LotusScript

The server suggests what can follow at a place in LotusScript, also in the scripts of forms, views and other elements:

| Place | Suggestions |
|---|---|
| behind the point of an object | the properties and methods of its class with their types, also those that it inherits; behind a `NotesDocument`, also [fields](#suggest-fields-of-documents) |
| in `GetItemValue("`, `HasItem("`, `FieldGetText("` and so on | [fields](#suggest-fields-of-documents) |
| in a calculation | variables, constants, functions and properties of the script and its libraries, the functions of LotusScript, and the constants of Notes |
| at the beginning of a line | the same, statements, and what ends the block, such as `End If` |
| behind `As` and `New` | the classes of Notes, own classes and types, and the types of LotusScript; behind `New` only classes that can be created |
| in `Use "` | the script libraries of the database, or of the directories where the server [looks for them](#check-lotusscript-and-javascript-while-typing) |
| behind `GoTo` and `On Error GoTo` | the labels of the procedure |
| behind `On Event` | the events of the object |
| behind a value, `End`, `Exit`, `Option` and so on | the words that fit, such as `Then` and `And` |

- **Order:** first come the names of the procedure, then those of the class, the script, its libraries, the language, and the constants of Notes.
- **Arguments:** behind `(` or `,` of a call, the server shows the parameters. For the classes of Notes, it only knows their types, and that those in `[ ]` can be left out.
- **Variables without a type:** if a `Variant` is set to an object, its members are suggested, such as after `Set view = database.GetView("Orders")`. The same rules as for
  [Java](#suggest-java-in-lotusscript) say when the class is known.
- **Private members** are only suggested in their own class and those derived from it, and private names of a library are left out.
- **Not suggested** are the members of OLE objects, names from files for `%INCLUDE` that the server does not find, and anything in remarks and in other texts.

##### Suggest fields of documents

A document can have any fields. The server suggests these, in this order:

1. if the script belongs to a form, subform or shared field: its fields, and those of the subforms in it
2. names that the same script uses elsewhere for fields
3. the fields of all other forms and subforms of the database, and its shared fields
4. some fields with a meaning for Notes, such as `Form`, `SendTo` and `SaveOptions`

- Each field is shown with its type and the forms that have it. Behind a point, the properties and methods of `NotesDocument` come first. A field with the same name as one of them, such as `Created`, is
  only suggested in quotation marks, as is a name that LotusScript cannot have, such as `$Revisions`.
- **In quotation marks**, only the name of the method counts, so fields are also suggested for a parameter without a type. This works for the methods of documents and of `NotesUIDocument` whose argument is
  the name of a field, and in `New NotesItem(document, "` and `New NotesRichTextItem(document, "`.
- **Scripts in files:** the forms come from the directories `forms`, `subforms` and `shared-fields` next to the one with the script, as `nsf-lens design` writes them.
- Changes of a form in the editor count before they are saved.
- It is not known which form a document has. A suggested field can be missing in it, and the check does not report unknown fields.

#### Write XPages with suggestions and checks

In XPages and custom controls (`.xsp`) of a database, the server knows the tags with their properties: those of Notes, those of the
[plugins](#show-the-plugins-for-xpages-and-java) whose libraries the database names in `xsp.library.depends`, and its own custom controls. They are read from the plugins that `--from` names, with
the same places as for `nsf-lens plugins`, or from a program folder of Notes in `--include`. Neither Designer nor a program for Java has to run.

| Place | Suggestions |
|---|---|
| behind `<` | the tags that can be there: controls, the properties of the tag around it such as `xp:this.data`, or in a property only its values, such as data sources or actions; behind `</`, the tag that is open |
| in a tag | the properties that it does not have yet, those that it needs first; for controls in `xp:this.facets` also `xp:key` |
| in the value of a property | `true` and `false`, the values that the plugin names, pages, views, forms, images and other files of the database, the ids in the page, and for `xp:key` the places in the custom control |
| in `#{` and `${` | managed beans of the database and the plugins, classes of its Java files with `@Named`, data sources and other names in the page, `viewScope` and the like |
| there behind a point | the properties of the class of a bean, of `database` and `session`, the fields of the form of a data source, and behind `compositeData` the properties of the custom control; behind `viewScope`, the other scopes and `param` the names that the page uses |

- **Prefixes:** if a prefix such as `xe` is not declared yet, it is added to the first tag of the page.
- **Descriptions** of tags and properties come from the plugins. The editor shows them with the suggestions, and when the mouse is over a name.

These mistakes are reported, as Notes would not build such a page:

- wrong XML: missing ends, unknown prefixes, names such as `&nbsp;`; only the first one is shown
- unknown tags and properties; if the tag is in a library that the database does not name, the message names the library
- missing properties that a tag needs, and properties that are set twice
- ids that are not valid or that another control of the page has
- values that do not fit: a text where a tag is needed, a wrong tag, or `#{…}` where only `${…}` is possible
- expressions without `javascript:` that the XPages runtime cannot read, such as `#{order.save()}`, `#{a = 1}` or `#{a.b`. Notes builds such a page, but it fails when the expression is needed
- in `xp:this.facets`: controls without `xp:key`, two with the same one, and anything else than controls

What Notes accepts without a word is only a hint, such as `rendered="maybe"`, which counts as false, or a tag whose prefix belongs to a library that the database does not name. A hint also marks a property that the Java class of a managed bean did not have in the last build. Other names in
expressions are not checked, and neither are values such as the names of views. If the database names a library that is not from Notes, such as XPages Jakarta EE, expressions are not checked at all, as it can bring a larger language. For files on the disk and without the plugins, only the rules of XML are checked. If a place of `--from` cannot be read, a hint says why.

Changed pages can be [built with a Notes client](#build-xpages-and-java).

#### Suggest Java in LotusScript

In LotusScript with `UseLSX "*javacon"` or a script library with Java code, the server suggests what can follow, and shows the types:

| Place | Suggestions |
|---|---|
| `session.GetClass("` | the public classes, first those of the script libraries |
| `class.CreateObject("` | the signatures of the constructors, such as `(I)V` |
| `class.GetMethod("`, and behind the name | the methods, and the signatures of this method |
| `class.GetProperty("` | the public fields |
| behind the point of a `JavaObject` | its methods and fields, also those that it inherits |
| behind the point of a `JavaClass` | its static methods and fields, and the members that LotusScript adds |
| behind the point of `JavaSession`, `JavaMethod`, `JavaError` and so on | their members |

- **Script libraries:** the classes come from the libraries with Java code that the script loads with `Use`, also through other libraries. For a script in a file, these are the `.jar` files in the directory
  of the library, as `nsf-lens design` writes them.
- **Java of Notes:** its classes come from the file `jvm\lib\modules` in one of the directories of `--include`. Name the program folder of Notes there; without it, only the classes of the script libraries are suggested.
  Notes with Java 8 does not have this file.
- **Not suggested** are the classes in the directory `ndext` of Notes, such as `lotus.domino`, those in packages that Java does not offer to others, and names that LotusScript cannot have, such as `_name`.
- **Which class an object has** must follow from the script: a fixed text or constant in `GetClass`, a variable that is set to such an object, or the result of a method. Variables of the module and of own classes, functions, and `With` are followed, too.
  There are no suggestions for parameters, for elements of arrays and lists, and for objects from other script libraries. If two procedures set a variable to different classes, only
  the procedure itself counts.
- An object can have more methods than the suggested ones, for example if a method returns an `Object`. Notes looks at the object itself.
- Java can still refuse a suggested method. With Notes 14.5, this happens for objects of Java whose own class is not public: `list.subList(0, 1)` works, but not `size()` of its result.
- Only names and types are read from the classes, not their code.

### Use databases with AI programs

```powershell
nsf-lens mcp C:\Databases
```

This is a server for the [Model Context Protocol](https://modelcontextprotocol.io) (MCP). An AI program or editor starts it
and talks to it on the standard input and output; it uses no network. The arguments are databases or directories with
databases, and nothing else can be read, except files for `%INCLUDE` in the directories of [`--include`](#compile-lotusscript). `--region` and `--user` are the same as for other commands.

In Claude Code, for example:

```powershell
claude mcp add nsf-lens -- nsf-lens mcp C:\Databases
```

Many other programs have a file with such an entry:

```json
{
  "mcpServers": {
    "nsf-lens": { "command": "nsf-lens", "args": ["mcp", "C:\\Databases"] }
  }
}
```

| Tool | Returns |
|---|---|
| `list_databases` | the databases with their size |
| `describe_database` | title, file format, documents by form, design elements by kind |
| `list_design`, `read_design_file` | the same files as `nsf-lens design` writes; the list has the language of elements that have one |
| `search_design` | lines of all design files with a text |
| `list_views`, `read_view` | views, and their rows as stored or calculated |
| `search_documents` | documents for which a formula is true, with columns |
| `read_document` | the fields of a document as JSON, and the text of mails |

- What the program reads can be sent to the provider of the AI model. The access control list and reader fields are not
  applied: it can read all documents that are not encrypted.
- Texts in a database can try to give the AI model instructions. The server tells it not to follow them, which is no
  guarantee.
- If a database changes, the next request reads it again.
- An answer has at most about 200,000 bytes and says so if something is missing. Longer design files are read in parts with
  `offset`. Of a longer line, only the beginning is returned. Pictures can have up to 5 MB as Base64; of larger ones and of
  other large files that are no text, the answer has only the size. For design files and their list, a `limit` above these
  numbers also raises them.
- Requests can have up to 64 MB.
- It works with the version 2026-07-28 of the protocol and with older ones from 2024-11-05 on.

#### Let AI programs write

> **Experimental.** Check the result in Notes before you use it.

```powershell
nsf-lens mcp C:\Databases --write
```

Without `--write`, the server only reads. With it, there are six more tools:

| Tool | Does |
|---|---|
| `create_working_copy` | copies `orders.nsf` to `orders.work.nsf`, in the same directory |
| `write_design_file` | replaces a design file, or creates an element with `create` |
| `check_design_file` | shows the mistakes in a text with their places, without writing it; those marked with `JavaScript:` do not keep it from being written |
| `rename_design_file` | [renames](#rename-xpages-and-java) an XPage, a custom control, a Java file or another file |
| `delete_design_element` | deletes the element of a design file |
| `write_documents` | creates and changes documents, from the JSON of `read_document` |

- **Only databases with the ending `.work.nsf` are changed.** The original stays as it is, and a working copy that exists is
  not replaced.
- A working copy has the same replica ID as the original. If both are on a server or in the data directory of Notes, they can
  replicate with each other. The same is true for every file that is written from another one.
- The dialog "Advanced Document Properties" of the Notes client looks the database up by its replica ID. It can show the document of
  another file with the same ID; the path is on the tab "Info". For a database outside the data directory, it can also report
  "No replica found". The normal properties show the right document in both cases.
- A change is written to a new file first, which then replaces the working copy. Close the copy in Notes before; otherwise
  the change is refused, and the message says that the database is open.
- For design files, the same rules apply as for [`write_design`](#write-edited-design-files). Formulas are compiled, and a mistake is reported without a change.
- LotusScript is [compiled](#compile-lotusscript). The answer names what Notes has to compile instead. Agents have to be
  [signed](#sign-design-elements) before they run. XPages, custom controls and Java files keep their old compiled classes until
  Designer or [`nsf-lens build`](#build-xpages-and-java) builds them.
- With `--user`, the changed and new elements and documents record this name.
- Only databases in the format ODS 55 can be written.

## Writing with `nsf-writer`

`nsf-writer` is a library. For the command line there are example programs, which are run from the
project folder.

> **Experimental.** Only work with copies that are not open in Notes, and check the result in Notes
> before you use it.

All programs read a source file and write a new file. The source stays unchanged, and an existing target
file is never overwritten. Note IDs are always hexadecimal here, with or without `0x`.

Only the ODS 55 format is written. `nsf-lens inspect` shows the version. Notes converts older databases in
a copy. The path has to be complete:

```powershell
& "C:\HCL\Notes\ncompact.exe" -c "C:\path\to\copy.nsf"
```

### Create a database

```powershell
cargo run --release -p nsf-writer --example create_database -- new.nsf "My database"
```

The title is optional. The database is empty: it has no forms, no views and no access control list. Documents can be
added with `create_document`, views and forms with `copy_design` from another database, and the access control list
with `set_access`. As long as there is no view, the Notes client reports "Database is not fully initialized yet" and does
not show the documents. In the library, the function is `create_database`.

### Copy forms, views and agents

```powershell
# All forms, views, folders, agents and what belongs to them
cargo run --release -p nsf-writer --example copy_design -- source.nsf new.nsf template.ntf

# Only these
cargo run --release -p nsf-writer --example copy_design -- source.nsf new.nsf template.ntf Customer Customers
```

The result is `source.nsf` with the design of `template.ntf`, which can have an older format. Subforms, shared fields,
pages, images, outlines, script libraries and the database script are copied too. Elements that others need have to be
named as well if names are given. In the library, the functions are `design_elements` and `copy_design`.

Notes builds the index of a copied view when it is opened, also for documents that were there before. With `--index`, the
writer does this instead:

```powershell
cargo run --release -p nsf-writer --example copy_design -- --index source.nsf new.nsf template.ntf
```

- All views that have no index for their current design get one, also those that were in `source.nsf` before. Other indexes
  stay as they are, even if they are out of date.
- Views that the writer cannot calculate are listed with the reason. Notes builds their index as usual.
- The option also works with `--replace` and `--refresh`. The regional settings are the same as
  [when an index is updated](#update-the-index-of-a-view). In the library, the function is `create_view_indexes`.

**A scheduled agent that is switched on stays switched on in the copy.** As in Notes, an agent also takes along its
signature, the log of its last run and the list of documents it has already processed.

Notes finds the copied elements by all their names and aliases. It builds the index for this when it opens the new file
for the first time.

### Replace forms, views and agents

With `--replace`, elements that the database has already get the new version:

```powershell
cargo run --release -p nsf-writer --example copy_design -- --replace source.nsf new.nsf template.ntf
```

- An element is found by its universal ID, otherwise by its kind, title and [language](#elements-in-several-languages). If only the aliases differ, the name decides.
  If only one of the two has a language, they are the same element as long as there is no other one with the name.
- It stays the same note in the database. Documents in a folder stay there. Notes rebuilds the index of a view, or the
  writer does with `--index`.
- An agent is replaced if its version (`$AssistVersion`) differs, as in Notes. The schedule is then switched on or off as
  in the template, and the log of its last run comes from there too. With the same version it stays as it is.
- Elements without a counterpart are added, equal ones stay unchanged. Elements that the template does not have stay too;
  `--refresh` [removes them](#refresh-the-whole-design).
- Elements can be protected against such changes (`P` in `$Flags`; views and folders that a program created in Notes are).
  They are only replaced if they are named. In the library, the function is `update_design`.

### Refresh the whole design

`--refresh` does the same as `--replace` for the whole design, and also removes the elements that the template does not
have:

```powershell
cargo run --release -p nsf-writer --example copy_design -- --refresh source.nsf new.nsf template.ntf
```

**This includes elements that were created in the database itself**, as with the design refresh of Notes. Only elements
with the protection mentioned above stay. Unlike Notes, the writer also keeps views and folders of single users (`V` in
`$Flags`). The program lists what it removes. In the library, `obsolete_design` finds these elements and `delete_design`
deletes them.

### Delete forms, views and agents

```powershell
cargo run --release -p nsf-writer --example delete_design -- source.nsf new.nsf Customer "Old view"
```

- An element is given by its title or an alias. If several elements have the name, the program lists them with their note
  IDs; `0x132` then stands for the one with this ID.
- Documents in a deleted folder stay in the database. Documents that were made with a deleted form stay as well.
- It is not checked whether other elements need the deleted one. Protected elements are deleted too.
- A deletion stub remains, with which replication deletes the element in other replicas. If the element is copied back
  later, it gets a new universal ID.
- If the default view is deleted, there is none until another one is copied or chosen in Notes.

### Write edited design files

```powershell
nsf-lens design source.nsf design
# Edit files in design\forms, views, agents, script-libraries, images, xpages and so on, then:
cargo run --release -p nsf-writer --example write_design -- source.nsf new.nsf design
```

The result is `source.nsf` with all files that were edited since the export.

- Images, style sheets, themes, other files, XPages, custom controls and Java files can be written, script libraries (`.lss`,
  `.js`, `.jss`) and agents (`.lss`, `.formula`).
- The schedule, the server, the conditions, the rights and the simple actions of agents are in their [`.txt` files](design-text.md#agents).
- In the text files of forms, subforms, pages, framesets, outlines, views, folders, shared fields, shared actions and shared columns, the
  [formulas and scripts](#formulas-and-scripts-of-forms) can be edited. In forms, the [lines and fields](#lines-and-fields-of-forms) and
  the [properties](#properties-of-forms) can be changed as well, and in most of them the [actions](#actions-of-forms-and-views).
- The first lines of these files, and of those of agents, have [the names, the access and the protection](#names-access-and-protection) of the element.
- The [help documents and the database script](#help-documents-and-the-database-script) can be edited like forms.
- In [framesets and outlines](#framesets-and-outlines), the frames and entries can be changed, added, moved and removed.
- `database/Properties.txt` has the [properties of the database](#database-properties).
- Formulas are compiled, so nothing is written if one is wrong. Mistakes in the [syntax of JavaScript](#check-lotusscript-and-javascript-while-typing) are only
  shown, with their file, line and column, as Notes keeps such scripts, too. An agent has to be
  [signed again](#sign-design-elements) before it runs.
- LotusScript is divided into its parts as in the designer, which needs complete procedures. The program
  [compiles it](#compile-lotusscript) and names what it cannot compile. An agent can have about 65,000 bytes of code.
- With `new=add`, files that are not from the export become new elements: images, style sheets, themes, other files, script
  libraries, agents, [forms, subforms, pages](#new-forms-subforms-and-pages), [help documents and the database script](#help-documents-and-the-database-script), [views and folders](#new-views-and-folders), [shared columns](#shared-columns), [shared fields](#shared-fields), [shared actions](#shared-actions), [framesets and outlines](#framesets-and-outlines), in the folders with these names. The name of the file is the name of the element; the ending tells the
  language of a script. [XPages, custom controls and Java files](#xpages-custom-controls-and-java) can be new, too. A new agent is started in the menu "Actions": one with a formula runs on the selected documents, one
  with LotusScript without documents. A `.txt` file with the same name can [say something else](design-text.md#the-section-agent); without a code file, it
  has [simple actions](design-text.md#the-section-simple-actions). Without the option, new files are only listed.
- XPages, custom controls and Java files need [an option](#xpages-custom-controls-and-java) that says what happens to
  their compiled classes.
- If one of the edited files cannot be written, nothing is. This is also the case if the element was changed in the
  database after the export. Files that are named, such as `style-sheets/main.css` after the folder, are written anyway,
  and only these.
- Texts of another version of `nsf-lens` can show less than those of this one, and what a text lacks would be removed. So a text from such an export is refused, also if it is named, unless this version
  would write the same. Export the design again and edit the new text, but do not copy the old one over it, as this is not noticed. `text_format` in `index.json` says which versions show the same.
- If a file is missing, its element stays. With `missing=delete`, the elements without any of their files are
  [deleted](#delete-forms-views-and-agents), but only if they were not changed in the database after the export. An element with
  a new file name is a new one: together with `new=add`, it loses its other properties.
- The signature of a changed element is removed. If it is needed,
  [sign the element again](#sign-design-elements).
- With `by="CN=Jane Doe/O=Acme"`, this user is recorded [as in documents](#record-who-changed-a-document), also in new elements.
- A picture has to be a GIF, JPEG or PNG file. For images with several states, Designer can store the states one by one
  for browsers as well. These copies are removed, as Notes does when it imports such an image.
- Git can change line ends in text files (`core.autocrlf`). They then count as edited.

In the library, the functions are `replace_design_files`, `replace_code`, `replace_design_codes`, `replace_view_formulas`, `change_item_codes`, `change_heads`, `change_agents`, `change_properties` and `replace_compiled_source`.

#### Database properties

`database/Properties.txt` has what is in the dialog "Application Properties" of Notes: title, template names, what is opened first, and
all switches. [All properties and their values](design-text.md#database-properties) are on the page of the text format.

```text
---- properties ----
title: Projects
template name: OurProjects
open in Notes: page "Navigation"
open in browsers: as in Notes
design locking: yes
```

- A line that is removed sets the property back to its usual value. Only the title cannot be left out.
- Title, categories and the names of both templates can have 127 bytes together, as they share a place in the file.
- If a frameset, page, XPage or view to open is not in the database, the program says so, but writes the name.
- Soft deletions cannot be switched off while documents are in the trash, as Notes would delete them.
- Some properties say how data is stored: `optimized document table`, `compress design`, `compress documents`, `LZ1 for attachments`,
  `DAOS`. Only the switch is changed; what is already stored stays until Notes writes it anew, for example with `compact`.
- Some have an effect on a server only, such as `SSL required`, `Domino data service` or `automatic view updates`.
- A database without these properties, such as a new one from `create_database`, gets them with `new=add` and a new file with this name.
- A design refresh by Notes takes some of the properties from the template.
- The properties cannot be deleted, and there is only one such file.

#### Replication and archiving

`database/Properties.txt` also has [which documents a replica gets](design-text.md#which-documents-a-replica-gets) and
[what is archived](design-text.md#archiving).

- **The sections are complete.** Rules for replication and archive criteria that are removed from the text are removed from the database. Without the sections
  `archiving` and `archive criteria`, all settings for archiving go. The program names the criteria that it removes.
- **The purge interval has two effects.** Notes removes deletion stubs that are older than these days, and looks for them each time a third of the interval
  is over: with 90 days about every 30 days. A replica that was not replicated for longer than the interval can bring deleted documents back, as the stubs are gone.
  A short interval is therefore only good for databases that replicate often.
- With `remove old documents: yes`, Notes also deletes the *documents* that were not changed within the interval.
  The program sets the date from which on this applies, as the dialog does, and warns.
- `archive: nothing` deletes documents without a copy, too. The program warns if such criteria are enabled.
- **The dialog "Archive Settings" of Notes does not take over everything from others.** It shows the criteria and the log as written, but a `schedule` and `links in log: yes` as switched off,
  and stores this for the links as soon as it is opened. This also happens with settings that a script has changed. Set both there again before you choose OK. The program warns about it.
- The settings for archiving belong to the replica ID. In a copy with another one, Notes reports an incorrect archive profile until they are stored again.
- The replication dialog of Notes has a mistake of its own: if you look at "Space Savers", go to another tab and choose OK, `ignore changes before the purge interval` is switched off.
  On OK, it also adds a rule without contents for your own computer.
- New criteria take effect when Notes archives the next time: from the menu, or with the `schedule`. The program itself never archives, replicates or deletes documents.
- The properties for replication are for this one replica. Other replicas get the rules if `replication rules` are among their `elements`.
- Notes stores some settings elsewhere, and the text does not have them: with which servers and when a person replicates, and the location at which scheduled archiving is active.
- **Full-text index:** it is in a folder next to the file, such as `orders.ft`, and not part of the database. To create, update or delete it, use the
  dialog of Notes or `nupdall`.

#### Names, access and protection

The first lines of a text file say how the element is called, for which language it is, who may use it, and what a refresh of the design does to it. [All lines](design-text.md#the-first-lines)
are on the page of the text format.

```text
title: Purchase Order
alias: Order
comment: For the sales team
who may create documents: [Sales]
who may read documents: [Sales]
protected from refresh: yes
```

- A document knows its form by the last alias, or by the title if there is none. If a form gets another title, keep the old one
  as an alias; otherwise its documents are no longer opened with it. The program says so.
- Formulas, scripts and other elements that use the old name are not changed. The program names it, so that you can search for it.
- Another element of the same kind must not have the name already, unless it is for [another language](#elements-in-several-languages). A name cannot contain `|`. A backslash makes a submenu, as in Designer.
- A shared column that views use keeps its last name, as they know it by this name.
- `who may read documents` counts for new documents: they get these readers. Existing documents stay as they are. Without this line, everybody
  who may read the database may read them.
- Users are written as `Jane Doe/Acme`, roles in brackets. It is not checked whether they exist.
- The access is no protection against someone with the file: who can open it with another program can read it.
- After changing the title, the next export has another file name. In the extension for Visual Studio Code, the file has the new name after saving.
- The signature is removed. LotusScript is compiled again if the name is part of the compiled code.

#### New forms, subforms and pages

With `new=add`, a text file in `forms`, `subforms` or `pages` becomes a new element. It looks like the exported ones, and nothing but a text is needed:

```text
title: Offer
alias: offer

---- form ----
background: #fffbe6

---- styles ----
font default: Arial 10
font title: Georgia 18, bold, dark blue
paragraph default: tabs 5cm

---- text ----
{title}Offer
Customer:	[Customer]
Amount:	[Amount]
[subform: Contact]

---- fields ----
Customer: text, editable
Amount: number, editable

---- field Customer, input validation (formula) ----
@If(Customer = ""; @Failure("Who is the customer?"); @Success)

---- window title (formula) ----
"Offer for " + Customer
```

- Everything that can be [added to a form](#lines-and-fields-of-forms) can be in a new one: fields, buttons, tables, images, actions, a header area, formulas and scripts.
- What cannot be added to a form is refused here, too, such as links to documents. [Shared actions](#shared-actions) and shared fields have to be in the database already, or be created in the same step.
- Without a title, the name of the file is used. Without `styles`, the text is in the usual font of a new form.
- An empty line in the section `text` is not written. For a distance, use `space before` or `space after` in a paragraph style.
- A subform that is not in the database can be created in the same step.
- `default form: yes` in the section `form` makes it the default form.

#### Help documents and the database script

"About This Application" is `help/About.txt`, "Using This Application" is `help/Using.txt`. The code for the events of the database is
in `database-script/Database Script.lss` (LotusScript) and `Database Script.txt` (formulas):

```text
title: Database Script

---- query document delete (formula) ----
@If(@IsMember("[Admin]"; @UserRoles); @Success; @Failure("Only administrators can delete documents."))
```

- They are edited like pages and script libraries. With `new=add`, they are created if the database has none yet, but only under these names.
- A refresh of the design leaves help documents alone, unless they have the line `protected from refresh: no`.
- The signature of a changed database script is removed, so [sign it](#sign-design-elements) before the database is used.

#### Elements in several languages

Designer can give a form, view or other element a language. Then a database can have several elements of one kind with the same name, one for each
language. Such an element has a line more:

```text
title: Order
language: de
```

- The line can be changed, added and removed. The code is one of letters, such as `de` or `de-AT`. It is not checked whether the language exists.
- **For a second language,** copy the file under another name, such as `Order (2).txt` or `Order_de.txt`, keep the `title`, change the `language`, and write it with `new=add`. This
  also works for an agent with its two files, such as `Clean (2).lss` and `Clean (2).txt`, and for `shared-actions/$ACTIONS (2).txt` and `database-script/Database Script (2).txt`; these two need a number. Help documents are only there once.
- **The same language twice is refused.** Upper and lower case do not count, as in Notes. An element without a language is also refused if there is one with this name that has one, as it is not clear which one it
  is meant to be. Give it a language, too.
- Elements of Notes templates sometimes share an alias. They can only get another language together.
- A view cannot get a [shared column](#shared-columns) that is there in several languages, as it is not known which one Notes takes.
- Images, files, style sheets and script libraries can have a language as well. It is in `index.json`, but no file has it, so it can only be changed with
  `change_heads` in the library. XPages, custom controls, Java files and themes have [another way](#pages-in-several-languages).
- Which of the elements Notes opens depends on its settings. NSF-Lens does not show this.

#### New views and folders

With `new=add`, a text file in `views` or `folders` becomes a new view or folder. It looks like the exported ones:

```text
title: Expensive projects
alias: expensive

---- view ----
alternate rows: #f0f4fa

---- columns ----
selection:
    SELECT Form = "Project" & Total >= 90000
column 1: Area "Area" (width 15, ascending, category)
column 2: "Project" (width 30, ascending, click descending)
    @UpperCase(Name)
column 3: Total "Total" (width 12, right, sum)
```

- The line of a column has its name, its title in quotation marks and [its properties](#formulas-and-columns-of-views). The name is
  that of the field to show. A column with a formula can do without: it gets a free name such as `$1`.
- `title:`, `alias:`, `comment:` and `selection:` are optional. Without a title, the name of the file is used; without a selection, the
  view shows all documents. A folder has no selection.
- The section `view` with [the options](#options-of-views) is optional, too. Without it, the view has black text on white. The same is
  true for [the fonts](#fonts-numbers-and-dates-of-columns) in the section `styles`.
- With a section `actions`, it has [these actions](#actions-of-forms-and-views). Without it, it has those of Notes for its menu, as the views of the
  Notes templates: categorize, edit, send and forward a document, move it to a folder, and remove it from a folder.
- `(shared column Total)` instead of all properties inserts [a shared column](#shared-columns).
- It can have sections for [the events of views](design-text.md#events-of-forms-views-and-the-database), as formulas or LotusScript, for the form that opens its documents, and `globals`:

  ```text
  ---- form (formula) ----
  @If(Status = "in progress"; "Claim"; "Order")

  ---- LotusScript ----
  Sub Queryopendocument(Source As Notesuiview, Continue As Variant)
  	Continue = (Source.Documents.Count = 1)
  End Sub
  ```

  Folders can have them, too.
- The shared columns have to be in the database, or be created in the same step.
- Notes builds the index when the view is opened. `nsf-lens view` calculates the rows until then.

#### Formulas and scripts of forms

The text file of a form has a section for each formula and script. The lines below the heading can be edited:

```text
---- field Status, default value (formula) ----
@If(Total > 1000; "check"; "new")

---- button Close, onClick (JavaScript) ----
window.close();
```

- Sections for [the events of forms, views and the database](design-text.md#events-of-forms-views-and-the-database) can be added and removed, also `LotusScript`, `globals` and
  the LotusScript of a field. A formula and a script for the same event are refused, as Notes only runs one of them.
- The headings of all other sections have to stay as they are, and these cannot be removed. In forms,
  [more can be changed](#lines-and-fields-of-forms), [JavaScript](#javascript-for-events) can be added for events, and [actions](#actions-of-forms-and-views) are different, too.
- All LotusScript of the element is [compiled](#compile-lotusscript) again, except for shared actions, where only the changed action is.
- For a new event procedure, such as `Sub Querysave(Source As Notesuidocument, Continue As Variant)`, the line in `BindEvents`
  is added by the program, and in a new script this procedure itself, which Designer does not show.
- The selection of a view without columns cannot be written yet.
- [Simple actions](design-text.md#the-section-simple-actions) can be changed, added, moved and removed. Each one that stays the same keeps its bytes.
  If a document is open for reading, Notes does not store what simple actions of its form change in it; while editing, and in views, they work.
- A button can have a signature of its own. It is removed if its formula or script changes.
- If an element has a copy of its actions for older clients, the copy gets the same formula. If more than a formula of the actions changes,
  the copy is removed.

#### JavaScript for events

An event that has no JavaScript yet gets a section of its own at the end of the text:

```text
---- onLoad (JavaScript) ----
document.forms[0].Subject.focus();

---- field Days, onChange (client) (JavaScript) ----
check(this.form);
```

With `(client)` the script runs in the Notes client, without it in browsers. For both, write two sections. These events are possible:

| Place | In browsers | In the Notes client |
|---|---|---|
| form | `JS header`, `onLoad`, `onUnload`, `onSubmit`, `onReset`, `onHelp`, events of the mouse and the keyboard | `JS header`, `onLoad`, `onUnload`, `onSubmit`, `onHelp` |
| subform | `JS header`, `onLoad`, `onUnload`, `onHelp` | the same |
| page | as in forms, but without `onSubmit` and `onReset` | as in subforms |
| `field <name>`, also shared ones in their own files | `onChange`, `onFocus`, `onBlur`, `onSelect`, events of the mouse and the keyboard | `onChange`, `onFocus`, `onBlur` |
| `button <name>`, `hotspot <name>`, `action <title>` | `onClick`, `onFocus`, `onBlur`, `onHelp`, events of the mouse and the keyboard | `onClick` |

- The events of the mouse and the keyboard are `onClick`, `onDblClick`, `onMouseDown`, `onMouseUp`, `onMouseOver`, `onMouseMove`, `onMouseOut`, `onKeyDown`, `onKeyPress` and `onKeyUp`.
- [New buttons](#buttons-in-forms) and [new actions](#actions-of-forms-and-views) can have JavaScript at once, and so can buttons and hotspots without code. If they have a formula or LotusScript,
  remove them and add new ones.
- Notes does not run JavaScript in the actions of views: a click does nothing, also after Designer saved the view. Use a formula or LotusScript there. In actions of forms it runs.
- A field has to be there before: write a new one first, then its JavaScript.
- An event cannot be removed. Its code can be replaced by a comment.
- All contents of a shared field can have up to 63 KB, as in Notes.
- If the client already runs LotusScript or a formula for an event, JavaScript for it is refused, as Notes only runs one of them.

#### Lines and fields of forms

In the text of a form or subform, lines, texts and fields can be changed, added, moved and removed. Each field in brackets has a line in
the section `fields`, and formulas in sections of their own:

```text
---- text ----
Subject: [Subject]
Due: [Due] Days: [Days]

---- fields ----
Subject: text, editable
Due: date/time, editable
Days: number, computed
    description: Days until then

---- field Days, default value (formula) ----
(Due - @Today) / 86400
```

| To | Edit |
|---|---|
| change a text | the text; it keeps its font and color |
| change, add, move or remove a button | the section `buttons` and its name in the text, see [below](#buttons-in-forms) |
| change, add, move or remove a link, a pop-up or an action hotspot | the section `hotspots` and its marks in the text, see [below](#links-pop-ups-and-hotspots-in-forms) |
| change fonts, colors, margins and so on | the section `styles`, see [below](#fonts-and-paragraph-styles-of-forms) |
| change a table or its cells | the sections `tables` and `styles`, see [below](#tables-in-forms) |
| add a line | a new line at any place, also in a cell of a table or in a section |
| change, add, move or remove a section that people can collapse | the section `sections` and its marks in the text, see [below](#sections-in-forms) |
| add a field | `[Name]` in a line, also in a table, and its line in `fields` |
| move a field | its brackets; it keeps all its properties |
| rename a field | the name in the brackets and in `fields`, at the same place; headings with the old name can stay |
| change a field | its type, kind, `description:` and `choice:` lines, and its [other properties](#properties-of-fields) |
| add or remove a formula | its section |
| remove a field | the brackets and its line in `fields`; its sections can stay |
| add a shared field | `[Name]` in a line and `Name: shared` in `fields`, see [below](#shared-fields) |
| remove a line | the line, and its fields as above |

- The types are `text`, `number`, `date/time`, `names`, `authors`, `readers`, `rich text`, `choices`, `password`, `color` and `time zone`. After the
  type comes `editable`, `computed`, `computed for display` or `computed when composed`; rich text can only be editable or computed.
- The formulas that can be added are `default value`, `input translation` and `input validation`, and `choices` for a list. A computed field needs the
  first one, which is its value.
- A field with the type `choices` needs lines with `choice:`, a formula for them, or `chosen from:`.
- **After a field gets another name, only the form knows it.** Documents keep their items with the old name, and other formulas, scripts and
  views are not changed. The program tells this.
- A new line has the styles of its marks, else `default`. If the file has no section `styles`, the line looks like the one before it. If a formula hides the paragraphs of this
  style, it hides the new line too.
- New dates are shown without the time, in the format of the user. If a field gets another type, its old format of numbers or dates, or
  its choices, are removed. Its size, hint and so on stay.
- If a field with LotusScript is removed, its script is removed too, and the form is [compiled](#compile-lotusscript) again. The same happens if it gets another name:
  its script then belongs to the new one. Scripts that use the old name in a text, as in `doc.GetItemValue("Total")`, are not changed.

These changes are refused:

- Changing a [shared field](#shared-fields) in the form, or a field that is there several times. Both can be moved or removed if they are there once.
- Turning a field into a shared one with the same name in a single step: remove it first, write the file back, then add the shared one.
- Another type for a field that is `rich text lite`, `formula` or `other`.
- Pages can get lines with text and buttons, but no fields.

An empty line is not written. Whether a subform has a field with the same name is only checked with the list of fields that Designer
stores in the form.

#### Framesets and outlines

The lines of the sections [`frames`](design-text.md#framesets) and [`entries`](design-text.md#outlines) can be changed, added, moved and removed. With
`new=add`, a text file in `framesets` or `outlines` becomes a new element:

```text
title: Main

---- frames ----
columns 200px *
    frame Navigation, page "Navigation", links open in Content
    frame Content, view "Projects"
```

```text
title: Menu

---- entries ----
entry "Projects", no contents
    entry "By Date", view "By Date", opens in Content
    entry "By Area", view "By Area", opens in Content
entry "New project", action

---- entry New project, click (formula) ----
@Command([Compose]; "Project")
```

- An element that a line names does not have to exist. Notes only shows a message when it is opened.
- `[outline: Menu]` in the text of a page [shows the outline](#embedded-views-and-outlines) there.
- The section of a formula has to fit its line: `click` needs `action` there, `image` needs `image from a formula`, and the name of an element
  `view from a formula` or the like. Remove the sections of a line together with it.
- What a new line does not say has the usual value of Designer. What the text does not show, such as HTML attributes, stays with its frame. The writer
  recognizes a frame by its name, and one with a new name by its place.
- Refused are new entries of the `special kind`, new ones that open a document, and groups of frames with both rows and columns.

#### Computed texts and subforms

Both have a place in the text of forms, computed texts also in the text of pages:

```text
---- text ----
{title}[computed: greeting]
Name: [Name]
[subform: Address]
[computed subform: s1]

---- computed text greeting, value (formula) ----
"Hello " + Name

---- computed subform s1, value (formula) ----
@If(Kind = "Company"; "Company"; "Person")
```

| To | Do this |
|---|---|
| add a computed text | `[computed: name]` in a line, and its section with the formula |
| add a subform | `[subform: Name]` in a line or cell of its own |
| add a subform by a formula | `[computed subform: s1]` in a line or cell of its own, and its section |
| move one | move its brackets; its formula, font and HTML attributes go with it |
| remove one | remove its brackets; its section can stay, it is gone after saving |
| change its font | the name of a style in front of it, as for other texts |
| rename a computed text | another name in the text and in the heading of its section |
| use another subform | another name in the brackets |

- **The name of a computed text is its ID for HTML.** Names such as `c1` are not stored: they are the number of a text without an ID, so
  they change if one is added in front of it. The same is true for the names of computed subforms.
- **Whether a subform with this name exists is not checked.** Its name or its alias has to be the one that the form uses.

These changes are refused: a subform next to other text in its line, a name that is there twice, and subforms in pages.

#### Embedded views and outlines

They have a place in the text of forms, subforms and pages, and their look in the section `embedded elements`. [Other elements](#other-embedded-elements) such as
date pickers are there, too:

```text
---- text ----
[outline: Menu]
[view: Orders]

---- embedded elements ----
outline Menu: 5cm wide, as high as its contents
    target frame: Contents
view Orders: 100% wide, 6cm high, scrollbars

---- view Orders, single category (formula) ----
Region
```

| To | Do this |
|---|---|
| add one | `[view: Name]` or `[outline: Name]` in the text. Without a line in `embedded elements`, it has the usual look of Designer |
| add one by a formula | `[computed view: v1]` or `[computed outline: o1]`, and its section `computed view v1, value (formula)` |
| show the same one again | `[view: Orders (2)]` |
| change its look | its line in `embedded elements`; [all properties](design-text.md#the-section-embedded-elements) |
| show only one category | the section `view Orders, single category (formula)`; without it, all are shown |
| use another view | another name in the text; its look stays |
| move or remove one | move or remove its brackets |

- **On the web, new ones are shown as HTML.** Designer selects an old Java applet for new outlines and views, which current browsers do not have.
- A list that follows a field needs `options: refresh on change` for the field, and its name as the single category.
- **Whether the view or outline exists is not checked.** The names of images and frames are not checked, either.
- `as high as the window` is only useful for the last element of a page or form.

#### Other embedded elements

They are in the text in the same way:

```text
---- text ----
Day: [date picker: d1]
Files: [file upload: f1]
See [link icon: l1]
[view: Customers]
[editor: Customer]

---- embedded elements ----
date picker d1: 8cm wide, 5cm high
    header color: teal
file upload f1: usual size
    HTML class: files
link icon l1: view "0123456789ABCDEF0123456789ABCDEF" in database 85255F6B:005A8AFA
    comment: All customers
view Customers: 100% wide, 4cm high, scrollbars
    target frame: Detail
editor Customer: 100% wide, 5cm high, scrollbars, without action bar
    name: Detail
```

| Element | In the text |
|---|---|
| date picker, a calendar for one day | `[date picker: d1]` |
| control for uploading files in browsers | `[file upload: f1]` |
| views and folders of the database | `[folder pane: f1]` |
| navigator | `[navigator: Name]`, or `[computed navigator: n1]` with its section `computed navigator n1, value (formula)` |
| editor for the document that is selected in an embedded view, whose `target frame` is the `name` of the editor | `[editor: Form]`, or `[computed editor: e1]` with its formula |
| icon that leads to a document, a view or a database | `[link icon: l1]`. It always needs its line in `embedded elements` |
| group scheduler | `[group scheduler: g1]` |

- Those without a name are numbered in the order of the text. Use any number for a new one, and read the element again before the next change.
- Notes shows the IDs of documents, views and databases in their properties. The universal IDs of design elements are in `index.json` as `unid`, those of documents in the output of `nsf-lens export`.
- [All properties](design-text.md#other-embedded-elements) are on the page about the text format.

These changes are refused: a new group scheduler, and another look of one. It can be moved and removed, and its script can be changed.

#### Sections in forms

A section is a part of the text that people can collapse to its title. Two marks, each in a line of its own, say where it begins and ends, and the
section [`sections`](design-text.md#the-section-sections) of the file has its title and look:

```text
---- text ----
[section s1]
Street: [Street]
City: [City]
[end of section s1]

---- sections ----
s1: collapsed
    title: Address
    border: single line, teal
    when editing: expanded
```

| To | Edit |
|---|---|
| add a section | both marks around some lines, and its line in `sections` |
| add, change or remove lines in it | the lines between the marks |
| let it begin or end at another place | the mark |
| take its title from a formula | `collapsed, title from a formula`, and the section `section s1, title (formula)` |
| remove it, but keep its lines | both marks, its lines in `sections`, and its formula |

- The names `s1`, `s2` are their numbers in the text. Use any other number for a new one, and read the element again before the next change.
- Sections can be in others, in cells of tables, and have tables in them.
- A section with `controlled access` has a field that says who can change its contents. It can be changed and removed, but not added or moved.

These changes are refused: a section that begins in one cell of a table and ends in another one, and one that begins or ends in the middle of a paragraph with several lines.

#### Images and horizontal rules

Images and horizontal rules have a place in the text of forms, subforms and pages, too:

```text
---- text ----
[image: logo.gif] {title}Order
[horizontal rule: 100% wide, 0.05cm high, dark blue]
Status: [computed image: status]

---- images ----
logo.gif: 3cm wide, 1cm high, middle
    alternate text: Our logo

---- computed image status, value (formula) ----
@If(Status = "Done"; "ok.gif"; "open.gif")
```

| To | Do this |
|---|---|
| add an image | `[image: name]` with the name of an image resource |
| show the same image again | a number behind the name: `[image: logo.gif (2)]` |
| add an image by a formula | `[computed image: name]`, and its section with the formula |
| take another image | another name in the brackets, and in the section `images` if it is there |
| change its size, place, caption or texts for browsers | its lines in the section [`images`](design-text.md#the-section-images); without them it is as usual |
| move or remove it | move or remove its brackets |
| add a horizontal rule | `[horizontal rule]` in a line, with [properties](design-text.md#the-section-text) behind a colon |
| change, move or remove one | change, move or remove its brackets |

- **Whether an image with this name exists is not checked.** New images come from the folder `images`, see [new elements](#write-edited-design-files).
- The names of computed and embedded images are their numbers in the text (`i1`, `e1`). They change if one is added in front of them.
- An image needs both, a width and a height, or none of them.
- Embedded images (`[embedded image: e1]`) can be changed, moved and removed, but not added.
- Images can also be added between the images and texts of a link; they belong to the link then.

These changes are refused: moving or removing the only image of a link, or one with areas to click on. Both can get another name in their place.

#### Properties of fields

Below the line of a field are its properties, each with four spaces in front. All of them can be added, changed and removed, also for new
fields:

```text
---- fields ----
Customer: names, editable
    options: several values, new values, names while typing
    typed separators: comma, semicolon
    shown separator: new line
    chosen from: address book
Total: number, computed
    numbers: currency, 2 decimals, thousands separators, currency "EUR", currency behind
Due: date/time, editable
    hint: When must it be ready?
    options: initial focus, only for editors
    control: 4cm wide, single border, background light gray
    dates: weekday month day year
    tab order: 1
Status: choices, editable
    options: refresh on change
    shown as: radio buttons, 3 columns, no border
    choice: Open
    choice: In work | 2
```

- The [table of the properties](design-text.md#the-section-fields) shows all of them with their values.
- **Without its line, a property has its usual value.** Removing a line therefore resets it.
- The order of the lines and of the words in them does not matter; afterwards, the file has the usual one.
- `numbers:` and `dates:` have the same words as in [columns](#fonts-numbers-and-dates-of-columns). Without `dates:`, a field with the type
  `date/time` only shows the date; `dates: year month day, hours minutes` adds the time.
- `check boxes` and `radio buttons` cannot have `new values`. A `dialog list` only has a border together with `control:`.
- The font and color of a field are in the marks of its line, such as `{f1}[Total]`, see [below](#fonts-and-paragraph-styles-of-forms).
- New fields with the type `password` are encrypted, as in Designer.
- The formula for HTML attributes, the script of a field and what the text does not show stay as they are.

#### Shared fields

Each file in `shared-fields` is a field that several forms use. With `new=add`, a new file becomes a new one:

```text
title: Country

---- fields ----
Country: choices, editable
    description: Where the customer lives
    choice: Austria | A
    choice: Italy | I

---- field Country, default value (formula) ----
"A"
```

A form or subform gets it with its place in the text, and one line in the section `fields`:

```text
Country: shared
```

- Type, kind, `description:`, choices, formulas and all [other properties](#properties-of-fields) are changed as in forms.
- **All forms use the changed field at once**, as they only refer to it. Documents keep their values until they are saved again.
- The name of the file, the title and the name of the field are the same. An existing shared field cannot get another name, as the forms would lose it.
- Its text is only `[Country]`. It can be left out in a new file. Other texts, buttons and images are refused.
- A form can only get a shared field that exists, with the same upper and lower case. A new shared field and its use in a form can be written together.
- Nothing can follow `shared`: lines below it, formulas and scripts belong in the file of the shared field.
- If the file is deleted, the forms keep their references, which then lead nowhere. Remove them there first.

#### Fonts and paragraph styles of forms

The section [`styles`](design-text.md#the-section-styles) lists the fonts and paragraph styles of a form, subform or page. A change in one line
changes the whole form:

```text
---- styles ----
font default: Arial 10
font title: Georgia 22, bold, #1f4e79
paragraph default: plain
paragraph middle: centered

---- text ----
{middle}{title}Order
Customer: [Customer]
```

| To | Edit |
|---|---|
| change a style everywhere | its line in `styles` |
| give a style a name | its line, and its marks in the text |
| add a style | a new line, such as `font hint: Arial 8, italic, gray` |
| use a style | `{hint}` in front of a text or field, or at the beginning of a line for a paragraph style |
| remove a style | its marks, then its line |
| hide paragraphs by a formula | `hidden by a formula` in the line of their style, and a section such as `---- paragraph hint, hide when (formula) ----` with the formula |
| change the formula | its section. If it names several styles, all of them change; a section for each gives them different formulas |
| show the paragraphs always | remove `hidden by a formula` and the section |

These changes are refused:

- Two fonts that look the same, as Notes cannot tell them apart; names that are there twice; a file without the lines `default`.
- Marks of fonts and paragraphs at a line without a text or field, such as an empty cell, and different paragraph styles for lines of one paragraph.
- More than 20 tabs, or another kind than `3cm` after the 16th, as Notes has no place for it.
- `hidden by a formula` without the section of the formula, and the section without it.
- Sections with the heading `paragraph style <number>` of older versions, if the element has a section `styles`. Read the element again.

The fonts of links and titles of sections, and effects such as shadow, are not in the text and stay as they are. Those of buttons are in
their [own section](#buttons-in-forms).

#### Tables in forms

The section [`tables`](design-text.md#the-section-tables) has the look of the tables, and `styles` that of their cells:

```text
---- styles ----
font default: Arial 10
paragraph default: plain
cell default: no lines
cell head: background #1f4e79, no lines

---- text ----
[table prices]
||{head} Article
|{head} Price
|| [Article]
| [Price]
[end of table]

---- tables ----
prices: fixed width
    columns: 5cm, 3cm
    background: every second row #eeeeee, others white
```

| To | Edit |
|---|---|
| change the width, the tabs, the frame, the colors of all cells and so on | the lines of the table in `tables`; a property without its line has its usual value |
| change all cells with the same look | its line in `styles`, such as `cell head: …` |
| change one cell | a new line in `styles`, and its name behind the mark: `\|{head}` |
| put a text or field into an empty cell | behind the blank after its mark: `\| Price` |
| name a table | `[table prices]` in the text and its line in `tables`; this is its HTML ID, too |
| add a line to a cell | a line without a mark below the first line of the cell |
| add or remove a row | a line with `\|\|` and one with `\|` for each further cell; all rows have the same number of cells |
| add or remove a column | the same cell in each row, and its width in `columns` |
| merge cells | the marks `\|>` or `\|v` of all cells but the last one, which has the contents; without these marks they are single again |
| add a table | `[table name]`, its cells and `[end of table]` in a line of their own, also inside of a cell |
| remove a table | all its lines, and those in `tables` |

For example, this adds a row with the sum and a table below:

```text
|| [Article]
| [Price]
||>
| Total: [Total]
[end of table]
[table notes]
|| Notes
| [Notes]
[end of table]
```

- **A new cell looks like the one next to it** if the file has no section `styles`; else it has the look of its mark, or `default`.
- **A new table** without lines in `tables` is as wide as the window, with columns of the same width.
- **A new column** without a width is as wide as the one next to it. If the columns are in percent, all of them share the width again.
- Labels, names and HTML attributes of rows and cells go with them: if a row is added in front, `row 2 label` becomes `row 3 label`. If these lines
  are edited too, they are taken as they are.
- Which rows are new or gone is found out by their contents. Fields and texts can move to another cell at the same time.
- Tables without a name have their number in the text (`t1`, `t2`). It changes if a table is added in front of them.

- **Texts from older versions have to be exported again** if the form has tables: their cells and tables had no marks of this kind.
- Columns in percent need a table that is `between the margins` or `as wide as the window`, and are 100% together.
- `row time` needs a table whose rows change by time.

These changes are refused:

- Removing or merging cells with something that the text does not show, such as a layer. The message names the cell.
- Rows with different numbers of cells, and merged cells that are no rectangle.
- A text, a field or a look for a cell that is merged with another one (`|>`, `|v`): the last one has the contents.
- Two looks of cells that are the same, as Notes cannot tell them apart.
- Frames that are an image, and `text goes on in the next cell` for tables without it.

#### Buttons in forms

The buttons in the text of forms, subforms and pages are declared once in the section `buttons`, and placed with their name in brackets:

```text
---- text ----
Customer: [Customer] [Check]

---- fields ----
Customer: text, editable

---- buttons ----
Check: 3cm wide, rounded
    font: Arial 9, bold
    background: light gray

---- button Check, click (formula) ----
@Prompt([Ok]; "Customer"; Customer)
```

| To | Edit |
|---|---|
| change how it looks | its line in `buttons` and [those below](design-text.md#the-section-buttons) |
| add a button | `[Name]` in a line, also in a table, its line in `buttons`, and a section `button Name, click (formula)`, `button Name, click (simple actions)`, `button Name (LotusScript)` or [`button Name, onClick (JavaScript)`](#javascript-for-events) |
| add one that looks as usual | the same, with the line `Name:` |
| move a button | its brackets; its properties and its code go with it |
| rename a button | the name in the brackets, in `buttons` and in the heading of its code. This is also its new label if it has no line `label:` |
| change its code | the section with the formula or script |
| remove a button | the brackets, its line in `buttons`, and its code |

- **Without its line, a property has its usual value.** A button without a width has `at most 5.08cm wide, 1 line`.
- In LotusScript, the procedure for the click is `Sub Click(Source As Button)`. The program adds the line that connects it with the
  button.
- After writing, a new button has the name of its label. If they are different, use the label for the next change.

These changes are refused:

- Another kind of code, such as a formula for a button that has a script.
- Buttons in empty table cells.
- The font color `system color`, which buttons do not have in Notes.

#### Links, pop-ups and hotspots in forms

Forms, subforms, pages and help documents can have links, pop-ups and texts that do something after a click. Two marks in the text
say where they begin and end, and the section [`hotspots`](design-text.md#the-section-hotspots) says what they do:

```text
---- text ----
See [hotspot h1]our website[end of h1], or [hotspot new]write an order[end of new].

---- hotspots ----
h1: link to URL "https://www.example.com"
new: action

---- hotspot new, click (formula) ----
@Command([Compose]; "Order")
```

| To | Edit |
|---|---|
| add a hotspot | `[hotspot h1]` and `[end of h1]` around a text, an image or a field, its line in `hotspots`, and its code if it needs one |
| change what it shows | what is between the marks |
| change where it leads, or the text of a pop-up | its lines in `hotspots` |
| move it | both marks |
| rename it | the name in both marks, in `hotspots` and in the headings of its codes. The name is its ID for HTML |
| remove it, but keep the text | the marks, its lines in `hotspots`, and its codes |

- Any name such as `h1` can be used for a new hotspot. Afterwards, those without a name of their own are numbered in the order of the text: read the element again before the next change.
- A pop-up can appear on click or on mouse over, and a link can get any other target. Another kind, such as an action instead of a link, needs another name or number: this is a new hotspot.
- A new link looks like the text around it. Give the text a [style](#fonts-and-paragraph-styles-of-forms) with `underlined` and a color.
- A link to a document needs its universal ID: `link to document "FEDCBA9876543210FEDCBA9876543210" in view "0123456789ABCDEF0123456789ABCDEF" in database 85255F6B:005A8AFA`. The view and the database can be missing;
  without the latter, the one that the file is written to is added. A link to a whole database is `link to database 85255F6B:005A8AFA`.
- LotusScript has the procedure `Sub Click(Source As Button)`, as in buttons.

These changes are refused:

- A hotspot that begins in one cell of a table and ends in another one.
- A hotspot inside of another one. Notes ends the outer one where the inner one begins.
- Another kind of code, such as a formula for an action that has a script.
- New ones with the kind `link made in Designer`. It stands for a link whose target is missing in the element.

**Texts from older versions have to be exported again** if they have hotspots: they do not have the marks.

#### Properties of forms

The section `form` in the text files of forms has the properties of the form itself. In subforms it is `subform`, in pages `page`:

```text
---- form ----
type: response
background: #fff8dc
create menu: other dialog
hidden in: web, mobile
inherit values: yes
inherit document: collapsed in Body
launch: first attachment
automatic refresh: yes
versions: prior become responses
conflicts: merge
print header: "&W||&D"
print footer: "|Page &P of &Q"
```

Each line can be changed. Lines can be added in any order. **An option without a line has its usual value**, so removing a line
sets it back. Without the whole section, all options stay as they are.

| Option | Values, the usual one first | In |
|---|---|---|
| `type` | `document`, `response`, `response to response` | forms |
| `default form` | `no`, `yes`: Notes uses it for documents whose form does not exist or is not named | forms |
| `background` | `white` or another color, `none`, `system color` | forms, pages |
| `background image` | `none`, the name of an image resource as in `"back.gif"`, or `by a formula` with a section `background, name of a resource (formula)` | forms, pages |
| `background repeat` | `tiled`, `once`, `vertically`, `horizontally`, `size to fit`, `centered`; only if there is an image | forms, pages |
| `background override` | `yes`, `no`: people can choose another background | forms |
| `background in Designer`, `background with 16 colors` | `yes`, `no`: the image is also shown in Designer, and on screens with few colors | forms, pages |
| `system theme` | `as the database`, `yes`, `no`: the look of the operating system | forms, pages |
| `create menu` | `yes`, `other dialog`, `no` | forms |
| `search builder` | `yes`, `no`: people can search by this form | forms |
| `insert dialog` | `yes`, `no`: Designer offers it for inserting in forms | subforms |
| `new form dialog` | `no`, `yes`: Designer offers it for each new form | subforms |
| `hidden in` | `nothing`, or one or more of `web`, `Notes`, `mobile` | all |
| `inherit values` | `no`, `yes`: formulas of new documents use the values of the selected one | forms |
| `inherit document` | `no`, or `link in Body`, `rich text in Body`, `collapsed in Body` for a rich text field with this name | forms |
| `open in edit mode` | `no`, `yes` | forms |
| `header area` | `none`, or its height and look; see [header area of forms](#header-area-of-forms) | forms |
| `open in frame` | `none`, or a frame and its frameset as in `"Content" in "Main"` | forms, pages |
| `launch` | `nothing`, `first attachment`, `first document link`, `first OLE object`, `URL` (the address in the field `URL`): what a document opens at once | forms |
| `context pane` | `none`, `link`, `parent`: the document that is shown below | forms |
| `focus on opening`, `focus with F6` | `yes`, `no` | forms, pages |
| `automatic refresh` | `no`, `yes`: fields are calculated while editing | forms |
| `mail dialog on closing`, `automatic saving`, `sign documents`, `store form in documents` | `no`, `yes` | forms |
| `anonymous` | `no`, `yes`: documents do not have the names of their editors | forms |
| `field exchange` | `yes`, `no`: with OLE objects | forms |
| `field index` | `yes`, `no`: Notes lists the fields, for instance for formulas | forms, subforms |
| `versions` | `none`, `new become responses`, `prior become responses`, `new become siblings` | forms |
| `automatic versions` | `yes`, `no`: at each saving, or only with a command of the menu | forms |
| `conflicts` | `create`, `merge`, `merge and do not create`, `do not create` | forms |
| `public access` | `no`, `yes`: for people who may only read public documents | all |
| `printing and copying` | `yes`, `no`, `only send again`: `no` also forbids forwarding | forms |
| `form for printing` | `no`, `yes`: the option "Include in Print" of Designer | forms |
| `print header`, `print footer` | `none`, or a text as in `"Page &P"` | forms |
| `print header font`, `print footer font` | `sans-serif 9`, or another one as in `Arial 10, bold, dark blue`; only the 240 colors of Notes | forms |
| `print header on first page` | `yes`, `no`: also the footer | forms |
| `render HTML in Notes` | `no`, `yes` | all |
| `treat as HTML` | `no`, `yes`: for browsers, its text is HTML | forms, pages |
| `HTML for all fields` | `no`, `yes`: for browsers, also for hidden fields | forms |
| `unvisited links`, `active links`, `visited links` | `blue`, `red`, `purple` or another color | forms, pages |

- Colors have the same names as [in the styles](design-text.md#the-section-styles), or are written as `#1f4e79`.
- **Default form:** a database has at most one. `default form: yes` takes this role from the former one, whose text loses the line; the program names it.
  Two new ones at once are refused.
- **Images in the background:** one that is stored in the form itself has the value `embedded`. It can only be removed, or replaced by an image
  resource. Whether a resource with the name exists is not checked.
- **Launching:** an object of a certain OLE class is shown as `new OLE object`, and can only be chosen in Designer. The other values set the time as
  Designer does: when a document is read, and for OLE objects also when it is created or edited.
- **Printing:** in headers and footers, `|` begins the middle part, and the next one the right part. `&P` is the number of the page, `&Q` that of all
  pages, `&D` the date, `&T` the time and `&W` the title of the window. A new text can have up to 255 bytes.
- **`printing and copying`** counts for documents that are saved after that: Notes puts the setting into each document. Existing ones stay as they are.
- `unknown` stands for a value that the program does not know. It can stay, or be replaced.
- The type and the conflict handling count for documents that are saved after that. Existing documents stay as they are.
- Whether a field with the name after `in` exists is not checked, as it can be in a subform.

In the library, the function is `change_form_options`.

#### Header area of forms

The first lines of a form can stay at their place while people scroll through the others. The line `[end of header area]` in the section `text`
is behind the last one of them, and `header area` in the section `form` has the look of the area:

```text
---- form ----
type: document
background: white
header area: 100px high, no scroll bars, fixed size, border 2px, border color gray

---- text ----
Order [Number]
Status: [Status]
[end of header area]
Remarks: [Remarks]
```

| Look | |
|---|---|
| height, always at the beginning | `100px high`, `30% high` (1% to 90% of the window) or `as high as its contents` |
| scroll bars | `no scroll bars`, `scroll bars`; without them, they are there if needed |
| border | `border 2px`, `3D border`, `border color red` |
| `fixed size` | people cannot move the border |

- **Add:** the line `[end of header area]` is enough. The area then looks as Designer makes it: `100px high, no scroll bars, 3D border`.
- **Move:** put the line somewhere else. It is alone in its line, outside of tables, sections and hotspots, and between two paragraphs.
- **Remove:** remove the line, and write `header area: none`. The lines of the area stay in the form.
- Subforms and pages have no header area.
- **Texts from older versions have to be exported again** if the form has a header area, as they do not have the line that ends it.

#### Options of views

The section `view` in the text files of views and folders has their look and behavior:

```text
---- view ----
responses in a hierarchy: yes
background: white
alternate rows: #eaf1fb
grid: dotted, light gray
headings: flat
lines per row: 2
unread marks: standard
unread rows: dark red, bold
margin: 4px 10px
index refresh: every 12 hours
```

Each line can be changed. Lines can be added in any order. **An option without a line has its usual value**, so removing a line
sets it back.

| Option | Values, the usual one first |
|---|---|
| `responses in a hierarchy` | `no`, `yes`: responses are below their documents |
| `background`, `heading background`, `margin background` | `white` or another color |
| `background image` | an image of the database, as in `"back.gif"`, or [a formula](#background-images-and-frames) below; usually there is no such line |
| `background repeat` | `once`, `vertically`, `horizontally`, `tiled`, `size to fit`, `centered`; only together with an image |
| `alternate rows` | `none` or a color for every second row |
| `grid` | `none`, or `solid`, `dashed`, `dotted` or `dashed and dotted` with a color, as in `solid, gray` |
| `headings` | `beveled`, `simple`, `flat`, `none` |
| `heading lines`, `lines per row` | `1`, up to 5 and 9 |
| `shrink rows` | `no`, `yes`: rows are only as high as their contents |
| `row spacing` | `1`, `1.25`, `1.5`, `1.75`, `2` |
| `extend last column` | `no`, `yes`: it uses the width of the window |
| `unread marks` | `none`, `documents only`, `standard` (also for collapsed rows) |
| `unread rows` | `black` or another color, or `transparent` for the colors of the columns; `, bold` can follow |
| `totals` | `black` or another color |
| `selection margin`, `margin border` | `yes`, `no`: the space for marks at the left, and its line |
| `margin` | `0px`; one size, or those of the top, right, bottom and left, as in CSS |
| `space below headings` | `0px` |
| `collapsed` | `no`, `yes`: shows only the first level when it is opened |
| `opens at` | `last position`, `top`, `bottom` |
| `on refresh` | `show indicator`, `refresh`, `refresh from top`, `refresh from bottom` |
| `evaluate actions` | `no`, `yes`: the formulas of the actions run for each selected document |
| `new documents` | `no`, `yes`: people can create documents in the rows |
| `customizations` | `yes`, `no`: people can change the columns for themselves |
| `open in frame` | a frame and its frameset, as in `"Content" in "Main"`; usually there is no such line |
| `view switcher`, `navigator`, `colored icons` | `no`, `yes` |
| `default view` | `no`, `yes`: Notes opens the database with it, unless its launch settings say otherwise. At most one view or folder has it; the former one loses it |
| `show in menu` | `no`, `yes` |
| `default design` | `no`, `yes`: new views and folders look like it |
| `public access` | `no`, `yes`: for people who may only read public documents |
| `empty categories` | `yes`, `no`: also categories without a document that the reader may see |
| `unique keys` | `no`, `yes`: only one document for each value of the sorted columns |
| `index refresh` | `after first use`, `automatic`, `manual`, `every 12 hours` |
| `index discard` | `after 45 days` or another number of days or hours, `after each use` |
| `restricted initial build` | `no`, `yes`: only designers and managers can build the index first |
| `log updates` | `no`, `yes`: in the transaction log |

- Colors have the same names as [in forms](design-text.md#the-section-styles), or are written as `#1f4e79`.
- The section itself cannot be missing in a view that exists.
- `unknown` stands for a value that the program does not know. It can stay, or be replaced.
- [Calendars](#calendars) have their colors and headings in a section of their own. Options that only lists have do nothing there.
- For a view with the option "show response documents without their parents", the hierarchy can only be changed in Designer.
- Views that were last saved by an old version of Notes can have no place for some options. These are refused.

#### Background images and frames

```text
---- view ----
background: white
background image: "paper.gif"
background repeat: tiled
open in frame: "Content" in "Main"
```

- The image is one of the database, with its name in `images`. Whether it exists is not checked. Notes shows it behind the rows.
- A formula for its name is in the lines below, with 4 spaces in front of each:

  ```text
  background image:
      @If(@UserName = "CN=Ann Hill/O=Acme"; "blue.gif"; "paper.gif")
  ```

- Removing the line of the image also needs the line `background repeat` to be removed.
- `open in frame` is stored as Designer does it. But Notes 14.5 opened a view with it without the frameset, from a link, a Notes URL and the commands `OpenView` and
  `FileOpenDatabase`; with a form, it worked. To be sure, name the frame in the link, the entry of the outline or the frameset.

#### Calendars

A view that shows its documents in a calendar has another section:

```text
---- calendar ----
formats: one day, work week, one week, one month
first format: one month
headings: tabs
time slots: 7:00 to 18:00, 30 minutes
mark conflicts: yes
today: dark red
day background: #dce6f1
heading font: big

---- styles ----
font default: sans-serif 10
font titles: sans-serif 9
font big: Segoe UI 14, bold
```

**Adding this section to a list makes it a calendar, and removing it makes the calendar a list again.** The heading alone is enough. The lines can be in any order. As in the section
`view`, a property without a line has its usual value.

A calendar needs a first column that is sorted and has the date and time, and a second one with the length in minutes. Usually both are `hidden`. The other
columns are the text of the entries. `nsf-lens` checks that the first column is sorted, but not what is in the columns.

| Property | Values, the usual one first |
|---|---|
| `formats` | those that people can switch to: `one day`, `two days`, `work week`, `one week`, `two weeks`, `one month`, `one year`; usually all of them |
| `first format` | `last used`, or one of the formats |
| `headings` | `tabs`, `plain`, `none` |
| `time slots` | `8:00 to 18:00, 60 minutes`, other times and lengths, or `none` |
| `change time slots` | `no`, `yes`: people can choose other times |
| `time slot icons`, `group times`, `mark conflicts` | `no`, `yes` |
| `month heading`, `today button`, `format button` | `yes`, `no` |
| `day tab`, `week tab`, `month tab`, `owner name` | `yes`, `no` |
| `meetings`, `trash`, `large numbers` | `no`, `yes` |
| `day separators`, `busy times` | `light gray` or another color |
| `today` | `red` or another color |
| `other months text` | `gray` or another color |
| `day background`, `other months background`, `grid background`, `work hours background`, `to do background`, `heading background` | `white` or another color |
| `day font`, `time slot font`, `heading font`, `one week font` | `default`, or another font of the section `styles` |

- Only views can become calendars, not folders.
- A calendar that becomes a list keeps its properties in the database, but they are not in the text. A new section replaces them.
- Calendars that were last saved by Notes 4 can have no place for these properties. Changes are refused then.
- At the top, the window of Notes shows the tabs for day, week and month on the left, and the button `Formatting`, the button for today and the month with its menu on the right. `format button`,
  `today button`, `month heading` and the three `… tab` properties hide one of them each. `meetings` adds the tab `All Calendar Entries`, and `trash` the tab `Trash`.
- `large numbers` shows the number of the day larger with one day at a time, but not with a month. `headings: plain` leaves out the icons of the tabs, and `none` the whole line.
- For `owner name`, `time slot icons` and `group times`, no difference was seen in the window of Notes 14.5.

#### Formulas and columns of views

In the text files of views and folders, these formulas can be edited: the selection, the formulas of the columns, and those
that hide a column (`hidden when:`). A column that shows a field can get a formula below its line:

```text
column 2: Status "Status" (width 12.5, ascending, category)
    @If(Status = ""; "(open)"; Status)
```

- Each line of a formula starts with 4 spaces. Apart from the lines of the columns, [their looks](#fonts-numbers-and-dates-of-columns),
  [the options](#options-of-views) and [the actions](#actions-of-forms-and-views), all others have to stay as they are; nothing is written if one was changed.
- **Columns can be added, removed and moved:** insert, delete or move their lines. The order of the lines counts, the numbers do not
  have to fit. A new column looks as in a [new view](#new-views-and-folders), with the fonts of the column in front of it:

  ```text
  column 3: "Double" (width 10, right, sum)
      Total * 2
  ```

  A column is known by its name. The others keep all their properties, also those that the text does not show. Whether formulas or scripts use the name of a removed column is not checked.
- **Properties of a column:** the title in quotation marks, and in parentheses the width in characters, then in any order

  | Property | Meaning |
  |---|---|
  | `ascending` or `descending` | the view is sorted by the column |
  | `category` | together with one of them: each value gets a row of its own |
  | `click ascending`, `click descending` | the user can sort with a click on the title |
  | `separate values` | each of several values gets a row |
  | `hidden`, `responses only` | hidden, or only filled for responses |
  | `right`, `centered` | alignment of the values |
  | `sum`, `average per child`, `average per document`, `percent of all`, `percent of parent` | total |

  The sortings and totals of the view are adjusted. A column with the same text for all documents can have no total.
- More properties, as in the other tabs of Designer:

  | Property | Meaning |
  |---|---|
  | `then by Total descending` | for a column with a click: what sorts the rows with the same value, `ascending` or `descending` |
  | `sorting on demand` | the index for the click is only built when somebody uses it |
  | `case sensitive`, `accent sensitive` | the sorting distinguishes `A` and `a`, or `e` and `é`; only for columns that sort |
  | `fixed width` | the user cannot change the width |
  | `icons` | the value is the number of an icon, or the name of an image |
  | `links` | the value looks like a link |
  | `colors`, `colors of the user` | the value is a color for the columns behind it; people can choose it |
  | `editable` | the value can be changed in the view |
  | `twistie` | a triangle if the row can be expanded |
  | `no details` | the value is only in the rows of categories and totals |
  | `separated by commas`, `spaces`, `semicolons`, `new lines`, `blank lines` | how several values are shown |
  | `title right`, `title centered`, `hidden title` | the title |
  | `fills window` | the column uses the width that is left |
  | `second row below` | the second line of a row begins below this column |
  | `wrapped if narrow`, `hidden if narrow` | in a narrow window |
  | `row 2` to `row 9` | the line of the row that has the column, in a narrow window |
  | `bottom of tile`, `not in tiles` | if the rows are shown as tiles |
  | `hidden in Notes 5` | later versions show the column |
- Numbers and dates in the formulas are written as in the USA: `1.5`, `[12/24/2026]`.
- **A column that showed a field gets another name** if its new formula calculates something, for example `$5`. If it shows
  another field, it gets the name of that field. The program tells the new name. Formulas and scripts that use the
  name, such as `@DbLookup`, have to be changed by hand. The sortings of the view are adjusted.
- Functions such as `@DocNumber` are refused. A name cannot be changed, and `hidden when:` cannot be added to a present column.
- [Shared columns](#shared-columns) are edited in their own files.
- Notes builds the index of the view anew when it is opened. Until then, `nsf-lens view` shows the old rows with a note;
  `--calculate` shows the new ones.

#### Shared columns

Each file in `shared-columns` is a column that several views use. With `new=add`, a new file becomes a new one:

```text
title: Total
alias: col.Total

---- columns ----
column 1: "Total" (width 10, right, sum)
    Price * Quantity
```

A view or folder gets it with one line:

```text
column 3: (shared column Total)
```

- Title, width, formula, fonts and all other properties come from the shared column, which is named by its title or alias. The next export shows them.
  Notes stores a copy in the view, and so does the program. The view then has the alias, or the last one of several, as Designer stores it and looks for it
  when it updates the copies. Without an alias, it has the title.
- The name of the column comes from the shared one, too. If another column has it, or if it is the name of a field that the column does not
  show, the column gets a free name such as `$5`. A name in front, as in `$3 (shared column Total)`, is possible.
- `column 3: "Net" (width 8, formula of shared column Total)` takes only the formula. Everything else belongs to the view, and can be changed there.
- **Make a present column a shared one:** write `(shared column Total)` in place of its title and properties, and remove the lines below. It keeps its
  name, except if this was the name of a field that it no longer shows.
- **Make a shared column one of the view alone:** remove `shared column Total` from its line. It keeps its formula and look, and can be edited from then on.
- To share a column that only a view has, create a file with its lines, then insert it in the view.
- A copy cannot be edited in the view. **A change of the shared column goes to all views and folders that use it.** The program lists them, and tells if one
  of them had another formula before. Those with only its formula get a new formula, but no other properties. A view that hides its copy in another
  way keeps that.
- A shared column has a single column, no selection, options or actions, and cannot come from another shared one. If its file is deleted, views keep
  their copies.
- In a new view, all properties can be given together with `shared column Total`, as in an exported file. The column is then as the lines say, as
  copies in templates often differ a little from the shared column.

#### Fonts, numbers and dates of columns

Fonts have names in the section `styles`, as in forms. Lines below a column use them, and say how numbers and dates look:

```text
---- styles ----
font default: Segoe UI 10
font titles: Segoe UI 10, bold, dark blue
font money: Consolas 10

---- columns ----
column 1: Customer "Customer" (width 20, ascending)
column 2: Total "Total" (width 14, right, sum, title right)
  font: money
  title font: money
  numbers: currency, 2 decimals, thousands separators, currency "EUR", currency behind, currency with space
column 3: Due "Due" (width 18)
  dates: weekday month day year, format "www DD.MM.YYYY hh:mm"
```

- **Fonts:** `default` is for all values and `titles` for all titles without a line of their own, so one line changes the whole view. The names stay in the
  database, in an item that Notes does not use. Views only have the 240 colors of Notes; for another one, the message names the nearest.
- **`numbers:`** starts with `general`, `fixed`, `scientific` or `currency`. All but `general` need `2 decimals` (0 to 15) or `any decimals`. Then in any order:
  `thousands separators`, `negative in parentheses`, `percent`, `bytes`, and instead of the settings of the computer
  `decimal sign ","`, `thousands sign "."`, `currency "EUR"`, `currency behind`, `currency with space`. With one of these, Notes no longer takes the
  currency and its place from the computer, so say all that you need; signs for decimals and thousands that are missing still come from there.
- **`dates:`** has the parts of the date (`date`, `year month day`, `weekday month day year`, `weekday month day`, `month day`, `year month`, `weekday`, `month`, `day`,
  `year`), of the time (`time`, `hours`, `hours minutes`, `hours minutes seconds`, `hours minutes seconds hundredths`), or both. Then in any order:
  `time zone`, `time zone if needed`, `today as a word`, `four-digit years`, `four-digit years if needed`, `other years only`, `24 hours`, `Hijri calendar`.
- **Own formats of dates:** `format "www DD.MM.YYYY hh:mm"` sets the order, the signs between the parts, and how each part looks: `www`, `wwww`, `(www)` or `(wwww)`; `D` or `DD`;
  `M`, `MM`, `MMM` or `MMMM`; `YY` or `YYYY`. It always has all parts; those that the column does not show are left out. The order is
  weekday, day, month, year; weekday, month, day, year; or year, month, day, weekday.
- Without the lines `numbers:` and `dates:`, the values look as the settings of the computer say. Removing a line sets this back.
- `nsf-lens view` shows the plain values, without these formats.
- Views that were last saved by a very old version of Notes have no place for these properties. This is refused with a message.

#### Names, twisties and other views

More lines below a column say how names of people look, which image the twisties have, and that a click on the title opens another view:

```text
column 1: Team "Team" (width 20, ascending, category, twistie)
  twistie image: "arrow.gif"
column 2: Owner "Owner" (width 25)
  names: a name, online status, at the top
column 3: Total "Total" (width 12, right)
  click opens: Projects\By Total
```

- **`names:`** has `a name` if the value is the name of a person, and `online status` to show whether that person is there. `at the top`, `in the middle` or
  `at the bottom` places its mark in high rows. `name from Owner` takes the name for the status from another column; it comes last.
- **`twistie image:`** is an image of the database with two triangles of the same size side by side: on the left for closed rows, on the right for open ones. As in the background, a formula in the lines below can choose it.
- **`click opens:`** has the title or alias of a view or folder of the database. If several have the name, or the view is missing, its universal ID stands there. It
  cannot be used together with `click ascending` or `click descending`. New views can open each other if they are written in the same step.
- Removing a line removes the property. In a column that comes from a [shared column](#shared-columns), these lines belong to the shared one.

#### Actions of forms and views

Forms, subforms, pages, views and folders have a section [`actions`](design-text.md#actions). All lines can be changed:

```text
---- actions ----
bar background: #f0f4fa
bar height: 30px
bar border: solid 0px 0px 1px 0px, gray
button font: Segoe UI 9, dark blue
action 1: "Edit" (edit, icon 5, hidden when editing)
action 2: "Status\Done" (not in the menu)

---- action Status\Done, click (formula) ----
FIELD Status := "done"; ""
```

| To | Edit |
|---|---|
| change what is shown | the title and the properties in the line |
| add an action | a line at any place; the number does not matter. Its code goes to a section `action <title>, click (formula)`, `action <title>, click (simple actions)`, `action <title> (LotusScript)` or [`action <title>, onClick (JavaScript)`](#javascript-for-events) |
| add a command of Notes | only the line, with `edit` or another one in parentheses |
| add a shared action | only the line, with its title and `shared action 2` in parentheses, such as `action 5: "More\Close" (shared action 2)` |
| move an action | its line; its sections can stay where they are |
| rename an action | the title in the line. The headings can have the old or the new title |
| remove an action | the line and all its sections |
| add or remove the formula for `hide when`, `label`, `parent label` or `value` | its section |
| choose the image of an action by a formula | the property `image by a formula`, and a section `action <title>, name of a resource (formula)` whose result is the name of an image of the database |
| choose the image of the bar or of its buttons by a formula | `bar image: by a formula` or `button image: by a formula`, and a section `actions, bar image (formula)` or `actions, button image (formula)` |
| give an element without actions a bar | the whole section `actions`, in front of the formulas and scripts |

| Property of an action | Meaning |
|---|---|
| `categorize`, `edit`, `send`, `forward`, `move to a folder`, `remove from a folder`, `open`, `open in a new window`, `print`, `delete`, `cut`, `copy`, `copy as a link`, `copy as a table`, `paste`, `mark as read`, `mark as unread`, `show properties`, `add a bookmark` | a command of Notes instead of a formula or script |
| `icon 5`, `image "ok.gif"`, `image by a formula` | an icon of Notes, or an image of the database |
| `only the icon`, `icon at the right`, `right aligned` | how the button looks |
| `not in the bar`, `not in the menu`, `in the right-click menu` | where the action is. The usual places are the bar and the menu Actions |
| `split button` | the first entry of a menu is a button of its own |
| `separator`, `checkbox` | a line in a menu, which needs no code; an entry with a mark if the formula `value` says so |
| `hidden when reading`, `hidden when editing`, `hidden in the preview`, `hidden when editing in the preview`, `hidden in Notes`, `hidden on the web`, `hidden on mobile devices` | when it is not shown |
| `hide formula switched off` | the formula `hide when` stays, but does not count |
| `opens in "Main"` | the frame for the result |
| `attributes "…"` | HTML attributes of the button |

| Option of the bar | Values, the usual one first |
|---|---|
| `bar background` | `white`, another color or `system`; always there |
| `bar image` | `none`, `"back.gif"` or `by a formula`; `, tiled` can follow, or `once`, `tiled horizontally`, `tiled vertically`, `tiled from the center`, `centered`, `resized` |
| `bar height` | `default`, `30px`, or `5ex` in heights of a letter |
| `bar line` | `none`, or `single`, `double` or `triple` with a color or `system` |
| `bar border` | `none`, or a style, the widths and a color, as in `solid 1px, gray`. With four widths, they are top, right, bottom, left. Styles: `solid`, `double`, `dotted`, `dashed`, `inset`, `outset`, `ridge`, `groove` |
| `bar alignment` | `left`, `right` |
| `button font` | `sans-serif 9`, or another one [as in forms](design-text.md#the-section-styles) |
| `button background` | `none`, `system` or a color |
| `button image` | `none`, `"back.gif"` or `by a formula` |
| `button borders` | `on hover`, `always`, `never`, `Notes style` |
| `button height` | `default`, `minimum`, `25px`, `as the image` |
| `button width` | `default`, `as the image` |
| `button margin`, `button inner margin` | `default` and `0px`, or another size |
| `button text` | `left`, `center`, `right` |
| `button arrows` | `no`, `yes`: menus always show their arrow |
| `usual right-click commands` | `yes`, `no`: those of Notes are in the menu, too |
| `applet in browsers` | `no`, `yes` |

- **An option without a line has its usual value.** A new bar without any line for options looks as a new one of Designer: light gray, with a black line below.
- The image of the buttons should be at least as wide as the widest button. Notes 14.5 does not repeat it: the rest of the button is black, and its text cannot be read.
  With `button width: as the image`, all buttons are as wide as the image.
- Notes 14.5 draws a black line below a bar without `bar border`.
- With `button background: system`, the Notes client shows black buttons that cannot be read. Notes sets it when it imports DXL without a color.
- If the whole section is missing in the text of an element with actions, nothing changes.
- An action is known by its title. If several have the same one, they keep their order. Another one with this title can only be added if it has no
  sections, such as a separator. Several new ones can have the same title if their sections are in the same order, and if it is clear where those of the next one begin.
- The copy of a **shared action** can be added, moved and removed. To change what it does, edit [the shared action itself](#shared-actions).
- In the copy, only the menu in front of the title and the formula `parent label` can be changed, as Notes takes the rest from the shared action. The sections and properties of a
  new copy can be left out. If they are there, such as in the text of another form, they have to be the same as in the shared action; otherwise, the message names the difference.
- Compiled LotusScript belongs to the place of an action. After moving, adding or removing, the
  element is [compiled](#compile-lotusscript) again.
- A command cannot get a formula instead, and the other way around: remove the action and add a new one with another title.
- `by a formula` without its section, and the section without `by a formula`, are refused. To use a fixed image instead, write its name and remove the section.

#### Shared actions

The file `shared-actions/$ACTIONS.txt` has all shared actions of a database. They are edited [like those of a form](#actions-of-forms-and-views). With `new=add`, the file is
created if the database has no shared actions yet, under this name, or none [in this language](#elements-in-several-languages):

```text
title: $ACTIONS

---- actions ----
action 1: "Close" (icon 8)
action 2: "Set to done" (shared action 7)

---- action Close, click (formula) ----
@Command([FileCloseWindow])

---- action Set to done, click (formula) ----
FIELD Status := "done"; ""
```

- `shared action 7` is the fixed number by which forms and views know the action. It has nothing to do with its place in the list, and stays when the action is moved or renamed.
- **A new action** gets the next free number if its line has none; the next export shows it. To use it in a form or view in the same step, choose a number that is still free, and
  write it in both files. A number that another action had is not given again by itself, but it can be written to bring back a removed action.
- **A changed action** is shown and run in all forms and views at once, even though the text of their copies stays as it was.
- **An action is only removed if nothing uses it any more.** Otherwise, the message names one of the forms or views. Its copies can be removed in the same step.
- Compiled LotusScript moves with its action. Only new and changed scripts are [compiled](#compile-lotusscript).
- Some databases have several elements with shared actions. A number is free if none of them has it.
- An action has either a formula, LotusScript or JavaScript. To change that, remove it and add a new one.

#### XPages, custom controls and Java

The client and the server run the compiled classes, not the source. There are two ways to renew them:

```powershell
# Write only the source and build it in Designer:
cargo run --release -p nsf-writer --example write_design -- source.nsf new.nsf design classes=keep
# Build it here, with the files of an installed Notes client:
cargo run --release -p nsf-writer --example write_design -- source.nsf new.nsf design "build=C:\Program Files\HCL\Notes"
```

- With `classes=keep`, the application stays as it was until Designer builds it: select the application in
  `Project > Clean...` and start a build. Designer signs the elements that it builds.
- With `build=`, Designer is not necessary, but a Notes client with its Java compiler and the XPages libraries is. It is only
  read, and Notes does not have to run. This was tested with Notes 14.5.1 on Windows.
- An error in the build is shown with file and line, and nothing is written.
- With `new=add`, new files become new elements: `xpages/home.xsp`, `custom-controls/box.xsp` and `java/org/example/Demo.java`. A custom control without a file `.xsp-config` gets the one that Designer makes for
  new ones. The names have to be possible as names of classes, and the package in a Java file has to be the one of its folders. Without `build=`, they have no classes until the next build.
- Elements whose classes change with an edited one are written too, for example XPages after a change of the properties of a
  custom control. The archives (`WEB-INF/lib/*.jar`) and the compiler settings of the database are used.
- The build looks for the libraries of `xsp.library.depends` among the plugins of the client. With `plugins=<folder>`, which
  can be given several times, it also looks in another folder. For plugins in archives and databases, use [`nsf-lens build`](#build-xpages-and-java), or unpack them with `nsf-lens plugins --unpack`.
- An element that could not be compiled before the edits either does not prevent the others from being written.
- If a file is named after the folder, such as `java/org/example/Demo.java`, its classes are built even if it was not edited.
- As in Designer, code of the application can run during the build. Only build applications that you trust.
- The Notes client keeps classes in memory: restart it to see the new ones.

### Sign design elements

```powershell
cargo run --release -p nsf-writer --example sign_design -- new.nsf signed.nsf "notes=C:\Program Files\HCL\Notes"
# Only some elements, by name or alias:
cargo run --release -p nsf-writer --example sign_design -- new.nsf signed.nsf "notes=C:\Program Files\HCL\Notes" Customer
```

This signs forms, views, agents, script libraries and all other design elements in a new copy of the database: those that have
no signature, and those that were changed after they were signed. The program needs Windows and an installed Notes client,
which signs through its C API (`NSFNoteSign`) with the ID that it uses at the moment.

- A private agent belongs to the user who signs it. Notes lists it in the menu "Actions" only after "View > Agents" was opened once in this database; this is the same for private agents made in Designer.
- The client does not run an agent without a signature ("Document is not signed."). For LotusScript in a form without one, it
  shows a security alert if the script does something that needs a permission.
- If the ID has a password, Notes asks for it. The program does not take a password. Notes does not ask if a Notes client is
  running and shares its session with other programs (an option of the user security in the client).
- The program lists the elements first and asks. A signature lets the code run with the rights of the user, so only sign what
  you know. `ask=no` skips the question.
- `elements=all` also renews the signatures that are valid, and those that Notes cannot check because it does not know the
  certifier. The same goes for elements that are given by name.
- Notes imports agents from DXL with a wrong field name, and then finds no signature of them valid. The program repairs this first.
- Buttons and other hotspots can have a signature of their own in addition. It stays as it is.
- The access control list and the design collection are not signed.
- If Notes does not find each new signature valid afterwards, the copy is deleted.
- `ini=` names the `notes.ini`, if it is neither in the program folder of Notes nor in `%LOCALAPPDATA%\HCL\Notes\Data`, where an installation for several users has it.
- For a working copy, [`nsf-lens sign`](#sign-a-working-copy) does the same without a new file.
- The program must have as many bits as Notes. For a Notes with 32 bits, build it with `--target i686-pc-windows-msvc`.
- If Notes does not start with the error `0x0110`, the program may not write to the folders that Notes needs. This happens
  if the folder of the repository has a low integrity level in Windows. Build to a folder without it, with `--target-dir`.

### Compile LotusScript

`write_design`, the server for AI programs and the extension for Visual Studio Code compile the LotusScript that they change, without Notes:

```text
LotusScript compiled: Tools, Report
not compiled: Order, button Check, line 8 (Print total(1): ")" is missing
Notes has to compile this LotusScript, for instance by sign_design compile=new
```

- All scripts of an element are compiled or none, except for shared actions. If a library is not compiled, neither is what uses it.
- **What is not compiled is written anyway.** Either the script has a mistake, or it uses something that the program does
  [not know yet](knowledge-gaps.md). In the second case, Notes can compile it.
- The number of the line is that in the text of the script after writing, without heading. The line itself follows in parentheses.
- Other elements that use a changed library keep their compiled code. If the library declares something differently than before, compile them
  again with `compile=all`, see below. Those that have no compiled code and no signature yet, because the library was missing, are compiled as well.
- **Files for `%INCLUDE`** are not in the database. Name the folder that has them, for example the program folder of Notes with `lsconst.lss`:
  `includes=<folder>` for `write_design`, `--include <directory>` for `nsf-lens mcp` and `nsf-lens lsp`, and the setting `nsfLens.includeFolders` in Visual Studio Code. All of them take several
  folders; the first one that has the file counts. As in Notes, a name without an extension gets `.lss`. Names that lead out of the folder, such as `..\a.lss` or `C:\a.lss`, are not read.
  The folder has to have the same files as that of the Notes that would compile the script otherwise.
- Notes reads these files in the code page of the computer. If a file has letters beyond ASCII that get into the compiled code, Notes has to compile the script. In remarks, they do not matter.
- Scripts that use Java are compiled, too, with `UseLSX "*javacon"` or `Use` for a library with Java code. The names of its classes and methods are not checked: a wrong one is an
  error when the script runs.
- Scripts with constants are compiled like others. Only a few calculations are left to Notes, such as `Sin(1)` or the text of `1.5`, where the result depends on Notes or on the settings of the computer. With a variable, as in
  `Sin(x)`, they are compiled, too.
- Notes also has to compile an `Evaluate` with a number or date that depends on the settings of the computer.
- Copies of a shared action in forms and views get the compiled code of the current shared action, as in Notes, also if their own source is older.
- Agents have to be [signed](#sign-design-elements) before they run, and so do forms and views if security alerts are to be avoided.

For the rest, there is Notes:

```powershell
cargo run --release -p nsf-writer --example sign_design -- new.nsf signed.nsf "notes=C:\Program Files\HCL\Notes" compile=new
```

With `compile=new`, `sign_design` lets Notes compile the script libraries, agents, forms and other elements that have no
compiled code, before it signs them. `compile=all` compiles all elements with LotusScript, which is needed if a library
declares something differently than before and others use it. Libraries can use each other in any order.

If there is an error, the program shows it with its line and writes no file. The lines count from the start of the part of the
script in question, such as a procedure or the declarations, with one more line in front of it.

Shared actions are different: one that uses scripts of the forms that contain it cannot be compiled on its own. The program
shows the errors and compiles the others. In the templates of HCL, such actions have no compiled code either.

### Set the access control list and the icon

```powershell
cargo run --release -p nsf-writer --example set_access -- source.nsf new.nsf reader "CN=Jane Doe/O=Acme:manager:person" "Editors:editor:persons"
```

The first level is the one of everyone without an entry (`-Default-`). The entries follow as `name:level` or
`name:level:kind`. Levels are `none`, `depositor`, `reader`, `author`, `editor`, `designer` and `manager`; kinds are
`person`, `server`, `mixed`, `persons` and `servers` for groups. Hierarchical names need the form `CN=.../O=...`, and
there has to be at least one manager. If the database already has a list, all other entries stay as they are:
`name:remove` removes one, and `keep` instead of the first level leaves `-Default-` as it is. The library function
`set_access_control_list` can also set roles and single rights, and enforce the list for local databases (`uniform`).
The dialog of Notes shows who changed the list last only if it is signed, so this stays empty.

With `"by=CN=Jane Doe/O=Acme"`, the history gets a line for each change, as in Notes. It has the date as in the United States
and the time in UTC, or both as in Germany with `region=german`. The library function is
`AccessControlList::record_changes`. A changed list is not signed.

**The list does not protect the file.** Notes ignores it for local databases unless `uniform` is set, and other
programs, including this one, can always read a database that is not encrypted. Be careful with `uniform`: whoever is
not in the list can lock themselves out.

```powershell
cargo run --release -p nsf-writer --example set_icon -- source.nsf new.nsf icon.bmp
```

The picture is an uncompressed BMP file with 32 × 32 pixels and 24 bits per pixel. Magenta (255, 0, 255) becomes
transparent, every other color the nearest of the 16 colors of the format. It replaces the present icon, but not the larger
one. The library function is `set_icon`.

```powershell
cargo run --release -p nsf-writer --example set_large_icon -- source.nsf new.nsf icon.png
```

Notes shows this larger icon from version 12.0.1 on; older versions show the one of `set_icon`. The picture is a PNG, GIF
or JPEG file, best with 64 × 64 pixels; Notes scales a larger one down. A larger icon that the database already has is
replaced and is then no longer signed. If there are several, the program refuses to change them. The library function is
`set_large_icon`.

### Change or add a field

```powershell
cargo run --release -p nsf-writer --example set_field -- source.nsf new.nsf 8F6 Name text "Larger and longer"
```

`--add` adds a field that the document does not have yet:

```powershell
cargo run --release -p nsf-writer --example set_field -- --add source.nsf new.nsf 8F6 Size number 42
```

Every change gets a time of its own, as in Notes. If the database already has the current time or a later one, the next free
time is used, 1/100 of a second later. After many changes in a short time, documents can therefore have a time that is
some seconds in the future.

### Change many documents with a formula

```powershell
cargo run --release -p nsf-writer --example update_documents -- "by=CN=Jane Doe/O=Acme" source.nsf new.nsf 'SELECT Form = "Invoice" & Total > 1000; FIELD Status := "large"; FIELD Total := Total * 1.2'
```

The formula works as in an agent of Notes: `SELECT` chooses the documents, and each `FIELD` statement or `@SetField` gives a
field a new value. Look first at what it selects, with `nsf-lens search source.nsf 'Form = "Invoice" & Total > 1000'`.

- `@DeleteField` removes a field: `FIELD Old := @DeleteField`.
- A field can get a value of another type. If it holds the readers or authors of the document, it still does.
- Documents that have all the values already are not changed.
- `by=` records who changed the documents, as described below, and is the user that `@UserName` returns.
- `region=german` reads and writes numbers and dates in formulas as in Germany.
- `@formula.txt` instead of a formula reads it from a UTF-8 text file.
- A new field name is written as in the formula. Notes writes new names in lower case; to both, they are the same.

The `SELECT` has to come first, except for `SELECT @All`. In Notes, a field that is set before it changes in all documents,
also in those that are not selected. The program refuses such a formula, and one without `SELECT`. It writes no file either if a
value is an error such as `1 / 0`, if rich text would be copied to another field, or if a field is encrypted, signed or a
MIME message. The library function is `update_documents`.

### Create and change documents from JSON

```powershell
cargo run --release -p nsf-writer --example import_documents -- "by=CN=Jane Doe/O=Acme" source.nsf new.nsf documents.json
```

The file has the form of [`export --plain`](#export-documents-to-edit-them):

- A document with `@unid` is changed. Fields that are not in the file stay as they are, `null` removes one. Documents that
  have all the values already do not count as changed.
- A document without `@unid` is new. `@id` gives it any name, so that others in the file can be responses to it:
  `[{"@id": "a", "Form": "Topic"}, {"@response_to": "a", "Form": "Response"}]`.
- A document with `@profile` is a profile document, which formulas read with `@GetProfileField`. It is found by its name and
  user, in upper or lower case and whatever its `@unid` is, and created if there is none:
  `[{"@profile": "Settings", "Company": "Acme"}, {"@profile": ["Settings", "CN=Jane Doe/O=Acme"], "Color": "blue"}]`.
- With `new=add`, a document whose `@unid` the database does not have is created with this ID. This moves documents to another
  database and keeps their hierarchy. The program lists what is not in the file, such as attachments. The times of the
  documents start anew, except for the time of creation.
- A field with readers, authors or names stays one if it gets a plain text.
- Changed rich text replaces the whole field and has no formats. The program refuses that if the field has more than text.
- If one document cannot be stored, no file is written.

The library functions are `documents_from_json` and `import_documents`.

### Record who changed a document

```powershell
cargo run --release -p nsf-writer --example set_field -- "by=CN=Jane Doe/O=Acme" source.nsf new.nsf 8F6 Name text "Miller"
```

With `by=` and the full name of a user, the document also gets the entries that Notes makes when that user saves it: the name
in `$UpdatedBy` and the time of the previous change in `$Revisions`, which a new one does not have yet. The limits in the properties of the database apply.
`create_document`, `attach_file` and `remove_file` have the same option; it comes before the source file, and with
`set_field` after `--add`. Without it both fields stay as they are. The name is not checked. In the library, the function
is `record_author`, which is called after the change.

### Create a document

The two files are followed by any number of fields, each with name, type and value:

```powershell
cargo run --release -p nsf-writer --example create_document -- source.nsf new.nsf Form text Customer Name text "Miller" Tags list "new|important"
```

With `--response-to` it becomes a response to an existing document:

```powershell
cargo run --release -p nsf-writer --example create_document -- --response-to 8F6 source.nsf new.nsf Form text Response Body richtext "Agreed."
```

Field names that the database does not have yet are created. A typing error therefore creates a new field.

### Field types

| Type | Value | Example |
|---|---|---|
| `text` | text | `"Miller"` |
| `number` | number with a decimal point | `42.5` |
| `list` | text list | `"new\|important"` |
| `numbers` | list of numbers | `"1\|2.5"` |
| `names`, `readers`, `authors` | users and groups: their names, who may read, who may change the document | `"CN=Jane Doe/O=Acme\|[Admin]"` |
| `date` | a date, a time or a moment | `2024-07-15`, `14:30`, `2024-07-15T14:30:00+02:00` |
| `dates` | list of dates, ranges with `/` | `"2024-08-01/2024-08-14\|2024-12-24"` |
| `richtext` | rich text from the command line | `"Agreed."` |
| `richtextfile` | rich text from a UTF-8 text file | `letter.txt` |
| `longtext` | long text that does not count towards the document size | `"..."` |

- With `create_document`, `|` separates the entries of a list. With `set_field`, each entry is an argument of
  its own.
- A moment needs its offset from UTC to be unambiguous.
- Fields of type `longtext` do not appear in views.
- Bold, italic, font size and marked text are only available through the library (`TextRun`).

### Links, pictures, tables and sections

```powershell
cargo run --release -p nsf-writer --example rich_text -- source.nsf new.nsf 8F6 Body "text=See " "url=https://example.com/|our page" "picture=logo.png" "table=Name|City;Miller|Vienna"
```

This replaces the rich text field `Body`, or adds it if the document does not have it. The parts follow each other:

| Part | Result |
|---|---|
| `text=...` | text; a line break in it starts a new paragraph |
| `color=<RRGGBB>\|<text>` | text in this color |
| `section=<title>\|<text>` | section that is closed at first |
| `url=<address>\|<text>` | link to an address |
| `doc=<note ID>\|<text>` | link to a document of the same database |
| `picture=<file>` | GIF, JPEG or PNG picture |
| `picture=<width>x<height>\|<file>` | the same, shown in this size in pixels |
| `table=a\|b;c\|d` | table with borders; `;` separates rows, `\|` cells |
| `plain=a\|b;c\|d` | the same without borders |
| `merged=a\|<;^\|d` | the same with merged cells: `<` belongs to the cell to its left, `^` to the one above |

The library (`RichTextPart`) can do more: links to documents in other databases, a description for a picture, widths of
the columns, borders from 0 to 10 pixels for each side of a cell (the wider one applies between two cells), colors and
gradients, a color for these lines, a frame around the whole table in eight styles, with distances and a shadow
(`TableFrame`; the client draws dotted and dashed frames thin, whatever their width is), and formatted text, links,
pictures, sections and other tables in the cells, up to 8 tables inside of each other. Sections can contain everything,
also tables and other sections, and be open at first. A table is as wide as the window, or as the cell that it is in.

### Attach files

```powershell
cargo run --release -p nsf-writer --example attach_file -- source.nsf new.nsf 8F6 Body invoice.pdf photo.jpg
```

Files are compressed with LZ1, like in Notes, if that makes them smaller.

`Body` is the rich text field that gets a link to each file, with an icon and the file name. The command
`nsf-lens images` lists this icon as an image of the document. With `-` instead of a field name they appear below
the document.

### Remove attached files

```powershell
cargo run --release -p nsf-writer --example remove_file -- source.nsf new.nsf 8F6 invoice.pdf photo.jpg
```

The links to the files in rich text go with them, including icon and name. A paragraph that contained only the link stays
as an empty line, and a rich text field that contained nothing else is removed, as in Notes. To replace a file, remove
it and attach the new version. Its link is then at the end of the field.

In a MIME message, the part with the file is removed. If a container would have no part left, it gets an empty line, because
Notes could not show the message otherwise. Files that are the text of the message, files of signed or encrypted messages,
and small pictures that are stored inside of the message instead of in a file cannot be removed.

The contents of a removed file can stay in unused parts of the new database until Notes compacts it.
Encrypted documents, signed files and rich text that cannot be read completely are refused.

### Delete documents

```powershell
cargo run --release -p nsf-writer --example delete_document -- source.nsf new.nsf 8F6 8FA
```

Documents are deleted for good, including their attachments. What remains is a deletion stub, with which
replication deletes the document in other replicas as well. Responses to the document stay, as in Notes.

Documents do not go to the trash of the database this way, and one that is already there is deleted for good.

### Move documents to the trash and restore them

```powershell
cargo run --release -p nsf-writer --example trash -- move source.nsf new.nsf 8F6 8FA
cargo run --release -p nsf-writer --example trash -- restore source.nsf new.nsf 8F6
```

A document in the trash keeps all its contents, but Notes no longer shows it in views, and it counts as deleted in other
replicas. Restoring it brings it back there as well. Responses to the document stay where they are.

The database must allow soft deletions. This is an option in the database properties of Notes, which the writer does not
change. Notes removes documents from the trash for good after the time that is set there.

### Update the index of a view

```powershell
cargo run --release -p nsf-writer --example update_view -- source.nsf new.nsf 14A
```

A view has an index in the file with its rows. After documents were changed, it is out of date until Notes opens the view.
A view that was copied or replaced by the writer has no index yet.
This command calculates the rows and stores them, for one or more views given by their note IDs (`views` shows them).
Programs that read the stored rows then get the current ones, and Notes does not have to update the index itself. No
document is changed.

- If there is no index, or one for another version of the design, a new one is created.
- Sortings that Notes only builds when somebody uses them for the first time are left out until then, as in Notes.
- Notes builds the index of a view with the current date or time in a formula anew each time it is opened. An index that is
  written for it is out of date at once, so there is little use in it. Such views are possible, but better avoided in the
  design of an application.
- In a new database, Notes still updates all indexes once: when it lists the views for the first time, it adds notes of its
  own to the database.
- The example uses the regional settings of the United States and no user name. This matters for formulas that turn
  numbers or dates into text. In the library function `update_view_index`, both can be chosen.

## Limits when reading

- **Encryption:** encrypted attachments and MIME parts are reported as such but not read. For an encrypted database,
  `inspect` and `check` show `OPAQUE_OR_ENCRYPTED`, and the commands that read notes end with an error. A badly damaged
  database looks the same. `fields` works for encrypted databases too.
- **Rich text:** `show` and `export` return text, images, links and links to files. Fonts, paragraphs, tables and
  sections are only in the output of `html`. It shows the names of buttons. Old Notes bitmaps become PNG pictures, except
  those with 16 bits per pixel; for them and for drawings without a bitmap there is a remark. The tabs of a table are
  placed below each other. Text at a tab stop always starts there, also at right, centered or decimal stops, and a tab
  behind its stop can end at another place than in Notes.
- **Links** in MIME contents and the entries of bookmark databases are not listed.
- **Formulas** of their own items, such as the selection of a view, appear as source text, with numbers and dates in the
  American form and moments in UTC. Those of view columns are only shown by `view --design`, and those inside of forms only
  by `design`.
- **Stored rows of views** cannot be read in the older format `0x0072` that some old databases have.
- **Calculated views:** folders, some views with unique keys or a partial hierarchy, functions such as `@Abstract` or
  `@DbLookup`, and rare characters in views with Unicode sorting are reported as not supported. A view can have up to
  4,000,000 rows.
- **Notes logic:** forms, access rights and signatures are not evaluated, and formulas only for views,
  HTML pages and by the library. Whoever can read the file therefore also sees documents with reader fields.
- **MIME parts** shared by several notes are reported as not supported.
- **Very large ODS 43 files** can have a non-summary bucket map of several pages. `inspect` reports this; the
  values concerned count as unread.

### MIME messages

```powershell
cargo run --release -p nsf-writer --example mime_message -- source.nsf new.nsf 8F6 Body "text=Hello" "htmlfile=letter.html" "image=logo@example|logo.png" "file=invoice.pdf"
```

This writes a message like that of a mail from the Internet into the field `Body`, or replaces the one that is there:

| Part | Result |
|---|---|
| `text=<text>`, `textfile=<file>` | the message as text |
| `html=<HTML>`, `htmlfile=<file>` | the message as HTML; Notes shows it if there is also a text |
| `image=<content ID>\|<file>` | GIF, JPEG or PNG picture that the HTML shows with `<img src="cid:<content ID>">` |
| `file=<file>` | attached file |

Text files have to be in UTF-8. A message needs a text or HTML. Header fields such as the sender and the subject are not
written; they are ordinary fields of the document. In the library, the value is `FieldValue::Mime`.

### Import mails

```powershell
cargo run --release -p nsf-writer --example import_mail -- source.nsf new.nsf mails
```

`mails` is an `.eml` file or a folder with such files. Each becomes a document, as if Notes had received it:

- The header fields become fields, for example `From`, `SendTo`, `CopyTo`, `Subject` and `PostedDate`. Others keep their
  name with `_` instead of `-`, for example `X_Spam_Flag`.
- `Body` has the message with its texts, pictures, attached files and forwarded messages. Signed and encrypted messages are
  stored unchanged.
- `DeliveredDate` is the time from the first `Received` line. Without it, Notes takes the mail for a sent one.
- The form is `Memo`. More fields can follow, for example `Form=Mail` or `Categories=Import`.

Files of the same name are numbered, for example `offer.002.pdf`. If a header field occurs several times, Notes keeps the last
one of most of them, and so does the import. In the library, the function is `import_mail`.

## Limits when writing

The writer refuses with an error message what it cannot handle safely.

| Item | Maximum |
|---|---|
| Field (`text`, `list` and others) | 32 KB |
| Field (`longtext`) | just under 64 KB |
| Document without rich text, `longtext` and attachments | just under 64 KB |
| Rich text field | about 7 MB |
| Files per document | 256, each below 2 GB (tested up to 20 MB) |
| Responses to a document | about 15,800, fewer for large documents |
| Documents per database | tested up to 12,210 |

- **A database that was not closed properly** is refused, for example after Notes was ended by force, or if it was copied while it was open. Open and close it in Notes, or repair
  it with `nfixup`, and take a new copy.
- **Signed and encrypted contents** cannot be changed.
- **Rich text** is always replaced as a whole, including images and links. Buttons and the frame
  around a table cannot be written.
- **MIME messages** are also replaced as a whole, with the files that belong to them. A field with rich text cannot become
  one with a MIME message, or the other way round.
- **Mails** can have header fields of up to about 32 KB, for example 700 recipients. Dates that cannot be read,
  `X-Notes-Item`, `X-MIMETrack` and `X-KeepSent` are left out.
- **Links** have an address of at most 2,000 bytes and a text of one line. **Tables** have at most 255 rows and 64 columns.
- **Field names** must not start with `$` and can have at most 250 characters. New names can only contain
  Western European characters.
- **Field type:** it stays the same when a field is changed. A date therefore cannot become a list of dates.
- **Dates** before 1753 are refused.
- **Attachments:** a file name can only occur once per document.
- **Responses:** an existing document cannot be turned into a response later. Fields of the parent document
  are not copied.
- **Design elements** cannot get responses. **Profile documents** can neither be deleted nor get responses.
- **Trash:** it can hold 1,700 documents. If Notes put more into it, none of them can be restored or deleted for good, but
  other documents can be changed. Design elements can neither be moved to the trash nor restored or deleted from there.
- **Deleted contents** can remain in unused parts of the file until Notes compacts it.
- **New databases** have no forms, views, agents or access control list. Design elements can only be copied from another
  database. A title can have at most 96 bytes.
- **Access control list:** it has no signature. It can have 32,767 bytes (tested with 747 names) and 75 roles of up to
  15 characters. Lists with the privileges of old Notes versions are refused.
- **Copies of design elements:** without `--replace`, an element is refused if the database already has one of the same
  kind, title and language, or if one of the two has no language. The access control list, the database icon and the help documents are not copied. A default form
  or view of the database stays the default.
- **Replaced design elements:** if several elements of one kind have the same title and language, they are only replaced together, and
  only if the template has at least as many of them. Otherwise it is refused, because it is not clear which one is meant.
- **Copied folders** are empty.
- **Index of a view:** what cannot be calculated (see above) cannot be stored either.
  Views with responses in a hierarchy whose parents are missing are refused, if they are shown. An index can have up to
  65,535 documents.

The page [Verification](validation.md) shows how all this was checked. What is unknown, not checked or not implemented is
listed under [knowledge gaps](knowledge-gaps.md).

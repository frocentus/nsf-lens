# NSF-Lens for VS Code

Shows and edits the design of HCL Notes and Domino databases (`.nsf`, `.ntf`) as a folder: forms, views, agents, script libraries,
XPages, images and so on. Notes does not have to be installed. The files are not copied; the extension asks the
program [`nsf-lens`](https://github.com/frocentus/nsf-lens), which reads the database.

- Right-click a database in the explorer and choose **Open Notes Database as Folder**, or start this command from the
  command palette.
- **Search the Design of a Notes Database** finds a text in all files. The search of VS Code itself does not look into
  such folders.
- If Notes or another program changes the database, the files are read again.
- LotusScript, formulas and JavaScript for browsers and for the server are shown in colors, also inside of the texts of forms, views and similar elements. For such
  a text that `nsf-lens design` has written to the disk, choose the language "Notes Design" at the bottom right.
- **The sections of such a text can be collapsed** with the arrow beside their heading. In a large form, `Ctrl+K Ctrl+8` ("Fold All Regions") leaves only the headings, and `Ctrl+K Ctrl+J` ("Unfold All") opens all again.
  Inside of the sections, this also works for tables and sections in the text of a form, for procedures and comments in LotusScript, and for indented lines.

## Find your way in a design text

- **Outline:** the view "Outline" in the explorer shows the sections of a form, view or similar element, with its fields, buttons, actions, columns and the procedures of its scripts.
  `Ctrl+Shift+O` searches in it.
- **From a name to its properties:** `Ctrl+click` or `F12` on a field, button, hotspot, table, section, image or style in the text leads to its line in the list. This also works for the fields in formulas and for the headings of
  formulas and scripts.
- **From the line in the list to all places:** `Ctrl+click` on the name there, or `Shift+F12`, lists where the text, formulas and headings have it. LotusScript and JavaScript are not searched.
- **To other elements:** subforms, views, outlines and images in the text, names between quotes such as `view "Orders"`, and those in formulas such as `@DbLookup`, `@Command([OpenView]; "Orders")` or `Form = "Order"`
  open the element, if the database has it. `shared action 3` leads to the shared action, `shared` behind a field to the shared field. If there are several with the same name, such as in several languages, the editor lists them.
  This needs the folder of a database, not a text on the disk.

## Suggestions

While typing, or with `Ctrl+Space`, the editor suggests what fits. It takes the names from the database.

- **Formulas:** functions with their arguments, keywords such as `[CN]` that belong to a function, fields, and variables. Also the
  names of views in `@DbLookup` and `@DbColumn`, of forms after `Form =`, and of fields, agents and pages in functions and
  commands that need one; the quotation marks are added.
- **Text of a form:** after `[`, the fields. A field that is new in the form also gets its line in the list of fields. The same is true for a
  new button and the section `buttons`.
- **Buttons:** in the section `buttons`, widths, options, fonts and colors.
- **Computed texts, subforms and images:** after a `[` in the text; for a computed one, the section with its formula is added, too. After
  `[image: `, the images of the database.
- **Links, pop-ups and hotspots:** after `[`, a new hotspot with its line in the section `hotspots`; there, the kinds, the elements that a link can lead to, and the
  other properties.
- **Embedded views, outlines and other elements:** after `[view: ` and `[outline: `, those of the database; date pickers, controls for files, link icons and more after `[`; in the section `embedded elements`, sizes, options, fonts, colors and more.
- **Sections that people can collapse:** after `[` at the beginning of a line, a new one with its line in the section `sections`; there, its state, title, border and more.
- **Header area of forms:** after `[` at the beginning of a line, `[end of header area]`; the lines above it stay when people scroll.
- **Properties of images and horizontal rules:** in the section `images`, sizes, places, captions and more; after `[horizontal rule: `, widths and colors.
- **Tables:** in the section `tables`, widths, tabs, frames and colors; the looks of cells after `cell name:` in `styles`, and their names after
  `||{`. In the text, a new table after `[`, and with `Ctrl+Space` in an empty line or after `|`, a new row and the marks of merged cells.
- **Properties of forms, subforms and pages:** in their first section, the options that are not there yet, with their usual values, and what each can be.
- **Styles of a form:** in the section `styles`, typefaces, colors and other properties; after `{` in the text, the names of the styles.
- **List of fields:** types, kinds such as `computed`, fields that are in the text only, and below a field its properties and options with their
  values, as far as they fit its type.
- **Actions:** in the section `actions`, new actions, their properties such as `hidden when editing`, and the options of the bar with their values.
- **Sections:** after `--`, the headings for formulas that a field, a button or an action can still get, and those for events of the form, the view or the database.
- **First lines:** the comment, the language, who may use an element or its documents, and the protection from a refresh of the design.
- **Options of views:** in the section `view`, the options that are not there yet, with their usual values, and what each can be.
- **Calendars:** the heading of the section `calendar`, its properties, formats, colors and fonts.
- **Columns of views:** a new column, properties such as `ascending` that fit the others, and below a column its fonts and formats of numbers and dates.
- **Shared columns:** in views, a new column that is a copy of a shared one, and `(shared column …)` or `formula of shared column …` in a column.
- **Framesets and outlines:** new lines, properties that are still possible, the names of views, pages, images and frames, and after `--` the headings
  for formulas that a line can still get.
- **Agents:** in the section `agent`, triggers, schedules and other options; in `search`, conditions; in `simple actions`, also of actions, buttons and hotspots, the actions, the lines below
  them, formulas, and the names of fields, forms, folders and agents.
- **Database properties:** in `database/Properties.txt`, the properties that are not there yet, with their usual values, what each can be, and the names of framesets, pages, XPages and
  views to open. After `-`, the sections for replication and archiving; in them, the lines that are not there yet, names of views and fields, and formulas.
- **JavaScript:** after `--`, the headings for events of forms, pages, fields, buttons and actions that have no script yet.
- **Shared fields:** in forms, those of the database after `[`, and `shared` as a type; in their own files, the same as in the list of fields.

In **JavaScript** for browsers and for the server, in scripts of forms and pages, in script libraries and in `#{javascript:…}` of XPages:

- **Server:** after a point, the methods of `database`, `session`, `currentDocument`, `context` and of what their methods return, also through variables:
  `var doc:NotesDocument` or `var view = database.getView("Orders")`. The functions with `@`, and libraries after `import `. After `viewScope.` and
  the other scopes, the names that the same file uses there.
- **Browsers:** after `document.forms[0].`, `document._Order.` and `this.form.`, the fields, first those of the same form.
- **Names in quotation marks:** fields, forms, views and agents, for example in `getItemValueString("`, `getView("` and `@DbLookup(`.
- **Functions:** of the same script and of the script libraries, with their arguments. Those of libraries that a script on the server does not import are at the end.

In **LotusScript**, [what can follow](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#suggest-names-in-lotusscript):

- **Members:** after the point of an object, the properties and methods of its class, for the classes of Notes and your own ones. This also works for a `Variant`, if the script says which object it is.
- **Fields:** behind the point of a document and in texts such as `GetItemValue("`, the fields of the forms, first those of the same form. Changes of a form that are not saved count, too.
- **Names:** variables, constants, procedures, classes and types of the script and its script libraries, the functions and statements of LotusScript, and the constants of Notes.
- **Script libraries:** in `Use "`, those of the database.
- **Arguments:** behind `(` and `,`, those of functions, procedures and methods.
- `Enter` only accepts a suggestion that changes the text, so it begins a new line after `Else`. The setting `editor.acceptSuggestionOnEnter` for the language changes this.

For [Java](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#suggest-java-in-lotusscript) (LS2J):

- **Texts:** in `GetClass("`, the classes of the script libraries that the script uses, and of the Java of Notes; in `CreateObject("`, `GetMethod("` and `GetProperty("`, the names and signatures of the class.
- **Members of Java:** after the point of a `JavaObject` or `JavaClass`, the methods and fields with their types, if the script says which class it is.
- For the classes of Java itself, such as `java/util/ArrayList`, the program folder of Notes has to be in the setting `nsfLens.includeFolders`.

In large databases, the names appear after some seconds.

## XPages

In **XPages and custom controls**, the extension suggests tags, properties and values, explains them when the mouse is over them, and underlines
[mistakes](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#write-xpages-with-suggestions-and-checks). It knows the tags of Notes, of the plugins whose libraries
the database names, and the custom controls of the database.

- **Tags:** after `<`, those that fit at this place, with the properties that they need, and `xp:this.…` for the properties of the tag around it.
- **Values:** `true` and `false`, pages, views, forms, images, ids, and the places of a custom control for `xp:key`.
- **Expressions:** in `#{` and `${`, beans, data sources and scopes; after a point, the properties of a bean, the fields of a form, or the names that the page uses in a scope. Wrong expressions are underlined.
- This needs the plugins, so set `nsfLens.pluginSources` to the program folder of Notes. If it is empty, a Notes folder in `nsfLens.includeFolders` is used. Without both, only the
  rules of XML are checked.
- A page with mistakes can be saved. To run a changed page, it has to be built.
- **New ones:** create `home.xsp` in the folder `xpages` or `custom-controls` of a working copy. It starts with an empty page, and a custom control also gets its `.xsp-config`.
- **Rename** a page or control in the explorer: its languages come along, and pages use a control by its new name. Places that still have the old name are listed.
- **Languages:** create `files/AppProperties/xspdesign.properties`, and enter the languages of the application. The next build creates a file for each page and language, such as `home_de.properties`.
  Translate the texts there, and build again. [More about it](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#pages-in-several-languages)

### Build

**Build XPages and Java of a Notes Database** compiles what was changed in a working copy and stores the classes there. Until then, Notes runs the old ones. It is in the menu of the explorer, and a button
in the status bar appears when there is something to build. [What it does in detail](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#build-xpages-and-java)

- It needs an installed Notes client, but not Designer. `nsfLens.pluginSources` says where it is, with the program folder of Notes. If it is empty, a Notes folder in `nsfLens.includeFolders` is used, or you are asked.
- Mistakes are underlined at their lines and listed in **Problems**. Then nothing is stored.
- The new classes have no signature. Until you [sign the database](#sign), Notes asks before it runs them.

## Sign

**Sign Notes Database** signs what was changed or is new in a working copy, with your Notes ID. Without a signature, Notes does not run agents, and asks before it runs other code. The command is in the menu of the explorer, and a button
in the status bar appears after a change. [What it does in detail](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#sign-a-working-copy)

- A terminal lists the elements. Enter `y` to sign them. **A signature lets the code run with your rights,** so only sign what you know.
- If your ID has a password, Notes asks for it. The extension does not get it.
- It needs Windows and an installed Notes client, which is found as for the [build](#build). Close the copy in Notes before.
- Sign at the end, as each change of an element makes its signature invalid.

## Show it in the browser

**Show in Browser** opens an XPage, form, view, page or frameset in the browser, with the web server of the installed Notes client. Neither Notes nor Designer has to run. The command has a button with a globe at the top right of the editor, and it
is in the menu of the explorer. [What it does in detail](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#show-a-database-in-the-browser)

- The web server runs in a terminal. Use the command again after a change, or for another page. Close the terminal to end the server.
- It shows a copy: what you enter in the browser is not in your database.
- XPages have to be built and [signed](#sign) before. Without a signature, the browser shows the error 403.
- Visitors without a name need access to the database. With `--access` and `reader` in `nsfLens.previewOptions`, they have it in the preview.

## Java

**Open Java Project of a Notes Database** opens the Java files of a working copy in a window of its own. With the extension
"Language Support for Java(TM) by Red Hat", which you install yourself, you then get suggestions, errors and navigation, also for the
classes of Notes, XPages and [other plugins](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#edit-java-in-visual-studio-code).

- The project is a directory next to the working copy, `orders.work-java` for `orders.work.nsf`. The command also brings it up to date later on; what you edited there stays.
- **Saving** a file also writes it into the working copy. If it was changed there in the meantime, you are asked first.
- [**Build**](#build) compiles the files in the working copy, also from this window.
- **New files** become new elements when they are saved. Java files can also be created in the folder `java` of the database itself.
- The setting `nsfLens.pluginSources` says where the plugins are: the program folder of Notes, and update sites as folders, ZIP files or
  databases. If it is empty, a Notes folder in `nsfLens.includeFolders` is used, or you are asked.
- **Renamed** files and folders, also those of a class that the Java extension renames, get their new name in the working copy, too. To delete a file, do it in the folder of the database.
- Files in `files/WEB-INF/src` can be edited, but are built by Designer.
- In a window that you do not trust, nothing is written, built or signed, as a build can run code of the application.

## Plugins

**Compare Plugins for a Notes Database** shows which plugins the application needs, and which versions the places in `nsfLens.pluginSources` have: what is missing, what is switched off in Notes, and where the versions
are different. If only the Notes client is known, you are asked for an update site. [How to read it](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#compare-a-notes-client-with-update-sites)

## Mistakes

In a working copy, mistakes are underlined in red shortly after typing, and the list **Problems** shows them all: wrong formulas, unknown types
of fields, fields without a place in the text, unknown properties of columns, changes that cannot be written, and so on. Such a text
would not be saved, either. All wrong formulas are found, but only the first of the other mistakes.

**LotusScript** is checked as well: in agents and script libraries, in the scripts of forms, views and similar elements, and in `.lss` files on the disk. This
also works in databases that are open for reading only. Wrong syntax, unknown names, properties and methods, wrong arguments and more are underlined.
The names of script libraries with `Use` are known. Files for `%INCLUDE` come from
the folders in the setting `nsfLens.includeFolders`. A blue line is only a hint, for example that a library was not found. Such a script can be saved with
mistakes, but it is not compiled. Notes can find [further ones](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#check-lotusscript-and-javascript-while-typing).

The syntax of **JavaScript** is checked in the same places: in the scripts of forms and similar elements, in script libraries, in XPages, and in `.jss` files on the disk.
The first mistake of each script is underlined. Unknown names are not reported. VS Code itself checks `.js` files on the disk.

This needs the program `nsf-lens` from the same release or a newer one.

## Edit

> **Experimental.** Check the result in Notes before you use it.

The files of a database are read-only. **Create Working Copy of a Notes Database** copies `orders.nsf` to
`orders.work.nsf` and opens the copy as a folder, whose files can be edited and saved. The original stays as it is.

- In the [texts of forms, views and similar elements](https://github.com/frocentus/nsf-lens/blob/main/docs/design-text.md), the formulas and scripts can be changed. If a formula has a
  mistake, the file is not saved, and the message names the place.
- In forms, texts and fields can be changed, added, moved and removed: `Due: [Due]` in the text, and `Due: date/time, editable` in
  the list of fields. A section `---- field Due, default value (formula) ----` gives a field a formula.
- Fonts and paragraph styles of forms have names in the section `styles`. A change there changes the whole form, and `{title}` in
  the text uses the style `title`.
- Buttons of forms and pages have their look in the section `buttons`, and their name in brackets in the text is their place: `[Check]`.
- Computed texts and subforms are in the text as `[computed: name]`, `[subform: Address]` and `[computed subform: s1]`.
- Links, pop-ups and action hotspots begin with `[hotspot h1]` and end with `[end of h1]`; the section `hotspots` says what they do.
- Embedded views and outlines are in the text as `[view: Orders]` and `[outline: Menu]`; the section `embedded elements` has their look, also of `[date picker: d1]`, `[link icon: l1]` and others.
- Lines between `[section s1]` and `[end of section s1]` can be collapsed to a title, which is in the section `sections`.
- The lines of a form above `[end of header area]` are its header area; `header area:` in the section `form` has its height and look.
- Tables of forms and pages begin with `[table name]`. `||` begins a row, `|` a cell; the section `tables` has their look.
  Rows, columns, tables and lines in cells can be added and removed, and cells merged with `|>` and `|v`.
- Columns of views can be added, removed and moved as well, with their lines. After saving, the editor shows their new
  numbers, and the name of a new column.
- `column 3: (shared column Total)` makes a column of a view a copy of a shared one. Saving a shared column changes its copies, too.
- In framesets and outlines, frames and entries can be changed, added, moved and removed.
- Shared fields are edited in their own files. `Country: shared` in the list of fields and `[Country]` in the text add one to a form.
- `default form: yes` in the section `form` and `default view: yes` in the section `view` choose the default form and view of the database.
- Actions of forms, pages and views can be added, removed, moved and changed in the section `actions`.
- Fonts of columns have names in the section `styles`, too; `default` and `titles` are for the whole view.
- Each agent has a file `.txt` for what starts it: schedule, server, documents, conditions, rights. An agent with simple actions has them there, too.
- `database/Properties.txt` has the title, the template names, what is opened first and the switches of the database. A line that you remove sets the property back.
  Behind them, each section `replication` has what one computer gets, and `archiving` and `archive criteria` what Notes archives. A section that you remove is removed from the database.
- The title, aliases, comment, language, access and protection of an element are in its first lines. If a form gets another title, keep the old one as an `alias:`,
  or its documents are no longer opened with it.
- Sections for events, such as `---- query save (formula) ----` or `---- LotusScript ----`, can be added and removed in forms, pages, views and the database script.
- New files become new agents (`.lss`, `.formula`, or `.txt` with simple actions), script libraries (`.lss`, `.js`, `.jss`), forms, subforms, pages, views, folders, framesets, outlines, shared columns and shared fields (`.txt`),
  images, style sheets, themes, files, [XPages, custom controls](#xpages) and [Java files](#java). The name of the file is the name of the element.
  `help/About.txt`, `help/Using.txt` and `database-script/Database Script.lss` can be created once.
- LotusScript is compiled when you save. If the program cannot do this, the status bar says why, and Notes has to compile it, which it does when you [sign](#sign). Agents have to be signed before they run.
- Close the copy in Notes before you save.
- Only databases in the format ODS 55 can be edited.

[More about writing](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#let-ai-programs-write)

## Installation

1. Install `nsf-lens` as described in the [installation guide](https://github.com/frocentus/nsf-lens/blob/main/docs/installation.md).
2. Download `nsf-lens-vscode-<version>.vsix` from the page [Releases](https://github.com/frocentus/nsf-lens/releases) and install
   it:

   ```powershell
   code --install-extension nsf-lens-vscode-<version>.vsix
   ```

3. If `nsf-lens` is not in the `PATH`, enter its full path in the setting `nsfLens.program`.
4. If your LotusScript includes files with `%INCLUDE`, such as `lsconst.lss`, enter their folders in the setting `nsfLens.includeFolders`, for example
   `C:\Program Files\HCL\Notes`. They are then used when scripts are checked and compiled. The program folder of Notes also brings the suggestions for its Java classes.

To pack the extension yourself, run `node pack.js nsf-lens.vsix` in this directory. It needs nothing but Node.js.

## Test

This tests the suggestions, without VS Code:

```powershell
node test/completion.js
node test/javascript.js
node test/java-files.js
node test/sources.js
```

This starts a second VS Code with its own settings, which compares all files with those that `nsf-lens design`
writes, edits a working copy of a copy, and checks scripts:

```powershell
node test/run.js "$env:LOCALAPPDATA\Programs\Microsoft VS Code\Code.exe" ..\..\target\release\nsf-lens.exe database.nsf
```

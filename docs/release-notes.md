NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

**New in this version**

- **XPages and custom controls in Visual Studio Code:** suggestions, descriptions and checks for all tags and properties, also those of the Extension Library, of other plugins and of your own custom controls
- **Java in Visual Studio Code:** the Java files of a database open as a project, with the classes of Notes, XPages and plugins. Suggestions and errors come from the extension "Language Support for Java(TM) by Red Hat"
- **Build without Designer:** a button in Visual Studio Code, or `nsf-lens build`, compiles changed XPages, custom controls and Java files with the files of an installed Notes client. Mistakes are shown at their lines. The classes have no signature, so
  [sign the database](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#sign-design-elements) afterwards, or Notes asks before it runs them
- **New XPages, custom controls and Java files** can be created from text
- **Plugins:** `nsf-lens plugins` shows which Eclipse plugins a database needs and which are missing. They are read from a Notes client, an update site as a directory or ZIP archive, or an update site database
- **Fields of documents** are suggested in LotusScript, behind `document.` and in `GetItemValue("`
- **A sample application,** a small [CRM](https://github.com/frocentus/nsf-lens/blob/main/docs/crm/README.md) that is made only from text files

**Corrected**

- Notes did not open a form that version 0.6.0 had written if a combo box, list box, color or time zone field, or a text with a control, was alone in a cell of a table. To repair such a form, change it once with this version
- `write_design` with `by=` and `new=add`, and the MCP server with `--user`, stopped with "no note" for new elements
- More applications can be built: those with signed archives, and with libraries in archives inside of plugins

**What works differently now**

- Databases that were not closed properly are refused for writing, for example a copy of a file that was open in Notes. Open and close the copy in Notes first

Texts of designs that were exported with version 0.6.0 can still be written. Older ones are refused if they show less than today, so export these designs again.

**Before you try XPages:** set `nsfLens.pluginSources` in Visual Studio Code to the program folder of Notes. Building was only tested with Notes 14.5.1 on Windows.

Update both, the program and the extension.

| File | For |
|---|---|
| `nsf-lens-*-windows-x64.zip` | Windows 10 and 11, 64 bits |
| `nsf-lens-*-linux-x64.zip` | Linux on x86-64 |
| `nsf-lens-*-macos-arm64.zip` | Mac with Apple silicon |
| `nsf-lens-vscode-*.vsix` | extension for Visual Studio Code, needs `nsf-lens` |

[How to install](https://github.com/frocentus/nsf-lens/blob/main/docs/installation.md) ·
[What it can do](https://github.com/frocentus/nsf-lens#features) ·
[All commands](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md)

The programs have no code signature, so Windows or a virus scanner can warn about them. GitHub built them from the source
code of this release; `SHA256SUMS.txt` has their checksums. The project is developed and compared with Notes on Windows; for Linux and
macOS, only the automatic tests were run.

NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

**New in this version**

- **New design elements from text files:** forms, subforms, pages, the two help documents and the database script. New views and folders can have their events and scripts from the start
- **Shared actions** can be created, added, moved and removed as text, and used in new forms and views
- **Properties of a database** as text: title, template names, what is opened first, and the switches of the dialog in Notes
- Forms and pages: hotspots, pop-ups and links, paragraphs that are hidden by a formula, and images of actions, buttons and the action bar that a formula chooses
- Title, aliases, comment and access of elements can be changed as text, and events can be added and removed
- **LotusScript:** scripts that use Java (LS2J) or `%INCLUDE` are compiled without Notes, too. Long expressions compile faster; those with more than 400 operators and members are refused
- Visual Studio Code: suggestions for Java in LotusScript, and for everything new in the text files
- Limits for damaged or manipulated databases, so that they cannot use up memory or time
- Fixed in LotusScript: wrong code for `Set` with a `Variant` property of an own class, and wrong line numbers (`Erl`) behind a `:` between statements
- Fixed in forms: formulas that hide paragraphs were not shown if several styles share them, and HTML pages did not hide these paragraphs. Removing a line or cell could lose such a formula for other
  paragraphs. Styles that Designer numbered anew lost their names
- Fixed: a field named like `@unid` could replace the ID of its document in the JSON export

**What works differently now**

- CSV: texts that start with `=`, `+`, `-` or `@` get a `'` in front, so that Excel does not run them as formulas. Numbers and dates stay as they are
- `nsf-lens compare` ends with 0 if everything is the same, 1 if there are differences, and 2 if there is an error
- A file that cannot be saved no longer stops `attachments`, `html` and `design`: the rest is written, and the command ends with an error
- File names have at most 240 bytes, and invisible characters in them become `_`
- The MCP server limits answers to about 200,000 bytes, unless a higher `limit` is given, and requests to 64 MB
- Changes in the copy of a shared action that Notes would ignore are refused. Change the shared action itself

**Before you go on with older texts:** export designs again before you edit them if their forms or pages have hotspots, links or paragraphs hidden by a formula, or if an action bar has an image by a
formula. Their texts have new marks and headings.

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

# NSF-Lens for VS Code

Shows and edits the design of HCL Notes and Domino databases (`.nsf`, `.ntf`) as a folder: forms, views, agents, script libraries,
XPages, images and so on. Notes does not have to be installed. The files are not copied; the extension asks the
program [`nsf-lens`](https://github.com/frocentus/nsf-lens), which reads the database.

- Right-click a database in the explorer and choose **Open Notes Database as Folder**, or start this command from the
  command palette.
- **Search the Design of a Notes Database** finds a text in all files. The search of VS Code itself does not look into
  such folders.
- If Notes or another program changes the database, the files are read again.
- LotusScript and formulas are shown in colors, also inside of the texts of forms, views and similar elements. For such
  a text that `nsf-lens design` has written to the disk, choose the language "Notes Design" at the bottom right.

## Edit

> **Experimental.** Check the result in Notes before you use it.

The files of a database are read-only. **Create Working Copy of a Notes Database** copies `orders.nsf` to
`orders.work.nsf` and opens the copy as a folder, whose files can be edited and saved. The original stays as it is.

- In the [texts of forms, views and similar elements](https://github.com/frocentus/nsf-lens/blob/main/docs/design-text.md), the formulas and scripts can be changed. If a formula has a
  mistake, the file is not saved, and the message names the place.
- In forms, texts and fields can be changed, added, moved and removed: `Due: [Due]` in the text, and `Due: date/time, editable` in
  the list of fields. A section `---- field Due, default value (formula) ----` gives a field a formula.
- Columns of views can be added, removed and moved as well, with their lines. After saving, the editor shows their new
  numbers, and the name of a new column.
- New files become new agents (`.lss`, `.formula`), script libraries (`.lss`, `.js`, `.jss`), views and folders (`.txt`),
  images, style sheets, themes and files. The name of the file is the name of the element.
- Notes has to compile LotusScript and sign agents before they run; the status bar says so after saving.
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

To pack the extension yourself, run `node pack.js nsf-lens.vsix` in this directory. It needs nothing but Node.js.

## Test

This starts a second VS Code with its own settings, which compares all files with those that `nsf-lens design`
writes, and edits a working copy of a copy:

```powershell
node test/run.js "$env:LOCALAPPDATA\Programs\Microsoft VS Code\Code.exe" ..\..\target\release\nsf-lens.exe database.nsf
```

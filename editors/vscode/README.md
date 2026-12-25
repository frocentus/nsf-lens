# NSF-Lens for VS Code

Shows the design of HCL Notes and Domino databases (`.nsf`, `.ntf`) as a folder: forms, views, agents, script libraries,
XPages, images and so on. Notes does not have to be installed. The files are not copied; the extension asks the
program [`nsf-lens`](https://github.com/frocentus/nsf-lens), which reads the database.

- Right-click a database in the explorer and choose **Open Notes Database as Folder**, or start this command from the
  command palette.
- **Search the Design of a Notes Database** finds a text in all files. The search of VS Code itself does not look into
  such folders.
- If Notes or another program changes the database, the files are read again.
- LotusScript and formulas are shown in colors.

The files are read-only.

## Installation

1. Install `nsf-lens` as described in its [README](https://github.com/frocentus/nsf-lens#installation).
2. Pack the extension and install it, in this directory:

   ```powershell
   node pack.js nsf-lens.vsix
   ```

   ```powershell
   code --install-extension nsf-lens.vsix
   ```

3. If `nsf-lens` is not in the `PATH`, enter its full path in the setting `nsfLens.program`.

## Test

This starts a second VS Code with its own settings, which compares all files with those that `nsf-lens design` writes:

```powershell
node test/run.js "$env:LOCALAPPDATA\Programs\Microsoft VS Code\Code.exe" ..\..\target\release\nsf-lens.exe database.nsf
```

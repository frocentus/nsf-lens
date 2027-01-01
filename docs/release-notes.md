NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

**New in this version**

- **Visual Studio Code suggests LotusScript:** properties and methods of the classes of Notes and of your own ones, also of a `Variant` if the script says which object it is; names, types, script libraries, statements and constants. The
  arguments of calls are shown, too
- **Simple actions** in actions, buttons and hotspots of forms, pages, views, folders and shared actions, with the same lines as in agents
- **Private agents** are read, and can be created and changed
- **Replication and archiving** as text in `database/Properties.txt`: the settings, the rules for what a replica gets, and the archive criteria
- **Forms and pages:** sections with their titles, borders and states; links to documents, views and databases by their IDs; embedded navigators, editors, date pickers, folder panes and controls for uploading files. Fields with
  LotusScript can get another name
- **Views and folders:** images in the background and for twisties, also by a formula; the frame to open in, formats for names of people, and columns whose title opens another view

**What works differently now**

- `write_design` refuses texts from another version of `nsf-lens` that do not show the same as those of this one, also if the file is named
- In Visual Studio Code, `Enter` only accepts a suggestion in scripts and texts of the design if it changes the text. So it begins a new line after `Else`. The setting `editor.acceptSuggestionOnEnter` changes this

**Before you go on with older texts:** export designs again before you edit them. The texts show more than in version 0.5.0. What a text lacks would be removed, so `write_design` refuses older texts of these elements:

- forms and pages with sections, link icons, links made in Designer, or embedded navigators, editors, date pickers, folder panes and controls for uploading files
- views, folders and shared columns with images, a frame to open in, formats for names, or links in titles
- `database/Properties.txt` with settings for replication or archiving, and elements with simple actions

Do not copy older texts of them into a new export, as this is not noticed. Older texts of all other elements can still be written. Visual Studio Code and the MCP server always read the current texts.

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

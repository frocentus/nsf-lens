NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

**New in this version**

- Forms, subforms and pages: fonts and paragraph styles have names at the top of the text, so that one line changes the look of the
  whole form
- Views and folders: all common options can be changed as text, such as colors, alternate rows, grid, margins, row height, unread
  marks, hierarchy, unique keys and index settings
- Columns of views: fonts with names as in forms, icons, colors, links, formats of numbers and dates, a second column for the sorting by a click, and all
  other common properties
- Calendars: change their formats, time slots, colors, fonts and buttons as text, and turn lists into calendars and back
- Actions of forms, subforms, pages, views and folders: change, add, remove and move them, with icons, menus, commands of Notes and shared
  actions, and change the look of their bar
- Fields of forms: change all common properties as text, such as several values, hint, size, border, tab order, formats of numbers and
  dates, lookup of names, encryption, and lists as check boxes, radio buttons and combo boxes; add fields with choices
- Forms, subforms and pages: change their properties as text, such as type, colors, menu, inheritance, versions, conflicts and access
- Buttons in forms, subforms and pages: declare them in a section of their own and place them with their name in the text; change their
  size, font, colors and purpose, add, move and remove them, with a formula or LotusScript
- Tables in forms, subforms and pages: change their width, columns, tabs, frame, colors and names, and give looks to cells; add and remove
  tables, rows, columns and lines in cells, and merge cells. The text of forms with tables has new marks for tables and cells, so export them again
- Computed texts and subforms, also those by a formula: add, move, rename and remove them in the text of forms. The headings of their
  formulas have a name now, so export these forms again
- Images and horizontal rules in forms, subforms and pages: the text shows them; add, move and remove them, and change their size, place, caption and
  colors, also images by a formula
- LotusScript is compiled without Notes when it is changed: agents, script libraries, and the scripts of forms, views and shared actions. The program names what Notes has to compile instead,
  with the line and the reason. Agents have to be signed as before
- LotusScript is checked for mistakes, in Visual Studio Code while typing
- Fixed: actions that were added with LotusScript lacked the hidden procedure that connects the click with the script
- Visual Studio Code: suggestions for these styles, options and properties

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

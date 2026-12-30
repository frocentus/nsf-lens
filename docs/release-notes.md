NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

**New in this version**

- **LotusScript is compiled without Notes** when it is changed: agents, script libraries, and the scripts of forms, views and shared actions. The program names what Notes has to compile instead,
  with the line and the reason. Agents have to be signed as before
- **JavaScript:** give it to events of forms, pages, fields, buttons and actions, for the Notes client and for browsers, and create libraries for browsers and the server
- **Agents:** a new text file shows and changes when they start, their schedule, documents, conditions, simple actions and security, also for new agents
- **Framesets and outlines** can be changed and created as text, with their contents, targets, captions and formulas
- **Embedded views and outlines** in forms and pages: show, add, change, move and remove them, also those with a single category
- **Shared columns and shared fields** can be created and changed as text, and used in views and forms. The default form and the default view can be chosen
- Forms: their header area, background image, what they launch, the frame they open in, and headers and footers for printing
- Visual Studio Code: mistakes in LotusScript and JavaScript are underlined while typing. JavaScript has colors and suggestions, such as the fields of the form and the methods of the classes, and
  all of the new properties are suggested, too
- `nsf-lens lsp` checks both languages in other editors
- A [tutorial](https://github.com/frocentus/nsf-lens/blob/main/docs/tutorial.md) with pictures and a sample database
- Fixed: after lines were removed from the header area of a form, its stored number of paragraphs was wrong

**Before you go on with older texts:** export designs with framesets, or with forms that have a header area, again before you edit them. Their texts have new headings and marks.

Notes 14.5 does not run JavaScript in the actions of views; use a formula or LotusScript there.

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

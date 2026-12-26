NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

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

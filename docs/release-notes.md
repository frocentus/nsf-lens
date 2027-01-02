NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

**New in this version**

- **Compare the plugins of a Notes client and update sites:** `nsf-lens plugins --compare` shows next to each other which Eclipse plugins an application needs, and which versions of them each place has: what is missing, what is installed but
  switched off in Notes, and where the versions are different. In Visual Studio Code, right-click a database and choose "Compare Plugins for a Notes Database".
  [How to read it](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#compare-a-notes-client-with-update-sites)
- **XPages in the browser:** the documentation describes [how to try built XPages](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#build-xpages-and-java) with the web server of the Notes client, also with plugins such as XPages Jakarta EE

The rest is as in [version 0.7.0](https://github.com/frocentus/nsf-lens/releases/tag/v0.7.0), which brought XPages and Java in Visual Studio Code and the build without Designer.

Texts of designs that were exported with version 0.6.0 or 0.7.0 can still be written. Older ones are refused if they show less than today, so export these designs again.

Update sites that are encrypted locally cannot be read. Make a copy without encryption in Notes, and compare with this one.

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

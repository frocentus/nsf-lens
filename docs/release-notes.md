NSF-Lens reads databases of HCL Notes and Domino (`.nsf`, `.ntf`) without Notes, and can write ODS 55 files.

**Prototype.** Only change copies of databases, and check the result in Notes.

**If you built XPages in several languages with version 0.7.0 or 0.7.1, build them again:** the built pages lost their translations. The files with the languages were not changed, so this version can take them from there.

**New in this version**

- **XPages in several languages:** the build takes the translations from files such as `home_de.properties`. It creates missing ones, and adds new texts to them when a page changes.
  [How it works](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#pages-in-several-languages)
- **Rename XPages, custom controls and Java files** in Visual Studio Code. Language files come along, and pages use a renamed custom control under its new name. Other places with the old name are listed, not changed.
  If you rename a class in the Java project, the database follows. AI programs have the tool `rename_design_file` for it. [What is renamed](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#rename-xpages-and-java)
- **Expressions without `javascript:`** are checked while you type, such as `#{order.save()}`, which Notes builds without a word but cannot read later. There are also suggestions behind `viewScope.`, the other scopes and `param.`.
  Databases that use a library of another vendor, such as XPages Jakarta EE, are not checked, as it can bring a larger language
- **Sign a working copy:** `nsf-lens sign` signs the changed elements with your Notes ID, and Visual Studio Code has a button for it. It needs Windows and an installed Notes client, which makes the signatures. It should ask for the password of an ID that has one, but this was not seen in the tests.
  A signature lets the code run with your rights, so only sign what you know. [How to sign](https://github.com/frocentus/nsf-lens/blob/main/docs/usage.md#sign-a-working-copy)
- **LotusScript without Notes:** the compiler takes `Property Get` and `Property Set` outside of classes, also from libraries, local names that hide a procedure, and more classes of Notes.
  Some calls with an element of a returned array, such as `f()(0)`, were compiled in another way than Notes does it. This is corrected

The rest is as in [version 0.7.1](https://github.com/frocentus/nsf-lens/releases/tag/v0.7.1).

Texts of designs that were exported with version 0.6.0 or later can still be written. Older ones are refused if they show less than today, so export these designs again.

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

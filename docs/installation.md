# Installation

There are finished programs for Windows, Linux and macOS, and a package of the extension for Visual Studio Code. You can also
[build everything yourself](#build-from-source).

> **Status:** prototype. Only change copies of databases, and check the result in Notes.

## Download

All files are on the page [Releases](https://github.com/frocentus/nsf-lens/releases), below "Assets":

| File | For |
|---|---|
| `nsf-lens-<version>-windows-x64.zip` | Windows 10 and 11, 64 bits |
| `nsf-lens-<version>-linux-x64.zip` | Linux on x86-64, any distribution |
| `nsf-lens-<version>-macos-arm64.zip` | Mac with Apple silicon |
| `nsf-lens-vscode-<version>.vsix` | extension for Visual Studio Code, all systems |
| `SHA256SUMS.txt` | checksums of the files |

The ZIP file contains:

| Program | Purpose | Needs Notes |
|---|---|---|
| `nsf-lens` | reads databases, and is the server for AI programs and the extension ([commands](usage.md#reading-with-nsf-lens)) | only to [build XPages and Java](usage.md#build-xpages-and-java) and to [sign](usage.md#sign-a-working-copy) |
| `write_design` | writes edited design files into a new copy of a database ([how](usage.md#write-edited-design-files)) | only to build XPages and Java |
| `sign_design` | signs design elements, and lets Notes compile LotusScript; only in the file for Windows ([how](usage.md#sign-design-elements)) | yes, 64 bits |

The project is developed and compared with Notes on Windows. On Linux and macOS, only the automatic tests were run.

## Install on Windows

1. Unpack the ZIP file, for example to `C:\Tools\nsf-lens`.
2. Add this folder to the `PATH`: open "Edit environment variables for your account" from the start menu, select `Path`,
   "Edit", "New", and enter the folder.
3. Open a new terminal and try it:

   ```powershell
   nsf-lens --version
   ```

The programs have no code signature. Windows or a virus scanner can therefore warn about them or stop them. If you do not want to
rely on the download, [check it](#check-the-download) or [build the programs yourself](#build-from-source).

## Install on Linux and macOS

```sh
unzip nsf-lens-<version>-linux-x64.zip
sudo install nsf-lens-<version>-linux-x64/nsf-lens /usr/local/bin/
nsf-lens --version
```

For a Mac, the name ends with `macos-arm64`. The programs are not notarized by Apple, so macOS can refuse to open them after a download with
the browser. Building them yourself avoids that.

## Install the extension for VS Code

1. Install `nsf-lens` as described above.
2. In VS Code, open the command palette (`Ctrl+Shift+P`), choose **Extensions: Install from VSIX...** and select the
   file `nsf-lens-vscode-<version>.vsix`. Or in a terminal:

   ```powershell
   code --install-extension nsf-lens-vscode-<version>.vsix
   ```

3. If `nsf-lens` is not in the `PATH`, enter its full path in the setting `nsfLens.program`, for example
   `C:\Tools\nsf-lens\nsf-lens.exe`.
4. If your LotusScript includes files with `%INCLUDE`, enter their folders in the setting `nsfLens.includeFolders`, for example
   `C:\Program Files\HCL\Notes`.
5. Right-click a database in the explorer and choose **Open Notes Database as Folder**.

[What the extension can do](../editors/vscode/README.md)

## Update and remove

- **Update:** close the databases in VS Code and stop AI programs that use the server, since they keep `nsf-lens` open.
  Then replace the files, install the new `.vsix`, and start **Developer: Reload Window** in VS Code.
- **Remove:** delete the folder and its entry in the `PATH`, and uninstall the extension in VS Code. Nothing else is
  installed.

## Check the download

Compare the checksum with the line in `SHA256SUMS.txt`:

```powershell
Get-FileHash nsf-lens-<version>-windows-x64.zip
```

GitHub builds the files from the source code of the release. With the [GitHub CLI](https://cli.github.com), you can check that a file
comes from there:

```powershell
gh attestation verify nsf-lens-<version>-windows-x64.zip --repo frocentus/nsf-lens
```

## Build from source

You need [Git](https://git-scm.com) and [Rust](https://www.rust-lang.org/tools/install) 1.75 or later. Notes is not necessary.

```powershell
git clone https://github.com/frocentus/nsf-lens.git
```

```powershell
cd nsf-lens
```

**Install `nsf-lens`** into the folder of Cargo, which is in the `PATH` already:

```powershell
cargo install --locked --path crates/nsf-cli
```

**Build the other programs**; they are then in `target/release/examples`:

```powershell
cargo build --release --locked -p nsf-writer --example write_design --example sign_design
```

**If the linker is missing on Windows** (`link.exe not found`), install the Visual Studio Build Tools with "Desktop development with
C++". Or use the GNU toolchain, which needs no Visual Studio:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
```

```powershell
cargo +stable-x86_64-pc-windows-gnu install --locked --path crates/nsf-cli
```

**Pack the extension.** This only needs [Node.js](https://nodejs.org), without any packages:

```powershell
cd editors/vscode
```

```powershell
node pack.js nsf-lens.vsix
```

```powershell
code --install-extension nsf-lens.vsix
```

Tests and more for developers are on the [development page](development.md).

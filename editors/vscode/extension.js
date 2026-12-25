'use strict';
// Shows the design of HCL Notes databases as folders. An address is
// `nsf:/C:/Databases/orders.nsf/forms/Order.txt`.

const fs = require('fs');
const path = require('path');
const vscode = require('vscode');
const { Design } = require('./design');

const SCHEME = 'nsf';
const MOST_LINES = 1000;

/** The path of the database, and the one of the file in it. */
function split(uri) {
  const match = /^(.*?\.(?:nsf|ntf))(?:\/(.*))?$/i.exec(uri.path);
  if (!match) {
    throw vscode.FileSystemError.FileNotFound(uri);
  }
  const database = vscode.Uri.file(match[1]).fsPath;
  return { database, inside: (match[2] || '').replace(/\/$/, '') };
}

class DesignFiles {
  constructor() {
    this.changed = new vscode.EventEmitter();
    this.onDidChangeFile = this.changed.event;
    this.designs = new Map();
  }

  /** The design of a database, read again if the file was changed. */
  async design(database, uri) {
    let state;
    try {
      state = await fs.promises.stat(database);
    } catch {
      throw vscode.FileSystemError.FileNotFound(uri);
    }
    let known = this.designs.get(database);
    if (!known) {
      const program = () => vscode.workspace.getConfiguration('nsfLens').get('program');
      known = { design: new Design(program, database), time: state.mtimeMs, size: state.size };
      this.designs.set(database, known);
    } else if (known.time !== state.mtimeMs || known.size !== state.size) {
      known.design.forget();
      known.time = state.mtimeMs;
      known.size = state.size;
    }
    return known;
  }

  async entry(uri) {
    const { database, inside } = split(uri);
    const known = await this.design(database, uri);
    const entry = (await this.read(() => known.design.entries())).get(inside);
    if (!entry) {
      throw vscode.FileSystemError.FileNotFound(uri);
    }
    return { entry, inside, known };
  }

  /** The editor shows such errors to the user. */
  async read(action) {
    try {
      return await action();
    } catch (error) {
      throw vscode.FileSystemError.Unavailable(error.message);
    }
  }

  async stat(uri) {
    const { entry, known } = await this.entry(uri);
    return {
      type: entry.children ? vscode.FileType.Directory : vscode.FileType.File,
      ctime: known.time,
      mtime: known.time,
      size: entry.children ? 0 : entry.size,
      permissions: vscode.FilePermission.Readonly,
    };
  }

  async readDirectory(uri) {
    const { entry, inside, known } = await this.entry(uri);
    if (!entry.children) {
      throw vscode.FileSystemError.FileNotADirectory(uri);
    }
    const entries = await known.design.entries();
    return [...entry.children].map((name) => {
      const child = entries.get(inside ? `${inside}/${name}` : name);
      return [name, child.children ? vscode.FileType.Directory : vscode.FileType.File];
    });
  }

  async readFile(uri) {
    const { entry, inside, known } = await this.entry(uri);
    if (entry.children) {
      throw vscode.FileSystemError.FileIsADirectory(uri);
    }
    return this.read(() => known.design.file(inside));
  }

  watch(uri) {
    const { database } = split(uri);
    const listener = (now, before) => {
      if (now.mtimeMs !== before.mtimeMs || now.size !== before.size) {
        this.changed.fire([{ type: vscode.FileChangeType.Changed, uri }]);
      }
    };
    // Notes replaces and locks the file, so events of the system are not enough.
    fs.watchFile(database, { interval: 2000, persistent: false }, listener);
    return new vscode.Disposable(() => fs.unwatchFile(database, listener));
  }

  // Databases are only read.
  createDirectory(uri) {
    throw vscode.FileSystemError.NoPermissions(uri);
  }
  writeFile(uri) {
    throw vscode.FileSystemError.NoPermissions(uri);
  }
  delete(uri) {
    throw vscode.FileSystemError.NoPermissions(uri);
  }
  rename(uri) {
    throw vscode.FileSystemError.NoPermissions(uri);
  }

  dispose() {
    for (const { design } of this.designs.values()) {
      design.stop();
    }
    this.designs.clear();
  }
}

/** The folder for a database. */
function folder(database) {
  return vscode.Uri.file(database).with({ scheme: SCHEME });
}

async function open(uri) {
  if (!uri) {
    const chosen = await vscode.window.showOpenDialog({
      filters: { 'Notes databases': ['nsf', 'ntf'] },
      openLabel: 'Open as Folder',
    });
    uri = chosen && chosen[0];
  }
  if (!uri) {
    return;
  }
  const target = folder(uri.fsPath);
  try {
    // Shows why a database cannot be read before the folder appears.
    await vscode.workspace.fs.readDirectory(target);
  } catch (error) {
    vscode.window.showErrorMessage(`NSF-Lens: ${error.message}`);
    return;
  }
  const count = (vscode.workspace.workspaceFolders || []).length;
  const name = path.basename(uri.fsPath);
  vscode.workspace.updateWorkspaceFolders(count, 0, { uri: target, name });
}

/** The database to search: the one of the element, or one of the open ones. */
async function chooseDatabase(uri) {
  const active = vscode.window.activeTextEditor && vscode.window.activeTextEditor.document.uri;
  const near = [uri, active].find((u) => u && u.scheme === SCHEME);
  if (near) {
    return split(near).database;
  }
  const folders = (vscode.workspace.workspaceFolders || []).filter((f) => f.uri.scheme === SCHEME);
  const items = folders.map((f) => ({ label: f.name, database: split(f.uri).database }));
  if (items.length === 0) {
    vscode.window.showInformationMessage('NSF-Lens: open a database as folder first.');
    return undefined;
  }
  const chosen = items.length === 1 ? items[0] : await vscode.window.showQuickPick(items);
  return chosen && chosen.database;
}

async function search(files, uri) {
  const database = await chooseDatabase(uri);
  if (!database) {
    return;
  }
  const prompt = `Text to find in ${path.basename(database)}`;
  const text = await vscode.window.showInputBox({ prompt });
  if (!text) {
    return;
  }
  const root = folder(database);
  let found;
  try {
    const { design } = await files.design(database, root);
    found = await design.search(text, MOST_LINES);
  } catch (error) {
    vscode.window.showErrorMessage(`NSF-Lens: ${error.message}`);
    return;
  }
  const items = found.map((line) => ({
    label: line.text,
    description: `${line.path}:${line.line}`,
    line,
  }));
  const title = `${found.length} line(s) with '${text}'`;
  const chosen = await vscode.window.showQuickPick(items, { title, matchOnDescription: true });
  if (chosen) {
    const place = new vscode.Position(chosen.line.line - 1, 0);
    await vscode.window.showTextDocument(vscode.Uri.joinPath(root, chosen.line.path), {
      selection: new vscode.Range(place, place),
    });
  }
}

function activate(context) {
  const files = new DesignFiles();
  context.subscriptions.push(
    files,
    vscode.workspace.registerFileSystemProvider(SCHEME, files, { isCaseSensitive: true }),
    vscode.commands.registerCommand('nsfLens.open', open),
    vscode.commands.registerCommand('nsfLens.search', (uri) => search(files, uri)),
  );
}

module.exports = { activate };

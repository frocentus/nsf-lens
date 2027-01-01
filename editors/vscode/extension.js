'use strict';
// Shows the design of HCL Notes databases as folders. An address is
// `nsf:/C:/Databases/orders.nsf/forms/Order.txt`.

const fs = require('fs');
const path = require('path');
const vscode = require('vscode');
const { Design } = require('./design');
const { JavaProjects } = require('./java');
const problems = require('./problems');
const scripts = require('./scripts');
const suggestions = require('./suggestions');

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

/** The program, and its options for the folders with files for %INCLUDE. */
function program() {
  const settings = vscode.workspace.getConfiguration('nsfLens');
  const folders = settings.get('includeFolders').filter((folder) => folder !== '');
  return { path: settings.get('program'), options: folders.flatMap((folder) => ['--include', folder]) };
}

/** The same for the server for scripts and XPages, which reads the plugins, too. */
function serverProgram() {
  const { path, options } = program();
  const sources = vscode.workspace.getConfiguration('nsfLens').get('pluginSources');
  const plugins = sources.filter((source) => source !== '').flatMap((source) => ['--from', source]);
  return { path, options: [...options, ...plugins] };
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
      known = {
        design: new Design(program, database),
        time: state.mtimeMs,
        size: state.size,
        later: 0,
        // New files without contents, which are no design elements yet.
        empty: new Set(),
        // Files that have another name since the element has another title.
        moved: new Map(),
      };
      this.designs.set(database, known);
    } else if (known.time !== state.mtimeMs || known.size !== state.size) {
      known.design.forget();
      known.time = state.mtimeMs;
      known.size = state.size;
    }
    return known;
  }

  async entry(uri) {
    const { database, inside: path } = split(uri);
    const known = await this.design(database, uri);
    const inside = known.moved.get(path) || path;
    let entry = (await this.read(() => known.design.entries())).get(inside);
    if (!entry && known.empty.has(inside)) {
      entry = { size: 0 };
    }
    if (!entry) {
      throw vscode.FileSystemError.FileNotFound(uri);
    }
    return { entry, inside, known };
  }

  /** The names in the database of a file, for suggestions. */
  async names(uri) {
    if (uri.scheme !== SCHEME) {
      return { fields: [] };
    }
    return (await this.design(split(uri).database, uri)).design.names();
  }

  /** The mistakes in the text of a file of a working copy. */
  async check(uri, text) {
    const { database, inside } = split(uri);
    const { design, moved } = await this.design(database, uri);
    return design.canWrite ? design.check(moved.get(inside) || inside, text) : [];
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
      mtime: known.time + known.later,
      size: entry.children ? 0 : entry.size,
      permissions: known.design.canWrite ? undefined : vscode.FilePermission.Readonly,
    };
  }

  async readDirectory(uri) {
    const { entry, inside, known } = await this.entry(uri);
    if (!entry.children) {
      throw vscode.FileSystemError.FileNotADirectory(uri);
    }
    const entries = await known.design.entries();
    const found = [...entry.children].map((name) => {
      const child = entries.get(inside ? `${inside}/${name}` : name);
      return [name, child.children ? vscode.FileType.Directory : vscode.FileType.File];
    });
    const empty = [...known.empty].filter((file) => path.posix.dirname(file) === (inside || '.'));
    return [...found, ...empty.map((file) => [path.posix.basename(file), vscode.FileType.File])];
  }

  async readFile(uri) {
    const { entry, inside, known } = await this.entry(uri);
    if (entry.children) {
      throw vscode.FileSystemError.FileIsADirectory(uri);
    }
    if (known.empty.has(inside)) {
      return new Uint8Array();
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

  /** A database that can be changed. */
  async writable(uri) {
    const { database, inside } = split(uri);
    const known = await this.design(database, uri);
    if (!known.design.canWrite) {
      throw vscode.FileSystemError.NoPermissions('Only working copies (.work.nsf) can be changed.');
    }
    return { inside: known.moved.get(inside) || inside, known };
  }

  /** Reads the state of the file, so that the own change is not taken for another. */
  async written(uri, type) {
    const { database } = split(uri);
    const known = this.designs.get(database);
    const state = await fs.promises.stat(database);
    known.time = state.mtimeMs;
    known.size = state.size;
    this.changed.fire([{ type, uri }]);
  }

  /** The database can have another text than the editor, such as a name for a new column. */
  async showStored(uri, data) {
    const { inside, known } = await this.entry(uri).catch(() => ({}));
    const stored = known && (await known.design.file(inside).catch(() => undefined));
    if (!stored || stored.equals(Buffer.from(data))) {
      return;
    }
    // The editor reads a file again if its time is another one than after saving.
    setTimeout(() => {
      known.later += 1;
      this.changed.fire([{ type: vscode.FileChangeType.Changed, uri }]);
    }, 200);
  }

  /** Shows the file with the new name instead of the one with the old name. */
  async showMoved(uri, moved) {
    const { database, inside } = split(uri);
    const known = this.designs.get(database);
    const target = folder(database);
    const tabs = vscode.window.tabGroups.all.flatMap((group) => group.tabs);
    const old = tabs.filter((t) => t.input instanceof vscode.TabInputText && t.input.uri.toString() === uri.toString());
    try {
      if (old.length > 0) {
        await vscode.window.showTextDocument(vscode.Uri.joinPath(target, moved), { preview: false });
        await vscode.window.tabGroups.close(old);
      }
    } finally {
      known.moved.delete(inside);
      this.changed.fire([
        { type: vscode.FileChangeType.Deleted, uri },
        { type: vscode.FileChangeType.Created, uri: vscode.Uri.joinPath(target, moved) },
      ]);
    }
  }

  async writeFile(uri, data, options) {
    const { inside, known } = await this.writable(uri);
    const entry = (await this.read(() => known.design.entries())).get(inside);
    if (entry && entry.children) {
      throw vscode.FileSystemError.FileIsADirectory(uri);
    }
    const isNew = !entry;
    if (isNew && !options.create && !known.empty.has(inside)) {
      throw vscode.FileSystemError.FileNotFound(uri);
    }
    if (!isNew && options.create && !options.overwrite) {
      throw vscode.FileSystemError.FileExists(uri);
    }
    if (isNew && data.length === 0) {
      known.empty.add(inside);
      this.changed.fire([{ type: vscode.FileChangeType.Created, uri }]);
      return;
    }
    const { notes, moved } = await this.read(() => known.design.write(inside, Buffer.from(data), isNew));
    known.empty.delete(inside);
    if (moved) {
      // The editor still asks for the old name until it has the new file.
      known.moved.set(split(uri).inside, moved);
      setTimeout(() => this.showMoved(uri, moved), 300);
    }
    await this.written(uri, isNew ? vscode.FileChangeType.Created : vscode.FileChangeType.Changed);
    await this.showStored(uri, data);
    if (notes.length > 0) {
      vscode.window.setStatusBarMessage(`NSF-Lens: ${notes.join('; ')}`, 15000);
    }
  }

  async delete(uri) {
    const { inside, known } = await this.writable(uri);
    if (known.empty.delete(inside)) {
      this.changed.fire([{ type: vscode.FileChangeType.Deleted, uri }]);
      return;
    }
    const { entry } = await this.entry(uri);
    if (entry.children) {
      throw vscode.FileSystemError.NoPermissions('Folders cannot be deleted, only elements.');
    }
    await this.read(() => known.design.delete(inside));
    await this.written(uri, vscode.FileChangeType.Deleted);
  }

  async createDirectory(uri) {
    const { inside, known } = await this.writable(uri);
    if (!known.design.createFolder(inside)) {
      throw vscode.FileSystemError.NoPermissions('There are no such folders in databases.');
    }
    this.changed.fire([{ type: vscode.FileChangeType.Created, uri }]);
  }

  rename() {
    throw vscode.FileSystemError.NoPermissions('To rename an element, change the line with its title.');
  }

  dispose() {
    for (const { design } of this.designs.values()) {
      design.stop();
    }
    this.designs.clear();
  }
}

/** Copies a database, so that it can be changed, and opens the copy. */
async function createWorkingCopy(files, uri) {
  uri = uri || (await chooseFile('Create Working Copy'));
  if (!uri) {
    return;
  }
  const database = uri.fsPath;
  let copy;
  try {
    const { design } = await files.design(database, uri);
    copy = await design.createWorkingCopy();
  } catch (error) {
    vscode.window.showErrorMessage(`NSF-Lens: ${error.message}`);
    return;
  }
  await open(vscode.Uri.file(copy));
}

async function chooseFile(openLabel) {
  const filters = { 'Notes databases': ['nsf', 'ntf'] };
  const chosen = await vscode.window.showOpenDialog({ filters, openLabel });
  return chosen && chosen[0];
}

/** The folder for a database. */
function folder(database) {
  return vscode.Uri.file(database).with({ scheme: SCHEME });
}

async function open(uri) {
  uri = uri || (await chooseFile('Open as Folder'));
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

async function openJava(java, uri) {
  const database = uri && uri.scheme === 'file' ? uri.fsPath : await chooseDatabase(uri);
  if (database) {
    await java.createAndOpen(database);
  }
}

function activate(context) {
  const files = new DesignFiles();
  const java = new JavaProjects(
    program,
    async (database) => (await files.design(database, vscode.Uri.file(database))).design,
    (database, inside) => vscode.Uri.joinPath(folder(database), inside),
  );
  context.subscriptions.push(
    files,
    java,
    vscode.workspace.onDidSaveTextDocument((document) => java.saved(document)),
    vscode.workspace.registerFileSystemProvider(SCHEME, files, { isCaseSensitive: true }),
    ...suggestions.register((uri) => files.names(uri)),
    ...problems.register((uri, text) => files.check(uri, text)),
    ...scripts.register(serverProgram),
    vscode.commands.registerCommand('nsfLens.open', open),
    vscode.commands.registerCommand('nsfLens.copy', (uri) => createWorkingCopy(files, uri)),
    vscode.commands.registerCommand('nsfLens.search', (uri) => search(files, uri)),
    vscode.commands.registerCommand('nsfLens.openJava', (uri) => openJava(java, uri)),
    vscode.commands.registerCommand('nsfLens.buildJava', () => java.build()),
  );
}

module.exports = { activate };

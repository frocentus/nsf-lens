'use strict';
// Shows the design of HCL Notes databases as folders. An address is
// `nsf:/C:/Databases/orders.nsf/forms/Order.txt`.

const fs = require('fs');
const path = require('path');
const vscode = require('vscode');
const { Builds, sources } = require('./building');
const { Design } = require('./design');
const folding = require('./folding');
const jumps = require('./jumps');
const { JavaProjects } = require('./java');
const { PluginComparisons } = require('./plugins');
const problems = require('./problems');
const scripts = require('./scripts');
const { Previews } = require('./preview');
const { Signing } = require('./signing');
const { isCompiled, isRenamedWith, template } = require('./sources');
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

/** Shows a file with its new name where the one with the old name was. */
async function moveTabs(from, to) {
  for (const group of vscode.window.tabGroups.all) {
    const old = group.tabs.filter((t) => t.input instanceof vscode.TabInputText && t.input.uri.toString() === from.toString());
    if (old.length > 0) {
      const options = { preview: false, viewColumn: group.viewColumn, preserveFocus: !(group.isActive && old[0].isActive) };
      await vscode.window.showTextDocument(to, options);
      await vscode.window.tabGroups.close(old, true);
    }
  }
}

/** The same for the server for scripts and XPages, which reads the plugins, too. */
function serverProgram() {
  const { path, options } = program();
  const sources = vscode.workspace.getConfiguration('nsfLens').get('pluginSources');
  const plugins = sources.filter((source) => source !== '').flatMap((source) => ['--from', source]);
  return { path, options: [...options, ...plugins] };
}

class DesignFiles {
  /**
   * `stored` is called after each change of a database, and `compiled` when its classes are
   * old ones then. `mentioned` gets the places that still have the old name of a file.
   */
  constructor(stored, compiled, mentioned) {
    this.mentioned = mentioned;
    this.stored = stored;
    this.compiled = compiled;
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
    this.stored(database);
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
    try {
      await moveTabs(uri, vscode.Uri.joinPath(target, moved));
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
    const start = isNew && data.length === 0 ? template(inside) : undefined;
    if (isNew && data.length === 0 && !start) {
      known.empty.add(inside);
      this.changed.fire([{ type: vscode.FileChangeType.Created, uri }]);
      return;
    }
    const contents = Buffer.from(start || data);
    const { notes, moved } = await this.read(() => known.design.write(inside, contents, isNew));
    known.empty.delete(inside);
    if (moved) {
      // The editor still asks for the old name until it has the new file.
      known.moved.set(split(uri).inside, moved);
      setTimeout(() => this.showMoved(uri, moved), 300);
    }
    await this.written(uri, isNew ? vscode.FileChangeType.Created : vscode.FileChangeType.Changed);
    await this.showStored(uri, data);
    if (isCompiled(inside)) {
      this.compiled(split(uri).database);
    }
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
    if (isCompiled(inside)) {
      this.compiled(split(uri).database);
    }
  }

  async createDirectory(uri) {
    const { inside, known } = await this.writable(uri);
    if (!known.design.createFolder(inside)) {
      throw vscode.FileSystemError.NoPermissions('There are no such folders in databases.');
    }
    this.changed.fire([{ type: vscode.FileChangeType.Created, uri }]);
  }

  async rename(from, to) {
    const { inside, known } = await this.writable(from);
    const target = split(to);
    if (target.database !== split(from).database) {
      throw vscode.FileSystemError.NoPermissions('Elements cannot be moved to another database.');
    }
    const events = [
      { type: vscode.FileChangeType.Deleted, uri: from },
      { type: vscode.FileChangeType.Created, uri: to },
    ];
    if (known.empty.delete(inside)) {
      known.empty.add(target.inside);
      this.changed.fire(events);
      return;
    }
    const { entry } = await this.entry(from);
    if (entry.children) {
      throw vscode.FileSystemError.NoPermissions('Folders cannot be renamed, only the files in them.');
    }
    const ofDatabases = vscode.workspace.textDocuments.filter((d) => d.isDirty && d.uri.scheme === SCHEME);
    const unsaved = ofDatabases.find((d) => isRenamedWith(split(d.uri), split(from), d.getText()));
    if (unsaved) {
      throw vscode.FileSystemError.NoPermissions(`${split(unsaved.uri).inside} has changes; save it first.`);
    }
    const { files, edited, places } = await this.read(() => known.design.rename(inside, target.inside));
    await this.written(to, vscode.FileChangeType.Created);
    const root = folder(target.database);
    // Files that came along, and pages that use the new name of a control.
    for (const [old, now] of files) {
      events.push({ type: vscode.FileChangeType.Deleted, uri: vscode.Uri.joinPath(root, old) });
      events.push({ type: vscode.FileChangeType.Created, uri: vscode.Uri.joinPath(root, now) });
    }
    events.push(...edited.map((file) => ({ type: vscode.FileChangeType.Changed, uri: vscode.Uri.joinPath(root, file) })));
    known.later += edited.length > 0 ? 1 : 0;
    this.changed.fire(events);
    // After the editor knows that the files have other names.
    setTimeout(async () => {
      for (const [old, now] of files) {
        await moveTabs(vscode.Uri.joinPath(root, old), vscode.Uri.joinPath(root, now));
      }
    }, 300);
    if (isCompiled(target.inside)) {
      this.compiled(target.database);
    }
    if (places.length > 0) {
      this.mentioned(inside, places);
    }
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

async function comparePlugins(plugins, uri) {
  const isInside = uri && uri.scheme === SCHEME;
  const database = isInside ? split(uri).database : uri ? uri.fsPath : await chooseDatabase();
  if (database) {
    await plugins.compare(database);
  }
}

async function openJava(java, uri) {
  const database = uri && uri.scheme === 'file' ? uri.fsPath : await chooseDatabase(uri);
  if (database) {
    await java.createAndOpen(database);
  }
}

/** Builds and signs open databases and Java projects, and has the buttons for it. */
class Building {
  constructor() {
    this.signing = new Signing(program);
    this.previews = new Previews(program);
    this.builds = new Builds(program, (database) => this.signing.changed(database));
    /** The databases with changes since their last build. */
    this.waiting = new Set();
    const compiled = (database) => {
      this.waiting.add(database);
      this.show();
    };
    const mentioned = async (name, places) => {
      const { log } = this.builds;
      log.appendLine(`The old name of ${name} is still in:\n${places.map((place) => `  ${place}\n`).join('')}`);
      const message = `NSF-Lens: the old name of ${name} is still in ${places.length} line(s), which were not changed.`;
      if ((await vscode.window.showWarningMessage(message, 'Show')) === 'Show') {
        log.show(true);
      }
    };
    this.files = new DesignFiles((database) => this.signing.changed(database), compiled, mentioned);
    this.item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
    this.item.text = '$(tools) Build XPages and Java';
    this.item.tooltip = 'The database has new XPages, custom controls or Java files, but still the old classes.';
    this.item.command = 'nsfLens.build';
    this.java = new JavaProjects(
      program,
      async (database) => (await this.files.design(database, vscode.Uri.file(database))).design,
      (database, inside) => vscode.Uri.joinPath(folder(database), inside),
      (database, from, to) => this.files.rename(vscode.Uri.joinPath(folder(database), from), vscode.Uri.joinPath(folder(database), to)),
      this.builds,
      () => this.show(),
    );
    this.show();
  }

  /** The button is only there when there is something to build. */
  show() {
    return this.waiting.size > 0 || this.java.isWaiting() ? this.item.show() : this.item.hide();
  }

  /** Builds one database, or what was changed since the last build. */
  async build(uri) {
    if (!vscode.workspace.isTrusted) {
      vscode.window.showErrorMessage('NSF-Lens: a build can run code of the database, so it needs a window that you trust.');
      return false;
    }
    const active = vscode.window.activeTextEditor && vscode.window.activeTextEditor.document.uri;
    const near = uri || (active && active.scheme === SCHEME ? active : undefined);
    if (near) {
      return this.database(near.scheme === 'file' ? near.fsPath : split(near).database);
    }
    const waiting = [...this.waiting];
    if (this.java.open().length > 0 && !(await this.java.build())) {
      return false;
    }
    for (const database of waiting) {
      if (!(await this.database(database))) {
        return false;
      }
    }
    if (waiting.length === 0 && this.java.open().length === 0) {
      const database = await chooseDatabase();
      return database !== undefined && this.database(database);
    }
    return true;
  }

  /** Shows a database in the browser, with the page of this file if there is one. */
  async preview(uri) {
    if (!vscode.workspace.isTrusted) {
      vscode.window.showErrorMessage('NSF-Lens: the preview runs code of the database, so it needs a window that you trust.');
      return;
    }
    const active = vscode.window.activeTextEditor && vscode.window.activeTextEditor.document.uri;
    const near = uri || (active && active.scheme === SCHEME ? active : undefined);
    let database;
    let page = '';
    if (near && near.scheme === SCHEME) {
      const place = split(near);
      database = place.database;
      // A directory has no page.
      page = /\/.*\.[\w-]+$/.test(place.inside) ? place.inside : '';
    } else {
      database = near ? near.fsPath : await chooseDatabase();
    }
    if (!database || (this.isWorkingCopy(database) && !(await this.isReady(database)))) {
      return;
    }
    if (this.waiting.has(database)) {
      const message = `${path.basename(database)} still has old classes, so the browser shows the old pages. Build it first?`;
      const chosen = await vscode.window.showWarningMessage(message, { modal: true }, 'Build', 'Show Old Pages');
      if (!chosen || (chosen === 'Build' && !(await this.database(database)))) {
        return;
      }
    }
    await this.previews.show(database, page);
  }

  isWorkingCopy(database) {
    return database.toLowerCase().endsWith('.work.nsf');
  }

  /** Saves the files of a working copy. Others are not changed. */
  async isReady(database) {
    if (!this.isWorkingCopy(database)) {
      vscode.window.showErrorMessage('NSF-Lens: create a working copy of the database first. Only that one is changed.');
      return false;
    }
    const isOwn = ({ uri, isDirty }) => isDirty && uri.scheme === SCHEME && split(uri).database === database;
    for (const document of vscode.workspace.textDocuments.filter(isOwn)) {
      if (!(await document.save())) {
        return false;
      }
    }
    return true;
  }

  /** Signs one database, or the one that was changed. */
  async sign(uri) {
    if (!vscode.workspace.isTrusted) {
      vscode.window.showErrorMessage('NSF-Lens: a signature lets code run with your rights, so it needs a window that you trust.');
      return;
    }
    const active = vscode.window.activeTextEditor && vscode.window.activeTextEditor.document.uri;
    const near = uri || (active && active.scheme === SCHEME ? active : undefined);
    const changed = [...new Set([...this.signing.unsigned, ...this.java.databases()])];
    let database;
    if (near) {
      database = near.scheme === 'file' ? near.fsPath : split(near).database;
    } else {
      database = changed.length === 1 ? changed[0] : await chooseDatabase();
    }
    if (!database || !(await this.isReady(database))) {
      return;
    }
    const isProject = this.java.isWaiting() && this.java.databases().includes(database);
    if (this.waiting.has(database) || isProject) {
      const message = `${path.basename(database)} still has old classes. New ones need another signature. Build it first?`;
      const chosen = await vscode.window.showWarningMessage(message, { modal: true }, 'Build and Sign', 'Only Sign');
      if (!chosen || (chosen === 'Build and Sign' && !(await (isProject ? this.build() : this.database(database))))) {
        return;
      }
    }
    await this.signing.sign(database);
  }

  async database(database) {
    if (!(await this.isReady(database))) {
      return false;
    }
    const from = await sources();
    if (!from) {
      return false;
    }
    // What is saved during the build needs another one.
    this.waiting.delete(database);
    const args = ['build', database, ...from.flatMap((source) => ['--from', source])];
    const root = folder(database);
    const isBuilt = await this.builds.build(database, args, (file) => vscode.Uri.joinPath(root, file));
    if (!isBuilt) {
      this.waiting.add(database);
    }
    this.show();
    return isBuilt;
  }

  dispose() {
    this.item.dispose();
    this.signing.dispose();
    this.previews.dispose();
    this.files.dispose();
    this.builds.dispose();
  }
}

function activate(context) {
  const building = new Building();
  const { files, java } = building;
  const plugins = new PluginComparisons(program);
  context.subscriptions.push(
    building,
    plugins,
    vscode.workspace.onDidSaveTextDocument((document) => java.saved(document)),
    vscode.workspace.onDidRenameFiles((event) => java.renamed(event.files)),
    vscode.workspace.registerFileSystemProvider(SCHEME, files, { isCaseSensitive: true }),
    ...suggestions.register((uri) => files.names(uri)),
    ...problems.register((uri, text) => files.check(uri, text)),
    ...scripts.register(serverProgram),
    folding.register(),
    ...jumps.register((uri) => files.names(uri)),
    vscode.commands.registerCommand('nsfLens.open', open),
    vscode.commands.registerCommand('nsfLens.copy', (uri) => createWorkingCopy(files, uri)),
    vscode.commands.registerCommand('nsfLens.search', (uri) => search(files, uri)),
    vscode.commands.registerCommand('nsfLens.openJava', (uri) => openJava(java, uri)),
    vscode.commands.registerCommand('nsfLens.build', (uri) => building.build(uri)),
    vscode.commands.registerCommand('nsfLens.sign', (uri) => building.sign(uri)),
    vscode.commands.registerCommand('nsfLens.preview', (uri) => building.preview(uri)),
    vscode.commands.registerCommand('nsfLens.comparePlugins', (uri) => comparePlugins(plugins, uri)),
  );
}

module.exports = { activate };

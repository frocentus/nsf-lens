'use strict';
// Java files of a database as a project for the Java extension of VS Code. That one
// only reads real files, so there is a directory next to the working copy.

const fs = require('fs');
const path = require('path');
const vscode = require('vscode');
const { run, sources } = require('./building');
const { JavaFiles, projectFolder } = require('./java-files');

const JAVA = 'redhat.java';

class JavaProjects {
  /**
   * @param {() => { path: string }} program
   * @param {(database: string) => Promise<import('./design').Design>} design
   * @param {(database: string, inside: string) => vscode.Uri} address of a file in a database
   * @param {(database: string, from: string, to: string) => Promise<void>} rename a file there
   * @param {import('./building').Builds} builds
   * @param {() => void} changed when there can be something to build, or nothing any more
   */
  constructor(program, design, address, rename, builds, changed) {
    this.program = program;
    this.design = design;
    this.address = address;
    this.rename = rename;
    this.builds = builds;
    this.changed = changed;
    this.projects = new Map();
  }

  /** The projects among the open folders. They name programs, so the user has to trust them. */
  open() {
    if (!vscode.workspace.isTrusted) {
      return [];
    }
    const folders = (vscode.workspace.workspaceFolders || []).filter((f) => f.uri.scheme === 'file');
    return folders.map((f) => f.uri.fsPath).filter((folder) => JavaFiles.isProject(folder));
  }

  project(folder) {
    let project = this.projects.get(folder);
    if (!project) {
      const database = () => path.normalize(project.state().database);
      project = new JavaFiles(
        folder,
        async (file) => {
          const design = await this.design(database());
          return (await design.entries()).has(file) ? design.file(file) : undefined;
        },
        async (file, data, create) => void (await (await this.design(database())).write(file, data, create)),
        (file) => this.ask(database(), folder, file),
        (from, to) => this.rename(database(), from, to),
      );
      this.projects.set(folder, project);
    }
    return project;
  }

  /** The databases of the open projects. */
  databases() {
    return this.open().map((folder) => path.normalize(this.project(folder).state().database));
  }

  /** Whether a database has newer sources than classes. */
  isWaiting() {
    return this.open().some((folder) => this.project(folder).isOpen());
  }

  /** Whether to replace what was changed in the database in the meantime. */
  async ask(database, folder, file) {
    const message = `${file} was also changed in ${path.basename(database)}. Replace it there?`;
    const chosen = await vscode.window.showWarningMessage(message, { modal: true }, 'Replace', 'Compare');
    if (chosen === 'Compare') {
      const own = vscode.Uri.file(path.join(folder, file));
      const title = `${path.basename(file)}: database and project`;
      await vscode.commands.executeCommand('vscode.diff', this.address(database, file), own, title);
    }
    return chosen === 'Replace';
  }

  async save(folder, file) {
    const project = this.project(folder);
    try {
      const result = await project.save(file);
      const database = path.basename(project.state().database);
      if (result === 'written') {
        const isBuilt = file.startsWith('java/');
        const rest = isBuilt ? 'its classes are the old ones until the next build' : 'build its classes in Designer';
        vscode.window.setStatusBarMessage(`NSF-Lens: written into ${database}; ${rest}`, 15000);
      } else if (result === 'kept') {
        vscode.window.setStatusBarMessage(`NSF-Lens: not written into ${database}`, 15000);
      }
      return result;
    } catch (error) {
      vscode.window.showErrorMessage(`NSF-Lens: ${file} was not written into the database: ${error.message}`);
      return 'failed';
    } finally {
      this.changed();
    }
  }

  /** After the editor saved a file. */
  async saved(document) {
    if (document.uri.scheme !== 'file') {
      return;
    }
    for (const folder of this.open()) {
      const file = this.project(folder).inside(document.uri.fsPath);
      if (file && /^(?:java|files)\//.test(file)) {
        await this.save(folder, file);
      }
    }
  }

  /** After files or folders got another name, such as by the Java extension. */
  async renamed(files) {
    for (const folder of this.open()) {
      const project = this.project(folder);
      for (const { oldUri, newUri } of files.filter((f) => f.newUri.scheme === 'file')) {
        const [from, to] = [oldUri, newUri].map((uri) => project.inside(uri.fsPath));
        if (!from) {
          continue;
        }
        try {
          await project.rename(from, to);
        } catch (error) {
          vscode.window.showErrorMessage(`NSF-Lens: ${from} has its old name in the database: ${error.message}`);
        }
      }
    }
    this.changed();
  }

  /** Creates the project of a working copy, or brings it up to date, and opens it. */
  async create(database) {
    if (!database.toLowerCase().endsWith('.work.nsf')) {
      vscode.window.showErrorMessage('NSF-Lens: create a working copy of the database first. Only that one is changed.');
      return undefined;
    }
    const from = await sources();
    if (!from) {
      return undefined;
    }
    const folder = projectFolder(database);
    const args = ['java-project', database, folder, ...from.flatMap((source) => ['--from', source])];
    try {
      const options = { location: vscode.ProgressLocation.Notification, title: 'Reading the plugins' };
      const output = await vscode.window.withProgress(options, () => run(this.program().path, args));
      this.builds.log.appendLine(output);
      const count = output.split('\n').filter((line) => line.startsWith('Note: ')).length;
      if (count > 0) {
        this.builds.log.show(true);
      }
      return folder;
    } catch (error) {
      vscode.window.showErrorMessage(`NSF-Lens: ${error.message}`);
      return undefined;
    }
  }

  async createAndOpen(database) {
    const folder = await this.create(database);
    if (!folder) {
      return;
    }
    if (!vscode.extensions.getExtension(JAVA)) {
      const find = 'Show Extension';
      const message = 'NSF-Lens: for suggestions and errors in Java, install the extension "Language Support for Java(TM) by Red Hat".';
      vscode.window.showInformationMessage(message, find).then((chosen) => {
        if (chosen === find) {
          vscode.commands.executeCommand('workbench.extensions.search', JAVA);
        }
      });
    }
    // The settings of the project only count in a window of its own.
    await vscode.commands.executeCommand('vscode.openFolder', vscode.Uri.file(folder), { forceNewWindow: true });
  }

  /** Writes what is not in the databases yet, and compiles it there. */
  async build() {
    await vscode.workspace.saveAll(false);
    for (const folder of this.open()) {
      const project = this.project(folder);
      for (const file of project.changed()) {
        if (!['written', 'same'].includes(await this.save(folder, file))) {
          return false;
        }
      }
      const database = path.normalize(project.state().database);
      const address = (file) => {
        const own = path.join(folder, file);
        return fs.existsSync(own) ? vscode.Uri.file(own) : this.address(database, file);
      };
      const isBuilt = await project.inTurn(() => this.builds.build(database, ['java-build', folder], address));
      this.changed();
      if (!isBuilt) {
        return false;
      }
    }
    return true;
  }
}

module.exports = { JavaProjects };

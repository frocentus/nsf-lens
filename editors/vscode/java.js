'use strict';
// Java files of a database as a project for the Java extension of VS Code. That one
// only reads real files, so there is a directory next to the working copy.

const { spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const vscode = require('vscode');
const { JavaFiles, projectFolder } = require('./java-files');

const JAVA = 'redhat.java';

/** Runs nsf-lens to its end and returns its output. */
function run(program, args) {
  return new Promise((resolve, reject) => {
    const child = spawn(program, args, { cwd: os.homedir(), windowsHide: true });
    let output = '';
    let errors = '';
    child.stdout.setEncoding('utf8').on('data', (data) => (output += data));
    child.stderr.setEncoding('utf8').on('data', (data) => (errors += data));
    child.on('error', (error) => {
      const missing = error.code === 'ENOENT';
      const hint = 'The program nsf-lens was not found. Set its path in nsfLens.program.';
      reject(new Error(missing ? hint : error.message));
    });
    child.on('close', (code) => {
      const reason = errors.trim().replace(/^nsf-lens: /, '');
      return code === 0 ? resolve(output) : reject(new Error(reason || `nsf-lens ended with ${code}`));
    });
  });
}

/** Where the plugins are: what the user set, or a Notes folder that is known already. */
async function sources() {
  const settings = vscode.workspace.getConfiguration('nsfLens');
  const set = settings.get('pluginSources').filter((folder) => folder !== '');
  if (set.length > 0) {
    return set;
  }
  const isNotes = (folder) => ['framework', 'osgi'].some((name) => fs.existsSync(path.join(folder, name)));
  const known = settings.get('includeFolders').filter((folder) => folder !== '' && isNotes(folder));
  if (known.length > 0) {
    return known;
  }
  const title = 'Program folder of HCL Notes, with the plugins for Java and XPages';
  const chosen = await vscode.window.showOpenDialog({ canSelectFolders: true, canSelectFiles: false, title });
  if (!chosen) {
    return undefined;
  }
  const folders = [chosen[0].fsPath];
  await settings.update('pluginSources', folders, vscode.ConfigurationTarget.Global);
  return folders;
}

class JavaProjects {
  /**
   * @param {() => { path: string }} program
   * @param {(database: string) => Promise<import('./design').Design>} design
   * @param {(database: string, inside: string) => vscode.Uri} address of a file in a database
   */
  constructor(program, design, address) {
    this.program = program;
    this.design = design;
    this.address = address;
    this.log = vscode.window.createOutputChannel('NSF-Lens Java');
    this.item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
    this.item.text = '$(tools) Build Java into the database';
    this.item.tooltip = 'The database has new Java files, but still their old classes.';
    this.item.command = 'nsfLens.buildJava';
    this.projects = new Map();
    this.show();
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
        async (file) => (await this.design(database())).file(file),
        async (file, data) => void (await (await this.design(database())).write(file, data, false)),
        (file) => this.ask(database(), folder, file),
      );
      this.projects.set(folder, project);
    }
    return project;
  }

  /** The button is only there when there is something to build. */
  show() {
    const isOpen = this.open().some((folder) => this.project(folder).isOpen());
    return isOpen ? this.item.show() : this.item.hide();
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
        const rest = isBuilt ? 'its classes are built with "Build Java"' : 'build its classes in Designer';
        vscode.window.setStatusBarMessage(`NSF-Lens: written into ${database}; ${rest}`, 15000);
      } else if (result === 'kept') {
        vscode.window.setStatusBarMessage(`NSF-Lens: not written into ${database}`, 15000);
      } else if (result === 'unknown' && file.endsWith('.java')) {
        vscode.window.showWarningMessage(
          `NSF-Lens: ${file} is only here. New Java files have to be created in Designer.`,
        );
      }
      return result;
    } catch (error) {
      vscode.window.showErrorMessage(`NSF-Lens: ${file} was not written into the database: ${error.message}`);
      return 'failed';
    } finally {
      this.show();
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
      this.log.appendLine(output);
      const count = output.split('\n').filter((line) => line.startsWith('Note: ')).length;
      if (count > 0) {
        this.log.show(true);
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

  /** Writes what is not in the database yet, and compiles it there. */
  async build() {
    const folders = this.open();
    if (folders.length === 0) {
      vscode.window.showInformationMessage('NSF-Lens: open the Java project of a database first.');
      return false;
    }
    await vscode.workspace.saveAll(false);
    for (const folder of folders) {
      const project = this.project(folder);
      for (const file of project.changed()) {
        if (!['written', 'same'].includes(await this.save(folder, file))) {
          return false;
        }
      }
      const name = path.basename(project.state().database);
      try {
        const options = { location: vscode.ProgressLocation.Notification, title: `Building Java for ${name}` };
        const build = () => project.inTurn(() => run(this.program().path, ['java-build', folder]));
        const output = await vscode.window.withProgress(options, build);
        this.log.appendLine(output);
        vscode.window.setStatusBarMessage(`NSF-Lens: ${output.split('\n')[0]} (${name})`, 15000);
      } catch (error) {
        this.log.appendLine(error.message);
        this.log.show(true);
        const last = error.message.split('\n').pop();
        vscode.window.showErrorMessage(`NSF-Lens: ${last}`);
        return false;
      } finally {
        this.show();
      }
    }
    return true;
  }

  dispose() {
    this.item.dispose();
    this.log.dispose();
  }
}

module.exports = { JavaProjects };

'use strict';
// Compiles XPages, custom controls and Java in a working copy, and shows the mistakes
// at their lines.

const { spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const vscode = require('vscode');
const { mistakesIn } = require('./sources');

/** Runs nsf-lens to its end and returns its output. An error has it, too. */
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
      const error = new Error(reason || `nsf-lens ended with ${code}`);
      return code === 0 ? resolve(output) : reject(Object.assign(error, { output }));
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

/** The text of a line without the spaces around it. */
async function rangeOf(uri, line) {
  try {
    const text = (await vscode.workspace.openTextDocument(uri)).lineAt(line);
    return new vscode.Range(line, text.firstNonWhitespaceCharacterIndex, line, text.range.end.character);
  } catch {
    return new vscode.Range(line, 0, line, 0);
  }
}

class Builds {
  /**
   * @param {() => { path: string }} program
   * @param {(database: string) => void} written when a database has new classes
   */
  constructor(program, written) {
    this.program = program;
    this.written = written;
    this.log = vscode.window.createOutputChannel('NSF-Lens Build');
    this.shown = vscode.languages.createDiagnosticCollection('nsf-lens-build');
    /** The files with mistakes of the last build of a database. */
    this.wrong = new Map();
  }

  /**
   * Returns whether the classes are up to date now. `address` is the one of a file in the
   * design.
   */
  async build(database, args, address) {
    const name = path.basename(database);
    for (const uri of this.wrong.get(database) || []) {
      this.shown.delete(uri);
    }
    this.wrong.delete(database);
    try {
      const options = { location: vscode.ProgressLocation.Notification, title: `Building ${name}` };
      const output = await vscode.window.withProgress(options, () => run(this.program().path, args));
      this.log.appendLine(output);
      this.written(database);
      vscode.window.setStatusBarMessage(`NSF-Lens: ${output.split('\n')[0]} (${name})`, 15000);
      return true;
    } catch (error) {
      this.log.appendLine(error.message);
      await this.show(database, mistakesIn(error.message), address);
      this.tell(error.message);
      return false;
    }
  }

  async show(database, mistakes, address) {
    const files = new Map();
    for (const { file, line, message } of mistakes) {
      const uri = address(file);
      const diagnostic = new vscode.Diagnostic(await rangeOf(uri, line), message, vscode.DiagnosticSeverity.Error);
      diagnostic.source = 'NSF-Lens Build';
      const key = uri.toString();
      files.set(key, { uri, found: [...(files.get(key) || { found: [] }).found, diagnostic] });
    }
    for (const { uri, found } of files.values()) {
      this.shown.set(uri, found);
    }
    this.wrong.set(database, [...files.values()].map(({ uri }) => uri));
  }

  async tell(text) {
    const count = mistakesIn(text).length;
    const show = count > 0 ? 'Show Problems' : 'Show Output';
    // The last line is the summary if there are mistakes.
    const chosen = await vscode.window.showErrorMessage(`NSF-Lens: ${text.split('\n').pop()}`, show);
    if (chosen && count > 0) {
      vscode.commands.executeCommand('workbench.actions.view.problems');
    } else if (chosen) {
      this.log.show(true);
    }
  }

  dispose() {
    this.log.dispose();
    this.shown.dispose();
  }
}

module.exports = { Builds, run, sources };

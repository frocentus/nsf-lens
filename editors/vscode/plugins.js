'use strict';
// Shows which versions of plugins a Notes client and update sites have, next to each other.

const path = require('path');
const vscode = require('vscode');
const { run, sources } = require('./building');

const SCHEME = 'nsf-lens-plugins';

class PluginComparisons {
  /** @param {() => { path: string }} program */
  constructor(program) {
    this.program = program;
    this.texts = new Map();
    this.changed = new vscode.EventEmitter();
    this.onDidChange = this.changed.event;
    this.registered = vscode.workspace.registerTextDocumentContentProvider(SCHEME, this);
  }

  provideTextDocumentContent(uri) {
    return this.texts.get(uri.toString()) || '';
  }

  /** Two places at least, as one alone cannot be compared. */
  async places() {
    const known = await sources();
    if (!known || known.length > 1) {
      return known;
    }
    const chosen = await vscode.window.showOpenDialog({
      title: `Update site to compare with ${known[0]}`,
      filters: { 'Update sites': ['nsf', 'ntf', 'zip'] },
      canSelectMany: true,
    });
    return chosen && [...known, ...chosen.map((uri) => uri.fsPath)];
  }

  async compare(database) {
    const places = await this.places();
    if (!places) {
      return;
    }
    const name = path.basename(database);
    const args = ['plugins', database, '--compare', ...places.flatMap((place) => ['--from', place])];
    const options = { location: vscode.ProgressLocation.Notification, title: `Comparing the plugins for ${name}` };
    let text;
    try {
      text = await vscode.window.withProgress(options, () => run(this.program().path, args));
    } catch (error) {
      // If something is missing, this is an error, but the comparison is there.
      if (!error.output) {
        vscode.window.showErrorMessage(`NSF-Lens: ${error.message}`);
        return;
      }
      text = error.output;
    }
    const uri = vscode.Uri.from({ scheme: SCHEME, path: `/Plugins for ${name}.txt`, query: database });
    this.texts.set(uri.toString(), text);
    this.changed.fire(uri);
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
  }

  dispose() {
    this.registered.dispose();
    this.changed.dispose();
  }
}

module.exports = { PluginComparisons };

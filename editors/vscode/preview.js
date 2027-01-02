'use strict';
// Shows databases in the browser, with the web server of the Notes client. The program runs in a
// terminal, where the user sees what the server says, and where Notes can ask for a password.

const os = require('os');
const path = require('path');
const vscode = require('vscode');
const { sources } = require('./building');

class Previews {
  /** @param {() => { path: string }} program */
  constructor(program) {
    this.program = program;
    /** There is only one at a time: the database and its terminal. */
    this.running = undefined;
    this.closed = vscode.window.onDidCloseTerminal((terminal) => {
      if (this.running && this.running.terminal === terminal) {
        this.running = undefined;
      }
    });
  }

  /**
   * Starts the web server, or shows the current state with the one that is running.
   * @param {string} database
   * @param {string} page the path of a file in the design, or nothing for the usual first page
   */
  async show(database, page) {
    if (process.platform !== 'win32') {
      vscode.window.showErrorMessage('NSF-Lens: the preview needs Windows with an installed Notes client.');
      return;
    }
    if (this.running && this.running.database === database) {
      this.running.terminal.show(true);
      this.running.terminal.sendText(page);
      return;
    }
    const from = await sources();
    if (!from) {
      return;
    }
    if (this.running) {
      this.running.terminal.dispose();
    }
    const options = vscode.workspace.getConfiguration('nsfLens').get('previewOptions');
    const terminal = vscode.window.createTerminal({
      name: `Preview ${path.basename(database)}`,
      shellPath: this.program().path,
      shellArgs: [
        'preview',
        '--wait',
        database,
        ...from.flatMap((source) => ['--from', source]),
        ...(page ? ['--page', page] : []),
        ...options,
      ],
      cwd: os.homedir(),
      iconPath: new vscode.ThemeIcon('globe'),
    });
    this.running = { database, terminal };
    terminal.show(true);
  }

  dispose() {
    this.closed.dispose();
  }
}

module.exports = { Previews };

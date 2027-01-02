'use strict';
// Signs working copies with the Notes ID of the user. This runs in a terminal, where the
// user sees what is signed and is asked, and where Notes can ask for a password.

const fs = require('fs');
const os = require('os');
const path = require('path');
const vscode = require('vscode');
const { sources } = require('./building');

/** Changes when something is written into the file. */
function stateOf(database) {
  try {
    const { mtimeMs, size } = fs.statSync(database);
    return `${mtimeMs} ${size}`;
  } catch {
    return undefined;
  }
}

class Signing {
  /** @param {() => { path: string }} program */
  constructor(program) {
    this.program = program;
    /** The databases with changes since they were signed in this window. */
    this.unsigned = new Set();
    /** The terminals of those that are being signed. */
    this.running = new Map();
    this.item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
    this.item.text = '$(key) Sign Database';
    this.item.tooltip = 'The database was changed. Notes only runs agents that are signed, and asks before it runs other code without a signature.';
    this.item.command = 'nsfLens.sign';
    this.closed = vscode.window.onDidCloseTerminal((terminal) => this.ended(terminal));
  }

  /** Something was written into a database, so a signature is not valid anymore. */
  changed(database) {
    this.unsigned.add(database);
    this.show();
  }

  show() {
    return this.unsigned.size > 0 && process.platform === 'win32' ? this.item.show() : this.item.hide();
  }

  async sign(database) {
    if (process.platform !== 'win32') {
      vscode.window.showErrorMessage('NSF-Lens: signing needs Windows with an installed Notes client.');
      return;
    }
    const known = this.running.get(database);
    if (known) {
      known.terminal.show();
      return;
    }
    const from = await sources();
    if (!from) {
      return;
    }
    const terminal = vscode.window.createTerminal({
      name: `Sign ${path.basename(database)}`,
      shellPath: this.program().path,
      shellArgs: ['sign', '--wait', database, ...from.flatMap((source) => ['--from', source])],
      cwd: os.homedir(),
      iconPath: new vscode.ThemeIcon('key'),
    });
    this.running.set(database, { terminal, before: stateOf(database) });
    terminal.show();
  }

  /** After an error, the program has waited until the user has read it. */
  ended(terminal) {
    for (const [database, { terminal: own, before }] of this.running) {
      if (own !== terminal) {
        continue;
      }
      this.running.delete(database);
      const name = path.basename(database);
      const isDone = terminal.exitStatus && terminal.exitStatus.code === 0;
      if (isDone && stateOf(database) !== before) {
        this.unsigned.delete(database);
        this.show();
        vscode.window.showInformationMessage(`NSF-Lens: ${name} is signed.`);
      } else if (isDone) {
        vscode.window.setStatusBarMessage(`NSF-Lens: nothing was signed in ${name}`, 15000);
      }
    }
  }

  dispose() {
    this.closed.dispose();
    this.item.dispose();
  }
}

module.exports = { Signing };

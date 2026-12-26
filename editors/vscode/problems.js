'use strict';
// Underlines mistakes in formulas and in the texts of the design while the user
// types. The program checks the text and writes nothing.

const vscode = require('vscode');

const LANGUAGES = ['nsf-design', 'nsf-formula'];
/** Nobody wants to see a mistake in a word that is not finished. */
const PAUSE = 500;

class Problems {
  /** `check` returns the mistakes in the text of an address. */
  constructor(check) {
    this.check = check;
    this.shown = vscode.languages.createDiagnosticCollection('nsf-lens');
    this.timers = new Map();
  }

  /** Checks a text soon, if nothing else is typed until then. */
  later(document) {
    if (document.uri.scheme !== 'nsf' || !LANGUAGES.includes(document.languageId)) {
      return;
    }
    const key = document.uri.toString();
    clearTimeout(this.timers.get(key));
    const timer = setTimeout(() => {
      this.timers.delete(key);
      this.update(document);
    }, PAUSE);
    this.timers.set(key, timer);
  }

  async update(document) {
    const { uri, version } = document;
    let found = [];
    // What was read from the database has no mistakes.
    if (document.isDirty) {
      // Saving tells the user if the database or the program is the reason.
      found = await this.check(uri, document.getText()).catch(() => []);
    }
    // Another check follows if the text was changed since then.
    if (document.isClosed || document.version !== version) {
      return;
    }
    const diagnostics = found.map(({ line, start, end, message }) => {
      const range = new vscode.Range(line, start, line, end);
      const diagnostic = new vscode.Diagnostic(range, message, vscode.DiagnosticSeverity.Error);
      diagnostic.source = 'NSF-Lens';
      return diagnostic;
    });
    this.shown.set(uri, diagnostics);
  }

  forget(document) {
    const key = document.uri.toString();
    clearTimeout(this.timers.get(key));
    this.timers.delete(key);
    this.shown.delete(document.uri);
  }

  dispose() {
    for (const timer of this.timers.values()) {
      clearTimeout(timer);
    }
    this.timers.clear();
    this.shown.dispose();
  }
}

function register(check) {
  const problems = new Problems(check);
  return [
    problems,
    vscode.workspace.onDidChangeTextDocument(({ document }) => problems.later(document)),
    vscode.workspace.onDidSaveTextDocument((document) => problems.later(document)),
    vscode.workspace.onDidCloseTextDocument((document) => problems.forget(document)),
  ];
}

module.exports = { register };

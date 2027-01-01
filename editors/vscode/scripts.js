'use strict';
// Underlines mistakes in LotusScript, JavaScript and XPages while the user types: in
// files, in scripts of a database and in the texts of forms and views. For LotusScript,
// also suggests names and members, and shows the arguments of calls. For XPages,
// suggests and explains tags and properties. `nsf-lens lsp` finds
// all this, with the messages of the Language Server Protocol.

const { spawn } = require('child_process');
const os = require('os');
const vscode = require('vscode');

/** A program that ends again and again is not started again. */
const MOST_STARTS = 5;

const ANYWHERE = ['lotusscript', 'nsf-server-javascript'];
/** The editor itself checks JavaScript for browsers in files on the disk. */
const isScript = ({ languageId, uri }) =>
  ANYWHERE.includes(languageId) ||
  (uri.scheme === 'nsf' && (['nsf-design', 'javascript'].includes(languageId) || uri.path.endsWith('.xsp')));

/** Where LotusScript can be. */
const WITH_SCRIPTS = [{ language: 'lotusscript' }, { language: 'nsf-design' }];

/** XPages and custom controls. */
const XPAGES = [{ language: 'xml', scheme: 'nsf', pattern: '**/*.xsp' }];

const toRange = ({ start, end }) => new vscode.Range(start.line, start.character, end.line, end.character);

/** The numbers in the protocol are higher by one than those in the editor. */
function toItem({ label, kind, detail, documentation, sortText, textEdit, ...more }) {
  const item = new vscode.CompletionItem(label, kind - 1);
  item.detail = detail;
  item.documentation = documentation;
  item.sortText = sortText;
  const isSnippet = more.insertTextFormat === 2;
  item.insertText = isSnippet ? new vscode.SnippetString(textEdit.newText) : textEdit.newText;
  item.range = toRange(textEdit.range);
  item.command = more.command;
  item.additionalTextEdits = more.additionalTextEdits?.map(
    ({ range, newText }) => new vscode.TextEdit(toRange(range), newText),
  );
  return item;
}

function toHelp({ signatures, activeSignature, activeParameter }) {
  const help = new vscode.SignatureHelp();
  help.signatures = signatures.map(({ label, parameters }) => {
    const information = new vscode.SignatureInformation(label);
    information.parameters = parameters.map((p) => new vscode.ParameterInformation(p.label));
    return information;
  });
  help.activeSignature = activeSignature;
  help.activeParameter = activeParameter;
  return help;
}

class Scripts {
  /** @param {() => { path: string, options: string[] }} program */
  constructor(program) {
    this.program = program;
    this.shown = vscode.languages.createDiagnosticCollection('nsf-lens-scripts');
    this.child = undefined;
    this.starts = 0;
    /** The documents that the server knows. */
    this.open = new Map();
    /** What waits for an answer, by the number of the question. */
    this.asked = new Map();
    this.questions = 1;
  }

  start() {
    this.starts += 1;
    const { path, options } = this.program();
    const child = spawn(path, ['lsp', ...options], {
      cwd: os.homedir(),
      stdio: ['pipe', 'pipe', 'ignore'],
      windowsHide: true,
    });
    let rest = Buffer.alloc(0);
    child.stdout.on('data', (data) => {
      rest = this.receive(child, Buffer.concat([rest, data]));
    });
    child.stdin.on('error', () => {});
    const end = () => {
      this.forget(child);
      if (this.child === child) {
        this.child = undefined;
        this.shown.clear();
        this.open.clear();
      }
    };
    // Without the program, the user is told when a database is opened.
    child.on('error', end);
    child.on('close', end);
    this.child = child;
    const capabilities = { textDocument: { publishDiagnostics: { versionSupport: true } } };
    this.send({ id: 1, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities } });
    this.send({ method: 'initialized', params: {} });
    vscode.workspace.textDocuments.forEach((document) => this.opened(document));
  }

  /** The answer of the server, or undefined if there is none. */
  ask(method, params) {
    this.questions += 1;
    const id = this.questions;
    const { child } = this;
    return new Promise((resolve) => {
      this.asked.set(id, { child, resolve });
      this.send({ id, method, params });
    });
  }

  answered({ id, result }) {
    const question = this.asked.get(id);
    this.asked.delete(id);
    question?.resolve(result);
  }

  /** A server that has ended does not answer any more. */
  forget(child) {
    for (const [id, question] of this.asked) {
      if (question.child === child) {
        this.answered({ id });
      }
    }
  }

  /** The answer of the server about a place in a document. */
  async askAt(method, document, { line, character }, token) {
    const uri = document.uri.toString();
    if (!this.child || !this.open.has(uri)) {
      return undefined;
    }
    const answer = await this.ask(method, { textDocument: { uri }, position: { line, character } });
    return token.isCancellationRequested ? undefined : answer;
  }

  async provideCompletionItems(document, position, token) {
    const items = await this.askAt('textDocument/completion', document, position, token);
    return items?.map(toItem);
  }

  async provideHover(document, position, token) {
    const found = await this.askAt('textDocument/hover', document, position, token);
    if (!found) {
      return undefined;
    }
    const text = new vscode.MarkdownString().appendText(found.contents.value);
    return new vscode.Hover(text, toRange(found.range));
  }

  async provideSignatureHelp(document, position, token) {
    const help = await this.askAt('textDocument/signatureHelp', document, position, token);
    return help ? toHelp(help) : undefined;
  }

  send(message) {
    const text = JSON.stringify({ jsonrpc: '2.0', ...message });
    this.child.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
  }

  /** Reads the whole messages; returns the rest. */
  receive(child, data) {
    for (;;) {
      const end = data.indexOf('\r\n\r\n');
      const length = end < 0 ? null : /content-length: *(\d+)/i.exec(data.toString('latin1', 0, end));
      if (!length || data.length < end + 4 + Number(length[1])) {
        return data;
      }
      const after = end + 4 + Number(length[1]);
      const message = JSON.parse(data.toString('utf8', end + 4, after));
      data = data.subarray(after);
      if (this.child === child && message.method === 'textDocument/publishDiagnostics') {
        this.show(message.params);
      } else if (message.id !== undefined) {
        this.answered(message);
      }
    }
  }

  show({ uri, version, diagnostics }) {
    const document = this.open.get(uri);
    // Another answer follows if the text was changed since then.
    if (!document || document.isClosed || document.version !== version) {
      return;
    }
    const { Error, Information } = vscode.DiagnosticSeverity;
    const found = diagnostics.map(({ range, severity, message, source }) => {
      const kind = severity === 1 ? Error : Information;
      const diagnostic = new vscode.Diagnostic(toRange(range), message, kind);
      diagnostic.source = source;
      return diagnostic;
    });
    this.shown.set(document.uri, found);
  }

  opened(document) {
    if (!isScript(document)) {
      return;
    }
    if (!this.child) {
      if (this.starts < MOST_STARTS) {
        // This opens all documents.
        this.start();
      }
      return;
    }
    const uri = document.uri.toString();
    if (this.open.has(uri)) {
      return;
    }
    this.open.set(uri, document);
    const { languageId, version } = document;
    const textDocument = { uri, languageId, version, text: document.getText() };
    this.send({ method: 'textDocument/didOpen', params: { textDocument } });
  }

  changed(document) {
    const uri = document.uri.toString();
    if (!this.child || !this.open.has(uri)) {
      this.opened(document);
      return;
    }
    const textDocument = { uri, version: document.version };
    const contentChanges = [{ text: document.getText() }];
    this.send({ method: 'textDocument/didChange', params: { textDocument, contentChanges } });
  }

  saved(document) {
    const uri = document.uri.toString();
    if (this.child && this.open.has(uri)) {
      this.send({ method: 'textDocument/didSave', params: { textDocument: { uri } } });
    }
  }

  closed(document) {
    const uri = document.uri.toString();
    if (this.child && this.open.delete(uri)) {
      this.send({ method: 'textDocument/didClose', params: { textDocument: { uri } } });
    }
    this.shown.delete(document.uri);
  }

  stop() {
    const { child } = this;
    this.child = undefined;
    this.open.clear();
    this.shown.clear();
    if (child) {
      this.forget(child);
      // It ends with its input.
      child.stdin.end();
    }
  }

  /** The user has chosen another program or other folders. */
  restart() {
    this.stop();
    this.starts = 0;
    vscode.workspace.textDocuments.forEach((document) => this.opened(document));
  }

  dispose() {
    this.stop();
    this.shown.dispose();
  }
}

function register(program) {
  const scripts = new Scripts(program);
  vscode.workspace.textDocuments.forEach((document) => scripts.opened(document));
  const { registerCompletionItemProvider, registerHoverProvider, registerSignatureHelpProvider } = vscode.languages;
  return [
    scripts,
    registerCompletionItemProvider(WITH_SCRIPTS, scripts, '.', '"', '/'),
    registerSignatureHelpProvider(WITH_SCRIPTS, scripts, '(', ','),
    registerCompletionItemProvider(XPAGES, scripts, '<', ':', ' ', '"', '.', '{', '/'),
    registerHoverProvider(XPAGES, scripts),
    vscode.workspace.onDidOpenTextDocument((document) => scripts.opened(document)),
    vscode.workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
      if (contentChanges.length > 0) {
        scripts.changed(document);
      }
    }),
    vscode.workspace.onDidSaveTextDocument((document) => scripts.saved(document)),
    vscode.workspace.onDidCloseTextDocument((document) => scripts.closed(document)),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration('nsfLens')) {
        scripts.restart();
      }
    }),
  ];
}

module.exports = { register };

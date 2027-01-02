'use strict';
// Shows what `navigation.js` finds: the outline of a design text, and jumps to
// the parts and elements that it names.

const vscode = require('vscode');
const { Places, filesOf } = require('./navigation');

const DESIGN = { language: 'nsf-design' };
const KINDS = {
  class: vscode.SymbolKind.Class,
  code: vscode.SymbolKind.Function,
  element: vscode.SymbolKind.Object,
  event: vscode.SymbolKind.Event,
  field: vscode.SymbolKind.Field,
  procedure: vscode.SymbolKind.Method,
  section: vscode.SymbolKind.Namespace,
};

const linesOf = (document) => document.getText().split(/\r\n|\r|\n/);

/** The folder of the database and that of the element, for a file of a database. */
function placeOf(uri) {
  const inside = /^(.*?\.(?:nsf|ntf))\/([^/]+)\//i.exec(uri.path);
  return inside ? { root: uri.with({ path: inside[1] }), kind: inside[2] } : {};
}

const placesIn = (document) => new Places(linesOf(document), placeOf(document.uri).kind);
const rangeOf = ({ line, from, to }) => new vscode.Range(line, from, line, to);

function toSymbol(item, document) {
  const whole = new vscode.Range(item.line, 0, item.end, document.lineAt(item.end).text.length);
  const out = new vscode.DocumentSymbol(item.name, item.detail, KINDS[item.kind], whole, document.lineAt(item.line).range);
  out.children = item.children.map((child) => toSymbol(child, document));
  return out;
}

class Jumps {
  /** `namesOf` returns the names in the database of an address. */
  constructor(namesOf) {
    this.namesOf = namesOf;
  }

  provideDocumentSymbols(document) {
    return placesIn(document).outline().map((item) => toSymbol(item, document));
  }

  async provideDefinition(document, { line, character }) {
    const places = placesIn(document);
    const found = places.at(line, character, document.languageId);
    if (!found) {
      return undefined;
    }
    const link = (targetUri, targetRange) => ({ originSelectionRange: rangeOf(found), targetUri, targetRange });
    const files = found.target ? await this.elements(document.uri, found.target) : [];
    if (files.length > 0) {
      return files.map(({ uri, line: at }) => link(uri, new vscode.Range(at, 0, at, 0)));
    }
    return found.key ? places.definitions(found).map((part) => link(document.uri, rangeOf(part))) : undefined;
  }

  provideReferences(document, { line, character }, { includeDeclaration }) {
    const places = placesIn(document);
    const found = places.at(line, character, document.languageId);
    if (!found || !found.key) {
      return undefined;
    }
    const own = places.definitions(found);
    const isOwn = (place) => own.some((part) => part.line === place.line);
    const shown = places.references(found).filter((place) => includeDeclaration || !isOwn(place));
    return shown.map((place) => new vscode.Location(document.uri, rangeOf(place)));
  }

  /** The files of an element, several if it is there in more than one language. */
  async elements(uri, { kind, name }) {
    const { root } = placeOf(uri);
    if (!root) {
      return [];
    }
    if (kind === 'sharedActions') {
      return this.sharedActions(root, name);
    }
    const { paths = [] } = (await this.namesOf(uri).catch(() => undefined)) || {};
    return filesOf(paths, { kind, name }).map((path) => ({ uri: vscode.Uri.joinPath(root, path), line: 0 }));
  }

  /** Forms and views know a shared action by its number. */
  async sharedActions(root, number) {
    const folder = vscode.Uri.joinPath(root, 'shared-actions');
    const line = new RegExp(`^action \\d+: .*\\((?:.*, )?shared action ${number}[,)]`);
    const out = [];
    for (const [name] of await vscode.workspace.fs.readDirectory(folder).then((files) => files, () => [])) {
      const uri = vscode.Uri.joinPath(folder, name);
      const at = linesOf(await vscode.workspace.openTextDocument(uri)).findIndex((text) => line.test(text));
      if (at >= 0) {
        out.push({ uri, line: at });
      }
    }
    return out;
  }
}

function register(namesOf) {
  const jumps = new Jumps(namesOf);
  const { registerDefinitionProvider, registerDocumentSymbolProvider, registerReferenceProvider } = vscode.languages;
  return [
    registerDocumentSymbolProvider(DESIGN, jumps, { label: 'NSF-Lens' }),
    registerDefinitionProvider([DESIGN, { language: 'nsf-formula' }], jumps),
    registerReferenceProvider(DESIGN, jumps),
  ];
}

module.exports = { register };

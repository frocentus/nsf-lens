'use strict';
// Shows the suggestions of `completion.js` and `javascript.js` in the editor.

const vscode = require('vscode');
const formulas = require('./completion');
const { fieldsIn } = require('./design');
const javascript = require('./javascript');

const LANGUAGES = [{ language: 'nsf-design' }, { language: 'nsf-formula' }];
const SCRIPTS = [
  { language: 'nsf-design' },
  { language: 'nsf-server-javascript' },
  { language: 'javascript', scheme: 'nsf' },
  { language: 'xml', scheme: 'nsf', pattern: '**/*.xsp' },
];
/** The first reading of a large database takes some seconds; the editor does not wait so long. */
const PATIENCE = 700;

const KINDS = {
  field: vscode.CompletionItemKind.Field,
  function: vscode.CompletionItemKind.Function,
  heading: vscode.CompletionItemKind.Struct,
  keyword: vscode.CompletionItemKind.Keyword,
  name: vscode.CompletionItemKind.Reference,
  type: vscode.CompletionItemKind.EnumMember,
  variable: vscode.CompletionItemKind.Variable,
};

/** The folder of an element, such as `forms`. */
function kindOf(path) {
  const inside = /^.*?\.(?:nsf|ntf)\/([^/]+)\//i.exec(path);
  return inside ? inside[1] : undefined;
}

function toItem(item, line, position) {
  const out = new vscode.CompletionItem(item.label, KINDS[item.kind]);
  out.detail = item.detail;
  out.documentation = item.documentation;
  out.filterText = item.filter || item.label;
  // Names that are expected here come first, those from other elements last.
  const rank = item.first ? 0 : item.later ? 2 : 1;
  out.sortText = `${rank}${item.label.toLowerCase()}`;
  const start = position.character - item.before;
  out.range = new vscode.Range(line, start, line, position.character + item.after);
  if (item.snippet) {
    out.insertText = new vscode.SnippetString(item.snippet);
  } else if (item.closes) {
    out.insertText = new vscode.SnippetString().appendText(item.insert);
    out.insertText.appendTabstop(0).appendText(')');
    out.command = { command: 'editor.action.triggerParameterHints', title: 'Arguments' };
  } else {
    out.insertText = item.insert;
  }
  if (item.also) {
    const place = new vscode.Position(item.also.line, item.also.character);
    out.additionalTextEdits = [vscode.TextEdit.insert(place, item.also.text)];
  }
  if (item.again) {
    out.command = { command: 'editor.action.triggerSuggest', title: 'Next' };
  }
  return out;
}

class Suggestions {
  /**
   * `namesOf` returns the names in the database of an address, `words` finds
   * out what can follow at a place.
   */
  constructor(namesOf, words) {
    this.namesOf = namesOf;
    this.words = words;
  }

  /** Undefined if they are not there soon. */
  names(uri) {
    const late = new Promise((resolve) => setTimeout(resolve, PATIENCE));
    return Promise.race([this.namesOf(uri).catch(() => undefined), late]);
  }

  place(document, position) {
    const lines = document.getText().split(/\r?\n/);
    const { line, character } = position;
    return { language: document.languageId, kind: kindOf(document.uri.path), lines, line, character };
  }

  async provideCompletionItems(document, position, token, context) {
    const invoked = context.triggerKind === vscode.CompletionTriggerKind.Invoke;
    const names = await this.names(document.uri);
    if (token.isCancellationRequested) {
      return undefined;
    }
    const items = this.words.suggest({ ...this.place(document, position), names, invoked });
    // Without the names, the editor asks again with the next letter.
    return new vscode.CompletionList(
      items.map((item) => toItem(item, position.line, position)),
      !names,
    );
  }

  async provideSignatureHelp(document, position) {
    const names = await this.names(document.uri);
    const found = this.words.signature({ ...this.place(document, position), names });
    if (!found) {
      return undefined;
    }
    const help = new vscode.SignatureHelp();
    const information = new vscode.SignatureInformation(found.label, found.documentation);
    // Places instead of texts, as `[zone]` could also be part of another one.
    let start = found.label.indexOf('(') + 1;
    information.parameters = found.parameters.map((text) => {
      const parameter = new vscode.ParameterInformation([start, start + text.length]);
      start += text.length + 2;
      return parameter;
    });
    help.signatures = [information];
    help.activeSignature = 0;
    help.activeParameter = found.active;
    return help;
  }
}

/** Offers suggestions while typing. */
function register(namesOf) {
  const suggestions = new Suggestions(namesOf, formulas);
  const inScripts = new Suggestions(namesOf, {
    suggest: (place) => {
      const own = place.language === 'nsf-design' ? fieldsIn(place.lines.map((text) => ({ text }))) : [];
      return javascript.suggest({ ...place, own });
    },
    signature: javascript.signature,
  });
  const { registerCompletionItemProvider, registerSignatureHelpProvider } = vscode.languages;
  return [
    registerCompletionItemProvider(LANGUAGES, suggestions, '@', '[', '{', '"', '-', ' ', '(', ';'),
    registerSignatureHelpProvider(LANGUAGES, suggestions, '(', ';'),
    registerCompletionItemProvider(SCRIPTS, inScripts, '@', '.', '"', "'", ':', ' '),
    registerSignatureHelpProvider(SCRIPTS, inScripts, '(', ','),
  ];
}

module.exports = { register };

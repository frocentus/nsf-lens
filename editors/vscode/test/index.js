'use strict';
// Runs in VS Code, which `test/run.js` starts: compares the files that the editor
// sees with those that `nsf-lens design` has written.

const assert = require('assert');
const fs = require('fs');
const path = require('path');
const vscode = require('vscode');

const { NSF_LENS_PROGRAM, NSF_LENS_DATABASE, NSF_LENS_DESIGN, NSF_LENS_RESULT } = process.env;

async function tree(folder) {
  const files = [];
  for (const [name, type] of await vscode.workspace.fs.readDirectory(folder)) {
    const uri = vscode.Uri.joinPath(folder, name);
    files.push(...(type === vscode.FileType.Directory ? await tree(uri) : [uri]));
  }
  return files;
}

async function test() {
  const settings = vscode.workspace.getConfiguration('nsfLens');
  await settings.update('program', NSF_LENS_PROGRAM, vscode.ConfigurationTarget.Global);
  const root = vscode.Uri.file(NSF_LENS_DATABASE).with({ scheme: 'nsf' });

  const files = await tree(root);
  const index = JSON.parse(fs.readFileSync(path.join(NSF_LENS_DESIGN, 'index.json'), 'utf8'));
  const expected = index.flatMap((element) => element.files).sort();
  const inside = (uri) => uri.path.slice(root.path.length + 1);
  assert.deepStrictEqual(files.map(inside).sort(), expected);
  for (const uri of files) {
    const data = Buffer.from(await vscode.workspace.fs.readFile(uri));
    const same = data.equals(fs.readFileSync(path.join(NSF_LENS_DESIGN, inside(uri))));
    assert.ok(same, inside(uri));
    assert.strictEqual((await vscode.workspace.fs.stat(uri)).size, data.length);
  }
  await assert.rejects(async () => vscode.workspace.fs.stat(vscode.Uri.joinPath(root, 'forms/x')));

  // As a user sees them.
  const first = files.find((uri) => /\/(forms|views)\/.*\.txt$/.test(uri.path));
  const document = await vscode.workspace.openTextDocument(first);
  await vscode.window.showTextDocument(document);
  assert.ok(document.getText().startsWith('title: '));
  const script = files.find((uri) => uri.path.endsWith('.lss'));
  if (script) {
    const { languageId } = await vscode.workspace.openTextDocument(script);
    assert.strictEqual(languageId, 'lotusscript');
  }
  assert.strictEqual(document.languageId, 'nsf-design');
  await testColors(files);
  await testScriptSuggestions();
  const commands = await vscode.commands.getCommands(true);
  assert.ok(commands.includes('nsfLens.open') && commands.includes('nsfLens.search'));
  await assert.rejects(async () => vscode.workspace.fs.writeFile(first, Buffer.from('x')));
  return `${files.length} files are the same; ${await testWriting(files.map(inside))}`;
}

/** What the server suggests in a script. */
async function testScriptSuggestions() {
  const content =
    'Sub Initialize\nDim s As New JavaSession\ns.\nDim db As NotesDatabase\ndb.\nPrint Left(db.Title, 1)\nEnd Sub\n';
  const { uri } = await vscode.workspace.openTextDocument({
    language: 'lotusscript',
    content: `UseLSX "*javacon"\n${content}`,
  });
  const place = new vscode.Position(3, 2);
  const { items } = await vscode.commands.executeCommand('vscode.executeCompletionItemProvider', uri, place);
  const found = items.find((item) => item.label === 'GetClass');
  assert.strictEqual(found?.kind, vscode.CompletionItemKind.Method);
  const ask = (command, line, character) =>
    vscode.commands.executeCommand(command, uri, new vscode.Position(line, character));
  const members = (await ask('vscode.executeCompletionItemProvider', 5, 3)).items;
  const view = members.find((item) => item.label === 'GetView');
  assert.strictEqual(view?.detail, 'GetView(String) As NotesView');
  const names = (await ask('vscode.executeCompletionItemProvider', 6, 6)).items;
  assert.strictEqual(names.find((item) => item.label === 'db')?.kind, vscode.CompletionItemKind.Variable);
  const help = await ask('vscode.executeSignatureHelpProvider', 6, 22);
  assert.strictEqual(help?.signatures[0].label, 'Left(text, count)');
  assert.strictEqual(help.activeParameter, 1);
}

/** Formulas in the text of a view have the colors of formulas. */
async function testColors(files) {
  let view;
  for (const uri of files.filter((f) => /\/views\/.*\.txt$/.test(f.path))) {
    const document = await vscode.workspace.openTextDocument(uri);
    assert.strictEqual(document.languageId, 'nsf-design', uri.path);
    view = view || (/^selection:\n    SELECT /m.test(document.getText()) ? uri : undefined);
  }
  assert.ok(view, 'no view with a selection formula');
  // The command with which VS Code tests its own grammars sees only the name of the file.
  const associations = { '*.txt': 'nsf-design' };
  const settings = vscode.workspace.getConfiguration('files');
  await settings.update('associations', associations, vscode.ConfigurationTarget.Global);
  const tokens = await vscode.commands.executeCommand('_workbench.captureSyntaxTokens', view);
  const scopes = (text) => tokens.filter((t) => t.c.trim() === text).map((t) => t.t);
  assert.ok(scopes('---- columns ----')[0].includes('markup.heading'), view.path);
  const select = scopes('SELECT')[0];
  assert.ok(select.includes('meta.embedded.block.nsf-formula'), select);
  assert.ok(select.includes('keyword.control.nsf-formula'), select);
}

/** In a working copy: edits a formula, creates an agent and deletes it. */
async function testWriting(files) {
  const before = fs.readFileSync(NSF_LENS_DATABASE);
  const opened = new Promise((resolve, reject) => {
    vscode.workspace.onDidChangeWorkspaceFolders(resolve);
    setTimeout(() => reject(new Error('the working copy was not opened')), 20000);
  });
  await vscode.commands.executeCommand('nsfLens.copy', vscode.Uri.file(NSF_LENS_DATABASE));
  const copy = NSF_LENS_DATABASE.replace(/\.[^.]*$/, '.work.nsf');
  if (!fs.existsSync(copy)) {
    return 'not written, as the database is not in ODS 55';
  }
  await opened;
  const root = vscode.Uri.file(copy).with({ scheme: 'nsf' });
  assert.ok(vscode.workspace.workspaceFolders.some((f) => f.uri.toString() === root.toString()));
  const read = async (uri) => Buffer.from(await vscode.workspace.fs.readFile(uri)).toString();

  // Like a user: open, edit, save.
  let view, document, place;
  for (const file of files.filter((f) => /^views\/.*\.txt$/.test(f))) {
    view = vscode.Uri.joinPath(root, file);
    document = await vscode.workspace.openTextDocument(view);
    place = /^selection:\n.*$/m.exec(document.getText());
    if (place) {
      break;
    }
  }
  assert.ok(place, 'no view with a selection formula');
  const edit = new vscode.WorkspaceEdit();
  const range = new vscode.Range(
    document.positionAt(place.index),
    document.positionAt(place.index + place[0].length),
  );
  edit.replace(view, range, 'selection:\n    SELECT Form = "Written"');
  assert.ok(await vscode.workspace.applyEdit(edit));
  assert.ok(await document.save());
  assert.strictEqual(await read(view), document.getText());
  assert.ok((await read(view)).includes('SELECT Form = "Written"'));

  // A new column; the editor then shows the name that it got.
  const added = '\ncolumn 99: "Added" (width 5)\n    1 + Number\n';
  const everything = new vscode.WorkspaceEdit();
  const columnsEnd = document.getText().indexOf('\n\n----', place.index);
  const at = columnsEnd < 0 ? document.getText().trimEnd().length : columnsEnd;
  everything.insert(view, document.positionAt(at), added);
  assert.ok(await vscode.workspace.applyEdit(everything));
  assert.ok(await document.save());
  for (let i = 0; i < 50 && document.getText().includes('column 99'); i++) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  assert.match(document.getText(), /^column \d+: \$\d+ "Added" \(width 5\)$/m);
  assert.strictEqual(document.isDirty, false);
  assert.strictEqual(await read(view), document.getText());

  // A new field in a form without tables.
  let fieldsMade = 0;
  for (const file of files.filter((f) => /^forms\/.*\.txt$/.test(f)).slice(0, 5)) {
    const uri = vscode.Uri.joinPath(root, file);
    const form = await vscode.workspace.openTextDocument(uri);
    const fields = form.getText().indexOf('\n---- fields ----\n');
    if (fields < 0 || form.getText().includes('| ')) {
      continue;
    }
    const lines = new vscode.WorkspaceEdit();
    lines.insert(uri, form.positionAt(fields), 'New: [ZzNew]\n');
    lines.insert(uri, form.positionAt(fields + 18), 'ZzNew: text, editable\n');
    assert.ok(await vscode.workspace.applyEdit(lines));
    assert.ok(await form.save(), file);
    assert.match(await read(uri), /\nNew: \[ZzNew\]\n[^]*\nZzNew: text, editable\n/);
    await testNewField(form, read);
    fieldsMade += 1;
  }

  await testSuggestions(root, files);
  await testProblems(document, view);
  const scripts = await testScripts(root, files);
  await testJavaScript(root);

  // A mistake is not saved.
  const good = fs.readFileSync(copy);
  const wrong = document.getText().replace('"Written"', '');
  await assert.rejects(async () => vscode.workspace.fs.writeFile(view, Buffer.from(wrong)));
  assert.ok(fs.readFileSync(copy).equals(good));

  const agent = vscode.Uri.joinPath(root, 'agents', 'Made in the editor.formula');
  await vscode.workspace.fs.writeFile(agent, new Uint8Array());
  assert.strictEqual(await read(agent), '');
  await vscode.workspace.fs.writeFile(agent, Buffer.from('SELECT @All;\nFIELD A := 1'));
  assert.ok((await read(agent)).includes('FIELD A := 1'));
  await vscode.workspace.fs.delete(agent);
  await assert.rejects(async () => vscode.workspace.fs.stat(agent));

  const css = vscode.Uri.joinPath(root, 'style-sheets', 'made', 'editor.css');
  await vscode.workspace.fs.writeFile(css, Buffer.from('body {}'));
  assert.strictEqual(await read(css), 'body {}');

  // These start with the text that they need.
  for (const [file, text] of [
    ['xpages/madeInEditor.xsp', '<xp:view '],
    ['custom-controls/madeInEditor.xsp', '<xp:view '],
    ['java/made/in/Editor.java', 'package made.in;'],
  ]) {
    const source = vscode.Uri.joinPath(root, file);
    await vscode.workspace.fs.writeFile(source, new Uint8Array());
    assert.ok((await read(source)).includes(text), file);
    await vscode.workspace.fs.writeFile(source, Buffer.from(`${await read(source)}\n`));
    assert.ok((await read(source)).endsWith('\n\n'), file);
    await vscode.workspace.fs.delete(source);
    await assert.rejects(async () => vscode.workspace.fs.stat(source));
  }

  const other = vscode.Uri.joinPath(root, 'something else');
  await assert.rejects(async () => vscode.workspace.fs.createDirectory(other));

  assert.ok(fs.readFileSync(NSF_LENS_DATABASE).equals(before));
  return `a working copy was changed, ${fieldsMade} field(s) made of suggestions, ${scripts} script(s) checked`;
}

/** A field and its formula, made of suggestions only, can be saved. */
async function testNewField(form, read) {
  const editor = await vscode.window.showTextDocument(form);
  const accept = async (before, text) => {
    const place = form.positionAt(form.getText().indexOf(before));
    await editor.edit((edit) => edit.insert(place, `${text}\n`));
    const end = place.translate(0, text.length);
    editor.selection = new vscode.Selection(end, end);
    const old = form.getText();
    for (let i = 0; i < 20 && form.getText() === old; i++) {
      await vscode.commands.executeCommand('editor.action.triggerSuggest');
      await new Promise((resolve) => setTimeout(resolve, 300));
      await vscode.commands.executeCommand('acceptSelectedSuggestion');
    }
  };
  await accept('\n---- fields ----\n', '[ZzTwo');
  assert.match(form.getText(), /\[ZzTwo\]\n[^]*\nZzTwo: text, editable\n/);
  await editor.edit((edit) => {
    edit.insert(form.positionAt(form.getText().length), '\n@Success\n');
  });
  await accept('\n@Success\n', '---- field ZzTwo, input val');
  assert.ok(await form.save());
  const saved = '\n---- field ZzTwo, input validation (formula) ----\n@Success\n';
  const stored = await read(form.uri);
  assert.ok(stored.replace(/\n\n+/g, '\n').includes(saved), stored);
}

/** Suggestions with the names of the database, and the arguments of functions. */
async function testSuggestions(root, files) {
  const uri = vscode.Uri.joinPath(root, 'agents', 'Suggestions.formula');
  await vscode.workspace.fs.writeFile(uri, Buffer.from('SELECT @All'));
  const document = await vscode.workspace.openTextDocument(uri);
  const editor = await vscode.window.showTextDocument(document);
  const type = async (text) => {
    const end = document.positionAt(document.getText().length);
    await editor.edit((edit) => edit.replace(new vscode.Range(0, 0, end.line, end.character), text));
    return document.positionAt(text.length);
  };
  const labels = async (text) => {
    const place = await type(text);
    const list = await vscode.commands.executeCommand('vscode.executeCompletionItemProvider', uri, place);
    return list.items.map((item) => item.label);
  };
  assert.ok((await labels('SELECT @DbL')).includes('@DbLookup'));
  const lookup = 'x := @DbLookup(""; ""; "';
  let views;
  // Large databases need some seconds for the first time.
  for (let i = 0; i < 40 && !(views && views.length > 0); i++) {
    views = await labels(lookup);
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  const quoted = (await labels('x := @DbLookup(""; ""; ')).slice(0, views.length);
  assert.deepStrictEqual(quoted.sort(), views.map((v) => `"${v}"`).sort());
  const file = files.find((f) => /^views\/(?!untitled)[\w ]+\.txt$/.test(f));
  assert.ok(!file || views.includes(file.slice(6, -4)), `${file}: ${views}`);
  const help = await vscode.commands.executeCommand(
    'vscode.executeSignatureHelpProvider',
    uri,
    await type('x := @Left("a"; '),
  );
  assert.strictEqual(help.signatures[0].label, '@Left(text; number or part)');
  assert.strictEqual(help.activeParameter, 1);

  // Accepted in the editor like a user does.
  const accept = async (text) => {
    const place = await type(text);
    editor.selection = new vscode.Selection(place, place);
    for (let i = 0; i < 20 && document.getText() === text; i++) {
      await vscode.commands.executeCommand('editor.action.triggerSuggest');
      await new Promise((resolve) => setTimeout(resolve, 300));
      await vscode.commands.executeCommand('acceptSelectedSuggestion');
    }
    return document.getText();
  };
  assert.strictEqual(await accept('x := @DbLooku'), 'x := @DbLookup()');
  await vscode.commands.executeCommand('workbench.action.files.revert');
  await vscode.workspace.fs.delete(uri);
}

/** Mistakes are underlined while typing, and no longer when they are corrected. */
async function testProblems(document, uri) {
  const shown = async (isExpected) => {
    let found;
    for (let i = 0; i < 100; i++) {
      found = vscode.languages.getDiagnostics(uri);
      if (isExpected(found)) {
        return found;
      }
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    throw new Error(`unexpected mistakes: ${JSON.stringify(found)}`);
  };
  const replace = async (from, to) => {
    const at = document.getText().indexOf(from);
    assert.ok(at >= 0, from);
    const edit = new vscode.WorkspaceEdit();
    const range = [at, at + from.length].map((n) => document.positionAt(n));
    edit.replace(uri, new vscode.Range(...range), to);
    assert.ok(await vscode.workspace.applyEdit(edit));
  };
  await vscode.window.showTextDocument(document);
  await replace('Form = "Written"', 'Form = @Lef("Written"; 1)');
  const [mistake] = await shown((found) => found.length === 1);
  assert.strictEqual(document.getText(mistake.range), '@Lef');
  assert.strictEqual(mistake.message, 'unknown function');
  await replace('@Lef("Written"; 1)', '@Left("Written"; 1)');
  await shown((found) => found.length === 0);
  await replace('@Left("Written"; 1)', '');
  await shown((found) => found.length === 1);
  await vscode.commands.executeCommand('workbench.action.files.revert');
  await shown((found) => found.length === 0);
  assert.ok(document.getText().includes('Form = "Written"'));
}

/** The mistakes of a file as soon as they are as expected. */
async function shown(uri, isExpected) {
  let found;
  for (let i = 0; i < 100; i++) {
    found = vscode.languages.getDiagnostics(uri);
    if (isExpected(found)) {
      return found;
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`unexpected mistakes in ${uri}: ${JSON.stringify(found)}`);
}

async function change(document, text) {
  const edit = new vscode.WorkspaceEdit();
  const end = document.positionAt(document.getText().length);
  edit.replace(document.uri, new vscode.Range(new vscode.Position(0, 0), end), text);
  assert.ok(await vscode.workspace.applyEdit(edit));
}

/** Mistakes in LotusScript: in a file and in the scripts of the working copy. */
async function testScripts(root, files) {
  const folder = path.dirname(NSF_LENS_RESULT);
  const uri = vscode.Uri.file(path.join(folder, 'test \u00e4.lss'));
  const script = 'Option Declare\nUse "Tools"\nSub Initialize\n  Call Twise(1)\nEnd Sub\n';
  fs.writeFileSync(uri.fsPath, script);
  fs.writeFileSync(path.join(folder, 'Tools.lss'), 'Option Public\nSub Twice(n As Integer)\nEnd Sub\n');
  const document = await vscode.workspace.openTextDocument(uri);
  await vscode.window.showTextDocument(document);
  const [mistake] = await shown(uri, (found) => found.length === 1);
  assert.strictEqual(document.getText(mistake.range), 'Twise');
  assert.strictEqual(mistake.severity, vscode.DiagnosticSeverity.Error);
  await change(document, script.replace('Twise', 'Twice'));
  await shown(uri, (found) => found.length === 0);
  await change(document, script.replace('(1)', '(1'));
  await shown(uri, (found) => found.length > 0);
  await vscode.commands.executeCommand('workbench.action.files.revert');

  let checked = 0;
  for (const file of files.filter((f) => /^(agents|script-libraries)\/.*\.lss$/.test(f)).slice(0, 3)) {
    const inside = await vscode.workspace.openTextDocument(vscode.Uri.joinPath(root, file));
    await vscode.window.showTextDocument(inside);
    const before = inside.getText();
    await change(inside, `${before}\nSub ZzWrong\n  x = = 1\nEnd Sub\n`);
    const isIt = (d) => inside.getText(d.range) === '=';
    await shown(inside.uri, (found) => found.some(isIt));
    await vscode.commands.executeCommand('workbench.action.files.revert');
    await shown(inside.uri, (found) => found.length === 0);
    checked += 1;
  }
  await testIncludes(root, files, folder);
  return checked;
}

/** Files for `%INCLUDE` from the folders in the settings. */
async function testIncludes(root, files, folder) {
  const settings = vscode.workspace.getConfiguration('nsfLens');
  const includes = path.join(folder, 'includes');
  fs.mkdirSync(includes);
  fs.writeFileSync(path.join(includes, 'numbers.lss'), 'Const ANSWER = 42\n');
  const script = 'Option Declare\n%INCLUDE "numbers"\nSub Initialize\n  Print ANSWER\nEnd Sub\n';
  const uri = vscode.Uri.file(path.join(folder, 'including.lss'));
  fs.writeFileSync(uri.fsPath, script);
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
  const name = files.find((file) => /^agents\/.*\.lss$/.test(file));
  const agent = name && (await vscode.workspace.openTextDocument(vscode.Uri.joinPath(root, name)));

  const isMissing = (found) => found.length > 0 && found[0].message.includes('numbers');
  await shown(uri, isMissing);
  await settings.update('includeFolders', [includes], vscode.ConfigurationTarget.Global);
  await shown(uri, (found) => found.length === 0);
  if (agent) {
    // The program for databases has started again, and knows the folder too.
    await vscode.window.showTextDocument(agent);
    await change(agent, script);
    await shown(agent.uri, (found) => found.length === 0);
    assert.ok(await agent.save());
    const saved = Buffer.from(await vscode.workspace.fs.readFile(agent.uri)).toString('utf8');
    assert.ok(saved.includes('%INCLUDE "numbers"'));
  }
  await settings.update('includeFolders', undefined, vscode.ConfigurationTarget.Global);
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
  await shown(uri, isMissing);
}

/** JavaScript for the server and for browsers: colors, mistakes and suggestions. */
async function testJavaScript(root) {
  const write = async (name, text) => {
    const uri = vscode.Uri.joinPath(root, 'script-libraries', name);
    await vscode.workspace.fs.writeFile(uri, Buffer.from(text));
    const document = await vscode.workspace.openTextDocument(uri);
    await vscode.window.showTextDocument(document);
    return document;
  };
  // New names are there after they were read again.
  const labels = async (document, text, expected) => {
    await change(document, text);
    const place = document.positionAt(text.length);
    const { uri } = document;
    let found = [];
    for (let i = 0; i < 40 && !found.includes(expected); i++) {
      const list = await vscode.commands.executeCommand('vscode.executeCompletionItemProvider', uri, place);
      found = list.items.map((item) => item.label);
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    assert.ok(found.includes(expected), `${text}: ${found}`);
    return found;
  };
  const script = 'function zzFirst(a) {\n  return @If(a, "@x", 1);\n}\n';
  const server = await write('ZzServer.jss', script);
  const browser = await write('ZzBrowser.js', 'function zzSecond(a) {}\n');
  assert.strictEqual(server.languageId, 'nsf-server-javascript');
  assert.strictEqual(browser.languageId, 'javascript');

  const tokens = await vscode.commands.executeCommand('_workbench.captureSyntaxTokens', server.uri);
  const scopes = (text) => tokens.find((t) => t.c.trim() === text).t;
  assert.ok(scopes('@If').includes('support.function'), scopes('@If'));
  assert.ok(scopes('@x').includes('string.quoted'), scopes('@x'));
  assert.ok(scopes('return').includes('keyword.control'), scopes('return'));

  for (const document of [server, browser]) {
    await change(document, 'var a = 1;\nvar b = ;');
    const [mistake] = await shown(document.uri, (found) => found.length === 1);
    assert.strictEqual(document.getText(mistake.range), ';');
    await change(document, 'var a = 1;');
    await shown(document.uri, (found) => found.length === 0);
  }
  await labels(server, 'database.', 'getView');
  await labels(server, 'import ', 'ZzServer');
  await labels(server, '@DbL', '@DbLookup');
  const members = await labels(browser, 'document.', 'getElementById');
  assert.strictEqual(members.filter((label) => label === 'getElementById').length, 1);
  for (const document of [server, browser]) {
    await vscode.window.showTextDocument(document);
    await vscode.commands.executeCommand('workbench.action.files.revert');
    await vscode.workspace.fs.delete(document.uri);
  }
}

async function run() {
  // Windows does not show the output of the editor.
  try {
    fs.writeFileSync(NSF_LENS_RESULT, `ok: ${await test()}\n`);
  } catch (error) {
    fs.writeFileSync(NSF_LENS_RESULT, `failed: ${error.stack}\n`);
    throw error;
  }
}

module.exports = { run };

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
  const commands = await vscode.commands.getCommands(true);
  assert.ok(commands.includes('nsfLens.open') && commands.includes('nsfLens.search'));
  return `${files.length} files are the same`;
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

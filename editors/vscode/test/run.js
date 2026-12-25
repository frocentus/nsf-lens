'use strict';
// node test/run.js <Code.exe> <nsf-lens program> <database>
//
// Starts a second VS Code with its own settings, which are deleted afterwards.

const { spawnSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const [code, program, database] = process.argv.slice(2).map((p) => path.resolve(p));
if (!database) {
  console.error('usage: node test/run.js <Code.exe> <nsf-lens program> <database>');
  process.exit(2);
}
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'nsf-lens-vscode-'));
// The test creates a working copy next to it.
const copy = path.join(work, path.basename(database));
const design = path.join(work, 'design');
const result = path.join(work, 'result.txt');
let text = 'failed: VS Code did not run the test\n';
try {
  fs.copyFileSync(database, copy);
  spawnSync(program, ['design', database, design], { stdio: 'ignore' });
  const env = { ...process.env };
  // Set in a terminal of VS Code; the editor would run as plain Node.
  delete env.ELECTRON_RUN_AS_NODE;
  env.NSF_LENS_PROGRAM = program;
  env.NSF_LENS_DATABASE = copy;
  env.NSF_LENS_DESIGN = design;
  env.NSF_LENS_RESULT = result;
  // In an open workspace, another folder does not restart the extensions.
  const workspace = path.join(work, 'test.code-workspace');
  fs.writeFileSync(workspace, JSON.stringify({ folders: [{ path: 'design' }] }));
  const args = [
    workspace,
    `--extensionDevelopmentPath=${path.dirname(__dirname)}`,
    `--extensionTestsPath=${__dirname}`,
    `--user-data-dir=${path.join(work, 'user')}`,
    `--extensions-dir=${path.join(work, 'extensions')}`,
    '--disable-extensions',
    '--disable-workspace-trust',
    '--skip-welcome',
    '--skip-release-notes',
  ];
  spawnSync(code, args, { env, stdio: 'ignore', timeout: 200000 });
  if (fs.existsSync(result)) {
    text = fs.readFileSync(result, 'utf8');
  }
} finally {
  try {
    fs.rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
  } catch {
    console.error(`${work} was not deleted`);
  }
}
process.stdout.write(text);
process.exit(text.startsWith('ok') ? 0 : 1);

'use strict';
// node test/java-files.js
//
// Tests the way of Java files into the database without VS Code.

const assert = require('assert');
const crypto = require('crypto');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { JavaFiles, projectFolder } = require('../java-files');

const sum = (text) => crypto.createHash('sha256').update(text).digest('hex');
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'nsf-lens-java-'));
const put = (file, data) => {
  fs.mkdirSync(path.dirname(path.join(folder, file)), { recursive: true });
  fs.writeFileSync(path.join(folder, file), data);
};
const A = 'java/org/A.java';
const B = 'files/WEB-INF/src/B.java';

async function main() {
  const database = new Map([[A, Buffer.from('a1')], [B, Buffer.from('b1')]]);
  const asked = [];
  let answer = false;
  put('.nsf-lens/project.json', JSON.stringify({ database: 'x', from: ['y'], files: { [A]: sum('a1'), [B]: sum('b1') } }));
  put(A, 'a1');
  put(B, 'b1');
  const files = new JavaFiles(
    folder,
    async (file) => database.get(file),
    async (file, data) => void database.set(file, data),
    async (file) => (asked.push(file), answer),
  );
  const before = () => fs.readFileSync(path.join(folder, '.nsf-lens/before', A), 'utf8');
  assert.ok(JavaFiles.isProject(folder) && !JavaFiles.isProject(os.tmpdir()));
  assert.strictEqual(files.inside(path.join(folder, A)), A);
  assert.strictEqual(files.inside(path.join(folder, '..', 'other.java')), undefined);
  assert.deepStrictEqual(files.changed(), []);
  assert.strictEqual(await files.save(A), 'same');
  assert.strictEqual(files.isOpen(), false);

  // Two in a row: the build needs the first text.
  put(A, 'a2');
  assert.deepStrictEqual(files.changed(), [A]);
  const first = files.save(A);
  assert.strictEqual(await first, 'written');
  put(A, 'a3');
  assert.strictEqual(await files.save(A), 'written');
  assert.deepStrictEqual([String(database.get(A)), before(), files.isOpen(), asked.length], ['a3', 'a1', true, 0]);
  assert.deepStrictEqual(files.state(), { database: 'x', from: ['y'], files: { [A]: sum('a3'), [B]: sum('b1') } });

  // Somebody else changed the database.
  database.set(A, Buffer.from('other'));
  put(A, 'a4');
  assert.strictEqual(await files.save(A), 'kept');
  assert.deepStrictEqual([String(database.get(A)), asked], ['other', [A]]);
  assert.strictEqual(await files.save(A), 'kept');
  answer = true;
  assert.strictEqual(await files.save(A), 'written');
  assert.deepStrictEqual([String(database.get(A)), asked.length, before()], ['a4', 3, 'a1']);

  // Designer builds these.
  put(B, 'b2');
  fs.rmSync(path.join(folder, '.nsf-lens/before'), { recursive: true });
  assert.strictEqual(await files.save(B), 'written');
  assert.deepStrictEqual([String(database.get(B)), files.isOpen()], ['b2', false]);

  put('java/org/New.java', 'n');
  assert.strictEqual(await files.save('java/org/New.java'), 'unknown');
  database.set(A, Buffer.from([0xe4, 0x31]));
  await assert.rejects(files.save(A), /UTF-8/);
  // An error does not stop the next one.
  put(B, 'b3');
  assert.strictEqual(await files.save(B), 'written');

  assert.strictEqual(projectFolder('C:\\Data.1\\orders.work.nsf'), 'C:\\Data.1\\orders.work-java');
}

main()
  .then(() => console.log('java-files: ok'))
  .catch((error) => {
    console.error(error);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(folder, { recursive: true, force: true }));

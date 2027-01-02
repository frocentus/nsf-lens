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
    async (file, data, create) => {
      assert.strictEqual(create, !database.has(file));
      database.set(file, data);
    },
    async (file) => (asked.push(file), answer),
    async (from, to) => {
      assert.ok(database.has(from) && !database.has(to));
      database.set(to, database.get(from));
      database.delete(from);
    },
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

  // New ones, when they have contents.
  const C = 'java/org/New.java';
  put(C, '');
  put('java/org/notes.txt', 'x');
  assert.deepStrictEqual(files.changed(), []);
  assert.strictEqual(await files.save(C), 'unknown');
  assert.strictEqual(await files.save('java/org/notes.txt'), 'unknown');
  put(C, 'n');
  assert.deepStrictEqual(files.changed(), [C]);
  assert.strictEqual(await files.save(C), 'written');
  assert.deepStrictEqual([String(database.get(C)), files.changed(), files.isOpen()], ['n', [], true]);
  assert.strictEqual(fs.readFileSync(path.join(folder, '.nsf-lens/before', C), 'utf8'), '');
  database.delete(C);
  put(C, 'n2');
  await assert.rejects(files.save(C), /not in the database any more/);

  // Somebody else has created the same one.
  const D = 'java/org/Both.java';
  database.set(D, Buffer.from('other'));
  put(D, 'd');
  answer = false;
  assert.strictEqual(await files.save(D), 'kept');
  assert.strictEqual(String(database.get(D)), 'other');
  database.set(A, Buffer.from([0xe4, 0x31]));
  await assert.rejects(files.save(A), /UTF-8/);
  // An error does not stop the next one.
  put(B, 'b3');
  assert.strictEqual(await files.save(B), 'written');

  // Another name for a file and for a folder.
  const E = 'java/org/sub/E.java';
  put(E, 'e1');
  assert.strictEqual(await files.save(E), 'written');
  const rename = (from, to) => {
    fs.mkdirSync(path.dirname(path.join(folder, to)), { recursive: true });
    fs.renameSync(path.join(folder, from), path.join(folder, to));
    return files.rename(from, to);
  };
  await rename(E, 'java/org/sub/F.java');
  await rename('java/org/sub', 'java/com');
  assert.deepStrictEqual([database.has(E), String(database.get('java/com/F.java'))], [false, 'e1']);
  assert.strictEqual(files.state().files[E], undefined);
  assert.strictEqual(fs.readFileSync(path.join(folder, '.nsf-lens/before/java/com/F.java'), 'utf8'), '');
  put('java/com/F.java', 'f2');
  assert.strictEqual(await files.save('java/com/F.java'), 'written');
  await assert.rejects(files.rename('java/com/F.java', undefined), /within its folder/);
  await files.rename('java/org/unknown.java', 'java/org/Other.java');

  assert.strictEqual(projectFolder('C:\\Data.1\\orders.work.nsf'), 'C:\\Data.1\\orders.work-java');
}

main()
  .then(() => console.log('java-files: ok'))
  .catch((error) => {
    console.error(error);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(folder, { recursive: true, force: true }));

'use strict';
// node test/sources.js
//
// Tests what the extension knows about XPages and Java without VS Code.

const assert = require('assert');
const { isCompiled, mistakesIn, template } = require('../sources');

for (const file of ['xpages/a.xsp', 'custom-controls/a.xsp-config', 'java/org/A.java', 'java/A.java']) {
  assert.ok(isCompiled(file), file);
}
for (const file of ['xpages/a.properties', 'files/WEB-INF/src/A.java', 'java/a.txt', 'forms/A.java.txt']) {
  assert.ok(!isCompiled(file), file);
}

assert.strictEqual(template('java/org/example/A.java'), 'package org.example;\n\npublic class A {\n\n}\n');
assert.strictEqual(template('java/A.java'), 'public class A {\n\n}\n');
assert.ok(template('xpages/a.xsp').includes('<xp:view ') && template('custom-controls/b.xsp').endsWith('</xp:view>\n'));
assert.strictEqual(template('custom-controls/b.xsp-config'), undefined);
assert.strictEqual(template('files/a.xsp'), undefined);

const output = `xpages/my page.xsp:4: Unknown property a: b.
java/org/A.java:12: The method c() is undefined
custom-controls/c.xsp: cannot be read
3 error(s) in the build, so nothing was written`;
assert.deepStrictEqual(mistakesIn(output), [
  { file: 'xpages/my page.xsp', line: 3, message: 'Unknown property a: b.' },
  { file: 'java/org/A.java', line: 11, message: 'The method c() is undefined' },
  { file: 'custom-controls/c.xsp', line: 0, message: 'cannot be read' },
]);
assert.deepStrictEqual(mistakesIn('the build needs a Notes client'), []);
console.log('sources: ok');

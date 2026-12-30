'use strict';
// node test/javascript.js
//
// Tests the suggestions in JavaScript without VS Code. A `▮` is the cursor.

const assert = require('assert');
const { suggest, signature, functionsIn, mask, eventHeadings } = require('../javascript');
const { suggest: suggestFormula } = require('../completion');

const names = {
  fields: [{ name: 'Status', kind: 'choices, editable' }, { name: 'Order-No', kind: 'text, editable' }],
  forms: [{ name: 'Order' }],
  views: [{ name: 'All "open"' }],
  agents: [{ name: 'Clean' }],
  scripts: [
    { name: 'Tools', isServer: true, functions: [{ name: 'total', parameters: ['doc', 'tax'] }], imports: ['Base'] },
    { name: 'Base', isServer: true, functions: [{ name: 'base', parameters: [] }], imports: ['Tools'] },
    { name: 'Other', isServer: true, functions: [{ name: 'other', parameters: [] }], imports: [] },
    { name: 'web', isServer: false, functions: [{ name: 'check', parameters: ['form'] }], imports: [] },
  ],
};

function at(text, language = 'nsf-server-javascript', more = {}) {
  const start = text.indexOf('▮');
  assert.ok(start >= 0, text);
  const before = text.slice(0, start).split('\n');
  const line = before.length - 1;
  return { language, lines: text.replace('▮', '').split('\n'), line, character: before[line].length, names, ...more };
}
const items = (...args) => suggest(at(...args));
const labels = (...args) => items(...args).map((i) => i.label);
const has = (text, label, ...more) => assert.ok(labels(text, ...more).includes(label), `${label} in ${text}`);
const none = (text, ...more) => assert.deepStrictEqual(labels(text, ...more), [], text);

/** The text after the choice of a suggestion. */
function choose(text, label, ...more) {
  const place = at(text, ...more);
  const item = suggest(place).find((i) => i.label === label);
  assert.ok(item, `${label} in ${text}`);
  const line = place.lines[place.line];
  return line.slice(0, place.character - item.before) + item.insert + line.slice(place.character + item.after);
}
const page = (code, heading = 'onLoad (JavaScript)') => `title: Order\n\n---- ${heading} ----\n${code}\n---- text ----\nx`;
const web = (code) => page(code);
const own = { own: [{ name: 'Price', kind: 'number, editable' }] };

const tests = {
  'members of the objects of the server'() {
    has('database.▮', 'getView');
    has('session.getCurrentDatabase().getV▮', 'getView');
    has('currentDocument.▮', 'getItemValueString');
    has('viewScope.▮', 'containsKey');
    has('context.getUrl().▮', 'getParameter');
    // Names that the script uses elsewhere in the same scope.
    has('viewScope.tab = 1;\nviewScope.▮', 'tab');
    none('unknown.▮');
    none('database.unknown().▮');
    none('var x = 1.▮');
    assert.strictEqual(choose('database.getV▮', 'getView'), 'database.getView(');
    assert.strictEqual(choose('database.getV▮("a")', 'getView'), 'database.getView("a")');
    assert.strictEqual(choose('database.▮', 'getTitle'), 'database.getTitle()');
  },
  'types of variables'() {
    has('var v = database.getView("a");\nvar d = v.getFirstDocument();\nd.▮', 'getUniversalID');
    has('var d:NotesDocument = f();\nd.▮', 'getUniversalID');
    has('function f(d:NotesViewEntry, e) {\n d.▮', 'getColumnValues');
    has('var s = new Date(); var d = new NotesView;\nvar n = session.createName("x"); n.▮', 'getCommon');
    has('var d = view1;\nd = database.getView("x");\nd.▮', 'getFirstDocument');
    // The whole value counts, not its beginning.
    none('var n = database.getView("a") + 1; n.▮');
    none('var a = b; var b = a; a.▮');
    has('var d:▮', 'NotesDocument');
    has('function f(d:Not▮', 'NotesDocument');
    assert.ok(!labels('var o = { a: Not▮').includes('string'));
  },
  'names in quotes'() {
    assert.deepStrictEqual(labels('database.getView("▮'), ['All "open"']);
    assert.strictEqual(choose('database.getView("▮")', 'All "open"'), 'database.getView("All \\"open\\"")');
    assert.strictEqual(choose("database.getView('▮", 'All "open"'), "database.getView('All \"open\"'");
    assert.deepStrictEqual(labels('doc.replaceItemValue("▮'), ['Status', 'Order-No']);
    assert.deepStrictEqual(labels('doc.replaceItemValue("Form", "▮'), ['Order']);
    assert.deepStrictEqual(labels('if (doc.getItemValueString("Form") == "▮'), ['Order']);
    assert.deepStrictEqual(labels('@DbLookup("", "x", "y", "▮'), ['Status', 'Order-No']);
    assert.deepStrictEqual(labels('currentDocument.getValue("▮'), ['Status', 'Order-No']);
    none('viewScope.getValue("▮');
    none('doc.replaceItemValue("Status", "▮');
    none('database.getView("a" + "▮');
    none('var x = "▮');
    none('// database.getView("▮');
    none('/* database.▮ */');
    none('x = /database.▮/');
  },
  'functions of the script and of libraries'() {
    const found = items('import Tools\nfunction own(a, b) {}\nvar mine = 1;\n▮', undefined, { invoked: true });
    const rank = (label) => found.find((i) => i.label === label);
    assert.ok(rank('own').first && rank('mine').first);
    assert.strictEqual(rank('own').detail, 'own(a, b)');
    assert.ok(rank('total') && !rank('total').later);
    assert.ok(!rank('base').later, 'through another library');
    assert.ok(rank('other').later);
    assert.ok(!rank('check'), 'only in browsers');
    assert.deepStrictEqual(labels('import ▮'), ['Tools', 'Base', 'Other']);
    assert.ok(rank('@DbLookup') && rank('database') && rank('while'));
    none('▮');
    none('var na▮');
    none('function na▮');
    assert.strictEqual(choose('x = @Upp▮', '@UpperCase'), 'x = @UpperCase(');
    // A function can be further down.
    has('ow▮\nfunction own() {}', 'own');
  },
  'browser: forms and fields'() {
    const design = (code) => items(web(code), 'nsf-design', own);
    assert.strictEqual(design('document.forms[0].▮')[0].label, 'Price');
    for (const code of ['document.forms[0].▮', 'document._Order.▮', 'var f = document.forms[0];\nf.▮', 'window.document.forms["_Order"].▮']) {
      const found = design(code);
      assert.ok(found.some((i) => i.label === 'Status') && found.some((i) => i.label === 'submit'), code);
      assert.ok(!found.some((i) => i.label === 'Order-No'), code);
    }
    has(web('document.▮'), '_Order', 'nsf-design');
    has(web('document.forms[0].Status.▮'), 'value', 'nsf-design');
    has(web('document.forms[0].Status.options[0].▮'), 'selected', 'nsf-design');
    has(web('document.getElementById("▮'), 'Order-No', 'nsf-design');
    has(web('document.forms[0]["▮'), 'Order-No', 'nsf-design');
    has(web('document.forms[0].elements["▮'), 'Order-No', 'nsf-design');
    has(web('location.▮'), 'href', 'nsf-design');
    has(web('document.forms.▮'), 'length', 'nsf-design');
    has(web('ch▮'), 'check', 'nsf-design');
    assert.ok(!labels(web('@▮'), 'nsf-design').some((l) => l.startsWith('@')));
    for (const heading of ['field A, onChange (JavaScript)', 'button Go, onClick (client) (JavaScript)', 'hotspot, onClick (JavaScript)']) {
      has(page('this.form.▮', heading), 'Status', 'nsf-design');
      has(page('this.▮', heading), 'value', 'nsf-design');
    }
    none(page('this.▮', 'JS header (JavaScript)'), 'nsf-design');
  },
  'only in sections with JavaScript'() {
    for (const heading of ['a (formula)', 'Initialize (LotusScript)', 'text']) {
      none(page('document.▮', heading), 'nsf-design');
    }
    none('title: document.▮', 'nsf-design');
    has(page('database.▮', 'server JavaScript'), 'getView', 'nsf-design');
    // The suggestions for formulas stay away.
    for (const code of ['document.▮', 'ch▮', 'x = "▮', 'f(▮']) {
      assert.deepStrictEqual(suggestFormula(at(web(code), 'nsf-design', { kind: 'forms' })), [], code);
    }
  },
  'files for browsers'() {
    // The editor itself knows `document`.
    assert.deepStrictEqual(labels('document.getE▮', 'javascript'), ['_Order']);
    none('window.▮', 'javascript');
    has('document.forms[0].Status.▮', 'value', 'javascript');
    assert.deepStrictEqual(labels('document.forms[0].▮', 'javascript'), ['Status']);
    has('ch▮', 'check', 'javascript');
  },
  'code in XPages'() {
    const xpage = (code) => `<xp:view>\n<xp:script src="/Tools.jss"/>\n<xp:text value="#{javascript:${code}`;
    has(xpage('database.▮}"/>'), 'getView', 'xml');
    has(xpage("document1.getValue('▮')}\"/>"), 'Status', 'xml');
    assert.ok(!items(xpage('to▮}"/>'), 'xml').find((i) => i.label === 'total').later);
    none(xpage('1}"/>\n<xp:label id="da▮'), 'xml');
    none('<xp:view da▮', 'xml');
    has('<xp:this.value><![CDATA[#{javascript:var a = "x";\ndatabase.▮}]]>', 'getView', 'xml');
    none('<xp:this.value><![CDATA[#{javascript:1}]]></xp:this.value> database.▮', 'xml');
  },
  'arguments of functions'() {
    const help = (text, ...more) => signature(at(text, ...more));
    const lookup = help('@DbLookup("", "a, b", ▮');
    assert.deepStrictEqual([lookup.label, lookup.active], ['@DbLookup(database, view, key, column): any', 2]);
    assert.strictEqual(help('database.getView(▮').label, 'getView(name): NotesView');
    assert.strictEqual(help('function f(a, b) {}\nf(1, "▮').active, 1);
    assert.strictEqual(help('total(▮').label, 'total(doc, tax)');
    assert.strictEqual(help('unknown.getView(▮'), undefined);
    assert.strictEqual(help('if (▮'), undefined);
    assert.strictEqual(help('// f(▮'), undefined);
    assert.strictEqual(help(web('alert(▮'), 'nsf-design').label, 'alert(text)');
  },
  'headings for events'() {
    const present = ['onLoad (JavaScript)', 'button Go, onClick (JavaScript)', 'action A, click (formula)'];
    const of = (kind, fields = []) => eventHeadings({ kind, names: present, fields }).map(([heading]) => heading);
    assert.ok(!of('forms').includes('onLoad (JavaScript)'));
    assert.ok(of('forms').includes('onLoad (client) (JavaScript)') && of('forms').includes('onSubmit (JavaScript)'));
    assert.ok(!of('subforms').includes('onSubmit (JavaScript)'));
    assert.ok(of('forms', ['A']).includes('field A, onChange (client) (JavaScript)'));
    assert.deepStrictEqual(of('views').filter((h) => !h.startsWith('button Go, ')), []);
    assert.ok(of('views').includes('button Go, onClick (client) (JavaScript)'));
    const place = at('title: A\n\n---- fields ----\nB: text, editable\n\n--▮', 'nsf-design', { kind: 'forms' });
    const found = suggestFormula(place).find((i) => i.label === 'field B, onChange (JavaScript)');
    assert.strictEqual(found.insert, '---- field B, onChange (JavaScript) ----\n');
  },
  'headings for new buttons and actions'() {
    const lists = '---- buttons ----\nGo: 3cm wide\n\n---- actions ----\naction 1: "New"\naction 2: "Edit" (edit)\naction 3: "Old"\n';
    const old = '---- action Old, onClick (JavaScript) ----\na();\n';
    const place = at(`title: A\n\n---- text ----\n[Go]\n\n${lists}\n${old}\n--▮`, 'nsf-design', { kind: 'forms' });
    const found = suggestFormula(place).map((i) => i.label);
    const has = ['button Go, onClick (JavaScript)', 'button Go, onClick (client) (JavaScript)', 'action New, onClick (JavaScript)', 'action Old, onFocus (JavaScript)'];
    const others = ['action Edit, onClick (JavaScript)', 'action Old, click (formula)', 'action Old (LotusScript)', 'action Old, onClick (JavaScript)', 'fields'];
    has.forEach((heading) => assert.ok(found.includes(heading), heading));
    others.forEach((heading) => assert.ok(!found.includes(heading), heading));
    assert.strictEqual(new Set(found).size, found.length);
  },
  'texts, comments and patterns'() {
    assert.strictEqual(mask('a "b" // c').code, 'a " "     ');
    assert.strictEqual(mask('a = /["]/; b').code, 'a = /   /; b');
    assert.strictEqual(mask('a / b / "c').inside, 'text');
    assert.strictEqual(mask('`a\nb').inside, 'text');
    assert.strictEqual(mask("'it\\'s' x").code.trim().endsWith("' x"), true);
    const found = functionsIn('function a(x:int, y = 2) {} b = function(z) {}; this.functional(1)');
    assert.deepStrictEqual(found, [{ name: 'a', parameters: ['x', 'y'] }, { name: 'b', parameters: ['z'] }]);
  },
};

for (const [name, test] of Object.entries(tests)) {
  try {
    test();
  } catch (error) {
    error.message = `${name}: ${error.message}`;
    throw error;
  }
}
console.log(`ok: ${Object.keys(tests).length} tests of suggestions in JavaScript`);

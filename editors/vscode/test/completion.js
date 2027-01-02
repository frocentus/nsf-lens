'use strict';
// node test/completion.js
//
// Tests the suggestions without VS Code. A `▮` is the cursor.

const assert = require('assert');
const { suggest, signature, scan, parametersOf } = require('../completion');
const { HELP, KEYWORDS } = require('../formula-help');
const WORDS = require('../formula-words.json');

const names = {
  fields: [
    { name: 'Status', kind: 'choices, editable' },
    { name: 'Customer', kind: 'names, computed' },
  ],
  forms: [{ name: 'Order' }, { name: 'order', kind: 'alias' }],
  views: [{ name: 'By "Date"\\All' }],
  agents: [{ name: '(Clean)' }],
  subforms: [{ name: 'Address' }],
  images: [{ name: 'logo.gif' }, { name: 'back.png' }],
  outlines: [{ name: 'Menu' }],
  sharedColumns: [{ name: 'Total' }, { name: 'c.Total', kind: 'alias' }],
  sharedFields: [{ name: 'Country' }],
  frames: [{ name: 'Content' }],
};

function at(text, kind = 'forms', more = {}) {
  const start = text.indexOf('▮');
  assert.ok(start >= 0, text);
  const lines = text.replace('▮', '').split('\n');
  const before = text.slice(0, start).split('\n');
  const line = before.length - 1;
  const language = kind === 'formula' ? 'nsf-formula' : 'nsf-design';
  return { language, kind, lines, line, character: before[line].length, names, ...more };
}

const items = (...args) => suggest(at(...args));
const labels = (...args) => items(...args).map((i) => i.label);

/** Without the events, which come after all others. */
const first = (...args) => items(...args).flatMap((i) => (i.later ? [] : [i.label]));

/** The text after the choice of a suggestion. */
function choose(label, text, kind, more) {
  const place = at(text, kind, more);
  const item = suggest(place).find((i) => i.label === label);
  assert.ok(item, `${label} in ${text}`);
  const { lines, line, character } = place;
  const edits = [
    { line, from: character - item.before, to: character + item.after, text: item.insert },
  ];
  if (item.also) {
    const { also } = item;
    edits.unshift({ line: also.line, from: also.character, to: also.character, text: also.text });
  }
  for (const edit of edits.sort((a, b) => b.line - a.line)) {
    const old = lines[edit.line];
    lines[edit.line] = old.slice(0, edit.from) + edit.text + old.slice(edit.to);
  }
  return lines.join('\n');
}

const PIECES = [
  'link',
  'pop-up',
  'action hotspot',
  'computed',
  'image',
  'computed image',
  'horizontal rule',
  'view',
  'outline',
  'computed view',
  'computed outline',
  'navigator',
  'editor',
  'date picker',
  'file upload',
  'folder pane',
  'link icon',
];
const INVOKED = { invoked: true };

const FORM = `title: Order

---- text ----
Subject: [Subject]
Total: [Total]▮

---- fields ----
Subject: text, editable
Total: number, computed
    description: All
Old: rich text, editable
Shared: text, editable, shared

---- field Total, default value (formula) ----
1 + 1
`;
const place = (from, to) => {
  const text = FORM.replace('▮', '');
  assert.strictEqual(text.split(from).length, 2, from);
  return text.replace(from, to);
};

const tests = {
  'the text of a form'() {
    assert.deepStrictEqual(labels(FORM), []);
    const text = place('Total: [Total]', 'Total: [Total] [▮');
    assert.deepStrictEqual(labels(text), ['Old', 'Shared', 'Country', 'Status', 'Customer', ...PIECES]);
    assert.ok(choose('Old', text).includes('[Total] [Old]\n'));
    // A field that is new in this form also gets its line.
    const added = choose('Customer', text);
    assert.ok(added.includes('[Total] [Customer]\n'));
    assert.ok(added.includes('\nShared: text, editable, shared\nCustomer: names, editable\n\n'));
    assert.ok(choose('Status', text).includes('\nStatus: text, editable\n'));
    const typed = choose('New', place('Total: [Total]', 'Total: [Total] [New▮]'));
    assert.ok(typed.includes('[Total] [New]\n') && typed.includes('\nNew: text, editable\n\n'));
    assert.ok(labels(place('[Total]', '[To▮tal]')).includes('Total'));
    assert.deepStrictEqual(labels(place('Total: [Total]', '[subform: ▮')), ['Address']);
    // Without a list of fields.
    const first = choose('New', 'title: A\n\n---- text ----\nA: [New▮\n\n---- x ----\n');
    assert.strictEqual(
      first,
      'title: A\n\n---- text ----\nA: [New]\n\n---- fields ----\nNew: text, editable\n\n---- x ----\n',
    );
    assert.deepStrictEqual(labels(text, 'pages'), PIECES);
  },
  styles() {
    const styles = 'font default: Arial 10\nfont title: Arial 16, bold\nparagraph middle: centered';
    const form = (line, more = '') =>
      `---- styles ----\n${styles}${more}\n\n---- text ----\n${line}\n\n---- fields ----\n`;
    assert.deepStrictEqual(labels(form('{▮')), ['default', 'title', 'middle']);
    assert.deepStrictEqual(labels(form('A {▮')), ['default', 'title']);
    assert.deepStrictEqual(labels(form('A {{▮')), []);
    assert.ok(choose('title', form('A {de▮fault}B')).includes('\nA {title}B\n'));
    assert.deepStrictEqual(labels(form('{▮'), 'pages').length, 3);
    assert.deepStrictEqual(labels(form('{▮'), 'views'), []);
    const font = (line) => form('A', `\n${line}`);
    assert.ok(choose('Verdana', font('font a: Ari▮al 12, bold')).includes('font a: Verdana 12, bold'));
    const properties = labels(font('font a: Arial 12, bold, #112233, ▮'));
    assert.ok(properties.includes('italic') && !properties.includes('bold'));
    assert.ok(!properties.includes('red'));
    const paragraph = labels(font('paragraph b: left 3cm, ▮'));
    assert.ok(paragraph.includes('centered') && paragraph.includes('first line'));
    assert.ok(!paragraph.includes('left'));
    const look = 'centered, hidden by a formula';
    const hidden = (more) =>
      labels(`---- styles ----\nparagraph a: ${look}\nparagraph b: ${look}\nparagraph c: plain\n\n${more}--▮`).filter((l) =>
        l.startsWith('paragraph '),
      );
    const heading = (styles) => `paragraph ${styles}, hide when (formula)`;
    assert.deepStrictEqual(hidden(''), [heading('a'), heading('b'), heading('a, b')]);
    assert.deepStrictEqual(hidden(`---- ${heading('a')} ----\n@True\n\n`), [heading('b')]);
    assert.deepStrictEqual(hidden(`---- ${heading('b, a')} ----\n@True\n\n`), []);
    assert.ok(labels(font('paragraph b: h▮')).includes('hidden by a formula'));
    const added = items(font('▮'), 'forms', { invoked: true });
    assert.deepStrictEqual(added.map((i) => i.label), ['font', 'paragraph', 'cell']);
    assert.strictEqual(added[0].snippet, 'font ${1:name}: ${2:Arial} ${3:10}');
    assert.strictEqual(added[1].snippet, 'paragraph ${1:default}: $0');
  },
  'the list of fields'() {
    const types = labels(place('Subject: text, editable', 'Subject: ▮'));
    assert.deepStrictEqual(types.slice(0, 3), ['text', 'number', 'date/time']);
    assert.ok(choose('names', place('text, editable\nT', 'te▮xt, editable\nT')).includes('Subject: names, editable\n'));
    assert.ok(choose('number', place('text, editable\nT', '▮\nT')).includes('Subject: number, \n'));
    assert.strictEqual(labels(place('text, editable\nT', 'text, ▮\nT')).length, 4);
    const rich = labels(place('rich text, editable', 'rich text, ▮'));
    assert.deepStrictEqual(rich, ['editable', 'computed']);
    assert.deepStrictEqual(labels(place('Subject: text, editable', 'S▮')), ['Subject']);
  },
  'properties of fields'() {
    const field = (kind, below) => `---- fields ----\nA: ${kind}\n${below}\nB: text, editable\n`;
    const number = labels(field('number, editable', '    hint: x\n  ▮'));
    assert.ok(number.includes('numbers') && number.includes('options') && number.includes('HTML id'));
    assert.ok(!number.some((l) => ['hint', 'dates', 'choice', 'shown separator'].includes(l)));
    const several = field('text, editable', '    options: several values\n    ▮');
    assert.ok(labels(several).includes('shown separator'));
    const list = labels(field('choices, editable', '    choice: a\n    c▮'));
    assert.ok(['choice', 'shown as', 'chosen from', 'control'].every((l) => list.includes(l)));
    const options = (kind, text) => labels(field(kind, `    options: ${text}`));
    assert.ok(options('choices, editable', '▮').includes('refresh on change'));
    const text = options('text, editable', 'signed, ▮');
    assert.ok(text.includes('several values') && !text.includes('signed'));
    assert.ok(!text.includes('refresh on change') && !text.includes('stored as MIME'));
    const control = (text) => labels(field('text, editable', `    control: ${text}`));
    const rest = control('3.5cm wide, background red, ▮');
    assert.ok(rest.includes('1cm high') && rest.includes('no border'));
    assert.ok(!rest.some((l) => / wide$|^background/.test(l)));
    assert.ok(!control('20 characters wide, ▮').some((l) => l.endsWith(' wide')));
    assert.ok(control('background ▮').includes('dark red'));
    assert.ok(!labels(field('choices, editable', '    control: ▮')).includes('no border'));
    const shown = (text) => labels(field('choices, editable', `    shown as: ${text}`));
    assert.strictEqual(shown('▮').length, 5);
    assert.deepStrictEqual(shown('check boxes, 4 columns, ▮'), ['inset border', 'single border', 'no border']);
    assert.deepStrictEqual(shown('dialog list, ▮'), []);
    const from = labels(field('names, editable', '    chosen from: ▮'));
    assert.ok(from.includes('address book') && from.some((l) => l.startsWith('view ')));
    const chosen = choose('24 hours', field('date/time, editable', '    dates: year, ▮'));
    assert.ok(chosen.includes('    dates: year, 24 hours\n'));
    const heading = labels(`${field('choices, editable', '    choice: a')}\n-▮`);
    assert.ok(heading.includes('field A, choices (formula)'));
    assert.ok(!heading.includes('field B, choices (formula)'));
  },
  headings() {
    const all = first(place('---- field Total', '--▮\n---- field Total'));
    assert.deepStrictEqual(all, [
      'form',
      'styles',
      'buttons',
      'actions',
      'field Subject, default value (formula)',
      'field Subject, input translation (formula)',
      'field Subject, input validation (formula)',
      'field Old, default value (formula)',
    ]);
    const text = place('1 + 1\n', '1 + 1\n----▮');
    assert.ok(choose(all[4], text).endsWith(`1 + 1\n\n---- ${all[4]} ----\n`));
    assert.deepStrictEqual(labels(place('1 + 1', '-▮')), []);
    assert.deepStrictEqual(first(text, 'views'), ['actions', 'calendar']);
    assert.deepStrictEqual(labels(text, 'outlines'), []);
  },
  'options of views'() {
    const view = (line) => `---- view ----\nbackground: white\n${line}\n\n---- columns ----\n`;
    const all = items(view('▮'), 'views', { invoked: true }).map((i) => i.label);
    assert.ok(all.includes('grid') && !all.includes('background'));
    assert.deepStrictEqual(labels(view('▮'), 'views'), []);
    assert.deepStrictEqual(labels(view('g▮'), 'forms'), []);
    assert.ok(choose('alternate rows', view('al▮'), 'views').includes('\nalternate rows: \n'));
    assert.ok(choose('unread rows', view('un▮: red'), 'views').includes('\nunread rows: red\n'));
    assert.deepStrictEqual(labels(view('collapsed: ▮'), 'folders'), ['yes', 'no']);
    assert.ok(choose('blue', view('totals: r▮ed'), 'views').includes('\ntotals: blue\n'));
    assert.ok(choose('solid', view('grid: ▮'), 'views').includes('\ngrid: solid, \n'));
    assert.ok(choose('dotted', view('grid: ▮solid, red'), 'views').includes('\ngrid: dotted, red\n'));
    assert.ok(labels(view('grid: solid, ▮'), 'views').includes('gray'));
    assert.deepStrictEqual(labels(view('unread rows: red, ▮'), 'views'), ['bold']);
    assert.deepStrictEqual(labels(view('constructor: ▮'), 'views'), []);
  },
  'images, frames and other views'() {
    const view = (line) => `---- view ----\nbackground: white\n${line}\n\n---- columns ----\n`;
    const images = labels(view('background image: ▮'), 'views');
    assert.deepStrictEqual(images, ['from a formula below', '"logo.gif"', '"back.png"']);
    assert.ok(
      choose('"back.png"', view('background image: "lo▮gi'), 'folders').includes('\nbackground image: "back.png"\n'),
    );
    const below = choose(images[0], view('background image: ▮'), 'views');
    assert.ok(below.includes('\nbackground image:\n    \n'), below);
    assert.ok(labels(view('background image:\n    @Le▮'), 'views').includes('@Left'));
    assert.deepStrictEqual(labels(view('grid: none\n    @Le▮'), 'views'), []);
    assert.ok(labels(view('background repeat: ▮'), 'views').includes('size to fit'));
    assert.deepStrictEqual(labels(view('open in frame: ▮'), 'views'), ['"Frame" in "Frameset"']);

    const column = (line) => `---- columns ----\ncolumn 1: A "A" (width 5)\n${line}`;
    assert.deepStrictEqual(labels(column('  click opens: ▮'), 'views'), ['By "Date"\\All']);
    const opens = choose('By "Date"\\All', column('  click opens: B▮y'), 'shared-columns');
    assert.ok(opens.endsWith('  click opens: By "Date"\\All'));
    assert.deepStrictEqual(labels(column('  twistie image: ▮'), 'views'), images);
    assert.ok(choose(images[0], column('  twistie image: ▮'), 'views').endsWith('  twistie image:\n    '));
    assert.ok(labels(column('  twistie image:\n    @Le▮'), 'views').includes('@Left'));
    const people = labels(column('  names: a name, at the top, ▮'), 'views');
    assert.deepStrictEqual(people, ['online status']);
  },
  'options of forms'() {
    const form = (line, kind = 'form') =>
      `---- ${kind} ----\nbackground: white\n${line}\n\n---- fields ----\nBody: rich text, editable\nA: text, editable\n`;
    const all = labels(form('a▮'));
    assert.ok(all.includes('type') && all.includes('versions') && all.includes('default form'));
    assert.ok(!all.includes('background') && !all.includes('insert dialog'));
    const page = labels(form('a▮', 'page'), 'pages');
    assert.ok(page.includes('treat as HTML') && !page.includes('type'));
    assert.ok(labels(form('a▮', 'subform'), 'subforms').includes('insert dialog'));
    assert.deepStrictEqual(labels(form('a▮', 'page')), []);
    assert.ok(choose('response', form('type: ▮document')).includes('\ntype: response\n'));
    assert.deepStrictEqual(labels(form('inherit document: ▮')), [
      'no',
      'link in Body',
      'rich text in Body',
      'collapsed in Body',
    ]);
    assert.deepStrictEqual(labels(form('hidden in: web, ▮')), ['Notes', 'mobile']);
    assert.ok(labels(form('visited links: ▮')).includes('dark red'));
    assert.ok(all.includes('launch') && all.includes('print footer font'));
    assert.ok(page.includes('open in frame') && !page.includes('launch'));
    assert.ok(labels(form('launch: ▮')).includes('first OLE object'));
    assert.ok(labels(form('background image: ▮')).includes('by a formula'));
    const computed = form('background image: by a formula').trimEnd();
    const heading = 'background, name of a resource (formula)';
    assert.ok(labels(`${computed}\n\n--▮`).includes(heading));
    assert.ok(!labels(`${form('launch: URL')}\n--▮`).includes(heading));
  },
  columns() {
    const view = (line) => `---- columns ----\nselection:\n    SELECT @All\n${line}`;
    const properties = labels(view('column 1: A "B" (width 10, ▮)'), 'views');
    assert.ok(properties.includes('ascending') && !properties.includes('category'));
    const sorted = labels(view('column 1: A "B" (width 10, ascending, sum, c▮)'), 'views');
    assert.ok(sorted.includes('category') && !sorted.includes('descending'));
    assert.ok(!sorted.includes('average per child'));
    const changed = choose('descending', view('column 1: "B" (width 10, asc▮ending)'), 'views');
    assert.ok(changed.endsWith('(width 10, descending)'));
    assert.ok(choose('width 10', view('column 1: "B" (▮)'), 'views').endsWith('(width 10)'));
    const column = items(view('column 1: A (width 5)\n    A\ncol▮'), 'views')[0];
    assert.ok(column.snippet.startsWith('column 2: '));
    assert.ok(labels(view('column 1: A (width 5)\n    Sta▮'), 'views').includes('Status'));
    assert.deepStrictEqual(labels(view('column 1: A (width 5)\n    constant: S▮'), 'views'), []);
  },
  'shared fields'() {
    const form = '---- text ----\nIn: [▮]\n\n---- fields ----\nA: text, editable\n';
    const country = items(form).find((i) => i.label === 'Country');
    assert.strictEqual(country.detail, 'new here: shared field');
    const chosen = choose('Country', form);
    assert.ok(chosen.includes('\nIn: [Country]\n') && chosen.endsWith('\nCountry: shared\n'), chosen);
    const list = (line) => `---- text ----\n[Country]\n\n---- fields ----\n${line}\n`;
    assert.ok(choose('shared', list('Country: ▮')).includes('\nCountry: shared\n'));
    assert.ok(!labels(list('Other: ▮')).includes('shared'));

    // Their own files are like the lists of fields in forms.
    const own = (line) => at(line, 'shared-fields');
    assert.deepStrictEqual(suggest(own('title: A\n\n--▮')).map((i) => i.label), ['fields']);
    assert.ok(!labels(list('Country: ▮'), 'shared-fields').includes('shared'));
    assert.ok(labels(list('Country: ▮'), 'shared-fields').includes('number'));
    assert.ok(labels(list('Country: number, editable\n    ▮'), 'shared-fields').includes('numbers'));
    const editable = `${list('Country: number, editable')}\n--▮`;
    const all = labels(editable, 'shared-fields');
    const headings = first(editable, 'shared-fields');
    assert.ok(all.includes('field Country (LotusScript)'));
    assert.ok(all.includes('field Country, onChange (JavaScript)'));
    assert.deepStrictEqual(headings, [
      'field Country, default value (formula)',
      'field Country, input translation (formula)',
      'field Country, input validation (formula)',
    ]);
  },
  'shared columns'() {
    const view = (line) => `---- columns ----\ncolumn 1: A "A" (width 5)\n${line}`;
    const lines = labels(view('col▮'), 'views');
    assert.deepStrictEqual(lines, [
      'column',
      'column 2: (shared column Total)',
      'column 2: (shared column c.Total)',
    ]);
    assert.ok(choose(lines[1], view('col▮'), 'views').endsWith('\ncolumn 2: (shared column Total)'));
    const inside = labels(view('column 2: (▮)'), 'views');
    assert.deepStrictEqual(inside, ['width 10', 'shared column Total', 'shared column c.Total']);
    for (const place of ['(▮)', '(shared column T▮)', '(sh▮', 'B (▮)']) {
      const chosen = choose('shared column Total', view(`column 2: ${place}`), 'views');
      assert.ok(chosen.endsWith('(shared column Total)'), chosen);
    }
    const formula = 'formula of shared column Total';
    const at = (rest) => labels(view(`column 2: "B" (width 5, ${rest})`), 'folders');
    assert.ok(at('▮').includes(formula) && !at('▮').includes('shared column Total'));
    assert.ok(!at('▮, right').includes(formula));
    const own = (line) => labels(view(line), 'shared-columns');
    assert.deepStrictEqual(own('column 2: (▮)'), ['width 10']);
    assert.ok(own('column 2: B (width 5, ▮)').includes('right'));
    assert.ok(!own('column 2: B (width 5, ▮)').includes(formula));
  },
  'looks of columns'() {
    const view = (line) =>
      '---- styles ----\nfont default: Arial 10\nfont big: Arial 14, bold\n\n' +
      `---- columns ----\nselection:\n    SELECT @All\n${line}`;
    const two = (line) => view(`column 1: A "A" (width 5)\n${line}`);
    const words = labels(view('column 1: A "A" (width 10, icons, ▮)'), 'views');
    assert.ok(words.includes('fixed width') && words.includes('row 2'));
    assert.ok(!words.includes('icons') && !words.includes('case sensitive'));
    assert.ok(labels(view('column 1: A (width 10, ascending, ▮)'), 'views').includes('case sensitive'));
    const click = labels(two('column 2: B "B" (width 10, click ascending, ▮)'), 'views');
    assert.ok(click.includes('then by A descending') && !click.includes('then by B ascending'));
    assert.ok(!labels(two('column 2: B "B" (width 10, ▮)'), 'views').some((l) => /^then/.test(l)));

    const lines = labels(two('  font: big\n  ▮'), 'views');
    assert.deepStrictEqual(lines, [
      'title font',
      'numbers',
      'dates',
      'names',
      'twistie image',
      'click opens',
      'hidden when',
    ]);
    assert.ok(choose('title font', two('  t▮'), 'views').endsWith('\n  title font: '));
    assert.deepStrictEqual(labels(two('  font: ▮'), 'views'), ['default', 'big']);
    assert.ok(choose('big', two('  title font: de▮fault'), 'views').endsWith('  title font: big'));

    assert.ok(labels(two('  numbers: ▮'), 'views').includes('currency'));
    const numbers = labels(two('  numbers: fixed, 3 decimals, ▮'), 'views');
    assert.ok(numbers.includes('percent') && !numbers.includes('any decimals'));
    assert.ok(!numbers.includes('fixed'));
    const signs = labels(two('  numbers: fixed, 3 decimals, decimal sign ",", ▮'), 'views');
    assert.ok(signs.includes('thousands sign "."') && !signs.includes('decimal sign ","'));
    const dates = labels(two('  dates: day, ▮'), 'views');
    assert.ok(dates.includes('hours minutes') && !dates.includes('month'));
    const changed = choose('year', two('  dates: mo▮nth, 24 hours'), 'views');
    assert.ok(changed.endsWith('  dates: year, 24 hours'), changed);

    const styles = (line) => `---- styles ----\n${line}\n\n---- columns ----\n`;
    assert.deepStrictEqual(labels(styles('f▮'), 'views'), ['font']);
    assert.ok(!labels(styles('font a: Arial 9, ▮'), 'views').includes('system color'));
  },
  actions() {
    const bar = (line, codes = '') =>
      `---- columns ----\ncolumn 1: A (width 5)\n\n---- actions ----\nbar background: white\n${line}\n\n${codes}`;
    const words = labels(bar('action 1: "A, (b)" (icon 5, right aligned, ▮)'), 'views');
    assert.ok(words.includes('edit') && words.includes('hidden on the web'));
    assert.ok(!words.includes('icon') && !words.includes('image "name.gif"'));
    assert.ok(!words.includes('right aligned'));
    const changed = choose('forward', bar('action 1: "A" (ed▮it, image "a, b.gif")'), 'pages');
    assert.ok(changed.includes('"A" (forward, image "a, b.gif")'), changed);
    assert.deepStrictEqual(labels(bar('action 1: "A" (shared action 3, ▮)'), 'views'), []);
    assert.deepStrictEqual(labels(bar('action 1: "A" (opens in "▮")'), 'views'), []);

    const lines = labels(bar('b▮'), 'forms');
    assert.ok(lines.includes('action') && lines.includes('bar height'));
    assert.ok(!lines.includes('bar background'));
    assert.ok(labels(bar('b▮'), 'shared-actions').includes('action'));
    // The shared actions themselves have their own properties and code.
    const shared = 'action 1: "A" (shared action 3)';
    assert.ok(labels(bar(shared.replace(')', ', ▮)')), 'shared-actions').includes('right aligned'));
    assert.ok(labels(bar(shared, '-▮'), 'shared-actions').includes('action A, click (formula)'));
    assert.ok(!labels(bar(shared, '-▮'), 'forms').includes('action A, click (formula)'));
    assert.ok(labels(bar('bar line: ▮'), 'views').includes('double'));
    assert.ok(labels(bar('bar line: double, ▮'), 'views').includes('dark blue'));
    assert.ok(labels(bar('bar image: "a.gif", ▮'), 'views').includes('tiled'));
    assert.ok(labels(bar('bar image: by a formula, ▮'), 'views').includes('tiled'));
    assert.ok(labels(bar('button image: ▮'), 'views').includes('by a formula'));
    const computed = 'bar image: by a formula, tiled\naction 1: "Go" (edit, image by a formula)';
    const ofImages = ['actions, bar image (formula)', 'action Go, name of a resource (formula)'];
    for (const heading of ofImages) {
      assert.ok(labels(bar(computed, '-▮'), 'views').includes(heading), heading);
      const there = `---- ${heading} ----\n"a.gif"\n\n--▮`;
      assert.ok(!labels(bar(computed, there), 'views').includes(heading), heading);
    }
    assert.ok(!labels(bar(computed, '-▮'), 'views').includes('actions, button image (formula)'));
    assert.ok(labels(bar('button font: ▮'), 'views').includes('Verdana'));
    assert.ok(labels(bar('button font: Arial 9, ▮'), 'views').includes('bold'));

    const two = 'action 1: "Menu\\New"\naction 2: "Edit" (edit)\naction 3: "S" (shared action 2)';
    const events = labels(bar(two, '-▮'), 'views').filter((l) => l.endsWith(' (JavaScript)'));
    assert.ok(events.length > 0 && events.every((l) => l.startsWith('action Menu\\New, on')));
    assert.deepStrictEqual(first(bar(two, '-▮'), 'views'), [
      'view',
      'styles',
      'calendar',
      'action Menu\\New, click (formula)',
      'action Menu\\New, hide when (formula)',
      'action Menu\\New, label (formula)',
      'action Menu\\New, parent label (formula)',
      'action Menu\\New, value (formula)',
      'action Menu\\New, click (simple actions)',
      'action Menu\\New (LotusScript)',
      'action Edit, hide when (formula)',
      'action Edit, label (formula)',
      'action Edit, value (formula)',
    ]);
    const click = '---- action Menu\\New, click (formula) ----\n@True\n\n--▮';
    const rest = first(bar(two, click), 'views');
    assert.ok(!rest.some((l) => /click|LotusScript/.test(l)) && rest.length === 8);
    // The steps of simple actions.
    const steps = (rest) => bar(two, `---- action Menu\\New, click (simple actions) ----\n${rest}`);
    assert.deepStrictEqual(first(steps('delete from database\n\n--▮'), 'views'), rest);
    assert.ok(labels(steps('s▮'), 'views').includes('send mail message'));
    assert.deepStrictEqual(labels(steps('run agent "▮'), 'views'), ['(Clean)']);
    assert.ok(labels(steps('run formula\n    @Al▮'), 'views').includes('@All'));
    assert.deepStrictEqual(labels('title: A\n\n-▮', 'database'), []);
  },
  valuesAfterOptions() {
    const again = (text, kind) => {
      const all = items(text, kind, INVOKED).map((item) => [item.label, item.again]);
      return Object.fromEntries(all);
    };
    const view = again('title: V\n\n---- view ----\ngrid: none\n▮', 'views');
    assert.ok(view.customizations && view['default design'] && view.background);
    // Nothing can be suggested for these.
    assert.strictEqual(view.margin, false);
    const calendar = again('title: V\n\n---- calendar ----\n▮', 'views');
    assert.ok(calendar.trash && calendar.formats && calendar['day font']);
    assert.ok(again('title: F\n\n---- form ----\n▮', 'forms').anonymous);
    // A value that is already there stays.
    const kept = again('title: V\n\n---- view ----\nback▮: red', 'views');
    assert.strictEqual(kept.background, false);
  },
  calendars() {
    const view = (calendar) =>
      `title: V\n\n---- view ----\ngrid: none\n\n---- calendar ----\n${calendar}\n\n` +
      '---- styles ----\nfont default: Arial 10\nfont big: Arial 14, bold\n';
    const names = labels(view('today: red\nda▮'), 'views');
    assert.ok(names.includes('day separators') && !names.includes('today'));
    assert.ok(labels(view('today: ▮'), 'views').includes('dark red'));
    const formats = labels(view('formats: one day, ▮, one year'), 'views');
    assert.ok(formats.length === 5 && !formats.includes('one day') && formats.includes('one week'));
    assert.deepStrictEqual(labels(view('heading font: ▮'), 'views'), ['default', 'big']);
    assert.ok(!labels(view('').replace('grid: none', 'h▮'), 'views').includes('headings'));
    assert.ok(labels('title: V\n\n-▮', 'views').includes('calendar'));
    assert.ok(!labels('title: V\n\n-▮', 'folders').includes('calendar'));
  },
  buttons() {
    const form = (text, buttons, rest = '') =>
      `title: F\n\n---- text ----\n${text}\n\n---- fields ----\nA: text, editable\n\n---- buttons ----\n${buttons}\n${rest}`;
    const save = 'Save: at most 5cm wide, 1 line';
    // References in the text.
    assert.ok(labels(form('[▮', save)).includes('Save'));
    assert.ok(!labels(form('[Save] [▮', save)).includes('Save'));
    assert.strictEqual(choose('Save', form('[Sa▮', save)), form('[Save]', save));
    const page = 'title: P\n\n---- text ----\n[Go on▮\n';
    assert.deepStrictEqual(labels(page, 'pages'), ['Go on (button)']);
    const [item] = suggest(at(page, 'pages'));
    assert.deepStrictEqual([item.insert, item.also.text], ['Go on]', '\n---- buttons ----\nGo on:\n']);
    const [own] = suggest(at(form('[Go▮', save))).filter((i) => i.label === 'Go (button)');
    assert.deepStrictEqual(own.also, { line: 9, character: save.length, text: '\nGo:' });
    // Properties.
    const first = labels(form('[Save]', 'Save: ▮'));
    assert.ok(first.includes('5cm wide') && first.includes('rounded') && first.includes('2 lines'));
    const more = labels(form('[Save]', 'Save: 3cm wide, square, ▮'));
    assert.ok(!more.some((l) => / wide| lines?$|rounded/.test(l)) && more.includes('default'));
    assert.strictEqual(
      choose('OK', form('[Save]', `${save}, ▮`)),
      form('[Save]', `${save}, OK`),
    );
    const below = labels(form('[Save]', 'Save:\n    font: Arial 9\n    ▮'));
    assert.ok(below.includes('background') && !below.includes('font'));
    assert.ok(labels(form('[Save]', 'Save:\n    background: ▮')).includes('none'));
    assert.ok(labels(form('[Save]', 'Save:\n    font: A▮')).includes('Arial'));
    const fonts = labels(form('[Save]', 'Save:\n    font: Arial 9, ▮'));
    assert.ok(fonts.includes('bold') && !fonts.includes('system color'));
    assert.deepStrictEqual(labels(form('[Save] [Go]', `${save}\nG▮`)), ['Go']);
    // Headings.
    assert.ok(labels('title: P\n\n-▮', 'pages').includes('buttons'));
    const codes = labels(form('[Save]', save, '\n-▮'));
    assert.ok(codes.includes('button Save, click (simple actions)'));
    assert.ok(codes.includes('button Save, click (formula)') && codes.includes('button Save (LotusScript)'));
    const done = '\n---- button Save, click (formula) ----\n1\n\n-▮';
    assert.ok(!labels(form('[Save]', save, done)).some((l) => l.startsWith('button Save')));
  },
  pieces() {
    const form = (text, rest = '') => `title: F\n\n---- text ----\n${text}\n\n---- fields ----\nA: text, editable\n${rest}`;
    const code = '\n---- computed text text1, value (formula) ----\n""\n';
    assert.strictEqual(choose('computed', form('Sum: [comp▮')), form('Sum: [computed: text1]', code));
    const second = choose('computed', form('[computed: text1] [▮]', code));
    assert.ok(second.includes('[computed: text1] [computed: text2]\n') && second.includes('text text2, value'));
    assert.ok(choose('computed subform', form('||{c1} {red}[▮')).includes('\n---- computed subform s1, value (formula) ----'));
    // A subform is alone in its line or cell.
    assert.ok(!labels(form('Sum: [▮')).some((l) => l.includes('subform')));
    assert.ok(!labels(form('[▮] Sum')).some((l) => l.includes('subform')));
    assert.ok(!labels(form('[▮'), 'pages').some((l) => l.includes('subform')));
    assert.strictEqual(choose('subform', form('[sub▮]')), form('[subform: '));
    assert.strictEqual(choose('Address', form('[subform: ▮')), form('[subform: Address]'));
    assert.strictEqual(choose('Address', form('| [subform: O▮ld]')), form('| [subform: Address]'));
    assert.deepStrictEqual(labels(form('Sum: [subform: ▮')), []);
    // Formulas.
    const heading = 'computed text x, value (formula)';
    assert.ok(labels(form('[computed: x]', '\n-▮')).includes(heading));
    assert.ok(!labels(form('[computed: x]', `\n---- ${heading} ----\n1\n\n-▮`)).includes(heading));
    const names = labels(form('[computed subform: s1]', '\n---- computed subform s1, value (formula) ----\n"▮'));
    assert.deepStrictEqual(names, ['Address']);
    for (const [kind, name] of [['view', 'By "Date"\\All'], ['outline', 'Menu']]) {
      const formula = `\n---- computed ${kind} x1, value (formula) ----\n"▮`;
      assert.deepStrictEqual(labels(form(`[computed ${kind}: x1]`, formula)), [name]);
    }
  },
  'embedded elements'() {
    const page = (text) => `title: F\n\n---- text ----\n${text}\n`;
    assert.strictEqual(choose('outline', page('[out▮'), 'pages'), page('[outline: '));
    assert.strictEqual(choose('Menu', page('[outline: ▮'), 'pages'), page('[outline: Menu]'));
    assert.strictEqual(
      choose('Menu', page('[outline: Menu]\n[outline: ▮'), 'pages'),
      page('[outline: Menu]\n[outline: Menu (2)]'),
    );
    assert.deepStrictEqual(labels(page('[view: ▮')), ['By "Date"\\All']);
    const code = '\n---- computed view view1, value (formula) ----\n""\n';
    assert.strictEqual(choose('computed view', page('[computed v▮')), page('[computed view: view1]') + code);
    const found = labels(page('[view: A]\n[computed view: b]\n[outline: C]\n\n-▮'));
    for (const heading of [
      'embedded elements',
      'view A, single category (formula)',
      'computed view b, value (formula)',
      'computed view b, single category (formula)',
    ]) {
      assert.ok(found.includes(heading), heading);
    }
    assert.ok(!found.some((l) => l.startsWith('outline C')), found);
    assert.ok(!labels(page('A\n\n-▮')).includes('embedded elements'));

    const list = (own) => page(`[view: A]\n[outline: C]\n\n---- embedded elements ----\n${own}`);
    assert.deepStrictEqual(labels(list('v▮')), ['view A', 'outline C']);
    assert.deepStrictEqual(labels(list('view A: 100% wide\no▮')), ['outline C']);
    let words = labels(list('view A: 8cm wide, ▮'));
    assert.ok(!words.includes('100% wide') && words.includes('5cm high') && words.includes('action bar'));
    words = labels(list('outline C: 20 characters wide, ▮'));
    assert.ok(!words.includes('6cm wide') && words.includes('flat') && !words.includes('action bar'), words);
    assert.ok(labels(list('view A: 8cm wide\n    ▮')).includes('double click frame'));
    const below = (line) => labels(list(`outline C: 8cm wide\n    opened: all\n    ${line}`));
    assert.ok(!below('▮').includes('opened') && below('▮').includes('top level label'));
    assert.ok(below('target frame: ▮').includes('Content'));
    assert.ok(below('title font: Ar▮').includes('Arial'));
    assert.deepStrictEqual(below('title: ▮'), ['none', 'simple', 'hierarchical']);
    assert.ok(below('sublevel background: ▮').includes('none'));
    assert.deepStrictEqual(below('twistie image: ▮'), ['logo.gif', 'back.png']);
    assert.ok(below('background image: "logo.gif", ▮').includes('tiled'));
    assert.ok(below('title label: ▮').includes('bottom right'));
    assert.deepStrictEqual(below('target: ▮'), []);

    // Those without a name of their own, and those of other kinds.
    assert.strictEqual(choose('date picker', page('[date▮')), page('[date picker: d1]'));
    assert.strictEqual(
      choose('file upload', page('[file upload: f1] [fi▮')),
      page('[file upload: f1] [file upload: f2]'),
    );
    assert.strictEqual(
      choose('link icon', page('See [link▮')),
      page('See [link icon: l1]\n\n---- embedded elements ----\nlink icon l1: '),
    );
    assert.deepStrictEqual(labels(page('[date picker: ▮')), []);
    assert.ok(labels(page('[editor: ▮')).includes('Order'));
    const others = (own) =>
      page(`[date picker: d1] [link icon: l1] [navigator: N]\n\n---- embedded elements ----\n${own}`);
    assert.deepStrictEqual(labels(others('v▮')), ['date picker d1', 'link icon l1', 'navigator N']);
    assert.ok(labels(others('date picker d1: 8cm wide, ▮')).includes('proportional'));
    assert.ok(labels(others('date picker d1: 8cm wide\n    ▮')).includes('header color'));
    assert.ok(labels(others('date picker d1: 8cm wide\n    font: ▮')).includes('Arial'));
    assert.ok(labels(others('link icon l1: ▮')).includes('document "'));
    assert.deepStrictEqual(labels(others('link icon l1: database x\n    ▮')), [
      'comment',
      'server',
      'anchor',
      'target frame',
    ]);
    assert.ok(labels(others('navigator N: usual size\n    database: ▮')).includes('mail file'));
  },

  sections() {
    const page = (text, list = '', rest = '') =>
      `title: P\n\n---- text ----\n${text}\n${list && `\n---- sections ----\n${list}\n`}${rest}`;
    const created = page('[section s1]\ntext\n[end of section s1]', 's1: collapsed\n    title: Title');
    assert.strictEqual(choose('section', page('[sec▮')), created);
    assert.ok(!labels(page('A [▮')).includes('section'));
    const open = labels(page('[section s1]\nA\n[▮', 's1: collapsed'));
    assert.ok(open.includes('end of section s1') && open.includes('section'));
    const text = '[section s1]\nA\n[end of section s1]\n[section s2]\nB\n[end of section s2]';
    assert.ok(labels(page(`${text}\n\n-▮`)).includes('sections'));
    assert.ok(!labels(page('A\n\n-▮')).includes('sections'));
    const list = (l) => labels(page(text, l));
    assert.deepStrictEqual(list('s1: expanded\ns▮'), ['s2']);
    assert.deepStrictEqual(list('s1: ▮'), ['collapsed', 'expanded', 'title from a formula']);
    assert.deepStrictEqual(list('s1: expanded, ▮'), ['title from a formula']);
    const below = list('s1: expanded\n    title: A\n    ▮');
    assert.ok(below.includes('border') && below.includes('when reading') && !below.includes('title'));
    assert.deepStrictEqual(list('s1: expanded\n    when reading: ▮'), ['expanded', 'collapsed']);
    assert.ok(list('s1: expanded\n    border: ▮').includes('single line, teal'));
    assert.ok(list('s1: expanded\n    title font: ▮').includes('Arial'));
    const codes = labels(page(text, 's1: collapsed, title from a formula\ns2: collapsed', '\n-▮'));
    assert.ok(codes.includes('section s1, title (formula)') && !codes.includes('section s2, title (formula)'));
  },

  images() {
    const form = (text, images, rest = '') =>
      `title: F\n\n---- text ----\n${text}\n\n---- images ----\n${images}\n${rest}`;
    // In the text, also in that of pages.
    const page = (text) => `title: P\n\n---- text ----\n${text}\n`;
    assert.strictEqual(choose('image', page('A [im▮'), 'pages'), page('A [image: '));
    assert.strictEqual(choose('logo.gif', page('A [image: ▮'), 'pages'), page('A [image: logo.gif]'));
    const two = '[image: logo.gif] [image: ';
    assert.strictEqual(choose('logo.gif', page(`${two}▮]`), 'pages'), page(`${two}logo.gif (2)]`));
    assert.strictEqual(choose('logo.gif', page('[image: logo▮.gif]')), page('[image: logo.gif]'));
    const code = '\n---- computed image image1, value (formula) ----\n""\n';
    assert.strictEqual(choose('computed image', page('[computed i▮')), page('[computed image: image1]') + code);
    assert.deepStrictEqual(labels(page(`[computed image: image1]\n${code}`).replace('""', '"▮')), ['logo.gif', 'back.png']);
    // Rules.
    assert.strictEqual(choose('horizontal rule', page('[hor▮')), page('[horizontal rule]'));
    assert.strictEqual(choose('flat', page('[horizontal rule: red, ▮]')), page('[horizontal rule: red, flat]'));
    const rule = labels(page('[horizontal rule: 20% wide, ▮]'));
    assert.ok(rule.includes('dark red') && !rule.some((l) => l.endsWith(' wide')));
    // Properties.
    const text = `${two}logo.gif (2)] [computed image: x]`;
    assert.ok(labels(page(`${text}\n\n-▮`)).includes('images'));
    assert.ok(!labels(page('A\n\n-▮')).includes('images'));
    // Behind a formula, a list is not possible.
    assert.ok(!labels(page(`${text}\n${code}\n-▮`)).includes('images'));
    assert.deepStrictEqual(labels(form(text, 'logo.gif: left\nl▮')), ['logo.gif (2)', 'x']);
    const words = labels(form(text, 'logo.gif: 3cm wide, 1cm high, left, ▮'));
    assert.deepStrictEqual(words, ['top', 'middle', 'bottom', 'baseline']);
    const below = labels(form(text, 'x:\n    HTML id: a\n    ▮'));
    assert.ok(below.includes('caption') && !below.includes('HTML id') && !below.includes('caption font'));
    assert.ok(labels(form(text, 'x:\n    caption: A\n    ▮')).includes('caption place'));
    assert.deepStrictEqual(labels(form(text, 'x:\n    caption place: ▮')), ['below', 'center']);
    assert.ok(labels(form(text, 'x:\n    caption font: Arial 9, ▮')).includes('bold'));
  },
  hotspots() {
    const page = (text, list = '', rest = '') =>
      `title: P\n\n---- text ----\n${text}\n${list && `\n---- hotspots ----\n${list}\n`}${rest}`;
    // New ones, with their line in the list.
    const link = page('See [hotspot h1]text[end of h1]', 'h1: link to URL "https://www.example.com"');
    assert.strictEqual(choose('link', page('See [li▮'), 'pages'), link);
    const two = page('[hotspot h1]A[end of h1] [hotspot h2]text[end of h2]', 'h1: action\nh2: pop-up on click\n    text: Text');
    assert.strictEqual(choose('pop-up', page('[hotspot h1]A[end of h1] [▮', 'h1: action')), two);
    // The end of one that began.
    const begun = labels(page('[hotspot h1]A[end of h1] [hotspot menu]B[▮', 'h1: action'));
    assert.ok(begun.includes('end of menu') && !begun.includes('end of h1'));
    assert.ok(!begun.includes('link') && begun.includes('image'));
    // The list.
    const text = '[hotspot h1]A[end of h1] [hotspot b]B[end of b]';
    assert.ok(labels(page(`${text}\n\n-▮`)).includes('hotspots'));
    assert.ok(!labels(page('A\n\n-▮')).includes('hotspots'));
    const list = (l) => labels(page(text, l));
    assert.deepStrictEqual(list('h1: action\nb▮'), ['b']);
    assert.ok(list('h1: ▮').includes('action') && list('h1: ▮').includes('link to page "'));
    assert.ok(!list('h1: ▮').includes('with a border'));
    assert.deepStrictEqual(list('h1: action, ▮'), ['with a border']);
    assert.deepStrictEqual(list('h1: pop-up on click, ▮'), ['with a border', 'highlighted']);
    assert.ok(list('h1: pop-up on click\n    text: a\n    ▮').includes('text'));
    assert.ok(!list('h1: action\n    ▮').includes('text') && list('h1: action\n    ▮').includes('frame'));
    assert.ok(!list('b: action\n    ▮').includes('HTML id'));
    assert.ok(list('h1: action\n    frame: ▮').includes('Content'));
    // Their formulas.
    const codes = labels(page(text, 'h1: action\nb: link to element from a formula', '\n-▮'));
    for (const heading of [
      'hotspot h1, click (formula)',
      'hotspot h1, click (simple actions)',
      'hotspot h1 (LotusScript)',
      'hotspot h1, onClick (JavaScript)',
    ]) {
      assert.ok(codes.includes(heading), heading);
    }
    assert.ok(codes.includes('hotspot b, value (formula)') && codes.includes('hotspot b, kind of the element (formula)'));
    assert.ok(!codes.includes('hotspot b, click (formula)'));
  },
  functions() {
    assert.ok(labels('@▮', 'formula').includes('@DbLookup'));
    assert.strictEqual(choose('@Left', 'A := @Le▮', 'formula'), 'A := @Left(');
    assert.strictEqual(choose('@Left', 'A := @Le▮(B; 1)', 'formula'), 'A := @Left(B; 1)');
    assert.strictEqual(choose('@Today', '@To▮', 'formula'), '@Today');
    for (const text of ['REM "@▮', 'REM {a "@▮', '"@▮', '{@▮', '1▮', '12.▮', 'A; ▮']) {
      assert.deepStrictEqual(labels(text, 'formula'), [], text);
    }
    assert.ok(labels('REM "a"; @▮', 'formula').length > 100);
    assert.ok(!Object.keys(WORDS.functions).some((n) => n.startsWith('~')));
  },
  keywords() {
    assert.deepStrictEqual(labels('@DbLookup("";"";"V";A;2;[▮', 'formula'), KEYWORDS.DbLookup);
    assert.ok(labels('@Command([▮])', 'formula').includes('FileSave'));
    assert.ok(labels('@Command([Compose]; ""; "A"; [▮', 'formula').includes('Modeless'));
    assert.strictEqual(choose('CN', '@Name([▮]; A)', 'formula'), '@Name([CN]; A)');
    assert.deepStrictEqual(labels('@Date([1▮', 'formula'), []);
    // The place in a list is no keyword.
    assert.ok(labels('Count := 1; List[C▮', 'formula').includes('Count'));
  },
  names() {
    const lookup = '@DbLookup(""; ""; "▮"; "K"; 2)';
    const found = '@DbLookup(""; ""; "By \\"Date\\"\\\\All"; "K"; 2)';
    assert.strictEqual(choose('By "Date"\\All', lookup, 'formula'), found);
    // Without quotation marks, too, and without being asked for.
    const quoted = '"By "Date"\\All"';
    for (const start of ['@DbLookup("Notes":"Cache"; @DbName; ▮', '@DbLookup("";"";▮)']) {
      assert.deepStrictEqual(labels(start, 'formula'), [quoted], start);
    }
    assert.strictEqual(choose(quoted, '@DbLookup(""; ""; B▮; "K"; 2)', 'formula'), found);
    const mixed = labels('@DbLookup(""; ""; St▮', 'formula');
    assert.ok(mixed[0] === quoted && mixed.includes('Status'));
    assert.deepStrictEqual(labels('SELECT Form = ▮', 'formula'), ['"Order"']);
    for (const start of ['@DbLookup(▮', '@DbLookup(""; "" ▮', '@DbLookup(""; "V" ▮', 'A = ▮']) {
      assert.deepStrictEqual(labels(start, 'formula'), [], start);
    }
    assert.deepStrictEqual(labels('@DbLookup(""; ""; ▮"V")', 'formula'), []);
    assert.deepStrictEqual(labels('SELECT Form = "▮', 'formula'), ['Order']);
    assert.deepStrictEqual(labels('SELECT Form = "a" : "▮', 'formula'), ['Order']);
    assert.deepStrictEqual(labels('XForm = "▮', 'formula'), []);
    assert.deepStrictEqual(labels('@Command([RunAgent]; "▮', 'formula'), ['(Clean)']);
    const subform = '---- text ----\n\n---- computed subform s1, value (formula) ----\n"▮';
    assert.deepStrictEqual(labels(subform), ['Address']);
    assert.ok(labels(place('1 + 1', '@GetField("S▮')).includes('Subject'));
    const words = labels(place('1 + 1', 'Sum := 1; S▮'));
    for (const word of ['Sum', 'Subject', 'Status', 'SELECT']) {
      assert.ok(words.includes(word), word);
    }
    assert.ok(!labels('@If(S▮', 'formula').includes('SELECT'));
  },
  tables() {
    const styles = 'font big: Arial 16\nparagraph middle: centered\ncell default: plain\ncell red: background red';
    const form = (line, tables = 't1: fixed width\n    columns: 1cm') =>
      `title: F\n\n---- styles ----\n${styles}\n\n---- text ----\n[table t1]\n${line}\n[end of table]\n\n---- tables ----\n${tables}\n`;
    assert.deepStrictEqual(labels(form('||{▮')), ['red']);
    assert.deepStrictEqual(labels(form('|| {▮')), ['big', 'middle']);
    assert.deepStrictEqual(labels(form('||{red} {▮')), ['big', 'middle']);
    assert.deepStrictEqual(labels(form('|| A {▮')), ['big']);
    assert.ok(choose('red', form('|{▮')).includes('\n|{red}\n'));
    const cell = (look) => labels(`---- styles ----\ncell a: ${look}`);
    assert.ok(cell('▮').includes('background light gray') && cell('▮').includes('no lines'));
    const more = cell('background red, ▮');
    assert.ok(!more.some((l) => l.startsWith('background')) && more.includes('centered vertically'));
    const table = (tables) => labels(form('|| A', tables), 'pages');
    assert.ok(table('t1: ▮').includes('fixed width') && table('t1: ▮').includes('tabs'));
    assert.ok(!table('t1: fixed width, ▮').includes('between the margins'));
    const below = table('t1: tabs\n    columns: 1cm\n    ▮');
    assert.ok(below.includes('frame') && !below.includes('columns'));
    assert.ok(table('t1: tabs\n    frame: ▮').includes('dashed 1px'));
    assert.ok(table('t1: tabs\n    tab font: Arial 9, ▮').includes('bold'));
    assert.deepStrictEqual(table('t1: tabs\n    row 1 label: ▮'), []);
    // New rows, merged cells and tables.
    assert.deepStrictEqual(labels(form('|| A\n| B\n|▮')), ['|| new row', '|>', '|v']);
    assert.ok(choose('|| new row', form('|| A\n| B\n▮'), 'forms', INVOKED).includes('\n| B\n|| \n| \n[end of table]'));
    assert.ok(choose('||v', form('||▮')).includes('\n||v\n'));
    assert.deepStrictEqual(labels(form('|| A\n[table t2]\n|| B\n| C\n| D\n||▮')).length, 3);
    assert.ok(choose('|| new row', form('|| A\n[table t2]\n|| B\n| C\n[end of table]\n▮'), 'forms', INVOKED).includes('\n|| \n[end'));
    const outside = form('|| A').replace('---- text ----\n', '---- text ----\n|▮\n');
    assert.deepStrictEqual(labels(outside), []);
    const added = choose('table', form('|| A\n[▮'));
    assert.ok(added.includes('\n[table table1]\n|| \n| \n|| \n| \n[end of table]\n[end of table]'), added);
    assert.ok(!labels(form('|| A [▮')).includes('table'));
    const two = form('|| A\n[table new]\n|| B\n[end of table]', 't1: tabs\n    columns: 1cm\n▮');
    assert.deepStrictEqual(labels(two, 'forms', INVOKED), ['new']);
    assert.ok(choose('new', two, 'forms', INVOKED).includes('\nnew: '));
  },
  'header areas'() {
    const form = (text, look = '') => `title: F\n\n---- form ----\ntype: document\n${look}\n---- text ----\n${text}\n`;
    const name = 'end of header area';
    assert.ok(choose(name, form('A\n[▮\nB')).includes(`\nA\n[${name}]\nB\n`));
    assert.ok(choose(name, form('A\n[end▮]\nB')).includes(`\nA\n[${name}]\nB\n`));
    const others = ['[▮', 'A\nB [▮', `A\n[${name}]\n[▮`, 'A\n[table t]\n|| A\n[▮\n[end of table]'];
    for (const text of others) {
      assert.ok(!labels(form(text)).includes(name), text);
    }
    assert.ok(!labels(form('A\n[▮'), 'pages').includes(name) && !labels(form('A\n[▮'), 'subforms').includes(name));
    assert.ok(labels(form('A', 'h▮')).includes('header area'));
    assert.ok(labels(form('A', 'header area: ▮')).includes('30% high, border 2px'));
  },
  'arguments of a function'() {
    const help = (text) => signature(at(text, 'formula')) || {};
    assert.strictEqual(help('@Left(@Trim(A); ▮').label, '@Left(text; number or part)');
    assert.strictEqual(help('@Left(@Trim(A); ▮').active, 1);
    assert.strictEqual(help('@Left((A ▮').active, 0);
    assert.strictEqual(help('@If(A; "("; B; C; ▮').active, 2);
    assert.strictEqual(help('@Left(A; 1)▮').label, undefined);
    assert.strictEqual(help('@BitAnd(▮').label, '@BitAnd(at least 1 argument)');
  },
  'descriptions fit the compiler'() {
    for (const name of Object.keys(HELP)) {
      const [least, most] = WORDS.functions[name];
      const parameters = parametersOf(name);
      const optional = parameters.filter((p) => p === '…' || p.startsWith('['));
      if (most < 255) {
        assert.ok(!parameters.includes('…'), name);
        assert.deepStrictEqual([parameters.length - optional.length, parameters.length], [least, most], name);
      }
    }
    for (const [name, words] of Object.entries(KEYWORDS)) {
      assert.ok(WORDS.functions[name], name);
      words.forEach((word) => assert.ok(WORDS.keywords.includes(word), `${name}: ${word}`));
    }
    assert.deepStrictEqual(scan('REM {x}; @If(A; "\\""; [CN]); ').calls, []);
  },

  framesets() {
    const more = { names: { ...names, pages: [{ name: 'Menu' }, { name: 'The "big" one' }] } };
    const text = (line, rest = '') =>
      `---- frames ----\ncolumns 200px *, border 3px\n    frame Left, ${line}\n    frame "A, B"\n${rest}`;
    const of = (line, rest) => labels(text(line, rest), 'framesets', more);
    assert.deepStrictEqual(of('page "▮'), ['Menu', 'The "big" one']);
    const chosen = choose('The "big" one', text('page "▮"'), 'framesets', more);
    assert.ok(chosen.includes('page "The ""big"" one"\n'));
    assert.ok(of('▮').includes('page'));
    assert.ok(!of('▮, view "A"').includes('page'));
    const all = of('view "A", scroll bars, caption at the top, ▮');
    const possible = ['links open in', 'fixed size', 'caption font', '3D border'];
    assert.ok(possible.every((l) => all.includes(l)));
    assert.ok(!['no scroll bars', 'view', 'arrows at the left'].some((l) => all.includes(l)));
    assert.deepStrictEqual(of('caption font (▮'), []);
    const sides = (rest) => labels(`---- frames ----\n${rest}`, 'framesets').filter((l) => / at the /.test(l));
    assert.deepStrictEqual(sides('columns 200px *\n    frame Left, ▮\n    frame B'), ['arrows at the right']);
    const below = 'rows * *\n    columns * *\n        frame A\n        frame B\n    frame C, ▮';
    assert.deepStrictEqual(sides(below), ['caption at the top', 'arrows at the top', 'caption and arrows at the top']);
    const target = choose('A, B', text('view "V", links open in ▮'), 'framesets', more);
    assert.ok(target.includes('links open in "A, B"\n'));
    const set = labels('---- frames ----\ncolumns 200px *, border 3px, ▮', 'framesets');
    assert.deepStrictEqual(set, ['spacing', 'border color']);
    const begin = labels('---- frames ----\n▮', 'framesets', INVOKED);
    assert.deepStrictEqual(begin, ['frame', 'columns', 'rows']);
    const formulas = (line) => of(line, '\n-▮').filter((l) => !l.startsWith('window'));
    assert.deepStrictEqual(formulas('view "A"'), []);
    assert.deepStrictEqual(formulas('element from a formula, caption and arrows at the top'), [
      'frame Left, caption (formula)',
      'frame Left, name of the element (formula)',
      'frame Left, kind of the element (formula)',
    ]);
  },

  database() {
    const head = '---- properties ----\ntitle: a\n';
    const at = (rest) => labels(`${head}${rest}`, 'database');
    assert.ok(at('s▮').includes('soft deletions'));
    assert.ok(!at('s▮').includes('title'));
    assert.deepStrictEqual(at('soft deletions: ▮'), ['yes', 'no']);
    assert.ok(at('open in Notes: ▮').includes('frameset'));
    assert.deepStrictEqual(at('open in browsers: first document in view "▮'), ['By "Date"\\All']);
    assert.strictEqual(choose('frameset', `${head}open in Notes: ▮`, 'database'), `${head}open in Notes: frameset "`);
    const view = `${head}open in browsers: first document in view "▮`;
    assert.ok(choose('By "Date"\\All', view, 'database').endsWith('view "By ""Date""\\All"'));
    assert.deepStrictEqual(labels('title: ▮', 'database'), []);
    assert.ok(at('replication: ▮').includes('never'));
    // Sections behind the properties.
    assert.deepStrictEqual(at('\n-▮'), ['replication', 'archiving', 'archive criteria']);
    assert.deepStrictEqual(at('\n---- archiving ----\n\n-▮'), ['replication', 'archive criteria']);
    const rule = '\n---- replication ----\ncomputer: any\nfrom: any\n';
    assert.strictEqual(choose('replication', `${head}\n-▮`, 'database'), head + rule);
    assert.deepStrictEqual(at(`${rule}v▮`), ['views', 'formula', 'elements', 'fields']);
    assert.ok(!at(`${rule}elements: documents, ▮`).includes('documents'));
    assert.ok(at(`${rule}elements: documents, ▮`).includes('access control list'));
    assert.deepStrictEqual(at(`${rule}fields: Status, ▮`), ['Customer']);
    const views = `${head}${rule}views: "A, B", ▮`;
    assert.ok(choose('By "Date"\\All', views, 'database').endsWith('views: "A, B", "By ""Date""\\All"'));
    assert.deepStrictEqual(at(`${rule}views: "A", "B▮`), ['By "Date"\\All']);
    const begun = `${head}${rule}views: "▮"`;
    assert.ok(choose('By "Date"\\All', begun, 'database').endsWith('views: "By ""Date""\\All"'));
    assert.ok(at(`${rule}formula: SELECT @Cont▮`).includes('@Contains'));
    assert.ok(at(`${rule}formula:\n    SELECT @Cont▮`).includes('@Contains'));
    const archive = '\n---- archiving ----\n';
    assert.ok(!at(`${archive}schedule: 12:00 on Monday, ▮`).includes('Monday'));
    assert.ok(at(`${archive}schedule: 12:00 on Monday, ▮`).includes('Friday'));
    const criteria = '\n---- archive criteria ----\nname: A\n';
    assert.ok(at(`${criteria}documents: ▮`).includes('selected by hand'));
    assert.ok(at(`${criteria}keep: ▮`).includes('summary and 40 KB'));
    assert.ok(!at(`${criteria}e▮`).includes('name'));
  },
  agents() {
    const agent = (rest) => labels(`---- agent ----\nenabled: yes\n${rest}`, 'agents');
    assert.ok(agent('t▮').includes('trigger'));
    assert.ok(!agent('t▮').includes('enabled'));
    assert.ok(agent('trigger: ▮').includes('scheduled'));
    assert.ok(agent('schedule: ▮').includes('every day at 01:00'));
    assert.deepStrictEqual(agent('\n-▮'), ['search', 'simple actions']);
    const search = (rest) => labels(`---- search ----\n${rest}`, 'agents');
    assert.deepStrictEqual(search('▮'), []);
    assert.ok(search('c▮').includes('created in the last 7 days'));
    assert.deepStrictEqual(search('form "A", "▮'), ['Order']);
    assert.deepStrictEqual(search('field "▮'), ['Status', 'Customer']);
    const simple = (rest) => labels(`---- simple actions ----\n${rest}`, 'agents');
    assert.ok(simple('s▮').includes('send mail message'));
    assert.deepStrictEqual(simple('run agent "▮'), ['(Clean)']);
    assert.deepStrictEqual(simple('move to folder "▮'), ['By "Date"\\All']);
    const below = simple('send mail message\n    to: "A"\n    subject formula:\n        "x"\n    ▮\nsend document');
    assert.ok(below.includes('body') && below.includes('cc formula'));
    assert.ok(!below.some((l) => ['to', 'to formula', 'subject', 'view'].includes(l)));
    assert.deepStrictEqual(simple('mark document read\n    ▮'), []);
    const mail = '---- simple actions ----\nsend mail message\n';
    assert.ok(choose('subject', `${mail}    s▮`, 'agents').endsWith('\n    subject: "'));
    // Formulas in them.
    assert.ok(simple('run formula\n    @Al▮').includes('@All'));
    assert.ok(simple('send mail message\n    to formula:\n        @Us▮').includes('@UserName'));
    assert.deepStrictEqual(simple('send mail message\n    body:\n        @Us▮'), []);
  },

  tabs() {
    // The editor can begin lines with a tab.
    const page = (list) => `title: P\n\n---- text ----\nA\n\n---- sections ----\n${list}\n`;
    assert.ok(labels(page('s1: expanded\n\tborder: ▮')).includes('single line, teal'));
    assert.ok(labels(page('s1: expanded\n\ttitle: A\n\t▮'), 'forms', INVOKED).includes('border'));
    assert.strictEqual(choose('border', page('s1: expanded\n\tbor▮')), page('s1: expanded\n    border: '));
    assert.strictEqual(
      choose('single line, teal', page('s1: expanded\n\tborder: sin▮')),
      page('s1: expanded\n\tborder: single line, teal'),
    );
    const fields = (line) => labels(`---- text ----\n[A]\n\n---- fields ----\nA: text, editable\n\t${line}`);
    assert.ok(fields('options: ▮').includes('several values'));
  },

  outlines() {
    const text = (line, rest = '') =>
      `---- entries ----\nentry 1 "A, ""b""", no contents\n    ${line}\n${rest}`;
    const of = (line, rest) => labels(text(line, rest), 'outlines');
    assert.deepStrictEqual(of('entry 2 "X", view "▮'), ['By "Date"\\All']);
    assert.deepStrictEqual(of('entry 2 "X", image "▮'), ['logo.gif', 'back.png']);
    const targets = of('entry 2 "X", action, opens in ▮');
    assert.ok(['Content', 'NotesView'].every((name) => targets.includes(name)));
    const all = of('entry 2 "X", action, image "a.gif", ▮');
    assert.ok(['opens in', 'alias', 'popup', 'hidden in Notes'].every((l) => all.includes(l)));
    assert.ok(!['view', 'no contents', 'image', 'without image'].some((l) => all.includes(l)));
    assert.deepStrictEqual(of('▮'), []);
    assert.deepStrictEqual(labels(text('▮'), 'outlines', INVOKED), ['entry']);
    assert.deepStrictEqual(of('entry, action', '\n--▮'), [
      'entry 1 A, "b", target frame (formula)',
      'entry 1 A, "b", hide when (formula)',
      'entry, label (formula)',
      'entry, click (formula)',
      'entry, target frame (formula)',
      'entry, hide when (formula)',
    ]);
  },
  head() {
    const page = (text) => labels(`${text}\n\n---- text ----\nHello`, 'pages', INVOKED);
    assert.deepStrictEqual(page('title: A\n▮'), [
      'alias',
      'comment',
      'language',
      'protected from refresh',
      'inherits from template',
    ]);
    assert.ok(page('title: A\nalias: b\ncomment: c\n▮').includes('alias'));
    assert.deepStrictEqual(page('protected from refresh: ▮'), ['yes', 'no']);
    assert.ok(page('title: A\nlanguage: d▮').includes('de'));
    assert.ok(!page('title: A\nlanguage: de\n▮').includes('language'));
    const of = (kind) => labels('title: A\n▮', kind, INVOKED);
    assert.ok(of('forms').includes('who may create documents'));
    assert.ok(of('views').includes('who may use it') && of('agents').includes('who may use it'));
    assert.deepStrictEqual(of('help'), ['language', 'protected from refresh', 'inherits from template']);
    assert.deepStrictEqual(labels('title: A\n▮', 'formula', INVOKED).includes('alias'), false);
    assert.strictEqual(choose('comment', 'title: A\ncom▮', 'views'), 'title: A\ncomment: ');
  },
  events() {
    const all = (kind, more = '') => labels(`title: A\n${more}\n--▮`, kind);
    assert.ok(all('pages').includes('query recalc (formula)'));
    assert.ok(!all('pages').includes('query save (formula)') && !all('subforms').includes('window title (formula)'));
    assert.ok(all('views').includes('form (formula)') && all('folders').includes('LotusScript'));
    assert.ok(!all('views', '\n---- LotusScript ----').includes('LotusScript'));
    assert.ok(all('database-script').includes('post drop to archive (formula)'));
    assert.ok(!all('database-script').includes('globals (LotusScript)'));
    assert.deepStrictEqual(all('help').slice(0, 3), ['help', 'styles', 'text']);
    assert.ok(!all('help').some((l) => l.includes('query')));
    assert.deepStrictEqual(all('forms').slice(0, 3), ['form', 'styles', 'text']);
    const options = labels('---- help ----\n▮', 'help', INVOKED);
    assert.ok(options.includes('background') && !options.includes('type'));
    const text = choose('query close (formula)', 'title: A\n\n--▮', 'pages');
    assert.strictEqual(text, 'title: A\n\n---- query close (formula) ----\n');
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
console.log(`ok: ${Object.keys(tests).length} tests of suggestions`);

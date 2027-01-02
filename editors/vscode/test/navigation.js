'use strict';
// node test/navigation.js
//
// Tests the outline and the jumps in design texts, without VS Code.

const assert = require('assert');
const { Places, filesOf } = require('../navigation');

const FORM = `title: Order

---- form ----
type: document

---- styles ----
font default: Arial 10
font f1: Arial 14, bold
paragraph p1: centered, hidden by a formula
paragraph p2: hidden by a formula
cell head: no lines

---- text ----
{p1}{f1}Order {{f1}
[Status] [Close] [hotspot h1]help[end of h1] [computed: c1]
[table t1]
||{head} {p2}[status]
[end of table]
[section s1]
[subform: Address] [image: logo.gif (2)] [embedded image: e1]
[end of section s1]
[unknown]

---- fields ----
Status: choices, editable
    choice: new
Total: number, computed
Country: shared

---- buttons ----
Close: 5cm wide
Ask: me: at most 5cm wide

---- hotspots ----
h1: link
    opens: view "Orders"

---- sections ----
s1: expanded

---- tables ----
t1: fixed width

---- images ----
e1: 5cm wide

---- actions ----
bar background: white
action 1: "More\\Close" (icon 5)
action 2: "Save" (shared action 7, hidden when reading)
action 3: "Save" (icon 1)

---- field Status, default value (formula) ----
REM "Status";
Total := 1;
FIELD Status := @If(Total > 1; "Status"; @GetField("Status"));
@DbLookup(""; ""; "Orders"; Status; 2)

---- button Close (LotusScript) ----
Class Box
	Sub New
	End Sub
End Class
%REM
Sub Old
%END REM
Sub Click(Source As Button)
End Sub

---- computed text c1, value (formula) ----
Total

---- paragraph p1, p2, hide when (formula) ----
Status = "x"

---- action More\\Close, click (formula) ----
1

---- action More\\Close, hide when (formula) ----
Status

---- action Save, click (formula) ----
2

---- action Save, click (formula) ----
3
`;
const lines = FORM.split('\n');
const places = new Places(lines, 'forms');

/** The place of `^` in a line that is there once. */
const at = (marked) => {
  const line = lines.indexOf(marked.replace('^', ''));
  assert.ok(line >= 0, marked);
  return places.at(line, marked.indexOf('^'), 'nsf-design');
};
/** The line that a place leads to. */
const leads = (marked) => places.definitions(at(marked)).map((part) => lines[part.line]);

const MARKS = '[Status] [Close] [hotspot h1]help[end of h1] [computed: c1]';
const mark = (name) => MARKS.replace(name, `^${name}`);
assert.deepStrictEqual(leads(mark('Status')), ['Status: choices, editable']);
assert.deepStrictEqual(leads(mark('Close')), ['Close: 5cm wide']);
assert.deepStrictEqual(leads(mark('hotspot h1')), ['h1: link']);
assert.deepStrictEqual(leads(mark('end of')), ['h1: link']);
assert.deepStrictEqual(leads(mark('computed')), ['---- computed text c1, value (formula) ----']);
assert.deepStrictEqual(leads('||{head} {p2}[^status]'), ['Status: choices, editable']);
assert.deepStrictEqual(leads('||{^head} {p2}[status]'), ['cell head: no lines']);
assert.deepStrictEqual(leads('{p1}{f^1}Order {{f1}'), ['font f1: Arial 14, bold']);
assert.strictEqual(at('{p1}{f1}Order {{f^1}'), undefined);
assert.deepStrictEqual(leads('[table^ t1]'), ['t1: fixed width']);
assert.deepStrictEqual(leads('[end of section^ s1]'), ['s1: expanded']);
assert.strictEqual(at('[unk^nown]'), undefined);

// Headings lead to the line in the list.
assert.deepStrictEqual(leads('---- field^ Status, default value (formula) ----'), ['Status: choices, editable']);
assert.deepStrictEqual(leads('---- paragraph p1, p^2, hide when (formula) ----'), ['paragraph p2: hidden by a formula']);
assert.deepStrictEqual(leads('---- action^ More\\Close, hide when (formula) ----'), ['action 1: "More\\Close" (icon 5)']);

// Formulas: fields, but no own variables, remarks and other texts.
const FIELD = 'FIELD Status := @If(Total > 1; "Status"; @GetField("Status"));';
assert.deepStrictEqual(leads(FIELD.replace('Status', 'St^atus')), ['Status: choices, editable']);
assert.strictEqual(at(FIELD.replace('Total', 'To^tal')), undefined);
assert.strictEqual(at(FIELD.replace('"Status"', '"St^atus"')), undefined);
assert.deepStrictEqual(leads(FIELD.replace('Field("Status"', 'Field("St^atus"')), ['Status: choices, editable']);
assert.strictEqual(at('REM "St^atus";'), undefined);

// Other elements of the database.
const LOOKUP = '@DbLookup(""; ""; "Orders"; Status; 2)';
assert.deepStrictEqual(at(LOOKUP.replace('Orders', 'Or^ders')).target, { kind: 'views', name: 'Orders' });
assert.deepStrictEqual(at('    opens: view "Or^ders"').target, { kind: 'views', name: 'Orders' });
assert.deepStrictEqual(at('[subform: ^Address] [image: logo.gif (2)] [embedded image: e1]').target, { kind: 'subforms', name: 'Address' });
assert.deepStrictEqual(at('[subform: Address] [image: ^logo.gif (2)] [embedded image: e1]').target, { kind: 'images', name: 'logo.gif (2)' });
assert.deepStrictEqual(leads('[subform: Address] [image: logo.gif (2)] [embedded image: ^e1]'), ['e1: 5cm wide']);
assert.deepStrictEqual(at('action 2: "Save" (shared act^ion 7, hidden when reading)').target, { kind: 'sharedActions', name: '7' });
assert.deepStrictEqual(at('Country: sha^red').target, { kind: 'sharedFields', name: 'Country' });

// From a line in a list to all its places.
const references = (marked) => places.references(at(marked)).map((place) => `${lines[place.line].slice(0, place.from)}^${lines[place.line].slice(place.from)}`);
assert.deepStrictEqual(references('Sta^tus: choices, editable'), [
  '^Status: choices, editable',
  '---- ^field Status, default value (formula) ----',
  MARKS.replace('Status', '^Status'),
  '||{head} {p2}[^status]',
  FIELD.replace('Status', '^Status'),
  FIELD.replace('Field("Status"', 'Field("^Status"'),
  LOOKUP.replace('Status', '^Status'),
  '^Status = "x"',
  '^Status',
]);
assert.deepStrictEqual(references('action 2: "Sa^ve" (shared action 7, hidden when reading)'), ['action 2: "^Save" (shared action 7, hidden when reading)', '---- ^action Save, click (formula) ----']);
assert.deepStrictEqual(references('action 3: "Sa^ve" (icon 1)'), ['action 3: "^Save" (icon 1)', '---- ^action Save, click (formula) ----']);

// The outline.
const names = (items) => items.map((item) => (item.children.length > 0 ? [item.name, ...names(item.children)] : item.name));
assert.deepStrictEqual(names(places.outline()), [
  'form', 'styles', 'text',
  ['fields', 'Status', 'Total', 'Country'],
  ['buttons', 'Close', 'Ask: me'],
  ['hotspots', 'h1'],
  ['sections', 's1'],
  ['tables', 't1'],
  ['images', 'e1'],
  ['actions', 'More\\Close', 'Save', 'Save'],
  'field Status, default value (formula)',
  ['button Close (LotusScript)', ['Box', 'New'], 'Click'],
  'computed text c1, value (formula)',
  'paragraph p1, p2, hide when (formula)',
  ['action More\\Close', 'click (formula)', 'hide when (formula)'],
  'action Save, click (formula)',
  'action Save, click (formula)',
]);

// Views and outlines.
const view = new Places(
  ['---- columns ----', 'selection:', '    SELECT Form = "Order"', 'column 1: Number "No." (width 5)', '    Number', 'column 2: $5 (shared column Total)'],
  'views',
);
assert.deepStrictEqual(names(view.outline()), [['columns', 'No.', '$5']]);
assert.deepStrictEqual(view.at(2, 21, 'nsf-design').target, { kind: 'forms', name: 'Order' });
assert.deepStrictEqual(view.at(5, 29, 'nsf-design').target, { kind: 'sharedColumns', name: 'Total' });
const outline = new Places(['---- entries ----', 'entry 1 "All, new", view "All"', '', '---- entry 1 All, new, hide when (formula) ----', '1'], 'outlines');
assert.deepStrictEqual(outline.definitions(outline.at(3, 8, 'nsf-design')).map((part) => part.line), [1]);

// A file with only a formula.
assert.deepStrictEqual(new Places(['@Command([OpenView]; "A")'], undefined).at(0, 23, 'nsf-formula').target, { kind: 'views', name: 'A' });
assert.deepStrictEqual(new Places([''], 'forms').outline(), []);

// Names are titles or aliases, and a number follows if an element is there again.
const paths = [
  { kind: 'views', name: 'Orders', path: 'views/Orders.txt' },
  { kind: 'views', name: 'ord|o', path: 'views/Orders.txt' },
  { kind: 'views', name: 'Orders', path: 'views/Orders (2).txt' },
  { kind: 'forms', name: 'Orders', path: 'forms/Orders.txt' },
];
assert.deepStrictEqual(filesOf(paths, { kind: 'views', name: 'orders' }), ['views/Orders.txt', 'views/Orders (2).txt']);
assert.deepStrictEqual(filesOf(paths, { kind: 'views', name: 'O (2)' }), ['views/Orders.txt']);
assert.deepStrictEqual(filesOf(paths, { kind: 'views', name: '' }), []);

console.log('navigation: ok');

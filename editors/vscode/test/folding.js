'use strict';
// node test/folding.js
//
// Tests what can be collapsed in a design text, without VS Code.

const assert = require('assert');
const { foldsIn } = require('../folding');

/** Each fold as its first and last line, without blanks around them. */
const folds = (text) => {
  const lines = text.split('\n');
  return foldsIn(lines).map(({ start, end, kind }) => [lines[start].trim(), lines[end].trim(), ...(kind ? [kind] : [])]);
};

assert.deepStrictEqual(folds('title: A\n\ncomment: b\n'), []);

// Sections have the empty lines behind them, apart from the last; one without contents has nothing to collapse.
assert.deepStrictEqual(
  folds('title: Order\n\n---- form ----\ntype: document\n\n\n---- globals (LotusScript) ----\n\n---- fields ----\nA: choices\n    choice: x\n\n    choice: y\nB: text\n'),
  [
    ['---- form ----', '', 'section'],
    ['---- fields ----', 'B: text', 'section'],
    ['A: choices', 'choice: y'],
  ],
);

// Tables and sections in the text, also inside of each other.
assert.deepStrictEqual(
  folds(
    '---- text ----\n{p1}[table t1]\n|| a\n| {p2}[table t2]\n|| b\n[end of table]\n|| c\n[end of table]\n[section s1]\n  Name: [table]\n\\[table t3]\n[end of section s1]\nlast\n',
  ),
  [
    ['---- text ----', 'last', 'section'],
    ['{p1}[table t1]', '|| c'],
    ['| {p2}[table t2]', '|| b'],
    ['[section s1]', '\\[table t3]'],
  ],
);

// Procedures also without indented lines, and nothing in comments.
const script = `---- action Mehr\\A (LotusScript) ----
%REM
Sub Old
%END REM
Declare Sub Other Lib "x" ()
Class Box
	Private Sub New
	x = 1
	End Sub
	Property Get Size As Integer
		If a Then
			b
		End If
	End Property
End Class
Public Type Point
x As Integer
End Type
Sub Click(Source As Button)
type = 5
End Sub

---- action Mehr\\B, click (formula) ----
@If(a;
  b;
  c)
`;
assert.deepStrictEqual(folds(script), [
  ['---- action Mehr\\A (LotusScript) ----', '', 'section'],
  ['%REM', 'Sub Old', 'comment'],
  ['Class Box', 'End Property'],
  ['Private Sub New', 'x = 1'],
  ['Property Get Size As Integer', 'End If'],
  ['If a Then', 'b'],
  ['Public Type Point', 'x As Integer'],
  ['Sub Click(Source As Button)', 'type = 5'],
  ['---- action Mehr\\B, click (formula) ----', 'c)', 'section'],
  ['@If(a;', 'c)'],
]);

// What was begun and not ended, as while typing.
assert.deepStrictEqual(folds('---- text ----\n[end of table]\n[table t1]\n|| a'), [['---- text ----', '|| a', 'section']]);

console.log('folding: ok');

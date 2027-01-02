'use strict';
// Finds the parts of a design text that the editor can collapse.

const HEADING = /^---- (.+) ----\s*$/;
/** Marks in the text of a form. A bracket behind `\` is only a character. */
const MARKS = /(?<!\\)\[(?:(end of )?(table|section)(?: [^\]]*)?)\]/g;
const BEGIN = /^\s*(?:(?:public|private|static|default)\s+)*(?:(sub|function|property|class)\s+\w|(type)\s+\w+\s*(?:'.*)?$)/i;
const END = /^\s*end\s+(sub|function|property|class|type)\b/i;

/**
 * Ranges between marks. `marksOf` returns the marks of a line in their order,
 * as `{ name, ends }`. The line with the end stays visible.
 */
function between(lines, start, end, marksOf) {
  const open = [];
  const out = [];
  for (let line = start; line <= end; line += 1) {
    for (const { name, ends } of marksOf(lines[line])) {
      if (!ends) {
        open.push({ name, line });
        continue;
      }
      const at = open.map((mark) => mark.name).lastIndexOf(name);
      if (at >= 0) {
        out.push({ start: open[at].line, end: line - 1 });
        open.length = at;
      }
    }
  }
  return out;
}

function marksOfText(line) {
  return [...line.matchAll(MARKS)].map((found) => ({ name: found[2], ends: found[1] !== undefined }));
}

function marksOfScript(line) {
  const end = END.exec(line);
  if (end) {
    return [{ name: end[1].toLowerCase(), ends: true }];
  }
  const begin = BEGIN.exec(line);
  return begin ? [{ name: (begin[1] || begin[2]).toLowerCase(), ends: false }] : [];
}

function marksOfComment(line) {
  const found = /^\s*%(end\s*)?rem\b/i.exec(line);
  return found ? [{ name: 'rem', ends: found[1] !== undefined }] : [];
}

function widthOf(line, tabSize) {
  let width = 0;
  for (const letter of line) {
    if (letter === '\t') {
      width += tabSize - (width % tabSize);
    } else if (letter === ' ') {
      width += 1;
    } else {
      break;
    }
  }
  return width;
}

/** A line and those below it that are further to the right, as the editor does it by itself. */
function byIndentation(lines, start, end, tabSize) {
  const open = [];
  const out = [];
  let last = start;
  const close = (width) => {
    while (open.length > 0 && open[open.length - 1].width >= width) {
      out.push({ start: open.pop().line, end: last });
    }
  };
  for (let line = start; line <= end; line += 1) {
    if (lines[line].trim() !== '') {
      const width = widthOf(lines[line], tabSize);
      close(width);
      open.push({ line, width });
      last = line;
    }
  }
  close(0);
  return out;
}

function inside(lines, name, start, end, tabSize) {
  if (name === 'text') {
    return between(lines, start, end, marksOfText);
  }
  const isScript = name === 'LotusScript' || name.endsWith(' (LotusScript)');
  const comments = isScript ? between(lines, start, end, marksOfComment) : [];
  const isComment = (line) => comments.some((range) => line > range.start && line <= range.end);
  const parts = isScript
    ? between(lines, start, end, marksOfScript).filter((range) => !isComment(range.start))
    : [];
  const known = [...comments.map((range) => ({ ...range, kind: 'comment' })), ...parts];
  const crosses = (a, b) =>
    a.start === b.start || (a.start < b.start && b.start <= a.end && a.end < b.end) || (b.start < a.start && a.start <= b.end && b.end < a.end);
  const others = byIndentation(lines, start, end, tabSize).filter((range) => !known.some((one) => crosses(range, one)));
  return [...known, ...others];
}

/**
 * The parts that can be collapsed, as `{ start, end, kind }` with the numbers
 * of their first and last line: each section, and in it tables and sections of
 * the text, procedures, comments and indented lines.
 */
function foldsIn(lines, tabSize = 4) {
  const headings = [];
  lines.forEach((line, at) => {
    const found = HEADING.exec(line);
    if (found) {
      headings.push({ line: at, name: found[1] });
    }
  });
  const out = [];
  headings.forEach(({ line, name }, at) => {
    const next = headings[at + 1];
    let end = next ? next.line - 1 : lines.length - 1;
    while (end > line && lines[end].trim() === '') {
      end -= 1;
    }
    if (end > line) {
      // With the empty lines behind it, so that only headings are left if all are collapsed.
      out.push({ start: line, end: next ? next.line - 1 : end, kind: 'section' }, ...inside(lines, name, line + 1, end, tabSize));
    }
  });
  return out.filter((range) => range.end > range.start).sort((a, b) => a.start - b.start);
}

function register() {
  const vscode = require('vscode');
  const kinds = { section: vscode.FoldingRangeKind.Region, comment: vscode.FoldingRangeKind.Comment };
  const provideFoldingRanges = (document) => {
    const editor = vscode.window.visibleTextEditors.find((one) => one.document === document);
    const tabSize = editor ? Number(editor.options.tabSize) : 4;
    const folds = foldsIn(document.getText().split(/\r\n|\r|\n/), tabSize);
    return folds.map((range) => new vscode.FoldingRange(range.start, range.end, kinds[range.kind]));
  };
  return vscode.languages.registerFoldingRangeProvider({ language: 'nsf-design' }, { provideFoldingRanges });
}

module.exports = { foldsIn, register };

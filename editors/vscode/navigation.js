'use strict';
// Finds the parts of a design text and the places that name them: for the
// outline, and for jumps from one place to another.
//
// Each part has a key, which is how its headings begin, such as
// `field Status`, `view Orders` or `action More\Close`.

const { findFormula, linesOf, nameKind, scan, sectionsOf } = require('./completion');

/** Sections with a line for each part, and how the keys of these begin. */
const LISTS = {
  fields: 'field ',
  buttons: 'button ',
  hotspots: 'hotspot ',
  sections: 'section ',
  tables: 'table ',
  images: 'image ',
  'embedded elements': '',
};
/** What a word in front of a name between quotes means, as in `view "Orders"`. */
const KINDS = {
  agent: 'agents',
  folder: 'views',
  form: 'forms',
  frameset: 'framesets',
  image: 'images',
  outline: 'outlines',
  page: 'pages',
  subform: 'subforms',
  view: 'views',
  XPage: 'xpages',
};
const QUOTED = new RegExp(`(?<![\\w-])(${Object.keys(KINDS).join('|')}) "((?:[^"]|"")+)"`, 'g');
/** Elements that the text of a form can contain. */
const CONTAINED = { editor: 'forms', image: 'images', outline: 'outlines', subform: 'subforms', view: 'views' };
const BEGIN = /^\s*(?:(?:public|private|static|default)\s+)*(?:(sub|function|class|property\s+[gs]et)\s+([^\s(]+)|type\s+(\w+)\s*(?:'.*)?$)/i;
const END = /^\s*end\s+(?:sub|function|class|property|type)\b/i;

const isBlank = (line) => line.trim() === '';

/** The list of parts, with the first and last line of each and the place of its name. */
function partsOf(lines, sections) {
  const parts = [];
  const add = (part) => parts.push({ detail: '', ...part });
  for (const { name: list, first, end } of sections) {
    const before = parts.length;
    for (let line = first; line < end; line += 1) {
      const text = lines[line];
      let match;
      if (LISTS[list] !== undefined) {
        // The name of a button can have a colon, too.
        const isLong = list === 'buttons' && !/^\S.*?:$/.test(text);
        match = (isLong ? /^(\S.*): (.*)$/ : /^(\S.*?):(?: (.*))?$/).exec(text);
        if (match) {
          add({ key: LISTS[list] + match[1], name: match[1], detail: match[2], kind: list, line, from: 0, to: match[1].length });
        }
      } else if (list === 'actions') {
        match = /^(action \d+: ")(.*?)"(?: \((.*)\))?$/.exec(text);
        if (match) {
          const title = match[2].trim();
          add({ key: `action ${title || 'unnamed'}`, name: title || text.split(':')[0], detail: match[3], kind: list, line, from: match[1].length, to: match[1].length + match[2].length });
        }
      } else if (list === 'columns') {
        match = /^(column \d+): (.*)$/.exec(text);
        if (match) {
          const title = /^(.*?)(?: "((?:[^"]|"")*)")?(?: \(.*\))?$/.exec(match[2]);
          const name = title[2] || title[1] || match[1];
          add({ key: match[1], name: `${name}`, detail: match[1], kind: list, line, from: 0, to: match[1].length });
        }
      } else if (list === 'styles') {
        match = /^(font|paragraph|cell) ([^\s:]+):/.exec(text);
        if (match) {
          const from = match[1].length + 1;
          add({ key: `${match[1]} ${match[2]}`, name: match[2], kind: list, line, from, to: from + match[2].length });
        }
      } else if (list === 'frames' || list === 'entries') {
        const [found] = linesOf(['---- ' + list + ' ----', text], list === 'frames' ? 'framesets' : 'outlines');
        if (found) {
          const from = text.length - text.trimStart().length;
          const length = text.trim().split(/,/)[0].length;
          add({ key: found.place, name: found.name || found.place, detail: found.parts[0], kind: list, line, from, to: from + length });
        }
      }
    }
    for (let at = before; at < parts.length; at += 1) {
      let last = (at + 1 < parts.length ? parts[at + 1].line : end) - 1;
      while (last > parts[at].line && isBlank(lines[last])) {
        last -= 1;
      }
      parts[at].end = last;
    }
  }
  return parts;
}

/** The key that a heading begins with, and where it ends. */
function keyOf(heading, known) {
  for (let end = heading.length; end > 0; end -= 1) {
    const ends = end === heading.length || heading[end] === ',' || heading.startsWith(' (', end);
    if (ends && known(heading.slice(0, end))) {
      return heading.slice(0, end);
    }
  }
  const alone = /^computed [a-z]+ [^,]+(?=, value \(formula\)$)/.exec(heading);
  return alone ? alone[0] : undefined;
}

/** In which order Notes stores the code of an action. */
const ORDER = ['', 'hide when', 'name of a resource', 'value', 'label', 'parent label'];

/**
 * Several actions can have the same title, also in their headings. Returns the
 * number of the action for each heading, or nothing if this is not clear.
 */
function dividedBy(rests, count) {
  const numbers = [];
  let seen = [];
  let number = 0;
  let last = -1;
  for (const rest of rests) {
    const found = ORDER.indexOf((/^, (.*) \(formula\)$/.exec(rest) || [])[1]);
    const rank = / ?\(JavaScript\)$/.test(rest) ? ORDER.length : Math.max(found, 0);
    if (rank < last || seen.includes(rest) || (rank === 0 && last === 0)) {
      number += 1;
      seen = [];
    }
    seen.push(rest);
    last = rank;
    numbers.push(number);
  }
  return number + 1 === count ? numbers : undefined;
}

/** Names of fields and texts in a formula, with what they name. */
function wordsOf(text, place) {
  const out = [];
  const own = new Set();
  const parts = /"(?:[^"\\]|\\.)*"|\{[^}]*\}|@[\p{L}\d]+|\[[^\]]*\]|[\p{L}_$][\p{L}\d_$.]*|:=|[();]/gsu;
  let last;
  let isRemark = false;
  for (const found of text.matchAll(parts)) {
    const [word] = found;
    if (/^[\p{L}_$]/u.test(word)) {
      out.push({ at: found.index, text: word });
    } else if (word === ':=' && last && !/(^|[^\p{L}\d_$@])(FIELD|DEFAULT|ENVIRONMENT)\s+$/iu.test(text.slice(Math.max(0, last.index - 20), last.index))) {
      own.add(last[0].toLowerCase());
    } else if (word[0] === '"' && !isRemark) {
      out.push({ at: found.index + 1, text: word.slice(1, -1).replace(/\\(.)/g, '$1'), length: word.length - 2, isText: true });
    }
    isRemark = /^REM$/i.test(word);
    last = found;
  }
  const calls = (at) => {
    const state = scan(text.slice(0, at - 1));
    return nameKind(text.slice(0, at - 1), state.calls[state.calls.length - 1], place);
  };
  return out
    .filter((word) => word.isText || !own.has(word.text.toLowerCase()))
    .map((word) => ({ length: word.text.length, ...word, kind: word.isText ? () => calls(word.at) : () => 'fields' }));
}

class Places {
  /** `kind` is the folder of the element, such as `forms`. */
  constructor(lines, kind) {
    this.lines = lines;
    this.kind = kind;
    this.sections = sectionsOf(lines);
    this.parts = partsOf(lines, this.sections);
    this.keys = new Map();
    for (const part of this.parts) {
      this.keys.set(part.key, [...(this.keys.get(part.key) || []), part]);
    }
    this.fields = new Map();
    for (const part of this.parts.filter(({ kind: list }) => list === 'fields')) {
      this.fields.set(part.name.toLowerCase(), part.key);
    }
    this.headings = this.sections.map((section) => this.heading(section));
    for (const [key, parts] of this.keys) {
      const own = parts.length > 1 ? this.headings.filter((heading) => heading.key === key) : [];
      const numbers = own.length > 0 && dividedBy(own.map(({ name }) => name.slice(key.length)), parts.length);
      if (parts.length > 1) {
        parts.forEach((part, at) => (part.number = at));
      }
      if (numbers) {
        own.forEach((heading, at) => (heading.number = numbers[at]));
      }
    }
  }

  /** What a heading belongs to. A computed text has no line in a list, so its heading is its part. */
  heading({ name, first, end }) {
    const line = first - 1;
    const styles = /^paragraph (.+), hide when \(formula\)$/.exec(name);
    if (styles) {
      return { name, line, end: end - 1, styles: styles[1] };
    }
    const found = keyOf(name, (text) => this.keys.has(text));
    // The list only has the images with properties.
    const image = /^computed (image .+)$/.exec(found || '');
    const key = image && this.keys.has(image[1]) ? image[1] : found;
    if (key && !this.keys.has(key)) {
      this.keys.set(key, [{ key, name: key, detail: '', line, end: end - 1, from: 5, to: 5 + key.length }]);
    }
    return { name, line, end: end - 1, key };
  }

  /** The key of a mark in the text, such as `Status`, `view: Orders` or `end of h1`. */
  mark(text) {
    const [, kind, name] = /^([a-z ]+): (.+)$/.exec(text) || [];
    const [, begun] = /^(?:end of )?(section .+)$/.exec(text) || [];
    const keys = [
      `button ${text}`,
      `field ${text}`,
      this.fields.get(text.toLowerCase()),
      /^(computed|embedded) image$/.test(kind || '') && `image ${name}`,
      kind && (kind === 'computed' ? `computed text ${name}` : `${kind} ${name}`),
      begun,
      text.startsWith('end of ') && `hotspot ${text.slice(7)}`,
      /^(table|hotspot) /.test(text) && text,
    ];
    return keys.find((key) => key && this.keys.has(key));
  }

  inText(line, out) {
    const text = this.lines[line];
    for (const found of text.matchAll(/(?<!\\)\[([^[\]]+)\]/g)) {
      const key = this.mark(found[1]);
      const contained = /^([a-z]+): (.+)$/.exec(found[1]);
      const target = contained && CONTAINED[contained[1]] ? { kind: CONTAINED[contained[1]], name: contained[2] } : undefined;
      if (key || target) {
        out.push({ line, from: found.index + 1, to: found.index + 1 + found[1].length, key, target });
      }
    }
    for (const found of text.matchAll(/(\|\|?)?(?<!\{)\{([^\s{}]+)\}/g)) {
      const kinds = found[1] && found.index === 0 ? ['cell'] : ['font', 'paragraph'];
      const key = kinds.map((kind) => `${kind} ${found[2]}`).find((one) => this.keys.has(one));
      const from = found.index + found[0].length - 1 - found[2].length;
      if (key) {
        out.push({ line, from, to: from + found[2].length, key });
      }
    }
  }

  /** The words of a formula that name a field of this text, and with `targets` other elements, too. */
  inFormula({ first, end, place }, out, targets) {
    const text = this.lines.slice(first, end).join('\n');
    let line = first;
    let start = 0;
    for (const word of wordsOf(text, place)) {
      while (start + this.lines[line].length < word.at) {
        start += this.lines[line].length + 1;
        line += 1;
      }
      const from = word.at - start;
      const range = { line, from, to: from + word.length };
      const key = this.fields.get(word.text.toLowerCase());
      if (range.to > this.lines[line].length || word.text === '' || (!targets && !key)) {
        continue;
      }
      const kind = word.kind();
      if (kind === 'fields' && key) {
        out.push({ ...range, key });
      } else if (targets && kind && kind !== 'fields') {
        out.push({ ...range, target: { kind, name: word.text } });
      }
    }
  }

  /** All places that name a part of this text. */
  all() {
    const out = [];
    for (const part of this.parts) {
      out.push({ line: part.line, from: part.from, to: part.to, key: part.key, number: part.number });
    }
    for (const { line, name, key, number, styles } of this.headings) {
      if (key) {
        const from = 5 + name.indexOf(key);
        out.push({ line, from, to: from + key.length, key, number });
      }
      let from = 5 + 'paragraph '.length;
      for (const style of styles ? styles.split(', ') : []) {
        if (this.keys.has(`paragraph ${style}`)) {
          out.push({ line, from, to: from + style.length, key: `paragraph ${style}` });
        }
        from += style.length + 2;
      }
    }
    for (const section of this.sections) {
      if (section.name === 'text') {
        for (let line = section.first; line < section.end; line += 1) {
          this.inText(line, out);
        }
      } else if (/\(formula\)$/.test(section.name) && this.fields.size > 0) {
        this.inFormula({ ...section, place: section.name }, out, false);
      }
    }
    return out;
  }

  /** Other elements that a line names, apart from formulas. */
  elementsIn(line) {
    const text = this.lines[line];
    const section = this.sections.find((s) => line >= s.first && line < s.end);
    const out = [];
    const isCode = section && /\((?:LotusScript|(?:server )?JavaScript|formula)\)$|^(?:LotusScript|(?:server )?JavaScript|formula|text)$/.test(section.name);
    if (!section || isCode) {
      return out;
    }
    // The name of an element in another database leads nowhere here.
    for (const found of /\bdatabase (?:"|[\dA-F]{8}:)/.test(text) ? [] : text.matchAll(QUOTED)) {
      const from = found.index + found[1].length + 2;
      out.push({ line, from, to: from + found[2].length, target: { kind: KINDS[found[1]], name: found[2].replace(/""/g, '"') } });
    }
    const action = /shared action (\d+)/.exec(text);
    if (action && section.name === 'actions' && this.kind !== 'shared-actions') {
      out.push({ line, from: action.index, to: action.index + action[0].length, target: { kind: 'sharedActions', name: action[1] } });
    }
    const column = /(?:\(|, )(?:formula of )?shared column ([^,()]+)/.exec(text);
    if (column && section.name === 'columns') {
      const from = column.index + column[0].length - column[1].length;
      out.push({ line, from, to: from + column[1].length, target: { kind: 'sharedColumns', name: column[1].trim().replace(/^"(.*)"$/, '$1') } });
    }
    const field = /^(\S.*?): (.*, )?shared$/.exec(text);
    if (field && section.name === 'fields') {
      out.push({ line, from: text.length - 'shared'.length, to: text.length, target: { kind: 'sharedFields', name: field[1] } });
    }
    const listed = /^(\S.*?):(?: |$)/.exec(text);
    if (listed && ['images', 'embedded elements'].includes(section.name)) {
      const [, kind, name] = section.name === 'images' ? [0, 'image', listed[1]] : /^(\w+) (.+)$/.exec(listed[1]) || [];
      if (CONTAINED[kind] && !/^(computed|embedded) image /.test(name)) {
        out.push({ line, from: 0, to: listed[1].length, target: { kind: CONTAINED[kind], name } });
      }
    }
    return out;
  }

  /** What is named at a place: `{ key }` of a part, `{ target }` in the database, or both. */
  at(line, character, language) {
    const isHere = (place) => place.line === line && place.from <= character && character <= place.to;
    const formula = findFormula({ language, lines: this.lines, line });
    const words = [];
    if (formula && line >= formula.first && line < formula.end) {
      this.inFormula(formula, words, true);
    }
    const found = [...words, ...this.elementsIn(line), ...this.all()].filter(isHere);
    const key = found.find((place) => place.key);
    const target = found.find((place) => place.target);
    return key || target ? { ...(key || target), key: key && key.key, number: key && key.number, target: target && target.target } : undefined;
  }

  /** The line of a part, or its heading. */
  definitions({ key, number }) {
    const parts = this.keys.get(key) || [];
    if (number !== undefined) {
      return parts.filter((part) => part.number === number);
    }
    // Frames without a name: the headings belong to those with a formula.
    const some = key === 'frame' ? parts.filter((part) => / from a formula/.test(this.lines[part.line])) : [];
    return some.length > 0 ? some : parts;
  }

  references({ key, number }) {
    const isSame = (place) => number === undefined || place.number === undefined || place.number === number;
    return this.all().filter((place) => place.key === key && isSame(place));
  }

  /** The outline: sections, and in them their parts or procedures. */
  outline() {
    const out = [];
    for (let at = 0; at < this.headings.length; at += 1) {
      const heading = this.headings[at];
      let last = at;
      while (heading.key && last + 1 < this.headings.length && this.headings[last + 1].key === heading.key && this.headings[last + 1].number === heading.number) {
        last += 1;
      }
      if (last === at) {
        out.push(this.section(heading, heading.name));
        continue;
      }
      // `click (formula)` and `LotusScript` below `action Save`.
      const label = ({ name }) => name.slice(heading.key.length).replace(/^, /, '').replace(/^ \((.*)\)$/, '$1');
      const children = this.headings.slice(at, last + 1).map((one) => this.section(one, label(one)));
      const [part] = this.keys.get(heading.key);
      out.push({ name: heading.key, detail: '', kind: kindOf(part.kind), line: heading.line, end: this.headings[last].end, children });
      at = last;
    }
    return out;
  }

  section({ name, line, end }, label) {
    const isScript = name === 'LotusScript' || name.endsWith(' (LotusScript)');
    const parts = this.parts.filter((part) => part.kind === name && name !== 'styles');
    return {
      name: label,
      detail: '',
      kind: isScript || /\)$/.test(name) ? 'code' : 'section',
      line,
      end,
      children: isScript
        ? proceduresIn(this.lines, line + 1, end)
        : parts.map((part) => ({ name: part.name, detail: part.detail || '', kind: kindOf(name), line: part.line, end: part.end, children: [] })),
    };
  }
}

function kindOf(list) {
  return { fields: 'field', columns: 'field', images: 'element', 'embedded elements': 'element', frames: 'element', tables: 'element', sections: 'element' }[list] || 'event';
}

/** Procedures, classes and types of a script. Those of a class are inside of it. */
function proceduresIn(lines, first, end) {
  const out = [];
  const open = [];
  let isComment = false;
  for (let line = first; line <= end; line += 1) {
    const mark = /^\s*%(end\s*)?rem\b/i.exec(lines[line]);
    isComment = mark ? !mark[1] : isComment;
    const begin = !isComment && !mark && BEGIN.exec(lines[line]);
    if (begin) {
      const kind = /^class/i.test(begin[1] || 'class') ? 'class' : 'procedure';
      const detail = /^property/i.test(begin[1] || '') ? begin[1] : '';
      const found = { name: begin[2] || begin[3], detail, kind, line, end: line, children: [] };
      // A procedure only belongs to what is a class; anything else was not ended.
      while (open.length > 0 && open[open.length - 1].kind !== 'class') {
        open.pop();
      }
      (open.length > 0 ? open[open.length - 1].children : out).push(found);
      open.push(found);
    } else if (!isComment && END.test(lines[line]) && open.length > 0) {
      open.pop().end = line;
    }
  }
  return out;
}

/** The files of an element that a text names by its title or alias, or by both with `|` between them. */
function filesOf(paths, { kind, name }) {
  const all = (text) => text.toLowerCase().split('|').map((part) => part.trim());
  const named = (names) =>
    paths.filter((one) => one.kind === kind && all(one.name).some((part) => part !== '' && names.includes(part)));
  // A number follows if a text has the same element again.
  const found = named(all(name));
  const files = found.length > 0 ? found : named(all(name.replace(/ \(\d+\)$/, '')));
  return [...new Set(files.map(({ path }) => path))];
}

module.exports = { Places, filesOf };

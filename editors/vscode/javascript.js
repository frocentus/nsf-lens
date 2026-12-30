'use strict';
// Finds out what can follow in a script of the browser or of the server, without
// running it. `suggest` returns the suggestions, `signature` the arguments of the
// function at the cursor.

const { SERVER, SERVER_OBJECTS, AT_FUNCTIONS, BROWSER, BROWSER_OBJECTS, NAMED, KEYWORDS } = require('./javascript-words');
const { HELP } = require('./formula-help');

/** Assignments to assignments are not followed for ever. */
const DEEPEST = 6;
const SERVER_LANGUAGE = 'nsf-server-javascript';
const SECTION = /^---- (?:(.+) \((server )?JavaScript\)|(server )?JavaScript) ----\s*$/;
const HEADING = /^---- .* ----\s*$/;

/**
 * The script at a place, with the language that it has: a file, a section in the
 * text of a form, or code in an XPage.
 */
function scriptAt({ language, lines, line, character }) {
  const upTo = (first) => [...lines.slice(first, line), lines[line].slice(0, character)].join('\n');
  if (language === 'javascript' || language === SERVER_LANGUAGE) {
    const isServer = language === SERVER_LANGUAGE;
    return { isServer, isFile: true, text: upTo(0), all: lines.join('\n') };
  }
  if (language === 'nsf-design') {
    let first = line;
    while (first >= 0 && !HEADING.test(lines[first])) {
      first -= 1;
    }
    const heading = first >= 0 && first < line ? SECTION.exec(lines[first]) : null;
    if (!heading) {
      return undefined;
    }
    const end = lines.findIndex((text, number) => number >= line && HEADING.test(text));
    const all = lines.slice(first + 1, end < 0 ? lines.length : end).join('\n');
    const isServer = Boolean(heading[2] || heading[3]);
    return { isServer, place: heading[1] || '', text: upTo(first + 1), all };
  }
  if (language === 'xml') {
    const before = upTo(0);
    const start = Math.max(before.lastIndexOf('#{javascript:'), before.lastIndexOf('${javascript:'));
    const text = start < 0 ? '' : before.slice(before.indexOf(':', start) + 1);
    // In an attribute, a quotation mark is `&quot;`.
    const isAttribute = start > 0 && /["']/.test(before[start - 1]);
    const isOver = /\}\s*\]\]>/.test(text) || (isAttribute && text.includes(before[start - 1]));
    return start < 0 || isOver ? undefined : { isServer: true, text, all: text, page: lines.join('\n') };
  }
  return undefined;
}

/**
 * The script with blanks instead of texts and comments, and what it ends in:
 * `code`, `text` or `remark`. A text begins at `from`.
 */
function mask(text) {
  const out = text.split('');
  const blank = (start, end) => {
    for (let i = start; i < end; i++) {
      out[i] = out[i] === '\n' ? '\n' : ' ';
    }
  };
  let i = 0;
  while (i < text.length) {
    const two = text.slice(i, i + 2);
    if (two === '//' || two === '/*') {
      const mark = two === '//' ? '\n' : '*/';
      const end = text.indexOf(mark, i + 2);
      if (end < 0) {
        blank(i, text.length);
        return { code: out.join(''), inside: 'remark' };
      }
      blank(i, two === '//' ? end : end + 2);
      i = two === '//' ? end : end + 2;
    } else if (/["'`]/.test(text[i]) || (text[i] === '/' && beginsPattern(out, i))) {
      const mark = text[i];
      let end = i + 1;
      let isClass = false;
      while (end < text.length && (text[end] !== mark || isClass) && (text[end] !== '\n' || mark === '`')) {
        isClass = mark === '/' && (text[end] === '[' || (isClass && text[end] !== ']'));
        end += text[end] === '\\' ? 2 : 1;
      }
      if (end >= text.length) {
        blank(i, text.length);
        return { code: out.join(''), inside: mark === '/' ? 'remark' : 'text', from: i + 1, mark };
      }
      blank(i + 1, end);
      i = end + 1;
    } else {
      i += 1;
    }
  }
  return { code: out.join(''), inside: 'code' };
}

/** Whether a slash begins a regular expression and does not divide. */
function beginsPattern(code, at) {
  let i = at - 1;
  while (i >= 0 && /\s/.test(code[i])) {
    i -= 1;
  }
  return i < 0 || /[(,=:[!&|?{};+\-*%<>~]/.test(code[i]) || /\breturn$/.test(code.slice(Math.max(0, i - 6), i + 1).join(''));
}

const OPENING = { ')': '(', ']': '[', '}': '{' };

/** The place of the bracket that belongs to the closing one at `at`, or -1. */
function openingOf(code, at) {
  const open = [];
  for (let i = at; i >= 0; i--) {
    if (OPENING[code[i]]) {
      open.push(OPENING[code[i]]);
    } else if ('([{'.includes(code[i])) {
      if (open.pop() !== code[i]) {
        return -1;
      }
      if (open.length === 0) {
        return i;
      }
    }
  }
  return -1;
}

const NAME = '[@\\p{L}_$][\\p{L}\\d_$]*';
const LAST_NAME = new RegExp(`${NAME}$`, 'u');

/**
 * The parts of an expression that ends at `end`, such as `a`, `b()` and `c[]` of
 * `a.b(1).c[0]`. `keys` are texts in brackets.
 */
function chainBefore(code, end, text) {
  const parts = [];
  let i = end;
  for (;;) {
    let uses = '';
    let key;
    const skip = () => {
      while (i > 0 && /\s/.test(code[i - 1])) {
        i -= 1;
      }
    };
    skip();
    while (i > 0 && (code[i - 1] === ')' || code[i - 1] === ']')) {
      const start = openingOf(code, i - 1);
      if (start < 0) {
        return undefined;
      }
      const isCall = code[start] === '(';
      const inside = isCall ? null : /^\s*(["'])(.*)\1\s*$/.exec(text.slice(start + 1, i - 1));
      key = inside && inside[2];
      uses = `${isCall ? '()' : '[]'}${uses}`;
      i = start;
      skip();
    }
    const name = LAST_NAME.exec(code.slice(0, i));
    if (!name) {
      return undefined;
    }
    i -= name[0].length;
    parts.unshift({ name: name[0], uses, key });
    const start = i;
    skip();
    if (code[i - 1] !== '.') {
      return { parts, start, isNew: /\bnew\s*$/.test(code.slice(0, start)) };
    }
    i -= 1;
  }
}

/** The end of the expression that begins at `start`: a chain of names and brackets. */
function chainAfter(code, start) {
  const name = new RegExp(`\\s*(?:new\\s+)?${NAME}`, 'uy');
  name.lastIndex = start;
  if (!name.test(code)) {
    return undefined;
  }
  let at = name.lastIndex;
  for (;;) {
    const rest = /\s*/y;
    rest.lastIndex = at;
    rest.test(code);
    const next = rest.lastIndex;
    if (code[next] === '(' || code[next] === '[') {
      let depth = 0;
      let i = next;
      do {
        depth += '([{'.includes(code[i]) ? 1 : ')]}'.includes(code[i]) ? -1 : 0;
        i += 1;
      } while (depth > 0 && i < code.length);
      if (depth > 0) {
        return undefined;
      }
      at = i;
    } else if (code[next] === '.') {
      const member = new RegExp(`\\s*${NAME}`, 'uy');
      member.lastIndex = next + 1;
      if (!member.test(code)) {
        return undefined;
      }
      at = member.lastIndex;
    } else {
      // Behind an operator, it is only a part of the value.
      const isWhole = next >= code.length || /[;,)}\n]/.test(code.slice(at, next + 1));
      return isWhole ? at : undefined;
    }
  }
}

/** What is known about the types of one script. */
class Types {
  constructor({ isServer, place = '' }, text, code) {
    this.isServer = isServer;
    this.place = place;
    this.text = text;
    this.code = code;
    this.classes = isServer ? SERVER : BROWSER;
    this.objects = isServer ? SERVER_OBJECTS : BROWSER_OBJECTS;
  }

  /** The type of an expression that ends at `end`. */
  before(end, depth = 0) {
    const chain = chainBefore(this.code, end, this.text);
    return chain && this.of(chain, depth);
  }

  of({ parts: [first, ...others], start, isNew }, depth) {
    if (isNew && others.length === 0) {
      return first.uses === '()' ? first.name : undefined;
    }
    let type = this.ofName(first, start, depth);
    type = type && this.used(type, first);
    for (const part of others) {
      type = type && this.ofMember(type, part);
    }
    return type;
  }

  ofName({ name, uses }, start, depth) {
    if (name === 'this' && !this.isServer) {
      return /^(?:field|button|hotspot|action)\b/.test(this.place) ? 'HTMLElement' : undefined;
    }
    const declared = depth < DEEPEST && this.ofVariable(name, start, depth);
    if (declared) {
      return declared;
    }
    const known = Object.hasOwn(this.objects, name) ? this.objects[name] : this.isServer && AT_FUNCTIONS[name];
    if (known) {
      return !known.parameters === !uses.startsWith('()') ? known.type : undefined;
    }
    // Everything in the window of a browser is there without it, too.
    const inWindow = !this.isServer && Object.hasOwn(BROWSER.Window, name) && BROWSER.Window[name];
    return inWindow && !inWindow.parameters === !uses.startsWith('()') ? inWindow.type : undefined;
  }

  /** From `var doc:NotesDocument`, or from the last value in front of this place. */
  ofVariable(name, start, depth) {
    const before = this.code.slice(0, start);
    const quoted = name.replace(/\$/g, '\\$');
    const uses = `(?<![\\p{L}\\d_$.])${quoted}\\s*`;
    if (this.isServer) {
      const typed = [...before.matchAll(new RegExp(`(?:\\bvar\\s+|[,(]\\s*)${quoted}\\s*:\\s*([\\p{L}\\d_$.]+)`, 'gu'))];
      if (typed.length > 0) {
        return typed[typed.length - 1][1];
      }
    }
    const values = [...before.matchAll(new RegExp(`${uses}=(?!=)`, 'gu'))];
    for (const value of values.reverse()) {
      const end = chainAfter(this.code, value.index + value[0].length);
      const type = end && this.before(end, depth + 1);
      if (type) {
        return type;
      }
    }
    return undefined;
  }

  ofMember(type, part) {
    if (type === 'Document' && /^_/.test(part.name)) {
      // Domino names a form in this way.
      return 'HTMLFormElement';
    }
    const members = Object.hasOwn(this.classes, type) ? this.classes[type] : {};
    const member = Object.hasOwn(members, part.name) ? members[part.name] : undefined;
    if (!member) {
      return type === 'HTMLFormElement' && !part.uses ? 'Field' : undefined;
    }
    const isCall = part.uses.startsWith('()');
    if (!member.type || (member.parameters !== undefined) !== isCall) {
      return undefined;
    }
    return this.used(member.type, { uses: isCall ? part.uses.slice(2) : part.uses });
  }

  /** `a[0]` is one of the list. */
  used(type, { uses }) {
    const rest = uses.replace(/^\(\)/, '');
    if (rest === '') {
      return type;
    }
    if (rest !== '[]') {
      return undefined;
    }
    return type.endsWith('[]') ? type.slice(0, -2) : type === 'HTMLFormElement' ? 'Field' : undefined;
  }
}

/** The call around the end of the code, with the number of the argument. */
function callAround(code) {
  let depth = 0;
  let argument = 0;
  for (let i = code.length - 1; i >= 0; i--) {
    if (OPENING[code[i]]) {
      depth += 1;
    } else if ('([{'.includes(code[i])) {
      if (depth > 0) {
        depth -= 1;
        continue;
      }
      const name = code[i] === '(' ? LAST_NAME.exec(code.slice(0, i).trimEnd()) : null;
      return name && name[0] !== 'function'
        ? { name: name[0], argument, end: i }
        : undefined;
    } else if (code[i] === ',' && depth === 0) {
      argument += 1;
    } else if (code[i] === ';' && depth === 0) {
      return undefined;
    }
  }
  return undefined;
}

/** The functions that a script declares. */
function functionsIn(code) {
  const found = [
    ...code.matchAll(/(?<![\p{L}\d_$.])function\s+([\p{L}_$][\p{L}\d_$]*)\s*\(([^()]*)\)/gu),
    ...code.matchAll(/(?<![\p{L}\d_$.])([\p{L}_$][\p{L}\d_$]*)\s*=\s*function\s*\(([^()]*)\)/gu),
  ];
  return found.map(([, name, parameters]) => ({
    name,
    // The types and what a parameter is without a value do not belong to the names.
    parameters: parameters.split(',').map((p) => p.trim().split(/[\s:=]/)[0]).filter((p) => p !== ''),
  }));
}

function variablesIn(code) {
  const found = [
    ...code.matchAll(/\b(?:var|let|const)\s+([\p{L}_$][\p{L}\d_$]*)/gu),
    ...code.matchAll(/\bfunction\b[^(]*\(([^()]*)\)/gu),
  ];
  const names = found.flatMap(([, names]) => names.split(',').map((n) => n.trim().split(/[\s:=]/)[0]));
  return [...new Set(names.filter((n) => n !== ''))];
}

/** The libraries that a script on the server uses, also through others. */
function importedBy(script, code, scripts) {
  const open = [...code.matchAll(/(?:^|[;\n])\s*import\s+([\p{L}_$][\p{L}\d_$.]*)/gu)].map((m) => m[1]);
  if (script.page) {
    for (const [, name] of script.page.matchAll(/<xp:script\b[^>]*\bsrc="\/?([^"]+)\.jss"/g)) {
      open.push(name);
    }
  }
  const used = new Set();
  while (open.length > 0) {
    const name = open.pop();
    const library = scripts.find((s) => s.isServer && s.name === name);
    if (library && !used.has(library)) {
      used.add(library);
      open.push(...(library.imports || []));
    }
  }
  return used;
}

const callOf = ({ name, parameters }) => `${name}(${parameters.join(', ')})`;

/** A function with its parentheses, unless they are there already. */
function toCall({ name, parameters, type }, after, more = {}) {
  const isThere = /^\s*\(/.test(after);
  const closes = !isThere && parameters.length > 0;
  return {
    label: name,
    detail: callOf({ name, parameters }) + (type ? `: ${type}` : ''),
    insert: name + (isThere ? '' : closes ? '(' : '()'),
    closes,
    kind: 'function',
    ...more,
  };
}

/** Each name once. */
function unique(items) {
  const seen = new Set();
  return items.filter((item) => !seen.has(item.label) && seen.add(item.label));
}

const NO_NAMES = { fields: [] };

/** `own` are the fields of the form that the script belongs to. */
function suggest({ language, lines, line, character, names = NO_NAMES, own = [], invoked = false }) {
  const script = scriptAt({ language, lines, line, character });
  if (!script) {
    return [];
  }
  const { text, isServer } = script;
  const after = lines[line].slice(character);
  const state = mask(text);
  if (state.inside === 'remark') {
    return [];
  }
  const { code } = state;
  const types = new Types(script, text, code);
  if (state.inside === 'text') {
    return inText({ script, state, types, names, own, after });
  }
  const scripts = names.scripts || [];
  const typed = isServer ? /@?[\p{L}\d_$]*$/u.exec(code)[0] : /[\p{L}\d_$]*$/u.exec(code)[0];
  const range = { before: typed.length, after: 0 };
  const before = code.slice(0, code.length - typed.length);
  const done = (items) => unique(items).map((item) => ({ insert: item.label, ...item, ...range }));

  if (isServer && /(?:^|[;\n])\s*import\s+$/.test(before)) {
    const libraries = scripts.filter((s) => s.isServer && /^[\p{L}_$][\p{L}\d_$]*$/u.test(s.name));
    return done(libraries.map(({ name }) => ({ label: name, kind: 'name', detail: 'script library', first: true })));
  }
  if (/\.\s*$/.test(before) && !/(^|[^\p{L}\d_$)\]])\d+\.$/u.test(before)) {
    const type = types.before(before.trimEnd().length - 1);
    return done(membersOf({ type, types, names, own, after, script }));
  }
  if (/^\d/.test(typed) || /\bfunction\s+$/.test(before) || (typed === '' && !invoked)) {
    const isType = isServer && typed === '' && /\bvar\s+[\p{L}\d_$]+\s*:\s*$/u.test(before);
    return isType ? done(classes()) : [];
  }
  if (isServer && /(?:\bvar\s+|\bfunction\b[^()]*\([^()]*)[\p{L}\d_$]+\s*:\s*$/u.test(before)) {
    return done(classes());
  }
  if (/\bvar\s+$/.test(before)) {
    return [];
  }

  const items = [];
  const written = mask(script.all).code;
  items.push(...functionsIn(written).map((f) => toCall(f, after, { first: true })));
  const variables = variablesIn(written).filter((name) => name !== typed);
  items.push(...variables.map((label) => ({ label, kind: 'variable', first: true })));
  const used = importedBy(script, written, scripts);
  for (const library of scripts.filter((s) => s.isServer === isServer && s.name !== script.name)) {
    const more = { documentation: `Script library ${library.name}`, later: isServer && !used.has(library) };
    items.push(...library.functions.map((f) => toCall(f, after, more)));
  }
  // The editor itself knows the rest in files for the browser.
  if (!script.isFile || isServer) {
    for (const [name, object] of Object.entries(types.objects)) {
      const { parameters, type } = object;
      items.push(parameters ? toCall({ name, ...object }, after) : { label: name, kind: 'variable', detail: type });
    }
    items.push(...KEYWORDS.map((label) => ({ label, kind: 'keyword', later: true })));
  }
  if (isServer) {
    for (const [name, object] of Object.entries(AT_FUNCTIONS)) {
      const help = HELP[name.slice(1)];
      items.push(toCall({ name, ...object }, after, { documentation: help && help[1] }));
    }
  }
  return done(items);
}

const classes = () =>
  ['string', 'int', 'double', 'boolean', ...Object.keys(SERVER)].map((label) => ({ label, kind: 'type', first: true }));

/** What can follow the point behind an object of this type. */
function membersOf({ type, types, names, own, after, script }) {
  const items = [];
  if (type === 'HTMLFormElement') {
    items.push(...fieldsOf(names, own).filter(({ name }) => /^[\p{L}_$][\p{L}\d_$]*$/u.test(name)).map(toField));
  }
  if (type === 'Document') {
    const forms = (names.forms || []).filter(({ name }) => /^\w+$/.test(name));
    items.push(...forms.map(({ name }) => ({ label: `_${name}`, kind: 'name', detail: 'form', later: true })));
  }
  // The editor itself knows the rest.
  if (script.isFile && !types.isServer && type !== 'Field') {
    return items;
  }
  if (type === 'java.util.Map') {
    items.push(...keysIn(script, types.code).map((label) => ({ label, kind: 'field', first: true })));
  }
  if (type && type.endsWith('[]')) {
    items.push({ label: 'length', kind: 'field', detail: 'number' });
  }
  const members = type && Object.hasOwn(types.classes, type) ? Object.entries(types.classes[type]) : [];
  for (const [name, member] of members) {
    const { parameters } = member;
    items.push(parameters ? toCall({ name, ...member }, after) : { label: name, kind: 'field', detail: member.type });
  }
  return items;
}

/** What the same file has in the scope at the end of the code, such as `viewScope`. */
function keysIn(script, code) {
  const scope = /([\p{L}\d_$]+)\s*\.\s*[\p{L}\d_$]*$/u.exec(code);
  if (!scope) {
    return [];
  }
  const name = scope[1].replace(/\$/g, '\\$');
  const key = new RegExp(`(?<![\\p{L}\\d_$.])${name}\\.([\\p{L}_$][\\p{L}\\d_$]*)(?![\\p{L}\\d_$]|\\s*\\()`, 'gu');
  const typed = /[\p{L}\d_$]*$/u.exec(code)[0];
  return [...(script.page || script.all).matchAll(key)].map((m) => m[1]).filter((k) => k !== typed);
}

/** The fields of the form itself come first. */
function fieldsOf(names, own) {
  const known = new Set(own.map((f) => f.name.toLowerCase()));
  const others = (names.fields || []).filter((f) => !known.has(f.name.toLowerCase()));
  return [...own.map((f) => ({ ...f, first: true })), ...others.map((f) => ({ ...f, later: own.length > 0 }))];
}

const toField = ({ name, kind, first, later }) => ({ label: name, detail: kind, kind: 'field', first, later });

/** Names in a text, such as the one of a view in `getView("`. */
function inText({ script, state, types, names, own, after }) {
  const typed = script.text.slice(state.from);
  const before = state.code.slice(0, state.from - 1);
  const written = script.text.slice(0, state.from - 1);
  if (typed.includes('\n')) {
    return [];
  }
  let kind;
  if (/\[\s*$/.test(before)) {
    const type = types.before(before.trimEnd().length - 1);
    const isForm = type === 'HTMLFormElement' || /\.elements\s*\[\s*$/.test(before);
    kind = isForm ? 'fields' : undefined;
  } else if (/\(\s*(["'])Form\1\s*(?:,\s*|\)\s*[!=]==?\s*)$/i.test(written) && /ItemValue(?:String)?\s*\(/.test(before.slice(-60))) {
    // `replaceItemValue("Form", "` and `getItemValueString("Form") == "`
    kind = 'forms';
  } else {
    const call = callAround(before);
    const isPlace = call && /[(,]\s*$/.test(before);
    if (isPlace && Object.hasOwn(NAMED, call.name)) {
      kind = NAMED[call.name][call.argument];
    } else if (isPlace && script.isServer && ['getValue', 'setValue'].includes(call.name) && call.argument === 0) {
      const owner = types.before(call.end - call.name.length - 1);
      // The names of other data sources of XPages are not known.
      const isDocument = owner === 'NotesXspDocument' || (owner === undefined && script.page);
      kind = isDocument ? 'fields' : undefined;
    }
  }
  if (!kind) {
    return [];
  }
  const known = kind === 'fields' ? fieldsOf(names, own) : names[kind] || [];
  const { mark } = state;
  const escaped = (name) => name.replace(/\\/g, '\\\\').split(mark).join(`\\${mark}`);
  const items = known.map((item) => ({
    label: item.name,
    detail: item.kind,
    insert: escaped(item.name) + (after.startsWith(mark) ? '' : mark),
    filter: escaped(item.name),
    kind: kind === 'fields' ? 'field' : 'name',
    first: item.first,
    later: item.later,
    before: typed.length,
    after: 0,
  }));
  return unique(items);
}

/** The function whose arguments are written at a place. */
function signature({ language, lines, line, character, names = NO_NAMES }) {
  const script = scriptAt({ language, lines, line, character });
  const state = script && mask(script.text);
  if (!state || state.inside === 'remark') {
    return undefined;
  }
  const code = state.inside === 'text' ? state.code.slice(0, state.from - 1) : state.code;
  const call = callAround(code);
  if (!call) {
    return undefined;
  }
  const types = new Types(script, script.text, code);
  const start = code.slice(0, call.end).trimEnd().length - call.name.length;
  let found;
  let documentation;
  if (/\.\s*$/.test(code.slice(0, start))) {
    const type = types.before(code.slice(0, start).trimEnd().length - 1);
    const members = type && Object.hasOwn(types.classes, type) ? types.classes[type] : {};
    found = Object.hasOwn(members, call.name) ? members[call.name] : undefined;
  } else {
    const own = functionsIn(mask(script.all).code).find((f) => f.name === call.name);
    const libraries = (names.scripts || []).filter((s) => s.isServer === script.isServer);
    const other = libraries.flatMap((s) => s.functions).find((f) => f.name === call.name);
    const known = Object.hasOwn(types.objects, call.name) ? types.objects[call.name] : undefined;
    found = own || other || known || (script.isServer && AT_FUNCTIONS[call.name]);
    const help = script.isServer && HELP[call.name.slice(1)];
    documentation = call.name.startsWith('@') && help ? help[1] : undefined;
  }
  if (!found || !found.parameters || found.parameters.length === 0) {
    return undefined;
  }
  return {
    label: `${callOf({ name: call.name, parameters: found.parameters })}${found.type ? `: ${found.type}` : ''}`,
    documentation,
    parameters: found.parameters,
    active: call.argument,
  };
}

const COMMON = ['JS header', 'onLoad', 'onUnload'];
const POINTER = ['onClick', 'onDblClick', 'onMouseOver', 'onMouseOut', 'onKeyPress'];
/** The events of each kind of element: in browsers, in the Notes client. */
const EVENTS = {
  forms: [[...COMMON, 'onSubmit', 'onReset', 'onHelp', ...POINTER], [...COMMON, 'onSubmit', 'onHelp']],
  subforms: [[...COMMON, 'onHelp'], [...COMMON, 'onHelp']],
  pages: [[...COMMON, 'onHelp', ...POINTER], [...COMMON, 'onHelp']],
  field: [['onChange', 'onFocus', 'onBlur', 'onClick', 'onSelect'], ['onChange', 'onFocus', 'onBlur']],
  button: [['onClick', 'onFocus', 'onBlur', 'onMouseOver', 'onMouseOut'], ['onClick']],
};

/**
 * The headings of sections for events without JavaScript, each with a hint. `names`
 * are those of the present sections. `places` are buttons and actions without code, such
 * as `button Go`; others need JavaScript already.
 */
function eventHeadings({ kind, names, fields, places = [] }) {
  const present = new Set(names.map((name) => name.toLowerCase()));
  const found = [];
  const add = (events, place) => {
    events.forEach((list, isClient) => {
      for (const event of list) {
        const heading = `${place}${event}${isClient ? ' (client)' : ''} (JavaScript)`;
        if (!present.has(heading.toLowerCase())) {
          found.push([heading, `JavaScript in ${isClient ? 'the Notes client' : 'browsers'}`]);
        }
      }
    });
  };
  if (['forms', 'subforms', 'pages'].includes(kind)) {
    add(EVENTS[kind], '');
  }
  fields.forEach((name) => add(EVENTS.field, `field ${name}, `));
  const more = names.map((n) => /^((?:button|hotspot|action) .+), on\w+(?: \(client\))? \(JavaScript\)$/.exec(n));
  const own = more.filter(Boolean).map((m) => m[1]);
  new Set([...own, ...places]).forEach((place) => add(EVENTS.button, `${place}, `));
  return found;
}

module.exports = { suggest, signature, functionsIn, mask, eventHeadings };

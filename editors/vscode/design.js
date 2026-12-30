'use strict';
// The design of a database as a tree of files.

const { Server } = require('./server');

const ALL = 1e9;

/** The bytes in the content of an answer. */
function bytes(content) {
  if (content.type === 'text') {
    return Buffer.from(content.text, 'utf8');
  }
  return Buffer.from(content.type === 'image' ? content.data : content.resource.blob, 'base64');
}

/** The lines of a list, which come after a heading and an empty line. */
function rows(text) {
  return text.split('\n').slice(2).filter((line) => line !== '');
}

function notes(text) {
  return text.split('\n').flatMap((line) => (line.startsWith('Note: ') ? [line.slice(6)] : []));
}

/** Folders whose elements formulas can name, with the kind of name. */
const NAMED = {
  agents: 'agents',
  folders: 'views',
  forms: 'forms',
  framesets: 'framesets',
  images: 'images',
  outlines: 'outlines',
  pages: 'pages',
  'shared-columns': 'sharedColumns',
  'shared-fields': 'sharedFields',
  subforms: 'subforms',
  views: 'views',
};

/** The lines with fields in the texts of forms, each name once. */
function fieldsIn(lines) {
  const types = 'text|number|date/time|names|authors|readers|rich text|choices|formula|other';
  const field = new RegExp(`^(\\S+): ((?:${types}), (?:editable|computed)[^,]*)(?:, shared)?$`);
  const found = new Map();
  for (const { text } of lines) {
    const match = field.exec(text);
    if (match && !found.has(match[1].toLowerCase())) {
      found.set(match[1].toLowerCase(), { name: match[1], kind: match[2] });
    }
  }
  return [...found.values()];
}

/** The names of the frames in the texts of framesets, each once. */
function framesIn(lines) {
  const found = new Set();
  for (const { text } of lines) {
    const match = /^\s*frame (?:"((?:[^"]|"")*)"|([^,"]+))(?:,|$)/.exec(text);
    if (match) {
      found.add(match[1] ? match[1].replace(/""/g, '"') : match[2]);
    }
  }
  return [...found].map((name) => ({ name }));
}

/** Only databases with this ending can be changed. */
const WORKING_COPY = '.work.nsf';

/** New elements can be created in these; the first ones can have folders. */
const WITH_FOLDERS = ['files', 'images', 'style-sheets', 'themes'];
const NEW = [
  ...WITH_FOLDERS,
  'agents',
  'folders',
  'framesets',
  'outlines',
  'script-libraries',
  'shared-columns',
  'shared-fields',
  'views',
];

class Design {
  constructor(program, database) {
    this.database = database;
    this.server = new Server(program, database);
    this.tree = undefined;
    this.known = undefined;
    this.reading = undefined;
    this.canWrite = database.toLowerCase().endsWith(WORKING_COPY);
    // They are shown even if they are empty, so that files can be added.
    this.folders = new Set(this.canWrite ? NEW : []);
  }

  /** Returns false if there cannot be such a folder. */
  createFolder(path) {
    if (!WITH_FOLDERS.includes(path.split('/')[0])) {
      return false;
    }
    this.folders.add(path);
    this.forget();
    return true;
  }

  /** Forget what was read, because the database was changed. */
  forget() {
    this.tree = undefined;
    this.reading = undefined;
  }

  /**
   * The names of fields, forms, views and so on, for suggestions. After a
   * change, these are the old ones until the new ones are read.
   */
  async names() {
    if (!this.reading) {
      const reading = this.readNames();
      this.reading = reading;
      reading.then(
        (names) => (this.known = names),
        // The next try reads again.
        () => (this.reading = this.reading === reading ? undefined : this.reading),
      );
    }
    return this.known || this.reading;
  }

  async readNames() {
    const names = { fields: [] };
    Object.values(NAMED).forEach((kind) => (names[kind] = []));
    const list = await this.server.call('list_design', { limit: ALL });
    for (const row of rows(list.text)) {
      const [path, , title] = row.split('\t');
      const kind = NAMED[path.split('/')[0]];
      // Agents have a file for their code and one for their options.
      if (kind && title && !names[kind].some((n) => n.name === title)) {
        names[kind].push({ name: title });
      }
    }
    const lines = [];
    for (const kind of ['forms', 'subforms', 'shared-fields']) {
      lines.push(...(await this.search(', editable', ALL, kind)));
      lines.push(...(await this.search(', computed', ALL, kind)));
    }
    names.fields = fieldsIn(lines);
    names.frames = framesIn(await this.search('frame ', ALL, 'framesets'));
    for (const folder of ['forms', 'views', 'folders', 'shared-columns']) {
      for (const { text, line } of await this.search('alias: ', ALL, folder)) {
        // Only at the top; the same text can be in a script.
        if (text.startsWith('alias: ') && line < 20) {
          names[NAMED[folder]].push({ name: text.slice(7), kind: 'alias' });
        }
      }
    }
    return names;
  }

  /** Paths with the size of files, and with the names in directories. */
  entries() {
    if (!this.tree) {
      const tree = this.read();
      this.tree = tree;
      // An error is not kept, so the next try reads again.
      tree.catch(() => {
        if (this.tree === tree) {
          this.tree = undefined;
        }
      });
    }
    return this.tree;
  }

  async read() {
    const list = await this.server.call('list_design', { limit: ALL });
    const entries = new Map([['', { children: new Set() }]]);
    const files = rows(list.text).map((row) => row.split('\t'));
    const folders = [...this.folders].map((folder) => [folder, undefined]);
    for (const [path, size] of [...files, ...folders]) {
      const parts = path.split('/');
      for (let i = 0; i < parts.length; i++) {
        const below = parts.slice(0, i + 1).join('/');
        const parent = entries.get(parts.slice(0, i).join('/'));
        if (!parent.children) {
          break;
        }
        parent.children.add(parts[i]);
        if (i === parts.length - 1 && size !== undefined) {
          entries.set(below, { size: Number(size) });
        } else if (!entries.has(below)) {
          entries.set(below, { children: new Set() });
        }
      }
    }
    return entries;
  }

  async file(path) {
    return bytes(await this.server.call('read_design_file', { path, limit: ALL }));
  }

  /** Returns what the user has to know, such as that a script has to be compiled. */
  async write(path, data, create) {
    const text = data.toString('utf8');
    const isText = Buffer.from(text, 'utf8').equals(data);
    const contents = isText ? text : data.toString('base64');
    const args = { path, contents, base64: !isText, create };
    const answer = await this.server.call('write_design_file', args);
    this.forget();
    return notes(answer.text);
  }

  /** The mistakes in a text, with places that count from 0. Nothing is written. */
  async check(path, contents) {
    const answer = await this.server.call('check_design_file', { path, contents });
    return rows(answer.text).flatMap((row) => {
      const match = /^(\d+):(\d+)-(\d+): (.*)$/.exec(row);
      if (!match) {
        return [];
      }
      const [line, start, end] = match.slice(1, 4).map(Number);
      return [{ line: line - 1, start: start - 1, end, message: match[4] }];
    });
  }

  async delete(path) {
    await this.server.call('delete_design_element', { path });
    this.forget();
  }

  /** Returns the full path of the copy. */
  async createWorkingCopy() {
    await this.server.call('create_working_copy', {});
    return this.database.replace(/\.[^.]*$/, WORKING_COPY);
  }

  /** The lines with a text, each with its file and number. */
  async search(text, limit, kind) {
    const found = await this.server.call('search_design', { text, limit, kind });
    return rows(found.text).flatMap((row) => {
      const match = /^(.*?):(\d+): (.*)$/.exec(row);
      return match ? [{ path: match[1], line: Number(match[2]), text: match[3] }] : [];
    });
  }

  stop() {
    this.server.stop();
  }
}

module.exports = { Design, rows };

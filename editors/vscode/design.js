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

class Design {
  constructor(program, database) {
    this.server = new Server(program, database);
    this.tree = undefined;
  }

  /** Forget what was read, because the database was changed. */
  forget() {
    this.tree = undefined;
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
    for (const row of rows(list.text)) {
      const [path, size] = row.split('\t');
      const parts = path.split('/');
      for (let i = 0; i < parts.length; i++) {
        const below = parts.slice(0, i + 1).join('/');
        const parent = entries.get(parts.slice(0, i).join('/'));
        if (!parent.children) {
          break;
        }
        parent.children.add(parts[i]);
        if (i === parts.length - 1) {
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

  /** The lines with a text, each with its file and number. */
  async search(text, limit) {
    const found = await this.server.call('search_design', { text, limit });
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

'use strict';
// The files of a Java project and those in the database. Does not need VS Code.

const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const OWN = '.nsf-lens';

const sum = (data) => crypto.createHash('sha256').update(data).digest('hex');

/** The directory for the project of a working copy, next to it. */
function projectFolder(database) {
  return `${database.replace(/\.[^.\\/]*$/, '')}-java`;
}

/** Whether the contents stay the same when they are read and written as a text. */
function isText(data) {
  return Buffer.from(data.toString('utf8'), 'utf8').equals(data);
}

class JavaFiles {
  /**
   * @param {string} folder the directory of the project
   * @param {(path: string) => Promise<Buffer>} read reads a file of the database
   * @param {(path: string, data: Buffer) => Promise<void>} write writes one
   * @param {(path: string) => Promise<boolean>} ask whether to replace what was
   *   changed in the database in the meantime
   */
  constructor(folder, read, write, ask) {
    this.folder = folder;
    this.read = read;
    this.write = write;
    this.ask = ask;
    this.last = Promise.resolve();
  }

  static isProject(folder) {
    return fs.existsSync(path.join(folder, OWN, 'project.json'));
  }

  state() {
    return JSON.parse(fs.readFileSync(path.join(this.folder, OWN, 'project.json'), 'utf8'));
  }

  /** Remembers what the database has, for the question and for the build. */
  store(file, stored, before) {
    const state = this.state();
    state.files[file] = sum(stored);
    const old = path.join(this.folder, OWN, 'before', file);
    // Only these have their classes with them, so that they can be built here.
    if (file.startsWith('java/') && !fs.existsSync(old)) {
      fs.mkdirSync(path.dirname(old), { recursive: true });
      fs.writeFileSync(old, before);
    }
    // The old one stays until the new one is complete.
    const target = path.join(this.folder, OWN, 'project.json');
    fs.writeFileSync(`${target}.tmp`, JSON.stringify(state, undefined, 2));
    fs.renameSync(`${target}.tmp`, target);
  }

  /** The path in the design, or undefined for other files. */
  inside(file) {
    const inside = path.relative(this.folder, file).replace(/\\/g, '/');
    return inside.startsWith('../') || path.isAbsolute(inside) ? undefined : inside;
  }

  /** Whether the database has sources that are newer than their classes. */
  isOpen() {
    const has = (folder) =>
      fs.existsSync(folder) &&
      fs.readdirSync(folder, { withFileTypes: true }).some((e) => !e.isDirectory() || has(path.join(folder, e.name)));
    return has(path.join(this.folder, OWN, 'before'));
  }

  /** The files that the database does not have like this yet. */
  changed() {
    return Object.entries(this.state().files).flatMap(([file, known]) => {
      const full = path.join(this.folder, file);
      return fs.existsSync(full) && sum(fs.readFileSync(full)) !== known ? [file] : [];
    });
  }

  /** One after the other, as each one changes the database. */
  inTurn(action) {
    const done = this.last.then(action);
    this.last = done.catch(() => {});
    return done;
  }

  save(file) {
    return this.inTurn(() => this.saveNow(file));
  }

  /** Returns `written`, `same`, `kept` if the user does not want it, or `unknown`. */
  async saveNow(file) {
    const known = this.state().files[file];
    if (known === undefined) {
      return 'unknown';
    }
    const data = fs.readFileSync(path.join(this.folder, file));
    const old = await this.read(file);
    if (old.equals(data)) {
      if (sum(old) !== known) {
        this.store(file, old, old);
      }
      return 'same';
    }
    if (!isText(old) || !isText(data)) {
      throw new Error(`${file} is not in UTF-8. Change it in Designer.`);
    }
    if (sum(old) !== known && !(await this.ask(file))) {
      return 'kept';
    }
    // First, so that a build never misses it.
    this.store(file, old, old);
    await this.write(file, data);
    this.store(file, data, old);
    return 'written';
  }
}

module.exports = { JavaFiles, projectFolder };

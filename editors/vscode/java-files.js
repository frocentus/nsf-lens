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
   * @param {(path: string) => Promise<Buffer | undefined>} read reads a file of the
   *   database, if it is there
   * @param {(path: string, data: Buffer, create: boolean) => Promise<void>} write writes one
   * @param {(path: string) => Promise<boolean>} ask whether to replace what was
   *   changed in the database in the meantime
   * @param {(from: string, to: string) => Promise<void>} move renames one
   */
  constructor(folder, read, write, ask, move) {
    this.move = move;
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
    this.keepOld(file, before);
    this.writeState(state);
  }

  keepOld(file, before) {
    const old = path.join(this.folder, OWN, 'before', file);
    // Only these have their classes with them, so that they can be built here.
    if (file.startsWith('java/') && !fs.existsSync(old)) {
      fs.mkdirSync(path.dirname(old), { recursive: true });
      fs.writeFileSync(old, before);
    }
  }

  writeState(state) {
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
    const { files } = this.state();
    const changed = Object.entries(files).flatMap(([file, known]) => {
      const full = path.join(this.folder, file);
      return fs.existsSync(full) && sum(fs.readFileSync(full)) !== known ? [file] : [];
    });
    const all = ['java', 'files'].flatMap((folder) => this.sourcesIn(folder));
    return [...changed, ...all.filter((file) => files[file] === undefined)];
  }

  /** The Java files below a folder that are not empty. */
  sourcesIn(folder) {
    const full = path.join(this.folder, folder);
    const entries = fs.existsSync(full) ? fs.readdirSync(full, { withFileTypes: true }) : [];
    return entries.flatMap((entry) => {
      const file = `${folder}/${entry.name}`;
      if (entry.isDirectory()) {
        return this.sourcesIn(file);
      }
      return file.endsWith('.java') && fs.statSync(path.join(this.folder, file)).size > 0 ? [file] : [];
    });
  }

  /**
   * After a file or a folder of the project got another name. Files that the database does
   * not have yet get there when they are saved.
   */
  rename(from, to) {
    return this.inTurn(async () => {
      const known = Object.keys(this.state().files).filter((file) => file === from || file.startsWith(`${from}/`));
      for (const file of known) {
        const target = to && to + file.slice(from.length);
        if (!target || target.split('/')[0] !== file.split('/')[0]) {
          throw new Error(`${file} can only be moved within its folder`);
        }
        await this.move(file, target);
        const state = this.state();
        state.files[target] = state.files[file];
        delete state.files[file];
        fs.rmSync(path.join(this.folder, OWN, 'before', file), { force: true });
        // It has no classes, as if nothing had been there before.
        this.keepOld(target, Buffer.alloc(0));
        this.writeState(state);
      }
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

  /**
   * Returns `written`, `same`, `kept` if the user does not want it, or `unknown` for files
   * that the database does not get.
   */
  async saveNow(file) {
    const known = this.state().files[file];
    const data = fs.readFileSync(path.join(this.folder, file));
    if (known === undefined && (!file.endsWith('.java') || data.length === 0)) {
      return 'unknown';
    }
    const old = await this.read(file);
    if (!old && known !== undefined) {
      throw new Error('it is not in the database any more');
    }
    if (!old) {
      if (!isText(data)) {
        throw new Error(`${file} is not in UTF-8`);
      }
      await this.write(file, data, true);
      // Nothing was there before.
      this.store(file, data, Buffer.alloc(0));
      return 'written';
    }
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
    await this.write(file, data, false);
    this.store(file, data, old);
    return 'written';
  }
}

module.exports = { JavaFiles, projectFolder };

'use strict';
// Talks to `nsf-lens mcp`, which reads the databases.

const { spawn } = require('child_process');
const os = require('os');

const VERSION = '2026-07-28';
/** A program that hangs must not block the editor for ever. */
const TIMEOUT = 120000;

/** The server for one database, started when it is needed. */
class Server {
  /**
   * @param {() => { path: string, options: string[] }} program
   * @param {string} database full path
   */
  constructor(program, database) {
    this.program = program;
    this.database = database;
    this.child = undefined;
    /** The program and options of the child. */
    this.started = '';
    this.waiting = new Map();
    this.last = 0;
  }

  start() {
    const { path, options } = this.program();
    this.started = JSON.stringify([path, options]);
    const child = spawn(path, ['mcp', '--write', ...options, this.database], {
      cwd: os.homedir(),
      stdio: ['pipe', 'pipe', 'pipe'],
      windowsHide: true,
    });
    let errors = '';
    let rest = '';
    const end = (reason) => {
      if (this.child === child) {
        this.child = undefined;
        for (const request of this.waiting.values()) {
          request.reject(new Error(reason));
        }
        this.waiting.clear();
      }
    };
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (data) => {
      const lines = (rest + data).split('\n');
      rest = lines.pop();
      lines.forEach((line) => this.receive(line));
    });
    child.stderr.setEncoding('utf8');
    child.stderr.on('data', (data) => (errors = (errors + data).slice(-2000)));
    child.stdin.on('error', () => {});
    child.on('error', (error) => {
      const missing = error.code === 'ENOENT';
      const hint = 'The program nsf-lens was not found. Set its path in nsfLens.program.';
      end(missing ? hint : error.message);
    });
    child.on('close', () => end(errors.trim() || 'nsf-lens has ended'));
    this.child = child;
  }

  receive(line) {
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      return;
    }
    const request = this.waiting.get(message.id);
    if (!request) {
      return;
    }
    this.waiting.delete(message.id);
    if (message.error) {
      request.reject(new Error(message.error.message));
    } else {
      request.resolve(message.result);
    }
  }

  /** Calls a tool; returns the first content of its answer. */
  async call(name, args) {
    const { path, options } = this.program();
    if (this.child && this.waiting.size === 0 && this.started !== JSON.stringify([path, options])) {
      // The user has changed the settings.
      this.stop();
      this.child = undefined;
    }
    if (!this.child) {
      this.start();
    }
    const child = this.child;
    const id = ++this.last;
    const message = {
      jsonrpc: '2.0',
      id,
      method: 'tools/call',
      params: {
        name,
        arguments: { database: this.database, ...args },
        _meta: {
          'io.modelcontextprotocol/protocolVersion': VERSION,
          'io.modelcontextprotocol/clientCapabilities': {},
        },
      },
    };
    const answer = new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
    const timer = setTimeout(() => child.kill(), TIMEOUT);
    child.stdin.write(JSON.stringify(message) + '\n');
    let result;
    try {
      result = await answer;
    } finally {
      clearTimeout(timer);
    }
    const content = result.content[0];
    if (result.isError) {
      throw new Error(content.text);
    }
    return content;
  }

  stop() {
    if (this.child) {
      this.child.stdin.end();
    }
  }
}

module.exports = { Server };

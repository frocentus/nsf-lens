'use strict';
// Files that the build compiles: XPages, custom controls and Java. Does not need VS Code.

/** Whether the element has classes, which are old ones after a change. */
function isCompiled(file) {
  return /^(?:xpages|custom-controls)\/.*\.xsp(?:-config)?$|^java\/.*\.java$/.test(file);
}

const PAGE = `<?xml version="1.0" encoding="UTF-8"?>
<xp:view xmlns:xp="http://www.ibm.com/xsp/core">
\t
</xp:view>
`;

/** What a new file without contents gets, or undefined if it stays empty. */
function template(file) {
  if (/^(?:xpages|custom-controls)\/.*\.xsp$/.test(file)) {
    return PAGE;
  }
  const java = /^java\/(?:(.*)\/)?([^/]*)\.java$/.exec(file);
  if (!java) {
    return undefined;
  }
  const start = java[1] ? `package ${java[1].replace(/\//g, '.')};\n\n` : '';
  return `${start}public class ${java[2]} {\n\n}\n`;
}

/** The mistakes in the output of a build, with lines that count from 0. */
function mistakesIn(text) {
  return text.split('\n').flatMap((row) => {
    const match = /^((?:xpages|custom-controls|java|files)\/.*?\.[\w-]+)(?::(\d+))?: (.*)$/.exec(row);
    return match ? [{ file: match[1], line: Math.max(Number(match[2] || 1) - 1, 0), message: match[3].trim() }] : [];
  });
}

module.exports = { isCompiled, mistakesIn, template };

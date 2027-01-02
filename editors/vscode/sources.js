'use strict';
// Files that the build compiles: XPages, custom controls and Java. Does not need VS Code.

/** Whether the element has classes, which are old ones after a change. */
function isCompiled(file) {
  return /^(?:xpages|custom-controls)\/.*\.(?:xsp|xsp-config|properties)$|^java\/.*\.java$|^files\/AppProperties\/xspdesign\.properties$/.test(file);
}

const PAGE = `<?xml version="1.0" encoding="UTF-8"?>
<xp:view xmlns:xp="http://www.ibm.com/xsp/core">
\t
</xp:view>
`;

/** The languages of an application. The first lines are those that have to be changed. */
const LANGUAGES = `# The language of the texts in the pages, and the languages of the files for translations.
xsp.sourceLocale=en
xsp.supportedLocales=de,fr
xsp.localize=1
xsp.localizeComputedFieldInlineText=0
xsp.localizeTranslateHeader=1
xsp.stopemptylocalizefiles=1
`;

/** What a new file without contents gets, or undefined if it stays empty. */
function template(file) {
  if (/^(?:xpages|custom-controls)\/.*\.xsp$/.test(file)) {
    return PAGE;
  }
  if (/^(?:xpages|custom-controls)\/.*\.properties$/.test(file)) {
    return '# The texts of the page in this language. A build adds those that are missing.\n';
  }
  if (file === 'files/AppProperties/xspdesign.properties') {
    return LANGUAGES;
  }
  const java = /^java\/(?:(.*)\/)?([^/]*)\.java$/.exec(file);
  if (!java) {
    return undefined;
  }
  const start = java[1] ? `package ${java[1].replace(/\//g, '.')};\n\n` : '';
  return `${start}public class ${java[2]} {\n\n}\n`;
}

/**
 * Whether a file changes when another gets a new name: itself, the texts of a page in other
 * languages, and pages with the tag of a custom control.
 */
function isRenamedWith(file, renamed, text) {
  const [, kind, name] = /^(xpages|custom-controls)\/(.*)\.xsp$/.exec(renamed.inside) || [];
  if (file.database !== renamed.database || !name) {
    return file.database === renamed.database && file.inside === renamed.inside;
  }
  const own = `${kind}/${name}`;
  const isText = file.inside.startsWith(own) && /^(?:_\w+)?\.(?:properties|xsp|xsp-config)$/.test(file.inside.slice(own.length));
  const isPage = kind === 'custom-controls' && /^(?:xpages|custom-controls)\/.*\.xsp$/.test(file.inside);
  return isText || (isPage && text.includes(`:${name}`));
}

/** The mistakes in the output of a build, with lines that count from 0. */
function mistakesIn(text) {
  return text.split('\n').flatMap((row) => {
    const match = /^((?:xpages|custom-controls|java|files)\/.*?\.[\w-]+)(?::(\d+))?: (.*)$/.exec(row);
    return match ? [{ file: match[1], line: Math.max(Number(match[2] || 1) - 1, 0), message: match[3].trim() }] : [];
  });
}

module.exports = { isCompiled, isRenamedWith, mistakesIn, template };

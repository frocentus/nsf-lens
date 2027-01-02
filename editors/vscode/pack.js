'use strict';
// node pack.js [<file>]
//
// Packs the extension as `.vsix`, a ZIP file that VS Code installs. It needs
// nothing but Node.

const fs = require('fs');
const path = require('path');
const zlib = require('zlib');
const info = require('./package.json');

const FILES = [
  'package.json',
  'README.md',
  'extension.js',
  'completion.js',
  'suggestions.js',
  'problems.js',
  'scripts.js',
  'javascript.js',
  'javascript-words.js',
  'formula-help.js',
  'formula-words.json',
  'design.js',
  'folding.js',
  'jumps.js',
  'navigation.js',
  'server.js',
  'building.js',
  'plugins.js',
  'preview.js',
  'signing.js',
  'java.js',
  'sources.js',
  'java-files.js',
  'lotusscript.json',
  'formula.json',
  'server-javascript.json',
  'syntaxes/lotusscript.json',
  'syntaxes/formula.json',
  'syntaxes/design.json',
  'syntaxes/server-javascript.json',
];

const escape = (text) =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');

const manifest = `<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="${info.name}" Version="${info.version}" Publisher="${info.publisher}"/>
    <DisplayName>${escape(info.displayName)}</DisplayName>
    <Description xml:space="preserve">${escape(info.description)}</Description>
    <Categories>${escape(info.categories.join(','))}</Categories>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="${escape(info.engines.vscode)}"/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="${info.extensionKind.join(',')}"/>
    </Properties>
  </Metadata>
  <Installation><InstallationTarget Id="Microsoft.VisualStudio.Code"/></Installation>
  <Dependencies/>
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/>
  </Assets>
</PackageManifest>
`;

const types = `<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension=".json" ContentType="application/json"/>
  <Default Extension=".js" ContentType="application/javascript"/>
  <Default Extension=".md" ContentType="text/markdown"/>
  <Default Extension=".txt" ContentType="text/plain"/>
  <Default Extension=".vsixmanifest" ContentType="text/xml"/>
</Types>
`;

function crc32(data) {
  let crc = ~0;
  for (const byte of data) {
    crc ^= byte;
    for (let i = 0; i < 8; i++) {
      crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
  }
  return ~crc >>> 0;
}

function zip(files) {
  const parts = [];
  const directory = [];
  let position = 0;
  for (const [name, data] of files) {
    const packed = zlib.deflateRawSync(data);
    const title = Buffer.from(name, 'utf8');
    // Version, flags, method, a fixed time, check value, sizes, length of the name.
    const common = Buffer.alloc(26);
    common.writeUInt16LE(20, 0);
    common.writeUInt16LE(0x800, 2);
    common.writeUInt16LE(8, 4);
    common.writeUInt16LE(0x21, 8);
    common.writeUInt32LE(crc32(data), 10);
    common.writeUInt32LE(packed.length, 14);
    common.writeUInt32LE(data.length, 18);
    common.writeUInt16LE(title.length, 22);
    const place = Buffer.alloc(14);
    place.writeUInt32LE(position, 10);
    parts.push(Buffer.from('PK\x03\x04'), common, title, packed);
    directory.push(Buffer.from('PK\x01\x02\x14\x00'), common, place, title);
    position += 4 + common.length + title.length + packed.length;
  }
  const list = Buffer.concat(directory);
  const end = Buffer.alloc(18);
  end.writeUInt16LE(files.length, 4);
  end.writeUInt16LE(files.length, 6);
  end.writeUInt32LE(list.length, 8);
  end.writeUInt32LE(position, 12);
  return Buffer.concat([...parts, list, Buffer.from('PK\x05\x06'), end]);
}

const output = process.argv[2] || `${info.name}-${info.version}.vsix`;
const read = (name) => [`extension/${name}`, fs.readFileSync(path.join(__dirname, name))];
const files = [
  ['extension.vsixmanifest', Buffer.from(manifest)],
  ['[Content_Types].xml', Buffer.from(types)],
  ...FILES.map(read),
  ['extension/LICENSE.txt', fs.readFileSync(path.join(__dirname, '../../LICENSE-APACHE'))],
];
fs.writeFileSync(output, zip(files));
console.log(`written to ${output}`);

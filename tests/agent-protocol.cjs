'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const Module = require('node:module');
const ts = require('typescript');

const filename = path.resolve(__dirname, '../src/agent-protocol.ts');
const source = fs.readFileSync(filename, 'utf8');
const javascript = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
const loaded = new Module(filename, module);
loaded.filename = filename;
loaded.paths = Module._nodeModulePaths(path.dirname(filename));
loaded._compile(javascript, filename);
const { isSafeAgentPath, parseAgentReply } = loaded.exports;

assert.equal(isSafeAgentPath('src/app.ts'), true);
assert.equal(isSafeAgentPath('@1/src/app.ts'), true);
for (const pathName of ['../outside', 'src/../../outside', '.env.local', 'src/id_rsa', 'CON.txt', 'src\\app.ts', 'C:/outside']) {
  assert.equal(isSafeAgentPath(pathName), false, `unsafe path accepted: ${pathName}`);
}

const readReply = parseAgentReply('Ich prüfe die Datei.\n:::read {"path":"src/app.ts","reason":"Prüfe den Einstieg"}\n:::\n');
assert.equal(readReply.visible, 'Ich prüfe die Datei.');
assert.deepEqual(readReply.actions, [{ type: 'read', path: 'src/app.ts', reason: 'Prüfe den Einstieg' }]);
const action = (kind, data) => parseAgentReply(`:::${kind} ${JSON.stringify(data)}\n:::`);
assert.equal(action('search', { query: 'background', path: 'index.html' }).actions[0].type, 'search');
assert.equal(action('read', { path: 'index.html', reason: 'CSS prüfen', start: 42, end: 45 }).actions[0].start, 42);
assert.equal(action('read', { path: 'index.html', reason: 'CSS prüfen', start: 42, end: 641 }).actions[0].end, 641);
assert.ok(action('read', { path: 'index.html', reason: 'CSS prüfen', start: 42, end: 642 }).errors.length);
assert.equal(action('edit', { path: 'index.html', start: 42, end: 45, find: 'black', replacement: 'blue' }).actions[0].replacement, 'blue');
assert.ok(action('edit', { path: '../index.html', start: 42, end: 45, find: 'black', replacement: 'blue' }).errors.length);

const fenced = parseAgentReply('```text\n:::read {"path":"src/app.ts","reason":"Beispiel"}\n:::\n```');
assert.equal(fenced.actions.length, 0);
assert.match(fenced.visible, /:::read/);

const patchReply = parseAgentReply(':::patch name="src/app.ts"\n--- a/src/app.ts\n+++ b/src/app.ts\n@@ -1 +1 @@\n-old\n+new\n:::');
assert.equal(patchReply.actions[0].type, 'patch');
assert.match(patchReply.actions[0].patch, /\+new/);
assert.equal(patchReply.visible, '');

const fileReply = parseAgentReply(':::file name="src/new.ts"\nexport const answer = 42;\n:::');
assert.deepEqual(fileReply.actions, [{ type: 'file', path: 'src/new.ts', content: 'export const answer = 42;' }]);
for (const header of ['Ich lege die Datei an.:::file name="tool.ps1"', 'Ich lege die Datei an.:::file\nname="tool.ps1"']) {
    const incompleteFile = parseAgentReply(header + '\nWrite-Output "Hallo"');
    assert.equal(incompleteFile.visible, 'Ich lege die Datei an.');
    assert.deepEqual(incompleteFile.actions, []);
    const completedFile = parseAgentReply(header + '\nWrite-Output "Hallo"\n:::');
    assert.equal(completedFile.visible, 'Ich lege die Datei an.');
    assert.deepEqual(completedFile.actions, [{ type: 'file', path: 'tool.ps1', content: 'Write-Output "Hallo"' }]);
}
const inlineExample = 'Beispiel: `:::file name="tool.ps1"`';
assert.equal(parseAgentReply(inlineExample).visible, inlineExample);

const runReply = parseAgentReply(':::run {"program":"git","args":["status","--short"],"reason":"Prüfe Änderungen"}\n:::');
assert.deepEqual(runReply.actions, [{ type: 'run', program: 'git', args: ['status', '--short'], reason: 'Prüfe Änderungen' }]);
for (const invalid of [
  ':::read {"path":"../outside","reason":"Traversal"}\n:::',
  ':::read {"path":".env","reason":"Geheimnis"}\n:::',
  ':::run {"program":"cmd","args":["/c","whoami"],"reason":"Shell"}\n:::',
]) assert.ok(parseAgentReply(invalid).errors.length, `invalid action was accepted: ${invalid}`);

const incomplete = parseAgentReply('Antwort\n:::file name="src/new.ts"\npartial');
assert.equal(incomplete.visible, 'Antwort');
assert.equal(incomplete.actions.length, 0);

const multiple = parseAgentReply(':::read {"path":"src/a.ts","reason":"A"}\n:::\n:::run {"program":"git","args":[],"reason":"Status"}\n:::');
assert.deepEqual(multiple.actions.map(item => item.type), ['read', 'run']);
const readBatch = ':::search {"query":"render"}\n:::\n:::read {"path":"src/a.ts","reason":"A","start":1,"end":120}\n:::';
assert.deepEqual(parseAgentReply(readBatch).actions.map(item => item.type), ['search', 'read']);
const tooMany = parseAgentReply(Array(9).fill(readBatch).join('\n'));
assert.equal(tooMany.actions.length, 16);
assert.match(tooMany.errors.join(' '), /Zu viele Aktionen/);

process.stdout.write('Desktop-Agentenprotokoll: Dateifilter, Marker, Codeblöcke und Validierungsfehler geprüft.\n');

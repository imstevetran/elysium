// The extension's language client against the real `elysium lsp`, with a
// stand-in for the parts of VS Code's API it uses. Run by core/tests/lsp.rs:
//   node test/client.test.js <elysium binary> <a folder to write in>
const Module = require('module');
const path = require('path');
const fs = require('fs');
const assert = require('assert');

const [binary, folder] = process.argv.slice(2);
const listeners = {};
const shown = new Map();
const providers = {};
const vscode = {
  CompletionItem: class { constructor(label, kind) { Object.assign(this, { label, kind }); } },
  CompletionItemKind: { Function: 'Function', Variable: 'Variable', Class: 'Class', Interface: 'Interface', Module: 'Module', Enum: 'Enum', Keyword: 'Keyword', EnumMember: 'EnumMember' },
  Position: class { constructor(line, character) { Object.assign(this, { line, character }); } },
  Location: class { constructor(uri, position) { Object.assign(this, { uri, position }); } },
  Hover: class { constructor(contents) { this.contents = contents; } },
  MarkdownString: class { constructor(value) { this.value = value; } },
  Range: class { constructor(l1, c1, l2, c2) { Object.assign(this, { l1, c1, l2, c2 }); } },
  Diagnostic: class { constructor(range, message) { Object.assign(this, { range, message }); } },
  DiagnosticSeverity: { Error: 0 },
  Uri: { parse: (s) => ({ toString: () => s }) },
  window: { showWarningMessage: (m) => { throw new Error(m); } },
  languages: {
    createDiagnosticCollection: () => ({
      set: (uri, list) => shown.set(uri.toString(), list),
      delete: (uri) => shown.delete(uri.toString()),
      dispose() {},
    }),
    registerCompletionItemProvider: (_, p) => { providers.completion = p; return { dispose() {} }; },
    registerDefinitionProvider: (_, p) => { providers.definition = p; return { dispose() {} }; },
    registerHoverProvider: (_, p) => { providers.hover = p; return { dispose() {} }; },
  },
  workspace: { textDocuments: [] },
};
for (const name of ['onDidOpenTextDocument', 'onDidChangeTextDocument', 'onDidSaveTextDocument', 'onDidCloseTextDocument']) {
  vscode.workspace[name] = (f) => { listeners[name] = f; return { dispose() {} }; };
}
const load = Module._load;
Module._load = function (request, ...rest) {
  return request === 'vscode' ? vscode : load.call(this, request, ...rest);
};

const file = path.join(fs.realpathSync(folder), 'app.ely');
fs.writeFileSync(file, 'func main() {\n    print(1)\n}\n');
// file:///home/x/a.ely, or file:///C:/x/a.ely on Windows.
const plain = file.replace(/^\\\\\?\\/, '');
const uri = 'file://' + (plain.startsWith('/') ? '' : '/') + plain.replace(/\\/g, '/');
let text = 'func main() {\n    let n: Int = 1\n    let s: String = n\n    print(s)\n}\n';
let version = 1;
const doc = { languageId: 'elysium', uri: { scheme: 'file', toString: () => uri }, get version() { return version; }, getText: () => text };

const client = require('../src/lsp-client').start(binary, { subscriptions: [] });
const until = (what, test) => new Promise((done, fail) => {
  const began = Date.now();
  const look = () => (test() ? done() : Date.now() - began > 20000 ? fail(new Error('no ' + what)) : setTimeout(look, 50));
  look();
});

(async () => {
  listeners.onDidOpenTextDocument(doc);
  await until('mark for the mistake', () => (shown.get(uri) || []).length === 1);
  const mark = shown.get(uri)[0];
  assert.strictEqual(mark.range.l1, 2);
  assert.ok(mark.message.includes('String'), mark.message);
  // Typed in the editor (not saved): the mark goes.
  text = 'func main() {\n    let n: Int = 1\n    let s: String = "" + n\n    print(s)\n}\n';
  version = 2;
  listeners.onDidChangeTextDocument({ document: doc });
  await until('marks to clear', () => shown.has(uri) && shown.get(uri).length === 0);
  // Typing `math.` on line 4: the math module's functions.
  text = 'func main() {\n    let n: Int = 1\n    let s: String = "" + n\n    print(s)\n    math.\n}\n';
  version = 3;
  listeners.onDidChangeTextDocument({ document: doc });
  const items = await providers.completion.provideCompletionItems(doc, { line: 4, character: 9 });
  const labels = items.map((i) => i.label);
  assert.ok(labels.includes('sqrt') && labels.includes('abs'), labels.join(' '));
  assert.strictEqual(items.find((i) => i.label === 'sqrt').kind, 'Function');
  // Hovering `main`: its signature; and going to where `main` is.
  const hover = await providers.hover.provideHover(doc, { line: 0, character: 6 });
  assert.ok(hover.contents.value.includes('func main()'), hover.contents.value);
  const where = await providers.definition.provideDefinition(doc, { line: 0, character: 6 });
  assert.strictEqual(where.position.line, 0);
  client.dispose();
  console.log('the client marks problems as they are typed, and completes, hovers and finds names');
  setTimeout(() => process.exit(0), 700);
})().catch((e) => {
  console.error(e.message);
  process.exit(1);
});

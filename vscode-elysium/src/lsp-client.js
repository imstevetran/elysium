/**
 * A small Language Server Protocol client for `elysium lsp`, with no
 * dependencies: it starts the server, sends it each Elysium document as it
 * is in the editor (the whole text, a moment after typing stops), shows the
 * problems the server finds in the Problems panel and under the code, and
 * asks it for completions, definitions and hovers.
 */
const vscode = require('vscode');
const cp = require('child_process');

const WAIT_MS = 250;

/**
 * Start the server for `binary` and keep the editor's Elysium documents in
 * step with it. Returns something to dispose of when the extension stops.
 */
function start(binary, context) {
  const marks = vscode.languages.createDiagnosticCollection('elysium');
  let child;
  try {
    child = cp.spawn(binary, ['lsp'], { stdio: ['pipe', 'pipe', 'ignore'] });
  } catch (e) {
    vscode.window.showWarningMessage(`Elysium: couldn't start the language server (${e.message})`);
    return marks;
  }
  let nextId = 1;
  let ready = false;
  const waiting = [];
  const timers = new Map();
  const answers = new Map();
  // A request and its answer (null if the server is gone).
  const ask = (method, params) =>
    new Promise((done) => {
      if (stopped) return done(null);
      const id = nextId++;
      answers.set(id, done);
      whenReady(() => send({ id, method, params }));
    });
  const versions = new Map();

  const send = (message) => {
    const body = Buffer.from(JSON.stringify(Object.assign({ jsonrpc: '2.0' }, message)), 'utf8');
    child.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
    child.stdin.write(body);
  };
  // Until the server has answered initialize, documents wait.
  const whenReady = (f) => (ready ? f() : waiting.push(f));

  // Messages come as `Content-Length: n` headers, a blank line, n bytes.
  let buffer = Buffer.alloc(0);
  child.stdout.on('data', (data) => {
    buffer = Buffer.concat([buffer, data]);
    for (;;) {
      const end = buffer.indexOf('\r\n\r\n');
      if (end < 0) return;
      const match = /Content-Length:\s*(\d+)/i.exec(buffer.subarray(0, end).toString('ascii'));
      const length = match ? Number(match[1]) : 0;
      if (buffer.length < end + 4 + length) return;
      const message = JSON.parse(buffer.subarray(end + 4, end + 4 + length).toString('utf8'));
      buffer = buffer.subarray(end + 4 + length);
      received(message);
    }
  });

  function received(message) {
    if (message.id !== undefined && answers.has(message.id)) {
      const done = answers.get(message.id);
      answers.delete(message.id);
      done(message.error ? null : message.result);
    } else if (message.id === 1 && message.result) {
      send({ method: 'initialized', params: {} });
      ready = true;
      waiting.splice(0).forEach((f) => f());
    } else if (message.method === 'textDocument/publishDiagnostics') {
      const p = message.params;
      marks.set(
        vscode.Uri.parse(p.uri),
        p.diagnostics.map((d) => {
          const r = d.range;
          const range = new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character);
          const mark = new vscode.Diagnostic(range, d.message, vscode.DiagnosticSeverity.Error);
          mark.source = 'elysium';
          return mark;
        })
      );
    }
  }

  let stopped = false;
  child.on('error', (e) => {
    if (!stopped) vscode.window.showWarningMessage(`Elysium: the language server isn't running (${e.message}). Install Elysium or put it on PATH.`);
    stopped = true;
  });
  child.on('exit', () => {
    stopped = true;
    answers.forEach((done) => done(null));
    answers.clear();
  });

  const isElysium = (doc) => doc.languageId === 'elysium' && doc.uri.scheme === 'file';
  const opened = (doc) => {
    if (!isElysium(doc)) return;
    versions.set(doc.uri.toString(), doc.version);
    whenReady(() => send({ method: 'textDocument/didOpen', params: { textDocument: { uri: doc.uri.toString(), languageId: 'elysium', version: doc.version, text: doc.getText() } } }));
  };
  const changed = (event) => {
    const doc = event.document;
    if (!isElysium(doc)) return;
    const uri = doc.uri.toString();
    clearTimeout(timers.get(uri));
    timers.set(
      uri,
      setTimeout(() => {
        timers.delete(uri);
        whenReady(() => send({ method: 'textDocument/didChange', params: { textDocument: { uri, version: doc.version }, contentChanges: [{ text: doc.getText() }] } }));
      }, WAIT_MS)
    );
  };
  const saved = (doc) => isElysium(doc) && whenReady(() => send({ method: 'textDocument/didSave', params: { textDocument: { uri: doc.uri.toString() } } }));
  const closed = (doc) => {
    if (!isElysium(doc)) return;
    const uri = doc.uri.toString();
    versions.delete(uri);
    marks.delete(doc.uri);
    whenReady(() => send({ method: 'textDocument/didClose', params: { textDocument: { uri } } }));
  };

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument(opened),
    vscode.workspace.onDidChangeTextDocument(changed),
    vscode.workspace.onDidSaveTextDocument(saved),
    vscode.workspace.onDidCloseTextDocument(closed)
  );

  // Where the cursor is, as the server counts (a line, a UTF-16 column).
  const at = (doc, pos) => ({ textDocument: { uri: doc.uri.toString() }, position: { line: pos.line, character: pos.character } });
  const flush = (doc) => {
    // Typing that hasn't been sent yet goes first.
    const uri = doc.uri.toString();
    if (timers.has(uri)) {
      clearTimeout(timers.get(uri));
      timers.delete(uri);
      whenReady(() => send({ method: 'textDocument/didChange', params: { textDocument: { uri, version: doc.version }, contentChanges: [{ text: doc.getText() }] } }));
    }
  };
  const kinds = { 3: 'Function', 6: 'Variable', 7: 'Class', 8: 'Interface', 9: 'Module', 13: 'Enum', 14: 'Keyword', 20: 'EnumMember' };
  const selector = { language: 'elysium', scheme: 'file' };
  context.subscriptions.push(
    vscode.languages.registerCompletionItemProvider(
      selector,
      {
        async provideCompletionItems(doc, pos) {
          flush(doc);
          const result = await ask('textDocument/completion', at(doc, pos));
          return ((result && result.items) || []).map((i) => {
            const item = new vscode.CompletionItem(i.label, vscode.CompletionItemKind[kinds[i.kind]]);
            item.detail = i.detail;
            if (i.documentation) item.documentation = i.documentation;
            return item;
          });
        },
      },
      '.'
    ),
    vscode.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, pos) {
        flush(doc);
        const r = await ask('textDocument/definition', at(doc, pos));
        if (!r) return null;
        const s = r.range.start;
        return new vscode.Location(vscode.Uri.parse(r.uri), new vscode.Position(s.line, s.character));
      },
    }),
    vscode.languages.registerHoverProvider(selector, {
      async provideHover(doc, pos) {
        flush(doc);
        const r = await ask('textDocument/hover', at(doc, pos));
        return r ? new vscode.Hover(new vscode.MarkdownString(r.contents.value)) : null;
      },
    })
  );

  send({ id: nextId++, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities: {} } });
  vscode.workspace.textDocuments.forEach(opened);

  return {
    dispose() {
      marks.dispose();
      if (stopped) return;
      stopped = true;
      try {
        send({ id: nextId++, method: 'shutdown' });
        send({ method: 'exit' });
      } catch (_) {}
      setTimeout(() => child.kill(), 500);
    },
  };
}

module.exports = { start };

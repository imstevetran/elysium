// The playground: every Elysium code block on the site gets a Run button.
// Clicking it turns the block into an editor and runs it right here. The
// compiler runs in the page as WebAssembly (play/compiler/, built from
// core/elysium-web): nothing is sent anywhere.
//
// A program runs in a Web Worker (what it prints is shown; one that runs
// too long is stopped). A page of components, or a game, runs in a
// sandboxed frame with no access to this site. What a program prints is
// shown as text, never as HTML.
(function () {
  'use strict';

  const COMPILER = '/play/compiler/elysium_web.js';
  const LIMIT_MS = 8000;
  let compiler = null;

  function loadCompiler() {
    if (!compiler) {
      compiler = import(COMPILER).then(async (m) => {
        await m.default();
        return m;
      });
      compiler.catch(() => { compiler = null; });
    }
    return compiler;
  }

  // Which blocks are Elysium.
  const SHELL = /^(\$ |npm |npx |cargo |elysium |cd |git |brew |curl |sudo |rustup |flutter |xcrun |adb |ELYSIUM_|export |set |pip |node |python)/;
  function isElysium(code, block) {
    const lang = (block.className + ' ' + (block.parentElement.parentElement?.className || '')).match(/language-([\w-]+)/);
    if (lang) return lang[1] === 'elysium' || lang[1] === 'ely' || lang[1] === 'elyx';
    const text = code.trim();
    if (!text || text.startsWith('{') || text.startsWith('<!') || text.startsWith('[')) return false;
    if (isMarkup(text)) return true;
    const first = text.split('\n').find((l) => l.trim() && !l.trim().startsWith('//')) || '';
    if (SHELL.test(first.trim()) || first.trim().startsWith('#')) return false;
    return /^\s*(func|component|let|var|class|enum|interface|spec|import|struct|actual|expect|\/\/\/)\b/m.test(text);
  }

  // Views on their own (`<Column> ... </Column>`): shown as a component's.
  function isMarkup(text) {
    return /^<[A-Z][\w]*[\s>/]/.test(text.trim()) && !/\bcomponent\s+\w+/.test(text);
  }
  // Wrapped on its own first line, so the lines stay where they are.
  function wrap(code) {
    return isMarkup(code) ? 'component Example { render { ' + code.replace(/^\s+/, '') + '\n} }\n' : code;
  }

  // What running it means.
  function kindOf(code) {
    if (isMarkup(code)) return 'page';
    if (/\bcomponent\s+\w+/.test(code) || /\bgame\.run\s*\(/.test(code)) return 'page';
    if (/\bfunc\s+main\s*\(/.test(code)) return 'program';
    if (/\bspec\s+"/.test(code)) return 'tests';
    return 'program';
  }

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function attach(block) {
    const pre = block.parentElement;
    const original = block.textContent;
    if (pre.classList.contains('no-run') || !isElysium(original, block)) return;
    const run = el('button', 'pg-run', '▶ Run');
    run.type = 'button';
    run.title = 'Edit and run this code here';
    pre.classList.add('pg-runnable');
    pre.appendChild(run);
    run.addEventListener('click', () => open(pre, original));
  }

  function open(pre, original) {
    if (pre.nextElementSibling?.classList.contains('pg')) return;
    const box = el('div', 'pg');
    const editor = el('textarea', 'pg-editor');
    editor.value = original.replace(/\n$/, '');
    editor.spellcheck = false;
    editor.setAttribute('autocapitalize', 'off');
    editor.setAttribute('aria-label', 'Elysium code');
    const bar = el('div', 'pg-bar');
    const runBtn = el('button', 'pg-btn pg-primary', '▶ Run');
    const reset = el('button', 'pg-btn', 'Reset');
    const close = el('button', 'pg-btn', 'Close');
    const status = el('span', 'pg-status', 'Cmd/Ctrl+Enter runs it');
    [runBtn, reset, close].forEach((b) => { b.type = 'button'; });
    bar.append(runBtn, reset, close, status);
    const out = el('div', 'pg-out');
    box.append(editor, bar, out);
    pre.hidden = true;
    pre.after(box);
    fit(editor);

    let stop = null;
    const go = () => {
      if (stop) stop();
      stop = execute(editor.value, out, status);
    };
    editor.addEventListener('input', () => fit(editor));
    editor.addEventListener('keydown', (e) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') { e.preventDefault(); go(); }
      if (e.key === 'Tab' && !e.shiftKey) {
        e.preventDefault();
        const s = editor.selectionStart;
        editor.setRangeText('    ', s, editor.selectionEnd, 'end');
        fit(editor);
      }
    });
    runBtn.addEventListener('click', go);
    reset.addEventListener('click', () => { editor.value = original.replace(/\n$/, ''); fit(editor); out.replaceChildren(); });
    close.addEventListener('click', () => { if (stop) stop(); box.remove(); pre.hidden = false; });
    editor.focus();
    go();
  }

  function fit(editor) {
    editor.style.height = 'auto';
    editor.style.height = Math.min(editor.scrollHeight + 4, 640) + 'px';
  }

  // Compile and run; returns a function that stops it.
  function execute(code, out, status) {
    let stopped = false;
    let stopRun = () => {};
    out.replaceChildren();
    status.textContent = compiler ? 'Compiling…' : 'Loading the compiler (once)…';
    loadCompiler().then((m) => {
      if (stopped) return;
      const kind = kindOf(code);
      const t0 = performance.now();
      const answer = JSON.parse(m.compile(wrap(code), kind));
      if (answer.error) {
        status.textContent = "It doesn't compile";
        const err = el('pre', 'pg-error');
        err.textContent = answer.error + (answer.place ? '\n' + answer.place : '');
        out.append(err);
        return;
      }
      status.textContent = `Compiled in ${Math.round(performance.now() - t0)} ms`;
      stopRun = kind === 'page' ? runPage(answer.js, out, status) : runProgram(answer.js, out, status, kind);
    }).catch((e) => {
      status.textContent = "The compiler couldn't load";
      out.append(el('pre', 'pg-error', String(e && e.message || e)));
    });
    return () => { stopped = true; stopRun(); };
  }

  const WORKER = `
    const lines = [];
    const show = (v) => typeof v === 'string' ? v : (() => { try { return JSON.stringify(v); } catch { return String(v); } })();
    const send = (kind, args) => postMessage({ kind, text: Array.from(args, show).join(' ') });
    console.log = console.info = (...a) => send('out', a);
    console.error = console.warn = (...a) => send('err', a);
    // This worker is the program itself, not one of its background tasks.
    self.elysiumMain = true;
    self.onmessage = (e) => {
      try { (0, eval)(e.data); } catch (x) { send('err', [String(x && x.stack || x)]); }
      setTimeout(() => postMessage({ kind: 'done' }), 50);
    };
    self.onerror = (e) => { send('err', [e.message]); };
    self.onunhandledrejection = (e) => { send('err', [String(e.reason && e.reason.stack || e.reason)]); };
  `;

  function runProgram(js, out, status, kind) {
    const pre = el('pre', 'pg-output');
    out.append(pre);
    const url = URL.createObjectURL(new Blob([WORKER], { type: 'text/javascript' }));
    const worker = new Worker(url);
    URL.revokeObjectURL(url);
    let printed = false;
    let done = false;
    let last = performance.now();
    const line = (text, cls) => {
      pre.append(el('span', cls, text + '\n'));
      printed = true;
      last = performance.now();
    };
    // Past the limit it's stopped: quietly when it had finished and gone
    // quiet (timers left over), with a note when it was still busy.
    const timer = setTimeout(() => {
      worker.terminate();
      if (!done || performance.now() - last < 1000) {
        line(`(stopped: it ran for more than ${LIMIT_MS / 1000} s)`, 'pg-err');
        status.textContent = 'Stopped';
      }
    }, LIMIT_MS);
    worker.onmessage = (e) => {
      const m = e.data || {};
      if (m.kind === 'out') line(String(m.text), '');
      else if (m.kind === 'err') line(String(m.text), 'pg-err');
      else if (m.kind === 'done') {
        done = true;
        if (!printed) {
          const ran = kind === 'tests' || /__ely\.runMain\(/.test(js);
          line(ran ? '(it printed nothing)' : '(it compiles. To run something, add `func main() { ... }`)', 'pg-dim');
        }
        status.textContent += ' · ran';
      }
    };
    worker.postMessage(js);
    return () => { clearTimeout(timer); worker.terminate(); };
  }

  // A page in a sandboxed frame: scripts only, an origin of its own, so it
  // can't reach this site, its storage or its cookies.
  function runPage(js, out, status) {
    const frame = el('iframe', 'pg-frame');
    frame.setAttribute('sandbox', 'allow-scripts');
    frame.setAttribute('title', 'The running page');
    frame.setAttribute('loading', 'lazy');
    const safe = js.replace(/<\/script/gi, '<\\/script');
    const report = `<script>
      const send = (t) => parent.postMessage({ elysiumPlayground: true, text: String(t) }, '*');
      addEventListener('error', (e) => send(e.message));
      addEventListener('unhandledrejection', (e) => send(e.reason && e.reason.message || e.reason));
      console.error = (...a) => send(a.join(' '));
    <\/script>`;
    frame.srcdoc = `<!DOCTYPE html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
      <style>html,body{margin:0;font-family:system-ui,sans-serif}</style>${report}</head>
      <body><div id="app"></div><script type="module">${safe}<\/script></body></html>`;
    const errors = el('pre', 'pg-error');
    errors.hidden = true;
    const listen = (e) => {
      if (e.source !== frame.contentWindow || !e.data || !e.data.elysiumPlayground) return;
      errors.hidden = false;
      errors.textContent += String(e.data.text) + '\n';
    };
    addEventListener('message', listen);
    out.append(frame, errors);
    status.textContent += ' · running below';
    return () => { removeEventListener('message', listen); frame.remove(); };
  }

  document.addEventListener('DOMContentLoaded', () => {
    document.querySelectorAll('pre > code').forEach(attach);
  });
})();

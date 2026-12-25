/**
 * The package registry: search over the EPM registry's index, and each
 * package's own page, read from its tarball in the browser (what it offers,
 * its files and their source).
 */
(function () {
  const CDN = 'https://cdn.jsdelivr.net/gh/imstevetran/epm-registry@main/';
  const RAW = 'https://raw.githubusercontent.com/imstevetran/epm-registry/main/';
  const META_URL = '../data/packages-meta.json';

  const home = document.getElementById('registry-home');
  const page = document.getElementById('registry-package');
  if (!home || !page) return;
  const input = document.getElementById('reg-q');
  const list = document.getElementById('reg-list');
  const chipsEl = document.getElementById('reg-chips');
  const stats = document.getElementById('reg-stats');

  let all = [];
  let filter = 'all';

  const esc = (t) => String(t ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

  async function get(path, type) {
    for (const base of [CDN, RAW]) {
      try {
        const r = await fetch(base + path, { cache: 'no-cache' });
        if (r.ok) return type === 'bytes' ? new Uint8Array(await r.arrayBuffer()) : r.json();
      } catch (_) { /* the other mirror */ }
    }
    throw new Error('the registry could not be reached');
  }

  // ---- The index -------------------------------------------------------

  const HARDWARE = /sensor|display|oled|adc|i2c|spi|temperature|humidity|bluetooth|zigbee|light|pressure|gpio|board/i;
  const AI = /\bai\b|llm|agent|langchain|langgraph|model/i;

  function kindOf(e, pm) {
    if (pm.category) return pm.category === 'iot' ? 'hardware' : pm.category;
    const text = e.name + ' ' + (e.description || '');
    if (HARDWARE.test(text)) return 'hardware';
    if (AI.test(text)) return 'ai';
    return 'other';
  }

  function normalize(registry, meta) {
    const pkgMeta = meta.packages || {};
    return Object.values(registry.packages || {}).map((e) => {
      const pm = pkgMeta[e.name] || {};
      const [org, short] = e.name.startsWith('@') ? e.name.slice(1).split('/') : ['', e.name];
      const ported = e.portedFrom && e.portedFrom.npm ? e.portedFrom : null;
      const versions = (e.versions || []).slice();
      return {
        name: e.name, org, short, ported, versions,
        version: versions[versions.length - 1] || '0.0.0',
        description: e.description || '',
        license: e.license || '',
        repository: (e.repository || '').replace(/^git\+/, '').replace(/\.git$/, ''),
        owner: e.owner || '',
        icon: pm.icon || (ported ? '📦' : kindOf(e, pm) === 'hardware' ? '🔌' : '✨'),
        tags: pm.tags || [],
        kind: kindOf(e, pm),
        doc: pm.docSlug || null,
        // `elysium add` takes an npm port by its npm name.
        add: ported ? ported.npm : e.name,
      };
    });
  }

  const FILTERS = [
    ['all', 'All', () => true],
    ['npm', 'Ported from npm', (p) => !!p.ported],
    ['official', 'Official', (p) => p.org === 'elysium'],
    ['hardware', 'Hardware', (p) => p.kind === 'hardware'],
    ['ai', 'AI', (p) => p.kind === 'ai'],
  ];

  // A package's score for a query: whole words of its name first, then its
  // description and tags; 0 when a word of the query matches nothing.
  function score(p, words) {
    let total = 0;
    const name = p.name.toLowerCase(), short = p.short.toLowerCase();
    const rest = (p.description + ' ' + p.tags.join(' ') + ' ' + (p.ported ? p.ported.npm : '')).toLowerCase();
    for (const w of words) {
      let s = 0;
      if (short === w) s = 100;
      else if (short.startsWith(w)) s = 60;
      else if (name.includes(w)) s = 40;
      else if (rest.includes(w)) s = 10;
      else if (fuzzy(short, w)) s = 5;
      if (!s) return 0;
      total += s;
    }
    return total;
  }
  const fuzzy = (text, w) => { let i = 0; for (const c of text) if (c === w[i]) i++; return w.length > 2 && i === w.length; };

  function mark(text, words) {
    let out = esc(text);
    for (const w of words) {
      if (w.length < 2) continue;
      out = out.replace(new RegExp('(' + w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + ')', 'ig'), '<mark>$1</mark>');
    }
    return out;
  }

  function tagsOf(p) {
    const t = [];
    if (p.ported) t.push('<span class="reg-tag npm">ported from npm</span>');
    if (p.org === 'elysium') t.push('<span class="reg-tag off">official</span>');
    if (p.license) t.push(`<span class="reg-tag">${esc(p.license)}</span>`);
    for (const x of p.tags.slice(0, 3)) t.push(`<span class="reg-tag">${esc(x)}</span>`);
    return t.join('');
  }

  function row(p, words) {
    const name = p.org ? `<span class="org">@${esc(p.org)}/</span>${mark(p.short, words)}` : mark(p.name, words);
    return `<a class="reg-row" href="?name=${encodeURIComponent(p.name)}" data-name="${esc(p.name)}">
      <span class="ic">${esc(p.icon)}</span>
      <span><span class="nm">${name}</span><div class="ds">${mark(p.description, words)}</div><div class="tg">${tagsOf(p)}</div></span>
      <span class="side"><span class="v">${esc(p.version)}</span><br>${p.ported ? 'npm ' + esc(p.ported.version || p.version) : esc(p.owner)}</span>
    </a>`;
  }

  function renderList() {
    const q = input.value.trim().toLowerCase();
    const words = q.split(/\s+/).filter(Boolean);
    const test = FILTERS.find((f) => f[0] === filter)[2];
    let shown = all.filter(test);
    if (words.length) {
      shown = shown.map((p) => [p, score(p, words)]).filter((x) => x[1] > 0).sort((a, b) => b[1] - a[1] || a[0].name.localeCompare(b[0].name)).map((x) => x[0]);
    } else {
      // Official first, then by name.
      shown.sort((a, b) => (b.org === 'elysium') - (a.org === 'elysium') || a.short.localeCompare(b.short));
    }
    chipsEl.innerHTML = FILTERS.map(([id, label, f]) =>
      `<button class="reg-chip${id === filter ? ' on' : ''}" data-filter="${id}">${label}<span class="n">${all.filter(f).length}</span></button>`).join('');
    if (!shown.length) {
      const npm = words.join('-');
      list.innerHTML = `<div class="reg-empty">Nothing here matches <b>${esc(q)}</b> yet.<br><br>
        If it's an npm package, port it now: <code>elysium add ${esc(npm || 'name')}</code>. It runs the package's own tests and offers the port to this registry.</div>`;
      return;
    }
    list.innerHTML = shown.map((p) => row(p, words)).join('');
  }

  // ---- A package's page ------------------------------------------------

  // The files of a .tar.gz, by name (ustar).
  async function untar(bytes) {
    const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
    const data = new Uint8Array(await new Response(stream).arrayBuffer());
    const text = (a, b) => new TextDecoder().decode(data.subarray(a, b)).replace(/\0.*$/s, '');
    const files = [];
    for (let at = 0; at + 512 <= data.length;) {
      const name = text(at, at + 100);
      if (!name) break;
      const size = parseInt(text(at + 124, at + 136).trim() || '0', 8);
      const prefix = text(at + 345, at + 500);
      const type = String.fromCharCode(data[at + 156] || 48);
      if (type === '0' || type === '\0') {
        files.push({ name: (prefix ? prefix + '/' : '') + name.replace(/^\.\//, ''), bytes: data.subarray(at + 512, at + 512 + size) });
      }
      at += 512 + Math.ceil(size / 512) * 512;
    }
    return files;
  }

  // What a module offers: its public functions with their summaries.
  function offers(source) {
    const out = [];
    const lines = source.split('\n');
    let doc = [];
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (/^\/\/\//.test(line)) { doc.push(line.replace(/^\/\/\/\s?/, '').replace(/^Summary:\s*/, '')); continue; }
      const m = /^(?:export\s+)?(func|component|class|enum|interface)\s+(.*?)\s*\{?\s*$/.exec(line);
      if (m && !/^private\b/.test(line)) {
        const sig = m[1] + ' ' + m[2].replace(/\s*\{$/, '');
        if (!/^func\s+_/.test(sig)) out.push({ sig, doc: doc.join(' '), throws: /\bthrows\b/.test(sig) });
      }
      doc = [];
    }
    return out;
  }

  const KEYWORDS = /\b(func|let|var|if|else|for|in|while|return|match|case|import|as|class|enum|interface|component|state|render|spec|it|expect|throws|throw|try|catch|private|true|false|nil|break|continue|needs|when|has)\b/g;
  function highlight(src) {
    const parts = [];
    const re = /(\/\/[^\n]*)|("(?:\\.|[^"\\])*")|(\b\d+(?:\.\d+)?\b)|(\b[A-Z][A-Za-z0-9]*\b)/g;
    let last = 0, m;
    while ((m = re.exec(src))) {
      parts.push(esc(src.slice(last, m.index)).replace(KEYWORDS, '<span class="k">$1</span>'));
      const cls = m[1] ? 'c' : m[2] ? 's' : m[3] ? 'n' : 't';
      parts.push(`<span class="${cls}">${esc(m[0])}</span>`);
      last = re.lastIndex;
    }
    parts.push(esc(src.slice(last)).replace(KEYWORDS, '<span class="k">$1</span>'));
    return parts.join('');
  }

  const size = (n) => (n < 1024 ? n + ' B' : (n / 1024).toFixed(1) + ' KB');

  async function showPackage(name) {
    const p = all.find((x) => x.name === name);
    home.hidden = true;
    page.hidden = false;
    window.scrollTo(0, 0);
    if (!p) {
      page.innerHTML = `<a class="pkg-back" href="./">← All packages</a><div class="reg-empty">There's no package called <b>${esc(name)}</b> in the registry.</div>`;
      return;
    }
    document.title = `${p.name} — Elysium packages`;
    const alias = p.short.replace(/[^A-Za-z0-9_]/g, '_').replace(/_([a-z])/g, (_, c) => c.toUpperCase());
    const importLine = `import "#/${p.ported ? p.short : p.name}" as ${alias}`;
    const title = p.org ? `<span class="org">@${esc(p.org)}/</span>${esc(p.short)}` : esc(p.name);
    const cmd = (c) => `<div class="pkg-cmd"><code>${esc(c)}</code><button data-copy="${esc(c)}">Copy</button></div>`;
    const facts = [
      ['Version', esc(p.version)],
      ['License', esc(p.license || 'not given')],
      p.ported ? ['Ported from', `<a href="https://www.npmjs.com/package/${encodeURIComponent(p.ported.npm)}" target="_blank" rel="noopener">npm: ${esc(p.ported.npm)} ${esc(p.ported.version || '')}</a>`] : null,
      p.repository ? ['Source', `<a href="${esc(p.repository)}" target="_blank" rel="noopener">${esc(p.repository.replace(/^https?:\/\/(www\.)?/, ''))}</a>`] : null,
      p.owner ? ['Published by', esc(p.owner)] : null,
      p.doc ? ['Guide', `<a href="${esc(p.doc)}/">Read the guide</a>`] : null,
    ].filter(Boolean).map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join('');
    page.innerHTML = `
      <a class="pkg-back" href="./">← All packages</a>
      <div class="pkg-head">
        <h1>${title}</h1>
        <p class="ds">${esc(p.description)}</p>
        <div class="tg">${tagsOf(p)}</div>
      </div>
      <div class="pkg-grid">
        <div>
          <div class="pkg-tabs" id="pkg-tabs"></div>
          <div id="pkg-body"><p class="text-dim">Opening the package…</p></div>
        </div>
        <aside class="pkg-side">
          <div class="box"><h4>Add it</h4>${cmd('elysium add ' + p.add)}<h4 style="margin-top:14px">Use it</h4>${cmd(importLine)}</div>
          <div class="box"><h4>About</h4><dl class="pkg-facts">${facts}</dl></div>
          <div class="box"><h4>Runs on</h4><p class="text-dim" style="margin:0;font-size:.88rem;line-height:1.6">${p.kind === 'hardware'
            ? 'Boards: a Raspberry Pi natively, an ESP32 as an Arduino sketch. Without a board, <code>ELYSIUM_GPIO=sim</code> prints what it does to the pins.'
            : 'Native (macOS, Linux, Windows), the web, and iOS and Android through Flutter.'} Its tests passed before it was listed. <code>elysium compat</code> checks it against your project.</p></div>
        </aside>
      </div>`;

    let files;
    try {
      const dir = p.org ? `@${p.org}/` : '';
      files = await untar(await get(`packages/${dir}${p.short}-${p.version}.tar.gz`, 'bytes'));
    } catch (err) {
      document.getElementById('pkg-body').innerHTML = `<p class="text-dim">Its files couldn't be opened here (${esc(err.message)}). <code>elysium add ${esc(p.add)}</code> still works.</p>`;
      return;
    }
    const decode = (f) => new TextDecoder().decode(f.bytes);
    const code = files.filter((f) => /\.elyx?$/.test(f.name) && !/_test\.ely$/.test(f.name));
    const tests = files.filter((f) => /_test\.ely$/.test(f.name));
    const api = code.flatMap((f) => offers(decode(f)).map((o) => ({ ...o, file: f.name })));
    const specs = tests.reduce((n, f) => n + (decode(f).match(/^\s*(?:feat|it)\s+"/gm) || []).length, 0);
    if (specs) {
      document.querySelector('.pkg-head .tg').insertAdjacentHTML('afterbegin', `<span class="reg-tag ok">${specs} test${specs === 1 ? '' : 's'} pass</span>`);
    }
    const readme = files.find((f) => /^readme(\.md)?$/i.test(f.name.split('/').pop()));
    const tabs = [
      ['api', 'What it has', api.length],
      readme ? ['readme', 'Readme', ''] : null,
      ['files', 'Files', files.length],
      ['versions', 'Versions', p.versions.length],
    ].filter(Boolean);
    const tabsEl = document.getElementById('pkg-tabs');
    const body = document.getElementById('pkg-body');
    const show = (id) => {
      tabsEl.innerHTML = tabs.map(([t, label, n]) => `<button class="pkg-tab${t === id ? ' on' : ''}" data-tab="${t}">${label}${n !== '' ? `<span class="n">${n}</span>` : ''}</button>`).join('');
      if (id === 'api') {
        const fn = (o) => `<div class="pkg-fn"><code class="sig">${esc(o.sig)}</code>${o.throws ? '<span class="throws">throws: use it in try/catch</span>' : ''}${o.doc ? `<p>${esc(o.doc)}</p>` : ''}</div>`;
        // An older port lists its helpers too: the functions named after
        // the package come first, the rest folded away.
        const key = p.short.replace(/[^a-z0-9]/gi, '').toLowerCase();
        const main = p.ported ? api.filter((o) => (/^func\s+(\w+)/.exec(o.sig) || [])[1]?.toLowerCase() === key) : [];
        const others = api.filter((o) => !main.includes(o));
        body.innerHTML = !api.length
          ? '<p class="text-dim">Open the Files tab to read its source.</p>'
          : main.length && others.length
            ? main.map(fn).join('') + `<details style="margin-top:14px"><summary class="text-dim" style="cursor:pointer">${others.length} more inside it</summary>${others.map(fn).join('')}</details>`
            : api.map(fn).join('');
      } else if (id === 'readme') {
        body.innerHTML = `<pre class="pkg-src" style="white-space:pre-wrap">${esc(decode(readme))}</pre>`;
      } else if (id === 'files') {
        body.innerHTML = files.map((f, i) => `<div class="pkg-file" data-file="${i}"><span>${esc(f.name)}</span><span>${size(f.bytes.length)}</span></div>`).join('') + '<div id="pkg-src"></div>';
        const open = (i) => {
          body.querySelectorAll('.pkg-file').forEach((el) => el.classList.toggle('on', el.dataset.file === String(i)));
          const f = files[i];
          const src = decode(f);
          document.getElementById('pkg-src').innerHTML = `<pre class="pkg-src"><code>${/\.elyx?$/.test(f.name) ? highlight(src) : esc(src)}</code></pre>`;
        };
        body.querySelectorAll('.pkg-file').forEach((el) => el.addEventListener('click', () => open(Number(el.dataset.file))));
        const first = files.findIndex((f) => code.includes(f));
        if (first >= 0) open(first);
      } else {
        body.innerHTML = p.versions.slice().reverse().map((v, i) => `<div class="pkg-file"><span>${esc(v)}${i === 0 ? ' <span class="reg-tag ok">latest</span>' : ''}</span><span>elysium add ${esc(p.add)}@${esc(v)}</span></div>`).join('');
      }
    };
    tabsEl.addEventListener('click', (e) => { const b = e.target.closest('[data-tab]'); if (b) show(b.dataset.tab); });
    show('api');
  }

  // ---- Routing and events ----------------------------------------------

  function route() {
    const params = new URLSearchParams(location.search);
    const name = params.get('name');
    if (name) {
      showPackage(name);
    } else {
      page.hidden = true;
      home.hidden = false;
      document.title = 'Packages — Elysium';
      input.value = params.get('q') || input.value;
      renderList();
    }
  }

  document.addEventListener('click', (e) => {
    const copy = e.target.closest('[data-copy]');
    if (copy) {
      navigator.clipboard.writeText(copy.dataset.copy).then(() => {
        copy.textContent = 'Copied';
        setTimeout(() => (copy.textContent = 'Copy'), 1200);
      });
      return;
    }
    const chip = e.target.closest('[data-filter]');
    if (chip) { filter = chip.dataset.filter; renderList(); return; }
    const link = e.target.closest('a.reg-row, a.pkg-back');
    if (link && !e.metaKey && !e.ctrlKey && !e.shiftKey) {
      e.preventDefault();
      history.pushState(null, '', link.getAttribute('href'));
      route();
    }
  });
  window.addEventListener('popstate', route);
  let typing;
  input.addEventListener('input', () => {
    renderList();
    clearTimeout(typing);
    typing = setTimeout(() => {
      const q = input.value.trim();
      history.replaceState(null, '', q ? '?q=' + encodeURIComponent(q) : './');
    }, 300);
  });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { const first = list.querySelector('a.reg-row'); if (first) first.click(); }
    if (e.key === 'ArrowDown') { const first = list.querySelector('a.reg-row'); if (first) { e.preventDefault(); first.focus(); } }
  });
  list.addEventListener('keydown', (e) => {
    const rows = [...list.querySelectorAll('a.reg-row')];
    const i = rows.indexOf(document.activeElement);
    if (e.key === 'ArrowDown' && i >= 0 && i < rows.length - 1) { e.preventDefault(); rows[i + 1].focus(); }
    if (e.key === 'ArrowUp' && i >= 0) { e.preventDefault(); (i === 0 ? input : rows[i - 1]).focus(); }
  });
  document.addEventListener('keydown', (e) => {
    if (e.key === '/' && document.activeElement !== input && !/INPUT|TEXTAREA/.test(document.activeElement.tagName)) {
      e.preventDefault();
      if (home.hidden) { history.pushState(null, '', './'); route(); }
      input.focus();
    }
  });

  async function load() {
    try {
      const [registry, meta] = await Promise.all([
        get('registry.json'),
        fetch(META_URL, { cache: 'no-cache' }).then((r) => (r.ok ? r.json() : {})).catch(() => ({})),
      ]);
      all = normalize(registry, meta);
      const npm = all.filter((p) => p.ported).length;
      stats.innerHTML = `<b>${all.length}</b> packages · <b>${npm}</b> ported from npm · every one tested before it's listed`;
      route();
    } catch (err) {
      stats.textContent = `The registry couldn't be loaded: ${err.message}.`;
    }
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', load);
  else load();
})();

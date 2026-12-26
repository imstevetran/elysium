// ==== Elysium UI runtime for the browser (Phase 9) ====
// Components draw into the real DOM. Each change re-renders from the root
// and patches what differs, keeping a component's state, and an input's
// focus and caret, across renders. Time travel works as in the Flutter
// runtime: every change is recorded with the state before and after it.
const __ui = (() => {
  class Component {
    constructor(props) { this.props = props; }
    $state() { return {}; }
    $restore(_) {}
  }

  const view = (name, a, values, children, on, key) => ({ t: "el", name, a, values, children, on, key });
  const comp = (cls, props, key) => ({ t: "comp", cls, props, key });

  // ---------- drawing ----------
  const named = {
    red: "#e53935", green: "#43a047", blue: "#1e88e5", black: "#000", white: "#fff", grey: "#9e9e9e",
    gray: "#9e9e9e", orange: "#fb8c00", yellow: "#fdd835", purple: "#8e24aa", pink: "#d81b60",
    teal: "#00897b", transparent: "transparent",
  };
  // `theme { primary: "#1F3A5F" }`: its roles, each a CSS variable, so a
  // colour can be given by role (`background="primary"`) and dark mode
  // follows the system.
  const roles = new Set();
  const roleVar = (name) => "--ely-" + name.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
  // A Button's variant the theme doesn't name still has its colour.
  const variantColours = { danger: "#b42318", success: "#15803d", warning: "#b45309" };
  // `"surface/50"`: a colour or role at 50% opacity.
  const color = (v) => {
    if (typeof v !== "string") return null;
    const slash = v.lastIndexOf("/");
    if (slash > 0) {
      const pct = parseFloat(v.slice(slash + 1));
      const base = color(v.slice(0, slash).trim());
      if (!Number.isNaN(pct) && base) return "color-mix(in srgb, " + base + " " + Math.min(Math.max(pct, 0), 100) + "%, transparent)";
    }
    return roles.has(v) ? "var(" + roleVar(v) + ")" : named[v.toLowerCase()] || v;
  };
  // font="heading" or "body": the theme's fonts; any other name is a family.
  const fontCss = (f) => {
    if (typeof f !== "string" || f === "") return "";
    if (f === "heading") return "var(--ely-heading-font, var(--ely-font, inherit))";
    if (f === "body") return "var(--ely-font, inherit)";
    return family(f) + ", var(--ely-font, system-ui, sans-serif)";
  };
  // A family's name in CSS: quoted, except the generic ones (serif, system-ui...).
  const generic = new Set(["serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui", "ui-serif", "ui-sans-serif", "ui-monospace", "ui-rounded", "math", "emoji"]);
  function family(f) {
    const s = String(f).trim();
    if (generic.has(s)) return s;
    // "assets/fonts/Geist.ttf": a font file the page carries, named by its file name.
    if (/\.(ttf|otf|woff2?)$/i.test(s)) {
      const name = s.split("/").pop().replace(/\.[^.]+$/, "");
      // (A family the page's first draw already declares is loading with the page.)
      const declared = typeof document !== "undefined" && document.fonts && typeof document.fonts[Symbol.iterator] === "function" && [...document.fonts].some((f) => f.family.replace(/^"|"$/g, "") === name);
      if (!fontFiles.has(s) && !declared && typeof FontFace === "function" && typeof document !== "undefined" && typeof fetch === "function") {
        // A variable font (one file for every weight) is loaded for the
        // whole range, so weight={650} draws at 650; a font of one weight
        // is made bolder by the browser.
        fetch(__ely.assetUrl(s))
          .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(r.status)))
          .then((bytes) => {
            const face = new FontFace(name, bytes, variable(new DataView(bytes)) ? { weight: "1 1000" } : {});
            document.fonts.add(face);
            return face.load();
          })
          .catch((e) => console.warn("the font " + s + " could not load: " + e));
      }
      fontFiles.add(s);
      return JSON.stringify(name);
    }
    return JSON.stringify(s);
  }
  const fontFiles = new Set();
  // Whether a font file has an `fvar` table (it's variable): TrueType and
  // OpenType, WOFF, and WOFF2's packed table list (fvar is its tag 47).
  function variable(d) {
    try {
      const sig = d.getUint32(0);
      if (sig === 0x774f4632) {
        const n = d.getUint16(12);
        let at = 48;
        const base128 = () => { let v = 0; for (let i = 0; i < 5; i++) { const b = d.getUint8(at++); v = v * 128 + (b & 127); if (!(b & 128)) break; } return v; };
        for (let i = 0; i < n; i++) {
          const flags = d.getUint8(at++);
          const tag = flags & 63;
          let name = tag;
          if (tag === 63) { name = d.getUint32(at); at += 4; }
          if (tag === 47 || name === 0x66766172) return true;
          base128();
          const version = (flags >> 6) & 3;
          // glyf and loca (tags 10, 11) carry a second length unless left
          // as they are (3); every other table only when transformed.
          const transformed = tag === 10 || tag === 11 ? version !== 3 : version !== 0;
          if (transformed) base128();
        }
        return false;
      }
      const woff = sig === 0x774f4646;
      const n = d.getUint16(woff ? 12 : 4);
      const size = woff ? 20 : 16;
      for (let i = 0, at = woff ? 44 : 12; i < n; i++, at += size) if (d.getUint32(at) === 0x66766172) return true;
    } catch (e) {}
    return false;
  }
  function theme(light, dark) {
    const block = (t) => {
      if (!t || typeof t !== "object") return "";
      let out = "";
      for (const [k, v] of Object.entries(t)) {
        if (k === "font") out += "--ely-font: " + family(v) + ", system-ui, -apple-system, \"Segoe UI\", sans-serif;";
        else if (k === "headingFont") out += "--ely-heading-font: " + family(v) + ", var(--ely-font, system-ui, -apple-system, \"Segoe UI\", sans-serif);";
        else if (k === "radius") out += "--ely-radius: " + (typeof v === "number" ? v + "px" : String(v)) + ";";
        else if (k === "focusWidth") out += "--ely-focus-width: " + (typeof v === "number" ? v + "px" : String(v)) + ";";
        else if (typeof v === "string") { roles.add(k); out += roleVar(k) + ": " + (named[v.toLowerCase()] || v) + ";"; }
      }
      return out;
    };
    let css = ":root {" + block(light) + "}";
    if (dark) css += "@media (prefers-color-scheme: dark) { :root {" + block(dark) + "} }";
    let el = document.getElementById("ely-theme");
    if (!el) { el = document.createElement("style"); el.id = "ely-theme"; document.head.appendChild(el); }
    el.textContent = css;
    // A <Game> in the page draws with the same roles.
    if (__ely.game && __ely.game.theme) __ely.game.theme(light, dark);
  }
  const px = (v) => (typeof v === "number" ? v + "px" : null);
  const text = (v) => (typeof v === "string" ? v : __ely.show(v));
  const first = (v) => (v.values.length ? v.values[0] : null);
  const CONTAINERS = new Set(["Column", "Row", "Grid", "Stack", "ScrollView", "ListView", "Card", "Screen", "Sheet"]);
  const WIDE = new Set(["TextField", "Checkbox", "Switch", "Slider"]);
  const TAG = {
    Text: "p", Button: "button", TextField: "input", Checkbox: "label", Switch: "label", Slider: "input",
    Image: "img", Spacer: "div", Column: "div", Row: "div", Grid: "div", Stack: "div", ScrollView: "div", ListView: "div",
    Card: "div", Screen: "div", Game: "canvas", Link: "a", Span: "span",
  };

  // A record of what is on screen: its vnode, DOM node, children, and the
  // component instance for a component.
  function create(v) {
    if (v.t === "comp") {
      // A component in its own file: an empty place until the file is in.
      if (v.cls.lazy && !v.cls.cls) {
        v.cls.load();
        const dom = document.createElement("div");
        dom.className = "ely-loading";
        return { v, inst: null, kid: null, dom };
      }
      const inst = new (v.cls.lazy ? v.cls.cls : v.cls)(v.props);
      const rec = { v, inst, kid: null, dom: null };
      rec.kid = create(inst.render());
      rec.dom = rec.kid.dom;
      return rec;
    }
    // heading={1..6}: an <h1>..<h6>, for screen readers and the page's outline.
    const level = headingOf(v);
    // A Button or Card that's a heading is the button, in a heading of its own.
    const held = level && v.name !== "Text";
    // A Form is a real <form> (a Column of fields): the browser sees it sent.
    const tag = level && !held ? "h" + level : v.name === "Column" && v.a && v.a.form === true ? "form" : v.name === "Text" && v.a && v.a.labels === true ? "label" : TAG[v.name] || "div";
    // An Svg is an <svg> holding one <path>.
    const dom = v.name === "Svg" ? document.createElementNS(SVG, "svg") : document.createElement(tag);
    if (v.name === "Svg") dom.appendChild(document.createElementNS(SVG, "path"));
    dom.setAttribute("class", "ely-" + v.name.toLowerCase());
    // A field's label: a click on it goes to the field beside it.
    if (tag === "label") dom.addEventListener("click", () => { const f = dom.parentElement && dom.parentElement.querySelector("input"); if (f) f.focus(); });
    // (The page doesn't check the fields itself: the form module does.)
    if (tag === "form") dom.noValidate = true;
    let rec = { v, dom, kids: [] };
    if (held) {
      const outer = document.createElement("h" + level);
      outer.className = "ely-heading-holds";
      outer.appendChild(dom);
      rec = { v, dom: outer, el: dom, kids: [] };
    }
    listen(rec);
    // onAppear: once, after the draw that first shows it.
    if (v.on && typeof v.on.onAppear === "function") queueMicrotask(() => rec.v.on.onAppear && rec.v.on.onAppear());
    // onLayout: its size after layout ({width, height}), each time it changes.
    if (v.on && typeof v.on.onLayout === "function" && typeof ResizeObserver === "function") {
      let last = "";
      new ResizeObserver(() => {
        const r = (rec.el || rec.dom).getBoundingClientRect();
        const size = { width: Math.round(r.width * 2) / 2, height: Math.round(r.height * 2) / 2 };
        const k = size.width + "x" + size.height;
        if (k === last || !rec.v.on.onLayout) return;
        last = k;
        rec.v.on.onLayout(size);
      }).observe(rec.el || rec.dom);
    }
    if (v.name === "Checkbox" || v.name === "Switch") {
      const box = document.createElement("input");
      box.type = "checkbox";
      if (v.name === "Switch") box.setAttribute("role", "switch");
      box.addEventListener("change", () => fire(rec, "onChange", box.checked));
      dom.append(box, document.createElement("span"));
    } else if (v.name === "Screen") {
      const h = document.createElement("h1");
      const main = document.createElement("div");
      main.className = "ely-screen-body";
      dom.append(h, main);
    } else if (v.name === "Sheet") {
      sheet(rec);
    }
    update(rec, v);
    // How it comes in (transition="fade" | "slide" | "scale").
    const how = v.a.transition;
    if (how === "fade" || how === "slide" || how === "scale") dom.classList.add("ely-in-" + how);
    return rec;
  }

  // A view's cursor attribute as CSS: a name as it is, a picture (with its
  // hot spot after it, "hand.png 4 2") from the page's folder.
  function cursorCss(c) {
    if (c === undefined || c === null || c === "") return "";
    const [name, x, y] = String(c).trim().split(/\s+/);
    return name.includes(".") ? `url("${__ely.assetUrl(name)}") ${Number(x) || 0} ${Number(y) || 0}, auto` : name;
  }

  // border="1 #e4e4e7": its width, then its colour (a colour alone: 1 wide).
  function borderCss(b) {
    if (typeof b !== "string" || b.trim() === "") return "";
    const parts = b.trim().split(/\s+/);
    const w = Number(parts[0]);
    return Number.isFinite(w) ? `${w}px solid ${color(parts[1] || "#000")}` : `1px solid ${color(parts[0])}`;
  }
  // shadow={n}: how high it floats, 0 to 4; or shadow="0 8 24 #1c191722":
  // its offset across and down, its blur, then its colour.
  // lines={1}: on one line, never wrapped; lines={n}: at most n lines; the
  // rest ends in "…".
  function linesCss(s, n) {
    const k = typeof n === "number" && n >= 1 ? Math.floor(n) : 0;
    s.whiteSpace = k === 1 ? "nowrap" : "";
    s.textOverflow = k ? "ellipsis" : "";
    s.overflow = k ? "hidden" : s.overflow;
    s.display = k > 1 ? "-webkit-box" : "";
    s.webkitBoxOrient = k > 1 ? "vertical" : "";
    s.webkitLineClamp = k > 1 ? String(k) : "";
    s.minWidth = k ? "0" : s.minWidth;
  }
  function shadowCss(n) {
    // shadow={0} or "none": no shadow, a Card's default one too.
    if (n === 0 || n === "none") return "none";
    // Several, separated by commas (a contact shadow under a wide one); each
    // across, down, blur, spread, colour, and `inset` for one inside it.
    if (typeof n === "string") {
      return args(n).map(shadowParts).filter(Boolean).map((sh) => `${sh.inset ? "inset " : ""}${sh.x}px ${sh.y}px ${sh.blur}px ${sh.spread}px ${color(sh.color)}`).join(", ");
    }
    const k = Math.min(4, Math.max(0, Number(n) || 0));
    return k > 0 ? `0 ${k}px ${k * 3}px rgba(0, 0, 0, ${0.08 + k * 0.03})` : "";
  }
  function shadowParts(t) {
    let parts = t.trim().split(/\s+/);
    const inset = parts.includes("inset");
    parts = parts.filter((p) => p !== "inset");
    const nums = [];
    while (parts.length && Number.isFinite(Number(parts[0]))) nums.push(Number(parts.shift()));
    if (!nums.length) return null;
    const [x, y, blur, spread] = nums.length === 1 ? [0, 0, nums[0], 0] : nums.length === 2 ? [0, nums[0], nums[1], 0] : [nums[0], nums[1], nums[2], nums[3] || 0];
    return { x, y, blur, spread, inset, color: parts.join(" ") || "rgba(0, 0, 0, .2)" };
  }
  // A call's arguments, split at the commas outside brackets.
  function args(t) {
    const out = [];
    let depth = 0, cur = "";
    for (const ch of t) {
      if (ch === "(") depth++;
      if (ch === ")") depth--;
      if (ch === "," && depth === 0) { out.push(cur.trim()); cur = ""; } else cur += ch;
    }
    if (cur.trim()) out.push(cur.trim());
    return out;
  }
  // background: a colour or role; "gradient(180, #f6f1e7, #efe7d6)" (its
  // angle, 180 going down, then its colours); or "dots(#d6cfc0, 16, 1.5)",
  // a grid of dots (their colour, how far apart, how big; a colour under them last).
  function backgroundCss(v) {
    if (typeof v !== "string") return "";
    const m = /^(gradient|dots)\((.*)\)$/.exec(v.trim());
    if (!m) return color(v) || "";
    const xs = args(m[2]);
    if (m[1] === "gradient") {
      const angle = Number(xs[0]);
      const stops = (Number.isFinite(angle) ? xs.slice(1) : xs).map(color);
      return `linear-gradient(${Number.isFinite(angle) ? angle : 180}deg, ${stops.join(", ")})`;
    }
    const gap = Number(xs[1]) || 16, size = Number(xs[2]) || 1;
    const dots = `radial-gradient(circle, ${color(xs[0])} ${size}px, transparent ${size + 0.5}px) 0 0 / ${gap}px ${gap}px`;
    return xs[3] ? `${dots}, ${color(xs[3])}` : dots;
  }

  function fire(rec, event, value) {
    const on = rec.v.on;
    if (on["$bind"]) on["$bind"](value);
    if (on[event]) on[event](value);
  }

  // DOM listeners are added once and call the newest handlers.
  function listen(rec) {
    const d = rec.el || rec.dom;
    // A Form (a <form>): sent once, by its submit event, whether by Enter in
    // a field or by its submit button.
    if (d.tagName === "FORM") d.addEventListener("submit", (e) => { e.preventDefault(); if (rec.v.on.onSubmit) rec.v.on.onSubmit(); });
    switch (rec.v.name) {
      case "Button":
      case "Card":
        // (A form's submit button sends the form through its submit event.)
        d.addEventListener("click", (e) => {
          // A control in a card (a checkbox, a button, a field, a link) answers its own click, not the card.
          if (rec.v.name === "Card" && e.target !== d && e.target.closest("button, a, input, select, textarea, label, .ely-clickable") !== d) return;
          if (rec.v.on.onClick && !(d.type === "submit" && d.form)) rec.v.on.onClick();
        });
        // A card that answers a click is a button for the keyboard too.
        if (rec.v.name === "Card") {
          d.addEventListener("keydown", (e) => {
            if ((e.key === "Enter" || e.key === " ") && rec.v.on.onClick && e.target === d) {
              e.preventDefault();
              rec.v.on.onClick();
            }
          });
        }
        break;
      // A link to a screen goes there here; a web address, or a click that
      // asks for a new tab, is the browser's.
      case "Link":
        d.addEventListener("click", (e) => {
          if (external(rec.v.a.to) || e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
          e.preventDefault();
          if (rec.v.on.onClick) rec.v.on.onClick();
        });
        break;
      case "TextField":
        d.type = "text";
        d.addEventListener("input", () => fire(rec, "onChange", d.value));
        d.addEventListener("keydown", (e) => {
          // In a Form, Enter sends the form (the browser does, through its
          // submit button; without one, here).
          if (e.key === "Enter" && d.form) { if (!d.form.querySelector('button[type="submit"]')) { e.preventDefault(); d.form.requestSubmit(); } }
          else if (e.key === "Enter" && rec.v.on.onSubmit) rec.v.on.onSubmit(d.value);
        });
        break;
      case "Game":
        // A game in this box: its frame function runs each frame (the newest one).
        __ely.game._embed(d, (dt) => rec.v.on.onFrame && rec.v.on.onFrame(dt));
        break;
      case "Slider":
        d.type = "range";
        d.step = "any";
        d.addEventListener("input", () => fire(rec, "onChange", Number(d.value)));
        break;
    }
  }

  // align and justify, as flexbox says them.
  const ALIGN = { start: "flex-start", center: "center", end: "flex-end", stretch: "stretch" };
  const JUSTIFY = { start: "flex-start", center: "center", end: "flex-end", between: "space-between", around: "space-around", evenly: "space-evenly" };

  function update(rec, v) {
    rec.v = v;
    const d = rec.el || rec.dom, a = v.a;
    const s = d.style;
    s.color = color(a.color) || "";
    s.background = backgroundCss(a.background);
    // opacity, and the colours under the mouse and while pressed.
    s.opacity = typeof a.opacity === "number" ? String(Math.min(1, Math.max(0, a.opacity))) : "";
    const hover = [["hoverBackground", "--ely-hover-bg", backgroundCss], ["hoverColor", "--ely-hover-fg", color], ["pressedBackground", "--ely-press-bg", backgroundCss]];
    for (const [k, name, css] of hover) {
      const has = typeof a[k] === "string";
      if (has) s.setProperty(name, css(a[k])); else s.removeProperty(name);
      d.classList.toggle("ely-" + name.slice(6), has);
    }
    // padding={12}, or by side as in CSS: "12 20", "12 20 8", "12 20 8 4".
    s.padding = typeof a.padding === "string" ? a.padding.trim().split(/\s+/).slice(0, 4).map((n) => px(Number(n.replace(/px$/, "")))).join(" ") : px(a.padding) || "";
    s.width = px(a.width) || "";
    s.height = px(a.height) || "";
    s.cursor = cursorCss(a.cursor);
    // What a screen reader says: description="Close" (an icon-only button),
    // and the state of a toggle (pressed) or of something that opens (expanded).
    aria(d, "aria-label", typeof a.description === "string" ? a.description : null);
    aria(d, "aria-pressed", typeof a.pressed === "boolean" ? String(a.pressed) : null);
    aria(d, "aria-expanded", typeof a.expanded === "boolean" ? String(a.expanded) : null);
    s.borderRadius = px(a.radius) || "";
    // Rounded corners clip what's inside (a picture, a <Game>), as a phone's do.
    const clips = a.radius != null && a.radius !== 0;
    s.overflow = clips ? "hidden" : "";
    d.classList.toggle("ely-clips", clips);
    // focusRing="3 #2e7d32": the ring the keyboard's focus draws (width,
    // then colour); "none" draws none.
    const ring = typeof a.focusRing === "string" ? a.focusRing.trim() : "";
    const ringParts = ring.split(/\s+/), ringW = Number(ringParts[0]);
    s.setProperty("--ely-focus-width", ring && ring !== "none" && Number.isFinite(ringW) ? ringW + "px" : ring === "none" ? "0px" : "");
    const ringC = Number.isFinite(ringW) ? ringParts[1] : ringParts[0];
    if (ring && ring !== "none" && ringC) s.setProperty("--ely-focus", color(ringC)); else s.removeProperty("--ely-focus");
    if (!ring) s.removeProperty("--ely-focus-width");
    s.border = borderCss(a.border);
    s.boxShadow = shadowCss(a.shadow);
    // animate={true}: its size, padding and colours glide when they change.
    s.transition = a.animate === true ? "all .25s cubic-bezier(.33, 1, .68, 1)" : "";
    // grow: its share of the room its Row or Column leaves over.
    const grow = typeof a.grow === "number" && a.grow > 0;
    s.flex = grow ? a.grow + " 1 0" : "";
    s.minWidth = px(a.minWidth) || (grow ? "0" : "");
    s.maxWidth = px(a.maxWidth) || "";
    s.minHeight = px(a.minHeight) || "";
    // anchor="pricing": the place nav.go("/#pricing") scrolls to.
    if (d.setAttribute) aria(d, "data-ely-anchor", a.anchor == null ? null : String(a.anchor));
    s.maxHeight = px(a.maxHeight) || "";
    // top, left, right, bottom: pinned to the edges of its Stack.
    const pinned = ["top", "left", "right", "bottom"].some((k) => typeof a[k] === "number");
    d.classList.toggle("ely-pinned", pinned);
    // Pinned to two opposite edges: it spans between them (a canvas
    // otherwise keeps its own size).
    if (d.tagName === "CANVAS" && pinned) {
      if (typeof a.left === "number" && typeof a.right === "number" && a.width == null) s.width = "calc(100% - " + (a.left + a.right) + "px)";
      if (typeof a.top === "number" && typeof a.bottom === "number" && a.height == null) { s.height = "calc(100% - " + (a.top + a.bottom) + "px)"; s.minHeight = "0"; }
    }
    for (const k of ["top", "left", "right", "bottom"]) s[k] = pinned ? px(a[k]) || "" : "";
    const gap = px(a.spacing) || "";
    switch (v.name) {
      case "Svg":
        drawSvg(d, a, s);
        break;
      case "Link": {
        // Its text, or the views it holds (a picture, a pill: not underlined).
        if (!v.children.length) set(d, "textContent", v.values.map(text).join(""));
        d.classList.toggle("ely-link-views", v.children.length > 0);
        const to = typeof a.to === "string" ? a.to : "";
        // "#plans": a section of this screen.
        const href = external(to) ? to : __ely.nav._href(to);
        if (d.getAttribute("href") !== href) d.setAttribute("href", href);
        if (external(to)) { d.target = "_blank"; d.rel = "noopener"; } else { d.removeAttribute("target"); d.removeAttribute("rel"); }
        s.fontSize = px(a.size) || "";
        s.fontWeight = typeof a.weight === "number" ? String(Math.round(a.weight)) : a.bold === true ? "bold" : "";
        s.fontFamily = fontCss(a.font);
        s.letterSpacing = px(a.letterSpacing) || "";
        s.textDecoration = a.underline === false ? "none" : a.underline === true ? "underline" : "";
        break;
      }
      case "Span":
        set(d, "textContent", v.values.map(text).join(""));
        s.fontSize = px(a.size) || "";
        s.fontWeight = typeof a.weight === "number" ? String(Math.round(a.weight)) : a.bold === true ? "bold" : "";
        s.fontFamily = fontCss(a.font);
        s.fontStyle = a.italic === true ? "italic" : "";
        s.textDecoration = a.underline === true ? "underline" : "";
        // wrap={false}: kept on one line.
        s.whiteSpace = a.wrap === false ? "nowrap" : "";
        break;
      case "Text":
        // Its text, or the Spans it holds (one paragraph).
        if (!v.children.length) set(d, "textContent", v.values.map(text).join(""));
        s.fontSize = px(a.size) || "";
        s.fontWeight = typeof a.weight === "number" ? String(Math.round(a.weight)) : a.bold === true ? "bold" : "";
        s.fontFamily = fontCss(a.font);
        s.letterSpacing = px(a.letterSpacing) || "";
        s.lineHeight = typeof a.lineHeight === "number" ? String(a.lineHeight) : "";
        s.textAlign = a.align === "center" || a.align === "end" || a.align === "start" ? a.align : "";
        s.fontVariantNumeric = a.tabular === true ? "tabular-nums" : "";
        linesCss(s, a.lines);
        break;
      case "Button":
        // Its label, or the views it holds (an icon and a label).
        if (!v.children.length) set(d, "textContent", text(a.label ?? first(v) ?? ""));
        // The views it holds are laid out as in a Row: text from the start.
        d.classList.toggle("ely-button-views", v.children.length > 0);
        if (!v.children.length) linesCss(s, a.lines);
        typeCss(s, a);
        // variant="danger": the theme's role for its colour (white text on it,
        // or the theme's `onDanger`).
        if (typeof a.variant === "string" && a.background == null) {
          s.background = "var(" + roleVar(a.variant) + ", " + (variantColours[a.variant] ?? "var(--ely-primary)") + ")";
          if (a.color == null) s.color = "var(" + roleVar("on-" + a.variant) + ", #fff)";
        }
        d.disabled = a.enabled === false || !v.on.onClick;
        // submit: a form's submit button (Enter in its fields presses it).
        d.type = a.submit === true ? "submit" : "button";
        break;
      case "Sheet":
        // The app holds whether it's open (open={...}), or it does.
        if (typeof a.open === "boolean") d._open = a.open;
        else if (d._open === undefined) d._open = false;
        d._peek = typeof a.peek === "number" ? a.peek : 96;
        d._height = typeof a.height === "number" ? a.height : null;
        if (!d._dragging) sheetAt(d, d._open);
        // description names its handle; radius rounds its top corners only;
        // handleColor colours the handle.
        d.firstChild.setAttribute("aria-label", typeof a.description === "string" ? a.description : "Sheet");
        d.removeAttribute("aria-label");
        s.borderRadius = typeof a.radius === "number" ? a.radius + "px " + a.radius + "px 0 0" : "";
        if (typeof a.handleColor === "string") { d.firstChild.style.setProperty("--ely-handle", color(a.handleColor)); d.firstChild.style.setProperty("--ely-handle-opacity", "1"); }
        else { d.firstChild.style.removeProperty("--ely-handle"); d.firstChild.style.removeProperty("--ely-handle-opacity"); }
        // handleSize="40 5": the handle's width and height; spacing: between its views.
        {
          const hs = typeof a.handleSize === "string" ? a.handleSize.trim().split(/\s+/).map(Number) : [];
          if (hs.length === 2 && hs.every(Number.isFinite)) { d.firstChild.style.setProperty("--ely-handle-w", hs[0] + "px"); d.firstChild.style.setProperty("--ely-handle-h", hs[1] + "px"); }
          else { d.firstChild.style.removeProperty("--ely-handle-w"); d.firstChild.style.removeProperty("--ely-handle-h"); }
          d.lastChild.style.gap = typeof a.spacing === "number" ? a.spacing + "px" : "";
        }
        break;
      case "Card":
        // A card that answers a click shows the pointer and lightens under it.
        d.classList.toggle("ely-clickable", typeof v.on.onClick === "function");
        // ...and a button for the keyboard and screen readers.
        if (typeof v.on.onClick === "function") {
          if (d.getAttribute("role") !== "button") { d.setAttribute("role", "button"); d.tabIndex = 0; }
        } else if (d.hasAttribute("role")) {
          d.removeAttribute("role");
          d.removeAttribute("tabindex");
        }
        break;
      case "TextField":
        set(d, "value", String(a.value ?? ""));
        d.placeholder = a.placeholder ?? "";
        typeCss(s, a);
        if (INPUT_MODE[a.keyboard]) d.inputMode = INPUT_MODE[a.keyboard]; else d.removeAttribute("inputmode");
        // maxLength: the most characters it takes; autocomplete: what the
        // browser may fill in ("postal-code", "email", "name", "tel", "one-time-code").
        if (typeof a.maxLength === "number" && a.maxLength > 0) d.maxLength = Math.round(a.maxLength); else d.removeAttribute("maxlength");
        if (typeof a.autocomplete === "string") d.autocomplete = a.autocomplete; else d.removeAttribute("autocomplete");
        // secure: what's typed is hidden (a password).
        d.type = a.secure === true ? "password" : "text";
        // problem: what's wrong with what was typed (shown under it), said by screen readers.
        aria(d, "aria-invalid", typeof a.problem === "string" ? "true" : null);
        // note: the hint under it, said as what describes it while nothing's wrong.
        aria(d, "aria-description", typeof a.problem === "string" ? a.problem : typeof a.note === "string" ? a.note : null);
        break;
      case "Checkbox":
        d.firstChild.checked = a.checked === true;
        set(d.lastChild, "textContent", a.label == null ? "" : text(a.label));
        break;
      case "Switch":
        d.firstChild.checked = a.on === true;
        set(d.lastChild, "textContent", a.label == null ? "" : text(a.label));
        break;
      case "Slider":
        d.min = String(a.min ?? 0);
        d.max = String(a.max ?? 1);
        set(d, "value", String(a.value ?? 0));
        break;
      case "Image":
        set(d, "src", __ely.assetUrl(String(a.src ?? first(v) ?? "")));
        break;
      case "Spacer":
        s.flex = a.size == null ? "1" : "";
        s.width = s.height = px(a.size) || "";
        break;
      case "Column":
      case "ListView":
      case "ScrollView":
      case "Row":
        // fill: its views share its height (a component given grow).
        d.classList.toggle("ely-fill", a.fill === true);
        s.gap = gap;
        s.alignItems = ALIGN[a.align] || "";
        s.justifyContent = JUSTIFY[a.justify] || "";
        s.flexWrap = a.wrap === true ? "wrap" : "";
        // A ScrollView that scrolls sideways: its views in a row.
        if (v.name === "ScrollView") d.classList.toggle("ely-sideways", a.horizontal === true);
        break;
      case "Grid":
        s.gap = gap;
        s.gridTemplateColumns = "repeat(" + Math.max(1, Math.round(Number(a.columns) || 1)) + ", minmax(0, 1fr))";
        s.alignItems = ALIGN[a.align] || "";
        break;
      case "Screen":
        // showTitle={false}: the title only names the tab, and the page has
        // no heading for it (an empty, hidden box keeps its place).
        const untitled = a.title == null || a.showTitle === false;
        if (d.firstChild.tagName !== (untitled ? "DIV" : "H1")) d.replaceChild(document.createElement(untitled ? "div" : "h1"), d.firstChild);
        set(d.firstChild, "textContent", untitled ? "" : text(a.title));
        d.firstChild.hidden = untitled;
        // A screen's padding is its views' (16 by default), not around its title.
        d.lastChild.style.padding = d.style.padding;
        d.style.padding = "";
        // A screen's title names the browser's tab too (an inner screen's,
        // drawn after its parent, wins).
        if (a.title != null && document.title !== text(a.title)) document.title = text(a.title);
        break;
    }
    // Only containers hold views; the rest keep the text set above.
    if (CONTAINERS.has(v.name) || v.children.length) children(rec, v.name === "Screen" || v.name === "Sheet" ? d.lastChild : d, v.children.flat());
  }

  function set(d, key, value) {
    if (d[key] !== value) d[key] = value;
  }

  // size, weight and font on a Button or a TextField.
  function typeCss(s, a) {
    s.fontSize = px(a.size) || "";
    s.fontWeight = typeof a.weight === "number" ? String(a.weight) : "";
    s.fontFamily = fontCss(a.font);
    s.letterSpacing = px(a.letterSpacing) || "";
    s.fontVariantNumeric = a.tabular === true ? "tabular-nums" : "";
  }
  // keyboard="number": the phone's keyboard for a text field.
  const INPUT_MODE = { number: "numeric", decimal: "decimal", email: "email", phone: "tel", url: "url" };
  // A web address ("https://...", "mailto:..."), not a screen of the app.
  function external(to) { return typeof to === "string" && /^[a-z][a-z0-9+.-]*:/i.test(to); }
  function same(a, b) {
    return a.t === b.t && (a.t === "comp" ? a.cls === b.cls : a.name === b.name && headingOf(a) === headingOf(b));
  }
  const SVG = "http://www.w3.org/2000/svg";
  // An Svg: its path, line and fill, in the room its viewBox (or the path's
  // own bounds) gives, scaled to fit its width and height.
  // An Svg's layers: its own path, or each of `paths` (a record of a path and
  // how it's drawn: stroke, strokeWidth, fill, dash), in order.
  function svgLayers(a) {
    const one = (r) => ({ path: typeof r.path === "string" ? r.path : "", stroke: r.stroke, strokeWidth: r.strokeWidth, fill: r.fill, dash: r.dash });
    return Array.isArray(a.paths) ? a.paths.filter((r) => r && typeof r === "object").map(one) : [one(a)];
  }
  function drawSvg(d, a, s) {
    const attr = (el, k, v) => { if (v == null) { if (el.hasAttribute(k)) el.removeAttribute(k); } else if (el.getAttribute(k) !== v) el.setAttribute(k, v); };
    const layers = svgLayers(a);
    while (d.childNodes.length < layers.length) d.appendChild(document.createElementNS(SVG, "path"));
    while (d.childNodes.length > Math.max(1, layers.length)) d.lastChild.remove();
    const reach = [];
    layers.forEach((l, i) => {
      const p = d.childNodes[i];
      attr(p, "d", l.path);
      const line = l.stroke != null ? color(l.stroke) : null;
      const sw = typeof l.strokeWidth === "number" ? l.strokeWidth : 1;
      reach[i] = line ? sw / 2 : 0;
      attr(p, "stroke", line || "none");
      attr(p, "stroke-width", String(sw));
      attr(p, "stroke-linecap", "round");
      attr(p, "stroke-linejoin", "round");
      attr(p, "stroke-dasharray", typeof l.dash === "string" && l.dash.trim() ? l.dash.trim() : null);
      attr(p, "fill", l.fill === "none" ? "none" : l.fill != null ? color(l.fill) : line ? "none" : "currentColor");
    });
    if (!layers.length) attr(d.firstChild, "d", "");
    const fit = (box) => {
      d._box = box;
      attr(d, "viewBox", box.join(" "));
      const w = typeof a.width === "number" ? a.width : null, h = typeof a.height === "number" ? a.height : null;
      const ratio = box[3] > 0 ? box[2] / box[3] : 1;
      s.width = (w ?? (h != null ? h * ratio : box[2])) + "px";
      s.height = (h ?? (w != null ? w / ratio : box[3])) + "px";
    };
    const given = typeof a.viewBox === "string" ? a.viewBox.trim().split(/[\s,]+/).map(Number) : null;
    if (given && given.length === 4 && given.every((n) => Number.isFinite(n))) fit(given);
    // The paths' own bounds, each with room for half its line, once they're
    // on the page (the last ones meanwhile, so it doesn't jump).
    else {
      if (d._box) fit(d._box);
      queueMicrotask(() => {
        if (!d.isConnected) return;
        let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
        layers.forEach((_, i) => {
          const b = d.childNodes[i].getBBox(), m = reach[i];
          x0 = Math.min(x0, b.x - m); y0 = Math.min(y0, b.y - m);
          x1 = Math.max(x1, b.x + b.width + m); y1 = Math.max(y1, b.y + b.height + m);
        });
        if (Number.isFinite(x0)) fit([x0, y0, x1 - x0, y1 - y0]);
      });
    }
  }
  // A Sheet: a handle (a button: a tap opens or closes it, a drag moves it),
  // then a body its views scroll in.
  function sheet(rec) {
    const d = rec.dom;
    const handle = document.createElement("div");
    handle.className = "ely-sheet-handle";
    handle.setAttribute("role", "button");
    handle.tabIndex = 0;
    handle.setAttribute("aria-label", "Sheet");
    const body = document.createElement("div");
    body.className = "ely-sheet-body";
    d.append(handle, body);
    const set = (open) => {
      d._open = open;
      sheetAt(d, open);
      fire(rec, "onChange", open);
    };
    let start = null, moved = false;
    handle.addEventListener("pointerdown", (e) => {
      start = { y: e.clientY, h: d.getBoundingClientRect().height, t: performance.now() };
      moved = false;
      handle.setPointerCapture(e.pointerId);
    });
    handle.addEventListener("pointermove", (e) => {
      if (!start) return;
      const dy = start.y - e.clientY;
      if (Math.abs(dy) > 4) moved = true;
      if (!moved) return;
      d._dragging = true;
      d.style.transition = "none";
      start.at = Math.max(d._peek, Math.min(openHeight(d), start.h + dy));
      d.style.height = start.at + "px";
    });
    const end = (e) => {
      if (!start) return;
      const s = start;
      start = null;
      d._dragging = false;
      d.style.transition = "";
      if (!moved) return set(!d._open);
      // Where it's let go (as the drag last put it: the page may not have
      // drawn that yet), or which way it was flung.
      const h = s.at ?? s.h, speed = (s.y - e.clientY) / Math.max(1, performance.now() - s.t);
      set(Math.abs(speed) > 0.5 ? speed > 0 : h > (d._peek + openHeight(d)) / 2);
    };
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
    handle.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); set(!d._open); }
    });
  }
  function openHeight(d) {
    const room = d.offsetParent ? d.offsetParent.getBoundingClientRect().height : innerHeight;
    return d._height ?? room * 0.85;
  }
  function sheetAt(d, open) {
    d.style.height = (open ? openHeight(d) : d._peek) + "px";
    aria(d.firstChild, "aria-expanded", open ? "true" : "false");
    d.classList.toggle("ely-sheet-open", open);
  }
  function aria(d, name, value) {
    if (value == null) { if (d.hasAttribute(name)) d.removeAttribute(name); }
    else if (d.getAttribute(name) !== value) d.setAttribute(name, value);
  }
  function headingOf(v) {
    const h = (v.name === "Text" || v.name === "Button" || v.name === "Card") && v.a ? v.a.heading : null;
    return typeof h === "number" && h >= 1 && h <= 6 ? Math.round(h) : 0;
  }

  // Patch a record to show `v`: the same kind of thing is updated in place.
  function patch(rec, v) {
    if (!same(rec.v, v)) return create(v);
    if (v.t === "comp") {
      if (!rec.inst) {
        rec.v = v;
        return v.cls.cls ? create(v) : rec;
      }
      rec.v = v;
      rec.inst.props = v.props;
      const kid = patch(rec.kid, rec.inst.render());
      if (kid !== rec.kid) rec.kid.dom.replaceWith(kid.dom);
      rec.kid = kid;
      rec.dom = kid.dom;
      return rec;
    }
    update(rec, v);
    return rec;
  }

  // A child with a `key` takes the old child with the same key (and kind),
  // wherever it was; the rest go by position among those without keys.
  function children(rec, parent, vs) {
    const old = rec.kids;
    const byKey = new Map();
    const loose = [];
    for (const k of old) {
      if (k.v.key != null && !byKey.has(__ely.show(k.v.key))) byKey.set(__ely.show(k.v.key), k);
      else loose.push(k);
    }
    let n = 0;
    const next = vs.map((v) => {
      const k = v.key != null ? byKey.get(__ely.show(v.key)) : undefined;
      if (k !== undefined) {
        byKey.delete(__ely.show(v.key));
        return patch(k, v);
      }
      if (v.key == null && n < loose.length) return patch(loose[n++], v);
      return create(v);
    });
    next.forEach((k, i) => {
      if (parent.childNodes[i] !== k.dom) {
        if (parent.childNodes[i]) parent.insertBefore(k.dom, parent.childNodes[i]);
        else parent.appendChild(k.dom);
      }
      if (k.v.t === "el") k.dom.classList.toggle("ely-wide", WIDE.has(k.v.name));
    });
    while (parent.childNodes.length > next.length) parent.lastChild.remove();
    rec.kids = next;
  }

  // ---------- the app ----------
  let root = null;
  let host = null;

  // ---------- lazy components ----------
  // A component the page may not show at first comes in its own file (the
  // compiler splits it out). The file loads the first time it's shown, or
  // before, once the page has nothing else to do; then the page draws again.
  const lazies = [];
  function lazy(load, shared) {
    const stub = {
      lazy: true,
      cls: null,
      loading: null,
      load() {
        if (!this.loading) {
          this.loading = load().then(
            (m) => { this.cls = m.default(shared()); render(); },
            (e) => { this.loading = null; console.error("Elysium: couldn't load a part of the page", e); },
          );
        }
        return this.loading;
      },
    };
    lazies.push(stub);
    return stub;
  }

  function render() {
    if (!root) return;
    const r = patch(root, root.v);
    if (r !== root) {
      root.dom.replaceWith(r.dom);
      root = r;
    }
    bar.update();
    inspector.draw();
    seekSection();
  }

  // After nav.go("/pricing#plans"), nav.scrollTo("plans") or an address
  // with a section: the view with anchor="plans" scrolls to the top, once
  // it's drawn (it waits through a launch screen).
  function seekSection() {
    const s = __ely.nav && __ely.nav._seek ? __ely.nav._seek() : null;
    if (s == null || typeof document.querySelector !== "function") return;
    const at = [...document.querySelectorAll("[data-ely-anchor]")].find((e) => e.getAttribute("data-ely-anchor") === s.name);
    if (!at) return;
    __ely.nav._seeked();
    if (at.scrollIntoView) at.scrollIntoView({ block: "start", behavior: s.smooth ? "smooth" : "auto" });
  }

  // ---------- time travel ----------
  const history = {
    enabled: false,
    changes: [],
    cursor: 0,
    restoring: false,
    record(c) {
      if (this.cursor < this.changes.length) this.changes.splice(this.cursor);
      const last = this.changes[this.changes.length - 1];
      if (c.typing && last && last.typing && last.label === c.label && last.owner === c.owner) last.after = c.after;
      else this.changes.push(c);
      this.cursor = this.changes.length;
    },
    put(owner, s) {
      this.restoring = true;
      try {
        owner.$restore(copy(s));
      } finally {
        this.restoring = false;
      }
    },
    back() {
      if (this.cursor === 0) return;
      this.cursor--;
      this.put(this.changes[this.cursor].owner, this.changes[this.cursor].before);
      render();
    },
    forward() {
      if (this.cursor >= this.changes.length) return;
      this.put(this.changes[this.cursor].owner, this.changes[this.cursor].after);
      this.cursor++;
      render();
    },
    goTo(n) {
      while (this.cursor > n && this.cursor > 0) this.back();
      while (this.cursor < n && this.cursor < this.changes.length) this.forward();
    },
    clear() {
      this.changes = [];
      this.cursor = 0;
      render();
    },
  };

  // A deep copy that keeps shared values shared (like the Dart runtime's).
  function copy(v, seen = new Map()) {
    if (v === null || typeof v !== "object" || Object.isFrozen(v)) return v;
    if (seen.has(v)) return seen.get(v);
    if (Array.isArray(v)) {
      const out = [];
      seen.set(v, out);
      for (const x of v) out.push(copy(x, seen));
      return out;
    }
    if (v instanceof Set) {
      const out = new Set();
      seen.set(v, out);
      for (const x of v) out.add(copy(x, seen));
      return out;
    }
    if (v instanceof Map) {
      const out = new Map();
      seen.set(v, out);
      for (const [k, x] of v) out.set(k, copy(x, seen));
      return out;
    }
    const out = Object.create(Object.getPrototypeOf(v));
    seen.set(v, out);
    for (const k of Object.keys(v)) out[k] = copy(v[k], seen);
    return out;
  }

  // A change to a component's state, from an event: re-render after it.
  function change(owner, label, fn, typing = false) {
    if (!history.enabled || history.restoring) {
      fn();
      render();
      return;
    }
    const before = copy(owner.$state());
    fn();
    const after = copy(owner.$state());
    render();
    if (__ely.show(before) === __ely.show(after)) return;
    history.record({ label, owner, before, after, typing });
    bar.update();
  }

  // The bar that steps through the changes: "2/5  App: Button onClick".
  const bar = {
    el: null,
    update() {
      if (!history.enabled || !host) return;
      if (!this.el) {
        this.el = document.createElement("div");
        this.el.className = "ely-timebar";
        const back = document.createElement("button");
        back.title = "Step back";
        back.setAttribute("aria-label", "Step back");
        back.textContent = "↶";
        back.onclick = () => history.back();
        const label = document.createElement("span");
        const fwd = document.createElement("button");
        fwd.title = "Step forward";
        fwd.setAttribute("aria-label", "Step forward");
        fwd.textContent = "↷";
        fwd.onclick = () => history.forward();
        this.el.append(back, label, fwd);
        document.body.appendChild(this.el);
      }
      const [back, label, fwd] = this.el.children;
      this.el.hidden = history.changes.length === 0;
      back.disabled = history.cursor === 0;
      fwd.disabled = history.cursor >= history.changes.length;
      const c = history.changes[Math.max(history.cursor - 1, 0)];
      label.textContent = history.cursor + "/" + history.changes.length + "  " + (history.cursor ? c.label : "start");
    },
  };

  // <debug> (a release build has a stub in place of this part: see js.rs)
  // ---------- the inspector (debug builds) ----------
  // A panel over the page: frames a second, the components with their
  // state, the program's top-level values, and errors at their Elysium
  // line. Opened by the "ely" button or Alt+Shift+D; a release build has none.
  const inspector = {
    el: null,
    open: false,
    frames: 0,
    fps: 0,
    errors: [],
    map: undefined,
    start() {
      if (!history.enabled || !host || this.el) return;
      const button = document.createElement("button");
      button.className = "ely-inspect-button";
      button.textContent = "ely";
      button.title = "Inspector (Alt+Shift+D)";
      button.setAttribute("aria-label", "Open the inspector");
      button.onclick = () => this.toggle();
      this.el = document.createElement("aside");
      this.el.className = "ely-inspector";
      this.el.hidden = true;
      this.el.setAttribute("aria-label", "Inspector");
      document.body.append(button, this.el);
      document.addEventListener("keydown", (e) => {
        if (e.altKey && e.shiftKey && e.code === "KeyD") {
          e.preventDefault();
          this.toggle();
        }
      });
      const tick = () => {
        this.frames++;
        requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
      setInterval(() => {
        this.fps = this.frames * 2;
        this.frames = 0;
        if (this.open) this.draw();
      }, 500);
      addEventListener("error", (e) => this.fail(e.error || e.message));
      addEventListener("unhandledrejection", (e) => this.fail(e.reason));
    },
    toggle() {
      this.open = !this.open;
      this.el.hidden = !this.open;
      if (this.open) this.draw();
    },
    fail(err) {
      const message = err && err.message ? err.message : String(err);
      const entry = { message, where: "" };
      this.errors.push(entry);
      if (this.errors.length > 20) this.errors.shift();
      this.place(err && err.stack ? String(err.stack) : "").then((where) => {
        entry.where = where;
        if (this.open) this.draw();
      });
      if (this.open) this.draw();
    },
    // The Elysium file and line of the first frame of a stack in the page's
    // own script, read from its source map.
    // (The runtime's own frames have no Elysium line: the first that has one.)
    async place(stack) {
      const frames = [...stack.matchAll(/([^\s()@]+\.js):(\d+):(\d+)/g)];
      if (!frames.length) return "";
      try {
        if (this.map === undefined) {
          const text = await (await fetch(frames[0][1] + ".map")).text();
          this.map = JSON.parse(text);
        }
        for (const m of frames) {
          const found = this.map && lookup(this.map, Number(m[2]) - 1, Number(m[3]) - 1);
          if (found) return found.file + ":" + (found.line + 1);
        }
        return "";
      } catch {
        this.map = null;
        return "";
      }
    },
    draw() {
      if (!this.open) return;
      const parts = [];
      const row = (k, v) => `<div class="ely-row-kv"><b>${esc(k)}</b> <span>${esc(v)}</span></div>`;
      parts.push(`<h2>${this.fps} frames a second</h2>`);
      parts.push("<h3>Components</h3>");
      const walk = (rec, depth) => {
        if (!rec) return;
        if (rec.inst) {
          const name = (rec.inst.constructor.name || "Component").replace(/^ely_/, "");
          parts.push(`<div class="ely-comp" style="padding-left:${depth * 12}px">${esc(name)}</div>`);
          for (const [k, v] of Object.entries(rec.inst.$state())) parts.push(`<div style="padding-left:${depth * 12 + 12}px">${row(k, __ely.show(v))}</div>`);
          walk(rec.kid, depth + 1);
        } else if (rec.kids) {
          for (const k of rec.kids) walk(k, depth);
        } else if (rec.kid) {
          walk(rec.kid, depth);
        }
      };
      walk(root, 0);
      const globals = __ely.globals();
      if (globals && Object.keys(globals).length) {
        parts.push("<h3>Top-level values</h3>");
        for (const [k, v] of Object.entries(globals)) parts.push(row(k, __ely.show(v)));
      }
      parts.push(`<h3>Errors (${this.errors.length})</h3>`);
      if (!this.errors.length) parts.push("<div>none</div>");
      for (const e of this.errors) parts.push(`<div class="ely-err">${esc(e.message)}${e.where ? `<br><small>${esc(e.where)}</small>` : ""}</div>`);
      this.el.innerHTML = parts.join("");
    },
  };
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

  // A source map's mappings: the source position of a generated one.
  function lookup(map, line, col) {
    const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let src = 0, sLine = 0, sCol = 0, best = null;
    const lines = map.mappings.split(";");
    for (let l = 0; l < lines.length && l <= line; l++) {
      let gCol = 0;
      for (const seg of lines[l].split(",")) {
        if (!seg) continue;
        const vals = [];
        let value = 0, shift = 0;
        for (const ch of seg) {
          const d = B64.indexOf(ch);
          value += (d & 31) << shift;
          if (d & 32) shift += 5;
          else {
            vals.push(value & 1 ? -(value >> 1) : value >> 1);
            value = 0;
            shift = 0;
          }
        }
        gCol += vals[0];
        if (vals.length >= 4) {
          src += vals[1];
          sLine += vals[2];
          sCol += vals[3];
          if (l === line && gCol <= col) best = { file: map.sources[src], line: sLine };
          else if (l === line && !best) best = { file: map.sources[src], line: sLine };
        }
      }
    }
    return best;
  }
  // </debug>

  const STYLE = `
    /* A view's width and height hold its padding and border, as on every other target. */
    .ely-app, .ely-app * { box-sizing: border-box; }
    body:has(> .ely-app), body.ely-app { margin: 0; }
    #app.ely-app { min-height: 100vh; min-height: 100dvh; box-sizing: border-box; display: flex; flex-direction: column; }
    .ely-app { font: 16px/1.4 var(--ely-font, system-ui, -apple-system, "Segoe UI", sans-serif); color: var(--ely-text, #1c1b1f); background: var(--ely-background, transparent); }
    .ely-screen > h1 { font-size: 22px; font-weight: 400; margin: 0; padding: 16px; }
    .ely-screen-body, .ely-column, .ely-listview, .ely-scrollview { display: flex; flex-direction: column; align-items: flex-start; }
    .ely-screen-body { padding: 0 16px 16px; gap: 4px; }
    .ely-screen > [hidden] + .ely-screen-body { padding-top: 16px; }
    .ely-stack:has(> .ely-sheet) { align-self: stretch; }
    .ely-sheet { position: absolute; left: 0; right: 0; bottom: 0; display: flex; flex-direction: column; background: var(--ely-surface, #fff); color: var(--ely-text, inherit); border-radius: 16px 16px 0 0; box-shadow: 0 -4px 24px rgba(0,0,0,.12); transition: height .25s cubic-bezier(.2,.8,.2,1); overflow: hidden; z-index: 1; }
    .ely-sheet-handle { flex: none; height: 24px; display: flex; align-items: center; justify-content: center; cursor: grab; touch-action: none; }
    .ely-sheet-handle::before { content: ""; width: var(--ely-handle-w, 36px); height: var(--ely-handle-h, 4px); border-radius: 999px; background: var(--ely-handle, currentColor); opacity: var(--ely-handle-opacity, .25); }
    .ely-sheet-body { flex: 1; overflow: auto; display: flex; flex-direction: column; align-items: stretch; gap: 8px; padding: 0 16px 16px; }
    .ely-listview > * { content-visibility: auto; contain-intrinsic-size: auto 48px; }
    .ely-scrollview { overflow: auto; }
    .ely-scrollview.ely-sideways { flex-direction: row; align-items: center; max-width: 100%; align-self: stretch; }
    /* What scrolls keeps its size: a Sheet's and a ScrollView's views aren't squeezed. */
    .ely-sheet-body > *, .ely-scrollview > * { flex-shrink: 0; }
    .ely-row { display: flex; align-items: center; width: 100%; box-sizing: border-box; }
    .ely-row > .ely-wide { flex: 1; }
    /* A Row in a Row is as wide as what it holds, so a group can sit at one end. */
    .ely-row > .ely-row { width: auto; }
    .ely-screen-body > .ely-row, .ely-screen-body > .ely-wide { align-self: stretch; }
    .ely-text { margin: 0; font-size: inherit; font-weight: inherit; }
    .ely-hover-bg, .ely-hover-fg, .ely-press-bg { transition: background .15s, color .15s; }
    .ely-hover-bg:hover { background: var(--ely-hover-bg) !important; }
    .ely-hover-fg:hover { color: var(--ely-hover-fg) !important; }
    .ely-press-bg:active { background: var(--ely-press-bg) !important; }
    .ely-svg { display: block; flex-shrink: 0; overflow: visible; }
    .ely-link { color: var(--ely-primary, #4f5b92); text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
    .ely-link.ely-link-views { display: inline-flex; flex-direction: column; color: inherit; text-decoration: none; }
    .ely-button { font: inherit; border: 0; border-radius: var(--ely-radius, 20px); padding: 10px 24px; background: var(--ely-primary, #4f5b92); color: var(--ely-on-primary, #fff); cursor: pointer; }
    .ely-button-views { text-align: start; }
    .ely-button:disabled { opacity: .38; cursor: default; }
    .ely-button, .ely-card { transition: filter .12s; }
    /* Lighter under the mouse, darker while pressed: unless the view gives its own colour for that. */
    .ely-button:not(:disabled):not(.ely-hover-bg):hover, .ely-card.ely-clickable:not(.ely-hover-bg):hover { filter: brightness(1.1); }
    /* The keyboard's focus: the theme's focus colour (else primary) and
       focusWidth, or a view's focusRing. Inside a view that clips (rounded
       corners, a card, a scrolling view) it's drawn inside, so it isn't cut. */
    :where(.ely-button, .ely-card.ely-clickable, .ely-link, .ely-textfield, .ely-sheet-handle, input, select, textarea, a, [tabindex]):focus-visible { outline: var(--ely-focus-width, 2px) solid var(--ely-focus, var(--ely-primary, #4f5b92)); outline-offset: 2px; }
    :where(.ely-clips, .ely-card, .ely-scrollview, .ely-sheet-body, .ely-sheet) :where(.ely-button, .ely-card.ely-clickable, .ely-link, .ely-textfield, .ely-sheet-handle, input, select, textarea, a, [tabindex]):focus-visible { outline-offset: calc(-1 * var(--ely-focus-width, 2px)); }
    .ely-ring-inside:focus-visible { outline-offset: calc(-1 * var(--ely-focus-width, 2px)) !important; }
    .ely-button:not(:disabled):not(.ely-press-bg):active, .ely-card.ely-clickable:not(.ely-press-bg):active { filter: brightness(.9); }
    .ely-card.ely-clickable { cursor: pointer; }
    .ely-in-fade { animation: ely-fade .25s ease-out; }
    .ely-in-slide { animation: ely-slide .3s cubic-bezier(.33, 1, .68, 1); }
    .ely-in-scale { animation: ely-scale .25s cubic-bezier(.34, 1.56, .64, 1); }
    @keyframes ely-fade { from { opacity: 0; } }
    @keyframes ely-slide { from { opacity: 0; transform: translateY(16px); } }
    @keyframes ely-scale { from { opacity: 0; transform: scale(.85); } }
    @media (prefers-reduced-motion: reduce) { .ely-in-fade, .ely-in-slide, .ely-in-scale { animation: none; } }
    .ely-textfield { font: inherit; padding: 14px 16px; border: 1px solid var(--ely-border, #77767a); border-radius: var(--ely-radius, 4px); min-width: 0; }
    .ely-checkbox, .ely-switch { display: flex; align-items: center; gap: 12px; padding: 8px 0; }
    .ely-heading-holds { display: contents; }
    .ely-game { display: block; width: 100%; height: 300px; min-width: 0; touch-action: none; }
    .ely-game:focus:not(:focus-visible) { outline: none; }
    /* Stretched across a Row, or growing in a Column: as tall as the room it's given. */
    .ely-row[style*="align-items: stretch"] > .ely-game:not([style*="height:"]), .ely-column > .ely-game[style*="flex: "]:not([style*="height:"]) { height: auto; min-height: 0; align-self: stretch; }
    .ely-card { overflow: hidden; border-radius: var(--ely-radius, 12px); padding: 12px; background: var(--ely-surface, #f3f0f7); box-shadow: 0 1px 2px rgba(0,0,0,.2); }
    .ely-stack { display: grid; position: relative; justify-items: start; align-items: start; }
    .ely-stack > * { grid-area: 1 / 1; }
    /* Pinned: as big as it needs (a Row too), unless it gives a width or both its sides. */
    .ely-stack > .ely-pinned { position: absolute; width: auto; }
    .ely-fill > * { flex-grow: 1; min-height: 0; }
    /* A Game pinned to two opposite edges fills between them (a canvas
       otherwise keeps its own size). */
    .ely-grid { display: grid; width: 100%; box-sizing: border-box; align-items: start; }
    .ely-timebar { position: fixed; bottom: 24px; left: 50%; transform: translateX(-50%); display: flex; align-items: center;
      gap: 12px; padding: 6px 12px; border-radius: 24px; background: #2b2930; color: #fff; font: 14px system-ui, sans-serif;
      box-shadow: 0 2px 6px rgba(0,0,0,.3); }
    .ely-timebar[hidden] { display: none; }
    .ely-timebar button { background: none; border: 0; color: #fff; font-size: 20px; cursor: pointer; }
    .ely-timebar button:disabled { opacity: .35; cursor: default; }
    /* <debug> */
    .ely-inspect-button { position: fixed; right: 12px; bottom: 12px; z-index: 2147483646; border: 0; border-radius: 14px;
      padding: 4px 10px; background: #2b2930; color: #fff; font: 12px ui-monospace, monospace; opacity: .7; cursor: pointer; }
    .ely-inspect-button:hover { opacity: 1; }
    .ely-inspector { position: fixed; top: 0; right: 0; bottom: 0; width: min(340px, 90vw); z-index: 2147483647; overflow: auto;
      padding: 12px 14px 56px; background: #1d1b20; color: #e6e1e5; font: 12px/1.5 ui-monospace, monospace;
      box-shadow: -2px 0 8px rgba(0,0,0,.4); box-sizing: border-box; }
    .ely-inspector[hidden] { display: none; }
    .ely-inspector h2 { font-size: 14px; margin: 0 0 8px; }
    .ely-inspector h3 { font-size: 12px; margin: 12px 0 4px; color: #cac4d0; text-transform: uppercase; letter-spacing: .05em; }
    .ely-inspector .ely-comp { color: #d0bcff; }
    .ely-inspector .ely-row-kv span { word-break: break-all; }
    .ely-inspector .ely-err { color: #f2b8b5; margin: 4px 0; }
    /* </debug> */
  `;

  // Show a component as the page.
  function mount(cls, where = document.getElementById("app") || document.body) {
    const style = document.createElement("style");
    style.textContent = STYLE;
    document.head.appendChild(style);
    // A view at the window's edge draws its focus ring inside itself, where
    // it can be seen (outside, it would be off the screen).
    document.addEventListener("focusin", (e) => {
      const el = e.target;
      if (!el || !el.classList || !el.getBoundingClientRect) return;
      const r = el.getBoundingClientRect(), cs = getComputedStyle(el);
      const room = (parseFloat(cs.getPropertyValue("--ely-focus-width")) || 2) + 2;
      el.classList.toggle("ely-ring-inside", r.left < room || r.top < room || innerWidth - r.right < room || innerHeight - r.bottom < room);
    });
    host = where;
    // The first draw the build put in the page, while the code loaded: this
    // draw takes its place.
    host.textContent = "";
    for (const pre of document.head.querySelectorAll ? [...document.head.querySelectorAll("style[data-ely-pre]")] : []) pre.remove();
    host.classList.add("ely-app");
    // A timer's function may change state: draw again after it, as after an event.
    __ely.setRedraw(() => render());
    root = create(comp(cls, {}));
    host.appendChild(root.dom);
    // An address with a section (index.html#/pricing#plans): it shows there.
    if (typeof requestAnimationFrame === "function") requestAnimationFrame(() => seekSection());
    // The window resized or the phone turned: draw again, once a frame, so
    // components that read screen.width() or screen.size() follow it.
    // Also when the keyboard comes up or a foldable folds.
    const sc = __ely.screen;
    const shape = () => JSON.stringify([sc.width(), sc.height(), sc.safeArea(), sc.keyboardHeight(), sc.fold()]);
    let size = shape(), waiting = false;
    const changed = () => {
      if (waiting) return;
      waiting = true;
      requestAnimationFrame(() => {
        waiting = false;
        const now = shape();
        if (now === size) return;
        size = now;
        render();
      });
    };
    addEventListener("resize", changed);
    if (globalThis.visualViewport) visualViewport.addEventListener("resize", changed);
    if (globalThis.navigator && navigator.devicePosture) navigator.devicePosture.addEventListener("change", changed);
    bar.update();
    inspector.start();
    if (lazies.length) {
      const idle = globalThis.requestIdleCallback || ((f) => setTimeout(f, 300));
      idle(() => lazies.forEach((s) => s.load()));
    }
    // For the browser's console and for tests: `elysium.history.back()`.
    globalThis.elysium = { history, inspector };
  }

  return { Component, view, comp, change, mount, history, copy, lazy, theme };
})();
// ==== end of Elysium UI runtime ====

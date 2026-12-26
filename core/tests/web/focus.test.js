// examples/focus.elyx in the browser: the theme's focus ring, a view's own,
// "none", and a ring drawn inside a rounded box so its corners don't cut it.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const button = (label) => [...document.querySelectorAll("button.ely-button")].find((b) => b.textContent === label);
  // The headless browser doesn't count a scripted focus as the keyboard's,
  // so read the :focus-visible rules that apply to the view, and its ring's
  // width and colour as they resolve on it.
  const rules = [...document.styleSheets].flatMap((sh) => [...sh.cssRules]).filter((r) => r.selectorText && r.selectorText.includes(":focus-visible"));
  const ring = (el) => {
    let offset = null;
    for (const r of rules) if (el.matches(r.selectorText.replace(/:focus-visible/g, "")) && r.style.outlineOffset) offset = r.style.outlineOffset;
    const s = getComputedStyle(el);
    const width = s.getPropertyValue("--ely-focus-width").trim() || "2px";
    const probe = document.createElement("i");
    probe.style.color = "var(--ely-focus, var(--ely-primary))";
    el.appendChild(probe);
    const colour = getComputedStyle(probe).color;
    probe.remove();
    return width + " " + colour + " " + offset.replace("calc(-1 * var(--ely-focus-width, 2px))", "-" + width);
  };
  t.eq(ring(button("Plain")), "3px rgb(46, 125, 50) 2px", "the theme's focus colour and width, outside");
  t.eq(ring(button("In a rounded box")), "3px rgb(46, 125, 50) -3px", "inside a rounded box: drawn inside");
  const card = document.querySelector(".ely-card.ely-clickable");
  t.eq(ring(card), "3px rgb(46, 125, 50) 2px", "a card that opens gets it too");
  t.eq(ring(button("Its own ring")), "2px rgb(179, 38, 30) 2px", "focusRing sets width and colour");
  t.eq(ring(button("No ring")).split(" ")[0], "0px", "focusRing=none draws none");
};

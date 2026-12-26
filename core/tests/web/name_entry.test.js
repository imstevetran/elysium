// examples/game/name_entry.elyx in the browser: a tap on the game menu's
// TextField gives the keyboard to a hidden text box (a phone shows its
// keyboard for it); what arrives there without key presses (phone
// keyboards, IMEs) and a paste reach the field, a paste as one line; a tap
// elsewhere lets the keyboard go.
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  // What the game draws as text, from now on. (A text is drawn once and
  // its picture kept, so `fresh` empties the list before each step.)
  const drawn = [];
  const fresh = () => { drawn.length = 0; };
  const fill = CanvasRenderingContext2D.prototype.fillText;
  CanvasRenderingContext2D.prototype.fillText = function (s, ...rest) { drawn.push(String(s)); if (drawn.length > 2000) drawn.shift(); return fill.call(this, s, ...rest); };
  const says = async (text) => { for (let i = 0; i < 60 && !drawn.includes(text); i++) await wait(50); return drawn.includes(text); };
  await frames();
  t.eq(document.querySelectorAll("canvas").length, 1, "one canvas: the build's first draw made way for the game");
  const c = document.querySelector("canvas");
  // A tap at (x, y) of the 320 by 160 game.
  const tap = async (x, y) => {
    const r = c.getBoundingClientRect(), s = Math.min(r.width / 320, r.height / 160);
    const at = { clientX: r.left + (r.width - 320 * s) / 2 + x * s, clientY: r.top + (r.height - 160 * s) / 2 + y * s, pointerId: 1, bubbles: true, pointerType: "touch" };
    c.dispatchEvent(new PointerEvent("pointerdown", at));
    await frames();
    c.dispatchEvent(new PointerEvent("pointerup", at));
    await frames();
  };
  await tap(150, 70);
  const box = document.activeElement;
  t.eq(box.tagName + " " + box.type, "INPUT text", "a tap on the field gives the keyboard to a text box");
  t.eq(box.style.opacity, "0", "which is hidden");
  // A phone keyboard's word, with no key presses.
  fresh();
  box.value = " Ann";
  box.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: "Ann", bubbles: true }));
  t.eq(await says("Hello, Ann"), true, "a phone keyboard's text reaches the field");
  t.eq(box.value, " ", "the box keeps only its space");
  fresh();
  const dt = new DataTransfer();
  dt.setData("text/plain", " Lee\nSmith");
  box.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  t.eq(await says("Hello, Ann Lee Smith"), true, "a paste goes in as one line");
  fresh();
  box.value = "";
  box.dispatchEvent(new InputEvent("input", { inputType: "deleteContentBackward", bubbles: true }));
  t.eq(await says("Hello, Ann Lee Smit"), true, "a Backspace takes a letter away");
  // A word being composed (an IME) goes in once, when it's done.
  fresh();
  box.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  box.value = " 日";
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  box.value = " 日本";
  box.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
  t.eq(await says("Hello, Ann Lee Smit日本"), true, "a composed word goes in when it's done");
  await tap(300, 150);
  t.eq(document.activeElement === box, false, "a tap elsewhere lets the keyboard go");
  CanvasRenderingContext2D.prototype.fillText = fill;
};

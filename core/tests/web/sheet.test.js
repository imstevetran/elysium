// examples/sheet.elyx in the browser: a sheet peeks at the bottom of its
// Stack; a tap on its handle, a drag, Enter or the app's button opens it.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
// Until the sheet stops moving (a slow machine takes longer than its
// animation's 250 ms), up to 3 seconds.
const settle = async () => {
  const sheet = document.querySelector(".ely-sheet");
  let last = -1;
  for (let i = 0; i < 30; i++) {
    await new Promise((r) => setTimeout(r, i === 0 ? 300 : 100));
    const now = sheet.getBoundingClientRect().height;
    if (now === last) return;
    last = now;
  }
};
export default async (t) => {
  await frames();
  const sheet = document.querySelector(".ely-sheet");
  const handle = sheet.querySelector(".ely-sheet-handle");
  const stack = sheet.parentElement;
  const h = () => Math.round(sheet.getBoundingClientRect().height);
  t.eq(h(), 120, "it peeks");
  t.eq(Math.round(sheet.getBoundingClientRect().bottom), Math.round(stack.getBoundingClientRect().bottom), "at the bottom of its Stack");
  t.eq(Math.round(sheet.getBoundingClientRect().width), Math.round(stack.parentElement.getBoundingClientRect().width), "as wide as the room the Stack is in");
  t.eq(handle.getAttribute("role") + " " + handle.getAttribute("aria-expanded"), "button false", "its handle is a button");
  t.eq(handle.getAttribute("aria-label") + " " + sheet.hasAttribute("aria-label"), "Inspector false", "named by the sheet's description");
  const cs = getComputedStyle(sheet);
  t.eq([cs.borderTopLeftRadius, cs.borderTopRightRadius, cs.borderBottomLeftRadius, cs.borderBottomRightRadius].join(" "), "28px 28px 0px 0px", "radius rounds its top corners");
  t.eq(getComputedStyle(handle, "::before").backgroundColor, "rgb(214, 218, 213)", "handleColor");
  const kept = [...sheet.querySelectorAll(".ely-sheet-body > *")].slice(-7).map((e) => Math.round(e.getBoundingClientRect().height));
  t.eq(kept, [60, 80, 80, 80, 80, 80, 80], "views that don't fit keep their size (and scroll)");
  const tap = (y) => {
    handle.dispatchEvent(new PointerEvent("pointerdown", { clientY: y, pointerId: 1, bubbles: true }));
    handle.dispatchEvent(new PointerEvent("pointerup", { clientY: y, pointerId: 1, bubbles: true }));
  };
  const top = () => handle.getBoundingClientRect().top + 10;
  tap(top());
  await settle();
  t.eq(h() + " " + handle.getAttribute("aria-expanded"), "360 true", "a tap opens it to its height");
  t.eq(document.querySelector("button.ely-button").textContent, "Close the inspector", "and tells the app");
  // A slow drag down past halfway closes it.
  const y = top();
  handle.dispatchEvent(new PointerEvent("pointerdown", { clientY: y, pointerId: 1, bubbles: true }));
  handle.dispatchEvent(new PointerEvent("pointermove", { clientY: y + 100, pointerId: 1, bubbles: true }));
  t.eq(h(), 260, "it follows the finger");
  await new Promise((r) => setTimeout(r, 600));
  handle.dispatchEvent(new PointerEvent("pointermove", { clientY: y + 180, pointerId: 1, bubbles: true }));
  // Let go in the same frame as the last move.
  handle.dispatchEvent(new PointerEvent("pointerup", { clientY: y + 180, pointerId: 1, bubbles: true }));
  await settle();
  t.eq(h(), 120, "let go below halfway, it closes");
  handle.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  await settle();
  t.eq(h(), 360, "Enter opens it");
  document.querySelector("button.ely-button").click();
  await frames();
  await settle();
  t.eq(h() + " " + handle.getAttribute("aria-expanded"), "120 false", "the app's button closes it");
  const add = [...sheet.querySelectorAll("button")].find((b) => b.textContent === "Add a bedroom");
  add.click();
  await frames();
  t.eq([...sheet.querySelectorAll("p")].map((p) => p.textContent).includes("Bedrooms: 4"), true, "its views work inside it");
  // handleSize and spacing.
  const grip = getComputedStyle(sheet.firstChild, "::before");
  t.eq(grip.width + " " + grip.height, "40px 5px", "the handle's size");
  t.eq(getComputedStyle(sheet.lastChild).rowGap, "14px", "its views 14 apart");
};

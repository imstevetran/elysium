// foldable.elyx in the browser: the Device Posture and Viewport Segments APIs
// tell the fold, the visual viewport the keyboard. Here they're stood in for.
const frame = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
const set = async ({ w, h, posture, segments, keyboard = 0 }) => {
  Object.defineProperty(window, "innerWidth", { configurable: true, get: () => w });
  Object.defineProperty(window, "innerHeight", { configurable: true, get: () => h });
  // The layout viewport, which screen.width() and height() read.
  Object.defineProperty(document.documentElement, "clientWidth", { configurable: true, get: () => w });
  Object.defineProperty(document.documentElement, "clientHeight", { configurable: true, get: () => h });
  Object.defineProperty(navigator, "devicePosture", { configurable: true, value: posture ? Object.assign(new EventTarget(), { type: posture }) : undefined });
  Object.defineProperty(window, "viewport", { configurable: true, value: segments ? { segments } : undefined });
  Object.defineProperty(window, "visualViewport", { configurable: true, value: Object.assign(new EventTarget(), { height: h - keyboard, offsetTop: 0 }) });
  dispatchEvent(new Event("resize"));
  await frame();
};
const rect = (x, y, w, h) => ({ left: x, top: y, width: w, height: h, right: x + w, bottom: y + h });
export default async (t) => {
  await set({ w: 390, h: 844 });
  t.eq(t.texts(), ["Turned portrait, not folding", "Safe area: top 0.0, bottom 0.0", "Note: Groceries"], "a phone");
  t.click("Ideas");
  await set({ w: 900, h: 1100, posture: "continuous", segments: [rect(0, 0, 440, 1100), rect(460, 0, 440, 1100)] });
  t.eq(t.texts(), ["Turned portrait, open flat in 2 panels", "Safe area: top 0.0, bottom 0.0", "Note: Ideas"], "open flat");
  await set({ w: 1100, h: 900, posture: "folded", segments: [rect(0, 0, 1100, 440), rect(0, 460, 1100, 440)], keyboard: 300 });
  t.eq(t.texts(), ["Turned landscape, half open", "Safe area: top 0.0, bottom 0.0", "Keyboard up: 300.0 points", "Note: Ideas"], "half open with the keyboard");
};

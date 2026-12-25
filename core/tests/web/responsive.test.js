// responsive.elyx in the browser: the layout follows the window's width, and
// state stays as it changes.
const resize = async (w) => {
  Object.defineProperty(window, "innerWidth", { configurable: true, get: () => w });
  // The layout viewport, which screen.width() reads.
  Object.defineProperty(document.documentElement, "clientWidth", { configurable: true, get: () => w });
  dispatchEvent(new Event("resize"));
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
};
export default async (t) => {
  await resize(1200);
  t.eq(t.texts(), ["Showing the desktop layout", "Open: Inbox"], "on a desktop");
  t.click("Sent");
  await resize(390);
  t.eq(t.texts(), ["Showing the phone layout", "Open: Sent"], "on a phone, the choice kept");
  await resize(800);
  t.eq(t.texts(), ["Showing the tablet layout", "Open: Sent"], "on a tablet");
};

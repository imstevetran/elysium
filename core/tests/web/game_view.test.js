// examples/game_view.elyx in the browser: a <Game> view draws in its box
// beside page views, with the theme's roles; the mouse is over its box; a
// click in it changes the component's state, and the page shows it.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(r))));
export default async (t) => {
  await frames();
  const canvas = document.querySelector("canvas.ely-game");
  t.eq(!!canvas, true, "the Game view is a canvas");
  const r = () => canvas.getBoundingClientRect();
  t.eq([Math.round(r().width), Math.round(r().height)], [480, 320], "its box is width by height");
  const ctx = canvas.getContext("2d");
  const k = () => canvas.width / r().width;
  const colourAt = (x, y) => [...ctx.getImageData(Math.round(x * k()), Math.round(y * k()), 1, 1).data].slice(0, 3);
  const at = (x, y, extra) => ({ clientX: r().left + x, clientY: r().top + y, pointerType: "mouse", bubbles: true, button: 0, ...extra });
  const move = async (x, y) => { canvas.dispatchEvent(new PointerEvent("pointermove", at(x, y))); await frames(); };
  await move(400, 160);
  t.eq(colourAt(100, 160), [255, 255, 255], "the left panel in the surface role");
  await move(100, 160);
  const blend = colourAt(100, 160), want = [113, 130, 151];
  t.eq(blend.every((c, i) => Math.abs(c - want[i]) <= 2), true, "under the mouse: primary/60 over the background, " + blend);
  canvas.dispatchEvent(new PointerEvent("pointerdown", at(100, 160)));
  await frames();
  canvas.dispatchEvent(new PointerEvent("pointerup", at(100, 160)));
  await frames();
  t.eq(document.body.innerText.includes("Picked: the kitchen"), true, "the click changed the component's state");
  t.eq(document.body.innerText.includes("Clicks: 1"), true, "once");
};

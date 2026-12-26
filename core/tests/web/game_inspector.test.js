// tests/screens/game_inspector.ely in the browser: hidden at first; then
// Alt+Shift+D draws frames a second and the top-level values over the game.
// A --release page has no inspector: the key does nothing.
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
export default async (t) => {
  const drawn = [];
  const fill = CanvasRenderingContext2D.prototype.fillText;
  CanvasRenderingContext2D.prototype.fillText = function (s, ...rest) { drawn.push(String(s)); return fill.call(this, s, ...rest); };
  await wait(300);
  t.eq(drawn.some((s) => s.includes("frames a second")), false, "hidden at first");
  const key = (type) => dispatchEvent(new KeyboardEvent(type, { code: "KeyD", key: "D", altKey: true, shiftKey: true }));
  key("keydown");
  key("keyup");
  // The debug build hands the inspector its values; the release build doesn't.
  const debug = /"score":\s*score/.test(await (await fetch("app.js")).text());
  if (!debug) {
    await wait(500);
    t.eq(drawn.some((s) => s.includes("frames a second")), false, "a release build has no inspector");
    return;
  }
  for (let i = 0; i < 30 && !drawn.some((s) => s.includes("frames a second")); i++) await wait(100);
  t.eq(drawn.some((s) => s.includes("frames a second")), true, "Alt+Shift+D shows it");
  t.eq(drawn.includes("score = 7"), true, "with the top-level values");
  t.eq(drawn.some((s) => s.startsWith("x = ")), true, "each of them");
};

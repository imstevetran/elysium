// tests/screens/game_clear.elyx in the browser: a see-through clear leaves
// the canvas see-through, and the circle drawn a frame before is gone.
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
export default async (t) => {
  const c = document.querySelector("canvas");
  const ctx = c.getContext("2d");
  const k = c.width / c.getBoundingClientRect().width;
  const alpha = (x, y) => ctx.getImageData(Math.round(x * k), Math.round(y * k), 1, 1).data[3];
  // A few frames have drawn (a slow machine takes longer), up to 3 seconds.
  for (let i = 0; i < 30 && alpha(40, 150) !== 0; i++) await wait(100);
  t.eq(alpha(5, 5), 0, "see-through where nothing is drawn");
  t.eq(alpha(40, 150), 0, "the first frame's circle is gone");
  t.eq(getComputedStyle(c).backgroundColor, "rgba(0, 0, 0, 0)", "the canvas has no background of its own");
};

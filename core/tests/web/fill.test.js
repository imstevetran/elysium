// examples/game/fill.ely in the browser: the game fills its canvas, and on
// a screen narrower than its smallest size (480 wide) it's drawn smaller.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(r))));
const at = (canvas, x, y) => {
  // x, y in CSS pixels; the canvas holds the screen's pixels.
  const k = canvas.width / canvas.getBoundingClientRect().width;
  const d = canvas.getContext("2d").getImageData(Math.round(x * k), Math.round(y * k), 1, 1).data;
  return [d[0], d[1], d[2]].join(",");
};
const green = "67,160,71", red = "229,57,53", back = "20,22,31";
export default async (t) => {
  await frames();
  const canvas = document.querySelector("canvas");
  t.eq(!!canvas, true, "a canvas");
  // A phone held upright: 390 points wide, under the 480 the game needs.
  canvas.style.width = "390px";
  canvas.style.height = "700px";
  await frames();
  const r = canvas.getBoundingClientRect();
  t.eq(at(canvas, r.width - 3, r.height - 3), red, "the corner square is in the corner");
  // 240 game pixels at 390 / 480 of a point each: 195 points.
  t.eq(at(canvas, 190, 10), green, "the top bar, scaled down");
  t.eq(at(canvas, 200, 10), back, "and no wider");
  // A wide window: a game pixel a point, and the corner follows.
  canvas.style.width = "900px";
  canvas.style.height = "500px";
  await frames();
  t.eq(at(canvas, 897, 497), red, "the corner square follows the window");
  t.eq(at(canvas, 238, 10), green, "the top bar at full size");
  t.eq(at(canvas, 243, 10), back, "and no wider");
};

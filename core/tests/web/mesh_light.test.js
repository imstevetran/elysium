// examples/game3d/mesh_light.ely on the web canvas: a mesh facing away from
// the light is in shade, as the box beside it is (gap 117).
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
export default async (t) => {
  await wait(600);
  // (The game's canvas: the widest one on the page.)
  const c = [...document.querySelectorAll("canvas")].sort((a, b) => b.width - a.width)[0];
  const ctx = c.getContext("2d");
  const k = c.width / 400;
  const red = (x, y) => ctx.getImageData(Math.round(x * k), Math.round(y * k), 1, 1).data[0];
  const box = red(162, 100), mesh = red(238, 100);
  t.eq(box < 140 && box > 40, true, "the box is in shade: " + box);
  t.eq(Math.abs(mesh - box) < 12, true, "the mesh as much as the box: " + mesh + " and " + box);
};

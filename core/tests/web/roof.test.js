// examples/game3d/roof.ely on the web canvas: tilted boxes, a mesh and a
// stretched cube where the native runtime draws them.
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
export default async (t) => {
  await wait(600);
  // (The game's canvas: the widest one on the page.)
  const c = [...document.querySelectorAll("canvas")].sort((a, b) => b.width - a.width)[0];
  const ctx = c.getContext("2d");
  const k = c.width / 640;
  const px = (x, y) => [...ctx.getImageData(Math.round(x * k), Math.round(y * k), 1, 1).data].slice(0, 3);
  const [sr, sg, sb] = px(330, 160);
  t.eq(sr > 120 && sg < 90 && sb < 80, true, "the near slope is roof red: " + [sr, sg, sb]);
  const [gr, gg, gb] = px(275, 185);
  t.eq(gr > 140 && gg > 120 && gb < 90, true, "the gable, a mesh: " + [gr, gg, gb]);
  const [cr, cg, cb] = px(368, 140);
  t.eq(cr < 110 && cg < 100 && cb < 90, true, "the stretched chimney: " + [cr, cg, cb]);
  const [ar, , ab] = px(320, 110);
  t.eq(ab > 200 && ar < 190, true, "sky over the ridge: " + px(320, 110));
};

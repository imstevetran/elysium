// examples/vector.elyx in the browser: each Svg is an <svg> with its path,
// sized from its width (its height following the path's shape), its viewBox
// given or worked out from the path, and filled or drawn as a line.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const svgs = [...document.querySelectorAll("svg.ely-svg")];
  t.eq(svgs.length, 4, "four Svg views");
  const [roof, star, track, arc] = svgs;
  const box = (el) => el.getBoundingClientRect();
  // The roof: 192 by 76.8 plus half its 12-wide line each side, scaled to 64 wide.
  t.eq(Math.round(box(roof).width), 64, "width={64}");
  t.eq(Math.round(box(roof).height), Math.round(64 * (76.8 + 12) / (192 + 12)), "its height follows the path's shape");
  const vb = roof.getAttribute("viewBox").split(" ").map(Number);
  t.eq([18, 14, 204, 88.8].every((n, i) => Math.abs(vb[i] - n) < 0.01), true, "the path's bounds, with room for its line: " + vb.join(" "));
  t.eq(roof.firstChild.getAttribute("fill"), "none", "a line, not filled");
  t.eq(star.getAttribute("viewBox"), "0 0 24 24", "viewBox as given");
  t.eq(star.firstChild.getAttribute("fill"), "#e9a23b", "fill");
  t.eq(Math.round(box(star).width), 32, "32 by 32");
  t.eq(box(track).left === box(arc).left && box(track).top === box(arc).top, true, "a Stack puts the arc over the ring");
  const before = arc.firstChild.getAttribute("d");
  document.querySelector("button.ely-button").click();
  await frames();
  t.eq(arc.firstChild.getAttribute("d") !== before, true, "the arc follows the state");
};

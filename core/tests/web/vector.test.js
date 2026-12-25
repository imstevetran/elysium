// examples/vector.elyx in the browser: each Svg is an <svg> with its path,
// sized from its width (its height following the path's shape), its viewBox
// given or worked out from the path, and filled or drawn as a line.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const svgs = [...document.querySelectorAll("svg.ely-svg")];
  t.eq(svgs.length, 5, "five Svg views");
  const [roof, star, track, arc, route] = svgs;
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
  // The route: three paths, each drawn its own way, in one box round them all.
  t.eq(route.querySelectorAll("path").length, 3, "several paths");
  const [dashed, from, to] = route.querySelectorAll("path");
  t.eq(dashed.getAttribute("stroke-dasharray") + " " + dashed.getAttribute("fill"), "6 4 none", "a dashed line");
  t.eq(from.getAttribute("fill") + " " + to.getAttribute("fill") + " " + from.hasAttribute("stroke-dasharray"), "#e9a23b #1f3a5f false", "each its own fill, undashed");
  const rb = route.getAttribute("viewBox").split(" ").map(Number);
  t.eq(Math.abs(rb[0]) < 0.01 && Math.abs(rb[2] - 64) < 0.01 && Math.abs(rb[1] - 9.5) < 0.1, true, "a box round every path: " + rb.join(" "));
  t.eq(Math.round(box(route).width), 96, "width={96}");
  const before = arc.firstChild.getAttribute("d");
  document.querySelector("button.ely-button").click();
  await frames();
  t.eq(arc.firstChild.getAttribute("d") !== before, true, "the arc follows the state");
};

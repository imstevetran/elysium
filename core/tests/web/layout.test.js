// examples/layout.elyx in the browser: justify, grow, wrap, Grid, pinned
// Stack children and a centred Column put views where they say.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const box = (el) => el.getBoundingClientRect();
  const texts = [...document.querySelectorAll("p")];
  const byText = (s) => texts.find((p) => p.textContent === s);
  const near = (a, b, what) => t.eq(Math.abs(a - b) <= 1, true, what + ": " + a + " vs " + b);
  // justify="between": the first at the start, the last at the end.
  const head = byText("2,160 sq ft").parentElement;
  near(box(byText("2,160 sq ft")).right, box(head).right - 8, "justify between puts the last at the end");
  // Padding is inside a view's width: the padded Row stays inside its Column (16 in from its edge).
  near(box(head).right, box(head.parentElement).right - 16, "a padded Row stays inside its Column");
  // grow 1 and 2: the room left over, split one to two.
  const [one, two] = [...document.querySelectorAll(".ely-row")][1].querySelectorAll(".ely-column");
  near(box(two).width, 2 * box(one).width, "grow={2} takes twice grow={1}");
  // wrap: the chips go on to a second line inside 260 points.
  t.eq(box(byText("Porch")).top > box(byText("Kitchen")).top, true, "wrap breaks the row");
  // Grid: three equal columns, the fourth room under the first.
  const cells = [...document.querySelector(".ely-grid").children];
  near(box(cells[3]).left, box(cells[0]).left, "a Grid's fourth cell starts the second row");
  near(box(cells[1]).width, box(cells[0]).width, "equal columns");
  // A pinned card 16 from the Stack's top left, and a label 12 from its bottom right.
  const stack = document.querySelector(".ely-stack");
  const card = byText("3 bed · 2 bath").closest(".ely-pinned");
  near(box(card).left, box(stack).left + 16, "left={16}");
  near(box(card).top, box(stack).top + 16, "top={16}");
  t.eq(box(card).width < box(stack).width / 2, true, "a pinned Row is as wide as it needs");
  const saved = byText("Saved");
  near(box(saved).right, box(stack).right - 12, "right={12}");
  near(box(saved).bottom, box(stack).bottom - 12, "bottom={12}");
  // justify and align centre: in the middle of its 80 points.
  const mid = byText("In the middle"), col = mid.parentElement;
  near(box(mid).top + box(mid).height / 2, box(col).top + 40, "justify center");
  near(box(mid).left + box(mid).width / 2, box(col).left + box(col).width / 2, "align center");
};

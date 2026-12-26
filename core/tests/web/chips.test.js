// tests/screens/chips.elyx in the browser: a horizontal ScrollView lays its
// views in a row and scrolls sideways inside the window, not the page; and
// onClick={() -> { ... }} runs the function's body.
export default async (t) => {
  const strip = document.querySelector(".ely-scrollview");
  const kids = [...strip.children].map((k) => k.getBoundingClientRect());
  t.eq(kids.every((k) => Math.abs(k.top - kids[0].top) < 12), true, "the chips are in one row");
  t.eq(strip.scrollWidth > strip.clientWidth, true, "the row is wider than the strip");
  t.eq(strip.getBoundingClientRect().width <= innerWidth, true, "the strip fits the window");
  t.eq(document.documentElement.scrollWidth <= innerWidth, true, "the page doesn't scroll sideways");
  strip.scrollLeft = 200;
  t.eq(strip.scrollLeft > 0, true, "it scrolls sideways");
  t.eq(t.texts().includes("Picked 0"), true, "nothing picked at start");
  t.click("Kitchen");
  t.eq(t.texts().includes("Picked 1"), true, "the button's function ran");
};

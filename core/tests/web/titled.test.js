// examples/titled.elyx in the browser: the Screen's title names the tab, and
// the page's own heading is the only one, from the screen's edge.
export default async (t) => {
  t.eq(document.title, "Pricing · Acme", "the tab's title");
  t.eq(document.querySelectorAll("h1").length, 1, "showTitle={false} writes no heading for the title");
  const shown = [...document.querySelectorAll("h1")].filter((h) => !h.hidden);
  t.eq(shown.map((h) => h.textContent), ["Free to plan. Pay once to build."], "one heading, the page's own");
  const screen = document.querySelector(".ely-screen").getBoundingClientRect();
  const heading = shown[0].getBoundingClientRect();
  t.eq([Math.round(heading.left - screen.left), Math.round(heading.top - screen.top)], [0, 0], "padding={0}: from its edge");
};

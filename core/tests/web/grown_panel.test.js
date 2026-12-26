// tests/screens/grown_panel.elyx: a component given grow is as tall as its Row.
export default async (t) => {
  const panel = [...document.querySelectorAll(".ely-column")].find((c) => getComputedStyle(c).backgroundColor === "rgb(221, 229, 239)");
  t.eq(Math.round(panel.getBoundingClientRect().height), 400, "the Panel is the Row's height");
};

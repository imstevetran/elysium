// tests/screens/game_pinned.elyx: a Game pinned to every edge of its Stack
// fills it, and the theme's focus ring isn't turned off for it.
export default async (t) => {
  const game = document.querySelector(".ely-game");
  const box = game.getBoundingClientRect(), stack = game.parentElement.getBoundingClientRect();
  t.eq([Math.round(box.width), Math.round(box.height)], [Math.round(stack.width), 500], "it fills its Stack");
  const off = [...document.styleSheets].flatMap((sh) => [...sh.cssRules]).filter((r) => r.selectorText === ".ely-game" && r.style.outlineStyle === "none");
  t.eq(off.length, 0, "no rule hides its focus ring");
};

// tests/screens/game_fill.elyx in the browser: a Game growing in a stretched
// Row fills the window's height, beside a 300-wide side column.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const g = document.querySelector(".ely-game").getBoundingClientRect();
  t.eq(Math.round(g.height), innerHeight, "as tall as the room");
  t.eq(Math.round(g.width), innerWidth - 300, "as wide as the Row leaves it");
  await frames();
  await frames();
  t.eq(Math.round(document.querySelector(".ely-game").getBoundingClientRect().height), innerHeight, "and it stays so");
};

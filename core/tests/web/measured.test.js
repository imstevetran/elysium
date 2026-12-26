// examples/measured.elyx in the browser: onLayout gives the card's size, and
// again when its contents make it taller.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
const settle = () => new Promise((r) => setTimeout(r, 100));
export default async (t) => {
  await frames();
  await settle();
  const card = document.querySelector(".ely-card");
  const said = () => [...document.querySelectorAll("p")].find((p) => p.textContent.startsWith("The card is")).textContent;
  const h = () => Math.round(card.getBoundingClientRect().height * 2) / 2;
  t.eq(said(), "The card is " + h() + " points tall", "its size after layout");
  document.querySelector("button.ely-button").click();
  await frames();
  await settle();
  t.eq(said(), "The card is " + h() + " points tall", "and again when it grows");
};

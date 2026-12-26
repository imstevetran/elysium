// tests/screens/card_controls.elyx in the browser: a checkbox in a clickable
// card ticks without clicking the card; the card's own text clicks it; and a
// danger Button is red in a theme that names no danger.
export default async (t) => {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  document.querySelector("input[type=checkbox]").click();
  await wait(50);
  t.eq(t.texts().includes("Opened 0, done true"), true, "the checkbox ticked, the card wasn't clicked");
  [...document.querySelectorAll("*")].find((e) => e.children.length === 0 && e.textContent === "Walk").click();
  await wait(50);
  t.eq(t.texts().includes("Opened 1, done true"), true, "the card's own text clicks the card");
  const remove = [...document.querySelectorAll("button")].find((b) => b.textContent === "Remove");
  t.eq(getComputedStyle(remove).backgroundColor, "rgb(180, 35, 24)", "a danger button is red");
};

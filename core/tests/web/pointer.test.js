// pointer.elyx in the browser: the pointer and hover of buttons, cards, and cursor="...".
export default async (t) => {
  const tick = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  const byText = (s) => [...document.querySelectorAll("*")].find((e) => e.children.length === 0 && e.textContent === s);
  const cur = (e) => getComputedStyle(e).cursor;
  t.eq(cur(document.querySelector(".ely-button")), "pointer", "a button shows the hand");
  const card = byText("A card you can open").closest(".ely-card");
  t.eq(cur(card), "pointer", "a card that opens shows the hand");
  t.eq(card.classList.contains("ely-clickable"), true, "and lightens under the mouse");
  t.eq(cur(byText("Drag me")), "grab", "cursor=grab");
  t.eq(cur(byText("Aim here")), "crosshair", "cursor=crosshair");
  t.eq(cur(byText("Picked: nothing")), "auto", "plain text keeps the default");
  const css = [...document.styleSheets].flatMap((s) => [...s.cssRules].map((r) => r.cssText)).join("\n");
  t.eq(/ely-button:not\(:disabled\)[^{]*:hover[^{]*\{[^}]*brightness/.test(css), true, "buttons lighten on hover");
  card.click();
  await tick();
  t.eq(t.texts()[0], "Picked: card", "the card answers");
};

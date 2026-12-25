// examples/access.elyx in the browser: headings are <h1> and <h2>, and
// description, pressed and expanded are what a screen reader reads.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const h1 = document.querySelector("h1.ely-text");
  t.eq(h1 && h1.textContent, "Maple Street house", "heading={1} is an <h1>");
  t.eq(getComputedStyle(h1).fontSize, "24px", "a heading keeps its own size");
  const buttons = [...document.querySelectorAll("button.ely-button")];
  const [close, star, rooms] = buttons;
  t.eq(close.getAttribute("aria-label"), "Close the house", "description is the button's name");
  t.eq(star.getAttribute("aria-pressed"), "false", "pressed={false}");
  star.click();
  await frames();
  t.eq(star.getAttribute("aria-pressed"), "true", "pressed follows the state");
  t.eq(rooms.getAttribute("aria-expanded"), "false", "expanded={false}");
  t.eq(rooms.hasAttribute("aria-label"), false, "no description, no aria-label");
  rooms.click();
  await frames();
  t.eq(rooms.getAttribute("aria-expanded"), "true", "expanded follows the state");
  t.eq(document.querySelector("h2.ely-text").textContent, "Rooms", "heading={2} is an <h2>");
};

// examples/buttons.elyx in the browser: a Button that holds views, a card
// that's a button for the keyboard, and type on a button and a text field.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
const byLabel = (s) => [...document.querySelectorAll("p")].find((p) => p.textContent === s);
export default async (t) => {
  await frames();
  const buttons = [...document.querySelectorAll("button.ely-button")];
  t.eq(buttons[0].querySelector("svg") !== null && buttons[0].textContent, "Save", "a button holds an icon and a label");
  buttons[0].click();
  await frames();
  t.eq([...document.querySelectorAll("p")].some((p) => p.textContent === "Saved 1 times"), true, "and is clicked as one");
  t.eq(buttons[1].style.fontSize + " " + buttons[1].style.fontWeight, "18px 700", "a button's size and weight");
  const card = document.querySelector(".ely-card");
  t.eq(card.getAttribute("role") + " " + card.tabIndex, "button 0", "a clickable card is a button the keyboard reaches");
  card.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  await frames();
  t.eq([...card.querySelectorAll("p")].map((p) => p.textContent).join(" | "), "Oak Lane | Opened 1 times", "Enter clicks it");
  card.dispatchEvent(new KeyboardEvent("keydown", { key: " ", bubbles: true }));
  await frames();
  t.eq(card.querySelectorAll("p")[1].textContent, "Opened 2 times", "and so does Space");
  // A card with its own hover colour gets exactly that colour: not the
  // runtime's lighter filter on top.
  const own = document.querySelectorAll(".ely-card")[1];
  t.eq(own.style.getPropertyValue("--ely-hover-bg").trim(), "#e9dfc9", "its hover colour");
  const lighter = [...document.styleSheets].flatMap((s) => [...s.cssRules]).filter((r) => /brightness\(1\.1\)/.test(r.cssText)).map((r) => r.selectorText).join(", ");
  t.eq(own.matches(lighter), false, "no brightness filter over its own hover colour");
  t.eq(card.matches(lighter.replace(/:hover/g, "")), true, "a card without one still lightens");
  const wrapped = byLabel("A title long enough to wrap onto a second line");
  t.eq(getComputedStyle(wrapped).textAlign, "start", "a button's views keep their text at the start");
  t.eq(getComputedStyle(wrapped.closest("button")).textAlign, "start", "and so does the button holding them");
  const kept = [...document.querySelectorAll("button.ely-button")].find((b) => b.textContent === "Compare every house");
  t.eq(getComputedStyle(kept).whiteSpace + " " + (kept.getBoundingClientRect().height < 50), "nowrap true", "lines={1}: a button's label on one line");
  const note = byLabel("A note too long for the room it has");
  t.eq(getComputedStyle(note).textOverflow + " " + (note.scrollWidth > note.clientWidth), "ellipsis true", "lines={1}: a text that doesn't fit ends in an ellipsis");
  const flat = byLabel("A flat card").closest(".ely-card");
  t.eq(getComputedStyle(flat).boxShadow, "none", "shadow={0} turns a card's shadow off");
  const field = document.querySelector("input.ely-textfield, input[type=text]");
  t.eq(field.style.fontSize + " " + field.style.fontWeight, "20px 500", "a text field's size and weight");
  const price = document.querySelector("input[placeholder=Price]");
  t.eq(price.inputMode + " " + price.style.letterSpacing + " " + price.style.fontVariantNumeric, "decimal 1.5px tabular-nums", "a text field's keyboard, letter spacing and figures");
  const stage = document.querySelector("h3.ely-heading-holds > .ely-card");
  t.eq(stage && stage.getAttribute("role"), "button", "a heading that holds a button");
  stage.click();
  await new Promise((r) => setTimeout(r, 50));
  const again = document.querySelector("h3.ely-heading-holds > .ely-card");
  t.eq(again && again.getAttribute("aria-expanded") + " " + again.textContent.includes("roof"), "true true", "it opens, still in its heading");
};

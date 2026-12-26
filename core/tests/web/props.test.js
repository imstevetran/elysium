// examples/props.elyx in the browser: props left out take their defaults,
// and an optional one is nil (pressed={on} with `on: Bool?`).
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const texts = () => [...document.querySelectorAll("p")];
  const plain = texts().find((p) => p.textContent === "Plain");
  const big = texts().find((p) => p.textContent === "Big");
  t.eq(plain.style.fontSize + " " + big.style.fontSize, "14px 20px", "a default size, and one given");
  t.eq(getComputedStyle(plain.parentElement).backgroundColor, "rgb(31, 58, 95)", "a default colour");
  t.eq(texts().some((p) => p.textContent === "(tap)") && !texts().some((p) => p.textContent === "()"), true, "an optional note shows only where it's given");
  const toggle = texts().find((p) => p.textContent === "Toggle").parentElement;
  t.eq(toggle.hasAttribute("aria-pressed"), false, "a nil `pressed` leaves it out");
  document.querySelector("button.ely-button").click();
  await frames();
  t.eq(toggle.getAttribute("aria-pressed"), "true", "and a Bool sets it");
  const chip = (s) => [...document.querySelectorAll("p")].find((p) => p.textContent === s).parentElement.getBoundingClientRect();
  const stack = document.querySelector(".ely-stack").getBoundingClientRect();
  t.eq([Math.round(stack.right - chip("Pinned").right), Math.round(chip("Pinned").top - stack.top)], [8, 8], "a component pinned in a Stack");
  const row = [...document.querySelectorAll("p")].find((p) => p.textContent === "end").parentElement.getBoundingClientRect();
  t.eq(chip("Grows").width > 200, true, "a component that grows in a Row");
  const go = [...document.querySelectorAll("button.ely-button")].find((b) => b.textContent === "Continue");
  t.eq(Math.round(go.getBoundingClientRect().width), 300, "a render that is an if is stretched by its parent");
};

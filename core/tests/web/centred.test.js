// examples/centred.elyx in the browser: the outermost view grows to fill the
// window, so the splash is in its middle, and the page doesn't scroll.
export default async (t) => {
  const title = [...document.querySelectorAll("#app p")].find((p) => p.textContent === "Acme");
  const r = document.createRange();
  r.selectNodeContents(title);
  const b = r.getBoundingClientRect();
  const col = title.parentElement.getBoundingClientRect();
  t.eq(Math.round(col.height), innerHeight, "the column is as tall as the window");
  t.eq(Math.abs(b.x + b.width / 2 - innerWidth / 2) < 2, true, "centred across");
  const line = title.nextElementSibling.getBoundingClientRect();
  t.eq(Math.abs((b.top + line.bottom) / 2 - innerHeight / 2) < 3, true, "the title and its line are in the middle, top to bottom");
  t.eq(document.documentElement.scrollHeight <= innerHeight, true, "the page doesn't scroll");
};

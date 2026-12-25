// examples/type.elyx in the browser: the theme's heading font, weights,
// letter spacing, line height, alignment and tabular figures.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const texts = [...document.querySelectorAll("p")];
  const byText = (s) => texts.find((p) => p.textContent === s);
  const css = (s) => getComputedStyle(byText(s));
  const title = css("Maple Street house");
  t.eq(title.fontFamily.startsWith("Georgia"), true, "font=heading is the theme's headingFont: " + title.fontFamily);
  t.eq(title.fontWeight, "650", "weight={650}");
  t.eq(title.letterSpacing, "-0.5px", "letterSpacing");
  t.eq(css("2,160 sq ft · 3 bed").fontFamily.startsWith("Helvetica"), true, "a Text is in the theme's font");
  t.eq(css("2,160 sq ft · 3 bed").fontWeight, "500", "weight={500}");
  const body = css("Three bedrooms over two storeys, with a porch that faces the hills and the evening sun.");
  t.eq(body.textAlign, "center", "align=center");
  t.eq(Math.abs(parseFloat(body.lineHeight) - 16 * 1.8) < 0.5, true, "lineHeight 1.8: " + body.lineHeight);
  // Tabular figures: 1s as wide as 8s.
  const a = byText("$111,111.11").getBoundingClientRect().width, b = byText("$888,888.88").getBoundingClientRect().width;
  t.eq(Math.abs(a - b) < 0.5, true, "tabular figures are all as wide: " + a + " vs " + b);
  t.eq(css("in Courier, at the end").textAlign, "end", "align=end");
  t.eq(css("in Courier, at the end").fontFamily.startsWith("Courier"), true, "a family by name");
};

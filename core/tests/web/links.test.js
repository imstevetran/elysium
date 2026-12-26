// examples/links.elyx in the browser: links in their own type, a picture and
// a pill that are links (real <a href>s), and a plain underlined one.
export default async (t) => {
  const links = [...document.querySelectorAll("a.ely-link")];
  t.eq(links.map((a) => a.getAttribute("href")), ["#/", "#/how", "#/pricing", "#/start", "#/terms"], "every one is a link with its address");
  const how = getComputedStyle(links[1]);
  t.eq([how.fontWeight, how.fontSize, how.letterSpacing, how.textDecorationLine], ["500", "15px", "0.2px", "none"], "a header link's type");
  t.eq(getComputedStyle(links[2]).fontWeight, "600", "weight={600}");
  t.eq(links[0].querySelector("svg") != null && getComputedStyle(links[0]).textDecorationLine, "none", "a picture that's a link");
  t.eq(links[3].textContent, "Start free", "a pill that's a link");
  t.eq(getComputedStyle(links[4]).textDecorationLine, "underline", "a plain link is underlined");
  links[3].click();
  await new Promise((r) => setTimeout(r, 50));
  t.eq(t.texts().at(-1), "At /start", "a click on the pill goes to its screen");
};

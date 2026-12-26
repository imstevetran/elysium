// examples/sections.elyx in the browser: a link to a section scrolls the view
// with that anchor to the top, and the address keeps it (a reload lands there).
const settle = () => new Promise((r) => setTimeout(r, 900));
export default async (t) => {
  const at = (name) => Math.round(document.querySelector(`[data-ely-anchor="${name}"]`).getBoundingClientRect().top);
  const links = [...document.querySelectorAll("a.ely-link")];
  t.eq(links.map((a) => a.getAttribute("href")), ["#/#how", "#/#pricing"], "the links' addresses");
  links[1].click();
  await settle();
  t.eq(at("pricing"), 0, "Pricing is at the top");
  t.eq(location.hash, "#/#pricing", "the address names the section");
  t.eq(t.texts().at(-1), "At /", "nav.path() is the screen, without its section");
  links[0].click();
  await settle();
  t.eq(at("how"), 0, "a section of this screen");
};

// examples/section_paths.elyx in the browser, opened at index.html#/#plans:
// the section waits through the launch screen, then the page is there at
// once; nav.replace keeps a section; nav.scrollTo reaches one from code.
export const address = "#/#plans";
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
export default async (t) => {
  const at = (name) => Math.round(document.querySelector(`[data-ely-anchor="${name}"]`).getBoundingClientRect().top);
  await wait(700);
  t.eq(at("plans"), 0, "opened at its section, after the launch screen");
  t.eq(t.texts().includes("Section: plans"), true, "nav.section() reads it");
  t.click("Old help address");
  await wait(900);
  t.eq(location.hash, "#/#help", "nav.replace keeps the section");
  t.eq(at("help"), 0, "and scrolls to it");
  t.click("Plans");
  await wait(900);
  t.eq(location.hash, "#/plans", "a path of its own");
  t.eq(at("plans"), 0, "nav.scrollTo scrolled to it");
  t.eq(t.texts().includes("Section: none"), true, "no section in the address");
};

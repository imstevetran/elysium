// examples/spans.elyx in the browser: a Text of Spans is one paragraph, its
// runs in order and each in its own style.
export default async (t) => {
  const ps = [...document.querySelectorAll("p.ely-text")];
  t.eq(ps.length, 4, "each Text is one paragraph");
  t.eq(ps[0].textContent, "Why this house. One level fits your lot, and the porch faces the morning sun.", "its runs in order");
  const runs = [...ps[0].querySelectorAll("span.ely-span")];
  t.eq(runs.map((s) => s.style.fontWeight), ["600", ""], "the first run is bolder");
  const chip = ps[1].querySelectorAll("span")[1];
  t.eq(chip.textContent + " " + chip.style.borderRadius + " " + (getComputedStyle(chip).backgroundColor !== "rgba(0, 0, 0, 0)"), "[COMPANY LEGAL NAME] 4px true", "a chip in a sentence");
  t.eq(getComputedStyle(chip).display, "inline", "inside the line");
  t.eq(ps[3].textContent, "Built by Acme Homes", "a {value} is a run too");
  t.eq(ps[3].querySelectorAll("span")[1].style.fontStyle, "italic", "in italics");
};

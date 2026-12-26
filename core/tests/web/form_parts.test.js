// tests/screens/form_parts.elyx: submit on a component, Enter without a
// submit button, styled label and error, a Span on one line, and the focus
// ring drawn inside a view at the window's edge.
export default async (t) => {
  const frame = () => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)));
  const field = document.querySelector("input");
  const label = document.querySelector("label.ely-text");
  t.eq([label.textContent, label.style.fontSize, label.style.fontWeight, getComputedStyle(label).color], ["ZIP", "12px", "700", "rgb(31, 58, 95)"], "the label's own look");
  t.eq(t.button("Go").type, "submit", "a component given submit is a submit button");
  // A hint under the field while nothing's wrong, said as what describes it.
  const hintOf = () => [...document.querySelectorAll("p.ely-text")].find((p) => p.textContent === "Five digits, or leave it out");
  t.eq([hintOf().style.fontSize, hintOf().style.fontWeight, getComputedStyle(hintOf()).color], ["13px", "500", "rgb(107, 114, 128)"], "a hint, in grey");
  t.eq(hintOf().parentElement === field.parentElement, true, "in the field's own column (fieldSpacing apart)");
  t.eq([field.getAttribute("aria-description"), field.getAttribute("aria-invalid")], ["Five digits, or leave it out", null], "said by screen readers, not as an error");
  let submits = 0;
  document.querySelector("form").addEventListener("submit", () => submits++);
  t.click("Go");
  await frame();
  t.eq(t.texts().includes("Sent 1"), true, "a component given submit sends it");
  t.eq(submits, 1, "once, through the form's own submit");
  const error = [...document.querySelectorAll("p.ely-text")].find((p) => p.textContent === "Five digits");
  t.eq([error.style.fontSize, getComputedStyle(error).color], ["12px", "rgb(154, 52, 18)"], "the error's own look");
  t.eq(hintOf(), undefined, "the error takes the hint's place");
  t.eq(field.getAttribute("aria-description"), "Five digits", "and screen readers hear the error");
  t.type(field, "78704");
  // Enter in a form with a submit button: the browser presses it.
  field.form.requestSubmit(t.button("Go"));
  await frame();
  t.eq(t.texts().includes("Sent 2"), true, "the browser's submit sends it");
  // Enter in a form without one: sent all the same.
  const note = document.querySelectorAll("input")[2];
  note.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await frame();
  t.eq(t.texts().includes("Notes 1"), true, "Enter sends a form without a submit button");
  t.eq([...document.querySelectorAll("span.ely-span")].find((x) => x.textContent.includes("a month")).style.whiteSpace, "nowrap", "a Span on one line");
  // (A page without the window's focus gets no focus events: send the one tabbing sends.)
  // A label of Spans: its words in their own type, a <label>, and the
  // field's name for screen readers.
  const email = document.querySelectorAll("input")[1];
  const labels = [...document.querySelectorAll("label.ely-text")];
  t.eq(labels[1].textContent, "Email (optional)", "a label of Spans");
  t.eq(getComputedStyle(labels[1].querySelectorAll("span")[1]).color, "rgb(107, 114, 128)", "each in its own colour");
  t.eq(email.getAttribute("aria-label"), "Email (optional)", "said by screen readers");
  // fieldSpacing: 10 between its label, field and error; errorWeight.
  t.eq(email.parentElement.style.gap, "10px", "fieldSpacing");
  t.type(email, "x");
  await frame();
  const bad = [...document.querySelectorAll("p.ely-text")].find((p) => p.textContent === "Not an email");
  t.eq(bad.style.fontWeight, "700", "errorWeight");
  field.focus();
  field.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
  t.eq(field.classList.contains("ely-ring-inside"), true, "at the window's edge, its ring is inside");
};

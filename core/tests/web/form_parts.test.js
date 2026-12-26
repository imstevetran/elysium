// tests/screens/form_parts.elyx: submit on a component, Enter without a
// submit button, styled label and error, a Span on one line, and the focus
// ring drawn inside a view at the window's edge.
export default async (t) => {
  const frame = () => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)));
  const field = document.querySelector("input");
  const label = document.querySelector("label.ely-text");
  t.eq([label.textContent, label.style.fontSize, label.style.fontWeight, getComputedStyle(label).color], ["ZIP", "12px", "700", "rgb(31, 58, 95)"], "the label's own look");
  t.click("Go");
  await frame();
  t.eq(t.texts().includes("Sent 1"), true, "a component given submit sends it");
  const error = [...document.querySelectorAll("p.ely-text")].find((p) => p.textContent === "Five digits");
  t.eq([error.style.fontSize, getComputedStyle(error).color], ["12px", "rgb(154, 52, 18)"], "the error's own look");
  t.type(field, "78704");
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await frame();
  t.eq(t.texts().includes("Sent 2"), true, "Enter sends a form without a submit button");
  t.eq([...document.querySelectorAll("span.ely-span")].find((x) => x.textContent.includes("a month")).style.whiteSpace, "nowrap", "a Span on one line");
  // (A page without the window's focus gets no focus events: send the one tabbing sends.)
  field.focus();
  field.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
  t.eq(field.classList.contains("ely-ring-inside"), true, "at the window's edge, its ring is inside");
};

// tests/screens/children.elyx: a component's views from between its tags.
export default async (t) => {
  const tick = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  t.eq(t.texts(), ["Counter", "Count: 0", "Empty"], "the panels with their children");
  const panel = [...document.querySelectorAll(".ely-text")].find((e) => e.textContent === "Count: 0").parentElement;
  t.eq(panel.style.background !== "", true, "inside the panel's column");
  t.click("Add");
  await tick();
  t.eq(t.texts(), ["Counter", "Count: 1", "Empty"], "a child's handler changes the parent's state");
};

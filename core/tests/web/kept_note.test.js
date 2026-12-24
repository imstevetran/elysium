// kept_note.elyx in the browser: storage keeps the note in localStorage.
export default async (t) => {
  const tick = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  t.eq(t.texts(), ["Nothing kept yet"], "nothing at first");
  t.type(document.querySelector("input"), "Buy milk");
  t.click("Keep");
  await tick();
  t.eq(t.texts(), ["Kept: Buy milk"], "kept");
  t.eq(localStorage.getItem("elysium:note"), "Buy milk", "in localStorage");
  t.click("Forget");
  await tick();
  t.eq(t.texts(), ["Nothing kept yet"], "forgotten");
  t.eq(localStorage.getItem("elysium:note"), null, "gone from localStorage");
};

// examples/keyed_again.elyx: key on a built-in view; a new key runs its onAppear again.
export default async (t) => {
  const frame = () => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)));
  await frame();
  t.eq(t.texts().includes("Appeared 1 times"), true, "once at first");
  t.click("Next");
  await frame();
  t.eq(t.texts().includes("Number 1"), true, "the new number");
  t.eq(t.texts().includes("Appeared 2 times"), true, "again for the new key");
};

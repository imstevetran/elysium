// tests/screens/keyed.elyx in the browser: with `key`, each row's state
// stays with its item when the first one goes.
export default async (t) => {
  t.click("Like Bo");
  t.click("Like Bo");
  t.click("Like Cy");
  t.eq(t.texts(), ["Ana 0", "Bo 2", "Cy 1"], "after the likes");
  t.click("Drop first");
  t.eq(t.texts(), ["Bo 2", "Cy 1"], "Bo and Cy keep theirs");
};

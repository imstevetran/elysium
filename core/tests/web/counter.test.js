// counter.elyx in the browser: the button counts.
export default async (t) => {
  t.eq(t.texts(), ["Count: 0"], "at start");
  t.click("Increment");
  t.click("Increment");
  t.eq(t.texts(), ["Count: 2"], "after two clicks");
};

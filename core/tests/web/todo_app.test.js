// todo_app.elyx in the browser: add, tick, remove, then time travel back and forward.
const boxes = () => [...document.querySelectorAll(".ely-checkbox")].map((l) => [l.lastChild.textContent, l.firstChild.checked]);

export default async (t) => {
  const { history } = globalThis.elysium;
  history.enabled = true;
  t.eq(t.texts(), ["1 left"], "at start");
  t.eq(boxes(), [["Try Elysium", true], ["Build an app", false]], "rows at start");

  // Adding with an empty field does nothing.
  t.click("Add");
  t.eq(boxes().length, 2, "empty field adds nothing");

  t.type(document.querySelector("input"), "Ship the web");
  t.click("Add");
  t.eq(boxes()[2], ["Ship the web", false], "the new row");
  t.eq(document.querySelector("input").value, "", "the field is cleared");
  t.eq(t.texts(), ["2 left"], "after adding");

  // Tick the second row through its checkbox (a callback from TodoRow).
  document.querySelectorAll(".ely-checkbox input")[1].click();
  t.eq(t.texts(), ["1 left"], "after ticking");

  // Remove the first row.
  document.querySelectorAll("button")[1].click();
  t.eq(boxes().map((b) => b[0]), ["Build an app", "Ship the web"], "after removing");

  // Time travel: typing is one change, then add, tick, remove.
  t.eq(history.changes.map((c) => c.label), [
    "App: draft ← TextField", "App: Button onClick", "App: onToggle", "App: onRemove",
  ], "the recorded changes");
  history.back();
  t.eq(boxes().map((b) => b[0]), ["Try Elysium", "Build an app", "Ship the web"], "one step back");
  history.goTo(1);
  t.eq(boxes().length, 2, "back to just after typing");
  t.eq(document.querySelector("input").value, "Ship the web", "the typed text is back");
  t.eq(document.querySelector(".ely-timebar span").textContent, "1/4  App: draft ← TextField", "the time bar");
  history.forward();
  history.forward();
  history.forward();
  t.eq(boxes().map((b) => b[0]), ["Build an app", "Ship the web"], "forward to the end");
  t.eq(t.texts(), ["1 left"], "the summary at the end");
};

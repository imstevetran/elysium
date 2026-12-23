// lazy_panel.elyx in the browser: the Settings panel is in its own file,
// loaded when it first shows (or when the page is idle), and works.
export default async (t) => {
  // A --release page is split into files; a debug page is one file (the split is for shipping).
  const debug = globalThis.elysium && globalThis.elysium.history.enabled;
  if (!debug) {
    const main = await (await fetch("./app.js")).text();
    if (!main.includes("lazy-Settings.js")) throw new Error("app.js doesn't load lazy-Settings.js");
    if (main.includes("Option number")) throw new Error("the panel's code is in app.js");
  }
  t.click("Tap");
  t.click("Settings");
  for (let i = 0; i < 50 && !document.querySelector(".ely-card"); i++) await new Promise((r) => setTimeout(r, 20));
  if (!document.querySelector(".ely-card")) throw new Error("the panel didn't show");
  t.eq(t.texts().slice(0, 3), ["Taps: 1", "Changes: 0", "Setting 1"], "with the panel open");
  document.querySelector("[role=switch]").click();
  t.eq(t.texts()[1], "Changes: 1", "after a switch");
  t.click("Close");
  t.eq(t.texts(), ["Taps: 1"], "after closing");
};

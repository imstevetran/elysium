// examples/screens.elyx in the browser: a Link goes to its screen and puts
// it in the address, the browser's back button comes back, a typed address
// shows its screen, and a web address opens in a new tab.
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
export default async (t) => {
  await frames();
  const heading = () => [...document.querySelectorAll("p")].find((p) => p.style.fontSize === "22px").textContent;
  const link = (s) => [...document.querySelectorAll("a.ely-link")].find((a) => a.textContent === s);
  t.eq(heading(), "Houses", "the first screen is /");
  t.eq(document.title, "Houses", "the tab's title");
  t.eq(link("Oak Lane").getAttribute("href"), "#/house/1", "a Link's address");
  link("Oak Lane").click();
  await frames();
  t.eq(location.hash, "#/house/1", "the screen is in the address");
  t.eq(heading(), "Oak Lane", "nav.match gives its id");
  t.eq(document.querySelector("button.ely-button").disabled, false, "nav.canGoBack()");
  history.back();
  await wait(200);
  t.eq(heading(), "Houses", "the browser's back button comes back");
  location.hash = "#/about";
  await wait(200);
  t.eq(heading(), "About", "a typed address shows its screen");
  t.eq(document.title, "About", "the Screen's title names the tab");
  const web = link("Elysium");
  t.eq(web.getAttribute("href") + " " + web.target, "https://elysiumlang.github.io _blank", "a web address opens in a new tab");
};

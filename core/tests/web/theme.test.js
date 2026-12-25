// theme.elyx in the browser: roles as colours, the font, the corners, a
// variant, and `theme dark` when the system is in dark mode.
export default async (t) => {
  const dark = matchMedia("(prefers-color-scheme: dark)").matches;
  const save = t.button("Save");
  t.eq(getComputedStyle(save).backgroundColor, dark ? "rgb(147, 197, 253)" : "rgb(31, 58, 95)", "a button is primary");
  t.eq(getComputedStyle(save).color, dark ? "rgb(11, 18, 32)" : "rgb(255, 255, 255)", "onPrimary (white unless given)");
  t.eq(getComputedStyle(save).borderTopLeftRadius, "6px", "the theme's corners");
  t.eq(getComputedStyle(t.button("Delete")).backgroundColor, "rgb(180, 35, 24)", "variant=danger (dark keeps light's)");
  const app = document.querySelector(".ely-app") || document.body;
  t.eq(getComputedStyle(app).fontFamily.startsWith("Georgia"), true, "the theme's font");
  t.eq(getComputedStyle(app).color, dark ? "rgb(245, 245, 244)" : "rgb(28, 25, 23)", "the theme's text colour");
  const card = document.querySelector(".ely-column .ely-column");
  t.eq(getComputedStyle(card).backgroundColor, dark ? "rgb(28, 25, 23)" : "rgb(255, 255, 255)", "background=surface");
  const muted = [...document.querySelectorAll(".ely-text")].pop();
  t.eq(getComputedStyle(muted).color, "rgb(120, 113, 108)", "color=muted (a role of the app's own)");
  t.click("Save");
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  t.eq(muted.textContent, "Saved 1 times", "it still works");
};

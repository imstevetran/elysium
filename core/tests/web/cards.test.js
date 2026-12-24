// cards.elyx in the browser: radius, border and shadow.
export default async (t) => {
  const card = document.querySelector(".ely-column .ely-column");
  const s = getComputedStyle(card);
  t.eq(s.borderTopLeftRadius, "12px", "radius");
  t.eq([s.borderTopWidth, s.borderTopStyle, s.borderTopColor], ["1px", "solid", "rgb(228, 228, 231)"], "border");
  t.eq(s.boxShadow.includes("rgba(0, 0, 0"), true, "shadow");
  const deploy = t.button("Deploy");
  t.eq(getComputedStyle(deploy).borderTopLeftRadius, "6px", "a button's radius");
  t.eq(getComputedStyle(t.button("Cancel")).borderTopColor, "rgb(228, 228, 231)", "a button's border");
  const badge = () => [...document.querySelectorAll(".ely-text")].pop();
  t.eq(badge().textContent, "Draft", "a draft at first");
  t.eq(getComputedStyle(badge()).boxShadow, "none", "no shadow without one");
  t.click("Deploy");
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  t.eq([badge().textContent, getComputedStyle(badge()).backgroundColor], ["Active", "rgb(220, 252, 231)"], "deployed");
};

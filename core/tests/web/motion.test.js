// motion.elyx in the browser: views come in as transition says; animate glides.
export default async (t) => {
  // A browser that asks for less motion (macOS's Reduce motion, as on some
  // CI machines) gets the views without their entrance animations.
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const tick = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  const box = [...document.querySelectorAll(".ely-text")].find((e) => e.textContent === "Box").parentElement;
  t.eq(getComputedStyle(box).transitionDuration, "0.25s", "animate gives the box a transition");
  t.eq(getComputedStyle(box).width, "120px", "small at first");
  t.click("Grow");
  await tick();
  t.eq(box.style.width, "240px", "it's asked to grow");
  t.eq(getComputedStyle(box).width !== "240px", true, "and is still on its way a moment later");
  await new Promise((r) => setTimeout(r, 400));
  t.eq(getComputedStyle(box).width, "240px", "there after the transition");
  t.click("Add");
  await tick();
  const card = document.querySelector(".ely-card");
  t.eq(card.classList.contains("ely-in-slide"), true, "a new card slides in");
  t.eq(getComputedStyle(card).animationName, still ? "none" : "ely-slide", "with the slide animation");
  t.eq(card.textContent, "Note 1", "showing its note");
  t.click("Add");
  t.click("Add");
  await tick();
  const few = [...document.querySelectorAll(".ely-text")].find((e) => e.textContent === "That's a few notes");
  t.eq(getComputedStyle(few).animationName, still ? "none" : "ely-scale", "the third note brings the line in by scale");
  t.eq(document.querySelectorAll(".ely-in-slide").length, 3, "each card came in by itself");
};

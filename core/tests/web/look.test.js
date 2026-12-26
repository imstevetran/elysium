// examples/look.elyx in the browser: dots, a soft shadow, a gradient, the
// colours under the mouse and while pressed, and opacity.
export default async (t) => {
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  const cs = (e) => getComputedStyle(e);
  const cols = [...document.querySelectorAll(".ely-column")];
  t.eq(cs(cols[0]).backgroundImage.startsWith("radial-gradient(circle, rgb(214, 207, 192) 1.5px"), true, "dots: their colour and size");
  t.eq(cs(cols[0]).backgroundSize, "16px 16px", "dots: how far apart");
  t.eq(cs(cols[1]).boxShadow, "rgba(28, 25, 23, 0.133) 0px 8px 24px 0px", "a soft shadow: across, down, blur, colour");
  t.eq(cs(cols[2]).backgroundImage, "linear-gradient(135deg, rgb(31, 58, 95), rgb(61, 106, 158))", "a gradient at its angle");
  t.eq(cs(cols[2]).padding, "14px 24px", "padding by side");
  const card = document.querySelector(".ely-card");
  t.eq(card.classList.contains("ely-hover-bg") && card.classList.contains("ely-press-bg"), true, "the card changes under the mouse and while pressed");
  t.eq(card.style.getPropertyValue("--ely-hover-bg") + " " + card.style.getPropertyValue("--ely-press-bg"), "#efe7d6 #e4d9c3", "to these colours");
  const box = (s) => [...document.querySelectorAll(".ely-column")].find((c) => c.textContent === s);
  // (A colour at some opacity, "#0F1E33/8", may be written as color(srgb ...).)
  const sizes = (e) => cs(e).boxShadow.replace(/(rgba?|color)\([^)]*\)\s*/g, "").split(", ");
  t.eq(sizes(box("Two layers")), ["0px 1px 2px 0px", "0px 8px 24px 0px"], "two shadows");
  t.eq(sizes(box("A ring")), ["0px 0px 0px 1px"], "a spread");
  t.eq(cs(box("Inset")).boxShadow, "rgb(31, 58, 95) 0px 0px 0px 2px inset", "an inset one");
  const dim = [...document.querySelectorAll("p")].find((p) => p.textContent === "Not checked yet");
  t.eq(cs(dim).opacity, "0.5", "opacity");
};

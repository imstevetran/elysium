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
  const dim = [...document.querySelectorAll("p")].find((p) => p.textContent === "Not checked yet");
  t.eq(cs(dim).opacity, "0.5", "opacity");
};

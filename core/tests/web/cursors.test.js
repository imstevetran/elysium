// examples/game/cursors.elyx in the browser: over a menu's button the
// cursor is the pointing hand and the button lightens; elsewhere it's the
// cursor the game chose with game.cursor (a name, or pictures that animate).
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(r))));
export default async (t) => {
  await frames();
  const canvas = document.querySelector("canvas");
  const ctx = canvas.getContext("2d");
  const r = () => canvas.getBoundingClientRect();
  const k = () => canvas.width / r().width;
  // A colour's place, in CSS pixels from the canvas's corner.
  const find = (rgb) => {
    const d = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
    for (let i = 0; i < d.length; i += 4) {
      if (d[i] === rgb[0] && d[i + 1] === rgb[1] && d[i + 2] === rgb[2]) {
        const p = i / 4;
        return [(p % canvas.width) / k() + 6, Math.floor(p / canvas.width) / k() + 6];
      }
    }
    return null;
  };
  const colourAt = ([x, y]) => [...ctx.getImageData(Math.round(x * k()), Math.round(y * k()), 1, 1).data].slice(0, 3);
  const move = async ([x, y]) => {
    canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: r().left + x, clientY: r().top + y, pointerType: "mouse", bubbles: true }));
    await frames();
  };
  const click = async (p) => {
    await move(p);
    const at = { clientX: r().left + p[0], clientY: r().top + p[1], pointerType: "mouse", bubbles: true, button: 0 };
    canvas.dispatchEvent(new PointerEvent("pointerdown", at));
    await frames();
    canvas.dispatchEvent(new PointerEvent("pointerup", at));
    await frames();
  };
  const point = find([231, 111, 81]), grab = find([42, 157, 143]), arrow = find([109, 89, 122]);
  t.eq(!!(point && grab && arrow), true, "the buttons are drawn");
  await move([400, 280]);
  t.eq(canvas.style.cursor, "default", "the game's cursor away from the menu");
  await move(point);
  t.eq(canvas.style.cursor, "pointer", "the pointing hand over a button");
  t.eq(colourAt(point), [235, 137, 112], "the button lightens under the pointer");
  await click(grab);
  await move([400, 280]);
  t.eq(canvas.style.cursor, "grab", "the cursor the game chose");
  await click(arrow);
  await move([400, 280]);
  t.eq(/^url\("assets\/arrow-[12]\.png"\) 0 0, auto$/.test(canvas.style.cursor), true, "a picture for a cursor: " + canvas.style.cursor);
};

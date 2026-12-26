// examples/share_notes.elyx in the browser: share.file downloads the notes.
export default async (t) => {
  const got = [];
  const click = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    if (!this.download) return click.call(this);
    got.push(fetch(this.href).then((r) => r.text()).then((s) => [this.download, s]));
  };
  [...document.querySelectorAll("button")].find((b) => b.textContent === "Share notes").click();
  await new Promise((r) => setTimeout(r, 100));
  HTMLAnchorElement.prototype.click = click;
  t.eq(await Promise.all(got), [["notes.txt", "Oak Lane: two floors, the attic needs a ladder."]], "the notes, downloaded");
  t.eq(t.texts().at(-1), "Shared", "a page gives no path");
};

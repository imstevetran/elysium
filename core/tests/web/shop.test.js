// shop/app.elyx in the browser: its prices and slugs come from pricing.wasm
// (the core module, decision 24), the same numbers as on the phones.
export default async (t) => {
  t.eq(t.texts(), ["2 items, 16.47", "Address: /arion-hud-pro", "Under 5.00: 1"], "at start");
  t.click("Add 2.50");
  t.eq(t.texts()[0], "3 items, 19.22", "after adding");
  // countWhere calls back into the page for each price.
  t.eq(t.texts()[2], "Under 5.00: 2", "the core module called the page's function");
  const field = document.querySelector("input");
  t.type(field, "Café & Bar 2027");
  t.eq(t.texts()[1], "Address: /caf-bar-2027", "after typing");
  t.eq(document.activeElement === field, true, "the field keeps focus while typing");
};

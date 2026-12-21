// long_list.elyx in the browser: the list's 5000 rows are skipped by
// layout and paint until they come near the screen, and still work.
export default async (t) => {
  const rows = document.querySelectorAll(".ely-listview > *");
  t.eq(rows.length, 5000, "rows in the page");
  t.eq(getComputedStyle(rows[4000]).contentVisibility, "auto", "a row far down");
  t.click("Row 4000");
  t.eq(t.texts()[0], "Picked: Row 4000", "after clicking a row far down");
};

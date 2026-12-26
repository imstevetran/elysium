// examples/signup.elyx in the browser: a Form whose fields have labels,
// rules checked by the form module, errors under the fields, and Enter or
// the submit button sending it.
const fields = () => [...document.querySelectorAll("input")];
const errors = () => [...document.querySelectorAll("p.ely-text")].filter((p) => p.style.color).map((p) => p.textContent);

export default async (t) => {
  t.eq(fields().length, 5, "five fields");
  t.eq(fields().map((f) => f.getAttribute("aria-label")), ["Name", "Email", "ZIP code", "Password", "Password again"], "each named by its label");
  t.eq(fields()[2].maxLength + " " + fields()[2].autocomplete + " " + fields()[2].inputMode, "5 postal-code numeric", "the ZIP field's limit and hint");
  t.eq(fields().map((f) => f.type), ["text", "text", "text", "password", "password"], "the passwords are hidden");
  t.eq(errors(), [], "no errors before sending");
  t.eq(!!fields()[0].form && fields()[0].form.tagName, "FORM", "a real form");
  t.eq(t.button("Sign up").type, "submit", "its submit button");
  t.eq([...document.querySelectorAll("label.ely-text")].map((l) => l.textContent), ["Name", "Email", "ZIP code", "Password", "Password again"], "labels");

  t.click("Sign up");
  t.eq(errors(), ["Fill this in.", "Fill this in.", "Fill this in.", "Fill this in.", "Fill this in."], "every field is required");

  t.type(fields()[0], "Ann");
  t.type(fields()[1], "ann@example");
  t.type(fields()[2], "12a4");
  t.type(fields()[3], "abc");
  t.type(fields()[4], "abd");
  t.click("Sign up");
  t.eq(errors(), ["Enter an email address, like name@example.com.", "Use digits only.", "Use at least 8 characters.", "The passwords don't match."], "each broken rule");
  t.eq([fields()[0].getAttribute("aria-invalid"), fields()[2].getAttribute("aria-invalid"), fields()[2].getAttribute("aria-description")], [null, "true", "Use digits only."], "screen readers hear what's wrong");

  t.type(fields()[1], "ann@example.com");
  t.type(fields()[2], "78704");
  t.type(fields()[3], "abcd1234");
  t.type(fields()[4], "abcd1234");
  // Enter in a field sends the form (the browser presses its submit button).
  fields()[4].form.requestSubmit(t.button("Sign up"));
  t.eq(errors(), [], "nothing wrong");
  t.eq(t.texts().includes("Welcome, Ann!"), true, "sent");
};

# Porting a JavaScript or Python package: `elysium port`

`elysium port <package folder>` ports a JavaScript package to Elysium
exactly, with its tests, so the result runs and passes the package's own
tests with no edits by hand, on every target.

```
elysium port node_modules/ms -o ms_ely
elysium test ms_ely/ms_test.ely              # native
elysium test --target js ms_ely/ms_test.ely
elysium test --target dart ms_ely/ms_test.ely
```

It writes `<name>.ely`, the library, and `<name>_test.ely`, its tests.
The library's export is a function with the package's name (`ms.ms("2h")`).
Each file the library requires (`require('./lib/charset')`) becomes a
module of its own, `<name>_libCharset.ely`, imported where it's used; a
file required in a circle stops the port.

A package it depends on (`require('content-type')`) is found as Node
finds it, in a `node_modules` folder beside the file or further up, and
is ported too: its main file becomes `<dependency>.ely` (`contentType.ely`),
its other files `<dependency>_<path>.ely`. `elysium add`
fetches the package's npm `dependencies` into its `node_modules` first
(three levels down at most, each one's license checked like the
package's and kept beside the port), so `elysium add strip-ansi` ports
`ansi-regex` with it. A JSON file
(`require('./db.json')`) becomes a module whose `value` is the parsed data.
`require('path').extname` is Node's own, and so is its `js.extname`.

A test file that imports another file of the package (`import cx from
'../dedupe.js'`, `require('classnames/bind')`) tests that file: it's
ported too, as `<name>_<file>.ely`, and those tests use it. When it can't
be ported, its tests are left out, and the port says why.

`v instanceof Array` (and `RegExp`, `Error`, `Map`, `Set`, `Date`,
`Object`, `Function`) asks each target what it holds; `Object.assign(t,
a, b)` copies the fields onto `t`; `o.toString !== Object.prototype.toString`
asks whether `o` has a toString of its own, and `o.toString()` calls it.

## Exact, not approximate

The port works on the parsed program, not on its text, and keeps
JavaScript's meaning:

- Every value is `Any`, as in JavaScript. Functions are `-> Any`, and a
  function that can throw (or calls one that can) is `throws`.
- Where Elysium and JavaScript differ, the port calls the `js` module, which
  gives JavaScript's meaning on every target: `+` on text and numbers
  (`js.add`), `/` (`js.div`), truthiness in conditions and `||` / `&&`
  (`js.truthy`), `typeof`, `String(x)` and numbers written as JavaScript
  writes them (`js.str`), `parseFloat`, `isFinite`, `Math.round`, and
  regular expressions (`js.exec`).
- A missing argument is `nil`, as in JavaScript (`ms("1m")` is
  `ms.ms("1m", nil)`).
- A parameter the function changes becomes a copy (`options_` and
  `var options`), because Elysium's parameters can't be changed.
- Cases of a `switch` that share a body each get a copy of it.
- Property reads are record reads: `options.long` is `options["long"]`;
  a computed key (`list[i]`, `o[key]`) is `js.get` / `js.set`, which read
  lists by index and records by key as JavaScript does.
- A constructor function and its `F.prototype.m = function` methods
  become functions that take the object first (`F(this_, …)`,
  `F_m(this_, …)`); `new F(a)` is `F_new(a)`, which makes the object
  (`{"__class": "F"}`, so `instanceof` works through `js.instanceOf`) and
  keeps what the constructor returns if it returns an object. A method
  call `x.m(…)` is `F_m(x, …)` when `m` belongs to one class only.
- `var`s are hoisted to the top of their function, as JavaScript does.
- Changes inside expressions (`a[j++] = x`, `while ((m = re.exec(s)))`,
  `x = y = 0`) are written out as statements in the order JavaScript
  runs them; `a || b` with a long left side works it out once first.
- `-`, `*` and comparisons on values that may not be numbers go through
  `js.sub`, `js.mul` and `js.compare` (`undefined - 1` is NaN, `"a" < "b"`
  compares text).

Something it can't carry over exactly stops the port with the file and
line (`index.js:12: a for ... in loop isn't supported yet`), rather than
writing code that is quietly wrong.

## Tests

mocha's `describe` / `it` become `spec` / `feat` (a nested `describe` is
its own `spec`, named by both). expect.js assertions become `expect`:

| expect.js | Elysium |
| --- | --- |
| `expect(a).to.be(b)`, `.to.equal(b)`, `.to.eql(b)` | `expect a == b` |
| `expect(a).to.not.be(b)` | `expect a != b` |
| `expect(a).to.be.ok()` | `expect js.truthy(a)` |
| `expect(a).to.be.a('number')` | `expect (js.typeof(a) == "number")` |
| `expect(fn).to.throwError()` | the function's body in a `try`, then `expect threw` |

node's `assert` works the same way: `assert.equal`, `strictEqual` and
`deepEqual` become `expect a == b`, the `not` forms `!=`, `assert(x)` and
`assert.ok(x)` `expect js.truthy(x)`, and `assert.throws(fn)` the `try`
form. Values a `describe` shares with its tests move to the top of the
file. `it.skip` is left out (mocha counts it pending, not passed).

Test files that build their suites with helpers port too: a function
that calls `describe` (`whenAcceptCharset('UTF-8', function () {…})`) is
expanded where it's called, with its arguments in place of its
parameters, so each suite's title is worked out at port time; a helper
that returns a test body (`it('…', mediaTypesNegotiated(a, b))`) is
expanded into the `feat`. `before(function () { this.x = … })` and the
test's `this.x` become `this_["x"]` in each `feat`, with the `before`
running first: mocha runs a `before` once per suite, here once per test,
which is the same for tests that only read what it sets. With several test files (mocha with no files named runs `test/*.js`)
each becomes `<name>_<file>_test.ely`.

## What ports today

CommonJS modules that export a function (`module.exports = f`, with
`module.exports.x = g` for more), with top-level `var`s and functions; `if`, `switch`, `while`, `return`, `throw new Error(...)`;
string, number, boolean, `null` / `undefined`, array and object literals;
`Math.*`, `JSON.stringify` / `parse`, `String`, `Number`, `parseFloat`,
`isFinite`, `isNaN`, `Number.isFinite`, `parseInt`, regular expressions
(lookaround too, written there or named once at the top) with `.exec`,
`.test` and `.replace`, `toFixed`, `split`, `join`, `map` with a function,
functions as values, bit operators on numbers written out, and the common
string methods.

Ported and passing their own tests on every target:

| Package | Tests |
| --- | --- |
| `ms` 2.1.3 | 49 / 49 |
| `bytes` 3.1.2 | 30 / 30 (3 test files, 143 assertions) |
| `escape-html` 1.0.3 | 30 / 30 (tests from its repository; the package ships none) |
| `negotiator` 0.6.3 | 245 / 245 (5 modules, a class; 4 test files, 3 pending left out) |
| `negotiator` 1.0.0 | 249 / 249 (a function chosen at run time passed as a callback) |
| `media-typer` 1.1.0 | 39 / 39 (named exports only, a constructor without methods; tests from its repository) |
| `content-type` 1.0.5 | 43 / 43 (a global regular expression driven by `lastIndex`; tests from its repository) |
| `type-is` 2.0.1 | 52 / 52 with its dependencies from `node_modules`: `content-type` 1.0.5, `media-typer` 1.1.1, `mime-types` 3.0.2 and `mime-db` 1.54.0 (a 200 KB JSON file); tests from its repository |
| `leven` 4.1.0 | 3 / 3 (`Array.from`, a key written before the value that changes it) |
| `base64-js` 1.5.1 | 6 / 6 (typed arrays, `String.fromCharCode`) |
| `hex-rgb` 5.0.0 | 3 / 3 (`Number.parseInt`) |
| `strip-ansi` 8.0.0 | 11 / 11 with `ansi-regex` 6.6.0 (`String.raw`, a regular expression as a value) |
| `classnames` 2.5.1 | 16 / 16 of `index.js`'s (`f.apply(null, list)` of a function that reads `arguments`, an object's own `toString`); `bind.js` and `dedupe.js` don't port yet, so their tests are left out |

`for` loops port to `while` (a `continue` runs the update first), and
`match.index` after `re.exec(text)` to `js.search`.

`null` and `undefined` (decision 32): Elysium has one `nil`, JavaScript
two. `undefined` (and a missing key) ports as `nil`; `null` as
`js.nullValue()`, the record `{"__js": "null"}`, which `js.str` writes
`null`, `js.number` reads as 0 and `js.truthy` finds false. `x == null`
becomes `js.nullish(x)`, true for both.

A module of named exports only (`exports.parse = parse`) ports as a module
of those functions (`mediaTyper.parse(x)`). A function used with `new`
is a constructor even with no prototype methods.

`try { } catch (err) { } finally { }` ports to Elysium's own; what the
`try` throws is caught, so a function whose `catch` handles everything
isn't `throws` (a `catch` that throws again is). `err.message` there is
the exception's message.

A regular expression with `g` or `y` keeps its `lastIndex` as JavaScript
does: `re.exec(text)` starts there and moves it on (`js.execFrom`), and
`m.index` is where that match started. `obj.f(x)`, where `f` isn't a
method of the package's classes or of JavaScript's own values, calls the
function kept in `obj.f` (missing arguments are `undefined`, extra ones
dropped).

In the tests, `assert.throws(f, /re/)` also checks the error's message
against `/re/` (the message only: the error's type isn't kept), `f.bind(null, x)`
there is the call `f(x)`, and `items.forEach(function (x) { it(...) })`
over an array written out in the tests writes the `it`s once per item
(`JSON.stringify(x)` in a title is worked out while porting). `require('deep-equal')` in
the tests is the same comparison as `assert.deepEqual`.

A function of the package used as a value (`cond ? function ... : compareSpecs`)
becomes a lambda that calls it; any other callback is passed as it is.

`exports.types = {}` is a variable of the module (`exports.types` inside
it, `mime.types` from another), and a call at the top level
(`populateMaps(...)`) runs when the module loads. `module.exports.is =
typeis` exports `is` too. A function that reads `arguments` gets every
argument it was called with as a list, last (`arguments_`); calls pass
it. Default parameters (`source = 'default'`), `const [a, b] = list`,
`a?.b` and `a?.m(x)` (when `a` is safe to read twice), `Array.isArray`,
`new Array(n)` and `Array.prototype.slice.call(xs, i)` port too. A
`switch` with no `default` gets an empty `else`.

Template strings (`` `${n} items` ``) join their text and each value as
JavaScript writes it in text (`String(x)`, so `null`, `undefined`, `1,2`).
Tagged templates don't port yet.

ES modules port as the CommonJS they mean: `import x from './y.js'`,
`import { a, b as c } from './y.js'` (and `const { a } = require('./y')`),
`export function`, `export const`, `export { a }` and `export default`.
A package with only an `exports` entry (no `main`) is found through it.
Functions held in variables (`const f = function () {}`, and arrows at a
module's top, `const f = (a) => a + 1`) port as functions.

Not yet: `export * from` and `export { a } from` (passing on another
module's names), `class` syntax, and changes inside an `else if` or `for`
test.

## Python packages

`elysium port <folder>` ports a Python package the same way: a folder with
`pyproject.toml`, `setup.py` or `setup.cfg`, whose code is in
`<name>/__init__.py` (and the other files of that folder), `src/<name>/`,
or `<name>.py`. `elysium add pypi:<name>` fetches the package's source
from PyPI (the sdist, which has its tests), checks its license the same
way (PyPI's license expression, its classifiers, or its license text), and
ports it into `elysium_modules/`. `elysium port-py file.py` ports one file.

Each Python module becomes an Elysium module: the package's own is
`<name>.ely`, and `<name>/util.py` is `<name>_util.ely`, imported where
the Python imports it (`from .util import words`). The tests (`tests/test_*.py`,
written for pytest) become `spec` blocks with a `feat` for each test
function, or each method of a `Test` class; `assert` is `expect`,
`@pytest.mark.parametrize` runs the test for each case, and
`with pytest.raises(E, match=...)` checks the exception's class and message.

As with JavaScript, every value is `Any` and the `py` module gives Python's
meaning on every target:

| Python | In the port |
| --- | --- |
| `if x:`, `and`, `or`, `not` | `py.truthy`: `None`, `False`, `0`, `""` and empty lists, dicts and sets are false; `a or b` gives a or b itself |
| `+`, `*`, `//`, `%`, `**` | `py.add` (lists and text join), `py.mul` (text and lists repeat), `py.floordiv` and `py.mod` (round down, as Python does), `py.pow` |
| `xs[-1]`, `xs[1:3]`, `s[::-1]` | `py.getitem` and `py.slice`: negative places count from the end; an `IndexError` past the end |
| `{k: v}`, `set()` | A dict with any key, kept in the order added; a set |
| `str()`, `repr()`, f-strings, `.format`, `%` | Python's text: `None`, `True`, `'quoted'` text in lists, `{:>8.2f}`, `%5d` |
| text, list and dict methods | `split`, `strip`, `join`, `replace`, `startswith`, `title`, `zfill`, `append`, `pop`, `sort(key=, reverse=)`, `get`, `items`, `setdefault`, `update`... |
| `class C(Base):` | A class with its methods, `super().m()`, `@property`, `@staticmethod`, `@classmethod`, and `__init__`, `__len__`, `__repr__`, `__eq__`, `__lt__`, `__getitem__` and the other dunder methods Python calls itself |
| `raise`, `try` / `except E as e` / `else` / `finally` | Python's exception classes (`ValueError` and the rest, and the package's own subclasses), matched with `isinstance` |
| `re` | `search`, `match`, `fullmatch`, `findall`, `finditer`, `sub` (a template or a function), `split`, `compile` and its methods, named groups, `IGNORECASE`, `MULTILINE`, `DOTALL`, `VERBOSE` |
| builtins | `len`, `range`, `enumerate`, `zip`, `sorted`, `reversed`, `min`, `max`, `sum`, `any`, `all`, `isinstance`, `int`, `float`, `round` (ties to even), `abs`, `chr`, `ord`, `print`... |

A call the port can resolve (a function of the package, a builtin, `re`
or `math`) is direct, with keyword arguments and defaults put in place. A
function used as a value (a `key=`, a callback) is a lambda that sorts its
arguments out itself, so `*args`, `**kwargs`, keywords and defaults work
there too. Statements a module runs when it loads (filling a table, say)
run once, before the first of its functions.

What doesn't port yet stops the port with the file and line: generators
(`yield`), `async`, `with` (other than `pytest.raises`), decorators other
than those above, `match`, pytest fixtures, and modules of Python's own
other than `re`, `math`, `string` and `sys` (`typing` and `__future__`
imports are left out, since they change nothing at run time). Whole numbers
past 2^53 stop it too: every target keeps them exactly only up to there.
A float that is a whole number (`1.0`) prints as `1` on the web, where
JavaScript has one kind of number.

Ported and passing their own tests on every target:

| Package | Tests |
| --- | --- |
| `textkit` (the porter's own test package, `tests/porter_py/textkit`) | 10 / 10 (two modules, a class with a base and a property, its own exception, `re`, parametrized tests) |

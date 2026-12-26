# Elysium Syntax Reference

> **Core Philosophy**  
> Write code that reads like a clear explanation, not a cryptic incantation. The language handles memory, type inference, and common patterns automatically, but gives you full power when you need it.

---

## 1. General Syntax Rules

- **Statement‑oriented, block‑based** (indentation or braces).
- **Method calls**: `object.method(args)` — always unambiguous.
- **Variable declaration**: `let name = value` (immutable), `var name = value` (mutable).
- **Comments**:
  - `//` line comment
  - `///` doc comment (or `! Summary:`) — enforced by compiler for production code.

---

## 2. Variables & Mutability

```elysium
let name = "Alice"        // immutable
var count = 0             // mutable
count = count + 1

only let data = fs.readFile("data.txt") ?? ""   // exclusive ownership (no aliasing)
```

| Keyword | Semantics                              |
| ------- | -------------------------------------- |
| `let`   | Immutable binding                      |
| `var`   | Mutable binding                        |
| `only`  | Exclusive ownership (compile‑time checked) |

A `let` or `var` at the top of a file belongs to the whole file: its
functions can use it, and it's set up when the program starts (for an
imported file, before the importing file's code runs). The file's other
top-level statements are its program; `elysium test` doesn't run them.

```elysium
var visits = 0
func visit() { visits = visits + 1 }
```

---

## 3. Functions

```elysium
// Basic function
func add(a: Int, b: Int) -> Int {
    a + b
}

// Single-expression body on one line
func twice(x: Int) -> Int { x * 2 }

// Lambda
let square = (x) -> x * x
let cube = { x -> x * x * x }

// Rest parameter
func average(...values: Float) -> Float {
    var total = 0.0
    for v in values { total = total + v }
    total / values.length
}

// Generic function
func identity<T>(x: T) -> T { x }
```

### Function syntax

``` no-run
func name(param: Type, ...) -> ReturnType { body }
func name(param: Type, ...) -> ReturnType => expression   (alternate single‑expr form)
```

- Parameters are **name: Type**.
- Return type follows `->`.

---

## 4. Control Flow

### 4.1 `if` / `else`

```elysium
let age = 20
let total = 150
let hour = 9

// Statement form
if age >= 18 {
    print("Adult")
} else {
    print("Minor")
}

// Expression form (returns a value)
let status = if age >= 18 { "adult" } else { "minor" }
let discount = if total > 100 { 0.1 } else { 0.0 }
let greeting = if hour < 12 { "Good morning" } else { "Good afternoon" }
```

**`if … then` expression** — reads like natural English:

```
if Condition then Expression1 else Expression2
if Condition then Expression1   // else → nil / Option
```

- Both branches must be of compatible types.
- The `then` keyword is mandatory (avoids ambiguity with statement `if`).

### 4.2 `for` loops

```elysium
for item in [1, 2, 3, 4] {
    print(item)
}

for i in 1...5 {        // inclusive range: 1,2,3,4,5
    print(i)
}

for i in 1..5 {         // exclusive range: 1,2,3,4
    print(i)
}
```

### 4.3 `while` loops

```elysium no-run
while condition {
    // body
}
```

### 4.4 `match` (Pattern Matching)

```elysium
// match value {
//     case pattern => expression
//     case pattern => expression
// }

func parseNumber(s: String) -> Result<Int, String> {
    let n: Int? = string.toInt(s)
    if n != nil { ok(n ?? 0) } else { err("invalid number: " + s) }
}

func main() {
    match parseNumber("42") {
        case ok(num) => print(num)
        case err(msg) => print("Error: " + msg)
    }
}
```

---

## 5. Types

### 5.1 Primitive Types

| Type     | Description  |
| -------- | ------------ |
| `Int`    | Integer: `42`, or in hex and binary `0x2A`, `0b0010_1010` |
| `Float`  | Floating‑point |
| `Bool`   | Boolean      |
| `String` | Text string  |
| `Char`   | Single character |

### 5.2 Compound Types

| Type                       | Syntax / Example               |
| -------------------------- | ------------------------------ |
| Record / Struct            | `{ name: String, age: Int }`   |
| Enum (Algebraic Data Type) | `enum Option<T> { Some(T), None }` |
| Array                      | `[T]`, e.g. `[Int]`            |
| Tuple                      | `(Int, String)`                |
| Union                      | `Int | String`                 |
| Option                     | `T?` (sugar for `Option<T>`)   |
| Result                     | `Result<T, E>`                 |

### 5.3 Type Aliases

```elysium
typealias Name = String
```

### 5.4 Generics

```elysium
func identity<T>(x: T) -> T { x }

func first<T>(arr: [T]) -> T? {
    if arr.isEmpty { nil }
    else { arr[0] }
}
```

A type annotation can give a generic type its arguments: `Task<Int>`,
`Result<Int, String>`, `Option<String>` (the same as `String?`), and
`Array<Int>` (the same as `[Int]`).

```elysium
func count() -> Int { 3 }

var job: Task<Int> = spawn count()
```

### 5.5 Pattern Matching on Enums

```elysium
enum Shape {
    Circle(radius: Float)
    Rectangle(width: Float, height: Float)
}

func area(shape: Shape) -> Float {
    match shape {
        case Circle(radius) => 3.14159 * radius * radius
        case Rectangle(w, h) => w * h
    }
}
```

---

## 6. Classes / Records

Elysium supports both named classes and inline record literals.

### 6.1 Classes

```elysium
class Car {
    let make: String          // set once, when the car is made
    var miles: Int            // can change
    private let vin: String   // only Car's own methods can use it

    func drive(km: Int) -> Int {
        miles = miles + km    // fields can be used by name inside methods
        miles
    }

    func describe() -> String {
        make + " with " + miles + " km"
    }

    func tour() -> String {
        drive(100)            // so can the other methods (self.drive)
        describe()
    }
}

let car = Car("Volkswagen", 1200, "WVW...")   // without `init`, the fields in order
car.drive(30)
print(car.describe())
```

With an `init`, making one takes `init`'s parameters, and `init` sets the
`let` fields:

```elysium
class Point {
    let x: Int
    let y: Int
    init(x: Int, y: Int) {
        this.x = x
        this.y = y
    }
}
let p = Point(1, 2)        // or Point.new(1, 2)
```

A field can start with a value. Making one then skips it (and an `init`
sets it first, before its own body):

```elysium
class Device {
    let name: String
    var on: Bool = false
}
let fan = Device("fan")    // fan.on is false
```

The compiler checks classes like everything else: the values given when
making one, field and method names (`a Car has no method fly. It has:
describe, drive`), argument types, `private` members used from outside, and a
`let` field changed anywhere but `init`.

### 6.2 Interfaces

An interface lists methods (what each takes and gives, without a body). A
class that says it meets one (`class Square: Shape`) must have them all, and
can then be used wherever that interface is expected:

```elysium
interface Shape {
    func area() -> Float
    func name() -> String
}

class Square: Shape {
    let side: Float
    func area() -> Float {
        side * side
    }
    func name() -> String {
        "square"
    }
}

func describe(s: Shape) -> String {
    "a " + s.name() + " of " + s.area()
}

print(describe(Square(2.0)))   // a square of 4.0
```

The compiler checks it: a missing method (`Square says it meets Shape, but
it has no method area`), a method with other types, a class passed where an
interface is expected without saying it meets it, and a method an interface
doesn't list called through it. A class can meet several:
`class Square: Shape, Named`. Nothing is made from an interface itself.

A class or interface from a file imported with a name is written with that
name in front, in types too:

```elysium no-run
import "./shapes.ely" as shapes

class Disc: shapes.Shape { ... }
func widest(boxes: [shapes.Box]) -> shapes.Box { ... }
```

A file imported from several places (by the program and by a file it
imports) is loaded once: its variables are one set, shared by all of them.

### 6.3 Record Literals (Dictionary-like Values)

Inline key-value records can be created with `{ key: value }` syntax (desugared to `json.buildObject`):

```elysium
let point = { "x": 10, "y": 20 }
let name = "Alice"
let person = { "name": name, "age": 30 }

// Access fields
print(point["x"])    // "10"
```

Records are serialized to JSON strings at runtime. For mutable key-value storage backed by string handles, use the `dict` module (see §7.5).

---

## 7. Error Handling

### 7.1 Try / Catch / Finally

```elysium
func performRiskyOperation() throws {
    throw "network down"
}

func main() {
    try {
        performRiskyOperation()
    } catch e {
        print("It failed: " + e)
    } finally {
        print("cleaning up")
    }
}
```

### 7.2 exception Type

The built-in `exception` type represents an error with a message and stack trace. It's available both as a constructor (for creating error values) and as a module (for accessing the message, stack trace, etc.):

```elysium
let ex = exception.create("Something went wrong")
print(exception.message(ex))      // "Something went wrong"
print(exception.stackTrace(ex))   // where it was made (several lines)
```

Available methods on `exception`:

| Method                             | Description                              |
| ---------------------------------- | ---------------------------------------- |
| `exception(message: String)`       | Create an exception with a message       |
| `exception(message, stackTraceLimit: Int)` | Create with custom stack trace depth |
| `ex.message`                       | Get the exception message                |
| `ex.stackTrace`                    | Get the stack trace string               |

Every target captures a stack trace at the point of creation.

### 7.3 `throw` — Raising Exceptions

**Syntax**:
```
throw <expr>
```

**Semantics**:
- `throw` raises the given expression as an exception.
- A function that can throw says so with `throws`, and the compiler checks it:
  `throw`, and every call to a `throws` function, must be inside a `throws`
  function or a `try` block. `main` may be `throws`: an uncaught throw ends
  the program.
- A lambda can throw too, and its type says so: a lambda whose `throw` (or
  call to a `throws` function) isn't caught inside it is a *throwing
  function*, and calling it must be handled like any `throws` call. It may
  run later than where it's written, so a `try` around the place it's written
  doesn't cover it. A parameter that takes one says so:
  `func retry(times: Int, work: () throws -> Nil) throws`; a throwing
  function passed to a parameter without `throws` is an error.
- `map`, `filter`, `reduce` and the other list methods that take a function
  throw when that function does (like Swift's `rethrows`): `names.map((n) ->
  parse(n))` needs handling only if `parse` throws.
- A throw goes to the nearest `catch`, on every target. One that nothing catches prints `Uncaught: <value>` and the program stops with a failure code.

**Examples**:
```elysium
func load(path: String) throws -> String {
    if path == "" {
        throw exception.create("no path given")
    }
    fs.readFile(path) ?? ""
}

func main() {
    try {
        print(load("notes.txt"))
    } catch e {
        print("couldn't load: " + exception.message(e))
    }
}
```

### 7.4 Result Type & `?` Propagation

```elysium
func parseNumber(s: String) -> Result<Int, String> {
    let n: Int? = string.toInt(s)
    if n == nil {
        return err("invalid number: " + s)
    }
    return ok(n ?? 0)
}

// Propagating an error with ?
func doubled(s: String) -> Result<Int, String> {
    let n = parseNumber(s)?   // returns early if it's an err
    ok(n * 2)
}

func main() {
    match parseNumber("42") {
        case ok(num) => print(num)
        case err(msg) => print("Error: " + msg)
    }
    print(doubled("x"))
}
```

A `Result` can't be ignored: `parseNumber("x")` on its own line is a compile
error. Handle it with `match`, pass it on with `?`, or write `let _ = ...` to
discard it on purpose.
A function's last value is what it gives back, so `ok(...)` or `err(...)` (or
an `if` / `match` choosing between them) can end a function returning a
`Result` without `return`. At the end of `main` nothing receives it, so there
it's still an error.

### 7.4 `unique` — Unique Identifiers (like JS Symbol)

The built-in `unique` type represents a guaranteed-unique token, similar to JavaScript's `Symbol`. It works both as a constructor and as a type for `is` checks:

```elysium
// Anonymous unique (no description)
let id = unique()

// Named unique (like Symbol("myKey"))
let key = unique("myKey")
```

**Key properties**:

| Feature                 | Description                                     |
| ----------------------- | ----------------------------------------------- |
| `unique()`              | Create an anonymous unique token                |
| `unique("desc")`        | Create a named unique token                     |
| `x is unique`           | Check if a value is a unique                    |

- Every call to `unique()` creates a brand-new, distinct token.
- Two `unique` values are **never equal**, even if created with the same description.
- The `is` operator can check whether a value is a `unique`.
- Useful for protocol discriminants, property keys, and type-level branding.

```elysium
let a = unique("key")
let b = unique("key")
print(a == b)  // false — each unique is distinct

let iter = unique("iterator")
if iter is unique {
    print("iter is a unique")
}
```

### 7.5 Built-in Modules

Elysium has built-in modules called with dot syntax: `fs.readFile(path)`,
`math.sqrt(2.0)`. Every function has a real type, and the compiler checks
each call, on every target:

- Yes/no answers are `Bool`: `set.has(s, "apple")`, `fs.exists(path)`.
- Lists are lists: `set.values(s)` is a `[String]`, `string.split(s, ",")` a `[String]`.
- Something that may be missing is optional (`T?`): `env.get("HOME")` is a
  `String?`, `fs.readFile(path)` is `nil` when the file can't be read,
  `string.toInt("12")` is an `Int?`. Give a default with `??`, or check for `nil`.
- `math` takes and gives numbers: `math.abs(-3)` is an `Int`, `math.abs(-3.5)` a `Float`.

A misspelled function, a wrong argument or a wrong count is an error that
lists what the module has:

```elysium no-run
fs.readFil("a.txt")     // error: `fs` has no function `readFil`. It has: readFile, writeFile, ...
fs.readFile()           // error: `fs.readFile` takes 1 argument, but this call gives 0
let text: String = fs.readFile("a.txt")         // error: this may be nil (String?)
let text = fs.readFile("a.txt") ?? ""           // fine
```

The complete list of functions and their types is in
`core/src/middle/stdlib.rs` (and, for the modules written in Elysium, `core/src/std`). The common ones:

| Module | Functions |
|--------|-----------|
| `big` | Big numbers, exact on every target (written in Elysium, no import): `big.of(n)`, `big.parse(text) → Integer?`, `big.parseBase(text, 16)`, `big.factorial(n)`; an `Integer` has `plus`, `minus`, `times`, `div` and `rem` (toward zero, as `Int`), `floorDiv` and `mod` (rounded down), `pow(n)`, `gcd`, `sqrt`, `compareTo`, `equals`, `lessThan`, `toString`, `toBase(16)`, `toInt → Int?`, `toFloat`. `big.decimal("19.99") → Decimal?` and `big.decimalOf(n)`: a `Decimal` has `plus`, `minus`, `times`, `div(other, places, mode)`, `round(places, mode)` (modes `"halfEven"`, `"halfUp"`, `"halfDown"`, `"up"`, `"down"`, `"ceiling"`, `"floor"`), `compareTo`, `equals`, `toString`. See `examples/big_numbers.ely` |
| `compress` | gzip, zlib and raw DEFLATE, the same bytes on every target (written in Elysium, no import): `gzip(bytes) → [Int]`, `gunzip(bytes) → [Int]?` (nil when it isn't gzip or is damaged), `zlib`/`unzlib`, `deflate`/`inflate`, `gzipText(text)` and `gunzipText(bytes) → String?`, `crc32(bytes)`, `adler32(bytes)`. See `examples/compress.ely` |
| `memcache` | caching (written in Elysium, no import): `local(capacity) → Cache` keeps values in the program's memory (`set(key, value, seconds)` with 0 for no expiry, `get(key) → Any?`, `has`, `delete`, `remember(key, seconds, () -> value)`, `size`, `clear`), dropping the least recently used when full; `connect("host:port") → Client` talks to a memcached server (`set`, `add`, `replace`, `append`, `prepend`, `get → String?`, `getMany(keys)` (a record), `delete`, `incr`/`decr → Int?`, `touch`, `flush`, `version`, `close`). See `examples/memcache.ely` |
| `tcp` | a connection to another program: `connect("host:port", waitMs?) → Int?`, `send(conn, bytes) → Bool`, `receive(conn, waitMs?) → [Int]?` (what arrived; `[]` when the other end closed, `nil` after the wait), `close(conn)`. Natively, on Node and in Flutter apps on a computer |
| `timer` | A function later or again and again, the same on every target (no import): `after(ms, f) → Int`, `every(ms, f) → Int`, `cancel(id)`. They run on the program's own thread when it waits (between events, requests or frames); a program waits for its timers before it ends, as Node does. In an app, the screen draws again after each run, so a timer can change what it shows: start one with a view's `onAppear`. See `examples/timer.ely` |
| `sql` | Databases, the same code for SQLite and PostgreSQL (no import): `open(path) → Database?` opens a SQLite file (`":memory:"` for one that lives while the program runs; built in natively, Node's own on Node, the system's in Flutter apps), and `open("postgres://user:password@host:5432/db")` connects to a PostgreSQL server (the `postgres` module); `lastError` says why an open failed. A `Database` has `query(sql, values) → [Any]?` (rows as records), `one(sql, values) → Any?`, `run(sql, values) → Any?` (`{changes, lastId}`), `exec(sql) → Bool`, `transaction(() -> Bool)`, `error()`, `close()`, `createTable(name, {"col": "type"})` (the type `"id"` is a key the database counts up, on both), `dropTable(name)`, `migrate([steps])` (each step's SQL runs once, in order, in a transaction of its own; the database remembers how many ran), and `table(name)`, a query built a step at a time: `where(col, op, value)`, `whereRaw(sql, values)`, `whereIn`, `whereNull`, `join(table, "a.id", "b.aId")`, `leftJoin`, `groupBy(col)`, `orderBy(col, "asc" \| "desc")`, `limit`, `offset`, `select([cols])` (`table.col` for a joined table's), `selectRaw("COUNT(*) AS n")`, then `all()`, `first()`, `find(id)`, `count()`, `insert(record) → Int?`, `insertMany(records)`, `update(record) → Int?`, `delete() → Int?`. `?` stands for each value, always bound, never pasted into the SQL. See `examples/sql.ely` |
| `postgres` | A PostgreSQL client written in Elysium, over `tcp` (no import; `sql.open` uses it): `connect(url) → Connection?` signs in with SCRAM-SHA-256, MD5 or a plain password (`lastError` says why it couldn't); a `Connection` has `query(sql, values) → [Any]?`, `run(sql, values) → Any?` (`{changes, rows}`, the rows of a `RETURNING`), `exec(sql) → Bool`, `error()`, `close()`. Values are bound ($1, $2, ... from `?`); integers, floats and booleans come back as numbers and `true`/`false`, `bytea` as bytes, `numeric` as exact text (`big.decimal` reads it). Also `parseUrl`, `numbered`, `base64`, `unbase64` |
| `hash` | Hashes of bytes, the same on every target (no import; written in Elysium): `sha256(bytes)`, `sha1(bytes)`, `md5(bytes)`, `hmac(key, message)` (HMAC-SHA-256), `hmacWith("sha1" \| "md5" \| "sha256", key, message)`, `pbkdf2(password, salt, iterations, length)`, `hex(bytes)`. Bytes are `[Int]` (`string.toBytes(text)`). See `examples/hash.ely` |
| `console` | `print`, `write` (no line break), `log`, `info`, `debug`, `warn`, `error`; `readLine → String?` (a line typed or piped in, `nil` at the end), `readAll → String` |
| `string` | `length`, `toUpper`, `toLower`, `trim`, `contains`, `startsWith`, `endsWith`, `indexOf`, `substring`, `replace`, `replaceAll`, `split → [String]`, `toInt → Int?`, `toFloat → Float?`, `sha256`, `hmac(data, key, "hex" \| "base64" \| "base64url")`, `base64Encode`/`base64Decode → String?`, `base64urlEncode`/`base64urlDecode → String?`, `hexEncode`/`hexDecode → String?`, `pbkdf2(password, salt, rounds)`, `uuid`, `toBytes → [Int]` (its UTF-8 bytes) and `fromBytes([Int]) → String?` (nil when they aren't UTF-8) |
| `regex` | the pattern comes first: `test(p, s) → Bool`, `match(p, s) → String?`, `matchAll → [String]`, `search → Int`, `replace(p, s, with)`, `split → [String]` |
| `math` | `abs`, `min`, `max`, `floor`, `ceil`, `round`, `sqrt`, `pow`, `log`, `log2`, `log10`, `sin`, `cos`, `random`, `sum([…])`, `mean([…])`, `dot`, `cosineSimilarity`, `euclidean` |
| `fs` | `readFile → String?`, `writeFile`, `readBytes → [Int]?` and `writeBytes(path, [Int])` (a file's bytes, each 0 to 255: a picture, a sound), `exists → Bool`, `remove → Bool` |
| `env` | `get → String?`, `has → Bool`, `set`, `args → [String]` (the program's arguments: `elysium run app.ely -- a b`, or a built program's own), `flags(switches?)` (them as a record, as npm's minimist reads them: `--out=x` and `--out x` are `"x"`, a lone `--verbose` is `true`, `--no-color` is `false`, `-abc` is `a`, `b` and `c` true, plain ones are in `_`; names in `switches` never take the next word) |
| `datetime` | `now → Int` (Unix seconds), `fromTimestamp → String`, `year`, `month`, `day`, … |
| `set` | `create`, `add`, `has → Bool`, `delete → Bool`, `values → [String]`, `length → Int`, `union`, `intersection`, `difference`, `subset → Bool` |
| `dict` | `create → Dict`, `set`, `get`, `has → Bool`, `delete → Bool`, `keys → [String]`, `values`, `length → Int`, `clear` |
| `json` | `parse(text)`, `stringify(value) → String`, `get(value, "a.0.b")` (a path; `nil` when missing), `buildObject(k, v, …)`, `buildArray(…)`, `buildMessage(role, content)` |
| `http`, `transport` | `request(method, url, headers?, body?) → String?`, `get`, `post`, …; `nil` when the request fails |
| `gpio` | a board's pins: `output(pin)`, `input(pin, pull?)`, `write(pin, on)`, `read(pin) → Bool`, `analogRead(pin) → Int`, `pwm(pin, duty)`; a Raspberry Pi's natively (Linux's GPIO device), an ESP32's with `--target arduino`, `ELYSIUM_GPIO=sim` to run without a board |
| `wifi` | `connect(name, password?) → Bool`, `connected() → Bool`: an ESP32 joins Wi-Fi (`--target arduino`); a computer is on its own network, so both are `true` there |
| `mqtt` | `publish(broker, topic, message, retain?, qos?) → Bool`, `receive(broker, topic, waitMs?) → String?`: messages through an MQTT broker (QoS 0, or 1 to wait for the broker to confirm; `mqtts://` for TLS), on every target |
| `bits` | `and(a, b)`, `or(a, b)`, `xor(a, b)`, `not(a)`, `shiftLeft(a, n)`, `shiftRight(a, n)` (keeps the sign), `signed(value, width)` (a two's-complement number of `width` bits): an Int's bits, 64 of them, on every target |
| `spi` | `transfer(chip, bytes, speedHz?, mode?) → [Int]`: a device on a Raspberry Pi's or an ESP32's SPI bus (one byte back for each sent) |
| `i2c` | `write(address, bytes)`, `read(address, count) → [Int]`, `readRegister(address, register, count) → [Int]`: sensors on a Raspberry Pi's or an ESP32's I2C bus |
| `image` | pictures made in code, saved as PNG files (written in Elysium: `core/src/std/image.ely`): `new(w, h) → Image` (see-through), `set(img, x, y, "#rrggbb")`, `setRgba(img, x, y, r, g, b, a)`, `get → String` (`"#rrggbbaa"`), `getRgba → [Int]`, `rect(img, x, y, w, h, color)`, `fill(img, color)`, `png(img) → [Int]` (the file's bytes), `savePng(img, path) → Bool`. A game's materials, icons and charts. See `examples/picture.ely` |
| `input` | controls in a game, from keyboards, mice, controllers and joysticks alike (written in Elysium: `core/src/std/input.ely`): `bind(action, ["Space", "pad:A", "Ctrl+S", "Down, Right, pad:A"])`, `axis(name, negative, positive)`, `pressed(action) → Bool`, `down → Bool`, `value → Float`, `rebind`, `nextPress → String?`, `bindings`, `load`, `devices → [InputDevice]`, `simulate(control, amount)`, `tick(seconds)` (UI.md, "Controls") |
| `server` | `listen(port, handler)`, `text(t, status?)`, `html`, `json(v, status?)`, `response(status, body, headers?)`, `file(path)`, `route(pattern, path)` (see 7.7) |

Values from outside the program (parsed JSON, a `dict` entry) have the type
`Any`: the compiler doesn't check what's inside, so give them a type when you
use them (`let n: Int = dict.get(d, "count")`).

#### Strings and lists have methods

The `string` functions are also methods, with the string first:
`name.trim()`, `line.split(",")`, `token.startsWith("ely_")`. Lists have
`length`, `isEmpty`, `push`, `pop → T?`, `first → T?`, `last → T?`,
`contains`, `indexOf`, `map`, `filter`, `find → T?`, `any`, `all`, `forEach`,
`reduce`, `join`, `reversed`, `sorted`, `slice`, `concat`, `insert`, `remove`.
These are checked too: `[1, 2].push("a")` is an error.

Numbers have methods too, checked the same way:

- `Int`: `toString()`, `toFloat()`, `abs()`, `min(n)`, `max(n)`
- `Float`: `toString()`, `toInt()` (drops the fraction), `round()` (halves
  away from zero), `floor()`, `ceil()` (these four give an `Int`), `abs()`,
  `min(x)`, `max(x)`, `isNaN()`

`(2.5).round()` is `3` and `(-2.5).round()` is `-3` on every target. Making a
whole number of NaN, an infinity or a decimal too big for an `Int` stops the
program (`can't make a whole number of Infinity`).

An `Int` that grows past what the target holds exactly stops the program
rather than giving a wrong answer: `whole number too big: 21 *
2432902008176640000`. Natively and on Dart that is past 2^63; on the web and
Node, where numbers are JavaScript numbers, it is past 2^53
(9,007,199,254,740,991), so a program that needs bigger whole numbers stops
there first.

---

### 7.6 Platform Code: `expect` and `actual`

An API that works differently on each target (files, Bluetooth, the camera)
is declared once with `expect`, and given a body per target with `actual`.
Shared code calls it like any function and never checks the platform itself.

```elysium
expect func storageDir() -> String

actual(js) func storageDir() -> String {
    env.get("TMPDIR") ?? "/tmp"
}

actual(native) func storageDir() -> String {
    "/tmp"
}
```

- Building for a target uses that target's `actual`. If there isn't one, the
  build says which function is missing and for which target.
- Each `actual` must match its `expect` exactly: the same parameter types,
  return type, `async` and `throws`.
- `actual(js, native)` gives one body to several targets.
- `elysium check` checks every `actual` body.
- The targets today are `native` and `js`.

---

### 7.7 Serving HTTP: `server`

`server.listen(port, handler)` answers HTTP requests until the program is
stopped. The handler is a plain function from a request to a reply, so its
specs call it directly, with no server running.

```elysium
/// Summary: The reply to one request.
func handle(req: Any) -> Any {
    let path: String = req.path
    if path == "/" {
        return server.html("<h1>Hello</h1>")
    }
    let user = server.route("/users/:id", path)
    if user != nil {
        return {"id": user.id}
    }
    nil
}

func main() {
    server.listen(8080, handle)
}
```

- The request is `{method, path, query, headers, body}`. `path` is decoded, `query` and `headers` are records of text, and header names are lower case.
- The reply is what the handler gives:
  - text is a `200` in `text/plain`;
  - `nil` is a `404`;
  - a record or a list is sent as JSON;
  - `server.text`, `server.html` and `server.json` take a status after the body; `server.response(status, body, headers)` sets everything; `server.file(path)` sends a file with its type, or gives `nil` (so a `404`) when it isn't there.
- `server.route("/users/:id", path)` gives `{"id": "42"}` for `/users/42` and `nil` for any other path. A last `*` takes the rest: `/files/*` gives `{"*": "a/b.txt"}`.
- An error the handler throws is a `500` with its message; the server keeps going.
- Port `0` takes a free port. The program prints `Listening on http://localhost:<port>`.
- Natively and on Node and Dart, the same requests get the same replies. Many connections are open at once, and a slow or silent client holds up no one. A plain `func` handler runs for one request at a time; an `async func` handler that waits (`wait`, `http.*`, `await`) lets other requests be answered meanwhile (section 9). A server listens only on this computer (`127.0.0.1`); `server.listen({"port": 8080, "host": "0.0.0.0"}, handle)`, or the `HOST` environment variable, opens it to other machines. For HTTPS, give a record in place of the port: `server.listen({"port": 443, "host": "0.0.0.0", "cert": "cert.pem", "key": "key.pem"}, handle)` (PEM files; WebSockets become `wss://`).
- WebSockets: `server.listen(port, handle, live)`. A request that asks for one becomes a socket kept open, and `live` gets `{kind: "open" | "message" | "close", id, path, text}`; text it gives back for a message goes to that socket. `server.send(id, text)`, `server.broadcast(text)` (gives how many got it) and `server.close(id)` work anywhere in the program.

## 8. Memory Model

- **Automatic Reference Counting (ARC)** with optional ownership annotations (like Swift / Val).
- No garbage collection pause; deterministic deletion.
- `weak` and `unowned` references to break cycles.
- `only let` for exclusive ownership (no aliasing, compile‑time checked).
- For advanced scenarios: `unsafe { ... }` allows raw pointers (use sparingly).

---

## 9. Concurrency

```elysium
// An async function can wait without holding up the rest
async func fetchData() -> String {
    wait 100          // stands in for a slow request
    return "data"
}

async func main() {
    let data = await fetchData()
    print(data)
}
```

`wait` pauses for a whole number of milliseconds: a number (`wait 100`) or
any Int (`wait seconds * 1000`, `wait delay(tries)`).

### 9.0 What an `async func` does

An `async func` may wait without stopping everything else: inside one, a
`wait`, a call to `http.*` and an `await` of another `async func` let other
work go on (other requests, for a server handler), and the function carries
on where it was once what it waited for is ready. Call one with `await`,
from another `async func` or a test. A lambda inside one isn't async.

- On Node and in the browser it's JavaScript's `async`/`await`; in Dart
  and Flutter, Dart's.
- Natively a server handler runs as a turn: a coroutine with its own stack
  on the program's one thread, so it shares the top-level values with no
  locks. A request runs on a helper thread while the turn steps aside.
  Outside a turn (in `main`), the same calls just wait.
- Async functions take turns; they don't run at the same moment, and one
  only stops at a wait. Work that keeps the processor busy goes in a
  `spawn`ed task (9.1).

### 9.1 Background tasks: `spawn` (decision 29)

`spawn work(a, b)` runs a top-level function in the background and gives a
`Task`. The program keeps going; `task.done()` says whether the task has
finished, and `task.result()` gives what the function returned (it is an
error to ask before `done()` is true, and the task's own error stops the
program with "the background task stopped: …").

```elysium
func countPrimes(below: Int) -> Int {
    var n = 0
    for i in 2..below {
        var prime = true
        var d = 2
        while d * d <= i {
            if i % d == 0 { prime = false }
            d = d + 1
        }
        if prime { n = n + 1 }
    }
    n
}

var job = spawn countPrimes(100000)

func main() {
    game.run("Game", 480, 640, (dt) -> {
        game.clear("#14161f")
        if job.done() {
            game.text("primes: " + job.result(), 20.0, 40.0, 20.0, "white")
        }
    })
}
```

The rules, checked when the program is compiled, make a task behave the
same on every target:

- It runs a **top-level function**, not a lambda or a method.
- It has its **own copy** of the program's top-level values: nothing is
  shared, so nothing needs a lock, and a change it makes is its own.
- Only **plain data** goes in and comes out: nil, booleans, numbers,
  strings, lists, sets and records. Functions, class objects, enums and
  Results can't cross.
- While a task sets up its copy of the top-level values, a `spawn` there
  (`var job = spawn ...`) starts nothing; that Task never finishes.

Natively a task is a thread; on the web a Web Worker (under Node a worker
thread) that loads the same `app.js`; in Dart and Flutter an isolate. A
program may wait for a task in a loop (`while !t.done() { wait 1 }`) on
every target. Each task starts a fresh copy of the program, so start one per
job (when something has changed), not one every frame.

**Messages.** A task can keep running and take jobs as they come.
`job.send(x)` gives the task a copy of `x`; in the task,
`parent.tryReceive()` gives the next message, or `nil` when there's none
yet. The other way, the task calls `parent.send(x)` and the program
`job.tryReceive()`. Messages are plain data and arrive in order;
`tryReceive()` never waits, so a game checks once a frame and a task waits a
little between tries:

```elysium
func squarer() -> Int {
    while true {
        let m = parent.tryReceive()
        if m == nil {
            wait 5
        } else if m == "stop" {
            return 0
        } else {
            parent.send({"n": m, "square": m * m})
        }
    }
    return 0
}

var job = spawn squarer()
// later, in a frame: job.send(12), then job.tryReceive() until a reply comes.
```

Natively the messages go through shared queues, in Node over the worker's
port (read even while the program waits in a loop), in a browser by
`postMessage`, and in Dart as numbered files. A browser page hears its
tasks between frames (or events), as with `done()`; a function that only
`spawn` runs is made `async` on the web, so its `wait` lets messages in.
`parent` outside a task is an error. See `examples/messages.ely`.

---

## 10. Human‑Centric Constructs

### 10.1 `bc` / `because` — Inline Explanation & Assertion

**Syntax**:
```
expression bc "reason string"
expression because "reason string"
bc condition, "message"    // assertion form
```

**Semantics**:
- Attached to a value → returns the value unchanged. Reason stored in metadata for AI / debugging.
- As a statement → assertion: if condition is false at runtime, terminates with the message.

**Examples**:
```elysium
func calculate() -> Int { 42 }

let age = 18 bc "minimum voting age"
bc age >= 16, "You must be at least 16 to drive."
let result = calculate() bc "result must be positive"
```

### 10.2 `if … then` — Conditional Expression

**Syntax**:
```
if Condition then Expression1 else Expression2
if Condition then Expression1   // result is nil/Option when condition is false
```

**Examples**:
```elysium
let age = 20
let total = 150
let status = if age >= 18 then "adult" else "minor"
let discount = if total > 100 then 0.1 else 0.0
```

### 10.3 `only` — Guard / Exclusive Match / Ownership

**Syntax**:
```
only <condition> do { ... }                // guard
match value { only Type => ... }           // exclusive type match
only let x = expr                           // exclusive ownership
```

**Examples**:
```elysium
func process(item: Int) {
    print(item)
}

func main() {
    // Guard in loops
    for item in [3, -1, 4] {
        only item > 0 do {
            process(item)
        }
    }

    // Ownership
    only let data = fs.readFile("data.txt") ?? ""
}
```

An `only` value has one owner. Using it as a whole value (`let b = data`,
returning it, putting it in a list or record, `list.push(data)`) moves it,
and it can't be used after that. Passing it to a function lends it: the
caller still owns it afterwards. So a function can't keep what it's lent: if
`keep(xs)` returns `xs`, stores it, adds it to a list or captures it in a
lambda, then `keep(data)` with an `only` `data` is an error (it would have two
owners). Give that function a copy instead. Plain values can be kept freely.

### 10.4 `seal` — Object Sealing

**Syntax**:
```
seal <expr>
```

**Semantics**:
- Marks an object as sealed, preventing new properties from being added to it (like `Object.freeze()` in JavaScript).
- The expression is evaluated and returned; the sealing is a side effect.
- In the JS runtime, seal delegates to the dict runtime's `Object.freeze()` on the underlying store.

**Examples**:
```elysium
let obj = {"name": "test"}
seal obj                         // prevents new properties

// From JS porting: Object.freeze(obj) → seal obj
```

### 10.5 `...` (Ellipsis) — Range / Rest / Spread

**Syntax**:
``` no-run
start ... end   // inclusive range
start .. end    // exclusive range
func name(...param: Type)   // rest parameter
[1, 2, ...list]    // spread into collection
let [first, ...rest] = list // destructuring rest
```

**Examples**:
```elysium
// Range
for i in 1...5 { print(i) }   // 1,2,3,4,5

// Rest parameter
func count(...values: Float) -> Int { values.length }

// Spread into array
let more = [4, 5]
let all = [1, 2, 3, ...more]   // [1,2,3,4,5]

// Destructuring with rest
let [first, ...rest] = [1, 2, 3, 4]
// first = 1, rest = [2,3,4]
```

### 10.6 Destructuring Assignment

**Syntax**:
``` no-run
let { name1, name2, ... } = obj_expr    // object destructuring
let [ name1, name2, ... ] = list_expr   // array destructuring
var { name1, name2, ... } = obj_expr    // mutable destructuring
```

Object destructuring unpacks fields from a record/dict into individual variables:

```elysium
let point = { "x": 10, "y": 20 }
let {x, y} = point
print(x)  // "10"
print(y)  // "20"
```

Array destructuring unpacks elements by position:

```elysium
let list = ["a", "b", "c"]
let [first, second] = list
print(first)   // "a"
print(second)  // "b"
```

Under the hood, destructuring is desugared into individual `let` bindings (e.g., `let {x, y} = point` becomes `let x = point.x; let y = point.y`), so the variables are independent and fully type-checked.

---

## 11. AI / Documentation

Every module, function, and type **must** have a `/// Summary:` (or `! Summary:`) comment — enforced by the compiler for production code.

```
/// Summary: Greet the user by name.
func greet(name: String) -> String {
    "Hello, " + name + "!"
}
```

Recommended schema:

```
/// Summary: <one‑line description>
/// Parameters: <param> - <description>, ...
/// Returns: <description>
```

---

## 12. UI Layer (Declarative, Reactive, Component‑Based)

A component is typed like a function: its props have types, its `state` has
the type of its starting value, and every view is checked against what it
takes. UI mistakes are compile errors on every target.

### 12.1 Components

```elysium
component Greeting(name: String) {      // props, each with a type
    state isLoggedIn = false            // state: Bool, from its value
    let title = "Hello, " + name        // helpers, run while the view is built

    Column {                            // the view it shows, last in its body
        Text(title)
        if isLoggedIn then
            Text("Welcome back")
        else
            Button(label: "Log in") onClick {
                isLoggedIn = true
            }
    }
}

component App {
    Greeting(name: "Ana")               // a component is used like a view
}
```

- A prop may be left out when it has a default after `=` or an optional
  type: `component Chip(label: String, size: Int = 14, note: String?)` is
  used as `Chip(label: "Hi")`, with `size` 14 and `note` nil. A default is a
  value written out (a number, text, `true`/`false`, `nil`, or a list or
  record of those). A function's parameters have no defaults.
- A view's prop given an optional (`pressed: on` with `on: Bool?`) is left
  out when it's nil.
- `state count = 0` is an `Int`; `state user: String? = nil` needs its type.
- **State changes only in event handlers** (`onClick { ... }`), never while the
  view is built. Building a view only reads state, so it can run any number of
  times.
- A component shows one view. Put several inside a `Column`, `Row` or `Stack`.

### 12.2 Views inside views

```elysium
component Items(items: [String]) {
    Column(spacing: 8) {
        for item in items {
            Row {
                Checkbox(checked: false)
                Text(item)
            }
        }
        if items.length == 0 {
            Text("Nothing yet")
        }
    }
}
```

### 12.3 Events and two-way binding

```elysium
component NameEditor {
    state name = "Alice"

    Column {
        TextField(value <- name)        // typing changes `name`
        TextField(placeholder: "Search") onChange { text -> print(text) }
        Text("Hello, " + name)
    }
}
```

- `value <- name` binds an input to `state` of the same type: `TextField` to a
  `String`, `Checkbox` and `Switch` to a `Bool`, `Slider` to a `Float`.
- `onChange { text -> ... }` gets the new value; `onClick { ... }` gets none.

### 12.4 `.elyx` files

The same component can be written with tags:

```elysium
component Counter {
    state count = 0

    render {
        <Column>
            <Text>"Count: " + count</Text>
            <Button label="Increment" onClick={count = count + 1} />
        </Column>
    }
}
```

`.elyx` tags become the same view tree, with the same checks, so a
component compiles to the same code either way. An `.elyx` file is a whole
program, like TSX: imports, classes, functions, specs and any number of
components, each drawing with tags in its `render { }` block. App screens
are written this way (`examples/todo_app.elyx`, `examples/shop/app.elyx`).

| In tags | Means |
| ------- | ----- |
| `label="Add"`, `size={18}` | A text value, or any expression |
| `value=draft` | A two‑way binding to `draft` (like `value <- draft`) |
| `<Text>{summary(todos)}</Text>`, `<Text>"Count: " + count</Text>` | The text to show |
| `onClick={count = count + 1}` | Statements run on the event |
| `onChange={v -> done = v}` | The event's value, named `v` |
| `onRemove={(t) -> { ... }}` on your own component | A callback, passed as a value |
| `for item in todos { <TodoRow item={item} /> }` | A view for each item |
| `if open > 0 { ... } else { ... }` | Views on a condition (`else if` works too) |

### 12.5 Built‑in Views

Every view also takes `padding`, `width`, `height` (numbers), `color` and
`background` (strings such as `"#3366ff"` or `"red"`).

| View         | Takes                                         | Events                  | Holds views |
| ------------ | --------------------------------------------- | ----------------------- | ----------- |
| `Svg`        | `path` (SVG path data); `stroke`, `strokeWidth`, `fill`, `dash`, `viewBox`; or `paths` (a list of records with those names) | | no |
| `Text`       | values to show; `size`, `bold`, `weight`, `font`, `letterSpacing`, `lineHeight`, `align`, `tabular`, `heading` |                         | no          |
| `Link`       | values to show; `to` (a screen's path or a web address), `size`, `bold` | `onClick` (default: `nav.go(to)`) | no |
| `Button`     | `label` (or one value); `enabled`, `variant`, `size`, `weight`, `font` | `onClick`  | views given (an icon and a label) |
| `TextField`  | `value` (bindable String), `placeholder`, `size`, `weight`, `font` | `onChange`, `onSubmit`  | no          |
| `Checkbox`   | `checked` (bindable Bool), `label`            | `onChange`              | no          |
| `Switch`     | `on` (bindable Bool), `label`                 | `onChange`              | no          |
| `Slider`     | `value` (bindable Float), `min`, `max`        | `onChange`              | no          |
| `Image`      | `src` (or one value)                          |                         | no          |
| `Spacer`     | `size`                                        |                         | no          |
| `Column`     | `spacing`                                     |                         | yes         |
| `Row`        | `spacing`                                     |                         | yes         |
| `Stack`      |                                               |                         | yes         |
| `ScrollView` |                                               |                         | yes         |
| `ListView`   | `spacing`                                     |                         | yes         |
| `Card`       |                                               | `onClick`               | yes         |
| `Sheet`      | `peek`, `height`, `open`                      | `onChange` (Bool)       | yes         |
| `Screen`     | `title`                                       |                         | yes         |

A misspelled view, value or event is an error with a suggestion
("`Button` has no `lable`. Did you mean `label`?").

Inside a `Row`, a `TextField`, `Checkbox`, `Switch` or `Slider` takes the
row's free width.

A `theme` at the top of a file names the app's colours by role, its font
and its corners; `theme dark` gives the ones that change in dark mode.
A colour can then be a role's name (`background="surface"`), and a
`Button`'s `variant` is the role it takes its colour from:

```elysium no-run
theme {
    primary: "#1f3a5f"
    danger: "#b42318"
    background: "#f6f1e7"
    text: "#1c1917"
    font: "Georgia"
    radius: 6
}

theme dark {
    primary: "#93c5fd"
    background: "#0c0a09"
    text: "#f5f5f4"
}
```

Built-in views use `primary` (and `onPrimary`), `background`, `surface`,
`text`, `border`, `danger` and `secondary` where they fit; other roles
are the app's own.

### 12.6 Callbacks between components

A component can take a function as a prop, typed like any function:
`onRemove: (Todo) -> Nil`. A function passed for it runs on an event, so it
may change state, the same as an event handler:

```elysium
component TodoRow(item: Todo, onRemove: (Todo) -> Nil) {
    Button(label: "Remove") onClick { onRemove(item) }
}

component App {
    state todos: [Todo] = []
    Column {
        for item in todos {
            TodoRow(item: item, onRemove: (t) -> { todos = todos.filter((x) -> x != t) })
        }
    }
}
```

### 12.7 Building apps

`elysium run app.elyx --target ios` (or `android`) builds the components into a
Flutter app and starts it; `--target flutter` only writes the Flutter project.
The root view is the component named `App`, or else the last component in the
file. `ui.mobile` in `elysium.json` names the app:

```json
{ "ui": { "mobile": { "name": "todo_app", "org": "com.example" } } }
```

`examples/todo_app.elyx` is a whole app: a text field, a list and checkboxes.

### 12.8 Time travel

State changes only in event handlers, so every change has one cause. In a
debug build the app records each change with the state before and after it,
and a bar at the bottom of the screen steps back and forward through them
("2/5  App: Button onClick"). Typing into one field counts as one change.
Making a new change after stepping back drops the steps you undid. Release
builds record nothing and show no bar.

To keep a session, run the app with `--record`:

```
elysium run --target ios --record bug.json app.elyx
```

Every change is written to `bug.json` as it happens: which component, the
handler's label, and the state before and after (objects, enums and results
included). A Flutter widget test puts a fresh app in the state the session
ended in, one change at a time, so it can check what went wrong; the step bar
can then go back through it:

```dart
await tester.pumpWidget(ui.ElysiumApp(home: App()));
elysiumReplay(File('bug.json').readAsStringSync()); // from the app's main.dart
await tester.pump();
expect(find.text('2 left'), findsOneWidget);
```

Replay puts back the recorded states; it doesn't run the handlers again.
`--record` works for apps run on Flutter (`--target flutter`, `ios`,
`android`, or a desktop app with components).

### 12.8.1 Debug and release builds: one rule

On every target, for `elysium run` and `elysium build` alike: a build is a
**debug build** unless you pass `--release`. A debug build has the dev tools
(the step bar above, the inspector below, `build.debug` true); a `--release`
build is the one to ship: optimized, obfuscated where the target can be, and
without the dev tools. `elysium dev` is always a debug build.

### 12.8.2 The inspector

A web page in a debug build has a small "ely" button in its corner; it or
Alt+Shift+D opens the inspector. It shows how many
frames a second the page draws, each component on screen with its state, the
program's top-level values, and the errors so far, each at its Elysium file
and line (`app.elyx:24`). A `--release` page leaves the inspector out.

A game's window has one too, in a debug build: Alt+Shift+D draws it over
the game, with the game's own drawing, so it's the same natively, on a web
page (canvas or WebGPU) and on Flutter. It shows frames a second and the
program's top-level values (`score = 7`), as they change. A `--release`
game has none.

### 12.8.3 `build.debug`

`build.debug` is `true` in every build but a `--release` one, on every
target. It's a constant, so a release build leaves out what
`if build.debug { ... }` guards: an app's own debug panel, extra logging,
test data.

```elysium
func main() {
    if build.debug {
        print("debug build: showing the test accounts")
    }
}
```

### 12.9 Core modules

UI code becomes Dart (or JavaScript), but a module of logic can instead run
as native code: list it under `core` in `elysium.json`.

```json
{ "core": ["pricing.ely"], "ui": { "mobile": { "name": "shop" } } }
```

The app imports and calls it as usual (`import "./pricing.ely" as pricing`,
then `pricing.total(prices, 10.0)`). In a Flutter app the module is compiled
to native code for the phone, and the calls go through `dart:ffi`; the same
file builds to WebAssembly for a web page with `--target wasm32`. The program
means the same either way, and specs run the same on every target.

Only data crosses into a core module: numbers, text, `Bool`, `nil`, and lists
and records of them. A public function whose parameters or result use a
class, an enum or a function is an error when building; make it `private`,
or pass the data it needs. `print` inside the module shows in the app's log,
and an error in it is the same error in the app. `examples/shop/` is a cart
priced by a core module.

### 12.10 Rust crates (`--target rust`)

A program (or a library of functions) builds into a Cargo crate that Rust
code depends on, so a Rust project can use Elysium code as one of its own
crates:

```sh
elysium build --target rust shapes.ely -o shapes/   # the crate
elysium run --target rust shapes.ely                # build it and run main
```

The crate holds `src/lib.rs` (the program as Rust), `src/main.rs` when the
program has a `main` (`cargo run` runs it, with its arguments), and
`elysium-rt/`, the runtime, beside it, so it builds on its own. Change the
Elysium source and build again rather than editing the crate.

Each public function becomes a typed Rust function. Numbers, text, `Bool`,
lists, optionals and results take Rust's own types; anything else (a
record, an enum, a class) is a `Value`. A call that throws, or finds a bug,
gives `Err(Error)` instead of stopping the program, and the top level runs
once, before the first call. An enum's cases are made with a module of the
enum's name. For `examples/rust_shapes.ely`:

```rust
// func area(s: Shape) -> Float            /  func half(n: Int) -> Result<Int, String>
pub fn area(s: Value) -> Result<f64, Error>
pub fn half(n: i64) -> Result<Result<i64, String>, Error>
// func greet(name: String) throws -> String / func firstWord(text: String) -> String?
pub fn greet(name: &str) -> Result<String, Error>
pub fn first_word(text: &str) -> Result<Option<String>, Error>

let sq = rust_shapes::shape::square(3.0);
let a = rust_shapes::area(sq.clone())?;              // 9.0
let side = rust_shapes::field_of(&sq, "side");       // a Value: 3.0
```

`case_of(&v)` gives an enum value's case, `field_of(&v, "name")` a field,
`record(vec![("name", v)])` makes a record, and `show_value(&v)` prints a
value as Elysium does. Values belong to one thread, like the program.

---

## 13. Full Example

```elysium
/// Summary: Calculate discount for a customer.
func discount(age: Int, purchases: [Float]) -> Float bc "Discount policy v3.2" {
    let adultAge = 18 bc "legal adult age"

    only age > 0 do {
        let base = if age >= adultAge then 0.10 else 0.05

        let total = sum(...purchases) bc "total of all purchases"
        let extra = if total > 500 then 0.05 else 0.0

        min(base + extra, 0.20)
    }
}
```

---

## 14. Quick Reference (One‑Page Summary)

| Construct            | Syntax                                         |
| -------------------- | ---------------------------------------------- |
| Immutable variable   | `let name = value`                             |
| Mutable variable     | `var name = value`                             |
| Exclusive ownership  | `only let name = value`                        |
| Function             | `func name(p: Type) -> Ret { body }`           |
| Lambda               | `(x) -> expr` or `{ x -> expr }`               |
| Rest parameters      | `func name(...p: Type)`                        |
| If expression        | `if cond then expr else expr`                  |
| For loop             | `for item in collection { }`                   |
| While loop           | `while cond { }`                               |
| Match                | `match val { case pat => expr }`               |
| Range (inclusive)    | `start...end`                                  |
| Range (exclusive)    | `start..end`                                   |
| Spread               | `...collection`                                |
| Try / catch / finally | `try { } catch pat { } finally { }`            |
| Error propagation    | `expr?`                                        |
| Async function       | `async func name() { }`                        |
| Await                | `await task`                                   |
| Channel              | `Channel<T>(capacity: N)`                      |
| Explain / assert     | `expr bc "reason"` / `bc cond, "msg"`          |
| Guard                | `only cond do { }`                             |
| Ownership            | `only let x = expr`                            |
| dict (mutable)       | `dict.create()`, `dict.set(...)`, `dict.get(...)` |
| set (mutable)        | `set.create()`, `set.add(...)`, `set.has(...)`   |
| Seal object          | `seal expr`                                    |
| Throw                | `throw expr`                                   |
| exception type       | `exception(message)` with `.message`, `.stackTrace` |
| unique (like Symbol) | `unique()` or `unique("desc")`, `x is unique`  |
| Unsafe block         | `unsafe { }`                                   |
| Component            | `component Name { state x = v; View { } }`     |
| State declaration    | `state name = value`                           |
| Style block          | `View style { prop: val }`                     |
| Doc comment          | `/// Summary: ...`                             |
| Type alias           | `typealias Name = ExistingType`                |
| Generic              | `func name<T>(x: T) -> T`                      |
| Option type          | `T?`                                           |
| Result type          | `Result<T, E>`                                 |
| Union type           | `A | B`                                        |

---

## 15. Safety Rules (Checked by the Compiler)

Elysium catches these mistakes when the code compiles, on every target. Tests
are for what the program should do, not for these.

| Rule | Example of what's rejected | What to write instead |
|------|----------------------------|-----------------------|
| Every value has a type the compiler can work out | `let x` that never gets a value | `let x: Int`, or give it a value |
| `let`, parameters and loop variables don't change | `let total = 0` then `total = 1` | `var total = 0` |
| `match` / `switch` handles every case | a `match` on `Shape` with no `Rectangle` case | add the case, or `case _ =>` (`else` in a switch) |
| Conditions are `Bool` | `if count { ... }` | `if count != 0 { ... }` |
| Optional values are checked before use | `let n: String = maybeName`, `maybeName.trim()`, `user.name` with `user: User?` | `if maybeName != nil { ... }`, or `(maybeName ?? "").trim()` |
| Errors are handled | calling a `throws` function outside `try` | `try { ... } catch e { ... }`, or mark the caller `throws` |
| A `Result` isn't ignored | `parse("x")` on its own line | `match`, `?`, or `let _ = parse("x")` |
| An `only` value has one owner | using `data` after `let copy = data` | make a copy first |
| `parallel` tasks don't share a `var` | two tasks both changing `total` | a `let`, or one `var` per task |
| Contracts hold | `setAge(-1)` when `age: Int only >= 0` | a value that meets the rule |
| Library calls fit their types | `fs.readFil(p)`, `math.sqrt("2")`, `set.has(s, x) == "true"` | `fs.readFile(p)`, `math.sqrt(2.0)`, `set.has(s, x)` |
| `==` compares values of one type | `count == "3"` (always false) | `count == 3` |
| Names are declared | `total = totl + item` | `total = total + item` (the error suggests the close name) |
| Class members exist and `private` stays inside | `car.fly()`, `car.vin` from outside | a method `Car` has; a public method that uses `vin` |
| A `let` field is set only in `init` | `car.make = "BMW"` | `var make: String` if it needs to change |

### Optional values

`T?` is a value that may be `nil`; `T` can be any type: `Int?`, `[Int]?`,
`{x: Int, y: Int}?`, `Result<Int, String>?`. A plain `T` and `nil` both fit where a `T?`
is expected; a `T?` doesn't fit where a plain `T` is expected until it's been
checked. `var x = nil` makes `x` optional, with its type learned from what's
assigned to it later.

`a ?? b` is `a`'s value, or `b` when `a` is nil. When `b` may be nil too,
so may the result: `a ?? b` is an `Int?` for two `Int?`s, and a chain ends
in a plain value: `let n: Int = a ?? b ?? 0`.

Check it, and inside the check it's a plain `T`:

```elysium
func greet(name: String?) -> String {
    if name == nil {
        return "Hello!"
    }
    "Hello, " + name + "!"          // name is a String here
}

func add(a: Int?, b: Int?) -> Int {
    if a != nil && b != nil { a + b } else { 0 }   // both are checked
}
```

Or give a default with `??`: `env.get("PORT") ?? "8080"` is a `String`.
`a ?? b ?? c` tries each in turn.

### `only let` — one owner

```elysium no-run
only let data = fs.readFile("data.txt") ?? ""
let mine = data        // data moves to mine
print(data)            // error: data was moved into `mine`
```

Passing an `only` value to a function lends it for the call; it can still be
used afterwards. A move inside an `if` counts after the `if` ("may have
moved"). Moving inside a loop is an error.

### `parallel` — no shared changes

Each task in a `parallel` block runs at the same time as the others. A task
may read outer `let`s and take an `only` value (one task each). It may not use
an outer `var`, because two tasks could change it at the same moment.

### Contracts with `only`

```elysium no-run
func setAge(age: Int only >= 0) { ... }
func pick(n: Int only 1..10) { ... }      // 1 to 9 (end not included)
typealias Score = Int only 0...100        // 0 to 100

setAge(-1)        // compile error: `age` must be >= 0, but here it's -1
setAge(input)     // checked when the program runs
if input >= 0 {
    setAge(input) // proven: no run-time check needed
}
```

Every contract is also checked when the function runs. `elysium check` lists
the calls the compiler couldn't prove. A `bc` check that is always false is a
compile error.

### Hardware needs

What a program needs of the device it runs on ([the guide](make/devices.md)):

```elysium no-run
hardware gps { accuracy: m  rate: Hz  probe { ... } }   // a kind: figures with units, and how to read them
func speed() -> Float needs gps(accuracy <= 10 m) { ... } // can't run without it
when has gps(accuracy <= 5 m) as g { ... } else { ... }    // check the device; g has its figures
when has ram >= 256 KB { ... }                             // a kind with a single figure
profile Hud: Esp32S3 { flash = 16 MB  gps { accuracy = 2.5 m } }  // what a device has
```

Needs travel up through calls. Where the program starts (`main`, a
scheduled job, a component), each call that needs hardware must be inside a
`when has` that asks for at least as much, or the need must be promised in
elysium.json (`"needs"`), which the program checks when it starts. Figures
are compared in their units (`512 KB < 1 MB`); a unit of another kind
(`accuracy <= 5 MB`) is an error.

### Keywords and arrows

- `and` / `or` mean `&&` / `||`; `not(x)` means `!x`.
- Lambdas: `(a, b) -> a + b`, `(x: Int) -> x * 2`, `x -> x + 1`; `=>` works
  as well as `->`.
- A `match` arm can be a block or a single expression: `case Circle(r) => 3.14 * r * r`.

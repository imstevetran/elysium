## UI Coding in Elysium 2.0

To make UI development as human‑friendly and AI‑compatible as the core language, I’ve added a **declarative, reactive UI layer** that leverages all of Elysium’s existing constructs (`bc`, `if … then`, `only`, `…`). The goal is to write UIs that read like simple instructions, with minimal syntax and no manual state management wiring.

---

### Core UI Concepts

1. **Component = Function that returns a View**  
   Components are plain functions (or structs) that describe a tree of views. They are automatically reactive – when their state changes, the UI updates efficiently.

2. **State**  
   Use the `state` keyword to declare a mutable, observable variable. Any view that reads a state variable automatically re‑renders when that variable changes.

3. **Views are immutable descriptions** – no direct manipulation of DOM elements. The runtime diffs and updates the actual UI.

4. **Event handlers** are expressed as closures attached to views.

---

### Syntax and Examples

#### 1. Basic Component with State

```elysium
/// Summary: A simple counter with increment button.
component Counter {
    state count = 0 bc "current counter value"

    // Return a view tree
    Column {
        Text("Count: ", count)   // Text automatically re‑renders when count changes
        Button(label: "Increment") onClick {
            count = count + 1
        }
    }
}
```

#### 2. Conditional Rendering with `if … then`

```elysium
component Greeting {
    state isLoggedIn = true

    // Use `if … then` directly inside view tree
    Column {
        if isLoggedIn then
            Text("Welcome back!")
        else
            Button(label: "Login") {
                isLoggedIn = true
            }
    }
}
```

#### 3. Using `only` as a Guard

```elysium
component SecureContent {
    state userRole = "admin"

    // Only render if userRole equals "admin"
    only userRole == "admin" do {
        Text("Top secret data")
    }
}
```

#### 4. Lists and `…` (Spread)

```elysium
/// Summary: Display a list of items.
component ItemList(items: [String]) {
    Column {
        // Spread the list of Text views
        …items.map(item =>
            Row {
                Checkbox(checked: false)
                Text(item)
            }
        )
    }
}
```

#### 5. Two‑way Binding (Optional)

Use `<-` (or `=`) for a binding between UI input and state.

```elysium
component NameEditor {
    state name = "Alice"

    Column {
        Text("Your name:")
        TextField(value = name)   // changes to the text field update `name`
        Text("Hello, ", name)
    }
}
```

#### 6. Event Handlers with `bc`

```elysium
component SubmitButton {
    Button(label: "Submit") onClick {
        bc isValidForm(), "Form must be valid before submitting"
        submitData()
    }
}
```

#### 7. Styling (Simple Inline Style)

Views accept an optional `style` attribute – a plain dictionary of style properties.

```elysium
Text("Important") style {
    color: "red",
    fontSize: 24,
    bold: true
}
```

---

### Built‑in Views

| View         | Description                 | Common Attributes             |
| ------------ | --------------------------- | ----------------------------- |
| `Text`       | Simple text label           | `content`, `style`            |
| `Button`     | Clickable button            | `label`, `onClick`            |
| `TextField`  | Text input                  | `value` (two‑way), `onChange` |
| `Image`      | Image display               | `src`, `width`, `height`      |
| `Column`     | Vertical stack layout       | children views                |
| `Row`        | Horizontal stack layout     | children views                |
| `ScrollView` | Scrollable container        | `axis` (vertical/horizontal)  |
| `ListView`   | Virtualised scrollable list | `items`, `renderItem`         |

---

### How It Fits the Elysium Philosophy

- **Human‑friendly** – UI code reads like English sentences.
- **Less micromanagement** – no manual event listener attachment, no DOM queries, no state‑sync logic.
- **AI‑friendly** – the declarative tree structure is easy to parse and generate. `bc` annotations provide clear intent.
- **Freedom** – you can mix logic with UI naturally; no framework‑specific boilerplate.
- **Type‑safe** – views expect correct types (e.g., `onClick` must be a function, not a string).

---

### Full Example: Todo App

```elysium
/// Summary: A simple todo list application.
component TodoApp {
    state tasks = [String]()
    state newTask = ""

    Column padding: 20 {
        Text("My Todos") style { fontSize: 24, bold: true }

        Row {
            TextField(value = newTask) placeholder "Add a task"
            Button(label: "Add") onClick {
                only newTask.trim() != "", "Task cannot be empty"
                tasks = tasks + [newTask]
                newTask = ""
            }
        }

        if tasks.isEmpty then
            Text("No tasks yet!") style { color: "gray" }
        else
            Column {
                …tasks.map((task, index) =>
                    Row {
                        Text(task)
                        Button(label: "Delete") onClick {
                            tasks = tasks.filter((_, i) => i != index)
                        }
                    }
                )
            }
    }
}
```

---

### Implementation Note: One Language, a Backend per Platform

The UI layer is part of the language, not a framework bolted on: `component`, `state`, views and events have first‑class syntax. **How** a component is shown is decided by the build target. Each target has its own backend, and each backend uses the best UI technology for that platform. Developers only write “what” to show.

| Target | Backend emits | UI technology | Status |
| ------ | ------------- | ------------- | ------ |
| Mobile (iOS, Android) | Dart | **Flutter** widgets (`StatefulWidget` / `setState`) | First UI target |
| Web | JavaScript (an ES module) | The DOM, through a small runtime that patches the page after each change | Done (`--target web`) |
| Games (desktop, web, mobile) | LLVM → native code or WebAssembly | Self‑drawn: `elysium-rt` on wgpu (GPU), winit (window and input), Taffy (layout) | Planned |
| Native widgets (optional, later) | Swift / Kotlin | SwiftUI, Jetpack Compose | Later |

Non‑UI code (business logic, heavy computation) can go through either path:

- **Transpiled** with the UI (to Dart or JavaScript): simplest, and fine for light logic.
- **Compiled through LLVM** to a native library (or a `.wasm` module on the web), called from the UI through generated bindings (`dart:ffi` on Flutter, wasm imports on the web). Use this when speed or memory matters.

#### The web

`elysium build --target web app.ely` writes a page: `index.html`, `app.js` (the program, its components, and a small runtime of about 400 lines), and a `.wasm` file with a `.js` loader for each core module. `elysium run --target web` builds a development page (with time travel) and serves it on this computer. The page has to be served, because browsers don't load modules or `.wasm` from a file.

- **No framework.** Each component is a JavaScript class that holds its `state`. Its `render()` returns plain objects describing the views. After a change, the runtime renders again and changes only the parts of the page that differ. A text field keeps its focus and caret while you type.
- **Built-in views** become plain HTML: `Text` → `<p>`, `Button` → `<button>`, `TextField` → `<input>`, `Checkbox` and `Switch` → a `<label>` around a checkbox, `Column`/`Row` → flex `<div>`s, `Screen` → a title and a column. A short stylesheet makes them look like the Flutter versions.
- **Core modules** (`"core"` in `elysium.json`) are built for `wasm32` and loaded before the page shows. Calls go to the same Rust code that phones run through `dart:ffi`, so the numbers match exactly.
- **Time travel** works as on Flutter: each change is recorded with its state before and after, and a bar at the bottom steps back and forward. You can also use it from the browser's console: `elysium.history.back()`.

Why not React? A component already says what it shows from its state, so the page needs only the patching step. React would add 40+ KB and a second idea of state for the same work. The runtime is small enough to read, and the `port_js` work is still how JavaScript libraries are brought into Elysium.

#### Rules every backend follows

1. **Same meaning everywhere.** A component, its `state`, `if … then`, `only`, `…` and `bc` behave the same on every target. If a target can't support a construct, the compiler says so with an error. It never quietly does something different.
2. **Built‑in views map one to one.** `Text`, `Button`, `TextField`, `Image`, `Column`, `Row`, `ScrollView` and `ListView` each have a fixed counterpart per target. For example, `Column` → Flutter `Column`, a flex‑column `<div>` on the web, and a Taffy column node in the game renderer. `ListView` always maps to the platform's virtualised list (`ListView.builder` on Flutter).
3. **Platform code behind one API.** Bluetooth, files, camera and similar are declared once and implemented per target (see `expect` / `actual` in the design plan). Shared code never checks “which platform am I on” by hand.
4. **Errors point to Elysium source.** Generated Dart and JavaScript carry source maps or line comments, so a crash or a stack trace points back to the `.ely` / `.elyx` line.
5. **Memory and concurrency are adapted per target.** Reference counting and ownership checks apply in full on LLVM targets. On Dart and JavaScript the garbage collector manages memory, and ownership is checked at compile time only. `async` / `await` maps to Dart and JavaScript futures and promises. Channels and `parallel` map to isolates (Dart) and Web Workers (web).

#### Choosing targets

Targets are set in `elysium.json`:

```json
{
  "ui": {
    "mobile":  { "backend": "flutter" },
    "browser": { "target": "js" },
    "game":    { "targets": ["macos", "wasm32", "ios", "android"] }
  }
}
```

`browser.target` already exists in the manifest. `mobile` and `game` are new.

---

### Summary for AI

Elysium 2.0’s UI coding is **declarative, reactive, and component‑based**. Use `state` for mutable data, `if … then` for conditionals, `only` for guards, `…` for list spreading, and `bc` for documentation. All views are functions that return a view tree. No manual DOM or state management required. The syntax is designed to be self‑explanatory and easy to generate or parse by an AI.

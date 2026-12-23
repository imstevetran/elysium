# Elysium

**One programming language for every platform.** Write an app, a game or a tool once; Elysium compiles it to each platform's own technology:

| Platform | Elysium compiles to |
| --- | --- |
| iOS and Android | Flutter, or native SwiftUI and Jetpack Compose (with an Xcode project for the App Store) |
| The web | Small, minified JavaScript and the DOM; WebAssembly + WebGPU for games |
| Desktop and servers | Native code through Rust and LLVM (macOS, Linux, Windows) |
| Games (2D and 3D) | wgpu + winit natively, WebGPU or a canvas on the web, Flutter on phones |
| Web services | An HTTP server (routes, JSON, async handlers) on native code or Node |
| Boards | Native code on a Raspberry Pi (GPIO, I2C, SPI); an Arduino sketch for an ESP32; MQTT on both |

The same source gives the same output on every target, and the test suite checks it.

```sh
npm install -g elysium-lang
elysium new app my-app      # or: web, game, cli, server, service
cd my-app && elysium dev src/app.elyx
```

```elysium
component App {
    state count = 0

    render {
        <Screen title="Taps">
            <Text size={24}>"Tapped " + count + " times"</Text>
            <Button label="Tap" onClick={count = count + 1} />
        </Screen>
    }
}
```

- **[What do you want to make?](https://elysiumlang.github.io/build.html)**: apps, web apps, games, terminal tools, step by step
- **[Questions](https://elysiumlang.github.io/faq.html)**: how it compares with Flutter, React Native and Rust
- **[Play the examples](https://elysiumlang.github.io/play/)** in the browser
- **For AI assistants and coding agents:** [ai.md](core/docs/ai.md) and [llms.txt](https://elysiumlang.github.io/llms.txt). Projects made with `elysium new` include `AGENTS.md`, an Elysium skill, and the rules files of Claude Code, Cursor, Copilot, Gemini, Windsurf, Cline, Kiro, Amazon Q, Continue, Junie and Aider, all from one guide, so agents write Elysium in them; `elysium agents` adds them to an existing project.

Need a library Elysium doesn't have? `elysium add <npm package>` takes it from the Elysium registry, or ports the npm package to Elysium on the spot (its license kept, its tests ported and run). Editors get problems as you type, completion, go-to-definition and hover from `elysium lsp`; `elysium fmt` lays code out.

## Contributing

Elysium is young, and every report, port and fix moves it a long way. Ways in, smallest first:

- **Try it and tell us** what broke or what was missing: [open an issue](https://github.com/imstevetran/elysium/issues/new/choose).
- **Port a package**: `elysium add <npm package>` opens a pull request to the registry for you, so the next project gets it ready-made.
- **See where it's going**: the [roadmap](ROADMAP.md) and its [pinned issue](https://github.com/imstevetran/elysium/issues/2) list the steps, in order.
- **Pick up a [good first issue](https://github.com/imstevetran/elysium/labels/good%20first%20issue)**: each names the files to change and the test to add.
- **Ask or show what you made** in [Discussions](https://github.com/imstevetran/elysium/discussions), or chat on [Discord](https://discord.gg/b2jmJ65ep5).

[CONTRIBUTING.md](CONTRIBUTING.md) says how to build, test and find your way around. Coding agents are welcome contributors too: [AGENTS.md](AGENTS.md) is written for them.

## Support Elysium

Elysium is built by one developer, in the open and free to use. If it saves you time, you can help keep it going with a donation: [**paypal.me/imstevetran**](https://paypal.me/imstevetran). (The **Sponsor** button at the top of this page goes there too.)

Readable syntax, full type inference, `Result`/`Option`, no `nil` surprises, `spec` tests beside the code, `async`/`await` and background tasks, and JavaScript packages ported automatically (`elysium port`).

---

## 🌐 Documentation Site

The full documentation site is available at **[elysiumlang.github.io](https://elysiumlang.github.io/)**.

The site includes:
- **Language Guide** — complete syntax reference
- **UI Guide** — declarative component-based UI layer
- **Standard Library** — console, fs, transport, string, regex, datetime
- **Package Registry** — discover and install community packages (auth, langchain, ble, etc.)
- **Spec-Driven Development** — inline tests with spec/feat/expect
- **Tooling** — CLI, EPM package manager, npm package, linter
- **Recipes** — 16 practical code examples from beginner to advanced

The site source lives in [`core/docs/`](core/docs/) and is mirrored to [`elysiumlang/elysiumlang.github.io`](https://github.com/elysiumlang/elysiumlang.github.io) for hosting at the URL above.

---

## Philosophy

| Principle | Description |
|-----------|-------------|
| **Simplicity** | Syntax designed to be easily readable and writable |
| **Expressiveness** | High-level abstractions for concise representation of complex tasks |
| **Type Safety** | Strong typing with clear error messages |
| **Minimal Micromanagement** | Focus on high-level operations without requiring intricate details |
| **AI-Friendliness** | Well-defined summaries and structure for efficient AI interpretation |

---

## Quick Look

```elysium
/// Summary: Greet the user by name.
func greet(name: String) -> String {
    "Hello, " + name + "!"
}

let message = greet("Alice")
print(message)
```

### Key Features at a Glance

| Feature | Description |
|---------|-------------|
| `let` / `var` | Immutable and mutable bindings |
| `if … then` | Natural-language conditional expressions |
| `bc` / `because` | Inline explanation and assertions |
| `only` | Guards, exclusive matches, and ownership |
| `…` (ellipsis) | Ranges, rest parameters, and spread |
| `match` / `switch` | Pattern matching with algebraic data types |
| `Result<T, E>` | Type-safe error handling with `?` propagation |
| `async` / `await` | Lightweight concurrency with channels |
| `parallel` blocks | Thread-based parallelism |
| `component` | Declarative, reactive UI components |
| `spec` / `feat` / `expect` | Inline spec-driven development |
| `bench` / `bm` | Built-in benchmarking |

---

## Example: Todo App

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

## Installation

```bash
npm install -g elysium-lang
```

Then compile and run:

```bash
ely run hello.ely
```

### What you get

| Command | Description |
|---------|-------------|
| `ely` | Elysium CLI alias |
| `elysium` | Elysium compiler (build, run, check, lint, REPL, etc.) |
| `epm` | Elysium Package Manager (init, install, publish, search) |

### Managing packages

```bash
# Initialize a project
epm init my-project

# Install a package from the registry
epm install @elysium/langchain --save

# List installed packages
epm list

# Search the registry
epm search langchain
```

Then import packages in your `.ely` files:

```elysium
import "#/@elysium/langchain" as langchain

func main() {
    let result = langchain.llm("gpt-4o-mini", "Hello!")
    print(result)
}
```

---

## Documentation

| File | Description |
|------|-------------|
| [`core/docs/`](core/docs/) | GitHub Pages documentation site source |
| [`docs/SYNTAX.md`](docs/SYNTAX.md) | Complete syntax reference for the language |
| [`docs/UI.md`](docs/UI.md) | Declarative UI layer — components, state, events |
| [`AGENT_GUIDELINES.md`](AGENT_GUIDELINES.md) | Development log and design decisions |

---

## Project Structure

```
.
├── core/                          # Compiler & runtime source
│   ├── src/                       # Rust compiler source
│   ├── elysium-rt/                # Rust runtime library (ARC, async, channels, UI)
│   ├── epm/                       # Elysium Package Manager CLI
│   └── docs/                      # Static docs site (deployed to GitHub Pages)
│       ├── index.html             # Home page
│       ├── 404.html               # 404 page
│       ├── assets/css/style.css   # Shared styles
│       ├── assets/js/main.js      # Shared scripts
│       ├── guide/                 # Language guide
│       ├── ui/                    # UI framework guide
│       ├── std/                   # Standard library reference
│       ├── spec/                  # Spec-driven development
│       ├── packages/              # Package registry docs (@elysium/*)
│       ├── tooling/               # CLI, EPM, npm, linter
│       ├── SYNTAX.md              # Complete syntax reference
│       ├── UI.md                  # Declarative UI layer docs
│       └── recipes/               # 16 practical code recipes
├── extensions/                    # Extensions (JSON with C runtime)
├── packages/@elysium/             # Official Elysium packages (@elysium/auth, ble, zigbee, langchain, langgraph)
├── npm-package/                   # npm distribution (elysium-lang)
├── Cargo.toml                     # Rust workspace definition
├── AGENT_GUIDELINES.md            # Development log
└── README.md                      # This file
```

---

## Status

Elysium 2.0 has a **working Rust compiler** that turns each target into the best code for it (Rust for native programs and core modules, JavaScript for the web, Dart for Flutter, Swift and Kotlin for phone widgets), a complete JavaScript runtime, a package manager (EPM), and a declarative UI framework. The compiler compiles `.ely` and `.elyx` files to native binaries.

# Roadmap

Elysium's goal: **one high-level language for every platform** (web,
phones, desktop, games, servers and boards), compiled to each platform's
own technology, with the same output everywhere. The frameworks and
languages under it (Rust, JavaScript, Dart, Swift, Kotlin, C++) become the
lower levels it compiles to and ports from.

The targets are all there and tested. What's between here and "a team
picks it for real work" is daily use, libraries and depth. The steps below
come in order; each is done when its tests pass on Linux, macOS and Windows
and its docs say so. Progress lives in the
[Roadmap issue](https://github.com/imstevetran/elysium/issues/2)
and the [milestones](https://github.com/imstevetran/elysium/milestones).

| # | Step | What it means |
| --- | --- | --- |
| 1 | Trustworthy CI | Linux, macOS and Windows green on every push to main. |
| 2 | Releases on every milestone | 0.4.0 (GitHub release with binaries, npm, the VS Code extension), then a tagged release with a changelog after every step. |
| 3 | Hardware needs | A program says what hardware it needs, with specs and units (`needs gps(accuracy <= 5 m)`, `"needs"`/`"prefers"` in elysium.json), and checks what a device has (`when has camera as cam`). Device profiles that inherit (a chip, then a board); the compiler refuses a target that can't run it and follows needs through calls; start-up checks are generated. Hardware kinds (GPS, camera, sensors) are declared in packages, not built into the compiler. |
| 4 | Editor support | The language server: completion, go-to-definition, hover, rename, references, symbols; `elysium fmt` and format on save. |
| 5 | Libraries | The most-used npm packages ported into the registry with their own tests (dates, validation, HTTP clients, markdown, CSV). |
| 6 | Language depth | Generic types everywhere in annotations, the porter's remaining gaps, signals for shared state. |
| 7 | Server depth | HTTP/2, certificates fetched and renewed automatically, background services. |
| 8 | Game depth | Shadows on any shape, simple physics on every runtime. |
| 9 | Board depth | `async`, files and regex on the ESP32; drivers for displays, motors and GPS. |
| 10 | Debugging | Dev tools in debug builds and a debugger (DAP) over the source maps. |
| 11 | Contracts | `requires` / `ensures` on functions: checked in debug builds and tests, simple ones proved at compile time. |

## Already there

- Eleven targets from one source: native (Rust and LLVM), JavaScript and the
  DOM, WebAssembly with WebGPU, Flutter, SwiftUI, Jetpack Compose, an Xcode
  project, Arduino (ESP32), and Raspberry Pi pins.
- Apps (`.elyx` components), games (2D and simple 3D), command-line tools,
  web services and background services (`elysium new app|web|game|cli|server|service`).
- `elysium add <npm package>` ports a library on the spot, with its tests.
- Coding agents: `AGENTS.md` in every project, and an MCP server
  (`elysium mcp`) to check, run, test, build, add packages, look things up
  and draw diagrams.
- `elysium diagram`: flow charts, call graphs, module charts and UML class
  diagrams of a program.

## How to help

Pick a step and say so on its issue, port a package (`elysium add` opens the
pull request for you), or try Elysium and report what was missing. See
[CONTRIBUTING.md](CONTRIBUTING.md), and come say hello on
[Discord](https://discord.gg/b2jmJ65ep5).

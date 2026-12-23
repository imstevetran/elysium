# How the compiler works

A tour of the Elysium compiler for people who want to change it. It follows
one program from its source to each platform and says which file does each
step. The compiler and the native runtime are Rust. The JavaScript and Dart
runtimes are shipped inside the compiler and written into each build.

## One program, front to back

Every target shares the same front half. It lives in `load_checked`
(`core/src/driver/compile.rs`):

| Step | What it does | Where |
| --- | --- | --- |
| Read and parse | `.ely` text becomes a syntax tree (`ast::Program`). In an `.elyx` file the tag markup in `render` becomes ordinary view calls first. | `frontend/lexer.rs`, `frontend/parser.rs`, `frontend/ast.rs`, `ui/elyx.rs` |
| Imports | Other files and packages (`import "#/ms" as ms`) are parsed and put in front, their names prefixed with the alias. Standard modules written in Elysium (`core/src/std`, like `input`) come in the same way when a program uses them. | `driver/imports.rs`, `driver/source.rs` |
| Environments | A function marked `stub` has no body yet; `stub: [local, dev]` keeps it only in those environments (`--env`, and the aliases in `elysium.json`). | `driver/stubs.rs` |
| Platforms | `expect func` and its `actual(js)` / `actual(native)` bodies: the one for this target is kept, and `elysium check` checks every `actual` against its `expect`. | `driver/platform.rs` |
| Desugaring | Destructuring, implicit `self`, contracts (`requires`/`ensures`) and `is` on interfaces become plainer code. | `driver/desugar.rs` |
| Hardware | `hardware` kinds, `needs` and `when has` become checks and probes; figures with units are checked here. | `middle/hardware.rs`, `middle/units.rs` |
| Type check | Every expression gets a type. Calls to built-in modules are checked against `middle/stdlib.rs`, and views against `middle/views.rs`. | `middle/type_checker.rs` |
| Ownership | `only` values (exclusive ownership) aren't shared or used after they're moved. | `middle/ownership.rs` |

`elysium check` stops there. `diagnose` (the same steps, collecting every
problem) is what the language server and the MCP server show.

## The back half: one backend per platform

Each backend takes the checked tree and the checker's types, and writes
source for the platform's own tools:

| Target | Backend | Runtime it ships with | Then |
| --- | --- | --- | --- |
| Native (default), `lib`, `wasm32` | `backend/rust.rs` | `core/elysium-rt` (Rust: values, modules, games, servers, screens) | A Cargo crate in the build cache, built by `cargo` (LLVM) |
| `js`, `web` | `backend/js.rs` | `backend/js_runtime.js`, `backend/js_ui.js` for pages | Written as one file; `--release` shakes out what isn't used (`shake.rs`), splits lazy parts (`lazy.rs`) and minifies (`minify.rs`), with a source map (`sourcemap.rs`) |
| `webgpu` | `backend/rust.rs` for wasm32 | `elysium-rt` with WebGPU | `cargo` for wasm32, then `wasm-bindgen` |
| `dart`, `flutter` | `backend/dart.rs` | `backend/dart_runtime.dart`, `backend/dart_ui.dart`; `flutter_game/` for games | `dart` or `flutter` |
| `swiftui`, `compose`, `xcode` | `backend/rust.rs` as a library, with `backend/native_ui.rs` | `elysium-rt`'s `screen`, plus `backend/swiftui/ElysiumScreen.swift` or `backend/compose/ElysiumScreen.kt` | The program runs natively and gives its view tree to a small host that draws it with SwiftUI's or Compose's own widgets |
| `arduino` | `backend/arduino.rs` | `backend/arduino_runtime.h` (C++) | `arduino-cli` |

Components (`component`, in `.elyx`) are views on the web and in Flutter.
For native screens and for menus inside games (`game.ui`) they're first
lowered to classes whose `render` gives the view tree as data
(`backend/native_ui.rs`), so one component is drawn the same way everywhere.

## The rule that holds it together

**One program prints the same thing on every target.** Each example in
`core/examples` runs on JavaScript, native code and Dart, and its output is
compared with `core/tests/js_expected/<name>.out` (and `native_expected`,
`dart_expected` where a target differs on purpose, which is rare). A new
function in the standard library is therefore four things in one change:

1. its signature in `middle/stdlib.rs` (the checker refuses names that
   aren't there);
2. the function in `js_runtime.js`, `dart_runtime.dart` and `elysium-rt`
   (and `arduino_runtime.h` when it makes sense on a board);
3. an example whose output is saved in `core/tests/js_expected`;
4. a line in the reference (`core/docs/SYNTAX.md` or `UI.md`).

A difference between targets is a bug, even when one of them is "right".

## Around the compiler

| Folder | What's in it |
| --- | --- |
| `core/src/driver` | The `elysium` command: `cli.rs` (arguments), `commands.rs`, `dev.rs` (rebuild on save), `lsp.rs` (editors), `mcp.rs` (coding agents), `new_project.rs` (starters and agent guides) |
| `core/src/tools` | The formatter, the linter, the test runner (`spec` blocks), the debugger, diagrams |
| `core/src/epm` | Packages: `add` (from the registry, or ported from npm on the spot by `port_js.rs`), `share`, `publish` |
| `core/tests` | The suites. `js_backend.rs`, `native_backend.rs` and `dart_backend.rs` run the examples; `docs_examples.rs` compiles every runnable example on the website |
| `benchmarks` | Speed and size on every target, with a CI check against main |

## Where to start

- A wrong error message: find its text in `middle/type_checker.rs` and add
  a case to the tests at the bottom of that file (`assert_err`).
- A difference between targets: write the smallest example that shows it,
  run it with `elysium run --target js`, `--target native` and
  `--target dart`, and fix the runtime that's out of line.
- A missing library: port it (`elysium add <npm package>`), not into the
  compiler.

Questions are welcome on [Discord](https://discord.gg/b2jmJ65ep5). Bigger
changes to the language start as an RFC (`rfcs/`), described in
[GOVERNANCE.md](https://github.com/imstevetran/elysium/blob/main/GOVERNANCE.md).

# Changelog

## 0.5.0

Apps fit the screen they're on, schedules run at a time of day, game controllers work everywhere, and native programs are much faster.

**Install:** `npm install -g elysium-lang`, then `elysium new app my-app`.

### New
- **Layouts that fit the screen:** `screen.width()`, `screen.height()` and `screen.size()` (`"phone"`, `"tablet"` or `"desktop"`). A component draws again, keeping its state, when the window resizes or the phone turns.
- **The screen's shape:** `screen.orientation()`, `screen.safeArea()` (the notch and the home bar), `screen.keyboardHeight()` and `screen.fold()`. `screen.fold()` covers foldable phones: open, half open or closed, the hinge angle where the phone reports it, and where the fold lines are. Works on Android, iOS, Flutter and the web.
- **Controls:** the `input` module covers keyboards, mice, game controllers and joysticks, each an `InputDevice`. Name actions instead of keys, bind combinations (`"Ctrl+S"`) and sequences (`"Down, Right, pad:A"`), and let players remap them. Specs can simulate presses.
- **Hardware needs:** a `hardware` kind lists its figures with units. `needs` marks a function that can't run without it, and `when has` checks the device it runs on. `elysium hardware <device>` shows a device's profile.
- **Schedules at a clock time:** `"daily at 08:00"`, `"at 9 pm"`, `"every monday at 9:00"`, `"weekdays at 6pm"` and cron now run at that time of day (#6). `datetime.nextRun(schedule, from)` says when one runs next.
- **Benchmarks:** `benchmarks/` can be rerun with one command, and a CI job fails on a slowdown against main.
- **Web 3D on the GPU:** pages draw 3D with WebGL2 where the browser has it, about twice as fast, and a canvas where it doesn't. WebGPU pages are sharp on phones, and taps land where the finger is.

### Changed
- **Native programs are much faster:**
  - numbers and conditions are plain machine values;
  - reading a character no longer copies the string;
  - JSON is written in one buffer.
  - Native is now the fastest target on the benchmark loop.
- **Crashes name the Elysium line** on native, Dart and Node.
- **`elysium check` finds more:**
  - a missing return;
  - a name defined twice;
  - a type that doesn't exist;
  - a wrong argument;
  - arithmetic on something that isn't a number.
- **`?? b`** takes an optional `b`.
- **`elysium dev`** keeps dicts, sets and class instances across a reload.
- **Debug and release builds:** a build is a debug build unless `--release`, on every target. `build.debug` tells the program which it is.
- **Numbers on the web:** views show Floats as `3.0`, as every other target does.
- **Dart:** `process.run`'s time limit now works on Dart on macOS and Linux (#3); Windows still has none.
- **Docs:**
  - Known limitations, said plainly;
  - a guide to how the compiler works;
  - SECURITY.md, GOVERNANCE.md and an RFC process.

## 0.4.0

The first release since May: Elysium now makes servers, 3D games and board
programs, ports npm packages on the spot, and has editor support.

**Install:** `npm install -g elysium-lang`, then `elysium new app my-app` (or `web`, `game`, `cli`, `server`, `service`). Without Rust installed, `elysium run` runs your program on Node; install Rust (https://rustup.rs) for native builds.

### New
- **Libraries:** `elysium add <npm package>` takes a package from the Elysium registry, or ports it from npm on the spot (license kept, its tests ported and run) and shares the port for review. `elysium publish` sends a package of your own to the registry.
- **Editors:** `elysium lsp`, a language server: problems as you type, completion, go to definition, hover, formatting. The VS Code extension uses it. `elysium fmt` lays code out (`--check` for CI).
- **Web services:** `server.listen` with routes, JSON, HTML, async handlers; TLS.
- **Games:** 3D (camera, lights, lamps, cubes, spheres, planes, OBJ and glTF models with animation, soft shadows), sprites, sound, `game.ui` menus; WebGPU on the web.
- **Boards:** Raspberry Pi (GPIO, I2C, SPI) and ESP32 through Arduino (`--target arduino`); MQTT with QoS 0, 1 and 2 and TLS; drivers for BME280, SHT31, BH1750, MCP3008 and SSD1306.
- **Phones:** native SwiftUI and Jetpack Compose (`--target swiftui`, `--target compose`), and an Xcode project for the App Store (`--target xcode`).
- **Web apps:** `elysium dev` (rebuild and reload on save), components loaded lazily, tree shaking and minifying; `--release` obfuscates where the target can.
- **Coding agents:** `elysium mcp`, an MCP server (check, run, test, build, add packages, look things up, draw diagrams); `elysium new` sets it up for Claude Code and Cursor, and writes AGENTS.md.
- **Background services:** `elysium new service`: jobs on a schedule (`schedule "every 10 seconds" func job()`) with a health check, on Node, native and Dart. `process.run` runs another program with a time limit.
- **Diagrams:** `elysium diagram flow|calls|modules|data|infra` draws a function's flow chart, the call graph, the module chart, a UML class diagram, or what the program runs and talks to, as Mermaid, Markdown or a page.
- **The language:** `??` and nil checks, a typed standard library, `bits`, `env.flags()`, `datetime.nowMs()`, module variables; `spec` tests run on every target.

### Changed
- `elysium port` handles much more of JavaScript and TypeScript.
- Windows builds and runs everything the other systems do; macOS is tested on every push.

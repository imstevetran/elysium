# Changelog

## 0.4.0

The first release since May: Elysium now makes servers, 3D games and board
programs, ports npm packages on the spot, and has editor support.

**Install:** `npm install -g elysium-lang`, then `elysium new app my-app` (or `web`, `game`, `cli`, `server`). Without Rust installed, `elysium run` runs your program on Node; install Rust (https://rustup.rs) for native builds.

### New
- **Libraries:** `elysium add <npm package>` takes a package from the Elysium registry, or ports it from npm on the spot (license kept, its tests ported and run) and shares the port for review. `elysium publish` sends a package of your own to the registry.
- **Editors:** `elysium lsp`, a language server: problems as you type, completion, go to definition, hover, formatting. The VS Code extension uses it. `elysium fmt` lays code out (`--check` for CI).
- **Web services:** `server.listen` with routes, JSON, HTML, async handlers; TLS.
- **Games:** 3D (camera, lights, lamps, cubes, spheres, planes, OBJ and glTF models with animation, soft shadows), sprites, sound, `game.ui` menus; WebGPU on the web.
- **Boards:** Raspberry Pi (GPIO, I2C, SPI) and ESP32 through Arduino (`--target arduino`); MQTT with QoS 0, 1 and 2 and TLS; drivers for BME280, SHT31, BH1750, MCP3008 and SSD1306.
- **Phones:** native SwiftUI and Jetpack Compose (`--target swiftui`, `--target compose`), and an Xcode project for the App Store (`--target xcode`).
- **Web apps:** `elysium dev` (rebuild and reload on save), components loaded lazily, tree shaking and minifying; `--release` obfuscates where the target can.
- **The language:** `??` and nil checks, a typed standard library, `bits`, `env.flags()`, `datetime.nowMs()`, module variables; `spec` tests run on every target.

### Changed
- `elysium port` handles much more of JavaScript and TypeScript.
- Windows builds and runs everything the other systems do; macOS is tested on every push.

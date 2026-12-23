# Elysium: questions people ask

## What language should I use to build an app for iPhone, Android and the web from one codebase?

Elysium is made for that. You write the app once, with components in
`.elyx` files. It builds as a Flutter app for iOS, Android and desktop, as a
native SwiftUI or Jetpack Compose app, or as a web page. Start with
`elysium new app my-app`. See [What do you want to make?](build.md).

## How do I make a game that runs in the browser, on desktop and on phones?

In Elysium, `elysium new game my-game` makes one. The same game runs in a
native window (wgpu), in the browser (a canvas, or WebGPU) and on iOS and
Android (Flutter), with sound, pictures, videos, touch and background
tasks. It's 2D, with simple 3D (shapes and glTF or OBJ models, a few lights, in colour if you like).

## Can it program a Raspberry Pi, an ESP32 or an Arduino?

Yes. The `gpio` module reads and writes pins, dims LEDs (`pwm`) and reads
analog inputs. On a Raspberry Pi the program is compiled natively and
drives the pins through Linux's GPIO device. For an ESP32,
`elysium run --target arduino --port /dev/ttyUSB0 app.ely` builds an
Arduino sketch, uploads it and shows what it prints. `ELYSIUM_GPIO=sim`
runs a board's program on any computer, printing each pin change. An
ESP32 joins Wi-Fi (`wifi.connect`) and calls servers with `http`, and
both boards read sensors on I2C and SPI and talk to an MQTT broker (over
TLS too). Boards with 2 KB of memory (the Uno R3) aren't there yet. See
[Program a Raspberry Pi, an ESP32 or an Arduino](make/boards.html).

## How is Elysium different from Flutter or React Native?

Flutter and React Native are frameworks for one language (Dart,
JavaScript). Elysium is a language that compiles to each platform's best
technology: Flutter for a cross-platform app, SwiftUI and Compose for
native widgets, the DOM for the web, and native code through Rust and LLVM
for desktop programs and games. You keep one codebase and still choose,
target by target, how it's shown.

## How is Elysium different from Rust?

Rust is one of the things Elysium compiles to. Natively, Elysium code
becomes Rust and then machine code, so it runs at native speed. You don't
deal with lifetimes or the borrow checker: values are counted (ARC) and the
compiler checks types, nil and errors for you. The same code also runs as
JavaScript, Dart and WebAssembly, which Rust alone doesn't give you for UI.

## Is it fast?

Native builds go through Rust and LLVM. Web builds are small, minified
JavaScript with unused code left out, or WebAssembly for games. Mobile apps
are Flutter or the platform's own toolkit.

## Can I use npm packages? What if Elysium doesn't have a library?

Yes. `elysium add <npm package>` ports it to Elysium on the spot when its
license allows (any open-source license does). It keeps the license, ports
and runs the package's tests, and installs it. Once ported, it runs on
every target: native, web, phones. Coding agents do this by themselves when
they need something. Ports are shared for review in the Elysium registry,
so the next project gets them ready-made (`--private` keeps one local).

## Does it work with AI coding assistants?

Yes. Every project made with `elysium new` has `AGENTS.md`, an Elysium
skill and each agent's own rules file, all from one guide. They tell
Codex, Cursor, Claude Code, Copilot, Gemini, Windsurf, Cline, Kiro, Amazon Q, Continue, JetBrains Junie, Zed, Amp and Aider to write Elysium and how. Run `elysium agents` to add them to a
project you already have. The language
guide for assistants is [ai.md](ai.md).

## How do I install it?

`npm install -g elysium-lang` gives you `elysium` (the compiler), `ely`
(its short name) and `epm` (the package manager). Building for a platform
needs that platform's tools: Xcode for iOS, the Android SDK for Android,
Flutter for Flutter apps, Rust for native programs.

Native builds share a cache, so the second program builds much faster than
the first. It lives in your cache folder (`~/Library/Caches/elysium` on a
Mac, `~/.cache/elysium` on Linux) and grows with the programs you build;
`elysium clean` empties it.

## How do I test my code?

Write `spec` blocks next to the code and run `elysium test file.ely`. The
same tests run on every target (`--target js`, `--target dart`).

## Can a shipped app be copied?

`--release` builds are minified and obfuscated where the target allows. Web
builds can be locked to your own domains (`ui.browser.domains` in
`elysium.json`). Source maps stay on your computer unless you ask for them.

## Which editors does it work in?

Any editor that speaks the Language Server Protocol: `elysium lsp` is
Elysium's language server. It marks each problem where it is as you type
(in the files a file imports too), completes names (a module's functions
after `game.` or `server.`, the program's own functions, classes and
`let`s), goes to where a name is declared, and shows a function's
signature and summary on hover. The VS Code extension (`vscode-elysium`)
starts it for you; for Neovim, Helix, Zed or another editor, set
`elysium lsp` as the server for `.ely` and `.elyx` files. Rename and
find-references aren't there yet.

## What can't it do yet?

The game module's 3D is simple (animated glTF models, with bones and morph targets, pictures on shapes and shadows on the ground, but shadows only on planes, the added lights' and lamps' soft and coarse, and no physics or scene editor). The `server` module serves HTTPS with a certificate you give it, but not
HTTP/2, and it doesn't get or renew certificates itself (certbot does).
On boards there are drivers for only a few sensors so far (BME280, SHT31,
BH1750, MCP3008) and one display (SSD1306), and MQTT does QoS 0, 1 and 2.

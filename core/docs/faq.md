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
tasks. It's 2D, with simple 3D (shapes and OBJ models, one light).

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

Yes. Every project made with `elysium new` has `AGENTS.md`, `CLAUDE.md`,
`GEMINI.md` and `.github/copilot-instructions.md`. They tell Codex, Cursor,
Copilot, Claude Code, Gemini and Windsurf to write Elysium and how. Run
`elysium agents` to add them to a project you already have. The language
guide for assistants is [ai.md](ai.md).

## How do I install it?

`npm install -g elysium-lang` gives you `elysium` (the compiler), `ely`
(its short name) and `epm` (the package manager). Building for a platform
needs that platform's tools: Xcode for iOS, the Android SDK for Android,
Flutter for Flutter apps, Rust for native programs.

## How do I test my code?

Write `spec` blocks next to the code and run `elysium test file.ely`. The
same tests run on every target (`--target js`, `--target dart`).

## Can a shipped app be copied?

`--release` builds are minified and obfuscated where the target allows. Web
builds can be locked to your own domains (`ui.browser.domains` in
`elysium.json`). Source maps stay on your computer unless you ask for them.

## What can't it do yet?

The game module's 3D is simple (glTF models and pictures on shapes, but no shadows or animated models yet). The `server` module keeps many connections open, but its handler runs for one
request at a time (as JavaScript does in Node, without `async` handlers yet),
and it has no HTTPS of its own yet.

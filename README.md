# Elysium

[![npm](https://img.shields.io/npm/v/elysium-lang?color=7c3aed)](https://www.npmjs.com/package/elysium-lang)
[![CI](https://github.com/imstevetran/elysium/actions/workflows/ci.yml/badge.svg)](https://github.com/imstevetran/elysium/actions/workflows/ci.yml)
[![Discord](https://img.shields.io/badge/chat-Discord-5865F2)](https://discord.gg/b2jmJ65ep5)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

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
- **With a coding agent:** `claude mcp add elysium -- elysium mcp` gives Claude Code (or any MCP client) tools to check, run, test and build Elysium, add libraries and look up the docs.
- **For AI assistants and coding agents:** [ai.md](core/docs/ai.md) and [llms.txt](https://elysiumlang.github.io/llms.txt). Projects made with `elysium new` include `AGENTS.md`, an Elysium skill, and the rules files of Claude Code, Cursor, Copilot, Gemini, Windsurf, Cline, Kiro, Amazon Q, Continue, Junie and Aider, all from one guide, so agents write Elysium in them; `elysium agents` adds them to an existing project.

Need a library Elysium doesn't have? `elysium add <npm package>` takes it from the Elysium registry, or ports the npm package to Elysium on the spot (its license kept, its tests ported and run). Editors get problems as you type, completion, go-to-definition and hover from `elysium lsp`; `elysium fmt` fixes indentation and blank lines.

## Contributing

Elysium is young, and every report, port and fix moves it a long way. Ways in, smallest first:

- **Try it and tell us** what broke or what was missing: [open an issue](https://github.com/imstevetran/elysium/issues/new/choose).
- **Port a package**: `elysium add <npm package>` opens a pull request to the registry for you, so the next project gets it ready-made.
- **See where it's going**: the [roadmap](ROADMAP.md) and its [pinned issue](https://github.com/imstevetran/elysium/issues/2) list the steps, in order.
- **Pick up a [good first issue](https://github.com/imstevetran/elysium/labels/good%20first%20issue)**: each names the files to change and the test to add.
- **Ask, or show what you made**, on [Discord](https://discord.gg/b2jmJ65ep5).

[CONTRIBUTING.md](CONTRIBUTING.md) says how to build, test and find your way around. Coding agents are welcome contributors too: [AGENTS.md](AGENTS.md) is written for them.

## Support Elysium

Elysium is built by one developer, in the open and free to use. If it saves you time, you can help keep it going with a donation: [**paypal.me/imstevetran**](https://paypal.me/imstevetran). (The **Sponsor** button at the top of this page goes there too.)

## Learn more

| | |
| --- | --- |
| [What do you want to make?](https://elysiumlang.github.io/build.html) | Apps, web apps, games, terminal tools, services and boards, step by step |
| [Language reference](core/docs/SYNTAX.md) | Every construct, with examples |
| [UI, targets and games](core/docs/UI.md) | Components, each platform's backend, games and controls |
| [Porting JavaScript](core/docs/PORT.md) | How `elysium add` and `elysium port` turn npm packages into Elysium |
| [For AI assistants](core/docs/ai.md) | The guide `elysium agents` puts in projects |
| [Questions](core/docs/faq.md) | How it compares with Flutter, React Native and Rust |
| [Known limitations](core/docs/limitations.md) | What it can't do yet, said plainly |
| [Where it runs](core/docs/COMPAT.md) | Each module on each platform, and what it uses there |
| [Roadmap](ROADMAP.md), [changelog](CHANGELOG.md) | Where it's going, and what each release brought |

## How the repository is laid out

| Folder | What's in it |
| --- | --- |
| `core/src` | The compiler, in Rust: parser, type checker, and a backend per target (Rust, JavaScript, Dart, Swift, Kotlin, Arduino C++) |
| `core/src/std` | Standard modules written in Elysium (`input`) |
| `core/elysium-rt` | The runtime native programs link with (games, servers, boards) |
| `core/examples` | Example programs; `core/tests/js_expected` holds what each must print, the same on every target |
| `core/docs` | The website, mirrored to [elysiumlang.github.io](https://elysiumlang.github.io) |
| `packages/@elysium` | Official packages (sensors, BLE, Zigbee, auth) |
| `npm-package` | The `elysium-lang` npm package |

Elysium is MIT licensed. Building it and running the tests: [CONTRIBUTING.md](CONTRIBUTING.md).

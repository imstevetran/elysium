# How Elysium is run

## Who decides

Elysium has one lead maintainer, Steve Tran, who has the final say on the
language and what goes into a release. Maintainers review and merge pull
requests in the areas they know. Anyone who has had several good pull
requests merged in one area can be asked to become a maintainer of it.

## How a change gets in

- **Fixes, ports, examples, docs and tests**: a pull request. CI must pass
  on Linux, macOS and Windows, and a maintainer reviews it.
- **Changes to the language or to what every target does** (new syntax, a
  new standard module, a change in what a program prints): an RFC first,
  in [rfcs/](rfcs/README.md). It's a pull request too, so the discussion
  stays beside the text and can be found later.
- Talk about ideas early on [Discord](https://discord.gg/b2jmJ65ep5); the
  decision is made in the pull request.

What every change must keep true:

1. **One program prints the same thing on every target.** A change to a
   backend comes with an example in `core/examples` and its expected output
   in `core/tests/js_expected`, checked on JavaScript, native code and Dart.
2. **What the docs and the README say works.** A claim comes with an
   example or a test that shows it.
3. **Programs are written in Elysium.** The compiler and runtimes are Rust
   (and the JavaScript and Dart runtimes they ship); everything else is
   Elysium ([AGENTS.md](AGENTS.md)).

## Versions and stability

Elysium follows semantic versioning. Before 1.0, a minor release (0.5.0)
may change the language; each such change is listed in
[CHANGELOG.md](CHANGELOG.md) with what to write instead. A patch release
(0.4.1) only fixes. From 1.0 on, a program that builds keeps building
until the next major release.

## Conduct

Everyone in the project's spaces follows the
[code of conduct](CODE_OF_CONDUCT.md).

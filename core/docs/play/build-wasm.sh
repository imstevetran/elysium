#!/bin/sh
# Build the compiler for the playground (assets/js/playground.js): the
# elysium-web crate as WebAssembly, with its JavaScript bindings, into
# play/compiler/. Needs the wasm32-unknown-unknown target and wasm-bindgen
# 0.2.129 (cargo install wasm-bindgen-cli --version 0.2.129).
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" -p elysium-web --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir "$here/compiler" \
  "$root/target/wasm32-unknown-unknown/release/elysium_web.wasm"
ls -l "$here/compiler"

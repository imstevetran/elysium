#!/usr/bin/env bash
# Builds the playable examples on the site (core/docs/play/): each example
# compiled for the web into play/<name>/app/, with its source as highlighted
# HTML in play/<name>/source.html. The docs mirror publishes core/docs, so
# run this after changing an example or the compiler, and commit the result.
#
#   scripts/build-play.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
core="$root/core"
play="$core/docs/play"

# The compiler links LLVM 18 (Homebrew's, unless LLVM_SYS_181_PREFIX says).
if [ -z "${LLVM_SYS_181_PREFIX:-}" ] && [ -d /opt/homebrew/opt/llvm@18 ]; then
  export LLVM_SYS_181_PREFIX=/opt/homebrew/opt/llvm@18
fi
cargo build -q -p elysium --manifest-path "$root/Cargo.toml"
elysium="$root/target/debug/elysium"

# name|source (from core/examples)
examples=(
  "paddle|game/paddle.ely"
  "rocket|game/rocket.ely"
  "sprites|sprites/sprites.ely"
  "starminer|starminer/starminer.ely"
  "fingers|game/fingers.ely"
  "counter|counter.elyx"
  "todos|todo_app.elyx"
  "gallery|gallery/gallery.elyx"
)

for entry in "${examples[@]}"; do
  name="${entry%%|*}"
  source="$core/examples/${entry#*|}"
  out="$play/$name"
  rm -rf "${out:?}"
  mkdir -p "$out"
  "$elysium" build --target web --source-maps "$source" -o "$out/app" > /dev/null
  "$elysium" highlight "$source" --format html --output "$out/source.html"
  echo "built $name"
done

"$elysium" highlight-css > "$play/highlight.css"

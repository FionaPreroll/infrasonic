#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Package the terminal player of `cargo build --release -p infrasonic-tui` into dist/NAME.tar.gz (dist/NAME.zip on
# Windows): a folder NAME with the program, the licence and the README. TARGET is the build's --target, if any.
#
#   scripts/terminal-package.sh infrasonic-terminal-linux-x86_64
#   scripts/terminal-package.sh infrasonic-tui-v1.0.0-macos-arm64 aarch64-apple-darwin
set -euo pipefail

name=$1
root=$(cd "$(dirname "$0")/.." && pwd)
release="${CARGO_TARGET_DIR:-$root/target}/${2:+$2/}release"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$root/dist" "$work/$name"
cp "$root/LICENSE" "$root/README.md" "$work/$name/"

if [ -f "$release/infrasonic-tui.exe" ]; then
  cp "$release/infrasonic-tui.exe" "$work/$name/"
  (cd "$work" && 7z a "$root/dist/$name.zip" "$name" >/dev/null)
else
  cp "$release/infrasonic-tui" "$work/$name/"
  tar -C "$work" -czf "$root/dist/$name.tar.gz" "$name"
fi

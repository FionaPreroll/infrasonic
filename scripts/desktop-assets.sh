#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copy what the desktop player builds in from the other players into crates/desktop/assets, so that its crate on
# crates.io holds them: the Android app's starter presets and font, the web player's icon. With --check, only say
# whether the copies are current (CI).
#
#   scripts/desktop-assets.sh [--check]
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
assets=$root/crates/desktop/assets
sources=(
  "android/app/src/main/assets/visualizer:visualizer"
  "android/app/src/main/res/font/figtree.ttf:figtree.ttf"
  "crates/web/www/icon-512.png:icon-512.png"
)

if [ "${1:-}" = --check ]; then
  for s in "${sources[@]}"; do
    diff -r "$root/${s%%:*}" "$assets/${s##*:}" >/dev/null ||
      { echo "crates/desktop/assets/${s##*:} is out of date: run scripts/desktop-assets.sh" >&2; exit 1; }
  done
  exit 0
fi
mkdir -p "$assets"
for s in "${sources[@]}"; do
  rm -rf "${assets:?}/${s##*:}"
  cp -R "$root/${s%%:*}" "$assets/${s##*:}"
done

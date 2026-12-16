#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Package the desktop player of `cargo build --release -p infrasonic` into dist/NAME: a tar.gz with the program, a
# .desktop file and the icon on Linux, a zipped infrasonic.app on macOS (signed ad hoc, as Apple silicon needs), a
# zip with the .exe on Windows. Each with the licences. TARGET is the build's --target, if any.
#
#   scripts/desktop-package.sh infrasonic-desktop-linux-x86_64
#   scripts/desktop-package.sh infrasonic-v1.0.0-macos-x86_64 x86_64-apple-darwin
set -euo pipefail

name=$1
root=$(cd "$(dirname "$0")/.." && pwd)
bin="${CARGO_TARGET_DIR:-$root/target}/${2:+$2/}release/infrasonic"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
icon="$root/crates/web/www/icon-512.png"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$root/dist"

licences() {
  cp "$root/LICENSE" "$1/LICENSE"
  cp "$root/design/fonts/Figtree-OFL.txt" "$1/Figtree-OFL.txt"
}

case "$(uname -s)" in
  Linux)
    dir="$work/$name"
    mkdir -p "$dir"
    cp "$bin" "$dir/"
    cp "$root/crates/desktop/packaging/infrasonic.desktop" "$dir/"
    cp "$icon" "$dir/infrasonic.png"
    licences "$dir"
    tar -C "$work" -czf "$root/dist/$name.tar.gz" "$name"
    ;;
  Darwin)
    app="$work/infrasonic.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$bin" "$app/Contents/MacOS/"
    sed "s/@VERSION@/$version/g" "$root/crates/desktop/packaging/Info.plist" > "$app/Contents/Info.plist"
    set="$work/infrasonic.iconset"
    mkdir -p "$set"
    for size in 16 32 128 256 512; do
      sips -z "$size" "$size" "$icon" --out "$set/icon_${size}x${size}.png" >/dev/null
      sips -z $((size * 2)) $((size * 2)) "$icon" --out "$set/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$set" -o "$app/Contents/Resources/infrasonic.icns"
    licences "$app/Contents/Resources"
    codesign --force --deep --sign - "$app"
    ditto -c -k --keepParent "$app" "$root/dist/$name.zip"
    ;;
  MINGW* | MSYS*)
    dir="$work/$name"
    mkdir -p "$dir"
    cp "$bin.exe" "$dir/"
    licences "$dir"
    (cd "$work" && 7z a "$root/dist/$name.zip" "$name" >/dev/null)
    ;;
  *)
    echo "no package for $(uname -s)" >&2
    exit 1
    ;;
esac
ls -l "$root/dist"

#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Package the desktop player of `cargo build --release -p infrasonic-desktop` into dist/infrasonic-desktop-NAME:
# a tar.gz with the program, a .desktop file and the icon for linux-*, a zipped infrasonic.app for macos-* (signed
# ad hoc, as Apple silicon needs), a zip with the .exe for windows-*. Each with the licences.
#
#   scripts/desktop-package.sh linux-x86_64
set -euo pipefail

platform=$1
root=$(cd "$(dirname "$0")/.." && pwd)
bin="${CARGO_TARGET_DIR:-$root/target}/release/infrasonic-desktop"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
icon="$root/crates/web/www/icon-512.png"
name="infrasonic-desktop-$platform"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$root/dist"

licences() {
  cp "$root/LICENSE" "$1/LICENSE"
  cp "$root/design/fonts/Figtree-OFL.txt" "$1/Figtree-OFL.txt"
}

case "$platform" in
  linux-*)
    dir="$work/$name"
    mkdir -p "$dir"
    cp "$bin" "$dir/"
    cp "$root/crates/desktop/packaging/infrasonic.desktop" "$dir/"
    cp "$icon" "$dir/infrasonic.png"
    licences "$dir"
    tar -C "$work" -czf "$root/dist/$name.tar.gz" "$name"
    ;;
  macos-*)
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
  windows-*)
    dir="$work/$name"
    mkdir -p "$dir"
    cp "$bin.exe" "$dir/"
    licences "$dir"
    (cd "$work" && 7z a "$root/dist/$name.zip" "$name" >/dev/null)
    ;;
  *)
    echo "no package for $platform" >&2
    exit 1
    ;;
esac
ls -l "$root/dist"

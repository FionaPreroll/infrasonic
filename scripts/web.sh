#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Build the web player into target/web (static files, ready for any web server).
#
#   scripts/web.sh           build
#   scripts/web.sh --serve   build and serve on http://127.0.0.1:8098
#
# With INFRASONIC_PRESETS=1 the site also offers the visualizer's full preset collection (31 MB,
# downloaded from the Lactea fork's release below and checked against its SHA-256); the
# GitHub Pages deployment and the container image do. PRESETS_CACHE keeps the download.
#
# Needs: rustup target wasm32-unknown-unknown and wasm-bindgen-cli matching Cargo.lock.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/web}
T=wasm32-unknown-unknown
PRESETS_VERSION=1
PRESETS_SHA256=70363295b2bb2d50fa40f0e526bd3120c80718acd5d1d333520c447f476b0b22
PRESETS_RELEASE=https://github.com/FionaPreroll/lactea/releases/download/presets-v$PRESETS_VERSION
PRESETS_CACHE=${PRESETS_CACHE:-target/presets}
# The page is built for size; the audio and visualizer workers for speed. "About infrasonic"
# shows the commit and its date.
if INFRASONIC_COMMIT=$(git rev-parse --short HEAD 2>/dev/null); then
  INFRASONIC_DATE=$(git log -1 --format=%cs)
  export INFRASONIC_COMMIT INFRASONIC_DATE
fi
# The build: names the service worker's cache, and the page and its workers check that they are
# of the same one (crates/web/src/protocol.rs). The container image passes the tag or commit,
# since its build sees no .git.
VERSION=${VERSION:-$(git describe --tags --always --dirty 2>/dev/null || echo dev)}
export INFRASONIC_WEB_BUILD=$VERSION
cargo build -p infrasonic-web --target $T --profile web --bin infrasonic-web
cargo build -p infrasonic-web --target $T --profile web-worker \
  --bin infrasonic-engine-worker --bin infrasonic-visualizer-worker
rm -rf "$OUT"
mkdir -p "$OUT/pkg" "$OUT/visualizer"
wasm-bindgen --target web --no-typescript --out-dir "$OUT/pkg" "target/$T/web/infrasonic-web.wasm"
for w in infrasonic-engine-worker infrasonic-visualizer-worker; do
  wasm-bindgen --target web --no-typescript --out-dir "$OUT/pkg" "target/$T/web-worker/$w.wasm"
done
python3 scripts/wasm-strip.py "$OUT"/pkg/*.wasm
cp crates/web/www/* "$OUT/"

# The visualizer's starter presets, the ones the Android app ships, as one archive.
python3 - android/app/src/main/assets/visualizer "$OUT/visualizer/starter.zip" <<'PY'
import os, sys, zipfile
src, dst = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as z:
    for root, dirs, files in os.walk(src):
        dirs.sort()
        for f in sorted(files):
            path = os.path.join(root, f)
            info = zipfile.ZipInfo(os.path.relpath(path, src).replace(os.sep, "/"), (1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            with open(path, "rb") as fh:
                z.writestr(info, fh.read())
PY

if [ -n "${INFRASONIC_PRESETS:-}" ]; then
  zip=lactea-presets-$PRESETS_VERSION.zip
  mkdir -p "$PRESETS_CACHE"
  if ! echo "$PRESETS_SHA256  $PRESETS_CACHE/$zip" | sha256sum -c --status 2>/dev/null; then
    curl -fsSL --retry 3 -o "$PRESETS_CACHE/$zip" "$PRESETS_RELEASE/$zip"
    curl -fsSL --retry 3 -o "$PRESETS_CACHE/lactea-presets.json" "$PRESETS_RELEASE/lactea-presets.json"
  fi
  echo "$PRESETS_SHA256  $PRESETS_CACHE/$zip" | sha256sum -c --quiet
  grep -q "\"sha256\": *\"$PRESETS_SHA256\"" "$PRESETS_CACHE/lactea-presets.json"
  cp "$PRESETS_CACHE/$zip" "$PRESETS_CACHE/lactea-presets.json" "$OUT/visualizer/"
fi
sed -i.bak "s/__VERSION__/$VERSION/" "$OUT/sw.js" && rm "$OUT/sw.js.bak"

size() { gzip -9 -c "$1" | wc -c | awk '{printf "%.0f kB", $1 / 1000}'; }
first=0
for f in index.html tokens.css style.css config.js pkg/infrasonic-web.js pkg/infrasonic-web_bg.wasm; do
  first=$((first + $(gzip -9 -c "$OUT/$f" | wc -c)))
done
echo "first start (gzip): $((first / 1000)) kB; audio worker on first play: $(size "$OUT/pkg/infrasonic-engine-worker_bg.wasm");" \
  "visualizer on first show: $(size "$OUT/pkg/infrasonic-visualizer-worker_bg.wasm")"

if [ "${1:-}" = --serve ]; then
  exec python3 -m http.server 8098 --bind 127.0.0.1 --directory "$OUT"
fi

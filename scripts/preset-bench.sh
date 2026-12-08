#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Time the visualizer's presets off screen: one line of CSV per preset in target/preset-bench.csv,
# the slowest on the terminal (crates/visualizer/examples/preset_bench.rs).
#
#   scripts/preset-bench.sh [starter|full] [options of the bench, see --help]
#
# starter: the presets the Android app ships. full: the full collection (31 MB, downloaded once
# into PRESETS_CACHE like scripts/web.sh does, checked against its SHA-256).
# Built with the profiling profile, so that perf or samply can record the same run:
#   samply record target/profiling/examples/preset_bench --limit 20
set -euo pipefail
cd "$(dirname "$0")/.."
SET=${1:-starter}
shift || true
eval "$(grep -E '^PRESETS_(VERSION|SHA256|RELEASE)=' scripts/web.sh)"
PRESETS_CACHE=${PRESETS_CACHE:-target/presets}
OUT=${OUT:-target/preset-bench.csv}

# sha256sum is not on macOS
check() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
collections=()
if [ "$SET" = full ]; then
  zip=$PRESETS_CACHE/lactea-presets-$PRESETS_VERSION.zip
  mkdir -p "$PRESETS_CACHE"
  if ! echo "$PRESETS_SHA256  $zip" | check -c --status 2>/dev/null; then
    curl -fsSL --retry 3 -o "$zip" "$PRESETS_RELEASE/lactea-presets-$PRESETS_VERSION.zip"
  fi
  echo "$PRESETS_SHA256  $zip" | check -c --quiet
  collections=("$zip")
elif [ "$SET" != starter ]; then
  echo "usage: $0 [starter|full] [options]" >&2
  exit 2
fi

features=()
case "$(uname -s)" in Darwin|MINGW*|MSYS*) features=(--features bench-backends) ;; esac
cargo build --profile profiling -p infrasonic-visualizer --example preset_bench ${features[@]+"${features[@]}"}
mkdir -p "$(dirname "$OUT")"
target/profiling/examples/preset_bench ${collections[@]+"${collections[@]}"} --out "$OUT" "$@"
echo "CSV: $OUT" >&2

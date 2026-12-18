#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Which parts of ci.yml a pull request needs, from the files it changes: prints one line
# AREA=true|false for each area below (the job `changes` writes them to its outputs).
#
#   scripts/ci-changes.sh origin/main HEAD
#   git diff --name-only A B | scripts/ci-changes.sh -
#
# A file this script does not know turns everything on; a new kind of file only makes CI slower,
# never skips a check. The jobs workflows and deny always run.
set -euo pipefail
cd "$(dirname "$0")/.."

areas=(lint test e2e web android app crates)
declare -A need
for a in "${areas[@]}"; do need[$a]=false; done
on() { for a in "$@"; do need[$a]=true; done; }

if [ "${1:-}" = - ]; then files=$(cat); else files=$(git diff --name-only "$1...$2"); fi

while IFS= read -r f; do
  [ -n "$f" ] || continue
  case "$f" in
    # Read by tests in crates/core (every setting and config key is documented).
    docs/CONFIG.md | docs/features.md) on test e2e ;;
    # Only words. CHANGELOG.md and the snippets have a check of their own in the lint job.
    CHANGELOG.md | changelog.d/* | scripts/changelog.py | scripts/test_changelog.py) on lint ;;
    docs/* | *.md | LICENSE | .github/ISSUE_TEMPLATE/*) ;;
    # The visualizer's starter presets: the desktop and web players take copies of them.
    android/app/src/main/assets/visualizer/presets/*) on "${areas[@]}" ;;
    # The app's texts are written from texts/ (checked in the lint job).
    android/app/src/main/res/values*/strings.xml) on lint app ;;
    android/* | fastlane/* | scripts/android-*.sh | scripts/gradle-verification.sh) on app ;;
    crates/web/* | scripts/web.sh | scripts/wasm-strip.py) on lint e2e web ;;
    crates/desktop/* | scripts/desktop-*.sh | crates/tui/* | scripts/terminal-package.sh) on lint test e2e crates ;;
    crates/headless/*) on lint test e2e android ;;
    crates/ffi/*) on lint test e2e app ;;
    # The other workflows and their tools; the job workflows checks them.
    .github/workflows/ci.yml) on "${areas[@]}" ;;
    .github/workflows/* | .github/*.yml | .github/requirements*.txt) ;;
    *) on "${areas[@]}" ;;
  esac
done <<<"$files"

for a in "${areas[@]}"; do echo "$a=${need[$a]}"; done

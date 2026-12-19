#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Which parts of ci.yml a pull request needs, from the files it changes: prints one line
# AREA=true|false for each area below (the job `changes` writes them to its outputs).
#
#   scripts/ci-changes.sh origin/main HEAD
#   git diff --name-only --no-renames A B | scripts/ci-changes.sh -
#
# A file this script does not know turns everything on; a new kind of file only makes CI slower,
# never skips a check. The jobs workflows and deny always run.
set -euo pipefail
cd "$(dirname "$0")/.."

areas="lint test e2e web android app crates"
needed=" "
on() { for a in "$@"; do needed="$needed$a "; done; }
all() { on lint test e2e web android app crates; }

# --no-renames: a moved file counts where it came from too.
if [ "${1:-}" = - ]; then files=$(cat); else files=$(git diff --name-only --no-renames "$1...$2"); fi

while IFS= read -r f; do
  [ -n "$f" ] || continue
  # The first pattern that matches decides; * also matches across /.
  case "$f" in
    # The visualizer's starter presets and their notice: the desktop and web players take copies.
    android/app/src/main/assets/visualizer/*) all ;;
    # Copies checked by scripts/desktop-assets.sh in the lint job.
    crates/desktop/assets/*) on lint test e2e crates ;;
    # Written from design/ and texts/, or copied to the desktop player: checked in the lint job.
    android/app/src/main/res/font/* | android/app/src/main/res/values*/strings.xml | \
      android/app/src/main/kotlin/io/github/fionapreroll/infrasonic/ui/Tokens.kt) on lint app ;;
    # Read by tests in crates/core (every setting and config key is documented).
    docs/CONFIG.md | docs/features.md) on test e2e ;;
    # Only words. CHANGELOG.md and the snippets have a check of their own in the lint job.
    CHANGELOG.md | changelog.d/* | scripts/changelog.py | scripts/test_changelog.py) on lint ;;
    docs/* | *.md | LICENSE | .github/ISSUE_TEMPLATE/*) ;;
    android/* | fastlane/* | scripts/android-*.sh | scripts/gradle-verification.sh) on app ;;
    crates/web/* | scripts/web.sh | scripts/wasm-strip.py) on lint e2e web ;;
    crates/desktop/* | scripts/desktop-*.sh | crates/tui/* | scripts/terminal-package.sh) on lint test e2e crates ;;
    crates/headless/*) on lint test e2e android ;;
    crates/ffi/*) on lint test e2e app ;;
    # The other workflows and their tools; the job workflows checks them.
    .github/workflows/ci.yml) all ;;
    .github/workflows/*.yml | .github/dependabot.yml | .github/zizmor.yml | .github/requirements*.txt) ;;
    *) all ;;
  esac
done <<<"$files"

for a in $areas; do
  case "$needed" in *" $a "*) echo "$a=true" ;; *) echo "$a=false" ;; esac
done

#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Publish the workspace's crates on crates.io that it does not have in their current version yet, such as
# infrasonic-opus-decoder, whose version does not follow the workspace's. Cargo orders them by their
# dependencies and waits for each to reach the index. Further arguments go to `cargo publish`.
#
#   scripts/crates-publish.sh --dry-run
#   CARGO_REGISTRY_TOKEN=… scripts/crates-publish.sh --no-verify    # release.yml, job crates-io
set -euo pipefail

cd "$(dirname "$0")/.."

# The sparse index's path for a crate name: 1/a, 2/ab, 3/a/abc, ab/cd/abcd…
index_path() {
  case ${#1} in
    1 | 2) echo "${#1}/$1" ;;
    3) echo "3/${1:0:1}/$1" ;;
    *) echo "${1:0:2}/${1:2:2}/$1" ;;
  esac
}

packages=()
while read -r name version; do
  # 404 for a crate crates.io does not know yet; any other failure stops the script.
  index=$(curl -sS --retry 3 -w '\n%{http_code}' "https://index.crates.io/$(index_path "$name")")
  status=${index##*$'\n'}
  [[ $status == 200 || $status == 404 ]] || { echo "index.crates.io answered $status for $name" >&2; exit 1; }
  if [[ $status == 200 ]] && jq -e --arg v "$version" 'select(.vers == $v)' <<<"${index%$'\n'*}" >/dev/null; then
    echo "$name $version is on crates.io already"
  else
    packages+=(-p "$name")
  fi
done < <(cargo metadata --no-deps --format-version 1 --locked |
  jq -r '.packages[] | select(.publish != []) | "\(.name) \(.version)"')

if ((${#packages[@]} == 0)); then
  echo "Nothing to publish."
  exit 0
fi
cargo publish --locked "${packages[@]}" "$@"

#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Start Navidrome and gonic with the synthetic music from testdata/music, run a command with
# INFRASONIC_E2E_SERVERS pointing at them, then remove the containers.
#
#   scripts/e2e-servers.sh cargo test -p infrasonic-e2e
#   scripts/e2e-servers.sh --pull     only fetch the images (CI does this in a step of its own)
#   scripts/e2e-servers.sh --pins     print the pinned images (e2e-images.yml, scheduled.yml)
#
# NAVIDROME_IMAGE / GONIC_IMAGE run other images as they are, such as
# mirror.gcr.io/deluan/navidrome:latest (the nightly run in scheduled.yml does).
set -euo pipefail
cd "$(dirname "$0")/.."

# The servers the tests run against, pinned to a digest so that a new server release cannot turn
# a pull request red. The nightly run tests the newest release and says when a pin is behind;
# update both parts of a pin together, from `docker buildx imagetools inspect IMAGE:latest`.
PINS=(
  deluan/navidrome:0.65.0@sha256:9e53a54af883627d7c4ca54a7a11c804e4b89844544eb715656fa93badce0ce4
  sentriz/gonic:v0.23.0@sha256:7b2298d905149ecb7e57cdd3bf7a40082758b9bda2e24454b41c17c99bf25e8f
)

# Where a pinned image comes from, in this order: the copy in this repository's packages
# (e2e-images.yml), Google's mirror of Docker Hub, Docker Hub. A digest names the same image in
# every registry. Docker Hub refuses GitHub's runners often (429, "unauthorized"), hence last.
sources() { # pin
  local repo=${1%%[:@]*} digest=${1#*@}
  echo "ghcr.io/fionapreroll/infrasonic-e2e-${repo##*/}@$digest"
  echo "mirror.gcr.io/$repo@$digest"
  echo "docker.io/$repo@$digest"
}

pinned() { # pin; prints a local reference to the image, pulled from the first source that has it
  local round src out
  for src in $(sources "$1"); do
    if docker image inspect "$src" >/dev/null 2>&1; then echo "$src"; return 0; fi
  done
  for round in 1 2 3; do
    for src in $(sources "$1"); do
      if out=$(docker pull -q "$src" 2>&1); then echo "$src"; return 0; fi
      echo "${src%%/*}: ${out##*$'\n'}" >&2
    done
    [ "$round" = 3 ] || sleep $((round * 20))
  done
  echo "no registry gave $1" >&2
  return 1
}

image() { # override pin
  if [ -n "$1" ]; then
    if [ "${PULL:-}" ]; then docker pull -q "$1" >&2 || return 1; fi
    echo "$1"
  else
    pinned "$2"
  fi
}

case "${1:-}" in
  --pins) printf '%s\n' "${PINS[@]}"; exit 0 ;;
  --pull) PULL=1 ;;
esac
NAVIDROME_IMAGE=$(image "${NAVIDROME_IMAGE:-}" "${PINS[0]}")
GONIC_IMAGE=$(image "${GONIC_IMAGE:-}" "${PINS[1]}")
[ "${PULL:-}" ] && exit 0

MUSIC="$PWD/testdata/music"
SUFFIX="$$"
ND="infrasonic-e2e-navidrome-$SUFFIX"
GO="infrasonic-e2e-gonic-$SUFFIX"

cleanup() { docker rm -f "$ND" "$GO" >/dev/null 2>&1 || true; }
trap cleanup EXIT

docker run -d --rm --name "$ND" -p 127.0.0.1::4533 -v "$MUSIC:/music:ro" \
  -e ND_LOGLEVEL=warn -e ND_ENABLEEXTERNALSERVICES=false -e ND_AGENTS= \
  -e ND_ENABLEINSIGHTSCOLLECTOR=false -e ND_ENABLESHARING=true "$NAVIDROME_IMAGE" >/dev/null
docker run -d --rm --name "$GO" -p 127.0.0.1::80 -v "$MUSIC:/music:ro" \
  --tmpfs /podcasts --tmpfs /playlists --tmpfs /cache --tmpfs /data \
  -e GONIC_SCAN_AT_START_ENABLED=true "$GONIC_IMAGE" >/dev/null

port() { docker port "$1" "$2/tcp" | head -1 | sed 's/.*://'; }
ND_URL="http://127.0.0.1:$(port "$ND" 4533)"
GO_URL="http://127.0.0.1:$(port "$GO" 80)"
API="u=admin&p=admin&v=1.16.1&c=e2e&f=json"

wait_for() { # url
  for _ in $(seq 1 120); do
    if curl -fs "$1" >/dev/null 2>&1; then return 0; fi
    sleep 0.5
  done
  echo "server at $1 did not come up" >&2
  return 1
}

# Navidrome: create the admin user on first start.
wait_for "$ND_URL/ping"
curl -fs -X POST -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"admin"}' "$ND_URL/auth/createAdmin" >/dev/null || true
wait_for "$GO_URL/rest/ping?$API"

# Wait until both libraries are scanned (9 songs).
for url in "$ND_URL" "$GO_URL"; do
  for _ in $(seq 1 120); do
    n=$(curl -fs "$url/rest/getRandomSongs?size=100&$API" 2>/dev/null \
      | grep -o '"isDir":false' | wc -l || true)
    [ "${n:-0}" -ge 9 ] && break
    curl -fs "$url/rest/startScan?$API" >/dev/null 2>&1 || true
    sleep 1
  done
done

export INFRASONIC_E2E_SERVERS="navidrome=$ND_URL;gonic=$GO_URL"
echo "INFRASONIC_E2E_SERVERS=$INFRASONIC_E2E_SERVERS"
"$@"

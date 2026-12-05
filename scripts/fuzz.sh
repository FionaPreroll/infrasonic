#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Run every fuzz target for a while (needs nightly and cargo-fuzz).
#
#   scripts/fuzz.sh [seconds per target] [target...]
#
# Seeds the decoder corpus with the files from testdata/music (prefixed with a format hint
# byte) and the response corpus with typical server answers.
set -euo pipefail
cd "$(dirname "$0")/../fuzz"
SECS=${1:-60}
shift || true
TARGETS=("$@")
if [ ${#TARGETS[@]} -eq 0 ]; then
  mapfile -t TARGETS < <(cargo +nightly fuzz list)
fi

seed_decode() {
  local dir=corpus/decode i=0
  mkdir -p "$dir"
  # Hint byte = index into HINTS in fuzz_targets/decode.rs.
  declare -A hint=([mp3]=1 [flac]=2 [ogg]=3 [opus]=4 [m4a]=5)
  while IFS= read -r -d '' f; do
    local ext=${f##*.}
    printf "\\x$(printf %02x "${hint[$ext]:-0}")" | cat - "$f" > "$dir/seed-$i.$ext"
    i=$((i + 1))
  done < <(find ../testdata/music -type f -print0)
}

seed_responses() {
  local dir=corpus/subsonic_response
  mkdir -p "$dir"
  printf '\x00{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome","openSubsonic":true}}' > "$dir/ping"
  printf '\x00{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Wrong username or password"}}}' > "$dir/error"
  printf '\x06{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{"artist":[{"id":"1","name":"A","albumCount":2}],"album":[{"id":2,"name":"B","title":"B","songCount":3}],"song":[{"id":"3","parent":"2","isDir":false,"title":"C","duration":180,"replayGain":{"trackGain":-6.5}}]}}}' > "$dir/search"
  printf '\x08{"subsonic-response":{"status":"ok","version":"1.16.1","playQueue":{"entry":[{"id":"3","title":"C"}],"current":"3","position":1500}}}' > "$dir/queue"
}

# The starter presets the app ships.
seed_presets() {
  local dir=corpus/preset
  mkdir -p "$dir"
  find ../android/app/src/main/assets/visualizer/presets -name '*.milk' -exec cp {} "$dir/" \;
}

# Typical messages between phone and TV.
seed_remote() {
  local dir=corpus/remote
  mkdir -p "$dir"
  printf '{"type":"hello","version":1,"phone":"00112233445566778899aabbccddeeff","token":"%064d"}' 0 > "$dir/hello"
  printf '{"type":"play","ids":["tr-1","tr-2"],"start":1}' > "$dir/play"
  printf '{"type":"command","command":{"type":"seek","seconds":12.5}}' > "$dir/seek"
  printf '{"type":"use_server","server":{"name":"home","url":"https://music.example","credential":{"kind":"token","username":"u","token":"t","salt":"s"},"allow_self_signed":false,"pinned_certificate":null}}' > "$dir/server"
  printf '{"type":"event","event":{"Position":{"position":1.5,"duration":3.0}},"status":{"state":"Playing","current":null,"current_index":0,"position":1.5,"duration":3.0,"volume":80,"repeat":"All","queue":[],"underruns":0,"replay_gain_db":null}}' > "$dir/event"
}

# The local library's test files, with the index of their name in fuzz_targets/local_tags.rs.
seed_local_tags() {
  local dir=corpus/local_tags i=0
  mkdir -p "$dir"
  declare -A name=([mp3]=1 [flac]=2 [ogg]=3 [opus]=4 [m4a]=5 [webm]=8 [mka]=8)
  while IFS= read -r -d '' f; do
    local ext=${f##*.}
    printf "\\x$(printf %02x "${name[$ext]:-0}")" | cat - "$f" > "$dir/seed-$i.$ext"
    i=$((i + 1))
  done < <(find ../testdata/local ../testdata/music ../testdata/matroska -type f -print0)
}

# The Matroska test files, each with a short and a long title (the first byte).
seed_matroska_edit() {
  local dir=corpus/matroska_edit i=0
  mkdir -p "$dir"
  for f in ../testdata/matroska/*; do
    printf '\x01' | cat - "$f" > "$dir/seed-$i"
    printf '\x40' | cat - "$f" > "$dir/seed-$((i + 1))"
    i=$((i + 2))
  done
}

# Answers of MusicBrainz as the tests have them.
seed_musicbrainz() {
  mkdir -p corpus/musicbrainz
  cp ../crates/library/tests/musicbrainz/*.json corpus/musicbrainz/
}

seed_decode
seed_local_tags
seed_matroska_edit
seed_musicbrainz
seed_responses
seed_presets
seed_remote
for t in "${TARGETS[@]}"; do
  echo "== $t ($SECS s)"
  cargo +nightly fuzz run "$t" -- -max_total_time="$SECS" -rss_limit_mb=2048 -timeout=10
done

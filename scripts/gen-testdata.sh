#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Regenerates the synthetic test music in testdata/music, testdata/gapless, testdata/local and
# testdata/matroska.
# Needs ffmpeg.
# The files are sine tones generated here, so there are no third-party rights in them.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=testdata/music
rm -rf "$OUT"
mkdir -p "$OUT"

# tone <file> <freq> <seconds> <artist> <album> <title> <track> <year> <genre> [extra ffmpeg args]
tone() {
  local file=$1 freq=$2 secs=$3 artist=$4 album=$5 title=$6 track=$7 year=$8 genre=$9
  shift 9
  mkdir -p "$(dirname "$file")"
  ffmpeg -nostdin -loglevel error -y \
    -f lavfi -i "sine=frequency=${freq}:sample_rate=44100:duration=${secs}" \
    -f lavfi -i "sine=frequency=$((freq * 3 / 2)):sample_rate=44100:duration=${secs}" \
    -filter_complex "[0:a][1:a]join=inputs=2:channel_layout=stereo,volume=0.5[a]" -map "[a]" \
    -metadata artist="$artist" -metadata album_artist="$artist" -metadata album="$album" \
    -metadata title="$title" -metadata track="$track" -metadata date="$year" \
    -metadata genre="$genre" "$@" "$file"
}

A="$OUT/Infrasonic Test Ensemble/Sine Studies (2024)"
tone "$A/01 - Low A.flac" 220 4 "Infrasonic Test Ensemble" "Sine Studies" "Low A" 1 2024 Electronic -c:a flac
tone "$A/02 - Middle A.flac" 440 4 "Infrasonic Test Ensemble" "Sine Studies" "Middle A" 2 2024 Electronic -c:a flac
tone "$A/03 - High A.flac" 880 4 "Infrasonic Test Ensemble" "Sine Studies" "High A" 3 2024 Electronic -c:a flac

B="$OUT/The Codec Quartet/Formats Live (2025)"
tone "$B/01 - MP3 Song.mp3" 330 5 "The Codec Quartet" "Formats Live" "MP3 Song" 1 2025 Jazz -c:a libmp3lame -b:a 128k
tone "$B/02 - Vorbis Song.ogg" 350 5 "The Codec Quartet" "Formats Live" "Vorbis Song" 2 2025 Jazz -c:a libvorbis -q:a 3
tone "$B/03 - Opus Song.opus" 370 5 "The Codec Quartet" "Formats Live" "Opus Song" 3 2025 Jazz -c:a libopus -b:a 96k
tone "$B/04 - AAC Song.m4a" 390 5 "The Codec Quartet" "Formats Live" "AAC Song" 4 2025 Jazz -c:a aac -b:a 128k

C="$OUT/Black Noise Collective/Black Album (2023)"
tone "$C/01 - Black Hole.mp3" 262 3 "Black Noise Collective" "Black Album" "Black Hole" 1 2023 Ambient -c:a libmp3lame -b:a 96k
tone "$C/02 - Blackout.mp3" 294 3 "Black Noise Collective" "Black Album" "Blackout" 2 2023 Ambient -c:a libmp3lame -b:a 96k

echo "generated:"; find "$OUT" -type f | sort

# Gapless sets: one continuous 6 s signal cut into three 2 s parts (88200 frames, which is not
# a multiple of any codec frame size), encoded separately per format. Played back to back
# they must give the original signal without gaps or clicks (crates/engine/tests/gapless.rs).
# The FLAC parts are lossless and serve as the reference. All parts carry ReplayGain tags.
G=testdata/gapless
rm -rf "$G"
mkdir -p "$G"
ffmpeg -nostdin -loglevel error -y \
  -f lavfi -i "sine=frequency=440:sample_rate=44100:duration=6" \
  -f lavfi -i "sine=frequency=660:sample_rate=44100:duration=6" \
  -filter_complex "[0:a][1:a]join=inputs=2:channel_layout=stereo,volume=0.5[a]" -map "[a]" \
  -c:a pcm_s16le "$G/reference.wav"
trap 'rm -f "$G/reference.wav"' EXIT
part() {
  local ext=$1 n=$2
  shift 2
  mkdir -p "$G/$ext"
  ffmpeg -nostdin -loglevel error -y -i "$G/reference.wav" \
    -af "atrim=start_sample=$(((n - 1) * 88200)):end_sample=$((n * 88200)),asetpts=N/SR/TB" \
    -metadata title="Gapless $n" -metadata album="Gapless $ext" -metadata track="$n" \
    -metadata REPLAYGAIN_TRACK_GAIN="-3.00 dB" -metadata REPLAYGAIN_TRACK_PEAK="0.5" \
    -metadata REPLAYGAIN_ALBUM_GAIN="-4.50 dB" -metadata REPLAYGAIN_ALBUM_PEAK="0.5" \
    "$@" "$G/$ext/part$n.$ext"
}
for n in 1 2 3; do
  part flac $n -c:a flac
  part mp3 $n -c:a libmp3lame -b:a 192k
  part ogg $n -c:a libvorbis -q:a 5
  part opus $n -c:a libopus -b:a 128k
  part m4a $n -c:a aac -b:a 192k
done
echo "gapless:"; find "$G" -type f | sort

# A local library with poor tags on purpose (crates/library/tests/library.rs): files without
# tags, a compilation without album artist, one with only the compilation flag, an album split
# into disc folders, "feat." credits, mojibake and a file that is no audio. Short and small.
L=testdata/local
rm -rf "$L"
# local_tone <file> <freq> [-metadata key=value ...] -c:a <codec> ...
local_tone() {
  local file=$1 freq=$2
  shift 2
  mkdir -p "$(dirname "$file")"
  ffmpeg -nostdin -loglevel error -y \
    -f lavfi -i "sine=frequency=${freq}:sample_rate=22050:duration=1" \
    -map_metadata -1 -ac 1 "$@" "$file"
}
mp3() { local_tone "$1" "$2" "${@:3}" -c:a libmp3lame -b:a 32k; }
flac() { local_tone "$1" "$2" "${@:3}" -c:a flac; }
ogg() { local_tone "$1" "$2" "${@:3}" -c:a libvorbis -q:a 0; }

mp3 "$L/Loose/Ada Sine - Morning Tone.mp3" 300
ogg "$L/Loose/02 Evening Tone.ogg" 310
local_tone "$L/Loose/Tagged Single.opus" 320 -metadata title="Night Tone" -metadata artist="ada sine" -c:a libopus -b:a 16k

C="$L/Collection"
W="$C/Ada Sine/Waves (2021)"
flac "$W/CD1/01 - First Wave.flac" 330 -metadata "title=First Wave" -metadata "artist=Ada Sine" -metadata "album=Waves" -metadata "track=1"
flac "$W/CD2/01 - Second Wave.flac" 340 -metadata "title=Second Wave" -metadata "artist=Ada Sine" -metadata "album=Waves" -metadata "track=1"
local_tone "$W/CD2/02 - Third Wave.m4a" 350 -metadata "title=Third Wave" -metadata "artist=Ada Sine & Cleo Hertz" \
  -metadata "album=Waves" -metadata "track=2" -c:a aac -b:a 32k
mp3 "$C/Various/Sine Hits/01.mp3" 360 -metadata "title=Hit One" -metadata "artist=Ada Sine feat. Bo Tone" -metadata "album=Sine Hits" -metadata "track=1" -metadata "date=2020"
mp3 "$C/Various/Sine Hits/02.mp3" 370 -metadata "title=Hit Two" -metadata "artist=Bo Tone" -metadata "album=Sine Hits" -metadata "track=2" -metadata "date=2020"
mp3 "$C/Various/Sine Hits/03.mp3" 380 -metadata "title=Hit Three" -metadata "artist=Cleo Hertz" -metadata "album=Sine Hits" -metadata "track=3" -metadata "date=2020"
mp3 "$C/Mixes/Sine Hits/01 - Mix.mp3" 390 -metadata "title=Mix" -metadata "artist=DJ Square" -metadata "album_artist=DJ Square" -metadata "album=Sine Hits"
flac "$C/Flagged/01.flac" 400 -metadata "title=Flag One" -metadata "artist=Ada Sine" -metadata "album=Flag Album" -metadata "track=1" -metadata "compilation=1"
flac "$C/Flagged/02.flac" 410 -metadata "title=Flag Two" -metadata "artist=Bo Tone" -metadata "album=Flag Album" -metadata "track=2" -metadata "compilation=1" \
  -metadata "lyrics=[00:00.00]Flag two, line one
[00:00.50]Flag two, line two"
mp3 "$C/Bo Tone - Lost Album (2019)/03 Untitled Tone.mp3" 420
ogg "$C/Duo/Together.ogg" 430 -metadata "title=Together" -metadata "artist=Duo & Partner" -metadata "album=Duo Album"
mp3 "$C/Motortone/Noise/01 - Loud.mp3" 440 -metadata "title=Loud" -metadata "artist=MotÃ¶rtone" -metadata "album=Noise" -metadata "genre=Ambient;Drone"
# A cover picture beside an album, lyrics beside a song.
ffmpeg -nostdin -loglevel error -y -f lavfi -i "color=c=0x3366cc:s=16x16" -frames:v 1 "$W/cover.jpg"
printf '[00:00.00]Loud, line one\n[00:00.50]Loud, line two\n' > "$C/Motortone/Noise/01 - Loud.lrc"
mkdir -p "$C/Broken"
echo "This is no audio file." > "$C/Broken/not audio.mp3"
echo "local:"; find "$L" -type f | sort

# Matroska and WebM tagged as ffmpeg (and so yt-dlp) tags them, for crates/library/tests/library.rs:
# the title in the segment's information, the rest at the album level, a date as yt-dlp writes it,
# the cover as an attached file.
M=testdata/matroska
rm -rf "$M"
local_tone "$M/Web Tone.webm" 450 -metadata "title=Web Tone" -metadata "artist=Ada Sine" -metadata "album=Web Album" \
  -metadata "date=20190315" -metadata "track=4" -metadata "genre=Ambient" -ar 48000 -c:a libopus -b:a 16k
local_tone "$M/Mka Tone.mka" 460 -metadata "title=Mka Tone" -metadata "artist=Bo Tone" -metadata "album_artist=Various Artists" \
  -metadata "album=Mka Album" -metadata "track=3/9" -metadata "disc=2" -metadata "compilation=1" -c:a flac \
  -attach "$W/cover.jpg" -metadata:s:t mimetype=image/jpeg -metadata:s:t filename=cover.jpg
echo "matroska:"; find "$M" -type f | sort

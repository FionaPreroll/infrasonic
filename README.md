# infrasonic

[![CI](https://github.com/FionaPreroll/infrasonic/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/FionaPreroll/infrasonic/actions/workflows/ci.yml)
[![Coverage](https://codecov.io/gh/FionaPreroll/infrasonic/graph/badge.svg?branch=main)](https://app.codecov.io/gh/FionaPreroll/infrasonic)

A music player for [Subsonic](http://www.subsonic.org/pages/api.jsp) and
[OpenSubsonic](https://opensubsonic.netlify.app/) servers such as Navidrome and gonic, written in
Rust. It comes as a terminal player, the successor of
[STMPS](https://github.com/spezifisch/stmps), as a web player that runs the same engine in the
browser, as an Android app, and as a desktop player for the music on your computer.

infrasonic plays only what your server streams. It does not need mpv, VLC or any other external
player: decoding (MP3, FLAC, Vorbis, Opus, AAC/ALAC, WAV/AIFF), resampling, gapless playback and
output are done in Rust.

## Terminal player

To install the latest build, download the archive for your system from
[`terminal-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/terminal-latest) (Linux
x86_64, macOS on Apple silicon, Windows); every push to `main` that passes CI and changes the
player replaces it. Or build it yourself:

```sh
cargo install --locked --path crates/tui
infrasonic                                   # first start asks for your server
infrasonic https://user:password@music.example.org   # STMPS-style one-off connection
```

The sections are those of the other players, numbered `1`–`9` in the order set in Settings ›
Appearance, where each can be switched off and moved; sections the server lacks are left out.

| Section | What it shows |
|---|---|
| Albums | An album list on the left (All, Random, Favorites, Top rated, Recently added, Recently played, Most played; `[` and `]` switch), the album page on the right. |
| Artists | Artists by tags, their albums, an album's songs. |
| Songs | Every song of the server, loaded while scrolling, or the favorites (`[` `]`). |
| Genres | Genres and their albums. |
| Playlists | Your playlists and their songs: play, queue, create, delete, remove songs. |
| Folders | The server's folders. |
| Local | The music in your own folders (Settings › Local music) by album, artist or folder. |
| Bookmarks | Songs with a saved position; Enter plays from there, `d` deletes. |
| Offline | The songs kept for offline use; `d` lets one go. |

The player at the bottom shows the playing song, its progress, repeat and volume. `w` shows its
queue (reorder, remove, shuffle, save as playlist, `R` loads the queue saved on the server) and
`L` its lyrics; synchronised lyrics (OpenSubsonic, LRC) follow the music. The same key or `Esc`
goes back. `E` opens the equalizer: `j`/`k` pick the preamp or a band, `h`/`l` move it by 1 dB,
`[`/`]` choose a preset, `0` resets a row and Space turns it on or off. `/` searches the server, `F9` opens Settings: Playback and Offline and storage (`Enter` or `J`
steps a setting to its next value, `K` back), Appearance, Local music (`a` adds a folder, `x`
leaves one inside it out, `d` removes, `R` reads them again), Servers, Troubleshooting (the log;
`e` saves an error report for the developer next to the log file) and About infrasonic. Changes
there are saved in the configuration file.

Press `?` for every key. The defaults follow STMPS: `p` or Space play/pause, `<`/`>` previous and
next track, `,`/`.` seek, `-`/`=` volume, `Enter` play, `a` add to queue, `i` play next, `y`
favorite, `A` add to a playlist, `r` add random songs, `S` similar songs, `f` filter any list,
`q` quit. Lists also take `j`/`k`, `h`/`l`, `g`/`G`, PgUp/PgDn and the mouse. In the queue,
`K`/`J` move a song. New in infrasonic: `*` rates a song (0–5 stars), `O` keeps songs, albums or
playlists for offline use, `b` bookmarks the position in the playing song, and `F2` switches
between server profiles.

`:` opens the command palette. Type to filter every action of the current page, or enter a
command: `volume 40`, `seek 1:30`, `theme light`, `language de`, `profile work`,
`years 1990-1999`.

Without a connection to the server (or with `--offline`), infrasonic starts with the songs kept
offline and the local music.

Also included: scrobbling (Last.fm rules; plays made while the server is away are sent later),
gapless playback for every format (also across sample rate changes), ReplayGain from the server
or the file tags, a persistent audio cache with preloading of the next songs, queue sync with the
server (restored on start, saved on quit), system media keys (MPRIS on Linux, Now Playing on
macOS, SMTC on Windows) and cover art in Kitty, iTerm2 and Sixel terminals (half blocks
elsewhere).

### Configuration

The configuration lives in `~/.config/infrasonic/config.toml` on Linux and macOS and in
`%APPDATA%\infrasonic\config.toml` on Windows. An existing STMPS `stmp.toml` is imported on the
first start, or with `infrasonic --import-stmps [FILE]`.

```toml
default_profile = "home"

[profiles.home]
url = "https://music.example.org"
username = "me"
# Pick one: the system keyring (infrasonic --store-password home), a command, or INFRASONIC_PASSWORD.
password_command = "pass show music.example.org"
# auth = "token" (default), "plain" (legacy servers) or "apikey" with api_key = "…"

[playback]                # also in Settings › Playback, like [offline]
volume = 80
scrobble = true
max_bit_rate = 0          # kbit/s; 0 streams the original file
# format = "opus"         # what the server transcodes to when max_bit_rate is set
sync_queue = true         # restore the queue saved on the server, save it when quitting
random_songs = 50
seek_step = 10
# device = "…"            # see infrasonic --list-devices
replay_gain = "auto"      # off, track, album, or auto (album gain when the queue plays an album)
replay_gain_preamp = 0.0  # dB
replay_gain_fallback = 0.0  # dB for songs without ReplayGain data
prevent_clipping = true
crossfade_secs = 0.0      # 0 plays gaplessly
preload_songs = 2         # songs downloaded ahead of the playing one
resume_after_minutes = 15 # tracks this long start where they were left; 0 turns it off

[offline]
cache_mb = 2048           # audio cache; pinned songs do not count and are never evicted
auto_favorites = false    # keep starred songs pinned, and unpin them when unstarred
# download_bit_rate = 192 # kbit/s of pinned songs; unset keeps them as they stream

[appearance]
language = "auto"         # en, de, or auto (from LANG)
theme = "system"          # system, light, dark or black; picks the terminal theme below if unset

[ui]                      # what only the terminal player has
cover_art = true
mouse = true
# theme = "default"       # default, light, mono, infrasonic, infrasonic-light (the other
                          # players' colours, for true-colour terminals) or a file themes/NAME.toml

[ui.colors]               # single colours on top of the theme: names, "#rrggbb" or 0–255
# accent = "#88c0d0"      # also dim, error, warn, playing, header, selected_fg, selected_bg

[local]                   # the local music, also set in Settings › Local music
folders = ["/home/me/Music"]
excluded = ["/home/me/Music/Recordings"]

[equalizer]               # also set with E; left out of the file while off and flat
on = false
preamp_db = 0.0
gains_db = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]  # 31 Hz to 16 kHz, -12 to +12 dB

[keys]                    # "context.action" = key or list; see the help (?) for the names
# "queue.remove" = ["x", "Del"]
# "global.toggle_pause" = "Ctrl-t"
```

Contexts are `global`, `list`, `browser` (every section but Playlists), `queue`, `playlists`,
`search` and `settings`; action names are the ones the command palette accepts, such as
`toggle_pause`, `star`, `pin`, `open_queue` or `page_6`. Keys look like `x`, `X`, `Ctrl-x`, `Alt-x`, `Enter`, `Space`, `Tab`, `Del`, `PgUp` or
`F5`. Conflicting bindings are reported in the log.

Other options: `--profile NAME`, `--list`, `--add-profile`, `--config FILE`, `--log-file FILE`,
`--offline`.
The log goes to `~/.local/state/infrasonic/infrasonic.log` (moved aside to `infrasonic.log.1` at
512 KiB); `INFRASONIC_LOG=debug` makes it verbose.

Building on Linux needs the ALSA and D-Bus headers (`libasound2-dev libdbus-1-dev pkg-config` on
Debian and Ubuntu).

## Web player

The web player is a static site: the page (Leptos) and the engine run as WebAssembly, the engine
in a Web Worker that feeds an AudioWorklet, so albums play gapless with exact ReplayGain. Where
that does not work well (iPhone and iPad, browsers without AudioWorklet) and for internet radio,
the browser's own audio element plays instead; the setting can be changed by hand.

It covers what you use Navidrome's web UI for as a listener: albums with covers and sorting
(newest, recently played, most played, top rated, favorites, random, A–Z, by genre and years),
artist pages with biography, top songs and similar artists, playlists with drag and drop, the
queue, synced lyrics, favorites and ratings, search, internet radio and shares. Besides that:
the queue is saved on the server and picked up on other devices, several servers can be saved
as profiles, light and dark theme, English and German, Media Session (lock screen, media keys)
and keyboard shortcuts (`?` shows them). It installs as an app (PWA) and works offline as far as
the player itself goes. The first visit transfers about 0.75 MB; the audio worker (0.8 MB) loads
with the first song.

The visualizer (`v`, or the button in the player bar) is the Android app's: MilkDrop presets
rendered by Lactea, the oscilloscope and the spectrum waterfall, from what the engine plays.
It renders with WebGPU in a worker of its own (Chrome and Edge, Safari 26, Firefox on Windows
and macOS; over HTTPS or `localhost`), into the cover of the player bar, on a page of its own or
in full screen, and loads (0.8 MB) the first time it shows. Pictures follow the sound:
the audio worker sends what it hands the worklet with the time until it is heard. With the
browser's audio element (iPhone and iPad, internet radio) there is no audio for it. Favorites,
skipped presets and lists of your own stay in the browser, as do the settings. The site serves
the 24 starter presets; the Pages deployment and the container image also offer the full Cream
of the Crop collection (about 9,000 presets, 31 MB), which the browser keeps only if you ask
(Settings › Visualizer), checked against its SHA-256 and every file against its manifest. You
can also add ZIP files of presets of your own.

Settings › Troubleshooting downloads an error report for the developer: the browser, the settings
that matter, what the page and its workers logged (kept in the browser across reloads) and how
each visualizer preset ran.

Logins stay in the browser: with an API key (OpenSubsonic) no password is stored at all,
otherwise a salted token. The player only talks to your server, which must allow cross-origin
requests (Navidrome and gonic do). A player served over HTTPS, like the one on GitHub Pages,
can only reach servers over HTTPS: browsers block plain `http://` requests from an HTTPS page,
so a server at `http://192.168.…` in your home network needs a self-hosted player (below) or
HTTPS. Over plain HTTP the browser allows no AudioWorklet, so the player falls back to the
browser's audio element (no gapless playback, no offline start); HTTPS or `localhost` gets the
full player.

**Container image** (amd64 and arm64, static-web-server, runs as a non-root user). `:latest` is
the latest release, `:snapshot` follows `main`.

```sh
docker run -d -p 8080:8080 -e INFRASONIC_SERVER=https://music.example.org \
  ghcr.io/fionapreroll/infrasonic-web
```

Compose examples are in [`crates/web/docker`](crates/web/docker):
[`compose.yml`](crates/web/docker/compose.yml) serves the player on port 8080,
[`compose.tailscale.yml`](crates/web/docker/compose.tailscale.yml) serves it at
`https://infrasonic.<tailnet>.ts.net` through a Tailscale sidecar with a certificate.
Copy [`example.env`](crates/web/docker/example.env) to `.env` next to them for the server
address, the image tag (`snapshot` follows `main`) and the Tailscale settings.

| Variable | |
|---|---|
| `INFRASONIC_SERVER` | Server address filled in on the login page (the field is hidden then). |
| `INFRASONIC_BASE_PATH` | Serve under a path, e.g. `/music` behind a reverse proxy at `https://example.org/music/`. |

**Any web server**: `scripts/web.sh` builds the site into `target/web` (needs the
`wasm32-unknown-unknown` target and `wasm-bindgen-cli` in the version of `Cargo.lock`);
`scripts/web.sh --serve` serves it on http://127.0.0.1:8098. With `INFRASONIC_PRESETS=1` the site
also offers the visualizer's full preset collection (downloaded from the Lactea fork's release
and checked against the SHA-256 in the script). Every push to `main` that changes
the player deploys it to GitHub Pages (https://fionapreroll.github.io/infrasonic/) and publishes
`:snapshot`; tags `web-v*` publish `:<version>` and `:latest`.

## Desktop player

`crates/desktop` is a native window for Linux, macOS and Windows (Slint, drawn with wgpu) that
plays from a Subsonic server and the music in folders on your computer: albums as a grid of
covers, an album's songs, all songs, artists, genres, search, favorites, the queue and lyrics
beside the page, the visualizer, and settings and server profiles shared with the terminal
player's `config.toml`. Settings › Servers adds a server; the sidebar switches between them.

To install the latest build, download the package for your system from
[`desktop-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/desktop-latest): every
push to `main` that passes CI and changes the player replaces it. The packages are made by
`scripts/desktop-package.sh` in the test jobs of `ci.yml` (a tar.gz with a `.desktop` file for
Linux, a zipped `infrasonic.app` for macOS, a zip for Windows); they are not signed, so macOS and
Windows ask once before the first start.

```sh
cargo run -p infrasonic-desktop -- ~/Music     # adds the folder to the library
```

## Crates

| Crate | |
|---|---|
| `crates/subsonic` | Async Subsonic/OpenSubsonic client (API 1.16.1 and newer, token, password and API key auth). Also builds for WebAssembly. |
| `crates/engine` | Playback engine: decoding with Symphonia and opus-decoder, rubato resampling, gapless queue, cpal output. Builds for WebAssembly and Android. |
| `crates/core` | Configuration and profiles, HTTP streaming into the engine, audio cache and pinning, the local library as players show it (`crates/core/src/local.rs`: scan, favourites, and songs, albums, artists and folders in the shapes of a server's), scrobbling, lyrics, queue sync, the log journal and the error report. The web player uses its lyrics, scrobbling rules, conversions and the error report. |
| `crates/library` | The local music library: scanning music folders (only new or changed files), reading tags with lofty, the index (redb), and artists, albums, songs and folders grouped from them, with compilations and poor tags handled. How it groups: `crates/library/src/group.rs`. |
| `crates/tui` | The `infrasonic` terminal player (ratatui). |
| `crates/headless` | `infrasonic-headless`, a player without UI, also for `adb shell` on Android. |
| `crates/visualizer` | Music visualizer: MilkDrop presets rendered with wgpu by [Lactea](https://github.com/FionaPreroll/lactea) from the audio the engine plays, on Android and in the browser (WebGPU). Presets from directories or ZIP archives; the preset library (favourites, lists), the check of the full collection and how each preset runs, for every player. |
| `crates/remote` | The phone as a remote for a TV that plays itself: a LAN protocol over TLS 1.3 with the TV's pinned key, pairing with a six-digit code (SPAKE2), the TV's receiver and the phone's client. The phone sends commands and song ids, the TV streams from its own server and reports its state. The phone can also relay its server to the TV (HTTPS with a pinned certificate, a token per TV, only the endpoints a player needs), for a server only the phone reaches. How it works: `crates/remote/src/lib.rs`. |
| `crates/desktop` | `infrasonic-desktop`, the desktop player: a Slint window drawn with wgpu 30 on components of its own and the design tokens (`ui/`), with the library of a Subsonic server and the local music library of `infrasonic-core` (albums with their covers, an album, all songs, artists and an artist's page, genres, search, favorites, the queue and lyrics in a side panel; the server's pages loaded while scrolling), the player bar, settings kept in the terminal player's `config.toml`, and the visualizer rendered by Lactea into textures on the window's GPU device. `cargo run -p infrasonic-desktop -- testdata/music` adds the folders given to the library (Settings › Local music adds more); the visualizer brings the Android app's starter presets, and `--presets DIR` adds more; without a GPU, `SLINT_WGPU_CPU=1` lets it use a software adapter. Its texts come from `texts/desktop.toml`. Its test reads the test music and draws the pages at three widths, dark and light (`INFRASONIC_SCREENSHOTS=dir` keeps the pictures); under `scripts/e2e-servers.sh` it adds Navidrome and gonic through the server form and checks their library. |
| `crates/ffi` | Kotlin interface of the core for the Android app (UniFFI): sessions, library, playback, downloads, settings, servers, the visualizer, and the TV's receiver and the phone's remote. |
| `crates/e2e` | End-to-end and soak tests against real servers. |
| `crates/web` | The web player: page, audio worker and visualizer worker (WebAssembly), assets in `www/`, container image in `docker/`. |
| `vendor/opus-decoder` | opus-decoder 0.1.1 with a speed fix and an overflow fix, until they are released upstream. |

## Android app

`android/` holds the app (Kotlin, Jetpack Compose, Media3). The same Rust engine plays on the
device through `crates/ffi` (UniFFI bindings). It has the library, playlists, search, lyrics,
podcasts, bookmarks, shares and the server jukebox; downloads for offline use with separate bit
rates for Wi-Fi, mobile data and downloads; notification, lock screen, Bluetooth resume, Android
Auto with voice search and a home screen widget; a MilkDrop visualizer, also on a TV or second
screen; on Android TV, Google TV and Fire TV (the same APK) the whole app for a remote or a game
controller, with a rail of tabs, side panels and a player for the TV; several servers,
self-signed certificates, Material You themes and English and German texts. Android 8 or newer
(Fire OS 7 or newer).

To install the latest build, download `infrasonic.apk` from
[`android-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/android-latest) and
open it. On a Fire TV or Android TV, install it with ADB over USB or Wi-Fi (with Developer Mode
enabled), or the app
[Downloader](https://play.google.com/store/apps/details?id=com.esaba.downloader) by AFTVnews
fetches it with the code `1750855` (or the short URL `aftv.news/1750855`), which points to
[`infrasonic.apk`](https://github.com/FionaPreroll/infrasonic/releases/download/android-latest/infrasonic.apk).

On a TV, `LocalTv` switches the screens to their TV form and `InfrasonicTheme` draws a frame
around what has the focus (`ui/Tv.kt`); `KeepFocus` gives the focus back to the page or panel
when what had it goes away. What needs a finger on a phone has a key instead: `DragHandle`
(Reorder.kt) moves rows, `StepSlider` and the equalizer's controls take ◀ ▶, `onMenuKey` stands
in for a long press, `buttonsInside` lets ▶ reach the buttons inside a clickable row (Compose's
arrows only move from row to row), `Sheet` is a `SidePanel` on a TV. A small button between rows
as wide as the page needs a row of its own or a full-width `focusGroup` around it, or ▲ ▼ pass it
by for the row beyond. New screens use these, so that they work with the remote too.

On a TV the app also waits for phones (`android/…/remote/`): it announces itself in the local
network (mDNS, `_infrasonic._tcp`, the id of its key in the TXT record) and pairs a phone with a
code, a QR code (`infrasonic://tv?…`, opened by the phone's camera) or the address typed in.
"Play on …" in the phone's player then hands the TV the queue at the same song and second; from
then on the phone's player, notification, widget and volume keys control the TV, and the
visualizer's controls the TV's visualizer, as for a second screen. Choosing the phone again takes
the queue back. A lost connection (another Wi-Fi, standby) is tried again for ten minutes. The
TV keeps the receiver running while the app runs, and offers the visualizer as its screensaver.

The visualizer (the button in the player) renders MilkDrop presets with the Lactea engine from
what the engine plays, so it needs no microphone permission. Presets are code from many authors:
Lactea's fork bounds what one may do (nesting, loops and memory of expressions, shader loops,
image sizes; its `docs/security.md`), and `crates/visualizer` sets these bounds for phones. The
app ships 24 starter presets; the full Cream of the Crop collection (about 9,000 presets, 30 MB)
is a download from the fork's releases only if the user asks for it (Settings → Visualizer),
checked against the SHA-256 of the release index and of every file in it. Whether a newer
collection exists is asked only if the user switches that on.

```sh
android/gradlew -p android :app:assembleGithubDebug -Pinfrasonic.abis=arm64-v8a   # needs the SDK, NDK 29, cargo-ndk
scripts/e2e-servers.sh android/gradlew -p android :app:testGithubDebugUnitTest   # Kotlin bindings against Navidrome and gonic
scripts/android-device-test.sh                 # UI test on a running emulator, with screenshots
```

`scripts/android-sdk.sh` installs the SDK packages, the pinned NDK, the Rust targets and
cargo-ndk. Texts live in `texts/android.toml`; `texts/texts.py` writes both `strings.xml` files.
Gradle checks every dependency and plugin against the SHA-256 sums in
`android/gradle/verification-metadata.xml`. After changing a dependency, run
`scripts/gradle-verification.sh` and commit the updated file together with the change.

Two builds: `github` looks for new versions of itself if the user agrees (asked at the first
start, Settings → Updates) and installs them; `store` is for Google Play and F-Droid, which bring
updates themselves, without the update check and without the permission to install apps.

The latest build: every push to `main` that passes CI and changes the app replaces the release
[`android-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/android-latest) with
the signed GitHub build (`infrasonic.apk`) and its `version.json`, which the update check reads.
Its versionCode is 1000000 plus the number of commits, above every store build's.

Releases: a tag `android-vX.Y.Z` (matching `appVersion` in `android/app/build.gradle.kts`;
versionCode is `X*10000 + Y*100 + Z`) builds the store build as unsigned APK and AAB, rebuilds the APK
in another directory, signs APK and AAB in a job of their own (the signing key never meets Gradle
or a build script) and checks that the signed APK is the rebuild apart from the signature, then publishes them
with `SHA256SUMS` and build provenance (`gh attestation verify`). With the secret
`PLAY_SERVICE_ACCOUNT_JSON` it also uploads to the Google Play internal track. Store texts are in
`fastlane/metadata/android`, the F-Droid recipe draft in `android/fdroid`.

Settings › Troubleshooting exports an error report for the developer: device, settings, download
and streaming errors, crashes, and how each visualizer preset ran (frame rate and picture size
asked for, frame rate reached, slowest second, longest frame, the GPU's time for a frame, load
time, first frame after the load, longest frame while it blended in) and what the visualizer's
Auto setting knows of the device. Where the device has no save dialog (many TVs), and from adb, it goes
to the app's own folder:

```sh
adb shell am start -n io.github.fionapreroll.infrasonic/io.github.fionapreroll.infrasonic.data.ErrorReportActivity
adb pull /sdcard/Android/data/io.github.fionapreroll.infrasonic/files/error-report.txt
```

Debug builds are `io.github.fionapreroll.infrasonic.debug` (the class name stays).

`infrasonic-headless` still runs the engine without UI from `adb shell`
(`scripts/android-play.sh`), handy for testing audio on a device.

## Development

```sh
cargo test --workspace                           # unit and mock-server tests
scripts/e2e-servers.sh cargo test -p infrasonic-e2e -p infrasonic -p infrasonic-headless --tests
                                                 # Navidrome and gonic in Docker, incl. headless TUI test
INFRASONIC_SOAK_SECS=600 scripts/e2e-servers.sh cargo test --release -p infrasonic-e2e --test soak -- --nocapture
scripts/e2e-servers.sh cargo llvm-cov --workspace --html
                                                 # coverage of all of them, needs cargo-llvm-cov
scripts/fuzz.sh 60                               # all fuzz targets, needs nightly and cargo-fuzz
scripts/web.sh && python3 -m http.server 8098 --bind 127.0.0.1 --directory target/web &
scripts/e2e-servers.sh node crates/web/tests/browser.mjs http://127.0.0.1:8098/ chromium [--mobile]
                                                 # web player in a browser (chromium, firefox, webkit), needs Playwright
```

What each player offers and where is listed in [`docs/features.md`](docs/features.md); how the
players look is in [`docs/design.md`](docs/design.md).

The test music in `testdata/music` is generated (see `testdata/README.md`). CI runs formatting,
clippy, tests on Linux, macOS and Windows, the end-to-end tests with coverage for
[Codecov](https://app.codecov.io/gh/FionaPreroll/infrasonic), the web player in Chromium, Firefox, WebKit and mobile Chromium, the Android
app (build, lint, Kotlin tests, emulator UI test) and `cargo deny`; fuzzing and a 30 minute soak run nightly.

### Profiling

```sh
cargo bench --profile profiling -p infrasonic-engine -p infrasonic-library --bench engine --bench library
                                                 # decoding, resampling, EQ, tempo, spectrum; library scan and grouping
scripts/preset-bench.sh [starter|full] [--limit 100] [--size 1920x1080] [--ahead]
                                                 # every preset rendered off screen, one CSV line each
samply record target/profiling/examples/preset_bench --limit 20
                                                 # the same under a sampling profiler (or perf record -g)
```

The `profiling` profile is the release build with line tables and symbols, so profilers show
functions and lines. The preset bench plays a fixed piece of music at a fixed clock and writes
per preset: the frames per second CPU and GPU reach side by side, the load, the first frame
(shaders compiled), the longest frame of the blend from the preset before, and the mean and 95th
percentile per frame of the CPU, of the wall clock from submit to done, and of the GPU's own time
from timestamp queries where the adapter has them. With `--ahead` it prepares each preset before
its load, as the app does outside the browser while the preset before plays (the time it took in
`prepare_ms`); load and first frame are then what is left for the switch. Criterion compares with a saved run:
`-- --save-baseline main` on one commit, `-- --baseline main` on the next.

The workflow "Profile" (started by hand under Actions) runs both on Linux (x86-64 and ARM),
macOS and Windows: the benches against a baseline on the same runner, the preset bench with
the starter or the full collection. Its runners have no GPU (lavapipe, the virtual Metal device,
WARP): compare its runs with each other, not with phones.

### Branches and pull requests

During the initial development, changes go straight to `main`. After that, every feature or fix
gets its own branch off `origin/main`, named `feature/<name_in_snake_case>` or
`fix/<name_in_snake_case>`, and one pull request against `main`, which is merged once CI is
green. Nobody pushes to `main` then.

### Changelog and versions

[`CHANGELOG.md`](CHANGELOG.md) follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Every change that users notice adds a line under `## [Unreleased]`, in `Added`, `Changed`,
`Fixed` or `Removed`, starting with the part it is about.

The terminal player, the web player and the Android app are released on their own, and only
when a release is asked for. A release moves the lines of its part from `Unreleased` under a
heading with its tag and date, e.g. `## android-v0.1.0 - 2026-12-01`, raises the version
(`version` in the workspace `Cargo.toml` for the terminal and web player, `appVersion` in
`android/app/build.gradle.kts` for the app) in the same commit, and pushes the tag: `vX.Y.Z`
for the terminal player, `web-vX.Y.Z` for the web player, `android-vX.Y.Z` for the app. The
rolling builds `android-latest`, `desktop-latest` and `terminal-latest` are no releases and get no heading.

## License

GPL-3.0-only, see [LICENSE](LICENSE). Dependencies are checked for compatible licences with
`cargo deny`. The app bundles the font Figtree under the SIL Open Font License 1.1
([design/fonts/Figtree-OFL.txt](design/fonts/Figtree-OFL.txt)).

# Architecture

infrasonic is one Rust core under four players. The core talks to Subsonic servers, reads the
music in local folders, plays and renders the visualizer; each player only draws its screens and
stores its settings in its own way. What each player offers is listed in
[features.md](features.md), how it looks in [design.md](design.md).

```mermaid
flowchart TB
    subgraph players[Players]
        tui["Terminal<br/>crates/tui (ratatui)"]
        desktop["Desktop<br/>crates/desktop (Slint, wgpu)"]
        web["Web<br/>crates/web (Leptos, WebAssembly)"]
        android["Android<br/>android/ (Kotlin, Compose, Media3)"]
    end
    ffi["crates/ffi<br/>UniFFI bindings"]
    core["crates/core<br/>sessions, settings, cache, offline,<br/>local music, scrobbles, lyrics, error report"]
    engine["crates/engine<br/>decode, resample, gain, EQ, output"]
    subsonic["crates/subsonic<br/>Subsonic / OpenSubsonic client"]
    library["crates/library<br/>scan, tags, index, grouping"]
    visualizer["crates/visualizer<br/>MilkDrop presets via Lactea, scenes"]
    remote["crates/remote<br/>phone ⇄ TV protocol"]
    server[(Subsonic server)]
    files[(Music folders)]

    tui --> core
    desktop --> core
    desktop --> visualizer
    android --> ffi --> core
    ffi --> visualizer
    ffi --> remote
    web --> subsonic
    web --> engine
    web --> visualizer
    web -. settings, lyrics, scrobble rules, report .-> core
    core --> engine
    core --> subsonic
    core --> library
    visualizer -. samples .- engine
    subsonic --> server
    library --> files
```

## Crates

| Crate | |
|---|---|
| `crates/subsonic` | Async client for the Subsonic and OpenSubsonic API (1.16.1 and newer; token, password and API key). Native with reqwest on Tokio, in the browser with `fetch`. Pins a server's own certificate (`tls.rs`). |
| `crates/engine` | The playback engine: queue, decoding (Symphonia, opus-decoder), channel mapping and resampling (rubato), ReplayGain, equalizer, tempo, crossfade, the spectrum and the samples for the visualizer, output through cpal. Knows nothing of Subsonic or async runtimes. Builds for WebAssembly and Android. |
| `crates/core` | What players share: configuration and profiles (`config.rs`), the shared settings schema (`settings.rs`), the session that joins client, engine, scrobbles and queue sync (`session.rs`), streaming into the engine (`http.rs`), the audio cache and pinned songs (`cache.rs`, `offline.rs`), the local library as players show it (`local.rs`), the catalogue that answers for an item by its id from the server, the local library or a paired phone and says what may be done with it (`catalogue.rs`), resume points, comfort functions (speed, sleep timer, EQ presets), lyrics, the formats of an album held in several (`formats.rs`), the log journal and the error report (`diagnostics.rs`). |
| `crates/library` | The local music library: scanning folders (only new or changed files), tags with lofty, the index (redb), grouping into artists, albums, songs and folders (`group.rs`), the tag editor and MusicBrainz lookups. |
| `crates/text` | Text from outside (a server's names and errors, tags, another device's name) made safe to show: no control characters, nothing that turns the direction of the text around. The client, the library, what the terminal, headless and web players print, and the names and song texts of the phone-TV protocol are cleaned here. It depends on nothing, so that the client and the library can both use it. |
| `crates/visualizer` | MilkDrop presets rendered with wgpu by [Lactea](https://github.com/FionaPreroll/lactea), the oscilloscope and waterfall scenes, the preset library (favourites, lists, skipped), the full collection's download and check, and how each preset runs. |
| `crates/remote` | The phone as a remote for a TV that plays itself: TLS 1.3 with the TV's pinned key, pairing with a six-digit code (SPAKE2), and the relay of the phone's server for a TV that cannot reach it. The protocol is described in `crates/remote/src/lib.rs`; its own types for what the engine reports, and how versions are agreed on, in `crates/remote/src/wire.rs`. |
| `crates/ffi` | The Kotlin interface of the core for the Android app (UniFFI): sessions, library, playback, downloads, settings, servers, the visualizer, the TV and the remote. |
| `crates/tui` | `infrasonic-tui`, the terminal player. |
| `crates/desktop` | `infrasonic`, the desktop player. |
| `crates/web` | The web player: the page, the audio worker and the visualizer worker, `www/` with the static files, `docker/` with the container image. |
| `crates/headless` | `infrasonic-headless`, a player without UI, also for `adb shell` on Android. |
| `crates/e2e` | End-to-end and soak tests against Navidrome and gonic. |
| `vendor/opus-decoder` | opus-decoder 0.1.1 with a speed fix and an overflow fix, published as `infrasonic-opus-decoder` until upstream releases them (`vendor/opus-decoder/INFRASONIC.md`). |

## From the server to the speaker

```mermaid
flowchart LR
    s[(Server)] -->|stream| http[core::http]
    http --> cache[(cache, pinned)]
    cache --> dec[engine: decode]
    files[(Local file)] --> dec
    dec --> conv[resample, channels] --> gain[ReplayGain, EQ, tempo, crossfade] --> out[cpal output]
    gain --> scope[samples] --> vis[visualizer]
```

A `core::Session` joins a Subsonic client with the engine. The engine asks a source provider for
each track's bytes; `core::http` streams them from the server into the cache file, which the
engine reads while it grows, or reads a cached, pinned or local file. A song being downloaded is
held in memory where there is no cache file for it: in the web player, on a TV playing a phone's
song, with the cache turned off, and while the same song is already being downloaded into the
cache (by the next songs fetched ahead, or by an earlier play). While one track plays, the next is opened
and written into the same output buffer, so transitions are gapless as far as the codecs allow.
The engine is driven by `Command`s and reports through `Event`s and `Snapshot`s; the players
never touch its threads.

The cache keeps streamed songs up to `offline.cache_mb`, least recently played first out; pinned
songs (kept offline) live apart and are never evicted. Scrobbles go to the server at once, or
into a queue in a redb file that is sent when the server is back (`core::scrobbles`).

## Settings

```mermaid
flowchart LR
    schema["core::settings<br/>schema, defaults, limits"] --> toml["config.toml<br/>terminal, desktop"]
    schema --> ls["localStorage<br/>web"]
    schema --> json["settings.json via ffi<br/>Android"]
```

`core::settings::Settings` is the one schema of the settings every player shares, with their
defaults and limits; `fixed()` brings every value into range after loading. Each player only
stores it: the terminal and desktop players in `config.toml` (`core::config`, described in
[CONFIG.md](CONFIG.md)), the web player in the browser's `localStorage` (`crates/web/src/store.rs`),
the app as `settings.json` through `crates/ffi/src/settings.rs`. Settings written by a newer
player load in an older one: unknown fields are dropped, missing ones take their defaults.

Settings apply at once, the same way on every player: the players hand the playback and offline
settings to `core::Session::apply`, which tells the engine what changed (ReplayGain, crossfade,
resuming) and follows the rest itself (bit rate and format, on mobile data too, scrobbling, the
queue on the server, preloading, the quality of kept songs, the size of the song cache). Volume
and speed are what plays now; the players set them as the user moves them. The values each
settings page offers come from `core::settings::choices`. The web player has no session: its
page applies the settings to its worker itself.

A new shared setting needs: the field, its default and its limit in `core::settings`; its row in
features.md's "Settings in the schema" and in CONFIG.md (tests check both); its texts in
`texts/`; where the session follows it, a line in `Session::apply`; its choices, if it offers a
list, in `core::settings::choices`; and the settings page of each player that has it.

## Terminal player

`crates/tui`: an event loop (`app.rs`) over ratatui that reads keys and the mouse, the core's
session events and timers, and draws pages (`pages/`). Keys are looked up by context and action
(`keys.rs`), so `[keys]` can rebind them and the command palette (`palette.rs`) can list them.
Covers go through the terminal's graphics protocol where it has one (`cover.rs`); media keys
through MPRIS, Now Playing or SMTC (`media.rs`). Its tests drive the UI headless
(`tests/headless.rs`).

## Desktop player

`crates/desktop`: a Slint window drawn with wgpu 30 on components of its own (`ui/`) and the
design tokens. `desktop.rs` holds what the areas of the window share and the steps that run
through several of them; an area with state of its own keeps it in a module under `desktop/`,
its fields private to it, with its own messages and callbacks (`desktop/queue.rs`,
`desktop/playlists.rs` and their siblings; `desktop/settings.rs` and `desktop/songs.rs` have
code but no state); work that waits (the server, the library, covers) runs on a Tokio runtime
and comes back as messages to the event loop, each with the number of the question it answers, so a late answer to an old
question is dropped. The visualizer renders with Lactea into a ring of textures on the window's own GPU
device (`visualizer.rs`), which Slint shows as images. The live wallpaper on macOS
(`desktop/wallpaper.rs`) is a second visualizer on the same audio, with a device of its own: it
draws into a plain winit window below the desktop's icons (`macos.rs`), which is there only while
music plays. Settings and servers are those of
`config.toml`. Files the system opens with the player come as arguments, or on macOS as an
Apple event (`macos.rs`, which also follows clicks on the Dock icon); a second start with the same `config.toml` hands its arguments to the
first over a local socket and ends (`instance.rs`).

## Web player

```mermaid
flowchart LR
    page["page (Leptos)<br/>bin/web.rs"] <-->|protocol.rs| worker["audio worker<br/>engine in pump mode"]
    worker --> worklet[AudioWorklet] --> speakers((sound))
    worker -->|samples, with their delay| vworker["visualizer worker<br/>WebGPU"]
    page --> audio["audio element<br/>iPhone, iPad, radio, plain HTTP"]
    sw[service worker] -. offline start, installs as PWA .- page
```

`crates/web` builds three WebAssembly programs: the page (Leptos), the audio worker, which runs
the engine in pump mode and feeds an AudioWorklet so albums play gapless with exact ReplayGain,
and the visualizer worker, which renders with WebGPU into a canvas. Where AudioWorklet does not
work well (iPhone and iPad, plain HTTP, internet radio) the browser's audio element plays
instead. The site is static: `scripts/web.sh` builds it into `target/web`; a service worker
(`www/sw.js`) caches it, so the player starts offline and installs as an app. The page sends
COEP `credentialless`, so covers from the music server load without CORP headers.

The file names carry no hash, and the workers load only when first needed, so a page opened
before a deployment can meet the workers of the next one. The page therefore names its build
(`protocol::BUILD`, the tag or commit `scripts/web.sh` builds) in its first message to each
worker. A worker of another build answers `Stale` and does nothing more, and the page reloads
while nothing plays, once per worker build and tab; while music plays it says so instead
(`ui/stale.rs`). Offline this cannot help: should the service
worker's cache hold a page of one deployment and a worker of the next (the worker is cached only
when it first loads), the page says that infrasonic was updated and plays only once it is online
again. The audio worker retries downloads by the same
rules as the other players (`core::retry`).

## Android app

```mermaid
flowchart TB
    ui["ui/ (Compose)<br/>phone and TV"] --> ctrl[PlayerController]
    ctrl --> service["PlaybackService (Media3)<br/>notification, Android Auto, widget"]
    service --> rust["RustPlayer → crates/ffi → core, engine"]
    ui --> vis["visualizer/ → crates/visualizer"]
    remote["remote/ → crates/remote<br/>TV receiver, phone client"] --> service
```

`android/` is a Kotlin app with Jetpack Compose and Media3. The Rust core comes in through
`crates/ffi` (UniFFI; `android/build-rust.sh` builds the libraries for every ABI and writes the
bindings). `PlaybackService` is a Media3 session service whose player (`RustPlayer`) is the Rust
engine, so the notification, the lock screen, Bluetooth, Android Auto and the widget work as for
any Media3 app. `data/` holds the app-wide state (`Graph`), servers, settings and the error
report; `downloads/` the queue of downloads for offline use; `update/` the GitHub build's update
check.

There are two builds (flavours): `github` looks for new versions of itself and installs them;
`store` is for Google Play and F-Droid, without the update check and the permission to install
apps.

**TV.** On a TV, `LocalTv` switches the screens to their TV form and `InfrasonicTheme` draws a
frame around what has the focus (`ui/Tv.kt`); `KeepFocus` gives the focus back to the page or
panel when what had it goes away. What needs a finger on a phone has a key instead: `DragHandle`
(Reorder.kt) moves rows, `StepSlider` and the equalizer's controls take ◀ ▶, `onMenuKey` stands
in for a long press, `buttonsInside` lets ▶ reach the buttons inside a clickable row (Compose's
arrows only move from row to row), `Sheet` is a `SidePanel` on a TV. A small button between rows
as wide as the page needs a row of its own or a full-width `focusGroup` around it, or ▲ ▼ pass it
by for the row beyond. New screens use these, so that they work with the remote too.

**Phone as a remote.** On a TV the app waits for phones (`remote/`): it announces itself in the
local network (mDNS, `_infrasonic._tcp`; with its name only while pairing is open, otherwise
under a tag its paired phones recognize and a device that only listens does not) and pairs a phone with a code, a QR code
(`infrasonic://tv?…`) or the address typed in. "Play on …" hands the TV the queue at the same
song and second; from then on the phone's player, notification, widget and volume keys control
the TV. The phone can also relay its server to the TV, for a server only the phone reaches. The
phone does any of this only in Wi-Fi networks the user knows or allowed (`remote/KnownNetworks.kt`):
pairing (also from a TV's link) allows the network the TV is reached through (`forPairing`) and adds
it if it has a password, "Play on …" asks in another, and until
then the discovery, the connections and the relay stay shut there. The rule is one function
(`isAllowed`); its answer goes to the Rust library (`remote_set_network_allowed`), which refuses
pairing, connections and the relay while it is false. What each TV may have (the relay, the
music on the phone) is kept with the TV in `remote/tvs.json`. The address rules (home network,
same device) are in `crates/remote/src/net.rs`.

**Visualizer.** The button in the player renders MilkDrop presets from what the engine plays, so
it needs no microphone permission; also on a second screen (`Presentation`), as screensaver
(`VisualizerDream`) and as live wallpaper (`wallpaper/`).

## Visualizer

Presets are code from many authors. Lactea's fork bounds what one may do (nesting, loops and
memory of expressions, shader loops, image sizes; its `docs/security.md`), and
`crates/visualizer` tightens the bounds for phones; a preset that fails or exceeds them is
skipped. The players ship 24 starter presets; the full Cream of the Crop collection (about 9,000
presets) is downloaded from the fork's releases only when asked for, checked against the SHA-256
of the release index and of every file in it.

## Generated files

| Source | Writes | By |
|---|---|---|
| `design/tokens.toml` | Compose tokens, CSS variables, the Slint global, the terminal themes | `design/tokens.py` |
| `texts/*.toml` | The locales of the terminal, web and desktop players, Android's `strings.xml` | `texts/texts.py` |
| The starter presets, the font, the icon | The desktop player's copies in `crates/desktop/assets`, which its crate on crates.io holds | `scripts/desktop-assets.sh` |
| `scripts/gen-testdata.sh` | The test music in `testdata/` | ffmpeg |
| `crates/ffi` | The Kotlin bindings | `android/build-rust.sh` (uniffi-bindgen) |

CI fails while a written file is out of date.

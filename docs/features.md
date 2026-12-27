# Feature catalogue

What the players do, where it is, and which player has it. Every player follows this file; how it
looks is in [design.md](design.md). A change that adds, removes or moves a feature updates this
file in the same pull request. A new feature gets an ID here first.

Status: ✓ there · – missing, to be done · ✗ does not fit the platform (reason in brackets) ·
~ partly. **Code** says where the behaviour lives today; **→ core** marks what moves into the
shared crates (`core`, `engine`, `library`, `visualizer`) so that no player builds it again. The
desktop app (Slint, `crates/desktop`) has servers and the local library, with the queue and lyrics
in a side panel at the player.

## Navigation

- **NAV-structure**: album-centred. The sections are Albums (with the lists All, Random,
  Favourites, Top rated, Recently added, Recently played, Most played), Artists, Songs, Genres,
  Playlists, Folders, Local, Podcasts, Radio, Shares, Bookmarks and Offline.
- **NAV-config**: in Settings › Appearance, each section and each album list can be switched off
  and moved. Android shows the first four sections in the bottom bar and the rest under More; web
  and desktop show all in the sidebar, the album lists below Albums, where they fold away (kept
  across restarts; the albums page then shows them as chips); below 600 px the first sections are
  tabs and the rest are under More. The terminal player numbers them `1`–`9` in this order.
  Sections the server does not offer are hidden.
- **NAV-player**: queue, lyrics, visualizer and equalizer belong to the player, not to the
  navigation.
- **NAV-settings**: Settings can always be reached (`F9` in the terminal). The terminal and desktop players'
  log is there (Troubleshooting).
- **NAV-search**: search is always at hand: a field on top of the sidebar or the album page, `/` in
  the terminal.
- **NAV-history**: back and forward go through the pages visited, on the desktop with the back and
  forward buttons of a mouse, in the web player with the browser's. What covers the page (the
  visualizer, a cover shown large, the queue where it has no room beside the page) goes first at
  back; another server begins anew.
- **NAV-songs**: Songs lists every song via `search3` with an empty query, page by page (Navidrome
  and gonic). The server decides the order.

## Settings

- **SET-order**: the same groups in the same order on every player, the ones used most on top:
  1. Playback (quality, ReplayGain, crossfade, speed, equalizer)
  2. Visualizer
  3. Appearance (theme, language, navigation)
  4. Offline and storage
  5. Local music
  6. Servers
  7. Devices (TV, remote, relay; only where they exist)
  8. Troubleshooting (log, error report)
  9. About infrasonic (version, build, commit, date, licence, updates)
- **SET-search**: a search field finds any setting by its name.
- **SET-summary**: where the groups are a list of their own (phone, TV), each shows its current
  values in one line.
- **SET-direct**: visualizer and equalizer settings also open straight from the visualizer and
  the equalizer.
- **SET-shared**: one settings schema with defaults and limits in `core::settings`; each platform
  only stores it. Each of its settings belongs to a feature here (see
  [Settings in the schema](#settings-in-the-schema)), which a test checks. The terminal player's `config.toml` already holds it (`[playback]`,
  `[offline]`, `[appearance]`), the web player in the browser's storage, the app through the FFI
  (`settings.json`). A change applies at once on every player (through `core::Session::apply`;
  the web player, which has no session, hands it to its worker itself), and every player offers
  the same values to choose from (`core::settings::choices`).

## Behaviour

- **UX-back**: going back restores a list as it was left: scroll position and every loaded item.
- **UX-links**: names are links: an album's opens the album, an artist's the artist's page, and
  going back from there leads to where it was opened.
- **UX-paging**: lists load more while scrolling; no "Load more" button.
- **UX-focus**: opening a page with a remote or the keyboard moves the focus into its content, not
  into the menu.
- **UX-responsive**: every screen works at any window size and aspect ratio and keeps scroll
  position, selection and focus while it changes (layouts in [design.md](design.md#layout)).

## Connection and servers

| ID | Feature | Android | Web | Terminal | Desktop | Code |
|---|---|---|---|---|---|---|
| CON-profiles | Several server profiles | ✓ | ✓ | ✓ | ✓ | Kotlin, `web/store.rs`, `core::config` → core |
| CON-auth | Token, plain password, API key | ✓ | ✓ | ✓ | ✓ | subsonic |
| CON-selfsigned | Trust a self-signed certificate | ✓ | ✗ (browser decides) | ~ (`certificate` in config.toml) | ✓ | `core::config::client`; ffi, Kotlin → core |
| CON-offline | Offline mode | ✓ | – | ✓ | ✓ | core cache, Kotlin |
| CON-localonly | Without a server, local music only | ✓ | ✗ (no folders) | – | ✓ | ffi → core |
| CON-scan | Start a library scan on the server | ✓ | – | ✓ | ✓ | subsonic |
| CON-export | Export the servers and settings as `config.toml` for the desktop and terminal players (Settings › Troubleshooting; passwords and API keys only when asked for) | ✓ | – | – (reads it) | – (reads it) | `ffi::export` |

## Library

| ID | Feature | Android | Web | Terminal | Desktop | Code |
|---|---|---|---|---|---|---|
| LIB-browse | Artists, albums, songs | ✓ | ✓ | ✓ | ✓ | each player |
| LIB-songs | All songs as a section | ✓ | ✓ | ✓ | ✓ | subsonic |
| LIB-folders | The server's folders | ✓ | – | ✓ | ✓ | each player |
| LIB-lists | Album lists (NAV-structure) | ✓ | ✓ | ✓ | ✓ | each player |
| LIB-genres | Albums and songs by genre | ✓ | ✓ | ✓ | ✓ | each player |
| LIB-years | Albums by year | ✓ (by decade) | ✓ | ✓ | ✓ (by decade) | each player |
| LIB-artist | Artist page: biography, top songs, similar artists | ✓ | ✓ | ~ (similar songs) | ✓ | each player |
| LIB-random | Play random songs, as many as set | ~ (always 100) | ~ (always 50) | ✓ | ✓ | each player |
| LIB-search | Search | ✓ | ✓ | ✓ | ✓ | subsonic |
| LIB-voice | Voice search | ✓ | ✗ (no assistant) | ✗ (terminal) | ✗ (no assistant) | Kotlin |
| LIB-star | Favourites | ✓ | ✓ | ✓ | ✓ | subsonic |
| LIB-rating | Ratings, 0–5 stars | ✓ | ✓ | ✓ | ✓ (album page, song menu; the server's songs and albums) | subsonic |
| LIB-lyrics | Lyrics, synchronised where the server has them | ✓ | ✓ | ✓ | ✓ | `core::lyrics` |
| LIB-playlists | Playlists: view and edit | ✓ | ✓ | ✓ | ✓ | each player |
| LIB-select | Several songs picked at once, and a menu on them: play, queue, add to a playlist or the favourites | – | – | – | ✓ | each player |
| LIB-queue | A whole album added to the queue | ✓ (swipe, album page) | ✓ (album page) | ✓ | ✓ (button on its cover) | each player |
| LIB-formats | An album held in several formats (FLAC, MP3 V0, MP3 V2 …) lists and plays them one after the other, each under its name | – | – | – | ✓ | `core::formats` |
| LIB-cover | An album's cover shown large, to copy or save | – | – | – | ✓ | each player |
| LIB-podcasts | Podcasts | ✓ | – | – | ✓ | ffi, Kotlin, desktop |
| LIB-radio | Internet radio | – | ✓ | – | ✓ | web; desktop through `core` (`radio:` tracks, live streams) |
| LIB-shares | Shares | ✓ | ✓ | – | ✓ | each player |
| LIB-bookmarks | Bookmarks in songs | ✓ | – | ✓ | ✓ | each player |
| LIB-jukebox | The server's jukebox mode | ✓ | – | – | – | ffi |

## Playback

| ID | Feature | Android | Web | Terminal | Desktop | Code |
|---|---|---|---|---|---|---|
| PLAY-gapless | Gapless playback | ✓ | ~ (engine backend only) | ✓ | ✓ | engine |
| PLAY-rg | ReplayGain off, track, album, auto | ✓ | ~ (no auto) | ✓ | ✓ | core, engine |
| PLAY-rg-preamp | ReplayGain preamp | ✓ | ✓ | ✓ | ✓ | engine |
| PLAY-rg-clip | Prevent clipping | ✓ | ✓ | ✓ | ✓ | engine |
| PLAY-rg-fallback | Level for songs without ReplayGain | – | – | ✓ | ✓ | engine |
| PLAY-bitrate | Bit rate and format | ✓ (Wi-Fi, mobile, download) | ✓ | ✓ | ✓ | core |
| PLAY-crossfade | Crossfade | ✓ | ✓ (engine) | ✓ | ✓ | engine |
| PLAY-eq | Equalizer, 10 bands, presets | ✓ (per output) | ~ (engine, no presets) | ✓ (`E`) | ✓ (own presets, per output) | engine; presets in `core::comfort`, own presets and outputs in `core::config` |
| PLAY-speed | Speed, separate for music and spoken word | ✓ | ~ (engine, music only) | – | ✓ | engine; spoken-word detection and speeds in `core::comfort` |
| PLAY-sleep | Sleep timer | ✓ | – | – | ✓ | `core::comfort` (the player keeps the time) |
| PLAY-resume | Long tracks resume where they stopped | ✓ | – | ✓ | ✓ | `core::resume`, session |
| PLAY-preload | Preload the next songs | ✓ | ~ (browser) | ✓ | ✓ | core |
| PLAY-queue-sync | Queue saved on the server | ✓ | ✓ | ✓ | ✓ | core |
| PLAY-scrobble | Scrobbling, sent later when offline | ✓ | ~ (not later) | ✓ | ✓ | `core::scrobbles` |
| PLAY-volume | Volume in the player | ✗ (system) | ✓ | ✓ | ✓ | engine |
| PLAY-goto | The song playing leads on: its album (with the song picked), its artist, its place in the queue | ~ (album, artist) | ~ (album) | – | ✓ | each player |
| PLAY-repeat | Repeat and shuffle | ✓ | ✓ | ✓ | ✓ | engine |
| PLAY-media | Media keys, lock screen | ✓ | ✓ | ✓ | ✓ | each platform (desktop: MPRIS, Now Playing, the media overlay) |
| PLAY-duck | Pause while another app plays | ✓ | ✗ (browser) | ✗ (no audio focus) | ✗ (no audio focus) | Kotlin |
| PLAY-device | Choose the output device | ✗ (system) | ✗ (browser) | ✓ | ✓ | engine |
| PLAY-seek | Seek step of the seek keys | ~ (fixed) | ~ (fixed) | ✓ | ✓ | each player |

## Offline and storage

| ID | Feature | Android | Web | Terminal | Desktop | Code |
|---|---|---|---|---|---|---|
| OFF-pin | Keep songs, albums, playlists offline | ✓ | – | ✓ | ✓ | `core::cache`, `core::offline` |
| OFF-autofav | Keep favourites offline by themselves | ✓ | – | ✓ | ✓ | `core::offline` |
| OFF-cache | Song cache with a size limit | ✓ | – | ✓ | ✓ | core |
| OFF-covers | Cover cache | ✓ | ~ (browser) | – | ✓ | Kotlin, desktop `covers` |
| OFF-wifionly | Download over Wi-Fi only | ✓ | ✗ (browser) | ✗ (no network type) | ✗ (no network type) | Kotlin |

## Local music

| ID | Feature | Android | Web | Terminal | Desktop | Code |
|---|---|---|---|---|---|---|
| LOC-folders | Choose, exclude and scan folders | ✓ | ✗ (no folders) | ✓ | ✓ | `core::local`, library; choosing and excluding in Kotlin and tui |
| LOC-browse | Local music by artist, album, folder; on the desktop also all songs by title, with letters to jump to | ✓ | ✗ (no folders) | ✓ | ✓ | `core::local`, `library::group` |
| LOC-search | Search the local music alone (or the server alone) beside a server | – | ✗ (no folders) | – | ✓ (Local's search button, the scope on the search page) | desktop |
| LOC-mixed | One queue of local and server songs | ✓ | ✗ (no folders) | ✓ | ✓ | core |
| LOC-tags | Tag editor, several songs at once, file name patterns | ✓ | ✗ (no folders) | – | ✓ | `library::edit`, `core::local::edit` |
| LOC-mb | Look albums up on MusicBrainz | ✓ | ✗ (no folders) | – | ✓ | `library::musicbrainz`, `core::local::musicbrainz` |
| LOC-unreadable | The files whose tags could not be read, and why, in Settings › Local music (kept across restarts) | ✓ | ✗ (no folders) | ✓ | ✓ (the first 200) | `library::index`, `core::local::View::unreadable` |
| LOC-open | Play music files from the file manager ("Open with"), also from outside the library | – | ✗ (browser) | – | ✓ | `core::local` (`open_files`); desktop: `instance.rs` (a second start hands its files to the first), `macos.rs` (Finder's files) |

## Visualizer

| ID | Feature | Android | Web | Terminal | Desktop | Code |
|---|---|---|---|---|---|---|
| VIS-presets | MilkDrop presets, oscilloscope, waterfall | ✓ | ✓ | ✗ (no GPU) | ✓ | visualizer |
| VIS-auto | Automatic change, favourites, skipped, preset lists | ✓ | ✓ | ✗ (no GPU) | ✓ (Presets tab) | visualizer |
| VIS-collection | Download the large collection | ✓ | ✓ | ✗ (no GPU) | ✓ | visualizer |
| VIS-zip | Add preset ZIP files | – | ✓ | ✗ (no GPU) | ✓ (and folders, read where they are) | web, desktop |
| VIS-songpreset | Remember a preset per song | ✓ | – | ✗ (no GPU) | ✓ | visualizer (`song_playing`) |
| VIS-scenes | Scenes | ✓ | – | ✗ (no GPU) | ✓ (settings in the Presets tab) | visualizer (`scenes`) |
| VIS-full | Full screen and its controls: what opens first, how much the controls show, cover, title | ✓ | ✓ | ✗ (no GPU) | ✓ (`f`, title and cover, controls hide, volume in the bar) | each player |
| VIS-fps | Frame rate limit, measured automatically; full resolution | ✓ | ✓ | ✗ (no GPU) | ✓ | visualizer |
| VIS-delay | The picture waits for the sound | ✓ | ✓ | ✗ (no GPU) | ✓ | visualizer |
| VIS-battery | Battery of the device and the Bluetooth output in full screen | ✓ | – | ✗ (no GPU) | ~ (the laptop's, not the Bluetooth output's) | Kotlin, desktop `battery` |
| VIS-power | Save power on low battery | ✓ | – | ✗ (no GPU) | ✓ (also by itself below 20 %) | Kotlin, desktop |
| VIS-brightness | Brightness | ✓ | – | ✗ (no GPU) | ✗ (the system's brightness keys) | Kotlin |
| VIS-screen | Second screen, TV | ✓ | ✗ (no display API) | ✗ (no GPU) | ~ (full screen on the screen chosen, the window back where it was after; on macOS over the notch) | Kotlin, desktop |
| VIS-wallpaper | Live wallpaper | ✓ | ✗ (no access to the desktop) | ✗ (no GPU) | ~ (macOS) | Kotlin, ffi, desktop `wallpaper` |

## Appearance and other

| ID | Feature | Android | Web | Terminal | Desktop | Code |
|---|---|---|---|---|---|---|
| UI-theme | Light, dark, system | ✓ | ✓ | ✓ (own themes) | ✓ | each player |
| UI-black | Black theme | ✓ | ✓ | – | ✓ | Kotlin |
| UI-dyncolor | Colours from the wallpaper | ✓ | ✗ (Android only) | ✗ (Android only) | ✗ (Android only) | Kotlin |
| UI-columns | Columns to choose in lists of songs (artist, album, year, genre, format, bit rate, sample rate, plays, size, added), for the album page and for the other lists | – | – | – | ✓ (album page, songs, genres, search, artist) | `core::settings::Columns`, desktop |
| UI-language | English, German | ✓ | ✓ | ✓ | ✓ | `texts/` → each player's format |
| UI-keys | Configurable keys, command palette | ✗ (touch) | ~ (fixed shortcuts) | ✓ | ~ (keys in Settings › Keyboard, no palette) | tui, desktop `keys` |
| UI-unplayable | A song that cannot be played: which, and why in plain words | ~ (the engine's message) | ~ (the engine's message) | ~ (the engine's message) | ✓ (note over the player, Show log) | engine `Event::Unplayable` |
| UI-report | Error report | ✓ | ✓ | ✓ | ✓ | `core::diagnostics` |
| UI-report-anon | Anonymize the file names in the error report (off by default): each path becomes `<path 1>.mp3`; the log the player shows keeps them | ✓ | ✓ | ✓ (`n`) | ✓ | `core::diagnostics::anonymize` |
| UI-about | Version, build, commit | ✓ | ✓ | ~ (version) | ✓ | each player |
| UI-updates | Check for updates | ✓ (GitHub build) | ✗ (always current) | – | ✓ (desktop-latest, download page) | Kotlin |
| UI-widget | Home screen widget | ✓ | ✗ (Android only) | ✗ (Android only) | ✗ (Android only) | Kotlin |
| REM-tv | Phone as a remote for the TV | ✓ | – | – | – | remote, ffi `tv.rs` |
| REM-relay | Phone serves its local music to the TV, after a tap per TV | ✓ | ✗ (no folders) | – | – | remote |
| REM-wifi | Talks to TVs only in known Wi-Fi networks (pairing adds one, another asks first; list in Settings › Devices) | ✓ | – | – | – | Kotlin `KnownNetworks` |

## Settings in the schema

Each setting of `core::settings::Settings` and the feature it belongs to. A test in
`crates/core/src/settings.rs` fails when a setting is missing here or a feature does not exist.

| Settings | ID |
|---|---|
| `playback.volume` | PLAY-volume |
| `playback.max_bit_rate`, `playback.mobile_bit_rate`, `playback.format` | PLAY-bitrate |
| `playback.replay_gain` | PLAY-rg |
| `playback.replay_gain_preamp` | PLAY-rg-preamp |
| `playback.replay_gain_fallback` | PLAY-rg-fallback |
| `playback.prevent_clipping` | PLAY-rg-clip |
| `playback.crossfade_secs` | PLAY-crossfade |
| `playback.speed_music`, `playback.speed_spoken` | PLAY-speed |
| `playback.resume_after_minutes` | PLAY-resume |
| `playback.scrobble` | PLAY-scrobble |
| `playback.sync_queue` | PLAY-queue-sync |
| `playback.preload_songs` | PLAY-preload |
| `playback.pause_for_others` | PLAY-duck |
| `playback.device` | PLAY-device |
| `playback.seek_step` | PLAY-seek |
| `playback.random_songs` | LIB-random |
| `visualizer.on_open`, `visualizer.landscape_full`, `visualizer.keep_on`, `visualizer.hide_bars`, `visualizer.rest`, `visualizer.touch`, `visualizer.title`, `visualizer.shade`, `visualizer.timeout`, `visualizer.first_touch_shows`, `visualizer.cover_in_full` | VIS-full |
| `visualizer.second_screen`, `visualizer.screen`, `visualizer.screen_title`, `visualizer.over_notch` | VIS-screen |
| `visualizer.wallpaper`, `visualizer.wallpaper_screen`, `visualizer.wallpaper_fps`, `visualizer.wallpaper_on_battery` | VIS-wallpaper |
| `visualizer.battery`, `visualizer.bluetooth_battery` | VIS-battery |
| `visualizer.seconds`, `visualizer.blend`, `visualizer.new_on_song` | VIS-auto |
| `visualizer.hd`, `visualizer.fps`, `visualizer.show_fps` | VIS-fps |
| `visualizer.saver` | VIS-power |
| `visualizer.delay_ms` | VIS-delay |
| `visualizer.scope_view`, `visualizer.afterglow`, `visualizer.grid`, `visualizer.bold`, `visualizer.scope_scheme`, `visualizer.fall_seconds`, `visualizer.fall_scheme`, `visualizer.fall_labels`, `visualizer.scenes_in_all` | VIS-presets |
| `visualizer.collection_updates` | VIS-collection |
| `appearance.theme` | UI-theme |
| `appearance.language` | UI-language |
| `appearance.dynamic_color` | UI-dyncolor |
| `appearance.navigation.sections`, `appearance.navigation.album_lists`, `appearance.navigation.albums_folded` | NAV-config |
| `appearance.columns.album`, `appearance.columns.songs` | UI-columns |
| `offline.offline_mode` | CON-offline |
| `offline.auto_favorites` | OFF-autofav |
| `offline.wifi_only` | OFF-wifionly |
| `offline.download_bit_rate` | OFF-pin |
| `offline.cache_mb` | OFF-cache |
| `troubleshooting.anonymize_file_names` | UI-report-anon |

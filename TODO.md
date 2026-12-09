# TODO

The work that follows from [`docs/features.md`](docs/features.md) and
[`docs/design.md`](docs/design.md), cut so that each item is one branch and one pull request.
Items of the same stage can run at the same time unless **after** says otherwise. Whoever starts
an item writes their branch behind it; the pull request that finishes it removes it. IDs in
brackets are those of the catalogue.

## Stage 1: the shared core

- **texts**: one source for the texts of every player, generating `crates/tui/locales/`,
  `crates/web/locales/` and the Android `strings.xml` (today three formats). (UI-language)
- **core-offline**: the download queue from `crates/ffi/src/downloads.rs` and the terminal
  player's pins become one offline queue in `core`, with favourites kept offline by themselves.
  (OFF-pin, OFF-autofav)
- **core-comfort**: resume points (`crates/ffi/src/resume.rs`), the sleep timer, spoken-word
  detection and speeds (`Comfort.kt`) and the equalizer presets (`Equalizer.kt`) move into `core`.
  (PLAY-resume, PLAY-sleep, PLAY-speed, PLAY-eq)
- **core-local**: what `crates/ffi/src/local.rs` adds to `crates/library` (roots, scan, browsing,
  queue ids) moves into the shared crates, so that the terminal player and the desktop app use it.
  (LOC-*)
- **visualizer-memory**: presets per song and scenes move from Kotlin into `crates/visualizer`.
  (VIS-songpreset, VIS-scenes)

## Stage 2: the players in the new structure

Each of these shows Fiona mockups first where it brings new screens, and screenshots dark and
light in its pull request.

- **web-settings**: settings in SET-order with search and About (version, build, commit), stored
  as `core::settings::Settings` (also `VisPrefs`); expose crossfade, equalizer, speed, ReplayGain
  preamp and clipping, which the engine already has. (SET-*, UI-about, PLAY-*)
- **web-navigation**: the configurable sidebar with album lists, Songs and Genres; calm song rows
  (actions on hover), no eyebrow labels, the generated `tokens.css`. (NAV-*, LIB-songs)
- **android-navigation**: the configurable bottom bar with More, Songs, ratings and years.
  (NAV-*, LIB-songs, LIB-rating, LIB-years)
- **android-settings**: settings in SET-order (Visualizer second), one-line summaries, search;
  the preferences, the visualizer's included, stored as `core::settings::Settings` through the
  FFI. On the TV too, "Phone as remote" becomes the group Devices. (SET-*)
- **android-player**: the player on the phone as a full sheet: cover or visualizer with the
  preset's name, title and artist with the favourite, progress, the controls with play/pause as the
  one main button, and queue, equalizer, Play on and lyrics in one row below. (NAV-player)
- **android-tokens**: the generated `ui/Tokens.kt` instead of Material's default violet.
- **tui-structure**: sections `1`–`9` from the navigation settings, queue and lyrics as views of
  the player, the log under settings, local folders. **After** core-local. (NAV-*, LOC-*)
- **tui-equalizer**: the equalizer in the terminal player, opened from the player with `E`, with
  the presets from `core`. **After** core-comfort. (PLAY-eq)
- **responsive**: compact, medium and expanded layouts on web and Android, phone landscape for the
  player, screenshot tests at three widths. (UX-responsive)

## Stage 3: the desktop app

- **desktop-spike**: Slint 1.19 with wgpu 30 shared with lactea: a window, the own component set
  on the tokens (`design/tokens.slint`), the visualizer as a texture in the UI, audio through cpal,
  a screenshot test.
- **desktop-app**: albums, album page, player bar, settings, local folders, on the shared crates;
  packages for Linux, macOS and Windows in CI. **After** desktop-spike, core-local.

## Fixes that need nothing else

- **web-scroll**: going back to the album overview keeps the scroll position and the loaded
  albums; albums load while scrolling. (UX-back, UX-paging)
- **tv-settings-focus**: opening Settings on the TV moves the focus into the page, not the menu.
  (UX-focus)

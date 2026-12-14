# TODO

The work that is left, cut so that each item is one branch and one pull request. Whoever starts
an item writes their branch behind it; the pull request that finishes it removes it. IDs in
brackets are those of [`docs/features.md`](docs/features.md).

## Bugs

- Desktop: changing the song cache size has no effect; it stays at 2 GB. [OFF-cache]
- Desktop: Settings, opened while the visualizer shows, does not come to the front.
- Desktop: "Measure this device" in the visualizer settings gives no feedback. [VIS-fps]
- Desktop: the artist page always shows the whole biography; "Whole biography" / "Less" does
  nothing. [LIB-artist]
- Desktop, macOS: after a while, the system's media keys no longer resume playback. [PLAY-media]

## Features

- Android: export the settings as a file for the desktop and terminal players, with a warning
  about the password (or without it).
- Tests: the soak test for every build, not only the core.
- Coverage: once the numbers have settled, make the Codecov targets binding (drop
  `informational` in `codecov.yml`).
- Coverage: measure the Android app's Kotlin code too (Kover).

## Documentation

- Screenshots in the README, made by the screenshot tests and deployed with GitHub Pages, so
  that they stay current.
- `docs/comparison.md`: infrasonic next to Navidrome's web UI, Ultrasonic, Supersonic, STMPS and
  stmp.

## Release 1.0.0

After the items above:

- Tag `v1.0.0-rc1` ([docs/ci.md](docs/ci.md#releases)).
- Publish on crates.io: the terminal player as an app (`cargo install infrasonic`) and the core as
  a library, with the crates it needs (`subsonic`, `engine`, `library`). `[patch]` only applies
  in this workspace, so first publish the patched copy in `vendor/opus-decoder` as a crate of
  its own (`infrasonic-opus-decoder`), use it through
  `opus-decoder = { package = "infrasonic-opus-decoder", … }` and drop the patch; switch back
  once upstream releases the fixes. Offer the two fixes upstream as a pull request meanwhile.

## Distribution

- Android: prepare the F-Droid release (the recipe draft is in `android/fdroid`).
- Desktop, Linux: prepare a Flatpak.
- Homebrew (macOS, Linux): formulae for the desktop and terminal players.

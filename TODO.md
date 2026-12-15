# TODO

The work that is left, cut so that each item is one branch and one pull request. Whoever starts
an item writes their branch behind it; the pull request that finishes it removes it. IDs in
brackets are those of [`docs/features.md`](docs/features.md).

## Bugs

- Desktop: the artist page always shows the whole biography; "Whole biography" / "Less" does
  nothing. [LIB-artist]
- Desktop, macOS: after a while, the system's media keys no longer resume playback. [PLAY-media]

## Features

- Coverage: once the numbers have settled, make the Codecov targets binding (drop
  `informational` in `codecov.yml`).
- Coverage: measure the Android app's Kotlin code too (Kover).
- Tests: a soak test of the app's Kotlin side on the emulator; the soak tests cover its Rust.

## Documentation

- Screenshots in the README, made by the screenshot tests and deployed with GitHub Pages, so
  that they stay current.
- `docs/comparison.md`: infrasonic next to Navidrome's web UI, Ultrasonic, Supersonic, STMPS and
  stmp.

## Release 1.0.0

After the items above:

- Tag `v1.0.0-rc1` ([docs/ci.md](docs/ci.md#releases)).
- crates.io: the tag publishes the six crates ([docs/distribution.md](docs/distribution.md#cratesio)).
  Afterwards add `cargo install infrasonic` to the README and switch the job to Trusted
  Publishing. Offer the two opus-decoder fixes upstream as a pull request; switch back to
  `opus-decoder` once upstream releases them.
- Publish on F-Droid, Flathub and in the Homebrew tap ([docs/distribution.md](docs/distribution.md)).

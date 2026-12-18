# Contributing

How changes get into infrasonic, and what they must meet. How the code is put together is in
[docs/architecture.md](docs/architecture.md), how to build it in
[docs/building.md](docs/building.md), how to test it in [docs/testing.md](docs/testing.md).

## Branches and pull requests

Every feature or fix gets its own branch off `origin/main`, named `feature/<name_in_snake_case>`
or `fix/<name_in_snake_case>`, and one pull request against `main`, which is merged once CI is
green. Nobody pushes to `main`. Before pushing, rebase onto `origin/main` (no merge commits).

`main` must stay green: a red `main` is fixed before anything else.

One commit per change that belongs together. Its subject starts with the part it touches
(`Engine:`, `Core:`, `Client:`, `Visualizer:`, `TUI:`, `Web player:`, `Android:`, `Desktop:`,
`CI:`, `Docs:`, `Tests:`); its body says what changed for users and why.

## Before you commit

Run the checks of the part you changed, as CI runs them:

| Changed | Run |
|---|---|
| Any Rust code | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` |
| The client, the core, the terminal player or the FFI | also the end-to-end tests: `scripts/e2e-servers.sh cargo test -p infrasonic-e2e -p infrasonic-tui -p infrasonic-headless --tests` |
| The web player | also `scripts/web.sh` and the browser test ([testing.md](docs/testing.md#kinds-of-tests)) |
| `android/` | `android/gradlew -p android :app:assembleGithubDebug :app:lintGithubDebug :app:lintStoreDebug :app:testGithubDebugUnitTest` (the emulator test only runs in CI) |
| `Cargo.toml` or `Cargo.lock` | also `cargo deny check` |
| An Android dependency | `scripts/gradle-verification.sh`, and commit `android/gradle/verification-metadata.xml` with it |
| `texts/` | `python3 texts/texts.py` |
| `changelog.d/` or `scripts/changelog.py` | `python3 scripts/changelog.py --check`, and for the script `python3 scripts/test_changelog.py` |
| `design/tokens.toml` | `python3 design/tokens.py` |
| The starter presets, `figtree.ttf` or the web player's icon | `scripts/desktop-assets.sh` (the desktop player builds in copies) |

## Changelog

A change that users notice adds a file to [changelog.d/](changelog.d/) in the same pull request,
named like its branch without `feature/` or `fix/`: `feature/fold_albums` adds
`changelog.d/fold_albums.md`. It does not edit [CHANGELOG.md](CHANGELOG.md), where pull requests
made side by side would collide; a release folds the files in. A file holds a heading
`### Added`, `### Changed`, `### Removed`, `### Fixed` or `### Security`, then the entries as they
will stand in CHANGELOG.md; a change that both adds and fixes something has both headings:

```markdown
### Added

- Desktop player: the album lists below Albums fold away with the arrow beside it, and the
  albums page then shows them as chips.
```

Write an entry for users, starting with the part it is about: `Terminal player:`, `Web player:`,
`Android:`, `Desktop player:`, or `All players:` for the engine and the shared crates; a longer
entry goes on in lines that start with two spaces. `python3 scripts/changelog.py --check` (CI
runs it) checks the files, and `python3 scripts/changelog.py` shows Unreleased as it will read
with them. Changes only developers notice (tests, tooling, CI, refactoring) need no entry.
Releases are described in [docs/ci.md](docs/ci.md#releases).

## Documentation

A change to how a player is installed or configured, or to what it can do, updates the
[README](README.md), [docs/CONFIG.md](docs/CONFIG.md) or [docs/features.md](docs/features.md) in
the same pull request. Tests check that every setting appears in features.md and every key of
`config.toml` in CONFIG.md.

## Code

- **No `unsafe`.** The workspace forbids it, except `crates/ffi`, whose generated scaffolding
  needs it, and `crates/desktop`, which denies it instead, as the code Slint generates allows it
  for itself.
- **Nothing from outside brings a player down.** No `unwrap`, `expect` or `panic!` on anything
  that comes from a server, a file or the network, outside tests. The project's own files (the
  build, the test music, the locales) are not outside input.
- **Limits.** Every parser of outside input (Subsonic responses, audio files, configuration,
  streams) has limits for size and count, and a fuzz target in `fuzz/`. What the fuzzers find
  becomes a test.
- **Tests.** New code comes with tests, and no test is switched off to get CI green (see
  [testing.md](docs/testing.md)).
- **Texts.** Every text users see is in English and German, in `texts/` (one file per player).
  `texts/texts.py` writes each player's locales and refuses an English text that reads
  differently in German elsewhere, unless its `CONTEXT` says why.
- **Dependencies** come from crates.io or from FionaPreroll's repositories on GitHub, with
  `Cargo.lock` committed. Their licences must fit GPL-3.0-only (`deny.toml`). Prefer crates in
  pure Rust. Android dependencies are checked against `android/gradle/verification-metadata.xml`.
- **Pinning.** Actions are pinned to a commit and Docker base images to a digest.
- **The signing key** never meets Gradle or a build script: only the signing jobs in the
  environment `android-release` see it. Likewise the crates.io token: only the job `crates-io`
  in `release.yml` sees it, and that job builds nothing.
- `vendor/opus-decoder` carries two fixes until upstream releases them; then it goes. It is
  published as `infrasonic-opus-decoder`, because crates.io ignores `[patch]`.

People read this code, so rather 20 lines less than one more case: no fallback for errors that
do not happen (not panicking on outside input is enough), and a message in the log that breaks
nothing is no reason for code.

## Coverage

Codecov checks every pull request against the targets in `codecov.yml`:

- the coverage of `main` may drop by at most one percentage point;
- at least 80 % of the lines a pull request adds or changes are covered.

Fuzz targets, `vendor/`, benches, the end-to-end helpers and `crates/ffi` (tested through the
app's Kotlin tests, which Codecov does not see) do not count. Both checks are informational for
now and become binding once the numbers have settled.

## User interface

- Every player follows [docs/features.md](docs/features.md) (what there is, where it is, which
  player has it) and [docs/design.md](docs/design.md) (how it looks and feels). A change that
  adds, removes or moves a feature updates the catalogue in the same pull request; a new feature
  gets its ID there first.
- Before changing a screen, go through the smell check in design.md. A pull request that changes
  how something looks shows it in screenshots, dark and light.
- New screens and larger reworks are shown as mockups before they are built.

## Reporting bugs

Use the [bug report form](https://github.com/FionaPreroll/infrasonic/issues/new?template=bug_report.yml)
and attach the error report of the player (Settings › Troubleshooting). Security problems go
through [SECURITY.md](SECURITY.md) instead.

# CI and releases

Everything runs on GitHub Actions. Actions are pinned to a commit and Docker images to a digest,
the test servers too (`scripts/e2e-servers.Dockerfile`, see [testing.md](testing.md)); Dependabot (`.github/dependabot.yml`) proposes updates once a week. Gradle dependencies
are not updated by Dependabot: bump them in `android/gradle/libs.versions.toml` and run
`scripts/gradle-verification.sh` (see [building.md](building.md#android-app)).

## Workflows

| Workflow | Runs on | What it does |
|---|---|---|
| `ci.yml` | every push to `main`, every pull request | Format and clippy; checks that generated tokens and texts are current and the changelog snippets well-formed; tests on macOS (Intel) and Windows, and the desktop and terminal packages for all three systems; every test on Linux, the end-to-end tests against Navidrome and gonic included, with coverage for [Codecov](https://app.codecov.io/gh/FionaPreroll/infrasonic) and the desktop screenshots; the web player in Chromium, Firefox, WebKit and mobile Chromium; the Android app (build, lint, Kotlin tests, emulator test); `cargo deny`; the crates for crates.io packed and built from their packages (`cargo publish --dry-run`); the workflows themselves with actionlint and zizmor (job `workflows`). A pull request runs only the jobs its files need (below). On `main` it also publishes the rolling builds (below). A new push to a pull request cancels the run of the one before; on `main` a run that has started finishes, but of the pushes that wait behind it only the newest runs, so merges in quick succession are checked together. |
| `web.yml` | pushes to `main` that change the web player, tags `web-v*` | Deploys the web player to GitHub Pages and publishes the container image `ghcr.io/fionapreroll/infrasonic-web` (`:snapshot` from `main`, `:<version>` and `:latest` from a tag). |
| `release.yml` | tags `v*`, by hand | Builds the desktop and terminal players for Linux (x86_64, arm64), macOS (arm64, Intel on `macos-15-intel`) and Windows, the Debian packages `infrasonic` and `infrasonic-tui` (installed on Debian 13 as a check) and the desktop player's Flatpak from the Flathub recipe, and publishes them with `SHA256SUMS` as a GitHub release once the tag matches the workspace version and the crates pass a dry run, then the crates on crates.io ([distribution.md](distribution.md#cratesio)). Run by hand on a branch, it builds and checks the packages without releasing them. |
| `android.yml` | tags `android-v*` | The app's store build as signed APK and AAB, with a reproducibility check, checksums and build provenance; uploads to Google Play's internal track where the secret for it is set. |
| `scheduled.yml` | nightly, by hand | Fuzzing (every target in `fuzz/`), the soak tests of the core, the app's Rust, the terminal, desktop and web players, 30 minutes per server each, the Rust tests against the newest Navidrome and gonic, with a notice when the pinned images are behind, and the Rust tests on Apple silicon. |
| `e2e-images.yml` | pushes to `main` that change the pinned test servers, weekly, by hand | Copies the Navidrome and gonic images that `scripts/e2e-servers.Dockerfile` pins to `ghcr.io/fionapreroll/infrasonic-e2e-navidrome` and `-gonic`, with the same digest. |
| `hostile.yml` | by hand | The Subsonic client, the terminal player and the web player (Chromium, Firefox, WebKit) against the hostile server ([testing.md](testing.md)). |
| `profile.yml` | by hand | The benches and the preset bench on Linux (x86_64, ARM), macOS and Windows; see [profiling.md](profiling.md). |

## What a pull request runs

The job `changes` of `ci.yml` asks `scripts/ci-changes.sh` which jobs the files of a pull request
need, and the others are skipped: only documentation runs none but `workflows`, `deny` and `ci`;
the app only the Android app jobs (with lint for its font, texts and `Tokens.kt`; its visualizer presets run everything); the web player lint, the end-to-end tests and the browsers;
the desktop or terminal player lint, the tests, the end-to-end tests and the crates; the shared
crates, `Cargo.lock`, `ci.yml` and every file the script does not know run everything. Pushes to
`main` and runs by hand always run everything. To see what a branch would run:
`scripts/ci-changes.sh origin/main HEAD`.

The job `ci` waits for all others and passes only if each of them passed or was skipped; a job
that was cancelled or never got a runner ("abandoned") fails it. It is the one check that branch protection should require: a matrix job skipped by
its `if` reports only its unexpanded name, so a pull request that requires `Test (macos-x86_64)`
would wait for it forever. On Linux the tests run once, in the end-to-end job, with the
servers and coverage; it also keeps the desktop screenshots, and the rolling builds wait for it
as for the tests on macOS and Windows.

## Rolling builds

Each is a GitHub release that is replaced, not a version. A job on `main` moves it once every
other job is green and only when something that goes into that player changed since its tag, or
when the release lacks a package the run made, as for a newly added system.

| Release | What | Made by |
|---|---|---|
| [`android-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/android-latest) | `infrasonic.apk`, the signed `github` build, and its `version.json`, which the app's update check reads. Its versionCode is 1000000 plus the number of commits, above every store build's. | jobs `android-release-apk` and `android-latest` |
| [`desktop-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/desktop-latest) | The desktop player for Linux x86_64, macOS arm64 and x86_64 (both built on `macos-15-intel`) and Windows x86_64 (`scripts/desktop-package.sh`), with `version.json`, which Settings › About compares with its own build. | test jobs, then job `latest` |
| [`terminal-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/terminal-latest) | The terminal player for the same systems (`scripts/terminal-package.sh`). | test jobs, then job `latest` |

The release notes of `desktop-latest` and `terminal-latest` are in
`crates/desktop/packaging/latest.md` and `crates/tui/packaging/latest.md`. Every rolling build
carries build provenance: `gh attestation verify FILE --repo FionaPreroll/infrasonic`.

## Releases

The desktop and terminal players (together), the web player and the Android app are released on
their own, and only when a release is asked for. A release:

1. folds the files of [changelog.d/](../changelog.d/) into `Unreleased` of
   [CHANGELOG.md](../CHANGELOG.md) with `python3 scripts/changelog.py --fold`, which puts each
   entry at the top of its heading, the newest first, and deletes the files (it needs the whole
   history to tell which is newest and refuses a shallow clone: `git fetch --unshallow`); then
   moves the lines of its part from `Unreleased` under a heading with its tag and date, such as
   `## android-v0.1.0 - 2026-12-01`;
2. raises the version in the same commit: `version` in the workspace `Cargo.toml` for the
   desktop and terminal players, together with the `version` of the `infrasonic-*` entries in its
   `[workspace.dependencies]` (these are also the crates on crates.io); `version` in
   `crates/web/Cargo.toml` for the web player, which has its own; `appVersion` in
   `android/app/build.gradle.kts` for the app (versionCode is `X*10000 + Y*100 + Z`);
3. pushes the tag: `vX.Y.Z` for the desktop and terminal players, `web-vX.Y.Z` for the web player,
   `android-vX.Y.Z` for the app. `web.yml` checks that a `web-v*` tag and the web player's
   version agree before it publishes the image, `android.yml` that an `android-v*` tag and
   `appVersion` agree, and `release.yml` that a `v*` tag and the workspace's version agree before
   it publishes the crates (job `crates-check`).

A web release thus leaves the crates' version alone, and a release of the desktop and terminal
players leaves the web player's; "About infrasonic" in the web player shows its own version.

The rolling builds get no heading in the changelog.

## Signing the app

The signing key never meets Gradle or a build script. `android.yml` builds unsigned, signs in a
job of its own that runs nothing from the repository, and checks that the signed APK is a rebuild
in another directory apart from the signature (the check F-Droid makes). The key lives in the
GitHub environment `android-release` as the secrets `ANDROID_KEYSTORE_BASE64`,
`ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`; only jobs that set
`environment: android-release` see them. `PLAY_SERVICE_ACCOUNT_JSON` there turns on the upload
to Google Play. The store texts are in `fastlane/metadata/android`, the F-Droid recipe in
`android/fdroid` ([distribution.md](distribution.md)).

## Good to know

- **Caches.** GitHub keeps 10 GB per repository and pushes out the least recently used cache
  beyond that, so the caches one run of `ci.yml` on `main` saves must fit, together with the
  nightly ones of `scheduled.yml`: the Rust caches of `test` (Linux, Windows and two for macOS), `e2e`,
  `android-app` and `android-release-apk` (only when the app changed), Gradle's, the web
  player's presets, and the fuzz build's and fuzz corpora of `scheduled.yml`, about 9 GB in all.
  Rust caches are only saved on `main` (`save-if`), since a pull request's or a tag's cache
  serves nothing later. Debug and test builds in `ci.yml` keep line tables only
  (`CARGO_PROFILE_DEV_DEBUG`), which makes their caches about 40 % smaller and still names file
  and line in a backtrace. Jobs that take at most about 10 minutes without a cache and are never
  the slowest have none: `lint`, `web`, `android` and `crates`, and in other workflows
  `web.yml`, `hostile.yml` and the soak tests and newest servers of `scheduled.yml`. With the
  caches found, a run that needs every job takes about 20 to 25 minutes, most of it the Windows
  and macOS tests; without them up to 55. `release.yml` builds without a cache, so that what
  users download comes from the tagged commit alone.
- **macOS runners.** GitHub has had too few Apple silicon runners since November 2026: a job
  for `macos-latest` that finds none is cancelled after about 15 minutes without a step, with the
  note "The job was not acquired by Runner of type hosted". `macos-15-intel` starts at once, so
  `ci.yml` runs the tests there and builds the Apple silicon packages there as well; of those it
  checks only the architecture and the signature. The tests run on Apple silicon in
  `scheduled.yml` (job `macos-arm64`), where a missing runner holds up no merge. GitHub retires
  the Intel image in autumn 2027. `release.yml` and `profile.yml` still use `macos-latest`.
- **Workflow rules.** Checkouts keep no token (`persist-credentials: false`), releases are made
  with `gh` rather than a third-party action, and the tools the workflows install are pinned
  with their hashes (`crates/web/tests/package-lock.json`, `.github/requirements*.txt`, made with
  `uv pip compile --python-version 3.12 --generate-hashes`). zizmor checks the actions' pins, the
  credentials and template injection; that installs are hashed is kept by review, as is using
  `gh`. The findings accepted on purpose are in `.github/zizmor.yml`, each with its reason.
  A re-run of a release replaces its files (`gh release upload --clobber`) and attests the new
  ones; the attestations of the first run then describe files that are gone.
- **Docker Hub** refuses GitHub's shared runners at times (429, or "unauthorized" although no
  job logs in). The test servers in `ci.yml` and `scheduled.yml` therefore come from ghcr.io or
  `mirror.gcr.io` by digest, Docker Hub only last; `cargo deny` runs as a program instead of
  `cargo-deny-action`, which builds its image from Docker Hub; `release.yml` takes Debian from
  `mirror.gcr.io`, and buildx in `web.yml` pulls the base images of the web player's container
  image through it, with Docker Hub as the fallback.
- **Maven Central** answers 429 at times. `android/settings.gradle.kts` asks Google's mirror
  first, and `GRADLE_OPTS` in the workflows retries a request five times with growing pauses.
  Retrying more only makes the block last longer.
- **Emulator.** The emulator test runs only in CI (it needs KVM). Before it, the build's Gradle
  and Kotlin daemons are stopped to free memory, and error dialogs of other apps are hidden. On a
  failure, the artifact `android-app` holds screenshots, `reports/host-vmstat.txt` and
  `device-logcat.txt`.
- **GPU tests** of the visualizer skip themselves without a wgpu adapter. Locally,
  `mesa-vulkan-drivers` gives them lavapipe.
- **Codecov** gets the coverage by OIDC, without a token; the targets are in `codecov.yml`
  (see [CONTRIBUTING.md](../CONTRIBUTING.md#coverage)).

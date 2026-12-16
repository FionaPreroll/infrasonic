# Testing

What is tested where and how to run it. Which checks to run before a commit is in
[CONTRIBUTING.md](../CONTRIBUTING.md#before-you-commit).

Tests use the generated music in [`testdata/`](../testdata/README.md) and the Navidrome and gonic
containers, never a real server, a real account or a secret. They wait for a condition instead
of sleeping a fixed time; CI runners are slow.

## Kinds of tests

| Kind | Where | Run |
|---|---|---|
| Unit and mock-server tests | every crate (`#[cfg(test)]`, `crates/*/tests`) | `cargo test --workspace` |
| Gapless playback and ReplayGain | `crates/engine/tests/gapless.rs`, with `testdata/gapless` | part of `cargo test` |
| Local library (poor tags, compilations, Matroska) | `crates/library/tests`, with `testdata/local` | part of `cargo test` |
| End-to-end against Navidrome and gonic | `crates/e2e`, `crates/ffi/tests/e2e.rs`, `crates/headless/tests` | `scripts/e2e-servers.sh cargo test -p infrasonic-e2e -p infrasonic-tui -p infrasonic-headless --tests` |
| Terminal player, headless | `crates/tui/tests` (drives the UI without a terminal) | part of `cargo test`; against the servers under `scripts/e2e-servers.sh` |
| Desktop player | `crates/desktop` (draws every page at three widths, dark and light; adds the servers through the form under `scripts/e2e-servers.sh`) | part of `cargo test`; `INFRASONIC_SCREENSHOTS=DIR` keeps the pictures |
| Web player in a browser | `crates/web/tests/browser.mjs` (Playwright) | see below |
| Android, Kotlin | `android/app/src/test` (JVM, against the servers) | `scripts/e2e-servers.sh android/gradlew -p android :app:testGithubDebugUnitTest` |
| Android, on a device | `android/app/src/androidTest` (phone and TV, with screenshots) | `scripts/android-device-test.sh` on a running emulator; CI only |
| Fuzzing | `fuzz/fuzz_targets` (every parser of outside input) | `scripts/fuzz.sh 60` (60 s per target; needs nightly and cargo-fuzz) |
| Soak | Each build for a long time, with random commands, keys or clicks: `crates/e2e/tests/soak.rs` (the core), `crates/ffi/tests/soak.rs` (the app's calls), `crates/tui/tests/soak.rs` (keys), `soak_random_actions` in `crates/desktop` and `crates/web/tests/soak.mjs` (Chromium). They check for errors, a consistent queue, playback that moves on, and memory and threads that stay flat. | see below |
| Benches | `crates/engine/benches`, `crates/library/benches` | see [profiling.md](profiling.md) |

`scripts/e2e-servers.sh COMMAND` starts Navidrome and gonic in Docker with `testdata/music`, runs
the command with `INFRASONIC_E2E_SERVERS` pointing at them and removes them. Without that
variable the end-to-end tests skip themselves. `NAVIDROME_IMAGE` and `GONIC_IMAGE` choose other
images, such as `mirror.gcr.io/deluan/navidrome:latest` when Docker Hub answers 429.

**Web player.** Build the site, serve it, and run the browser test against the servers:

```sh
scripts/web.sh && python3 -m http.server 8098 --bind 127.0.0.1 --directory target/web &
scripts/e2e-servers.sh node crates/web/tests/browser.mjs http://127.0.0.1:8098/ chromium [--mobile]
```

The browsers are `chromium`, `firefox` and `webkit`; it needs Playwright, at the version
`crates/web/tests/package-lock.json` pins: `npm ci --prefix crates/web/tests`.

**Soak.** `INFRASONIC_SOAK_SECS` sets the seconds per server, `INFRASONIC_SOAK_SEED` replays a run (the
nightly run uses its run id); without the first, the soak tests skip themselves.

```sh
export INFRASONIC_SOAK_SECS=600
scripts/e2e-servers.sh cargo test --release -p infrasonic-e2e --test soak -- --nocapture    # core
scripts/e2e-servers.sh cargo test --release -p infrasonic-ffi --test soak -- --nocapture    # app (Rust)
scripts/e2e-servers.sh cargo test --release -p infrasonic-tui --test soak -- --nocapture    # terminal
scripts/e2e-servers.sh cargo test --release -p infrasonic soak -- --nocapture               # desktop, on its own
scripts/e2e-servers.sh node crates/web/tests/soak.mjs http://127.0.0.1:8098/ chromium       # web, served as above
```

The app's Kotlin side has no soak test yet (see TODO.md): it needs the emulator for a long time.

**Fuzzing.** What a fuzz target finds becomes a test. A crash's input is in
`fuzz/artifacts/TARGET/` locally, or in the artifact `fuzz-artifacts-TARGET` of the nightly run.

## Coverage

```sh
scripts/e2e-servers.sh cargo llvm-cov --workspace --html     # needs cargo-llvm-cov
```

CI measures every Rust test, the end-to-end ones included, and sends it to
[Codecov](https://app.codecov.io/gh/FionaPreroll/infrasonic). The targets are in
[CONTRIBUTING.md](../CONTRIBUTING.md#coverage). Kotlin and JavaScript are not measured yet.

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
| Desktop player | `crates/desktop/src/ui_tests` (draws every page at three widths, dark and light, one scenario per test, side by side; adds the servers through the form under `scripts/e2e-servers.sh`) | part of `cargo test`; `INFRASONIC_SCREENSHOTS=DIR` keeps the pictures |
| Desktop controls | `crates/desktop/src/ui_tests/clicks.rs` (lists the pages, menus and dialogs; every control on them is found as a screen reader finds it and clicked with the pointer, and has to do something; what a page plays has to be of that page). A new page needs a scene there, a new control on a page needs nothing. | part of `cargo test` |
| Web player in a browser | `crates/web/tests/browser.mjs` (Playwright) | see below |
| Android, Kotlin | `android/app/src/test` (JVM, against the servers) | `scripts/e2e-servers.sh android/gradlew -p android :app:testGithubDebugUnitTest` |
| Android, on a device | `android/app/src/androidTest` (phone and TV, with screenshots) | `scripts/android-device-test.sh` on a running emulator; CI only |
| Fuzzing | `fuzz/fuzz_targets` (every parser of outside input) | `scripts/fuzz.sh 60` (60 s per target; needs nightly and cargo-fuzz) |
| Soak | Each build for a long time, with random commands, keys or clicks: `crates/e2e/tests/soak.rs` (the core), `crates/ffi/tests/soak.rs` (the app's calls), `crates/tui/tests/soak.rs` (keys), `soak_random_actions` in `crates/desktop` and `crates/web/tests/soak.mjs` (Chromium). They check for errors, a consistent queue, playback that moves on, and memory and threads that stay flat. | see below |
| Hostile server | `crates/e2e/tests/hostile.rs` (the Subsonic client), `crates/tui/tests/hostile.rs` (the terminal player's screen and what it prints to stderr), `crates/web/tests/hostile.mjs` (the web player in a browser) against a Subsonic server that cannot be trusted | see below |
| Benches | `crates/engine/benches`, `crates/library/benches` | see [profiling.md](profiling.md) |

`scripts/e2e-servers.sh COMMAND` starts Navidrome and gonic in Docker with `testdata/music`, runs
the command with `INFRASONIC_E2E_SERVERS` pointing at them and removes them. Without that
variable the end-to-end tests skip themselves. `NAVIDROME_IMAGE` and `GONIC_IMAGE` run other
images as they are, such as `mirror.gcr.io/deluan/navidrome:latest`.

The versions are pinned to a digest in `scripts/e2e-servers.Dockerfile`, which nothing builds:
the script reads its `FROM` lines, and Dependabot moves them in a weekly pull request of their
own. The script fetches a pinned image from this repository's packages on ghcr.io, else from
`mirror.gcr.io`, and only last from Docker Hub, which often refuses GitHub's runners; a line
"Not from ghcr.io (denied)." is no error when the next registry delivers. The packages
`ghcr.io/fionapreroll/infrasonic-e2e-navidrome` and `-gonic` are unchanged copies of the
upstream images (`e2e-images.yml` copies them, digest for digest), under the servers' own
licences, GPL-3.0; their sources are [navidrome/navidrome](https://github.com/navidrome/navidrome)
and [sentriz/gonic](https://github.com/sentriz/gonic). The nightly run (`scheduled.yml`, job
`servers-latest`) runs the tests against the newest release of both servers and leaves a notice
when a pin is behind.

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

**Hostile server.** `crates/e2e` (module `hostile`) is a Subsonic server that cannot be trusted:
the first segment of its path picks a scenario. `payloads` puts the texts of
`testdata/hostile/payloads.json` (escape sequences, HTML and script, paths, Unicode tricks) into
every text field and foreign or odd URLs into every URL; `ids` sends ids of the player's own
namespaces (`radio:`, `local:`, `local-…@phone`); `redirect` and `redirect-host` redirect every
request elsewhere; `error` fails every request with escape sequences; `bomb` sends a cover that
claims 60000 × 60000 pixels, lists over 64 MiB and JSON nested 100000 deep. A second address
records what reaches it, so the tests see whether credentials left the server. The tests need
`INFRASONIC_HOSTILE=1`; in CI they run only when started by hand (`hostile.yml`).

The web player's test logs in to `payloads`, walks through every page and plays a song; it fails
on a payload that runs, a violation of the Content Security Policy, a link made from a server URL
that is not http(s) and a request that takes the credentials to another host.

```sh
INFRASONIC_HOSTILE=1 cargo test -p infrasonic-e2e -p infrasonic-tui --test hostile
cargo run -p infrasonic-e2e --bin hostile-server -- 127.0.0.1:4040 &   # also for a phone
node crates/web/tests/hostile.mjs http://127.0.0.1:8098/ http://127.0.0.1:4040 chromium   # served as above
```

**Fuzzing.** What a fuzz target finds becomes a test. A crash's input is in
`fuzz/artifacts/TARGET/` locally, or in the artifact `fuzz-artifacts-TARGET` of the nightly run.

## Coverage

```sh
scripts/e2e-servers.sh cargo llvm-cov --workspace --html     # needs cargo-llvm-cov
```

CI measures every Rust test, the end-to-end ones included, and sends it to
[Codecov](https://app.codecov.io/gh/FionaPreroll/infrasonic). The targets are in
[CONTRIBUTING.md](../CONTRIBUTING.md#coverage). Kotlin and JavaScript are not measured yet.

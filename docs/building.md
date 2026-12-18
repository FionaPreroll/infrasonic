# Building

How to build each player on your own machine. How CI builds and releases them is in
[ci.md](ci.md); how to test is in [testing.md](testing.md).

## Rust

Install [rustup](https://rustup.rs). The toolchain is pinned in `rust-toolchain.toml` (with the
WebAssembly and Android targets); rustup fetches it on the first `cargo` call in the repository.

| System | Also needed |
|---|---|
| Debian, Ubuntu | `sudo apt-get install libasound2-dev libdbus-1-dev pkg-config` (ALSA and D-Bus headers) |
| Fedora | `sudo dnf install alsa-lib-devel dbus-devel pkgconf-pkg-config` |
| macOS | The Xcode command line tools (`xcode-select --install`) |
| Windows | Visual Studio Build Tools with "Desktop development with C++" |

## Terminal player

```sh
cargo run -p infrasonic-tui                  # debug build
cargo install --locked --path crates/tui     # release build into ~/.cargo/bin
```

## Desktop player

```sh
cargo run -p infrasonic -- testdata/music                  # adds the test music to the library
cargo run -p infrasonic -- --presets DIR --visualizer
cargo install --locked --path crates/desktop               # release build into ~/.cargo/bin
scripts/desktop-package.sh infrasonic-desktop-linux-x86_64 # after a release build: the package of desktop-latest
```

It needs a GPU with Vulkan, Metal, DirectX 12 or OpenGL. Without one, `SLINT_WGPU_CPU=1` takes a
software adapter (on Linux: `mesa-vulkan-drivers`, then lavapipe does it). Its texts come from
`texts/desktop.toml`.

## Web player

```sh
cargo install wasm-bindgen-cli --locked --version 0.2.130   # the version of wasm-bindgen in Cargo.lock
scripts/web.sh            # builds the site into target/web
scripts/web.sh --serve    # and serves it on http://127.0.0.1:8098
```

`INFRASONIC_PRESETS=1 scripts/web.sh` also offers the visualizer's full preset collection
(downloaded from the Lactea fork's release and checked against the SHA-256 in the script). The
container image is built from `crates/web/docker/Dockerfile`.

## Android app

```sh
scripts/android-sdk.sh       # SDK platform and build tools, the pinned NDK, Rust targets, cargo-ndk
android/gradlew -p android :app:assembleGithubDebug -Pinfrasonic.abis=arm64-v8a
```

It needs a JDK 21 and the Android SDK where the build looks for it: `ANDROID_HOME`, else `sdk.dir`
in `android/local.properties` (Android Studio writes it). Without either, `scripts/android-sdk.sh`
uses `~/android-sdk`; then `export ANDROID_HOME=~/android-sdk`. On Linux it first fetches the
SDK's command-line tools from Google (pinned by checksum) when the SDK has none; elsewhere it asks
for Android Studio's SDK Manager. That is how a cloud session builds, lints and tests the app
before a push: about 3 GB and two minutes, once. Only the emulator test stays with CI.

`-Pinfrasonic.abis` builds the Rust library for fewer ABIs than the default `arm64-v8a,armeabi-v7a,x86_64`, which saves a lot of
time. `android/build-rust.sh` builds the libraries and writes the Kotlin bindings; Gradle calls
it. The two flavours are `github` (update check) and `store` (Google Play, F-Droid); debug builds
are `io.github.fionapreroll.infrasonic.debug`.

Gradle checks every dependency and plugin against the SHA-256 sums in
`android/gradle/verification-metadata.xml`. After changing one, run
`scripts/gradle-verification.sh` and commit the file with the change.

`infrasonic-headless` plays without UI from `adb shell` (`scripts/android-play.sh`), handy for
testing audio on a device.

## Generated files

After changing one of these sources, run its generator and commit what it writes; CI fails
while a written file is out of date.

| Source | Run |
|---|---|
| `design/tokens.toml` | `python3 design/tokens.py` |
| `texts/*.toml` | `python3 texts/texts.py` |
| `android/app/src/main/assets/visualizer`, `android/app/src/main/res/font/figtree.ttf`, `crates/web/www/icon-512.png` | `scripts/desktop-assets.sh` (copies them to `crates/desktop/assets`) |
| `scripts/gen-testdata.sh` | `scripts/gen-testdata.sh` (needs ffmpeg; see [testdata/README.md](../testdata/README.md)) |

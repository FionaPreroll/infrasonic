# infrasonic

[![CI](https://github.com/FionaPreroll/infrasonic/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/FionaPreroll/infrasonic/actions/workflows/ci.yml)
[![Coverage](https://codecov.io/gh/FionaPreroll/infrasonic/graph/badge.svg?branch=main)](https://app.codecov.io/gh/FionaPreroll/infrasonic)

A music player for your [Subsonic](http://www.subsonic.org/pages/api.jsp) or
[OpenSubsonic](https://opensubsonic.netlify.app/) server, such as Navidrome or gonic, and for the
music in your own folders. It comes for Android (phones, tablets and TVs), for the browser, for
the desktop (Linux, macOS, Windows) and for the terminal, all with the same engine written in
Rust: gapless playback, ReplayGain, an equalizer, offline songs and a MilkDrop visualizer. The
terminal player is the successor of [STMPS](https://github.com/spezifisch/stmps).

- [The players](#the-players)
- [Install](#install)
- [Update](#update)
- [First start](#first-start)
- [Features](#features)
- [Privacy](#privacy)
- [Problems and error reports](#problems-and-error-reports)
- [Contributing](#contributing)
- [License](#license)

## The players

**Android** for phones, tablets, Android TV, Google TV and Fire TV (one app): the library,
playlists, podcasts, lyrics and downloads for offline use, Android Auto with voice search, a home
screen widget, the visualizer also on a TV, a second screen or as live wallpaper, and the phone as
a remote for the TV. Android 8 or newer, Fire OS 7 or newer.

**Web player** in any current browser, also installable as an app: albums, artists, playlists
with drag and drop, the queue saved on the server, synced lyrics, internet radio, shares and the
visualizer. It runs from [GitHub Pages](https://fionapreroll.github.io/infrasonic/) or from a
container in your own network.

**Desktop player** for Linux, macOS and Windows: your server and your music folders side by side,
a tag editor with MusicBrainz, podcasts, radio, shares, the equalizer and the visualizer in a
window, full screen or, on macOS, as live wallpaper.

**Terminal player** for Linux, macOS and Windows: everything from the keyboard, with STMPS's
keys, a command palette, covers in Kitty, iTerm2 and Sixel terminals, and the local music. How to
use it: [docs/terminal.md](docs/terminal.md).

The desktop and terminal players share one configuration file:
[docs/CONFIG.md](docs/CONFIG.md).

## Install

You need a server with the Subsonic API 1.16.1 or newer; infrasonic is tested with Navidrome and
gonic. For now every player comes as a rolling build of the newest state, replaced with each
change. Versioned releases will follow.

### Android

On a phone or tablet, download
[`infrasonic.apk`](https://github.com/FionaPreroll/infrasonic/releases/download/android-latest/infrasonic.apk)
from [`android-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/android-latest)
and open it. Android asks once whether your browser (or file manager) may install apps: tap
Settings, switch on "Allow from this source", go back and tap Install.

On Android TV, Google TV or Fire TV, install the app
[Downloader](https://play.google.com/store/apps/details?id=com.esaba.downloader) by AFTVnews and
enter the code `1750855` (or the address `aftv.news/1750855`), which points to the same APK; or
install it with `adb install infrasonic.apk` over USB or Wi-Fi (with Developer options on).

Google Play and F-Droid are to come.

### Web player

Open [fionapreroll.github.io/infrasonic](https://fionapreroll.github.io/infrasonic/) and log in to
your server. To install it as an app:

| Browser | |
|---|---|
| Chrome, Edge (desktop) | The install icon at the right of the address bar |
| Chrome on Android | Menu › Add to home screen › Install |
| Safari on iPhone, iPad | Share › Add to Home Screen |
| Safari on the Mac | File › Add to Dock |

A player served over HTTPS, like the one on GitHub Pages, can only reach servers over HTTPS:
browsers block plain `http://` requests from an HTTPS page. For a server at
`http://192.168.…` in your home network, run the player yourself or give the server HTTPS. Over
plain HTTP the browser plays through its audio element: no gapless playback and no offline start.
Your server must allow cross-origin requests (Navidrome and gonic do).

**Run it yourself.** The container image (amd64, arm64) serves the player on port 8080;
`:latest` is the latest release, `:snapshot` follows `main`.

```sh
docker run -d -p 8080:8080 -e INFRASONIC_SERVER=https://music.example.org \
  ghcr.io/fionapreroll/infrasonic-web:snapshot
```

[`crates/web/docker`](crates/web/docker) has Compose files: [`compose.yml`](crates/web/docker/compose.yml)
serves the player on port 8080, [`compose.tailscale.yml`](crates/web/docker/compose.tailscale.yml)
at `https://infrasonic.<tailnet>.ts.net` through a Tailscale sidecar with a certificate. Copy
[`example.env`](crates/web/docker/example.env) to `.env` beside them for your settings. The
variables are described in [docs/CONFIG.md](docs/CONFIG.md#web-player-container).

### Desktop player

Download the package for your system from
[`desktop-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/desktop-latest).

- **Linux** (x86_64, `infrasonic-desktop-linux-x86_64.tar.gz`): unpack it and start
  `infrasonic`. For the application menu, copy `infrasonic.desktop` to
  `~/.local/share/applications/`, `infrasonic.png` to `~/.local/share/icons/` and the program to
  a folder in your `PATH`. It needs ALSA and a Vulkan or OpenGL driver.
- **macOS** (macOS 11 or newer, `infrasonic-desktop-macos-arm64.zip` for Apple silicon,
  `infrasonic-desktop-macos-x86_64.zip` for a Mac with an Intel processor): unzip it and move
  `infrasonic.app` to Applications. The app is not notarised by Apple, so the first start shows
  "infrasonic.app Not Opened". Run this once in Terminal and it opens normally:

  ```sh
  xattr -dr com.apple.quarantine /Applications/infrasonic.app
  ```

  Or choose Done and allow it in System Settings › Privacy & Security › Open Anyway.

  <img src="docs/images/macos-not-opened.png" alt="macOS: infrasonic.app Not Opened" width="260">

  When you have saved a server, macOS asks whether infrasonic may use the password it keeps in
  your keychain. Enter your Mac's login password and choose Always Allow.

  <img src="docs/images/macos-keychain.png" alt="macOS: infrasonic wants to use your confidential information stored in infrasonic in your keychain" width="434">

- **Windows** (x86_64, `infrasonic-desktop-windows-x86_64.zip`): unzip it and start
  `infrasonic.exe`. The program is not signed, so SmartScreen asks once: More info › Run
  anyway.

The desktop player also plays music files from your file manager, also ones outside your music
folders: right-click them and choose Open With › infrasonic (macOS, and Linux once
`infrasonic.desktop` is in `~/.local/share/applications/`). On Windows, choose Open with › Choose
another app › Choose an app on your PC and pick `infrasonic.exe` once; after that,
infrasonic is in the list. Files opened while the player runs play in the window that is open.

From the first version on, the [release of each version](https://github.com/FionaPreroll/infrasonic/releases/latest)
holds the same packages as `infrasonic-vX.Y.Z-…`, also for Linux on arm64, and two more ways for
Linux:

```sh
sudo apt install ./infrasonic_X.Y.Z_amd64.deb                    # Debian 13, Ubuntu 24.04 and newer
flatpak install --user ./infrasonic-vX.Y.Z-linux-x86_64.flatpak  # any distribution with Flatpak
```

### Terminal player

Download the archive for your system from
[`terminal-latest`](https://github.com/FionaPreroll/infrasonic/releases/tag/terminal-latest),
unpack it and copy `infrasonic-tui` (`infrasonic-tui.exe`) to a folder in your `PATH`, such as
`~/.local/bin`. The release of each version holds it too (`infrasonic-tui-vX.Y.Z-…`, also for
Linux on arm64), and `infrasonic-tui_X.Y.Z_amd64.deb` for Debian and Ubuntu.

- **Linux** (x86_64): it needs ALSA and D-Bus (`libasound2` and `libdbus-1-3` on Debian and
  Ubuntu).
- **macOS** (`-macos-arm64` for Apple silicon, `-macos-x86_64` for Intel): the program is not
  notarised. Run `xattr -d com.apple.quarantine infrasonic-tui` once where you put it. The
  keychain asks as for the desktop player (above).
- **Windows**: SmartScreen asks once (More info › Run anyway).

Or build it with [Rust](https://rustup.rs) (on Linux with the ALSA and D-Bus headers, see
[docs/building.md](docs/building.md)):

```sh
cargo install --locked --git https://github.com/FionaPreroll/infrasonic infrasonic-tui
```

The same command with `infrasonic` at the end builds the desktop player.

## Update

| Player | |
|---|---|
| Android | The app asks at its first start whether it may look for new versions (Settings › Updates). When one is out, tap Install. The first time, Android asks whether infrasonic may install apps: tap Settings, switch on "Allow from this source", go back and tap Install again. Builds from Google Play or F-Droid will be updated by the store. |
| Web player | Updates itself: the next time you open it, also as an installed app. A container: `docker compose pull && docker compose up -d`. |
| Desktop | Settings › About infrasonic › Look for a new version now, then Download opens the release. Replace the old program with the new one; on macOS run the `xattr` command again, and the keychain asks again once. |
| Terminal | Download and replace it as when installing (on macOS with `xattr` again), or run the `cargo install` command again. |

## First start

Every player asks for your server's address and your login on the first start. Use your user
name and password, or an API key where the server offers one (OpenSubsonic). For a server with a
self-signed certificate, the Android app, the desktop player and the terminal player can trust
that one certificate. The app and the desktop player trust the one they see at the first check
and show its SHA-256 fingerprint: compare it with your server's (`openssl x509 -noout
-fingerprint -sha256 -in cert.pem`) before you save, above all in a network you do not know. You
can add more servers later and switch between them.

The desktop player also plays the music in folders on your computer (Settings › Local music),
with or without a server; so do the Android app and the terminal player.

## Features

| | Android | Web | Terminal | Desktop |
|---|---|---|---|---|
| Several servers | ✓ | ✓ | ✓ | ✓ |
| Albums, artists, songs, genres, folders | ✓ | ~ | ✓ | ✓ |
| Playlists | ✓ | ✓ | ✓ | ✓ |
| Favourites and ratings | ✓ | ✓ | ✓ | ✓ |
| Lyrics, synchronised | ✓ | ✓ | ✓ | ✓ |
| Podcasts | ✓ | – | – | ✓ |
| Internet radio | – | ✓ | – | ✓ |
| Shares | ✓ | ✓ | – | ✓ |
| Bookmarks | ✓ | – | ✓ | ✓ |
| Gapless playback | ✓ | ~ | ✓ | ✓ |
| ReplayGain | ✓ | ~ | ✓ | ✓ |
| Crossfade | ✓ | ✓ | ✓ | ✓ |
| Equalizer | ✓ | ~ | ✓ | ✓ |
| Playback speed, sleep timer | ✓ | ~ | – | ✓ |
| Queue saved on the server | ✓ | ✓ | ✓ | ✓ |
| Scrobbling, also later when offline | ✓ | ~ | ✓ | ✓ |
| Media keys, lock screen | ✓ | ✓ | ✓ | ✓ |
| Songs kept offline | ✓ | – | ✓ | ✓ |
| Music in your own folders | ✓ | ✗ | ✓ | ✓ |
| Tag editor, MusicBrainz | ✓ | ✗ | – | ✓ |
| Visualizer (MilkDrop presets) | ✓ | ✓ | ✗ | ✓ |
| Visualizer as live wallpaper | ✓ | ✗ | ✗ | ~ |
| TV, Android Auto, widget | ✓ | ✗ | ✗ | ✗ |
| Phone as a remote for the TV | ✓ | – | – | – |
| Looks for updates | ✓ | ✗ | – | ✓ |
| English and German | ✓ | ✓ | ✓ | ✓ |

✓ there · ~ partly · – not yet · ✗ does not fit the platform. Every feature, and what "partly"
means, is in [docs/features.md](docs/features.md).

## Privacy

infrasonic talks to your server and to nothing else, with these exceptions, each when you ask
for it:

- **GitHub**, to look for a new version (the Android app's GitHub build, if you agree at its
  first start; the desktop player when you press the button) and to download the visualizer's
  full preset collection (Android, desktop).
- **MusicBrainz and the Cover Art Archive**, when you look up an album in the tag editor.

Scrobbles go to your server, which may pass them on to Last.fm or ListenBrainz. The TV and the
phone talk to each other only in your local network, and the phone only in Wi-Fi networks it
knows: pairing adds the one you are in if it has a password, any other asks first (Settings ›
Devices). To know a
Wi-Fi again Android gives the app its name only with the location permission, which the app
asks for with an explanation and uses for nothing else. There is no telemetry and no crash
reporting: an error report is a file that you send yourself, if you want.

## Problems and error reports

Every player can save an error report for the developer: Settings › Troubleshooting (in the
terminal player `F9`, then `e`). It holds the build, the system, the settings that matter and the
recent log. Please attach it to a [bug report](https://github.com/FionaPreroll/infrasonic/issues/new?template=bug_report.yml).
If you would rather not show the names of your files and folders, switch on "Anonymize file
names" there first (`n` in the terminal player): each path in the report becomes `<path 1>.mp3`.
Where the logs are is in [docs/CONFIG.md](docs/CONFIG.md#logs-and-error-reports).

On a TV without a save dialog, the app writes the report to its own folder; from a computer:

```sh
adb shell am start -n io.github.fionapreroll.infrasonic/io.github.fionapreroll.infrasonic.data.ErrorReportActivity
adb pull /sdcard/Android/data/io.github.fionapreroll.infrasonic/files/error-report.txt
```

Security problems: please report them privately, see [SECURITY.md](SECURITY.md).

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) says how changes get in and what they must meet. The developer
documentation is in [docs/](docs/README.md): architecture, building, testing, CI and releases.
What changed is in [CHANGELOG.md](CHANGELOG.md).

## License

infrasonic is free software under the [GNU General Public License, version 3](LICENSE)
(GPL-3.0-only). It includes:

- the font [Figtree](design/fonts/Figtree-OFL.txt), under the SIL Open Font License 1.1;
- [Lactea](https://github.com/FionaPreroll/lactea), the visualizer engine, under MIT or
  Apache-2.0;
- [opus-decoder](vendor/opus-decoder) 0.1.1 with two fixes, under MIT or Apache-2.0;
- 24 MilkDrop presets from the "Cream of the Crop" collection by ISOSCELES, as distributed by
  [projectM](https://github.com/projectM-visualizer/presets-cream-of-the-crop); most presets were
  released without a licence, and projectM treats them as public domain.

The test music in `testdata/` is generated and dedicated to the public domain (CC0-1.0). Every
dependency's licence is checked against GPL-3.0-only with `cargo deny`.

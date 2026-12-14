# Distribution

Where the players are published besides the GitHub releases, and the recipes for it. The recipes
live in the repository; the stores build from a release tag, so each step below waits for one
([ci.md](ci.md#releases)).

| Store | Player | Recipe | Built from |
|---|---|---|---|
| F-Droid | Android app | `android/fdroid/io.github.fionapreroll.infrasonic.yml` | tag `android-vX.Y.Z`; F-Droid ships the APK signed by us when its own build matches it |
| Flathub | desktop (Linux) | `packaging/flatpak/io.github.fionapreroll.infrasonic.desktop.yml`, with `crates/desktop/packaging/io.github.fionapreroll.infrasonic.desktop.metainfo.xml` | tag `vX.Y.Z`, without network |
| Homebrew | terminal (macOS, Linux) | `packaging/homebrew/Formula/infrasonic.rb` | tag `vX.Y.Z`, built from source |
| Homebrew | desktop (macOS) | `packaging/homebrew/Casks/infrasonic-desktop.rb` | the rolling release `desktop-latest` |

On Linux the desktop player goes through Flathub, not Homebrew: Homebrew's own libraries do not
reach the system's Wayland, X11 and GPU drivers, which the window and the visualizer load at run
time.

## Checking the recipes

```sh
# F-Droid (fdroidserver from pip; the categories are those of fdroiddata's config/categories.yml)
mkdir -p /tmp/fd/metadata /tmp/fd/config && cd /tmp/fd
cp ~/infrasonic/android/fdroid/io.github.fionapreroll.infrasonic.yml metadata/
printf 'Local Media Player: {}\nMultimedia: {}\nOnline Media Player: {}\n' > config/categories.yml
fdroid lint io.github.fionapreroll.infrasonic && fdroid rewritemeta io.github.fionapreroll.infrasonic

# Flatpak
appstreamcli validate --pedantic crates/desktop/packaging/io.github.fionapreroll.infrasonic.desktop.metainfo.xml
desktop-file-validate crates/desktop/packaging/infrasonic.desktop
flatpak-builder --user --install --force-clean build-dir packaging/flatpak/io.github.fionapreroll.infrasonic.desktop.yml

# Homebrew
brew style packaging/homebrew/Formula/infrasonic.rb packaging/homebrew/Casks/infrasonic-desktop.rb
```

`rewritemeta` must change nothing but the comments.

## Publishing

Once per store; afterwards the stores follow new tags themselves, except where noted.

**F-Droid.** After the tag `android-vX.Y.Z`: set `versionName`, `versionCode`, `commit`,
`CurrentVersion` and `CurrentVersionCode` in the recipe, then open a merge request to
[fdroiddata](https://gitlab.com/fdroid/fdroiddata) that adds it as
`metadata/io.github.fionapreroll.infrasonic.yml`, with the screenshots in
`fastlane/metadata/android/*/images/phoneScreenshots`. `AutoUpdateMode` makes F-Droid pick up
later `android-v*` tags. The reviewers may ask about JNA: its aar from Maven Central carries a
prebuilt `libjnidispatch.so`.

**Flathub.** After the tag `vX.Y.Z`: add a `<release>` to the metainfo, set `tag` (and `commit`)
in the manifest, and write the crates' sources next to it with
[flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo):

```sh
python3 flatpak-cargo-generator.py Cargo.lock -o packaging/flatpak/cargo-sources.json
```

Then follow [Flathub's submission](https://docs.flathub.org/docs/for-app-authors/submission):
a pull request to `flathub/flathub` on the branch `new-pr` with the manifest and
`cargo-sources.json`. Flathub makes the repository `flathub/io.github.fionapreroll.infrasonic.desktop`;
each release is a pull request there with the new tag and `cargo-sources.json`. The screenshot in
the metainfo is the one the README screenshots publish on GitHub Pages.

**Homebrew.** Make the repository `FionaPreroll/homebrew-infrasonic` with `Formula/` and `Casks/`
from `packaging/homebrew`. After the tag `vX.Y.Z`: set `url` and `sha256` in the formula
(`curl -L <url> | shasum -a 256`). Then:

```sh
brew install fionapreroll/infrasonic/infrasonic          # terminal
brew install --cask fionapreroll/infrasonic/infrasonic-desktop
brew upgrade --greedy infrasonic-desktop                 # the cask follows desktop-latest
```

The cask clears the quarantine flag after installing, as the README asks for by hand, because the
app is signed ad hoc and not notarised. homebrew-core and homebrew-cask themselves want a
notarised app and a project with some reach; until then the tap is the way.

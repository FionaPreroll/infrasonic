#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# A Debian package of a release build into dist/: `infrasonic` (the desktop player, with its menu entry and icon) or
# `infrasonic-tui` (the terminal player). Built on Ubuntu 24.04, it installs on Debian 13 and Ubuntu 24.04 and
# newer. dpkg-shlibdeps finds the libraries the program links; the desktop player loads the window's and the GPU's
# at run time, which its Depends name by hand. TARGET is the build's --target, if any.
#
#   scripts/deb-package.sh infrasonic x86_64-unknown-linux-gnu
set -euo pipefail

package=$1
root=$(cd "$(dirname "$0")/.." && pwd)
release="${CARGO_TARGET_DIR:-$root/target}/${2:+$2/}release"
# 1.0.0-rc1 becomes 1.0.0~rc1, which Debian sorts before 1.0.0.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1 | tr - '~')
arch=$(dpkg --print-architecture)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
dir="$work/$package"
mkdir -p "$dir/DEBIAN" "$dir/usr/bin" "$dir/usr/share/doc/$package" "$root/dist"
install -m755 "$release/$package" "$dir/usr/bin/$package"

case "$package" in
  infrasonic)
    summary="Music player for Subsonic servers and local music folders"
    text="A native window that plays from Subsonic and OpenSubsonic servers and from the music in
 folders on this computer, with a MilkDrop visualizer on the GPU."
    # Loaded at run time: the window's libraries for Wayland and X11 (winit), Vulkan and EGL (wgpu), the fonts
    # (fontique) and D-Bus for the keyring. The GPU's driver is the system's.
    extra="libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1,
 libxi6, libvulkan1, libegl1, libfontconfig1, libdbus-1-3"
    recommends="mesa-vulkan-drivers | vulkan-icd"
    install -Dm644 "$root/crates/desktop/packaging/infrasonic.desktop" "$dir/usr/share/applications/infrasonic.desktop"
    install -Dm644 "$root/crates/web/www/icon-512.png" "$dir/usr/share/icons/hicolor/512x512/apps/infrasonic.png"
    ;;
  infrasonic-tui)
    summary="Terminal music player for Subsonic servers and local music folders"
    text="Plays from Subsonic and OpenSubsonic servers and from local music folders in a terminal;
 the successor of STMPS."
    extra=""
    recommends=""
    ;;
  *)
    echo "no Debian package $package" >&2
    exit 1
    ;;
esac

cat > "$dir/usr/share/doc/$package/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: infrasonic
Source: https://github.com/FionaPreroll/infrasonic

Files: *
Copyright: Fiona Preroll
License: GPL-3.0-only
 On Debian systems, the complete text of the GNU General Public License version 3 can be found in
 /usr/share/common-licenses/GPL-3.
EOF
if [ "$package" = infrasonic ]; then
  cat >> "$dir/usr/share/doc/$package/copyright" <<EOF

Files: Figtree (the font built into the program)
Copyright: The Figtree Project Authors
License: OFL-1.1
$(sed 's/^$/./; s/^/ /' "$root/design/fonts/Figtree-OFL.txt")
EOF
fi

# dpkg-shlibdeps wants a debian/control beside it.
mkdir -p "$work/debian"
printf 'Source: infrasonic\n\nPackage: %s\nArchitecture: any\n' "$package" > "$work/debian/control"
shlibs=$(cd "$work" && dpkg-shlibdeps -O "$dir/usr/bin/$package" | sed -n 's/^shlibs:Depends=//p')

cat > "$dir/DEBIAN/control" <<EOF
Package: $package
Version: $version
Architecture: $arch
Maintainer: Fiona Preroll <249721561+FionaPreroll@users.noreply.github.com>
Installed-Size: $(du -sk --exclude=DEBIAN "$dir" | cut -f1)
Depends: ${shlibs}${extra:+, $extra}${recommends:+
Recommends: $recommends}
Section: sound
Priority: optional
Homepage: https://github.com/FionaPreroll/infrasonic
Description: $summary
 $text
EOF
dpkg-deb --root-owner-group --build "$dir" "$root/dist/${package}_${version}_${arch}.deb"

#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Install what the Android app build needs: Google's SDK command-line tools when the SDK has none
# (on Linux, such as a cloud session; GitHub's runners have them), the SDK platform and build
# tools, the pinned NDK, the Rust Android targets and cargo-ndk. Needs a JDK and dl.google.com.
#
# The SDK is where the build looks for it: ANDROID_HOME, else sdk.dir in android/local.properties
# (Android Studio writes it), else ~/android-sdk; then `export ANDROID_HOME=~/android-sdk`.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -z "${ANDROID_HOME:-}" ] && [ -f android/local.properties ]; then
  ANDROID_HOME=$(sed -n 's/^sdk\.dir=//p' android/local.properties)
fi
export ANDROID_HOME=${ANDROID_HOME:-$HOME/android-sdk}
echo "Android SDK in $ANDROID_HOME"

# Google lists only a SHA-1 for the command-line tools; this SHA-256 is of the same file.
tools=commandlinetools-linux-17093898_latest.zip
tools_sha256=c71a5ad028f8cd0ed744b0876beb0007f93d082a7ba3e215685bb2b6420da9d3
latest="$ANDROID_HOME/cmdline-tools/latest"
if ! compgen -G "$ANDROID_HOME/cmdline-tools/*/bin/sdkmanager" >/dev/null; then
  if [ "$(uname -s)" != Linux ]; then
    echo "No SDK command-line tools in $ANDROID_HOME: install them with Android Studio's SDK Manager." >&2
    exit 1
  fi
  # Unpacked next to its place and renamed, so that an interrupted run leaves nothing half-done
  # under latest; a latest without sdkmanager is such a leftover.
  rm -rf "$latest" "$ANDROID_HOME/cmdline-tools/.unpack"
  mkdir -p "$ANDROID_HOME/cmdline-tools/.unpack"
  curl -fsSL --retry 3 -o "$ANDROID_HOME/cmdline-tools/.unpack/$tools" "https://dl.google.com/android/repository/$tools"
  (cd "$ANDROID_HOME/cmdline-tools/.unpack" && echo "$tools_sha256  $tools" | sha256sum -c --quiet && unzip -q "$tools")
  mv "$ANDROID_HOME/cmdline-tools/.unpack/cmdline-tools" "$latest"
  rm -rf "$ANDROID_HOME/cmdline-tools/.unpack"
fi

ndk=$(sed -n 's/^val ndkVersionPinned = "\(.*\)"/\1/p' android/app/build.gradle.kts)
sdkmanager=$(ls "$ANDROID_HOME"/cmdline-tools/*/bin/sdkmanager | sort -V | tail -1)
yes | "$sdkmanager" --licenses >/dev/null || true
"$sdkmanager" --install "platforms;android-37.2" "build-tools;37.0.0" "ndk;$ndk" "platform-tools" >/dev/null
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
command -v cargo-ndk >/dev/null || cargo install cargo-ndk --version 4.1.2 --locked

#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Install what the Android app build needs: Google's SDK command-line tools when ANDROID_HOME has
# none (a fresh machine or a cloud session; GitHub's runners have them), the SDK platform and build
# tools, the pinned NDK, the Rust Android targets and cargo-ndk. Needs a JDK and dl.google.com.
#
#   scripts/android-sdk.sh                      into $ANDROID_HOME, without it into ~/android-sdk
#   export ANDROID_HOME=~/android-sdk           so that Gradle finds it
set -euo pipefail
cd "$(dirname "$0")/.."
export ANDROID_HOME=${ANDROID_HOME:-$HOME/android-sdk}

# Google lists only a SHA-1 for the command-line tools; this SHA-256 is of the same file.
tools=commandlinetools-linux-17093898_latest.zip
tools_sha256=c71a5ad028f8cd0ed744b0876beb0007f93d082a7ba3e215685bb2b6420da9d3
if ! compgen -G "$ANDROID_HOME/cmdline-tools/*/bin/sdkmanager" >/dev/null; then
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL --retry 3 -o "$tmp/$tools" "https://dl.google.com/android/repository/$tools"
  echo "$tools_sha256  $tmp/$tools" | sha256sum -c --quiet
  unzip -q "$tmp/$tools" -d "$tmp"
  mkdir -p "$ANDROID_HOME/cmdline-tools"
  mv "$tmp/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"
fi

ndk=$(sed -n 's/^val ndkVersionPinned = "\(.*\)"/\1/p' android/app/build.gradle.kts)
sdkmanager=$(ls "$ANDROID_HOME"/cmdline-tools/*/bin/sdkmanager | sort -V | tail -1)
yes | "$sdkmanager" --licenses >/dev/null || true
"$sdkmanager" --install "platforms;android-37.2" "build-tools;37.0.0" "ndk;$ndk" "platform-tools" >/dev/null
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
command -v cargo-ndk >/dev/null || cargo install cargo-ndk --version 4.1.2 --locked
echo "Android SDK in $ANDROID_HOME"

# SPDX-License-Identifier: GPL-3.0-only
# The desktop player for macOS, from the rolling release desktop-latest. Goes into the tap
# FionaPreroll/homebrew-infrasonic (docs/distribution.md). desktop-latest has no version of its own, so the
# cask follows it (:latest); `brew upgrade --greedy infrasonic-desktop` fetches the newest build.
cask "infrasonic-desktop" do
  version :latest
  sha256 :no_check

  url "https://github.com/FionaPreroll/infrasonic/releases/download/desktop-latest/infrasonic-desktop-macos-arm64.zip"
  name "infrasonic"
  desc "Music player for Subsonic servers and local music folders"
  homepage "https://github.com/FionaPreroll/infrasonic"

  depends_on arch: :arm64
  depends_on macos: ">= :big_sur"

  app "infrasonic.app"

  # The app is signed ad hoc, not notarised; this is the step the README asks for after unzipping.
  postflight do
    system_command "/usr/bin/xattr",
                   args: ["-dr", "com.apple.quarantine", "#{appdir}/infrasonic.app"]
  end

  # No zap: the settings, the cache and the offline songs in ~/.config, ~/.cache and ~/.local/share/infrasonic
  # belong to the terminal player too.
end

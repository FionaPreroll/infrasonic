# SPDX-License-Identifier: GPL-3.0-only
# The desktop player for macOS, from the packages of a release tag. Goes into the tap
# FionaPreroll/homebrew-infrasonic (docs/distribution.md); `brew install infrasonic` takes it, the terminal player
# is the formula infrasonic-tui.
cask "infrasonic" do
  arch arm: "arm64", intel: "x86_64"

  version "1.0.0-rc1"
  sha256 arm:   "0000000000000000000000000000000000000000000000000000000000000000",
         intel: "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/FionaPreroll/infrasonic/releases/download/v#{version}/infrasonic-v#{version}-macos-#{arch}.zip"
  name "infrasonic"
  desc "Music player for Subsonic servers and local music folders"
  homepage "https://github.com/FionaPreroll/infrasonic"

  livecheck do
    url :url
    regex(/^v?(\d+(?:\.\d+)+(?:-rc\d+)?)$/i)
  end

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

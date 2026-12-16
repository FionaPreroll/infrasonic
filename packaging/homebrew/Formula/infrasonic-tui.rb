# SPDX-License-Identifier: GPL-3.0-only
# The terminal player, built from the source of a release tag. Goes into the tap
# FionaPreroll/homebrew-infrasonic (docs/distribution.md).
class InfrasonicTui < Formula
  desc "Terminal music player for Subsonic servers and local music folders"
  homepage "https://github.com/FionaPreroll/infrasonic"
  url "https://github.com/FionaPreroll/infrasonic/archive/refs/tags/v1.0.0-rc1.tar.gz"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"
  license "GPL-3.0-only"
  head "https://github.com/FionaPreroll/infrasonic.git", branch: "main"

  livecheck do
    url :stable
    regex(/^v?(\d+(?:\.\d+)+(?:-rc\d+)?)$/i)
  end

  depends_on "pkgconf" => :build
  depends_on "rust" => :build

  on_linux do
    depends_on "alsa-lib"
  end

  def install
    system "cargo", "install", *std_cargo_args(path: "crates/tui")
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/infrasonic-tui --version")
  end
end

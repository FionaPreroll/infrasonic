The newest build of the infrasonic desktop player, from commit @COMMIT@. It plays from Subsonic servers and the music in folders on your computer (Settings › Local music). This release is replaced whenever the player changes on `main`.

**Linux** (`infrasonic-desktop-linux-x86_64.tar.gz`): unpack and start `infrasonic-desktop`. It needs ALSA and a Vulkan or OpenGL driver. For the menu, copy `infrasonic.desktop` to `~/.local/share/applications/`, `infrasonic.png` to `~/.local/share/icons/` and the program to a folder in `PATH`.

**macOS** (`infrasonic-desktop-macos-arm64.zip`, Apple silicon, macOS 11 or newer): unzip and move `infrasonic.app` to Applications. The app is not notarised: run `xattr -dr com.apple.quarantine /Applications/infrasonic.app` once, or open it, choose Done, then allow it in System Settings › Privacy & Security › Open Anyway. When it asks for the password it keeps in your keychain, enter your login password and choose Always Allow; it asks again after an update.

**Windows** (`infrasonic-desktop-windows-x86_64.zip`): unzip and start `infrasonic-desktop.exe`. The program is not signed: SmartScreen asks once (More info › Run anyway).

Settings are kept in the same `config.toml` as the terminal player's. More in the [README](https://github.com/FionaPreroll/infrasonic#readme).

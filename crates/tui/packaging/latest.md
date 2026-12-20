The newest build of the infrasonic terminal player, from commit @COMMIT@. This release is replaced whenever the player changes on `main`.

**Linux** (`infrasonic-terminal-linux-x86_64.tar.gz`): unpack and copy `infrasonic-tui` to a folder in `PATH`, such as `~/.local/bin`. It needs ALSA and D-Bus (`libasound2` and `libdbus-1-3` on Debian and Ubuntu).

**macOS** (`infrasonic-terminal-macos-arm64.tar.gz` for Apple silicon, `infrasonic-terminal-macos-x86_64.tar.gz` for Intel): unpack, copy `infrasonic-tui` to a folder in `PATH` and run `xattr -d com.apple.quarantine infrasonic-tui` there once; the program is not notarised. When it asks for the password it keeps in your keychain, enter your login password and choose Always Allow; it asks again after an update.

**Windows** (`infrasonic-terminal-windows-x86_64.zip`): unzip and start `infrasonic-tui.exe` in Windows Terminal. The program is not signed: SmartScreen asks once (More info › Run anyway).

The first start asks for your server. More in the [README](https://github.com/FionaPreroll/infrasonic#readme).

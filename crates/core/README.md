# infrasonic-core

Application logic shared by the infrasonic players: configuration and server profiles, the settings
every player shares, streaming from Subsonic into the engine, the local library, a catalogue that
finds an item wherever it is, scrobbling, lyrics and play queue synchronisation. It ties
[infrasonic-subsonic](https://crates.io/crates/infrasonic-subsonic),
[infrasonic-engine](https://crates.io/crates/infrasonic-engine) and
[infrasonic-library](https://crates.io/crates/infrasonic-library) together.

With the default feature `keyring`, passwords are kept in the system's keyring. On WebAssembly
only the settings, the lyrics, the scrobbling rules, the conversions between songs and tracks and
the diagnostics are built.

Part of [infrasonic](https://github.com/FionaPreroll/infrasonic), a music player for Subsonic
servers and local music on Android, the web, the desktop and the terminal. The API follows what
the players need and may change between minor versions.

Licensed under [GPL-3.0-only](LICENSE).

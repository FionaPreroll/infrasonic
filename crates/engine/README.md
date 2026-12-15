# infrasonic-engine

The playback engine of infrasonic. It owns the play queue and turns tracks into sound:

1. a `SourceProvider` supplied by the application opens a byte stream for a track,
2. `decode::TrackDecoder` demuxes and decodes it ([Symphonia](https://docs.rs/symphonia), plus
   a pure Rust Opus decoder),
3. `convert` maps channels and resamples to the device format,
4. an `output::OutputFactory` plays the samples ([cpal](https://docs.rs/cpal) with the feature
   `cpal-output`, or a null output for tests).

The next track is opened while the current one plays and written into the same output buffer, so
transitions are gapless as far as the codecs allow. ReplayGain, an equalizer, tempo and crossfade
are applied on the way. The engine knows nothing about Subsonic, credentials or async runtimes:
frontends talk to it through `Command`s and observe it through `Event`s and `Snapshot`s. It
builds for WebAssembly and Android too.

Part of [infrasonic](https://github.com/FionaPreroll/infrasonic), a music player for Subsonic
servers and local music on Android, the web, the desktop and the terminal. The API follows what
the players need and may change between minor versions.

Licensed under [GPL-3.0-only](LICENSE).

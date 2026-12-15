# infrasonic-library

The local music library of infrasonic: music files on the device, shown like a music player shows
them.

- `index`: the songs found in the library folders, kept in a database file
  ([redb](https://docs.rs/redb)). A scan reads only files that are new or changed. The platform
  lists and opens the files, so the crate knows nothing of Android's document trees.
- `tags`: reading the tags with [lofty](https://docs.rs/lofty), with limits on size.
- `infer`: values for missing tags from the path of a file.
- `group`: artists, albums, songs and folders, with compilations and poor tags handled.
- `text`: cleaning, comparing and sorting names.
- `edit`: changing the tags of a song, safely; `pattern`: tags from file names.

Part of [infrasonic](https://github.com/FionaPreroll/infrasonic), a music player for Subsonic
servers and local music on Android, the web, the desktop and the terminal. The API follows what
the players need and may change between minor versions.

Licensed under [GPL-3.0-only](LICENSE).

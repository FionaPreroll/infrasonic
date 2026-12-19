# Security

## Reporting a vulnerability

Please report security problems privately, through
[Report a vulnerability](https://github.com/FionaPreroll/infrasonic/security/advisories/new) on
GitHub, not in a public issue. Say which player and build you use (Settings › About) and how to
reproduce it.

Fixes go into the rolling builds (`android-latest`, `desktop-latest`, `terminal-latest`, the web
player on GitHub Pages and `:snapshot`) as soon as they are on `main`.

## What infrasonic protects, and how

- **Passwords.** The players keep a password in the system keyring, a password command or an
  environment variable; in `config.toml` only if you put it there, and the file is readable only
  by you. The web player keeps an API key or a salted token, not the password, except for the
  legacy login of old servers. The token login never sends the password itself. The web player
  runs only scripts of its own (Content Security Policy) and does not start inside another page.
- **Connections.** HTTPS is checked against the system's certificate authorities. A self-signed
  server is trusted only by the SHA-256 fingerprint of its own certificate. The desktop, terminal
  and Android players follow a server's redirects only on the same address (or from `http` to
  `https` on the same host), so the credentials never go to another host or back to `http`.
  The web player cannot promise this: the browser follows redirects itself.
- **Input from outside.** Server responses, audio files, tags, playlists, lyrics, configuration
  and streams are read with limits for size and count, and fuzzed nightly. Nothing from outside
  may bring a player down.
- **Visualizer presets** are code from many authors. Lactea bounds what one may do (nesting,
  loops and memory of expressions, shader loops, image sizes); the full collection is checked
  against the SHA-256 of its release before it is used.
- **Phone and TV.** The remote protocol runs over TLS 1.3 with the TV's own key, pinned by the
  phone at pairing; pairing uses a six-digit code with SPAKE2, so a listener gets one guess per
  code. The TV keeps only a hash of each phone's token. A server handed to the TV is taken
  without asking only from the phone that handed that profile first, or as the very first server
  of a TV that never had one; otherwise the TV asks. The phone's relay for TVs listens only once
  the phone handed it to a paired TV over their authenticated connection, only on the phone's
  address in that network, takes TLS only from that TV (for IPv6 from its network; a token is
  needed all the same) and closes when the phone leaves the network. The phone looks for TVs,
  connects to them and opens the relay only in Wi-Fi networks the user knows (pairing adds the
  one it happens in) or allowed after a question. A pairing the user starts, also from a TV's QR
  code, is that question answered: it allows the network the TV is reached through, and takes
  that back if it fails. In any other network, and on mobile data, it
  sends nothing to TVs and listens for nothing. The Rust library refuses pairing, connections
  and the relay itself there, whoever asks. A Wi-Fi is known by its name, which Android gives
  only with the location permission; without it every Wi-Fi asks. Only a Wi-Fi with a password
  (not one with OWE, "enhanced open", which lets anyone in) is known for good: anyone can open one of the same name, so an open one is allowed only until
  the phone leaves it, also after pairing there. What a TV was allowed (the relay, the music on
  the phone) is kept with the TV and forgotten with it. A TV gets the relay or the
  music on the phone only after a tap on the phone, the first time for each TV. A pairing link
  from a QR code is taken only with an address of a home network. The TV answers only devices
  of the home network, gives one device only two of its places for connections that have not
  said who they are, makes the oldest of them leave when all are taken, and lets pairings take
  turns, so a stranger in the WLAN cannot keep a paired phone out. Pairing it can still hinder
  (with addresses of its own, or wrong codes, which close pairing to guard the code). The TV
  announces its name and key id only while pairing is open, otherwise a tag that changes every
  hour: a device that only listens cannot tell which TV it is, but one that opens TLS to it
  learns its key and can recognize the tag. Every announcement also carries the protocol
  versions the TV speaks (`v=1-2`), which tells a listener which app runs, not which TV.
  Details in `crates/remote/src/lib.rs`.
- **Updates.** The Android app installs an update only if its size and SHA-256 match the
  release's `version.json`, and Android only if it is signed with the same key. Release builds
  carry build provenance (`gh attestation verify FILE --repo FionaPreroll/infrasonic`).
- **Builds.** Actions are pinned to commits, base images to digests, Rust dependencies by
  `Cargo.lock` and checked by `cargo deny`, Android dependencies by their SHA-256. The signing
  key is seen only by the job that signs, which runs nothing from the repository.

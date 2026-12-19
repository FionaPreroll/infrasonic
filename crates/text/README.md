# infrasonic-text

Text that comes from outside (a server's names and error messages, the tags of a file, the name
of another device) made safe to show: without control characters, which a terminal takes as
commands, and without the marks that turn the direction of the text after them, which can make a
name read as another.

```rust
assert_eq!(infrasonic_text::line("a\u{1b}[2J\u{202e}b", 100), "a[2Jb");
assert_eq!(infrasonic_text::lines("one\r\ntwo", 100), "one\ntwo");
```

Part of [infrasonic](https://github.com/FionaPreroll/infrasonic), a music player for Subsonic
servers and local music on Android, the web, the desktop and the terminal. The API follows what
the players need and may change between minor versions.

Licensed under [GPL-3.0-only](LICENSE).

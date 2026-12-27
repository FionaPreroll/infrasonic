# Configuration

The terminal player and the desktop player keep their servers and settings in one file,
`config.toml`. Both write it when you change something in their Settings, so you rarely need to
edit it by hand; this page says what it may hold. The web player keeps its settings in the
browser and the Android app in the app; neither reads this file (the container of the web player
takes [two variables](#web-player-container)).

| System | File |
|---|---|
| Linux, macOS | `~/.config/infrasonic/config.toml` (or `$XDG_CONFIG_HOME/infrasonic/config.toml`) |
| Windows | `%APPDATA%\infrasonic\config.toml` |

The Android app writes such a file with its servers, settings and equalizer (Settings ›
Troubleshooting › Export for desktop and terminal), to move to the other players: put it where the
table says. Passwords and API keys only go in when you ask for them; a server with token login
has no password in the app, so the players ask for it.

`--config FILE` (or `INFRASONIC_CONFIG`) uses another file. A missing file is the same as an
empty one: every setting takes its default. On Linux and macOS the file is readable only by you,
as it may hold a password. Values out of range are brought into range when the file is read. An
unknown key in the shared sections (`[playback]`, `[offline]`, `[appearance]`, `[visualizer]`,
`[troubleshooting]`) is left out, as a newer version may have written it; anywhere else it is an
error, so a typo does not go unnoticed.

A short example:

```toml
default_profile = "home"

[profiles.home]
url = "https://music.example.org"
username = "me"
password_command = "pass show music.example.org"

[playback]
replay_gain = "album"
crossfade_secs = 0.0

[local]
folders = ["/home/me/Music"]
```

## Servers: `[profiles.NAME]`

One table per server, named as you like. `default_profile` names the one to start with;
without it, the only profile is taken. `infrasonic-tui --add-profile` (or Settings › Servers) adds
one; `--profile NAME` (or `INFRASONIC_PROFILE`, or `F2` in the terminal) picks another.

| Key | | Default |
|---|---|---|
| `url` | The server's address, with `/path` if it is served under one. Redirects are followed only on the same address or from `http` to `https`, so a server that moved to another host needs its new address here. | – |
| `username` | Your user name on the server. | – |
| `auth` | `"token"` (a salted token, the usual way), `"plain"` (the password itself, for old servers; STMPS's `plaintext = true`) or `"apikey"` (OpenSubsonic API key). | `"token"` |
| `api_key` | The API key, with `auth = "apikey"`. `INFRASONIC_API_KEY` works too. | – |
| `password_command` | A command whose first line of output is the password, such as `pass show music` or `security find-generic-password -w -s music`. | – |
| `password` | The password in plain text. Better use one of the others. | – |
| `certificate` | The SHA-256 fingerprint of the server's own certificate (self-signed or from a CA of your own), trusted instead of a certificate authority. Hex digits, colons allowed, as `openssl x509 -noout -fingerprint -sha256 -in cert.pem` prints it. | – |

The password is looked for in this order: `password_command`, the variable
`INFRASONIC_PASSWORD`, the system keyring (`infrasonic-tui --store-password NAME` puts it there; the
desktop player does when you add a server), `password`. On macOS the keychain asks once whether
infrasonic may read it: enter your login password and choose Always Allow. The builds from
`desktop-latest` and `terminal-latest` are signed ad hoc, so macOS asks again after an update.

The command line takes no server, user or password, unlike STMPS's
`stmps https://user:password@host`: they would end up in the shell history and in the process
list, where other users of the computer can read them. An STMPS `stmp.toml` is imported on the
first start, or with `infrasonic-tui --import-stmps [FILE]`, as a profile named `stmps`.

## Playback: `[playback]`

Shared by every player (Settings › Playback).

| Key | | Default | Range |
|---|---|---|---|
| `volume` | Volume in percent. | `80` | 0–100 |
| `max_bit_rate` | Highest bit rate the server streams, in kbit/s; `0` streams the original files. | `0` | 0–3000 |
| `mobile_bit_rate` | The same on a mobile network; unset takes `max_bit_rate`. Android only. | unset | 0–3000 |
| `format` | What the server transcodes to when a bit rate applies, such as `"opus"` or `"mp3"`; empty lets the server choose. | `""` | |
| `replay_gain` | `"off"`, `"track"`, `"album"` or `"auto"` (album gain while an album plays in order, track gain otherwise). | `"auto"` | |
| `replay_gain_preamp` | Added to the ReplayGain value, in dB. | `0.0` | −15–15 |
| `replay_gain_fallback` | Gain for songs without ReplayGain values, in dB. | `0.0` | −15–15 |
| `prevent_clipping` | Lower the gain where it would clip. | `true` | |
| `crossfade_secs` | Seconds songs fade into each other; `0` plays gaplessly. | `0.0` | 0–12 |
| `speed_music` | Speed of music. | `1.0` | 0.5–3 |
| `speed_spoken` | Speed of podcasts and audio books. | `1.0` | 0.5–3 |
| `resume_after_minutes` | Tracks at least this long start where you left them; `0` turns it off. | `15` | 0–600 |
| `scrobble` | Report played songs to the server (sent later when it is away). | `true` | |
| `sync_queue` | Restore the queue saved on the server, and save it while playing. | `true` | |
| `preload_songs` | Songs after the playing one that are downloaded in advance. | `2` | 0–10 |
| `pause_for_others` | Pause while another app plays. Android only. | `true` | |
| `device` | The output device by name (`infrasonic-tui --list-devices`); unset for the system's. | unset | |
| `seek_step` | Seconds a seek key jumps. | `10` | 1–600 |
| `random_songs` | Songs that "random songs" adds. | `50` | 1–500 |

## Offline and storage: `[offline]`

| Key | | Default | Range |
|---|---|---|---|
| `offline_mode` | Play only what is kept offline and the local music, even with a connection. `--offline` does the same for one start. | `false` | |
| `auto_favorites` | Keep your favourite songs offline, and let them go when you unstar them. | `false` | |
| `wifi_only` | Download only over Wi-Fi. Android only. | `true` | |
| `download_bit_rate` | Bit rate of songs kept offline, in kbit/s; unset keeps them as they stream. | unset | 0–3000 |
| `cache_mb` | Size of the song cache in MiB; `0` turns it off. Songs kept offline do not count and are never removed. | `2048` | 0–1048576 |

## Appearance: `[appearance]`

| Key | | Default |
|---|---|---|
| `theme` | `"system"`, `"light"`, `"dark"` or `"black"`. | `"system"` |
| `language` | `"en"`, `"de"` or `"auto"` (from the system). | `"auto"` |
| `dynamic_color` | Colours from the wallpaper. Android only. | `false` |
| `columns` | The columns lists of songs show besides number, title and length: `album = [...]` on the album page, `songs = [...]` in the other lists. Each of `"artist"`, `"album"`, `"year"`, `"genre"`, `"format"`, `"bit_rate"`, `"sample_rate"`, `"plays"`, `"size"`, `"added"`. Desktop only. Left out of the file while none are chosen. | none |
| `navigation` | The sections and album lists in your order, each shown or not (Settings › Appearance), and with `albums_folded = true` the album lists folded away below Albums in the sidebar. Left out of the file while it is the default. | every one, shown |

## Terminal player only: `[ui]`

| Key | | Default |
|---|---|---|
| `cover_art` | Show covers (Kitty, iTerm2 and Sixel graphics, half blocks elsewhere). | `true` |
| `mouse` | Use the mouse. | `true` |
| `theme` | `"default"`, `"light"`, `"mono"`, `"infrasonic"`, `"infrasonic-light"` (the other players' colours, for true-colour terminals) or the name of a file `themes/NAME.toml` next to `config.toml`; unset follows `appearance.theme`. | unset |
| `spinner` | The frames of the loading spinner, as one string. | `"▉▊▋▌▍▎▏▎▍▌▋▊▉"` |

`[ui.colors]` sets single colours on top of the theme: `accent`, `dim`, `error`, `warn`,
`playing`, `header`, `selected_fg` and `selected_bg`, each a colour name (`"red"`), `"#rrggbb"`
or a number 0–255. A theme file holds the same keys.

## Keys: `[keys]` (terminal and desktop player)

```toml
[keys]
"queue.remove" = ["x", "Del"]
"global.toggle_pause" = "Ctrl-t"
```

Each entry is `"context.action"` and one key or a list of keys; it replaces the default keys of
that action. The contexts are `global`, `list`, `browser` (every section but Playlists), `queue`,
`playlists`, `search` and `settings`. The actions are those the command palette (`:`) lists, such
as `toggle_pause`, `star`, `pin`, `open_queue` or `page_6`; `?` shows every key. Keys look like
`x`, `X`, `Ctrl-x`, `Alt-x`, `Enter`, `Space`, `Tab`, `Del`, `PgUp` or `F5`. Conflicting
bindings are written to the log.

The desktop player keeps the keys changed in Settings › Keyboard in the same table, as
`"desktop.<action>"` (the terminal player leaves those alone): `toggle_pause`, `seek_back`,
`seek_forward`, `previous`, `next`, `volume_up`, `volume_down`, `star`, `repeat`, `queue`,
`lyrics`, `equalizer`, `visualizer`, `previous_preset`, `next_preset`, `hold_preset`,
`full_screen`, `bookmark`, `search` and `help`. Its keys take no Ctrl or Alt; `Shift-Left` and
the like work for keys with a name.

## Local music: `[local]`

| Key | | Default |
|---|---|---|
| `folders` | The folders of your music (Settings › Local music). | `[]` |
| `excluded` | Folders inside those that are left out. | `[]` |
| `without_server` | The desktop player plays the local music alone, without a server, though there are profiles. | `false` |

`infrasonic FOLDER…` adds folders to the list.

## Equalizer: `[equalizer]`

The equalizer of the terminal and desktop players (`E` in the terminal). Left out of the file
while it is off and flat.

| Key | | Default |
|---|---|---|
| `on` | Whether it plays. | `false` |
| `preamp_db` | Preamp in dB. | `0.0` |
| `gains_db` | The gains of the ten bands from 31 Hz to 16 kHz, −12 to +12 dB; missing bands are flat. | flat |
| `presets` | Presets of your own: `[[equalizer.presets]]` tables with `name` and `gains_db`. | none |
| `per_device` | Keep an equalizer for each output device, in `[equalizer.devices."NAME"]` tables with the keys above (the system's device is `""`). | `false` |
| `spectrum` | The desktop player draws the spectrum of what plays behind the curve. | `false` |

## Visualizer: `[visualizer]` and `[presets]` (desktop player)

The desktop player keeps Settings › Visualizer in `[visualizer]`, with the keys every player
shares; some only matter on a phone. Left out of the file while every value is its default.

| Key | | Default |
|---|---|---|
| `on_open` | What the player shows when it opens: `"cover"`, `"in_cover"`, `"large"`, `"full"` or `"last"`. | `"last"` |
| `seconds` | Seconds a preset stays; `0` until you change it. | `30` |
| `blend` | Tenths of a second one preset blends into the next. | `25` |
| `new_on_song` | A new preset with every song. | `false` |
| `hd` | The display's full resolution instead of at most 1280 pixels. | `false` |
| `fps` | Frames a second; `0` for as many as each preset runs well at. | `0` |
| `show_fps` | Show the frame rate. | `false` |
| `saver` | 15 frames a second at half the resolution. The desktop player also saves energy by itself while the battery is below 20 %. | `false` |
| `delay_ms` | Milliseconds the picture waits for the sound, for outputs heard late (Bluetooth). | `0` |
| `screen` | The screen full screen opens on, by name; empty for the window's own. | `""` |
| `screen_title` | When full screen shows the song's title: `"never"`, `"sometimes"` (when a song starts) or `"always"`. | `"sometimes"` |
| `rest`, `touch`, `title`, `shade` | How much the full-screen controls show, in percent: after a while, after a touch or move, the title, and the shade behind them. | `0`, `100`, `100`, `40` |
| `timeout` | Seconds until the controls go back to `rest`. | `4` |
| `first_touch_shows` | A click on hidden controls only shows them. | `true` |
| `cover_in_full` | A small cover beside the title in full screen. | `false` |
| `battery` | When full screen shows the laptop's battery: `"never"`, `"sometimes"` (below 20 %) or `"always"`. | `"sometimes"` |
| `over_notch` | macOS: full screen also fills the strip beside the camera notch. | `true` |
| `wallpaper` | macOS: while music plays, the visualizer draws on the desktop, behind the windows and icons. | `false` |
| `wallpaper_screen` | The screen it draws on, by name; empty for the main one. | `""` |
| `wallpaper_fps` | Its frames a second. | `30` |
| `wallpaper_on_battery` | It also draws while the Mac runs on its battery. | `false` |
| `wallpaper_keeps_running` | While it is on, closing the window leaves the player running. | `true` |
| `scope_view` | The oscilloscope: `"wave"`, `"stereo"` or `"xy"`. | `"wave"` |
| `afterglow` | How long its trace glows: `"off"`, `"short"` or `"long"`. | `"short"` |
| `grid`, `bold` | A grid behind the trace; a bold trace. | `false` |
| `scope_scheme`, `fall_scheme` | Colours of the oscilloscope and the waterfall: `"phosphor"`, `"amber"`, `"ice"`, `"fire"`, `"magma"`, `"viridis"`, `"rainbow"`, `"gray"` or `"cover"`. | `"phosphor"`, `"magma"` |
| `fall_seconds` | Seconds the waterfall shows. | `10` |
| `fall_labels` | Frequencies beside the waterfall. | `true` |
| `scenes_in_all` | The oscilloscope and the waterfall come up among all presets. | `true` |
| `collection_updates` | Look for a newer preset collection. | `false` |
| `landscape_full`, `keep_on`, `hide_bars`, `second_screen`, `bluetooth_battery` | Phone only. | |

`[presets]` holds `own`, a list of folders with presets and ZIP archives of presets, read where
they are. `infrasonic --presets DIR` adds a folder for one start.

## Command line

`infrasonic-tui`, the terminal player:

| Option | |
|---|---|
| `-p`, `--profile NAME` | Start with this profile (`INFRASONIC_PROFILE`). |
| `-c`, `--config FILE` | Another configuration file (`INFRASONIC_CONFIG`). |
| `--list` | List the profiles. |
| `--add-profile` | Add a profile, asking for its values. |
| `--store-password NAME` | Put the password of profile `NAME` into the system keyring. |
| `--import-stmps [FILE]` | Import an STMPS `stmp.toml`. |
| `--list-devices` | List the audio output devices, for `playback.device`. |
| `--offline` | Start without the server: what is kept offline and the local music. |
| `--log-file FILE` | Write the log there. |

`infrasonic`, the desktop player: `infrasonic [FILE|FOLDER]… [--config FILE]
[--presets DIR] [--visualizer]`. Music files given play at once, also from outside the local
music (this is how "Open with" starts it); folders given are added to the local music;
`--visualizer` starts with the visualizer open. Where a desktop player with the same
configuration file runs already, it takes the files and folders and the new start ends.

## Environment

| Variable | |
|---|---|
| `INFRASONIC_PASSWORD`, `INFRASONIC_API_KEY` | The password or API key, instead of the file or the keyring. |
| `INFRASONIC_CONFIG`, `INFRASONIC_PROFILE` | As `--config` and `--profile`. |
| `INFRASONIC_LOG` | How much the terminal player logs: `debug`, `info` (default), `warn`, or a filter like `info,infrasonic_engine=debug`. The desktop player reads `RUST_LOG` the same way. |
| `SLINT_WGPU_CPU=1` | The desktop player draws with a software adapter where there is no GPU. |

## Logs and error reports

| System | Log |
|---|---|
| Linux, macOS | `~/.local/state/infrasonic/infrasonic.log` (terminal), `infrasonic-desktop.log` beside it (desktop) |
| Windows | `%APPDATA%\infrasonic\infrasonic.log`, `infrasonic-desktop.log` |

A log is moved aside to `.log.1` at 512 KiB. Settings › Troubleshooting shows it and saves an
error report beside it (`e` in the terminal).

`[troubleshooting]`, shared by every player:

| Key | | Default |
|---|---|---|
| `anonymize_file_names` | The error report shows `<path 1>.mp3` instead of each path, so no file names, folders or user names; the same path gets the same number. The log in the player keeps the whole paths. (`n` in the terminal) | `false` |

## Web player container

The container image `ghcr.io/fionapreroll/infrasonic-web` takes two variables:

| Variable | |
|---|---|
| `INFRASONIC_SERVER` | The server's address, filled in on the login page (the field is hidden then). |
| `INFRASONIC_BASE_PATH` | Serve under a path, such as `/music` behind a reverse proxy at `https://example.org/music/`. |

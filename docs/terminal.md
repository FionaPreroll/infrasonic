# The terminal player

`infrasonic-tui` plays from a Subsonic server and your own music folders in a terminal, and is the
successor of [STMPS](https://github.com/spezifisch/stmps): its keys are STMPS's. How to install
it is in the [README](../README.md#install); its settings file is described in
[CONFIG.md](CONFIG.md).

```sh
infrasonic-tui                                          # the first start asks for your server
infrasonic-tui https://user:password@music.example.org  # STMPS-style one-off connection
infrasonic-tui --offline                                # what is kept offline and the local music
```

## Sections

The sections are those of the other players, numbered `1`–`9` in the order set in Settings ›
Appearance, where each can be switched off and moved; sections the server lacks are left out.

| Section | What it shows |
|---|---|
| Albums | An album list on the left (All, Random, Favorites, Top rated, Recently added, Recently played, Most played; `[` and `]` switch), the album page on the right. |
| Artists | Artists by tags, their albums, an album's songs. |
| Songs | Every song of the server, loaded while scrolling, or the favorites (`[` `]`). |
| Genres | Genres and their albums. |
| Playlists | Your playlists and their songs: play, queue, create, delete, remove songs. |
| Folders | The server's folders. |
| Local | The music in your own folders (Settings › Local music) by album, artist or folder. |
| Bookmarks | Songs with a saved position; Enter plays from there, `d` deletes. |
| Offline | The songs kept for offline use; `d` lets one go. |

The player at the bottom shows the playing song, its progress, repeat and volume. `w` shows its
queue (reorder, remove, shuffle, save as playlist, `R` loads the queue saved on the server) and
`L` its lyrics; synchronised lyrics (OpenSubsonic, LRC) follow the music. The same key or `Esc`
goes back.

## Keys

Press `?` for every key; [`[keys]`](CONFIG.md#keys-keys-terminal-player) in the configuration
changes them.

| Key | |
|---|---|
| `p`, Space | Play or pause |
| `<` `>` | Previous and next track |
| `,` `.` | Seek back and forward |
| `-` `=` | Volume |
| `Enter` | Play |
| `a` | Add to the queue |
| `i` | Play next |
| `y` | Favourite |
| `*` | Rate a song, 0–5 stars |
| `A` | Add to a playlist |
| `r` | Add random songs |
| `S` | Similar songs |
| `O` | Keep songs, albums or playlists offline |
| `b` | Bookmark the position in the playing song |
| `f` | Filter any list |
| `/` | Search the server |
| `w`, `L`, `E` | Queue, lyrics, equalizer |
| `F2` | Switch between server profiles |
| `F9` | Settings |
| `:` | Command palette |
| `q` | Quit |

Lists also take `j`/`k`, `h`/`l`, `g`/`G`, PgUp/PgDn and the mouse. In the queue, `K`/`J` move
a song.

**Equalizer** (`E`): `j`/`k` pick the preamp or a band, `h`/`l` move it by 1 dB, `[`/`]` choose
a preset, `0` resets a row and Space turns it on or off.

**Command palette** (`:`): type to filter every action of the current page, or enter a command:
`volume 40`, `seek 1:30`, `theme light`, `language de`, `profile work`, `years 1990-1999`.

## Settings

`F9` opens Settings: Playback and Offline and storage (`Enter` or `J` steps a setting to its next
value, `K` back), Appearance, Local music (`a` adds a folder, `x` leaves one inside it out, `d`
removes, `R` reads them again; below them the files whose tags could not be read), Servers,
Troubleshooting (the log; `e` saves an error report for the developer next to the log file, `n`
switches whether it anonymizes the file names, which the log here keeps) and About infrasonic. Changes are saved in the configuration
file.

## Also included

Scrobbling (Last.fm rules; plays made while the server is away are sent later), gapless playback
for every format (also across sample rate changes), ReplayGain from the server or the file tags,
a persistent audio cache with preloading of the next songs, queue sync with the server (restored
on start, saved on quit), system media keys (MPRIS on Linux, Now Playing on macOS, SMTC on
Windows) and cover art in Kitty, iTerm2 and Sixel terminals (half blocks elsewhere).

Without a connection to the server (or with `--offline`), infrasonic starts with the songs kept
offline and the local music.

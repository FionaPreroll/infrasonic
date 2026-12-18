# Changelog

All notable changes to infrasonic are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The desktop and terminal players (tags
`v*`), the web player (`web-v*`) and the Android app (`android-v*`) are released on their own; each line
says which part it is about. Nothing has been released yet, so everything so far is under
Unreleased; the newest changes wait in [changelog.d/](changelog.d/), one file each, until a
release folds them in here. How versions are made is in "Releases" in
[docs/ci.md](docs/ci.md#releases).

## [Unreleased]

### Added

- Desktop and terminal players: the release of each version holds both players for Linux
  (x86_64, arm64), macOS (Apple silicon and Intel) and Windows, Debian packages `infrasonic` and
  `infrasonic-tui` for Debian 13 and Ubuntu 24.04 and newer, and the desktop player as a Flatpak.
- Desktop player: Settings › Keyboard changes the keyboard shortcuts: click a key and press the
  new one. They are kept in `[keys]` as `"desktop.<action>"`, beside the terminal player's, and
  the help (`?`) shows them as they are. Settings › Playback has the seek step (5 to 60 s).
- Desktop player: beside a server, the search page chooses where to search: everywhere, on the
  server or in the local music; the search button beside Local's tabs searches the local music
  alone.
- Desktop player: a search field above the settings' groups finds a setting by its name, in any
  case and without accents; a click opens its group, scrolls to it and lights it up a moment.
- Desktop player: ratings with 0 to 5 stars for the server's albums (on the album page) and songs
  (in the menu of a right click, also for several songs at once). A click on the set star clears
  the rating.
- Desktop player: Keep offline on a playlist downloads its songs, and songs added to it later on
  the server follow when the playlist is opened or the player connects. The Offline page lists
  the playlists kept, to open, play or remove. The server's covers are kept on disk (up to
  256 MiB per server, in the cache folder), so they show again at once and while offline.
- Desktop player: the full-screen visualizer shows a laptop's battery at the top right (below
  20 % by default; Settings › Visualizer › Battery), has the volume in its bar, and saves energy
  (15 fps at half the resolution) with the leaf, by the new switch in Settings, and by itself
  while the battery is below 20 %. Its bar keeps its width whatever the preset is called. On
  macOS, full screen also fills the strip beside the notch (Settings › Visualizer › Over the
  notch, on by default).

- Desktop player: Settings › Appearance › Navigation hides and moves the sections of the sidebar
  and the album lists below Albums, as in the other players; with a narrow window the first three
  sections are the tabs and the rest are under More. The album lists below Albums fold away with
  the arrow beside it (also in the web player), and the albums page then shows them as chips. The
  choice is kept in `config.toml`, which the terminal player shares.
- Desktop player: Local has a Songs tab with the local songs by title, and both it and Songs
  without a server have the letters at the right to jump, or drag along, to a first letter.
- Desktop player: music files open with it from Finder, Explorer and Linux file managers ("Open
  with", or a double click where it is the default), also ones outside the music folders; they
  play at once, with the cover and `.lrc` lyrics beside them. Files opened while the player runs
  go to the window that is open instead of a second one.
- All players: Settings › Troubleshooting can anonymize the file names in the error report (off
  by default). Each path then reads `<path 1>.mp3`, the same path with the same number, so the
  report shows no names of files, folders or users; the log the terminal and desktop players
  show keeps the whole paths for your own debugging.
- Android, terminal and desktop players: Settings › Local music lists the files whose tags could
  not be read, with the reason, also after a restart. The first scan after the update reads every
  file once more to find them.
- Desktop player: a note over the player when a song cannot be played, with its title and, for a
  damaged file, that it is damaged. Several in a row become one note ("3 songs could not be
  played"); Show log opens Settings › Troubleshooting.
- Android: Settings › Troubleshooting › Export for desktop and terminal saves the servers, the
  settings and the equalizer as the `config.toml` the desktop and terminal players read, to move
  to them. Passwords and API keys only go in when asked for, with a warning that the file then
  holds them in plain text.
- Desktop player: on crates.io as `infrasonic` (`cargo install infrasonic`), with
  `infrasonic-visualizer` and the Lactea crates it renders with (`infrasonic-lactea*`).
- Terminal player: on crates.io as `infrasonic-tui` (`cargo install infrasonic-tui`), with the crates
  under it: `infrasonic-core`, `infrasonic-engine`, `infrasonic-subsonic`, `infrasonic-library`
  and `infrasonic-opus-decoder`, a copy of opus-decoder with two fixes until upstream has them.
- Terminal player: ready-made builds for Linux (x86_64), macOS (Apple silicon) and Windows in
  the release `terminal-latest`, renewed with every change of the player, so it no longer has to
  be built with Cargo.
- Desktop player: shares, where the server has them (Navidrome with sharing on; gonic has
  none). Share on an album's or playlist's page, or in the menu of songs picked, makes a public
  link and copies it. The Shares section lists the links with when they were made, when they
  expire and how often they were opened, to copy, to change their description and expiry, or to
  delete.
- Desktop player: internet radio. The Radio section lists the server's stations with their home
  pages; a station plays straight from where it streams, live, without previous, next or
  seeking. Stations are added, changed and removed there for every player, where the server
  allows it (most only for admins).
- Desktop player: podcasts, where the server has them (gonic does, Navidrome not yet). The
  newest episodes come above the podcasts subscribed to; a podcast's page has Continue, which
  picks up the episode begun, and each episode shows how much is left of it or that it is new.
  Episodes only at the provider are fetched onto the server from their row or ⋯ menu. A
  podcast's ⋯ menu looks for new episodes, copies the feed's address or deletes it, and Add
  podcast takes the address of a feed.
- Desktop player: the server's folders, under Folders in the sidebar. The index comes by letter,
  with a chip for each music folder where the server has several; a folder shows its subfolders
  and songs, and plays, shuffles or queues everything below it.
- Desktop player: a tag editor for local music, from an album's tag button, a folder's ⋯ menu
  or the menu on songs picked. It shows what the songs share (album, album artist, artist, genre,
  year, disc, compilation, cover) and each song's number, title and artist beside its file name,
  marks what was changed, and fills fields in from the file names with a pattern such as
  `%track% - %title%`. Saving writes the files, and a note right after undoes it.
- Desktop player: the tag editor looks albums up on MusicBrainz. It searches by artist and
  album, shows what the release chosen gives each song and what changes, and fills the editor in,
  with the cover if wanted; the files are written only on Save. No MusicBrainz ids go into them.
- Desktop player: local music by folder. Beside a server, Local has the tabs Albums, Artists and
  Folders; without one, Folders is a section of its own. A folder shows the way back up, its folders
  with what they hold and its songs; its ⋯ menu plays, shuffles, queues or leaves it out of the
  library. Settings › Local music lists the folders left out, says when a library folder cannot be
  read, and leaves out or takes back a folder.
- Desktop player: the visualizer has controls. A bar over the picture shows the preset on
  screen with buttons to skip it from now on (with a note to undo it) and to make it a
  favorite (a double click does that too); arrows at the sides and the keys `,` and `.` go to
  the previous and next preset, `h` holds it. The new Presets tab of the side panel chooses
  what plays (all presets, the favorites, the scenes, a category or a list of your own),
  shuffled or in order, holds the preset or gives it to the song playing, searches the
  presets, and sets the oscilloscope's and the waterfall's view and colors.
- Desktop player: the visualizer goes full screen (`f` or the button in its bar, `Esc` leaves),
  with the song's title and cover at the top and the player's controls in the bar; they hide
  when the mouse rests. Settings › Visualizer sets how presets change and blend, the frame rate
  (Auto measures what each preset manages on this computer), full resolution, the picture
  delay, the screen full screen opens on, how soon the controls hide and when the title shows.
- Desktop player: Settings › Visualizer loads the full preset collection (about 9,000 presets
  of Cream of the Crop) from GitHub when asked, checks every file of it and can look for a newer
  one at the start; folders and ZIP files of presets of your own are read where they are.
- Desktop player: the ⋯ button next to the heart sets the speed, separately for music and for
  podcasts and audiobooks, and a sleep timer that fades out after some minutes or stops at the end
  of the song; both show as chips in the player bar while they are on. With a server it also
  bookmarks the position in the song (also the `b` key), and the Bookmarks section lists them with a
  note of your own and plays on from where you left.
- Desktop player: Offline. An album's page and the songs' menu keep music on the computer; the songs download
  one after the other (pause, cancel, try again) and show a mark in every list. The Offline section lists the
  albums and single songs kept and what is downloading, and Play only offline music leaves out the rest.
  Settings › Offline and storage keeps the favorites offline by themselves and sets the download quality,
  how many songs load ahead and the size of the song cache.
- Desktop player: the song in the player bar leads on. Its cover opens the album, the artist's
  name the artist, the album's name the album with the song picked and scrolled to, and the title
  opens the queue, where the song lights up a moment.
- Desktop player: a click on the cover of an album page shows it as large as the window allows,
  with buttons to copy it as a picture and to save it as it came from the library or the server.
- Desktop player: the mouse wheel over the volume slider and the mute button sets the volume.
- Desktop player: an equalizer in the side panel (`e`, or the button next to Lyrics). Ten bands
  on a curve that is dragged by its points, the built-in presets and presets of your own
  (save, rename, delete), a preamp, the spectrum of what is playing behind the curve, and on
  request separate settings for each output. The level is lowered by itself so that boosted
  bands do not clip.
- Desktop player: songs can be picked several at a time (Ctrl-click adds one, Shift-click a
  range), and a right click opens a menu on them: play, play next, add to the queue, add to a
  playlist (or a new one) and add to the favorites.
- Desktop player: the visualizer comes with the starter presets of the Android app; before, it
  needed a folder of presets given with `--presets`.
- Desktop player: Playlists. The section lists the server's playlists; New playlist names one
  in the first tile, and the queue's Save as playlist keeps the queue as one. A playlist of
  your own can be renamed, described, made public, reordered by dragging, cut song by song and
  deleted.
- Desktop player: Settings › Troubleshooting shows the log, newest first, and saves an error
  report for the developer (the build, the system, the settings that matter and the log of
  earlier runs too). About infrasonic shows the build, commit and date, and a build of
  desktop-latest looks for a newer one and opens its download page.
- Desktop player: keyboard shortcuts. Space plays and pauses, the arrows seek by the seek step
  (with Shift: previous and next song), + and - change the volume, `l` favorites the playing
  song, `r` repeats, `q` and `y` open the queue and the lyrics, `v` the visualizer and `/` the
  search; `?` lists them all, and Escape leaves a text field.
- Desktop player: the album lists Top rated and Years. Years shows the albums of a decade,
  chosen by a row of chips, from the server or from the music on the computer.
- Desktop player: more playback settings. Settings › Playback sets the quality and format songs
  from a server stream in, the ReplayGain preamp, the level of songs without ReplayGain, clipping
  prevention, from how many minutes long tracks such as audio books continue where they stopped,
  and the output device, which takes over at once while a song plays.
- Desktop player: the media keys, the headset's buttons and the system's media controls play,
  pause, skip and seek, and show the song playing with its cover: MPRIS on Linux, Now Playing on
  macOS and the media overlay on Windows.
- Desktop player: Random albums has a button for a new selection, and a list of albums or songs
  keeps its place while an album is open.
- Desktop player: the queue and the lyrics in a panel beside the page, opened from the player
  bar. The queue shows the song playing and those to come with their count and length; a song
  plays when clicked, is removed or moved by its grip on hover, and Clear empties what is to
  come. The lyrics follow the song where they are synchronised, the line sung large, and a click
  on a line goes there; they come from the server, or from a `.lrc` file or the tags of a song on
  the computer. In a narrow window the panel takes the page's place.
- Desktop player: Artists and Genres. Artists lists all of them by letter, with a letter bar to
  jump; an artist's page shows its picture, biography, top songs, albums and similar artists,
  and plays or shuffles all its songs. Genres lists them by name or by most albums; a genre shows
  its albums or its songs and shuffles them. Both come from the server chosen, or from the music
  on the computer. In a narrow window the tabs are Albums, Artists, Songs, Search and More, which
  holds Genres, Local and Settings.
- Desktop player: Subsonic servers beside the music on the computer. Settings › Servers adds,
  changes and removes server profiles (address, user name and password or an API key, a
  self-signed certificate trusted on first use, the password kept in the system's keyring) and
  checks a server before keeping it, saying which field is wrong. The server chosen, in the
  sidebar or the settings, fills Albums (also recently played and most played) and Songs, a
  page at a time while scrolling; Local shows the albums on the computer beside them, and search
  finds both. Songs of both play in one queue, which is saved on the server, plays are reported
  (later, when the server was away), and the server can be asked to read its library again. The
  profiles are those of the terminal player's `config.toml`.
- All players: a profile in `config.toml` can trust its server's own certificate by its SHA-256
  (`certificate = "…"`), as the desktop player keeps it.
- Desktop player: a native app for Linux, macOS and Windows (`infrasonic`) that plays
  the music in folders on the computer. Albums show as a grid of covers (all, random, favorites,
  recently added), an album page lists its songs, Songs lists all of them, and search finds
  albums and songs. The player bar has shuffle, repeat, the position, the volume and the
  visualizer. Settings choose ReplayGain, crossfade, theme, language and the music folders; they
  are kept in the terminal player's `config.toml`. The window has a sidebar when wide, icons
  when medium and tabs at the bottom when narrow, in English and German. Packages for Linux,
  macOS and Windows are in the release `desktop-latest`, renewed with every change.
- Terminal player: a 10-band equalizer with preamp and the presets of the Android app, opened
  with `E`. It is heard at once and kept in `config.toml` under `[equalizer]`.
- Terminal player: Settings › Playback and Settings › Offline and storage (`F9`), in the order
  of the other players: streaming quality and format, ReplayGain with preamp and the level of
  songs without it, clipping prevention, crossfade, resuming long tracks, scrobbling, the queue
  on the server, the seek step and how many random songs `r` adds; downloading favorites, the
  quality of downloads, loading ahead and the size of the song cache, with what the cache and
  the downloads take up and a way to clear the cache. `Enter` or `J` steps to the next value,
  `K` back; most changes are heard at once, the rest at the next start.
- Terminal player: songs pinned for offline use wait in a queue that survives a restart and
  download one after the other; songs that fail are tried again at the next start. With
  `auto_favorites = true` under `[offline]` in `config.toml`, starred songs are pinned by
  themselves and unpinned again when unstarred, as in the Android app.
- Terminal player: long tracks such as podcasts and audio books start where they were left,
  as in the Android app (`resume_after_minutes` under `[playback]`, 15 by default).
- Web player: crossfade, playback speed, a 10-band equalizer with preamp, ReplayGain preamp and
  clipping prevention in Settings › Playback, heard at once (with the infrasonic engine). A
  button in the player bar opens the equalizer.
- Web player: Settings › Appearance chooses which sections and album lists the sidebar shows and
  in which order (drag them, or ↑ ↓ on a handle), and offers the black theme.
- Web player: Settings › About infrasonic shows the version, the commit and its date, the licence
  and the source code.
- Terminal player: local music. Folders added in Settings › Local music (`F9`) are read at every
  start and on `R`, folders inside them can be left out, and the section Local shows their albums,
  artists or folders (`[` and `]` switch). Local songs play and mix with the server's in the queue
  and can be favorites; they are not scrobbled. Without a server, Local is there too.
- Terminal player: Settings (`F9`) with the groups of the other players: Appearance, where the
  sections and album lists are switched off and moved with `Enter`, `K` and `J`; Local music;
  Servers; Troubleshooting with the log, where `e` saves the error report; and About infrasonic.
  Changes are saved in `config.toml`.
- Android: Songs, a section with every song of the server, loaded while scrolling. Songs can be
  rated with one to five stars from their menu, and the albums can be shown by decade (Years).
- Android: the sections and album lists can be moved and switched off in Settings › Appearance ›
  Navigation; the first four sections are in the bottom bar, the others under More.
- Terminal player: the themes `infrasonic` and `infrasonic-light` in the colours of the other
  players, for terminals with true colour: `theme = "infrasonic"` under `[ui]`, or
  `:theme infrasonic`.
- Android: the error report can be shared with another app (Settings › Troubleshooting › Share
  error report), and where Flexwormhole is installed, sent with it in one step: it shows a code to
  receive the report on a computer with `wormhole receive`. Made for TVs, which often have neither
  a save dialog nor a share menu. The report also tells how much memory was free.
- Android: a live wallpaper (Settings › Visualizer › Live wallpaper). It shows an image chosen
  from the gallery, and while music plays the song's cover over it (size, opacity and darkening
  adjustable) and the visualizer over both (with its own opacity and frame rate), blending in
  and out gently. The visualizer's black background is left out, so the image shows through.
  The part of a wide image shown can be chosen, also later, and with parallax the image moves a
  little as the home screen's pages are swiped. In silence, and with the visualizer switched
  off, it is a still picture that takes no battery; the visualizer only renders while music
  plays and the home screen shows. While the phone plays on a TV, it decodes the song itself,
  silently and in time with the TV (from the phone if the song is there), so that the
  wallpaper's visualizer keeps moving.
- Android: a new look for the home screen widget: title, the place in the queue, artist and
  album over the wallpaper without a background, and buttons for repeat, 10 seconds back,
  previous, play/pause, next, 30 seconds forward and shuffle. Narrow widgets leave out the seek and then the repeat and shuffle
  buttons. With a paired TV, a button plays on the TV played on last and back on the phone; with
  the app's live wallpaper on, a button switches it between the visualizer and its still picture.
- Android: folders can be left out of the local library, with the folders inside them
  (Local music › Excluded folders), such as the recordings of a messenger inside Music.
- Android: a library of the music on the device, in the new Local tab. Choose its folders in
  the system's folder picker (also on SD cards and USB drives), or all music on the device; the
  app reads their tags, scans them again at every start and on Refresh, and shows them by folder,
  artist, album or song, sorted as you like and with a filter. Badly tagged files still land in
  sensible places: what is missing comes from the folder and file names, CD1/CD2 folders make
  one album, compilations without album artist go to Various artists, "feat." guests are
  credited, and broken umlauts are repaired. Covers come from the folder (cover.jpg, folder.jpg …) or the tags, lyrics from a
  .lrc file or the tags. Local songs mix with the server's in the queue and in Search, and can
  be favorites; they are not scrobbled. The app also works without any server: "Only local
  music" at the first start shows just Local, Search and More. Playlists moved to More.
- Android: a tag editor for local songs, from the menu of a song, album or folder: title,
  artist, album, album artist, track and disc numbers, year, genre, compilation, comment and
  cover (a picture from the gallery or the folder, or none), for many songs at once, where
  fields that differ stay as they are unless you type in them. "From file names" fills fields
  by a pattern such as `%track% - %title%` and suggests one that fits; "Number in this order"
  numbers the tracks. "Save filled-in tags" writes what the library took from folder and file
  names into the files. Only changed fields are written, ID3v2.3 stays ID3v2.3, the audio
  stays untouched, a failed write leaves the file as it was, and Undo brings back the last
  change. Files of "all music on the device" can be changed from Android 11, after Android
  asks you.
- Android: the tag editor looks an album up on MusicBrainz by artist and name: choose the
  release, and its titles, artists, numbers, year, genre and front cover (Cover Art Archive)
  fill the editor, song by song, before you save. No MusicBrainz ids go into the files.
- Android: the tag editor also changes WebM and Matroska files (`.webm`, `.mka`): the tags
  are rewritten as the file had them (as ffmpeg and yt-dlp write them, or by the Matroska
  levels), the audio stays untouched, and a file whose new tags would not read back stays as it
  was. Their covers stay as they are.
- Android: a quick equalizer in the player. With "Quick equalizer in the player" on the
  equalizer page, the equalizer button opens it over the cover or the visualizer: switch it on
  or off, drag the curve's points and pick a preset without leaving the player.
- Android: while the phone plays on a TV, the equalizer page and the quick equalizer change the
  TV's equalizer, for the output it plays on. The TV's app needs this version too.
- Android: a TV you play on from the phone also plays the music on the phone, with covers and
  lyrics, through the phone in the home network, also when neither has a server. The phone
  passes it on by itself while it has local music; its notification stops that.
- Android: on a TV the music plays on after you leave the app, also over a home screen that
  plays live TV: other apps no longer pause it there. Settings › Playback › Pause for other
  apps switches back to pausing, as on phones, where it stays on. The error report says when
  another app took the sound and why Android last ended the app.
- Android: the app keeps running in the background on a TV, from its start and from the TV's,
  so a paired phone can start playing on the TV while the app is not open. The TV's app then
  comes to the front with the player where Android allows it (Android 9 and older); newer TVs
  play the music without opening it.
- All players: the visualizer's frame rate can be Auto, now the default for new installs. Auto
  runs each preset at the best frame rate and resolution the device holds with it: a preset that
  falls behind goes down (30 fps, then the picture at 1280, 960 and 640 pixels, then 20 and 15
  fps, then for the weak GPUs of TV boxes 15 fps at 480 and 360 pixels), as many steps at once as
  its frames say, one with room to spare tries a step up, and the device remembers where each
  preset landed, so a heavy preset stutters at most the first time. A preset still below 10 fps at
  the last step is too heavy for the device: the visualizer moves on and passes over it from then
  on (it can still be chosen by hand, and measuring the device again gives it another chance). The first time, a short measurement
  of three starter presets says where new presets start ("Measuring this device"); Settings ›
  Visualizer › Measure this device again repeats it. The error report shows the step of each
  preset.
- Android: the visualizer's frame rate can also be 20 fps, and 24 fps where the display runs at
  48 or 120 Hz (at 60 Hz, 24 fps would stutter more than 20). The web player offers 15 and 20
  fps too.
- All players: the visualizer's part of the error report also says how long the CPU and the GPU
  take for a frame of each preset, how long its first frame after loading took, and the longest frame while
  it blended in, to find what makes a device stutter.
- Android: a TV that the phone hands playback to shows the visualizer over its whole screen
  right away, and so does a TV that plays while you open the visualizer on the phone, so the
  remote is not needed for it (Settings › Visualizer › Visualizer on the TV).
- Android: the error report says how often the audio ran dry while playing, for dropouts.
- Android: a TV that plays through the phone's relay also plays the songs the phone has itself,
  downloaded or in its cache, while the server cannot be reached: the phone hands them over
  from its storage, which is also quicker than the server.
- Android: a phone can pass its server on to paired TVs in the same WLAN (Settings › Relay for
  TVs), for a server only the phone reaches, e.g. one in a tailnet: the TV plays from it through
  the phone without joining the tailnet. The TV gets the phone's address and a token for the
  relay alone, never the server's login; the relay answers only devices in the home network,
  passes on only what a player needs, and forgetting the TV on the phone shuts it out. A
  notification shows while it runs and stops it. While it runs, "Through this phone" in the
  dialog that offers a TV the phone's server hands the TV the relay, also for a server that
  needs the password; when the phone's address changes, the TV takes the new one on its own.
- Android: the phone as the remote of a TV with infrasonic. "Play on …" in the player finds the
  TVs in the network, pairs one with the code it shows (or its QR code, or its address), and
  hands it what plays, at the same song and second; the TV then plays from its own server and
  renders the visualizer itself. The phone's player, notification, widget and volume keys
  control the TV, the visualizer's gestures and preset sheet its visualizer, and several phones
  can control one TV. Choosing the phone again takes the queue back; a lost connection is tried
  again by itself. A TV without a server can get the phone's (a token or API key, never the
  password), also when it is set up for the first time.
- Android: the visualizer as the screensaver (Daydream), on TVs above all.
- Android: the app runs on Android TV, Google TV and Fire TV, with a banner on the TV's home
  screen. There it is dark and opens with a player for the remote: the cover beside the song and
  large buttons for D-pad and OK, and the visualizer over the whole screen, where ◀ ▶ change the
  preset, ▲ ▼ open the preset list, OK shows the song and the preset, and OK held or ☰ holds
  the preset. Where a device has no save dialog, the error report says the `adb pull` command.
- Android: the whole app works with a TV's remote or a game controller. On a TV the tabs are a
  rail at the left, every element shows a clear frame while it has the focus, and pages and
  panels keep clear of the screen's edges. The preset list and the spectrum options open as a
  panel at the side, the equalizer shows its bands beside the curve, and the TV's player has
  the queue and the lyrics in a panel. Without touch: the handle of a row in the queue or a
  preset list picks it up with OK and ▲ ▼ move it, ◀ ▶ set sliders and equalizer bands in fixed
  steps (OK takes hold of a tone knob), ☰ opens a song's menu and selects presets, and the
  channel or page keys jump a letter in sorted lists. A controller's L1 and R1 skip songs, L2
  and R2 seek, Start plays and pauses; the search key, or the Search tab, opens search with
  the keyboard, since a Fire TV's voice key goes to Alexa.
- Terminal player: an error report for the developer, saved next to the log file: system,
  server, settings and the log, of earlier runs too. The log file is moved aside at 512 KiB.
- Android: an error report for the developer in Settings › Troubleshooting: device, settings,
  download and streaming errors, crashes, and how each visualizer preset ran (frame rate against
  the one asked for, slowest second, longest frame, load time). Its log keeps earlier runs and
  notes slow presets. Without a save dialog (many TVs) the report goes to the app's own folder
  for `adb pull`, and `adb shell am start` makes one (see the README).
- Web player: an error report for the developer in Settings › Troubleshooting: browser,
  settings, streaming errors, problems of the visualizer and how each of its presets ran. The
  log stays in the browser across reloads.
- All players: plain lyrics with LRC time stamps (`[01:23.45]`) follow the song in the terminal
  and the web player too, as in the Android app.
- Terminal player: the successor of STMPS, with the STMPS keys and pages for browsing by folder
  or tag, the queue, playlists, search and the log; server profiles with the password from the
  system keyring, a command or the environment; import of an existing STMPS configuration;
  system media keys (MPRIS, Now Playing, SMTC) and cover art in Kitty, iTerm2 and Sixel
  terminals.
- Terminal player: a library page with album lists (newest, recently played, most played, top
  rated, A–Z, by year), genres, starred songs, bookmarks and the songs pinned for offline use.
- Terminal player: a lyrics page whose synchronised lyrics follow the music.
- Terminal player: a command palette (`:`) with every action of the page and commands such as
  `volume 40`, `seek 1:30`, `replaygain album` or `theme light`.
- Terminal player: configurable keys, themes and single colours, ratings (`*`), pinning for
  offline use (`O`), bookmarks (`b`), switching profiles (`F2`), and German texts.
- Terminal player: starts offline with the pinned songs when the server cannot be reached, or
  with `--offline`.
- All players: decoding of MP3, FLAC, Vorbis, Opus, AAC/ALAC and WAV/AIFF in Rust, without mpv
  or any other external player.
- All players: gapless playback for every format, also across sample rate changes, and AAC
  encoder delay and padding from MP4 edit lists.
- All players: ReplayGain (off, track, album, auto) from the server or the file tags, with
  preamp, fallback gain and clipping protection.
- All players: a size-limited audio cache that downloads the next songs ahead, songs pinned for
  offline use, scrobbling and syncing the queue with the server.
- All players: a ten band equalizer with a preamp and automatic headroom; changing it while
  playing, pausing, skipping and seeking no longer click.
- All players: crossfade that keeps albums gapless, playback speed from 0.5× to 3× that keeps
  the pitch, pausing after the current song, and resuming long tracks where they were left.
- `infrasonic-headless`: a player without user interface, also for `adb shell` on Android.
- Web player: a static site with the engine in WebAssembly, feeding an AudioWorklet for gapless
  playback, and the browser's audio element on iPhone and iPad and for internet radio.
- Web player: albums with sorting, genres and years, artist pages with biography, top songs and
  similar artists, playlists with drag and drop, the queue, synced lyrics, favorites, ratings,
  search, internet radio and shares; the queue is saved on the server, several servers as
  profiles, light and dark theme, English and German, Media Session, keyboard shortcuts, and it
  installs as an app (PWA).
- Web player: published on GitHub Pages and as the container image
  `ghcr.io/fionapreroll/infrasonic-web` (`:snapshot` follows `main`), with Compose examples, one
  of them behind Tailscale with HTTPS.
- Web player: works over plain HTTP in a home network, with the audio element instead of the
  AudioWorklet.
- Web player: the mouse wheel over the volume slider changes the volume, and the speaker icon
  mutes; one set of icons that looks the same in every browser.
- Web player: a double click on a song in a list or in the queue plays it right away.
- Web player: a MilkDrop visualizer (WebGPU, in Chrome, Edge, Safari 26 and Firefox on Windows
  and macOS) from what the engine plays (not with the browser's audio element, which iPhone and
  iPad use unless the engine is chosen): in the cover of the player bar, on a page of its own
  and in full screen, with the oscilloscope and spectrum waterfall, favorite and skipped
  presets, preset lists and a preset browser, the settings of the Android app's visualizer,
  the 24 starter presets, the full Cream of the Crop collection from the player's own site if
  asked for (kept in the browser, checked file by file) and ZIP files of presets of your own.
- Android: the app, with the library (album lists, artists, genres, folders, search, favorites,
  ratings, playlists, lyrics, podcasts, bookmarks, shares, the server jukebox and library scan),
  playback through the Rust engine with notification, lock screen, Bluetooth resume, Android
  Auto with voice search and a home screen widget, downloads for offline use with bit rates for
  Wi-Fi, mobile data and downloads, several servers, Material You themes, and English and German.
- Android: the GitHub build looks for new versions of itself if the user agrees, and installs
  them; the latest build is the release `android-latest`. The store build for Google Play and
  F-Droid has no update check.
- Android: an equalizer page with 13 presets, own presets and settings per output device.
- Android: a sleep timer with fade-out, swiping on the mini player, playback speed kept apart
  for music and spoken word, crossfade and resume settings, reordering the queue by dragging,
  start page rows (recently played, often played, newest, random), launcher shortcuts,
  automatic downloads of favorites over Wi-Fi, and synced lyrics from LRC.
- Android: tapping a tab again scrolls to the top; tapping search again focuses the field.
- Android: Settings › Appearance › Page transitions turns the page animation off.
- Android: the equalizer shows its frequency response as a graph with a point per band to drag,
  and three knobs for bass, mids and treble.
- Android: releases are checked to be reproducible and come with checksums and build
  provenance; the signing key is used only in a job of its own.
- Android: pages shown before open instantly from a memory cache and refresh in the background;
  the cover cache has a size limit (default 250 MB), and a new Storage section in the settings
  shows and limits what songs, covers and downloads use.
- Android: every long list gets a fast scroller (library, playlists, search, queue, podcasts,
  bookmarks, shares, jukebox): a thumb on the right edge to drag anywhere in the list, with the
  current letter in a bubble for artists, genres, folders and albums by name or artist, and the
  section for search results.
- Android: a visualizer (the button in the player) shows MilkDrop presets that follow what
  plays, without the microphone permission. 24 presets come with the app; the full Cream of
  the Crop collection (about 9,000 presets, 31 MB) is downloaded only on request in Settings ›
  Visualizer, where a check for newer collections can also be switched on.
- Android: the equalizer shows the spectrum of what plays behind its curve, as in studio
  equalizers: after the equalizer, or before and after it, smoothed fast, medium or slow, with
  peaks held if wanted (the "Spectrum" chip above the graph).
- Android: the visualizer also has an oscilloscope and a spectrum waterfall of its own, between
  the presets.
- Android: the visualizer shows in the player instead of the cover, in three sizes: in the cover,
  large from the top of the screen down to the controls, and full screen beside the notch with the
  controls floating over it. The size button, two fingers apart or together and turning the phone
  on its side change the size, and Back leaves full screen; swiping on the picture changes the
  preset, and the player remembers the cover or the visualizer and its size.
- Android: Settings › Visualizer, with a live preview: what the player opens with, how much the
  full-screen controls show at rest and after a touch, the title and bar apart from the buttons, a
  shade behind them, how long they stay, a small cover, hiding the system bars, a battery
  indicator (below 20 % by default) and the battery of the Bluetooth headphones or speaker (off by
  default; asks for the permission for nearby devices), the blend between presets, a new preset
  with every song, HD and 60 frames a second.
- Android: the visualizer shows each preset once, in random order, before one comes again, and
  goes on with the preset it showed when the player opens again. A long press on the picture
  holds the preset until you swipe to another one, and a lock flashes shut or open in the middle
  of the picture, like the star after a double tap; a lock in the visualizer bar shows it.
- Android: the visualizer's picture waits for the sound of each output so that it matches what
  you hear: 200 ms over Bluetooth from the start, 0 to 500 ms for each output in Settings ›
  Visualizer.
- Android: favorite and skipped presets. The visualizer bar has ⊘ to skip the preset on screen
  (with Undo for a few seconds just above the bar), its name to open the preset sheet and ★ for
  a favorite; a double tap on the picture makes a favorite too. Skipped presets never come up
  again, also not in your own lists.
- Android: the preset sheet: the preset with favorite, skip, add to a list and hold; the list the
  visualizer plays from (all, favorites, built-in, a category of the collection or a list of your
  own) in order or shuffled, and its presets to pick one, or all presets a search finds (the
  oscilloscope and the waterfall by their names too).
- Android: a preset of its own for a song: "For this song" in the preset sheet gives the preset
  on screen to the song that plays, and whenever that song plays the visualizer shows it and holds
  it until the song ends; a note in the visualizer bar shows it.
- Android: settings for the oscilloscope (wave, stereo or X-Y, afterglow, grid, bold line) and the
  waterfall (speed, frequency labels) in the preset sheet, each with nine color schemes, one of
  them from the colors of the cover; whether the built-in presets come up among all presets in
  Settings › Visualizer.
- Android: the preset browser (from the preset sheet or Settings › Visualizer), with a live
  preview: search the presets, filter them by favorites, skipped or category, mark them with ★
  and ⊘, and select several with a long press to add them to a list, mark or skip them; all lists
  with their counts and order, new lists, and your own lists to play, rename, delete and edit by
  dragging and removing presets.
- Android: the visualizer on a TV or second screen: while one is connected by cable or by screen
  mirroring (Miracast) and the app is open, it shows the visualizer full screen, with the song's
  title for a few seconds when a song starts (or always, or never, in Settings › Visualizer), and
  the cover, the frame rate and the batteries as set for full screen. The phone stays the player
  and shows the cover; the visualizer bar over it, and swiping on it, change what the TV shows.
  The cast button in the player, or Settings › Visualizer › On a TV or second screen, sends the
  visualizer to the TV or keeps it on the phone. A TV the screen is mirrored to has an equalizer
  of its own instead of the phone speaker's.
- Android: the visualizer renders at 15 frames a second too, and at 90 or 120 where the display
  runs at them; the frame rate can show beside the battery in full screen. The leaf there, or
  Settings › Visualizer, saves energy with 15 frames a second at half the resolution.
- Android: in the full-screen visualizer, sliding up and down at the right edge of the screen
  changes its brightness, until full screen ends. The battery and the frame rate sit at the very
  top beside the notch, where the status bar would be.

- Android: a download queue. Its notification shows how far it is ("Downloading 12 of 340") with
  Pause and Cancel, a tap opens the downloads page, which shows the queue too and can take songs
  out of it. Songs you download go before the favorites still waiting; the favorites only download
  over Wi-Fi. A paused queue stays paused until resumed, also after a restart. Songs that could
  not be downloaded wait on the downloads page, and "Try again" there or in the notification
  downloads them once more.
- Android: swipe a song or an album in a list to the right to add it to the queue, or to the
  left to play it next (not in the start page's rows of albums, which scroll sideways). TalkBack
  offers both as actions.

### Changed

- Terminal player: the program is called `infrasonic-tui` now; `infrasonic` is the desktop
  player, also in Homebrew (`brew install infrasonic` for the desktop player, `infrasonic-tui`
  for the terminal player). The settings stay where they are.

- All players: connections to a server over HTTPS, and between a phone and a TV, use a
  post-quantum key exchange (X25519MLKEM768) where the other side offers it, so that traffic
  recorded today cannot be read with a quantum computer later (the web player leaves TLS to the
  browser). TLS now goes through aws-lc-rs instead of ring.

- Android: the layout follows the width of the window. From 600 dp (a tablet, a phone on its
  side, a split screen) the sections are in a rail at the left, with Search first and More last,
  and the player bar spans the window with the time, the previous song and the queue; from
  1024 dp the sections are listed by name. On a wide window an album's cover stays beside its
  songs, and on a phone on its side the player puts the cover beside the controls.
- Web player: the layout follows the width of the window. Below 1024 px the sidebar becomes a
  rail of icons, below 600 px a bar at the bottom (with More for the sections that do not fit),
  the search field moves to the top and the album lists become chips. On narrow screens the
  player bar is a small player that opens the player as a page of its own, with cover, progress
  and controls; in a wide and low window the cover sits beside the controls. A tablet in
  landscape shows an album's cover and its songs side by side.
- Android: the player in the new layout: ⌄ closes it and ⋯ holds the bookmark, the speed, the
  sleep timer, skipping a preset and the way to the album and the artist. Below the cover or the visualizer, one row switches the visualizer on, names its
  preset, marks it as a favourite and makes it larger; then title, artist and album with the
  favourite, the progress (with the speed and the sleep timer beside the time while they are set),
  the controls around one large play button, and lyrics, equalizer, Play on (and, with a second
  screen, the visualizer there) and the queue in a row at the bottom.
- Terminal player: the palette commands `replaygain`, `bitrate` and `cache` are gone; their
  settings are in Settings › Playback and Settings › Offline and storage.
- All players: the German texts say the same thing the same way in every player: Titel for
  songs (also the section), Zufällig, Zur Warteschlange, Als Nächstes, Zur Playlist, Erstellen,
  Zuletzt hinzugefügt, Fehlerbehebung, Farbschema and Bereiche.
- Android: Settings in the groups and order of the other players: Playback, Visualizer,
  Appearance, Offline and storage, Local music, Servers, Devices, Troubleshooting and About
  infrasonic. Each group shows its current values in one line, and a search field finds any
  setting by its name and changes it right there. Where there is room (a TV, a tablet, a phone on
  its side) the groups stay at the left and the chosen one shows beside them. On the TV, "Phone as
  remote" is now Devices. About infrasonic shows the commit and the day the GitHub build was made
  from. Streaming over mobile data and downloads can follow the quality over Wi-Fi.
- Android: the settings are kept in the format all players share; the ones set so far are taken
  over at the first start.
- Terminal player: the sections of the other players instead of the STMPS pages, numbered `1`–`9`
  in the order of Settings › Appearance: Albums (an album list on the left, switched with `[` and
  `]`, and the album page on the right), Artists, Songs (all, or the favorites), Genres,
  Playlists, Folders, Local, Bookmarks and Offline. The queue (`w`) and the lyrics (`L`) belong to
  the player at the bottom, which shows the playing song, the progress, repeat and volume; the
  same key or `Esc` goes back. `/` searches, `f` filters a list, `R` loads the queue saved on the
  server, and the log is in Settings › Troubleshooting. Lists have no frames any more, favorites
  are marked with ♥. `--tags` and `browse_mode` are gone: Artists browses by tags, Folders by
  folders; the key contexts are `global`, `list`, `browser`, `queue`, `playlists`, `search` and
  `settings`.
- Android: the bottom bar holds Albums, Artists, Songs, Genres and More, as in the other players;
  Local, Playlists, Folders, Podcasts, Shares, Bookmarks and Offline are under More. The albums page
  has the search field and Settings on top and its lists as chips (All, Random, Favorites, Top
  rated, Recently added, Recently played, Most played) instead of rows; the mini player floats
  above the bar.
- Android: the colours and type of the other players: near-black or white grounds, grey text,
  lavender only for what plays, what is chosen and the main button, and the font Figtree. Colours
  from the wallpaper are now off unless switched on in Settings › Appearance.
- Web player: a new look in the colours of the other players. The sidebar shows the album
  lists folded out below Albums (All, Random, Favorites, Top rated, Recently added, Recently
  played, Most played) and the new sections Songs (every song on the server, or the favorites)
  and Genres; queue and lyrics moved to the player bar, which also shuffles the queue. Album
  pages lead back to the list they were opened from, song rows show their actions only on hover
  and keep the rest (play next, playlist, rating) in a menu, and album lists filter by genre and
  decade and play random songs with Shuffle all.
- Web player: the settings are in groups beside the page, in the order of the other players
  (Playback, Visualizer, Appearance, Servers, Troubleshooting, About infrasonic), and a search
  field finds any setting by its name. Each setting is a row with its control on the right. The
  settings are kept in the format the other players share; earlier ones are taken over.

- Terminal player: `config.toml` holds the settings all players share. The cache size moves to
  `cache_mb` under `[offline]`, the language to `language` under `[appearance]`, and
  `save_queue_on_exit` is now `sync_queue`; files written before still load. Where nothing is
  set, ReplayGain is now `auto` and the cache 2 GB, as in the other players, and
  `theme = "light"` under `[appearance]` picks the light terminal theme.
- All players: the visualizer needs less of the processor. It computes the per-vertex motion of a
  preset for many points of the mesh at once (about a third less time for it, with the same
  picture) and keeps its graphics buffers from frame to frame instead of making new ones. Auto
  frame rate measures the presets again.
- Android: a large local library opens and updates faster: sorting its songs, albums, artists
  and folders by name now takes about half the time.
- Terminal player, Android: the error report tells how many plays wait to be scrobbled until the
  server is back, and the log how many were waiting when the server failed and when it took them.
- All players: the visualizer draws the lines of presets (waves, motion vectors, shape outlines)
  with the graphics chip instead of the processor. They look the same, and presets full of lines
  need up to seven times less of the processor, which on TVs decides whether they run smoothly.
  Auto measures the presets once more, so presets it passed over as too slow get another chance.
- All players: the error log counts a line that comes again right after itself instead of
  writing it again, and names the library a message of the graphics or audio code comes from. A
  visualizer on an older TV filled the whole log within minutes with the same few lines; now the
  report goes back hours.
- Android: on a TV, the player's button below the song opens the settings; pairing a phone moved
  there (Settings › Phone as remote › Pair phone). In the visualizer, ▼ on the remote skips the
  preset, as ⊘ does on a phone, and OK takes the skip back while the message shows; ▲ still opens
  the preset list.
- All players: switching to the next visualizer preset stutters less. In the terminal player and
  the Android app the next preset is prepared while the one before plays: its shaders are
  translated and built ahead of time, which was most of a switch on slow devices such as a Fire
  TV. All players keep the shaders they built last, so a preset shown again, and shaders many
  presets share, are not built again.
- Android: while the phone's relay for TVs runs, a TV without a server gets it as soon as the
  phone connects, and takes it without asking; there is no dialog on the phone or the TV any
  more. A TV with no usable server takes a server a paired phone hands it without asking, too.
- Android: the full preset collection stays as it was downloaded instead of being unpacked, so it
  takes about 30 MB of storage instead of about 110 MB.
- All players: the songs after the playing one are downloaded one at a time, once the playing
  song is in, so prefetching never competes with playback.
- All players: playback goes on through changes of the output device and through network drops;
  a broken download resumes where it stopped.
- Android: page transitions take 250 ms instead of 700 ms.
- All players: "Accept self-signed certificate" trusts exactly the certificate the server
  presented first, by its fingerprint, instead of turning off every TLS check; a new
  certificate has to be trusted by hand.
- All players: responses from the server are read only up to a size limit, so a broken or
  hostile server cannot exhaust memory, and errors no longer contain login data.
- Terminal player: the configuration file with credentials is private before anything is
  written to it.
- Web player: links from the server only count as links if they are http or https; a
  Content-Security-Policy allows only the player's own scripts, and the container image forbids
  framing the player.
- Android: the cover provider is no longer open to other apps, and the media session gives
  library, search and what plays only to trusted apps; others may only play, pause and skip.

### Removed

- Terminal player: `infrasonic-tui https://user:password@host` (STMPS's way to connect once
  without a profile) is gone, because the password ended up in the shell history and in the
  process list; started that way, it now says how to add the server instead:
  `infrasonic-tui --add-profile`, which keeps the password in the system keyring and no longer
  takes it from the URL typed at its prompt, where it showed on screen.

### Fixed

- All players: a server can no longer send ids that belong to the player (`local:…`, `local-…`,
  `radio:…`). Such ids made a player play a song of the local library, ask a paired phone or
  stream from an address the server chose; the client now leaves such items out of a list and
  refuses a single item with one. Internet radio stations play only from `http` and `https`
  addresses.
- All players: jumping back in an AAC or ALAC song (`.m4a`, `.mp4`) shortly before its end, once
  the player had read the whole song, plays on from there. Before, the song stopped with "could
  not decode audio: … no atom pending read".
- Desktop player: another group of the settings starts at the top instead of where the last one
  was scrolled to, and a group shown again is where it was left, while the settings stay open.
- Desktop player: after full screen on another screen, the window goes back where it stood.
- Android: a paired TV can no longer make the phone hold more than a TV's own limits: what it
  reports is cut to 10,000 songs and the usual lengths of titles, ids and error texts, a current
  song past the end of the queue counts as none, and a flood of messages waits on the TV instead
  of filling the phone's memory.
- All players: a song whose audio is damaged throughout (as in a copy that never finished, with
  zeros where the sound should be) is reported as damaged and skipped. Before, it ended at once
  without a word. The desktop player writes why a song was skipped to its log, so the error
  report shows it.
- Android on a TV: a server a paired phone hands over is taken without asking only from the
  phone that handed that profile first (the relay after the phone's address changed) or as the
  TV's very first server. Before, any paired phone, a guest's too, could point a profile the TV
  knew elsewhere or put its own server on a TV whose server had failed, without a question.
  The question names the phone, says when it would replace a server of the TV, and stays as it
  is while it shows. A phone's relay set up before this version is asked about once more.
- Desktop player: the sections in the side bar, Settings among them, leave the visualizer and show
  their page. Before, the page opened behind the visualizer, which stayed in front.
- Terminal player: covers are decoded only up to 8192 pixels a side and 256 MiB, like in the
  desktop player, so a small file that claims a huge picture cannot take the machine's memory.
- Desktop player: the menus in Settings for the song cache, loading ahead, the quality when
  downloading, ReplayGain, crossfade and the language show what was chosen. They kept showing
  the choice before (the song cache stayed at 2 GB, for one), although the new one was saved
  and used.
- Terminal player: error messages from a server are printed without control characters, so a
  hostile server cannot send the terminal escape sequences (window title, clipboard) through them,
  nor marks that turn the text around.
  All players keep at most 512 characters of a server's error message.
- Web player: the window title and the system's media controls show a song's title, artist and
  album without control characters or marks that turn the text around; Firefox and WebKit passed
  a hostile server's escape sequences on to them.
- Android app: a TV gets the relay or the music on the phone only after a tap on the phone, the
  first time for each TV; before, a newly paired TV got them at once. A pairing link from a QR
  code is taken only with an address of a home network, and a TV makes links only for one.
- Desktop player: "Measure this device again" in Settings › Visualizer says what it does: until
  the measuring begins, the next time the visualizer shows, the row says so, and while it
  measures, the visualizer says "Measuring this device …", as in the other players.
- Desktop, terminal and Android players: a server's redirects are followed only on the same
  address, or from `http` to `https` on the same host. A redirect to another host took the
  credentials along, also those in a form body, and one from `https` to `http` sent them in the
  clear past a pinned certificate.
- Desktop player: an artist's biography shows three lines until "Whole biography" shows all of it,
  and "Less" three lines again. Before, it always showed all of it.
- Web player: it does not start inside another site's frame, where that site could lay its page
  over the player's buttons; the container refused frames already, GitHub Pages did not. Its
  offline cache keeps only the player's own files, never the requests of a music server on the
  same host, whose addresses carry the credentials.
- Desktop player: the keyboard shortcuts work again right after a question with a text field, such as
  a playlist's name, is answered; before, they waited for a click into the window.
- Desktop player: "Check connection" shows the SHA-256 fingerprint of a self-signed server's
  certificate, as the Android app does, so it can be compared before the server is saved; someone
  in the middle of the first connection would show their own. Saving trusts the certificate shown
  (a new one shows it first, and saving again keeps it); another one when saving is refused.
- Desktop player: a song's buttons on hover (favorite, play next) sit at the end of its row, before
  its length, where the hearts of the favorites are, instead of in the middle of the row.
- Desktop player: resizing the window while the visualizer shows no longer leaves the window drawn
  at its old size, with errors in the log: the visualizer waits while the window takes its new size.
- Desktop player: the play button on an album's cover, and the buttons of a song, an artist or a
  server on hover, no longer flicker while the mouse moves over them.
- Desktop player: after seeking, the position no longer jumps back for a moment before it moves
  on.
- Android: on a TV, Settings opens with the focus on the chosen group's first setting instead of
  the list of groups; ◀ still leads to the groups.
- Terminal player: `crossfade_secs` and `download_bit_rate` from `config.toml` are used; before,
  songs played gaplessly and downloads came as they streamed.
- Web player: going back from an album to the album list shows the list as it was left, with
  every album loaded and at the same place; other pages open at the top. Album lists and Songs
  load more while scrolling instead of with a "More" button.
- Android: switching the theme to or from "System" no longer takes the app back to the albums
  and forgets the page it was on.
- Android, Web player: the visualizer no longer freezes for a moment at the first blend from
  one preset into the next (up to a second on a Mac): the blend's shaders are built ahead, on
  Android in the background while the preset before plays, in the web player when the
  visualizer starts. On Android the oscilloscope and the waterfall are also prepared in the
  background before they come up, instead of stalling their first frame.
- Terminal player, Android: playback no longer stops with "audio device lost" when the audio
  output goes away while paused, for example while another app or a call has the sound: the
  output is opened again when playback goes on. While playing, an output that fails again right
  after opening (as while Android switches between speaker, headphones and a call) gets a few
  seconds, with longer waits between the tries, before playback gives up.
- Terminal player, Android: plays are no longer lost while the server cannot be reached (offline,
  or answering with an error such as 502 Bad Gateway). They are kept on the device, up to
  100,000 of them, and sent later in the order they were played, each with the time it started:
  right after the next play, and otherwise again after 30 seconds, then after longer pauses up
  to 30 minutes, and at the next start.
- Android: visualizer presets show their own warp effect again on TV boxes and other devices
  whose graphics chip lacks independent blending (such as the VideoCore V): every preset fell
  back to the plain warp. Presets with motion vectors also no longer wait for the graphics chip
  every frame there.
- Android: the app starts quickly again with a long queue of local songs. It played the saved
  queue before it had loaded the local library, took every song for gone and skipped through
  all of them, which kept the app busy until Android reported it as not responding. The
  queue now plays from the song it stopped at, and the app handles a burst of changes at once
  instead of one by one.
- All players: songs that cannot be opened are skipped at most 20 in a row, then playback
  stops; a paused queue stays at the song instead of skipping.
- Android: the system's media controls may read the covers of what plays; Android refused
  them before.

- Android: tapping a song in a long list (more than 1000 songs, such as all local songs)
  plays it on the TV too, instead of failing with "at most 1000". The TV gets the song with
  up to 100 before it and the rest after it, up to 10000 songs: the song starts at once and
  the others follow piece by piece, while pause and skip still answer right away. Adding many
  songs to the TV's queue goes the same way. The TV's app needs this version to hold more than
  5000 songs.
- Android: a library folder inside another one (such as Music and Music/storage-0), or
  beside "All music on the device", no longer brings its songs in twice: each file counts once,
  in the outer folder.
- Android: the local library reads the tags, length and cover of WebM and Matroska audio
  (`.webm`, `.mka`, as yt-dlp saves them), and scans them quickly: they were taken for MP3,
  searched byte by byte for a second or two each and then showed without tags. A scan also
  shows how many files it has read of how many, instead of seeming to hang at the old number of
  songs. A broken AAC file can no longer make the scan hang.
- Android: a song dragged in the queue, or a preset in a list of your own, to the top or bottom
  edge scrolls the list along, so that it can be moved further than the screen shows.
- Android: a song without a cover no longer shows the cover of the song before, on the TV, in
  the player and in the mini player. A new song also drops the old cover while its own loads.
- Android: exporting the error report works on TVs such as the 1&1 TV Box, whose Android only
  pretends to have a save dialog and then says that no app is installed for it. Where there is no
  save dialog, the report now goes to the Download folder, where a file manager app can pass it
  on, and it can be copied to the clipboard.
- Android: on a TV, the remote reaches every button: Settings › Visualizer › Measure this device
  again, the jukebox's "Send my queue to the jukebox", and the buttons inside a row, which ▶ now
  goes to (★ and ⊘ in the preset browser, remove and move in the queue, edit and delete of a
  server, a song's menu); ◀ leads back to the row.
- Android: the relay for TVs stays switched on after an update of the app and after a restart
  of the phone; before, it was off again and the TV lost the server.
- All players: seeking in a song no longer throws away the next song that was already being
  loaded. Before, the next song was fetched again after every seek (and converted again by the
  server), and when it streamed, it was sometimes not kept in the cache.
- All players: songs that the server converts to a lower bit rate while it sends them (the
  bit rate limit for streaming) no longer end early with Navidrome, and the copy kept in the
  cache is whole; before, Navidrome cut them where its estimate of their length ended, and a
  phone passed such a cut copy on to its TV. Opus and Vorbis songs also start sooner.
- All players: Opus songs decode about twelve times faster. On a slow device, such as a Fire TV,
  decoding took longer than the song and the sound dropped out about every second.
- All players: an Ogg song (Opus, Vorbis) whose file ends early, e.g. a download the server cut
  short, plays as far as it goes; before, it was skipped at once ("unexpected end of file").
- Android: the visualizer works on devices where it cannot use Vulkan (seen on a Fire TV): it
  tries Vulkan and OpenGL ES one after the other, so that the first no longer keeps the screen
  from the second, and where neither can draw, it stays dark instead of failing.
- Android: while the phone plays on a TV that plays nothing (no server yet, an empty queue, or
  still connecting), the bar above the tabs shows the TV, opens the player and disconnects from
  the TV with one tap; before, there was no way to the player then. What played on the phone
  goes over once the TV has a server, also when it gets the phone's server or relay only then;
  before, the TV said it had no server and the queue was lost.
- Android: turning "Download favorites" off and on while songs were downloading no longer shows
  one "already downloading" message after another; each song downloads once, and turning the
  setting off takes the favorites still waiting out of the queue. Songs that cannot be downloaded
  are counted in one notification instead of a message each.
- Android: a new message replaces the one shown, with a button to close it, instead of waiting
  behind it.
- Terminal player and Android: downloads for offline use pause while a song is loaded for
  playback, so that songs not downloaded yet play without waiting behind them.
- All players: seeking into the last moment of a song goes on with the next one instead of
  stopping with "requested seek timestamp is out-of-range".
- Terminal player and Android: songs from Navidrome downloaded for offline use or loaded ahead
  with a bit rate limit are no longer cut off or fail; Navidrome cut a song it converted off
  where its estimated length ended.
- Android: the download notification shows the progress also when the downloads start while
  the app is in the background.
- Web player: scrobbling follows the rules of the other players: skipping ahead in a song no
  longer counts as listening to it, a song of unknown length counts after four minutes, and the
  play is sent with the time the song started.
- Web player: a song whose server has empty synchronised lyrics besides other lyrics shows those
  instead of none.
- Web player: a preset collection that holds one file twice in place of a missing one is no
  longer taken as complete.
- All players: a song that does not end, or one larger than 2 GB (512 MB on 32-bit phones), stops
  with an error instead of filling the memory until the player is killed; a cached or pinned
  download stops there too instead of filling the disk.
- Web player: songs are read in pieces up to 512 MB and those in memory take at most 1 GB
  together (each song once, no longer a second copy for playing), so that large hi-res files no
  longer bring the player down.
- All players: the song cache no longer mixes up two songs whose long ids begin alike, and a song
  downloaded in two qualities at once no longer ends up damaged in the cache.
- Android: after switching to another server, the position in a long song of the old one stays
  with that server instead of going to the new one.
- Android: synchronised lyrics with an offset from the server now appear sooner for a positive
  offset, as the OpenSubsonic API says and the other players do, instead of later; absurd time
  stamps in lyrics no longer turn into nonsense times.
- Android: tapping the open tab again goes back to its first page, and there to the top of its
  list; the tab stays marked on the pages opened from it. Right after the first setup, Back no
  longer goes through every tab opened before.
- Android: with the full preset collection installed, the app no longer offers to download it
  again at every start.
- All players: a paused player stays paused when the output device goes away, and pause works
  again at once; the Android app no longer hangs on "buffering" when a Bluetooth speaker is
  switched off.
- All players: when the output device goes away during playback, the new one goes on exactly
  where the old one stopped, instead of repeating the last moment.
- Android: playback no longer crashes the app when it starts.
- Android: the library loads after the first setup and at every start, instead of staying on
  "not connected".
- Android: saving the first server no longer leaves the app on "Connecting" for good.
- Android: the version code of the GitHub build counts every commit again, so the update check
  offers new builds.
- Android: covers of different servers with the same id no longer mix up.
- Android: the visualizer fills the whole screen on phones with a notch or camera hole instead of
  leaving a black bar at the top; its texts and buttons stay clear of the notch.
- Web player: when the browser's graphics fail while the visualizer plays (after the computer
  slept, the graphics driver reset or the browser restarted its GPU process), the visualizer
  opens them again by itself and goes on with the next preset, instead of asking to reload the
  page. Only if that fails three times within a minute does it still ask.
- Web player: changing a visualizer setting or moving the visualizer between the player bar and
  its page no longer reads all presets again and starts the picture anew.

### Security

- Android app: the relay for TVs listens only once the phone handed it to a paired TV over
  their authenticated connection, and then only on the phone's address in that network. It
  takes TLS only from that TV (for IPv6 from its network) and closes when the phone leaves the
  Wi-Fi, also behind a VPN. Switched on in a hotel's or a train's Wi-Fi, nothing listens until
  a TV of the phone's is reached there. A TV that plays through the relay while the phone is not
  connected to it gets it again once the phone connects to it.
- Android app: the phone looks for TVs, connects to them and opens the relay only in known Wi-Fi
  networks (Settings › Devices › Known Wi-Fi networks). Pairing adds the Wi-Fi it happens in; in
  any other one "Play on …" asks first: remember it, allow it until the phone leaves it, or not.
  Until then the phone sends nothing there, not even a search for TVs, and nothing on mobile
  data. A Wi-Fi is known by its name, for which Android needs the location permission; the app
  explains this before Android asks, and without it the phone asks in every Wi-Fi. The relay
  reads the name in the background while it runs, so that it finds a known Wi-Fi again after it
  dropped.

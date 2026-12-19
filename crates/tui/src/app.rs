// SPDX-License-Identifier: GPL-3.0-only
//! Application state and the event loop.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crossterm::event::{Event as TermEvent, KeyEvent, KeyEventKind, MouseButton, MouseEventKind};
use futures::StreamExt;
use infrasonic_core::diagnostics::{self, format_time, now_ms};
use infrasonic_core::engine::{Command, Event, PlayState, RepeatMode, Snapshot};
use infrasonic_core::local::LocalLibrary;
use infrasonic_core::offline::{Downloads, Run};
use infrasonic_core::settings::Section;
use infrasonic_core::{Config, Session, SessionEvent, is_local, is_local_item};
use infrasonic_subsonic::{Child, Playlist, PlaylistUpdate, StarTarget};
use ratatui::layout::Rect;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::cover::Cover;
use crate::entry::{Entry, fmt_time};
use crate::keys::{Action, Context, Keymap};
use crate::list::{ListLike, ListView};
use crate::logging::LogBuffer;
use crate::media::{Media, MediaAction};
use crate::pages::browser::{Browser, Root, RootPage};
use crate::pages::logpage::LogPage;
use crate::pages::lyrics::LyricsPage;
use crate::pages::playlists::PlaylistsPage;
use crate::pages::queue::QueuePage;
use crate::pages::search::SearchPage;
use crate::pages::settings::SettingsPage;
use crate::palette::PaletteItem;
use crate::t;

/// What the main area shows: a section (NAV-structure), or one of the views that are not
/// sections: search, the player's queue and lyrics (NAV-player), settings (NAV-settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Section(Section),
    Search,
    Queue,
    Lyrics,
    Settings,
}

impl View {
    pub fn context(self) -> Option<Context> {
        match self {
            Self::Section(Section::Playlists) => Some(Context::Playlists),
            Self::Section(_) => Some(Context::Browser),
            Self::Queue => Some(Context::Queue),
            Self::Search => Some(Context::Search),
            Self::Settings => Some(Context::Settings),
            Self::Lyrics => None,
        }
    }
}

/// The sections the terminal player has, of those in `Section::ALL`.
pub const SECTIONS: [Section; 9] = [
    Section::Albums,
    Section::Artists,
    Section::Songs,
    Section::Genres,
    Section::Playlists,
    Section::Folders,
    Section::Local,
    Section::Bookmarks,
    Section::Offline,
];

/// The name of a section, as every player calls it.
pub fn section_name(s: Section) -> &'static str {
    match s {
        Section::Albums => t!("nav.albums"),
        Section::Artists => t!("nav.artists"),
        Section::Songs => t!("nav.songs"),
        Section::Genres => t!("nav.genres"),
        Section::Playlists => t!("nav.playlists"),
        Section::Folders => t!("nav.folders"),
        Section::Local => t!("nav.local"),
        Section::Podcasts => t!("nav.podcasts"),
        Section::Radio => t!("nav.radio"),
        Section::Shares => t!("nav.shares"),
        Section::Bookmarks => t!("nav.bookmarks"),
        Section::Offline => t!("nav.offline"),
    }
}

/// How songs go into the queue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Enqueue {
    /// Replace the queue and start playing at this index.
    Replace(usize),
    /// Replace the queue and start at this index and position (seconds).
    ReplaceAt(usize, f64),
    Append,
    Next,
}

/// Results of background work.
#[derive(Debug)]
pub enum Msg {
    BrowserRoot {
        section: Section,
        token: u64,
        offset: u32,
        result: Result<RootPage, String>,
    },
    BrowserDir {
        section: Section,
        id: String,
        result: Result<Vec<Entry>, String>,
    },
    Playlists(Result<Vec<Playlist>, String>),
    PlaylistEntries {
        id: String,
        result: Result<Vec<Child>, String>,
    },
    Search {
        query: String,
        result: Result<infrasonic_subsonic::SearchResult3, String>,
    },
    Songs {
        how: Enqueue,
        result: Result<Vec<Child>, String>,
    },
    /// Songs to add to a playlist (opens the picker).
    PickPlaylist(Result<Vec<Child>, String>),
    /// Songs to download for offline use.
    Pin(Result<Vec<Child>, String>),
    /// The starred songs, to keep offline.
    Favorites(Result<Vec<Child>, String>),
    /// The downloads ran until none was left, or the server went away.
    Downloaded(Run),
    Starred {
        target: StarTarget,
        starred: bool,
    },
    Rated {
        id: String,
        rating: u8,
    },
    /// The local library was loaded and its folders scanned: the number of songs.
    LocalScanned(Result<usize, String>),
    Lyrics {
        id: String,
        result: Result<infrasonic_core::lyrics::Lyrics, String>,
    },
    Info(String),
    Error(String),
    Cover(crate::cover::CoverMsg),
    Media(MediaAction),
}

/// Text prompts.
#[derive(Debug, Clone, PartialEq)]
pub enum PromptAction {
    NewPlaylist {
        songs: Vec<String>,
    },
    SaveQueue,
    /// Albums of a year or a range of years (`1990-1999`).
    Years,
    /// A folder for the local library, or one inside it to leave out.
    AddFolder {
        exclude: bool,
    },
}

/// Questions that need a yes.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfirmAction {
    DeletePlaylist {
        id: String,
    },
    OverwritePlaylist {
        id: String,
    },
    LoadServerQueue,
    ClearCache,
    /// The song cache set to "off", which deletes what it holds.
    CacheOff,
}

/// An entry of the playlist picker.
#[derive(Debug, Clone, PartialEq)]
pub enum PickerItem {
    New,
    Existing(Playlist),
}

impl crate::list::Filterable for PickerItem {
    fn filter_text(&self) -> String {
        match self {
            Self::New => t!("picker.new").to_string(),
            Self::Existing(p) => p.name.clone(),
        }
    }
}

impl crate::list::Filterable for String {
    fn filter_text(&self) -> String {
        self.clone()
    }
}

/// Modal windows on top of the page.
#[derive(Debug)]
pub enum Overlay {
    Help {
        scroll: u16,
    },
    Prompt {
        title: String,
        input: String,
        action: PromptAction,
    },
    Confirm {
        text: String,
        action: ConfirmAction,
    },
    PlaylistPicker {
        songs: Vec<String>,
        list: ListView<PickerItem>,
    },
    /// All actions and commands, filtered as you type.
    Palette {
        input: String,
        list: ListView<PaletteItem>,
    },
    /// Waiting for a digit 0–5.
    Rate {
        id: String,
        name: String,
    },
    ProfilePicker {
        list: ListView<String>,
    },
    /// The equalizer; `row` 0 is the preamp, the bands follow.
    Equalizer {
        row: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

/// The whole UI state.
#[derive(Debug)]
pub struct App {
    pub session: Arc<Session>,
    tx: UnboundedSender<Msg>,
    busy: Arc<AtomicUsize>,
    /// The configuration file as loaded and changed in Settings.
    pub config: Config,
    /// Where changes are saved; `None` keeps them for this run.
    pub config_path: Option<PathBuf>,
    pub keys: Keymap,
    pub view: View,
    /// The section shown last, where the other views go back to.
    pub section: Section,
    pub browsers: HashMap<Section, Browser>,
    pub queue: QueuePage,
    pub playlists: PlaylistsPage,
    pub search: SearchPage,
    pub log: LogPage,
    pub lyrics: LyricsPage,
    pub settings: SettingsPage,
    /// The music in the folders of `config.local`.
    pub local: Option<Arc<LocalLibrary>>,
    pub local_scanning: bool,
    pub overlay: Option<Overlay>,
    pub status: Option<Status>,
    pub snap: Snapshot,
    pub quit: bool,
    /// Set when the user picked another server profile; the caller reconnects.
    pub switch_to: Option<String>,
    pub profiles: Vec<String>,
    /// Directory with theme files, for `:theme`.
    pub themes_dir: Option<std::path::PathBuf>,
    pub redraw_all: bool,
    pub spinner_frame: usize,
    /// Screen areas of the last frame, for the mouse.
    pub tab_areas: Vec<(Section, Rect)>,
    pub progress_area: Rect,
    last_click: Option<(Instant, u16, u16)>,
    pub cover: Cover,
    media: Option<Media>,
    /// The songs waiting to be kept offline; `None` without a cache.
    pub downloads: Option<Arc<Downloads>>,
    downloading: bool,
}

impl App {
    pub fn new(
        session: Arc<Session>,
        config: Config,
        log: LogBuffer,
        cover: Cover,
        local: Option<Arc<LocalLibrary>>,
    ) -> (Self, UnboundedReceiver<Msg>) {
        let (tx, rx) = unbounded_channel();
        let snap = session.snapshot();
        if let Some(l) = &local {
            session.set_local_files(Some(l.clone()));
        }
        let app = Self {
            session,
            tx,
            busy: Arc::new(AtomicUsize::new(0)),
            config,
            config_path: None,
            keys: Keymap::default(),
            view: View::Section(Section::Albums),
            section: Section::Albums,
            browsers: HashMap::new(),
            queue: QueuePage::default(),
            playlists: PlaylistsPage::default(),
            search: SearchPage::default(),
            log: LogPage::new(log),
            lyrics: LyricsPage::default(),
            settings: SettingsPage::default(),
            local,
            local_scanning: false,
            overlay: None,
            status: None,
            snap,
            quit: false,
            switch_to: None,
            profiles: Vec::new(),
            themes_dir: None,
            redraw_all: false,
            spinner_frame: 0,
            tab_areas: Vec::new(),
            progress_area: Rect::default(),
            last_click: None,
            cover,
            media: None,
            downloads: None,
            downloading: false,
        };
        (app, rx)
    }

    pub fn set_media(&mut self, m: Media) {
        self.media = Some(m);
    }

    /// Use a key map (with the user's overrides); its warnings go to the log.
    pub fn set_keymap(&mut self, keys: Keymap) {
        for w in &keys.warnings {
            tracing::warn!("{w}");
        }
        if let Some(w) = keys.warnings.first() {
            let w = w.clone();
            self.error(w);
        }
        self.keys = keys;
    }

    /// A sender for messages into the app (media keys use it).
    pub fn sender(&self) -> UnboundedSender<Msg> {
        self.tx.clone()
    }

    /// Initial loads.
    pub fn start(&mut self) {
        self.local_scan();
        if !self.session.is_online() {
            self.info(t!("status.offline"));
            let sections = self.sections();
            if let Some(s) = sections
                .iter()
                .find(|s| **s == Section::Offline)
                .or(sections.first())
            {
                self.goto(*s);
            }
            return;
        }
        if let Some(s) = self.sections().first() {
            self.goto(*s);
        }
        self.playlists_load();
        // Songs that failed last time are tried again.
        if let Some(d) = &self.downloads {
            d.retry();
        }
        self.download();
        self.keep_favorites();
        if self.config.playback.sync_queue && self.snap.queue.is_empty() {
            let s = self.session.clone();
            self.spawn(async move {
                match s.load_play_queue().await {
                    Ok(0) => Msg::Info(t!("status.connected").into()),
                    Ok(n) => Msg::Info(t!("status.restored_queue", n = n)),
                    Err(e) => Msg::Error(t!("error.load_server_queue", e = e)),
                }
            });
        }
    }

    /// Number of background requests in flight.
    pub fn busy(&self) -> usize {
        self.busy.load(Ordering::Relaxed)
    }

    /// Run `fut` in the background and feed its result back as a message.
    pub fn spawn<F>(&self, fut: F)
    where
        F: Future<Output = Msg> + Send + 'static,
    {
        let tx = self.tx.clone();
        let busy = self.busy.clone();
        busy.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(async move {
            let m = fut.await;
            busy.fetch_sub(1, Ordering::Relaxed);
            let _ = tx.send(m);
        });
    }

    pub fn info(&mut self, text: impl Into<String>) {
        let text = text.into();
        tracing::info!("{text}");
        self.status = Some(Status {
            text,
            error: false,
            at: Instant::now(),
        });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        let text = text.into();
        tracing::warn!("{text}");
        self.status = Some(Status {
            text,
            error: true,
            at: Instant::now(),
        });
    }

    pub fn send(&self, cmd: Command) {
        self.session.send(cmd);
    }

    // ---------------------------------------------------------------- queueing

    /// Put songs into the queue.
    pub fn enqueue(&mut self, songs: Vec<Child>, how: Enqueue) {
        let songs: Vec<Child> = songs.into_iter().filter(|c| !c.is_dir).collect();
        if songs.is_empty() {
            self.error(t!("error.nothing_to_play"));
            return;
        }
        let n = songs.len();
        match how {
            Enqueue::Replace(start) => {
                self.session.play_songs(&songs, start);
                self.info(t!("status.playing_n", n = n));
            }
            Enqueue::ReplaceAt(start, position) => {
                let tracks = songs
                    .iter()
                    .map(infrasonic_core::track_from_child)
                    .collect();
                self.send(Command::SetQueue {
                    tracks,
                    start,
                    position,
                    play: true,
                });
                self.info(t!("status.resuming", time = fmt_time(position)));
            }
            Enqueue::Append => {
                self.session.enqueue(&songs);
                self.info(t!("status.added_n", n = n));
            }
            Enqueue::Next => {
                self.session.enqueue_next(&songs);
                self.info(t!("status.next_n", n = n));
            }
        }
    }

    /// Expand an entry to songs in the background, then queue them.
    pub fn enqueue_entry(&mut self, entry: Entry, how: Enqueue) {
        if let Entry::Song(c) = entry {
            self.enqueue(vec![*c], how);
            return;
        }
        let s = self.session.clone();
        let local = self.local.clone();
        self.info(t!("status.loading", name = entry.name()));
        self.spawn(async move {
            Msg::Songs {
                how,
                result: entry.songs(&s, local.as_deref()).await,
            }
        });
    }

    /// Star or unstar in the background. Items of the local library keep their favourite here.
    pub fn toggle_star(&mut self, target: StarTarget, currently: bool) {
        let ids = || {
            target
                .ids
                .iter()
                .chain(&target.album_ids)
                .chain(&target.artist_ids)
        };
        if let Some(l) = self.local.clone()
            && ids().any(|id| is_local_item(id))
        {
            for id in ids() {
                if let Err(e) = l.set_favorite(id, !currently) {
                    self.error(t!("error.star", e = e));
                    return;
                }
            }
            self.on_starred(&target, !currently);
            return;
        }
        let s = self.session.clone();
        self.spawn(async move {
            match s.set_starred(&target, !currently).await {
                Ok(starred) => Msg::Starred { target, starred },
                Err(e) => Msg::Error(t!("error.star", e = e)),
            }
        });
    }

    fn on_starred(&mut self, target: &StarTarget, starred: bool) {
        let ids: Vec<&String> = target
            .ids
            .iter()
            .chain(&target.album_ids)
            .chain(&target.artist_ids)
            .collect();
        for id in &ids {
            self.session.mark_track_starred(id, starred);
        }
        let apply = |e: &mut Entry| {
            if ids.iter().any(|i| *i == e.id()) {
                e.set_starred(starred);
            }
        };
        self.for_each_entry(apply);
        self.info(if starred {
            t!("status.starred")
        } else {
            t!("status.unstarred")
        });
        self.keep_favorites();
    }

    fn for_each_entry(&mut self, mut f: impl FnMut(&mut Entry)) {
        for b in self.browsers.values_mut() {
            b.for_each_entry(&mut f);
        }
        self.search.for_each_entry(&mut f);
        self.playlists.for_each_entry(&mut f);
    }

    /// Ask for a rating of `id`.
    pub fn rate(&mut self, id: String, name: String) {
        if is_local_item(&id) {
            self.error(t!("error.local"));
            return;
        }
        self.overlay = Some(Overlay::Rate { id, name });
    }

    fn set_rating(&mut self, id: String, rating: u8) {
        let s = self.session.clone();
        self.spawn(async move {
            match s.client().set_rating(&id, rating).await {
                Ok(()) => Msg::Rated { id, rating },
                Err(e) => Msg::Error(t!("error.rate", e = e)),
            }
        });
    }

    fn on_rated(&mut self, id: &str, rating: u8) {
        let r = (rating > 0).then_some(rating);
        self.for_each_entry(|e| {
            if let Entry::Song(c) = e
                && c.id == id
            {
                c.user_rating = r;
            }
        });
        if let Some(e) = self.snap.queue.iter().find(|e| e.track.id == id) {
            let mut t = e.track.clone();
            t.rating = r;
            self.send(Command::UpdateTrack(t));
        }
        self.info(if rating == 0 {
            t!("status.rating_removed").to_string()
        } else {
            t!("status.rated", n = rating)
        });
    }

    /// Download songs for offline use.
    pub fn pin_songs(&mut self, songs: Vec<Child>) {
        let songs: Vec<Child> = songs
            .into_iter()
            .filter(|c| !c.is_dir && !is_local(&c.id))
            .collect();
        if songs.is_empty() {
            self.error(t!("error.local"));
            return;
        }
        let (Some(d), Some(cache)) = (&self.downloads, self.session.cache()) else {
            self.error(t!("error.no_store"));
            return;
        };
        d.add(songs, &cache);
        let n = d.state().songs.len();
        self.info(t!("status.pinning", n = n));
        self.download();
    }

    /// Work off the download queue, unless that runs already.
    fn download(&mut self) {
        let Some(d) = self.downloads.clone() else {
            return;
        };
        if self.downloading || d.is_empty() {
            return;
        }
        self.downloading = true;
        let s = self.session.clone();
        self.spawn(async move { Msg::Downloaded(d.run(&s, true, &|| {}).await) });
    }

    fn downloaded(&mut self, run: Run) {
        self.downloading = false;
        let Some(d) = &self.downloads else {
            return;
        };
        let state = d.state();
        if run == Run::Retry {
            self.error(t!("error.wait_downloads", n = state.songs.len()));
        } else if state.failed > 0 {
            self.error(t!("error.downloads_failed", n = state.failed));
        } else if state.done > 0 {
            self.info(t!("status.pinned_all"));
        }
        // Songs queued meanwhile.
        self.download();
    }

    /// With `offline.auto_favorites`, keep the starred songs offline.
    pub(crate) fn keep_favorites(&mut self) {
        if !self.config.offline.auto_favorites || self.downloads.is_none() {
            return;
        }
        let s = self.session.clone();
        self.spawn(async move {
            let r = s.client().get_starred2().await;
            Msg::Favorites(r.map(|r| r.song).map_err(|e| e.to_string()))
        });
    }

    fn favorites_loaded(&mut self, songs: Vec<Child>) {
        if let (Some(d), Some(cache)) = (&self.downloads, self.session.cache()) {
            d.keep_favorites(songs, &cache);
            self.download();
        }
    }

    /// Pin what an entry stands for (an album, a folder, a song).
    pub fn pin_entry(&mut self, entry: Entry) {
        if let Entry::Song(c) = entry {
            self.pin_songs(vec![*c]);
            return;
        }
        let s = self.session.clone();
        let local = self.local.clone();
        self.spawn(async move { Msg::Pin(entry.songs(&s, local.as_deref()).await) });
    }

    /// Open the playlist picker for these songs.
    pub fn pick_playlist(&mut self, songs: Vec<String>) {
        let songs: Vec<String> = songs.into_iter().filter(|id| !is_local(id)).collect();
        if songs.is_empty() {
            self.error(t!("error.local"));
            return;
        }
        let mut items = vec![PickerItem::New];
        items.extend(
            self.playlists
                .lists
                .items()
                .iter()
                .cloned()
                .map(PickerItem::Existing),
        );
        self.overlay = Some(Overlay::PlaylistPicker {
            songs,
            list: ListView::new(items),
        });
    }

    fn add_to_playlist(&mut self, playlist: Playlist, songs: Vec<String>) {
        let s = self.session.clone();
        self.spawn(async move {
            let update = PlaylistUpdate {
                add_song_ids: songs.clone(),
                ..Default::default()
            };
            match s.client().update_playlist(&playlist.id, &update).await {
                Ok(()) => Msg::Info(t!(
                    "status.added_to_playlist",
                    n = songs.len(),
                    name = playlist.name
                )),
                Err(e) => Msg::Error(t!("error.update_playlist", name = playlist.name, e = e)),
            }
        });
        self.playlists.mark_dirty(None);
    }

    /// Save a bookmark at the current position of the playing song.
    fn bookmark_playing(&mut self) {
        let Some(cur) = &self.snap.current else {
            self.error(t!("error.nothing_playing"));
            return;
        };
        let id = cur.track.id.clone();
        let pos = self.snap.position;
        let s = self.session.clone();
        self.spawn(async move {
            match s
                .client()
                .create_bookmark(&id, (pos * 1000.0) as u64, None)
                .await
            {
                Ok(()) => Msg::Info(t!("status.bookmarked", time = fmt_time(pos))),
                Err(e) => Msg::Error(t!("error.bookmark", e = e)),
            }
        });
        if let Some(b) = self.browsers.get_mut(&Section::Bookmarks) {
            b.reset();
        }
    }

    /// Write the error report for the developer next to the log file: the system, the server, the
    /// playback settings and the log, of earlier runs too; without paths if the settings say so.
    pub(crate) fn export_log(&mut self) {
        let journal = &self.log.buffer;
        let dir = journal
            .file()
            .and_then(|f| f.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let stamp = format_time(now_ms()).replace([' ', ':'], "-");
        let path = dir.join(format!("infrasonic-report-{}.txt", &stamp[..19]));
        let text = diagnostics::report(
            &self.about(),
            &[("Log", &journal.text())],
            self.config.troubleshooting.anonymize_file_names,
        );
        match std::fs::write(&path, text) {
            Ok(()) => self.info(t!("status.log_exported", path = path.display())),
            Err(e) => self.error(t!("error.export_log", e = e)),
        }
    }

    /// What the error report is about.
    fn about(&self) -> String {
        let server = if self.session.is_online() {
            diagnostics::server(self.session.server_info())
        } else {
            "offline".into()
        };
        let p = &self.config.playback;
        let streaming = match p.max_bit_rate {
            0 => "original files".into(),
            k => format!("{k} kbit/s {}", p.format),
        };
        format!(
            "App: infrasonic {} (terminal player)\nSystem: {} {}\nTerminal: {}\nServer: {server}\n\
             Scrobbles: {}\nStreaming: {streaming}\nCache: {} MB, {} songs ahead\nOutput: {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::env::var("TERM").unwrap_or_default(),
            self.session.scrobbles_waiting(),
            self.config.offline.cache_mb,
            p.preload_songs,
            p.device.as_deref().unwrap_or("default"),
        )
    }

    /// Albums of the years `from` to `to`, in the Albums section.
    pub fn open_years(&mut self, from: i32, to: i32) {
        self.goto(Section::Albums);
        self.browser_show(Section::Albums, Root::Years { from, to });
    }

    /// Write the configuration file, after a change in Settings.
    pub fn save_config(&mut self) {
        if let Some(path) = &self.config_path
            && let Err(e) = self.config.save(path)
        {
            self.error(e.to_string());
        }
    }

    /// Load the local library and bring it up to date with its folders, in the background.
    pub fn local_scan(&mut self) {
        let Some(l) = self.local.clone() else {
            return;
        };
        if self.local_scanning {
            return;
        }
        self.local_scanning = true;
        let folders = self.config.local.clone();
        self.spawn(async move {
            let r = tokio::task::spawn_blocking(move || {
                l.load()?;
                if !folders.folders.is_empty() {
                    l.scan_folders(&folders.folders, &folders.excluded)?;
                }
                Ok::<_, infrasonic_core::local::Error>(l.len())
            })
            .await;
            Msg::LocalScanned(match r {
                Ok(r) => r.map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            })
        });
    }

    fn local_scanned(&mut self, r: Result<usize, String>) {
        self.local_scanning = false;
        match r {
            Ok(n) if !self.config.local.folders.is_empty() => {
                tracing::info!("local library: {n} songs")
            }
            Ok(_) => {}
            Err(e) => self.error(t!("error.local_scan", e = e)),
        }
        if let Some(b) = self.browsers.get_mut(&Section::Local) {
            b.reset();
            if self.view == View::Section(Section::Local) {
                self.browser_load_root(Section::Local);
            }
        }
    }

    // ---------------------------------------------------------------- events

    /// Handle a terminal event.
    pub fn on_terminal(&mut self, ev: TermEvent) {
        match ev {
            TermEvent::Key(k) if k.kind != KeyEventKind::Release => self.on_key(k),
            TermEvent::Mouse(m) if self.config.ui.mouse => self.on_mouse(m),
            TermEvent::Resize(..) => self.redraw_all = true,
            _ => {}
        }
    }

    pub fn on_key(&mut self, k: KeyEvent) {
        if self.overlay.is_some() {
            self.overlay_key(k);
            return;
        }
        if self.view == View::Search && self.search.editing {
            self.search_input_key(k);
            return;
        }
        if let Some(list) = self.focused_list()
            && list.filtering()
        {
            use crossterm::event::KeyCode;
            match k.code {
                KeyCode::Esc => list.end_filter(false),
                KeyCode::Enter => list.end_filter(true),
                KeyCode::Backspace => list.filter_pop(),
                KeyCode::Up => list.move_by(-1),
                KeyCode::Down => list.move_by(1),
                KeyCode::Char(c) => list.filter_push(c),
                _ => {}
            }
            return;
        }
        if let Some(a) = self.keys.lookup(&k, &self.contexts()) {
            self.action(a);
        }
    }

    /// Contexts of the current page, most specific first.
    pub fn contexts(&self) -> Vec<Context> {
        let mut contexts = Vec::with_capacity(3);
        contexts.extend(self.view.context());
        contexts.push(Context::List);
        contexts.push(Context::Global);
        contexts
    }

    /// Perform an action from a key binding.
    pub fn action(&mut self, a: Action) {
        let step = f64::from(self.config.playback.seek_step.max(1));
        match a {
            Action::Quit => self.quit = true,
            Action::Help => self.overlay = Some(Overlay::Help { scroll: 0 }),
            Action::Palette => self.open_palette(),
            Action::Page(i) => {
                if let Some(s) = self.sections().get(usize::from(i)) {
                    self.goto(*s);
                }
            }
            Action::NextPage | Action::PrevPage => {
                let sections = self.sections();
                let n = sections.len();
                if n > 0 {
                    let i = sections.iter().position(|s| *s == self.section);
                    let j = match (i, a == Action::NextPage) {
                        (None, _) => 0,
                        (Some(i), true) => (i + 1) % n,
                        (Some(i), false) => (i + n - 1) % n,
                    };
                    self.goto(sections[j]);
                }
            }
            Action::Equalizer => self.open_equalizer(),
            Action::Search => {
                self.view = View::Search;
                self.search.editing = true;
            }
            Action::Queue | Action::Lyrics | Action::Settings => {
                let view = match a {
                    Action::Queue => View::Queue,
                    Action::Lyrics => View::Lyrics,
                    _ => View::Settings,
                };
                if self.view == view {
                    self.goto(self.section);
                } else {
                    self.show(view);
                }
            }
            Action::TogglePause => {
                if self.snap.state == PlayState::Stopped && !self.snap.queue.is_empty() {
                    self.send(Command::Play);
                } else {
                    self.send(Command::TogglePause);
                }
            }
            Action::Stop => self.send(Command::Stop),
            Action::Next => self.send(Command::Next),
            Action::Previous => self.send(Command::Previous),
            Action::SeekForward => self.send(Command::SeekBy(step)),
            Action::SeekBack => self.send(Command::SeekBy(-step)),
            Action::VolumeUp => self.send(Command::SetVolume(
                self.snap.volume.saturating_add(5).min(100),
            )),
            Action::VolumeDown => self.send(Command::SetVolume(self.snap.volume.saturating_sub(5))),
            Action::CycleRepeat => self.send(Command::SetRepeat(self.snap.repeat.cycle())),
            Action::AddRandom => {
                let s = self.session.clone();
                let n = self.config.playback.random_songs.max(1);
                self.spawn(async move {
                    Msg::Songs {
                        how: Enqueue::Append,
                        result: s
                            .client()
                            .get_random_songs(n, None)
                            .await
                            .map_err(|e| e.to_string()),
                    }
                });
            }
            Action::Scan => {
                let s = self.session.clone();
                self.spawn(async move {
                    match s.client().start_scan().await {
                        Ok(_) => Msg::Info(t!("status.scan_started").into()),
                        Err(e) => Msg::Error(t!("error.scan", e = e)),
                    }
                });
            }
            Action::StarPlaying => {
                if let Some(cur) = &self.snap.current {
                    let t = &cur.track;
                    self.toggle_star(StarTarget::id(t.id.clone()), t.starred);
                }
            }
            Action::Bookmark => self.bookmark_playing(),
            Action::SwitchProfile => self.open_profile_picker(),
            Action::Redraw => self.redraw_all = true,
            Action::ExportLog => self.export_log(),
            Action::Up => self.with_list(|l| l.move_by(-1)),
            Action::Down => self.with_list(|l| l.move_by(1)),
            Action::PageUp => self.with_list(|l| l.move_by(-l.page())),
            Action::PageDown => self.with_list(|l| l.move_by(l.page())),
            Action::Top => self.with_list(|l| l.top()),
            Action::Bottom => self.with_list(|l| l.bottom()),
            Action::Filter => self.with_list(|l| l.begin_filter()),
            Action::Back => {
                if let Some(l) = self.focused_list()
                    && l.has_filter()
                {
                    l.end_filter(false);
                } else {
                    self.page_action(Action::Back);
                }
            }
            other => self.page_action(other),
        }
        if self.view == View::Lyrics && a.is_navigation() {
            self.lyrics.follow = false;
        }
    }

    fn with_list(&mut self, f: impl FnOnce(&mut dyn ListLike)) {
        if let Some(l) = self.focused_list() {
            f(l);
        }
    }

    fn page_action(&mut self, a: Action) {
        // Back from a view that is not a section goes to the section shown last.
        let back = a == Action::Back || (a == Action::Left && self.view == View::Queue);
        match self.view {
            View::Section(Section::Playlists) => self.playlists_action(a),
            View::Section(s) => self.browser_action(s, a),
            View::Queue if back => self.goto(self.section),
            View::Queue => self.queue_action(a),
            View::Search if back => self.goto(self.section),
            View::Search => self.search_action(a),
            View::Settings => self.settings_action(a),
            View::Lyrics if back => self.goto(self.section),
            View::Lyrics => {
                if a == Action::Activate || a == Action::JumpToPlaying {
                    self.lyrics.follow = true;
                }
            }
        }
    }

    /// The sections to show, in the user's order: those the terminal player has and the
    /// server offers (NAV-config).
    pub fn sections(&self) -> Vec<Section> {
        let online = self.session.is_online();
        let cache = self.session.cache().is_some();
        self.config.appearance.navigation.visible(|s| match s {
            Section::Local => self.local.is_some(),
            Section::Offline => cache,
            s => online && SECTIONS.contains(&s),
        })
    }

    /// Show a section.
    pub fn goto(&mut self, section: Section) {
        self.section = section;
        self.view = View::Section(section);
        match section {
            Section::Playlists => self.playlists_ensure_loaded(),
            s => self.browser_ensure_loaded(s),
        }
    }

    /// Show a view that is not a section.
    pub fn show(&mut self, view: View) {
        self.view = view;
        match view {
            View::Section(s) => self.goto(s),
            View::Search => self.search.editing = self.search.query.is_empty(),
            View::Queue => self.queue_follow(),
            View::Lyrics => self.lyrics.follow = true,
            View::Settings => self.settings_open(),
        }
    }

    /// The list that has keyboard focus.
    pub fn focused_list(&mut self) -> Option<&mut dyn ListLike> {
        match self.view {
            View::Section(Section::Playlists) => Some(self.playlists.focused()),
            View::Section(s) => Some(self.browser(s).focused()),
            View::Queue => Some(&mut self.queue.list),
            View::Search => Some(self.search.focused()),
            View::Settings => Some(self.settings_focused()),
            View::Lyrics => Some(&mut self.lyrics.list),
        }
    }

    fn open_profile_picker(&mut self) {
        if self.profiles.len() < 2 {
            self.error(t!("error.one_profile"));
            return;
        }
        let mut list = ListView::new(self.profiles.clone());
        let current = self.session.profile_name().to_string();
        list.select_where(|p| *p == current);
        self.overlay = Some(Overlay::ProfilePicker { list });
    }

    /// Reconnect with another profile (the caller does the work after the app quits).
    pub fn switch_profile(&mut self, name: &str) {
        if !self.profiles.iter().any(|p| p == name) {
            self.error(t!("error.unknown_profile", name = name));
            return;
        }
        if name == self.session.profile_name() {
            return;
        }
        self.switch_to = Some(name.to_string());
        self.quit = true;
    }

    fn overlay_key(&mut self, k: KeyEvent) {
        use crossterm::event::KeyCode;
        let Some(overlay) = self.overlay.as_mut() else {
            return;
        };
        match overlay {
            Overlay::Equalizer { row } => {
                let row = *row;
                self.equalizer_key(k, row);
            }
            Overlay::Help { scroll } => match k.code {
                KeyCode::Down | KeyCode::Char('j') => *scroll = scroll.saturating_add(1),
                KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
                KeyCode::PageDown | KeyCode::Char(' ') => *scroll = scroll.saturating_add(10),
                KeyCode::PageUp => *scroll = scroll.saturating_sub(10),
                _ => self.overlay = None,
            },
            Overlay::Prompt { input, .. } => match k.code {
                KeyCode::Esc => self.overlay = None,
                KeyCode::Enter => {
                    if let Some(Overlay::Prompt { input, action, .. }) = self.overlay.take() {
                        self.prompt_done(input.trim().to_string(), action);
                    }
                }
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Char(c) => input.push(c),
                _ => {}
            },
            // The song cache is asked about while J and Enter step its row: only y is a yes there.
            Overlay::Confirm { action, .. } => match k.code {
                KeyCode::Char('j' | 'J') | KeyCode::Enter if *action == ConfirmAction::CacheOff => {
                    self.overlay = None;
                }
                KeyCode::Char('y' | 'Y' | 'j' | 'J') | KeyCode::Enter => {
                    if let Some(Overlay::Confirm { action, .. }) = self.overlay.take() {
                        self.confirmed(action);
                    }
                }
                _ => self.overlay = None,
            },
            Overlay::PlaylistPicker { list, .. } => match k.code {
                KeyCode::Esc => self.overlay = None,
                KeyCode::Up => list.move_by(-1),
                KeyCode::Down => list.move_by(1),
                KeyCode::Backspace => ListLike::filter_pop(list),
                KeyCode::Enter => {
                    if let Some(Overlay::PlaylistPicker { songs, list }) = self.overlay.take() {
                        match list.selected().cloned() {
                            Some(PickerItem::Existing(p)) => self.add_to_playlist(p, songs),
                            Some(PickerItem::New) => {
                                self.overlay = Some(Overlay::Prompt {
                                    title: t!("prompt.new_playlist").into(),
                                    input: String::new(),
                                    action: PromptAction::NewPlaylist { songs },
                                });
                            }
                            None => {}
                        }
                    }
                }
                KeyCode::Char(c) => ListLike::filter_push(list, c),
                _ => {}
            },
            Overlay::Palette { .. } => self.palette_key(k),
            Overlay::Rate { .. } => match k.code {
                KeyCode::Char(c @ '0'..='5') => {
                    if let Some(Overlay::Rate { id, .. }) = self.overlay.take() {
                        self.set_rating(id, c as u8 - b'0');
                    }
                }
                _ => self.overlay = None,
            },
            Overlay::ProfilePicker { list } => match k.code {
                KeyCode::Esc => self.overlay = None,
                KeyCode::Up | KeyCode::Char('k') => list.move_by(-1),
                KeyCode::Down | KeyCode::Char('j') => list.move_by(1),
                KeyCode::Enter => {
                    if let Some(Overlay::ProfilePicker { list }) = self.overlay.take()
                        && let Some(name) = list.selected().cloned()
                    {
                        self.switch_profile(&name);
                    }
                }
                _ => {}
            },
        }
    }

    fn prompt_done(&mut self, input: String, action: PromptAction) {
        if input.is_empty() {
            return;
        }
        match action {
            PromptAction::NewPlaylist { songs } => {
                let name = input;
                let s = self.session.clone();
                self.spawn(async move {
                    match s.client().create_playlist(&name, &songs).await {
                        Ok(_) => Msg::Info(t!("status.playlist_created", name = name)),
                        Err(e) => Msg::Error(t!("error.create_playlist", name = name, e = e)),
                    }
                });
                self.playlists.mark_dirty(None);
            }
            PromptAction::SaveQueue => {
                let name = input;
                let existing = self
                    .playlists
                    .lists
                    .items()
                    .iter()
                    .find(|p| p.name == name)
                    .map(|p| p.id.clone());
                if let Some(id) = existing {
                    self.overlay = Some(Overlay::Confirm {
                        text: t!("confirm.overwrite_playlist", name = name),
                        action: ConfirmAction::OverwritePlaylist { id },
                    });
                } else {
                    self.save_queue_as(name, None);
                }
            }
            PromptAction::AddFolder { exclude } => self.add_folder(&input, exclude),
            PromptAction::Years => match crate::pages::browser::parse_years(&input) {
                Some((from, to)) => self.open_years(from, to),
                None => self.error(t!("error.years", input = input)),
            },
        }
    }

    fn save_queue_as(&mut self, name: String, id: Option<String>) {
        let s = self.session.clone();
        let target = id.clone();
        self.spawn(async move {
            match s.save_queue_as_playlist(&name, id.as_deref()).await {
                Ok(()) => Msg::Info(t!("status.queue_saved", name = name)),
                Err(e) => Msg::Error(t!("error.save_playlist", name = name, e = e)),
            }
        });
        self.playlists.mark_dirty(target);
    }

    fn confirmed(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::DeletePlaylist { id } => {
                let s = self.session.clone();
                self.spawn(async move {
                    match s.client().delete_playlist(&id).await {
                        Ok(()) => Msg::Info(t!("status.playlist_deleted").into()),
                        Err(e) => Msg::Error(t!("error.delete", e = e)),
                    }
                });
                self.playlists.mark_dirty(None);
            }
            ConfirmAction::OverwritePlaylist { id } => {
                let name = self
                    .playlists
                    .lists
                    .items()
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                self.save_queue_as(name, Some(id));
            }
            ConfirmAction::LoadServerQueue => {
                let s = self.session.clone();
                self.spawn(async move {
                    match s.load_play_queue().await {
                        Ok(0) => Msg::Info(t!("status.server_queue_empty").into()),
                        Ok(n) => Msg::Info(t!("status.loaded_queue", n = n)),
                        Err(e) => Msg::Error(t!("error.load_server_queue", e = e)),
                    }
                });
            }
            ConfirmAction::ClearCache => {
                if let Some(c) = self.session.cache() {
                    match c.clear() {
                        Ok(()) => self.info(t!("status.cache_cleared")),
                        Err(e) => self.error(t!("error.cache", e = e)),
                    }
                }
                // What the cache takes up, in Settings › Offline and storage.
                self.settings_refresh();
            }
            ConfirmAction::CacheOff => {
                self.config.offline.cache_mb = 0;
                self.session
                    .apply(&self.config.playback, &self.config.offline);
                self.save_config();
                self.settings_refresh();
            }
        }
    }

    fn on_mouse(&mut self, m: crossterm::event::MouseEvent) {
        let (col, row) = (m.column, m.row);
        let inside =
            |r: Rect| col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height;
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if self.overlay.is_some() {
                    self.overlay = None;
                    return;
                }
                if let Some((p, _)) = self.tab_areas.iter().find(|(_, r)| inside(*r)) {
                    let p = *p;
                    self.goto(p);
                    return;
                }
                if inside(self.progress_area)
                    && let Some(d) = self.snap.duration
                {
                    let frac = f64::from(col - self.progress_area.x)
                        / f64::from(self.progress_area.width.max(1));
                    self.send(Command::Seek(frac * d));
                    return;
                }
                let double = self.last_click.is_some_and(|(t, c, r)| {
                    t.elapsed() < Duration::from_millis(400) && c == col && r == row
                });
                self.last_click = Some((Instant::now(), col, row));
                if self.focus_at(col, row) {
                    let hit = self
                        .focused_list()
                        .and_then(|l| l.row_at(row).map(|r| (l, r)));
                    if let Some((l, r)) = hit {
                        l.select_row(r);
                        if double {
                            self.page_action(Action::Activate);
                        }
                    }
                }
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let d = if m.kind == MouseEventKind::ScrollDown {
                    3
                } else {
                    -3
                };
                if self.overlay.is_none() && self.focus_at(col, row) {
                    self.with_list(|l| l.move_by(d));
                    if self.view == View::Lyrics {
                        self.lyrics.follow = false;
                    }
                }
            }
            _ => {}
        }
    }

    /// Focus the list under the mouse. Returns false if there is none.
    fn focus_at(&mut self, col: u16, row: u16) -> bool {
        match self.view {
            View::Section(Section::Playlists) => self.playlists.focus_at(col, row),
            View::Section(s) => self.browser(s).focus_at(col, row),
            View::Search => self.search.focus_at(col, row),
            View::Settings => self.settings.focus_at(col, row),
            View::Queue | View::Lyrics => true,
        }
    }

    /// Handle a session event.
    pub fn on_session(&mut self, ev: SessionEvent) {
        match &ev {
            SessionEvent::Engine(Event::Error(e)) => self.error(e.clone()),
            SessionEvent::Error(e) => self.error(e.clone()),
            SessionEvent::Scrobbled { id } => tracing::debug!("scrobbled {id}"),
            SessionEvent::Pinned { .. } => {
                let left = self.downloads.as_ref().map_or(0, |d| d.state().songs.len());
                if left > 0 {
                    self.info(t!("status.pinning_left", n = left));
                }
                if let Some(b) = self.browsers.get_mut(&Section::Offline) {
                    b.reset();
                }
            }
            SessionEvent::Engine(Event::TrackChanged(Some(entry))) => {
                tracing::info!("playing {} - {}", entry.track.artist, entry.track.title);
            }
            SessionEvent::Engine(Event::QueueEnded) => self.info(t!("status.queue_ended")),
            _ => {}
        }
        self.refresh_snapshot();
        if let SessionEvent::Engine(Event::TrackChanged(_)) = ev {
            self.queue_follow();
            let wanted = self
                .snap
                .current
                .as_ref()
                .and_then(|c| c.track.cover_art.clone());
            if let Some(job) = self.cover.want(wanted) {
                let s = self.session.clone();
                self.spawn(async move { Msg::Cover(job.run(s).await) });
            }
            self.media_track_changed();
            self.lyrics_track_changed();
        }
        if let SessionEvent::Engine(Event::StateChanged(_) | Event::Position { .. }) = ev
            && let Some(m) = &mut self.media
        {
            m.state_changed(&self.snap);
        }
    }

    fn media_track_changed(&mut self) {
        if let Some(m) = &mut self.media {
            let file = self.cover.file.as_ref().map(|(_, p)| p.as_path());
            m.track_changed(&self.snap, file);
        }
    }

    fn refresh_snapshot(&mut self) {
        self.snap = self.session.snapshot();
        self.queue.sync(&self.snap);
    }

    /// Handle a background result.
    pub fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Info(t) => self.info(t),
            Msg::Error(t) => self.error(t),
            Msg::Songs { how, result } => match result {
                Ok(songs) => self.enqueue(songs, how),
                Err(e) => self.error(t!("error.load_songs", e = e)),
            },
            Msg::Starred { target, starred } => self.on_starred(&target, starred),
            Msg::Rated { id, rating } => self.on_rated(&id, rating),
            Msg::PickPlaylist(r) => match r {
                Ok(songs) => {
                    let ids = songs
                        .into_iter()
                        .filter(|c| !c.is_dir)
                        .map(|c| c.id)
                        .collect();
                    self.pick_playlist(ids);
                }
                Err(e) => self.error(t!("error.load_songs", e = e)),
            },
            Msg::Pin(r) => match r {
                Ok(songs) => self.pin_songs(songs),
                Err(e) => self.error(t!("error.load_songs", e = e)),
            },
            Msg::Favorites(r) => match r {
                Ok(songs) => self.favorites_loaded(songs),
                Err(e) => self.error(t!("error.load_songs", e = e)),
            },
            Msg::Downloaded(run) => self.downloaded(run),
            Msg::BrowserRoot {
                section,
                token,
                offset,
                result,
            } => self.browser_root_loaded(section, token, offset, result),
            Msg::BrowserDir {
                section,
                id,
                result,
            } => self.browser_dir_loaded(section, &id, result),
            Msg::Playlists(r) => self.playlists_loaded(r),
            Msg::PlaylistEntries { id, result } => self.playlist_entries_loaded(&id, result),
            Msg::Search { query, result } => self.search_loaded(query, result),
            Msg::LocalScanned(r) => self.local_scanned(r),
            Msg::Lyrics { id, result } => self.lyrics_loaded(&id, result),
            Msg::Cover(c) => {
                self.cover.loaded(c);
                self.media_track_changed();
            }
            Msg::Media(a) => match a {
                MediaAction::Command(c) => self.send(c),
                MediaAction::TogglePause => self.action(Action::TogglePause),
                MediaAction::Quit => self.quit = true,
            },
        }
        // Writes to the server change the playlists; refresh once they are done.
        if self.busy() == 0 && self.playlists.dirty {
            self.playlists_reload();
        }
    }

    /// Periodic work (debounced previews, snapshot refresh, spinner).
    pub fn on_tick(&mut self) {
        self.spinner_frame = self.spinner_frame.wrapping_add(1);
        self.refresh_snapshot();
        self.browser_tick();
        self.playlists_tick();
        self.lyrics_tick();
        self.log.sync();
        if self
            .status
            .as_ref()
            .is_some_and(|s| s.at.elapsed() > Duration::from_secs(if s.error { 10 } else { 4 }))
        {
            self.status = None;
        }
    }

    pub fn repeat_label(&self) -> &'static str {
        match self.snap.repeat {
            RepeatMode::Off => "",
            RepeatMode::All => t!("player.repeat_all"),
            RepeatMode::One => t!("player.repeat_one"),
        }
    }
}

/// Drive the app until it quits.
pub async fn run<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    app: &mut App,
    mut msgs: UnboundedReceiver<Msg>,
    mut session_events: UnboundedReceiver<SessionEvent>,
) -> anyhow::Result<()>
where
    B::Error: Send + Sync + 'static,
{
    let mut term_events = crossterm::event::EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    app.start();
    while !app.quit {
        if app.redraw_all {
            terminal.clear()?;
            app.redraw_all = false;
        }
        terminal.draw(|f| crate::ui::draw(app, f))?;
        tokio::select! {
            ev = term_events.next() => match ev {
                Some(Ok(ev)) => app.on_terminal(ev),
                Some(Err(e)) => return Err(e.into()),
                None => break,
            },
            Some(ev) = session_events.recv() => app.on_session(ev),
            Some(m) = msgs.recv() => app.on_msg(m),
            _ = tick.tick() => app.on_tick(),
        }
        // Handle everything that is already queued before drawing again.
        while let Ok(ev) = session_events.try_recv() {
            app.on_session(ev);
        }
        while let Ok(m) = msgs.try_recv() {
            app.on_msg(m);
        }
    }
    Ok(())
}

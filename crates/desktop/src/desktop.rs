// SPDX-License-Identifier: GPL-3.0-only
//! The player on the UI thread: the local library's albums and songs in the window's models, the player bar
//! following the engine, and the settings, kept in the configuration file the terminal player shares.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use infrasonic_core::engine::{Command, PlayState, RepeatMode, Snapshot};
use infrasonic_core::local::{LocalLibrary, Order};
use infrasonic_core::settings::{Language, ReplayGainSetting};
use infrasonic_core::{Config, Session};
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tokio::sync::mpsc::UnboundedSender;

use crate::covers::{Covers, Pixels};
use crate::ui::{
    AlbumCard, AlbumInfo, AlbumList, AlbumRow, App, Group, Library, NowPlaying, Player, Repeat,
    Settings, SongRow, Theme, View,
};

/// The crossfades to choose from, in seconds, as the settings page lists them.
pub const CROSSFADES: [f32; 6] = [0.0, 2.0, 4.0, 6.0, 8.0, 12.0];

/// What the player's threads send to the UI thread.
#[derive(Debug)]
pub enum Msg {
    /// A cover made small, or none.
    Cover(String, Option<Pixels>),
    /// The scan of the library folders ended: the number of songs, or what went wrong.
    Scanned(Result<usize, String>),
    /// The folder picked to add to the library.
    Folder(Option<PathBuf>),
}

pub struct Desktop {
    app: slint::Weak<App>,
    library: Arc<LocalLibrary>,
    session: Arc<Session>,
    config: Config,
    config_path: PathBuf,
    covers: Covers,
    to: UnboundedSender<Msg>,
    /// The albums of the open list, and the grid's lines of them.
    albums: Vec<ss::Album>,
    album_rows: Vec<Rc<VecModel<AlbumCard>>>,
    columns: usize,
    /// The open album.
    album: Option<ss::Album>,
    album_songs: Rc<VecModel<SongRow>>,
    /// All songs, once Songs was opened.
    songs: Vec<ss::Child>,
    songs_model: Rc<VecModel<SongRow>>,
    found: ss::SearchResult3,
    found_rows: Vec<Rc<VecModel<AlbumCard>>>,
    found_songs: Rc<VecModel<SongRow>>,
    scanning: bool,
    /// The song the player bar shows: id, favorite, cover.
    now: Option<(String, bool)>,
    now_cover: Option<String>,
}

impl std::fmt::Debug for Desktop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Desktop")
            .field("albums", &self.albums.len())
            .field("columns", &self.columns)
            .field("scanning", &self.scanning)
            .finish_non_exhaustive()
    }
}

impl Desktop {
    pub fn new(
        app: &App,
        library: Arc<LocalLibrary>,
        session: Arc<Session>,
        config: Config,
        config_path: PathBuf,
        to: UnboundedSender<Msg>,
    ) -> Rc<RefCell<Self>> {
        let side = (256.0 * app.window().scale_factor()).ceil() as u32;
        let covers = Covers::new(Arc::clone(&library), side, to.clone());
        let d = Self {
            app: app.as_weak(),
            library,
            session,
            config,
            config_path,
            covers,
            to,
            albums: Vec::new(),
            album_rows: Vec::new(),
            columns: 1,
            album: None,
            album_songs: Rc::default(),
            songs: Vec::new(),
            songs_model: Rc::default(),
            found: ss::SearchResult3::default(),
            found_rows: Vec::new(),
            found_songs: Rc::default(),
            scanning: false,
            now: None,
            now_cover: None,
        };
        let lib = app.global::<Library>();
        lib.set_album_songs(ModelRc::from(Rc::clone(&d.album_songs)));
        lib.set_songs(ModelRc::from(Rc::clone(&d.songs_model)));
        lib.set_found_songs(ModelRc::from(Rc::clone(&d.found_songs)));
        d.show_settings(app);
        let this = Rc::new(RefCell::new(d));
        connect(&this, app);
        this
    }

    /// Handle what a thread sent.
    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Cover(id, pixels) => {
                let (image, gone) = self.covers.keep(&id, pixels);
                for id in gone {
                    self.set_card_cover(&id, &Image::default());
                }
                if let Some(image) = image {
                    self.set_cover(&id, &image);
                }
            }
            Msg::Scanned(r) => self.scanned(r),
            Msg::Folder(Some(path)) => self.add_folder(path),
            Msg::Folder(None) => {}
        }
    }

    fn ui(&self) -> Option<App> {
        self.app.upgrade()
    }

    // ------------------------------------------------------------------ library

    /// Open the album list `list`.
    pub fn show_list(&mut self, list: AlbumList) {
        let mut albums = match list {
            AlbumList::Recent => self.library.albums(Order::Added),
            _ => self.library.albums(Order::Name),
        };
        match list {
            AlbumList::Random => albums.shuffle(&mut rand::rng()),
            AlbumList::Favorites => albums.retain(|a| a.starred.is_some()),
            _ => {}
        }
        self.albums = albums;
        self.relayout();
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_list(list);
            lib.set_album_count(self.albums.len() as i32);
            lib.set_view(View::Albums);
        }
    }

    pub fn show_songs(&mut self) {
        self.songs = self.library.songs(Order::Name);
        self.songs_model.set_vec(
            self.songs
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string()))
                .collect::<Vec<_>>(),
        );
        if let Some(app) = self.ui() {
            app.global::<Library>().set_view(View::Songs);
        }
    }

    /// The grid's lines hold `columns` covers now.
    pub fn set_columns(&mut self, columns: usize) {
        if columns != self.columns {
            self.columns = columns.max(1);
            self.relayout();
        }
    }

    /// Cut the albums (and those found) into lines as wide as the grid.
    fn relayout(&mut self) {
        self.album_rows = self.rows(&self.albums);
        self.found_rows = self.rows(&self.found.album);
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_album_rows(lines(&self.album_rows));
            lib.set_found_albums(lines(&self.found_rows));
        }
    }

    fn rows(&self, albums: &[ss::Album]) -> Vec<Rc<VecModel<AlbumCard>>> {
        albums
            .chunks(self.columns)
            .map(|line| {
                Rc::new(VecModel::from(
                    line.iter()
                        .map(|a| AlbumCard {
                            id: a.id.as_str().into(),
                            title: a.name.as_str().into(),
                            meta: join(&[
                                a.artist.clone().unwrap_or_default(),
                                a.year.map(|y| y.to_string()).unwrap_or_default(),
                            ])
                            .into(),
                            cover: self.covers.kept(cover_id(a)).unwrap_or_default(),
                        })
                        .collect::<Vec<_>>(),
                ))
            })
            .collect()
    }

    /// A tile on screen has no cover yet.
    pub fn wants_cover(&mut self, id: &str) {
        let Some(cover) = self
            .albums
            .iter()
            .chain(&self.found.album)
            .find(|a| a.id == id)
            .map(|a| cover_id(a).to_string())
        else {
            return;
        };
        if let Some(image) = self.covers.get(&cover) {
            self.set_cover(&cover, &image);
        }
    }

    /// Show the cover `id` wherever it belongs.
    fn set_cover(&mut self, id: &str, image: &Image) {
        self.set_card_cover(id, image);
        let Some(app) = self.ui() else { return };
        if let Some(a) = self.album.as_ref().filter(|a| cover_id(a) == id) {
            let lib = app.global::<Library>();
            let mut info = lib.get_album();
            if info.id == a.id.as_str() {
                info.cover = image.clone();
                lib.set_album(info);
            }
        }
        if self.now_cover.as_deref() == Some(id) {
            let player = app.global::<Player>();
            let mut now = player.get_now();
            now.cover = image.clone();
            player.set_now(now);
        }
    }

    fn set_card_cover(&self, id: &str, image: &Image) {
        for line in self.album_rows.iter().chain(&self.found_rows) {
            for i in 0..line.row_count() {
                if let Some(mut card) = line.row_data(i).filter(|c| c.id == id) {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
    }

    /// Open the album `id`.
    pub fn open(&mut self, id: &str) {
        let album = match self.library.album(id) {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!("cannot open the album {id}: {e}");
                return;
            }
        };
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let seconds: u32 = album.song.iter().filter_map(|s| s.duration).sum();
        let cover = self.covers.get(cover_id(&album)).unwrap_or_default();
        lib.set_album(AlbumInfo {
            id: album.id.as_str().into(),
            title: album.name.as_str().into(),
            artist: album.artist.clone().unwrap_or_default().into(),
            meta: join(&[
                album.year.map(|y| y.to_string()).unwrap_or_default(),
                album.genre.clone().unwrap_or_default(),
            ])
            .into(),
            songs: album.song.len() as i32,
            minutes: seconds.div_ceil(60) as i32,
            starred: album.starred.is_some(),
            cover,
        });
        self.album_songs.set_vec(
            album
                .song
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, s.track.unwrap_or(i as u32 + 1).to_string()))
                .collect::<Vec<_>>(),
        );
        self.album = Some(album);
        if lib.get_view() != View::Album {
            lib.set_album_from(lib.get_view());
        }
        lib.set_view(View::Album);
        app.global::<Player>().set_visualizer(false);
    }

    pub fn play_album(&mut self, id: &str) {
        match self.library.album(id) {
            Ok(a) => self.session.play_songs(&a.song, 0),
            Err(e) => tracing::warn!("cannot play the album {id}: {e}"),
        }
    }

    /// Play random songs of the whole library, as many as set.
    pub fn shuffle_all(&mut self) {
        let mut songs = self.library.songs(Order::Name);
        songs.shuffle(&mut rand::rng());
        songs.truncate(self.config.playback.random_songs.max(1) as usize);
        self.session.play_songs(&songs, 0);
    }

    pub fn album_play(&mut self, i: usize) {
        if let Some(a) = &self.album {
            self.session.play_songs(&a.song, i);
        }
    }

    pub fn album_shuffle(&mut self) {
        if let Some(a) = &self.album {
            let mut songs = a.song.clone();
            songs.shuffle(&mut rand::rng());
            self.session.play_songs(&songs, 0);
        }
    }

    pub fn album_star(&mut self) {
        let Some(album) = &mut self.album else { return };
        let on = album.starred.is_none();
        if let Err(e) = self.library.set_favorite(&album.id, on) {
            tracing::warn!("cannot keep the favorite: {e}");
            return;
        }
        album.starred = on.then(|| "local".to_string());
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            let mut info = lib.get_album();
            info.starred = on;
            lib.set_album(info);
        }
    }

    pub fn play_songs(&mut self, i: usize) {
        self.session.play_songs(&self.songs, i);
    }

    pub fn play_found(&mut self, i: usize) {
        self.session.play_songs(&self.found.song, i);
    }

    pub fn play_next(&mut self, song: Option<ss::Child>) {
        if let Some(song) = song {
            self.session.enqueue_next(&[song]);
        }
    }

    pub fn album_song(&self, i: usize) -> Option<ss::Child> {
        self.album.as_ref().and_then(|a| a.song.get(i)).cloned()
    }

    pub fn song(&self, i: usize) -> Option<ss::Child> {
        self.songs.get(i).cloned()
    }

    pub fn found_song(&self, i: usize) -> Option<ss::Child> {
        self.found.song.get(i).cloned()
    }

    /// Make the song `id` a favorite, or no longer, wherever it is listed.
    pub fn star(&mut self, id: &str, on: bool) {
        if let Err(e) = self.library.set_favorite(id, on) {
            tracing::warn!("cannot keep the favorite: {e}");
            return;
        }
        self.session.mark_track_starred(id, on);
        let starred = on.then(|| "local".to_string());
        let lists = [
            (self.album.as_mut().map(|a| &mut a.song), &self.album_songs),
            (Some(&mut self.songs), &self.songs_model),
            (Some(&mut self.found.song), &self.found_songs),
        ];
        for (songs, model) in lists {
            for (i, s) in songs.into_iter().flatten().enumerate() {
                if s.id == id {
                    s.starred = starred.clone();
                    if let Some(mut row) = model.row_data(i) {
                        row.starred = on;
                        model.set_row_data(i, row);
                    }
                }
            }
        }
    }

    pub fn search(&mut self, query: &str) {
        self.found = if query.trim().is_empty() {
            ss::SearchResult3::default()
        } else {
            self.library.search(query.trim())
        };
        self.found_songs.set_vec(
            self.found
                .song
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string()))
                .collect::<Vec<_>>(),
        );
        self.relayout();
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_view(View::Search);
            app.global::<Player>().set_visualizer(false);
        }
    }

    // ------------------------------------------------------------------ player

    /// Show what the engine does.
    pub fn follow(&mut self, s: &Snapshot) {
        let Some(app) = self.ui() else { return };
        let player = app.global::<Player>();
        let track = s.current.as_ref().map(|e| &e.track);
        let id = track.map(|t| t.id.clone()).unwrap_or_default();
        let starred = track.is_some_and(|t| t.starred);
        if self.now.as_ref() != Some(&(id.clone(), starred)) {
            self.now = Some((id.clone(), starred));
            self.now_cover = track.and_then(|t| t.cover_art.clone());
            let cover = self
                .now_cover
                .clone()
                .and_then(|c| self.covers.get(&c))
                .unwrap_or_default();
            player.set_now(NowPlaying {
                id: id.as_str().into(),
                title: track.map(|t| t.title.as_str()).unwrap_or_default().into(),
                meta: track
                    .map(|t| join(&[t.artist.clone(), t.album.clone()]))
                    .unwrap_or_default()
                    .into(),
                starred,
                cover,
            });
            app.global::<Library>().set_playing(id.into());
        }
        player.set_playing(matches!(s.state, PlayState::Playing | PlayState::Buffering));
        let duration = s.duration.unwrap_or(0.0);
        player.set_progress(if duration > 0.0 {
            (s.position / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        });
        player.set_position(if track.is_some() {
            clock(s.position).into()
        } else {
            SharedString::new()
        });
        player.set_duration(if duration > 0.0 {
            clock(duration).into()
        } else {
            SharedString::new()
        });
        player.set_repeat(match s.repeat {
            RepeatMode::Off => Repeat::Off,
            RepeatMode::All => Repeat::All,
            RepeatMode::One => Repeat::One,
        });
        if self.scanning {
            let p = self.library.progress();
            let settings = app.global::<Settings>();
            settings.set_scan_done(p.done as i32);
            settings.set_scan_total(p.total as i32);
        }
    }

    pub fn send(&self, command: Command) {
        self.session.send(command);
    }

    pub fn seek(&self, at: f32) {
        if let Some(d) = self.session.snapshot().duration {
            self.session.send(Command::Seek(f64::from(at) * d));
        }
    }

    pub fn repeat_next(&self) {
        self.session
            .send(Command::SetRepeat(match self.session.snapshot().repeat {
                RepeatMode::Off => RepeatMode::All,
                RepeatMode::All => RepeatMode::One,
                RepeatMode::One => RepeatMode::Off,
            }));
    }

    pub fn set_volume(&mut self, volume: f32) {
        let v = (volume.clamp(0.0, 1.0) * 100.0).round() as u8;
        self.session.send(Command::SetVolume(v));
        self.config.playback.volume = v;
        self.save();
        if let Some(app) = self.ui() {
            app.global::<Player>().set_volume(volume);
        }
    }

    pub fn star_now(&mut self) {
        if let Some((id, on)) = self.now.clone().filter(|(id, _)| !id.is_empty()) {
            self.star(&id, !on);
        }
    }

    // ---------------------------------------------------------------- settings

    fn show_settings(&self, app: &App) {
        let s = app.global::<Settings>();
        let c = &self.config;
        s.set_theme(match c.appearance.theme {
            infrasonic_core::settings::Theme::Light => Theme::Light,
            infrasonic_core::settings::Theme::Dark => Theme::Dark,
            infrasonic_core::settings::Theme::Black => Theme::Black,
            infrasonic_core::settings::Theme::System => Theme::System,
        });
        s.set_language(match c.appearance.language {
            Language::Auto => 0,
            Language::En => 1,
            Language::De => 2,
        });
        s.set_replay_gain(match c.playback.replay_gain {
            ReplayGainSetting::Off => 0,
            ReplayGainSetting::Track => 1,
            ReplayGainSetting::Album => 2,
            ReplayGainSetting::Auto => 3,
        });
        s.set_crossfade(crossfade_index(c.playback.crossfade_secs) as i32);
        s.set_folders(ModelRc::new(VecModel::from(
            c.local
                .folders
                .iter()
                .map(|f| SharedString::from(f.to_string_lossy().as_ref()))
                .collect::<Vec<_>>(),
        )));
        s.set_songs(self.library.len() as i32);
        s.set_version(env!("CARGO_PKG_VERSION").into());
        app.global::<Player>()
            .set_volume(f32::from(c.playback.volume) / 100.0);
        app.global::<Library>()
            .set_empty(c.local.folders.is_empty() && self.library.is_empty());
    }

    fn save(&self) {
        if let Err(e) = self.config.save(&self.config_path) {
            tracing::warn!("cannot save the settings: {e}");
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.config.appearance.theme = match theme {
            Theme::Light => infrasonic_core::settings::Theme::Light,
            Theme::Dark => infrasonic_core::settings::Theme::Dark,
            Theme::Black => infrasonic_core::settings::Theme::Black,
            Theme::System => infrasonic_core::settings::Theme::System,
        };
        self.save();
        if let Some(app) = self.ui() {
            app.global::<Settings>().set_theme(theme);
        }
    }

    pub fn set_language(&mut self, i: i32) {
        self.config.appearance.language = match i {
            1 => Language::En,
            2 => Language::De,
            _ => Language::Auto,
        };
        self.save();
        select_language(self.config.appearance.language);
    }

    pub fn set_replay_gain(&mut self, i: i32) {
        self.config.playback.replay_gain = match i {
            1 => ReplayGainSetting::Track,
            2 => ReplayGainSetting::Album,
            3 => ReplayGainSetting::Auto,
            _ => ReplayGainSetting::Off,
        };
        self.save();
        self.session.send(Command::SetReplayGain(
            self.config.playback.replay_gain_config(),
        ));
    }

    pub fn set_crossfade(&mut self, i: usize) {
        let secs = CROSSFADES.get(i).copied().unwrap_or(0.0);
        self.config.playback.crossfade_secs = secs;
        self.save();
        self.session.send(Command::SetCrossfade(secs));
    }

    /// Ask for a folder to add, in the system's dialog.
    pub fn pick_folder(&self) {
        let to = self.to.clone();
        let picked = std::thread::Builder::new()
            .name("folder".into())
            .spawn(move || {
                let folder = rfd::FileDialog::new().pick_folder();
                let _ = to.send(Msg::Folder(folder));
            });
        if let Err(e) = picked {
            tracing::warn!("no folder dialog: {e}");
        }
    }

    pub fn add_folder(&mut self, path: PathBuf) {
        if self.config.local.folders.contains(&path) {
            return;
        }
        self.config.local.folders.push(path);
        self.save();
        if let Some(app) = self.ui() {
            self.show_settings(&app);
        }
        self.scan();
    }

    pub fn remove_folder(&mut self, i: usize) {
        if i >= self.config.local.folders.len() {
            return;
        }
        let path = self.config.local.folders.remove(i);
        self.save();
        if let Err(e) = self.library.forget(&path.to_string_lossy()) {
            tracing::warn!("cannot forget {}: {e}", path.display());
        }
        self.scanned(Ok(self.library.len()));
    }

    /// Bring the library up to date with its folders, in the background.
    pub fn scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        if let Some(app) = self.ui() {
            app.global::<Settings>().set_scanning(true);
        }
        let library = Arc::clone(&self.library);
        let folders = self.config.local.clone();
        let to = self.to.clone();
        let spawned = std::thread::Builder::new()
            .name("scan".into())
            .spawn(move || {
                let r = library
                    .load()
                    .and_then(|_| library.scan_folders(&folders.folders, &folders.excluded))
                    .map(|_| library.len())
                    .map_err(|e| e.to_string());
                let _ = to.send(Msg::Scanned(r));
            });
        if let Err(e) = spawned {
            self.scanned(Err(e.to_string()));
        }
    }

    fn scanned(&mut self, r: Result<usize, String>) {
        self.scanning = false;
        match r {
            Ok(n) => tracing::info!("local library: {n} songs"),
            Err(e) => tracing::warn!("cannot read the library folders: {e}"),
        }
        let Some(app) = self.ui() else { return };
        app.global::<Settings>().set_scanning(false);
        self.show_settings(&app);
        let lib = app.global::<Library>();
        let view = lib.get_view();
        self.show_list(lib.get_list());
        if view == View::Songs {
            self.show_songs();
        } else {
            lib.set_view(view);
        }
    }
}

/// Connect the window's callbacks to the player.
fn connect(this: &Rc<RefCell<Desktop>>, app: &App) {
    let weak = Rc::downgrade(this);
    // Each callback runs on the player, or right after the call that is running on it now (a model change can
    // make the window ask for a cover).
    let on = move || weak.clone();
    let lib = app.global::<Library>();
    let w = on();
    lib.on_show_list(move |list| with(&w, move |d| d.show_list(list)));
    let w = on();
    lib.on_show_songs(move || with(&w, |d| d.show_songs()));
    let w = on();
    lib.on_open(move |id| with(&w, move |d| d.open(&id)));
    let w = on();
    lib.on_play_album(move |id| with(&w, move |d| d.play_album(&id)));
    let w = on();
    lib.on_shuffle_all(move || with(&w, |d| d.shuffle_all()));
    let w = on();
    lib.on_wants_cover(move |id| with(&w, move |d| d.wants_cover(&id)));
    let w = on();
    lib.on_columns(move |n| with(&w, move |d| d.set_columns(n.max(1) as usize)));
    let w = on();
    lib.on_album_play(move |i| with(&w, move |d| d.album_play(i as usize)));
    let w = on();
    lib.on_album_shuffle(move || with(&w, |d| d.album_shuffle()));
    let w = on();
    lib.on_album_star(move || with(&w, |d| d.album_star()));
    let w = on();
    lib.on_album_song_star(move |i| with(&w, move |d| toggle_star(d, d.album_song(i as usize))));
    let w = on();
    lib.on_album_song_next(move |i| with(&w, move |d| d.play_next(d.album_song(i as usize))));
    let w = on();
    lib.on_songs_play(move |i| with(&w, move |d| d.play_songs(i as usize)));
    let w = on();
    lib.on_songs_star(move |i| with(&w, move |d| toggle_star(d, d.song(i as usize))));
    let w = on();
    lib.on_songs_next(move |i| with(&w, move |d| d.play_next(d.song(i as usize))));
    let w = on();
    lib.on_search(move |q| with(&w, move |d| d.search(&q)));
    let w = on();
    lib.on_found_play(move |i| with(&w, move |d| d.play_found(i as usize)));
    let w = on();
    lib.on_found_star(move |i| with(&w, move |d| toggle_star(d, d.found_song(i as usize))));
    let w = on();
    lib.on_found_next(move |i| with(&w, move |d| d.play_next(d.found_song(i as usize))));

    let player = app.global::<Player>();
    let w = on();
    player.on_previous(move || with(&w, |d| d.send(Command::Previous)));
    let w = on();
    player.on_toggle(move || with(&w, |d| d.send(Command::TogglePause)));
    let w = on();
    player.on_next(move || with(&w, |d| d.send(Command::Next)));
    let w = on();
    player.on_shuffle(move || with(&w, |d| d.send(Command::Shuffle)));
    let w = on();
    player.on_repeat_next(move || with(&w, |d| d.repeat_next()));
    let w = on();
    player.on_seek(move |at| with(&w, move |d| d.seek(at)));
    let w = on();
    player.on_set_volume(move |v| with(&w, move |d| d.set_volume(v)));
    let w = on();
    player.on_star(move || with(&w, |d| d.star_now()));

    let settings = app.global::<Settings>();
    let w = on();
    settings.on_set_theme(move |t| with(&w, move |d| d.set_theme(t)));
    let w = on();
    settings.on_set_language(move |i| with(&w, move |d| d.set_language(i)));
    let w = on();
    settings.on_set_replay_gain(move |i| with(&w, move |d| d.set_replay_gain(i)));
    let w = on();
    settings.on_set_crossfade(move |i| with(&w, move |d| d.set_crossfade(i as usize)));
    let w = on();
    settings.on_add_folder(move || with(&w, |d| d.pick_folder()));
    let w = on();
    settings.on_remove_folder(move |i| with(&w, move |d| d.remove_folder(i as usize)));
    let w = on();
    settings.on_rescan(move || with(&w, |d| d.scan()));
    // Settings open on the group the player has most to say about while there is no music.
    if this.borrow().config.local.folders.is_empty() {
        settings.set_group(Group::Local);
    }
}

fn toggle_star(d: &mut Desktop, song: Option<ss::Child>) {
    if let Some(s) = song {
        d.star(&s.id, s.starred.is_none());
    }
}

/// Run `f` on the player, now or, while it is busy, right after.
fn with(weak: &Weak<RefCell<Desktop>>, f: impl FnOnce(&mut Desktop) + 'static) {
    let Some(this) = weak.upgrade() else { return };
    let Ok(mut d) = this.try_borrow_mut() else {
        let weak = weak.clone();
        slint::Timer::single_shot(Duration::ZERO, move || with(&weak, f));
        return;
    };
    f(&mut d);
}

/// The lines of the grid, as the window takes them.
fn lines(rows: &[Rc<VecModel<AlbumCard>>]) -> ModelRc<AlbumRow> {
    ModelRc::new(VecModel::from(
        rows.iter()
            .map(|r| AlbumRow {
                cards: ModelRc::from(Rc::clone(r)),
            })
            .collect::<Vec<_>>(),
    ))
}

/// The cover of an album: in the local library, the album's id.
fn cover_id(a: &ss::Album) -> &str {
    a.cover_art.as_deref().unwrap_or(&a.id)
}

fn song_row(s: &ss::Child, number: String) -> SongRow {
    SongRow {
        id: s.id.as_str().into(),
        number: number.into(),
        title: s.title.as_str().into(),
        artist: s.artist_name().into(),
        time: s
            .duration
            .map(|d| clock(f64::from(d)))
            .unwrap_or_default()
            .into(),
        starred: s.is_starred(),
    }
}

/// The parts that are there, with ` · ` between them.
pub fn join(parts: &[String]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// `m:ss`, from an hour on `h:mm:ss`.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The crossfade in [`CROSSFADES`] nearest to `secs`.
pub fn crossfade_index(secs: f32) -> usize {
    CROSSFADES
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - secs).abs().total_cmp(&(b.1 - secs).abs()))
        .map_or(0, |(i, _)| i)
}

/// Show the texts in `language`; for the system's, German where the system speaks German, else English.
pub fn select_language(language: Language) {
    let code = match language {
        Language::En => "en",
        Language::De => "de",
        Language::Auto => match sys_locale::get_locale() {
            Some(l) if l.starts_with("de") => "de",
            _ => "en",
        },
    };
    if let Err(e) = slint::select_bundled_translation(code) {
        tracing::warn!("no texts in {code}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_lines() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(61.9), "1:01");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(
            join(&["Ada".into(), String::new(), "2021".into()]),
            "Ada · 2021"
        );
        assert_eq!(crossfade_index(0.0), 0);
        assert_eq!(crossfade_index(5.1), 3);
        assert_eq!(crossfade_index(30.0), CROSSFADES.len() - 1);
    }
}

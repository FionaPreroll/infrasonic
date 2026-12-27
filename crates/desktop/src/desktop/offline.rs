// SPDX-License-Identifier: GPL-3.0-only
//! Offline (OFF-pin, OFF-autofav, OFF-cache, CON-offline): the songs kept on this computer for the server chosen,
//! their download queue ([`Downloads`], one song after the other), the song cache, and playing only what is kept.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use infrasonic_core::cache::{AudioCache, server_key};
use infrasonic_core::catalogue::Source as Where;
use infrasonic_core::offline::{Downloads, Run};
use infrasonic_core::settings::choices::{BIT_RATES, CACHE_MB, PRELOAD_SONGS};
use infrasonic_subsonic as ss;
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use super::settings::nearest;
use super::{Desktop, Msg, SONG_LISTS, lines, song_row, toggle_star, with};
use crate::ui::{
    AlbumCard, AlbumRow, App, Ask, Group, KeptPlaylist, Library, Offline, OfflineLoad, Settings,
    SongRow, Songs, View,
};

/// How long downloads wait when the server could not be reached.
const RETRY: Duration = Duration::from_secs(30);

/// What is kept offline for the server chosen, and what the Offline page shows of it.
#[derive(Default)]
pub struct Kept {
    downloads: Option<Arc<Downloads>>,
    /// The download running now.
    run: Option<tokio::task::JoinHandle<()>>,
    paused: bool,
    /// Albums of which two songs or more are kept (with those songs), and the songs kept alone.
    albums: Vec<ss::Album>,
    rows: Vec<Rc<VecModel<AlbumCard>>>,
    lines: Rc<VecModel<AlbumRow>>,
    singles: Vec<ss::Child>,
    singles_model: Rc<VecModel<SongRow>>,
    /// The covers of the albums being downloaded.
    load_covers: Vec<String>,
    /// The songs Remove from offline asks about, or the playlist kept offline it asks about.
    unkeeping: Vec<String>,
    unkeeping_playlist: Option<String>,
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kept")
            .field("paused", &self.paused)
            .field("albums", &self.albums.len())
            .field("singles", &self.singles.len())
            .finish_non_exhaustive()
    }
}

/// What comes back to what is kept offline.
#[derive(Debug)]
pub enum OfflineMsg {
    /// The downloads moved on.
    Downloads,
    /// The downloads stopped: all done, or the server is away.
    Downloaded(Run),
    /// The server's favorite songs, to keep offline.
    Favorites(Vec<ss::Child>),
    /// A playlist kept offline as the server has it now.
    KeptPlaylist(ss::Playlist),
    /// The server keeps a favorite more or less.
    Starred,
}

/// The Offline page's callbacks, Keep offline on an album's and a playlist's page, and Settings › Offline.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let kept = app.global::<Offline>();
    let w = on();
    kept.on_set_mode(move |on| with(&w, move |d| d.set_offline_mode(on)));
    let w = on();
    kept.on_pause(move |on| with(&w, move |d| d.pause_downloads(on)));
    let w = on();
    kept.on_cancel(move || with(&w, |d| d.cancel_downloads()));
    let w = on();
    kept.on_retry(move || with(&w, |d| d.retry_downloads()));
    let w = on();
    kept.on_open(move |id| with(&w, move |d| d.open(&id)));
    let w = on();
    kept.on_play_album(move |id| with(&w, move |d| d.play_kept_album(&id)));
    let w = on();
    kept.on_enqueue_album(move |id| with(&w, move |d| d.enqueue_kept_album(&id)));
    let w = on();
    kept.on_remove_album(move |id| with(&w, move |d| d.unkeep_album(&id)));
    let w = on();
    kept.on_open_playlist(move |id| with(&w, move |d| d.open_playlist(&id)));
    let w = on();
    kept.on_play_playlist(move |id| with(&w, move |d| d.play_kept_playlist(&id)));
    let w = on();
    kept.on_remove_playlist(move |id| with(&w, move |d| d.unkeep_playlist(&id)));
    let w = on();
    kept.on_wants_cover(move |id| with(&w, move |d| d.wants_cover(&id)));
    let w = on();
    kept.on_play(move |i| with(&w, move |d| d.play_single(i as usize)));
    let w = on();
    kept.on_star(move |i| with(&w, move |d| toggle_star(d, d.single(i as usize))));
    let w = on();
    kept.on_play_next(move |i| with(&w, move |d| d.play_next(d.single(i as usize))));
    let w = on();
    kept.on_settings(move || with(&w, |d| d.open_offline_settings()));
    let lib = app.global::<Library>();
    let w = on();
    lib.on_album_keep(move || with(&w, |d| d.album_keep()));
    let w = on();
    lib.on_playlist_keep(move || with(&w, |d| d.playlist_keep()));
    let settings = app.global::<Settings>();
    let w = on();
    settings.on_set_auto_favorites(move |on| with(&w, move |d| d.set_auto_favorites(on)));
    let w = on();
    settings.on_set_keep_quality(move |i| with(&w, move |d| d.set_keep_quality(i as usize)));
    let w = on();
    settings.on_set_preload(move |i| with(&w, move |d| d.set_preload(i as usize)));
    let w = on();
    settings.on_set_cache(move |i| with(&w, move |d| d.set_cache_size(i as usize)));
    let w = on();
    settings.on_clear_cache(move || with(&w, |d| d.clear_cache()));
    let w = on();
    settings.on_unkeep_all(move || with(&w, |d| d.ask_unkeep_all()));
}

/// The songs kept, and the one downloading now, to mark songs in lists by.
#[derive(Debug)]
pub struct Marks {
    kept: HashSet<String>,
    now: Option<String>,
}

impl Marks {
    /// 0 not kept, 1 downloading now, 2 kept, as the rows show it.
    pub fn of(&self, id: &str) -> i32 {
        if self.kept.contains(id) {
            2
        } else if self.now.as_deref() == Some(id) {
            1
        } else {
            0
        }
    }
}

impl Desktop {
    pub(super) fn offline_msg(&mut self, msg: OfflineMsg) {
        match msg {
            OfflineMsg::Downloads => {
                self.download();
                self.show_offline();
            }
            OfflineMsg::Downloaded(run) => self.downloaded(run),
            OfflineMsg::Favorites(songs) => self.favorites(songs),
            OfflineMsg::KeptPlaylist(p) => self.playlist_seen(&p),
            OfflineMsg::Starred => self.keep_favorites(),
        }
    }

    /// Keep songs offline for the server of the session just made, and start the downloads waiting.
    pub(super) fn open_offline(&mut self) {
        if let Some(run) = self.kept.run.take() {
            run.abort();
        }
        self.kept.downloads = None;
        if let Some(c) = self.client() {
            let key = server_key(
                c.base_url().as_str(),
                c.auth().username().unwrap_or_default(),
            );
            let cache = AudioCache::new(
                &self.cache_dir,
                &self.data_dir,
                &key,
                self.config.offline.cache_mb << 20,
            );
            self.session.set_cache(Some(Arc::new(cache)));
            self.session
                .apply(&self.config.playback, &self.config.offline);
            self.kept.downloads = Some(Arc::new(Downloads::open(&self.data_dir, &key)));
            self.keep_favorites();
            self.follow_playlists();
            self.download();
        }
        self.show_offline();
    }

    /// The songs kept and the one downloading, to mark rows by.
    pub(super) fn marks(&self) -> Marks {
        Marks {
            kept: self
                .session
                .cache()
                .map(|c| c.pinned().into_iter().map(|s| s.id).collect())
                .unwrap_or_default(),
            now: self.kept.downloads.as_ref().and_then(|d| d.state().current),
        }
    }

    /// Keep songs offline: they join the downloads.
    pub fn keep(&mut self, songs: Vec<ss::Child>) {
        let (Some(d), Some(cache)) = (&self.kept.downloads, self.session.cache()) else {
            return;
        };
        d.add(songs, &cache);
        self.download();
        self.show_offline();
    }

    /// Songs no longer kept: their files go, and they leave the downloads.
    pub fn unkeep(&mut self, ids: &[String]) {
        if let Some(d) = &self.kept.downloads {
            d.remove(ids);
        }
        self.session.unpin(ids);
        self.show_offline();
    }

    /// Work off the downloads, unless that runs already or is paused.
    pub(super) fn download(&mut self) {
        let Some(d) = self.kept.downloads.clone() else {
            return;
        };
        let running = self.kept.run.as_ref().is_some_and(|r| !r.is_finished());
        if running || self.kept.paused || d.is_empty() {
            return;
        }
        let (session, to) = (Arc::clone(&self.session), self.to.clone());
        self.kept.run = Some(tokio::spawn(async move {
            let changed = {
                let to = to.clone();
                move || {
                    let _ = to.send(Msg::Offline(OfflineMsg::Downloads));
                }
            };
            let run = d.run(&session, true, &changed).await;
            let _ = to.send(Msg::Offline(OfflineMsg::Downloaded(run)));
        }));
    }

    pub(super) fn downloaded(&mut self, run: Run) {
        self.kept.run = None;
        if run == Run::Retry {
            let to = self.to.clone();
            tokio::spawn(async move {
                tokio::time::sleep(RETRY).await;
                let _ = to.send(Msg::Offline(OfflineMsg::Downloads));
            });
        } else {
            // Songs queued meanwhile.
            self.download();
        }
        self.show_offline();
    }

    pub fn pause_downloads(&mut self, paused: bool) {
        self.kept.paused = paused;
        if paused {
            if let Some(run) = self.kept.run.take() {
                run.abort();
            }
        } else {
            self.download();
        }
        self.show_offline();
    }

    pub fn cancel_downloads(&mut self) {
        if let Some(d) = &self.kept.downloads {
            d.clear();
        }
        if let Some(run) = self.kept.run.take() {
            run.abort();
        }
        self.show_offline();
    }

    pub fn retry_downloads(&mut self) {
        if let Some(d) = &self.kept.downloads {
            d.retry();
        }
        self.download();
        self.show_offline();
    }

    /// With Keep favorites offline, have the server's favorites downloaded, and those no longer favorites go.
    pub(super) fn keep_favorites(&mut self) {
        let Some(c) = self.client() else { return };
        if !self.config.offline.auto_favorites || self.kept.downloads.is_none() {
            return;
        }
        let to = self.to.clone();
        tokio::spawn(async move {
            match c.get_starred2().await {
                Ok(starred) => {
                    let _ = to.send(Msg::Offline(OfflineMsg::Favorites(starred.song)));
                }
                Err(e) => tracing::warn!("cannot keep the favorites offline: {e}"),
            }
        });
    }

    /// Ask the server for the playlists kept offline, so that songs added to them since follow.
    fn follow_playlists(&self) {
        let (Some(c), Some(d)) = (self.client(), &self.kept.downloads) else {
            return;
        };
        if self.config.offline.offline_mode {
            return;
        }
        for kept in d.playlists() {
            let (c, to) = (c.clone(), self.to.clone());
            tokio::spawn(async move {
                match c.get_playlist(&kept.id).await {
                    Ok(p) => {
                        let _ = to.send(Msg::Offline(OfflineMsg::KeptPlaylist(p)));
                    }
                    Err(e) => tracing::info!("cannot follow the playlist {}: {e}", kept.name),
                }
            });
        }
    }

    /// The server's playlist as it is now: where it is kept offline, its new songs are downloaded.
    pub(super) fn playlist_seen(&mut self, playlist: &ss::Playlist) {
        if let (Some(d), Some(cache)) = (&self.kept.downloads, self.session.cache())
            && d.playlist_seen(&playlist.id, &playlist.name, playlist.entry.clone(), &cache)
        {
            self.download();
            self.show_offline();
        }
    }

    pub(super) fn favorites(&mut self, songs: Vec<ss::Child>) {
        if !self.config.offline.auto_favorites {
            return;
        }
        if let (Some(d), Some(cache)) = (&self.kept.downloads, self.session.cache()) {
            d.keep_favorites(songs, &cache);
            self.download();
            self.show_offline();
        }
    }

    // ------------------------------------------------------------------ what is shown

    /// Show what is kept and downloading: the Offline page, the settings, the album open and the marks in lists.
    pub(super) fn show_offline(&mut self) {
        let Some(app) = self.ui() else { return };
        let cache = self.session.cache();
        let pinned = cache.as_ref().map(|c| c.pinned()).unwrap_or_default();
        let state = self
            .kept
            .downloads
            .as_ref()
            .map(|d| d.state())
            .unwrap_or_default();

        // Albums of which two songs or more are kept, in the order they were first kept; the other songs alone.
        let mut albums: Vec<ss::Album> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for s in &pinned {
            let Some(id) = s.album_id.clone() else {
                continue;
            };
            let i = *at.entry(id.clone()).or_insert_with(|| {
                albums.push(ss::Album {
                    id,
                    name: s.album.clone().unwrap_or_default(),
                    artist: s.artist.clone(),
                    cover_art: s.cover_art.clone(),
                    year: s.year,
                    ..ss::Album::default()
                });
                albums.len() - 1
            });
            albums[i].song.push(s.clone());
        }
        let singles: Vec<ss::Child> = pinned
            .iter()
            .filter(|s| {
                s.album_id
                    .as_ref()
                    .and_then(|id| at.get(id))
                    .is_none_or(|&i| albums[i].song.len() < 2)
            })
            .cloned()
            .collect();
        albums.retain(|a| a.song.len() >= 2);
        for a in &mut albums {
            a.song
                .sort_by_key(|s| (s.disc_number.unwrap_or(0), s.track.unwrap_or(0)));
            a.song = super::album::by_format(std::mem::take(&mut a.song)).0;
        }
        self.kept.albums = albums;
        self.kept.singles = singles;
        self.kept.rows = self.rows(&self.kept.albums);
        self.kept.lines.set_vec(lines(&self.kept.rows));
        let marks = Marks {
            kept: pinned.iter().map(|s| s.id.clone()).collect(),
            now: state.current.clone(),
        };
        self.kept.singles_model.set_vec(
            self.kept
                .singles
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string(), marks.of(&s.id)))
                .collect::<Vec<_>>(),
        );

        // What is downloading, by album, in the order of the queue.
        let mut kept_of: HashMap<&str, i32> = HashMap::new();
        for s in &pinned {
            if let Some(a) = &s.album_id {
                *kept_of.entry(a.as_str()).or_default() += 1;
            }
        }
        let mut loads: Vec<(String, OfflineLoad, Option<String>)> = Vec::new();
        for s in &state.songs {
            let group = s.album_id.clone().unwrap_or_else(|| s.id.clone());
            let now = state.current.as_deref() == Some(s.id.as_str());
            let i = match loads.iter().position(|(g, _, _)| *g == group) {
                Some(i) => i,
                None => {
                    let done = s
                        .album_id
                        .as_deref()
                        .and_then(|a| kept_of.get(a))
                        .copied()
                        .unwrap_or(0);
                    let load = OfflineLoad {
                        title: s.album.clone().unwrap_or_else(|| s.title.clone()).into(),
                        artist: s.artist_name().into(),
                        done,
                        total: done,
                        ..OfflineLoad::default()
                    };
                    loads.push((group, load, s.cover_art.clone()));
                    loads.len() - 1
                }
            };
            let load = &mut loads[i].1;
            load.total += 1;
            if now {
                load.song = s.title.as_str().into();
            }
        }
        self.kept.load_covers = loads.iter().filter_map(|(_, _, c)| c.clone()).collect();
        let loads: Vec<OfflineLoad> = loads
            .into_iter()
            .map(|(_, mut load, cover)| {
                if let Some(c) = cover {
                    load.cover = self.covers.get(&c).unwrap_or_default();
                }
                load
            })
            .collect();

        let usage = cache.as_ref().map(|c| c.pinned_usage()).unwrap_or_default();
        let o = app.global::<Offline>();
        o.set_mode(self.config.offline.offline_mode);
        o.set_favorites(self.config.offline.auto_favorites);
        o.set_albums(self.kept.albums.len() as i32);
        o.set_singles(self.kept.singles.len() as i32);
        o.set_megabytes(megabytes(usage.bytes));
        o.set_loads(ModelRc::new(VecModel::from(loads)));
        o.set_done(state.done as i32);
        o.set_total((state.done + state.failed) as i32 + state.songs.len() as i32);
        o.set_failed(state.failed_songs.len() as i32);
        o.set_paused(self.kept.paused);
        o.set_album_rows(ModelRc::from(Rc::clone(&self.kept.lines)));
        o.set_songs(ModelRc::from(Rc::clone(&self.kept.singles_model)));

        let s = app.global::<Settings>();
        s.set_kept_songs(pinned.len() as i32);
        s.set_kept_megabytes(megabytes(usage.bytes));
        s.set_cache_megabytes(megabytes(
            cache.as_ref().map(|c| c.usage().bytes).unwrap_or(0),
        ));

        self.show_album_offline(&marks, &state.songs);
        self.show_playlist_offline(&marks, &state.songs);
        self.show_kept_playlists(&marks);
        self.mark_lists(&marks);
    }

    /// The playlists kept offline on the Offline page, with how many of their songs are kept.
    fn show_kept_playlists(&self, marks: &Marks) {
        let Some(app) = self.ui() else { return };
        let lists: Vec<KeptPlaylist> = self
            .kept
            .downloads
            .as_ref()
            .map(|d| d.playlists())
            .unwrap_or_default()
            .into_iter()
            .map(|p| KeptPlaylist {
                id: p.id.as_str().into(),
                name: p.name.as_str().into(),
                songs: p.songs.len() as i32,
                kept: p.songs.iter().filter(|s| marks.kept.contains(*s)).count() as i32,
            })
            .collect();
        app.global::<Offline>()
            .set_playlists(ModelRc::new(VecModel::from(lists)));
    }

    /// The offline state of the playlist open: whether it can be kept, is downloading, or is kept.
    fn show_playlist_offline(&self, marks: &Marks, waiting: &[ss::Child]) {
        let (Some(app), Some(playlist)) = (self.ui(), self.playlists.open()) else {
            return;
        };
        let lib = app.global::<Library>();
        let mut info = lib.get_playlist();
        if info.id != playlist.id.as_str() {
            return;
        }
        let catalogue = self.catalogue();
        let songs: HashSet<&str> = playlist
            .entry
            .iter()
            .map(|s| s.id.as_str())
            .filter(|id| catalogue.source(id) == Where::Server)
            .collect();
        let kept = self
            .kept
            .downloads
            .as_ref()
            .is_some_and(|d| d.playlists().iter().any(|p| p.id == playlist.id));
        info.kept = songs.iter().filter(|id| marks.kept.contains(**id)).count() as i32;
        info.offline = if self.kept.downloads.is_none() || songs.is_empty() {
            -1
        } else if kept && waiting.iter().any(|s| songs.contains(&s.id.as_str())) {
            1
        } else if kept {
            2
        } else {
            0
        };
        lib.set_playlist(info);
    }

    /// The offline state of the album open: whether it can be kept, is downloading, or is kept.
    fn show_album_offline(&self, marks: &Marks, waiting: &[ss::Child]) {
        let (Some(app), Some(album)) = (self.ui(), self.album.open()) else {
            return;
        };
        let lib = app.global::<Library>();
        let mut info = lib.get_album();
        if info.id != album.id.as_str() {
            return;
        }
        let catalogue = self.catalogue();
        let songs: Vec<&str> = album
            .song
            .iter()
            .map(|s| s.id.as_str())
            .filter(|id| catalogue.source(id) == Where::Server)
            .collect();
        info.kept = songs.iter().filter(|id| marks.kept.contains(**id)).count() as i32;
        info.offline =
            if self.kept.downloads.is_none() || self.in_library(&album.id) || songs.is_empty() {
                -1
            } else if waiting.iter().any(|s| songs.contains(&s.id.as_str())) {
                1
            } else if info.kept as usize == songs.len() {
                2
            } else {
                0
            };
        lib.set_album(info);
    }

    /// Mark the songs kept and the one downloading in every list.
    fn mark_lists(&self, marks: &Marks) {
        for source in SONG_LISTS {
            let rows = self.list(source).1;
            for i in 0..rows.row_count() {
                if let Some(mut row) = rows.row_data(i) {
                    let now = marks.of(&row.id);
                    if now != row.offline {
                        row.offline = now;
                        rows.set_row_data(i, row);
                    }
                }
            }
        }
    }

    /// A cover came: the downloads of its album show it.
    pub(super) fn offline_cover(&mut self, id: &str, image: &Image) {
        for line in &self.kept.rows {
            for i in 0..line.row_count() {
                if let Some(mut card) = line.row_data(i).filter(|c| {
                    self.kept
                        .albums
                        .iter()
                        .any(|a| a.id == c.id.as_str() && a.cover_art.as_deref() == Some(id))
                }) {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
        if self.kept.load_covers.iter().any(|c| c == id) {
            self.show_offline();
        }
    }

    /// The album `id` kept offline, for covers wanted.
    pub(super) fn kept_album(&self, id: &str) -> Option<&ss::Album> {
        self.kept.albums.iter().find(|a| a.id == id)
    }

    // ------------------------------------------------------------------ what the window asks

    /// The album page's button: keep the album, stop its downloads, or ask whether it goes.
    pub fn album_keep(&mut self) {
        let (Some(album), Some(app)) = (self.album.open().cloned(), self.ui()) else {
            return;
        };
        let catalogue = self.catalogue();
        let ids: Vec<String> = album
            .song
            .iter()
            .map(|s| s.id.clone())
            .filter(|id| catalogue.source(id) == Where::Server)
            .collect();
        match app.global::<Library>().get_album().offline {
            0 => self.keep(album.song),
            1 => {
                if let Some(d) = &self.kept.downloads {
                    d.remove(&ids);
                }
                self.show_offline();
            }
            2 => self.ask_unkeep(ids, &album.name),
            _ => {}
        }
    }

    /// The playlist page's button: keep the playlist (and the songs added to it later), stop its downloads, or
    /// ask whether it goes.
    pub fn playlist_keep(&mut self) {
        let (Some(playlist), Some(app), Some(d), Some(cache)) = (
            self.playlists.open().cloned(),
            self.ui(),
            self.kept.downloads.clone(),
            self.session.cache(),
        ) else {
            return;
        };
        match app.global::<Library>().get_playlist().offline {
            0 => {
                d.keep_playlist(&playlist.id, &playlist.name, playlist.entry, &cache);
                self.download();
            }
            1 => d.remove(&d.unkeep_playlist(&playlist.id)),
            2 => self.unkeep_playlist(&playlist.id),
            _ => {}
        }
        self.show_offline();
    }

    /// Ask whether the playlist `id` kept offline goes from there, with its songs no other playlist kept holds.
    pub fn unkeep_playlist(&mut self, id: &str) {
        let Some(d) = &self.kept.downloads else {
            return;
        };
        let Some(name) = d
            .playlists()
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.name)
        else {
            return;
        };
        self.ask_unkeep(Vec::new(), &name);
        self.kept.unkeeping_playlist = Some(id.to_string());
    }

    /// Play the playlist `id` kept offline, from what is kept of it.
    pub fn play_kept_playlist(&mut self, id: &str) {
        let Some(kept) = self
            .kept
            .downloads
            .as_ref()
            .and_then(|d| d.playlists().into_iter().find(|p| p.id == id))
        else {
            return;
        };
        let pinned = self.session.cache().map(|c| c.pinned()).unwrap_or_default();
        let songs: Vec<ss::Child> = kept
            .songs
            .iter()
            .filter_map(|id| pinned.iter().find(|s| s.id == *id).cloned())
            .collect();
        self.play(&songs, 0);
    }

    /// Ask whether the songs `ids`, of `name`, go from offline.
    fn ask_unkeep(&mut self, ids: Vec<String>, name: &str) {
        let Some(app) = self.ui() else { return };
        self.kept.unkeeping = ids;
        self.kept.unkeeping_playlist = None;
        let lib = app.global::<Library>();
        lib.set_ask_subject(name.into());
        lib.set_ask(Ask::Unkeep);
    }

    pub fn unkeep_album(&mut self, id: &str) {
        if let Some(a) = self.kept_album(id) {
            let (ids, name) = (
                a.song.iter().map(|s| s.id.clone()).collect(),
                a.name.clone(),
            );
            self.ask_unkeep(ids, &name);
        }
    }

    pub fn ask_unkeep_all(&self) {
        if let Some(app) = self.ui() {
            app.global::<Library>().set_ask(Ask::UnkeepAll);
        }
    }

    pub(super) fn answer_unkeep(&mut self, ask: Ask) {
        let playlist = self.kept.unkeeping_playlist.take();
        let ids = match ask {
            Ask::Unkeep => match (playlist, &self.kept.downloads) {
                (Some(id), Some(d)) => d.unkeep_playlist(&id),
                _ => std::mem::take(&mut self.kept.unkeeping),
            },
            _ => {
                if let Some(d) = &self.kept.downloads {
                    for p in d.playlists() {
                        d.unkeep_playlist(&p.id);
                    }
                }
                self.cancel_downloads();
                self.session
                    .cache()
                    .map(|c| c.pinned().into_iter().map(|s| s.id).collect())
                    .unwrap_or_default()
            }
        };
        self.unkeep(&ids);
    }

    pub fn play_kept_album(&mut self, id: &str) {
        if let Some(songs) = self.kept_album(id).map(|a| a.song.clone()) {
            self.play(&songs, 0);
        }
    }

    pub fn enqueue_kept_album(&mut self, id: &str) {
        if let Some(songs) = self.kept_album(id).map(|a| a.song.clone()) {
            self.enqueue_songs_of(id, &songs);
        }
    }

    pub fn play_single(&mut self, i: usize) {
        let songs = self.kept.singles.clone();
        self.play(&songs, i);
    }

    pub fn single(&self, i: usize) -> Option<ss::Child> {
        self.kept.singles.get(i).cloned()
    }

    pub(super) fn singles(&self) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        (&self.kept.singles, &self.kept.singles_model)
    }

    pub fn open_offline_settings(&self) {
        if let Some(app) = self.ui() {
            app.global::<Settings>().set_group(Group::Offline);
            app.global::<Library>().set_view(View::Settings);
        }
    }

    pub fn keep_picked(&mut self) {
        let songs = self.picked_songs();
        self.keep(songs);
    }

    pub fn unkeep_picked(&mut self) {
        let ids: Vec<String> = self.picked_songs().into_iter().map(|s| s.id).collect();
        self.unkeep(&ids);
    }

    /// Whether the songs picked are all kept, for the menu.
    pub(super) fn show_picked_kept(&self) {
        let Some(app) = self.ui() else { return };
        let marks = self.marks();
        let songs = self.picked_songs();
        let kept = !songs.is_empty() && songs.iter().all(|s| marks.kept.contains(&s.id));
        app.global::<Songs>().set_kept(kept);
    }

    // ------------------------------------------------------------------ playing only what is kept

    /// Of `songs`, those that play offline (kept, or of the local library) where only they play, and where the
    /// `start`th is among them then.
    pub(crate) fn playable(&self, songs: &[ss::Child], start: usize) -> (Vec<ss::Child>, usize) {
        if !self.config.offline.offline_mode || self.kept.downloads.is_none() {
            return (songs.to_vec(), start);
        }
        let marks = self.marks();
        let catalogue = self.catalogue();
        let keeps =
            |s: &ss::Child| catalogue.source(&s.id) == Where::Library || marks.kept.contains(&s.id);
        let start = songs.iter().take(start).filter(|s| keeps(s)).count();
        (songs.iter().filter(|s| keeps(s)).cloned().collect(), start)
    }

    /// Play `songs` from the `start`th: where only what is kept plays, only those of them.
    pub(super) fn play(&self, songs: &[ss::Child], start: usize) {
        let (songs, start) = self.playable(songs, start);
        if !songs.is_empty() {
            self.session.play_songs(&songs, start);
        }
    }

    pub(super) fn enqueue(&self, songs: &[ss::Child], next: bool) {
        let (songs, _) = self.playable(songs, 0);
        if next {
            self.session.enqueue_next(&songs);
        } else {
            self.session.enqueue(&songs);
        }
    }

    // ------------------------------------------------------------------ settings

    /// The settings of Offline and storage as the page shows them.
    pub(super) fn show_offline_settings(&self, s: &Settings) {
        let o = &self.config.offline;
        s.set_auto_favorites(o.auto_favorites);
        s.set_keep_quality(match o.download_bit_rate {
            None => 0,
            Some(kbps) => 1 + nearest(&BIT_RATES, kbps) as i32,
        });
        s.set_preload(nearest(&PRELOAD_SONGS, self.config.playback.preload_songs) as i32);
        let cache = (0..CACHE_MB.len()).min_by_key(|&i| CACHE_MB[i].abs_diff(o.cache_mb));
        s.set_cache(cache.unwrap_or(0) as i32);
    }

    pub fn set_offline_mode(&mut self, on: bool) {
        self.config.offline.offline_mode = on;
        self.save();
        self.show_offline();
    }

    pub fn set_auto_favorites(&mut self, on: bool) {
        self.config.offline.auto_favorites = on;
        self.save();
        if on {
            self.keep_favorites();
        } else if let (Some(d), Some(cache)) = (&self.kept.downloads, self.session.cache()) {
            d.stop_favorites(&cache);
        }
        self.show_offline();
    }

    pub fn set_keep_quality(&mut self, i: usize) {
        self.config.offline.download_bit_rate =
            i.checked_sub(1).and_then(|i| BIT_RATES.get(i)).copied();
        self.chosen();
    }

    pub fn set_preload(&mut self, i: usize) {
        self.config.playback.preload_songs = PRELOAD_SONGS.get(i).copied().unwrap_or(0);
        self.chosen();
    }

    /// The session makes the cache smaller or larger at once.
    pub fn set_cache_size(&mut self, i: usize) {
        self.config.offline.cache_mb = CACHE_MB.get(i).copied().unwrap_or(0);
        self.chosen();
        self.show_offline();
    }

    pub fn clear_cache(&mut self) {
        if let Some(c) = self.session.cache()
            && let Err(e) = c.clear()
        {
            tracing::warn!("cannot empty the song cache: {e}");
        }
        self.show_offline();
    }
}

/// Bytes as whole MiB, as the window shows sizes.
fn megabytes(bytes: u64) -> i32 {
    i32::try_from(bytes >> 20).unwrap_or(i32::MAX)
}

// SPDX-License-Identifier: GPL-3.0-only
//! The player on the UI thread: the albums and songs of the server chosen (or of the local library alone) in the
//! window's models, the player bar following the engine, and the settings, kept in the configuration file the
//! terminal player shares. What the server is asked comes back as a [`Msg`]; answers to questions asked again
//! since are left alone.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use infrasonic_core::engine::output::OutputFactory;
use infrasonic_core::engine::{Command, PlayState, RepeatMode, Snapshot};
use infrasonic_core::local::{LocalLibrary, Order};
use infrasonic_core::scrobbles::ScrobbleStore;
use infrasonic_core::settings::{Language, ReplayGainSetting};
use infrasonic_core::{Config, Session, SessionEvent, is_local_item};
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tokio::sync::mpsc::UnboundedSender;

use crate::covers::{Covers, Pixels};
use crate::server::{Checked, Field, Form};
use crate::ui::{
    AlbumCard, AlbumInfo, AlbumList, AlbumRow, App, Group, Library, NowPlaying, Player, Repeat,
    ServerRow, Settings, SongRow, Theme, View,
};

/// The crossfades to choose from, in seconds, as the settings page lists them.
pub const CROSSFADES: [f32; 6] = [0.0, 2.0, 4.0, 6.0, 8.0, 12.0];
/// Albums or songs asked of the server at a time.
const PAGE: u32 = 200;
/// How often a scan on the server is asked about while it runs.
const SCAN_POLL: Duration = Duration::from_secs(2);

/// What the player's threads and the server's answers send to the UI thread. `asked` is the number of the
/// question.
#[derive(Debug)]
pub enum Msg {
    /// A cover made small, or none.
    Cover(String, Option<Pixels>),
    /// The scan of the library folders ended: the number of songs, or what went wrong.
    Scanned(Result<usize, String>),
    /// The folder picked to add to the library.
    Folder(Option<PathBuf>),
    /// The server answered on connecting.
    Connected(u64, Result<ss::ServerInfo, String>),
    /// A page of the open album list, from `offset` on.
    Albums(u64, u32, Result<Vec<ss::Album>, String>),
    /// A page of all songs, from `offset` on.
    Songs(u64, u32, Result<Vec<ss::Child>, String>),
    /// The album to open.
    Album(u64, Result<ss::Album, String>),
    /// What the server found.
    Found(u64, Result<ss::SearchResult3, String>),
    /// Songs to play from the start.
    Play(Result<Vec<ss::Child>, String>),
    /// How far the server's scan is.
    ServerScan(u64, Result<ss::ScanStatus, String>),
    /// The server of the form answered; keep it where `true`.
    Checked(u64, bool, Box<Result<Checked, (Field, String)>>),
}

/// The server the library comes from.
#[derive(Debug)]
struct Server {
    name: String,
    client: ss::Client,
    /// Its name and version, once it answered.
    kind: String,
}

/// The numbers of the latest questions; answers to older ones are left alone.
#[derive(Debug, Default)]
struct Asked {
    count: u64,
    connect: u64,
    list: u64,
    album: u64,
    search: u64,
    scan: u64,
    form: u64,
}

/// What the open list is, so that it can grow.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Listing {
    Albums(AlbumList),
    Songs,
}

/// Makes the audio output of a new session.
pub type Output = Box<dyn Fn() -> Box<dyn OutputFactory>>;

pub struct Desktop {
    app: slint::Weak<App>,
    library: Arc<LocalLibrary>,
    session: Arc<Session>,
    output: Output,
    data_dir: PathBuf,
    config: Config,
    config_path: PathBuf,
    covers: Covers,
    to: UnboundedSender<Msg>,
    /// The server chosen; none: the local library alone.
    server: Option<Server>,
    asked: Asked,
    listing: Listing,
    /// Where the open list goes on, while it is not whole, and whether that is asked for already.
    next: Option<u32>,
    loading: bool,
    /// The albums of the open list, and the grid's lines of them.
    albums: Vec<ss::Album>,
    album_rows: Vec<Rc<VecModel<AlbumCard>>>,
    album_lines: Rc<VecModel<AlbumRow>>,
    columns: usize,
    /// The open album.
    album: Option<ss::Album>,
    album_songs: Rc<VecModel<SongRow>>,
    /// All songs, once Songs was opened.
    songs: Vec<ss::Child>,
    songs_model: Rc<VecModel<SongRow>>,
    query: String,
    found: ss::SearchResult3,
    found_rows: Vec<Rc<VecModel<AlbumCard>>>,
    found_lines: Rc<VecModel<AlbumRow>>,
    found_songs: Rc<VecModel<SongRow>>,
    scanning: bool,
    server_scanning: bool,
    /// The song the player bar shows: id, favorite, cover.
    now: Option<(String, bool)>,
    now_cover: Option<String>,
    /// Passwords go to the system's keyring; else, as in tests, into the configuration file.
    pub keyring: bool,
}

impl std::fmt::Debug for Desktop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Desktop")
            .field("server", &self.server)
            .field("albums", &self.albums.len())
            .field("columns", &self.columns)
            .field("scanning", &self.scanning)
            .finish_non_exhaustive()
    }
}

impl Desktop {
    /// The player on the local library alone, until [`Desktop::start`] picks a server. Its data (the plays kept
    /// for the server) is in `data_dir`.
    pub fn new(
        app: &App,
        library: Arc<LocalLibrary>,
        output: Output,
        data_dir: PathBuf,
        config: Config,
        config_path: PathBuf,
        to: UnboundedSender<Msg>,
    ) -> Rc<RefCell<Self>> {
        let side = (256.0 * app.window().scale_factor()).ceil() as u32;
        let covers = Covers::new(Arc::clone(&library), side, to.clone());
        let session = session(None, &config, output(), &library, &data_dir);
        let d = Self {
            app: app.as_weak(),
            library,
            session,
            output,
            data_dir,
            config,
            config_path,
            covers,
            to,
            server: None,
            asked: Asked::default(),
            listing: Listing::Albums(AlbumList::All),
            next: None,
            loading: false,
            albums: Vec::new(),
            album_rows: Vec::new(),
            album_lines: Rc::default(),
            columns: 1,
            album: None,
            album_songs: Rc::default(),
            songs: Vec::new(),
            songs_model: Rc::default(),
            query: String::new(),
            found: ss::SearchResult3::default(),
            found_rows: Vec::new(),
            found_lines: Rc::default(),
            found_songs: Rc::default(),
            scanning: false,
            server_scanning: false,
            now: None,
            now_cover: None,
            keyring: true,
        };
        let lib = app.global::<Library>();
        lib.set_album_rows(ModelRc::from(Rc::clone(&d.album_lines)));
        lib.set_found_albums(ModelRc::from(Rc::clone(&d.found_lines)));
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
            Msg::Connected(n, r) if n == self.asked.connect => self.connected(r),
            Msg::Albums(n, offset, r) if n == self.asked.list => {
                let page = self.page(offset, r);
                self.append_albums(page);
            }
            Msg::Songs(n, offset, r) if n == self.asked.list => {
                let page = self.page(offset, r);
                self.append_songs(page);
            }
            Msg::Album(n, r) if n == self.asked.album => match r {
                Ok(album) => self.show_album(album),
                Err(e) => tracing::warn!("cannot open the album: {e}"),
            },
            Msg::Found(n, r) if n == self.asked.search => match r {
                Ok(found) => self.show_found(found),
                Err(e) => tracing::warn!("the server's search failed: {e}"),
            },
            Msg::Play(Ok(songs)) => self.session.play_songs(&songs, 0),
            Msg::Play(Err(e)) => tracing::warn!("cannot play: {e}"),
            Msg::ServerScan(n, r) if n == self.asked.scan => self.server_scanned(r),
            Msg::Checked(n, keep, r) if n == self.asked.form => self.checked(keep, *r),
            // An answer to a question asked again since.
            _ => {}
        }
    }

    fn ui(&self) -> Option<App> {
        self.app.upgrade()
    }

    /// Ask in the background; the answer comes as the message `msg` makes of it, with the question's number.
    fn ask<T: Send + 'static>(
        &mut self,
        question: impl Future<Output = T> + Send + 'static,
        msg: impl FnOnce(u64, T) -> Msg + Send + 'static,
    ) -> u64 {
        self.asked.count += 1;
        let n = self.asked.count;
        let to = self.to.clone();
        tokio::spawn(async move {
            let _ = to.send(msg(n, question.await));
        });
        n
    }

    fn client(&self) -> Option<ss::Client> {
        self.server.as_ref().map(|s| s.client.clone())
    }

    /// Show the page or what went wrong, and where the list goes on from.
    fn page<T>(&mut self, offset: u32, r: Result<Vec<T>, String>) -> Vec<T> {
        self.loading = false;
        let page = r.unwrap_or_else(|e| {
            tracing::warn!("the server does not answer: {e}");
            if let Some(app) = self.ui() {
                app.global::<Library>().set_problem(true);
            }
            Vec::new()
        });
        let whole =
            page.len() < PAGE as usize || self.listing == Listing::Albums(AlbumList::Random);
        self.next = (!whole).then(|| offset + page.len() as u32);
        page
    }

    // ------------------------------------------------------------------ servers

    /// Choose the server `name`, or none, and keep the choice.
    pub fn choose(&mut self, name: Option<String>) {
        match &name {
            Some(n) => {
                self.config.default_profile = Some(n.clone());
                self.config.local.without_server = false;
            }
            None => self.config.local.without_server = true,
        }
        self.save();
        self.start(name);
    }

    /// Play from the server `name`, or from the local library alone: a new session, the library pages anew.
    pub fn start(&mut self, name: Option<String>) {
        self.session.send(Command::Stop);
        self.keep_queue();
        let picked = name.and_then(|n| self.config.profiles.get(&n).cloned().map(|p| (n, p)));
        self.server =
            picked.and_then(
                |(name, p)| match infrasonic_core::config::client(&name, &p) {
                    Ok(client) => Some(Server {
                        name,
                        client,
                        kind: String::new(),
                    }),
                    Err(e) => {
                        tracing::warn!("cannot use the server {name}: {e}");
                        None
                    }
                },
            );
        let client = self.client();
        self.session = session(
            client.as_ref(),
            &self.config,
            (self.output)(),
            &self.library,
            &self.data_dir,
        );
        self.covers.set_server(client.clone());
        self.server_scanning = false;
        if let Some(c) = client {
            self.asked.connect = self.ask(
                async move { c.connect().await.map_err(|e| e.to_string()) },
                Msg::Connected,
            );
        }
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_problem(false);
        self.show_servers(&app);
        let view = lib.get_view();
        self.search(&self.query.clone());
        self.show_list(AlbumList::All);
        match view {
            View::Songs => self.show_songs(),
            View::Albums | View::Album => {}
            other => lib.set_view(other),
        }
    }

    /// Save the queue on the server, where that is set.
    fn keep_queue(&self) {
        if self.server.is_some() && self.config.playback.sync_queue {
            let session = Arc::clone(&self.session);
            tokio::spawn(async move {
                if let Err(e) = session.save_play_queue().await {
                    tracing::warn!("cannot save the queue on the server: {e}");
                }
            });
        }
    }

    /// The session, to save its queue on the server when the player closes, where that is set.
    pub fn closing(&self) -> Option<Arc<Session>> {
        (self.server.is_some() && self.config.playback.sync_queue)
            .then(|| Arc::clone(&self.session))
    }

    fn connected(&mut self, r: Result<ss::ServerInfo, String>) {
        let (Some(server), Some(app)) = (self.server.as_mut(), self.app.upgrade()) else {
            return;
        };
        match r {
            Ok(info) => {
                server.kind = [info.server_type, info.server_version]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
                let client = server.client.clone();
                if self.config.playback.sync_queue && self.session.snapshot().queue.is_empty() {
                    let session = Arc::clone(&self.session);
                    tokio::spawn(async move {
                        if let Err(e) = session.load_play_queue().await {
                            tracing::warn!("cannot load the queue from the server: {e}");
                        }
                    });
                }
                self.asked.scan = self.ask(
                    async move { client.get_scan_status().await.map_err(|e| e.to_string()) },
                    Msg::ServerScan,
                );
            }
            Err(e) => {
                tracing::warn!("the server does not answer: {e}");
                app.global::<Library>().set_problem(true);
            }
        }
        self.show_servers(&app);
    }

    fn show_servers(&self, app: &App) {
        let s = app.global::<Settings>();
        let current = self.server.as_ref().map(|s| s.name.as_str());
        s.set_servers(ModelRc::new(VecModel::from(
            self.config
                .profiles
                .iter()
                .map(|(name, p)| ServerRow {
                    name: name.as_str().into(),
                    address: crate::server::address(p).into(),
                    current: current == Some(name.as_str()),
                })
                .collect::<Vec<_>>(),
        )));
        s.set_server_kind(
            self.server
                .as_ref()
                .map(|s| s.kind.as_str())
                .unwrap_or_default()
                .into(),
        );
        s.set_server_scanning(self.server_scanning);
        s.set_sync_queue(self.config.playback.sync_queue);
        s.set_scrobble(self.config.playback.scrobble);
        let lib = app.global::<Library>();
        lib.set_empty(
            self.server.is_none()
                && self.config.local.folders.is_empty()
                && self.library.is_empty(),
        );
        lib.set_server(self.server.is_some());
        lib.set_server_name(current.unwrap_or_default().into());
    }

    /// The `i`th profile, or none.
    fn profile_name(&self, i: i32) -> Option<String> {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.config.profiles.keys().nth(i).cloned())
    }

    pub fn choose_server(&mut self, i: i32) {
        let name = self.profile_name(i);
        self.choose(name);
    }

    /// Ask the server to read its music folders again.
    pub fn rescan_server(&mut self) {
        let Some(c) = self.client() else { return };
        self.asked.scan = self.ask(
            async move { c.start_scan().await.map_err(|e| e.to_string()) },
            Msg::ServerScan,
        );
    }

    fn server_scanned(&mut self, r: Result<ss::ScanStatus, String>) {
        let was = self.server_scanning;
        let status = match r {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("no scan status: {e}");
                ss::ScanStatus::default()
            }
        };
        self.server_scanning = status.scanning;
        if let Some(app) = self.ui() {
            let s = app.global::<Settings>();
            s.set_server_scanning(status.scanning);
            s.set_server_songs(status.count.map_or(-1, |n| n.min(i32::MAX as u64) as i32));
        }
        if status.scanning {
            if let Some(c) = self.client() {
                self.asked.scan = self.ask(
                    async move {
                        tokio::time::sleep(SCAN_POLL).await;
                        c.get_scan_status().await.map_err(|e| e.to_string())
                    },
                    Msg::ServerScan,
                );
            }
        } else if was {
            // The library changed: show it anew.
            if let Listing::Albums(list) = self.listing {
                self.show_list(list);
            }
        }
    }

    pub fn set_sync_queue(&mut self, on: bool) {
        self.config.playback.sync_queue = on;
        self.save();
    }

    /// Applies from the next connection on.
    pub fn set_scrobble(&mut self, on: bool) {
        self.config.playback.scrobble = on;
        self.save();
    }

    /// Open the form for a new server, or for the `i`th.
    pub fn open_form(&mut self, i: Option<i32>) {
        let form = i
            .and_then(|i| self.profile_name(i))
            .and_then(|n| self.config.profiles.get(&n).map(|p| Form::of(&n, p)))
            .unwrap_or_default();
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        s.set_form_new(form.editing.is_none());
        s.set_form_editing(form.editing.unwrap_or_default().into());
        s.set_form_name(form.name.into());
        s.set_form_url(form.url.into());
        s.set_form_api_key(form.api_key);
        s.set_form_user(form.user.into());
        s.set_form_password(SharedString::new());
        s.set_form_key(form.key.into());
        s.set_form_self_signed(form.self_signed);
        s.set_form_plain(form.plain);
        s.set_form_problem(0);
        s.set_form_server(SharedString::new());
        s.set_form_busy(false);
        s.set_form_open(true);
        self.asked.form = 0;
    }

    /// Check the form's server; keep it if it answers, where `keep`.
    pub fn check_form(&mut self, keep: bool) {
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        let editing = s.get_form_editing().to_string();
        let form = Form {
            editing: (!s.get_form_new()).then_some(editing),
            name: s.get_form_name().into(),
            url: s.get_form_url().into(),
            api_key: s.get_form_api_key(),
            user: s.get_form_user().into(),
            password: s.get_form_password().into(),
            key: s.get_form_key().into(),
            self_signed: s.get_form_self_signed(),
            plain: s.get_form_plain(),
        };
        let kept = form
            .editing
            .as_ref()
            .and_then(|n| self.config.profiles.get(n).cloned());
        s.set_form_busy(true);
        self.asked.form = self.ask(form.check(kept), move |n, r| {
            Msg::Checked(n, keep, Box::new(r))
        });
    }

    fn checked(&mut self, keep: bool, r: Result<Checked, (Field, String)>) {
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        s.set_form_busy(false);
        let c = match r {
            Ok(c) => c,
            Err((field, e)) => {
                tracing::info!("the server does not take the form: {e}");
                s.set_form_server(SharedString::new());
                s.set_form_problem(match field {
                    Field::Address => 1,
                    Field::Login => 2,
                    Field::Certificate => 3,
                    Field::Other => 4,
                });
                return;
            }
        };
        s.set_form_problem(0);
        s.set_form_server(c.server.as_str().into());
        if !keep {
            return;
        }
        let Checked {
            name,
            mut profile,
            password,
            ..
        } = c;
        if let Some(pw) = password.filter(|_| profile.password_command.is_none()) {
            let stored = if self.keyring {
                infrasonic_core::config::store_password(&profile, &pw)
                    .inspect_err(|e| {
                        tracing::warn!("no keyring, the password goes into the file: {e}")
                    })
                    .is_ok()
            } else {
                false
            };
            if !stored {
                profile.password = Some(pw);
            }
        }
        if !s.get_form_new() {
            let old = s.get_form_editing().to_string();
            self.config.profiles.remove(&old);
        }
        self.config.profiles.insert(name.clone(), profile);
        s.set_form_open(false);
        self.choose(Some(name));
    }

    /// Forget the `i`th server; the library comes from the folders alone if it was the one chosen.
    pub fn remove_server(&mut self, i: i32) {
        let Some(name) = self.profile_name(i) else {
            return;
        };
        self.config.profiles.remove(&name);
        if self.config.default_profile.as_ref() == Some(&name) {
            self.config.default_profile = None;
        }
        self.save();
        if self.server.as_ref().is_some_and(|s| s.name == name) {
            self.choose(None);
        } else if let Some(app) = self.ui() {
            self.show_servers(&app);
        }
    }

    // ------------------------------------------------------------------ library

    /// Open the album list `list`: the server's, or the local library's.
    pub fn show_list(&mut self, list: AlbumList) {
        self.listing = Listing::Albums(list);
        self.asked.list = 0;
        self.albums.clear();
        self.next = None;
        self.loading = false;
        let local = self.server.is_none() || list == AlbumList::Local;
        if local {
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
        } else {
            self.next = Some(0);
        }
        self.relayout();
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_list(list);
            lib.set_problem(false);
            lib.set_view(View::Albums);
        }
        self.show_count();
        self.more();
    }

    pub fn show_songs(&mut self) {
        self.listing = Listing::Songs;
        self.asked.list = 0;
        self.next = None;
        self.loading = false;
        self.songs.clear();
        self.songs_model.set_vec(Vec::new());
        if self.server.is_none() {
            self.append_songs(self.library.songs(Order::Name));
        } else {
            self.next = Some(0);
        }
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Songs);
        }
        self.show_count();
        self.more();
    }

    /// The open list is scrolled near its end: ask for more of it, if there is more.
    pub fn more(&mut self) {
        let (Some(offset), false, Some(c)) = (self.next, self.loading, self.client()) else {
            return;
        };
        self.loading = true;
        self.asked.list = match self.listing {
            Listing::Albums(list) => {
                let kind = match list {
                    AlbumList::Random => ss::AlbumListType::Random,
                    AlbumList::Favorites => ss::AlbumListType::Starred,
                    AlbumList::Recent => ss::AlbumListType::Newest,
                    AlbumList::Played => ss::AlbumListType::Recent,
                    AlbumList::Frequent => ss::AlbumListType::Frequent,
                    _ => ss::AlbumListType::AlphabeticalByName,
                };
                self.ask(
                    async move {
                        c.get_album_list2(kind, PAGE, offset)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |n, r| Msg::Albums(n, offset, r),
                )
            }
            Listing::Songs => self.ask(
                async move {
                    let opts = ss::SearchOptions {
                        artist_count: 0,
                        album_count: 0,
                        song_count: PAGE,
                        song_offset: offset,
                        ..ss::SearchOptions::default()
                    };
                    // All songs: an empty search, as Navidrome and gonic answer it.
                    c.search3("", opts)
                        .await
                        .map(|r| r.song)
                        .map_err(|e| e.to_string())
                },
                move |n, r| Msg::Songs(n, offset, r),
            ),
        };
    }

    /// How many the open list holds, once it is whole.
    fn show_count(&self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_complete(self.next.is_none());
        lib.set_album_count(self.albums.len() as i32);
        lib.set_song_count(self.songs.len() as i32);
    }

    fn append_albums(&mut self, page: Vec<ss::Album>) {
        // The last line may take some of them; the lines from there on are made anew.
        let first = self.albums.len() / self.columns;
        self.albums.extend(page);
        self.album_rows.truncate(first);
        while self.album_lines.row_count() > first {
            self.album_lines.remove(first);
        }
        for line in self.rows(&self.albums[first * self.columns..]) {
            self.album_lines.push(AlbumRow {
                cards: ModelRc::from(Rc::clone(&line)),
            });
            self.album_rows.push(line);
        }
        self.show_count();
    }

    fn append_songs(&mut self, page: Vec<ss::Child>) {
        let first = self.songs.len();
        for (i, s) in page.iter().enumerate() {
            self.songs_model
                .push(song_row(s, (first + i + 1).to_string()));
        }
        self.songs.extend(page);
        self.show_count();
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
        self.album_lines.set_vec(lines(&self.album_rows));
        self.found_lines.set_vec(lines(&self.found_rows));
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

    /// Show the cover `id` on the tiles of the albums it belongs to; a server's covers have ids of their own.
    fn set_card_cover(&self, id: &str, image: &Image) {
        let albums: Vec<&str> = self
            .albums
            .iter()
            .chain(&self.found.album)
            .filter(|a| cover_id(a) == id)
            .map(|a| a.id.as_str())
            .collect();
        for line in self.album_rows.iter().chain(&self.found_rows) {
            for i in 0..line.row_count() {
                if let Some(mut card) = line.row_data(i).filter(|c| albums.contains(&c.id.as_str()))
                {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
    }

    /// Open the album `id`: of the local library now, of the server once it answers.
    pub fn open(&mut self, id: &str) {
        if is_local_item(id) {
            match self.library.album(id) {
                Ok(a) => self.show_album(a),
                Err(e) => tracing::warn!("cannot open the album {id}: {e}"),
            }
        } else if let Some(c) = self.client() {
            let id = id.to_string();
            self.asked.album = self.ask(
                async move { c.get_album(&id).await.map_err(|e| e.to_string()) },
                Msg::Album,
            );
        }
    }

    fn show_album(&mut self, album: ss::Album) {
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
        if is_local_item(id) {
            match self.library.album(id) {
                Ok(a) => self.session.play_songs(&a.song, 0),
                Err(e) => tracing::warn!("cannot play the album {id}: {e}"),
            }
        } else if let Some(c) = self.client() {
            let id = id.to_string();
            self.ask(
                async move {
                    c.get_album(&id)
                        .await
                        .map(|a| a.song)
                        .map_err(|e| e.to_string())
                },
                |_, r| Msg::Play(r),
            );
        }
    }

    /// Play random songs of the whole library (the server's, or the local one), as many as set.
    pub fn shuffle_all(&mut self) {
        let n = self.config.playback.random_songs.max(1);
        match self.client() {
            Some(c) if self.listing != Listing::Albums(AlbumList::Local) => {
                self.ask(
                    async move { c.get_random_songs(n, None).await.map_err(|e| e.to_string()) },
                    |_, r| Msg::Play(r),
                );
            }
            _ => {
                let mut songs = self.library.songs(Order::Name);
                songs.shuffle(&mut rand::rng());
                songs.truncate(n as usize);
                self.session.play_songs(&songs, 0);
            }
        }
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

    /// Make an item a favorite, or no longer: in the local library, or on the server.
    fn favor(&self, id: &str, target: ss::StarTarget, on: bool) -> bool {
        if is_local_item(id) {
            return self
                .library
                .set_favorite(id, on)
                .inspect_err(|e| tracing::warn!("cannot keep the favorite: {e}"))
                .is_ok();
        }
        let Some(c) = self.client() else { return false };
        tokio::spawn(async move {
            let r = if on {
                c.star(&target).await
            } else {
                c.unstar(&target).await
            };
            if let Err(e) = r {
                tracing::warn!("the server keeps no favorite: {e}");
            }
        });
        true
    }

    pub fn album_star(&mut self) {
        let Some(album) = &self.album else { return };
        let on = album.starred.is_none();
        if !self.favor(&album.id, ss::StarTarget::album(album.id.as_str()), on) {
            return;
        }
        if let Some(album) = &mut self.album {
            album.starred = on.then(|| "now".to_string());
        }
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
        if !self.favor(id, ss::StarTarget::id(id), on) {
            return;
        }
        self.session.mark_track_starred(id, on);
        let starred = on.then(|| "now".to_string());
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

    /// Search the local library now, and the server, whose finds come first once it answers.
    pub fn search(&mut self, query: &str) {
        self.query = query.trim().to_string();
        self.asked.search = 0;
        self.show_found(ss::SearchResult3::default());
        if let (Some(c), false) = (self.client(), self.query.is_empty()) {
            let q = self.query.clone();
            self.asked.search = self.ask(
                async move {
                    let opts = ss::SearchOptions {
                        artist_count: 0,
                        album_count: 20,
                        song_count: 50,
                        ..ss::SearchOptions::default()
                    };
                    c.search3(&q, opts).await.map_err(|e| e.to_string())
                },
                Msg::Found,
            );
        }
        if let Some(app) = self.ui() {
            app.global::<Library>().set_view(View::Search);
            app.global::<Player>().set_visualizer(false);
        }
    }

    /// Show what the server found, then what the local library holds.
    fn show_found(&mut self, mut found: ss::SearchResult3) {
        if !self.query.is_empty() {
            let local = self.library.search(&self.query);
            found.album.extend(local.album);
            found.song.extend(local.song);
        }
        self.found = found;
        self.found_songs.set_vec(
            self.found
                .song
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string()))
                .collect::<Vec<_>>(),
        );
        self.found_rows = self.rows(&self.found.album);
        self.found_lines.set_vec(lines(&self.found_rows));
    }

    // ------------------------------------------------------------------ player

    /// Follow the engine.
    pub fn tick(&mut self) {
        let snapshot = self.session.snapshot();
        self.follow(&snapshot);
    }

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
        self.show_servers(app);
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
        // The pages of the local library show it anew.
        let lib = app.global::<Library>();
        let view = lib.get_view();
        match self.listing {
            Listing::Albums(list) if self.server.is_none() || list == AlbumList::Local => {
                self.show_list(list);
                lib.set_view(view);
            }
            Listing::Songs if self.server.is_none() => {
                self.show_songs();
                lib.set_view(view);
            }
            _ => {}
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
    let w = on();
    lib.on_more(move || with(&w, |d| d.more()));
    let w = on();
    lib.on_retry(move || {
        with(&w, |d| match d.listing {
            Listing::Albums(list) => d.show_list(list),
            Listing::Songs => d.show_songs(),
        })
    });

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
    let w = on();
    settings.on_choose_server(move |i| with(&w, move |d| d.choose_server(i)));
    let w = on();
    settings.on_add_server(move || with(&w, |d| d.open_form(None)));
    let w = on();
    settings.on_edit_server(move |i| with(&w, move |d| d.open_form(Some(i))));
    let w = on();
    settings.on_remove_server(move |i| with(&w, move |d| d.remove_server(i)));
    let w = on();
    settings.on_check_server(move || with(&w, |d| d.check_form(false)));
    let w = on();
    settings.on_save_server(move || with(&w, |d| d.check_form(true)));
    let w = on();
    settings.on_rescan_server(move || with(&w, |d| d.rescan_server()));
    let w = on();
    settings.on_set_sync_queue(move |on| with(&w, move |d| d.set_sync_queue(on)));
    let w = on();
    settings.on_set_scrobble(move |on| with(&w, move |d| d.set_scrobble(on)));
    // Settings open on the group the player has most to say about while there is no music.
    let d = this.borrow();
    if d.config.local.folders.is_empty() {
        settings.set_group(if d.config.profiles.is_empty() {
            Group::Local
        } else {
            Group::Servers
        });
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
fn lines(rows: &[Rc<VecModel<AlbumCard>>]) -> Vec<AlbumRow> {
    rows.iter()
        .map(|r| AlbumRow {
            cards: ModelRc::from(Rc::clone(r)),
        })
        .collect()
}

/// A session for the server of `client`, or without a server: then it plays the songs of the local library
/// alone and its address is never asked. The server's plays are kept in `data_dir` while it is away.
pub fn session(
    client: Option<&ss::Client>,
    config: &Config,
    output: Box<dyn OutputFactory>,
    library: &Arc<LocalLibrary>,
    data_dir: &std::path::Path,
) -> Arc<Session> {
    let (client, name) = match client {
        Some(c) => (c.clone(), "server"),
        None => match ss::Client::builder(
            "http://local.invalid",
            ss::Auth::ApiKey { key: String::new() },
        )
        .build()
        {
            Ok(c) => (c, "local"),
            Err(e) => unreachable!("a fixed address: {e}"),
        },
    };
    let key = infrasonic_core::cache::server_key(
        client.base_url().as_str(),
        client.auth().username().unwrap_or_default(),
    );
    let (session, mut events) = Session::with_client(
        client,
        ss::ServerInfo::default(),
        name,
        config.playback.clone(),
        output,
    );
    session.set_local_files(Some(Arc::clone(library) as _));
    if name == "server" {
        match ScrobbleStore::open(data_dir, &key) {
            Ok(store) => session.set_scrobble_store(Some(store)),
            Err(e) => tracing::warn!("plays are not kept while the server is away: {e}"),
        }
    }
    tokio::spawn(async move {
        while let Some(e) = events.recv().await {
            if let SessionEvent::Error(e) = e {
                tracing::warn!("{e}");
            }
        }
    });
    Arc::new(session)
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

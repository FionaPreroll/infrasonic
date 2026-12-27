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

use infrasonic_core::catalogue::Source as Where;
use infrasonic_core::diagnostics::Journal;
use infrasonic_core::engine::output::OutputFactory;
use infrasonic_core::engine::scope::Scope;
use infrasonic_core::engine::{Command, Event, Snapshot};
use infrasonic_core::local::{ArtistKind, LocalLibrary, artist_kind};
use infrasonic_core::resume::ResumeStore;
use infrasonic_core::scrobbles::ScrobbleStore;
use infrasonic_core::{Catalogue, Config, Paths, Session, SessionEvent};
use infrasonic_subsonic as ss;
use parking_lot::Mutex;
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use tokio::sync::mpsc::UnboundedSender;

mod album;
mod artists;
mod columns;
mod comfort;
mod equalizer;
mod folders;
mod keys;
mod lists;
mod nav;
mod offline;
mod opened;
mod picked;
mod player;
mod playlists;
mod podcasts;
mod presets;
mod queue;
mod radio;
mod search;
mod server_folders;
mod servers;
mod settings;
mod shares;
mod songs;
mod tags;
mod vis;
mod wallpaper;

use crate::covers::{Covers, Pixels};
use crate::media::{Media, MediaAction};
use crate::ui::{
    AlbumCard, AlbumRow, App, Ask, Folders, Group, Library, Panel, Player, Podcasts, Queue, Queued,
    Radio, Settings, Shares, SongRow, Songs, View,
};
#[cfg(test)]
pub use album::AlbumMsg;
use infrasonic_core::local::musicbrainz::MusicBrainz;
use lists::Listing;
pub use settings::select_language;
use songs::{SONG_LISTS, SongListMut, toggle_star};

/// The output device that opens: the one chosen in the settings, `None` for the system's.
pub type Device = Arc<Mutex<Option<String>>>;
/// What the player's threads and the server's answers send to the UI thread. `asked` is the number of the
/// question.
#[derive(Debug)]
pub enum Msg {
    /// A cover made small, or none.
    Cover(String, Option<Pixels>),
    /// For the library folders and their scan.
    Folders(folders::FoldersMsg),
    /// For the servers, the server form and About.
    Servers(servers::ServersMsg),
    /// For the album lists and the songs.
    Lists(lists::ListsMsg),
    /// For the album page.
    Album(album::AlbumMsg),
    /// For the artists and the genres.
    Artists(artists::ArtistsMsg),
    /// For the search.
    Search(search::SearchMsg),
    /// Songs to play from the start.
    Play(Result<Vec<ss::Child>, String>),
    /// The songs of the album with this id, to add to the queue.
    EnqueueAlbum(String, Result<Vec<ss::Child>, String>),
    /// Files to play and folders to add to the library, handed to the player by the system.
    Open(Vec<PathBuf>),
    /// For the files handed to the player.
    Opened(opened::OpenedMsg),
    /// For the queue and the lyrics.
    Queue(queue::QueueMsg),
    /// A media key, or the system's player widget.
    Media(MediaAction),
    /// The system's output devices, by name.
    Devices(Vec<String>),
    /// For the playlists.
    Playlists(playlists::PlaylistsMsg),
    /// For what is kept offline.
    Offline(offline::OfflineMsg),
    /// For speed, sleep timer and bookmarks.
    Comfort(comfort::ComfortMsg),
    /// For the tag editor and MusicBrainz.
    Tags(tags::TagsMsg),
    /// For the server's folders.
    ServerFolders(server_folders::ServerFoldersMsg),
    /// For the radio page.
    Radio(radio::RadioMsg),
    /// For the shares.
    Shares(shares::SharesMsg),
    /// For the podcast pages.
    Podcasts(podcasts::PodcastsMsg),
    /// The visualizer's presets were read, or the full collection is on its way.
    Presets(presets::PresetsMsg),
    /// A song could not be played: its title, and whether its file is damaged.
    Unplayable(String, bool),
    /// The laptop's battery changed, or is gone.
    Battery(Option<crate::battery::Level>),
    /// The live wallpaper's window, or why there is none.
    Wallpaper(Result<wallpaper::Shown, String>),
    /// The player was asked for again (its icon in the Dock): its window, if closed, comes back.
    #[cfg(target_os = "macos")]
    Reopen,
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
    list: u64,
}

/// Makes the audio output of a new session.
pub type Output = Box<dyn Fn() -> Box<dyn OutputFactory>>;

pub struct Desktop {
    app: slint::Weak<App>,
    library: Arc<LocalLibrary>,
    session: Arc<Session>,
    output: Output,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    config: Config,
    config_path: PathBuf,
    covers: Covers,
    to: UnboundedSender<Msg>,
    /// The server chosen; none: the local library alone.
    server: Option<Server>,
    asked: Asked,
    /// The open album list or list of songs.
    lists: lists::Lists,
    columns: usize,
    /// The album page and its cover shown large.
    album: album::AlbumPage,
    /// The system's clipboard, kept: on X11 what was copied lasts as long as it.
    clipboard: Option<arboard::Clipboard>,
    /// All artists, the open one, and the genres.
    artists: artists::Artists,
    /// The server's playlists and the open one.
    playlists: playlists::Playlists,
    /// Each action's keys, in the order of `KeyAction`.
    keymap: Vec<Vec<keys::Combo>>,
    /// The songs picked and the menu on them.
    picking: picked::Picking,
    /// The search: what is looked for and what was found.
    found: search::Found,
    /// The scan of the library folders.
    library_scan: folders::LibraryScan,
    /// Files handed to the player.
    opening: opened::Opening,
    /// The queue beside the page and the lyrics.
    queue: queue::QueueView,
    /// The player bar: the song it shows, its length, where it was moved to.
    bar: player::PlayerBar,
    /// The system's media controls, where there are some.
    pub media: Option<Media>,
    /// Passwords go to the system's keyring; else, as in tests, into the configuration file.
    pub keyring: bool,
    /// The server form, the server's scan, and the questions to the server and for updates.
    servers: servers::Servers,
    /// The output device the player's output opens, where it can change; and the system's devices.
    pub device: Option<Device>,
    devices: Vec<String>,
    /// What was logged, for Troubleshooting and the error report.
    pub journal: Arc<Journal>,
    /// What the output plays, for the spectrum behind the equalizer's curve, and the spectrum while it is shown.
    pub scope: Option<Arc<Scope>>,
    /// The equalizer's spectrum, and whether it changed since the settings were last saved.
    equalizer: equalizer::Equalizer,
    /// The visualizer and its presets, once attached.
    vis: Option<vis::Vis>,
    /// The live wallpaper, on macOS.
    wallpaper: Option<wallpaper::Wallpaper>,
    pub presets: presets::Presets,
    /// What is kept offline.
    kept: offline::Kept,
    /// Speed, sleep timer and bookmarks.
    comfort: comfort::Comforts,
    /// The tag editor, while it is open.
    tags: Option<tags::Editor>,
    /// The way through the server's folders.
    browse: server_folders::Browse,
    casts: podcasts::Casts,
    stations: radio::Stations,
    links: shares::Links,
    /// MusicBrainz, for the tag editor; another address in tests.
    pub musicbrainz: Arc<MusicBrainz>,
}

impl std::fmt::Debug for Desktop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Desktop")
            .field("server", &self.server)
            .field("albums", &self.lists.albums().len())
            .field("columns", &self.columns)
            .field("scanning", &self.library_scan.scanning())
            .finish_non_exhaustive()
    }
}

impl Desktop {
    /// The player on the local library alone, until [`Desktop::start`] picks a server. Its data (the plays kept
    /// for the server, the songs kept offline) is in the data directory of `paths`, the song cache in its cache
    /// directory.
    pub fn new(
        app: &App,
        library: Arc<LocalLibrary>,
        output: Output,
        paths: &Paths,
        config: Config,
        config_path: PathBuf,
        to: UnboundedSender<Msg>,
    ) -> Rc<RefCell<Self>> {
        let side = (256.0 * app.window().scale_factor()).ceil() as u32;
        let covers = Covers::new(Arc::clone(&library), side, to.clone());
        let data_dir = paths.data_dir.clone();
        let session = session(None, &config, output(), &library, &data_dir, to.clone());
        let keymap = keys::keymap(&config.keys);
        let d = Self {
            app: app.as_weak(),
            library,
            session,
            output,
            data_dir,
            cache_dir: paths.cache_dir.clone(),
            config,
            config_path,
            covers,
            to,
            server: None,
            asked: Asked::default(),
            lists: lists::Lists::default(),
            columns: 1,
            album: album::AlbumPage::default(),
            artists: artists::Artists::default(),
            playlists: playlists::Playlists::default(),
            keymap,
            clipboard: None,
            picking: picked::Picking::default(),
            found: search::Found::default(),
            library_scan: folders::LibraryScan::default(),
            opening: opened::Opening::default(),
            queue: queue::QueueView::default(),
            bar: player::PlayerBar::default(),
            media: None,
            keyring: true,
            servers: servers::Servers::default(),
            device: None,
            devices: Vec::new(),
            journal: Arc::default(),
            scope: None,
            equalizer: equalizer::Equalizer::default(),
            vis: None,
            wallpaper: None,
            presets: presets::Presets::default(),
            kept: offline::Kept::default(),
            comfort: comfort::Comforts::default(),
            tags: None,
            browse: server_folders::Browse::default(),
            casts: podcasts::Casts::default(),
            stations: radio::Stations::default(),
            links: shares::Links::default(),
            musicbrainz: Arc::default(),
        };
        let lib = app.global::<Library>();
        d.lists.attach(&lib);
        d.found.attach(&lib);
        d.album.attach(&lib);
        d.artists.attach(&lib);
        d.playlists.attach(&lib);
        app.global::<Queue>().set_next(d.queue.rows());
        d.show_settings(app);
        d.show_nav();
        d.show_columns();
        d.send_eq();
        d.show_eq();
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
            Msg::Folders(m) => self.folders_msg(m),
            Msg::Servers(m) => self.servers_msg(m),
            Msg::Lists(m) => self.lists_msg(m),
            Msg::Album(m) => self.album_msg(m),
            Msg::Artists(m) => self.artists_msg(m),
            Msg::Search(m) => self.search_msg(m),
            Msg::Play(Ok(songs)) => self.play(&songs, 0),
            Msg::Open(paths) => {
                self.show_window();
                self.open_paths(paths);
            }
            Msg::Opened(m) => self.opened_msg(m),
            Msg::Play(Err(e)) => tracing::warn!("cannot play: {e}"),
            Msg::EnqueueAlbum(id, Ok(songs)) => self.enqueue_songs_of(&id, &songs),
            Msg::EnqueueAlbum(id, Err(e)) => tracing::warn!("cannot queue the album {id}: {e}"),
            Msg::Queue(m) => self.queue_msg(m),
            Msg::Presets(m) => self.presets_msg(m),
            Msg::Unplayable(title, damaged) => self.unplayable(title, damaged),
            Msg::Playlists(m) => self.playlists_msg(m),
            Msg::Offline(m) => self.offline_msg(m),
            Msg::Battery(level) => self.battery(level),
            Msg::Wallpaper(opened) => self.wallpaper_opened(opened),
            #[cfg(target_os = "macos")]
            Msg::Reopen => self.show_window(),
            Msg::Comfort(m) => self.comfort_msg(m),
            Msg::Tags(m) => self.tags_msg(m),
            Msg::ServerFolders(m) => self.server_folders_msg(m),
            Msg::Radio(m) => self.radio_msg(m),
            Msg::Shares(m) => self.shares_msg(m),
            Msg::Podcasts(m) => self.podcasts_msg(m),
            Msg::Media(MediaAction::Command(c)) => self.send(c),
            Msg::Media(MediaAction::Quit) => {
                let _ = slint::quit_event_loop();
            }
            Msg::Devices(names) => {
                self.devices = names;
                if let Some(app) = self.ui() {
                    self.show_devices(&app);
                }
            }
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

    /// The server and the local library, by id ([`Catalogue`]).
    pub(crate) fn catalogue(&self) -> Catalogue {
        Catalogue::new(self.client(), Some(Arc::clone(&self.library)))
    }

    /// Whether the item `id` is the local library's, which answers at once.
    pub(crate) fn in_library(&self, id: &str) -> bool {
        self.catalogue().source(id) == Where::Library
    }

    /// The server's answer, or nothing and what went wrong shown.
    fn answer<T>(&self, r: Result<Vec<T>, String>) -> Vec<T> {
        r.unwrap_or_else(|e| {
            tracing::warn!("the server does not answer: {e}");
            if let Some(app) = self.ui() {
                app.global::<Library>().set_problem(true);
            }
            Vec::new()
        })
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
            self.to.clone(),
        );
        let covers = client.as_ref().map(|c| {
            let key = infrasonic_core::cache::server_key(
                c.base_url().as_str(),
                c.auth().username().unwrap_or_default(),
            );
            self.cache_dir.join("covers").join(key)
        });
        self.covers.set_server(client.clone(), covers);
        self.send_eq();
        self.open_offline();
        self.show_comfort();
        self.servers.forget_scan();
        self.playlists.forget();
        if let Some(c) = client {
            self.ask_connect(c);
        }
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_problem(false);
        lib.set_playlists_loaded(false);
        app.global::<Podcasts>().set_can(false);
        app.global::<Podcasts>().set_loaded(false);
        app.global::<Radio>().set_can(false);
        app.global::<Radio>().set_loaded(false);
        app.global::<Shares>().set_can(false);
        app.global::<Shares>().set_loaded(false);
        app.global::<Songs>().set_can_share(false);
        self.show_servers(&app);
        self.show_nav();
        self.show_columns();
        let view = lib.get_view();
        let query = self.found.query().to_string();
        self.search(&query);
        let first = self.shown_lists()[0];
        self.show_list(first);
        match view {
            View::Songs if lib.get_songs_local() && self.server.is_some() => {
                self.show_local_songs()
            }
            View::Songs => self.show_songs(),
            View::Artists | View::Artist => self.show_artists(),
            View::Genres | View::Genre => self.show_genres(),
            View::Playlists | View::Playlist if self.server.is_some() => self.show_playlists(),
            View::Playlists | View::Playlist => lib.set_view(View::Albums),
            View::Bookmarks if self.server.is_some() => self.show_bookmarks(),
            View::Bookmarks
            | View::Offline
            | View::Podcasts
            | View::Podcast
            | View::Radio
            | View::Shares => lib.set_view(View::Albums),
            // The folders of the server before are no more.
            View::Folders if app.global::<Folders>().get_server() => match self.server {
                Some(_) => self.show_server_folders(),
                None => lib.set_view(View::Albums),
            },
            View::Albums => self.open_first_section(),
            View::Album => {}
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

    // ------------------------------------------------------------------ library

    /// The grid's lines hold `columns` covers now.
    pub fn set_columns(&mut self, columns: usize) {
        if columns != self.columns {
            self.columns = columns.max(1);
            self.relayout();
        }
    }

    /// Cut the albums (and those found) into lines as wide as the grid.
    fn relayout(&mut self) {
        let album_rows = self.rows(self.lists.albums());
        let found_rows = self.rows(self.found.albums());
        let artist_rows = self.rows(self.artists.albums());
        self.lists.set_album_rows(album_rows);
        self.found.set_album_rows(found_rows);
        self.artists.set_album_rows(artist_rows);
        self.lay_out_playlists();
        self.lay_out_podcasts();
        self.show_offline();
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
                            artist: a.artist.as_deref().unwrap_or_default().into(),
                            artist_id: a.artist_id.as_deref().unwrap_or_default().into(),
                            meta: a.year.map(|y| y.to_string()).unwrap_or_default().into(),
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
            .lists
            .albums()
            .iter()
            .chain(self.found.albums())
            .chain(self.artists.albums())
            .chain(self.kept_album(id))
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
        self.offline_cover(id, image);
        self.bookmark_cover(id, image);
        self.podcast_cover(id, image);
        self.share_cover(id, image);
        let Some(app) = self.ui() else { return };
        self.album.head_cover(&app, id, image);
        self.playlists.head_cover(&app, id, image);
        self.artists.head_cover(&app, id, image);
        self.bar_cover(&app, id, image);
    }

    /// Show the cover `id` on the tiles of the albums it belongs to; a server's covers have ids of their own.
    fn set_card_cover(&self, id: &str, image: &Image) {
        let albums: Vec<&str> = self
            .lists
            .albums()
            .iter()
            .chain(self.found.albums())
            .chain(self.artists.albums())
            .filter(|a| cover_id(a) == id)
            .map(|a| a.id.as_str())
            .collect();
        self.playlists.card_cover(id, image);
        self.queue.card_cover(id, image);
        self.artists.card_cover(id, image);
        for line in self
            .lists
            .album_rows()
            .iter()
            .chain(self.found.album_rows())
            .chain(self.artists.album_rows())
        {
            for i in 0..line.row_count() {
                if let Some(mut card) = line.row_data(i).filter(|c| albums.contains(&c.id.as_str()))
                {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
    }

    pub fn play_album(&mut self, id: &str) {
        self.with_songs_of(id, Msg::Play);
    }

    /// Add the album `id` to the end of the queue.
    pub fn enqueue_album(&mut self, id: &str) {
        let album = id.to_string();
        self.with_songs_of(id, |songs| Msg::EnqueueAlbum(album, songs));
    }

    /// Hand the songs of the album `id` on, in the order of its page: of the local library now, of the server once it answers.
    fn with_songs_of(
        &mut self,
        id: &str,
        msg: impl FnOnce(Result<Vec<ss::Child>, String>) -> Msg + Send + 'static,
    ) {
        if self.in_library(id) {
            let album = self.library.album(id);
            self.handle(msg(album
                .map(|a| album::by_format(a.song).0)
                .map_err(|e| e.to_string())));
        } else {
            let (c, id) = (self.catalogue(), id.to_string());
            self.ask(
                async move {
                    c.album(&id)
                        .await
                        .map(|a| album::by_format(a.song).0)
                        .map_err(|e| e.to_string())
                },
                |_, r| msg(r),
            );
        }
    }

    /// Add `songs` of the album `id` to the end of the queue, and say so on its cover if any of them play.
    fn enqueue_songs_of(&self, id: &str, songs: &[ss::Child]) {
        let (songs, _) = self.playable(songs, 0);
        if songs.is_empty() {
            return;
        }
        self.session.enqueue(&songs);
        if let Some(app) = self.ui() {
            app.global::<Queued>().set_album(id.into());
        }
    }

    pub fn play_next(&mut self, song: Option<ss::Child>) {
        if let Some(song) = song {
            self.enqueue(&[song], true);
        }
    }

    fn view(&self) -> Option<View> {
        self.ui().map(|app| app.global::<Library>().get_view())
    }

    // ------------------------------------------------------------------ the dialog

    /// What the dialog over the window was answered with.
    pub fn answer_ask(&mut self, ask: Ask, text: &str) {
        if let Some(app) = self.ui() {
            app.global::<Library>().set_ask(Ask::None);
        }
        let text = text.trim().to_string();
        match ask {
            Ask::SavePreset | Ask::RenamePreset | Ask::DeletePreset => {
                self.answer_preset(ask, text)
            }
            Ask::NewList | Ask::RenameList | Ask::DeleteList => self.answer_list(ask, &text),
            Ask::Unkeep | Ask::UnkeepAll => self.answer_unkeep(ask),
            Ask::NoteBookmark => self.note_bookmark(text),
            Ask::AddPodcast => self.add_podcast(text),
            Ask::DeletePodcast => self.delete_podcast(),
            Ask::NameSongs => {
                let catalogue = self.catalogue();
                let ids = self
                    .picked_songs()
                    .into_iter()
                    .map(|s| s.id)
                    .filter(|id| catalogue.can(id).list)
                    .collect();
                self.create_playlist(&text, ids);
            }
            Ask::NameQueue => {
                let catalogue = self.catalogue();
                let ids = self
                    .session
                    .snapshot()
                    .queue
                    .iter()
                    .map(|e| e.track.id.clone())
                    .filter(|id| catalogue.can(id).list)
                    .collect();
                self.create_playlist(&text, ids);
            }
            Ask::Rename | Ask::Describe | Ask::Delete => self.answer_playlist(ask, text),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ player

    /// The engine's queue, for the tests.
    #[cfg(test)]
    pub fn queued(&self) -> Arc<Vec<infrasonic_core::engine::QueueEntry>> {
        self.session.snapshot().queue
    }

    #[cfg(test)]
    pub fn library(&self) -> Arc<LocalLibrary> {
        Arc::clone(&self.library)
    }

    #[cfg(test)]
    pub fn snapshot(&self) -> Snapshot {
        self.session.snapshot()
    }

    /// Follow the engine.
    pub fn tick(&mut self) {
        let snapshot = self.session.snapshot();
        self.follow(&snapshot);
        self.follow_visualizer();
        self.follow_wallpaper(snapshot.state);
        self.comfort_tick(&snapshot);
        self.show_position(snapshot.position);
        self.equalizer_tick();
    }

    /// Show what the engine does.
    pub fn follow(&mut self, s: &Snapshot) {
        let Some(app) = self.ui() else { return };
        let player = app.global::<Player>();
        let track = s.current.as_ref().map(|e| &e.track);
        let id = track.map(|t| t.id.clone()).unwrap_or_default();
        let starred = track.is_some_and(|t| t.starred);
        if self.follow_song(&app, track, &id, starred) {
            self.visualizer_song();
            if app.global::<Queue>().get_panel() == Panel::Lyrics
                && let Some(t) = track
            {
                self.ask_lyrics(t);
            }
        }
        self.follow_queue(s);
        self.follow_line(&app, &id, s);
        self.follow_bar(&player, s, track.is_some());
        if let Some(media) = &mut self.media {
            media.follow(s, Some(&player.get_now().cover));
        }
        self.follow_scan(&app);
    }

    pub fn send(&self, command: Command) {
        self.session.send(command);
    }
}

/// Connect the window's callbacks to the player.
fn connect(this: &Rc<RefCell<Desktop>>, app: &App) {
    let weak = Rc::downgrade(this);
    // Each callback runs on the player, or right after the call that is running on it now (a model change can
    // make the window ask for a cover).
    let on = move || weak.clone();
    let lib = app.global::<Library>();
    lists::wire(app, &on);
    let w = on();
    lib.on_play_album(move |id| with(&w, move |d| d.play_album(&id)));
    let w = on();
    lib.on_enqueue_album(move |id| with(&w, move |d| d.enqueue_album(&id)));
    let w = on();
    lib.on_wants_cover(move |id| with(&w, move |d| d.wants_cover(&id)));
    let w = on();
    lib.on_columns(move |n| with(&w, move |d| d.set_columns(n.max(1) as usize)));
    album::wire(app, &on);
    search::wire(app, &on);
    let w = on();
    lib.on_retry(move || {
        with(&w, |d| {
            match d.ui().map(|app| app.global::<Library>().get_view()) {
                Some(View::Artists) => d.show_artists(),
                Some(View::Genres) => d.show_genres(),
                Some(View::Playlists) => d.show_playlists(),
                _ => d.open_listing(d.lists.listing().clone()),
            }
        })
    });
    server_folders::wire(app, &on);
    shares::wire(app, &on);
    radio::wire(app, &on);
    podcasts::wire(app, &on);
    tags::wire(app, &on);
    artists::wire(app, &on);
    playlists::wire(app, &on);
    let w = on();
    lib.on_answer(move |ask, text| with(&w, move |d| d.answer_ask(ask, &text)));

    player::wire(app, &on);

    queue::wire(app, &on);
    equalizer::wire(app, &on);
    vis::wire(app, &on);
    presets::wire(app, &on);
    picked::wire(app, &on);
    comfort::wire(app, &on);
    offline::wire(app, &on);

    settings::wire(app, &on);
    nav::wire(app, &on);
    columns::wire(app, &on);
    keys::wire(app, &on);
    folders::wire(app, &on);
    servers::wire(app, &on);
    // Settings open on the group the player has most to say about while there is no music.
    let d = this.borrow();
    if d.config.local.folders.is_empty() {
        app.global::<Settings>()
            .set_group(if d.config.profiles.is_empty() {
                Group::Local
            } else {
                Group::Servers
            });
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

/// Seconds as whole minutes, rounded up.
fn minutes(seconds: Option<u32>) -> i32 {
    seconds.unwrap_or(0).div_ceil(60) as i32
}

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
    to: UnboundedSender<Msg>,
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
    session.set_resume_store(ResumeStore::open(data_dir, &key));
    if name == "server" {
        match ScrobbleStore::open(data_dir, &key) {
            Ok(store) => session.set_scrobble_store(Some(store)),
            Err(e) => tracing::warn!("plays are not kept while the server is away: {e}"),
        }
    }
    tokio::spawn(async move {
        while let Some(e) = events.recv().await {
            match e {
                SessionEvent::Error(e) | SessionEvent::Engine(Event::Error(e)) => {
                    tracing::warn!("{e}");
                }
                SessionEvent::Engine(Event::Unplayable { track, damaged }) => {
                    let _ = to.send(Msg::Unplayable(track.title, damaged));
                }
                _ => {}
            }
        }
    });
    Arc::new(session)
}

/// The cover of an album: in the local library, the album's id.
fn cover_id(a: &ss::Album) -> &str {
    a.cover_art.as_deref().unwrap_or(&a.id)
}

/// An artist's picture: in the local library, that of its first album.
fn artist_cover(a: &ss::Artist) -> &str {
    a.cover_art.as_deref().unwrap_or(&a.id)
}

/// 1 for the local library's unknown artist, 2 for its various artists, whose names the window gives.
fn kind(id: &str) -> i32 {
    match artist_kind(id) {
        ArtistKind::Named => 0,
        ArtistKind::Unknown => 1,
        ArtistKind::Various => 2,
    }
}

/// What an artist's picture shows while there is none: the first letters of its first two words.
fn initials(name: &str, kind: i32) -> String {
    match kind {
        1 => "?".into(),
        2 => "+".into(),
        _ => name
            .split_whitespace()
            .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
            .take(2)
            .flat_map(char::to_uppercase)
            .collect(),
    }
}

/// A biography as text: without its markup and the link to where it comes from, which servers append.
fn plain(html: &str) -> String {
    let html = html.split("<a ").next().unwrap_or_default();
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

fn song_row(s: &ss::Child, number: String, offline: i32) -> SongRow {
    SongRow {
        id: s.id.as_str().into(),
        number: number.into(),
        title: s.title.as_str().into(),
        artist: s.artist_name().into(),
        artist_id: s.artist_id.as_deref().unwrap_or_default().into(),
        time: s
            .duration
            .map(|d| clock(f64::from(d)))
            .unwrap_or_default()
            .into(),
        starred: s.is_starred(),
        selected: false,
        offline,
        group: Default::default(),
        album: s.album.as_deref().unwrap_or_default().into(),
        year: s.year.map(|y| y.to_string()).unwrap_or_default().into(),
        genre: s.genre.as_deref().unwrap_or_default().into(),
        format: s
            .suffix
            .as_deref()
            .unwrap_or_default()
            .to_uppercase()
            .into(),
        bit_rate: s
            .bit_rate
            .map(|r| format!("{r} kbps"))
            .unwrap_or_default()
            .into(),
        sample_rate: s.sampling_rate.map(khz).unwrap_or_default().into(),
        plays: s
            .play_count
            .map(|n| n.to_string())
            .unwrap_or_default()
            .into(),
        size: s.size.map(megabytes).unwrap_or_default().into(),
        // The day it was added, as the server says it (`2024-03-03T12:00:00Z`).
        added: s
            .created
            .as_deref()
            .and_then(|c| c.get(..10))
            .unwrap_or_default()
            .into(),
    }
}

/// A sample rate in kHz: `44.1 kHz`, `48 kHz`.
fn khz(hz: u32) -> String {
    let khz = f64::from(hz) / 1000.0;
    if khz.fract() == 0.0 {
        format!("{khz} kHz")
    } else {
        format!("{khz:.1} kHz")
    }
}

/// A file's size: `14.6 MB`, from a thousand MB on `1.2 GB`.
fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.0;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{mb:.1} MB")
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
        assert_eq!(
            (khz(44_100), khz(48_000)),
            ("44.1 kHz".into(), "48 kHz".into())
        );
        assert_eq!(
            (megabytes(14_600_000), megabytes(1_234_000_000)),
            ("14.6 MB".into(), "1.2 GB".into())
        );
    }

    #[test]
    fn artists_and_biographies() {
        assert_eq!(initials("The Codec Quartet", 0), "TC");
        assert_eq!(initials("björk", 0), "B");
        assert_eq!(initials("", 1), "?");
        assert_eq!(
            plain("Tones &amp; <b>noise</b>. <a href=\"https://last.fm\">Read more</a>"),
            "Tones & noise."
        );
    }
}

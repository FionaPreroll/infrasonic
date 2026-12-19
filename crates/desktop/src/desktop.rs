// SPDX-License-Identifier: GPL-3.0-only
//! The player on the UI thread: the albums and songs of the server chosen (or of the local library alone) in the
//! window's models, the player bar following the engine, and the settings, kept in the configuration file the
//! terminal player shares. What the server is asked comes back as a [`Msg`]; answers to questions asked again
//! since are left alone.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use infrasonic_core::comfort::{EQ_MAX_DB, EQ_PRESETS};
use infrasonic_core::config::EqPreset;
use infrasonic_core::diagnostics::{self, Journal, format_time, now_ms};
use infrasonic_core::engine::output::OutputFactory;
use infrasonic_core::engine::output::OutputSpec;
use infrasonic_core::engine::scope::{Scope, ScopeReader};
use infrasonic_core::engine::spectrum::{Ballistics, Spectrum};
use infrasonic_core::engine::{Command, Event, PlayState, QueueEntry, RepeatMode, Snapshot, Track};
use infrasonic_core::local::{ArtistKind, LocalLibrary, Order, artist_kind};
use infrasonic_core::lyrics::Lyrics;
use infrasonic_core::offline::Run;
use infrasonic_core::resume::ResumeStore;
use infrasonic_core::scrobbles::ScrobbleStore;
use infrasonic_core::settings::choices::{
    BIT_RATES, CROSSFADE_SECS, FORMATS, GAIN_STEP_DB, RESUME_MINUTES, SEEK_STEPS,
};
use infrasonic_core::settings::{GAIN_DB, Language, ReplayGainSetting};
use infrasonic_core::{Config, Paths, Session, SessionEvent, is_local_item};
use infrasonic_subsonic as ss;
use parking_lot::Mutex;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tokio::sync::mpsc::UnboundedSender;

mod comfort;
mod folders;
mod keys;
mod musicbrainz;
mod nav;
mod offline;
mod opened;
mod podcasts;
mod presets;
mod radio;
mod server_folders;
mod shares;
mod tags;
mod vis;

use crate::about;
use crate::covers::{self, Covers, Pixels};
use crate::media::{Media, MediaAction};
use crate::server::{Checked, Field, Form};
use crate::ui::{
    AlbumCard, AlbumInfo, AlbumList, AlbumRow, App, ArtistCard, ArtistHead, ArtistLine,
    ArtistSizes, Ask, Comfort, EqChoice, EqPanel, Folders, GenreLine, GenreRow, Group, Jump,
    KeyAction, Keys, Library, LogLine, NowPlaying, Offline, Panel, Pick, Player, PlaylistCard,
    PlaylistChoice, PlaylistInfo, PlaylistLine, Podcasts, Queue, QueueRow, Radio, Repeat,
    ServerRow, SettingHit, SettingIndex, Settings, Shares, SongRow, Songs, Source, Tags, Theme,
    Update, View,
};
use infrasonic_core::local::edit::{Song as TagSong, WriteReport};
use infrasonic_core::local::musicbrainz::{MusicBrainz, Release as MbReleaseFound, Tags as MbTags};
use server_folders::FolderThen;

/// Where the search looks (LOC-search).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchIn {
    Everywhere,
    Server,
    Local,
}

/// The output device that opens: the one chosen in the settings, `None` for the system's.
pub type Device = Arc<Mutex<Option<String>>>;
/// Albums or songs asked of the server at a time.
const PAGE: u32 = 200;
/// Similar artists shown on an artist's page, and its songs played most.
const SIMILAR: u32 = 6;
const TOP_SONGS: u32 = 5;
/// How often a scan on the server is asked about while it runs.
const SCAN_POLL: Duration = Duration::from_secs(2);
/// How long the position shown stays where it was moved to while the engine seeks.
const SEEK_HOLD: Duration = Duration::from_secs(2);
/// How long the note on a song that could not be played stays.
const UNPLAYABLE_NOTE: Duration = Duration::from_secs(12);
/// The largest side of a cover shown over the window, and copied.
const ZOOM_SIDE: u32 = 2048;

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
    /// The folder picked to leave out of the library.
    Exclude(Option<PathBuf>),
    /// The server answered on connecting.
    Connected(u64, Result<ss::ServerInfo, String>),
    /// A page of the open album list, from `offset` on.
    Albums(u64, u32, Result<Vec<ss::Album>, String>),
    /// A page of all songs, from `offset` on.
    Songs(u64, u32, Result<Vec<ss::Child>, String>),
    /// The album to open.
    Album(u64, Result<ss::Album, String>),
    /// All artists, by letter.
    Artists(u64, Result<Vec<ss::ArtistIndex>, String>),
    /// The artist to open.
    Artist(u64, Result<Box<ArtistView>, String>),
    /// All genres.
    Genres(u64, Result<Vec<ss::Genre>, String>),
    /// What the server found.
    Found(u64, Result<ss::SearchResult3, String>),
    /// Songs to play from the start.
    Play(Result<Vec<ss::Child>, String>),
    /// Files to play and folders to add to the library, handed to the player by the system.
    Open(Vec<PathBuf>),
    /// No more files came: play those handed over.
    OpenNow(u64),
    /// How far the server's scan is.
    ServerScan(u64, Result<ss::ScanStatus, String>),
    /// The lyrics of the song playing, if there are any.
    Lyrics(u64, Result<Option<Lyrics>, String>),
    /// A media key, or the system's player widget.
    Media(MediaAction),
    /// The server of the form answered; keep it where `true`.
    Checked(u64, bool, Box<Result<Checked, (Field, String)>>),
    /// The system's output devices, by name.
    Devices(Vec<String>),
    /// The build of desktop-latest.
    Release(u64, Result<about::Release, String>),
    /// The server's playlists.
    Playlists(u64, Result<Vec<ss::Playlist>, String>),
    /// The playlist to open.
    Playlist(u64, Result<ss::Playlist, String>),
    /// A playlist changed on the server, and what to show then.
    Changed(Result<Then, String>),
    /// The open album's cover as it came, and made as large as the screen shows it.
    Zoom(u64, Result<(Vec<u8>, Pixels), String>),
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
    /// The bookmarks on the server.
    Bookmarks(u64, Result<Vec<ss::Bookmark>, String>),
    /// The tags of the songs to edit, and the cover of the first that has one.
    Tags(u64, Result<(Vec<TagSong>, Option<Pixels>), String>),
    /// The picture chosen as their cover.
    TagCover(Option<PathBuf>),
    /// The tags were written, or put back where `true`.
    TagsSaved(Result<WriteReport, String>, bool),
    /// The releases MusicBrainz found.
    MbFound(u64, Result<Vec<MbReleaseFound>, String>),
    /// What the release chosen gives the songs, and its cover.
    MbRelease(u64, Result<(MbTags, Option<Vec<u8>>), String>),
    /// A page of the server's folders.
    ServerFolder(u64, Result<server_folders::ServerPage, String>),
    Can(String, Can),
    Stations(u64, Result<Vec<ss::InternetRadioStation>, String>),
    StationsChanged(Result<(), String>),
    Shares(u64, Result<Vec<ss::Share>, String>),
    Shared(Result<ss::Share, String>),
    Podcasts(
        u64,
        Result<(Vec<ss::PodcastChannel>, Vec<ss::PodcastEpisode>), String>,
    ),
    Podcast(u64, Result<ss::PodcastChannel, String>),
    PodcastDone(Result<(), String>, podcasts::Done),
    /// The songs in a folder of the server and below, and what to do with them.
    FolderSongs(Result<Vec<ss::Child>, String>, server_folders::FolderThen),
    /// The visualizer's presets were read, or the full collection is on its way.
    Presets(presets::PresetsMsg),
    /// A song could not be played: its title, and whether its file is damaged.
    Unplayable(String, bool),
    /// The laptop's battery changed, or is gone.
    Battery(Option<crate::battery::Level>),
}

/// What to show once a playlist changed on the server.
#[derive(Debug)]
pub enum Then {
    Stay,
    Playlists,
    Open(String),
}

/// An artist's page: the artist with its albums, what the server says of it, its songs played most and similar
/// artists.
#[derive(Debug, Default)]
pub struct ArtistView {
    artist: ss::Artist,
    biography: String,
    top: Vec<ss::Child>,
    similar: Vec<ss::Artist>,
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
/// What the server has besides music.
#[derive(Debug, Clone, Copy)]
pub struct Can {
    podcasts: bool,
    radio: bool,
    shares: bool,
}

#[derive(Debug, Default)]
struct Asked {
    count: u64,
    connect: u64,
    list: u64,
    album: u64,
    artist: u64,
    search: u64,
    scan: u64,
    form: u64,
    lyrics: u64,
    release: u64,
    playlist: u64,
    choices: u64,
    zoom: u64,
    open: u64,
}

/// What the open list is, so that it can grow.
#[derive(Debug, Clone, PartialEq)]
enum Listing {
    Albums(AlbumList),
    Songs,
    /// The local library's songs beside a server.
    LocalSongs,
    /// A genre's albums, or its songs.
    Genre(String),
    GenreSongs(String),
    /// A folder of the local library, "" all library folders.
    Folder(String),
    /// A folder of the server, "" the index of its music folder.
    ServerFolder(String),
}

impl Listing {
    /// Whether it shows the local library even beside a server.
    fn local(&self) -> bool {
        matches!(
            self,
            Listing::Albums(AlbumList::Local) | Listing::LocalSongs | Listing::Folder(_)
        )
    }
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
    /// Takes the note on songs that could not be played away again.
    unplayable_note: slint::Timer,
    /// The server chosen; none: the local library alone.
    server: Option<Server>,
    asked: Asked,
    listing: Listing,
    /// The first year of the decade Years shows.
    decade: i32,
    /// Where the open list goes on, while it is not whole, and whether that is asked for already.
    next: Option<u32>,
    loading: bool,
    /// The albums of the open list, and the grid's lines of them.
    albums: Vec<ss::Album>,
    album_rows: Vec<Rc<VecModel<AlbumCard>>>,
    album_lines: Rc<VecModel<AlbumRow>>,
    columns: usize,
    /// The open album, and the song to pick in it once it is there.
    album: Option<ss::Album>,
    album_songs: Rc<VecModel<SongRow>>,
    reveal: Option<String>,
    /// The open album's cover shown large: as it came, to save, and its pixels, to copy.
    zoomed: Option<(Vec<u8>, Pixels)>,
    /// The system's clipboard, kept: on X11 what was copied lasts as long as it.
    clipboard: Option<arboard::Clipboard>,
    /// All songs, once Songs was opened.
    songs: Vec<ss::Child>,
    songs_model: Rc<VecModel<SongRow>>,
    /// All artists, and the lines of them, as many side by side as `artist_columns`.
    artists: Vec<ss::ArtistIndex>,
    artist_rows: Vec<Rc<VecModel<ArtistCard>>>,
    artist_columns: usize,
    /// The open artist, its songs played most, its albums and similar artists.
    artist: ArtistView,
    artist_songs: Rc<VecModel<SongRow>>,
    artist_album_rows: Vec<Rc<VecModel<AlbumCard>>>,
    artist_albums: Rc<VecModel<AlbumRow>>,
    similar: Rc<VecModel<ArtistCard>>,
    genres: Vec<ss::Genre>,
    /// The server's playlists, the grid's lines of them, and the open one.
    playlists: Vec<ss::Playlist>,
    playlist_rows: Vec<Rc<VecModel<PlaylistCard>>>,
    playlist_lines: Rc<VecModel<PlaylistLine>>,
    /// Each action's keys, in the order of `KeyAction`.
    keymap: Vec<Vec<keys::Combo>>,
    playlist: Option<ss::Playlist>,
    playlist_songs: Rc<VecModel<SongRow>>,
    /// The latest change of a playlist on its way to the server.
    changing: Option<tokio::task::JoinHandle<()>>,
    /// The list songs are picked in, and the song a range of them starts at.
    picked: Option<(Source, usize)>,
    query: String,
    found: ss::SearchResult3,
    found_rows: Vec<Rc<VecModel<AlbumCard>>>,
    found_lines: Rc<VecModel<AlbumRow>>,
    found_songs: Rc<VecModel<SongRow>>,
    scanning: bool,
    /// A folder was added while the library was read: read it again afterwards.
    scan_again: bool,
    server_scanning: bool,
    /// Files handed to the player, to play once no more come; and whether some were, since it started.
    opening: Vec<PathBuf>,
    opened: bool,
    /// The queue as last shown, the songs after the one playing, and their covers.
    queue: Option<(Arc<Vec<QueueEntry>>, Option<usize>)>,
    queue_rows: Rc<VecModel<QueueRow>>,
    queue_covers: Vec<Option<String>>,
    /// The lyrics shown and the song they are of.
    lyrics: Option<Lyrics>,
    lyrics_of: String,
    /// The length of the song playing, and where it was moved to and when, until the engine is there.
    duration: Option<f64>,
    seeking: Option<(f64, std::time::Instant)>,
    /// The song the player bar shows: id, favorite, cover.
    now: Option<(String, bool)>,
    now_cover: Option<String>,
    /// The system's media controls, where there are some.
    pub media: Option<Media>,
    /// Passwords go to the system's keyring; else, as in tests, into the configuration file.
    pub keyring: bool,
    /// The address the server form checked last and the certificate it saw there: saving trusts
    /// that one.
    form_seen: Option<(String, String)>,
    /// The output device the player's output opens, where it can change; and the system's devices.
    pub device: Option<Device>,
    devices: Vec<String>,
    /// What was logged, for Troubleshooting and the error report.
    pub journal: Arc<Journal>,
    /// What the output plays, for the spectrum behind the equalizer's curve, and the spectrum while it is shown.
    pub scope: Option<Arc<Scope>>,
    meter: Option<Meter>,
    /// The equalizer changed since the settings were last saved.
    eq_changed: bool,
    /// The visualizer and its presets, once attached.
    vis: Option<vis::Vis>,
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
            .field("albums", &self.albums.len())
            .field("columns", &self.columns)
            .field("scanning", &self.scanning)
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
            unplayable_note: slint::Timer::default(),
            server: None,
            asked: Asked::default(),
            listing: Listing::Albums(AlbumList::All),
            decade: this_year() / 10 * 10,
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
            artists: Vec::new(),
            artist_rows: Vec::new(),
            artist_columns: 1,
            artist: ArtistView::default(),
            artist_songs: Rc::default(),
            artist_album_rows: Vec::new(),
            artist_albums: Rc::default(),
            similar: Rc::default(),
            genres: Vec::new(),
            playlists: Vec::new(),
            playlist_rows: Vec::new(),
            playlist_lines: Rc::default(),
            keymap,
            playlist: None,
            playlist_songs: Rc::default(),
            reveal: None,
            zoomed: None,
            clipboard: None,
            changing: None,
            picked: None,
            query: String::new(),
            found: ss::SearchResult3::default(),
            found_rows: Vec::new(),
            found_lines: Rc::default(),
            found_songs: Rc::default(),
            scanning: false,
            scan_again: false,
            server_scanning: false,
            opening: Vec::new(),
            opened: false,
            queue: None,
            queue_rows: Rc::default(),
            queue_covers: Vec::new(),
            lyrics: None,
            lyrics_of: String::new(),
            duration: None,
            seeking: None,
            now: None,
            now_cover: None,
            media: None,
            keyring: true,
            form_seen: None,
            device: None,
            devices: Vec::new(),
            journal: Arc::default(),
            scope: None,
            meter: None,
            eq_changed: false,
            vis: None,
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
        lib.set_album_rows(ModelRc::from(Rc::clone(&d.album_lines)));
        lib.set_found_albums(ModelRc::from(Rc::clone(&d.found_lines)));
        lib.set_album_songs(ModelRc::from(Rc::clone(&d.album_songs)));
        lib.set_songs(ModelRc::from(Rc::clone(&d.songs_model)));
        lib.set_found_songs(ModelRc::from(Rc::clone(&d.found_songs)));
        lib.set_artist_songs(ModelRc::from(Rc::clone(&d.artist_songs)));
        lib.set_artist_albums(ModelRc::from(Rc::clone(&d.artist_albums)));
        lib.set_similar(ModelRc::from(Rc::clone(&d.similar)));
        lib.set_playlist_rows(ModelRc::from(Rc::clone(&d.playlist_lines)));
        lib.set_playlist_songs(ModelRc::from(Rc::clone(&d.playlist_songs)));
        app.global::<Queue>()
            .set_next(ModelRc::from(Rc::clone(&d.queue_rows)));
        d.show_settings(app);
        d.show_nav();
        d.send_eq();
        d.show_eq();
        let this = Rc::new(RefCell::new(d));
        connect(&this, app);
        this
    }

    /// Handle what a thread sent.
    /// A song could not be played: a note over the player for a while, counting the songs that
    /// follow it into the same note.
    fn unplayable(&mut self, title: String, damaged: bool) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let player = app.global::<Player>();
        player.set_unplayable_count(player.get_unplayable_count() + 1);
        player.set_unplayable(title.into());
        player.set_unplayable_damaged(damaged);
        let weak = self.app.clone();
        self.unplayable_note
            .start(slint::TimerMode::SingleShot, UNPLAYABLE_NOTE, move || {
                if let Some(app) = weak.upgrade() {
                    app.global::<Player>().set_unplayable_count(0);
                }
            });
    }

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
            Msg::Exclude(Some(path)) => self.exclude_folder(path),
            Msg::Folder(None) | Msg::Exclude(None) => {}
            Msg::Connected(n, r) if n == self.asked.connect => self.connected(r),
            Msg::Albums(n, offset, r) if n == self.asked.list => {
                let page = self.page(offset, r);
                self.append_albums(page);
            }
            Msg::Songs(n, offset, r) if n == self.asked.list => {
                let page = self.page(offset, r);
                self.append_songs(page);
            }
            Msg::Zoom(n, r) if n == self.asked.zoom => self.zoomed(r),
            Msg::Album(n, r) if n == self.asked.album => match r {
                Ok(album) => self.show_album(album),
                Err(e) => tracing::warn!("cannot open the album: {e}"),
            },
            Msg::Artists(n, r) if n == self.asked.list => {
                self.artists = self.answer(r);
                self.lay_out_artists();
            }
            Msg::Artist(n, r) if n == self.asked.artist => match r {
                Ok(view) => self.show_artist(*view),
                Err(e) => tracing::warn!("cannot open the artist: {e}"),
            },
            Msg::Genres(n, r) if n == self.asked.list => {
                self.genres = self.answer(r);
                self.lay_out_genres();
            }
            Msg::Found(n, r) if n == self.asked.search => match r {
                Ok(found) => self.show_found(found),
                Err(e) => tracing::warn!("the server's search failed: {e}"),
            },
            Msg::Play(Ok(songs)) => self.play(&songs, 0),
            Msg::Open(paths) => self.open_paths(paths),
            Msg::OpenNow(n) if n == self.asked.open => self.open_now(),
            Msg::Play(Err(e)) => tracing::warn!("cannot play: {e}"),
            Msg::ServerScan(n, r) if n == self.asked.scan => self.server_scanned(r),
            Msg::Checked(n, keep, r) if n == self.asked.form => self.checked(keep, *r),
            Msg::Lyrics(n, r) if n == self.asked.lyrics => self.show_lyrics(r),
            Msg::Release(n, r) if n == self.asked.release => self.show_release(r),
            Msg::Presets(m) => self.handle_presets(m),
            Msg::Unplayable(title, damaged) => self.unplayable(title, damaged),
            Msg::Playlists(n, Ok(playlists)) if n == self.asked.choices => {
                self.playlists = playlists;
                self.show_choices();
            }
            Msg::Playlists(n, r) if n == self.asked.list => {
                self.playlists = self.answer(r);
                self.lay_out_playlists();
                if let Some(app) = self.ui() {
                    app.global::<Library>().set_playlists_loaded(true);
                }
            }
            Msg::Playlist(n, r) if n == self.asked.playlist => match r {
                Ok(p) => self.show_playlist(p),
                Err(e) => tracing::warn!("cannot open the playlist: {e}"),
            },
            Msg::Changed(r) => self.changed(r),
            Msg::Downloads => {
                self.download();
                self.show_offline();
            }
            Msg::Downloaded(run) => self.downloaded(run),
            Msg::Favorites(songs) => self.favorites(songs),
            Msg::KeptPlaylist(p) => self.playlist_seen(&p),
            Msg::Battery(level) => self.battery(level),
            Msg::Starred => self.keep_favorites(),
            Msg::Bookmarks(n, r) if n == self.asked.list => self.bookmarks(r),
            Msg::Tags(n, r) => self.tags_read(n, r),
            Msg::TagCover(file) => self.cover_chosen(file),
            Msg::TagsSaved(r, undo) => self.tags_saved(r, undo),
            Msg::MbFound(n, r) => self.mb_found(n, r),
            Msg::MbRelease(n, r) => self.mb_release(n, r),
            Msg::ServerFolder(n, r) if n == self.asked.list => self.server_folder(r),
            Msg::Can(server, can) => self.can(&server, can),
            Msg::Stations(n, r) if n == self.asked.list => self.stations_came(r),
            Msg::StationsChanged(r) => self.stations_changed(r),
            Msg::Shares(n, r) if n == self.asked.list => self.shares_came(r),
            Msg::Shared(r) => self.shared(r),
            Msg::Podcasts(n, r) if n == self.asked.list => self.podcasts_came(r),
            Msg::Podcast(n, r) if n == self.asked.list => self.podcast_came(r),
            Msg::PodcastDone(r, done) => self.podcast_done(r, done),
            Msg::FolderSongs(r, then) => self.folder_songs_came(r, then),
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
        let page = self.answer(r);
        let whole =
            page.len() < PAGE as usize || self.listing == Listing::Albums(AlbumList::Random);
        self.next = (!whole).then(|| offset + page.len() as u32);
        page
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
        self.server_scanning = false;
        self.playlists.clear();
        self.playlist = None;
        if let Some(c) = client {
            self.asked.connect = self.ask(
                async move { c.connect().await.map_err(|e| e.to_string()) },
                Msg::Connected,
            );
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
        let view = lib.get_view();
        self.search(&self.query.clone());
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

    /// Ask what the server has besides music, as some servers have no podcasts or stations: their sections show
    /// only where it has them.
    fn probe(&mut self) {
        let (Some(c), Some(server)) = (self.client(), self.server.as_ref()) else {
            return;
        };
        let name = server.name.clone();
        self.ask(
            async move {
                Can {
                    podcasts: c.get_podcasts(false, None).await.is_ok(),
                    radio: c.get_internet_radio_stations().await.is_ok(),
                    shares: c.get_shares().await.is_ok(),
                }
            },
            move |_, can| Msg::Can(name, can),
        );
    }

    fn can(&mut self, server: &str, can: Can) {
        if self.server.as_ref().is_some_and(|s| s.name == server)
            && let Some(app) = self.ui()
        {
            app.global::<Podcasts>().set_can(can.podcasts);
            app.global::<Radio>().set_can(can.radio);
            app.global::<Shares>().set_can(can.shares);
            app.global::<Songs>().set_can_share(can.shares);
            self.show_nav();
        }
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
                if self.config.playback.sync_queue
                    && !self.opened
                    && self.session.snapshot().queue.is_empty()
                {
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
                self.probe();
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
        s.set_anonymize(self.config.troubleshooting.anonymize_file_names);
        let lib = app.global::<Library>();
        lib.set_empty(
            self.server.is_none()
                && self.config.local.folders.is_empty()
                && self.library.is_empty(),
        );
        lib.set_server(self.server.is_some());
        app.global::<Queue>().set_can_save(self.server.is_some());
        app.global::<Songs>().set_server(self.server.is_some());
        s.set_with_server(self.server.is_some());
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

    pub fn set_scrobble(&mut self, on: bool) {
        self.config.playback.scrobble = on;
        self.save();
    }

    /// Whether the error report leaves out the paths (UI-report-anon).
    pub fn set_anonymize(&mut self, on: bool) {
        self.config.troubleshooting.anonymize_file_names = on;
        self.save();
    }

    /// The recent lines of the log, newest first.
    pub fn show_log(&self) {
        let Some(app) = self.ui() else { return };
        let lines = self.journal.lines().into_iter().rev().map(|l| LogLine {
            time: format_time(l.time)[11..19].into(),
            level: match l.level {
                tracing::Level::ERROR => 3,
                tracing::Level::WARN => 2,
                tracing::Level::INFO => 1,
                _ => 0,
            },
            text: l.message.into(),
        });
        app.global::<Settings>()
            .set_log(ModelRc::new(VecModel::from(lines.collect::<Vec<_>>())));
    }

    /// Write the error report for the developer beside the log file: the build, the system, the server, the
    /// playback settings and the log, of earlier runs too; without paths if the settings say so.
    pub fn save_report(&mut self) {
        let dir = self
            .journal
            .file()
            .and_then(|f| f.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.data_dir.clone());
        let stamp = format_time(now_ms()).replace([' ', ':'], "-");
        let path = dir.join(format!("infrasonic-report-{}.txt", &stamp[..19]));
        let text = diagnostics::report(
            &self.about(),
            &[("Log", &self.journal.text())],
            self.config.troubleshooting.anonymize_file_names,
        );
        let saved = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, text));
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        match saved {
            Ok(()) => {
                s.set_report(path.to_string_lossy().as_ref().into());
                s.set_report_problem("".into());
            }
            Err(e) => {
                s.set_report("".into());
                s.set_report_problem(e.to_string().into());
            }
        }
    }

    /// What the error report is about.
    fn about(&self) -> String {
        let p = &self.config.playback;
        let streaming = match p.max_bit_rate {
            0 => "original files".into(),
            k => format!("{k} kbit/s {}", p.format),
        };
        let server = self
            .server
            .as_ref()
            .map_or("none (the music on the computer)", |s| {
                if s.kind.is_empty() {
                    "not answered"
                } else {
                    &s.kind
                }
            });
        format!(
            "App: infrasonic {} (desktop player), build {}, commit {}, {}\nSystem: {} {}\nServer: {server}\n\
             Local music: {} songs in {} folders\nStreaming: {streaming}\nOutput: {}\n",
            about::VERSION,
            about::BUILD.unwrap_or("–"),
            about::COMMIT.unwrap_or("–"),
            about::DATE.unwrap_or("–"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.library.len(),
            self.config.local.folders.len(),
            p.device.as_deref().unwrap_or("default"),
        )
    }

    /// Ask desktop-latest for its build.
    pub fn check_updates(&mut self) {
        if let Some(app) = self.ui() {
            app.global::<Settings>().set_update(Update::Checking);
        }
        self.asked.release = self.ask(about::latest(), Msg::Release);
    }

    fn show_release(&mut self, r: Result<about::Release, String>) {
        let Some(app) = self.ui() else { return };
        let s = app.global::<Settings>();
        match r {
            Ok(r) if about::build().is_some_and(|b| r.build > b) => {
                s.set_update_build(r.build.to_string().into());
                s.set_update(Update::Newer);
            }
            Ok(_) => s.set_update(Update::Current),
            Err(e) => {
                tracing::warn!("cannot look for an update: {e}");
                s.set_update_problem(e.into());
                s.set_update(Update::Failed);
            }
        }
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
        s.set_form_certificate(SharedString::new());
        s.set_form_busy(false);
        s.set_form_open(true);
        self.asked.form = 0;
        self.form_seen = None;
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
            seen: (self.form_seen.as_ref())
                .filter(|(url, _)| url == s.get_form_url().trim().trim_end_matches('/'))
                .map(|(_, certificate)| certificate.clone()),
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
                s.set_form_certificate(SharedString::new());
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
        // On first use the certificate seen is the one trusted from then on: shown, so that it can be
        // compared with the server's before saving (someone in the middle would show their own).
        let grouped = (c.profile.certificate.as_deref())
            .map(crate::server::grouped_fingerprint)
            .unwrap_or_default();
        s.set_form_certificate(grouped.into());
        if let Some(certificate) = &c.profile.certificate {
            self.form_seen = Some((c.profile.url.clone(), certificate.clone()));
        }
        // A certificate trusted on first use is shown before it is saved; saving again pins it.
        if !keep || c.first_use {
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
        if list == AlbumList::Years {
            self.show_decades();
        }
        self.open_listing(Listing::Albums(list));
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_list(list);
            lib.set_view(View::Albums);
        }
    }

    /// The decades Years offers: on a server all since the fifties, else those the library's albums are of.
    fn show_decades(&mut self) {
        let mut decades: Vec<i32> = if self.server.is_some() {
            (195..=this_year() / 10).rev().map(|d| d * 10).collect()
        } else {
            self.library
                .albums(Order::Year)
                .iter()
                .filter_map(|a| a.year)
                .map(|y| y / 10 * 10)
                .collect()
        };
        decades.dedup();
        if !decades.contains(&self.decade) {
            self.decade = decades.first().copied().unwrap_or(self.decade);
        }
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_decades(ModelRc::new(VecModel::from(decades)));
            lib.set_decade(self.decade);
        }
    }

    /// Years: the albums of the decade beginning with `year`, the newest first.
    pub fn show_decade(&mut self, year: i32) {
        self.decade = year;
        if let Some(app) = self.ui() {
            app.global::<Library>().set_decade(year);
        }
        self.open_listing(Listing::Albums(AlbumList::Years));
    }

    pub fn show_songs(&mut self) {
        self.open_listing(Listing::Songs);
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_songs_local(false);
            lib.set_view(View::Songs);
        }
    }

    /// Open `listing` where it is shown: the local library's whole, the server's page by page.
    fn open_listing(&mut self, listing: Listing) {
        self.asked.list = 0;
        self.next = None;
        self.loading = false;
        let songs = matches!(
            listing,
            Listing::Songs
                | Listing::LocalSongs
                | Listing::GenreSongs(_)
                | Listing::Folder(_)
                | Listing::ServerFolder(_)
        );
        if songs {
            self.songs.clear();
            self.songs_model.set_vec(Vec::new());
        } else {
            self.albums.clear();
        }
        // A new list starts at the top.
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            if songs {
                lib.set_songs_scroll(0.0);
            } else {
                lib.set_albums_scroll(0.0);
            }
        }
        self.listing = listing.clone();
        let genre = |g: &Option<String>, name: &str| g.as_deref() == Some(name);
        match listing {
            _ if self.server.is_some() && !listing.local() => {
                self.next = Some(0);
            }
            Listing::Albums(list) => {
                let mut albums = match list {
                    AlbumList::Recent => self.library.albums(Order::Added),
                    AlbumList::Years => self.library.albums(Order::Year),
                    _ => self.library.albums(Order::Name),
                };
                let decade = self.decade..self.decade + 10;
                match list {
                    AlbumList::Random => albums.shuffle(&mut rand::rng()),
                    AlbumList::Favorites => albums.retain(|a| a.starred.is_some()),
                    AlbumList::Years => {
                        albums.retain(|a| a.year.is_some_and(|y| decade.contains(&y)))
                    }
                    _ => {}
                }
                self.albums = albums;
            }
            Listing::Genre(g) => {
                self.albums = self.library.albums(Order::Name);
                self.albums.retain(|a| genre(&a.genre, &g));
            }
            Listing::Songs | Listing::LocalSongs => {
                self.append_songs(self.library.songs(Order::Name))
            }
            Listing::GenreSongs(g) => {
                let mut songs = self.library.songs(Order::Name);
                songs.retain(|s| genre(&s.genre, &g));
                self.append_songs(songs);
            }
            Listing::Folder(id) => self.fill_folder(&id),
            Listing::ServerFolder(_) => {}
        }
        self.relayout();
        if let Some(app) = self.ui() {
            app.global::<Library>().set_problem(false);
        }
        self.show_song_jumps();
        self.show_count();
        self.more();
    }

    /// The open list is scrolled near its end: ask for more of it, if there is more.
    pub fn more(&mut self) {
        let (Some(offset), false, Some(c)) = (self.next, self.loading, self.client()) else {
            return;
        };
        self.loading = true;
        self.asked.list = match self.listing.clone() {
            // The local library's folders and songs come whole.
            Listing::Folder(_) | Listing::LocalSongs => {
                self.loading = false;
                return;
            }
            Listing::ServerFolder(id) => self.ask_server_folder(c, id),
            Listing::Genre(g) => self.ask(
                async move {
                    c.get_albums_by_genre(&g, PAGE, offset)
                        .await
                        .map_err(|e| e.to_string())
                },
                move |n, r| Msg::Albums(n, offset, r),
            ),
            Listing::GenreSongs(g) => self.ask(
                async move {
                    c.get_songs_by_genre(&g, PAGE, offset)
                        .await
                        .map_err(|e| e.to_string())
                },
                move |n, r| Msg::Songs(n, offset, r),
            ),
            Listing::Albums(list) => {
                let kind = match list {
                    AlbumList::Random => ss::AlbumListType::Random,
                    AlbumList::Favorites => ss::AlbumListType::Starred,
                    AlbumList::Recent => ss::AlbumListType::Newest,
                    AlbumList::Played => ss::AlbumListType::Recent,
                    AlbumList::Frequent => ss::AlbumListType::Frequent,
                    AlbumList::Highest => ss::AlbumListType::Highest,
                    AlbumList::Years => ss::AlbumListType::ByYear {
                        from: self.decade + 9,
                        to: self.decade,
                    },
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
        let marks = self.marks();
        for (i, s) in page.iter().enumerate() {
            self.songs_model
                .push(song_row(s, (first + i + 1).to_string(), marks.of(&s.id)));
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
        self.artist_album_rows = self.rows(&self.artist.artist.album);
        self.album_lines.set_vec(lines(&self.album_rows));
        self.found_lines.set_vec(lines(&self.found_rows));
        self.artist_albums.set_vec(lines(&self.artist_album_rows));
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
            .chain(&self.artist.artist.album)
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
        if let Some(a) = self.album.as_ref().filter(|a| cover_id(a) == id) {
            let lib = app.global::<Library>();
            let mut info = lib.get_album();
            if info.id == a.id.as_str() {
                info.cover = image.clone();
                lib.set_album(info);
            }
        }
        if let Some(p) = self
            .playlist
            .as_ref()
            .filter(|p| p.cover_art.as_deref() == Some(id))
        {
            let lib = app.global::<Library>();
            let mut info = lib.get_playlist();
            if info.id == p.id.as_str() {
                info.cover = image.clone();
                lib.set_playlist(info);
            }
        }
        if artist_cover(&self.artist.artist) == id {
            let lib = app.global::<Library>();
            let mut head = lib.get_artist();
            if head.id == self.artist.artist.id.as_str() {
                head.cover = image.clone();
                lib.set_artist(head);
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
            .chain(&self.artist.artist.album)
            .filter(|a| cover_id(a) == id)
            .map(|a| a.id.as_str())
            .collect();
        let artists: Vec<&str> = self
            .known_artists()
            .filter(|a| artist_cover(a) == id)
            .map(|a| a.id.as_str())
            .collect();
        let playlists: Vec<&str> = self
            .playlists
            .iter()
            .filter(|p| p.cover_art.as_deref() == Some(id))
            .map(|p| p.id.as_str())
            .collect();
        for line in &self.playlist_rows {
            for i in 0..line.row_count() {
                if let Some(mut card) = line
                    .row_data(i)
                    .filter(|c| playlists.contains(&c.id.as_str()))
                {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
        for (i, cover) in self.queue_covers.iter().enumerate() {
            if let (Some(mut row), Some(_)) = (
                self.queue_rows.row_data(i),
                cover.as_deref().filter(|c| *c == id),
            ) {
                row.cover = image.clone();
                self.queue_rows.set_row_data(i, row);
            }
        }
        for line in self.artist_rows.iter().chain([&self.similar]) {
            for i in 0..line.row_count() {
                if let Some(mut card) = line
                    .row_data(i)
                    .filter(|c| artists.contains(&c.id.as_str()))
                {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
        for line in self
            .album_rows
            .iter()
            .chain(&self.found_rows)
            .chain(&self.artist_album_rows)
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

    /// Open the album `id`: of the local library now, of the server once it answers.
    pub fn open(&mut self, id: &str) {
        self.reveal = None;
        self.load_album(id);
    }

    /// Open the album `id` with the song `song` picked, and scrolled to.
    pub fn open_at(&mut self, id: &str, song: &str) {
        self.reveal = Some(song.to_string());
        self.load_album(id);
    }

    fn load_album(&mut self, id: &str) {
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
            rating: if is_local_item(&album.id) || self.server.is_none() {
                -1
            } else {
                i32::from(album.user_rating.unwrap_or(0))
            },
            cover,
            offline: -1,
            kept: 0,
        });
        let marks = self.marks();
        self.album_songs.set_vec(
            album
                .song
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let number = s.track.unwrap_or(i as u32 + 1).to_string();
                    song_row(s, number, marks.of(&s.id))
                })
                .collect::<Vec<_>>(),
        );
        let reveal = self
            .reveal
            .take()
            .and_then(|id| album.song.iter().position(|s| s.id == id));
        self.album = Some(album);
        self.show_offline();
        if let Some(i) = reveal {
            self.pick(Source::Album, i, Pick::One);
            lib.set_album_reveal(i as i32);
        }
        if lib.get_view() != View::Album {
            lib.set_album_from(lib.get_view());
        }
        lib.set_view(View::Album);
        app.global::<Player>().set_visualizer(false);
    }

    /// Show the open album's cover large: the one of the page at once, the whole one once it is read.
    pub fn enlarge(&mut self) {
        let Some(app) = self.ui() else { return };
        let Some(cover) = self.album.as_ref().map(|a| cover_id(a).to_string()) else {
            return;
        };
        let lib = app.global::<Library>();
        lib.set_zoom_cover(Image::default());
        lib.set_copied(false);
        lib.set_zoom(true);
        self.zoomed = None;
        let library = Arc::clone(&self.library);
        let client = self.client();
        self.asked.zoom = self.ask(
            async move {
                let bytes = if is_local_item(&cover) {
                    library.cover(&cover).map_err(|e| e.to_string())?
                } else {
                    let c = client.ok_or("no server")?;
                    c.get_cover_art(&cover, None)
                        .await
                        .map_err(|e| e.to_string())?
                };
                tokio::task::spawn_blocking(move || -> Result<_, String> {
                    let pixels = covers::small(&bytes, ZOOM_SIDE).ok_or("no picture")?;
                    Ok((bytes, pixels))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            Msg::Zoom,
        );
    }

    fn zoomed(&mut self, r: Result<(Vec<u8>, Pixels), String>) {
        let Some(app) = self.ui() else { return };
        match r {
            Ok((bytes, pixels)) => {
                app.global::<Library>()
                    .set_zoom_cover(Image::from_rgba8(pixels.clone()));
                self.zoomed = Some((bytes, pixels));
            }
            Err(e) => tracing::warn!("cannot read the cover: {e}"),
        }
    }

    /// Put the cover shown large on the clipboard, as a picture.
    pub fn copy_cover(&mut self) {
        let Some((_, pixels)) = &self.zoomed else {
            return;
        };
        let picture = arboard::ImageData {
            width: pixels.width() as usize,
            height: pixels.height() as usize,
            bytes: pixels.as_bytes().into(),
        };
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new()
                .inspect_err(|e| tracing::warn!("no clipboard: {e}"))
                .ok();
        }
        let Some(clipboard) = &mut self.clipboard else {
            return;
        };
        match clipboard.set_image(picture) {
            Ok(()) => {
                if let Some(app) = self.ui() {
                    app.global::<Library>().set_copied(true);
                }
            }
            Err(e) => tracing::warn!("cannot copy the cover: {e}"),
        }
    }

    /// Save the cover shown large as it came, where the system's dialog says, named after the album.
    pub fn save_cover(&self) {
        let Some((bytes, _)) = self.zoomed.clone() else {
            return;
        };
        let ext = image::guess_format(&bytes)
            .ok()
            .and_then(|f| f.extensions_str().first().copied())
            .unwrap_or("jpg");
        let album = self.album.as_ref().map_or("cover", |a| a.name.as_str());
        let name: String = album
            .chars()
            .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
            .collect();
        let name = format!("{name}.{ext}");
        let saved = std::thread::Builder::new()
            .name("save-cover".into())
            .spawn(move || {
                let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() else {
                    return;
                };
                if let Err(e) = std::fs::write(&path, bytes) {
                    tracing::warn!("cannot save the cover to {}: {e}", path.display());
                }
            });
        if let Err(e) = saved {
            tracing::warn!("no save dialog: {e}");
        }
    }

    pub fn play_album(&mut self, id: &str) {
        if is_local_item(id) {
            match self.library.album(id) {
                Ok(a) => self.play(&a.song, 0),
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
                self.play(&songs, 0);
            }
        }
    }

    pub fn album_play(&mut self, i: usize) {
        if let Some(a) = &self.album {
            self.play(&a.song, i);
        }
    }

    pub fn album_shuffle(&mut self) {
        if let Some(a) = &self.album {
            let mut songs = a.song.clone();
            songs.shuffle(&mut rand::rng());
            self.play(&songs, 0);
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
        let to = self.to.clone();
        tokio::spawn(async move {
            let r = if on {
                c.star(&target).await
            } else {
                c.unstar(&target).await
            };
            match r {
                Ok(()) => {
                    let _ = to.send(Msg::Starred);
                }
                Err(e) => tracing::warn!("the server keeps no favorite: {e}"),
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

    /// Rate the open album on the server (LIB-rating), 0 clearing it.
    pub fn album_rate(&mut self, rating: u8) {
        let Some(album) = &mut self.album else { return };
        album.user_rating = Some(rating);
        let id = album.id.clone();
        self.rate(vec![id], rating);
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            let mut info = lib.get_album();
            info.rating = i32::from(rating);
            lib.set_album(info);
        }
    }

    /// Rate the songs picked, which are all the server's.
    pub fn rate_picked(&mut self, rating: u8) {
        let ids: Vec<String> = self.picked_songs().into_iter().map(|s| s.id).collect();
        for songs in [
            self.album.as_mut().map(|a| &mut a.song),
            Some(&mut self.songs),
            Some(&mut self.found.song),
            Some(&mut self.artist.top),
            self.playlist.as_mut().map(|p| &mut p.entry),
        ]
        .into_iter()
        .flatten()
        {
            for s in songs.iter_mut().filter(|s| ids.contains(&s.id)) {
                s.user_rating = Some(rating);
            }
        }
        self.rate(ids, rating);
    }

    /// Ask the server to rate `ids`, one after another.
    fn rate(&self, ids: Vec<String>, rating: u8) {
        let Some(c) = self.client() else { return };
        tokio::spawn(async move {
            for id in ids {
                if let Err(e) = c.set_rating(&id, rating).await {
                    tracing::warn!("the server keeps no rating: {e}");
                    return;
                }
            }
        });
    }

    /// The rating the menu shows for the songs picked: theirs where they agree, none where they differ; -1 where
    /// some are the local library's, which has no ratings.
    fn picked_rating(&self, picked: &[ss::Child]) -> i32 {
        if self.server.is_none() || picked.is_empty() || picked.iter().any(|s| is_local_item(&s.id))
        {
            return -1;
        }
        let first = picked[0].user_rating.unwrap_or(0);
        if picked.iter().all(|s| s.user_rating.unwrap_or(0) == first) {
            i32::from(first)
        } else {
            0
        }
    }

    pub fn play_songs(&mut self, i: usize) {
        self.play(&self.songs, i);
    }

    pub fn play_found(&mut self, i: usize) {
        self.play(&self.found.song, i);
    }

    pub fn play_next(&mut self, song: Option<ss::Child>) {
        if let Some(song) = song {
            self.enqueue(&[song], true);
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
            (Some(&mut self.artist.top), &self.artist_songs),
            (
                self.playlist.as_mut().map(|p| &mut p.entry),
                &self.playlist_songs,
            ),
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
        let local_only = self.search_scope() == SearchIn::Local;
        if let (Some(c), false) = (self.client(), self.query.is_empty() || local_only) {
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
        if !self.query.is_empty() && self.search_scope() != SearchIn::Server {
            let local = self.library.search(&self.query);
            found.album.extend(local.album);
            found.song.extend(local.song);
        }
        self.found = found;
        let marks = self.marks();
        self.found_songs.set_vec(
            self.found
                .song
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string(), marks.of(&s.id)))
                .collect::<Vec<_>>(),
        );
        self.found_rows = self.rows(&self.found.album);
        self.found_lines.set_vec(lines(&self.found_rows));
    }

    /// Where the search looks: beside a server as chosen on the search page, else in the local music.
    fn search_scope(&self) -> SearchIn {
        let chosen = self
            .ui()
            .map_or(0, |app| app.global::<Library>().get_search_scope());
        match (self.server.is_some(), chosen) {
            (false, _) | (true, 2) => SearchIn::Local,
            (true, 1) => SearchIn::Server,
            _ => SearchIn::Everywhere,
        }
    }

    // ------------------------------------------------------------- artists, genres

    /// All artists: of the server, or of the local library.
    pub fn show_artists(&mut self) {
        self.asked.list = 0;
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_artists_local(false);
            lib.set_view(View::Artists);
        }
        match self.client() {
            Some(c) => {
                self.asked.list = self.ask(
                    async move {
                        c.get_artists()
                            .await
                            .map(|a| a.index)
                            .map_err(|e| e.to_string())
                    },
                    Msg::Artists,
                );
            }
            None => {
                self.artists = self.library.artists();
                self.lay_out_artists();
            }
        }
    }

    /// The artists' and the genres' lines hold `columns` now.
    pub fn set_artist_columns(&mut self, columns: usize) {
        if columns.max(1) != self.artist_columns {
            self.artist_columns = columns.max(1);
            self.lay_out_artists();
            self.lay_out_genres();
        }
    }

    /// Cut the artists into lines, a letter's head before its own, and note where each letter begins.
    fn lay_out_artists(&mut self) {
        let Some(app) = self.ui() else { return };
        let sizes = app.global::<ArtistSizes>();
        let mut lines = Vec::new();
        let mut jumps = Vec::new();
        let mut y = 0.0;
        self.artist_rows.clear();
        for group in &self.artists {
            jumps.push(Jump {
                letter: group.name.to_uppercase().into(),
                y,
            });
            lines.push(ArtistLine {
                letter: group.name.to_uppercase().into(),
                cards: ModelRc::default(),
            });
            y += sizes.get_head();
            for chunk in group.artist.chunks(self.artist_columns) {
                let row = Rc::new(VecModel::from(
                    chunk
                        .iter()
                        .map(|a| self.artist_card(a))
                        .collect::<Vec<_>>(),
                ));
                lines.push(ArtistLine {
                    letter: SharedString::new(),
                    cards: ModelRc::from(Rc::clone(&row)),
                });
                self.artist_rows.push(row);
                y += sizes.get_line();
            }
        }
        let lib = app.global::<Library>();
        lib.set_artist_lines(ModelRc::new(VecModel::from(lines)));
        lib.set_artist_jumps(ModelRc::new(VecModel::from(jumps)));
        lib.set_artist_count(self.artists.iter().map(|g| g.artist.len()).sum::<usize>() as i32);
    }

    fn artist_card(&self, a: &ss::Artist) -> ArtistCard {
        let kind = kind(&a.id);
        ArtistCard {
            id: a.id.as_str().into(),
            name: a.name.as_str().into(),
            initials: initials(&a.name, kind).into(),
            kind,
            albums: a.album_count.unwrap_or(a.album.len() as u32) as i32,
            cover: self.covers.kept(artist_cover(a)).unwrap_or_default(),
        }
    }

    /// The artists listed: all of them, the open one and those similar to it.
    fn known_artists(&self) -> impl Iterator<Item = &ss::Artist> {
        self.artists
            .iter()
            .flat_map(|g| &g.artist)
            .chain([&self.artist.artist])
            .chain(&self.artist.similar)
    }

    /// An artist on screen has no picture yet.
    pub fn wants_artist_cover(&mut self, id: &str) {
        let Some(cover) = self
            .known_artists()
            .find(|a| a.id == id)
            .map(|a| artist_cover(a).to_string())
        else {
            return;
        };
        if let Some(image) = self.covers.get(&cover) {
            self.set_cover(&cover, &image);
        }
    }

    /// Open the artist `id`: of the local library now, of the server once it answers.
    pub fn open_artist(&mut self, id: &str) {
        self.asked.artist = 0;
        if !is_local_item(id)
            && let Some(app) = self.ui()
        {
            app.global::<Library>().set_artists_local(false);
        }
        if is_local_item(id) {
            match self.library.artist(id) {
                Ok(artist) => {
                    let top = Vec::new();
                    self.show_artist(ArtistView {
                        artist,
                        top,
                        ..ArtistView::default()
                    });
                }
                Err(e) => tracing::warn!("cannot open the artist {id}: {e}"),
            }
        } else if let Some(c) = self.client() {
            let id = id.to_string();
            self.asked.artist = self.ask(
                async move {
                    let artist = c.get_artist(&id).await.map_err(|e| e.to_string())?;
                    // What the server says of it, and its songs played most, where it knows.
                    let info = c.get_artist_info2(&id, SIMILAR).await.unwrap_or_default();
                    let top = c
                        .get_top_songs(&artist.name, TOP_SONGS)
                        .await
                        .unwrap_or_default();
                    Ok(Box::new(ArtistView {
                        biography: info.biography.as_deref().map(plain).unwrap_or_default(),
                        similar: info
                            .similar_artist
                            .into_iter()
                            .filter(|a| !a.id.is_empty())
                            .collect(),
                        artist,
                        top,
                    }))
                },
                Msg::Artist,
            );
        }
    }

    fn show_artist(&mut self, view: ArtistView) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let a = &view.artist;
        let kind = kind(&a.id);
        lib.set_artist(ArtistHead {
            id: a.id.as_str().into(),
            name: a.name.as_str().into(),
            initials: initials(&a.name, kind).into(),
            kind,
            albums: a.album.len() as i32,
            songs: a.album.iter().filter_map(|a| a.song_count).sum::<u32>() as i32,
            biography: view.biography.as_str().into(),
            starred: a.starred.is_some(),
            cover: self.covers.get(artist_cover(a)).unwrap_or_default(),
        });
        let marks = self.marks();
        self.artist_songs.set_vec(
            view.top
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string(), marks.of(&s.id)))
                .collect::<Vec<_>>(),
        );
        self.similar.set_vec(
            view.similar
                .iter()
                .map(|a| self.artist_card(a))
                .collect::<Vec<_>>(),
        );
        self.artist = view;
        self.artist_album_rows = self.rows(&self.artist.artist.album);
        self.artist_albums.set_vec(lines(&self.artist_album_rows));
        lib.set_view(View::Artist);
        app.global::<Player>().set_visualizer(false);
    }

    /// Play the artist `id`'s songs, album by album, or shuffled.
    pub fn play_artist(&mut self, id: &str, shuffled: bool) {
        let order = move |mut songs: Vec<ss::Child>| {
            if shuffled {
                songs.shuffle(&mut rand::rng());
            }
            songs
        };
        if is_local_item(id) {
            match self.library.artist_songs(id) {
                Ok(songs) => self.play(&order(songs), 0),
                Err(e) => tracing::warn!("cannot play the artist {id}: {e}"),
            }
        } else {
            let session = Arc::clone(&self.session);
            let id = id.to_string();
            self.ask(
                async move {
                    session
                        .artist_songs(&id)
                        .await
                        .map(order)
                        .map_err(|e| e.to_string())
                },
                |_, r| Msg::Play(r),
            );
        }
    }

    pub fn artist_star(&mut self) {
        let a = &self.artist.artist;
        let on = a.starred.is_none();
        if !self.favor(&a.id, ss::StarTarget::artist(a.id.as_str()), on) {
            return;
        }
        self.artist.artist.starred = on.then(|| "now".to_string());
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            let mut head = lib.get_artist();
            head.starred = on;
            lib.set_artist(head);
        }
    }

    pub fn artist_song(&self, i: usize) -> Option<ss::Child> {
        self.artist.top.get(i).cloned()
    }

    pub fn artist_song_play(&mut self, i: usize) {
        self.play(&self.artist.top, i);
    }

    /// All genres: of the server, or of the local library's albums.
    pub fn show_genres(&mut self) {
        self.asked.list = 0;
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Genres);
        }
        match self.client() {
            Some(c) => {
                self.asked.list = self.ask(
                    async move { c.get_genres().await.map_err(|e| e.to_string()) },
                    Msg::Genres,
                );
            }
            None => {
                let mut genres: Vec<ss::Genre> = Vec::new();
                for a in self.library.albums(Order::Name) {
                    let Some(name) = a.genre.filter(|g| !g.is_empty()) else {
                        continue;
                    };
                    let i = match genres.iter().position(|g| g.value == name) {
                        Some(i) => i,
                        None => {
                            genres.push(ss::Genre {
                                value: name,
                                ..ss::Genre::default()
                            });
                            genres.len() - 1
                        }
                    };
                    let g = &mut genres[i];
                    g.album_count = Some(g.album_count.unwrap_or(0) + 1);
                    g.song_count = Some(g.song_count.unwrap_or(0) + a.song_count.unwrap_or(0));
                }
                self.genres = genres;
                self.lay_out_genres();
            }
        }
    }

    /// Order the genres by name (0) or by how many albums they hold (1).
    pub fn sort_genres(&mut self, order: i32) {
        if let Some(app) = self.ui() {
            app.global::<Library>().set_genre_order(order);
        }
        self.lay_out_genres();
    }

    fn lay_out_genres(&mut self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        if lib.get_genre_order() == 1 {
            self.genres
                .sort_by_key(|g| std::cmp::Reverse(g.album_count.unwrap_or(0)));
        } else {
            self.genres.sort_by_cached_key(|g| g.value.to_lowercase());
        }
        let lines = self
            .genres
            .chunks(self.artist_columns)
            .map(|chunk| GenreLine {
                genres: ModelRc::new(VecModel::from(
                    chunk
                        .iter()
                        .map(|g| GenreRow {
                            name: g.value.as_str().into(),
                            albums: g.album_count.unwrap_or(0) as i32,
                            songs: g.song_count.unwrap_or(0) as i32,
                        })
                        .collect::<Vec<_>>(),
                )),
            })
            .collect::<Vec<_>>();
        lib.set_genre_lines(ModelRc::new(VecModel::from(lines)));
        lib.set_genre_count(self.genres.len() as i32);
    }

    /// Open the genre `name` on its albums.
    pub fn open_genre(&mut self, name: &str) {
        let g = self.genres.iter().find(|g| g.value == name);
        let (albums, songs) = g.map_or((0, 0), |g| {
            (g.album_count.unwrap_or(0), g.song_count.unwrap_or(0))
        });
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_genre(name.into());
            lib.set_genre_albums(albums as i32);
            lib.set_genre_song_count(songs as i32);
            lib.set_genre_songs(false);
            lib.set_view(View::Genre);
        }
        self.open_listing(Listing::Genre(name.to_string()));
    }

    /// Show the open genre's albums, or its songs.
    pub fn genre_tab(&mut self, songs: bool) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let name = lib.get_genre().to_string();
        lib.set_genre_songs(songs);
        self.open_listing(if songs {
            Listing::GenreSongs(name)
        } else {
            Listing::Genre(name)
        });
    }

    /// Play random songs of the open genre.
    pub fn genre_shuffle(&mut self) {
        let Some(app) = self.ui() else { return };
        let genre = app.global::<Library>().get_genre().to_string();
        let n = self.config.playback.random_songs.max(1);
        match self.client() {
            Some(c) => {
                self.ask(
                    async move {
                        c.get_random_songs(n, Some(&genre))
                            .await
                            .map_err(|e| e.to_string())
                    },
                    |_, r| Msg::Play(r),
                );
            }
            None => {
                let mut songs = self.library.songs(Order::Name);
                songs.retain(|s| s.genre.as_deref() == Some(genre.as_str()));
                songs.shuffle(&mut rand::rng());
                songs.truncate(n as usize);
                self.play(&songs, 0);
            }
        }
    }

    // ------------------------------------------------------------------ playlists

    /// The server's playlists, asked again; those known stay until it answers.
    pub fn show_playlists(&mut self) {
        let Some(c) = self.client() else { return };
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Playlists);
        }
        self.lay_out_playlists();
        self.asked.list = self.ask(
            async move { c.get_playlists().await.map_err(|e| e.to_string()) },
            Msg::Playlists,
        );
    }

    /// Cut the playlists into lines as wide as the grid; while a new one is named, its tile comes first.
    fn lay_out_playlists(&mut self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let first = if lib.get_naming() {
            self.columns.saturating_sub(1).max(1)
        } else {
            self.columns
        };
        let cards: Vec<PlaylistCard> = self
            .playlists
            .iter()
            .map(|p| PlaylistCard {
                id: p.id.as_str().into(),
                name: p.name.as_str().into(),
                songs: p.song_count.unwrap_or(0) as i32,
                minutes: minutes(p.duration),
                cover: p
                    .cover_art
                    .as_deref()
                    .and_then(|c| self.covers.kept(c))
                    .unwrap_or_default(),
            })
            .collect();
        let (head, rest) = cards.split_at(first.min(cards.len()));
        self.playlist_rows = std::iter::once(head)
            .filter(|h| !h.is_empty())
            .chain(rest.chunks(self.columns))
            .map(|line| Rc::new(VecModel::from(line.to_vec())))
            .collect();
        self.playlist_lines.set_vec(
            self.playlist_rows
                .iter()
                .map(|r| PlaylistLine {
                    cards: ModelRc::from(Rc::clone(r)),
                })
                .collect::<Vec<_>>(),
        );
        lib.set_playlist_count(self.playlists.len() as i32);
    }

    pub fn wants_playlist_cover(&mut self, id: &str) {
        let Some(cover) = self
            .playlists
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.cover_art.clone())
        else {
            return;
        };
        if let Some(image) = self.covers.get(&cover) {
            self.set_cover(&cover, &image);
        }
    }

    /// Change a playlist on the server in the background, after the change before it (the server writes a
    /// playlist whole, so two at once lose one); then show what `then` says.
    fn change<F>(&mut self, change: impl FnOnce(ss::Client) -> F + Send + 'static)
    where
        F: Future<Output = Result<Then, ss::Error>> + Send + 'static,
    {
        let Some(c) = self.client() else { return };
        let before = self.changing.take();
        let to = self.to.clone();
        self.changing = Some(tokio::spawn(async move {
            if let Some(before) = before {
                let _ = before.await;
            }
            let _ = to.send(Msg::Changed(change(c).await.map_err(|e| e.to_string())));
        }));
    }

    fn changed(&mut self, r: Result<Then, String>) {
        match r {
            Ok(Then::Stay) => {}
            Ok(Then::Playlists) => self.show_playlists(),
            Ok(Then::Open(id)) => self.open_playlist(&id),
            Err(e) => {
                tracing::warn!("the server keeps no change of the playlist: {e}");
                match &self.playlist {
                    Some(p) if self.view() == Some(View::Playlist) => {
                        let id = p.id.clone();
                        self.open_playlist(&id);
                    }
                    _ => self.show_playlists(),
                }
            }
        }
    }

    fn view(&self) -> Option<View> {
        self.ui().map(|app| app.global::<Library>().get_view())
    }

    /// Make a playlist named `name`, of the songs `ids`.
    fn create_playlist(&mut self, name: &str, ids: Vec<String>) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let open = !ids.is_empty();
        self.change(move |c| async move {
            let made = c.create_playlist(&name, &ids).await?;
            Ok(match made {
                Some(p) if open => Then::Open(p.id),
                _ => Then::Playlists,
            })
        });
    }

    /// The new playlist's tile was named, or given up.
    pub fn name_playlist(&mut self, name: &str) {
        if let Some(app) = self.ui() {
            app.global::<Library>().set_naming(false);
        }
        self.lay_out_playlists();
        self.create_playlist(name, Vec::new());
    }

    /// Ask for a name to save the queue under.
    pub fn save_queue(&self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_ask_text(SharedString::new());
        lib.set_ask(Ask::NameQueue);
    }

    pub fn open_playlist(&mut self, id: &str) {
        let Some(c) = self.client() else { return };
        let id = id.to_string();
        self.asked.playlist = self.ask(
            async move { c.get_playlist(&id).await.map_err(|e| e.to_string()) },
            Msg::Playlist,
        );
    }

    fn show_playlist(&mut self, playlist: ss::Playlist) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let marks = self.marks();
        self.playlist_songs.set_vec(
            playlist
                .entry
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string(), marks.of(&s.id)))
                .collect::<Vec<_>>(),
        );
        let user = self
            .server
            .as_ref()
            .and_then(|s| s.client.auth().username());
        let own = match (playlist.owner.as_deref(), user) {
            (Some(owner), Some(user)) => owner == user,
            _ => true,
        };
        lib.set_playlist(PlaylistInfo {
            id: playlist.id.as_str().into(),
            name: playlist.name.as_str().into(),
            comment: playlist.comment.as_deref().unwrap_or_default().into(),
            songs: playlist.entry.len() as i32,
            minutes: minutes(Some(playlist.entry.iter().filter_map(|s| s.duration).sum())),
            owner: if own {
                SharedString::new()
            } else {
                playlist.owner.as_deref().unwrap_or_default().into()
            },
            public: playlist.public,
            own,
            cover: playlist
                .cover_art
                .as_deref()
                .and_then(|c| self.covers.get(c))
                .unwrap_or_default(),
            offline: -1,
            kept: 0,
        });
        lib.set_ask_subject(playlist.name.as_str().into());
        lib.set_view(View::Playlist);
        self.playlist_seen(&playlist);
        self.playlist = Some(playlist);
        self.show_offline();
    }

    /// Play the playlist `id` from its first song.
    pub fn play_playlist(&mut self, id: &str) {
        let Some(c) = self.client() else { return };
        let id = id.to_string();
        self.ask(
            async move {
                c.get_playlist(&id)
                    .await
                    .map(|p| p.entry)
                    .map_err(|e| e.to_string())
            },
            |_, r| Msg::Play(r),
        );
    }

    pub fn playlist_play(&mut self, i: usize) {
        if let Some(p) = &self.playlist {
            self.play(&p.entry, i);
        }
    }

    pub fn playlist_shuffle(&mut self) {
        if let Some(p) = &self.playlist {
            let mut songs = p.entry.clone();
            songs.shuffle(&mut rand::rng());
            self.play(&songs, 0);
        }
    }

    pub fn playlist_song(&self, i: usize) -> Option<ss::Child> {
        self.playlist.as_ref().and_then(|p| p.entry.get(i)).cloned()
    }

    /// Change the open playlist here, show it, and keep the change on the server.
    fn edit(&mut self, edit: impl FnOnce(&mut ss::Playlist), update: ss::PlaylistUpdate) {
        let Some(p) = &mut self.playlist else { return };
        edit(p);
        let id = p.id.clone();
        let p = p.clone();
        if let Some(known) = self.playlists.iter_mut().find(|k| k.id == id) {
            known.name.clone_from(&p.name);
        }
        self.show_playlist(p);
        self.change(move |c| async move {
            c.update_playlist(&id, &update).await?;
            Ok(Then::Stay)
        });
    }

    pub fn playlist_public(&mut self, on: bool) {
        self.edit(
            |p| p.public = on,
            ss::PlaylistUpdate {
                public: Some(on),
                ..Default::default()
            },
        );
    }

    pub fn playlist_remove(&mut self, i: usize) {
        if self.playlist.as_ref().is_none_or(|p| i >= p.entry.len()) {
            return;
        }
        self.edit(
            |p| {
                p.entry.remove(i);
            },
            ss::PlaylistUpdate {
                remove_indexes: vec![i],
                ..Default::default()
            },
        );
    }

    /// Move the `i`th song of the open playlist to the `to`th place.
    pub fn playlist_move(&mut self, i: usize, to: usize) {
        let Some(p) = &mut self.playlist else { return };
        if i == to || i >= p.entry.len() || to >= p.entry.len() {
            return;
        }
        let song = p.entry.remove(i);
        p.entry.insert(to, song);
        let id = p.id.clone();
        let ids: Vec<String> = p.entry.iter().map(|s| s.id.clone()).collect();
        let p = p.clone();
        self.show_playlist(p);
        self.change(move |c| async move {
            c.replace_playlist(&id, &ids).await?;
            Ok(Then::Stay)
        });
    }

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
                let ids = self
                    .picked_songs()
                    .into_iter()
                    .map(|s| s.id)
                    .filter(|id| !is_local_item(id))
                    .collect();
                self.create_playlist(&text, ids);
            }
            Ask::NameQueue => {
                let ids = self
                    .session
                    .snapshot()
                    .queue
                    .iter()
                    .map(|e| e.track.id.clone())
                    .filter(|id| !is_local_item(id))
                    .collect();
                self.create_playlist(&text, ids);
            }
            Ask::Rename if !text.is_empty() => self.edit(
                |p| p.name.clone_from(&text),
                ss::PlaylistUpdate {
                    name: Some(text.clone()),
                    ..Default::default()
                },
            ),
            Ask::Describe => self.edit(
                |p| p.comment = Some(text.clone()),
                ss::PlaylistUpdate {
                    comment: Some(text.clone()),
                    ..Default::default()
                },
            ),
            Ask::Delete => {
                let Some(id) = self.playlist.take().map(|p| p.id) else {
                    return;
                };
                self.playlists.retain(|p| p.id != id);
                self.show_playlists();
                self.change(move |c| async move {
                    c.delete_playlist(&id).await?;
                    Ok(Then::Playlists)
                });
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ picked songs

    /// The songs of a list, and its rows.
    fn list(&self, source: Source) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        match source {
            Source::Album => (
                self.album.as_ref().map_or(&[][..], |a| &a.song),
                &self.album_songs,
            ),
            Source::Songs => (&self.songs, &self.songs_model),
            Source::Found => (&self.found.song, &self.found_songs),
            Source::Artist => (&self.artist.top, &self.artist_songs),
            Source::Playlist => (
                self.playlist.as_ref().map_or(&[][..], |p| &p.entry),
                &self.playlist_songs,
            ),
            Source::Offline => self.singles(),
        }
    }

    /// Pick the `i`th song of a list: alone, besides those picked (or no longer), or all from the last one picked.
    pub fn pick(&mut self, source: Source, i: usize, how: Pick) {
        if let Some((before, _)) = self.picked.filter(|(s, _)| *s != source) {
            self.mark(before, |_, _| false);
        }
        let anchor = match self.picked {
            Some((s, a)) if s == source && how == Pick::Range => a,
            _ => i,
        };
        let (from, to) = (anchor.min(i), anchor.max(i));
        self.mark(source, |j, was| match how {
            Pick::One => j == i,
            Pick::Toggle => was != (j == i),
            Pick::Range => (from..=to).contains(&j),
        });
        self.picked = Some((source, anchor));
    }

    /// Mark the rows of a list picked or not, by their place and whether they were.
    fn mark(&self, source: Source, picked: impl Fn(usize, bool) -> bool) {
        let rows = self.list(source).1;
        for j in 0..rows.row_count() {
            if let Some(mut row) = rows.row_data(j) {
                let now = picked(j, row.selected);
                if now != row.selected {
                    row.selected = now;
                    rows.set_row_data(j, row);
                }
            }
        }
    }

    /// The songs picked, in the order of their list.
    fn picked_songs(&self) -> Vec<ss::Child> {
        let Some((source, _)) = self.picked else {
            return Vec::new();
        };
        let (songs, rows) = self.list(source);
        rows.iter()
            .zip(songs)
            .filter(|(row, _)| row.selected)
            .map(|(_, s)| s.clone())
            .collect()
    }

    /// Open the menu on the `i`th song of a list, and on those picked with it.
    pub fn context(&mut self, source: Source, i: usize) {
        let picked = self.picked.is_some_and(|(s, _)| s == source)
            && self
                .list(source)
                .1
                .row_data(i)
                .is_some_and(|row| row.selected);
        if !picked {
            self.pick(source, i, Pick::One);
        }
        let Some(app) = self.ui() else { return };
        let songs = app.global::<Songs>();
        let picked = self.picked_songs();
        songs.set_count(picked.len() as i32);
        songs.set_local(picked.iter().all(|s| infrasonic_core::is_local(&s.id)));
        songs.set_rating(self.picked_rating(&picked));
        self.show_choices();
        self.show_picked_kept();
        songs.set_menu(true);
        if let Some(c) = self.client() {
            self.asked.choices = self.ask(
                async move { c.get_playlists().await.map_err(|e| e.to_string()) },
                Msg::Playlists,
            );
        }
    }

    /// The user's own playlists, for the menu.
    fn show_choices(&self) {
        let Some(app) = self.ui() else { return };
        let user = self
            .server
            .as_ref()
            .and_then(|s| s.client.auth().username());
        let choices: Vec<PlaylistChoice> = self
            .playlists
            .iter()
            .filter(|p| match (p.owner.as_deref(), user) {
                (Some(owner), Some(user)) => owner == user,
                _ => true,
            })
            .map(|p| PlaylistChoice {
                id: p.id.as_str().into(),
                name: p.name.as_str().into(),
            })
            .collect();
        app.global::<Songs>()
            .set_playlists(ModelRc::new(VecModel::from(choices)));
    }

    pub fn play_picked(&mut self) {
        self.play(&self.picked_songs(), 0);
    }

    pub fn picked_next(&mut self) {
        self.enqueue(&self.picked_songs(), true);
    }

    pub fn enqueue_picked(&mut self) {
        self.enqueue(&self.picked_songs(), false);
    }

    /// Make the songs picked favorites; if they are all, no longer.
    pub fn favor_picked(&mut self) {
        let songs = self.picked_songs();
        let on = !songs.iter().all(|s| s.is_starred());
        for s in songs.iter().filter(|s| s.is_starred() != on) {
            self.star(&s.id, on);
        }
    }

    /// Add the songs picked to the playlist `id`; the open one shows them once the server has them.
    pub fn add_to_playlist(&mut self, id: &str) {
        let ids: Vec<String> = self
            .picked_songs()
            .into_iter()
            .map(|s| s.id)
            .filter(|id| !is_local_item(id))
            .collect();
        if ids.is_empty() {
            return;
        }
        let open = self.playlist.as_ref().is_some_and(|p| p.id == id)
            && self.view() == Some(View::Playlist);
        let id = id.to_string();
        self.change(move |c| async move {
            let update = ss::PlaylistUpdate {
                add_song_ids: ids,
                ..Default::default()
            };
            c.update_playlist(&id, &update).await?;
            Ok(if open { Then::Open(id) } else { Then::Stay })
        });
    }

    /// Ask for the name of a new playlist of the songs picked.
    pub fn new_playlist_of_picked(&self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_ask_text(SharedString::new());
        lib.set_ask(Ask::NameSongs);
    }

    // ------------------------------------------------------------------ equalizer

    /// The output device the equalizer is for: the one chosen, "" for the system's.
    fn device_name(&self) -> String {
        self.config.playback.device.clone().unwrap_or_default()
    }

    /// Let the engine play the equalizer of the output device.
    fn send_eq(&self) {
        let eq = self.config.equalizer.of(&self.device_name());
        self.session.send(Command::SetEqualizer(eq.engine()));
    }

    /// Show the equalizer of the output device, and the presets.
    fn show_eq(&self) {
        let Some(app) = self.ui() else { return };
        let panel = app.global::<EqPanel>();
        let all = &self.config.equalizer;
        let eq = all.of(&self.device_name());
        let bands = infrasonic_core::engine::Equalizer::new(eq.preamp_db, &eq.gains_db);
        let choices: Vec<(EqChoice, Vec<f32>)> = all
            .presets
            .iter()
            .map(|p| {
                let c = EqChoice {
                    id: p.name.as_str().into(),
                    name: p.name.as_str().into(),
                    own: true,
                };
                (c, p.gains_db.clone())
            })
            .chain(EQ_PRESETS.iter().map(|(id, gains)| {
                let c = EqChoice {
                    id: (*id).into(),
                    name: (*id).into(),
                    own: false,
                };
                (c, gains.to_vec())
            }))
            .collect();
        let preset = choices
            .iter()
            .position(|(_, g)| g.as_slice() == bands.gains_db.as_slice());
        panel.set_on(eq.on);
        panel.set_gains(ModelRc::new(VecModel::from(bands.gains_db.to_vec())));
        panel.set_preamp(bands.preamp_db);
        panel.set_headroom(bands.headroom_db() - bands.preamp_db);
        let size = (panel.get_curve_width(), panel.get_curve_height());
        panel.set_curve(curve(&bands, size).into());
        panel.set_presets(ModelRc::new(VecModel::from(
            choices.into_iter().map(|(c, _)| c).collect::<Vec<_>>(),
        )));
        panel.set_preset(preset.map_or(-1, |i| i as i32));
        panel.set_spectrum(all.spectrum);
        panel.set_per_device(all.per_device);
        panel.set_device(self.device_name().into());
    }

    /// Change the equalizer of the output device, play it, show it, and keep it with the next tick.
    fn change_eq(&mut self, change: impl FnOnce(&mut infrasonic_core::config::EqualizerConfig)) {
        let device = self.device_name();
        change(self.config.equalizer.of_mut(&device));
        self.eq_changed = true;
        self.send_eq();
        self.show_eq();
    }

    pub fn set_eq_on(&mut self, on: bool) {
        self.change_eq(|eq| eq.on = on);
    }

    /// Take the `i`th preset's bands, as the list shows it.
    pub fn choose_eq(&mut self, i: usize) {
        let own = &self.config.equalizer.presets;
        let gains = match own.get(i) {
            Some(p) => p.gains_db.clone(),
            None => match EQ_PRESETS.get(i - own.len()) {
                Some((_, g)) => g.to_vec(),
                None => return,
            },
        };
        self.change_eq(|eq| eq.gains_db = gains);
    }

    pub fn set_eq_gain(&mut self, band: usize, db: f32) {
        self.change_eq(|eq| {
            if let Some(g) = eq.gains_db.get_mut(band) {
                *g = db.clamp(-EQ_MAX_DB, EQ_MAX_DB);
            }
        });
    }

    pub fn set_eq_preamp(&mut self, db: f32) {
        self.change_eq(|eq| eq.preamp_db = db.clamp(-EQ_MAX_DB, EQ_MAX_DB));
    }

    pub fn set_eq_spectrum(&mut self, on: bool) {
        self.config.equalizer.spectrum = on;
        self.eq_changed = true;
        self.show_eq();
    }

    /// Keep an equalizer for each output device, starting with the one for all; or one for all again.
    pub fn set_eq_per_device(&mut self, on: bool) {
        self.config.equalizer.per_device = on;
        let device = self.device_name();
        self.config.equalizer.of_mut(&device);
        self.eq_changed = true;
        self.send_eq();
        self.show_eq();
    }

    /// The own preset the bands are, if any.
    fn own_preset(&self) -> Option<usize> {
        let gains = &self.config.equalizer.of(&self.device_name()).gains_db;
        self.config
            .equalizer
            .presets
            .iter()
            .position(|p| &p.gains_db == gains)
    }

    /// Ask in the dialog for a name to save the bands under, a new name for the own preset they are, or whether
    /// to delete it.
    pub fn ask_preset(&self, ask: Ask) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let name = self
            .own_preset()
            .map(|i| self.config.equalizer.presets[i].name.clone())
            .unwrap_or_default();
        lib.set_ask_text(if ask == Ask::RenamePreset {
            name.as_str().into()
        } else {
            SharedString::new()
        });
        lib.set_ask_subject(name.into());
        lib.set_ask(ask);
    }

    fn answer_preset(&mut self, ask: Ask, name: String) {
        let own = self.own_preset();
        let gains = self
            .config
            .equalizer
            .of(&self.device_name())
            .gains_db
            .clone();
        let presets = &mut self.config.equalizer.presets;
        match (ask, own) {
            (Ask::SavePreset, _) if !name.is_empty() => {
                presets.retain(|p| p.name != name);
                presets.push(EqPreset {
                    name,
                    gains_db: gains,
                });
                presets.sort_by_cached_key(|p| p.name.to_lowercase());
            }
            (Ask::RenamePreset, Some(i)) if !name.is_empty() => presets[i].name = name,
            (Ask::DeletePreset, Some(i)) => {
                presets.remove(i);
            }
            _ => return,
        }
        self.save();
        self.show_eq();
    }

    /// Read the spectrum of what plays for the bars behind the curve.
    pub fn eq_frame(&mut self) {
        let Some(scope) = &self.scope else { return };
        let meter = self.meter.get_or_insert_with(|| Meter::new(scope));
        let levels = meter.read();
        if let Some(app) = self.ui() {
            app.global::<EqPanel>()
                .set_levels(ModelRc::new(VecModel::from(levels)));
        }
    }

    // ------------------------------------------------------------------ player

    /// The engine's queue, for the tests.
    #[cfg(test)]
    pub fn queued(&self) -> Arc<Vec<QueueEntry>> {
        self.session.snapshot().queue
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
        self.comfort_tick(&snapshot);
        self.show_position(snapshot.position);
        if std::mem::take(&mut self.eq_changed) {
            self.save();
        }
        let shown = self
            .ui()
            .is_some_and(|app| app.global::<Queue>().get_panel() == Panel::Equalizer);
        if !(shown && self.config.equalizer.spectrum) {
            self.meter = None;
        }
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
            self.show_live(&id);
            self.show_stations();
            self.now_cover = track.and_then(|t| t.cover_art.clone());
            let cover = self
                .now_cover
                .clone()
                .and_then(|c| self.covers.get(&c))
                .unwrap_or_default();
            let text = |f: fn(&Track) -> Option<&str>| {
                SharedString::from(track.and_then(f).unwrap_or_default())
            };
            player.set_now(NowPlaying {
                id: id.as_str().into(),
                title: text(|t| Some(&t.title)),
                artist: text(|t| Some(&t.artist)),
                album: text(|t| Some(&t.album)),
                artist_id: text(|t| t.artist_id.as_deref()),
                album_id: text(|t| t.album_id.as_deref()),
                starred,
                cover,
            });
            app.global::<Library>().set_playing(id.as_str().into());
            self.visualizer_song();
            if app.global::<Queue>().get_panel() == Panel::Lyrics
                && let Some(t) = track
            {
                self.ask_lyrics(t);
            }
        }
        self.follow_queue(s);
        let line = self
            .lyrics
            .as_ref()
            .filter(|_| self.lyrics_of == id)
            .and_then(|l| l.line_at((s.position * 1000.0) as i64))
            .map_or(-1, |i| i as i32);
        let queue = app.global::<Queue>();
        if queue.get_line() != line {
            queue.set_line(line);
        }
        player.set_playing(matches!(s.state, PlayState::Playing | PlayState::Buffering));
        self.duration = s.duration;
        let duration = s.duration.unwrap_or(0.0);
        // Where the song was moved to, rather than where it was, until the engine is there.
        let position = match self.seeking {
            Some((to, since)) if (s.position - to).abs() > 0.5 && since.elapsed() < SEEK_HOLD => to,
            _ => {
                self.seeking = None;
                s.position
            }
        };
        player.set_progress(if duration > 0.0 {
            (position / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        });
        player.set_position(if track.is_some() {
            clock(position).into()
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
        if let Some(media) = &mut self.media {
            media.follow(s, Some(&player.get_now().cover));
        }
        if self.scanning {
            let p = self.library.progress();
            let settings = app.global::<Settings>();
            settings.set_scan_done(p.done as i32);
            settings.set_scan_total(p.total as i32);
        }
    }

    /// Show the songs after the one playing, where the queue changed.
    fn follow_queue(&mut self, s: &Snapshot) {
        if self
            .queue
            .as_ref()
            .is_some_and(|(q, i)| Arc::ptr_eq(q, &s.queue) && *i == s.current_index)
        {
            return;
        }
        self.queue = Some((Arc::clone(&s.queue), s.current_index));
        let next = &s.queue[s.current_index.map_or(0, |i| i + 1).min(s.queue.len())..];
        self.queue_covers = next.iter().map(|e| e.track.cover_art.clone()).collect();
        self.queue_rows.set_vec(
            next.iter()
                .map(|e| QueueRow {
                    title: e.track.title.as_str().into(),
                    artist: e.track.artist.as_str().into(),
                    time: e.track.duration.map(clock).unwrap_or_default().into(),
                    cover: e
                        .track
                        .cover_art
                        .as_deref()
                        .and_then(|c| self.covers.kept(c))
                        .unwrap_or_default(),
                })
                .collect::<Vec<_>>(),
        );
        let seconds: f64 = next.iter().filter_map(|e| e.track.duration).sum();
        if let Some(app) = self.ui() {
            app.global::<Queue>()
                .set_minutes((seconds / 60.0).ceil() as i32);
        }
    }

    /// Where the songs after the one playing begin in the queue, and where it ends.
    fn next_range(&self) -> (usize, usize) {
        let s = self.session.snapshot();
        (s.current_index.map_or(0, |i| i + 1), s.queue.len())
    }

    /// The `i`th song after the one playing: play it, remove it, or move it to the `to`th place.
    pub fn queue_play(&self, i: usize) {
        self.send(Command::PlayIndex(self.next_range().0 + i));
    }

    pub fn queue_remove(&self, i: usize) {
        self.send(Command::Remove(self.next_range().0 + i));
    }

    pub fn queue_move(&self, i: usize, to: usize) {
        let first = self.next_range().0;
        self.send(Command::Move {
            from: first + i,
            to: first + to,
        });
    }

    /// Remove the songs after the one playing.
    pub fn queue_clear(&self) {
        let (first, end) = self.next_range();
        for i in (first..end).rev() {
            self.send(Command::Remove(i));
        }
    }

    pub fn queue_wants_cover(&mut self, i: usize) {
        if let Some(Some(cover)) = self.queue_covers.get(i).cloned()
            && let Some(image) = self.covers.get(&cover)
        {
            self.set_cover(&cover, &image);
        }
    }

    /// The lyrics are shown: ask for those of the song playing.
    pub fn lyrics_shown(&mut self) {
        if let Some(e) = self.session.snapshot().current {
            self.ask_lyrics(&e.track);
        }
    }

    /// Ask for the lyrics of `track`: of the local library, or of the server.
    fn ask_lyrics(&mut self, track: &Track) {
        if self.lyrics_of == track.id {
            return;
        }
        self.lyrics_of = track.id.clone();
        self.lyrics = None;
        if let Some(app) = self.ui() {
            let q = app.global::<Queue>();
            q.set_lines(ModelRc::default());
            q.set_line(-1);
            q.set_loading(true);
        }
        let id = track.id.clone();
        if is_local_item(&id) {
            let library = Arc::clone(&self.library);
            self.asked.lyrics = self.ask(
                async move {
                    tokio::task::spawn_blocking(move || library.lyrics(&id))
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())
                },
                Msg::Lyrics,
            );
        } else if let Some(c) = self.client() {
            let (artist, title) = (track.artist.clone(), track.title.clone());
            self.asked.lyrics = self.ask(
                async move {
                    infrasonic_core::lyrics::fetch(&c, &id, &artist, &title)
                        .await
                        .map_err(|e| e.to_string())
                },
                Msg::Lyrics,
            );
        }
    }

    fn show_lyrics(&mut self, r: Result<Option<Lyrics>, String>) {
        let lyrics = r
            .inspect_err(|e| tracing::warn!("no lyrics: {e}"))
            .ok()
            .flatten();
        if let Some(app) = self.ui() {
            let q = app.global::<Queue>();
            q.set_loading(false);
            q.set_synced(lyrics.as_ref().is_some_and(|l| l.synced));
            q.set_lines(ModelRc::new(VecModel::from(
                lyrics
                    .iter()
                    .flat_map(|l| &l.lines)
                    .map(|l| SharedString::from(l.text.as_str()))
                    .collect::<Vec<_>>(),
            )));
        }
        self.lyrics = lyrics;
    }

    /// Go to where the `i`th line of the lyrics is sung.
    pub fn seek_line(&mut self, i: usize) {
        if let Some(ms) = self
            .lyrics
            .as_ref()
            .and_then(|l| l.lines.get(i))
            .and_then(|l| l.start_ms)
        {
            self.seek_to(ms.max(0) as f64 / 1000.0);
        }
    }

    pub fn send(&self, command: Command) {
        self.session.send(command);
    }

    /// Go to `at` (0 to 1) of the song playing.
    pub fn seek(&mut self, at: f32) {
        if let Some(d) = self.duration {
            self.seek_to(f64::from(at) * d);
        }
    }

    fn seek_to(&mut self, seconds: f64) {
        self.seeking = Some((seconds, std::time::Instant::now()));
        self.send(Command::Seek(seconds));
        if let Some(app) = self.ui() {
            let player = app.global::<Player>();
            if let Some(d) = self.duration.filter(|d| *d > 0.0) {
                player.set_progress((seconds / d).clamp(0.0, 1.0) as f32);
            }
            player.set_position(clock(seconds).into());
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

    /// Back (`by` < 0) or forward by the seek step.
    pub fn seek_by(&mut self, by: i32) {
        let step = f64::from(self.config.playback.seek_step);
        self.send(Command::SeekBy(f64::from(by.signum()) * step));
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
        self.show_menus(&s);
        s.set_preamp(gain(c.playback.replay_gain_preamp).into());
        s.set_fallback(gain(c.playback.replay_gain_fallback).into());
        s.set_prevent_clipping(c.playback.prevent_clipping);
        self.show_devices(app);
        self.show_folder_settings(&s);
        s.set_songs(self.library.len() as i32);
        s.set_version(about::VERSION.into());
        s.set_build(about::BUILD.unwrap_or("–").into());
        s.set_commit(about::COMMIT.map_or("–", |c| &c[..c.len().min(7)]).into());
        s.set_date(about::DATE.unwrap_or("–").into());
        s.set_updates(about::build().is_some());
        let player = app.global::<Player>();
        player.set_volume(f32::from(c.playback.volume) / 100.0);
        player.set_seek_step(c.playback.seek_step as i32);
        self.show_servers(app);
        self.show_keys();
    }

    /// What the settings' menus show as chosen. A menu shows only what it is given, so each setter
    /// calls this after saving, or the menu keeps showing the choice before.
    fn show_menus(&self, s: &Settings) {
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
        s.set_seek_step(nearest(&SEEK_STEPS, c.playback.seek_step) as i32);
        let p = &c.playback;
        s.set_bit_rate(nearest(&BIT_RATES, p.max_bit_rate) as i32);
        s.set_format(
            FORMATS
                .iter()
                .position(|f| *f == p.format)
                .unwrap_or(FORMATS.len() - 1) as i32,
        );
        s.set_resume(nearest(&RESUME_MINUTES, p.resume_after_minutes) as i32);
        self.show_offline_settings(s);
    }

    /// Save the settings and apply them to the session, at once.
    fn save(&self) {
        if let Err(e) = self.config.save(&self.config_path) {
            tracing::warn!("cannot save the settings: {e}");
        }
        self.session
            .apply(&self.config.playback, &self.config.offline);
    }

    /// Save a choice made in a menu and show it as chosen.
    fn chosen(&self) {
        self.save();
        if let Some(app) = self.ui() {
            self.show_menus(&app.global::<Settings>());
        }
    }

    /// The settings whose names hold `query` (SET-search), ignoring case and accents; the offline group's only
    /// with a server, which it belongs to.
    pub fn search_settings(&self, query: &str) {
        let Some(app) = self.ui() else { return };
        let q = infrasonic_library::text::sort_key(query.trim());
        let hits: Vec<SettingHit> = if q.is_empty() {
            Vec::new()
        } else {
            app.global::<SettingIndex>()
                .get_all()
                .iter()
                .filter(|h| self.server.is_some() || h.group != Group::Offline)
                .filter(|h| cfg!(target_os = "macos") || !h.mac)
                .filter(|h| infrasonic_library::text::sort_key(&h.name).contains(&q))
                .collect()
        };
        app.global::<Settings>()
            .set_hits(ModelRc::new(VecModel::from(hits)));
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
        self.chosen();
        select_language(self.config.appearance.language);
        self.show_keys();
    }

    pub fn set_replay_gain(&mut self, i: i32) {
        self.config.playback.replay_gain = match i {
            1 => ReplayGainSetting::Track,
            2 => ReplayGainSetting::Album,
            3 => ReplayGainSetting::Auto,
            _ => ReplayGainSetting::Off,
        };
        self.chosen();
    }

    pub fn set_seek_step(&mut self, i: usize) {
        self.config.playback.seek_step = SEEK_STEPS.get(i).copied().unwrap_or(10);
        self.chosen();
        if let Some(app) = self.ui() {
            app.global::<Player>()
                .set_seek_step(self.config.playback.seek_step as i32);
        }
    }

    pub fn set_crossfade(&mut self, i: usize) {
        self.config.playback.crossfade_secs = CROSSFADE_SECS.get(i).copied().unwrap_or(0.0);
        self.chosen();
    }

    pub fn set_bit_rate(&mut self, i: usize) {
        self.config.playback.max_bit_rate = BIT_RATES.get(i).copied().unwrap_or(0);
        self.chosen();
    }

    pub fn set_format(&mut self, i: usize) {
        self.config.playback.format = FORMATS.get(i).copied().unwrap_or_default().into();
        self.chosen();
    }

    /// Raise (`by` > 0) or lower the ReplayGain preamp by half a dB a step.
    pub fn step_preamp(&mut self, by: i32) {
        let p = &mut self.config.playback;
        p.replay_gain_preamp = step_gain(p.replay_gain_preamp, by);
        self.replay_gain_changed();
    }

    /// Raise or lower the gain of songs without ReplayGain.
    pub fn step_fallback(&mut self, by: i32) {
        let p = &mut self.config.playback;
        p.replay_gain_fallback = step_gain(p.replay_gain_fallback, by);
        self.replay_gain_changed();
    }

    pub fn set_prevent_clipping(&mut self, on: bool) {
        self.config.playback.prevent_clipping = on;
        self.replay_gain_changed();
    }

    fn replay_gain_changed(&mut self) {
        self.save();
        if let Some(app) = self.ui() {
            self.show_settings(&app);
        }
    }

    pub fn set_resume(&mut self, i: usize) {
        self.config.playback.resume_after_minutes = RESUME_MINUTES.get(i).copied().unwrap_or(0);
        self.chosen();
    }

    /// The devices to choose from: the system's, those it has, and the one chosen though it is away.
    fn device_names(&self) -> Vec<String> {
        let mut names = vec![String::new()];
        names.extend(self.devices.iter().cloned());
        if let Some(d) = &self.config.playback.device
            && !names.contains(d)
        {
            names.push(d.clone());
        }
        names
    }

    fn show_devices(&self, app: &App) {
        let names = self.device_names();
        let chosen = self
            .config
            .playback
            .device
            .as_ref()
            .and_then(|d| names.iter().position(|n| n == d));
        let s = app.global::<Settings>();
        s.set_devices(ModelRc::new(VecModel::from(
            names
                .into_iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        )));
        s.set_device(chosen.unwrap_or(0) as i32);
    }

    /// Play on the `i`th device of the list, at once.
    pub fn set_device(&mut self, i: usize) {
        let device = self
            .device_names()
            .get(i)
            .filter(|n| !n.is_empty())
            .cloned();
        self.config.playback.device = device.clone();
        self.save();
        if let Some(d) = &self.device {
            *d.lock() = device;
            self.session.send(Command::ReopenOutput);
        }
        self.send_eq();
        self.show_eq();
        if let Some(app) = self.ui() {
            self.show_devices(&app);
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
            self.scan_again = true;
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
        if std::mem::take(&mut self.scan_again) {
            self.scan();
            return;
        }
        let Some(app) = self.ui() else { return };
        app.global::<Settings>().set_scanning(false);
        self.show_settings(&app);
        // The pages of the local library show it anew.
        if self.server.is_none() || self.listing.local() {
            self.open_listing(self.listing.clone());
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
    lib.on_show_decade(move |year| with(&w, move |d| d.show_decade(year)));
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
    lib.on_album_rate(move |n| with(&w, move |d| d.album_rate(n.clamp(0, 5) as u8)));
    let w = on();
    lib.on_album_keep(move || with(&w, |d| d.album_keep()));
    let w = on();
    lib.on_playlist_keep(move || with(&w, |d| d.playlist_keep()));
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
        with(&w, |d| {
            match d.ui().map(|app| app.global::<Library>().get_view()) {
                Some(View::Artists) => d.show_artists(),
                Some(View::Genres) => d.show_genres(),
                Some(View::Playlists) => d.show_playlists(),
                _ => d.open_listing(d.listing.clone()),
            }
        })
    });
    let w = on();
    lib.on_show_artists(move || with(&w, |d| d.show_artists()));
    let w = on();
    lib.on_show_local_artists(move || with(&w, |d| d.show_local_artists()));
    let w = on();
    lib.on_show_local_songs(move || with(&w, |d| d.show_local_songs()));
    let w = on();
    lib.on_fold(move |folded| with(&w, move |d| d.fold_lists(folded)));
    let w = on();
    lib.on_artists_back(move || with(&w, |d| d.artists_back()));
    let w = on();
    lib.on_show_folders(move || with(&w, |d| d.show_folders()));
    let folders = app.global::<Folders>();
    let w = on();
    folders.on_open(move |id| with(&w, move |d| d.folder_action(&id, None)));
    let w = on();
    folders.on_play(move |id| with(&w, move |d| d.folder_action(&id, Some(FolderThen::Play))));
    let w = on();
    folders
        .on_shuffle(move |id| with(&w, move |d| d.folder_action(&id, Some(FolderThen::Shuffle))));
    let w = on();
    folders
        .on_enqueue(move |id| with(&w, move |d| d.folder_action(&id, Some(FolderThen::Enqueue))));
    let w = on();
    folders.on_choose_root(move |id| with(&w, move |d| d.choose_root(&id)));
    let w = on();
    lib.on_show_server_folders(move || with(&w, |d| d.show_server_folders()));
    let shares = app.global::<Shares>();
    let w = on();
    shares.on_show(move || with(&w, |d| d.show_shares()));
    let w = on();
    shares.on_copy(move |id| with(&w, move |d| d.copy_share(&id)));
    let w = on();
    shares.on_edit(move |id| with(&w, move |d| d.edit_share(&id)));
    let w = on();
    shares.on_delete(move |id| with(&w, move |d| d.delete_share(&id)));
    let w = on();
    shares.on_save(move |text, expiry| {
        with(&w, move |d| d.save_share(&text, expiry.max(0) as usize))
    });
    let w = on();
    shares.on_wants_cover(move |id| with(&w, move |d| d.share_wants_cover(&id)));
    let songs_global = app.global::<Songs>();
    let w = on();
    songs_global.on_share(move || with(&w, |d| d.share_picked()));
    let w = on();
    songs_global.on_share_album(move || with(&w, |d| d.share_album()));
    let w = on();
    songs_global.on_share_playlist(move || with(&w, |d| d.share_playlist()));
    let radio = app.global::<Radio>();
    let w = on();
    radio.on_show(move || with(&w, |d| d.show_radio()));
    let w = on();
    radio.on_play(move |id| with(&w, move |d| d.play_station(&id)));
    let w = on();
    radio.on_add(move || with(&w, |d| d.add_station()));
    let w = on();
    radio.on_edit(move |id| with(&w, move |d| d.edit_station(&id)));
    let w = on();
    radio.on_remove(move |id| with(&w, move |d| d.remove_station(&id)));
    let w = on();
    radio.on_open_home(move |id| with(&w, move |d| d.open_station_home(&id)));
    let w = on();
    radio.on_save(move |name, stream| with(&w, move |d| d.save_station(&name, &stream)));
    let podcasts = app.global::<Podcasts>();
    let w = on();
    podcasts.on_show(move || with(&w, |d| d.show_podcasts()));
    let w = on();
    podcasts.on_open(move |id| with(&w, move |d| d.open_podcast(&id)));
    let w = on();
    podcasts.on_play_podcast(move |id| with(&w, move |d| d.continue_podcast(&id)));
    let w = on();
    podcasts.on_continue(move || with(&w, |d| d.continue_podcast("")));
    let w = on();
    podcasts.on_wants_cover(move |id| with(&w, move |d| d.podcast_wants_cover(&id)));
    let w = on();
    podcasts.on_play(move |id| with(&w, move |d| d.play_episode(&id, podcasts::Then::Play)));
    let w = on();
    podcasts.on_play_next(move |id| with(&w, move |d| d.play_episode(&id, podcasts::Then::Next)));
    let w = on();
    podcasts.on_enqueue(move |id| with(&w, move |d| d.play_episode(&id, podcasts::Then::Enqueue)));
    let w = on();
    podcasts.on_fetch(move |id| with(&w, move |d| d.fetch_episode(&id)));
    let w = on();
    podcasts.on_refresh(move || with(&w, |d| d.refresh_podcasts()));
    let w = on();
    podcasts.on_copy_feed(move || with(&w, |d| d.copy_feed()));
    let w = on();
    podcasts.on_delete(move || with(&w, |d| d.ask_delete_podcast()));
    let w = on();
    podcasts.on_add(move || {
        with(&w, |d| {
            if let Some(app) = d.ui() {
                app.global::<Library>().set_ask_text("".into());
                app.global::<Library>().set_ask(Ask::AddPodcast);
            }
        })
    });
    let w = on();
    folders.on_exclude(move |id| with(&w, move |d| d.folder_exclude(&id)));
    let w = on();
    folders.on_edit_tags(move |id| with(&w, move |d| d.edit_folder_tags(&id)));
    let tags = app.global::<Tags>();
    let w = on();
    tags.on_set(move |i, t| with(&w, move |d| d.set_shared_tag(i as usize, &t)));
    let w = on();
    tags.on_set_line(move |j, k, t| with(&w, move |d| d.set_song_tag(j as usize, k as usize, &t)));
    let w = on();
    tags.on_set_compilation(move |on| with(&w, move |d| d.set_compilation(on)));
    let w = on();
    tags.on_choose_cover(move || with(&w, |d| d.choose_cover()));
    let w = on();
    tags.on_remove_cover(move || with(&w, |d| d.remove_cover()));
    let w = on();
    tags.on_name(move || with(&w, |d| d.name_songs()));
    let w = on();
    tags.on_set_pattern(move |p| with(&w, move |d| d.set_pattern(&p)));
    let w = on();
    tags.on_fill_in(move || with(&w, |d| d.fill_in()));
    let w = on();
    tags.on_save(move || with(&w, |d| d.save_tags()));
    let w = on();
    tags.on_cancel(move || with(&w, |d| d.close_tags()));
    let w = on();
    tags.on_undo(move || with(&w, |d| d.undo_tags()));
    let w = on();
    tags.on_mb_open(move || with(&w, |d| d.mb_open()));
    let w = on();
    tags.on_mb_search(move |artist, album| with(&w, move |d| d.mb_search(&artist, &album)));
    let w = on();
    tags.on_mb_choose(move |i| with(&w, move |d| d.mb_choose(i as usize)));
    let w = on();
    tags.on_mb_apply(move || with(&w, |d| d.mb_apply()));
    let w = on();
    lib.on_artist_columns(move |n| with(&w, move |d| d.set_artist_columns(n.max(1) as usize)));
    let w = on();
    lib.on_open_artist(move |id| with(&w, move |d| d.open_artist(&id)));
    let w = on();
    lib.on_play_artist(move |id| with(&w, move |d| d.play_artist(&id, false)));
    let w = on();
    lib.on_wants_artist_cover(move |id| with(&w, move |d| d.wants_artist_cover(&id)));
    let w = on();
    lib.on_shuffle_artists(move || with(&w, |d| d.shuffle_all()));
    let w = on();
    lib.on_artist_play(move || {
        with(&w, |d| {
            let id = d.artist.artist.id.to_string();
            d.play_artist(&id, false)
        })
    });
    let w = on();
    lib.on_artist_shuffle(move || {
        with(&w, |d| {
            let id = d.artist.artist.id.to_string();
            d.play_artist(&id, true)
        })
    });
    let w = on();
    lib.on_artist_star(move || with(&w, |d| d.artist_star()));
    let w = on();
    lib.on_artist_song_play(move |i| with(&w, move |d| d.artist_song_play(i as usize)));
    let w = on();
    lib.on_artist_song_star(move |i| with(&w, move |d| toggle_star(d, d.artist_song(i as usize))));
    let w = on();
    lib.on_artist_song_next(move |i| with(&w, move |d| d.play_next(d.artist_song(i as usize))));
    let w = on();
    lib.on_show_genres(move || with(&w, |d| d.show_genres()));
    let w = on();
    lib.on_sort_genres(move |i| with(&w, move |d| d.sort_genres(i)));
    let w = on();
    lib.on_open_genre(move |name| with(&w, move |d| d.open_genre(&name)));
    let w = on();
    lib.on_genre_tab(move |songs| with(&w, move |d| d.genre_tab(songs)));
    let w = on();
    lib.on_genre_shuffle(move || with(&w, |d| d.genre_shuffle()));
    let w = on();
    lib.on_show_playlists(move || with(&w, |d| d.show_playlists()));
    let w = on();
    lib.on_create_playlist(move |name| with(&w, move |d| d.name_playlist(&name)));
    let w = on();
    lib.on_open_playlist(move |id| with(&w, move |d| d.open_playlist(&id)));
    let w = on();
    lib.on_play_playlist(move |id| with(&w, move |d| d.play_playlist(&id)));
    let w = on();
    lib.on_wants_playlist_cover(move |id| with(&w, move |d| d.wants_playlist_cover(&id)));
    let w = on();
    lib.on_playlist_play(move |i| with(&w, move |d| d.playlist_play(i as usize)));
    let w = on();
    lib.on_playlist_shuffle(move || with(&w, |d| d.playlist_shuffle()));
    let w = on();
    lib.on_playlist_public(move |on| with(&w, move |d| d.playlist_public(on)));
    let w = on();
    lib.on_playlist_song_star(move |i| {
        with(&w, move |d| toggle_star(d, d.playlist_song(i as usize)))
    });
    let w = on();
    lib.on_playlist_song_next(move |i| with(&w, move |d| d.play_next(d.playlist_song(i as usize))));
    let w = on();
    lib.on_playlist_remove(move |i| with(&w, move |d| d.playlist_remove(i as usize)));
    let w = on();
    lib.on_playlist_move(move |i, to| with(&w, move |d| d.playlist_move(i as usize, to as usize)));
    let w = on();
    lib.on_answer(move |ask, text| with(&w, move |d| d.answer_ask(ask, &text)));

    let player = app.global::<Player>();
    let w = on();
    player.on_previous(move || with(&w, |d| d.unless_live(Command::Previous)));
    let w = on();
    player.on_toggle(move || with(&w, |d| d.send(Command::TogglePause)));
    let w = on();
    player.on_seek_by(move |by| {
        with(&w, move |d| {
            if !d.live() {
                d.seek_by(by)
            }
        })
    });
    let w = on();
    player.on_next(move || with(&w, |d| d.unless_live(Command::Next)));
    let w = on();
    player.on_shuffle(move || with(&w, |d| d.send(Command::Shuffle)));
    let w = on();
    player.on_repeat_next(move || with(&w, |d| d.repeat_next()));
    let w = on();
    player.on_seek(move |at| {
        with(&w, move |d| {
            if !d.live() {
                d.seek(at)
            }
        })
    });
    let w = on();
    player.on_set_volume(move |v| with(&w, move |d| d.set_volume(v)));
    let w = on();
    player.on_star(move || with(&w, |d| d.star_now()));
    let w = on();
    player.on_open_album(move |id| with(&w, move |d| d.open(&id)));
    let w = on();
    player.on_open_artist(move |id| with(&w, move |d| d.open_artist(&id)));
    let w = on();
    player.on_show_song(move |album, song| with(&w, move |d| d.open_at(&album, &song)));
    let w = on();
    lib.on_enlarge(move || with(&w, |d| d.enlarge()));
    let w = on();
    lib.on_edit_album_tags(move || with(&w, |d| d.edit_album_tags()));
    let w = on();
    lib.on_copy_cover(move || with(&w, |d| d.copy_cover()));
    let w = on();
    lib.on_save_cover(move || with(&w, |d| d.save_cover()));

    let queue = app.global::<Queue>();
    let w = on();
    queue.on_play(move |i| with(&w, move |d| d.queue_play(i as usize)));
    let w = on();
    queue.on_remove(move |i| with(&w, move |d| d.queue_remove(i as usize)));
    let w = on();
    queue.on_move(move |i, to| with(&w, move |d| d.queue_move(i as usize, to as usize)));
    let w = on();
    queue.on_clear(move || with(&w, |d| d.queue_clear()));
    let w = on();
    queue.on_save(move || with(&w, |d| d.save_queue()));
    let eq = app.global::<EqPanel>();
    let w = on();
    eq.on_set_on(move |on| with(&w, move |d| d.set_eq_on(on)));
    let w = on();
    eq.on_choose(move |i| with(&w, move |d| d.choose_eq(i.max(0) as usize)));
    let w = on();
    eq.on_set_gain(move |i, db| with(&w, move |d| d.set_eq_gain(i.max(0) as usize, db)));
    let w = on();
    eq.on_set_preamp(move |db| with(&w, move |d| d.set_eq_preamp(db)));
    let w = on();
    eq.on_set_spectrum(move |on| with(&w, move |d| d.set_eq_spectrum(on)));
    let w = on();
    eq.on_set_per_device(move |on| with(&w, move |d| d.set_eq_per_device(on)));
    let w = on();
    eq.on_frame(move || with(&w, |d| d.eq_frame()));
    let w = on();
    eq.on_curve_resized(move || with(&w, |d| d.show_eq()));
    let w = on();
    eq.on_save(move || with(&w, |d| d.ask_preset(Ask::SavePreset)));
    let w = on();
    eq.on_rename(move || with(&w, |d| d.ask_preset(Ask::RenamePreset)));
    let w = on();
    eq.on_delete(move || with(&w, |d| d.ask_preset(Ask::DeletePreset)));
    vis::connect(&on(), app);
    let songs = app.global::<Songs>();
    let w = on();
    songs.on_pick(move |source, i, how| with(&w, move |d| d.pick(source, i as usize, how)));
    let w = on();
    songs.on_context(move |source, i| with(&w, move |d| d.context(source, i as usize)));
    let w = on();
    songs.on_play(move || with(&w, |d| d.play_picked()));
    let w = on();
    songs.on_play_next(move || with(&w, |d| d.picked_next()));
    let w = on();
    songs.on_enqueue(move || with(&w, |d| d.enqueue_picked()));
    let w = on();
    songs.on_favor(move || with(&w, |d| d.favor_picked()));
    let w = on();
    songs.on_rate(move |n| with(&w, move |d| d.rate_picked(n.clamp(0, 5) as u8)));
    let w = on();
    songs.on_add_to(move |id| with(&w, move |d| d.add_to_playlist(&id)));
    let w = on();
    songs.on_new_playlist(move || with(&w, |d| d.new_playlist_of_picked()));
    let w = on();
    songs.on_keep(move || with(&w, |d| d.keep_picked()));
    let w = on();
    songs.on_unkeep(move || with(&w, |d| d.unkeep_picked()));
    let w = on();
    songs.on_edit_tags(move || with(&w, |d| d.edit_picked_tags()));
    let comfort = app.global::<Comfort>();
    let w = on();
    comfort.on_set_speed(move |i| with(&w, move |d| d.set_speed(i as usize)));
    let w = on();
    comfort.on_set_sleep(move |m| with(&w, move |d| d.set_sleep(m)));
    let w = on();
    comfort.on_bookmark(move || with(&w, |d| d.bookmark_now()));
    let w = on();
    comfort.on_open_album(move || with(&w, |d| d.open_playing(false)));
    let w = on();
    comfort.on_open_artist(move || with(&w, |d| d.open_playing(true)));
    let w = on();
    comfort.on_play_bookmark(move |i| with(&w, move |d| d.play_bookmark(i as usize)));
    let w = on();
    comfort.on_edit_bookmark(move |i| with(&w, move |d| d.edit_bookmark(i as usize)));
    let w = on();
    comfort.on_remove_bookmark(move |i| with(&w, move |d| d.remove_bookmark(i as usize)));
    let w = on();
    comfort.on_wants_cover(move |i| with(&w, move |d| d.bookmark_wants_cover(i as usize)));
    let w = on();
    lib.on_show_bookmarks(move || with(&w, |d| d.show_bookmarks()));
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
    let w = on();
    queue.on_wants_cover(move |i| with(&w, move |d| d.queue_wants_cover(i as usize)));
    let w = on();
    queue.on_seek_line(move |i| with(&w, move |d| d.seek_line(i as usize)));
    let w = on();
    queue.on_lyrics_shown(move || with(&w, |d| d.lyrics_shown()));

    let settings = app.global::<Settings>();
    let w = on();
    settings.on_set_theme(move |t| with(&w, move |d| d.set_theme(t)));
    let w = on();
    settings.on_search(move |q| with(&w, move |d| d.search_settings(&q)));
    let w = on();
    settings.on_nav_shown(move |i, on| with(&w, move |d| d.nav_shown(i as usize, on)));
    let w = on();
    settings.on_nav_move(move |i, by| with(&w, move |d| d.nav_move(i as usize, by)));
    let w = on();
    settings.on_list_shown(move |i, on| with(&w, move |d| d.list_shown(i as usize, on)));
    let w = on();
    settings.on_list_move(move |i, by| with(&w, move |d| d.list_move(i as usize, by)));
    let w = on();
    settings.on_set_language(move |i| with(&w, move |d| d.set_language(i)));
    let w = on();
    settings.on_set_replay_gain(move |i| with(&w, move |d| d.set_replay_gain(i)));
    let w = on();
    settings.on_set_crossfade(move |i| with(&w, move |d| d.set_crossfade(i as usize)));
    let w = on();
    settings.on_set_seek_step(move |i| with(&w, move |d| d.set_seek_step(i as usize)));
    let keys = app.global::<Keys>();
    let w = on();
    keys.on_find(move |text, shift| {
        w.upgrade()
            .and_then(|d| d.try_borrow().ok().map(|d| d.key_action(&text, shift)))
            .unwrap_or(KeyAction::None)
    });
    let w = on();
    keys.on_bind(move |action, text, shift| {
        w.upgrade()
            .and_then(|d| {
                d.try_borrow_mut()
                    .ok()
                    .map(|mut d| d.bind_key(action, &text, shift))
            })
            .unwrap_or(false)
    });
    let w = on();
    keys.on_reset(move |action| with(&w, move |d| d.reset_key(action)));
    let w = on();
    keys.on_reset_all(move || with(&w, |d| d.reset_keys()));
    let w = on();
    settings.on_set_bit_rate(move |i| with(&w, move |d| d.set_bit_rate(i as usize)));
    let w = on();
    settings.on_set_format(move |i| with(&w, move |d| d.set_format(i as usize)));
    let w = on();
    settings.on_step_preamp(move |by| with(&w, move |d| d.step_preamp(by)));
    let w = on();
    settings.on_step_fallback(move |by| with(&w, move |d| d.step_fallback(by)));
    let w = on();
    settings.on_set_prevent_clipping(move |on| with(&w, move |d| d.set_prevent_clipping(on)));
    let w = on();
    settings.on_set_resume(move |i| with(&w, move |d| d.set_resume(i as usize)));
    let w = on();
    settings.on_set_device(move |i| with(&w, move |d| d.set_device(i as usize)));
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
    let w = on();
    settings.on_add_folder(move || with(&w, |d| d.pick_folder(false)));
    let w = on();
    settings.on_exclude_folder(move || with(&w, |d| d.pick_folder(true)));
    let w = on();
    settings.on_include_folder(move |i| with(&w, move |d| d.include_folder(i as usize)));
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
    let w = on();
    settings.on_set_anonymize(move |on| with(&w, move |d| d.set_anonymize(on)));
    let w = on();
    settings.on_show_log(move || with(&w, |d| d.show_log()));
    let w = on();
    settings.on_save_report(move || with(&w, |d| d.save_report()));
    let w = on();
    settings.on_check_updates(move || with(&w, |d| d.check_updates()));
    settings.on_open_report_folder(|path| {
        if let Some(dir) = Path::new(path.as_str()).parent() {
            about::open(dir);
        }
    });
    settings.on_download_update(|| about::open(about::RELEASE_PAGE));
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
/// The bands' response as a path `width` × `height`, 0 dB in the middle and ±12 dB at the edges. Each band has an
/// octave of the width, its frequency in the middle, as the points to drag are placed.
fn curve(eq: &infrasonic_core::engine::Equalizer, (width, height): (f32, f32)) -> String {
    const POINTS: usize = 120;
    let at = |i: usize| i as f64 / (POINTS - 1) as f64;
    let freqs: Vec<f64> = (0..POINTS)
        .map(|i| 31.25 * 2f64.powf(at(i) * 10.0 - 0.5))
        .collect();
    let (w, h) = (f64::from(width), f64::from(height));
    let mut path = String::new();
    for (i, db) in eq.response_db(&freqs).into_iter().enumerate() {
        let y = h / 2.0 - db.clamp(-12.0, 12.0) / 24.0 * h;
        let x = at(i) * w;
        path.push_str(&format!("{}{x:.1} {y:.1} ", if i == 0 { "M" } else { "L" }));
    }
    path
}

/// The spectrum of what the output plays, as bars from 0 to 1.
struct Meter {
    reader: ScopeReader,
    spec: OutputSpec,
    spectrum: Spectrum,
    ballistics: Ballistics,
    pcm: Vec<f32>,
    levels: Vec<f32>,
    last: std::time::Instant,
}

impl std::fmt::Debug for Meter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Meter").finish_non_exhaustive()
    }
}

/// Bars behind the curve, and the levels they span in dB.
const BARS: usize = 40;
const BAR_FLOOR_DB: f32 = -80.0;

impl Meter {
    fn new(scope: &Arc<Scope>) -> Self {
        let spec = scope.format().unwrap_or(OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        });
        // A quarter second of audio: it is read some thirty times a second.
        let capacity = spec.sample_rate as usize / 4 * spec.channels;
        Self {
            reader: scope.open(capacity),
            spec,
            spectrum: Spectrum::new(spec.sample_rate, BARS),
            ballistics: Ballistics::default(),
            pcm: Vec::new(),
            levels: Vec::new(),
            last: std::time::Instant::now(),
        }
    }

    fn read(&mut self) -> Vec<f32> {
        self.pcm.clear();
        self.reader.read(&mut self.pcm);
        if let Some(spec) = self.reader.format()
            && spec != self.spec
        {
            self.spec = spec;
            self.spectrum = Spectrum::new(spec.sample_rate, BARS);
            self.pcm.clear();
        }
        self.spectrum.push(&self.pcm, self.spec.channels);
        self.spectrum.analyze(&mut self.levels);
        let now = std::time::Instant::now();
        self.ballistics.update(
            &self.levels,
            now.duration_since(self.last).as_secs_f32(),
            0.3,
        );
        self.last = now;
        self.ballistics
            .levels()
            .iter()
            .map(|db| ((db - BAR_FLOOR_DB) / -BAR_FLOOR_DB).clamp(0.0, 1.0))
            .collect()
    }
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
        time: s
            .duration
            .map(|d| clock(f64::from(d)))
            .unwrap_or_default()
            .into(),
        starred: s.is_starred(),
        selected: false,
        offline,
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

/// The value in `values` nearest to `v`, as an index.
fn nearest(values: &[u32], v: u32) -> usize {
    (0..values.len())
        .min_by_key(|&i| values[i].abs_diff(v))
        .unwrap_or(0)
}

/// A gain as the settings show it.
fn gain(db: f32) -> String {
    if db == 0.0 {
        "0.0 dB".into()
    } else {
        format!("{db:+.1} dB")
    }
}

/// A gain `by` steps on, within what the settings allow.
fn step_gain(db: f32, by: i32) -> f32 {
    let steps = (db / GAIN_STEP_DB).round() + by as f32;
    (steps * GAIN_STEP_DB).clamp(*GAIN_DB.start(), *GAIN_DB.end())
}

/// The year it is, near enough for its decade.
fn this_year() -> i32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    1970 + (secs / 31_556_952) as i32
}

/// The crossfade in [`CROSSFADE_SECS`] nearest to `secs`.
pub fn crossfade_index(secs: f32) -> usize {
    CROSSFADE_SECS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - secs).abs().total_cmp(&(b.1 - secs).abs()))
        .map_or(0, |(i, _)| i)
}

/// The language texts are shown in: for the system's, German where the system speaks German, else English.
fn language_code(language: Language) -> &'static str {
    match language {
        Language::En => "en",
        Language::De => "de",
        Language::Auto => match sys_locale::get_locale() {
            Some(l) if l.starts_with("de") => "de",
            _ => "en",
        },
    }
}

/// Show the texts in `language`.
pub fn select_language(language: Language) {
    let code = language_code(language);
    if let Err(e) = slint::select_bundled_translation(code) {
        tracing::warn!("no texts in {code}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names (`name:` or `text:`) of the elements in `text` that begin with one of `starts`.
    fn names(text: &str, starts: &[&str]) -> std::collections::BTreeSet<String> {
        let mut out = std::collections::BTreeSet::new();
        for start in starts {
            for (i, _) in text.match_indices(start) {
                let body = &text[i..];
                let body = &body[..body.find('}').unwrap_or(body.len())];
                for key in ["name: @tr(\"", "text: @tr(\""] {
                    if let Some(at) = body.find(key) {
                        let name = &body[at + key.len()..];
                        out.insert(name[..name.find('"').unwrap_or(0)].to_string());
                        break;
                    }
                }
            }
        }
        out
    }

    /// The options of the menu whose choice is `selected: Settings.<property>;`, at the top level of their list.
    fn options(text: &str, property: &str) -> Vec<String> {
        let at = text
            .find(&format!("selected: Settings.{property};"))
            .expect("the menu");
        let list = &text[text[..at].rfind("options: [").expect("its options") + 10..at];
        let list = &list[..list.rfind("];").expect("their end")];
        let (mut out, mut depth, mut item) = (Vec::new(), 0, String::new());
        for c in list.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(std::mem::take(&mut item).trim().to_string());
                    continue;
                }
                _ => {}
            }
            item.push(c);
        }
        out.push(item.trim().to_string());
        out
    }

    /// The number an option shows, 0 for one without (off, the original file); in MiB for sizes in GB.
    fn shown(option: &str) -> f64 {
        let plain: String = option
            .split('{')
            .map(|part| part.split_once('}').map_or(part, |(_, rest)| rest))
            .collect();
        let numbers: Vec<f64> = plain
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        let n = numbers.last().copied().unwrap_or(0.0);
        if option.contains("GB") { n * 1024.0 } else { n }
    }

    /// The menus of Settings offer the values every player offers (`core::settings::choices`), in their order.
    #[test]
    fn the_menus_offer_the_shared_choices() {
        use infrasonic_core::settings::choices::{CACHE_MB, PRELOAD_SONGS};
        let settings = include_str!("../ui/settings.slint").replace("\r\n", "\n");
        let numbers = |property: &str| -> Vec<f64> {
            options(&settings, property)
                .iter()
                .map(|o| shown(o))
                .collect()
        };
        let f = |v: &[u32]| v.iter().map(|&v| f64::from(v)).collect::<Vec<_>>();
        assert_eq!(numbers("bit-rate"), f(&BIT_RATES));
        assert_eq!(options(&settings, "format").len(), FORMATS.len());
        let crossfades: Vec<f64> = CROSSFADE_SECS.iter().map(|&s| f64::from(s)).collect();
        assert_eq!(numbers("crossfade"), crossfades);
        assert_eq!(numbers("seek-step"), f(&SEEK_STEPS));
        assert_eq!(numbers("resume"), f(&RESUME_MINUTES));
        // As when streaming, then the bit rates.
        assert_eq!(numbers("keep-quality")[1..], f(&BIT_RATES));
        assert_eq!(numbers("preload"), f(&PRELOAD_SONGS));
        let sizes: Vec<f64> = CACHE_MB.iter().map(|&mb| mb as f64).collect();
        assert_eq!(numbers("cache"), sizes);
    }

    /// Every setting row and heading of the settings' groups is in the index the search looks in, and nothing else.
    #[test]
    fn the_settings_search_finds_every_setting() {
        // Checked out on Windows, the files may end their lines with \r\n.
        let settings = include_str!("../ui/settings.slint").replace("\r\n", "\n");
        let vis = include_str!("../ui/vis.slint").replace("\r\n", "\n");
        let index = &settings[settings.find("global SettingIndex").expect("the index")..];
        let index = &index[..index.find("\n}\n").expect("its end")];
        let listed = names(index, &["{ group:"]);
        // The groups, without the server form, whose boxes belong to a server.
        let groups = &settings[settings.find("component GroupItem").expect("the groups")..];
        let (before, after) = groups.split_once("component ServerForm").expect("the form");
        let after = &after[after.find("\ncomponent ").expect("after the form")..];
        let mut shown = names(before, &["SettingRow {", "GroupHead {"]);
        shown.extend(names(after, &["SettingRow {", "GroupHead {"]));
        let vis = &vis[vis
            .find("component VisualizerGroup")
            .expect("the visualizer group")..];
        shown.extend(names(vis, &["SettingRow {", "SettingsHeading {"]));
        assert_eq!(listed, shown);
    }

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
        assert_eq!(crossfade_index(30.0), CROSSFADE_SECS.len() - 1);
        assert_eq!(nearest(&BIT_RATES, 300), 1);
        assert_eq!(nearest(&RESUME_MINUTES, 0), 0);
        assert_eq!(nearest(&RESUME_MINUTES, 20), 3);
        assert_eq!(step_gain(1.2, 1), 1.5);
        assert_eq!(step_gain(14.5, 3), 15.0);
        assert_eq!(gain(-1.5), "-1.5 dB");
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

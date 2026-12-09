// SPDX-License-Identifier: GPL-3.0-only
//! The local music library ([`infrasonic_library`]) for the app: the scan of the folders the
//! user chose, and the library in the shapes of the server's songs, albums, artists and
//! folders, so that the same screens show both. The app lists the files (Android document
//! trees or the media store) and opens them ([`LocalFileOpener`]); the library reads them.
//!
//! Ids tell local items apart: `local:` songs, `local-album:`, `local-artist:` and
//! `local-folder:`. The calls of [`Infrasonic`] that take an id answer for local ids from here
//! ([`is_local_item`]). Favorites of local items are kept by the app, not in the files.
//!
//! On a TV, the items of a paired phone's library carry the phone's id
//! ([`infrasonic_core::on_phone`]) and come from the phone's relay ([`LocalLibrary::phone`]).

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use infrasonic_core::phone_item;
use infrasonic_engine::MediaSource;
use infrasonic_engine::source::MAX_STREAM_BYTES;
use infrasonic_library::{
    self as lib, Entry, Index, Library, LocalSong, UNKNOWN_ARTIST_ID, VARIOUS_ARTISTS_ID,
};
use infrasonic_subsonic::Client;
use parking_lot::{Mutex, RwLock};

use crate::app::{Infrasonic, read_json, write_json};

mod edit;
mod musicbrainz;
use crate::types::*;
pub use edit::*;
pub use musicbrainz::*;

/// Ids of local folders start like this; those of albums with `local-album:`, of artists
/// with `local-artist:` (crates/library), of songs with `local:`.
const FOLDER_PREFIX: &str = "local-folder:";
/// The largest cover picture read from a folder.
const MAX_COVER_BYTES: u64 = 16 << 20;

pub(crate) use infrasonic_core::is_local_item;

/// The item of this device's library an id names: one handed back from a TV names the phone
/// (here).
pub(crate) fn own(id: &str) -> &str {
    phone_item(id).map_or(id, |(id, _)| id)
}

/// How the app opens the files it listed.
#[uniffi::export(with_foreign)]
pub trait LocalFileOpener: Send + Sync {
    /// Open `location` (a document or media URI) for reading: a file descriptor the library
    /// takes over and closes, or -1.
    fn open(&self, location: String) -> i32;

    /// The same for reading and writing, for the tag editor.
    fn open_write(&self, location: String) -> i32;
}

/// A file of a library folder, as the app lists it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalEntry {
    /// The library folder: its tree URI, or `media` for all music on the device.
    pub root: String,
    /// Below `root`, with `/` between the folders.
    pub path: String,
    /// How [`LocalFileOpener::open`] opens it.
    pub location: String,
    pub size: u64,
    /// Milliseconds since 1970.
    pub modified: i64,
}

/// What a scan changed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalScan {
    pub added: u32,
    pub updated: u32,
    pub removed: u32,
    pub unchanged: u32,
    /// Files whose tags could not be read; they are in the library with what their path says.
    pub unreadable: Vec<String>,
    /// Songs in the library after the scan.
    pub songs: u32,
}

/// How far the running scan is: files read of those to read. Both 0 while it lists or groups.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, uniffi::Record)]
pub struct LocalScanProgress {
    pub done: u32,
    pub total: u32,
}

/// The library as grouped after the last scan.
#[derive(Debug, Default)]
struct View {
    library: Library,
    /// `local-folder:` id → library folder and path.
    folders: HashMap<String, (String, String)>,
}

impl View {
    fn new(library: Library) -> Self {
        let mut folders = HashMap::new();
        for s in &library.songs {
            let mut dir = s.path.rsplit_once('/').map_or("", |(d, _)| d);
            loop {
                folders
                    .entry(folder_id(&s.root, dir))
                    .or_insert_with(|| (s.root.clone(), dir.to_string()));
                match dir.rsplit_once('/') {
                    Some((parent, _)) => dir = parent,
                    None if !dir.is_empty() => dir = "",
                    None => break,
                }
            }
        }
        Self { library, folders }
    }
}

fn folder_id(root: &str, path: &str) -> String {
    let h = infrasonic_core::cache::server_key(root, path);
    format!("{FOLDER_PREFIX}{h}")
}

/// The library of this app: index, view, favorites, and how files are opened.
pub(crate) struct LocalLibrary {
    dir: PathBuf,
    index: Mutex<Option<Index>>,
    /// Whether the index was opened and the view shows it.
    loaded: AtomicBool,
    view: RwLock<Arc<View>>,
    opener: RwLock<Option<Arc<dyn LocalFileOpener>>>,
    favorites: Mutex<HashSet<String>>,
    /// On a TV: the relays of paired phones for their libraries, by the phones' ids.
    phones: RwLock<HashMap<String, Client>>,
    musicbrainz: RwLock<Arc<musicbrainz::MusicBrainz>>,
    progress: Mutex<LocalScanProgress>,
}

impl std::fmt::Debug for LocalLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalLibrary")
            .field("dir", &self.dir)
            .finish()
    }
}

impl LocalLibrary {
    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        let dir = data_dir.join("library");
        let favorites = read_json(&dir.join("favorites.json")).unwrap_or_default();
        Self {
            dir,
            index: Mutex::new(None),
            loaded: AtomicBool::new(false),
            view: RwLock::new(Arc::new(View::default())),
            opener: RwLock::new(None),
            favorites: Mutex::new(favorites),
            phones: RwLock::new(HashMap::new()),
            musicbrainz: RwLock::new(Arc::default()),
            progress: Mutex::default(),
        }
    }

    fn view(&self) -> Arc<View> {
        self.view.read().clone()
    }

    /// Run `f` on the index, opening it first; the view is grouped again afterwards.
    fn with_index<T>(&self, f: impl FnOnce(&mut Index) -> lib::Result<T>) -> Result<T> {
        let mut guard = self.index.lock();
        if guard.is_none() {
            *guard = Some(Index::open(&self.dir.join("index.redb")).map_err(other)?);
        }
        let index = guard.as_mut().ok_or(FfiError::NotConnected)?;
        let out = f(index).map_err(other)?;
        let library = Library::build(index.songs(), index.sidecars());
        *self.view.write() = Arc::new(View::new(library));
        self.loaded.store(true, Ordering::Release);
        Ok(out)
    }

    fn open_location(&self, location: &str) -> std::io::Result<std::fs::File> {
        let opener = self.opener.read().clone();
        match opener {
            Some(o) => crate::android::file_from_fd(o.open(location.to_string())),
            None => std::fs::File::open(location),
        }
    }

    fn open_location_write(&self, location: &str) -> std::io::Result<std::fs::File> {
        let opener = self.opener.read().clone();
        match opener {
            Some(o) => crate::android::file_from_fd(o.open_write(location.to_string())),
            None => std::fs::File::options()
                .read(true)
                .write(true)
                .open(location),
        }
    }

    fn read_location(&self, location: &str, limit: u64) -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.open_location(location)?
            .take(limit)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn song(&self, s: &LocalSong) -> Song {
        let favorites = self.favorites.lock();
        song(s, &self.view(), &favorites)
    }

    pub(crate) fn open_song(&self, id: &str) -> std::io::Result<std::fs::File> {
        let mut view = self.view();
        // A queue put back at start may play before the app loaded the library; then it is
        // loaded here, or waited for while another call loads it.
        if view.library.song(own(id)).is_none() && !self.loaded.load(Ordering::Acquire) {
            self.with_index(|_| Ok(()))
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            view = self.view();
        }
        let song = view.library.song(own(id)).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "no longer in the library")
        })?;
        self.open_location(&song.location)
    }

    /// The cover of the album `id`: the folder's picture, else one in a song's tags.
    pub(crate) fn cover(&self, id: &str) -> Result<Vec<u8>> {
        let view = self.view();
        let a = view.library.album(id).ok_or_else(|| not_found(id))?;
        if let Some(file) = view.library.cover_file(id) {
            match self.read_location(file, MAX_COVER_BYTES) {
                Ok(bytes) => return Ok(bytes),
                Err(e) => tracing::debug!("cannot read the cover {file}: {e}"),
            }
        }
        for s in a.songs.iter().filter_map(|s| view.library.song(s)).take(3) {
            let Ok(f) = self.open_location(&s.location) else {
                continue;
            };
            if let Ok(Some(p)) = lib::tags::picture(f, &s.path) {
                return Ok(p.data);
            }
        }
        Err(FfiError::Other {
            reason: "no cover".into(),
        })
    }

    /// The lyrics of the song `id`: its `.lrc` file, else its tags.
    pub(crate) fn lyrics(&self, id: &str) -> Result<Option<infrasonic_core::lyrics::Lyrics>> {
        let view = self.view();
        let s = view.library.song(id).ok_or_else(|| not_found(id))?;
        let text = match view.library.lyrics_file(id) {
            Some(file) => self
                .read_location(file, MAX_STREAM_BYTES.min(1 << 20))
                .ok()
                .and_then(|b| lib::tags::clean_lyrics(&b)),
            None => None,
        };
        let text = match text {
            Some(t) => Some(t),
            None => self
                .open_location(&s.location)
                .ok()
                .and_then(|f| lib::tags::lyrics(f, &s.path).ok().flatten()),
        };
        Ok(text.and_then(|t| infrasonic_core::lyrics::Lyrics::from_text(&t)))
    }

    pub(crate) fn set_phone(&self, phone: &str, relay: Client) {
        self.phones.write().insert(phone.to_string(), relay);
    }

    /// The relay of the paired phone `phone`, for the items of its library.
    pub(crate) fn phone(&self, phone: &str) -> Option<Client> {
        self.phones.read().get(phone).cloned()
    }

    /// The relay and item for an item of a paired phone's library.
    pub(crate) fn on_phone(&self, id: &str) -> Option<(Client, String)> {
        let (id, phone) = phone_item(id)?;
        Some((self.phone(phone)?, id.to_string()))
    }

    fn set_favorite(&self, id: &str, on: bool) -> Result<()> {
        let mut favorites = self.favorites.lock();
        if on {
            favorites.insert(id.to_string());
        } else {
            favorites.remove(id);
        }
        write_json(&self.dir.join("favorites.json"), &*favorites)
    }
}

impl infrasonic_core::http::LocalFiles for LocalLibrary {
    fn open(&self, id: &str) -> std::io::Result<Box<dyn MediaSource>> {
        Ok(Box::new(self.open_song(id)?))
    }

    fn phone(&self, phone: &str) -> Option<Client> {
        LocalLibrary::phone(self, phone)
    }
}

fn other(e: impl std::fmt::Display) -> FfiError {
    FfiError::Other {
        reason: e.to_string(),
    }
}

fn song(s: &LocalSong, view: &View, favorites: &HashSet<String>) -> Song {
    let suffix = s.path.rsplit_once('.').map(|(_, e)| e.to_lowercase());
    Song {
        id: s.id.clone(),
        title: s.title.clone(),
        artist: s.artist.clone().unwrap_or_default(),
        album: s.album.clone().unwrap_or_default(),
        album_id: Some(s.album_id.clone()),
        artist_id: s.artist_ids.first().cloned(),
        parent: Some(folder_id(
            &s.root,
            s.path.rsplit_once('/').map_or("", |(d, _)| d),
        )),
        duration: s.duration.map(|d| d.round() as u32),
        track: s.track,
        disc: s.disc,
        year: s.year,
        genre: s.genres.first().cloned(),
        cover_art: view.library.album(&s.album_id).map(|a| a.id.clone()),
        suffix,
        content_type: None,
        transcoded_suffix: None,
        transcoded_content_type: None,
        bit_rate: s.bit_rate,
        size: Some(s.size),
        starred: favorites.contains(&s.id),
        rating: None,
        play_count: None,
        media_type: Some("music".into()),
        track_gain: None,
        album_gain: None,
        track_peak: None,
        album_peak: None,
    }
}

fn album(a: &lib::Album, favorites: &HashSet<String>) -> Album {
    Album {
        id: a.id.clone(),
        name: a.name.clone().unwrap_or_default(),
        artist: a.artist.clone(),
        artist_id: Some(a.artist_id.clone()),
        cover_art: Some(a.id.clone()),
        song_count: Some(a.songs.len() as u32),
        duration: Some(a.duration.round() as u32),
        year: a.year,
        genre: a.genre.clone(),
        starred: favorites.contains(&a.id),
        rating: None,
        play_count: None,
        created: None,
        songs: Vec::new(),
    }
}

fn artist(a: &lib::Artist, view: &View, favorites: &HashSet<String>) -> Artist {
    Artist {
        id: a.id.clone(),
        name: a.name.clone().unwrap_or_default(),
        cover_art: a.albums.first().or(a.appears_on.first()).cloned(),
        album_count: Some(a.albums.len() as u32),
        starred: favorites.contains(&a.id),
        albums: a
            .albums
            .iter()
            .chain(&a.appears_on)
            .filter_map(|id| view.library.album(id))
            .map(|al| album(al, favorites))
            .collect(),
    }
}

fn not_found(id: &str) -> FfiError {
    FfiError::Other {
        reason: format!("{id} is no longer in the library"),
    }
}

/// The letter an artist is listed under: the first of their name without "The", `#` for
/// anything else; unknown and various artists last.
fn letter(a: &lib::Artist) -> String {
    let Some(name) = &a.name else {
        return "…".into();
    };
    lib::text::sort_key(name)
        .chars()
        .next()
        .filter(|c| c.is_alphabetic())
        .map_or("#".into(), |c| c.to_uppercase().collect())
}

#[uniffi::export]
impl Infrasonic {
    /// How the library opens the files the app listed; without one, locations are paths.
    pub fn local_set_opener(&self, opener: Option<Arc<dyn LocalFileOpener>>) {
        *self.local.opener.write() = opener;
    }

    /// Load the library as the last scan left it.
    pub async fn local_load(&self) -> Result<u32> {
        let local = self.local.clone();
        self.blocking(move || local.with_index(|i| Ok(i.len() as u32)))
            .await
    }

    /// Bring the library folders `roots` up to date with `entries`, the complete listing of
    /// their music files, covers and `.lrc` files. Folders not named keep their songs.
    pub async fn local_scan(
        &self,
        roots: Vec<String>,
        entries: Vec<LocalEntry>,
    ) -> Result<LocalScan> {
        let local = self.local.clone();
        self.blocking(move || {
            let entries: Vec<Entry> = entries
                .into_iter()
                .map(|e| Entry {
                    root: e.root,
                    path: e.path,
                    location: e.location,
                    size: e.size,
                    modified: e.modified,
                })
                .collect();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            let opener = local.clone();
            let scanned = local.with_index(|index| {
                *opener.progress.lock() = LocalScanProgress {
                    done: 0,
                    total: index.to_read(&entries) as u32,
                };
                let r = index.scan(&roots, entries, now, |e| {
                    opener.progress.lock().done += 1;
                    opener.open_location(&e.location)
                })?;
                Ok(LocalScan {
                    added: r.added as u32,
                    updated: r.updated as u32,
                    removed: r.removed as u32,
                    unchanged: r.unchanged as u32,
                    unreadable: r.unreadable,
                    songs: index.len() as u32,
                })
            });
            *local.progress.lock() = LocalScanProgress::default();
            scanned
        })
        .await
    }

    /// How far the running scan is, to show while [`local_scan`](Self::local_scan) runs.
    pub fn local_scan_progress(&self) -> LocalScanProgress {
        *self.local.progress.lock()
    }

    /// Forget the songs of a library folder the user removed.
    pub async fn local_forget(&self, root: String) -> Result<()> {
        let local = self.local.clone();
        self.blocking(move || local.with_index(|i| i.remove_root(&root).map(|_| ())))
            .await
    }

    /// All songs in `order`.
    pub async fn local_songs(&self, order: LocalOrder) -> Vec<Song> {
        let view = self.local.view();
        let favorites = self.local.favorites.lock().clone();
        let mut songs: Vec<&LocalSong> = view.library.songs.iter().collect();
        match order {
            LocalOrder::Name => {}
            LocalOrder::Artist => songs.sort_by_cached_key(|s| named_last(s.artist.as_deref())),
            LocalOrder::Album => {
                songs.sort_by_cached_key(|s| (named_last(s.album.as_deref()), s.disc, s.track))
            }
            LocalOrder::Year => songs.sort_by_key(|s| std::cmp::Reverse(s.year)),
            LocalOrder::Added => songs.sort_by_key(|s| std::cmp::Reverse(s.added)),
        }
        songs
            .into_iter()
            .map(|s| song(s, &view, &favorites))
            .collect()
    }

    /// All albums in `order`; by name, the songs without album come last.
    pub async fn local_albums(&self, order: LocalOrder) -> Vec<Album> {
        let view = self.local.view();
        let favorites = self.local.favorites.lock();
        let mut albums: Vec<&lib::Album> = view.library.albums.iter().collect();
        match order {
            LocalOrder::Name | LocalOrder::Album => {}
            // Compilations and unknown artists have no name: after the named ones.
            LocalOrder::Artist => albums.sort_by_cached_key(|a| named_last(a.artist.as_deref())),
            LocalOrder::Year => albums.sort_by_key(|a| std::cmp::Reverse(a.year)),
            LocalOrder::Added => albums.sort_by_key(|a| std::cmp::Reverse(a.added)),
        }
        albums.into_iter().map(|a| album(a, &favorites)).collect()
    }

    /// All artists by their first letter, like [`Infrasonic::artists`]. Their names are
    /// empty for the unknown artist and for various artists ([`local_artist_kind`]).
    pub async fn local_artists(&self) -> Vec<ArtistGroup> {
        let view = self.local.view();
        let favorites = self.local.favorites.lock();
        let mut groups: Vec<ArtistGroup> = Vec::new();
        for a in &view.library.artists {
            let name = letter(a);
            let item = Artist {
                albums: Vec::new(),
                ..artist(a, &view, &favorites)
            };
            match groups.last_mut() {
                Some(g) if g.name == name => g.artists.push(item),
                _ => groups.push(ArtistGroup {
                    name,
                    artists: vec![item],
                }),
            }
        }
        groups
    }

    /// The id of the folder view of a library folder.
    pub fn local_folder_id(&self, root: String) -> String {
        folder_id(&root, "")
    }

    /// Songs, albums and artists whose names contain `query`, ignoring case and accents.
    pub async fn local_search(&self, query: String) -> SearchResult {
        let view = self.local.view();
        let favorites = self.local.favorites.lock().clone();
        let q = lib::text::sort_key(&query);
        let hit = |s: Option<&str>| s.is_some_and(|s| lib::text::sort_key(s).contains(&q));
        const MAX: usize = 50;
        SearchResult {
            artists: view
                .library
                .artists
                .iter()
                .filter(|a| hit(a.name.as_deref()))
                .take(MAX)
                .map(|a| Artist {
                    albums: Vec::new(),
                    ..artist(a, &view, &favorites)
                })
                .collect(),
            albums: view
                .library
                .albums
                .iter()
                .filter(|a| hit(a.name.as_deref()) || hit(a.artist.as_deref()))
                .take(MAX)
                .map(|a| album(a, &favorites))
                .collect(),
            songs: view
                .library
                .songs
                .iter()
                .filter(|s| {
                    hit(Some(&s.title)) || hit(s.artist.as_deref()) || hit(s.album.as_deref())
                })
                .take(MAX)
                .map(|s| song(s, &view, &favorites))
                .collect(),
        }
    }
}

/// How the local library lists its songs and albums. Names in the order of their sort keys,
/// years and additions newest first; names that are missing come last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LocalOrder {
    /// Songs by title, albums by name.
    Name,
    Artist,
    Album,
    Year,
    Added,
}

/// A sort key that puts missing names after the others.
fn named_last(name: Option<&str>) -> (bool, String) {
    name.map_or((true, String::new()), |n| (false, lib::text::sort_key(n)))
}

/// What an artist of the local library is when its name is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LocalArtistKind {
    Named,
    Unknown,
    Various,
}

/// Whether `id` is the unknown artist or various artists, whose names the app gives.
#[uniffi::export]
pub fn local_artist_kind(id: String) -> LocalArtistKind {
    match id.as_str() {
        UNKNOWN_ARTIST_ID => LocalArtistKind::Unknown,
        VARIOUS_ARTISTS_ID => LocalArtistKind::Various,
        _ => LocalArtistKind::Named,
    }
}

/// Whether the library wants a file of this name: music, a cover picture or a `.lrc` file.
#[uniffi::export]
pub fn local_file_wanted(name: String) -> bool {
    lib::is_audio(&name) || lib::is_sidecar(&name)
}

/// Whether an id is one of the local library (song, album, artist or folder).
#[uniffi::export]
pub fn is_local_id(id: String) -> bool {
    is_local_item(&id)
}

/// The calls of [`Infrasonic`] that take ids, for local ids.
impl Infrasonic {
    pub(crate) fn local_album(&self, id: &str) -> Result<Album> {
        let view = self.local.view();
        let a = view.library.album(id).ok_or_else(|| not_found(id))?;
        let favorites = self.local.favorites.lock().clone();
        Ok(Album {
            songs: a
                .songs
                .iter()
                .filter_map(|s| view.library.song(s))
                .map(|s| song(s, &view, &favorites))
                .collect(),
            ..album(a, &favorites)
        })
    }

    pub(crate) fn local_artist(&self, id: &str) -> Result<Artist> {
        let view = self.local.view();
        let a = view.library.artist(id).ok_or_else(|| not_found(id))?;
        let favorites = self.local.favorites.lock();
        Ok(artist(a, &view, &favorites))
    }

    pub(crate) fn local_artist_songs(&self, id: &str) -> Result<Vec<Song>> {
        let view = self.local.view();
        let a = view.library.artist(id).ok_or_else(|| not_found(id))?;
        let favorites = self.local.favorites.lock().clone();
        Ok(a.songs
            .iter()
            .filter_map(|s| view.library.song(s))
            .map(|s| song(s, &view, &favorites))
            .collect())
    }

    pub(crate) fn local_song(&self, id: &str) -> Result<Song> {
        let view = self.local.view();
        let s = view.library.song(id).ok_or_else(|| not_found(id))?;
        Ok(self.local.song(s))
    }

    pub(crate) fn local_folder(&self, id: &str) -> Result<Folder> {
        let view = self.local.view();
        let (root, path) = view.folders.get(id).ok_or_else(|| not_found(id))?;
        let f = view
            .library
            .folder(root, path)
            .ok_or_else(|| not_found(id))?;
        let favorites = self.local.favorites.lock().clone();
        Ok(Folder {
            id: id.to_string(),
            name: f.name.clone(),
            parent: (!path.is_empty())
                .then(|| folder_id(root, path.rsplit_once('/').map_or("", |(p, _)| p))),
            folders: f
                .folders
                .iter()
                .map(|p| FolderEntry {
                    id: folder_id(root, p),
                    name: p.rsplit('/').next().unwrap_or(p).to_string(),
                    cover_art: None,
                })
                .collect(),
            songs: f
                .songs
                .iter()
                .filter_map(|s| view.library.song(s))
                .map(|s| song(s, &view, &favorites))
                .collect(),
        })
    }

    pub(crate) fn local_folder_songs(&self, id: &str) -> Result<Vec<Song>> {
        let view = self.local.view();
        let (root, path) = view.folders.get(id).ok_or_else(|| not_found(id))?;
        let favorites = self.local.favorites.lock().clone();
        Ok(view
            .library
            .songs_under(root, path)
            .iter()
            .filter_map(|s| view.library.song(s))
            .map(|s| song(s, &view, &favorites))
            .collect())
    }

    /// The cover of a local album (its id is the `cover_art` of its songs): the picture in its
    /// folder, else the first picture in the tags of its songs.
    pub(crate) async fn local_cover(&self, id: String, size: Option<u32>) -> Result<Vec<u8>> {
        if let Some((relay, id)) = self.local.on_phone(&id) {
            return self
                .run(async move { Ok(relay.get_cover_art(&id, size).await?) })
                .await;
        }
        let local = self.local.clone();
        self.blocking(move || local.cover(own(&id))).await
    }

    /// Lyrics of a local song: its `.lrc` file, else its tags.
    pub(crate) async fn local_lyrics(&self, id: String) -> Result<Option<Lyrics>> {
        if let Some((relay, id)) = self.local.on_phone(&id) {
            return self
                .run(async move {
                    let list = relay.get_lyrics_by_song_id(&id).await?;
                    Ok(infrasonic_core::lyrics::Lyrics::best(&list).map(Lyrics::from))
                })
                .await;
        }
        let local = self.local.clone();
        self.blocking(move || Ok(local.lyrics(own(&id))?.map(Lyrics::from)))
            .await
    }

    pub(crate) fn local_set_starred(&self, id: &str, starred: bool) -> Result<()> {
        self.local.set_favorite(id, starred)
    }

    /// Run blocking work (files, the index) off the caller's thread.
    async fn blocking<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T> + Send + 'static,
    {
        self.run(async move {
            tokio::task::spawn_blocking(f)
                .await
                .map_err(|e| other(format!("library task failed: {e}")))?
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use infrasonic_core::is_local;

    use super::*;

    fn testdata() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/local")
    }

    fn entries(root: &str) -> Vec<LocalEntry> {
        entries_in(&testdata().join(root), root)
    }

    fn entries_in(dir: &std::path::Path, root: &str) -> Vec<LocalEntry> {
        lib::walk(dir, root)
            .into_iter()
            .map(|e| LocalEntry {
                root: e.root,
                path: e.path,
                location: e.location,
                size: e.size,
                modified: e.modified,
            })
            .collect()
    }

    fn app(dir: &tempfile::TempDir) -> Arc<Infrasonic> {
        let path = |p: &str| dir.path().join(p).to_string_lossy().into_owned();
        Infrasonic::with_null_output(path("data"), path("cache"), 50.0).expect("app")
    }

    /// Wait for a future of the app, as Kotlin does.
    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context, Poll, Wake, Waker};
        struct ThreadWaker(std::thread::Thread);
        impl Wake for ThreadWaker {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
        let mut cx = Context::from_waker(&waker);
        let mut f = std::pin::pin!(f);
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            std::thread::park_timeout(std::time::Duration::from_millis(50));
        }
    }

    /// Opens files by path, as the app opens its documents, and notes how far the scan is.
    #[cfg(unix)]
    #[derive(Default)]
    struct Watching {
        app: Mutex<std::sync::Weak<Infrasonic>>,
        seen: Mutex<Vec<LocalScanProgress>>,
    }

    #[cfg(unix)]
    impl LocalFileOpener for Watching {
        fn open(&self, location: String) -> i32 {
            use std::os::fd::IntoRawFd as _;
            if let Some(app) = self.app.lock().upgrade() {
                self.seen.lock().push(app.local_scan_progress());
            }
            std::fs::File::open(location).map_or(-1, |f| f.into_raw_fd())
        }

        fn open_write(&self, _: String) -> i32 {
            -1
        }
    }

    #[cfg(unix)]
    #[test]
    fn tells_how_far_the_scan_is() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        let opener = Arc::new(Watching::default());
        *opener.app.lock() = Arc::downgrade(&app);
        app.local_set_opener(Some(opener.clone()));
        block(app.local_scan(vec!["Collection".into()], entries("Collection"))).unwrap();
        let seen: Vec<_> = opener
            .seen
            .lock()
            .iter()
            .map(|p| (p.done, p.total))
            .collect();
        assert_eq!(seen, (1..=13).map(|n| (n, 13)).collect::<Vec<_>>());
        assert_eq!(app.local_scan_progress(), LocalScanProgress::default());

        // Nothing changed: nothing to read.
        opener.seen.lock().clear();
        block(app.local_scan(vec!["Collection".into()], entries("Collection"))).unwrap();
        assert!(opener.seen.lock().is_empty());
    }

    #[test]
    fn scans_and_shows_the_library_like_a_server() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        let scan = block(app.local_scan(vec!["Collection".into()], entries("Collection"))).unwrap();
        assert_eq!((scan.added, scan.songs, scan.unreadable.len()), (13, 13, 1));

        let albums = block(app.local_albums(LocalOrder::Name));
        let waves = albums.iter().find(|a| a.name == "Waves").unwrap();
        assert_eq!(waves.artist.as_deref(), Some("Ada Sine"));
        let waves = block(app.album(waves.id.clone())).unwrap();
        assert_eq!(waves.songs.len(), 3);
        assert!(
            waves
                .songs
                .iter()
                .all(|s| is_local(&s.id) && s.cover_art == Some(waves.id.clone()))
        );
        let cover = block(app.cover_art(waves.id.clone(), None)).unwrap();
        assert_eq!(&cover[..2], [0xFF, 0xD8], "the JPEG beside the album");

        let hits = albums
            .iter()
            .find(|a| a.name == "Sine Hits" && a.artist.is_none())
            .unwrap();
        assert_eq!(
            local_artist_kind(hits.artist_id.clone().unwrap()),
            LocalArtistKind::Various
        );

        let groups = block(app.local_artists());
        let ada = groups
            .iter()
            .flat_map(|g| &g.artists)
            .find(|a| a.name == "Ada Sine")
            .unwrap();
        assert_eq!(groups[0].name, "A");
        let ada = block(app.artist(ada.id.clone())).unwrap();
        assert!(ada.albums.iter().any(|a| a.name == "Waves"));
        assert!(
            ada.albums.iter().any(|a| a.name == "Sine Hits"),
            "appears on the compilation"
        );
        let songs = block(app.artist_songs(ada.id.clone())).unwrap();
        assert!(songs.iter().any(|s| s.title == "Hit One"));

        let root = block(app.folder(Some(app.local_folder_id("Collection".into())))).unwrap();
        assert_eq!(root.parent, None);
        let various = root.folders.iter().find(|f| f.name == "Various").unwrap();
        let various = block(app.folder(Some(various.id.clone()))).unwrap();
        assert_eq!(various.parent.as_deref(), Some(root.id.as_str()));
        let under = block(app.folder_songs(various.id.clone())).unwrap();
        assert_eq!(under.len(), 3);

        let found = block(app.local_search("motor".into()));
        assert_eq!(found.songs.len(), 1, "Motörtone without the umlaut");
    }

    #[test]
    fn lists_in_the_order_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        block(app.local_scan(vec!["Collection".into()], entries("Collection"))).unwrap();
        let years: Vec<_> = block(app.local_albums(LocalOrder::Year))
            .iter()
            .map(|a| a.year)
            .collect();
        assert!(years.windows(2).all(|w| w[0] >= w[1]), "{years:?}");
        let artists: Vec<_> = block(app.local_albums(LocalOrder::Artist))
            .into_iter()
            .map(|a| a.artist)
            .collect();
        let named = artists.iter().take_while(|a| a.is_some()).count();
        assert!(named > 0 && artists[named..].iter().all(Option::is_none));
        let songs = block(app.local_songs(LocalOrder::Album));
        let waves: Vec<_> = songs
            .iter()
            .filter(|s| s.album == "Waves")
            .map(|s| (s.disc, s.track))
            .collect();
        assert!(waves.windows(2).all(|w| w[0] <= w[1]), "{waves:?}");
    }

    /// A copy of a folder of the test music, for tests that change it.
    fn copy_of(root: &str, to: &std::path::Path) -> std::path::PathBuf {
        fn copy(from: &std::path::Path, to: &std::path::Path) {
            std::fs::create_dir_all(to).unwrap();
            for e in std::fs::read_dir(from).unwrap().flatten() {
                let target = to.join(e.file_name());
                if e.path().is_dir() {
                    copy(&e.path(), &target);
                } else {
                    std::fs::copy(e.path(), target).unwrap();
                }
            }
        }
        let dir = to.join(root);
        copy(&testdata().join(root), &dir);
        dir
    }

    #[test]
    fn edits_tags_and_undoes_the_edit() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        let music = copy_of("Collection", dir.path());
        block(app.local_scan(vec!["Collection".into()], entries_in(&music, "Collection"))).unwrap();
        let waves = block(app.local_albums(LocalOrder::Name))
            .into_iter()
            .find(|a| a.name == "Waves")
            .unwrap();
        let ids: Vec<String> = block(app.album(waves.id.clone()))
            .unwrap()
            .songs
            .into_iter()
            .map(|s| s.id)
            .collect();
        let before = block(app.local_tags(ids.clone())).unwrap();
        assert_eq!(before.len(), 3);

        let changes = ids
            .iter()
            .map(|id| LocalTagChange {
                id: id.clone(),
                edit: LocalTagEdit {
                    album: Some("Wellen".into()),
                    genre: Some("Ambient".into()),
                    ..LocalTagEdit::default()
                },
            })
            .collect();
        let report = block(app.local_write_tags(changes)).unwrap();
        assert_eq!((report.written, report.failed.len()), (3, 0));
        let albums = block(app.local_albums(LocalOrder::Name));
        assert!(
            albums.iter().any(|a| a.name == "Wellen"),
            "the library shows it at once"
        );
        assert!(!albums.iter().any(|a| a.name == "Waves"));
        let after = block(app.local_tags(ids.clone())).unwrap();
        assert!(after.iter().all(|t| t.album.as_deref() == Some("Wellen")));
        // A scan finds the written files changed and reads them again, to the same result.
        block(app.local_scan(vec!["Collection".into()], entries_in(&music, "Collection"))).unwrap();
        assert!(
            block(app.local_albums(LocalOrder::Name))
                .iter()
                .any(|a| a.name == "Wellen")
        );

        assert!(app.local_can_undo());
        let report = block(app.local_undo()).unwrap();
        assert_eq!(report.written, 3);
        assert!(!app.local_can_undo());
        assert_eq!(block(app.local_tags(ids)).unwrap(), before);
    }

    #[test]
    fn fills_in_tags_from_the_view_and_the_names() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        let music = copy_of("Loose", dir.path());
        block(app.local_scan(vec!["Loose".into()], entries_in(&music, "Loose"))).unwrap();
        let songs = block(app.local_songs(LocalOrder::Name));
        let morning = songs.iter().find(|s| s.title == "Morning Tone").unwrap();
        let filled = app.local_filled_in(vec![morning.id.clone()]);
        assert_eq!(filled.len(), 1);
        assert_eq!(filled[0].edit.title.as_deref(), Some("Morning Tone"));
        assert_eq!(filled[0].edit.artist.as_deref(), Some("Ada Sine"));
        block(app.local_write_tags(filled)).unwrap();
        assert!(
            app.local_filled_in(vec![morning.id.clone()])
                .iter()
                .all(|c| c.edit.title.is_none())
        );
        let tags = block(app.local_tags(vec![morning.id.clone()])).unwrap();
        assert_eq!(tags[0].title.as_deref(), Some("Morning Tone"));

        let pattern = app.local_name_pattern(vec![morning.id.clone()]);
        assert_eq!(pattern, "%artist% - %title%");
        let named = app.local_from_names(pattern, vec![morning.id.clone()]);
        assert_eq!(named[0].edit.artist.as_deref(), Some("Ada Sine"));
    }

    #[test]
    fn reports_songs_it_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        let music = copy_of("Loose", dir.path());
        block(app.local_scan(vec!["Loose".into()], entries_in(&music, "Loose"))).unwrap();
        let id = block(app.local_songs(LocalOrder::Name))[0].id.clone();
        let bad = LocalTagChange {
            id: id.clone(),
            edit: LocalTagEdit {
                cover: Some(b"not a picture".to_vec()),
                ..LocalTagEdit::default()
            },
        };
        let gone = LocalTagChange {
            id: "local:0".into(),
            edit: LocalTagEdit {
                title: Some("x".into()),
                ..LocalTagEdit::default()
            },
        };
        let report = block(app.local_write_tags(vec![bad, gone])).unwrap();
        assert_eq!(report.written, 0);
        assert_eq!(report.failed.len(), 2);
        assert!(!report.failed[0].name.is_empty());
    }

    #[test]
    fn wants_music_covers_and_lyrics() {
        for name in [
            "01 - Loud.mp3",
            "x.FLAC",
            "cover.jpg",
            "Folder.PNG",
            "song.lrc",
        ] {
            assert!(local_file_wanted(name.into()), "{name}");
        }
        for name in ["photo.jpg", "notes.txt", "noext"] {
            assert!(!local_file_wanted(name.into()), "{name}");
        }
    }

    #[test]
    fn reads_lyrics_and_keeps_favorites() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        block(app.local_scan(vec!["Collection".into()], entries("Collection"))).unwrap();
        let songs = block(app.local_songs(LocalOrder::Name));
        let loud = songs.iter().find(|s| s.title == "Loud").unwrap();
        let lyrics = block(app.lyrics(loud.clone())).unwrap().unwrap();
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines[1].text, "Loud, line two");
        let flag = songs.iter().find(|s| s.title == "Flag Two").unwrap();
        let lyrics = block(app.lyrics(flag.clone())).unwrap().unwrap();
        assert_eq!(lyrics.lines[0].text, "Flag two, line one");

        block(app.set_starred(ItemKind::Song, loud.id.clone(), true)).unwrap();
        assert!(block(app.song(loud.id.clone())).unwrap().starred);
        drop(app);
        let app = self::app(&dir);
        block(app.local_load()).unwrap();
        assert!(
            block(app.song(loud.id.clone())).unwrap().starred,
            "kept on disk"
        );
        assert_eq!(
            block(app.local_songs(LocalOrder::Name)).len(),
            13,
            "the index too"
        );

        block(app.local_forget("Collection".into())).unwrap();
        assert!(block(app.local_songs(LocalOrder::Name)).is_empty());
    }

    #[test]
    fn plays_local_songs_without_a_server() {
        let dir = tempfile::tempdir().unwrap();
        // In real time: at the other tests' 50 times, the three one-second songs are over in
        // 60 ms, which a slow runner can sleep through.
        let path = |p: &str| dir.path().join(p).to_string_lossy().into_owned();
        let app = Infrasonic::with_null_output(path("data"), path("cache"), 1.0).expect("app");
        block(app.local_scan(vec!["Loose".into()], entries("Loose"))).unwrap();
        app.connect_local().unwrap();
        assert!(app.is_local_only());
        let songs = block(app.local_songs(LocalOrder::Name));
        app.play(songs.clone(), 0).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let state = app.state().unwrap();
            if state.position > 0.2 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "does not play: {state:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(matches!(
            block(app.playlists()),
            Err(FfiError::NotConnected)
        ));
    }

    /// The app puts the saved queue back before it loads the library, and may open several
    /// songs while it loads.
    #[cfg(unix)]
    #[test]
    fn plays_before_the_library_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data/library/index.redb");
        let mut index = Index::open(&path).unwrap();
        let entries = lib::walk(&testdata().join("Loose"), "Loose");
        index
            .scan(&["Loose".into()], entries, 0, |e| {
                std::fs::File::open(&e.location)
            })
            .unwrap();
        let ids: Vec<String> = index.songs().map(|s| s.id.clone()).collect();
        drop(index);

        let app = app(&dir);
        let opened = std::thread::scope(|s| {
            let open = || ids.iter().all(|id| app.local.open_song(id).is_ok());
            let threads: Vec<_> = (0..4).map(|_| s.spawn(open)).collect();
            threads.into_iter().all(|t| t.join().unwrap())
        });
        assert!(
            opened,
            "a song could not be opened while the library loaded"
        );
    }

    #[test]
    fn looks_albums_up_on_musicbrainz() {
        use wiremock::matchers::{header, method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        const ID: &str = "1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21";
        let rt = tokio::runtime::Runtime::new().unwrap();
        let server = rt.block_on(MockServer::start());
        let search =
            std::fs::read(testdata().join("../../crates/library/tests/musicbrainz/search.json"))
                .unwrap();
        let release = r#"{"id":"1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21","title":"Waves","date":"2021-05-07",
            "artist-credit":[{"name":"Ada Sine","artist":{"id":"a"}}],
            "media":[{"position":1,"tracks":[{"position":1,"title":"First Wave"}]},
                     {"position":2,"tracks":[{"position":1,"title":"Second Wave"},{"position":2,"title":"Third Wave (Remix)"}]}]}"#;
        let ok = |body: Vec<u8>| ResponseTemplate::new(200).set_body_raw(body, "application/json");
        rt.block_on(async {
            Mock::given(method("GET"))
                .and(path("/ws/2/release"))
                .and(query_param(
                    "query",
                    r#"release:"Waves" AND artist:"Ada Sine""#,
                ))
                .and(header("user-agent", lib::musicbrainz::USER_AGENT))
                .respond_with(ok(search))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path(format!("/ws/2/release/{ID}")))
                .respond_with(ok(release.as_bytes().to_vec()))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path(format!("/covers/release/{ID}/front-500")))
                .respond_with(
                    ResponseTemplate::new(200).set_body_raw(vec![0xFF, 0xD8, 0xFF], "image/jpeg"),
                )
                .mount(&server)
                .await;
        });
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        *app.local.musicbrainz.write() = Arc::new(musicbrainz::MusicBrainz::at(
            format!("{}/ws/2/", server.uri()),
            format!("{}/covers/", server.uri()),
        ));
        let music = copy_of("Collection", dir.path());
        block(app.local_scan(vec!["Collection".into()], entries_in(&music, "Collection"))).unwrap();
        let waves = block(app.local_albums(LocalOrder::Name))
            .into_iter()
            .find(|a| a.name == "Waves")
            .unwrap();
        let ids: Vec<String> = block(app.album(waves.id))
            .unwrap()
            .songs
            .into_iter()
            .map(|s| s.id)
            .collect();

        let started = std::time::Instant::now();
        let found = block(app.musicbrainz_search("Ada Sine".into(), "Waves".into())).unwrap();
        assert_eq!(found[0].id, ID);
        let tags = block(app.musicbrainz_tags(ID.into(), ids.clone())).unwrap();
        assert!(
            started.elapsed() >= std::time::Duration::from_secs(1),
            "one request a second"
        );
        assert!(tags.unmatched.is_empty(), "{tags:?}");
        let titles: Vec<_> = tags
            .changes
            .iter()
            .map(|c| c.edit.title.clone().unwrap())
            .collect();
        assert_eq!(titles, ["First Wave", "Second Wave", "Third Wave (Remix)"]);
        let third = &tags.changes[2].edit;
        assert_eq!(
            (third.disc, third.track, third.year),
            (Some(2), Some(2), Some(2021))
        );
        let cover = block(app.musicbrainz_cover(ID.into())).unwrap();
        assert_eq!(cover.as_deref(), Some(&[0xFF, 0xD8, 0xFF][..]));
        assert_eq!(block(app.musicbrainz_cover("other".into())).unwrap(), None);
        // Written like any change in the editor.
        let report = block(app.local_write_tags(tags.changes)).unwrap();
        assert_eq!(report.written, 3, "{report:?}");
        let written = block(app.local_tags(ids)).unwrap();
        assert_eq!(written[2].title.as_deref(), Some("Third Wave (Remix)"));
        assert_eq!(written[2].album_artist.as_deref(), Some("Ada Sine"));
    }
}

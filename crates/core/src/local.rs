// SPDX-License-Identifier: GPL-3.0-only
//! The local music library ([`infrasonic_library`]) for every player: the scan of the folders
//! the user chose, and the library in the shapes of a server's songs, albums, artists and
//! folders ([`infrasonic_subsonic`]), so that the same screens show both. The player lists the
//! files ([`LocalLibrary::scan`]; [`LocalLibrary::scan_folders`] for plain folders) and may open
//! them itself ([`Opener`], Android's documents); the library reads them.
//!
//! Ids tell local items apart: `local:` songs, `local-album:`, `local-artist:` and
//! `local-folder:` ([`crate::is_local_item`]). Favorites of local items are kept here, not in
//! the files.
//!
//! On a TV, the items of a paired phone's library carry the phone's id ([`crate::on_phone`])
//! and come from the phone's relay ([`LocalLibrary::phone`]).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use infrasonic_engine::MediaSource;
use infrasonic_engine::source::MAX_STREAM_BYTES;
use infrasonic_library::{
    self as lib, Entry, Index, Library, LocalSong, ScanReport, UNKNOWN_ARTIST_ID,
    VARIOUS_ARTISTS_ID,
};
use infrasonic_subsonic::{self as ss, Client};
use parking_lot::{Mutex, RwLock};

use crate::lyrics::Lyrics;
use crate::phone_item;

pub mod edit;
pub mod musicbrainz;

/// Ids of local folders start like this; those of albums with `local-album:`, of artists
/// with `local-artist:` (crates/library), of songs with `local:`.
const FOLDER_PREFIX: &str = "local-folder:";
/// The largest cover picture read from a folder.
const MAX_COVER_BYTES: u64 = 16 << 20;
/// The most artists, albums and songs a search finds of each.
const MAX_HITS: usize = 50;
/// The most songs opened from outside the library that are kept; the oldest go first.
const MAX_OPENED: usize = 10_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Library(#[from] lib::Error),
    #[error("{0} is no longer in the library")]
    NotFound(String),
    #[error("no cover")]
    NoCover,
    #[error("{0} is not music")]
    NotMusic(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The item of this device's library an id names: one handed back from a TV names the phone
/// (here).
pub fn own(id: &str) -> &str {
    phone_item(id).map_or(id, |(id, _)| id)
}

/// Opens the files the player listed, where their locations are not paths (Android's documents
/// and media store).
pub trait Opener: Send + Sync {
    /// Open `location` for reading, or for reading and writing (the tag editor).
    fn open(&self, location: &str, write: bool) -> std::io::Result<File>;
}

/// How the library lists its songs and albums. Names in the order of their sort keys, years
/// and additions newest first; names that are missing come last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Songs by title, albums by name.
    Name,
    Artist,
    Album,
    Year,
    Added,
}

/// What an artist of the library is when its name is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistKind {
    Named,
    Unknown,
    Various,
}

/// Whether `id` is the unknown artist or various artists, whose names the player gives.
pub fn artist_kind(id: &str) -> ArtistKind {
    match id {
        UNKNOWN_ARTIST_ID => ArtistKind::Unknown,
        VARIOUS_ARTISTS_ID => ArtistKind::Various,
        _ => ArtistKind::Named,
    }
}

/// Whether the library wants a file of this name: music, a cover picture or a `.lrc` file.
pub fn wanted(name: &str) -> bool {
    lib::is_audio(name) || lib::is_sidecar(name)
}

/// The id of the folder view of a library folder.
pub fn root_folder_id(root: &str) -> String {
    folder_id(root, "")
}

fn folder_id(root: &str, path: &str) -> String {
    let h = crate::cache::server_key(root, path);
    format!("{FOLDER_PREFIX}{h}")
}

/// How far the running scan is: files read of those to read. Both 0 while it lists or groups.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub done: usize,
    pub total: usize,
}

/// A file of the library whose tags could not be read (LOC-unreadable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// Where it is: a path, or a document URI on Android.
    pub location: String,
    /// Where it is below its library folder, with `/` between the folders.
    pub path: String,
    /// What went wrong.
    pub reason: String,
}

/// The library as grouped after the last scan or change.
#[derive(Debug, Default)]
pub struct View {
    pub library: Library,
    /// The files whose tags could not be read, by where they are.
    pub unreadable: Vec<Unreadable>,
    /// `local-folder:` id → library folder and path.
    folders: HashMap<String, (String, String)>,
}

impl View {
    fn new(library: Library, unreadable: Vec<Unreadable>) -> Self {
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
        Self {
            library,
            unreadable,
            folders,
        }
    }

    fn song(&self, s: &LocalSong, favorites: &HashSet<String>) -> ss::Child {
        ss::Child {
            id: s.id.clone(),
            parent: Some(folder_id(
                &s.root,
                s.path.rsplit_once('/').map_or("", |(d, _)| d),
            )),
            title: s.title.clone(),
            album: s.album.clone(),
            artist: s.artist.clone(),
            track: s.track,
            year: s.year,
            genre: s.genres.first().cloned(),
            cover_art: self.library.album(&s.album_id).map(|a| a.id.clone()),
            size: Some(s.size),
            suffix: s.path.rsplit_once('.').map(|(_, e)| e.to_lowercase()),
            duration: s.duration.map(|d| d.round() as u32),
            bit_rate: s.bit_rate,
            disc_number: s.disc,
            starred: starred(favorites, &s.id),
            album_id: Some(s.album_id.clone()),
            artist_id: s.artist_ids.first().cloned(),
            media_type: Some("music".into()),
            ..ss::Child::default()
        }
    }

    fn songs<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a String>,
        favorites: &HashSet<String>,
    ) -> Vec<ss::Child> {
        ids.into_iter()
            .filter_map(|id| self.library.song(id))
            .map(|s| self.song(s, favorites))
            .collect()
    }

    /// An artist with its albums, those it appears on included.
    fn artist(&self, a: &lib::Artist, favorites: &HashSet<String>) -> ss::Artist {
        ss::Artist {
            album: a
                .albums
                .iter()
                .chain(&a.appears_on)
                .filter_map(|id| self.library.album(id))
                .map(|al| album(al, favorites))
                .collect(),
            ..artist(a, favorites)
        }
    }
}

fn starred(favorites: &HashSet<String>, id: &str) -> Option<String> {
    favorites.contains(id).then(|| "1".into())
}

fn album(a: &lib::Album, favorites: &HashSet<String>) -> ss::Album {
    ss::Album {
        id: a.id.clone(),
        name: a.name.clone().unwrap_or_default(),
        artist: a.artist.clone(),
        artist_id: Some(a.artist_id.clone()),
        cover_art: Some(a.id.clone()),
        song_count: Some(a.songs.len() as u32),
        duration: Some(a.duration.round() as u32),
        starred: starred(favorites, &a.id),
        year: a.year,
        genre: a.genre.clone(),
        ..ss::Album::default()
    }
}

/// An artist without its albums, for lists.
fn artist(a: &lib::Artist, favorites: &HashSet<String>) -> ss::Artist {
    ss::Artist {
        id: a.id.clone(),
        name: a.name.clone().unwrap_or_default(),
        cover_art: a.albums.first().or(a.appears_on.first()).cloned(),
        album_count: Some(a.albums.len() as u32),
        starred: starred(favorites, &a.id),
        album: Vec::new(),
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

/// A sort key that puts missing names after the others.
fn named_last(name: Option<&str>) -> (bool, String) {
    name.map_or((true, String::new()), |n| (false, lib::text::sort_key(n)))
}

/// The library of a player: its index, the view of it, the favorites, and how files are opened.
/// Everything here may read files or the index: players call it off their interface's thread.
pub struct LocalLibrary {
    dir: PathBuf,
    index: Mutex<Option<Index>>,
    /// Whether the index was opened and the view shows it.
    loaded: AtomicBool,
    view: RwLock<Arc<View>>,
    opener: RwLock<Option<Arc<dyn Opener>>>,
    favorites: Mutex<HashSet<String>>,
    /// On a TV: the relays of paired phones for their libraries, by the phones' ids.
    phones: RwLock<HashMap<String, Client>>,
    progress: Mutex<ScanProgress>,
    /// The songs opened from outside the library folders ([`LocalLibrary::open_files`]) and the covers and
    /// `.lrc` files beside them, kept while the player runs.
    opened: Mutex<(Vec<lib::Song>, Vec<Entry>)>,
    /// Those songs, grouped as a library of their own.
    opened_view: RwLock<Arc<View>>,
}

impl std::fmt::Debug for LocalLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalLibrary")
            .field("dir", &self.dir)
            .finish()
    }
}

impl LocalLibrary {
    /// The library kept in `dir`. Nothing is read before [`load`](Self::load) or a scan.
    pub fn new(dir: PathBuf) -> Self {
        let favorites = std::fs::read(dir.join("favorites.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            dir,
            index: Mutex::new(None),
            loaded: AtomicBool::new(false),
            view: RwLock::new(Arc::default()),
            opener: RwLock::new(None),
            favorites: Mutex::new(favorites),
            phones: RwLock::new(HashMap::new()),
            progress: Mutex::default(),
            opened: Mutex::default(),
            opened_view: RwLock::new(Arc::default()),
        }
    }

    /// Where the library keeps its index, favorites and what the tag editor needs.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// How the library opens the files listed; without one, locations are paths.
    pub fn set_opener(&self, opener: Option<Arc<dyn Opener>>) {
        *self.opener.write() = opener;
    }

    /// The library as it is now.
    pub fn view(&self) -> Arc<View> {
        self.view.read().clone()
    }

    /// The view with the item `has` looks for: the library's, else that of the songs opened from outside it.
    fn holding(&self, has: impl Fn(&Library) -> bool) -> Arc<View> {
        let view = self.view();
        if has(&view.library) {
            return view;
        }
        let opened = self.opened_view.read().clone();
        if has(&opened.library) { opened } else { view }
    }

    /// Run `f` on the index, opening it first; the view is grouped again afterwards.
    pub fn update<T>(&self, f: impl FnOnce(&mut Index) -> lib::Result<T>) -> Result<T> {
        let mut guard = self.index.lock();
        let index = match guard.take() {
            Some(index) => guard.insert(index),
            None => guard.insert(Index::open(&self.dir.join("index.redb"))?),
        };
        let out = f(index)?;
        let library = Library::build(index.songs(), index.sidecars());
        let unreadable = index
            .unreadable()
            .into_iter()
            .map(|s| Unreadable {
                location: s.entry.location.clone(),
                path: s.entry.path.clone(),
                reason: s.unreadable.clone().unwrap_or_default(),
            })
            .collect();
        *self.view.write() = Arc::new(View::new(library, unreadable));
        self.loaded.store(true, Ordering::Release);
        Ok(out)
    }

    /// Load the library as the last scan left it; the number of songs.
    pub fn load(&self) -> Result<usize> {
        self.update(|i| Ok(i.len()))
    }

    /// Bring the library folders `roots` up to date with `entries`, the complete listing of
    /// their music files, covers and `.lrc` files. Folders not named keep their songs.
    pub fn scan(&self, roots: &[String], entries: Vec<Entry>) -> Result<ScanReport> {
        let now = now_millis();
        let scanned = self.update(|index| {
            *self.progress.lock() = ScanProgress {
                done: 0,
                total: index.to_read(&entries),
            };
            index.scan(roots, entries, now, |e| {
                self.progress.lock().done += 1;
                self.open(&e.location)
            })
        });
        *self.progress.lock() = ScanProgress::default();
        scanned
    }

    /// Scan the folders `dirs` of the file system, each a library folder named by its path,
    /// without what is in the folders `excluded`. A file in two of them (a folder and one
    /// inside it) belongs to the outer one. A folder that cannot be read keeps its songs until
    /// it can again or is forgotten.
    pub fn scan_folders(&self, dirs: &[PathBuf], excluded: &[PathBuf]) -> Result<ScanReport> {
        let mut dirs: Vec<&PathBuf> = dirs
            .iter()
            .filter(|d| std::fs::read_dir(d).is_ok())
            .collect();
        dirs.sort_by_key(|d| d.components().count());
        let mut seen = HashSet::new();
        let mut roots = Vec::new();
        let mut entries = Vec::new();
        for dir in dirs {
            let root = dir.to_string_lossy().into_owned();
            entries.extend(lib::walk(dir, &root).into_iter().filter(|e| {
                let path = Path::new(&e.location);
                !excluded.iter().any(|x| path.starts_with(x)) && seen.insert(e.location.clone())
            }));
            roots.push(root);
        }
        self.scan(&roots, entries)
    }

    /// How far the running scan is.
    pub fn progress(&self) -> ScanProgress {
        *self.progress.lock()
    }

    /// Forget the songs of a library folder the user removed.
    pub fn forget(&self, root: &str) -> Result<()> {
        self.update(|i| i.remove_root(root).map(|_| ()))
    }

    /// The number of songs.
    pub fn len(&self) -> usize {
        self.view().library.songs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Open `location` as listed, for reading.
    pub fn open(&self, location: &str) -> std::io::Result<File> {
        match self.opener.read().clone() {
            Some(o) => o.open(location, false),
            None => File::open(location),
        }
    }

    /// Open `location` as listed, for reading and writing.
    pub fn open_write(&self, location: &str) -> std::io::Result<File> {
        match self.opener.read().clone() {
            Some(o) => o.open(location, true),
            None => File::options().read(true).write(true).open(location),
        }
    }

    fn read(&self, location: &str, limit: u64) -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.open(location)?.take(limit).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Open the song `id` to play it.
    pub fn open_song(&self, id: &str) -> std::io::Result<File> {
        let mut view = self.view();
        // A queue put back at start may play before the player loaded the library; then it is
        // loaded here, or waited for while another call loads it.
        if view.library.song(own(id)).is_none() && !self.loaded.load(Ordering::Acquire) {
            self.load().map_err(std::io::Error::other)?;
            view = self.view();
        }
        if view.library.song(own(id)).is_none() {
            view = self.holding(|l| l.song(own(id)).is_some());
        }
        let song = view.library.song(own(id)).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "no longer in the library")
        })?;
        self.open(&song.location)
    }

    /// The songs of the files `paths` that the system opens with the player ("open with"): those in the library
    /// as they are there, the others read on their own, with the covers and `.lrc` files beside them, and kept
    /// while the player runs. Files that are not music or cannot be read are left out.
    pub fn open_files(&self, paths: &[PathBuf]) -> Vec<ss::Child> {
        let view = self.view();
        // Compared as paths, component by component: `a\b/c` is `a\b\c` on Windows.
        let known: HashMap<&Path, &str> = view
            .library
            .songs
            .iter()
            .map(|s| (Path::new(&s.location), s.id.as_str()))
            .collect();
        let now = now_millis();
        let mut ids = Vec::new();
        let mut read = Vec::new();
        for path in paths {
            if let Some(id) = known.get(path.as_path()) {
                ids.push((*id).to_string());
                continue;
            }
            match read_opened(path, now) {
                Ok(song) => {
                    ids.push(song.id.clone());
                    read.push(song);
                }
                Err(e) => tracing::info!("cannot open {}: {e}", path.display()),
            }
        }
        if !read.is_empty() {
            let mut opened = self.opened.lock();
            let (songs, sidecars) = &mut *opened;
            let new: HashSet<&str> = read.iter().map(|s| s.id.as_str()).collect();
            songs.retain(|s| !new.contains(s.id.as_str()));
            songs.extend(read);
            let excess = songs.len().saturating_sub(MAX_OPENED);
            songs.drain(..excess);
            let folders: HashSet<&str> = songs.iter().map(|s| s.entry.root.as_str()).collect();
            let listed: HashSet<String> = sidecars.iter().map(|e| e.root.clone()).collect();
            sidecars.retain(|e| folders.contains(e.root.as_str()));
            for folder in folders.iter().filter(|f| !listed.contains(**f)) {
                sidecars.extend(sidecars_in(Path::new(folder)));
            }
            let library = Library::build(songs.iter(), sidecars.iter());
            *self.opened_view.write() = Arc::new(View::new(library, Vec::new()));
        }
        let favorites = self.favorites.lock();
        ids.iter()
            .filter_map(|id| {
                let view = self.holding(|l| l.song(id).is_some());
                view.library.song(id).map(|s| view.song(s, &favorites))
            })
            .collect()
    }

    /// All songs in `order`.
    pub fn songs(&self, order: Order) -> Vec<ss::Child> {
        let view = self.view();
        let mut songs: Vec<&LocalSong> = view.library.songs.iter().collect();
        match order {
            Order::Name => {}
            Order::Artist => songs.sort_by_cached_key(|s| named_last(s.artist.as_deref())),
            Order::Album => {
                songs.sort_by_cached_key(|s| (named_last(s.album.as_deref()), s.disc, s.track))
            }
            Order::Year => songs.sort_by_key(|s| std::cmp::Reverse(s.year)),
            Order::Added => songs.sort_by_key(|s| std::cmp::Reverse(s.added)),
        }
        let favorites = self.favorites.lock();
        songs
            .into_iter()
            .map(|s| view.song(s, &favorites))
            .collect()
    }

    /// All albums in `order`, without their songs; by name, the songs without album come last.
    pub fn albums(&self, order: Order) -> Vec<ss::Album> {
        let view = self.view();
        let mut albums: Vec<&lib::Album> = view.library.albums.iter().collect();
        match order {
            Order::Name | Order::Album => {}
            // Compilations and unknown artists have no name: after the named ones.
            Order::Artist => albums.sort_by_cached_key(|a| named_last(a.artist.as_deref())),
            Order::Year => albums.sort_by_key(|a| std::cmp::Reverse(a.year)),
            Order::Added => albums.sort_by_key(|a| std::cmp::Reverse(a.added)),
        }
        let favorites = self.favorites.lock();
        albums.into_iter().map(|a| album(a, &favorites)).collect()
    }

    /// All artists by their first letter, like a server's. Their names are empty for the
    /// unknown artist and for various artists ([`artist_kind`]).
    pub fn artists(&self) -> Vec<ss::ArtistIndex> {
        let view = self.view();
        let favorites = self.favorites.lock();
        let mut groups: Vec<ss::ArtistIndex> = Vec::new();
        for a in &view.library.artists {
            let name = letter(a);
            let item = artist(a, &favorites);
            match groups.last_mut() {
                Some(g) if g.name == name => g.artist.push(item),
                _ => groups.push(ss::ArtistIndex {
                    name,
                    artist: vec![item],
                }),
            }
        }
        groups
    }

    /// Songs, albums and artists whose names contain `query`, ignoring case and accents.
    pub fn search(&self, query: &str) -> ss::SearchResult3 {
        let view = self.view();
        let favorites = self.favorites.lock();
        let q = lib::text::sort_key(query);
        let hit = |s: Option<&str>| s.is_some_and(|s| lib::text::sort_key(s).contains(&q));
        let lib = &view.library;
        ss::SearchResult3 {
            artist: lib
                .artists
                .iter()
                .filter(|a| hit(a.name.as_deref()))
                .take(MAX_HITS)
                .map(|a| artist(a, &favorites))
                .collect(),
            album: lib
                .albums
                .iter()
                .filter(|a| hit(a.name.as_deref()) || hit(a.artist.as_deref()))
                .take(MAX_HITS)
                .map(|a| album(a, &favorites))
                .collect(),
            song: lib
                .songs
                .iter()
                .filter(|s| {
                    hit(Some(&s.title)) || hit(s.artist.as_deref()) || hit(s.album.as_deref())
                })
                .take(MAX_HITS)
                .map(|s| view.song(s, &favorites))
                .collect(),
        }
    }

    /// The album `id` with its songs.
    pub fn album(&self, id: &str) -> Result<ss::Album> {
        let view = self.holding(|l| l.album(id).is_some());
        let a = view.library.album(id).ok_or_else(|| not_found(id))?;
        let favorites = self.favorites.lock();
        Ok(ss::Album {
            song: view.songs(&a.songs, &favorites),
            ..album(a, &favorites)
        })
    }

    /// The artist `id` with its albums, those it appears on included.
    pub fn artist(&self, id: &str) -> Result<ss::Artist> {
        let view = self.holding(|l| l.artist(id).is_some());
        let a = view.library.artist(id).ok_or_else(|| not_found(id))?;
        Ok(view.artist(a, &self.favorites.lock()))
    }

    /// All songs of the artist `id`, album by album.
    pub fn artist_songs(&self, id: &str) -> Result<Vec<ss::Child>> {
        let view = self.holding(|l| l.artist(id).is_some());
        let a = view.library.artist(id).ok_or_else(|| not_found(id))?;
        Ok(view.songs(&a.songs, &self.favorites.lock()))
    }

    pub fn song(&self, id: &str) -> Result<ss::Child> {
        let view = self.holding(|l| l.song(id).is_some());
        let s = view.library.song(id).ok_or_else(|| not_found(id))?;
        Ok(view.song(s, &self.favorites.lock()))
    }

    /// The folder `id` ([`root_folder_id`] for a library folder): its folders, as entries
    /// with `is_dir`, and its songs.
    pub fn folder(&self, id: &str) -> Result<ss::Directory> {
        let view = self.view();
        let (root, path) = view.folders.get(id).ok_or_else(|| not_found(id))?;
        let f = view
            .library
            .folder(root, path)
            .ok_or_else(|| not_found(id))?;
        let favorites = self.favorites.lock();
        let folders = f.folders.iter().map(|p| ss::Child {
            id: folder_id(root, p),
            parent: Some(id.to_string()),
            is_dir: true,
            title: p.rsplit('/').next().unwrap_or(p).to_string(),
            ..ss::Child::default()
        });
        Ok(ss::Directory {
            id: id.to_string(),
            parent: (!path.is_empty())
                .then(|| folder_id(root, path.rsplit_once('/').map_or("", |(p, _)| p))),
            name: f.name.clone(),
            starred: None,
            child: folders.chain(view.songs(&f.songs, &favorites)).collect(),
        })
    }

    /// The library folder the folder `id` is in, and its path there (`/` between folders,
    /// empty for the library folder itself).
    pub fn folder_place(&self, id: &str) -> Option<(String, String)> {
        self.view().folders.get(id).cloned()
    }

    /// All songs below the folder `id`.
    pub fn folder_songs(&self, id: &str) -> Result<Vec<ss::Child>> {
        let view = self.view();
        let (root, path) = view.folders.get(id).ok_or_else(|| not_found(id))?;
        Ok(view.songs(
            &view.library.songs_under(root, path),
            &self.favorites.lock(),
        ))
    }

    /// The cover of the album `id` (the `cover_art` of its songs): the picture in its folder,
    /// else the first picture in the tags of its songs.
    pub fn cover(&self, id: &str) -> Result<Vec<u8>> {
        let view = self.holding(|l| l.album(id).is_some());
        let a = view.library.album(id).ok_or_else(|| not_found(id))?;
        if let Some(file) = view.library.cover_file(id) {
            match self.read(file, MAX_COVER_BYTES) {
                Ok(bytes) => return Ok(bytes),
                Err(e) => tracing::debug!("cannot read the cover {file}: {e}"),
            }
        }
        for s in a.songs.iter().filter_map(|s| view.library.song(s)).take(3) {
            let Ok(f) = self.open(&s.location) else {
                continue;
            };
            if let Ok(Some(p)) = lib::tags::picture(f, &s.path) {
                return Ok(p.data);
            }
        }
        Err(Error::NoCover)
    }

    /// The lyrics of the song `id`: its `.lrc` file, else its tags.
    pub fn lyrics(&self, id: &str) -> Result<Option<Lyrics>> {
        let view = self.holding(|l| l.song(id).is_some());
        let s = view.library.song(id).ok_or_else(|| not_found(id))?;
        let text = view
            .library
            .lyrics_file(id)
            .and_then(|file| self.read(file, MAX_STREAM_BYTES.min(1 << 20)).ok())
            .and_then(|b| lib::tags::clean_lyrics(&b))
            .or_else(|| {
                let f = self.open(&s.location).ok()?;
                lib::tags::lyrics(f, &s.path).ok().flatten()
            });
        Ok(text.and_then(|t| Lyrics::from_text(&t)))
    }

    /// Mark the song, album or artist `id` as a favorite, or no longer.
    pub fn set_favorite(&self, id: &str, on: bool) -> Result<()> {
        let mut favorites = self.favorites.lock();
        if on {
            favorites.insert(id.to_string());
        } else {
            favorites.remove(id);
        }
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join("favorites.json");
        let tmp = path.with_extension("json.part");
        std::fs::write(
            &tmp,
            serde_json::to_vec(&*favorites).map_err(std::io::Error::other)?,
        )?;
        Ok(std::fs::rename(tmp, path)?)
    }

    pub fn set_phone(&self, phone: &str, relay: Client) {
        self.phones.write().insert(phone.to_string(), relay);
    }

    /// The relay of the paired phone `phone`, for the items of its library.
    pub fn phone(&self, phone: &str) -> Option<Client> {
        self.phones.read().get(phone).cloned()
    }

    /// The relay and item for an item of a paired phone's library.
    pub fn on_phone(&self, id: &str) -> Option<(Client, String)> {
        let (id, phone) = phone_item(id)?;
        Some((self.phone(phone)?, id.to_string()))
    }
}

impl crate::http::LocalFiles for LocalLibrary {
    fn open(&self, id: &str) -> std::io::Result<Box<dyn MediaSource>> {
        Ok(Box::new(self.open_song(id)?))
    }

    fn phone(&self, phone: &str) -> Option<Client> {
        LocalLibrary::phone(self, phone)
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn modified_millis(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A music file opened from outside the library, as a song of its folder.
fn read_opened(path: &Path, now: i64) -> Result<lib::Song> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !lib::is_audio(&name) {
        return Err(Error::NotMusic(name));
    }
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(Error::NotMusic(name));
    }
    let root = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tags = lib::tags::read(file, &name)?;
    Ok(lib::Song {
        id: lib::song_id(&root, &name),
        entry: Entry {
            root,
            location: path.to_string_lossy().into_owned(),
            path: name,
            size: meta.len(),
            modified: modified_millis(&meta),
        },
        tags,
        added: now,
        unreadable: None,
    })
}

/// The covers and `.lrc` files in the folder `dir` itself, as sidecars of the songs opened from it.
fn sidecars_in(dir: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let root = dir.to_string_lossy().into_owned();
    read.flatten()
        .filter_map(|item| {
            let name = item.file_name().to_string_lossy().into_owned();
            let meta = item.metadata().ok().filter(|m| m.is_file())?;
            lib::is_sidecar(&name).then(|| Entry {
                root: root.clone(),
                location: item.path().to_string_lossy().into_owned(),
                path: name,
                size: meta.len(),
                modified: modified_millis(&meta),
            })
        })
        .collect()
}

fn not_found(id: &str) -> Error {
    Error::NotFound(id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn testdata(root: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/local")
            .join(root)
    }

    fn scanned(dir: &tempfile::TempDir) -> LocalLibrary {
        let library = LocalLibrary::new(dir.path().join("library"));
        let root = "Collection".to_string();
        let entries = lib::walk(&testdata(&root), &root);
        let report = library.scan(&[root], entries).unwrap();
        assert_eq!((report.added, report.unreadable.len()), (13, 1));
        let unreadable = &library.view().unreadable;
        assert_eq!(unreadable.len(), 1);
        assert!(unreadable[0].location.ends_with("not audio.mp3"));
        assert!(!unreadable[0].reason.is_empty());
        library
    }

    #[test]
    fn shows_the_library_like_a_server() {
        let dir = tempfile::tempdir().unwrap();
        let library = scanned(&dir);
        assert_eq!(library.len(), 13);

        let albums = library.albums(Order::Name);
        let waves = albums.iter().find(|a| a.name == "Waves").unwrap();
        assert_eq!(waves.artist.as_deref(), Some("Ada Sine"));
        let waves = library.album(&waves.id).unwrap();
        assert_eq!(waves.song.len(), 3);
        assert!(waves.song.iter().all(|s| crate::is_local(&s.id)
            && s.cover_art.as_deref() == Some(&waves.id)
            && s.media_type.as_deref() == Some("music")));
        let cover = library.cover(&waves.id).unwrap();
        assert_eq!(&cover[..2], [0xFF, 0xD8], "the JPEG beside the album");

        let hits = albums
            .iter()
            .find(|a| a.name == "Sine Hits" && a.artist.is_none())
            .unwrap();
        assert_eq!(
            artist_kind(hits.artist_id.as_deref().unwrap()),
            ArtistKind::Various
        );

        let groups = library.artists();
        assert_eq!(groups[0].name, "A");
        let ada = groups
            .iter()
            .flat_map(|g| &g.artist)
            .find(|a| a.name == "Ada Sine")
            .unwrap();
        assert!(ada.album.is_empty(), "lists leave the albums out");
        let ada = library.artist(&ada.id).unwrap();
        assert!(ada.album.iter().any(|a| a.name == "Waves"));
        assert!(
            ada.album.iter().any(|a| a.name == "Sine Hits"),
            "appears on the compilation"
        );
        let songs = library.artist_songs(&ada.id).unwrap();
        assert!(songs.iter().any(|s| s.title == "Hit One"));
        assert_eq!(library.song(&songs[0].id).unwrap(), songs[0]);

        let found = library.search("motor");
        assert_eq!(found.song.len(), 1, "Motörtone without the umlaut");
        assert!(matches!(
            library.album("local-album:0"),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn plays_files_opened_from_outside_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let library = scanned(&dir);
        let collection = testdata("Collection");
        let loud = collection.join("Motortone/Noise/01 - Loud.mp3");
        // Copies outside the library folders.
        let outside = dir.path().join("Downloads");
        std::fs::create_dir_all(&outside).unwrap();
        let single = outside.join("Tagged Single.opus");
        std::fs::copy(testdata("Loose/Tagged Single.opus"), &single).unwrap();
        let wave = outside.join("01 - First Wave.flac");
        std::fs::copy(
            collection.join("Ada Sine/Waves (2021)/CD1/01 - First Wave.flac"),
            &wave,
        )
        .unwrap();

        std::fs::write(outside.join("not audio.mp3"), "only some text").unwrap();
        let songs = library.open_files(&[
            single.clone(),
            loud,
            outside.join("not audio.mp3"),
            outside.join("gone.mp3"),
            outside.join("notes.txt"),
            wave,
        ]);
        assert_eq!(songs.len(), 3, "what is no music or not there left out");
        let in_library = library
            .songs(Order::Name)
            .into_iter()
            .find(|s| s.title == "Loud")
            .unwrap();
        assert_eq!(songs[1].id, in_library.id, "the library's own song");
        assert!(
            library.lyrics(&songs[1].id).unwrap().is_some(),
            "with the library's lyrics"
        );

        let opened = &songs[0];
        assert_eq!(opened.title, "Night Tone", "from its tags");
        assert!(crate::is_local(&opened.id));
        assert_eq!(library.song(&opened.id).unwrap(), *opened);
        assert!(library.open_song(&opened.id).is_ok());
        assert_eq!(library.len(), 13, "the library itself stays as it is");

        // A copy of a song of the library is a song of its own, on the library's album.
        let copy = &songs[2];
        assert_eq!(copy.title, "First Wave");
        assert!(!library.songs(Order::Name).iter().any(|s| s.id == copy.id));
        assert!(library.open_song(&copy.id).is_ok());
        let album = library.album(copy.album_id.as_deref().unwrap()).unwrap();
        assert_eq!(album.name, "Waves");

        // Opened again, a file is the same song; the songs opened before stay playable, also after a scan.
        let again = library.open_files(std::slice::from_ref(&single));
        assert_eq!(again[0].id, opened.id);
        assert!(library.open_song(&copy.id).is_ok());
        let root = "Collection".to_string();
        library
            .scan(
                std::slice::from_ref(&root),
                lib::walk(&testdata(&root), &root),
            )
            .unwrap();
        assert!(library.open_song(&opened.id).is_ok());
    }

    #[test]
    fn files_opened_bring_their_covers() {
        let dir = tempfile::tempdir().unwrap();
        let library = LocalLibrary::new(dir.path().join("library"));
        let waves = testdata("Collection/Ada Sine/Waves (2021)");
        let wave = dir.path().join("01 - First Wave.flac");
        std::fs::copy(waves.join("CD1/01 - First Wave.flac"), &wave).unwrap();
        std::fs::copy(waves.join("cover.jpg"), dir.path().join("Cover.JPG")).unwrap();
        let songs = library.open_files(&[wave]);
        let song = &songs[0];
        let cover = library.cover(song.cover_art.as_deref().unwrap()).unwrap();
        assert_eq!(&cover[..2], [0xFF, 0xD8], "the JPEG beside the file");
        let album = library.album(song.album_id.as_deref().unwrap()).unwrap();
        assert_eq!(album.song, songs);
        assert!(library.open_song(&song.id).is_ok());
        assert!(library.is_empty());
    }

    #[test]
    fn shows_folders_like_a_server() {
        let dir = tempfile::tempdir().unwrap();
        let library = scanned(&dir);
        let root = library.folder(&root_folder_id("Collection")).unwrap();
        assert_eq!(root.parent, None);
        let various = root
            .child
            .iter()
            .find(|c| c.is_dir && c.title == "Various")
            .unwrap();
        assert_eq!(
            library.folder_place(&various.id),
            Some(("Collection".into(), "Various".into()))
        );
        let various = library.folder(&various.id).unwrap();
        assert_eq!(various.parent.as_deref(), Some(root.id.as_str()));
        let under = library.folder_songs(&various.id).unwrap();
        assert_eq!(under.len(), 3);
        let parent = library.folder(under[0].parent.as_deref().unwrap()).unwrap();
        assert!(parent.child.iter().any(|c| c.id == under[0].id));
    }

    #[test]
    fn lists_in_the_order_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let library = scanned(&dir);
        let years: Vec<_> = library.albums(Order::Year).iter().map(|a| a.year).collect();
        assert!(years.windows(2).all(|w| w[0] >= w[1]), "{years:?}");
        let artists: Vec<_> = library
            .albums(Order::Artist)
            .into_iter()
            .map(|a| a.artist)
            .collect();
        let named = artists.iter().take_while(|a| a.is_some()).count();
        assert!(named > 0 && artists[named..].iter().all(Option::is_none));
        let waves: Vec<_> = library
            .songs(Order::Album)
            .iter()
            .filter(|s| s.album.as_deref() == Some("Waves"))
            .map(|s| (s.disc_number, s.track))
            .collect();
        assert!(waves.windows(2).all(|w| w[0] <= w[1]), "{waves:?}");
    }

    #[test]
    fn keeps_favorites_and_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let library = scanned(&dir);
        let loud = library
            .songs(Order::Name)
            .into_iter()
            .find(|s| s.title == "Loud")
            .unwrap();
        let lyrics = library.lyrics(&loud.id).unwrap().unwrap();
        assert!(lyrics.synced);
        library.set_favorite(&loud.id, true).unwrap();
        drop(library);

        let library = LocalLibrary::new(dir.path().join("library"));
        assert!(library.is_empty(), "nothing read before it is loaded");
        assert_eq!(library.load().unwrap(), 13);
        assert!(library.song(&loud.id).unwrap().is_starred());
        library.forget("Collection").unwrap();
        assert!(library.is_empty());
    }

    #[test]
    fn scans_folders_inside_each_other_once_and_leaves_excluded_ones_out() {
        let dir = tempfile::tempdir().unwrap();
        let library = LocalLibrary::new(dir.path().join("library"));
        let outer = testdata("Collection");
        let inner = outer.join("Various");
        let gone = dir.path().join("unplugged");
        let report = library
            .scan_folders(&[inner.clone(), outer.clone(), gone], &[])
            .unwrap();
        assert_eq!(report.added, 13, "{report:?}");
        let root = outer.to_string_lossy().into_owned();
        assert!(library.view().library.songs.iter().all(|s| s.root == root));

        let report = library.scan_folders(&[outer], &[inner]).unwrap();
        assert_eq!((report.removed, library.len()), (3, 10), "{report:?}");
    }

    #[test]
    fn keeps_the_songs_of_folders_it_cannot_read() {
        let dir = tempfile::tempdir().unwrap();
        let library = LocalLibrary::new(dir.path().join("library"));
        let music = dir.path().join("Loose");
        std::fs::create_dir(&music).unwrap();
        for e in std::fs::read_dir(testdata("Loose")).unwrap().flatten() {
            std::fs::copy(e.path(), music.join(e.file_name())).unwrap();
        }
        let songs = library
            .scan_folders(std::slice::from_ref(&music), &[])
            .unwrap()
            .added;
        assert!(songs > 0);
        std::fs::rename(&music, dir.path().join("unplugged")).unwrap();
        let report = library.scan_folders(&[music], &[]).unwrap();
        assert_eq!((report.removed, library.len()), (0, songs));
    }

    /// A player puts the saved queue back before it loads the library, and may open several
    /// songs while it loads.
    #[test]
    fn plays_before_the_library_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library");
        let ids: Vec<String> = {
            let library = LocalLibrary::new(path.clone());
            library.scan_folders(&[testdata("Loose")], &[]).unwrap();
            library
                .songs(Order::Name)
                .into_iter()
                .map(|s| s.id)
                .collect()
        };
        let library = LocalLibrary::new(path);
        let opened = std::thread::scope(|s| {
            let open = || ids.iter().all(|id| library.open_song(id).is_ok());
            let threads: Vec<_> = (0..4).map(|_| s.spawn(open)).collect();
            threads.into_iter().all(|t| t.join().unwrap())
        });
        assert!(
            opened,
            "a song could not be opened while the library loaded"
        );
        assert!(library.open_song("local:0").is_err());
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
            assert!(wanted(name), "{name}");
        }
        for name in ["photo.jpg", "notes.txt", "noext"] {
            assert!(!wanted(name), "{name}");
        }
    }
}

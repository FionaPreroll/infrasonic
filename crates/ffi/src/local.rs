// SPDX-License-Identifier: GPL-3.0-only
//! The local music library ([`infrasonic_core::local`]) for the app: the app lists the files
//! (Android document trees or the media store) and opens them ([`LocalFileOpener`]); the
//! library reads them and shows them in the shapes of the server's songs, albums, artists and
//! folders, so that the same screens show both.
//!
//! The calls of [`Infrasonic`] that take an id answer for local ids from here
//! ([`is_local_item`]). On a TV, the items of a paired phone's library carry the phone's id
//! ([`infrasonic_core::on_phone`]) and come from the phone's relay.

use std::sync::Arc;

use infrasonic_core::local::{self, Order};
use infrasonic_library::Entry;

use crate::app::Infrasonic;

mod edit;
mod musicbrainz;
use crate::types::*;
pub use edit::*;
pub use musicbrainz::*;

pub(crate) use infrasonic_core::is_local_item;
pub(crate) use infrasonic_core::local::own;

impl From<local::Error> for FfiError {
    fn from(e: local::Error) -> Self {
        other(e)
    }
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

/// The app's opener as the library's.
struct Opener(Arc<dyn LocalFileOpener>);

impl local::Opener for Opener {
    fn open(&self, location: &str, write: bool) -> std::io::Result<std::fs::File> {
        let location = location.to_string();
        crate::android::file_from_fd(match write {
            false => self.0.open(location),
            true => self.0.open_write(location),
        })
    }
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

/// A file of the library whose tags could not be read (LOC-unreadable).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalUnreadable {
    /// How [`LocalFileOpener::open`] opens it.
    pub location: String,
    /// Below its library folder, with `/` between the folders.
    pub path: String,
    /// What went wrong.
    pub reason: String,
}

/// How far the running scan is: files read of those to read. Both 0 while it lists or groups.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, uniffi::Record)]
pub struct LocalScanProgress {
    pub done: u32,
    pub total: u32,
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

impl From<LocalOrder> for Order {
    fn from(o: LocalOrder) -> Self {
        match o {
            LocalOrder::Name => Self::Name,
            LocalOrder::Artist => Self::Artist,
            LocalOrder::Album => Self::Album,
            LocalOrder::Year => Self::Year,
            LocalOrder::Added => Self::Added,
        }
    }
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
    match local::artist_kind(&id) {
        local::ArtistKind::Named => LocalArtistKind::Named,
        local::ArtistKind::Unknown => LocalArtistKind::Unknown,
        local::ArtistKind::Various => LocalArtistKind::Various,
    }
}

/// Whether the library wants a file of this name: music, a cover picture or a `.lrc` file.
#[uniffi::export]
pub fn local_file_wanted(name: String) -> bool {
    local::wanted(&name)
}

/// Whether an id is one of the local library (song, album, artist or folder).
#[uniffi::export]
pub fn is_local_id(id: String) -> bool {
    is_local_item(&id)
}

pub(crate) fn other(e: impl std::fmt::Display) -> FfiError {
    FfiError::Other {
        reason: e.to_string(),
    }
}

#[uniffi::export]
impl Infrasonic {
    /// How the library opens the files the app listed; without one, locations are paths.
    pub fn local_set_opener(&self, opener: Option<Arc<dyn LocalFileOpener>>) {
        self.local
            .set_opener(opener.map(|o| Arc::new(Opener(o)) as Arc<dyn local::Opener>));
    }

    /// Load the library as the last scan left it.
    pub async fn local_load(&self) -> Result<u32> {
        let local = self.local.clone();
        self.blocking(move || Ok(local.load()? as u32)).await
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
            let entries = entries
                .into_iter()
                .map(|e| Entry {
                    root: e.root,
                    path: e.path,
                    location: e.location,
                    size: e.size,
                    modified: e.modified,
                })
                .collect();
            let r = local.scan(&roots, entries)?;
            Ok(LocalScan {
                added: r.added as u32,
                updated: r.updated as u32,
                removed: r.removed as u32,
                unchanged: r.unchanged as u32,
                unreadable: r.unreadable,
                songs: local.len() as u32,
            })
        })
        .await
    }

    /// How far the running scan is, to show while [`local_scan`](Self::local_scan) runs.
    pub fn local_scan_progress(&self) -> LocalScanProgress {
        let p = self.local.progress();
        LocalScanProgress {
            done: p.done as u32,
            total: p.total as u32,
        }
    }

    /// The files whose tags could not be read, after the last scan or as the last one left them.
    pub fn local_unreadable(&self) -> Vec<LocalUnreadable> {
        self.local
            .view()
            .unreadable
            .iter()
            .map(|u| LocalUnreadable {
                location: u.location.clone(),
                path: u.path.clone(),
                reason: u.reason.clone(),
            })
            .collect()
    }

    /// Forget the songs of a library folder the user removed.
    pub async fn local_forget(&self, root: String) -> Result<()> {
        let local = self.local.clone();
        self.blocking(move || Ok(local.forget(&root)?)).await
    }

    /// All songs in `order`.
    pub async fn local_songs(&self, order: LocalOrder) -> Vec<Song> {
        songs(&self.local.songs(order.into()))
    }

    /// All albums in `order`; by name, the songs without album come last.
    pub async fn local_albums(&self, order: LocalOrder) -> Vec<Album> {
        self.local
            .albums(order.into())
            .iter()
            .map(Album::from)
            .collect()
    }

    /// All artists by their first letter, like [`Infrasonic::artists`]. Their names are
    /// empty for the unknown artist and for various artists ([`local_artist_kind`]).
    pub async fn local_artists(&self) -> Vec<ArtistGroup> {
        self.local.artists().iter().map(ArtistGroup::from).collect()
    }

    /// The id of the folder view of a library folder.
    pub fn local_folder_id(&self, root: String) -> String {
        local::root_folder_id(&root)
    }

    /// Songs, albums and artists whose names contain `query`, ignoring case and accents.
    pub async fn local_search(&self, query: String) -> SearchResult {
        SearchResult::from(&self.local.search(&query))
    }
}

/// The calls of [`Infrasonic`] that take ids, for local ids.
impl Infrasonic {
    pub(crate) fn local_album(&self, id: &str) -> Result<Album> {
        Ok(Album::from(&self.local.album(id)?))
    }

    pub(crate) fn local_artist(&self, id: &str) -> Result<Artist> {
        Ok(Artist::from(&self.local.artist(id)?))
    }

    pub(crate) fn local_artist_songs(&self, id: &str) -> Result<Vec<Song>> {
        Ok(songs(&self.local.artist_songs(id)?))
    }

    pub(crate) fn local_song(&self, id: &str) -> Result<Song> {
        Ok(Song::from(&self.local.song(id)?))
    }

    pub(crate) fn local_folder(&self, id: &str) -> Result<Folder> {
        Ok(Folder::from(&self.local.folder(id)?))
    }

    pub(crate) fn local_folder_songs(&self, id: &str) -> Result<Vec<Song>> {
        Ok(songs(&self.local.folder_songs(id)?))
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
        self.blocking(move || Ok(local.cover(own(&id))?)).await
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
        Ok(self.local.set_favorite(id, starred)?)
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
    use std::path::PathBuf;

    use infrasonic_core::is_local;
    use infrasonic_library as lib;
    use parking_lot::Mutex;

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
        let unreadable = app.local_unreadable();
        assert_eq!(unreadable.len(), 1);
        assert!(
            unreadable[0].path.ends_with("not audio.mp3"),
            "{unreadable:?}"
        );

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

    #[test]
    fn looks_albums_up_on_musicbrainz() {
        use wiremock::matchers::{header, method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        const ID: &str = "1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21";
        let rt = tokio::runtime::Runtime::new().unwrap();
        let server = rt.block_on(MockServer::start());
        let archive = rt.block_on(MockServer::start());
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
            // The Cover Art Archive sends its covers on to archive.org.
            Mock::given(method("GET"))
                .and(path(format!("/covers/release/{ID}/front-500")))
                .respond_with(
                    ResponseTemplate::new(307)
                        .insert_header("location", format!("{}/archive/{ID}.jpg", archive.uri())),
                )
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path(format!("/archive/{ID}.jpg")))
                .respond_with(
                    ResponseTemplate::new(200).set_body_raw(vec![0xFF, 0xD8, 0xFF], "image/jpeg"),
                )
                .mount(&archive)
                .await;
        });
        let dir = tempfile::tempdir().unwrap();
        let app = app(&dir);
        *app.musicbrainz.write() = Arc::new(infrasonic_core::local::musicbrainz::MusicBrainz::at(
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

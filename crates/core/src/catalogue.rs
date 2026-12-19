// SPDX-License-Identifier: GPL-3.0-only
//! The catalogue: albums, artists, songs, folders, covers and lyrics by id, from wherever an
//! item is, and what a player may do with it. The id says where ([`Source`]): the server the
//! player is connected to, this device's local library ([`crate::local`]), a paired phone's
//! library on a TV ([`crate::on_phone`]), or an internet radio station. Players ask here instead
//! of checking ids themselves, so that a new source or a new action is one change in one place.
//!
//! The lists of each source (all albums, all artists, a search) stay with the source: the
//! players show the local library and the server on pages of their own.

use std::sync::Arc;

use infrasonic_subsonic::{self as ss, Child, Client, StarTarget};

use crate::local::{self, LocalLibrary};
use crate::lyrics::Lyrics;

/// How deep [`Catalogue::folder_songs`] goes into a server's folders.
const MAX_DEPTH: usize = 8;
/// The most songs [`Catalogue::artist_songs`] and [`Catalogue::folder_songs`] collect.
pub const MAX_SONGS: usize = 5000;

/// Where an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The server the player is connected to.
    Server,
    /// This device's local library.
    Library,
    /// On a TV, the local library of a paired phone, through the phone's relay.
    Phone,
    /// An internet radio station ([`crate::RADIO_PREFIX`]).
    Radio,
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Server => "the server",
            Self::Library => "the local library",
            Self::Phone => "a phone's library",
            Self::Radio => "a station",
        })
    }
}

/// What a player may do with an item ([`Catalogue::can`]), besides playing it. Every item but a
/// station also has a cover and lyrics, where there are some.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Can {
    /// Rate it, 1 to 5.
    pub rate: bool,
    /// Make it a favorite.
    pub star: bool,
    /// Keep it for offline use.
    pub keep: bool,
    /// Put it in a playlist, share it, bookmark it, or save it with the play queue on the server.
    pub list: bool,
    /// Ask for similar songs, top songs or what is known about the artist.
    pub explore: bool,
    /// Change its tags.
    pub edit: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Server(#[from] ss::Error),
    #[error(transparent)]
    Library(#[from] local::Error),
    #[error("not connected to a server")]
    NoServer,
    #[error("no local library")]
    NoLibrary,
    #[error("the phone is not connected")]
    NoPhone,
    /// Not the item: a station's id is its address, which may hold a password.
    #[error("{from} has no {what}")]
    Unsupported { from: Source, what: &'static str },
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The server and the local library a player has, as one catalogue. Cheap to clone and to
/// make: a player that switches servers makes a new one.
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    server: Option<Client>,
    library: Option<Arc<LocalLibrary>>,
    tv: bool,
}

/// Where the item of an id is, with what reaches it.
enum Place<'a> {
    Server(&'a Client),
    /// The library and the id of the item there: one handed back from a TV names the phone
    /// ([`local::own`]).
    Library(&'a Arc<LocalLibrary>, &'a str),
    /// The phone's relay, the id of the item on the phone, and the phone.
    Phone(Client, &'a str, &'a str),
    Radio,
}

impl Catalogue {
    pub fn new(server: Option<Client>, library: Option<Arc<LocalLibrary>>) -> Self {
        Self {
            server,
            library,
            tv: false,
        }
    }

    /// The catalogue of a TV: an id that names a phone ([`crate::on_phone`]) is that phone's
    /// item, also while the phone is not connected.
    pub fn on_tv(self) -> Self {
        Self { tv: true, ..self }
    }

    /// Where the item `id` is. An id that names a phone is the phone's item on a TV
    /// ([`Self::on_tv`]), and this device's own elsewhere: the phone it names was handed it back
    /// by a TV.
    pub fn source(&self, id: &str) -> Source {
        if crate::radio_url(id).is_some() {
            Source::Radio
        } else if !crate::is_local_item(id) {
            Source::Server
        } else if self.tv && crate::phone_item(id).is_some() {
            Source::Phone
        } else {
            Source::Library
        }
    }

    /// What a player may do with the item `id`. A server's items need the server, the library's
    /// the library; the items of a phone and the stations are only played.
    pub fn can(&self, id: &str) -> Can {
        match self.source(id) {
            Source::Server if self.server.is_some() => Can {
                rate: true,
                star: true,
                keep: true,
                list: true,
                explore: true,
                edit: false,
            },
            Source::Library if self.library.is_some() => Can {
                star: true,
                edit: true,
                ..Can::default()
            },
            _ => Can::default(),
        }
    }

    /// The album `id` with its songs.
    pub async fn album(&self, id: &str) -> Result<ss::Album> {
        match self.place(id)? {
            Place::Server(c) => Ok(c.get_album(id).await?),
            Place::Library(l, id) => Ok(l.album(id)?),
            _ => Err(self.unsupported(id, "album")),
        }
    }

    /// The artist `id` with its albums.
    pub async fn artist(&self, id: &str) -> Result<ss::Artist> {
        match self.place(id)? {
            Place::Server(c) => Ok(c.get_artist(id).await?),
            Place::Library(l, id) => Ok(l.artist(id)?),
            _ => Err(self.unsupported(id, "artist")),
        }
    }

    /// All songs of the artist `id`, album by album; of a server's, those of the albums until
    /// [`MAX_SONGS`] is reached.
    pub async fn artist_songs(&self, id: &str) -> Result<Vec<Child>> {
        match self.place(id)? {
            Place::Server(c) => Ok(server_artist_songs(c, id).await?),
            Place::Library(l, id) => Ok(l.artist_songs(id)?),
            _ => Err(self.unsupported(id, "artist")),
        }
    }

    /// The song `id`. A phone's song names the phone in its ids, as all of the phone's items
    /// do on a TV.
    pub async fn song(&self, id: &str) -> Result<Child> {
        match self.place(id)? {
            Place::Server(c) => Ok(c.get_song(id).await?),
            Place::Library(l, id) => Ok(l.song(id)?),
            Place::Phone(relay, item, phone) => {
                let mut song = relay.get_song(item).await?;
                from_phone(&mut song, phone);
                Ok(song)
            }
            Place::Radio => Err(self.unsupported(id, "song")),
        }
    }

    /// The folder `id`: its folders (`is_dir`) and its songs.
    pub async fn folder(&self, id: &str) -> Result<ss::Directory> {
        match self.place(id)? {
            Place::Server(c) => Ok(c.get_music_directory(id).await?),
            Place::Library(l, id) => Ok(l.folder(id)?),
            _ => Err(self.unsupported(id, "folder")),
        }
    }

    /// All songs below the folder `id`, depth first; of a server's, at most [`MAX_SONGS`].
    pub async fn folder_songs(&self, id: &str) -> Result<Vec<Child>> {
        match self.place(id)? {
            Place::Server(c) => Ok(server_folder_songs(c, id).await?),
            Place::Library(l, id) => Ok(l.folder_songs(id)?),
            _ => Err(self.unsupported(id, "folder")),
        }
    }

    /// The picture of the cover `id` (a `cover_art`). A server and a phone scale it to `size`
    /// pixels; the library gives it as it is.
    pub async fn cover(&self, id: &str, size: Option<u32>) -> Result<Vec<u8>> {
        match self.place(id)? {
            Place::Server(c) => Ok(c.get_cover_art(id, size).await?),
            Place::Library(l, id) => {
                let (l, id) = (Arc::clone(l), id.to_string());
                blocking(move || l.cover(&id)).await
            }
            Place::Phone(relay, item, _) => Ok(relay.get_cover_art(item, size).await?),
            Place::Radio => Err(self.unsupported(id, "cover")),
        }
    }

    /// The lyrics of the song `id` by `artist` titled `title` (a server without lyrics by id
    /// looks them up by these), if there are any.
    pub async fn lyrics(&self, id: &str, artist: &str, title: &str) -> Result<Option<Lyrics>> {
        match self.place(id)? {
            Place::Server(c) => Ok(crate::lyrics::fetch(c, id, artist, title).await?),
            Place::Library(l, id) => {
                let (l, id) = (Arc::clone(l), id.to_string());
                blocking(move || l.lyrics(&id)).await
            }
            Place::Phone(relay, item, _) => {
                Ok(Lyrics::best(&relay.get_lyrics_by_song_id(item).await?))
            }
            Place::Radio => Ok(None),
        }
    }

    /// Make the songs, albums and artists of `target` favorites, or no longer: those of the
    /// library in the library, the others on the server. If any of them cannot be a favorite
    /// ([`Can::star`]) or the server refuses, none changes.
    pub async fn set_favorite(&self, target: &StarTarget, on: bool) -> Result<()> {
        let all = || {
            target
                .ids
                .iter()
                .chain(&target.album_ids)
                .chain(&target.artist_ids)
        };
        if let Some(id) = all().find(|id| !self.can(id).star) {
            return match self.source(id) {
                Source::Server => Err(Error::NoServer),
                Source::Library => Err(Error::NoLibrary),
                Source::Phone | Source::Radio => Err(self.unsupported(id, "favorites")),
            };
        }
        let on_server = |ids: &[String]| -> Vec<String> {
            ids.iter()
                .filter(|id| self.source(id) == Source::Server)
                .cloned()
                .collect()
        };
        let server = StarTarget {
            ids: on_server(&target.ids),
            album_ids: on_server(&target.album_ids),
            artist_ids: on_server(&target.artist_ids),
        };
        // The server first: if it refuses, the library has not changed either.
        if let Some(c) = self.server.as_ref().filter(|_| names_any(&server)) {
            if on {
                c.star(&server).await?;
            } else {
                c.unstar(&server).await?;
            }
        }
        if let Some(l) = &self.library {
            for id in all().filter(|id| self.source(id) == Source::Library) {
                l.set_favorite(local::own(id), on)?;
            }
        }
        Ok(())
    }

    fn unsupported(&self, id: &str, what: &'static str) -> Error {
        Error::Unsupported {
            from: self.source(id),
            what,
        }
    }

    fn place<'a>(&'a self, id: &'a str) -> Result<Place<'a>> {
        match self.source(id) {
            Source::Server => self
                .server
                .as_ref()
                .map(Place::Server)
                .ok_or(Error::NoServer),
            Source::Library => self
                .library
                .as_ref()
                .map(|l| Place::Library(l, local::own(id)))
                .ok_or(Error::NoLibrary),
            Source::Phone => {
                let (item, phone) = crate::phone_item(id).ok_or(Error::NoPhone)?;
                let library = self.library.as_ref().ok_or(Error::NoPhone)?;
                let relay = library.phone(phone).ok_or(Error::NoPhone)?;
                Ok(Place::Phone(relay, item, phone))
            }
            Source::Radio => Ok(Place::Radio),
        }
    }
}

/// Whether `target` names a song, an album or an artist.
fn names_any(target: &StarTarget) -> bool {
    !(target.ids.is_empty() && target.album_ids.is_empty() && target.artist_ids.is_empty())
}

/// The ids of a song of the phone `phone`'s library as a TV knows them, which name the phone
/// ([`crate::on_phone`]): its file, cover and lyrics come from that phone.
pub fn from_phone(song: &mut Child, phone: &str) {
    let ids = [
        Some(&mut song.id),
        song.cover_art.as_mut(),
        song.album_id.as_mut(),
        song.artist_id.as_mut(),
        song.parent.as_mut(),
    ];
    for id in ids.into_iter().flatten() {
        if crate::is_local_item(id) {
            *id = crate::on_phone(id, phone);
        }
    }
}

/// Reading files of the library, off the caller's thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> local::Result<T> + Send + 'static,
) -> Result<T> {
    match tokio::task::spawn_blocking(f).await {
        Ok(r) => Ok(r?),
        Err(e) => Err(Error::Library(local::Error::Io(std::io::Error::other(e)))),
    }
}

/// All songs of a server's artist (ID3), album by album, at most about [`MAX_SONGS`]: the album
/// that reaches it is the last.
pub(crate) async fn server_artist_songs(c: &Client, id: &str) -> Result<Vec<Child>, ss::Error> {
    let artist = c.get_artist(id).await?;
    let mut out = Vec::new();
    for album in artist.album {
        out.extend(c.get_album(&album.id).await?.song);
        if out.len() >= MAX_SONGS {
            break;
        }
    }
    Ok(out)
}

/// All songs below a server's folder, depth first, in the server's order, at most
/// [`MAX_SONGS`].
pub(crate) async fn server_folder_songs(c: &Client, id: &str) -> Result<Vec<Child>, ss::Error> {
    let mut out = Vec::new();
    let mut stack = vec![(id.to_string(), 0usize)];
    let mut seen = std::collections::HashSet::new();
    while let Some((dir, depth)) = stack.pop() {
        if !seen.insert(dir.clone()) || depth > MAX_DEPTH {
            continue;
        }
        let mut folders = Vec::new();
        for c in c.get_music_directory(&dir).await?.child {
            if c.is_dir {
                folders.push((c.id, depth + 1));
            } else {
                out.push(c);
                if out.len() >= MAX_SONGS {
                    return Ok(out);
                }
            }
        }
        // Reversed, so that taking from the end keeps the server's order.
        stack.extend(folders.into_iter().rev());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::Order;
    use infrasonic_subsonic::Auth;
    use serde_json::{Value, json};
    use std::path::PathBuf;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn library(dir: &tempfile::TempDir) -> Arc<LocalLibrary> {
        let library = LocalLibrary::new(dir.path().join("library"));
        let root = "Collection".to_string();
        let folder =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/local/Collection");
        library
            .scan(
                std::slice::from_ref(&root),
                infrasonic_library::walk(&folder, &root),
            )
            .unwrap();
        Arc::new(library)
    }

    fn client(server: &MockServer) -> Client {
        Client::builder(&server.uri(), Auth::ApiKey { key: "k".into() })
            .build()
            .unwrap()
    }

    fn ok(name: &str, value: Value) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(json!({
            "subsonic-response": { "status": "ok", "version": "1.16.1", name: value }
        }))
    }

    async fn answer(server: &MockServer, endpoint: &str, id: &str, name: &str, value: Value) {
        Mock::given(method("GET"))
            .and(path(format!("/rest/{endpoint}")))
            .and(query_param("id", id))
            .respond_with(ok(name, value))
            .expect(1)
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn tells_the_sources_and_what_each_allows() {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        let server = MockServer::start().await;
        let phone = MockServer::start().await;
        library.set_phone("a1b2", client(&phone));
        let both = Catalogue::new(Some(client(&server)), Some(Arc::clone(&library)));
        let tv = both.clone().on_tv();
        let song = &library.songs(Order::Name)[0].id;
        use Source::{Library, Phone, Radio, Server};
        let ids = [
            ("al-1", Server, Server),
            (song.as_str(), Library, Library),
            ("local-album:3f", Library, Library),
            ("local-folder:3f", Library, Library),
            // On a TV a phone's, whether connected or not; on the phone named, its own.
            ("local:3f@a1b2", Library, Phone),
            ("local-album:3f@a1b2", Library, Phone),
            ("local:3f@c3d4", Library, Phone),
            // A server's id may hold an @ of its own.
            ("song@server", Server, Server),
            ("radio:https://radio.example/live", Radio, Radio),
        ];
        for (id, elsewhere, on_tv) in ids {
            assert_eq!(both.source(id), elsewhere, "{id}");
            assert_eq!(tv.source(id), on_tv, "{id} on a TV");
        }
        let server_can = Can {
            rate: true,
            star: true,
            keep: true,
            list: true,
            explore: true,
            edit: false,
        };
        assert_eq!(both.can("al-1"), server_can);
        assert_eq!(
            both.can(song),
            Can {
                star: true,
                edit: true,
                ..Can::default()
            }
        );
        assert_eq!(tv.can("local:3f@a1b2"), Can::default());
        assert_eq!(tv.can("local:3f@c3d4"), Can::default());
        assert_eq!(both.can("radio:https://radio.example/live"), Can::default());

        let alone = Catalogue::new(None, Some(Arc::clone(&library)));
        assert_eq!(alone.can("al-1"), Can::default(), "the server is needed");
        assert!(matches!(alone.album("al-1").await, Err(Error::NoServer)));
        let server_only = Catalogue::new(Some(client(&server)), None);
        assert_eq!(server_only.can(song), Can::default());
        assert!(matches!(
            server_only.song(song).await,
            Err(Error::NoLibrary)
        ));
        assert_eq!(server_only.can("al-1"), server_can);
    }

    #[tokio::test]
    async fn asks_the_server_only_for_its_own_items() {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        let server = MockServer::start().await;
        answer(
            &server,
            "getAlbum",
            "al-1",
            "album",
            json!({ "id": "al-1", "name": "Server Album", "song": [{ "id": "s1", "title": "One" }] }),
        )
        .await;
        answer(
            &server,
            "getSong",
            "s1",
            "song",
            json!({ "id": "s1", "title": "One" }),
        )
        .await;
        let catalogue = Catalogue::new(Some(client(&server)), Some(Arc::clone(&library)));
        let album = catalogue.album("al-1").await.unwrap();
        assert_eq!((album.name.as_str(), album.song.len()), ("Server Album", 1));
        assert_eq!(catalogue.song("s1").await.unwrap().title, "One");

        let waves = library
            .albums(Order::Name)
            .into_iter()
            .find(|a| a.name == "Waves")
            .unwrap();
        let album = catalogue.album(&waves.id).await.unwrap();
        assert_eq!(album.song.len(), 3);
        let song = catalogue.song(&album.song[0].id).await.unwrap();
        assert_eq!(song, album.song[0]);
        let cover = catalogue.cover(&waves.id, Some(300)).await.unwrap();
        assert_eq!(&cover[..2], [0xFF, 0xD8], "the JPEG beside the album");
        let artist = catalogue
            .artist(waves.artist_id.as_deref().unwrap())
            .await
            .unwrap();
        assert!(artist.album.iter().any(|a| a.name == "Waves"));
        let songs = catalogue.artist_songs(&artist.id).await.unwrap();
        assert!(songs.iter().all(|s| crate::is_local(&s.id)));
        let folder = local::root_folder_id("Collection");
        assert!(catalogue.folder(&folder).await.is_ok());
        assert!(!catalogue.folder_songs(&folder).await.unwrap().is_empty());
        // Of the library: no lyrics, and no answer from the server either.
        assert_eq!(
            catalogue.lyrics(&song.id, "Ada Sine", "x").await.unwrap(),
            None
        );
        assert!(matches!(
            catalogue.album("local-album:0").await,
            Err(Error::Library(local::Error::NotFound(_)))
        ));
        // The mocks were each asked once, nothing else reached the server.
        assert_eq!(server.received_requests().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_paired_phone_answers_for_its_songs() {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        let phone = MockServer::start().await;
        let relay = Client::builder(&phone.uri(), Auth::ApiKey { key: "t".into() })
            .player_ids(true)
            .build()
            .unwrap();
        library.set_phone("a1b2", relay);
        answer(
            &phone,
            "getSong",
            "local:3f",
            "song",
            json!({
                "id": "local:3f", "title": "From the phone", "coverArt": "local-album:9",
                "albumId": "local-album:9", "artistId": "local-artist:1", "parent": "local-folder:2"
            }),
        )
        .await;
        Mock::given(path("/rest/getCoverArt"))
            .and(query_param("id", "local-album:9"))
            .and(query_param("size", "300"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(vec![0xFF, 0xD8, 1], "image/jpeg"),
            )
            .expect(1)
            .mount(&phone)
            .await;
        answer(
            &phone,
            "getLyricsBySongId",
            "local:3f",
            "lyricsList",
            json!({ "structuredLyrics": [{ "lang": "en", "synced": false, "line": [{ "value": "La" }] }] }),
        )
        .await;
        let catalogue = Catalogue::new(None, Some(library)).on_tv();

        let song = catalogue.song("local:3f@a1b2").await.unwrap();
        assert_eq!(song.title, "From the phone");
        assert_eq!(song.id, "local:3f@a1b2");
        assert_eq!(song.cover_art.as_deref(), Some("local-album:9@a1b2"));
        assert_eq!(song.album_id.as_deref(), Some("local-album:9@a1b2"));
        assert_eq!(song.artist_id.as_deref(), Some("local-artist:1@a1b2"));
        assert_eq!(song.parent.as_deref(), Some("local-folder:2@a1b2"));
        let cover = catalogue
            .cover("local-album:9@a1b2", Some(300))
            .await
            .unwrap();
        assert_eq!(cover, [0xFF, 0xD8, 1]);
        let lyrics = catalogue
            .lyrics("local:3f@a1b2", "", "")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lyrics.lines[0].text, "La");
        // The relay serves songs only.
        for r in [
            catalogue.album("local-album:9@a1b2").await.map(|_| ()),
            catalogue.artist("local-artist:1@a1b2").await.map(|_| ()),
            catalogue
                .folder_songs("local-folder:2@a1b2")
                .await
                .map(|_| ()),
        ] {
            assert!(matches!(r, Err(Error::Unsupported { .. })), "{r:?}");
        }
    }

    #[tokio::test]
    async fn favorites_go_where_the_items_are() {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        let server = MockServer::start().await;
        Mock::given(path("/rest/star"))
            .and(query_param("id", "s1"))
            .and(query_param("artistId", "ar-1"))
            .respond_with(ok("x", json!({})))
            .expect(1)
            .mount(&server)
            .await;
        let catalogue = Catalogue::new(Some(client(&server)), Some(Arc::clone(&library))).on_tv();
        let song = library.songs(Order::Name)[0].id.clone();
        let target = StarTarget {
            ids: vec!["s1".into(), song.clone()],
            album_ids: Vec::new(),
            artist_ids: vec!["ar-1".into()],
        };
        catalogue.set_favorite(&target, true).await.unwrap();
        assert!(library.song(&song).unwrap().starred.is_some());

        // A station or a phone's song cannot be a favorite, and then nothing changes.
        for refused in ["radio:https://radio.example/live", "local:3f@a1b2"] {
            let target = StarTarget {
                ids: vec![song.clone(), refused.into()],
                ..StarTarget::default()
            };
            let r = catalogue.set_favorite(&target, false).await;
            assert!(matches!(r, Err(Error::Unsupported { .. })), "{r:?}");
            assert!(library.song(&song).unwrap().starred.is_some());
        }
        // Only the library's: the server is not asked.
        catalogue
            .set_favorite(&StarTarget::id(song.clone()), false)
            .await
            .unwrap();
        assert!(library.song(&song).unwrap().starred.is_none());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_refusing_server_leaves_the_library_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        let server = MockServer::start().await;
        Mock::given(path("/rest/star"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        let catalogue = Catalogue::new(Some(client(&server)), Some(Arc::clone(&library)));
        let song = library.songs(Order::Name)[0].id.clone();
        let target = StarTarget {
            ids: vec![song.clone(), "s1".into()],
            ..StarTarget::default()
        };
        assert!(matches!(
            catalogue.set_favorite(&target, true).await,
            Err(Error::Server(_))
        ));
        assert!(library.song(&song).unwrap().starred.is_none());
    }

    #[tokio::test]
    async fn a_tv_keeps_a_phones_items_apart_while_the_phone_is_away() {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        let song = library.songs(Order::Name)[0].id.clone();
        let named = crate::on_phone(&song, "a1b2");
        let tv = Catalogue::new(None, Some(Arc::clone(&library))).on_tv();
        assert_eq!(tv.source(&named), Source::Phone);
        assert_eq!(tv.can(&named), Can::default());
        assert!(matches!(tv.song(&named).await, Err(Error::NoPhone)));
        assert!(matches!(tv.cover(&named, None).await, Err(Error::NoPhone)));
        let r = tv.set_favorite(&StarTarget::id(named.clone()), true).await;
        assert!(matches!(r, Err(Error::Unsupported { .. })), "{r:?}");
        assert!(library.song(&song).unwrap().starred.is_none());
        assert!(!dir.path().join("library/favorites.json").exists());

        // On the phone it names, handed back by a TV, the item is its own.
        let phone = Catalogue::new(None, Some(Arc::clone(&library)));
        assert_eq!(phone.song(&named).await.unwrap().id, song);
        phone
            .set_favorite(&StarTarget::id(named), true)
            .await
            .unwrap();
        assert!(library.song(&song).unwrap().starred.is_some());
    }

    #[tokio::test]
    async fn an_error_does_not_show_a_stations_address() {
        let catalogue = Catalogue::default();
        let station = "radio:https://user:secret@radio.example/live?token=abc";
        for e in [
            catalogue.song(station).await.unwrap_err(),
            catalogue.cover(station, None).await.unwrap_err(),
            catalogue
                .set_favorite(&StarTarget::id(station), true)
                .await
                .unwrap_err(),
        ] {
            let text = e.to_string();
            assert!(text.starts_with("a station has no "), "{text}");
            assert!(!text.contains("secret") && !text.contains("radio.example"));
        }
    }

    #[tokio::test]
    async fn a_server_folder_is_walked_once_in_its_order() {
        let server = MockServer::start().await;
        let dir = |id: &str, child: Value| json!({ "id": id, "name": id, "child": child });
        answer(
            &server,
            "getMusicDirectory",
            "d1",
            "directory",
            dir(
                "d1",
                json!([{ "id": "d2", "isDir": true }, { "id": "s1" }, { "id": "d3", "isDir": true }]),
            ),
        )
        .await;
        // d2 holds d1 again: it is not walked twice.
        answer(
            &server,
            "getMusicDirectory",
            "d2",
            "directory",
            dir("d2", json!([{ "id": "s2" }, { "id": "d1", "isDir": true }])),
        )
        .await;
        answer(
            &server,
            "getMusicDirectory",
            "d3",
            "directory",
            dir("d3", json!([{ "id": "s3" }])),
        )
        .await;
        let catalogue = Catalogue::new(Some(client(&server)), None);
        let songs = catalogue.folder_songs("d1").await.unwrap();
        let ids: Vec<&str> = songs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["s1", "s2", "s3"]);
    }

    #[tokio::test]
    async fn a_server_artist_gives_its_songs_album_by_album() {
        let server = MockServer::start().await;
        answer(
            &server,
            "getArtist",
            "ar-1",
            "artist",
            json!({ "id": "ar-1", "name": "A", "album": [{ "id": "al-1" }, { "id": "al-2" }] }),
        )
        .await;
        for (album, song) in [("al-1", "s1"), ("al-2", "s2")] {
            answer(
                &server,
                "getAlbum",
                album,
                "album",
                json!({ "id": album, "song": [{ "id": song }] }),
            )
            .await;
        }
        let catalogue = Catalogue::new(Some(client(&server)), None);
        let songs = catalogue.artist_songs("ar-1").await.unwrap();
        let ids: Vec<&str> = songs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["s1", "s2"]);
        assert!(matches!(
            catalogue.song("radio:https://radio.example/live").await,
            Err(Error::Unsupported { .. })
        ));
        assert_eq!(
            catalogue
                .lyrics("radio:https://radio.example/live", "", "")
                .await
                .unwrap(),
            None
        );
    }
}

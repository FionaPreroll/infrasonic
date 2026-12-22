// SPDX-License-Identifier: GPL-3.0-only
//! A Subsonic server that holds the test music under ids of its own (`srv…`), with playlists, bookmarks, podcasts,
//! radio stations and shares, for the tests of the pages beside a server. It answers and keeps nothing.

use std::path::Path;
use std::sync::Arc;

use infrasonic_core::is_local_item;
use infrasonic_core::local::musicbrainz::MusicBrainz;
use infrasonic_core::local::{LocalLibrary, Order};
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use serde_json::{Value, json};
use wiremock::matchers::{any, method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// A song the server does not have.
pub(super) const GONE: &str = "gone";

struct Stub {
    library: Arc<LocalLibrary>,
    /// Its own address, for the station's stream.
    uri: String,
    /// What every song sounds like.
    song: Vec<u8>,
}

pub(super) async fn start(library: Arc<LocalLibrary>, testdata: &Path) -> MockServer {
    let server = MockServer::start().await;
    let uri = server.uri();
    let song = testdata.join("music/The Codec Quartet/Formats Live (2025)/01 - MP3 Song.mp3");
    let song = std::fs::read(song).expect("a song to stream");
    Mock::given(any())
        .respond_with(Stub { library, uri, song })
        .mount(&server)
        .await;
    server
}

/// The server's id of the local library's item `id`.
pub(super) fn theirs(id: &str) -> String {
    format!("srv{}", id.trim_start_matches("local"))
}

/// The local library's id of the server's item `id`.
pub(super) fn ours(id: &str) -> String {
    (id.strip_prefix("srv")).map_or_else(|| id.into(), |id| format!("local{id}"))
}

/// `value` with the server's ids in place of the local library's.
fn renamed(value: Value) -> Value {
    match value {
        Value::String(s) if is_local_item(&s) => theirs(&s).into(),
        Value::Array(a) => a.into_iter().map(renamed).collect(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k, renamed(v))).collect(),
        other => other,
    }
}

fn json_of(value: impl serde::Serialize) -> Value {
    renamed(serde_json::to_value(value).expect("an answer"))
}

impl Respond for Stub {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let query = |name: &str| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let id = ours(&query("id").unwrap_or_default());
        let first = |offset: &str| query(offset).is_none_or(|o| o == "0");
        let songs = || self.library.songs(Order::Name);
        let playlist = |entries: bool| {
            let mut entry = songs();
            entry.truncate(4);
            json_of(ss::Playlist {
                id: "p1".into(),
                name: "Evening".into(),
                comment: Some("Quiet ones".into()),
                owner: Some("admin".into()),
                song_count: Some(4),
                duration: Some(8),
                entry: if entries { entry } else { Vec::new() },
                ..ss::Playlist::default()
            })
        };
        let episode = |id: &str, title: &str, status: &str| {
            json!({"id": id, "channelId": "ch1", "title": title, "status": status, "duration": 3480,
                "publishDate": "2026-12-12T06:00:00Z",
                "streamId": (status == "completed").then(|| format!("s{id}"))})
        };
        let episodes = [
            episode("e1", "Old churches", "completed"),
            episode("e2", "Concert hall", "completed"),
            episode("e3", "Under the earth", "skipped"),
        ];
        let endpoint = request.url.path().rsplit('/').next().unwrap_or_default();
        let answer = match endpoint {
            "getMusicFolders" => json!({"musicFolders": {"musicFolder": [
                {"id": "1", "name": "Music"}, {"id": "2", "name": "More music"}]}}),
            "getAlbumList2" => {
                let mut albums = self.library.albums(Order::Name);
                if !first("offset") {
                    albums.clear();
                }
                if let Some(genre) = query("genre") {
                    albums.retain(|a| a.genre.as_ref() == Some(&genre));
                }
                if query("type").as_deref() == Some("random") {
                    albums.shuffle(&mut rand::rng());
                }
                json!({"albumList2": {"album": json_of(albums)}})
            }
            "getAlbum" => match self.library.album(&id) {
                Ok(album) => json!({"album": json_of(album)}),
                Err(_) => return ResponseTemplate::new(404),
            },
            "getArtists" => json!({"artists": {"index": json_of(self.library.artists())}}),
            "getArtist" => match self.library.artist(&id) {
                Ok(artist) => json!({"artist": json_of(artist)}),
                Err(_) => return ResponseTemplate::new(404),
            },
            "getArtistInfo2" => {
                let similar: Vec<ss::Artist> = (self.library.artists().into_iter())
                    .flat_map(|g| g.artist)
                    .filter(|a| a.id != id)
                    .take(2)
                    .collect();
                json!({"artistInfo2": {"biography": "Four friends in a garage. ".repeat(40),
                    "similarArtist": json_of(similar)}})
            }
            "getTopSongs" => {
                let artist = query("artist");
                let mut top = songs();
                top.retain(|s| s.artist == artist);
                json!({"topSongs": {"song": json_of(top)}})
            }
            "getGenres" => {
                let mut genres: Vec<String> = songs().into_iter().filter_map(|s| s.genre).collect();
                genres.sort();
                genres.dedup();
                let genres: Vec<Value> = genres
                    .iter()
                    .map(|g| json!({"value": g, "songCount": 3, "albumCount": 1}))
                    .collect();
                json!({"genres": {"genre": genres}})
            }
            "getRandomSongs" | "getSongsByGenre" => {
                let genre = query("genre");
                let mut found = songs();
                found.retain(|s| genre.is_none() || s.genre == genre);
                if !first("offset") {
                    found.clear();
                }
                let key = if endpoint == "getRandomSongs" {
                    "randomSongs"
                } else {
                    "songsByGenre"
                };
                json!({key: {"song": json_of(found)}})
            }
            "search3" => {
                let text = query("query").unwrap_or_default();
                let found = match text.trim_matches('"') {
                    "" if first("songOffset") => ss::SearchResult3 {
                        song: songs(),
                        ..ss::SearchResult3::default()
                    },
                    "" => ss::SearchResult3::default(),
                    text => self.library.search(text),
                };
                json!({"searchResult3": json_of(found)})
            }
            // The music folder holds one folder, "Waves", that holds a song and a folder of the others.
            "getIndexes" => json!({"indexes": {"index": [
                {"name": "W", "artist": [{"id": "d1", "name": "Waves"}]}]}}),
            "getMusicDirectory" => {
                let mut child = json_of(songs());
                if query("id").as_deref() == Some("d1") {
                    child = json!([{"id": "d2", "parent": "d1", "isDir": true, "title": "Below"}, child[0]]);
                }
                json!({"directory": {"id": query("id"), "name": "Waves", "child": child}})
            }
            "getPlaylists" => json!({"playlists": {"playlist": [playlist(false)]}}),
            "getPlaylist" | "createPlaylist" => json!({"playlist": playlist(true)}),
            "getBookmarks" => json!({"bookmarks": {"bookmark": [
                {"position": 1500, "comment": "Here it gets loud", "created": "2026-12-12T06:00:00Z",
                    "entry": json_of(songs().first())}]}}),
            "getPodcasts" => {
                json!({"podcasts": {"channel": [{"id": "ch1", "title": "Raumklang Radio",
                "url": "https://feeds.example.org/raumklang.xml", "description": "How rooms sound.",
                "status": "completed", "episode": episodes}]}})
            }
            "getNewestPodcasts" => json!({"newestPodcasts": {"episode": episodes}}),
            "getInternetRadioStations" => {
                json!({"internetRadioStations": {"internetRadioStation": [
                {"id": "r1", "name": "Sine Radio", "streamUrl": format!("{}/live", self.uri),
                    "homePageUrl": "https://radio.example.org/"}]}})
            }
            "getShares" | "createShare" => json!({"shares": {"share": [
                {"id": "s1", "url": format!("{}/share/s1", self.uri), "description": "For Jonas",
                    "created": "2026-12-12T06:00:00Z", "visitCount": 2, "entry": json_of(songs())}]}}),
            "stream" | "download" if id == GONE => return ResponseTemplate::new(404),
            "stream" | "download" | "live" => {
                return ResponseTemplate::new(200).set_body_raw(self.song.clone(), "audio/mpeg");
            }
            "getCoverArt" => return ResponseTemplate::new(404),
            _ => json!({}),
        };
        let mut body =
            json!({"status": "ok", "version": "1.16.1", "type": "stub", "serverVersion": "1"});
        if let (Some(body), Value::Object(answer)) = (body.as_object_mut(), answer) {
            body.extend(answer);
        }
        ResponseTemplate::new(200).set_body_json(json!({"subsonic-response": body}))
    }
}

/// MusicBrainz and the Cover Art Archive with one release, of "Waves".
pub(super) async fn musicbrainz(testdata: &Path) -> (MockServer, MusicBrainz) {
    const RELEASE: &str = "1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21";
    let server = MockServer::start().await;
    let search = std::fs::read(testdata.join("../crates/library/tests/musicbrainz/search.json"))
        .expect("search");
    let release = r#"{"id":"1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21","title":"Waves","date":"2021-05-07",
        "artist-credit":[{"name":"Ada Sine","artist":{"id":"a"}}],
        "media":[{"position":1,"tracks":[{"position":1,"title":"First Wave"}]},
                 {"position":2,"tracks":[{"position":1,"title":"Second Wave"},{"position":2,"title":"Third Wave (Remix)"}]}]}"#;
    let cover = std::fs::read(testdata.join("local/Collection/Ada Sine/Waves (2021)/cover.jpg"))
        .expect("cover");
    for (at, body, kind) in [
        ("/ws/2/release".into(), search, "application/json"),
        (
            format!("/ws/2/release/{RELEASE}"),
            release.as_bytes().to_vec(),
            "application/json",
        ),
        (
            format!("/covers/release/{RELEASE}/front-500"),
            cover,
            "image/jpeg",
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, kind))
            .mount(&server)
            .await;
    }
    let client = MusicBrainz::at(
        format!("{}/ws/2/", server.uri()),
        format!("{}/covers/", server.uri()),
    )
    .without_pause();
    (server, client)
}

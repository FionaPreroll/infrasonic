// SPDX-License-Identifier: GPL-3.0-only
//! The Subsonic client against the hostile server (`infrasonic_e2e::hostile`, red-team campaign
//! R1). Runs only with `INFRASONIC_HOSTILE=1`: CI starts it by hand (`hostile.yml`).

use infrasonic_e2e::hostile::{self, Hostile, Scenario};
use infrasonic_subsonic::{AlbumListType, Auth, Client, Error, SearchOptions, StreamOptions};
use serde_json::Value;

async fn server() -> Option<Hostile> {
    if std::env::var("INFRASONIC_HOSTILE").is_err() {
        eprintln!("INFRASONIC_HOSTILE not set; skipping hostile server test");
        return None;
    }
    Some(hostile::start().await.expect("hostile server"))
}

fn client(server: &Hostile, scenario: Scenario) -> Client {
    Client::new(
        &server.url(scenario),
        Auth::Token {
            username: "alice".into(),
            password: "secret".into(),
        },
    )
    .expect("client")
}

/// Every id in `value` (as the client hands it on, serialized), with the field it is in.
fn ids(value: &Value, out: &mut Vec<(String, String)>) {
    const ID_FIELDS: [&str; 8] = [
        "id",
        "current",
        "parent",
        "coverArt",
        "albumId",
        "artistId",
        "streamId",
        "channelId",
    ];
    match value {
        Value::Array(items) => items.iter().for_each(|v| ids(v, out)),
        Value::Object(fields) => {
            for (k, v) in fields {
                if let (true, Some(s)) = (ID_FIELDS.contains(&k.as_str()), v.as_str()) {
                    out.push((k.clone(), s.to_string()));
                }
                ids(v, out);
            }
        }
        _ => {}
    }
}

/// What a player reads of a server, each as JSON.
async fn everything(c: &Client) -> Vec<(&'static str, Result<Value, Error>)> {
    fn json<T: serde::Serialize>(r: Result<T, Error>) -> Result<Value, Error> {
        r.map(|v| serde_json::to_value(v).expect("json"))
    }
    vec![
        ("getMusicFolders", json(c.get_music_folders().await)),
        ("getArtists", json(c.get_artists().await)),
        ("getIndexes", json(c.get_indexes(None).await)),
        ("getArtist", json(c.get_artist("artist-0").await)),
        (
            "getArtistInfo2",
            json(c.get_artist_info2("artist-0", 10).await),
        ),
        (
            "getAlbumList2",
            json(c.get_album_list2(AlbumListType::Newest, 50, 0).await),
        ),
        ("getAlbum", json(c.get_album("album-0").await)),
        (
            "getMusicDirectory",
            json(c.get_music_directory("folder-0").await),
        ),
        ("getSong", json(c.get_song("song-0").await)),
        ("getRandomSongs", json(c.get_random_songs(50, None).await)),
        ("getTopSongs", json(c.get_top_songs("x", 10).await)),
        (
            "getSimilarSongs2",
            json(c.get_similar_songs2("artist-0", 10).await),
        ),
        ("getStarred2", json(c.get_starred2().await)),
        (
            "search3",
            json(c.search3("x", SearchOptions::default()).await),
        ),
        ("getGenres", json(c.get_genres().await)),
        ("getPlaylists", json(c.get_playlists().await)),
        ("getPlaylist", json(c.get_playlist("playlist-0").await)),
        ("getPlayQueue", json(c.get_play_queue().await)),
        (
            "getInternetRadioStations",
            json(c.get_internet_radio_stations().await),
        ),
        (
            "getLyricsBySongId",
            json(c.get_lyrics_by_song_id("song-0").await),
        ),
        ("getLyrics", json(c.get_lyrics("x", "y").await)),
        ("getPodcasts", json(c.get_podcasts(true, None).await)),
    ]
}

/// Payloads in every text field: the client reads all of it and never reaches out elsewhere.
#[tokio::test]
async fn the_client_reads_payloads_as_plain_data() {
    let Some(server) = server().await else { return };
    let c = client(&server, Scenario::Payloads);
    c.connect().await.expect("connect");
    for (endpoint, result) in everything(&c).await {
        let value = result.unwrap_or_else(|e| panic!("{endpoint}: {e}"));
        assert!(!value.is_null(), "{endpoint}");
    }
    assert_eq!(
        c.get_cover_art("cover-0", Some(64))
            .await
            .expect("cover")
            .len(),
        hostile::png(1, 1).len()
    );
    let url = c.stream_url("song-0", &StreamOptions::default());
    assert!(url.as_str().starts_with(&server.url(Scenario::Payloads)));
    assert!(server.elsewhere().is_empty(), "{:?}", server.elsewhere());
}

/// Ids in the player's namespaces never reach a player: lists leave such items out and keep the
/// rest, a single item with one is an error.
#[tokio::test]
async fn ids_of_the_players_namespaces_never_arrive() {
    // The answers of one item, whose id is always one of the player's.
    const SINGLE: [&str; 5] = [
        "getArtist",
        "getAlbum",
        "getMusicDirectory",
        "getSong",
        "getPlaylist",
    ];
    // Lists in which every fifth item is clean.
    const LISTS: [&str; 12] = [
        "getArtists",
        "getIndexes",
        "getArtistInfo2",
        "getAlbumList2",
        "getRandomSongs",
        "getTopSongs",
        "getSimilarSongs2",
        "getStarred2",
        "search3",
        "getPlaylists",
        "getPlayQueue",
        "getInternetRadioStations",
    ];
    let Some(server) = server().await else { return };
    let c = client(&server, Scenario::Ids);
    c.connect().await.expect("connect");
    let mut seen = Vec::new();
    for (endpoint, result) in everything(&c).await {
        match result {
            Err(Error::Decode { .. }) if SINGLE.contains(&endpoint) => {}
            Ok(value) if SINGLE.contains(&endpoint) => {
                panic!("{endpoint}: a single item with the player's id arrived: {value}")
            }
            Ok(value) => {
                let before = seen.len();
                ids(&value, &mut seen);
                assert!(
                    !LISTS.contains(&endpoint) || seen.len() > before,
                    "{endpoint}: the clean items did not arrive: {value}"
                );
            }
            Err(e) => panic!("{endpoint}: {e}"),
        }
    }
    let reserved: Vec<_> = seen
        .iter()
        .filter(|(_, id)| {
            ["local:", "local-", "radio:"]
                .iter()
                .any(|p| id.starts_with(p))
        })
        .collect();
    assert!(reserved.is_empty(), "{reserved:?}");
}

/// A redirect to another host or to another name of the same one takes no credentials along.
#[tokio::test]
async fn redirects_take_no_credentials_along() {
    let Some(server) = server().await else { return };
    for scenario in [Scenario::Redirect, Scenario::RedirectToHost] {
        let err = client(&server, scenario)
            .ping()
            .await
            .expect_err("redirected away");
        assert!(matches!(err, Error::Http(_)), "{}: {err}", scenario.name());
    }
    // Audio goes through a client of its own, with the credentials in the query.
    for scenario in [Scenario::Redirect, Scenario::RedirectToHost] {
        let c = client(&server, scenario);
        let url = c.stream_url("song-0", &StreamOptions::default());
        c.stream_http()
            .get(url)
            .send()
            .await
            .expect_err("a stream redirected away");
    }
    let leaked: Vec<_> = server
        .hits()
        .into_iter()
        .filter(|h| h.has_credentials() && !h.target.starts_with("/redirect"))
        .collect();
    assert!(leaked.is_empty(), "{leaked:?}");
}

/// A server's error message reaches the player as plain text.
#[tokio::test]
async fn error_messages_carry_no_escape_sequences() {
    let Some(server) = server().await else { return };
    let err = client(&server, Scenario::Error)
        .ping()
        .await
        .expect_err("failed");
    let Error::Api { code, message } = &err else {
        panic!("{err}")
    };
    assert_eq!(*code, 40);
    assert!(!message.contains(char::is_control), "{message:?}");
    assert!(!err.to_string().contains(char::is_control), "{err}");
}

/// Answers that would exhaust the player end in an error.
#[tokio::test]
async fn exhausting_answers_end_in_errors() {
    let Some(server) = server().await else { return };
    let c = client(&server, Scenario::Bomb);
    let err = c
        .get_album_list2(AlbumListType::Newest, 500, 0)
        .await
        .expect_err("over 64 MiB");
    assert!(matches!(err, Error::TooLarge { .. }), "{err}");
    let err = c.get_artists().await.expect_err("nested too deep");
    assert!(matches!(err, Error::Decode { .. }), "{err}");
    // The cover is small; its header claims 60000 × 60000 pixels. Decoding it is the players'
    // part (desktop and terminal: 8192 a side, 256 MiB).
    let cover = c.get_cover_art("cover-0", None).await.expect("cover");
    assert_eq!(cover, hostile::png(60_000, 60_000));
}

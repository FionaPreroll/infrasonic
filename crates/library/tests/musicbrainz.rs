// SPDX-License-Identifier: GPL-3.0-only
//! Answers of MusicBrainz as its web service sends them (`tests/musicbrainz/`), and the tags
//! they give the songs.

use infrasonic_library::musicbrainz::{self as mb, Album, Song};

fn answer(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/musicbrainz/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("answer")
}

#[test]
fn searches_by_artist_and_album() {
    let (path, params) = mb::search("Ada \"Square\" Sine", "Waves\\");
    assert_eq!(path, "release");
    assert_eq!(
        params[0].1,
        r#"release:"Waves\\" AND artist:"Ada \"Square\" Sine""#
    );
    assert_eq!(mb::search(" ", "Waves").1[0].1, r#"release:"Waves""#);

    let found = mb::parse_search(&answer("search.json")).expect("search");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].score, 100, "the best first");
    assert_eq!(found[0].artist, "Ada Sine & The Squares");
    assert_eq!((found[0].discs, found[0].tracks), (2, 4));
    assert_eq!(found[1].format.as_deref(), Some("Digital Media"));
    assert_eq!(found[1].date.as_deref(), Some("2021-05-07"));
}

#[test]
fn a_release_names_its_tracks() {
    let album = mb::parse_release(&answer("release.json")).expect("release");
    assert_eq!(album.artist, "Ada Sine & The Squares");
    assert_eq!(
        album.year,
        Some(2019),
        "the release group's date when the release has none"
    );
    assert_eq!(
        album.genre.as_deref(),
        Some("Hip Hop"),
        "the genre named most"
    );
    assert!(!album.compilation);
    assert_eq!(album.discs, 2);
    let t = &album.tracks[1];
    assert_eq!((t.disc, t.number, t.total), (1, 2, 2));
    assert_eq!(
        t.title, "High Tide",
        "the recording's title when the track has none"
    );
    assert_eq!(t.artist, "Ada Sine feat. MC Square");
    assert_eq!(album.tracks[2].artist, "Ada Sine & The Squares");
    assert_eq!((album.tracks[2].disc, album.tracks[2].number), (2, 1));

    let edit = mb::edit(&album, 2).expect("edit");
    assert_eq!(edit.title.as_deref(), Some("Undertow"));
    assert_eq!(
        (edit.track, edit.track_total, edit.disc, edit.disc_total),
        (Some(1), Some(2), Some(2), Some(2))
    );
    assert_eq!(edit.album_artist.as_deref(), Some("Ada Sine & The Squares"));
    assert_eq!(edit.compilation, Some(false));
    assert!(edit.cover.is_none() && edit.comment.is_none());
    assert!(mb::edit(&album, 4).is_none());
}

#[test]
fn various_artists_make_a_compilation() {
    let body = br#"{"title":"Hits","artist-credit":[{"name":"Various Artists","artist":{"id":"89ad4ac3-39f7-470e-963a-56509c546377"}}],"media":[]}"#;
    assert!(mb::parse_release(body).expect("release").compilation);
}

#[test]
fn songs_find_their_tracks() {
    let album = mb::parse_release(&answer("release.json")).expect("release");
    let song = |disc, track, title| Song { disc, track, title };
    // By disc and track number, else by a title that only one track has.
    let found = mb::assign(
        &album,
        &[
            song(Some(2), Some(1), None),
            song(None, None, Some("high tide!")),
            song(None, None, Some("Low Tide")),
            song(None, Some(1), Some("whatever")),
        ],
    );
    assert_eq!(found, [Some(2), Some(1), None, Some(0)]);
    // No song tells, as many songs as tracks: in order.
    let none = vec![Song::default(); 4];
    assert_eq!(
        mb::assign(&album, &none),
        [Some(0), Some(1), Some(2), Some(3)]
    );
    assert_eq!(mb::assign(&album, &none[..3]), [None, None, None]);
    // A track goes to one song only.
    let twice = [song(None, Some(1), None), song(Some(1), Some(1), None)];
    assert_eq!(mb::assign(&album, &twice), [Some(0), None]);
    assert!(
        mb::assign(&Album::default(), &none)
            .iter()
            .all(Option::is_none)
    );
}

#[test]
fn ids_and_answers_are_checked() {
    assert!(mb::release("../../user").is_none());
    let (path, params) = mb::release("1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21").expect("id");
    assert_eq!(path, "release/1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21");
    assert!(
        params
            .iter()
            .any(|(k, v)| *k == "inc" && v.contains("recordings"))
    );
    assert_eq!(
        mb::cover("1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21").as_deref(),
        Some("release/1c7b1f9d-2e20-4b6f-8d3c-4a6e8f9bac21/front-500")
    );
    assert!(mb::parse_search(b"<html>").is_err());
    assert!(mb::parse_release(&vec![b' '; mb::MAX_RESPONSE + 1]).is_err());
    assert!(mb::USER_AGENT.starts_with("infrasonic/") && mb::USER_AGENT.contains("github.com"));
}

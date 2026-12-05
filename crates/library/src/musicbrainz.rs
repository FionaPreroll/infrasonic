// SPDX-License-Identifier: GPL-3.0-only
//! Looking an album up on MusicBrainz by its artist and name: the requests, reading the
//! answers, and the tags they give the songs. The app sends the requests (at most one a second,
//! with [`USER_AGENT`], as MusicBrainz asks) and shows the releases found; the songs get the
//! names, numbers, year and genre of the one chosen, and its front cover from the Cover Art
//! Archive. No MusicBrainz ids go into the files.

use serde::Deserialize;

use crate::Edit;

/// The MusicBrainz web service and the Cover Art Archive.
pub const API: &str = "https://musicbrainz.org/ws/2/";
pub const COVERS: &str = "https://coverartarchive.org/";
/// How MusicBrainz wants to know who asks.
pub const USER_AGENT: &str = concat!(
    "infrasonic/",
    env!("CARGO_PKG_VERSION"),
    " ( https://github.com/FionaPreroll/infrasonic )"
);
/// The largest answer read; a release with a thousand tracks is far smaller.
pub const MAX_RESPONSE: usize = 4 << 20;
/// Releases shown for a search.
pub const MAX_RELEASES: usize = 25;
/// Tracks of a release taken.
pub const MAX_TRACKS: usize = 1000;
/// MusicBrainz's artist "Various Artists".
const VARIOUS_ARTISTS: &str = "89ad4ac3-39f7-470e-963a-56509c546377";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("MusicBrainz sent {0} bytes, more than expected")]
    TooLarge(usize),
    #[error("MusicBrainz sent something unexpected: {0}")]
    Invalid(String),
}

/// A release found by [`search`]: what tells it from the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub country: Option<String>,
    /// CD, Digital Media, 12" Vinyl …, of the first medium.
    pub format: Option<String>,
    pub discs: u32,
    pub tracks: u32,
    /// How well it fits the search, 0 to 100.
    pub score: u32,
}

/// A release with its tracks ([`release`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Album {
    pub title: String,
    pub artist: String,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub compilation: bool,
    pub discs: u32,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub disc: u32,
    pub number: u32,
    /// Tracks on its disc.
    pub total: u32,
    pub title: String,
    pub artist: String,
    pub length_ms: Option<u64>,
}

/// The path and query below [`API`] that searches releases by `artist` and `album`.
pub fn search(artist: &str, album: &str) -> (String, Vec<(&'static str, String)>) {
    let mut query = format!("release:\"{}\"", escape(album));
    if !artist.trim().is_empty() {
        query += &format!(" AND artist:\"{}\"", escape(artist));
    }
    let params = vec![
        ("query", query),
        ("fmt", "json".into()),
        ("limit", MAX_RELEASES.to_string()),
    ];
    ("release".into(), params)
}

/// The path and query below [`API`] for the release `id` with its tracks; `None` for an id
/// that is none.
pub fn release(id: &str) -> Option<(String, Vec<(&'static str, String)>)> {
    let params = vec![
        (
            "inc",
            "recordings+artist-credits+genres+release-groups".into(),
        ),
        ("fmt", "json".into()),
    ];
    Some((format!("release/{}", mbid(id)?), params))
}

/// The path below [`COVERS`] of the release `id`'s front cover, 500 pixels wide.
pub fn cover(id: &str) -> Option<String> {
    Some(format!("release/{}/front-500", mbid(id)?))
}

fn mbid(id: &str) -> Option<&str> {
    (id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then_some(id)
}

/// A phrase for Lucene's query syntax: its quotes and backslashes escaped.
fn escape(text: &str) -> String {
    text.trim()
        .chars()
        .take(200)
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            c if c.is_control() => vec![' '],
            c => vec![c],
        })
        .collect()
}

/// The releases of a search's answer, best first.
pub fn parse_search(body: &[u8]) -> Result<Vec<Release>, Error> {
    let raw: RawSearch = parse(body)?;
    let mut releases: Vec<Release> = raw
        .releases
        .into_iter()
        .take(MAX_RELEASES)
        .map(|r| Release {
            artist: credit(&r.artist_credit),
            format: r.media.first().and_then(|m| m.format.clone()),
            discs: r.media.len() as u32,
            tracks: r
                .track_count
                .unwrap_or_else(|| r.media.iter().filter_map(|m| m.track_count).sum()),
            score: r.score.unwrap_or(0).min(100),
            id: r.id,
            title: r.title,
            date: r.date.filter(|d| !d.is_empty()),
            country: r.country,
        })
        .collect();
    releases.sort_by_key(|r| std::cmp::Reverse(r.score));
    Ok(releases)
}

/// A release's answer with its tracks.
pub fn parse_release(body: &[u8]) -> Result<Album, Error> {
    let r: RawRelease = parse(body)?;
    let group = r.release_group.unwrap_or_default();
    let year = |d: Option<&str>| d.and_then(|d| d.get(..4)?.parse().ok());
    let mut genres = if r.genres.is_empty() {
        group.genres
    } else {
        r.genres
    };
    genres.sort_by_key(|g| std::cmp::Reverse(g.count));
    let album_artist = credit(&r.artist_credit);
    let mut tracks = Vec::new();
    for (i, m) in r.media.iter().enumerate() {
        let disc = m.position.unwrap_or(i as u32 + 1);
        let total = m.tracks.len() as u32;
        for (j, t) in m.tracks.iter().enumerate() {
            if tracks.len() == MAX_TRACKS {
                break;
            }
            let title = match &t.title {
                t if !t.is_empty() => t.clone(),
                _ => t
                    .recording
                    .as_ref()
                    .map(|r| r.title.clone())
                    .unwrap_or_default(),
            };
            let artist = match credit(&t.artist_credit) {
                a if a.is_empty() => album_artist.clone(),
                a => a,
            };
            tracks.push(Track {
                disc,
                number: t.position.unwrap_or(j as u32 + 1),
                total,
                title,
                artist,
                length_ms: t.length,
            });
        }
    }
    Ok(Album {
        compilation: r
            .artist_credit
            .iter()
            .any(|c| c.artist.as_ref().is_some_and(|a| a.id == VARIOUS_ARTISTS)),
        title: r.title,
        artist: album_artist,
        year: year(r.date.as_deref()).or_else(|| year(group.first_release_date.as_deref())),
        genre: genres.first().map(|g| capitalize(&g.name)),
        discs: r.media.len() as u32,
        tracks,
    })
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    if body.len() > MAX_RESPONSE {
        return Err(Error::TooLarge(body.len()));
    }
    serde_json::from_slice(body).map_err(|e| Error::Invalid(e.to_string()))
}

/// The names of an artist credit as MusicBrainz writes them, e.g. `A feat. B`.
fn credit(credits: &[Credit]) -> String {
    credits
        .iter()
        .take(16)
        .map(|c| format!("{}{}", c.name, c.joinphrase))
        .collect::<String>()
        .trim()
        .to_string()
}

/// `hip hop` as `Hip Hop`.
fn capitalize(genre: &str) -> String {
    genre
        .split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// A song to find a track for: what its tags say now.
#[derive(Debug, Clone, Default)]
pub struct Song<'a> {
    pub disc: Option<u32>,
    pub track: Option<u32>,
    pub title: Option<&'a str>,
}

/// The track of `album` for each of `songs` (in the order the user sees them): by disc and
/// track number, else by title, else, when no song fits either way and there are as many
/// songs as tracks, by order.
pub fn assign(album: &Album, songs: &[Song]) -> Vec<Option<usize>> {
    let key = |t: &str| -> String {
        t.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let mut taken = vec![false; album.tracks.len()];
    let mut found: Vec<Option<usize>> = songs
        .iter()
        .map(|s| {
            let number = s.track.and_then(|n| {
                let disc = s.disc.unwrap_or(1);
                album
                    .tracks
                    .iter()
                    .position(|t| t.number == n && t.disc == disc)
            });
            let title = || {
                let k = key(s.title?);
                let mut hits = album
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| key(&t.title) == k);
                let (i, _) = hits.next()?;
                hits.next().is_none().then_some(i)
            };
            let i = number.or_else(title)?;
            (!std::mem::replace(&mut taken[i], true)).then_some(i)
        })
        .collect();
    if found.iter().all(Option::is_none) && songs.len() == album.tracks.len() {
        found = (0..songs.len()).map(Some).collect();
    }
    found
}

/// The tags `album` gives the song of its `track`.
pub fn edit(album: &Album, track: usize) -> Option<Edit> {
    let t = album.tracks.get(track)?;
    Some(Edit {
        title: Some(t.title.clone()),
        artist: Some(t.artist.clone()),
        album: Some(album.title.clone()),
        album_artist: Some(album.artist.clone()),
        track: Some(t.number),
        track_total: Some(t.total),
        disc: Some(t.disc),
        disc_total: Some(album.discs),
        year: album.year,
        genre: album.genre.clone(),
        compilation: Some(album.compilation),
        ..Edit::default()
    })
}

#[derive(Deserialize)]
struct RawSearch {
    #[serde(default)]
    releases: Vec<RawRelease>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
struct RawRelease {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    score: Option<u32>,
    #[serde(default)]
    artist_credit: Vec<Credit>,
    date: Option<String>,
    country: Option<String>,
    track_count: Option<u32>,
    #[serde(default)]
    media: Vec<Medium>,
    release_group: Option<Group>,
    #[serde(default)]
    genres: Vec<Genre>,
}

#[derive(Deserialize)]
struct Credit {
    #[serde(default)]
    name: String,
    #[serde(default)]
    joinphrase: String,
    artist: Option<CreditArtist>,
}

#[derive(Deserialize)]
struct CreditArtist {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Medium {
    position: Option<u32>,
    format: Option<String>,
    track_count: Option<u32>,
    #[serde(default)]
    tracks: Vec<RawTrack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawTrack {
    position: Option<u32>,
    #[serde(default)]
    title: String,
    length: Option<u64>,
    #[serde(default)]
    artist_credit: Vec<Credit>,
    recording: Option<Recording>,
}

#[derive(Deserialize)]
struct Recording {
    #[serde(default)]
    title: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
struct Group {
    first_release_date: Option<String>,
    #[serde(default)]
    genres: Vec<Genre>,
}

#[derive(Deserialize)]
struct Genre {
    #[serde(default)]
    name: String,
    #[serde(default)]
    count: u32,
}

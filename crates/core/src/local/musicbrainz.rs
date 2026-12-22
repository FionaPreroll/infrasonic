// SPDX-License-Identifier: GPL-3.0-only
//! Looking local albums up on MusicBrainz by name (`infrasonic_library::musicbrainz`): the
//! requests, at most one a second for the whole player, and the changes for the tag editor.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use infrasonic_library::Edit;
use infrasonic_library::musicbrainz as mb;
use infrasonic_subsonic as ss;

use super::{LocalLibrary, own};

pub use mb::Release;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Network(String),
    #[error(transparent)]
    Invalid(#[from] mb::Error),
    #[error("the release is no longer on MusicBrainz")]
    Gone,
    #[error(transparent)]
    Client(#[from] ss::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What a release gives the songs: the changes for those it has a track for, and the songs
/// it has none for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags {
    pub changes: Vec<(String, Edit)>,
    pub unmatched: Vec<String>,
}

/// The web service's addresses (others in tests) and when it was last asked.
#[derive(Debug)]
pub struct MusicBrainz {
    api: String,
    covers: String,
    /// Between two requests.
    pause: Duration,
    last: tokio::sync::Mutex<Option<Instant>>,
    /// For its HTTP client, which trusts the system's CAs also on Android.
    client: OnceLock<ss::Client>,
}

impl Default for MusicBrainz {
    fn default() -> Self {
        Self::at(mb::API.into(), mb::COVERS.into())
    }
}

/// MusicBrainz allows one request a second.
const PAUSE: Duration = Duration::from_millis(1100);
/// The largest cover read.
const MAX_COVER: u64 = 8 << 20;

impl MusicBrainz {
    /// MusicBrainz at `api` and the Cover Art Archive at `covers` (others in tests).
    pub fn at(api: String, covers: String) -> Self {
        Self {
            api,
            covers,
            pause: PAUSE,
            last: tokio::sync::Mutex::new(None),
            client: OnceLock::new(),
        }
    }

    /// Asked as fast as it answers, for tests that look up often at a server of their own.
    pub fn without_pause(self) -> Self {
        Self {
            pause: Duration::ZERO,
            ..self
        }
    }

    /// GET `path` below `base`: the body if found, `None` for 404.
    async fn get(
        &self,
        base: &str,
        path: &str,
        params: &[(&str, String)],
        limit: u64,
    ) -> Result<Option<Vec<u8>>> {
        let mut last = self.last.lock().await;
        if let Some(wait) = last.and_then(|l| self.pause.checked_sub(l.elapsed())) {
            tokio::time::sleep(wait).await;
        }
        *last = Some(Instant::now());
        let client = match self.client.get() {
            Some(c) => c.clone(),
            None => {
                let key = String::new();
                // No credentials go along, and covers move on to archive.org.
                let c = ss::Client::builder(base, ss::Auth::ApiKey { key })
                    .redirects_anywhere(true)
                    .build()?;
                self.client.get_or_init(|| c).clone()
            }
        };
        let response = client
            .http()
            .get(format!("{base}{path}"))
            .query(params)
            .header("User-Agent", mb::USER_AGENT)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| Error::Network(e.without_url().to_string()))?;
        drop(last);
        match response.status().as_u16() {
            404 => Ok(None),
            200 => Ok(Some(ss::read_body(response, "MusicBrainz", limit).await?)),
            status => Err(Error::Network(format!(
                "MusicBrainz answered HTTP {status}"
            ))),
        }
    }

    /// Releases named `album` by `artist` (may be empty), best first.
    pub async fn search(&self, artist: &str, album: &str) -> Result<Vec<Release>> {
        let (path, params) = mb::search(artist, album);
        let body = self
            .get(&self.api, &path, &params, mb::MAX_RESPONSE as u64)
            .await?;
        Ok(mb::parse_search(&body.unwrap_or_default())?)
    }

    /// The tags the release `release` gives the songs `ids` of `local` (as the user sees them,
    /// in order).
    pub async fn tags(&self, local: &LocalLibrary, release: &str, ids: &[String]) -> Result<Tags> {
        let (path, params) = mb::release(release).ok_or(Error::Gone)?;
        let body = self
            .get(&self.api, &path, &params, mb::MAX_RESPONSE as u64)
            .await?
            .ok_or(Error::Gone)?;
        let album = mb::parse_release(&body)?;
        let view = local.view();
        let songs: Vec<mb::Song> = ids
            .iter()
            .map(|id| view.library.song(own(id)))
            .map(|s| mb::Song {
                disc: s.and_then(|s| s.disc),
                track: s.and_then(|s| s.track),
                title: s.map(|s| s.title.as_str()),
            })
            .collect();
        let mut out = Tags::default();
        for (id, track) in ids.iter().zip(mb::assign(&album, &songs)) {
            match track.and_then(|t| mb::edit(&album, t)) {
                Some(edit) => out.changes.push((id.clone(), edit)),
                None => out.unmatched.push(id.clone()),
            }
        }
        Ok(out)
    }

    /// The front cover of the release `release` from the Cover Art Archive, if it has one.
    pub async fn cover(&self, release: &str) -> Result<Option<Vec<u8>>> {
        let Some(path) = mb::cover(release) else {
            return Ok(None);
        };
        self.get(&self.covers, &path, &[], MAX_COVER).await
    }
}

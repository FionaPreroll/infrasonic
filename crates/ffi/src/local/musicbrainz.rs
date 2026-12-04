// SPDX-License-Identifier: GPL-3.0-only
//! Looking local albums up on MusicBrainz by name (`infrasonic_library::musicbrainz`): the
//! requests, at most one a second for the whole app, and the changes for the tag editor.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use infrasonic_library::musicbrainz as mb;

use super::{LocalTagChange, own};
use crate::app::Infrasonic;
use crate::types::*;

/// A release found on MusicBrainz, to choose from.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MbRelease {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub country: Option<String>,
    pub format: Option<String>,
    pub discs: u32,
    pub tracks: u32,
    pub score: u32,
}

/// What a release gives the songs: the changes for those it has a track for, and the songs
/// it has none for.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MbTags {
    pub changes: Vec<LocalTagChange>,
    pub unmatched: Vec<String>,
}

/// The web service's addresses (others in tests) and when it was last asked.
#[derive(Debug)]
pub(crate) struct MusicBrainz {
    api: String,
    covers: String,
    last: tokio::sync::Mutex<Option<Instant>>,
    /// For its HTTP client, which trusts the system's CAs also on Android.
    client: OnceLock<infrasonic_subsonic::Client>,
}

impl Default for MusicBrainz {
    fn default() -> Self {
        Self {
            api: mb::API.into(),
            covers: mb::COVERS.into(),
            last: tokio::sync::Mutex::new(None),
            client: OnceLock::new(),
        }
    }
}

/// MusicBrainz allows one request a second.
const PAUSE: Duration = Duration::from_millis(1100);
/// The largest cover read.
const MAX_COVER: u64 = 8 << 20;

impl MusicBrainz {
    /// MusicBrainz at `api` and the Cover Art Archive at `covers`, for tests.
    #[cfg(test)]
    pub(crate) fn at(api: String, covers: String) -> Self {
        Self {
            api,
            covers,
            ..Self::default()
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
        if let Some(wait) = last.and_then(|l| PAUSE.checked_sub(l.elapsed())) {
            tokio::time::sleep(wait).await;
        }
        *last = Some(Instant::now());
        let client = match self.client.get() {
            Some(c) => c.clone(),
            None => {
                let key = String::new();
                let c = infrasonic_subsonic::Client::new(
                    base,
                    infrasonic_subsonic::Auth::ApiKey { key },
                )?;
                self.client.get_or_init(|| c).clone()
            }
        };
        let url = format!("{base}{path}");
        let response = client
            .http()
            .get(&url)
            .query(params)
            .header("User-Agent", mb::USER_AGENT)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| FfiError::Network {
                reason: e.without_url().to_string(),
            })?;
        drop(last);
        match response.status().as_u16() {
            404 => Ok(None),
            200 => Ok(Some(
                infrasonic_subsonic::read_body(response, "MusicBrainz", limit).await?,
            )),
            status => Err(FfiError::Network {
                reason: format!("MusicBrainz answered HTTP {status}"),
            }),
        }
    }
}

fn invalid(e: mb::Error) -> FfiError {
    FfiError::Protocol {
        reason: e.to_string(),
    }
}

#[uniffi::export]
impl Infrasonic {
    /// Releases on MusicBrainz named `album` by `artist` (may be empty), best first.
    pub async fn musicbrainz_search(
        &self,
        artist: String,
        album: String,
    ) -> Result<Vec<MbRelease>> {
        let local = self.local.clone();
        self.run(async move {
            let mbz = local.musicbrainz.read().clone();
            let (path, params) = mb::search(&artist, &album);
            let body = mbz
                .get(&mbz.api, &path, &params, mb::MAX_RESPONSE as u64)
                .await?;
            let found = mb::parse_search(&body.unwrap_or_default()).map_err(invalid)?;
            Ok(found
                .into_iter()
                .map(|r| MbRelease {
                    id: r.id,
                    title: r.title,
                    artist: r.artist,
                    date: r.date,
                    country: r.country,
                    format: r.format,
                    discs: r.discs,
                    tracks: r.tracks,
                    score: r.score,
                })
                .collect())
        })
        .await
    }

    /// The tags the release `release` gives the songs `ids` (as the user sees them, in order).
    pub async fn musicbrainz_tags(&self, release: String, ids: Vec<String>) -> Result<MbTags> {
        let local = self.local.clone();
        self.run(async move {
            let mbz = local.musicbrainz.read().clone();
            let (path, params) = mb::release(&release).ok_or_else(|| FfiError::Other {
                reason: "no MusicBrainz release".into(),
            })?;
            let body = mbz
                .get(&mbz.api, &path, &params, mb::MAX_RESPONSE as u64)
                .await?;
            let body = body.ok_or_else(|| FfiError::Other {
                reason: "the release is no longer on MusicBrainz".into(),
            })?;
            let album = mb::parse_release(&body).map_err(invalid)?;
            let view = local.view();
            let songs: Vec<_> = ids.iter().map(|id| view.library.song(own(id))).collect();
            let tags: Vec<mb::Song> = songs
                .iter()
                .map(|s| mb::Song {
                    disc: s.and_then(|s| s.disc),
                    track: s.and_then(|s| s.track),
                    title: s.map(|s| s.title.as_str()),
                })
                .collect();
            let mut out = MbTags {
                changes: Vec::new(),
                unmatched: Vec::new(),
            };
            for (id, track) in ids.iter().zip(mb::assign(&album, &tags)) {
                match track.and_then(|t| mb::edit(&album, t)) {
                    Some(edit) => out.changes.push(LocalTagChange {
                        id: id.clone(),
                        edit: edit.into(),
                    }),
                    None => out.unmatched.push(id.clone()),
                }
            }
            Ok(out)
        })
        .await
    }

    /// The front cover of the release `release` from the Cover Art Archive, if it has one.
    pub async fn musicbrainz_cover(&self, release: String) -> Result<Option<Vec<u8>>> {
        let local = self.local.clone();
        self.run(async move {
            let mbz = local.musicbrainz.read().clone();
            let Some(path) = mb::cover(&release) else {
                return Ok(None);
            };
            mbz.get(&mbz.covers, &path, &[], MAX_COVER).await
        })
        .await
    }
}

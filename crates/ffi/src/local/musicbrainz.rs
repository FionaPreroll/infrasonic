// SPDX-License-Identifier: GPL-3.0-only
//! Looking local albums up on MusicBrainz by name (`infrasonic_library::musicbrainz`): the
//! requests are made in the core (`infrasonic_core::local::musicbrainz`).

use infrasonic_core::local::musicbrainz as mb;

use super::{LocalTagChange, edit::changes};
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

impl From<mb::Error> for FfiError {
    fn from(e: mb::Error) -> Self {
        match e {
            mb::Error::Network(reason) => FfiError::Network { reason },
            mb::Error::Invalid(e) => FfiError::Protocol {
                reason: e.to_string(),
            },
            mb::Error::Client(e) => e.into(),
            e @ mb::Error::Gone => FfiError::Other {
                reason: e.to_string(),
            },
        }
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
        let mbz = self.musicbrainz.read().clone();
        self.run(async move {
            Ok((mbz.search(&artist, &album).await?.into_iter())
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
        let mbz = self.musicbrainz.read().clone();
        self.run(async move {
            let tags = mbz.tags(&local, &release, &ids).await?;
            Ok(MbTags {
                changes: changes(tags.changes),
                unmatched: tags.unmatched,
            })
        })
        .await
    }

    /// The front cover of the release `release` from the Cover Art Archive, if it has one.
    pub async fn musicbrainz_cover(&self, release: String) -> Result<Option<Vec<u8>>> {
        let mbz = self.musicbrainz.read().clone();
        self.run(async move { Ok(mbz.cover(&release).await?) })
            .await
    }
}

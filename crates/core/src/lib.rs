// SPDX-License-Identifier: GPL-3.0-only
//! Application logic shared by the infrasonic frontends: configuration and server profiles, the
//! settings every player shares, streaming from Subsonic into the engine, the local library, the
//! catalogue that finds an item by its id wherever it is ([`catalogue`]), scrobbling, lyrics and
//! play queue synchronisation. For the web player (WebAssembly) only the settings, the lyrics, the
//! scrobbling rules, the conversions between songs and tracks, the retry rules and the
//! diagnostics; it streams and stores its settings in the browser.

#[cfg(not(target_arch = "wasm32"))]
pub mod cache;
#[cfg(not(target_arch = "wasm32"))]
pub mod catalogue;
pub mod comfort;
#[cfg(not(target_arch = "wasm32"))]
pub mod config;
pub mod diagnostics;
pub mod formats;
#[cfg(not(target_arch = "wasm32"))]
pub mod http;
#[cfg(not(target_arch = "wasm32"))]
pub mod local;
pub mod lyrics;
#[cfg(not(target_arch = "wasm32"))]
pub mod offline;
#[cfg(not(target_arch = "wasm32"))]
pub mod resume;
pub mod retry;
pub mod scrobble;
#[cfg(not(target_arch = "wasm32"))]
pub mod scrobbles;
#[cfg(not(target_arch = "wasm32"))]
pub mod session;
pub mod settings;

pub use infrasonic_engine as engine;
pub use infrasonic_subsonic as subsonic;

#[cfg(not(target_arch = "wasm32"))]
pub use catalogue::Catalogue;
#[cfg(not(target_arch = "wasm32"))]
pub use config::{Config, ConfigError, Paths, Profile};
#[cfg(not(target_arch = "wasm32"))]
pub use session::{Session, SessionEvent};

use infrasonic_engine::Track;
use infrasonic_subsonic::Child;

/// Songs of the local library ([`local`], `crates/library`) have ids with this prefix. They play from the
/// device ([`http::LocalFiles`]), are never scrobbled, cached or asked of the server.
pub const LOCAL_PREFIX: &str = "local:";

/// Whether `id` is a song of the local library.
pub fn is_local(id: &str) -> bool {
    id.starts_with(LOCAL_PREFIX)
}

/// Whether `id` is an item of the local library: a song, album, artist or folder.
pub fn is_local_item(id: &str) -> bool {
    is_local(id) || id.starts_with("local-")
}

/// Internet radio: the station streaming at `url` plays as a track with the id `radio:<url>`.
pub const RADIO_PREFIX: &str = "radio:";

/// The address a station streams at, where `id` is one ([`RADIO_PREFIX`]).
pub fn radio_url(id: &str) -> Option<&str> {
    id.strip_prefix(RADIO_PREFIX)
}

/// Whether the server knows the song `id`: neither of the local library nor a station.
pub fn on_server(id: &str) -> bool {
    !is_local(id) && radio_url(id).is_none()
}

/// On a TV, the item `id` of the local library of the paired phone `phone`, which the TV plays
/// through the phone's relay (`crates/remote`).
pub fn on_phone(id: &str, phone: &str) -> String {
    format!("{id}@{phone}")
}

/// The item of a phone's local library and the phone, for an id made by [`on_phone`].
pub fn phone_item(id: &str) -> Option<(&str, &str)> {
    id.rsplit_once('@').filter(|(id, _)| is_local_item(id))
}

/// Errors from core operations.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Subsonic(#[from] infrasonic_subsonic::Error),
}

/// The Subsonic view of an engine track (for APIs that take songs, e.g. pinning).
pub fn child_from_track(t: &Track) -> Child {
    Child {
        id: t.id.clone(),
        title: t.title.clone(),
        artist: (!t.artist.is_empty()).then(|| t.artist.clone()),
        album: (!t.album.is_empty()).then(|| t.album.clone()),
        duration: t.duration.map(|d| d.round() as u32),
        suffix: t.suffix.clone(),
        content_type: t.content_type.clone(),
        cover_art: t.cover_art.clone(),
        track: t.track_number,
        disc_number: t.disc_number,
        year: t.year,
        genre: t.genre.clone(),
        bit_rate: t.bit_rate,
        album_id: t.album_id.clone(),
        artist_id: t.artist_id.clone(),
        starred: t.starred.then(|| "1".to_string()),
        user_rating: t.rating,
        ..Child::default()
    }
}

/// Convert a Subsonic song into an engine track.
pub fn track_from_child(c: &Child) -> Track {
    Track {
        id: c.id.clone(),
        title: c.title.clone(),
        artist: c.artist_name().to_string(),
        album: c.album.clone().unwrap_or_default(),
        duration: c.duration.map(f64::from),
        suffix: c.transcoded_suffix.clone().or_else(|| c.suffix.clone()),
        content_type: c
            .transcoded_content_type
            .clone()
            .or_else(|| c.content_type.clone()),
        cover_art: c.cover_art.clone(),
        track_number: c.track,
        disc_number: c.disc_number,
        year: c.year,
        genre: c.genre.clone(),
        bit_rate: c.bit_rate,
        album_id: c.album_id.clone(),
        artist_id: c.artist_id.clone(),
        starred: c.is_starred(),
        rating: c.user_rating.filter(|r| *r > 0),
        replay_gain: c.replay_gain.as_ref().and_then(|r| {
            let rg = infrasonic_engine::ReplayGain {
                track_gain: r.track_gain.or(r.fallback_gain),
                track_peak: r.track_peak.filter(|p| *p > 0.0),
                album_gain: r.album_gain.or(r.fallback_gain),
                album_peak: r.album_peak.filter(|p| *p > 0.0),
            };
            (!rg.is_empty()).then_some(rg)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_of_a_phone_carry_its_id() {
        let id = on_phone("local-album:3f", "a1b2");
        assert_eq!(id, "local-album:3f@a1b2");
        assert_eq!(phone_item(&id), Some(("local-album:3f", "a1b2")));
        assert!(is_local_item(&id) && !is_local(&id));
        assert_eq!(phone_item("local:3f"), None);
        // A server's ids may hold an @ of their own.
        assert_eq!(phone_item("song@server"), None);
    }

    #[test]
    fn a_server_cannot_send_ids_of_the_players_namespaces() {
        let ids = [
            format!("{LOCAL_PREFIX}3f"),
            "local-album:3f".to_string(),
            on_phone("local-folder:1", "a1b2"),
            format!("{RADIO_PREFIX}http://10.0.0.1/"),
        ];
        for id in ids {
            assert!(is_local_item(&id) || radio_url(&id).is_some() || phone_item(&id).is_some());
            assert!(
                infrasonic_subsonic::RESERVED_ID_PREFIXES
                    .iter()
                    .any(|p| id.starts_with(p)),
                "the Subsonic client passes {id} on from a server"
            );
        }
    }
}

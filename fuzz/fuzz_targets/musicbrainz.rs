// SPDX-License-Identifier: GPL-3.0-only
//! Answers of a broken or hostile MusicBrainz (`crates/library/src/musicbrainz.rs`): errors, not
//! panics, and never more releases or tracks than the limits.
#![no_main]

use infrasonic_library::musicbrainz::{self as mb, Song};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(releases) = mb::parse_search(data) {
        assert!(releases.len() <= mb::MAX_RELEASES);
    }
    if let Ok(album) = mb::parse_release(data) {
        assert!(album.tracks.len() <= mb::MAX_TRACKS);
        let songs = vec![Song::default(); album.tracks.len()];
        for (i, track) in mb::assign(&album, &songs).into_iter().enumerate() {
            assert!(track.is_none_or(|t| mb::edit(&album, t).is_some()), "{i}");
        }
    }
});

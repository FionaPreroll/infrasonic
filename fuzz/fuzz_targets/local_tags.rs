// SPDX-License-Identifier: GPL-3.0-only
//! Tags of broken or hostile music files in the local library (`crates/library/src/tags.rs`,
//! Matroska in `tags/matroska.rs`): errors, not panics, hangs or huge allocations.
#![no_main]

use std::io::Cursor;
use std::sync::Once;

use infrasonic_library::tags;
use libfuzzer_sys::fuzz_target;

/// File names for files whose format cannot be told from their content.
const NAMES: [&str; 9] = [
    "a", "a.mp3", "a.flac", "a.ogg", "a.opus", "a.m4a", "a.wav", "a.aac", "a.webm",
];

fuzz_target!(|data: &[u8]| {
    // tags.rs catches the panics of lofty and Symphonia; only those of this crate abort the run. libfuzzer-sys's
    // hook would abort on every panic, even a caught one.
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let caught = |l: &std::panic::Location| {
                l.file().contains("/lofty-") || l.file().contains("/symphonia-")
            };
            if !info.location().is_some_and(caught) {
                default(info);
                std::process::abort();
            }
        }));
    });
    let Some((&sel, body)) = data.split_first() else {
        return;
    };
    let name = NAMES[usize::from(sel) % NAMES.len()];
    if let Ok(t) = tags::read(Cursor::new(body), name) {
        for value in t.title.iter().chain(&t.artists).chain(&t.album).chain(&t.genres) {
            assert!(value.chars().count() <= 1024 && !value.trim().is_empty());
        }
        assert!(t.artists.len() <= 16 && t.genres.len() <= 16);
    }
    let _ = tags::picture(Cursor::new(body), name);
    let _ = tags::lyrics(Cursor::new(body), name);
});

// SPDX-License-Identifier: GPL-3.0-only
//! Writing tags into broken or hostile Matroska and WebM files (`crates/library/src/edit/
//! matroska.rs`): errors, not panics, hangs or huge allocations; what it writes reads back.
#![no_main]

use std::io::Cursor;
use std::sync::Once;

use infrasonic_library::edit::{self, Edit};
use infrasonic_library::tags;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Reading the tags catches Symphonia's panics; only those of this crate abort the run.
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !info
                .location()
                .is_some_and(|l| l.file().contains("/symphonia-"))
            {
                default(info);
                std::process::abort();
            }
        }));
    });
    let Some((&sel, body)) = data.split_first() else {
        return;
    };
    // Short and long titles: tags that fit where the old ones are, and tags that do not.
    let change = Edit {
        title: Some("Titel ".repeat(usize::from(sel) * 4)),
        track: Some(u32::from(sel)),
        compilation: Some(sel % 2 == 0),
        ..Edit::default()
    };
    let mut file = Cursor::new(body.to_vec());
    if edit::write_matroska(&mut file, &change).is_ok() {
        file.set_position(0);
        if let Ok(t) = tags::read(file, "a.webm") {
            assert!(t.title.is_some_and(|t| t.starts_with("Titel")) || sel == 0);
        }
    }
});

// SPDX-License-Identifier: GPL-3.0-only
//! A ZIP archive of presets as the web player reads one the user picked (`crates/visualizer/src/archive.rs`):
//! opened, and every entry read within the bound the visualizer uses for presets. No panics, no allocation beyond
//! the archive's bounds.
#![no_main]

use libfuzzer_sys::fuzz_target;

// The module stands on its own, so the target need not build wgpu and Lactea.
#[path = "../../crates/visualizer/src/archive.rs"]
#[allow(dead_code)]
mod archive;

fuzz_target!(|data: &[u8]| {
    let Ok(a) = archive::Archive::open(Box::new(data.to_vec())) else {
        return;
    };
    for i in 0..a.len() {
        let _ = a.read(i, 1 << 20);
    }
});

// SPDX-License-Identifier: GPL-3.0-only
//! The infrasonic web player. Three WebAssembly programs come from this crate: the page
//! (`src/bin/web.rs`, Leptos), the audio worker (`src/bin/worker.rs`) that runs the engine in
//! pump mode and feeds an AudioWorklet, and the visualizer worker (`src/bin/visualizer.rs`) that
//! renders MilkDrop presets with WebGPU. They talk through [`protocol`].

#[cfg(target_arch = "wasm32")]
pub mod archives;
pub mod i18n;
pub mod protocol;
pub mod sources;
pub mod store;

#[cfg(target_arch = "wasm32")]
pub mod js;
#[cfg(target_arch = "wasm32")]
pub mod ui;
#[cfg(target_arch = "wasm32")]
pub mod vis_worker;
#[cfg(target_arch = "wasm32")]
pub mod worker;

/// `s` without control characters and the characters that turn the direction of the text, for
/// the places outside the page that show a server's names: the window title and the system's
/// media controls. Firefox and WebKit pass them on as they are.
pub fn plain(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn plain_drops_control_and_direction_characters() {
        assert_eq!(
            super::plain("a\u{1b}]0;x\u{7}b\u{1b}[2J\u{202e}c\u{9b}d · é"),
            "a]0;xb[2Jcd · é"
        );
    }
}

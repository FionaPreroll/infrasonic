// SPDX-License-Identifier: GPL-3.0-only
//! The infrasonic terminal player. The binary in `main.rs` is a thin wrapper; the pieces live
//! here so that tests can drive the UI headless.

pub mod i18n;

pub mod app;
pub mod cli;
pub mod cover;
pub mod entry;
pub mod keys;
pub mod list;
pub mod logging;
pub mod media;
pub mod pages;
pub mod palette;
pub mod setup;
pub mod theme;
mod tokens;
pub mod ui;

pub use app::{App, Msg, View};

/// `text` as it may go to the terminal outside the UI (before it starts, after it ends): without
/// control characters, which a server could put into an error message to send the terminal
/// escape sequences (its title, the clipboard, links), and without the marks that turn text
/// around (bidi controls), which could make a name read as another. Line breaks stay.
pub fn plain(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' => c,
            c if c.is_control() || is_bidi_control(c) => '\u{fffd}',
            c => c,
        })
        .collect()
}

/// The characters that change the direction of the text after them.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    #[test]
    fn plain_text_has_no_escape_sequences() {
        let hostile =
            "server error 40: \u{1b}]52;c;cHduZWQ=\u{7}\u{1b}[2J\u{9b}31m\u{7f}bad\r\nnext";
        let shown = super::plain(hostile);
        assert!(
            !shown.chars().any(|c| c.is_control() && c != '\n'),
            "{shown:?}"
        );
        assert!(shown.starts_with("server error 40: "));
        assert!(shown.ends_with("bad\u{fffd}\nnext"));
        assert_eq!(
            super::plain("a\u{202e}exe.mp3\u{2066}b"),
            "a\u{fffd}exe.mp3\u{fffd}b"
        );
    }
}

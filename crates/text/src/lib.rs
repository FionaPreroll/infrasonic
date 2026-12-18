// SPDX-License-Identifier: GPL-3.0-only
//! Text that comes from outside (a server's names and error messages, the tags of a file, the
//! name of another device) made safe to show. Every place that shows or prints such text cleans
//! it here, so that all players keep out the same characters.
//!
//! ```
//! assert_eq!(infrasonic_text::line("a\u{1b}[2J\u{202e}b", 100), "a[2Jb");
//! assert_eq!(infrasonic_text::lines("one\r\ntwo", 100), "one\ntwo");
//! ```

/// Whether `c` is kept out of text that is shown:
///
/// - control characters, which a terminal takes as commands (its title, the clipboard, links);
/// - the marks that turn the direction of the text after them, which can make a name read as
///   another (`song\u{202e}3pm.exe` shows as `songexe.mp3`);
/// - the line and paragraph separators, which break a line where none is expected, and the
///   byte order mark, which is invisible.
///
/// Joiners stay: emoji and some scripts need them.
pub fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{61c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{feff}'
        )
}

/// `text` as one line, at most `max_chars` characters long: the hidden characters
/// ([`is_hidden`]) left out, those that break or space a line (tabs, line breaks) as a space.
pub fn line(text: &str, max_chars: usize) -> String {
    clean(text, max_chars, false)
}

/// `text` as lines, at most `max_chars` characters long: like [`line`], but line breaks stay,
/// `\r\n` as `\n`.
pub fn lines(text: &str, max_chars: usize) -> String {
    clean(text, max_chars, true)
}

fn clean(text: &str, max_chars: usize, breaks: bool) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' if breaks => Some(c),
            '\r' if breaks => None,
            c if is_hidden(c) => c.is_whitespace().then_some(' '),
            c => Some(c),
        })
        .take(max_chars)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_characters() {
        let hidden = [
            '\0', '\u{7}', '\t', '\n', '\r', '\u{1b}', '\u{7f}', '\u{85}', '\u{9b}', '\u{61c}',
            '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}',
            '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', '\u{2028}', '\u{2029}', '\u{feff}',
        ];
        for c in hidden {
            assert!(is_hidden(c), "{:04x}", u32::from(c));
        }
        // Joiners (emoji, Persian), letters of right-to-left scripts, other spaces.
        let shown = [
            'a', ' ', '\u{a0}', '\u{200c}', '\u{200d}', 'é', 'ß', 'א', 'ب', '日', '🎵', '\u{fffd}',
        ];
        for c in shown {
            assert!(!is_hidden(c), "{:04x}", u32::from(c));
        }
    }

    #[test]
    fn cleans_by_table() {
        // (outside, as one line, as lines)
        let table = [
            ("plain", "plain", "plain"),
            ("", "", ""),
            // A terminal's title, the clipboard, clearing the screen, an 8-bit escape.
            (
                "a\u{1b}]0;x\u{7}b\u{1b}[2J\u{9b}31mc",
                "a]0;xb[2J31mc",
                "a]0;xb[2J31mc",
            ),
            // A file name turned around, and an isolate that never closes.
            ("song\u{202e}3pm.exe", "song3pm.exe", "song3pm.exe"),
            ("a\u{2067}b\u{200f}", "ab", "ab"),
            // Breaks and tabs.
            ("one\r\ntwo\tthree", "one  two three", "one\ntwo three"),
            ("one\u{2028}two", "one two", "one two"),
            ("\u{feff}[00:01]la", "[00:01]la", "[00:01]la"),
            // What stays: scripts written from right to left, emoji with joiners.
            (
                "שלום 👩\u{200d}💻",
                "שלום 👩\u{200d}💻",
                "שלום 👩\u{200d}💻",
            ),
        ];
        for (outside, one, several) in table {
            assert_eq!(line(outside, usize::MAX), one, "{outside:?}");
            assert_eq!(lines(outside, usize::MAX), several, "{outside:?}");
        }
    }

    #[test]
    fn counts_what_it_keeps() {
        assert_eq!(line("\u{1b}\u{1b}abcdef", 3), "abc");
        assert_eq!(line(&"é".repeat(10), 4), "éééé");
        assert_eq!(lines("a\r\nb", 2), "a\n");
    }
}

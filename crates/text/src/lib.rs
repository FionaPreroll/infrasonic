// SPDX-License-Identifier: GPL-3.0-only
//! Text that comes from outside (a server's names and error messages, the tags of a file, the
//! name of another device) made safe to show, by one rule for all players. The Subsonic client's
//! error messages, the local library's tags and lyrics, what the terminal player, the headless
//! player and the web player's window title print, and the names and song texts phones and TVs
//! send each other are cleaned here.
//!
//! ```
//! assert_eq!(infrasonic_text::line("a\u{1b}[2J\u{202e}b", 100), "a[2Jb");
//! assert_eq!(infrasonic_text::lines("one\r\ntwo", 100), "one\ntwo");
//! ```

/// Whether `c` is kept out of text that is shown:
///
/// - control characters, which a terminal takes as commands (its title, the clipboard, links);
/// - the embeddings, overrides and isolates, which turn the direction of the text after them
///   and can make a name read as another (`song\u{202e}3pm.exe` shows as `songexe.mp3`);
/// - the line and paragraph separators, which break a line where none is expected;
/// - the byte order mark, a leftover of how a file was saved (U+2060 took over its other use).
///
/// What stays: the direction marks U+200E, U+200F and U+061C, which right-to-left lyrics and
/// titles use on purpose for mixed lines and which cannot turn letters around; the joiners, which
/// emoji and some scripts need; the zero width space, the word joiner and the soft hyphen, which
/// break or join words. They are invisible, but so is the difference between many letters that
/// look alike; that is not what this function is for.
pub fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}' | '\u{feff}'
        )
}

/// `text` as one line, at most `max_chars` characters long: the hidden characters
/// ([`is_hidden`]) left out, those that break or space a line (tabs, line breaks) as a space.
pub fn line(text: &str, max_chars: usize) -> String {
    clean(text, max_chars, false)
}

/// `text` as lines, at most `max_chars` characters long: like [`line`], but line breaks stay as
/// `\n`, also `\r\n`, a `\r` alone (older Macs) and the line and paragraph separators.
pub fn lines(text: &str, max_chars: usize) -> String {
    clean(text, max_chars, true)
}

fn clean(text: &str, max_chars: usize, breaks: bool) -> String {
    let mut chars = text.chars().peekable();
    std::iter::from_fn(|| {
        loop {
            match chars.next()? {
                '\n' if breaks => return Some('\n'),
                '\r' if breaks && chars.peek() != Some(&'\n') => return Some('\n'),
                '\r' if breaks => {}
                '\u{2028}' | '\u{2029}' if breaks => return Some('\n'),
                c if is_hidden(c) => {
                    if c.is_whitespace() {
                        return Some(' ');
                    }
                }
                c => return Some(c),
            }
        }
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
            '\0', '\u{7}', '\t', '\n', '\r', '\u{1b}', '\u{7f}', '\u{85}', '\u{9b}', '\u{202a}',
            '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}',
            '\u{2069}', '\u{2028}', '\u{2029}', '\u{feff}',
        ];
        for c in hidden {
            assert!(is_hidden(c), "{:04x}", u32::from(c));
        }
        // Direction marks, joiners (emoji, Persian), letters of right-to-left scripts, other
        // spaces, what breaks or joins words.
        let shown = [
            'a', ' ', '\u{a0}', '\u{200e}', '\u{200f}', '\u{61c}', '\u{200c}', '\u{200d}', 'é',
            'ß', 'א', 'ب', '日', '🎵', '\u{fffd}', '\u{200b}', '\u{2060}', '\u{ad}',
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
            ("a\u{2067}b\u{2069}c", "abc", "abc"),
            // Marks that right-to-left lines use on purpose stay.
            (
                "שיר\u{200f} (Live)",
                "שיר\u{200f} (Live)",
                "שיר\u{200f} (Live)",
            ),
            // Breaks and tabs.
            ("one\r\ntwo\tthree", "one  two three", "one\ntwo three"),
            (
                "one\rtwo\r\r\nthree",
                "one two   three",
                "one\ntwo\n\nthree",
            ),
            (
                "one\u{2028}two\u{2029}three",
                "one two three",
                "one\ntwo\nthree",
            ),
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

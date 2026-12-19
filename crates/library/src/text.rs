// SPDX-License-Identifier: GPL-3.0-only
//! Text from tags and file names: cleaning, comparing, sorting and splitting credits.

use std::borrow::Cow;
use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

/// The longest value kept of a tag, in characters.
pub(crate) const MAX_VALUE_CHARS: usize = 1024;

/// A tag value as it is shown: mojibake repaired, then one line without the characters
/// [`infrasonic_text::is_hidden`] keeps out, trimmed, at most [`MAX_VALUE_CHARS`] long. `None` if
/// nothing is left. Repaired first, because UTF-8 read as Latin-1 carries characters that the
/// cleaning drops (`Ã\u{84}` is "Ä"), and the repair can bring back one it keeps out (a byte
/// order mark).
pub(crate) fn clean(raw: &str) -> Option<String> {
    // Hidden characters above U+00FF are never part of mojibake, but would stop its repair: out
    // before it, a line or paragraph separator as a space, as `line` keeps it.
    let raw: String = raw
        .chars()
        .filter_map(|c| {
            if u32::from(c) <= 0xFF || !infrasonic_text::is_hidden(c) {
                Some(c)
            } else {
                c.is_whitespace().then_some(' ')
            }
        })
        .collect();
    let text = infrasonic_text::line(&fix_mojibake(&raw), MAX_VALUE_CHARS);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// UTF-8 that was read as Latin-1 somewhere (`MotÃ¶rhead`) turned back into what was meant
/// (`Motörhead`). Text that does not decode that way is left as it is.
pub fn fix_mojibake(text: &str) -> Cow<'_, str> {
    // Mojibake of UTF-8 always has a lead byte (À–ÿ) followed by a continuation byte (0x80–0xBF).
    let suspicious = text
        .chars()
        .zip(text.chars().skip(1))
        .any(|(a, b)| ('\u{C2}'..='\u{F4}').contains(&a) && ('\u{80}'..='\u{BF}').contains(&b));
    if !suspicious || text.chars().any(|c| u32::from(c) > 0xFF) {
        return Cow::Borrowed(text);
    }
    let bytes: Vec<u8> = text.chars().map(|c| u32::from(c) as u8).collect();
    match String::from_utf8(bytes) {
        Ok(fixed) => Cow::Owned(fixed),
        Err(_) => Cow::Borrowed(text),
    }
}

/// The form two names are compared in: the same Unicode form, lower case, single spaces.
/// "AC/DC", "ac/dc " and "AC/DC" in decomposed Unicode are one key.
pub fn key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.nfc().collect::<String>().split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().flat_map(char::to_lowercase));
    }
    out
}

/// The form names are sorted by: like [`key`], without accents and without a leading "The ".
pub fn sort_key(text: &str) -> String {
    let plain: String = key(text).nfd().filter(|c| !is_combining_mark(*c)).collect();
    match plain.strip_prefix("the ") {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => plain,
    }
}

/// Compare names as people expect: by [`sort_key`], numbers by their value ("CD 2" before
/// "CD 10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    NaturalKey::new(a).cmp(&NaturalKey::new(b))
}

/// A name's [`sort_key`], ordered like [`natural_cmp`]: for sorting with
/// `sort_by_cached_key`, which makes the key once per name instead of twice per comparison.
#[derive(Debug, Clone)]
pub struct NaturalKey(String);

impl NaturalKey {
    pub fn new(name: &str) -> Self {
        Self(sort_key(name))
    }
}

impl Ord for NaturalKey {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_keys(&self.0, &other.0)
    }
}

impl PartialOrd for NaturalKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for NaturalKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for NaturalKey {}

fn compare_keys(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let n = take_number(&mut a);
                let m = take_number(&mut b);
                let by_value = n
                    .trim_start_matches('0')
                    .len()
                    .cmp(&m.trim_start_matches('0').len());
                let ord =
                    by_value.then_with(|| n.trim_start_matches('0').cmp(m.trim_start_matches('0')));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut n = String::new();
    while let Some(c) = chars.next_if(char::is_ascii_digit) {
        n.push(c);
    }
    n
}

/// Who a credit names: the main part and the guests after "feat.", "ft." or "featuring".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credit {
    pub main: String,
    pub guests: Vec<String>,
}

const FEATURING: &[&str] = &[" featuring ", " feat. ", " feat ", " ft. ", " ft "];
/// Between artists who share a credit: "A & B", "A, B", "A x B".
const JOINERS: &[&str] = &[" & ", ", ", " / ", " x ", " vs. ", " vs ", " + "];

/// Split a credit into the main artist and the guests named with "feat." and the like, also in
/// brackets: "A feat. B & C" and "A (ft. B)" both have A as the main artist.
pub fn split_featuring(credit: &str) -> Credit {
    // Brackets as spaces: "A (feat. B)" is found like "A feat. B".
    let lower = credit.to_lowercase().replace(['(', '['], " ");
    // Lower case can change byte lengths (e.g. "İ"); then the credit stays whole.
    if lower.len() == credit.len() {
        for word in FEATURING {
            let Some(at) = lower.find(word) else { continue };
            let main = credit[..at]
                .trim_end()
                .trim_end_matches(['(', '['])
                .trim_end();
            let rest = credit[at + word.len()..]
                .trim()
                .trim_end_matches([')', ']']);
            if main.is_empty() {
                break;
            }
            let mut guests = Vec::new();
            for guest in split_joined(rest) {
                guests.push(guest.to_string());
            }
            return Credit {
                main: main.to_string(),
                guests,
            };
        }
    }
    Credit {
        main: credit.trim().to_string(),
        guests: Vec::new(),
    }
}

/// The names in "A & B, C".
pub fn split_joined(credit: &str) -> Vec<&str> {
    let mut parts = vec![credit];
    for joiner in JOINERS {
        parts = parts
            .into_iter()
            .flat_map(|p| p.split(joiner))
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
    }
    parts
}

/// The first joined name of a credit and the rest: "A & B" is `("A", ["B"])`. `None` if there
/// is nothing to split.
pub(crate) fn first_of_joined(credit: &str) -> Option<(&str, Vec<&str>)> {
    let mut parts = split_joined(credit);
    if parts.len() < 2 {
        return None;
    }
    let first = parts.remove(0);
    Some((first, parts))
}

/// Album artists that mean a compilation.
pub(crate) fn means_various(name: &str) -> bool {
    matches!(
        key(name).as_str(),
        "various artists"
            | "various"
            | "va"
            | "v.a."
            | "v. a."
            | "v/a"
            | "verschiedene"
            | "verschiedene interpreten"
            | "verschiedene künstler"
            | "diverse"
            | "diverse interpreten"
            | "artistes divers"
            | "varios artistas"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_values() {
        // (tag value, as shown)
        let table = [
            ("  Title\u{0}\n ", Some("Title")),
            (" \t", None),
            ("Line\none\tand two", Some("Line one and two")),
            // Turned around by an override or an isolate: not any more.
            ("song\u{202e}3pm.exe", Some("song3pm.exe")),
            ("a\u{2067}b", Some("ab")),
            ("שיר\u{200f} (Live)", Some("שיר\u{200f} (Live)")),
            // Mojibake whose second byte is a control character, repaired before cleaning.
            ("Ã\u{84}rzte", Some("Ärzte")),
            ("StraÃ\u{9f}e", Some("Straße")),
            ("Ã\u{85}se", Some("Åse")),
            ("Ð\u{9c}Ð¾Ñ\u{81}ÐºÐ²Ð°", Some("Москва")),
            // A byte order mark read as Latin-1: repaired, then kept out.
            ("\u{ef}\u{bb}\u{bf}Song", Some("Song")),
            ("\u{ef}\u{bb}\u{bf}", None),
            // A hidden character beside mojibake does not stop the repair.
            ("\u{feff}MotÃ¶rhead", Some("Motörhead")),
            ("\u{202e}Ã\u{84}rzte", Some("Ärzte")),
            ("one\u{2028}Mot\u{c3}\u{b6}rhead", Some("one Motörhead")),
            ("Artist A\u{2029}Artist B", Some("Artist A Artist B")),
        ];
        for (raw, shown) in table {
            assert_eq!(clean(raw).as_deref(), shown, "{raw:?}");
        }
        assert_eq!(
            clean(&"a".repeat(5000)).map(|s| s.len()),
            Some(MAX_VALUE_CHARS)
        );
    }

    #[test]
    fn repairs_mojibake() {
        assert_eq!(fix_mojibake("MotÃ¶rhead"), "Motörhead");
        assert_eq!(fix_mojibake("BeyoncÃ©"), "Beyoncé");
        assert_eq!(fix_mojibake("Motörhead"), "Motörhead");
        // Latin-1 text that happens to look like a lead byte stays.
        assert_eq!(fix_mojibake("Ã la carte"), "Ã la carte");
        assert_eq!(fix_mojibake("Ã¶ and €"), "Ã¶ and €");
    }

    #[test]
    fn keys_ignore_case_spaces_and_unicode_form() {
        assert_eq!(key("  AC/DC  Live "), "ac/dc live");
        assert_eq!(key("Beyonce\u{301}"), key("Beyoncé"));
        assert_eq!(sort_key("The Beatles"), "beatles");
        assert_eq!(sort_key("Ärzte"), "arzte");
        assert_eq!(sort_key("The"), "the");
    }

    #[test]
    fn sorts_numbers_by_value() {
        let mut names = vec!["CD 10", "cd 2", "CD 1", "Album", "the Zebra"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["Album", "CD 1", "cd 2", "CD 10", "the Zebra"]);
        assert_eq!(natural_cmp("Track 02", "Track 2"), Ordering::Equal);
        // the same order with the key made once per name
        names.reverse();
        names.sort_by_cached_key(|n| NaturalKey::new(n));
        assert_eq!(names, ["Album", "CD 1", "cd 2", "CD 10", "the Zebra"]);
    }

    #[test]
    fn splits_featured_artists() {
        let c = split_featuring("Ada feat. Bo & Cleo");
        assert_eq!(c.main, "Ada");
        assert_eq!(c.guests, ["Bo", "Cleo"]);
        let c = split_featuring("Ada (Ft. Bo)");
        assert_eq!(
            (c.main.as_str(), c.guests.as_slice()),
            ("Ada", &["Bo".to_string()][..])
        );
        let c = split_featuring("Ada Featuring Bo");
        assert_eq!(c.main, "Ada");
        assert_eq!(split_featuring("Swift").main, "Swift");
        assert_eq!(split_featuring("feat. Bo").main, "feat. Bo");
        assert_eq!(split_joined("A & B, C x D"), ["A", "B", "C", "D"]);
        assert_eq!(
            first_of_joined("Earth, Wind & Fire"),
            Some(("Earth", vec!["Wind", "Fire"]))
        );
        assert_eq!(first_of_joined("Solo"), None);
    }

    #[test]
    fn knows_various_artists() {
        assert!(means_various("Various Artists"));
        assert!(means_various("VA"));
        assert!(means_various("verschiedene Interpreten"));
        assert!(!means_various("Vanessa"));
    }
}

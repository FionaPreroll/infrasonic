// SPDX-License-Identifier: GPL-3.0-only
//! Tags from file names, by patterns such as `%track% - %artist% - %title%`. The fields are
//! `%title%`, `%artist%`, `%album%`, `%track%`, `%disc%` and `%year%`; `%_%` skips a part.

use crate::edit::Edit;
use crate::text::clean;

/// The patterns [`suggest`] tries, the most specific first.
pub const PATTERNS: &[&str] = &[
    "%track% - %artist% - %title%",
    "%track%. %artist% - %title%",
    "%track% - %title%",
    "%track%. %title%",
    "%track% %title%",
    "%artist% - %title%",
    "%title%",
];

/// The longest pattern taken, in characters, and the most fields in it: patterns are typed by
/// the user, and matching tries the places of every field.
const MAX_PATTERN: usize = 200;
const MAX_FIELDS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Artist,
    Album,
    Track,
    Disc,
    Year,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    Field(Field),
}

fn parts(pattern: &str) -> Option<Vec<Part>> {
    if pattern.chars().count() > MAX_PATTERN {
        return None;
    }
    let mut out = Vec::new();
    let mut rest = pattern;
    while !rest.is_empty() {
        let field = [
            ("%title%", Field::Title),
            ("%artist%", Field::Artist),
            ("%album%", Field::Album),
            ("%track%", Field::Track),
            ("%disc%", Field::Disc),
            ("%year%", Field::Year),
            ("%_%", Field::Skip),
        ]
        .into_iter()
        .find(|(name, _)| rest.starts_with(name));
        if let Some((name, field)) = field {
            // Two fields in a row cannot be told apart.
            if matches!(out.last(), Some(Part::Field(_))) {
                return None;
            }
            out.push(Part::Field(field));
            rest = &rest[name.len()..];
        } else {
            let c = rest.chars().next()?;
            match out.last_mut() {
                Some(Part::Text(t)) => t.push(c),
                _ => out.push(Part::Text(c.to_string())),
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    let fields = out.iter().filter(|p| matches!(p, Part::Field(_))).count();
    (1..=MAX_FIELDS).contains(&fields).then_some(out)
}

/// The fields `pattern` finds in a file name (without its extension); `None` if it does not
/// fit. A field takes as little as it can, the last one the rest.
pub fn parse(pattern: &str, file_name: &str) -> Option<Edit> {
    let parts = parts(pattern)?;
    let stem = file_name
        .rsplit('/')
        .next()
        .unwrap_or(file_name)
        .rsplit_once('.')
        .map_or(file_name, |(s, _)| s);
    let mut found = Vec::new();
    if !matches(&parts, stem, &mut found) {
        return None;
    }
    let mut edit = Edit::default();
    for (field, value) in found {
        let number = || value.parse::<u32>().ok().filter(|n| *n > 0);
        match field {
            Field::Title => edit.title = clean(value),
            Field::Artist => edit.artist = clean(value),
            Field::Album => edit.album = clean(value),
            Field::Track => edit.track = number(),
            Field::Disc => edit.disc = number(),
            Field::Year => edit.year = value.parse().ok(),
            Field::Skip => {}
        }
    }
    Some(edit)
}

fn matches<'a>(parts: &[Part], rest: &'a str, found: &mut Vec<(Field, &'a str)>) -> bool {
    let Some((first, others)) = parts.split_first() else {
        return rest.is_empty();
    };
    match first {
        Part::Text(t) => rest
            .strip_prefix(t.as_str())
            .is_some_and(|rest| matches(others, rest, found)),
        Part::Field(field) => {
            // The ends this field can have: before each place the next text starts, or the end.
            let ends: Vec<usize> = match others.first() {
                Some(Part::Text(t)) => rest.match_indices(t.as_str()).map(|(i, _)| i).collect(),
                _ => vec![rest.len()],
            };
            for end in ends {
                let value = &rest[..end];
                if !fits(*field, value) {
                    continue;
                }
                found.push((*field, value));
                if matches(others, &rest[end..], found) {
                    return true;
                }
                found.pop();
            }
            false
        }
    }
}

fn fits(field: Field, value: &str) -> bool {
    let digits = !value.is_empty() && value.len() <= 4 && value.bytes().all(|b| b.is_ascii_digit());
    match field {
        Field::Track | Field::Disc => digits,
        Field::Year => digits && value.len() == 4,
        _ => !value.trim().is_empty(),
    }
}

/// The first of [`PATTERNS`] that fits every name.
pub fn suggest<'a>(names: impl IntoIterator<Item = &'a str> + Clone) -> &'static str {
    PATTERNS
        .iter()
        .find(|p| names.clone().into_iter().all(|n| parse(p, n).is_some()))
        .copied()
        .unwrap_or("%title%")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pattern: &str, name: &str) -> Option<(Option<u32>, Option<String>, Option<String>)> {
        parse(pattern, name).map(|e| (e.track, e.artist, e.title))
    }

    #[test]
    fn reads_names() {
        assert_eq!(
            fields(
                "%track% - %artist% - %title%",
                "03 - Ada Sine - Low - Remix.mp3"
            ),
            Some((Some(3), Some("Ada Sine".into()), Some("Low - Remix".into())))
        );
        assert_eq!(
            fields("%track%. %title%", "Music/7. Seven.flac"),
            Some((Some(7), None, Some("Seven".into())))
        );
        assert_eq!(fields("%track% - %title%", "Intro.mp3"), None);
        assert_eq!(
            fields("%title%", "Intro.mp3"),
            Some((None, None, Some("Intro".into())))
        );
        let e = parse("%year% - %album%/%_%", "1997 - Waves/x").unwrap();
        assert_eq!((e.year, e.album.as_deref()), (Some(1997), Some("Waves")));
    }

    #[test]
    fn refuses_patterns_it_cannot_follow() {
        assert_eq!(parse("%artist%%title%", "a.mp3"), None);
        assert_eq!(parse("no fields", "no fields.mp3"), None);
        assert_eq!(parse(&"%_%-".repeat(100), "x.mp3"), None);
        assert_eq!(parse(&"%_%-".repeat(9), "a-a-a-a-a-a-a-a-a-.mp3"), None);
    }

    #[test]
    fn suggests_what_fits_all() {
        assert_eq!(
            suggest(["01 - Ada - One.mp3", "02 - Bo - Two.mp3"]),
            PATTERNS[0]
        );
        assert_eq!(
            suggest(["01 - One.mp3", "02 - Two.mp3"]),
            "%track% - %title%"
        );
        assert_eq!(
            suggest(["Ada - One.mp3", "01 - Two.mp3"]),
            "%artist% - %title%"
        );
        assert_eq!(suggest(["One.mp3"]), "%title%");
    }
}

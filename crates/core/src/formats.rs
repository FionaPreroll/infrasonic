// SPDX-License-Identifier: GPL-3.0-only
//! An album the server holds in several formats (FLAC, MP3 V0, MP3 V2 …) lists each song once per format, in the
//! order of its tracks, so that it would play every song several times in a row. [`formats`] tells the formats
//! apart, for a player to show and play one after the other.
//!
//! Songs are the same when they have the same disc, track and title. Among the copies of one song, those of the same
//! kind of file (`suffix`) are told apart by their bit rate: of one recording, MP3 V0 always has more than MP3 V2,
//! whatever the song's own rate. An album counts as several formats only where most of its songs are there more
//! than once, and at least two formats hold most of them; an album of FLAC and MP3 songs that are all different
//! stays as it is.

use std::collections::HashMap;

use infrasonic_subsonic::Child;

/// One format of an album: its name and its songs, as indices into the album's songs, in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    /// The kind of file, and for lossy ones the bit rate on average: `FLAC`, `MP3 · 245 kbps`.
    pub name: String,
    pub songs: Vec<usize>,
}

/// Kinds of file that keep all of the sound, which come first.
const LOSSLESS: [&str; 9] = [
    "flac", "alac", "wav", "aif", "aiff", "ape", "wv", "dsf", "dff",
];

/// The formats of an album's songs, the lossless ones first, then by bit rate; none for an album in one format.
pub fn formats(songs: &[Child]) -> Vec<Format> {
    let kind = |s: &Child| s.suffix.as_deref().unwrap_or_default().to_lowercase();
    // The copies of each song, in the order they come.
    let mut slots: Vec<Vec<usize>> = Vec::new();
    let mut slot_of = HashMap::new();
    for (i, s) in songs.iter().enumerate() {
        let key = (s.disc_number, s.track, s.title.trim().to_lowercase());
        let slot = *slot_of.entry(key).or_insert_with(|| {
            slots.push(Vec::new());
            slots.len() - 1
        });
        slots[slot].push(i);
    }
    let repeated = slots.iter().filter(|s| s.len() > 1).count();
    if repeated * 2 < slots.len() {
        return Vec::new();
    }
    // A format is a kind of file and a place among the song's copies of that kind, by bit rate.
    let mut copies: HashMap<(String, usize), Vec<usize>> = HashMap::new();
    for slot in &slots {
        let mut by_rate = slot.clone();
        by_rate.sort_by_key(|&i| std::cmp::Reverse(songs[i].bit_rate.unwrap_or(0)));
        let mut seen: HashMap<String, usize> = HashMap::new();
        for i in by_rate {
            let place = seen.entry(kind(&songs[i])).or_default();
            copies.entry((kind(&songs[i]), *place)).or_default().push(i);
            *place += 1;
        }
    }
    let most = |c: &[usize]| c.len() * 2 >= slots.len();
    if copies.values().filter(|c| most(c)).count() < 2 {
        return Vec::new();
    }
    let mut formats: Vec<(bool, bool, u32, Format)> = copies
        .iter()
        .map(|((kind, _), members)| {
            let mut members = members.clone();
            members.sort_unstable();
            let rates: Vec<u32> = members.iter().filter_map(|&i| songs[i].bit_rate).collect();
            let rate = rates.iter().sum::<u32>() / (rates.len() as u32).max(1);
            let lossless = LOSSLESS.contains(&kind.as_str());
            let mut name = if kind.is_empty() {
                "?".to_string()
            } else {
                kind.to_uppercase()
            };
            if !lossless && rate > 0 {
                name = format!("{name} · {rate} kbps");
            }
            (
                !most(&members),
                !lossless,
                u32::MAX - rate,
                Format {
                    name,
                    songs: members,
                },
            )
        })
        .collect();
    formats.sort_by(|a, b| (a.0, a.1, a.2, a.3.songs[0]).cmp(&(b.0, b.1, b.2, b.3.songs[0])));
    formats.into_iter().map(|(.., f)| f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(track: u32, title: &str, suffix: &str, rate: u32) -> Child {
        Child {
            id: format!("{suffix}{rate}-{track}"),
            title: title.into(),
            track: Some(track),
            suffix: Some(suffix.into()),
            bit_rate: Some(rate),
            ..Child::default()
        }
    }

    fn names(songs: &[Child]) -> Vec<(String, Vec<usize>)> {
        formats(songs)
            .into_iter()
            .map(|f| (f.name, f.songs))
            .collect()
    }

    #[test]
    fn several_formats_come_apart_by_kind_and_rate() {
        // As the server lists them: by track, each in FLAC, MP3 V2 and MP3 V0, whose rates vary from song to song.
        let songs = [
            song(1, "Chillout", "flac", 900),
            song(1, "Chillout", "mp3", 190),
            song(1, "Chillout", "mp3", 250),
            song(2, "Future Dub", "mp3", 230),
            song(2, "Future Dub", "flac", 1000),
            song(2, "Future Dub", "mp3", 170),
            song(3, "Lost in the Echo", "flac", 950),
            song(3, "Lost in the Echo", "mp3", 260),
            song(3, "lost in the echo ", "mp3", 200),
        ];
        assert_eq!(
            names(&songs),
            [
                ("FLAC".to_string(), vec![0, 4, 6]),
                ("MP3 · 246 kbps".to_string(), vec![2, 3, 7]),
                ("MP3 · 186 kbps".to_string(), vec![1, 5, 8]),
            ]
        );
    }

    #[test]
    fn one_format_or_different_songs_stay_as_they_are() {
        let one = [song(1, "A", "flac", 900), song(2, "B", "flac", 900)];
        assert_eq!(names(&one), []);
        let mixed = [song(1, "A", "flac", 900), song(2, "B", "mp3", 320)];
        assert_eq!(names(&mixed), []);
    }

    #[test]
    fn a_song_of_one_format_alone_joins_it_and_a_stray_one_comes_last() {
        let songs = [
            song(1, "A", "flac", 900),
            song(1, "A", "mp3", 320),
            song(2, "B", "flac", 900),
            song(2, "B", "mp3", 320),
            // A bonus track only in FLAC, and one song of the MP3s as Ogg.
            song(3, "Bonus", "flac", 900),
            song(4, "C", "flac", 900),
            song(4, "C", "ogg", 256),
        ];
        assert_eq!(
            names(&songs),
            [
                ("FLAC".to_string(), vec![0, 2, 4, 5]),
                ("MP3 · 320 kbps".to_string(), vec![1, 3]),
                ("OGG · 256 kbps".to_string(), vec![6]),
            ]
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! What the place of a file says when its tags say nothing: `Artist/Album (1997)/CD2/03 - Title.mp3`.

/// Values read from the path of a song, relative to its folder in the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FromPath {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<i32>,
    /// The folder the album lives in: the song's folder, or the one above a `CD2` folder. Empty
    /// for songs directly in a library folder.
    pub album_dir: String,
}

/// Read a relative path such as `Artist/Album (1997)/CD2/03 - Title.mp3`.
pub fn from_path(path: &str) -> FromPath {
    let mut dirs: Vec<&str> = path.split('/').filter(|d| !d.is_empty()).collect();
    let file = dirs.pop().unwrap_or_default();
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);

    let mut out = FromPath::default();
    if let Some(n) = dirs.last().and_then(|d| disc_folder(d)) {
        out.disc = Some(n);
        dirs.pop();
    }
    out.album_dir = dirs.join("/");

    let (track, rest) = leading_track(stem);
    out.track = track;
    let parts: Vec<&str> = rest
        .split(" - ")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    match parts.as_slice() {
        [artist, .., title] => {
            out.artist = Some((*artist).to_string());
            out.title = (*title).to_string();
        }
        [title] => out.title = (*title).to_string(),
        [] => out.title = stem.trim().to_string(),
    }

    if let Some(folder) = dirs.last() {
        let (name, year) = strip_year(folder);
        out.year = year;
        // "Artist - Album" as the folder name.
        match name.split_once(" - ") {
            Some((artist, album)) if !artist.trim().is_empty() && !album.trim().is_empty() => {
                let (album, year) = strip_year(album);
                out.year = out.year.or(year);
                out.album = Some(album.trim().to_string());
                out.artist = out
                    .artist
                    .take()
                    .or_else(|| Some(artist.trim().to_string()));
            }
            _ => out.album = Some(name.trim().to_string()).filter(|a| !a.is_empty()),
        }
        if out.artist.is_none() && dirs.len() >= 2 {
            out.artist = Some(dirs[dirs.len() - 2].trim().to_string());
        }
    }
    out
}

/// A folder that holds one disc of an album: `CD1`, `CD 2`, `Disc 3`, `disk_4 - Bonus`.
pub(crate) fn disc_folder(name: &str) -> Option<u32> {
    let lower = name.trim().to_lowercase();
    let rest = ["cd", "disc", "disk", "disco"]
        .iter()
        .find_map(|p| lower.strip_prefix(p))?;
    let rest = rest.trim_start_matches([' ', '_', '-', '.']);
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = &rest[digits.len()..];
    if digits.is_empty() || digits.len() > 2 || after.starts_with(|c: char| c.is_alphanumeric()) {
        return None;
    }
    digits.parse().ok().filter(|n| *n > 0)
}

/// A track number at the start of a file name: `03 - Title`, `3. Title`, `03 Title`, `3_Title`.
/// A number without a separator other than a space counts only with a leading zero, so that
/// `99 Luftballons` stays a title.
fn leading_track(stem: &str) -> (Option<u32>, &str) {
    let digits = stem.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return (None, stem);
    }
    let (number, rest) = stem.split_at(digits);
    let sep = rest.trim_start_matches([' ', '.', '-', '_']);
    let separator = &rest[..rest.len() - sep.len()];
    let counts = !sep.is_empty()
        && !separator.is_empty()
        && (!separator.trim().is_empty() || number.starts_with('0'));
    match number.parse::<u32>() {
        Ok(n) if counts && n > 0 => (Some(n), sep),
        _ => (None, stem),
    }
}

/// `Album (1997)`, `Album [1997]` and `1997 - Album` give `Album` and 1997.
fn strip_year(name: &str) -> (&str, Option<i32>) {
    let name = name.trim();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some((before, inner)) = name.strip_suffix(close).and_then(|n| n.rsplit_once(open))
            && let Some(year) = four_digit_year(inner)
        {
            return (before.trim_end(), Some(year));
        }
    }
    if let Some((year, rest)) = name.split_once(" - ")
        && let Some(year) = four_digit_year(year)
    {
        return (rest.trim_start(), Some(year));
    }
    (name, None)
}

fn four_digit_year(text: &str) -> Option<i32> {
    let text = text.trim();
    if text.len() != 4 || !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|y| (1000..=2999).contains(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_artist_album_and_track() {
        let p = from_path("Ada Sine/Waves (2021)/03 - Third Wave.flac");
        assert_eq!(p.title, "Third Wave");
        assert_eq!(p.artist.as_deref(), Some("Ada Sine"));
        assert_eq!(p.album.as_deref(), Some("Waves"));
        assert_eq!(p.year, Some(2021));
        assert_eq!(p.track, Some(3));
        assert_eq!(p.disc, None);
        assert_eq!(p.album_dir, "Ada Sine/Waves (2021)");
    }

    #[test]
    fn reads_disc_folders() {
        let p = from_path("Ada Sine/Waves/CD2/01 Second.flac");
        assert_eq!((p.disc, p.track), (Some(2), Some(1)));
        assert_eq!(p.album.as_deref(), Some("Waves"));
        assert_eq!(p.artist.as_deref(), Some("Ada Sine"));
        assert_eq!(p.album_dir, "Ada Sine/Waves");
        assert_eq!(disc_folder("Disc 3 - Bonus"), Some(3));
        assert_eq!(disc_folder("disk_4"), Some(4));
        assert_eq!(disc_folder("CDs"), None);
        assert_eq!(disc_folder("Discography"), None);
        assert_eq!(disc_folder("CD0"), None);
    }

    #[test]
    fn reads_loose_files() {
        let p = from_path("Ada Sine - Morning Tone.mp3");
        assert_eq!(p.artist.as_deref(), Some("Ada Sine"));
        assert_eq!(p.title, "Morning Tone");
        assert_eq!(p.album, None);
        assert_eq!(p.album_dir, "");
        let p = from_path("99 Luftballons.mp3");
        assert_eq!((p.track, p.title.as_str()), (None, "99 Luftballons"));
        let p = from_path("02 Evening.ogg");
        assert_eq!((p.track, p.title.as_str()), (Some(2), "Evening"));
        let p = from_path("1. Intro.ogg");
        assert_eq!((p.track, p.title.as_str()), (Some(1), "Intro"));
        let p = from_path("01 - Artist - Album - Title.mp3");
        assert_eq!(
            (p.artist.as_deref(), p.title.as_str()),
            (Some("Artist"), "Title")
        );
        assert_eq!(from_path("2024.mp3").title, "2024");
        assert_eq!(from_path("noext").title, "noext");
    }

    #[test]
    fn reads_artist_and_album_from_one_folder() {
        let p = from_path("Bo Tone - Lost Album (2019)/03 Untitled.mp3");
        assert_eq!(p.artist.as_deref(), Some("Bo Tone"));
        assert_eq!(p.album.as_deref(), Some("Lost Album"));
        assert_eq!(p.year, Some(2019));
        let p = from_path("1999 - Early/01 - Song.mp3");
        assert_eq!((p.album.as_deref(), p.year), (Some("Early"), Some(1999)));
        // One folder only names the album; the artist stays unknown.
        let p = from_path("Mixtape/Song.mp3");
        assert_eq!((p.album.as_deref(), p.artist), (Some("Mixtape"), None));
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! Reading the tags of an audio file with [lofty](https://docs.rs/lofty), and of Matroska and
//! WebM files, which lofty cannot read, with Symphonia.

pub(crate) mod matroska;

use std::io::{BufReader, Read, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use lofty::config::{GlobalOptions, ParseOptions, ParsingMode, apply_global_options};
use lofty::file::{AudioFile as _, FileType, TaggedFileExt as _};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor as _, ItemKey, Tag};
use serde::{Deserialize, Serialize};

use crate::text::clean;
use crate::{Error, Result};

/// The most values kept of one tag (artists, genres).
const MAX_VALUES: usize = 16;
/// The most memory lofty may take for one item of a file: a tag, a frame, a picture.
const ALLOCATION_LIMIT: usize = 16 << 20;
/// How far lofty searches past junk for the audio.
const MAX_JUNK_BYTES: usize = 64 << 10;

/// What the tags of a song say. Every text is cleaned ([`crate::text::fix_mojibake`], no
/// control characters, at most 1024 characters); missing values are `None` or empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tags {
    pub title: Option<String>,
    /// One entry per value in the tag; ID3v2.4 and Vorbis comments can hold several.
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_artists: Vec<String>,
    pub artist_sort: Option<String>,
    pub album_artist_sort: Option<String>,
    pub track: Option<u32>,
    pub track_total: Option<u32>,
    pub disc: Option<u32>,
    pub disc_total: Option<u32>,
    pub year: Option<i32>,
    pub genres: Vec<String>,
    /// The compilation flag (`TCMP`, `COMPILATION`, `cpil`).
    pub compilation: bool,
    /// Seconds.
    pub duration: Option<f64>,
    /// kbit/s.
    pub bit_rate: Option<u32>,
    /// Lower-case name of the container: `mp3`, `flac`, `ogg`, `opus`, `mp4`, …
    pub format: Option<String>,
}

/// A picture from the tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub mime: Option<String>,
    pub data: Vec<u8>,
}

pub(crate) fn options() -> ParseOptions {
    static LIMITS: Once = Once::new();
    LIMITS.call_once(|| {
        apply_global_options(GlobalOptions::new().allocation_limit(ALLOCATION_LIMIT));
    });
    ParseOptions::new()
        .parsing_mode(ParsingMode::Relaxed)
        .max_junk_bytes(MAX_JUNK_BYTES)
}

/// lofty panics on some broken files (lofty 0.25.5: an overflow in the length of an Opus file
/// whose last page claims too many samples); such a file counts as one it cannot read.
fn guarded<T>(name: &str, read: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(read))
        .unwrap_or_else(|_| Err(Error::Tags(format!("the tag reader failed on {name}"))))
}

/// The file as lofty reads it. Matroska and WebM files are refused at once: lofty takes them
/// for MPEG and searches all of their bytes for frames (`edit` writes them itself).
pub(crate) fn probe<R: Read + Seek>(
    reader: R,
    name: &str,
    options: ParseOptions,
) -> Result<lofty::file::TaggedFile> {
    guarded(name, || probe_unguarded(reader, name, options))
}

fn probe_unguarded<R: Read + Seek>(
    mut reader: R,
    name: &str,
    options: ParseOptions,
) -> Result<lofty::file::TaggedFile> {
    if matroska::is_matroska(&mut reader)? {
        return Err(Error::Tags(format!(
            "lofty reads no Matroska or WebM: {name}"
        )));
    }
    let len = reader
        .seek(std::io::SeekFrom::End(0))
        .and_then(|len| reader.rewind().map(|_| len))
        .map_err(|e| Error::Tags(e.to_string()))?;
    let reader = Budget {
        inner: reader,
        left: len.saturating_mul(8).saturating_add(1 << 20),
    };
    let probe = Probe::new(BufReader::new(reader))
        .options(options)
        .guess_file_type()
        .map_err(|e| Error::Tags(e.to_string()))?;
    let probe = match probe.file_type() {
        Some(_) => probe,
        None => {
            let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
            match FileType::from_ext(ext) {
                Some(t) => probe.set_file_type(t),
                None => return Err(Error::Tags(format!("unknown format: {name}"))),
            }
        }
    };
    probe.read().map_err(|e| Error::Tags(e.to_string()))
}

/// A reader that fails once it has read `left` bytes: lofty 0.25.5 reads some broken AAC
/// files (ADTS) again and again without end. It reads a file a few times at most otherwise.
struct Budget<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for Budget<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other(
                "the tag reader went round in circles",
            ));
        }
        let n = self.inner.read(buf)?;
        self.left = self.left.saturating_sub(n as u64);
        Ok(n)
    }
}

impl<R: Seek> Seek for Budget<R> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// Read the tags and the length of a song. `name` is the file name, for files whose format
/// cannot be told from their content.
pub fn read<R: Read + Seek + Send + Sync>(mut reader: R, name: &str) -> Result<Tags> {
    if matroska::is_matroska(&mut reader)? {
        return guarded(name, || matroska::read(reader, name));
    }
    let file = probe(reader, name, options().read_cover_art(false))?;
    let props = file.properties();
    let duration = props.duration().as_secs_f64();
    let mut tags = Tags {
        duration: (duration > 0.0).then_some(duration),
        bit_rate: props.audio_bitrate().filter(|b| *b > 0),
        format: Some(format_name(file.file_type()).to_string()),
        ..Tags::default()
    };
    // The primary tag first (ID3v2 before ID3v1, …); the others fill what it leaves out.
    let mut all: Vec<&Tag> = file.primary_tag().into_iter().collect();
    all.extend(
        file.tags()
            .iter()
            .filter(|t| Some(t.tag_type()) != file.primary_tag().map(Tag::tag_type)),
    );
    for tag in all {
        fill(&mut tags, tag);
    }
    Ok(tags)
}

/// The front cover from the tags, or else the first picture.
pub fn picture<R: Read + Seek + Send + Sync>(mut reader: R, name: &str) -> Result<Option<Picture>> {
    if matroska::is_matroska(&mut reader)? {
        return guarded(name, || matroska::picture(reader));
    }
    let file = probe(reader, name, options().read_properties(false))?;
    let picture = file.tags().iter().find_map(|t| {
        t.get_picture_type(PictureType::CoverFront)
            .or_else(|| t.pictures().first())
    });
    Ok(picture.map(|p| Picture {
        mime: p.mime_type().map(|m| m.as_str().to_string()),
        data: p.data().to_vec(),
    }))
}

/// The longest lyrics kept, in bytes.
const MAX_LYRICS: usize = 64 << 10;

/// The lyrics from the tags, as written: LRC or plain text.
pub fn lyrics<R: Read + Seek + Send + Sync>(mut reader: R, name: &str) -> Result<Option<String>> {
    if matroska::is_matroska(&mut reader)? {
        return guarded(name, || matroska::lyrics(reader));
    }
    let file = probe(
        reader,
        name,
        options().read_properties(false).read_cover_art(false),
    )?;
    let text = file.tags().iter().find_map(|t| {
        [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
            .into_iter()
            .find_map(|k| t.get_string(k))
    });
    Ok(text.and_then(|t| clean_lyrics(t.as_bytes())))
}

/// Lyrics text: without the characters [`infrasonic_text::is_hidden`] keeps out but line breaks,
/// cut at [`MAX_LYRICS`] bytes, `None` if empty. Also for the bytes of an `.lrc` file (UTF-8, else Latin-1).
pub fn clean_lyrics(bytes: &[u8]) -> Option<String> {
    let bytes = &bytes[..bytes.len().min(MAX_LYRICS)];
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        // Cut inside a character, or not UTF-8 at all.
        Err(e) if e.error_len().is_none() => {
            String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()
        }
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    };
    let text = infrasonic_text::lines(&text, usize::MAX);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn fill(tags: &mut Tags, tag: &Tag) {
    fn one(slot: &mut Option<String>, tag: &Tag, key: ItemKey) {
        if slot.is_none() {
            *slot = tag.get_string(key).and_then(clean);
        }
    }
    fn many(slot: &mut Vec<String>, tag: &Tag, key: ItemKey) {
        if slot.is_empty() {
            *slot = tag
                .get_strings(key)
                .flat_map(|v| v.split(['\0', ';']))
                .filter_map(clean)
                .take(MAX_VALUES)
                .collect();
        }
    }
    one(&mut tags.title, tag, ItemKey::TrackTitle);
    many(&mut tags.artists, tag, ItemKey::TrackArtist);
    one(&mut tags.album, tag, ItemKey::AlbumTitle);
    many(&mut tags.album_artists, tag, ItemKey::AlbumArtist);
    one(&mut tags.artist_sort, tag, ItemKey::TrackArtistSortOrder);
    one(
        &mut tags.album_artist_sort,
        tag,
        ItemKey::AlbumArtistSortOrder,
    );
    many(&mut tags.genres, tag, ItemKey::Genre);
    tags.track = tags.track.or(tag.track().filter(|n| *n > 0));
    tags.track_total = tags.track_total.or(tag.track_total().filter(|n| *n > 0));
    tags.disc = tags.disc.or(tag.disk().filter(|n| *n > 0));
    tags.disc_total = tags.disc_total.or(tag.disk_total().filter(|n| *n > 0));
    if tags.year.is_none() {
        tags.year = tag
            .date()
            .map(|d| i32::from(d.year))
            .or_else(|| {
                [ItemKey::Year, ItemKey::RecordingDate, ItemKey::ReleaseDate]
                    .into_iter()
                    .find_map(|k| tag.get_string(k).and_then(year_of))
            })
            .filter(|y| (1..=9999).contains(y));
    }
    if let Some(flag) = tag.get_string(ItemKey::FlagCompilation) {
        tags.compilation |= matches!(flag.trim(), "1" | "true" | "True" | "TRUE");
    }
}

/// The year at the start of a date such as `1997`, `1997-05-01`, `1997/05` or `19970501` (as
/// yt-dlp writes it).
fn year_of(date: &str) -> Option<i32> {
    let digits: String = date
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    matches!(digits.len(), 4 | 8)
        .then(|| digits[..4].parse().ok())
        .flatten()
}

fn format_name(t: FileType) -> &'static str {
    match t {
        FileType::Aac => "aac",
        FileType::Aiff => "aiff",
        FileType::Ape => "ape",
        FileType::Flac => "flac",
        FileType::Mpeg => "mp3",
        FileType::Mp4 => "mp4",
        FileType::Mpc => "mpc",
        FileType::Opus => "opus",
        FileType::Vorbis => "ogg",
        FileType::Speex => "spx",
        FileType::Wav => "wav",
        FileType::WavPack => "wv",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_years() {
        assert_eq!(year_of("1997"), Some(1997));
        assert_eq!(year_of("1997-05-01"), Some(1997));
        assert_eq!(year_of("19970501"), Some(1997));
        assert_eq!(year_of("97"), None);
        assert_eq!(year_of(""), None);
    }

    #[test]
    fn cleans_lyrics() {
        assert_eq!(
            clean_lyrics(b"\xef\xbb\xbf[00:01.00]a\r\nb\n"),
            Some("[00:01.00]a\nb".into())
        );
        assert_eq!(clean_lyrics(b"Gr\xfc\xdfe"), Some("Gr\u{fc}\u{df}e".into()));
        assert_eq!(clean_lyrics(" \n ".as_bytes()), None);
        // No escape sequences and nothing turned around; right-to-left marks stay.
        assert_eq!(
            clean_lyrics("a\u{1b}[2J\u{202e}b\tc\n\u{5e9}\u{200f}!".as_bytes()),
            Some("a[2Jb c\n\u{5e9}\u{200f}!".into())
        );
        let long = "ä".repeat(MAX_LYRICS);
        assert_eq!(
            clean_lyrics(long.as_bytes()).map(|t| t.len()),
            Some(MAX_LYRICS)
        );
    }

    #[test]
    fn refuses_what_is_no_audio() {
        assert!(read(Cursor::new(b"hello".to_vec()), "notes.txt").is_err());
        assert!(read(Cursor::new(Vec::new()), "empty.mp3").is_err());
        assert!(!matches!(
            picture(Cursor::new(vec![0xFF; 64]), "noise.flac"),
            Ok(Some(_))
        ));
    }
}

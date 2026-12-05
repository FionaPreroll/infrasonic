// SPDX-License-Identifier: GPL-3.0-only
//! Tags of Matroska and WebM files (`.mka`, `.webm`), which lofty cannot read, with Symphonia's
//! demuxer, the one that plays them. `edit/matroska.rs` writes them.

use std::io::{Read, Seek, SeekFrom};

use symphonia::core::formats::{Attachment, FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{RawValue, Tag};
use symphonia::default::formats::MkvReader;

use super::{MAX_VALUES, Picture, Tags, clean_lyrics, year_of};
use crate::text::clean;
use crate::{Error, Result};

/// The start of every EBML file, so of every Matroska and WebM file.
const MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];

/// Whether `reader` holds a Matroska or WebM file; it is at its start again afterwards.
pub(crate) fn is_matroska<R: Read + Seek>(reader: &mut R) -> Result<bool> {
    let mut head = [0; 4];
    let found = reader.read_exact(&mut head).is_ok() && head == MAGIC;
    reader.rewind().map_err(|e| Error::Tags(e.to_string()))?;
    Ok(found)
}

pub(super) fn read<R: Read + Seek + Send + Sync>(mut reader: R, name: &str) -> Result<Tags> {
    let mut head = Vec::new();
    (&mut reader)
        .take(HEAD)
        .read_to_end(&mut head)
        .map_err(|e| Error::Tags(e.to_string()))?;
    let (mut mkv, len) = open(reader)?;
    let info = mkv.media_info();
    let duration = match (info.time_base, info.duration) {
        (Some(tb), Some(d)) => tb.calc_duration(d).map(|t| t.as_secs_f64()),
        _ => None,
    }
    .filter(|d| *d > 0.0);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let mut tags = Tags {
        duration,
        bit_rate: duration
            .map(|d| (len as f64 * 8.0 / d / 1000.0).round() as u32)
            .filter(|b| *b > 0),
        format: Some(match ext.as_deref() {
            Some("webm") => "webm".into(),
            _ => "mka".into(),
        }),
        ..Tags::default()
    };
    fill(&mut tags, &simple_tags(&mut mkv), segment_title(&head));
    Ok(tags)
}

/// The cover among the attached files: one called `cover…`, or else the first picture.
pub(super) fn picture<R: Read + Seek + Send + Sync>(reader: R) -> Result<Option<Picture>> {
    let (mkv, _) = open(reader)?;
    let pictures: Vec<_> = mkv
        .attachments()
        .iter()
        .filter_map(|a| match a {
            Attachment::File(f) if f.media_type.as_deref().is_some_and(is_image) => Some(f),
            _ => None,
        })
        .collect();
    let cover = pictures
        .iter()
        .find(|f| f.name.to_ascii_lowercase().starts_with("cover"))
        .or(pictures.first());
    Ok(cover.map(|f| Picture {
        mime: f.media_type.clone(),
        data: f.data.to_vec(),
    }))
}

fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// The comment, and whether a picture is attached, for the tag editor.
pub(crate) fn comment_and_cover<R: Read + Seek + Send + Sync>(
    reader: R,
) -> Result<(Option<String>, bool)> {
    let (mut mkv, _) = open(reader)?;
    let comment = simple_tags(&mut mkv)
        .iter()
        .filter(|t| t.name == "COMMENT")
        .find_map(|t| clean(&t.value));
    let cover = mkv
        .attachments()
        .iter()
        .any(|a| matches!(a, Attachment::File(f) if f.media_type.as_deref().is_some_and(is_image)));
    Ok((comment, cover))
}

pub(super) fn lyrics<R: Read + Seek + Send + Sync>(reader: R) -> Result<Option<String>> {
    let (mut mkv, _) = open(reader)?;
    let tags = simple_tags(&mut mkv);
    Ok(tags
        .iter()
        .find(|t| t.name == "LYRICS")
        .and_then(|t| clean_lyrics(t.value.as_bytes())))
}

/// A source for Symphonia that knows its length, so that the demuxer finds tags at the end.
struct Source<R> {
    inner: R,
    len: u64,
}

impl<R: Read> Read for Source<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buf)
    }
}

impl<R: Seek> Seek for Source<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

impl<R: Read + Seek + Send + Sync> MediaSource for Source<R> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

fn open<'s, R: Read + Seek + Send + Sync + 's>(mut reader: R) -> Result<(MkvReader<'s>, u64)> {
    let io = |e: std::io::Error| Error::Tags(e.to_string());
    let len = reader.seek(SeekFrom::End(0)).map_err(io)?;
    reader.rewind().map_err(io)?;
    let source = Source { inner: reader, len };
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let mkv = MkvReader::try_new(mss, FormatOptions::default())
        .map_err(|e| Error::Tags(format!("Matroska: {e}")))?;
    Ok((mkv, len))
}

/// A text tag: the level it is meant for (`ALBUM`, `TRACK`, … or empty without a target), its
/// name and its value.
#[derive(Debug, PartialEq)]
struct Simple {
    target: String,
    name: String,
    value: String,
}

/// The text tags of the file, in its order; not those of a track (ffmpeg's encoder and length
/// of a stream), which the tag editor leaves alone too.
fn simple_tags(mkv: &mut MkvReader) -> Vec<Simple> {
    let mut out = Vec::new();
    let mut md = mkv.metadata();
    loop {
        if let Some(rev) = md.current() {
            out.extend(rev.media.tags.iter().filter_map(simple));
        }
        if md.pop().is_none() {
            break;
        }
    }
    out
}

fn simple(tag: &Tag) -> Option<Simple> {
    let value = match &tag.raw.value {
        RawValue::String(s) => s.to_string(),
        RawValue::StringList(l) => l.join(";"),
        RawValue::UnsignedInt(n) => n.to_string(),
        RawValue::SignedInt(n) => n.to_string(),
        _ => return None,
    };
    let (target, name) = tag.raw.key.split_once('@').unwrap_or(("", &tag.raw.key));
    Some(Simple {
        target: target.to_ascii_uppercase(),
        name: name.to_ascii_uppercase(),
        value,
    })
}

const TRACK: &[&str] = &["TRACK", "SONG"];
/// ffmpeg, and so most tools that write WebM, put every tag at the album level or without a
/// target: there `TITLE` and `ARTIST` are the song's, as long as the file has no track level.
const ALBUM: &[&str] = &["ALBUM", ""];

fn at<'a>(
    all: &'a [Simple],
    levels: &'static [&str],
    name: &'static str,
) -> impl Iterator<Item = &'a str> {
    all.iter()
        .filter(move |t| t.name == name && levels.contains(&t.target.as_str()))
        .map(|t| t.value.as_str())
}

fn named<'a>(all: &'a [Simple], names: &'static [&str]) -> impl Iterator<Item = &'a str> {
    all.iter()
        .filter(move |t| names.contains(&t.name.as_str()))
        .map(|t| t.value.as_str())
}

fn many<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    values
        .flat_map(|v| v.split(['\0', ';']))
        .filter_map(clean)
        .take(MAX_VALUES)
        .collect()
}

/// `title` is the title of the whole file, where ffmpeg writes the song's title; a `TITLE` tag
/// (as the tag editor writes it) comes first.
fn fill(tags: &mut Tags, all: &[Simple], title: Option<String>) {
    let track_title = at(all, TRACK, "TITLE").next().is_some();
    let track_artist = at(all, TRACK, "ARTIST").next().is_some();
    tags.title = at(all, TRACK, "TITLE")
        .chain(at(all, ALBUM, "TITLE"))
        .find_map(clean)
        .or(title);
    tags.album = named(all, &["ALBUM"])
        .chain(at(all, ALBUM, "TITLE").filter(|_| track_title))
        .find_map(clean);
    tags.artists = match track_artist {
        true => many(at(all, TRACK, "ARTIST")),
        false => many(at(all, ALBUM, "ARTIST")),
    };
    tags.album_artists = many(
        named(all, &["ALBUM_ARTIST", "ALBUMARTIST"])
            .chain(at(all, ALBUM, "ARTIST").filter(|_| track_artist)),
    );
    tags.genres = many(named(all, &["GENRE"]));
    // ffmpeg writes the track number as the album's PART_NUMBER.
    let (track, track_total) = number(
        at(all, TRACK, "PART_NUMBER")
            .chain(at(all, ALBUM, "PART_NUMBER"))
            .chain(named(all, &["TRACK", "TRACKNUMBER"])),
    );
    tags.track = track;
    tags.track_total = at(all, &["ALBUM"], "TOTAL_PARTS")
        .find_map(|v| v.trim().parse().ok())
        .filter(|n| *n > 0)
        .or(track_total);
    (tags.disc, tags.disc_total) = number(named(all, &["DISC", "DISCNUMBER"]));
    tags.year = named(all, &["DATE_RELEASED", "DATE_RECORDED", "DATE", "YEAR"])
        .find_map(year_of)
        .filter(|y| (1..=9999).contains(y));
    tags.compilation = named(all, &["COMPILATION"]).any(|v| matches!(v.trim(), "1" | "true"));
}

/// A number such as `3` or `3/12`, and the total after the slash.
fn number<'a>(mut values: impl Iterator<Item = &'a str>) -> (Option<u32>, Option<u32>) {
    let Some(v) = values.next() else {
        return (None, None);
    };
    let (n, total) = v.split_once('/').unwrap_or((v, ""));
    let parse = |s: &str| s.trim().parse().ok().filter(|n: &u32| *n > 0);
    (parse(n), parse(total))
}

/// How far into the file its title is looked for; ffmpeg writes it in the first kilobyte.
const HEAD: u64 = 64 << 10;

pub(crate) const SEGMENT: u64 = 0x1853_8067;
const INFO: u64 = 0x1549_A966;
const TITLE: u64 = 0x7BA9;

/// The title in the segment's information, which Symphonia does not hand out.
fn segment_title(head: &[u8]) -> Option<String> {
    let (_, _, rest) = element(head)?;
    let segment = child(rest, SEGMENT)?;
    let title = child(child(segment, INFO)?, TITLE)?;
    clean(&String::from_utf8_lossy(title))
}

/// The body of the first element `id` in `data`.
fn child(mut data: &[u8], id: u64) -> Option<&[u8]> {
    loop {
        let (found, body, rest) = element(data)?;
        if found == id {
            return Some(body);
        }
        data = rest;
    }
}

/// The id, the body and what follows of the EBML element at the start of `data`. A body that
/// goes past `data`, or of unknown size, ends with `data`.
pub(crate) fn element(data: &[u8]) -> Option<(u64, &[u8], &[u8])> {
    let (id, a) = vint(data, true)?;
    let (size, b) = vint(&data[a..], false)?;
    let body = &data[a + b..];
    let unknown = size == (1 << (7 * b)) - 1;
    let size = match unknown {
        true => body.len(),
        false => usize::try_from(size).ok()?.min(body.len()),
    };
    Some((id, &body[..size], &body[size..]))
}

/// An EBML number of variable length and its length in bytes; ids keep their length marker.
pub(crate) fn vint(data: &[u8], marker: bool) -> Option<(u64, usize)> {
    let first = *data.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || data.len() < len {
        return None;
    }
    let first = match marker {
        true => u64::from(first),
        false => u64::from(first) & (0xFF >> len),
    };
    Some((
        data[1..len]
            .iter()
            .fold(first, |v, b| v << 8 | u64::from(*b)),
        len,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(target: &str, name: &str, value: &str) -> Simple {
        Simple {
            target: target.into(),
            name: name.into(),
            value: value.into(),
        }
    }

    #[test]
    fn reads_tags_as_ffmpeg_writes_them() {
        let mut t = Tags::default();
        fill(
            &mut t,
            &[
                tag("ALBUM", "ARTIST", "Ada Sine"),
                tag("ALBUM", "ALBUM", "Waves"),
                tag("ALBUM", "DATE", "20190315"),
                tag("ALBUM", "PART_NUMBER", "4/9"),
            ],
            Some("Song".into()),
        );
        assert_eq!(t.title.as_deref(), Some("Song"));
        assert_eq!(t.artists, ["Ada Sine"]);
        assert_eq!(t.album.as_deref(), Some("Waves"));
        assert!(t.album_artists.is_empty());
        assert_eq!(
            (t.track, t.track_total, t.year),
            (Some(4), Some(9), Some(2019))
        );
    }

    #[test]
    fn reads_tags_by_level_as_the_specification_has_them() {
        let mut t = Tags::default();
        fill(
            &mut t,
            &[
                tag("ALBUM", "TITLE", "Waves"),
                tag("ALBUM", "ARTIST", "Various Artists"),
                tag("ALBUM", "TOTAL_PARTS", "12"),
                tag("TRACK", "TITLE", "Song"),
                tag("TRACK", "ARTIST", "Ada Sine"),
                tag("TRACK", "PART_NUMBER", "3"),
            ],
            Some("Whole file".into()),
        );
        assert_eq!(t.title.as_deref(), Some("Song"));
        assert_eq!(t.album.as_deref(), Some("Waves"));
        assert_eq!(t.artists, ["Ada Sine"]);
        assert_eq!(t.album_artists, ["Various Artists"]);
        assert_eq!((t.track, t.track_total), (Some(3), Some(12)));
    }

    #[test]
    fn finds_the_title_of_the_file() {
        let title = b"\x7B\xA9\x84Song";
        let info = [
            &[0x15, 0x49, 0xA9, 0x66, 0x80 | title.len() as u8][..],
            title,
        ]
        .concat();
        // A segment of unknown size, as a stream writes it, after an empty EBML header.
        let file = [
            &[0x1A, 0x45, 0xDF, 0xA3, 0x80][..],
            &[
                0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            ],
            &[0xEC, 0x82, 0, 0],
            &info,
        ]
        .concat();
        assert_eq!(segment_title(&file).as_deref(), Some("Song"));
        assert_eq!(
            segment_title(&file[..file.len() - 2]).as_deref(),
            Some("So")
        );
        assert_eq!(segment_title(&file[..20]), None);
        assert_eq!(vint(&[0], false), None);
    }
}

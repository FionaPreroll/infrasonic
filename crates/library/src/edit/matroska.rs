// SPDX-License-Identifier: GPL-3.0-only
//! Writing the tags of Matroska and WebM files, which lofty cannot. Only the Tags element
//! changes: the new one takes the place of the old one if it fits, or else goes to the end of
//! the file, the old one becomes filler (an EBML Void) and the index (SeekHead) points to the
//! new one. The audio stays as it was. A file whose layout this cannot follow is refused.
//!
//! The tags stay laid out as the file has them: as ffmpeg (and so yt-dlp) writes them, all at
//! the album level (target 50) under the names ffmpeg reads; or, if the file has a track level
//! (target 30) as the Matroska specification has it, title, artist and number there and the
//! album's title and artist at the album level.

use std::io::{Read, Seek, SeekFrom, Write};

use super::Edit;
use crate::tags::matroska::{SEGMENT, element, vint};
use crate::text::clean;
use crate::{Error, Result};

const EBML: u64 = 0x1A45_DFA3;
const SEEK_HEAD: u64 = 0x114D_9B74;
const SEEK: u64 = 0x4DBB;
const SEEK_ID: u64 = 0x53AB;
const SEEK_POSITION: u64 = 0x53AC;
const TAGS: u64 = 0x1254_C367;
const TAG: u64 = 0x7373;
const TARGETS: u64 = 0x63C0;
const TARGET_TYPE_VALUE: u64 = 0x68CA;
/// Track, edition, chapter and attachment UIDs: a tag with one is not about the whole file.
const TARGET_UIDS: [u64; 4] = [0x63C5, 0x63C9, 0x63C4, 0x63C6];
const SIMPLE_TAG: u64 = 0x67C8;
const TAG_NAME: u64 = 0x45A3;
const TAG_STRING: u64 = 0x4487;
const VOID: u64 = 0xEC;

/// The most elements at the top of the segment (clusters, cues, …) looked at.
const MAX_ELEMENTS: usize = 1 << 16;
/// The largest Tags or SeekHead element read.
const MAX_READ: u64 = 4 << 20;

/// The album level and the track level of tags.
const ALBUM: u64 = 50;
const TRACK: u64 = 30;

/// Write `edit` into the Matroska file `file`; the cover is not changed (attached files are not
/// written). `now` are the tags it has, for the numbers stored together with their totals.
pub(super) fn write<F: Read + Write + Seek>(
    file: &mut F,
    edit: &Edit,
    now: &crate::Tags,
) -> Result<()> {
    let layout = Layout::of(file)?;
    let mut tags = Vec::new();
    for t in layout.children.iter().filter(|h| h.id == TAGS) {
        tags.extend(parse_tags(&read_body(file, t)?)?);
    }
    apply(&mut tags, edit, now);
    let new = tags_element(&tags);
    layout.place(file, &new)
}

/// An element's place in the file.
#[derive(Debug, Clone, Copy)]
struct Header {
    id: u64,
    /// Where its id starts.
    start: u64,
    /// Where its body starts.
    body: u64,
    /// The length of its body; `None` for an unknown size.
    size: Option<u64>,
}

impl Header {
    fn end(&self) -> Option<u64> {
        self.size.map(|s| self.body + s)
    }
}

fn bad(what: &str) -> Error {
    Error::Write(format!("this Matroska file cannot get new tags: {what}"))
}

fn io(e: std::io::Error) -> Error {
    Error::Write(e.to_string())
}

fn header<F: Read + Seek>(file: &mut F, at: u64) -> Result<Header> {
    file.seek(SeekFrom::Start(at)).map_err(io)?;
    let mut buf = [0u8; 12];
    let mut n = 0;
    while n < buf.len() {
        match file.read(&mut buf[n..]).map_err(io)? {
            0 => break,
            k => n += k,
        }
    }
    let (id, a) = vint(&buf[..n], true).ok_or_else(|| bad("broken element"))?;
    let (size, b) = vint(&buf[a..n], false).ok_or_else(|| bad("broken element"))?;
    let unknown = size == (1 << (7 * b)) - 1;
    Ok(Header {
        id,
        start: at,
        body: at + (a + b) as u64,
        size: (!unknown).then_some(size),
    })
}

fn read_body<F: Read + Seek>(file: &mut F, h: &Header) -> Result<Vec<u8>> {
    let size = h
        .size
        .filter(|s| *s <= MAX_READ)
        .ok_or_else(|| bad("tags too large"))?;
    let mut body = vec![0; size as usize];
    file.seek(SeekFrom::Start(h.body)).map_err(io)?;
    file.read_exact(&mut body).map_err(io)?;
    Ok(body)
}

/// Where the segment and its top elements are.
struct Layout {
    segment: Header,
    children: Vec<Header>,
    len: u64,
}

impl Layout {
    fn of<F: Read + Seek>(file: &mut F) -> Result<Self> {
        let len = file.seek(SeekFrom::End(0)).map_err(io)?;
        let ebml = header(file, 0)?;
        let ebml_end = ebml.end().filter(|_| ebml.id == EBML);
        let segment = header(file, ebml_end.ok_or_else(|| bad("no EBML header"))?)?;
        if segment.id != SEGMENT {
            return Err(bad("no segment"));
        }
        let end = segment.end().unwrap_or(len);
        if end > len {
            return Err(bad("the file is cut off"));
        }
        let mut children = Vec::new();
        let mut at = segment.body;
        while at < end {
            let h = header(file, at)?;
            at = h.end().ok_or_else(|| bad("an element of unknown size"))?;
            if at > end || children.len() >= MAX_ELEMENTS {
                return Err(bad("broken segment"));
            }
            children.push(h);
        }
        Ok(Self {
            segment,
            children,
            len,
        })
    }

    /// Put the Tags element `new` into the file: where an old one was, if it fits, or else at
    /// the end; old ones become filler, and the index points to the new one.
    fn place<F: Read + Write + Seek>(&self, file: &mut F, new: &[u8]) -> Result<()> {
        let old: Vec<&Header> = self.children.iter().filter(|h| h.id == TAGS).collect();
        let fits = |h: &&&Header| {
            let room = h.end().unwrap_or(0) - h.start;
            room == new.len() as u64 || room >= new.len() as u64 + 2
        };
        let at = match old.iter().find(fits) {
            Some(h) => h.start,
            None => {
                if self.segment.end().is_some_and(|e| e != self.len) {
                    return Err(bad("something follows the segment"));
                }
                self.len
            }
        };
        // Everything that must change is checked before the first byte is written.
        let seeks = self.seek_entries(file)?;
        if seeks.is_empty()
            && self
                .children
                .iter()
                .any(|h| h.id == CLUSTER && h.start < at)
        {
            return Err(bad("no index that could point to the tags"));
        }
        let position = at - self.segment.body;
        let mut writes: Vec<(u64, Vec<u8>)> = Vec::new();
        for (offset, width) in seeks {
            writes.push((
                offset,
                uint(position, width).ok_or_else(|| bad("index too small"))?,
            ));
        }
        for h in &old {
            let room = h.end().unwrap_or(0) - h.start;
            if h.start != at {
                writes.push((h.start, void(room)));
            }
        }
        if at == self.len {
            if let Some(size) = self.segment.size {
                let width = (self.segment.body - self.segment.start - 4) as usize;
                let field = size_field(size + new.len() as u64, width)
                    .ok_or_else(|| bad("segment too large"))?;
                writes.push((self.segment.start + 4, field));
            }
            writes.push((at, new.to_vec()));
        } else {
            let room = old
                .iter()
                .find(|h| h.start == at)
                .map_or(0, |h| h.end().unwrap_or(0) - h.start);
            let mut bytes = new.to_vec();
            if room > new.len() as u64 {
                bytes.extend(void(room - new.len() as u64));
            }
            writes.push((at, bytes));
        }
        for (offset, bytes) in writes {
            file.seek(SeekFrom::Start(offset)).map_err(io)?;
            file.write_all(&bytes).map_err(io)?;
        }
        Ok(())
    }

    /// Where the positions of the Tags element in the index are, and their widths.
    fn seek_entries<F: Read + Seek>(&self, file: &mut F) -> Result<Vec<(u64, usize)>> {
        let mut out = Vec::new();
        for h in self.children.iter().filter(|h| h.id == SEEK_HEAD) {
            let body = read_body(file, h)?;
            for (seek, at) in children(&body, 0) {
                if seek.0 != SEEK {
                    continue;
                }
                let mut target = None;
                let mut position = None;
                for (child, offset) in children(seek.1, at) {
                    match child.0 {
                        SEEK_ID => target = Some(child.1),
                        SEEK_POSITION => position = Some((offset, child.1.len())),
                        _ => {}
                    }
                }
                if target == Some(&[0x12, 0x54, 0xC3, 0x67][..])
                    && let Some((offset, width)) = position
                {
                    out.push((h.body + offset, width));
                }
            }
        }
        Ok(out)
    }
}

const CLUSTER: u64 = 0x1F43_B675;

/// The elements in `data`, with where their bodies start (from `base`, the start of `data`).
fn children(mut data: &[u8], base: u64) -> Vec<((u64, &[u8]), u64)> {
    let total = data.len();
    let mut out = Vec::new();
    while let Some((id, body, rest)) = element(data) {
        let body_start = total - data.len() + (data.len() - rest.len() - body.len());
        out.push(((id, body), base + body_start as u64));
        data = rest;
    }
    out
}

/// A tag of the file: what it is about and its simple tags, each with its name.
#[derive(Debug, Clone, PartialEq)]
struct FileTag {
    /// The Targets element as it was, header and all.
    targets: Vec<u8>,
    /// The target level; 50 (album) without one.
    level: u64,
    /// Whether it is about a track, edition, chapter or attachment rather than the file.
    of_part: bool,
    simple: Vec<(String, Vec<u8>)>,
}

fn parse_tags(body: &[u8]) -> Result<Vec<FileTag>> {
    let mut out = Vec::new();
    for ((id, tag), _) in children(body, 0) {
        if id != TAG {
            continue;
        }
        let mut t = FileTag {
            targets: Vec::new(),
            level: ALBUM,
            of_part: false,
            simple: Vec::new(),
        };
        for ((id, b), _) in children(tag, 0) {
            match id {
                TARGETS => {
                    t.targets = encode(TARGETS, b);
                    for ((id, v), _) in children(b, 0) {
                        if id == TARGET_TYPE_VALUE {
                            t.level = v.iter().fold(0, |n, b| n << 8 | u64::from(*b));
                        }
                        t.of_part |= TARGET_UIDS.contains(&id);
                    }
                }
                SIMPLE_TAG => {
                    let name = children(b, 0)
                        .into_iter()
                        .find(|((id, _), _)| *id == TAG_NAME)
                        .map(|((_, n), _)| String::from_utf8_lossy(n).to_ascii_uppercase());
                    t.simple
                        .push((name.unwrap_or_default(), encode(SIMPLE_TAG, b)));
                }
                _ => {}
            }
        }
        out.push(t);
    }
    Ok(out)
}

fn apply(tags: &mut Vec<FileTag>, e: &Edit, now: &crate::Tags) {
    let spec = tags.iter().any(|t| !t.of_part && t.level == TRACK);
    let text = |v: &Option<String>| v.as_ref().map(|v| clean(v));
    let pair = |n: Option<u32>, total: Option<u32>| match (n.filter(|n| *n > 0), total) {
        (Some(n), Some(t)) if t > 0 => Some(format!("{n}/{t}")),
        (Some(n), _) => Some(n.to_string()),
        _ => None,
    };
    let track = e.track.or(now.track);
    let track_total = e.track_total.or(now.track_total);
    let numbers_changed = e.track.is_some() || e.track_total.is_some();
    let (song, album_title, album_artist) = match spec {
        true => (
            TRACK,
            ("TITLE", &["ALBUM"][..]),
            ("ARTIST", &["ALBUM_ARTIST", "ALBUMARTIST"][..]),
        ),
        false => (
            ALBUM,
            ("ALBUM", &[][..]),
            ("ALBUM_ARTIST", &["ALBUMARTIST"][..]),
        ),
    };
    let mut set = |level: u64, name: &str, also: &[&str], value: Option<Option<String>>| {
        let Some(value) = value else { return };
        let tag = file_tag(tags, level);
        tag.simple
            .retain(|(n, _)| n != name && !also.contains(&n.as_str()));
        if let Some(v) = value {
            tag.simple.push((name.into(), simple_tag(name, &v)));
        }
    };
    set(song, "TITLE", &[], text(&e.title));
    set(song, "ARTIST", &[], text(&e.artist));
    set(ALBUM, album_title.0, album_title.1, text(&e.album));
    set(ALBUM, album_artist.0, album_artist.1, text(&e.album_artist));
    if numbers_changed {
        match spec {
            true => {
                set(TRACK, "PART_NUMBER", &[], Some(pair(track, None)));
                let total = track_total.filter(|t| *t > 0).map(|t| t.to_string());
                set(ALBUM, "TOTAL_PARTS", &[], Some(total));
            }
            false => set(
                ALBUM,
                "PART_NUMBER",
                &["TRACK", "TRACKNUMBER"],
                Some(pair(track, track_total)),
            ),
        }
    }
    if e.disc.is_some() || e.disc_total.is_some() {
        let disc = pair(e.disc.or(now.disc), e.disc_total.or(now.disc_total));
        set(ALBUM, "DISC", &["DISCNUMBER"], Some(disc));
    }
    let date = if spec { "DATE_RELEASED" } else { "DATE" };
    let year = e
        .year
        .map(|y| (1..=9999).contains(&y).then(|| y.to_string()));
    set(
        ALBUM,
        date,
        &["DATE", "DATE_RELEASED", "DATE_RECORDED", "YEAR"],
        year,
    );
    set(ALBUM, "GENRE", &[], text(&e.genre));
    set(
        ALBUM,
        "COMPILATION",
        &[],
        e.compilation.map(|c| c.then(|| "1".into())),
    );
    set(ALBUM, "COMMENT", &[], text(&e.comment));
    tags.retain(|t| !t.simple.is_empty());
}

/// The file's tag of `level` (not about a part), made if there is none.
fn file_tag(tags: &mut Vec<FileTag>, level: u64) -> &mut FileTag {
    let found = tags.iter().position(|t| !t.of_part && t.level == level);
    let i = found.unwrap_or_else(|| {
        let value = encode(TARGET_TYPE_VALUE, &[level as u8]);
        tags.push(FileTag {
            targets: encode(TARGETS, &value),
            level,
            of_part: false,
            simple: Vec::new(),
        });
        tags.len() - 1
    });
    &mut tags[i]
}

fn simple_tag(name: &str, value: &str) -> Vec<u8> {
    let body = [
        encode(TAG_NAME, name.as_bytes()),
        encode(TAG_STRING, value.as_bytes()),
    ]
    .concat();
    encode(SIMPLE_TAG, &body)
}

fn tags_element(tags: &[FileTag]) -> Vec<u8> {
    let body: Vec<u8> = tags
        .iter()
        .flat_map(|t| {
            let simple = t.simple.iter().flat_map(|(_, s)| s.iter().copied());
            encode(
                TAG,
                &t.targets.iter().copied().chain(simple).collect::<Vec<_>>(),
            )
        })
        .collect();
    encode(TAGS, &body)
}

/// An element: its id (with its length marker, as the constants have it), size and body.
fn encode(id: u64, body: &[u8]) -> Vec<u8> {
    let id_bytes = id.to_be_bytes();
    let skip = id_bytes.iter().take_while(|b| **b == 0).count();
    let width = (1..=8)
        .find(|w| (body.len() as u64) < (1 << (7 * w)) - 1)
        .unwrap_or(8);
    let mut out = id_bytes[skip..].to_vec();
    out.extend(size_field(body.len() as u64, width).unwrap_or_default());
    out.extend_from_slice(body);
    out
}

/// A size of `width` bytes, if it fits (all ones means "unknown").
fn size_field(size: u64, width: usize) -> Option<Vec<u8>> {
    if !(1..=8).contains(&width) || size >= (1 << (7 * width)) - 1 {
        return None;
    }
    let marked = size | 1 << (7 * width);
    Some(marked.to_be_bytes()[8 - width..].to_vec())
}

/// An unsigned number in `width` bytes, if it fits.
fn uint(n: u64, width: usize) -> Option<Vec<u8>> {
    let bytes = n.to_be_bytes();
    let used = 8 - bytes.iter().take_while(|b| **b == 0).count();
    (width >= used && width <= 8).then(|| {
        let mut out = vec![0; width - used];
        out.extend_from_slice(&bytes[8 - used..]);
        out
    })
}

/// Filler of exactly `len` bytes (at least 2).
fn void(len: u64) -> Vec<u8> {
    let width = if len - 2 < 127 { 1 } else { 8 };
    let mut out = vec![VOID as u8];
    out.extend(size_field(len - 1 - width as u64, width).unwrap_or_default());
    out.resize(len as usize, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tags: &[FileTag], level: u64) -> Vec<&str> {
        let tag = tags
            .iter()
            .find(|t| t.level == level && !t.of_part)
            .expect("tag");
        tag.simple.iter().map(|(n, _)| n.as_str()).collect()
    }

    #[test]
    fn keeps_the_layout_of_the_specification() {
        let mut tags = Vec::new();
        file_tag(&mut tags, TRACK)
            .simple
            .push(("TITLE".into(), simple_tag("TITLE", "Alt")));
        file_tag(&mut tags, ALBUM)
            .simple
            .push(("ALBUM".into(), simple_tag("ALBUM", "Alt")));
        let edit = Edit {
            title: Some("Song".into()),
            album: Some("Waves".into()),
            album_artist: Some("Ada Sine".into()),
            track: Some(3),
            track_total: Some(12),
            ..Edit::default()
        };
        apply(&mut tags, &edit, &crate::Tags::default());
        assert_eq!(names(&tags, TRACK), ["TITLE", "PART_NUMBER"]);
        assert_eq!(names(&tags, ALBUM), ["TITLE", "ARTIST", "TOTAL_PARTS"]);
    }

    #[test]
    fn writes_as_ffmpeg_where_ffmpeg_wrote() {
        let mut tags = Vec::new();
        let edit = Edit {
            title: Some("Song".into()),
            track: Some(3),
            year: Some(2001),
            compilation: Some(false),
            ..Edit::default()
        };
        let now = crate::Tags {
            track_total: Some(12),
            ..crate::Tags::default()
        };
        apply(&mut tags, &edit, &now);
        assert_eq!(names(&tags, ALBUM), ["TITLE", "PART_NUMBER", "DATE"]);
        let element = tags_element(&tags);
        assert!(element.windows(4).any(|w| w == b"3/12"));
    }

    #[test]
    fn encodes_numbers_and_filler() {
        assert_eq!(
            encode(TAG_NAME, b"TITLE"),
            [0x45, 0xA3, 0x85, b'T', b'I', b'T', b'L', b'E']
        );
        assert_eq!(size_field(5, 8).unwrap(), [1, 0, 0, 0, 0, 0, 0, 5]);
        assert_eq!(size_field(127, 1), None);
        assert_eq!(uint(300, 2).unwrap(), [1, 44]);
        assert_eq!(uint(300, 8).unwrap(), [0, 0, 0, 0, 0, 0, 1, 44]);
        assert_eq!(uint(70000, 2), None);
        for len in [2, 3, 128, 129, 130, 5000] {
            let v = void(len);
            assert_eq!(v.len() as u64, len);
            let (id, body, rest) = element(&v).unwrap();
            assert_eq!(
                (
                    id,
                    body.len() as u64 + (len - body.len() as u64),
                    rest.len()
                ),
                (VOID, len, 0)
            );
        }
    }
}

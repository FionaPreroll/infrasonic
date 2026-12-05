// SPDX-License-Identifier: GPL-3.0-only
//! Changing the tags of a song. The file is copied, the copy gets the new tags and is read
//! again, and only then the file is overwritten with it, so a failed write leaves the file as
//! it was. Every tag of the file gets the change (an MP3's ID3v2 and ID3v1 alike), and ID3v2.3
//! stays ID3v2.3; files without tags get the format's usual one (ID3v2.4 for MP3). Matroska
//! and WebM files, which lofty cannot write, go to [`matroska`].

mod matroska;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use lofty::config::WriteOptions;
use lofty::file::{AudioFile as _, TaggedFileExt as _};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::{Accessor as _, ItemKey, Tag, TagType};
use serde::{Deserialize, Serialize};

use crate::tags::{self, options};
use crate::text::clean;
use crate::{Error, Result};

/// The largest cover picture written into a file.
pub const MAX_COVER_BYTES: usize = 16 << 20;

/// A change of a song's tags: `None` keeps a value, an empty text or 0 removes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub title: Option<String>,
    /// Several artists separated by `; `, as [`Fields`] shows them.
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track: Option<u32>,
    pub track_total: Option<u32>,
    pub disc: Option<u32>,
    pub disc_total: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub compilation: Option<bool>,
    pub comment: Option<String>,
    /// A JPEG or PNG picture as the front cover; empty removes the cover.
    pub cover: Option<Vec<u8>>,
}

impl Edit {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The values of a song's tags that the editor shows and changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fields {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track: Option<u32>,
    pub track_total: Option<u32>,
    pub disc: Option<u32>,
    pub disc_total: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub compilation: bool,
    pub comment: Option<String>,
    pub cover: bool,
}

impl Fields {
    /// The edit that brings a song back to these values (without its cover, which is kept
    /// apart: see [`tags::picture`]).
    pub fn restore(&self) -> Edit {
        let text = |v: &Option<String>| Some(v.clone().unwrap_or_default());
        Edit {
            title: text(&self.title),
            artist: text(&self.artist),
            album: text(&self.album),
            album_artist: text(&self.album_artist),
            track: Some(self.track.unwrap_or(0)),
            track_total: Some(self.track_total.unwrap_or(0)),
            disc: Some(self.disc.unwrap_or(0)),
            disc_total: Some(self.disc_total.unwrap_or(0)),
            year: Some(self.year.unwrap_or(0)),
            genre: text(&self.genre),
            compilation: Some(self.compilation),
            comment: text(&self.comment),
            cover: None,
        }
    }
}

/// The editable values of a song, as [`tags::read`] reads them, with several values joined
/// by `; `.
pub fn fields<R: Read + Seek + Send + Sync>(mut reader: R, name: &str) -> Result<Fields> {
    reader.rewind().map_err(io)?;
    let t = tags::read(&mut reader, name)?;
    reader.rewind().map_err(io)?;
    let (comment, cover) = if tags::matroska::is_matroska(&mut reader)? {
        tags::matroska::comment_and_cover(reader)?
    } else {
        let file = tags::probe(reader, name, options().read_properties(false))?;
        let all = file.tags();
        (
            all.iter().find_map(|t| t.comment().and_then(|c| clean(&c))),
            all.iter().any(|t| !t.pictures().is_empty()),
        )
    };
    let join = |v: &[String]| (!v.is_empty()).then(|| v.join("; "));
    Ok(Fields {
        title: t.title,
        artist: join(&t.artists),
        album: t.album,
        album_artist: join(&t.album_artists),
        track: t.track,
        track_total: t.track_total,
        disc: t.disc,
        disc_total: t.disc_total,
        year: t.year,
        genre: join(&t.genres),
        compilation: t.compilation,
        comment,
        cover,
    })
}

/// Write `edit` into `file`, which must be open for reading and writing; `scratch` is a folder
/// for the copy. `name` is the file name, for formats that cannot be told from the content.
pub fn write(file: &mut File, name: &str, edit: &Edit, scratch: &Path) -> Result<()> {
    if let Some(cover) = edit.cover.as_deref().filter(|c| !c.is_empty()) {
        mime(cover)?;
    }
    static COPIES: AtomicU64 = AtomicU64::new(0);
    let n = COPIES.fetch_add(1, Ordering::Relaxed);
    std::fs::create_dir_all(scratch).map_err(io)?;
    let path = scratch.join(format!("edit-{}-{n}", std::process::id()));
    let result = write_via(file, name, edit, &path);
    let _ = std::fs::remove_file(&path);
    result
}

fn write_via(file: &mut File, name: &str, edit: &Edit, path: &Path) -> Result<()> {
    let mut copy = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(io)?;
    file.rewind().map_err(io)?;
    std::io::copy(file, &mut copy).map_err(io)?;

    copy.rewind().map_err(io)?;
    let mut head = [0u8; 4];
    let id3v23 = copy.read_exact(&mut head).is_ok() && head == *b"ID3\x03";
    copy.rewind().map_err(io)?;
    if tags::matroska::is_matroska(&mut copy)? {
        write_matroska(&mut copy, edit)?;
    } else {
        write_lofty(&mut copy, name, edit, id3v23)?;
    }

    // What was written must read back, before the song is overwritten with it.
    copy.rewind().map_err(io)?;
    tags::read(&mut copy, name)?;

    copy.rewind().map_err(io)?;
    file.rewind().map_err(io)?;
    file.set_len(0).map_err(io)?;
    std::io::copy(&mut copy, file).map_err(io)?;
    file.flush().map_err(io)?;
    file.sync_all().map_err(io)?;
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    Ok(())
}

/// Write `edit` into a Matroska or WebM file in place, without a copy (for the fuzz target;
/// [`write`] makes the copy).
pub fn write_matroska<F: Read + Write + Seek + Send + Sync>(
    file: &mut F,
    edit: &Edit,
) -> Result<()> {
    if !tags::matroska::is_matroska(file)? {
        return Err(Error::Write("no Matroska file".into()));
    }
    let now = tags::read(&mut *file, "a.mka")?;
    matroska::write(file, edit, &now)?;
    // A damaged file may hide the new tags from players (an index that points elsewhere).
    file.rewind().map_err(io)?;
    let after = tags::read(&mut *file, "a.mka")?;
    let text = |v: &Option<String>| v.as_deref().map(clean);
    let shows = |v: Option<Option<String>>, got: &Option<String>| v.is_none_or(|v| v == *got);
    let number = |v: Option<u32>, got: Option<u32>| v.is_none_or(|v| (v > 0).then_some(v) == got);
    let year = edit.year.filter(|y| (1..=9999).contains(y));
    if shows(text(&edit.title), &after.title)
        && shows(text(&edit.album), &after.album)
        && number(edit.track, after.track)
        && edit.year.is_none_or(|_| year == after.year)
        && edit.compilation.is_none_or(|c| c == after.compilation)
    {
        Ok(())
    } else {
        Err(Error::Write(
            "the new tags of this Matroska file do not read back".into(),
        ))
    }
}

fn write_lofty(copy: &mut File, name: &str, edit: &Edit, id3v23: bool) -> Result<()> {
    let mut tagged = tags::probe(&mut *copy, name, options())?;
    let types: Vec<TagType> = tagged.tags().iter().map(Tag::tag_type).collect();
    if types.is_empty() {
        let mut tag = Tag::new(tagged.primary_tag_type());
        apply(&mut tag, edit);
        tagged.insert_tag(tag);
    }
    for t in types {
        if let Some(tag) = tagged.tag_mut(t) {
            apply(tag, edit);
        }
    }
    copy.rewind().map_err(io)?;
    tagged
        .save_to(copy, WriteOptions::default().use_id3v23(id3v23))
        .map_err(|e| Error::Write(e.to_string()))
}

fn apply(tag: &mut Tag, e: &Edit) {
    for (key, value) in [
        (ItemKey::TrackTitle, &e.title),
        (ItemKey::TrackArtist, &e.artist),
        (ItemKey::AlbumTitle, &e.album),
        (ItemKey::AlbumArtist, &e.album_artist),
        (ItemKey::Genre, &e.genre),
        (ItemKey::Comment, &e.comment),
    ] {
        let Some(value) = value else { continue };
        tag.remove_key(key);
        if let Some(value) = clean(value) {
            tag.insert_text(key, value);
        }
    }
    number(tag, e.track, Tag::set_track, Tag::remove_track);
    number(
        tag,
        e.track_total,
        Tag::set_track_total,
        Tag::remove_track_total,
    );
    number(tag, e.disc, Tag::set_disk, Tag::remove_disk);
    number(
        tag,
        e.disc_total,
        Tag::set_disk_total,
        Tag::remove_disk_total,
    );
    if let Some(year) = e.year {
        tag.remove_key(ItemKey::Year);
        tag.remove_key(ItemKey::RecordingDate);
        if (1..=9999).contains(&year) {
            tag.insert_text(ItemKey::RecordingDate, year.to_string());
        }
    }
    match e.compilation {
        Some(true) => {
            tag.insert_text(ItemKey::FlagCompilation, "1".into());
        }
        Some(false) => tag.remove_key(ItemKey::FlagCompilation),
        None => {}
    }
    if let Some(cover) = &e.cover {
        tag.remove_picture_type(PictureType::CoverFront);
        // MP4 pictures have no type: the cover is all of them.
        if tag.tag_type() == TagType::Mp4Ilst {
            while tag.picture_count() > 0 {
                tag.remove_picture(0);
            }
        }
        if let Ok(mime) = mime(cover) {
            let picture = Picture::unchecked(cover.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(mime)
                .build();
            tag.push_picture(picture);
        }
    }
}

fn number(tag: &mut Tag, value: Option<u32>, set: fn(&mut Tag, u32), remove: fn(&mut Tag)) {
    match value {
        Some(0) => remove(tag),
        Some(n) => set(tag, n),
        None => {}
    }
}

/// The type of a cover picture: JPEG or PNG, and not too big.
fn mime(data: &[u8]) -> Result<MimeType> {
    if data.len() > MAX_COVER_BYTES {
        return Err(Error::Write("the picture is too big".into()));
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok(MimeType::Jpeg)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(MimeType::Png)
    } else {
        Err(Error::Write("the picture is no JPEG or PNG".into()))
    }
}

fn io(e: std::io::Error) -> Error {
    Error::Write(e.to_string())
}

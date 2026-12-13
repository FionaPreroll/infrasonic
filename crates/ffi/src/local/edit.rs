// SPDX-License-Identifier: GPL-3.0-only
//! The tag editor of the local library: reading the values to edit, writing changes, undoing
//! the last one, and changes made from the view's filled-in values or from the file names.

use infrasonic_core::local;
use infrasonic_library::Edit;

use crate::app::Infrasonic;
use crate::types::*;

/// The values of a song's tags in the editor. Several artists or genres are joined by `; `.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalTags {
    pub id: String,
    /// The file name.
    pub name: String,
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
    /// Whether the file has a picture.
    pub cover: bool,
}

/// A change of a song's tags: `None` keeps a value, an empty text or 0 removes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct LocalTagEdit {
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
    pub compilation: Option<bool>,
    pub comment: Option<String>,
    /// A JPEG or PNG picture as the cover; empty removes it.
    pub cover: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalTagChange {
    pub id: String,
    pub edit: LocalTagEdit,
}

/// What writing changed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalWriteReport {
    pub written: u32,
    pub failed: Vec<LocalWriteFailure>,
}

/// A song whose tags could not be written; the file is as it was.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalWriteFailure {
    pub id: String,
    pub name: String,
    pub reason: String,
}

impl From<LocalTagEdit> for Edit {
    fn from(e: LocalTagEdit) -> Self {
        Edit {
            title: e.title,
            artist: e.artist,
            album: e.album,
            album_artist: e.album_artist,
            track: e.track,
            track_total: e.track_total,
            disc: e.disc,
            disc_total: e.disc_total,
            year: e.year,
            genre: e.genre,
            compilation: e.compilation,
            comment: e.comment,
            cover: e.cover,
        }
    }
}

impl From<Edit> for LocalTagEdit {
    fn from(e: Edit) -> Self {
        LocalTagEdit {
            title: e.title,
            artist: e.artist,
            album: e.album,
            album_artist: e.album_artist,
            track: e.track,
            track_total: e.track_total,
            disc: e.disc,
            disc_total: e.disc_total,
            year: e.year,
            genre: e.genre,
            compilation: e.compilation,
            comment: e.comment,
            cover: e.cover,
        }
    }
}

impl From<local::edit::WriteReport> for LocalWriteReport {
    fn from(r: local::edit::WriteReport) -> Self {
        LocalWriteReport {
            written: r.written,
            failed: (r.failed.into_iter())
                .map(|f| LocalWriteFailure {
                    id: f.id,
                    name: f.name,
                    reason: f.reason,
                })
                .collect(),
        }
    }
}

pub(crate) fn changes(changes: Vec<(String, Edit)>) -> Vec<LocalTagChange> {
    (changes.into_iter())
        .map(|(id, e)| LocalTagChange { id, edit: e.into() })
        .collect()
}

#[uniffi::export]
impl Infrasonic {
    /// The values of the tags of `ids`, read from their files, for the editor.
    pub async fn local_tags(&self, ids: Vec<String>) -> Result<Vec<LocalTags>> {
        let local = self.local.clone();
        self.blocking(move || {
            Ok((local.tags(&ids)?.into_iter())
                .map(|t| {
                    let f = t.fields;
                    LocalTags {
                        id: t.id,
                        name: t.name,
                        title: f.title,
                        artist: f.artist,
                        album: f.album,
                        album_artist: f.album_artist,
                        track: f.track,
                        track_total: f.track_total,
                        disc: f.disc,
                        disc_total: f.disc_total,
                        year: f.year,
                        genre: f.genre,
                        compilation: f.compilation,
                        comment: f.comment,
                        cover: f.cover,
                    }
                })
                .collect())
        })
        .await
    }

    /// Write changes into the files. Songs that fail keep their files as they were and are in
    /// the report; the others can be undone with [`Infrasonic::local_undo`].
    pub async fn local_write_tags(&self, changes: Vec<LocalTagChange>) -> Result<LocalWriteReport> {
        let local = self.local.clone();
        self.blocking(move || {
            let changes = changes.into_iter().map(|c| (c.id, c.edit.into())).collect();
            Ok(local.write_tags(changes)?.into())
        })
        .await
    }

    /// Where the files of `ids` are, as the app listed them: the app asks the media store for
    /// permission to change its files before writing.
    pub fn local_locations(&self, ids: Vec<String>) -> Vec<String> {
        let view = self.local.view();
        ids.iter()
            .filter_map(|id| view.library.song(id))
            .map(|s| s.location.clone())
            .collect()
    }

    /// Whether there is a change to undo.
    pub fn local_can_undo(&self) -> bool {
        self.local.can_undo()
    }

    /// Undo the last change of tags.
    pub async fn local_undo(&self) -> Result<LocalWriteReport> {
        let local = self.local.clone();
        self.blocking(move || Ok(local.undo()?.into())).await
    }

    /// "Save tags": the values the library filled in from folder and file names for `ids`
    /// (title, artist, album, track, disc, year), as changes to write.
    pub fn local_filled_in(&self, ids: Vec<String>) -> Vec<LocalTagChange> {
        changes(self.local.filled_in(&ids))
    }

    /// The file-name pattern that fits all of `ids`, such as `%track% - %title%`.
    pub fn local_name_pattern(&self, ids: Vec<String>) -> String {
        self.local.name_pattern(&ids).to_string()
    }

    /// The changes `pattern` reads from the file names of `ids`; songs whose names do not fit
    /// are left out.
    pub fn local_from_names(&self, pattern: String, ids: Vec<String>) -> Vec<LocalTagChange> {
        changes(self.local.from_names(&pattern, &ids))
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! The tag editor of the local library: reading the values to edit, writing changes, undoing
//! the last one, and changes made from the view's filled-in values or from the file names.

use std::io::Seek as _;
use std::path::PathBuf;

use infrasonic_library::{Edit, Fields, edit, pattern, tags};
use serde::{Deserialize, Serialize};

use super::{LocalLibrary, not_found, other};
use crate::app::{Infrasonic, read_json, write_json};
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

/// How to bring one song back after a change: its old values, and its old cover in a file
/// beside the list when the change had a cover.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UndoStep {
    id: String,
    edit: Edit,
    cover: Option<String>,
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

impl LocalLibrary {
    fn undo_dir(&self) -> PathBuf {
        self.dir.join("undo")
    }

    /// Write `changes` and keep how to undo them (unless this is the undo).
    fn write_changes(
        &self,
        changes: Vec<(String, Edit)>,
        keep_undo: bool,
    ) -> Result<LocalWriteReport> {
        let view = self.view();
        let scratch = self.dir.join("scratch");
        let undo_dir = self.undo_dir();
        if keep_undo {
            let _ = std::fs::remove_dir_all(&undo_dir);
        }
        let mut report = LocalWriteReport {
            written: 0,
            failed: Vec::new(),
        };
        let mut undo = Vec::new();
        let mut written = Vec::new();
        for (id, change) in changes {
            if change.is_empty() {
                continue;
            }
            let Some(song) = view.library.song(&id) else {
                report.failed.push(LocalWriteFailure {
                    id: id.clone(),
                    name: String::new(),
                    reason: "no longer in the library".into(),
                });
                continue;
            };
            let name = file_name(&song.path);
            let result = (|| -> Result<(UndoStep, tags::Tags, u64)> {
                let mut file = self.open_location_write(&song.location).map_err(other)?;
                let mut step = UndoStep {
                    id: id.clone(),
                    edit: edit::fields(&mut file, &name).map_err(other)?.restore(),
                    cover: None,
                };
                if change.cover.is_some() {
                    file.rewind().map_err(other)?;
                    let old = tags::picture(&mut file, &name).map_err(other)?;
                    let path = undo_dir.join(format!("{}.cover", undo.len()));
                    std::fs::create_dir_all(&undo_dir).map_err(other)?;
                    std::fs::write(&path, old.map(|p| p.data).unwrap_or_default())
                        .map_err(other)?;
                    step.cover = Some(path.to_string_lossy().into_owned());
                }
                edit::write(&mut file, &name, &change, &scratch).map_err(other)?;
                let tags = tags::read(&mut file, &name).map_err(other)?;
                let size = file.metadata().map_err(other)?.len();
                Ok((step, tags, size))
            })();
            match result {
                Ok((step, tags, size)) => {
                    report.written += 1;
                    undo.push(step);
                    written.push((id, tags, size));
                }
                Err(e) => {
                    tracing::warn!("cannot write the tags of {}: {e}", song.location);
                    report.failed.push(LocalWriteFailure {
                        id,
                        name,
                        reason: match e {
                            FfiError::Other { reason } => reason,
                            e => e.to_string(),
                        },
                    });
                }
            }
        }
        if keep_undo {
            write_json(&self.dir.join("undo.json"), &undo)?;
        }
        self.with_index(|index| {
            for (id, tags, size) in written {
                index.retag(&id, tags, size)?;
            }
            Ok(())
        })?;
        Ok(report)
    }
}

#[uniffi::export]
impl Infrasonic {
    /// The values of the tags of `ids`, read from their files, for the editor.
    pub async fn local_tags(&self, ids: Vec<String>) -> Result<Vec<LocalTags>> {
        let local = self.local.clone();
        self.blocking(move || {
            let view = local.view();
            ids.iter()
                .map(|id| {
                    let song = view.library.song(id).ok_or_else(|| not_found(id))?;
                    let name = file_name(&song.path);
                    let file = local.open_location(&song.location).map_err(other)?;
                    let f: Fields = edit::fields(file, &name).map_err(other)?;
                    Ok(LocalTags {
                        id: id.clone(),
                        name,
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
                    })
                })
                .collect()
        })
        .await
    }

    /// Write changes into the files. Songs that fail keep their files as they were and are in
    /// the report; the others can be undone with [`Infrasonic::local_undo`].
    pub async fn local_write_tags(&self, changes: Vec<LocalTagChange>) -> Result<LocalWriteReport> {
        let local = self.local.clone();
        self.blocking(move || {
            let changes = changes.into_iter().map(|c| (c.id, c.edit.into())).collect();
            local.write_changes(changes, true)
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
        self.local.dir.join("undo.json").is_file()
    }

    /// Undo the last change of tags.
    pub async fn local_undo(&self) -> Result<LocalWriteReport> {
        let local = self.local.clone();
        self.blocking(move || {
            let path = local.dir.join("undo.json");
            let steps: Vec<UndoStep> = read_json(&path).unwrap_or_default();
            let changes = steps
                .into_iter()
                .map(|s| {
                    let cover = s.cover.and_then(|c| std::fs::read(c).ok());
                    (s.id, Edit { cover, ..s.edit })
                })
                .collect();
            let report = local.write_changes(changes, false)?;
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_dir_all(local.undo_dir());
            Ok(report)
        })
        .await
    }

    /// "Save tags": the values the library filled in from folder and file names for `ids`
    /// (title, artist, album, track, disc, year), as changes to write.
    pub fn local_filled_in(&self, ids: Vec<String>) -> Vec<LocalTagChange> {
        let view = self.local.view();
        ids.iter()
            .filter_map(|id| view.library.song(id))
            .filter(|s| s.inferred.any())
            .map(|s| {
                let i = &s.inferred;
                LocalTagChange {
                    id: s.id.clone(),
                    edit: LocalTagEdit {
                        title: i.title.then(|| s.title.clone()),
                        artist: i.artist.then(|| s.artist.clone()).flatten(),
                        album: i.album.then(|| s.album.clone()).flatten(),
                        track: i.track.then_some(s.track).flatten(),
                        disc: i.disc.then_some(s.disc).flatten(),
                        year: i.year.then_some(s.year).flatten(),
                        ..LocalTagEdit::default()
                    },
                }
            })
            .filter(|c| c.edit != LocalTagEdit::default())
            .collect()
    }

    /// The file-name pattern that fits all of `ids`, such as `%track% - %title%`.
    pub fn local_name_pattern(&self, ids: Vec<String>) -> String {
        let view = self.local.view();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| view.library.song(id))
            .map(|s| file_name(&s.path))
            .collect();
        pattern::suggest(names.iter().map(String::as_str)).to_string()
    }

    /// The changes `pattern` reads from the file names of `ids`; songs whose names do not fit
    /// are left out.
    pub fn local_from_names(&self, pattern: String, ids: Vec<String>) -> Vec<LocalTagChange> {
        let view = self.local.view();
        ids.iter()
            .filter_map(|id| view.library.song(id))
            .filter_map(|s| {
                pattern::parse(&pattern, &file_name(&s.path)).map(|e| LocalTagChange {
                    id: s.id.clone(),
                    edit: e.into(),
                })
            })
            .collect()
    }
}

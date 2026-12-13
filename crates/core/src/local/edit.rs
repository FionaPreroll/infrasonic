// SPDX-License-Identifier: GPL-3.0-only
//! The tag editor of the local library: reading the values to edit, writing changes, undoing
//! the last one, and changes made from the filled-in values or from the file names.

use std::io::Seek as _;
use std::path::PathBuf;

use infrasonic_library::{Edit, Fields, edit, pattern, tags};
use serde::{Deserialize, Serialize};

use super::{Error, LocalLibrary, Result};

/// A song's tags as the editor shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub id: String,
    /// The file name.
    pub name: String,
    pub fields: Fields,
}

/// What writing changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteReport {
    pub written: u32,
    pub failed: Vec<WriteFailure>,
}

/// A song whose tags could not be written; the file is as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteFailure {
    pub id: String,
    pub name: String,
    pub reason: String,
}

/// How to bring one song back after a change: its old values, and its old cover in a file
/// beside the list when the change had a cover.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UndoStep {
    id: String,
    edit: Edit,
    cover: Option<String>,
}

/// The file name of a song's path in the library.
pub fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

impl LocalLibrary {
    fn undo_dir(&self) -> PathBuf {
        self.dir.join("undo")
    }

    fn undo_list(&self) -> PathBuf {
        self.dir.join("undo.json")
    }

    /// The values of the tags of `ids`, read from their files.
    pub fn tags(&self, ids: &[String]) -> Result<Vec<Song>> {
        let view = self.view();
        ids.iter()
            .map(|id| {
                let song = view
                    .library
                    .song(id)
                    .ok_or_else(|| Error::NotFound(id.clone()))?;
                let name = file_name(&song.path);
                let fields = edit::fields(self.open(&song.location)?, &name)?;
                Ok(Song {
                    id: id.clone(),
                    name,
                    fields,
                })
            })
            .collect()
    }

    /// Write `changes` into the files. Songs that fail keep their files as they were and are
    /// in the report; the others can be undone with [`undo`](Self::undo).
    pub fn write_tags(&self, changes: Vec<(String, Edit)>) -> Result<WriteReport> {
        self.write_changes(changes, true)
    }

    /// Whether there is a change to undo.
    pub fn can_undo(&self) -> bool {
        self.undo_list().is_file()
    }

    /// Undo the last change of tags.
    pub fn undo(&self) -> Result<WriteReport> {
        let steps: Vec<UndoStep> = std::fs::read(self.undo_list())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let changes = steps
            .into_iter()
            .map(|s| {
                let cover = s.cover.and_then(|c| std::fs::read(c).ok());
                (s.id, Edit { cover, ..s.edit })
            })
            .collect();
        let report = self.write_changes(changes, false)?;
        let _ = std::fs::remove_file(self.undo_list());
        let _ = std::fs::remove_dir_all(self.undo_dir());
        Ok(report)
    }

    /// Write `changes` and keep how to undo them (unless this is the undo).
    fn write_changes(&self, changes: Vec<(String, Edit)>, keep_undo: bool) -> Result<WriteReport> {
        let view = self.view();
        let scratch = self.dir.join("scratch");
        let undo_dir = self.undo_dir();
        if keep_undo {
            let _ = std::fs::remove_dir_all(&undo_dir);
        }
        let mut report = WriteReport::default();
        let mut undo = Vec::new();
        let mut written = Vec::new();
        for (id, change) in changes {
            if change.is_empty() {
                continue;
            }
            let Some(song) = view.library.song(&id) else {
                report.failed.push(WriteFailure {
                    reason: Error::NotFound(id.clone()).to_string(),
                    id,
                    name: String::new(),
                });
                continue;
            };
            let name = file_name(&song.path);
            let result = (|| -> Result<(UndoStep, tags::Tags, u64)> {
                let mut file = self.open_write(&song.location)?;
                let mut step = UndoStep {
                    id: id.clone(),
                    edit: edit::fields(&mut file, &name)?.restore(),
                    cover: None,
                };
                if change.cover.is_some() {
                    file.rewind()?;
                    let old = tags::picture(&mut file, &name)?;
                    let path = undo_dir.join(format!("{}.cover", undo.len()));
                    std::fs::create_dir_all(&undo_dir)?;
                    std::fs::write(&path, old.map(|p| p.data).unwrap_or_default())?;
                    step.cover = Some(path.to_string_lossy().into_owned());
                }
                edit::write(&mut file, &name, &change, &scratch)?;
                let tags = tags::read(&mut file, &name)?;
                let size = file.metadata()?.len();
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
                    report.failed.push(WriteFailure {
                        id,
                        name,
                        reason: e.to_string(),
                    });
                }
            }
        }
        if keep_undo {
            let json = serde_json::to_vec(&undo).map_err(std::io::Error::other)?;
            std::fs::create_dir_all(&self.dir)?;
            std::fs::write(self.undo_list(), json)?;
        }
        self.update(|index| {
            for (id, tags, size) in written {
                index.retag(&id, tags, size)?;
            }
            Ok(())
        })?;
        Ok(report)
    }

    /// "Save tags": the values the library filled in from folder and file names for `ids`
    /// (title, artist, album, track, disc, year), as changes to write.
    pub fn filled_in(&self, ids: &[String]) -> Vec<(String, Edit)> {
        let view = self.view();
        ids.iter()
            .filter_map(|id| view.library.song(id))
            .filter(|s| s.inferred.any())
            .map(|s| {
                let i = &s.inferred;
                let edit = Edit {
                    title: i.title.then(|| s.title.clone()),
                    artist: i.artist.then(|| s.artist.clone()).flatten(),
                    album: i.album.then(|| s.album.clone()).flatten(),
                    track: i.track.then_some(s.track).flatten(),
                    disc: i.disc.then_some(s.disc).flatten(),
                    year: i.year.then_some(s.year).flatten(),
                    ..Edit::default()
                };
                (s.id.clone(), edit)
            })
            .filter(|(_, e)| !e.is_empty())
            .collect()
    }

    /// The file-name pattern that fits all of `ids`, such as `%track% - %title%`.
    pub fn name_pattern(&self, ids: &[String]) -> &'static str {
        let view = self.view();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| view.library.song(id))
            .map(|s| file_name(&s.path))
            .collect();
        pattern::suggest(names.iter().map(String::as_str))
    }

    /// The changes `pattern` reads from the file names of `ids`; songs whose names do not fit
    /// are left out.
    pub fn from_names(&self, pattern: &str, ids: &[String]) -> Vec<(String, Edit)> {
        let view = self.view();
        ids.iter()
            .filter_map(|id| view.library.song(id))
            .filter_map(|s| pattern::parse(pattern, &file_name(&s.path)).map(|e| (s.id.clone(), e)))
            .collect()
    }
}

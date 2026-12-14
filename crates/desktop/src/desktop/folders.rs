// SPDX-License-Identifier: GPL-3.0-only
//! Local music by folder and artist (LOC-browse), the folders left out of the library (LOC-folders) and the files
//! whose tags could not be read (LOC-unreadable).

use std::path::{Path, PathBuf};

use infrasonic_core::local::root_folder_id;
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Desktop, Listing, Msg};
use crate::ui::{Crumb, FolderLine, Folders, Library, Settings, UnreadableFile, View};

/// The files whose tags could not be read that Settings › Local music lists; the log names all of them.
const SHOWN_UNREADABLE: usize = 200;

impl Desktop {
    /// The local library's artists, as a tab of Local beside a server.
    pub fn show_local_artists(&mut self) {
        self.asked.list = 0;
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_artists_local(true);
            lib.set_view(View::Artists);
        }
        self.artists = self.library.artists();
        self.lay_out_artists();
    }

    /// Back from an artist's page: to the artists it was opened from.
    pub fn artists_back(&mut self) {
        let local = self
            .ui()
            .is_some_and(|app| app.global::<Library>().get_artists_local());
        if local && self.server.is_some() {
            self.show_local_artists();
        } else {
            self.show_artists();
        }
    }

    /// The library folders, or the one alone there is.
    pub fn show_folders(&mut self) {
        let roots = self.folder_roots();
        let id = match roots.as_slice() {
            [one] => one.clone(),
            _ => String::new(),
        };
        self.show_folder(id);
    }

    /// The folder `id`: its folders and songs; "" the library folders.
    pub fn show_folder(&mut self, id: String) {
        self.open_listing(Listing::Folder(id));
        if let Some(app) = self.ui() {
            app.global::<Folders>().set_server(false);
            let lib = app.global::<Library>();
            lib.set_artists_local(false);
            lib.set_view(View::Folders);
        }
    }

    /// The library folders that hold songs, by their folder ids.
    fn folder_roots(&self) -> Vec<String> {
        self.config
            .local
            .folders
            .iter()
            .map(|p| root_folder_id(&p.to_string_lossy()))
            .filter(|id| self.library.folder(id).is_ok())
            .collect()
    }

    /// Fill the folder page for the folder `id`, its songs into the song list.
    pub(super) fn fill_folder(&mut self, id: &str) {
        let roots = self.folder_roots();
        let mut crumbs = Vec::new();
        let (folders, songs) = if id.is_empty() {
            (roots.clone(), Vec::new())
        } else {
            let Ok(dir) = self.library.folder(id) else {
                return self.show_folder_lines(crumbs, Vec::new(), 0);
            };
            let mut up = Some(dir.clone());
            while let Some(d) = up {
                crumbs.insert(
                    0,
                    Crumb {
                        name: self.folder_name(&d).into(),
                        id: d.id.as_str().into(),
                    },
                );
                up = d.parent.and_then(|p| self.library.folder(&p).ok());
            }
            let (folders, songs): (Vec<ss::Child>, Vec<ss::Child>) =
                dir.child.into_iter().partition(|c| c.is_dir);
            (folders.into_iter().map(|f| f.id).collect(), songs)
        };
        if roots.len() > 1 {
            crumbs.insert(0, Crumb::default());
        }
        let mut lines: Vec<FolderLine> = folders
            .iter()
            .filter_map(|f| {
                let dir = self.library.folder(f).ok()?;
                Some(FolderLine {
                    kind: 0,
                    id: f.as_str().into(),
                    name: self.folder_name(&dir).into(),
                    folders: dir.child.iter().filter(|c| c.is_dir).count() as i32,
                    songs: self.library.folder_songs(f).map_or(0, |s| s.len()) as i32,
                    index: 0,
                })
            })
            .collect();
        if !songs.is_empty() {
            if !lines.is_empty() {
                lines.push(FolderLine {
                    kind: 1,
                    songs: songs.len() as i32,
                    ..FolderLine::default()
                });
            }
            lines.extend((0..songs.len()).map(|i| FolderLine {
                kind: 2,
                index: i as i32,
                ..FolderLine::default()
            }));
        }
        let under = if id.is_empty() {
            self.library.len()
        } else {
            self.library.folder_songs(id).map_or(0, |s| s.len())
        };
        self.append_songs(songs);
        self.show_folder_lines(crumbs, lines, under);
    }

    /// A folder's name; a library folder's is the last of its path.
    fn folder_name(&self, dir: &ss::Directory) -> String {
        match self.library.folder_place(&dir.id) {
            Some((root, path)) if path.is_empty() => Path::new(&root)
                .file_name()
                .map_or(root.clone(), |n| n.to_string_lossy().into_owned()),
            _ => dir.name.clone(),
        }
    }

    fn show_folder_lines(&self, crumbs: Vec<Crumb>, lines: Vec<FolderLine>, songs: usize) {
        let Some(app) = self.ui() else { return };
        let f = app.global::<Folders>();
        f.set_crumbs(ModelRc::new(VecModel::from(crumbs)));
        f.set_lines(ModelRc::new(VecModel::from(lines)));
        f.set_songs(songs as i32);
    }

    /// All songs below the folder `id`, or of all library folders for "".
    pub(super) fn songs_below(&self, id: &str) -> Vec<ss::Child> {
        let ids = if id.is_empty() {
            self.folder_roots()
        } else {
            vec![id.to_string()]
        };
        ids.iter()
            .flat_map(|id| self.library.folder_songs(id).unwrap_or_default())
            .collect()
    }

    pub fn folder_play(&mut self, id: &str, shuffled: bool) {
        let mut songs = self.songs_below(id);
        if shuffled {
            songs.shuffle(&mut rand::rng());
        }
        self.play(&songs, 0);
    }

    pub fn folder_enqueue(&mut self, id: &str) {
        self.enqueue(&self.songs_below(id), false);
    }

    /// Leave the folder `id` out of the library from now on.
    pub fn folder_exclude(&mut self, id: &str) {
        if let Some((root, path)) = self.library.folder_place(id) {
            self.exclude_folder(Path::new(&root).join(path));
        }
    }

    // ------------------------------------------------------------------ settings

    /// Ask for a folder to add, or to leave out, in the system's dialog.
    pub fn pick_folder(&self, exclude: bool) {
        let to = self.to.clone();
        let picked = std::thread::Builder::new()
            .name("folder".into())
            .spawn(move || {
                let folder = rfd::FileDialog::new().pick_folder();
                let _ = to.send(if exclude {
                    Msg::Exclude(folder)
                } else {
                    Msg::Folder(folder)
                });
            });
        if let Err(e) = picked {
            tracing::warn!("no folder dialog: {e}");
        }
    }

    pub fn exclude_folder(&mut self, path: PathBuf) {
        if self.config.local.excluded.contains(&path) {
            return;
        }
        self.config.local.excluded.push(path);
        self.folders_changed();
    }

    pub fn include_folder(&mut self, i: usize) {
        if i < self.config.local.excluded.len() {
            self.config.local.excluded.remove(i);
            self.folders_changed();
        }
    }

    fn folders_changed(&mut self) {
        self.save();
        if let Some(app) = self.ui() {
            self.show_settings(&app);
        }
        self.scan();
    }

    /// The library folders, those left out and the files that could not be read, as Settings › Local music shows
    /// them.
    pub(super) fn show_folder_settings(&self, s: &Settings) {
        let local = &self.config.local;
        let path = |p: &PathBuf| SharedString::from(p.to_string_lossy().as_ref());
        s.set_folders(ModelRc::new(VecModel::from(
            local.folders.iter().map(path).collect::<Vec<_>>(),
        )));
        s.set_folders_gone(ModelRc::new(VecModel::from(
            local
                .folders
                .iter()
                .map(|p| std::fs::read_dir(p).is_err())
                .collect::<Vec<_>>(),
        )));
        s.set_excluded(ModelRc::new(VecModel::from(
            local.excluded.iter().map(path).collect::<Vec<_>>(),
        )));
        let view = self.library.view();
        s.set_unreadable(ModelRc::new(VecModel::from(
            view.unreadable
                .iter()
                .take(SHOWN_UNREADABLE)
                .map(|u| UnreadableFile {
                    location: u.location.as_str().into(),
                    reason: u.reason.as_str().into(),
                })
                .collect::<Vec<_>>(),
        )));
        s.set_unreadable_count(view.unreadable.len().min(i32::MAX as usize) as i32);
    }
}

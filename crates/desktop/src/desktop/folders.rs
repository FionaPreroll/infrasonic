// SPDX-License-Identifier: GPL-3.0-only
//! Local music by folder and artist (LOC-browse), the library folders, those left out of the library
//! (LOC-folders) and their scan, and the files whose tags could not be read (LOC-unreadable). The scan's state is
//! its own: nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Weak;
use std::sync::Arc;

use infrasonic_core::local::root_folder_id;
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Desktop, Listing, Msg, with};
use crate::ui::{App, Crumb, FolderLine, Folders, Library, Settings, UnreadableFile, View};

/// The files whose tags could not be read that Settings › Local music lists; the log names all of them.
const SHOWN_UNREADABLE: usize = 200;

/// Whether the library folders are being read, and whether to read them again afterwards.
#[derive(Debug, Default)]
pub struct LibraryScan {
    scanning: bool,
    /// A folder was added while the library was read: read it again afterwards.
    again: bool,
}

impl LibraryScan {
    /// Whether the library folders are being read.
    pub(super) fn scanning(&self) -> bool {
        self.scanning
    }
}

/// What comes back to the library folders.
#[derive(Debug)]
pub enum FoldersMsg {
    /// The scan of the library folders ended: the number of songs, or what went wrong.
    Scanned(Result<usize, String>),
    /// The folder picked to add to the library.
    Folder(Option<PathBuf>),
    /// The folder picked to leave out of the library.
    Exclude(Option<PathBuf>),
}

/// The callbacks of Settings › Local music, of the local library's artists and folders, and leaving a folder out.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let settings = app.global::<Settings>();
    let w = on();
    settings.on_add_folder(move || with(&w, |d| d.pick_folder(false)));
    let w = on();
    settings.on_exclude_folder(move || with(&w, |d| d.pick_folder(true)));
    let w = on();
    settings.on_include_folder(move |i| with(&w, move |d| d.include_folder(i as usize)));
    let w = on();
    settings.on_remove_folder(move |i| with(&w, move |d| d.remove_folder(i as usize)));
    let w = on();
    settings.on_rescan(move || with(&w, |d| d.scan()));
    let lib = app.global::<Library>();
    let w = on();
    lib.on_show_local_artists(move || with(&w, |d| d.show_local_artists()));
    let w = on();
    lib.on_artists_back(move || with(&w, |d| d.artists_back()));
    let w = on();
    lib.on_show_folders(move || with(&w, |d| d.show_folders()));
    let w = on();
    app.global::<Folders>()
        .on_exclude(move |id| with(&w, move |d| d.folder_exclude(&id)));
}

impl Desktop {
    pub(super) fn folders_msg(&mut self, msg: FoldersMsg) {
        match msg {
            FoldersMsg::Scanned(r) => self.scanned(r),
            FoldersMsg::Folder(Some(path)) => self.add_folder(path),
            FoldersMsg::Exclude(Some(path)) => self.exclude_folder(path),
            FoldersMsg::Folder(None) | FoldersMsg::Exclude(None) => {}
        }
    }

    /// How far the scan of the library folders is, while it runs.
    pub(super) fn follow_scan(&self, app: &App) {
        if self.library_scan.scanning {
            let p = self.library.progress();
            let settings = app.global::<Settings>();
            settings.set_scan_done(p.done as i32);
            settings.set_scan_total(p.total as i32);
        }
    }

    /// The local library's artists, as a tab of Local beside a server.
    pub fn show_local_artists(&mut self) {
        self.asked.list = 0;
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_artists_local(true);
            lib.set_view(View::Artists);
        }
        self.show_artist_index(self.library.artists());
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
                let _ = to.send(Msg::Folders(if exclude {
                    FoldersMsg::Exclude(folder)
                } else {
                    FoldersMsg::Folder(folder)
                }));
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

    pub fn add_folder(&mut self, path: PathBuf) {
        if self.config.local.folders.contains(&path) {
            return;
        }
        self.config.local.folders.push(path);
        self.save();
        if let Some(app) = self.ui() {
            self.show_settings(&app);
        }
        self.scan();
    }

    pub fn remove_folder(&mut self, i: usize) {
        if i >= self.config.local.folders.len() {
            return;
        }
        let path = self.config.local.folders.remove(i);
        self.save();
        if let Err(e) = self.library.forget(&path.to_string_lossy()) {
            tracing::warn!("cannot forget {}: {e}", path.display());
        }
        self.scanned(Ok(self.library.len()));
    }

    /// Bring the library up to date with its folders, in the background.
    pub fn scan(&mut self) {
        if self.library_scan.scanning {
            self.library_scan.again = true;
            return;
        }
        self.library_scan.scanning = true;
        if let Some(app) = self.ui() {
            app.global::<Settings>().set_scanning(true);
        }
        let library = Arc::clone(&self.library);
        let folders = self.config.local.clone();
        let to = self.to.clone();
        let spawned = std::thread::Builder::new()
            .name("scan".into())
            .spawn(move || {
                let r = library
                    .load()
                    .and_then(|_| library.scan_folders(&folders.folders, &folders.excluded))
                    .map(|_| library.len())
                    .map_err(|e| e.to_string());
                let _ = to.send(Msg::Folders(FoldersMsg::Scanned(r)));
            });
        if let Err(e) = spawned {
            self.scanned(Err(e.to_string()));
        }
    }

    fn scanned(&mut self, r: Result<usize, String>) {
        self.library_scan.scanning = false;
        match r {
            Ok(n) => tracing::info!("local library: {n} songs"),
            Err(e) => tracing::warn!("cannot read the library folders: {e}"),
        }
        if std::mem::take(&mut self.library_scan.again) {
            self.scan();
            return;
        }
        let Some(app) = self.ui() else { return };
        app.global::<Settings>().set_scanning(false);
        self.show_settings(&app);
        // The pages of the local library show it anew.
        if self.server.is_none() || self.lists.listing().local() {
            self.open_listing(self.lists.listing().clone());
        }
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

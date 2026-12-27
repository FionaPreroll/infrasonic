// SPDX-License-Identifier: GPL-3.0-only
//! Where the visualizer's presets come from (VIS-collection, VIS-zip): the starter presets built in, the full
//! collection loaded from the Lactea fork's releases on request and kept in `visualizer/` in the data directory, and
//! folders and ZIP archives of one's own, read where they are. Its state is its own: nothing outside this module
//! reaches its fields but the folders given on the command line.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Weak;
use std::sync::Arc;

use infrasonic_visualizer::bundle::{self, BundleIndex};
use infrasonic_visualizer::{Archive, Collections};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::vis::Vis;
use super::wallpaper::Wallpaper;
use super::{Desktop, Msg, with};
use crate::collection;
use crate::ui::{App, CollectionRow, Vis as VisUi};

/// The most collections of one's own.
const MAX_OWN: usize = 64;

/// How the full collection is: kept or not, being looked for, newer there, loading, or what went wrong.
#[derive(Debug, Default)]
enum State {
    #[default]
    Idle,
    Checking,
    Available(BundleIndex),
    Loading(u8),
    Failed(String),
}

/// What happened to the presets, for [`Msg::Presets`].
#[derive(Debug)]
pub enum PresetsMsg {
    /// The presets were read: how many the starter presets are, the full collection holds, and each collection of
    /// one's own.
    Read(usize, usize, Vec<usize>),
    /// The newest collection's index; whether it was asked for, to load it right away.
    Index(Result<BundleIndex, String>, bool),
    Progress(u8),
    /// The collection was downloaded, checked and put in place, or why not.
    Loaded(Result<(), String>),
    /// A folder or archive picked to add.
    Picked(Option<PathBuf>),
}

/// Where the presets come from, and how loading the full collection goes.
#[derive(Debug, Default)]
pub struct Presets {
    /// The starter presets and folders given on the command line.
    pub dirs: Vec<PathBuf>,
    /// The version of the full collection kept, 0 for none.
    installed: u32,
    state: State,
    job: Option<tokio::task::AbortHandle>,
    /// The reads of the presets so far: only the latest one gives the visualizer its presets, one at a time.
    reads: Arc<parking_lot::Mutex<u64>>,
}

/// The callbacks of the collections: load or remove the full one, add or remove one's own.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let vis = app.global::<VisUi>();
    let w = on();
    vis.on_load_collection(move || with(&w, |d| d.load_newest_collection()));
    let w = on();
    vis.on_remove_collection(move || with(&w, |d| d.remove_collection()));
    let w = on();
    vis.on_pick_collection(move |zip| with(&w, move |d| d.pick_collection(zip)));
    let w = on();
    vis.on_remove_own_collection(move |i| {
        with(&w, move |d| {
            d.remove_own_collection(usize::try_from(i).unwrap_or(usize::MAX))
        })
    });
}

impl Desktop {
    fn presets_dir(&self) -> PathBuf {
        self.data_dir.join("visualizer")
    }

    /// Read every collection anew and give the visualizer their presets, off the window's thread.
    pub fn read_presets(&mut self) {
        let Some(visualizer) = self.vis.as_ref().map(Vis::visualizer) else {
            return;
        };
        let wallpaper = self.wallpaper.as_ref().map(Wallpaper::visualizer);
        self.presets.installed = collection::installed(&self.presets_dir());
        let full = (self.presets.installed > 0)
            .then(|| collection::paths(&self.presets_dir(), self.presets.installed).0);
        let dirs = self.presets.dirs.clone();
        let own = self.config.presets.own.clone();
        let to = self.to.clone();
        let reads = Arc::clone(&self.presets.reads);
        let read = {
            let mut n = reads.lock();
            *n += 1;
            *n
        };
        let thread = std::thread::Builder::new()
            .name("presets".into())
            .spawn(move || {
                let open = |p: &PathBuf| match Archive::open_file(p) {
                    Ok(a) => Some(Arc::new(a)),
                    Err(e) => {
                        tracing::warn!("presets {}: {e}", p.display());
                        None
                    }
                };
                let is_zip =
                    |p: &PathBuf| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"));
                let full = full.as_ref().and_then(open);
                let mut counts = Vec::new();
                let mut own_dirs = Vec::new();
                let mut own_zips = Vec::new();
                for p in &own {
                    if is_zip(p) {
                        let a = open(p);
                        counts.push(
                            a.as_ref()
                                .map_or(0, |a| Collections::new(&[], vec![Arc::clone(a)]).len()),
                        );
                        own_zips.extend(a);
                    } else {
                        counts.push(Collections::new(std::slice::from_ref(p), Vec::new()).len());
                        own_dirs.push(p.clone());
                    }
                }
                let full_count = full
                    .as_ref()
                    .map_or(0, |a| Collections::new(&[], vec![Arc::clone(a)]).len());
                let starter = Collections::new(&dirs, Vec::new()).len();
                let all_dirs: Vec<PathBuf> = dirs.into_iter().chain(own_dirs).collect();
                let archives = full.into_iter().chain(own_zips).collect();
                let collections = Collections::new(&all_dirs, archives);
                let latest = reads.lock();
                if *latest != read {
                    return;
                }
                if let Some(wallpaper) = wallpaper {
                    wallpaper.set_collections(collections.clone());
                }
                visualizer.set_collections(collections);
                drop(latest);
                let _ = to.send(Msg::Presets(PresetsMsg::Read(starter, full_count, counts)));
            });
        if let Err(e) = thread {
            tracing::warn!("cannot read the presets: {e}");
        }
    }

    pub(super) fn presets_msg(&mut self, msg: PresetsMsg) {
        match msg {
            PresetsMsg::Read(starter, full, counts) => {
                self.refresh_presets();
                self.show_collections(starter, full, &counts);
            }
            PresetsMsg::Index(Ok(index), asked)
                if asked || index.version > self.presets.installed =>
            {
                if asked {
                    self.load_collection(index);
                } else {
                    self.presets.state = State::Available(index);
                }
            }
            PresetsMsg::Index(Ok(_), _) => self.presets.state = State::Idle,
            PresetsMsg::Index(Err(e), asked) => {
                tracing::warn!("cannot look for a preset collection: {e}");
                self.presets.state = if asked { State::Failed(e) } else { State::Idle };
            }
            PresetsMsg::Progress(p) => {
                if matches!(self.presets.state, State::Loading(_)) {
                    self.presets.state = State::Loading(p);
                }
            }
            PresetsMsg::Loaded(r) => {
                self.presets.job = None;
                match r {
                    Ok(()) => {
                        self.presets.state = State::Idle;
                        self.read_presets();
                    }
                    Err(e) => {
                        tracing::warn!("cannot load the preset collection: {e}");
                        self.presets.state = State::Failed(e);
                    }
                }
            }
            PresetsMsg::Picked(Some(path)) => self.add_collection(path),
            PresetsMsg::Picked(None) => {}
        }
        self.show_collection_state();
    }

    /// At the start, where it is wanted: look for a newer collection than the one kept.
    pub fn look_for_collection(&mut self) {
        if self.config.visualizer.collection_updates {
            self.check_collection(false);
        }
    }

    fn check_collection(&mut self, asked: bool) {
        self.presets.state = State::Checking;
        let to = self.to.clone();
        let job = tokio::spawn(async move {
            let index = collection::latest().await;
            let _ = to.send(Msg::Presets(PresetsMsg::Index(index, asked)));
        });
        self.presets.job = Some(job.abort_handle());
        self.show_collection_state();
    }

    /// Load the newest collection: the one found to be newer, or else ask for it first.
    pub fn load_newest_collection(&mut self) {
        match std::mem::take(&mut self.presets.state) {
            State::Available(index) => self.load_collection(index),
            State::Loading(p) => self.presets.state = State::Loading(p),
            _ => self.check_collection(true),
        }
        self.show_collection_state();
    }

    /// Download `index`'s collection, check every file of it and put it in place of the one kept.
    fn load_collection(&mut self, index: BundleIndex) {
        self.presets.state = State::Loading(0);
        let dir = self.presets_dir();
        let old = self.presets.installed;
        let to = self.to.clone();
        let job = tokio::spawn(async move {
            let progress = to.clone();
            let r = async {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let (file, part) = collection::paths(&dir, index.version);
                let loaded = collection::download(&index, &part, |p| {
                    let _ = progress.send(Msg::Presets(PresetsMsg::Progress(p)));
                })
                .await;
                let checked = match loaded {
                    Ok(()) => {
                        let (version, part) = (index.version, part.clone());
                        tokio::task::spawn_blocking(move || {
                            let archive = Archive::open_file(&part)?;
                            bundle::check(&Arc::new(archive), Some(version)).map_err(|(_, e)| e)
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                    }
                    Err(e) => Err(e),
                };
                if let Err(e) =
                    checked.and_then(|_| std::fs::rename(&part, &file).map_err(|e| e.to_string()))
                {
                    let _ = std::fs::remove_file(&part);
                    return Err(e);
                }
                if old != 0 && old != index.version {
                    let _ = std::fs::remove_file(collection::paths(&dir, old).0);
                }
                Ok(())
            }
            .await;
            let _ = to.send(Msg::Presets(PresetsMsg::Loaded(r)));
        });
        self.presets.job = Some(job.abort_handle());
    }

    /// Stop loading, or go back to the starter presets.
    pub fn remove_collection(&mut self) {
        if let Some(job) = self.presets.job.take() {
            job.abort();
        }
        let installed = self.presets.installed;
        let dir = self.presets_dir();
        if matches!(self.presets.state, State::Loading(_)) {
            // What was half loaded.
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if entry.file_name().to_string_lossy().ends_with(".zip.part") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        } else if installed > 0
            && let Err(e) = std::fs::remove_file(collection::paths(&dir, installed).0)
        {
            tracing::warn!("cannot remove the preset collection: {e}");
        }
        self.presets.state = State::Idle;
        self.read_presets();
        self.show_collection_state();
    }

    /// Ask for a folder of presets, or a ZIP archive, in the system's dialog.
    pub fn pick_collection(&self, zip: bool) {
        let to = self.to.clone();
        let picked = std::thread::Builder::new()
            .name("presets dialog".into())
            .spawn(move || {
                let dialog = rfd::FileDialog::new();
                let path = if zip {
                    dialog.add_filter("ZIP", &["zip", "ZIP"]).pick_file()
                } else {
                    dialog.pick_folder()
                };
                let _ = to.send(Msg::Presets(PresetsMsg::Picked(path)));
            });
        if let Err(e) = picked {
            tracing::warn!("no dialog for presets: {e}");
        }
    }

    pub fn add_collection(&mut self, path: PathBuf) {
        let own = &mut self.config.presets.own;
        if own.contains(&path) || own.len() >= MAX_OWN {
            return;
        }
        own.push(path);
        self.save();
        self.read_presets();
    }

    pub fn remove_own_collection(&mut self, i: usize) {
        if i < self.config.presets.own.len() {
            self.config.presets.own.remove(i);
            self.save();
            self.read_presets();
        }
    }

    /// The collections in Settings › Visualizer, with how many presets they hold.
    fn show_collections(&self, starter: usize, full: usize, counts: &[usize]) {
        let Some(app) = self.ui() else { return };
        let ui = app.global::<VisUi>();
        ui.set_starter_presets(i32::try_from(starter).unwrap_or(i32::MAX));
        ui.set_full_presets(i32::try_from(full).unwrap_or(i32::MAX));
        let rows: Vec<CollectionRow> = self
            .config
            .presets
            .own
            .iter()
            .zip(counts)
            .map(|(p, n)| CollectionRow {
                path: SharedString::from(p.to_string_lossy().as_ref()),
                presets: i32::try_from(*n).unwrap_or(i32::MAX),
            })
            .collect();
        ui.set_collections(ModelRc::new(VecModel::from(rows)));
    }

    /// How the full collection is, as the settings show it.
    pub fn show_collection_state(&self) {
        let Some(app) = self.ui() else { return };
        let ui = app.global::<VisUi>();
        ui.set_installed(i32::try_from(self.presets.installed).unwrap_or(0));
        let (state, version, progress, problem) = match &self.presets.state {
            State::Idle => (0, 0, 0, String::new()),
            State::Checking => (1, 0, 0, String::new()),
            State::Available(i) => (2, i.version, 0, String::new()),
            State::Loading(p) => (3, 0, *p, String::new()),
            State::Failed(e) => (4, 0, 0, e.clone()),
        };
        ui.set_bundle_state(state);
        ui.set_newer(i32::try_from(version).unwrap_or(0));
        ui.set_progress(i32::from(progress));
        ui.set_problem(problem.into());
    }
}

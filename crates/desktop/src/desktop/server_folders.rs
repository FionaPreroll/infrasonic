// SPDX-License-Identifier: GPL-3.0-only
//! The server's folders (LIB-folders): its music folders to choose from, the index of one, and a folder's folders and
//! songs, shown like the local library's (folders.rs). The way down is kept here, as the server tells a folder's
//! parent but not its name. Its state is its own: nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::Weak;

use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Model as _, ModelRc, VecModel};

use super::{Desktop, Listing, Msg, with};
use crate::ui::{App, Crumb, FolderLine, Folders, Library, View};

/// The most folders and songs gathered to play a folder of the server, which is asked folder by folder.
const MAX_DIRS: usize = 200;
const MAX_SONGS: usize = 5000;

/// A page of the server's folders: the index of a music folder, or a folder.
#[derive(Debug)]
pub enum ServerPage {
    Index(Vec<ss::MusicFolder>, ss::Indexes),
    Folder(ss::Directory),
}

/// What comes back to the server's folders.
#[derive(Debug)]
pub enum ServerFoldersMsg {
    /// A page of the server's folders.
    Page(u64, Result<ServerPage, String>),
    /// The songs in a folder of the server and below, and what to do with them.
    Songs(Result<Vec<ss::Child>, String>, FolderThen),
}

/// The server's music folders, the one shown, and the way down from its index (id and name of each folder).
#[derive(Debug, Default)]
pub struct Browse {
    roots: Vec<ss::MusicFolder>,
    root: Option<String>,
    trail: Vec<(String, String)>,
}

/// The music folder and the way down from its index, to come back to a folder.
pub(super) type Way = (Option<String>, Vec<(String, String)>);

impl Browse {
    /// The way to the folder shown.
    pub(super) fn way(&self) -> Way {
        (self.root.clone(), self.trail.clone())
    }

    /// Go the way `way`: the folder it ends at.
    pub(super) fn go(&mut self, (root, trail): Way) -> String {
        self.root = root;
        self.trail = trail;
        (self.trail.last()).map_or_else(String::new, |(id, _)| id.clone())
    }
}

/// The songs in the server's folder `id` and the folders below it, as far as the limits go.
async fn songs_below(c: ss::Client, id: String) -> Result<Vec<ss::Child>, String> {
    let mut songs = Vec::new();
    let mut todo = vec![id];
    let mut asked = 0;
    while let Some(id) = todo.pop() {
        asked += 1;
        if asked > MAX_DIRS || songs.len() >= MAX_SONGS {
            break;
        }
        let dir = c
            .get_music_directory(&id)
            .await
            .map_err(|e| e.to_string())?;
        let (folders, found): (Vec<ss::Child>, Vec<ss::Child>) =
            dir.child.into_iter().partition(|c| c.is_dir);
        songs.extend(found);
        // Depth first, in the folder's order.
        todo.extend(folders.into_iter().rev().map(|f| f.id));
    }
    songs.truncate(MAX_SONGS);
    Ok(songs)
}

/// The folder page's callbacks (its actions serve the local library's folders too) and the way to the server's.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let lib = app.global::<Library>();
    let folders = app.global::<Folders>();
    let w = on();
    folders.on_open(move |id| with(&w, move |d| d.folder_action(&id, None)));
    let w = on();
    folders.on_play(move |id| with(&w, move |d| d.folder_action(&id, Some(FolderThen::Play))));
    let w = on();
    folders
        .on_shuffle(move |id| with(&w, move |d| d.folder_action(&id, Some(FolderThen::Shuffle))));
    let w = on();
    folders
        .on_enqueue(move |id| with(&w, move |d| d.folder_action(&id, Some(FolderThen::Enqueue))));
    let w = on();
    folders.on_choose_root(move |id| with(&w, move |d| d.choose_root(&id)));
    let w = on();
    lib.on_show_server_folders(move || with(&w, |d| d.show_server_folders()));
}

impl Desktop {
    pub(super) fn server_folders_msg(&mut self, msg: ServerFoldersMsg) {
        match msg {
            ServerFoldersMsg::Page(n, r) if n == self.asked.list => self.server_folder(r),
            ServerFoldersMsg::Songs(r, then) => self.folder_songs_came(r, then),
            // An answer to a question asked again since.
            ServerFoldersMsg::Page(..) => {}
        }
    }

    /// The server's folders, from the index of the music folder chosen.
    pub fn show_server_folders(&mut self) {
        self.show_server_folder(String::new());
    }

    /// The server's folder `id`, "" the index: a step further down, or back up the way.
    pub fn show_server_folder(&mut self, id: String) {
        let Some(app) = self.ui() else { return };
        let folders = app.global::<Folders>();
        let trail = &mut self.browse.trail;
        if id.is_empty() {
            trail.clear();
        } else if let Some(i) = trail.iter().position(|(t, _)| *t == id) {
            trail.truncate(i + 1);
        } else {
            let name = (folders.get_lines().iter())
                .find(|l| l.id == id.as_str())
                .map(|l| l.name.to_string())
                .unwrap_or_default();
            trail.push((id.clone(), name));
        }
        folders.set_server(true);
        self.open_listing(Listing::ServerFolder(id));
        let lib = app.global::<Library>();
        lib.set_artists_local(false);
        lib.set_view(View::Folders);
    }

    /// Show the music folder `id` of the server.
    pub fn choose_root(&mut self, id: &str) {
        self.browse.root = Some(id.to_string());
        self.show_server_folders();
    }

    /// Ask the server for the page of `id`.
    pub(super) fn ask_server_folder(&mut self, c: ss::Client, id: String) -> u64 {
        if !id.is_empty() {
            return self.ask(
                async move {
                    let dir = c.get_music_directory(&id).await;
                    dir.map(ServerPage::Folder).map_err(|e| e.to_string())
                },
                |n, r| Msg::ServerFolders(ServerFoldersMsg::Page(n, r)),
            );
        }
        let (mut roots, root) = (self.browse.roots.clone(), self.browse.root.clone());
        self.ask(
            async move {
                if roots.is_empty() {
                    roots = c.get_music_folders().await.map_err(|e| e.to_string())?;
                }
                let root = root.filter(|r| roots.iter().any(|f| f.id == *r));
                let index = c.get_indexes(root.as_deref()).await;
                Ok(ServerPage::Index(roots, index.map_err(|e| e.to_string())?))
            },
            |n, r| Msg::ServerFolders(ServerFoldersMsg::Page(n, r)),
        )
    }

    /// A page of the server's folders came.
    fn server_folder(&mut self, r: Result<ServerPage, String>) {
        self.lists.end();
        let Some(page) = self.answer(r.map(|p| vec![p])).pop() else {
            return;
        };
        let mut lines = Vec::new();
        let folder = |id: &str, name: &str| FolderLine {
            kind: 0,
            id: id.into(),
            name: name.into(),
            ..FolderLine::default()
        };
        let songs = match page {
            ServerPage::Index(roots, index) => {
                self.browse.roots = roots;
                for i in &index.index {
                    lines.push(FolderLine {
                        kind: 3,
                        name: i.name.as_str().into(),
                        ..FolderLine::default()
                    });
                    lines.extend(i.artist.iter().map(|a| folder(&a.id, &a.name)));
                }
                index.child
            }
            ServerPage::Folder(dir) => {
                let (folders, songs): (Vec<ss::Child>, Vec<ss::Child>) =
                    dir.child.into_iter().partition(|c| c.is_dir);
                lines.extend(folders.iter().map(|f| folder(&f.id, &f.title)));
                songs
            }
        };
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
        let count = songs.len();
        self.append_songs(songs);
        let Some(app) = self.ui() else { return };
        let folders = app.global::<Folders>();
        let root = (self.browse.root.as_ref())
            .and_then(|r| self.browse.roots.iter().find(|f| f.id == *r))
            .or(self.browse.roots.first());
        let roots: Vec<Crumb> = (self.browse.roots.iter())
            .map(|f| Crumb {
                id: f.id.as_str().into(),
                name: f.name.as_str().into(),
            })
            .collect();
        folders.set_roots(ModelRc::new(VecModel::from(roots)));
        folders.set_root(root.map(|f| f.id.as_str()).unwrap_or_default().into());
        let mut crumbs = Vec::new();
        if !self.browse.trail.is_empty() {
            crumbs.push(Crumb {
                id: "".into(),
                name: root.map(|f| f.name.as_str()).unwrap_or_default().into(),
            });
            crumbs.extend(self.browse.trail.iter().map(|(id, name)| Crumb {
                id: id.as_str().into(),
                name: name.as_str().into(),
            }));
        }
        folders.set_crumbs(ModelRc::new(VecModel::from(crumbs)));
        folders.set_lines(ModelRc::new(VecModel::from(lines)));
        folders.set_songs(count as i32);
    }

    /// Play, shuffle or queue the songs in the server's folder `id` and below.
    pub fn server_folder_songs(&mut self, id: &str, then: FolderThen) {
        let Some(c) = self.client() else { return };
        let id = id.to_string();
        self.ask(songs_below(c, id), move |_, r| {
            Msg::ServerFolders(ServerFoldersMsg::Songs(r, then))
        });
    }

    fn folder_songs_came(&mut self, r: Result<Vec<ss::Child>, String>, then: FolderThen) {
        let mut songs = match r {
            Ok(songs) => songs,
            Err(e) => return tracing::warn!("cannot read the folder: {e}"),
        };
        match then {
            FolderThen::Play => self.play(&songs, 0),
            FolderThen::Shuffle => {
                songs.shuffle(&mut rand::rng());
                self.play(&songs, 0);
            }
            FolderThen::Enqueue => self.enqueue(&songs, false),
        }
    }

    /// A folder was opened, played, shuffled or queued on the folder page: the server's or the local library's.
    pub fn folder_action(&mut self, id: &str, then: Option<FolderThen>) {
        let server = matches!(self.lists.listing(), Listing::ServerFolder(_));
        match (server, then) {
            (true, None) => self.show_server_folder(id.to_string()),
            (true, Some(then)) => self.server_folder_songs(id, then),
            (false, None) => self.show_folder(id.to_string()),
            (false, Some(FolderThen::Play)) => self.folder_play(id, false),
            (false, Some(FolderThen::Shuffle)) => self.folder_play(id, true),
            (false, Some(FolderThen::Enqueue)) => self.folder_enqueue(id),
        }
    }
}

/// What to do with a folder's songs.
#[derive(Debug, Clone, Copy)]
pub enum FolderThen {
    Play,
    Shuffle,
    Enqueue,
}

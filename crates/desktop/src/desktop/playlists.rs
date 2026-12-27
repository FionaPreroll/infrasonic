// SPDX-License-Identifier: GPL-3.0-only
//! The playlists: the server's as tiles, the one open with its songs, and the changes to them, which go to the
//! server one after another. Its state is its own: nothing outside this module reaches its fields; the open
//! playlist is read through [`Playlists::open`], its songs through the song-list interface ([`Playlists::list`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::{Desktop, Msg, SongListMut, minutes, song_row, toggle_star, with};
use crate::ui::{
    App, Ask, Library, PlaylistCard, PlaylistChoice, PlaylistInfo, PlaylistLine, SongRow, Songs,
    View,
};

/// The server's playlists, the grid's lines of them, and the open one.
#[derive(Default)]
pub struct Playlists {
    known: Vec<ss::Playlist>,
    rows: Vec<Rc<VecModel<PlaylistCard>>>,
    lines: Rc<VecModel<PlaylistLine>>,
    open: Option<ss::Playlist>,
    songs: Rc<VecModel<SongRow>>,
    /// The number of the latest question for a playlist to open.
    asked: u64,
    /// The latest change of a playlist on its way to the server.
    changing: Option<tokio::task::JoinHandle<()>>,
}

impl std::fmt::Debug for Playlists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Playlists")
            .field("known", &self.known.len())
            .field("open", &self.open.as_ref().map(|p| &p.id))
            .finish_non_exhaustive()
    }
}

/// What comes back to the playlists.
#[derive(Debug)]
pub enum PlaylistsMsg {
    /// The server's playlists, for the grid or for the menu of the songs picked.
    Playlists(u64, Result<Vec<ss::Playlist>, String>),
    /// The playlist to open.
    Open(u64, Result<ss::Playlist, String>),
    /// A playlist changed on the server, and what to show then.
    Changed(Result<Then, String>),
}

/// What to show once a playlist changed on the server.
#[derive(Debug)]
pub enum Then {
    Stay,
    Playlists,
    Open(String),
}

impl Playlists {
    /// Give the window the models of the grid and of the open playlist's songs.
    pub(super) fn attach(&self, lib: &Library) {
        lib.set_playlist_rows(ModelRc::from(Rc::clone(&self.lines)));
        lib.set_playlist_songs(ModelRc::from(Rc::clone(&self.songs)));
    }

    /// Forget the playlists and the open one, as another server is chosen.
    pub(super) fn forget(&mut self) {
        self.known.clear();
        self.open = None;
    }

    /// Drop the answer still to come with a playlist to open.
    pub(super) fn forget_asked(&mut self) {
        self.asked = 0;
    }

    /// The playlist open, if any.
    pub(super) fn open(&self) -> Option<&ss::Playlist> {
        self.open.as_ref()
    }

    /// The open playlist's songs and their rows (`Source::Playlist`).
    pub(super) fn list(&self) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        (
            self.open.as_ref().map_or(&[][..], |p| &p.entry),
            &self.songs,
        )
    }

    /// The open playlist's songs to change, and their rows.
    pub(super) fn list_mut(&mut self) -> SongListMut<'_> {
        (self.open.as_mut().map(|p| &mut p.entry), &self.songs)
    }

    /// Show the cover `id` on the tiles of the playlists it belongs to (the cards' path of covers).
    pub(super) fn card_cover(&self, id: &str, image: &Image) {
        let playlists: Vec<&str> = self
            .known
            .iter()
            .filter(|p| p.cover_art.as_deref() == Some(id))
            .map(|p| p.id.as_str())
            .collect();
        for line in &self.rows {
            for i in 0..line.row_count() {
                if let Some(mut card) = line
                    .row_data(i)
                    .filter(|c| playlists.contains(&c.id.as_str()))
                {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
    }

    /// Show the cover `id` on the open playlist's page, if it is its (the path of covers that only
    /// `set_cover` paints).
    pub(super) fn head_cover(&self, app: &App, id: &str, image: &Image) {
        if let Some(p) = self
            .open
            .as_ref()
            .filter(|p| p.cover_art.as_deref() == Some(id))
        {
            let lib = app.global::<Library>();
            let mut info = lib.get_playlist();
            if info.id == p.id.as_str() {
                info.cover = image.clone();
                lib.set_playlist(info);
            }
        }
    }
}

/// The playlist pages' callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let lib = app.global::<Library>();
    let w = on();
    lib.on_show_playlists(move || with(&w, |d| d.show_playlists()));
    let w = on();
    lib.on_create_playlist(move |name| with(&w, move |d| d.name_playlist(&name)));
    let w = on();
    lib.on_open_playlist(move |id| with(&w, move |d| d.open_playlist(&id)));
    let w = on();
    lib.on_play_playlist(move |id| with(&w, move |d| d.play_playlist(&id)));
    let w = on();
    lib.on_wants_playlist_cover(move |id| with(&w, move |d| d.wants_playlist_cover(&id)));
    let w = on();
    lib.on_playlist_play(move |i| with(&w, move |d| d.playlist_play(i as usize)));
    let w = on();
    lib.on_playlist_shuffle(move || with(&w, |d| d.playlist_shuffle()));
    let w = on();
    lib.on_playlist_public(move |on| with(&w, move |d| d.playlist_public(on)));
    let w = on();
    lib.on_playlist_song_star(move |i| {
        with(&w, move |d| toggle_star(d, d.playlist_song(i as usize)))
    });
    let w = on();
    lib.on_playlist_song_next(move |i| with(&w, move |d| d.play_next(d.playlist_song(i as usize))));
    let w = on();
    lib.on_playlist_remove(move |i| with(&w, move |d| d.playlist_remove(i as usize)));
    let w = on();
    lib.on_playlist_move(move |i, to| with(&w, move |d| d.playlist_move(i as usize, to as usize)));
}

impl Desktop {
    pub(super) fn playlists_msg(&mut self, msg: PlaylistsMsg) {
        match msg {
            PlaylistsMsg::Playlists(n, Ok(playlists)) if n == self.picking.choices() => {
                self.playlists.known = playlists;
                self.show_choices();
            }
            PlaylistsMsg::Playlists(n, r) if n == self.asked.list => {
                self.playlists.known = self.answer(r);
                self.lay_out_playlists();
                if let Some(app) = self.ui() {
                    app.global::<Library>().set_playlists_loaded(true);
                }
            }
            PlaylistsMsg::Open(n, r) if n == self.playlists.asked => match r {
                Ok(p) => self.show_playlist(p),
                Err(e) => tracing::warn!("cannot open the playlist: {e}"),
            },
            PlaylistsMsg::Changed(r) => self.changed(r),
            // An answer to a question asked again since.
            PlaylistsMsg::Playlists(..) | PlaylistsMsg::Open(..) => {}
        }
    }

    /// The server's playlists, asked again; those known stay until it answers.
    pub fn show_playlists(&mut self) {
        let Some(c) = self.client() else { return };
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Playlists);
        }
        self.lay_out_playlists();
        self.asked.list = self.ask(
            async move { c.get_playlists().await.map_err(|e| e.to_string()) },
            |n, r| Msg::Playlists(PlaylistsMsg::Playlists(n, r)),
        );
    }

    /// Cut the playlists into lines as wide as the grid; while a new one is named, its tile comes first.
    pub(super) fn lay_out_playlists(&mut self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let first = if lib.get_naming() {
            self.columns.saturating_sub(1).max(1)
        } else {
            self.columns
        };
        let cards: Vec<PlaylistCard> = self
            .playlists
            .known
            .iter()
            .map(|p| PlaylistCard {
                id: p.id.as_str().into(),
                name: p.name.as_str().into(),
                songs: p.song_count.unwrap_or(0) as i32,
                minutes: minutes(p.duration),
                cover: p
                    .cover_art
                    .as_deref()
                    .and_then(|c| self.covers.kept(c))
                    .unwrap_or_default(),
            })
            .collect();
        let (head, rest) = cards.split_at(first.min(cards.len()));
        self.playlists.rows = std::iter::once(head)
            .filter(|h| !h.is_empty())
            .chain(rest.chunks(self.columns))
            .map(|line| Rc::new(VecModel::from(line.to_vec())))
            .collect();
        self.playlists.lines.set_vec(
            self.playlists
                .rows
                .iter()
                .map(|r| PlaylistLine {
                    cards: ModelRc::from(Rc::clone(r)),
                })
                .collect::<Vec<_>>(),
        );
        lib.set_playlist_count(self.playlists.known.len() as i32);
    }

    pub fn wants_playlist_cover(&mut self, id: &str) {
        let Some(cover) = self
            .playlists
            .known
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.cover_art.clone())
        else {
            return;
        };
        if let Some(image) = self.covers.get(&cover) {
            self.set_cover(&cover, &image);
        }
    }

    /// Change a playlist on the server in the background, after the change before it (the server writes a
    /// playlist whole, so two at once lose one); then show what `then` says.
    fn change<F>(&mut self, change: impl FnOnce(ss::Client) -> F + Send + 'static)
    where
        F: Future<Output = Result<Then, ss::Error>> + Send + 'static,
    {
        let Some(c) = self.client() else { return };
        let before = self.playlists.changing.take();
        let to = self.to.clone();
        self.playlists.changing = Some(tokio::spawn(async move {
            if let Some(before) = before {
                let _ = before.await;
            }
            let _ = to.send(Msg::Playlists(PlaylistsMsg::Changed(
                change(c).await.map_err(|e| e.to_string()),
            )));
        }));
    }

    fn changed(&mut self, r: Result<Then, String>) {
        match r {
            Ok(Then::Stay) => {}
            Ok(Then::Playlists) => self.show_playlists(),
            Ok(Then::Open(id)) => self.open_playlist(&id),
            Err(e) => {
                tracing::warn!("the server keeps no change of the playlist: {e}");
                match &self.playlists.open {
                    Some(p) if self.view() == Some(View::Playlist) => {
                        let id = p.id.clone();
                        self.open_playlist(&id);
                    }
                    _ => self.show_playlists(),
                }
            }
        }
    }

    /// Make a playlist named `name`, of the songs `ids`.
    pub(super) fn create_playlist(&mut self, name: &str, ids: Vec<String>) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let open = !ids.is_empty();
        self.change(move |c| async move {
            let made = c.create_playlist(&name, &ids).await?;
            Ok(match made {
                Some(p) if open => Then::Open(p.id),
                _ => Then::Playlists,
            })
        });
    }

    /// The new playlist's tile was named, or given up.
    pub fn name_playlist(&mut self, name: &str) {
        if let Some(app) = self.ui() {
            app.global::<Library>().set_naming(false);
        }
        self.lay_out_playlists();
        self.create_playlist(name, Vec::new());
    }

    /// Ask for a name to save the queue under.
    pub fn save_queue(&self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_ask_text(SharedString::new());
        lib.set_ask(Ask::NameQueue);
    }

    pub fn open_playlist(&mut self, id: &str) {
        let Some(c) = self.client() else { return };
        let id = id.to_string();
        self.playlists.asked = self.ask(
            async move { c.get_playlist(&id).await.map_err(|e| e.to_string()) },
            |n, r| Msg::Playlists(PlaylistsMsg::Open(n, r)),
        );
    }

    fn show_playlist(&mut self, playlist: ss::Playlist) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let marks = self.marks();
        self.playlists.songs.set_vec(
            playlist
                .entry
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string(), marks.of(&s.id)))
                .collect::<Vec<_>>(),
        );
        let user = self
            .server
            .as_ref()
            .and_then(|s| s.client.auth().username());
        let own = match (playlist.owner.as_deref(), user) {
            (Some(owner), Some(user)) => owner == user,
            _ => true,
        };
        lib.set_playlist(PlaylistInfo {
            id: playlist.id.as_str().into(),
            name: playlist.name.as_str().into(),
            comment: playlist.comment.as_deref().unwrap_or_default().into(),
            songs: playlist.entry.len() as i32,
            minutes: minutes(Some(playlist.entry.iter().filter_map(|s| s.duration).sum())),
            owner: if own {
                SharedString::new()
            } else {
                playlist.owner.as_deref().unwrap_or_default().into()
            },
            public: playlist.public,
            own,
            cover: playlist
                .cover_art
                .as_deref()
                .and_then(|c| self.covers.get(c))
                .unwrap_or_default(),
            offline: -1,
            kept: 0,
        });
        lib.set_ask_subject(playlist.name.as_str().into());
        lib.set_view(View::Playlist);
        self.playlist_seen(&playlist);
        self.playlists.open = Some(playlist);
        self.show_offline();
    }

    /// Play the playlist `id` from its first song.
    pub fn play_playlist(&mut self, id: &str) {
        let Some(c) = self.client() else { return };
        let id = id.to_string();
        self.ask(
            async move {
                c.get_playlist(&id)
                    .await
                    .map(|p| p.entry)
                    .map_err(|e| e.to_string())
            },
            |_, r| Msg::Play(r),
        );
    }

    pub fn playlist_play(&mut self, i: usize) {
        if let Some(p) = &self.playlists.open {
            self.play(&p.entry, i);
        }
    }

    pub fn playlist_shuffle(&mut self) {
        if let Some(p) = &self.playlists.open {
            let mut songs = p.entry.clone();
            songs.shuffle(&mut rand::rng());
            self.play(&songs, 0);
        }
    }

    pub fn playlist_song(&self, i: usize) -> Option<ss::Child> {
        self.playlists
            .open
            .as_ref()
            .and_then(|p| p.entry.get(i))
            .cloned()
    }

    /// Change the open playlist here, show it, and keep the change on the server.
    fn edit(&mut self, edit: impl FnOnce(&mut ss::Playlist), update: ss::PlaylistUpdate) {
        let Some(p) = &mut self.playlists.open else {
            return;
        };
        edit(p);
        let id = p.id.clone();
        let p = p.clone();
        if let Some(known) = self.playlists.known.iter_mut().find(|k| k.id == id) {
            known.name.clone_from(&p.name);
        }
        self.show_playlist(p);
        self.change(move |c| async move {
            c.update_playlist(&id, &update).await?;
            Ok(Then::Stay)
        });
    }

    pub fn playlist_public(&mut self, on: bool) {
        self.edit(
            |p| p.public = on,
            ss::PlaylistUpdate {
                public: Some(on),
                ..Default::default()
            },
        );
    }

    pub fn playlist_remove(&mut self, i: usize) {
        if self
            .playlists
            .open
            .as_ref()
            .is_none_or(|p| i >= p.entry.len())
        {
            return;
        }
        self.edit(
            |p| {
                p.entry.remove(i);
            },
            ss::PlaylistUpdate {
                remove_indexes: vec![i],
                ..Default::default()
            },
        );
    }

    /// Move the `i`th song of the open playlist to the `to`th place.
    pub fn playlist_move(&mut self, i: usize, to: usize) {
        let Some(p) = &mut self.playlists.open else {
            return;
        };
        if i == to || i >= p.entry.len() || to >= p.entry.len() {
            return;
        }
        let song = p.entry.remove(i);
        p.entry.insert(to, song);
        let id = p.id.clone();
        let ids: Vec<String> = p.entry.iter().map(|s| s.id.clone()).collect();
        let p = p.clone();
        self.show_playlist(p);
        self.change(move |c| async move {
            c.replace_playlist(&id, &ids).await?;
            Ok(Then::Stay)
        });
    }

    /// The dialog over the open playlist was answered: rename, describe or delete it.
    pub(super) fn answer_playlist(&mut self, ask: Ask, text: String) {
        match ask {
            Ask::Rename if !text.is_empty() => self.edit(
                |p| p.name.clone_from(&text),
                ss::PlaylistUpdate {
                    name: Some(text.clone()),
                    ..Default::default()
                },
            ),
            Ask::Describe => self.edit(
                |p| p.comment = Some(text.clone()),
                ss::PlaylistUpdate {
                    comment: Some(text.clone()),
                    ..Default::default()
                },
            ),
            Ask::Delete => {
                let Some(id) = self.playlists.open.take().map(|p| p.id) else {
                    return;
                };
                self.playlists.known.retain(|p| p.id != id);
                self.show_playlists();
                self.change(move |c| async move {
                    c.delete_playlist(&id).await?;
                    Ok(Then::Playlists)
                });
            }
            _ => {}
        }
    }

    /// The user's own playlists, for the menu.
    pub(super) fn show_choices(&self) {
        let Some(app) = self.ui() else { return };
        let user = self
            .server
            .as_ref()
            .and_then(|s| s.client.auth().username());
        let choices: Vec<PlaylistChoice> = self
            .playlists
            .known
            .iter()
            .filter(|p| match (p.owner.as_deref(), user) {
                (Some(owner), Some(user)) => owner == user,
                _ => true,
            })
            .map(|p| PlaylistChoice {
                id: p.id.as_str().into(),
                name: p.name.as_str().into(),
            })
            .collect();
        app.global::<Songs>()
            .set_playlists(ModelRc::new(VecModel::from(choices)));
    }

    /// Add the songs picked to the playlist `id`; the open one shows them once the server has them.
    pub fn add_to_playlist(&mut self, id: &str) {
        let catalogue = self.catalogue();
        let ids: Vec<String> = self
            .picked_songs()
            .into_iter()
            .map(|s| s.id)
            .filter(|id| catalogue.can(id).list)
            .collect();
        if ids.is_empty() {
            return;
        }
        let open = self.playlists.open.as_ref().is_some_and(|p| p.id == id)
            && self.view() == Some(View::Playlist);
        let id = id.to_string();
        self.change(move |c| async move {
            let update = ss::PlaylistUpdate {
                add_song_ids: ids,
                ..Default::default()
            };
            c.update_playlist(&id, &update).await?;
            Ok(if open { Then::Open(id) } else { Then::Stay })
        });
    }
}

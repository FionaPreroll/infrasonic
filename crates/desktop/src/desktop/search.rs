// SPDX-License-Identifier: GPL-3.0-only
//! The search (LOC-search): what is looked for, and the albums and songs found on the server and in the local
//! library. Its state is its own: nothing outside this module reaches its fields; the albums found are read through
//! [`Found::albums`], the songs through the song-list interface ([`Found::list`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_subsonic as ss;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Desktop, Msg, SongListMut, lines, song_row, toggle_star, with};
use crate::ui::{AlbumCard, AlbumRow, App, Library, Player, SongRow, View};

/// Where the search looks (LOC-search).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchIn {
    Everywhere,
    Server,
    Local,
}

/// What is looked for, what was found, and the grid's lines and rows of it.
#[derive(Default)]
pub struct Found {
    query: String,
    result: ss::SearchResult3,
    rows: Vec<Rc<VecModel<AlbumCard>>>,
    lines: Rc<VecModel<AlbumRow>>,
    songs: Rc<VecModel<SongRow>>,
    /// The number of the latest question to the server.
    asked: u64,
}

impl std::fmt::Debug for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found")
            .field("query", &self.query)
            .field("albums", &self.result.album.len())
            .field("songs", &self.result.song.len())
            .finish_non_exhaustive()
    }
}

/// What comes back to the search.
#[derive(Debug)]
pub enum SearchMsg {
    /// What the server found.
    Found(u64, Result<ss::SearchResult3, String>),
}

impl Found {
    /// Give the window the models of the albums and the songs found.
    pub(super) fn attach(&self, lib: &Library) {
        lib.set_found_albums(ModelRc::from(Rc::clone(&self.lines)));
        lib.set_found_songs(ModelRc::from(Rc::clone(&self.songs)));
    }

    /// What is looked for.
    pub(super) fn query(&self) -> &str {
        &self.query
    }

    /// The albums found.
    pub(super) fn albums(&self) -> &[ss::Album] {
        &self.result.album
    }

    /// The lines of the albums found.
    pub(super) fn album_rows(&self) -> &[Rc<VecModel<AlbumCard>>] {
        &self.rows
    }

    /// Show the albums found in these lines, cut as wide as the grid.
    pub(super) fn set_album_rows(&mut self, rows: Vec<Rc<VecModel<AlbumCard>>>) {
        self.rows = rows;
        self.lines.set_vec(lines(&self.rows));
    }

    /// The songs found and their rows (`Source::Found`).
    pub(super) fn list(&self) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        (&self.result.song, &self.songs)
    }

    /// The songs found, to change, and their rows.
    pub(super) fn list_mut(&mut self) -> SongListMut<'_> {
        (Some(&mut self.result.song), &self.songs)
    }
}

/// The search page's callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let lib = app.global::<Library>();
    let w = on();
    lib.on_search(move |q| with(&w, move |d| d.search(&q)));
    let w = on();
    lib.on_found_play(move |i| with(&w, move |d| d.play_found(i as usize)));
    let w = on();
    lib.on_found_star(move |i| with(&w, move |d| toggle_star(d, d.found_song(i as usize))));
    let w = on();
    lib.on_found_next(move |i| with(&w, move |d| d.play_next(d.found_song(i as usize))));
}

impl Desktop {
    pub(super) fn search_msg(&mut self, msg: SearchMsg) {
        match msg {
            SearchMsg::Found(n, r) if n == self.found.asked => match r {
                Ok(found) => self.show_found(found),
                Err(e) => tracing::warn!("the server's search failed: {e}"),
            },
            // An answer to a question asked again since.
            SearchMsg::Found(..) => {}
        }
    }

    /// Search the local library now, and the server, whose finds come first once it answers.
    pub fn search(&mut self, query: &str) {
        self.found.query = query.trim().to_string();
        self.found.asked = 0;
        self.show_found(ss::SearchResult3::default());
        let local_only = self.search_scope() == SearchIn::Local;
        if let (Some(c), false) = (self.client(), self.found.query.is_empty() || local_only) {
            let q = self.found.query.clone();
            self.found.asked = self.ask(
                async move {
                    let opts = ss::SearchOptions {
                        artist_count: 0,
                        album_count: 20,
                        song_count: 50,
                        ..ss::SearchOptions::default()
                    };
                    c.search3(&q, opts).await.map_err(|e| e.to_string())
                },
                |n, r| Msg::Search(SearchMsg::Found(n, r)),
            );
        }
        if let Some(app) = self.ui() {
            app.global::<Library>().set_view(View::Search);
            app.global::<Player>().set_visualizer(false);
        }
    }

    /// Show what the server found, then what the local library holds.
    fn show_found(&mut self, mut found: ss::SearchResult3) {
        if !self.found.query.is_empty() && self.search_scope() != SearchIn::Server {
            let local = self.library.search(&self.found.query);
            found.album.extend(local.album);
            found.song.extend(local.song);
        }
        self.found.result = found;
        let marks = self.marks();
        self.found.songs.set_vec(
            self.found
                .result
                .song
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string(), marks.of(&s.id)))
                .collect::<Vec<_>>(),
        );
        self.found.rows = self.rows(&self.found.result.album);
        self.found.lines.set_vec(lines(&self.found.rows));
    }

    /// Where the search looks: beside a server as chosen on the search page, else in the local music.
    fn search_scope(&self) -> SearchIn {
        let chosen = self
            .ui()
            .map_or(0, |app| app.global::<Library>().get_search_scope());
        match (self.server.is_some(), chosen) {
            (false, _) | (true, 2) => SearchIn::Local,
            (true, 1) => SearchIn::Server,
            _ => SearchIn::Everywhere,
        }
    }

    pub fn play_found(&mut self, i: usize) {
        self.play(&self.found.result.song, i);
    }

    pub fn found_song(&self, i: usize) -> Option<ss::Child> {
        self.found.result.song.get(i).cloned()
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! The artists and the genres: all artists by letter, the open artist's page with its albums, songs played most and
//! similar artists, and the genres. Its state is its own: nothing outside this module reaches its fields; the open
//! artist's albums are read through [`Artists::albums`], its songs through the song-list interface
//! ([`Artists::list`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_core::local::Order;
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::{
    Desktop, Listing, Msg, SongListMut, artist_cover, initials, kind, lines, plain, song_row,
    toggle_star, with,
};
use crate::ui::{
    AlbumCard, AlbumRow, App, ArtistCard, ArtistHead, ArtistLine, ArtistSizes, GenreLine, GenreRow,
    Jump, Library, Links, Player, SongRow, View,
};

/// How many similar artists and songs played most an artist's page shows.
const SIMILAR: u32 = 6;
const TOP_SONGS: u32 = 5;

/// All artists, the open one, and the genres.
pub struct Artists {
    /// All artists, by letter, and the lines of them, as many side by side as `columns`.
    index: Vec<ss::ArtistIndex>,
    rows: Vec<Rc<VecModel<ArtistCard>>>,
    columns: usize,
    /// The open artist, its songs played most, its albums and similar artists.
    open: ArtistView,
    songs: Rc<VecModel<SongRow>>,
    album_rows: Vec<Rc<VecModel<AlbumCard>>>,
    albums: Rc<VecModel<AlbumRow>>,
    similar: Rc<VecModel<ArtistCard>>,
    genres: Vec<ss::Genre>,
    /// The number of the latest question for an artist to open.
    asked: u64,
}

impl Default for Artists {
    fn default() -> Self {
        Self {
            index: Vec::new(),
            rows: Vec::new(),
            columns: 1,
            open: ArtistView::default(),
            songs: Rc::default(),
            album_rows: Vec::new(),
            albums: Rc::default(),
            similar: Rc::default(),
            genres: Vec::new(),
            asked: 0,
        }
    }
}

impl std::fmt::Debug for Artists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Artists")
            .field("letters", &self.index.len())
            .field("open", &self.open.artist.id)
            .field("genres", &self.genres.len())
            .finish_non_exhaustive()
    }
}

/// An artist's page: the artist with its albums, what the server says of it, its songs played most and similar
/// artists.
#[derive(Debug, Default)]
pub struct ArtistView {
    artist: ss::Artist,
    biography: String,
    top: Vec<ss::Child>,
    similar: Vec<ss::Artist>,
}

/// What comes back to the artists and the genres.
#[derive(Debug)]
pub enum ArtistsMsg {
    /// All artists, by letter.
    Index(u64, Result<Vec<ss::ArtistIndex>, String>),
    /// The artist to open.
    Open(u64, Result<Box<ArtistView>, String>),
    /// All genres.
    Genres(u64, Result<Vec<ss::Genre>, String>),
}

impl Artists {
    /// Give the window the models of the open artist's songs, albums and similar artists.
    pub(super) fn attach(&self, lib: &Library) {
        lib.set_artist_songs(ModelRc::from(Rc::clone(&self.songs)));
        lib.set_artist_albums(ModelRc::from(Rc::clone(&self.albums)));
        lib.set_similar(ModelRc::from(Rc::clone(&self.similar)));
    }

    /// Drop the answer still to come with an artist to open.
    pub(super) fn forget_asked(&mut self) {
        self.asked = 0;
    }

    /// The open artist's albums.
    pub(super) fn albums(&self) -> &[ss::Album] {
        &self.open.artist.album
    }

    /// The lines of the open artist's albums.
    pub(super) fn album_rows(&self) -> &[Rc<VecModel<AlbumCard>>] {
        &self.album_rows
    }

    /// Show the open artist's albums in these lines, cut as wide as the grid.
    pub(super) fn set_album_rows(&mut self, rows: Vec<Rc<VecModel<AlbumCard>>>) {
        self.album_rows = rows;
        self.albums.set_vec(lines(&self.album_rows));
    }

    /// The open artist's songs played most and their rows (`Source::Artist`).
    pub(super) fn list(&self) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        (&self.open.top, &self.songs)
    }

    /// The open artist's songs played most, to change, and their rows.
    pub(super) fn list_mut(&mut self) -> SongListMut<'_> {
        (Some(&mut self.open.top), &self.songs)
    }

    /// The artists listed: all of them, the open one and those similar to it.
    fn known(&self) -> impl Iterator<Item = &ss::Artist> {
        self.index
            .iter()
            .flat_map(|g| &g.artist)
            .chain([&self.open.artist])
            .chain(&self.open.similar)
    }

    /// Show the picture `id` on the cards of the artists it belongs to (the cards' path of covers).
    pub(super) fn card_cover(&self, id: &str, image: &Image) {
        let artists: Vec<&str> = self
            .known()
            .filter(|a| artist_cover(a) == id)
            .map(|a| a.id.as_str())
            .collect();
        for line in self.rows.iter().chain([&self.similar]) {
            for i in 0..line.row_count() {
                if let Some(mut card) = line
                    .row_data(i)
                    .filter(|c| artists.contains(&c.id.as_str()))
                {
                    card.cover = image.clone();
                    line.set_row_data(i, card);
                }
            }
        }
    }

    /// Show the picture `id` on the open artist's page, if it is its (the path of covers that only `set_cover`
    /// paints).
    pub(super) fn head_cover(&self, app: &App, id: &str, image: &Image) {
        if artist_cover(&self.open.artist) == id {
            let lib = app.global::<Library>();
            let mut head = lib.get_artist();
            if head.id == self.open.artist.id.as_str() {
                head.cover = image.clone();
                lib.set_artist(head);
            }
        }
    }
}

/// The artists' and the genres' callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let lib = app.global::<Library>();
    let w = on();
    lib.on_show_artists(move || with(&w, |d| d.show_artists()));
    let w = on();
    lib.on_artist_columns(move |n| with(&w, move |d| d.set_artist_columns(n.max(1) as usize)));
    let w = on();
    lib.on_open_artist(move |id| with(&w, move |d| d.open_artist(&id)));
    let w = on();
    app.global::<Links>()
        .on_artist(move |id| with(&w, move |d| d.open_artist(&id)));
    let w = on();
    lib.on_play_artist(move |id| with(&w, move |d| d.play_artist(&id, false)));
    let w = on();
    lib.on_wants_artist_cover(move |id| with(&w, move |d| d.wants_artist_cover(&id)));
    let w = on();
    lib.on_shuffle_artists(move || {
        with(&w, |d| {
            let local = (d.ui()).is_some_and(|app| app.global::<Library>().get_artists_local());
            d.shuffle_all(local)
        })
    });
    let w = on();
    lib.on_artist_play(move || {
        with(&w, |d| {
            let id = d.artists.open.artist.id.to_string();
            d.play_artist(&id, false)
        })
    });
    let w = on();
    lib.on_artist_shuffle(move || {
        with(&w, |d| {
            let id = d.artists.open.artist.id.to_string();
            d.play_artist(&id, true)
        })
    });
    let w = on();
    lib.on_artist_star(move || with(&w, |d| d.artist_star()));
    let w = on();
    lib.on_artist_song_play(move |i| with(&w, move |d| d.artist_song_play(i as usize)));
    let w = on();
    lib.on_artist_song_star(move |i| with(&w, move |d| toggle_star(d, d.artist_song(i as usize))));
    let w = on();
    lib.on_artist_song_next(move |i| with(&w, move |d| d.play_next(d.artist_song(i as usize))));
    let w = on();
    lib.on_show_genres(move || with(&w, |d| d.show_genres()));
    let w = on();
    lib.on_sort_genres(move |i| with(&w, move |d| d.sort_genres(i)));
    let w = on();
    lib.on_open_genre(move |name| with(&w, move |d| d.show_genre(&name, false)));
    let w = on();
    lib.on_genre_tab(move |songs| with(&w, move |d| d.genre_tab(songs)));
    let w = on();
    lib.on_genre_shuffle(move || with(&w, |d| d.genre_shuffle()));
}

impl Desktop {
    pub(super) fn artists_msg(&mut self, msg: ArtistsMsg) {
        match msg {
            ArtistsMsg::Index(n, r) if n == self.asked.list => {
                self.artists.index = self.answer(r);
                self.lay_out_artists();
            }
            ArtistsMsg::Open(n, r) if n == self.artists.asked => match r {
                Ok(view) => self.show_artist(*view),
                Err(e) => tracing::warn!("cannot open the artist: {e}"),
            },
            ArtistsMsg::Genres(n, r) if n == self.asked.list => {
                self.artists.genres = self.answer(r);
                self.lay_out_genres();
            }
            // An answer to a question asked again since.
            ArtistsMsg::Index(..) | ArtistsMsg::Open(..) | ArtistsMsg::Genres(..) => {}
        }
    }

    /// All artists: of the server, or of the local library.
    pub fn show_artists(&mut self) {
        self.asked.list = 0;
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_artists_local(false);
            lib.set_view(View::Artists);
        }
        match self.client() {
            Some(c) => {
                self.asked.list = self.ask(
                    async move {
                        c.get_artists()
                            .await
                            .map(|a| a.index)
                            .map_err(|e| e.to_string())
                    },
                    |n, r| Msg::Artists(ArtistsMsg::Index(n, r)),
                );
            }
            None => {
                self.artists.index = self.library.artists();
                self.lay_out_artists();
            }
        }
    }

    /// Show the artists of `index`, as the local library has them.
    pub(super) fn show_artist_index(&mut self, index: Vec<ss::ArtistIndex>) {
        self.artists.index = index;
        self.lay_out_artists();
    }

    /// The artists' and the genres' lines hold `columns` now.
    pub fn set_artist_columns(&mut self, columns: usize) {
        if columns.max(1) != self.artists.columns {
            self.artists.columns = columns.max(1);
            self.lay_out_artists();
            self.lay_out_genres();
        }
    }

    /// Cut the artists into lines, a letter's head before its own, and note where each letter begins.
    fn lay_out_artists(&mut self) {
        let Some(app) = self.ui() else { return };
        let sizes = app.global::<ArtistSizes>();
        let mut lines = Vec::new();
        let mut jumps = Vec::new();
        let mut y = 0.0;
        self.artists.rows.clear();
        for group in &self.artists.index {
            jumps.push(Jump {
                letter: group.name.to_uppercase().into(),
                y,
            });
            lines.push(ArtistLine {
                letter: group.name.to_uppercase().into(),
                cards: ModelRc::default(),
            });
            y += sizes.get_head();
            for chunk in group.artist.chunks(self.artists.columns) {
                let row = Rc::new(VecModel::from(
                    chunk
                        .iter()
                        .map(|a| self.artist_card(a))
                        .collect::<Vec<_>>(),
                ));
                lines.push(ArtistLine {
                    letter: SharedString::new(),
                    cards: ModelRc::from(Rc::clone(&row)),
                });
                self.artists.rows.push(row);
                y += sizes.get_line();
            }
        }
        let lib = app.global::<Library>();
        lib.set_artist_lines(ModelRc::new(VecModel::from(lines)));
        lib.set_artist_jumps(ModelRc::new(VecModel::from(jumps)));
        lib.set_artist_count(
            self.artists
                .index
                .iter()
                .map(|g| g.artist.len())
                .sum::<usize>() as i32,
        );
    }

    fn artist_card(&self, a: &ss::Artist) -> ArtistCard {
        let kind = kind(&a.id);
        ArtistCard {
            id: a.id.as_str().into(),
            name: a.name.as_str().into(),
            initials: initials(&a.name, kind).into(),
            kind,
            albums: a.album_count.unwrap_or(a.album.len() as u32) as i32,
            cover: self.covers.kept(artist_cover(a)).unwrap_or_default(),
        }
    }

    /// An artist on screen has no picture yet.
    pub fn wants_artist_cover(&mut self, id: &str) {
        let Some(cover) = self
            .artists
            .known()
            .find(|a| a.id == id)
            .map(|a| artist_cover(a).to_string())
        else {
            return;
        };
        if let Some(image) = self.covers.get(&cover) {
            self.set_cover(&cover, &image);
        }
    }

    /// Open the artist `id`: of the local library now, of the server once it answers.
    pub fn open_artist(&mut self, id: &str) {
        self.artists.asked = 0;
        let local = self.in_library(id);
        if !local && let Some(app) = self.ui() {
            app.global::<Library>().set_artists_local(false);
        }
        if local {
            match self.library.artist(id) {
                Ok(artist) => {
                    let top = Vec::new();
                    self.show_artist(ArtistView {
                        artist,
                        top,
                        ..ArtistView::default()
                    });
                }
                Err(e) => tracing::warn!("cannot open the artist {id}: {e}"),
            }
        } else if let Some(c) = self.client() {
            let id = id.to_string();
            self.artists.asked = self.ask(
                async move {
                    let artist = c.get_artist(&id).await.map_err(|e| e.to_string())?;
                    // What the server says of it, and its songs played most, where it knows.
                    let info = c.get_artist_info2(&id, SIMILAR).await.unwrap_or_default();
                    let top = c
                        .get_top_songs(&artist.name, TOP_SONGS)
                        .await
                        .unwrap_or_default();
                    Ok(Box::new(ArtistView {
                        biography: info.biography.as_deref().map(plain).unwrap_or_default(),
                        similar: info
                            .similar_artist
                            .into_iter()
                            .filter(|a| !a.id.is_empty())
                            .collect(),
                        artist,
                        top,
                    }))
                },
                |n, r| Msg::Artists(ArtistsMsg::Open(n, r)),
            );
        }
    }

    fn show_artist(&mut self, view: ArtistView) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let a = &view.artist;
        let kind = kind(&a.id);
        lib.set_artist(ArtistHead {
            id: a.id.as_str().into(),
            name: a.name.as_str().into(),
            initials: initials(&a.name, kind).into(),
            kind,
            albums: a.album.len() as i32,
            songs: a.album.iter().filter_map(|a| a.song_count).sum::<u32>() as i32,
            biography: view.biography.as_str().into(),
            starred: a.starred.is_some(),
            cover: self.covers.get(artist_cover(a)).unwrap_or_default(),
        });
        let marks = self.marks();
        self.artists.songs.set_vec(
            view.top
                .iter()
                .enumerate()
                .map(|(i, s)| song_row(s, (i + 1).to_string(), marks.of(&s.id)))
                .collect::<Vec<_>>(),
        );
        self.artists.similar.set_vec(
            view.similar
                .iter()
                .map(|a| self.artist_card(a))
                .collect::<Vec<_>>(),
        );
        self.artists.open = view;
        self.artists.album_rows = self.rows(&self.artists.open.artist.album);
        self.artists.albums.set_vec(lines(&self.artists.album_rows));
        if lib.get_view() != View::Artist {
            lib.set_artist_from(lib.get_view());
        }
        lib.set_view(View::Artist);
        app.global::<Player>().set_visualizer(false);
    }

    /// Play the artist `id`'s songs, album by album, or shuffled.
    pub fn play_artist(&mut self, id: &str, shuffled: bool) {
        let order = move |mut songs: Vec<ss::Child>| {
            if shuffled {
                songs.shuffle(&mut rand::rng());
            }
            songs
        };
        if self.in_library(id) {
            match self.library.artist_songs(id) {
                Ok(songs) => self.play(&order(songs), 0),
                Err(e) => tracing::warn!("cannot play the artist {id}: {e}"),
            }
        } else {
            let (c, id) = (self.catalogue(), id.to_string());
            self.ask(
                async move {
                    c.artist_songs(&id)
                        .await
                        .map(order)
                        .map_err(|e| e.to_string())
                },
                |_, r| Msg::Play(r),
            );
        }
    }

    pub fn artist_star(&mut self) {
        let a = &self.artists.open.artist;
        let on = a.starred.is_none();
        if !self.favor(&a.id, ss::StarTarget::artist(a.id.as_str()), on) {
            return;
        }
        self.artists.open.artist.starred = on.then(|| "now".to_string());
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            let mut head = lib.get_artist();
            head.starred = on;
            lib.set_artist(head);
        }
    }

    pub fn artist_song(&self, i: usize) -> Option<ss::Child> {
        self.artists.open.top.get(i).cloned()
    }

    pub fn artist_song_play(&mut self, i: usize) {
        self.play(&self.artists.open.top, i);
    }

    /// All genres: of the server, or of the local library's albums.
    pub fn show_genres(&mut self) {
        self.asked.list = 0;
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_problem(false);
            lib.set_view(View::Genres);
        }
        match self.client() {
            Some(c) => {
                self.asked.list = self.ask(
                    async move { c.get_genres().await.map_err(|e| e.to_string()) },
                    |n, r| Msg::Artists(ArtistsMsg::Genres(n, r)),
                );
            }
            None => {
                let mut genres: Vec<ss::Genre> = Vec::new();
                for a in self.library.albums(Order::Name) {
                    let Some(name) = a.genre.filter(|g| !g.is_empty()) else {
                        continue;
                    };
                    let i = match genres.iter().position(|g| g.value == name) {
                        Some(i) => i,
                        None => {
                            genres.push(ss::Genre {
                                value: name,
                                ..ss::Genre::default()
                            });
                            genres.len() - 1
                        }
                    };
                    let g = &mut genres[i];
                    g.album_count = Some(g.album_count.unwrap_or(0) + 1);
                    g.song_count = Some(g.song_count.unwrap_or(0) + a.song_count.unwrap_or(0));
                }
                self.artists.genres = genres;
                self.lay_out_genres();
            }
        }
    }

    /// Order the genres by name (0) or by how many albums they hold (1).
    pub fn sort_genres(&mut self, order: i32) {
        if let Some(app) = self.ui() {
            app.global::<Library>().set_genre_order(order);
        }
        self.lay_out_genres();
    }

    fn lay_out_genres(&mut self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        if lib.get_genre_order() == 1 {
            self.artists
                .genres
                .sort_by_key(|g| std::cmp::Reverse(g.album_count.unwrap_or(0)));
        } else {
            self.artists
                .genres
                .sort_by_cached_key(|g| g.value.to_lowercase());
        }
        let lines = self
            .artists
            .genres
            .chunks(self.artists.columns)
            .map(|chunk| GenreLine {
                genres: ModelRc::new(VecModel::from(
                    chunk
                        .iter()
                        .map(|g| GenreRow {
                            name: g.value.as_str().into(),
                            albums: g.album_count.unwrap_or(0) as i32,
                            songs: g.song_count.unwrap_or(0) as i32,
                        })
                        .collect::<Vec<_>>(),
                )),
            })
            .collect::<Vec<_>>();
        lib.set_genre_lines(ModelRc::new(VecModel::from(lines)));
        lib.set_genre_count(self.artists.genres.len() as i32);
    }

    /// Open the genre `name` on its albums, or on its songs.
    pub fn show_genre(&mut self, name: &str, songs: bool) {
        let g = self.artists.genres.iter().find(|g| g.value == name);
        let (albums, count) = g.map_or((0, 0), |g| {
            (g.album_count.unwrap_or(0), g.song_count.unwrap_or(0))
        });
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_genre(name.into());
            lib.set_genre_albums(albums as i32);
            lib.set_genre_song_count(count as i32);
            lib.set_view(View::Genre);
        }
        self.genre_tab(songs);
    }

    /// Show the open genre's albums, or its songs.
    pub fn genre_tab(&mut self, songs: bool) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let name = lib.get_genre().to_string();
        lib.set_genre_songs(songs);
        self.open_listing(if songs {
            Listing::GenreSongs(name)
        } else {
            Listing::Genre(name)
        });
    }

    /// Play random songs of the open genre.
    pub fn genre_shuffle(&mut self) {
        let Some(app) = self.ui() else { return };
        let genre = app.global::<Library>().get_genre().to_string();
        let n = self.config.playback.random_songs.max(1);
        match self.client() {
            Some(c) => {
                self.ask(
                    async move {
                        c.get_random_songs(n, Some(&genre))
                            .await
                            .map_err(|e| e.to_string())
                    },
                    |_, r| Msg::Play(r),
                );
            }
            None => {
                let mut songs = self.library.songs(Order::Name);
                songs.retain(|s| s.genre.as_deref() == Some(genre.as_str()));
                songs.shuffle(&mut rand::rng());
                songs.truncate(n as usize);
                self.play(&songs, 0);
            }
        }
    }
}

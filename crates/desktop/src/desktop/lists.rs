// SPDX-License-Identifier: GPL-3.0-only
//! The album lists and the songs: the open list (an album list, a genre, all songs, a folder), the local
//! library's whole or the server's page by page, its albums cut into the grid's lines, and the decade Years shows.
//! Its state is its own: nothing outside this module reaches its fields; the open list is read through
//! [`Lists::listing`], its albums through [`Lists::albums`], its songs through the song-list interface
//! ([`Lists::list`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_core::local::Order;
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{Desktop, Msg, SongListMut, lines, song_row, toggle_star, with};
use crate::ui::{AlbumCard, AlbumList, AlbumRow, App, Library, SongRow, View};

/// Albums or songs asked of the server at a time.
const PAGE: u32 = 200;

/// What the open list is, so that it can grow.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Listing {
    Albums(AlbumList),
    Songs,
    /// The local library's songs beside a server.
    LocalSongs,
    /// A genre's albums, or its songs.
    Genre(String),
    GenreSongs(String),
    /// A folder of the local library, "" all library folders.
    Folder(String),
    /// A folder of the server, "" the index of its music folder.
    ServerFolder(String),
}

impl Listing {
    /// Whether it shows the local library even beside a server.
    pub(super) fn local(&self) -> bool {
        matches!(
            self,
            Listing::Albums(AlbumList::Local) | Listing::LocalSongs | Listing::Folder(_)
        )
    }
}

/// The open list: what it is, how far it came, its albums and their lines, its songs.
pub struct Lists {
    listing: Listing,
    /// The first year of the decade Years shows.
    decade: i32,
    /// Where the open list goes on, while it is not whole, and whether that is asked for already.
    next: Option<u32>,
    loading: bool,
    /// The albums of the open list, and the grid's lines of them.
    albums: Vec<ss::Album>,
    rows: Vec<Rc<VecModel<AlbumCard>>>,
    lines: Rc<VecModel<AlbumRow>>,
    /// All songs, once Songs was opened.
    songs: Vec<ss::Child>,
    songs_model: Rc<VecModel<SongRow>>,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            listing: Listing::Albums(AlbumList::All),
            decade: this_year() / 10 * 10,
            next: None,
            loading: false,
            albums: Vec::new(),
            rows: Vec::new(),
            lines: Rc::default(),
            songs: Vec::new(),
            songs_model: Rc::default(),
        }
    }
}

impl std::fmt::Debug for Lists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lists")
            .field("listing", &self.listing)
            .field("albums", &self.albums.len())
            .field("songs", &self.songs.len())
            .finish_non_exhaustive()
    }
}

/// What comes back to the album lists and the songs.
#[derive(Debug)]
pub enum ListsMsg {
    /// A page of the open album list, from `offset` on.
    Albums(u64, u32, Result<Vec<ss::Album>, String>),
    /// A page of all songs, from `offset` on.
    Songs(u64, u32, Result<Vec<ss::Child>, String>),
}

impl Lists {
    /// Give the window the models of the album grid and of the songs.
    pub(super) fn attach(&self, lib: &Library) {
        lib.set_album_rows(ModelRc::from(Rc::clone(&self.lines)));
        lib.set_songs(ModelRc::from(Rc::clone(&self.songs_model)));
    }

    /// What the open list is.
    pub(super) fn listing(&self) -> &Listing {
        &self.listing
    }

    /// The open list is whole: nothing more to ask for, nothing asked.
    pub(super) fn end(&mut self) {
        self.loading = false;
        self.next = None;
    }

    /// The albums of the open list.
    pub(super) fn albums(&self) -> &[ss::Album] {
        &self.albums
    }

    /// The lines of the open list's albums.
    pub(super) fn album_rows(&self) -> &[Rc<VecModel<AlbumCard>>] {
        &self.rows
    }

    /// Show the open list's albums in these lines, cut as wide as the grid.
    pub(super) fn set_album_rows(&mut self, rows: Vec<Rc<VecModel<AlbumCard>>>) {
        self.rows = rows;
        self.lines.set_vec(lines(&self.rows));
    }

    /// The songs of the open list and their rows (`Source::Songs`).
    pub(super) fn list(&self) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        (&self.songs, &self.songs_model)
    }

    /// The songs of the open list, to change, and their rows.
    pub(super) fn list_mut(&mut self) -> SongListMut<'_> {
        (Some(&mut self.songs), &self.songs_model)
    }
}

/// The album lists' and the songs' callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let lib = app.global::<Library>();
    let w = on();
    lib.on_show_list(move |list| with(&w, move |d| d.show_list(list)));
    let w = on();
    lib.on_show_decade(move |year| with(&w, move |d| d.show_decade(year)));
    let w = on();
    lib.on_show_songs(move || with(&w, |d| d.show_songs()));
    let w = on();
    lib.on_shuffle_all(move || with(&w, |d| d.shuffle_all(d.lists.listing.local())));
    let w = on();
    lib.on_songs_play(move |i| with(&w, move |d| d.play_songs(i as usize)));
    let w = on();
    lib.on_songs_star(move |i| with(&w, move |d| toggle_star(d, d.song(i as usize))));
    let w = on();
    lib.on_songs_next(move |i| with(&w, move |d| d.play_next(d.song(i as usize))));
    let w = on();
    lib.on_more(move || with(&w, |d| d.more()));
}

impl Desktop {
    pub(super) fn lists_msg(&mut self, msg: ListsMsg) {
        match msg {
            ListsMsg::Albums(n, offset, r) if n == self.asked.list => {
                let page = self.page(offset, r);
                self.append_albums(page);
            }
            ListsMsg::Songs(n, offset, r) if n == self.asked.list => {
                let page = self.page(offset, r);
                self.append_songs(page);
            }
            // An answer to a question asked again since.
            ListsMsg::Albums(..) | ListsMsg::Songs(..) => {}
        }
    }

    /// Open the album list `list`: the server's, or the local library's.
    pub fn show_list(&mut self, list: AlbumList) {
        if list == AlbumList::Years {
            self.show_decades();
        }
        self.open_listing(Listing::Albums(list));
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_list(list);
            lib.set_view(View::Albums);
        }
    }

    /// The decades Years offers: on a server all since the fifties, else those the library's albums are of.
    fn show_decades(&mut self) {
        let mut decades: Vec<i32> = if self.server.is_some() {
            (195..=this_year() / 10).rev().map(|d| d * 10).collect()
        } else {
            self.library
                .albums(Order::Year)
                .iter()
                .filter_map(|a| a.year)
                .map(|y| y / 10 * 10)
                .collect()
        };
        decades.dedup();
        if !decades.contains(&self.lists.decade) {
            self.lists.decade = decades.first().copied().unwrap_or(self.lists.decade);
        }
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_decades(ModelRc::new(VecModel::from(decades)));
            lib.set_decade(self.lists.decade);
        }
    }

    /// Years: the albums of the decade beginning with `year`, the newest first.
    pub fn show_decade(&mut self, year: i32) {
        self.lists.decade = year;
        if let Some(app) = self.ui() {
            app.global::<Library>().set_decade(year);
        }
        self.open_listing(Listing::Albums(AlbumList::Years));
    }

    pub fn show_songs(&mut self) {
        self.open_listing(Listing::Songs);
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_songs_local(false);
            lib.set_view(View::Songs);
        }
    }

    /// Open `listing` where it is shown: the local library's whole, the server's page by page.
    pub(super) fn open_listing(&mut self, listing: Listing) {
        self.asked.list = 0;
        self.lists.next = None;
        self.lists.loading = false;
        let songs = matches!(
            listing,
            Listing::Songs
                | Listing::LocalSongs
                | Listing::GenreSongs(_)
                | Listing::Folder(_)
                | Listing::ServerFolder(_)
        );
        if songs {
            self.lists.songs.clear();
            self.lists.songs_model.set_vec(Vec::new());
        } else {
            self.lists.albums.clear();
        }
        // A new list starts at the top.
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            if songs {
                lib.set_songs_scroll(0.0);
            } else {
                lib.set_albums_scroll(0.0);
            }
        }
        self.lists.listing = listing.clone();
        let genre = |g: &Option<String>, name: &str| g.as_deref() == Some(name);
        match listing {
            _ if self.server.is_some() && !listing.local() => {
                self.lists.next = Some(0);
            }
            Listing::Albums(list) => {
                let mut albums = match list {
                    AlbumList::Recent => self.library.albums(Order::Added),
                    AlbumList::Years => self.library.albums(Order::Year),
                    _ => self.library.albums(Order::Name),
                };
                let decade = self.lists.decade..self.lists.decade + 10;
                match list {
                    AlbumList::Random => albums.shuffle(&mut rand::rng()),
                    AlbumList::Favorites => albums.retain(|a| a.starred.is_some()),
                    AlbumList::Years => {
                        albums.retain(|a| a.year.is_some_and(|y| decade.contains(&y)))
                    }
                    _ => {}
                }
                self.lists.albums = albums;
            }
            Listing::Genre(g) => {
                self.lists.albums = self.library.albums(Order::Name);
                self.lists.albums.retain(|a| genre(&a.genre, &g));
            }
            Listing::Songs | Listing::LocalSongs => {
                self.append_songs(self.library.songs(Order::Name))
            }
            Listing::GenreSongs(g) => {
                let mut songs = self.library.songs(Order::Name);
                songs.retain(|s| genre(&s.genre, &g));
                self.append_songs(songs);
            }
            Listing::Folder(id) => self.fill_folder(&id),
            Listing::ServerFolder(_) => {}
        }
        self.relayout();
        if let Some(app) = self.ui() {
            app.global::<Library>().set_problem(false);
        }
        self.show_song_jumps();
        self.show_count();
        self.more();
    }

    /// The open list is scrolled near its end: ask for more of it, if there is more.
    pub fn more(&mut self) {
        let (Some(offset), false, Some(c)) = (self.lists.next, self.lists.loading, self.client())
        else {
            return;
        };
        self.lists.loading = true;
        self.asked.list = match self.lists.listing.clone() {
            // The local library's folders and songs come whole.
            Listing::Folder(_) | Listing::LocalSongs => {
                self.lists.loading = false;
                return;
            }
            Listing::ServerFolder(id) => self.ask_server_folder(c, id),
            Listing::Genre(g) => self.ask(
                async move {
                    c.get_albums_by_genre(&g, PAGE, offset)
                        .await
                        .map_err(|e| e.to_string())
                },
                move |n, r| Msg::Lists(ListsMsg::Albums(n, offset, r)),
            ),
            Listing::GenreSongs(g) => self.ask(
                async move {
                    c.get_songs_by_genre(&g, PAGE, offset)
                        .await
                        .map_err(|e| e.to_string())
                },
                move |n, r| Msg::Lists(ListsMsg::Songs(n, offset, r)),
            ),
            Listing::Albums(list) => {
                let kind = match list {
                    AlbumList::Random => ss::AlbumListType::Random,
                    AlbumList::Favorites => ss::AlbumListType::Starred,
                    AlbumList::Recent => ss::AlbumListType::Newest,
                    AlbumList::Played => ss::AlbumListType::Recent,
                    AlbumList::Frequent => ss::AlbumListType::Frequent,
                    AlbumList::Highest => ss::AlbumListType::Highest,
                    AlbumList::Years => ss::AlbumListType::ByYear {
                        from: self.lists.decade + 9,
                        to: self.lists.decade,
                    },
                    _ => ss::AlbumListType::AlphabeticalByName,
                };
                self.ask(
                    async move {
                        c.get_album_list2(kind, PAGE, offset)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |n, r| Msg::Lists(ListsMsg::Albums(n, offset, r)),
                )
            }
            Listing::Songs => self.ask(
                async move {
                    let opts = ss::SearchOptions {
                        artist_count: 0,
                        album_count: 0,
                        song_count: PAGE,
                        song_offset: offset,
                        ..ss::SearchOptions::default()
                    };
                    // All songs: an empty search, as Navidrome and gonic answer it.
                    c.search3("", opts)
                        .await
                        .map(|r| r.song)
                        .map_err(|e| e.to_string())
                },
                move |n, r| Msg::Lists(ListsMsg::Songs(n, offset, r)),
            ),
        };
    }

    /// How many the open list holds, once it is whole.
    fn show_count(&self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_complete(self.lists.next.is_none());
        lib.set_album_count(self.lists.albums.len() as i32);
        lib.set_song_count(self.lists.songs.len() as i32);
    }

    fn append_albums(&mut self, page: Vec<ss::Album>) {
        // The last line may take some of them; the lines from there on are made anew.
        let first = self.lists.albums.len() / self.columns;
        self.lists.albums.extend(page);
        self.lists.rows.truncate(first);
        while self.lists.lines.row_count() > first {
            self.lists.lines.remove(first);
        }
        for line in self.rows(&self.lists.albums[first * self.columns..]) {
            self.lists.lines.push(AlbumRow {
                cards: ModelRc::from(Rc::clone(&line)),
            });
            self.lists.rows.push(line);
        }
        self.show_count();
    }

    pub(super) fn append_songs(&mut self, page: Vec<ss::Child>) {
        let first = self.lists.songs.len();
        let marks = self.marks();
        for (i, s) in page.iter().enumerate() {
            self.lists
                .songs_model
                .push(song_row(s, (first + i + 1).to_string(), marks.of(&s.id)));
        }
        self.lists.songs.extend(page);
        self.show_count();
    }

    /// Show the page or what went wrong, and where the list goes on from.
    fn page<T>(&mut self, offset: u32, r: Result<Vec<T>, String>) -> Vec<T> {
        self.lists.loading = false;
        let page = self.answer(r);
        let whole =
            page.len() < PAGE as usize || self.lists.listing == Listing::Albums(AlbumList::Random);
        self.lists.next = (!whole).then(|| offset + page.len() as u32);
        page
    }

    /// Play random songs, as many as set: of the server, or of the local library where there is none or the page is
    /// one of Local (`local`).
    pub fn shuffle_all(&mut self, local: bool) {
        let n = self.config.playback.random_songs.max(1);
        match self.client() {
            Some(c) if !local => {
                self.ask(
                    async move { c.get_random_songs(n, None).await.map_err(|e| e.to_string()) },
                    |_, r| Msg::Play(r),
                );
            }
            _ => {
                let mut songs = self.library.songs(Order::Name);
                songs.shuffle(&mut rand::rng());
                songs.truncate(n as usize);
                self.play(&songs, 0);
            }
        }
    }

    pub fn play_songs(&mut self, i: usize) {
        self.play(&self.lists.songs, i);
    }

    pub fn song(&self, i: usize) -> Option<ss::Child> {
        self.lists.songs.get(i).cloned()
    }
}

/// The year it is, near enough for its decade.
fn this_year() -> i32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    1970 + (secs / 31_556_952) as i32
}

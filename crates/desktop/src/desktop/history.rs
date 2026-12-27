// SPDX-License-Identifier: GPL-3.0-only
//! The pages visited, for the mouse's back and forward buttons (NAV-history). A page is noted once it shows,
//! however it was opened; one gone back to is opened again as it was left ([`Desktop::return_to`]). Its state is
//! its own: nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::Weak;

use slint::ComponentHandle;

use super::lists::Listing;
use super::server_folders::Way;
use super::{Desktop, with};
use crate::ui::{App, Library, Player, Podcasts, View, Visited};

/// How many pages are remembered.
const PAGES: usize = 100;

/// A page and what it shows.
#[derive(Debug, Clone, PartialEq)]
enum Page {
    /// An album list, a genre, songs, or a folder of the local library.
    List(View, Listing),
    /// A folder of the server, by the way down to it.
    ServerFolder(Way),
    /// All artists, or the local library's beside a server.
    Artists(bool),
    Album(String),
    Artist(String),
    Playlist(String),
    Podcast(String),
    /// A page there is only one of.
    Only(View),
}

impl Page {
    fn view(&self) -> View {
        match self {
            Page::List(view, _) | Page::Only(view) => *view,
            Page::ServerFolder(_) => View::Folders,
            Page::Artists(_) => View::Artists,
            Page::Album(_) => View::Album,
            Page::Artist(_) => View::Artist,
            Page::Playlist(_) => View::Playlist,
            Page::Podcast(_) => View::Podcast,
        }
    }
}

/// The pages visited, oldest first, and the one the user is at.
#[derive(Debug, Default)]
pub struct History {
    pages: Vec<Page>,
    at: usize,
    /// The page shown last: until the server answers, not yet the one gone back to.
    shown: Option<Page>,
    /// A page's link back was clicked, and its page is not shown yet.
    linked: bool,
}

impl History {
    /// `page` is shown. Whether it is one gone back or forward to.
    fn show(&mut self, page: Page) -> bool {
        if self.shown.as_ref() == Some(&page) {
            return false;
        }
        self.shown = Some(page.clone());
        let linked = std::mem::take(&mut self.linked);
        if self.pages.get(self.at) == Some(&page) {
            return true;
        }
        // A link back to the page before is a step back, not another page.
        if linked && self.at > 0 && self.pages[self.at - 1] == page {
            self.at -= 1;
            return true;
        }
        self.pages.truncate(self.at + 1);
        if self.pages.len() == PAGES {
            self.pages.remove(0);
        }
        self.pages.push(page);
        self.at = self.pages.len() - 1;
        false
    }

    /// Go `by` pages forward, or back where negative: the page there, if there is one.
    fn step(&mut self, by: isize) -> Option<Page> {
        let at = self.at.checked_add_signed(by)?;
        let page = self.pages.get(at)?.clone();
        self.at = at;
        Some(page)
    }

    /// The view the page the user is at was opened from: the last one before of another kind.
    fn from(&self) -> Option<View> {
        let view = self.pages.get(self.at)?.view();
        let before = self.pages[..self.at].iter().rev().map(Page::view);
        before.into_iter().find(|v| *v != view)
    }
}

/// The callbacks of the pages visited.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let visited = app.global::<Visited>();
    // Every callback notes the page shown once it ran.
    let w = on();
    visited.on_shown(move || with(&w, |_| ()));
    let w = on();
    visited.on_link_back(move || with(&w, |d| d.history.linked = true));
    let w = on();
    visited.on_step(move |by| with(&w, move |d| d.step(by as isize)));
}

impl Desktop {
    /// Note the page shown, if it is another one than before.
    pub(super) fn note_page(&mut self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let view = lib.get_view();
        if !self.history.show(self.page_of(&app, view)) {
            return;
        }
        if let Some(from) = self.history.from() {
            match view {
                View::Album => lib.set_album_from(from),
                View::Artist => lib.set_artist_from(from),
                _ => {}
            }
        }
    }

    /// Another server's pages are not gone back to.
    pub(super) fn forget_pages(&mut self) {
        self.history = History::default();
        self.lists.forget_left();
        self.note_page();
    }

    /// The page `view` is, with what it shows now.
    fn page_of(&self, app: &App, view: View) -> Page {
        let lib = app.global::<Library>();
        match view {
            View::Albums | View::Songs | View::Genre | View::Folders => {
                match self.lists.listing() {
                    Listing::ServerFolder(_) => Page::ServerFolder(self.browse.way()),
                    listing => Page::List(view, listing.clone()),
                }
            }
            View::Artists => Page::Artists(lib.get_artists_local()),
            View::Album => Page::Album(lib.get_album().id.into()),
            View::Artist => Page::Artist(lib.get_artist().id.into()),
            View::Playlist => Page::Playlist(lib.get_playlist().id.into()),
            View::Podcast => Page::Podcast(app.global::<Podcasts>().get_head().id.into()),
            view => Page::Only(view),
        }
    }

    /// Go `by` pages forward, or back where negative.
    fn step(&mut self, by: isize) {
        let (Some(page), Some(app)) = (self.history.step(by), self.ui()) else {
            return;
        };
        // What was still to open would come over the page gone to.
        self.album.forget_asked();
        self.artists.forget_asked();
        self.playlists.forget_asked();
        app.global::<Player>().set_visualizer(false);
        let lib = app.global::<Library>();
        let view = page.view();
        // What it shows is still there; a list the server did not answer for is asked for again.
        let there = self.page_of(&app, view) == page;
        match page {
            Page::List(..) | Page::ServerFolder(_) if there && !lib.get_problem() => {
                lib.set_view(view);
                self.resume_listing();
            }
            Page::Album(_) | Page::Artist(_) | Page::Playlist(_) if there => lib.set_view(view),
            Page::List(_, listing) => self.return_to(listing),
            Page::ServerFolder(way) => {
                let id = self.browse.go(way);
                self.show_server_folder(id);
            }
            Page::Artists(true) => self.show_local_artists(),
            Page::Artists(false) => self.show_artists(),
            Page::Album(id) => self.open(&id),
            Page::Artist(id) => self.open_artist(&id),
            Page::Playlist(id) => self.open_playlist(&id),
            Page::Podcast(id) => self.open_podcast(&id),
            Page::Only(View::Genres) => self.show_genres(),
            Page::Only(View::Playlists) => self.show_playlists(),
            Page::Only(View::Podcasts) => self.show_podcasts(),
            Page::Only(View::Radio) => self.show_radio(),
            Page::Only(View::Shares) => self.show_shares(),
            Page::Only(View::Bookmarks) => self.show_bookmarks(),
            Page::Only(view) => lib.set_view(view),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str) -> Page {
        Page::Album(id.into())
    }

    #[test]
    fn a_page_opened_after_going_back_replaces_those_ahead() {
        let mut h = History::default();
        for id in ["a", "b", "b", "c"] {
            assert!(!h.show(album(id)));
        }
        assert_eq!(h.step(1), None);
        assert_eq!(h.step(-1), Some(album("b")));
        // Until the server answers, the page before stays shown.
        assert!(!h.show(album("c")));
        assert!(h.show(album("b")));
        assert_eq!(h.step(1), Some(album("c")));
        assert!(h.show(album("c")));
        assert_eq!(h.step(-1), Some(album("b")));
        assert_eq!(h.step(-1), Some(album("a")));
        assert_eq!(h.step(-1), None);
        assert!(h.show(album("a")));
        assert!(!h.show(album("d")));
        assert_eq!(h.step(1), None);
        assert_eq!(h.step(-1), Some(album("a")));
    }

    #[test]
    fn a_link_back_is_a_step_back_only_to_the_page_before() {
        let mut h = History::default();
        let settings = || Page::Only(View::Settings);
        h.show(settings());
        h.show(album("a"));
        h.linked = true;
        assert!(h.show(settings()));
        assert_eq!(h.step(1), Some(album("a")));
        h.show(album("a"));
        h.show(album("b"));
        assert_eq!(h.from(), Some(View::Settings));
        h.linked = true;
        assert!(!h.show(settings()));
        assert_eq!(h.step(-1), Some(album("b")));
    }

    #[test]
    fn the_oldest_pages_are_forgotten() {
        let mut h = History::default();
        for i in 0..PAGES + 5 {
            h.show(album(&i.to_string()));
        }
        assert_eq!(h.pages.len(), PAGES);
        assert_eq!(h.step(1 - PAGES as isize), Some(album("5")));
        assert_eq!(h.step(-1), None);
    }
}

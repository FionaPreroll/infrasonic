// SPDX-License-Identifier: GPL-3.0-only
//! The sections and album lists in the user's order (NAV-config): the sidebar, the rail, the tabs and More, and
//! Settings › Appearance › Navigation; and the local library's songs by title, with the letters that jump through
//! them (LOC-browse).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Weak;

use infrasonic_core::settings::{AlbumList as SharedList, Section as Shared, Shown};
use infrasonic_library::text::sort_key;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Desktop, Listing, with};
use crate::ui::{
    AlbumList, App, Jump, Library, ListRow, NavRow, Podcasts, Radio, Section, Settings, Shares,
    SongSizes, View,
};

/// The sections the compact layout shows as tabs, besides Search and More.
const TABS: usize = 3;

fn section(s: Shared) -> Section {
    match s {
        Shared::Albums => Section::Albums,
        Shared::Artists => Section::Artists,
        Shared::Songs => Section::Songs,
        Shared::Genres => Section::Genres,
        Shared::Playlists => Section::Playlists,
        Shared::Folders => Section::Folders,
        Shared::Local => Section::Local,
        Shared::Podcasts => Section::Podcasts,
        Shared::Radio => Section::Radio,
        Shared::Shares => Section::Shares,
        Shared::Bookmarks => Section::Bookmarks,
        Shared::Offline => Section::Offline,
    }
}

/// The player's own album list for one of the shared settings.
fn list(l: SharedList) -> AlbumList {
    match l {
        SharedList::All => AlbumList::All,
        SharedList::Random => AlbumList::Random,
        SharedList::Favorites => AlbumList::Favorites,
        SharedList::TopRated => AlbumList::Highest,
        SharedList::Newest => AlbumList::Recent,
        SharedList::Recent => AlbumList::Played,
        SharedList::Frequent => AlbumList::Frequent,
    }
}

/// The first letter a title is sorted by, as the artists' letters: `#` for what does not begin with one.
fn letter(title: &str) -> String {
    sort_key(title)
        .chars()
        .next()
        .filter(|c| c.is_alphabetic())
        .map_or("#".into(), |c| c.to_uppercase().collect())
}

/// Where each first letter begins among `titles`, in lines of `line` pixels; a letter that comes again further down
/// (signs after the letters) keeps its first place.
pub(super) fn jumps<'a>(titles: impl Iterator<Item = &'a str>, line: f32) -> Vec<Jump> {
    let mut seen = HashSet::new();
    titles
        .enumerate()
        .filter_map(|(i, t)| {
            let l = letter(t);
            seen.insert(l.clone()).then(|| Jump {
                letter: l.into(),
                y: i as f32 * line,
            })
        })
        .collect()
}

/// The sidebar's callbacks: the album lists folded, the local library's songs, and its sections and album lists
/// shown or moved in the settings.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let lib = app.global::<Library>();
    let w = on();
    lib.on_show_local_songs(move || with(&w, |d| d.show_local_songs()));
    let w = on();
    lib.on_fold(move |folded| with(&w, move |d| d.fold_lists(folded)));
    let settings = app.global::<Settings>();
    let w = on();
    settings.on_nav_shown(move |i, on| with(&w, move |d| d.nav_shown(i as usize, on)));
    let w = on();
    settings.on_nav_move(move |i, by| with(&w, move |d| d.nav_move(i as usize, by)));
    let w = on();
    settings.on_list_shown(move |i, on| with(&w, move |d| d.list_shown(i as usize, on)));
    let w = on();
    settings.on_list_move(move |i, by| with(&w, move |d| d.list_move(i as usize, by)));
}

impl Desktop {
    /// Whether the player offers `s` now: the server's sections only with a server, and those of what it has.
    fn offers(&self, app: &App, s: Shared) -> bool {
        let server = self.server.is_some();
        match s {
            Shared::Albums | Shared::Artists | Shared::Songs | Shared::Genres | Shared::Folders => {
                true
            }
            Shared::Playlists | Shared::Local | Shared::Bookmarks | Shared::Offline => server,
            Shared::Podcasts => server && app.global::<Podcasts>().get_can(),
            Shared::Radio => server && app.global::<Radio>().get_can(),
            Shared::Shares => server && app.global::<Shares>().get_can(),
        }
    }

    /// Whether the player offers the album list `l` now: recently played, most played and top rated are the
    /// server's.
    fn offers_list(&self, l: SharedList) -> bool {
        self.server.is_some()
            || matches!(
                l,
                SharedList::All | SharedList::Random | SharedList::Favorites | SharedList::Newest
            )
    }

    /// The sections offered now, in the user's order, shown or not.
    fn offered(&self, app: &App) -> Vec<Shown<Shared>> {
        let nav = &self.config.appearance.navigation;
        nav.sections
            .iter()
            .filter(|s| self.offers(app, s.id))
            .copied()
            .collect()
    }

    fn offered_lists(&self) -> Vec<Shown<SharedList>> {
        let nav = &self.config.appearance.navigation;
        nav.album_lists
            .iter()
            .filter(|l| self.offers_list(l.id))
            .copied()
            .collect()
    }

    /// The album lists shown, Years after them; Albums opens the first.
    pub(super) fn shown_lists(&self) -> Vec<AlbumList> {
        self.offered_lists()
            .iter()
            .filter(|l| l.shown)
            .map(|l| list(l.id))
            .chain([AlbumList::Years])
            .collect()
    }

    /// Show the sections and album lists as they are set and offered now.
    pub(super) fn show_nav(&self) {
        let Some(app) = self.ui() else { return };
        let offered = self.offered(&app);
        let shown: Vec<Section> = offered
            .iter()
            .filter(|s| s.shown)
            .map(|s| section(s.id))
            .collect();
        let lib = app.global::<Library>();
        let (bar, rest) = shown.split_at(shown.len().min(TABS));
        lib.set_bar(ModelRc::new(VecModel::from(bar.to_vec())));
        lib.set_rest(ModelRc::new(VecModel::from(rest.to_vec())));
        lib.set_sections(ModelRc::new(VecModel::from(shown)));
        lib.set_lists(ModelRc::new(VecModel::from(self.shown_lists())));
        lib.set_lists_folded(self.config.appearance.navigation.albums_folded);
        // New models: the switches show the setting again, also where it was refused.
        let s = app.global::<Settings>();
        s.set_nav(ModelRc::new(VecModel::from(
            offered
                .iter()
                .map(|r| NavRow {
                    section: section(r.id),
                    shown: r.shown,
                })
                .collect::<Vec<_>>(),
        )));
        s.set_nav_lists(ModelRc::new(VecModel::from(
            self.offered_lists()
                .iter()
                .map(|r| ListRow {
                    list: list(r.id),
                    shown: r.shown,
                })
                .collect::<Vec<_>>(),
        )));
    }

    fn nav_changed(&self) {
        self.save();
        self.show_nav();
    }

    /// Fold the album lists below Albums away, or out again.
    pub fn fold_lists(&mut self, folded: bool) {
        self.config.appearance.navigation.albums_folded = folded;
        self.nav_changed();
    }

    /// Show or hide the `i`th section offered. One stays shown.
    pub fn nav_shown(&mut self, i: usize, on: bool) {
        let Some(app) = self.ui() else { return };
        let offered = self.offered(&app);
        if let Some(s) = offered.get(i).map(|s| s.id) {
            let others = offered.iter().any(|o| o.shown && o.id != s);
            if on || others {
                self.config.appearance.navigation.set_shown(s, on);
            }
        }
        self.nav_changed();
    }

    /// Move the `i`th section offered by `by` places among those offered.
    pub fn nav_move(&mut self, i: usize, by: i32) {
        let Some(app) = self.ui() else { return };
        let ids: Vec<Shared> = self.offered(&app).iter().map(|s| s.id).collect();
        if let Some((s, target)) = moved(&ids, i, by) {
            let nav = &mut self.config.appearance.navigation;
            let to = nav.sections.iter().position(|e| e.id == target);
            nav.move_section(s, to.unwrap_or(nav.sections.len()));
        }
        self.nav_changed();
    }

    pub fn list_shown(&mut self, i: usize, on: bool) {
        if let Some(l) = self.offered_lists().get(i) {
            self.config
                .appearance
                .navigation
                .set_album_list_shown(l.id, on);
        }
        self.nav_changed();
    }

    pub fn list_move(&mut self, i: usize, by: i32) {
        let ids: Vec<SharedList> = self.offered_lists().iter().map(|l| l.id).collect();
        if let Some((l, target)) = moved(&ids, i, by) {
            let nav = &mut self.config.appearance.navigation;
            let to = nav.album_lists.iter().position(|e| e.id == target);
            nav.move_album_list(l, to.unwrap_or(nav.album_lists.len()));
        }
        self.nav_changed();
    }

    /// Open the first section shown, where the albums are not among them (at the start).
    pub(super) fn open_first_section(&mut self) {
        let Some(app) = self.ui() else { return };
        let shown: Vec<Shared> = self
            .offered(&app)
            .iter()
            .filter(|s| s.shown)
            .map(|s| s.id)
            .collect();
        match shown.first() {
            // Podcasts, radio and shares are offered once the server said it has them.
            None | Some(Shared::Albums | Shared::Podcasts | Shared::Radio | Shared::Shares) => {}
            Some(Shared::Artists) => self.show_artists(),
            Some(Shared::Songs) => self.show_songs(),
            Some(Shared::Genres) => self.show_genres(),
            Some(Shared::Playlists) => self.show_playlists(),
            Some(Shared::Folders) if self.server.is_some() => self.show_server_folders(),
            Some(Shared::Folders) => self.show_folders(),
            Some(Shared::Local) => self.show_list(AlbumList::Local),
            Some(Shared::Bookmarks) => self.show_bookmarks(),
            Some(Shared::Offline) => app.global::<Library>().set_view(View::Offline),
        }
    }

    /// The local library's songs by title, as a tab of Local beside a server.
    pub fn show_local_songs(&mut self) {
        self.open_listing(Listing::LocalSongs);
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_artists_local(false);
            lib.set_songs_local(true);
            lib.set_view(View::Songs);
        }
    }

    /// The letters beside the song list, where it holds the local library's songs by title.
    pub(super) fn show_song_jumps(&self) {
        let Some(app) = self.ui() else { return };
        let by_title = *self.lists.listing() == Listing::LocalSongs
            || (*self.lists.listing() == Listing::Songs && self.server.is_none());
        let jumps = if by_title {
            // Without the artist under the title (in its column instead), a song's line is lower.
            let sizes = app.global::<SongSizes>();
            let artist_column = (self.config.appearance.columns.songs)
                .contains(&infrasonic_core::settings::Column::Artist);
            let line = if artist_column {
                sizes.get_short_line()
            } else {
                sizes.get_line()
            };
            jumps(self.lists.list().0.iter().map(|s| s.title.as_str()), line)
        } else {
            Vec::new()
        };
        app.global::<Library>()
            .set_song_jumps(ModelRc::new(VecModel::from(jumps)));
    }
}

/// The entry at `i` and the one it goes to when moved by `by` places, kept within `ids`.
fn moved<T: Copy + PartialEq>(ids: &[T], i: usize, by: i32) -> Option<(T, T)> {
    let from = *ids.get(i)?;
    let to = (i as i64 + i64::from(by)).clamp(0, ids.len() as i64 - 1) as usize;
    (to != i).then(|| (from, ids[to]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_begin_where_their_first_title_is() {
        let titles = [
            "1999", "Abc", "Another", "The Beat", "beta", "Échos", "Zed", "~x",
        ];
        let got: Vec<(String, f32)> = jumps(titles.into_iter(), 10.0)
            .into_iter()
            .map(|j| (j.letter.to_string(), j.y))
            .collect();
        assert_eq!(
            got,
            [
                ("#".to_string(), 0.0),
                ("A".into(), 10.0),
                ("B".into(), 30.0),
                ("E".into(), 50.0),
                ("Z".into(), 60.0),
            ]
        );
    }

    #[test]
    fn a_move_stays_within_the_list() {
        let ids = [1, 2, 3];
        assert_eq!(moved(&ids, 0, 1), Some((1, 2)));
        assert_eq!(moved(&ids, 0, 9), Some((1, 3)));
        assert_eq!(moved(&ids, 2, -5), Some((3, 1)));
        assert_eq!(moved(&ids, 1, 0), None);
        assert_eq!(moved(&ids, 7, 1), None);
    }
}

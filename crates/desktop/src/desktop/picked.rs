// SPDX-License-Identifier: GPL-3.0-only
//! Picking songs in a list (LIB-select): one, besides those picked, or a range; and the menu on the songs picked, to
//! play or queue them, make them favorites, rate them, add them to a playlist, keep them offline or edit their tags.
//! Its state is its own: nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::Weak;

use infrasonic_core::catalogue::Source as Where;
use infrasonic_subsonic as ss;
use slint::{ComponentHandle, Model, SharedString};

use super::{Desktop, Msg, playlists, with};
use crate::ui::{App, Ask, Library, Pick, Songs, Source};

/// The list songs are picked in and the song a range of them starts at, and the number of the question for the
/// playlists the menu offers.
#[derive(Debug, Default)]
pub struct Picking {
    picked: Option<(Source, usize)>,
    choices: u64,
}

impl Picking {
    /// The number of the latest question for the playlists the menu offers.
    pub(super) fn choices(&self) -> u64 {
        self.choices
    }
}

/// The callbacks of the song lists' picking and of the menu on the songs picked.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let songs = app.global::<Songs>();
    let w = on();
    songs.on_pick(move |source, i, how| with(&w, move |d| d.pick(source, i as usize, how)));
    let w = on();
    songs.on_context(move |source, i| with(&w, move |d| d.context(source, i as usize)));
    let w = on();
    songs.on_play(move || with(&w, |d| d.play_picked()));
    let w = on();
    songs.on_play_next(move || with(&w, |d| d.picked_next()));
    let w = on();
    songs.on_enqueue(move || with(&w, |d| d.enqueue_picked()));
    let w = on();
    songs.on_favor(move || with(&w, |d| d.favor_picked()));
    let w = on();
    songs.on_rate(move |n| with(&w, move |d| d.rate_picked(n.clamp(0, 5) as u8)));
    let w = on();
    songs.on_add_to(move |id| with(&w, move |d| d.add_to_playlist(&id)));
    let w = on();
    songs.on_new_playlist(move || with(&w, |d| d.new_playlist_of_picked()));
    let w = on();
    songs.on_keep(move || with(&w, |d| d.keep_picked()));
    let w = on();
    songs.on_unkeep(move || with(&w, |d| d.unkeep_picked()));
    let w = on();
    songs.on_edit_tags(move || with(&w, |d| d.edit_picked_tags()));
}

impl Desktop {
    /// Pick the `i`th song of a list: alone, besides those picked (or no longer), or all from the last one picked.
    pub fn pick(&mut self, source: Source, i: usize, how: Pick) {
        if let Some((before, _)) = self.picking.picked.filter(|(s, _)| *s != source) {
            self.mark(before, |_, _| false);
        }
        let anchor = match self.picking.picked {
            Some((s, a)) if s == source && how == Pick::Range => a,
            _ => i,
        };
        let (from, to) = (anchor.min(i), anchor.max(i));
        self.mark(source, |j, was| match how {
            Pick::One => j == i,
            Pick::Toggle => was != (j == i),
            Pick::Range => (from..=to).contains(&j),
        });
        self.picking.picked = Some((source, anchor));
    }

    /// Mark the rows of a list picked or not, by their place and whether they were.
    fn mark(&self, source: Source, picked: impl Fn(usize, bool) -> bool) {
        let rows = self.list(source).1;
        for j in 0..rows.row_count() {
            if let Some(mut row) = rows.row_data(j) {
                let now = picked(j, row.selected);
                if now != row.selected {
                    row.selected = now;
                    rows.set_row_data(j, row);
                }
            }
        }
    }

    /// The songs picked, in the order of their list.
    pub(super) fn picked_songs(&self) -> Vec<ss::Child> {
        let Some((source, _)) = self.picking.picked else {
            return Vec::new();
        };
        let (songs, rows) = self.list(source);
        rows.iter()
            .zip(songs)
            .filter(|(row, _)| row.selected)
            .map(|(_, s)| s.clone())
            .collect()
    }

    /// Open the menu on the `i`th song of a list, and on those picked with it.
    pub fn context(&mut self, source: Source, i: usize) {
        let picked = self.picking.picked.is_some_and(|(s, _)| s == source)
            && self
                .list(source)
                .1
                .row_data(i)
                .is_some_and(|row| row.selected);
        if !picked {
            self.pick(source, i, Pick::One);
        }
        let Some(app) = self.ui() else { return };
        let songs = app.global::<Songs>();
        let picked = self.picked_songs();
        songs.set_count(picked.len() as i32);
        let catalogue = self.catalogue();
        songs.set_local(
            picked
                .iter()
                .all(|s| catalogue.source(&s.id) == Where::Library),
        );
        songs.set_rating(self.picked_rating(&picked));
        self.show_choices();
        self.show_picked_kept();
        songs.set_menu(true);
        if let Some(c) = self.client() {
            self.picking.choices = self.ask(
                async move { c.get_playlists().await.map_err(|e| e.to_string()) },
                |n, r| Msg::Playlists(playlists::PlaylistsMsg::Playlists(n, r)),
            );
        }
    }

    pub fn play_picked(&mut self) {
        self.play(&self.picked_songs(), 0);
    }

    pub fn picked_next(&mut self) {
        self.enqueue(&self.picked_songs(), true);
    }

    pub fn enqueue_picked(&mut self) {
        self.enqueue(&self.picked_songs(), false);
    }

    /// Make the songs picked favorites; if they are all, no longer.
    pub fn favor_picked(&mut self) {
        let songs = self.picked_songs();
        let on = !songs.iter().all(|s| s.is_starred());
        for s in songs.iter().filter(|s| s.is_starred() != on) {
            self.star(&s.id, on);
        }
    }

    /// Ask for the name of a new playlist of the songs picked.
    pub fn new_playlist_of_picked(&self) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        lib.set_ask_text(SharedString::new());
        lib.set_ask(Ask::NameSongs);
    }

    /// Rate the songs picked, which are all the server's.
    pub fn rate_picked(&mut self, rating: u8) {
        let ids: Vec<String> = self.picked_songs().into_iter().map(|s| s.id).collect();
        for s in self.lists.left_songs().filter(|s| ids.contains(&s.id)) {
            s.user_rating = Some(rating);
        }
        for (songs, _) in self.lists_mut() {
            for s in songs.into_iter().flatten().filter(|s| ids.contains(&s.id)) {
                s.user_rating = Some(rating);
            }
        }
        self.rate(ids, rating);
    }

    /// The rating the menu shows for the songs picked: theirs where they agree, none where they differ; -1 where
    /// some are the local library's, which has no ratings.
    fn picked_rating(&self, picked: &[ss::Child]) -> i32 {
        let catalogue = self.catalogue();
        if picked.is_empty() || picked.iter().any(|s| !catalogue.can(&s.id).rate) {
            return -1;
        }
        let first = picked[0].user_rating.unwrap_or(0);
        if picked.iter().all(|s| s.user_rating.unwrap_or(0) == first) {
            i32::from(first)
        } else {
            0
        }
    }
}

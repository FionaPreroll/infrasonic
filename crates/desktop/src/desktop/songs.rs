// SPDX-License-Identifier: GPL-3.0-only
//! The song lists by [`Source`] (LIB-select, LIB-favorites, LIB-rating): each area's songs and rows, read by a
//! source and changed all at once, and the stars and ratings marked in them wherever a song is listed. They have no
//! state of their own: the lists are the areas'.

use std::rc::Rc;

use infrasonic_subsonic as ss;
use slint::{Model, VecModel};

use super::{Desktop, Msg, offline};
use crate::ui::{SongRow, Source};

/// The lists of songs a favorite, a rating or a song kept offline is marked in wherever it is listed, by the
/// list's songs and rows ([`Desktop::list`]); the offline page's songs show their own state.
pub(super) const SONG_LISTS: [Source; 5] = [
    Source::Album,
    Source::Songs,
    Source::Found,
    Source::Artist,
    Source::Playlist,
];

/// A list's songs to change, if it has some, and its rows.
pub(super) type SongListMut<'a> = (Option<&'a mut Vec<ss::Child>>, &'a Rc<VecModel<SongRow>>);

impl Desktop {
    /// The songs of a list, and its rows.
    pub(super) fn list(&self, source: Source) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        match source {
            Source::Album => self.album.list(),
            Source::Songs => self.lists.list(),
            Source::Found => self.found.list(),
            Source::Artist => self.artists.list(),
            Source::Playlist => self.playlists.list(),
            Source::Offline => self.singles(),
        }
    }

    /// The songs of the lists in [`SONG_LISTS`], to change, and their rows, in that order.
    pub(super) fn lists_mut(&mut self) -> [SongListMut<'_>; 5] {
        [
            self.album.list_mut(),
            self.lists.list_mut(),
            self.found.list_mut(),
            self.artists.list_mut(),
            self.playlists.list_mut(),
        ]
    }

    /// Make an item a favorite, or no longer: in the local library at once, or on the server.
    pub(super) fn favor(&self, id: &str, target: ss::StarTarget, on: bool) -> bool {
        let catalogue = self.catalogue();
        if !catalogue.can(id).star {
            return false;
        }
        if self.in_library(id) {
            return self
                .library
                .set_favorite(id, on)
                .inspect_err(|e| tracing::warn!("cannot keep the favorite: {e}"))
                .is_ok();
        }
        let to = self.to.clone();
        tokio::spawn(async move {
            match catalogue.set_favorite(&target, on).await {
                Ok(()) => {
                    let _ = to.send(Msg::Offline(offline::OfflineMsg::Starred));
                }
                Err(e) => tracing::warn!("the server keeps no favorite: {e}"),
            }
        });
        true
    }

    /// Make the song `id` a favorite, or no longer, wherever it is listed.
    pub fn star(&mut self, id: &str, on: bool) {
        if !self.favor(id, ss::StarTarget::id(id), on) {
            return;
        }
        self.session.mark_track_starred(id, on);
        let starred = on.then(|| "now".to_string());
        for s in self.lists.left_songs().filter(|s| s.id == id) {
            s.starred = starred.clone();
        }
        for (songs, model) in self.lists_mut() {
            for (i, s) in songs.into_iter().flatten().enumerate() {
                if s.id == id {
                    s.starred = starred.clone();
                    if let Some(mut row) = model.row_data(i) {
                        row.starred = on;
                        model.set_row_data(i, row);
                    }
                }
            }
        }
    }

    /// Ask the server to rate `ids`, one after another.
    pub(super) fn rate(&self, ids: Vec<String>, rating: u8) {
        let Some(c) = self.client() else { return };
        tokio::spawn(async move {
            for id in ids {
                if let Err(e) = c.set_rating(&id, rating).await {
                    tracing::warn!("the server keeps no rating: {e}");
                    return;
                }
            }
        });
    }
}

pub(super) fn toggle_star(d: &mut Desktop, song: Option<ss::Child>) {
    if let Some(s) = song {
        d.star(&s.id, s.starred.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    /// [`SONG_LISTS`] and [`Desktop::lists_mut`] are two lists of five kept by hand: they name the same lists, each its
    /// own, in the same order, so that stars, ratings and offline marks reach the list they are meant for.
    #[test]
    fn song_lists_name_the_lists_changed() {
        crate::ui_tests::start(
            1.0,
            false,
            |_, _| Config::default(),
            |fx| {
                let mut d = fx.screen.desktop.borrow_mut();
                let rows: Vec<_> = (SONG_LISTS.iter())
                    .map(|&source| Rc::clone(d.list(source).1))
                    .collect();
                let changed: Vec<_> = (d.lists_mut().into_iter())
                    .map(|(_, rows)| Rc::clone(rows))
                    .collect();
                assert_eq!(rows.len(), changed.len());
                for (i, (a, b)) in rows.iter().zip(&changed).enumerate() {
                    assert!(
                        Rc::ptr_eq(a, b),
                        "{:?} is not the list changed",
                        SONG_LISTS[i]
                    );
                    let others = rows.iter().enumerate().filter(|&(j, _)| j != i);
                    assert!(
                        others.clone().all(|(_, c)| !Rc::ptr_eq(a, c)),
                        "{:?} shares its rows",
                        SONG_LISTS[i]
                    );
                }
            },
        );
    }
}

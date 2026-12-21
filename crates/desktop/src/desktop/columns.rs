// SPDX-License-Identifier: GPL-3.0-only
//! The columns chosen for the lists of songs (UI-columns): the album page's and the other lists', their widths, and
//! the menu that chooses them. Nothing of its own besides the setting, `appearance.columns`.

use std::cell::RefCell;
use std::rc::Weak;

use infrasonic_core::settings::Column;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Desktop, with};
use crate::ui::{App, ColumnChoice, ColumnHead, Columns};

/// Each column's width in px, and whether it holds numbers (right-aligned), in the order of [`Column::ALL`].
const WIDTHS: [(f32, bool); 10] = [
    (160.0, false),
    (180.0, false),
    (44.0, true),
    (96.0, false),
    (56.0, false),
    (80.0, true),
    (80.0, true),
    (44.0, true),
    (64.0, true),
    (88.0, true),
];

/// The gap after a column (`Tokens.space * 4`).
const GAP: f32 = 16.0;

/// How wide a list must be before its first column shows: number, title (at least 200 px), length and the menu's
/// button, with the row's padding and gaps. Below the medium layout (600 px) none shows, as before.
const BASE: f32 = 480.0;

/// The album page has no album column: its songs are all of the one album.
fn offered(album: bool) -> impl Iterator<Item = Column> {
    Column::ALL
        .into_iter()
        .filter(move |c| !(album && *c == Column::Album))
}

fn index(column: Column) -> usize {
    Column::ALL.iter().position(|c| *c == column).unwrap_or(0)
}

/// The heads of `columns`, each with the width the list needs for it to show.
fn heads(columns: &[Column]) -> Vec<ColumnHead> {
    let mut needs = BASE;
    columns
        .iter()
        .map(|&c| {
            let i = index(c);
            let (width, right) = WIDTHS[i];
            needs += width + GAP;
            ColumnHead {
                index: i as i32,
                width,
                right,
                needs: needs.max(600.0),
            }
        })
        .collect()
}

fn choices(album: bool, chosen: &[Column]) -> Vec<ColumnChoice> {
    offered(album)
        .map(|c| ColumnChoice {
            index: index(c) as i32,
            on: chosen.contains(&c),
        })
        .collect()
}

/// The columns' callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let w = on();
    app.global::<Columns>().on_toggle(move |album, i, shown| {
        with(&w, move |d| d.toggle_column(album, i as usize, shown));
    });
}

impl Desktop {
    /// Show the columns as they are set.
    pub(super) fn show_columns(&self) {
        let Some(app) = self.ui() else { return };
        let set = &self.config.appearance.columns;
        let columns = app.global::<Columns>();
        columns.set_album(ModelRc::new(VecModel::from(heads(&set.album))));
        columns.set_songs(ModelRc::new(VecModel::from(heads(&set.songs))));
        columns.set_album_choices(ModelRc::new(VecModel::from(choices(true, &set.album))));
        columns.set_songs_choices(ModelRc::new(VecModel::from(choices(false, &set.songs))));
        columns.set_songs_artist(set.songs.contains(&Column::Artist));
    }

    /// Show the `i`th column of [`Column::ALL`] on the album page (`album`) or in the other lists, or no longer.
    pub fn toggle_column(&mut self, album: bool, i: usize, shown: bool) {
        let Some(&column) = Column::ALL.get(i) else {
            return;
        };
        let artist_before = self
            .config
            .appearance
            .columns
            .songs
            .contains(&Column::Artist);
        self.config.appearance.columns.set(album, column, shown);
        self.save();
        self.show_columns();
        // The songs' lines are lower without the artist under the title: the letters beside them move.
        if artist_before
            != self
                .config
                .appearance
                .columns
                .songs
                .contains(&Column::Artist)
        {
            self.show_song_jumps();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_need_room_from_the_left() {
        let h = heads(&[Column::Year, Column::Format]);
        assert_eq!((h[0].index, h[1].index), (2, 4));
        assert_eq!(h[0].needs, 600.0);
        assert_eq!(h[1].needs, BASE + 44.0 + GAP + 56.0 + GAP);
        assert!(
            choices(true, &[]).iter().all(|c| c.index != 1),
            "no album column on the album page"
        );
        assert_eq!(choices(false, &[Column::Album]).len(), Column::ALL.len());
    }
}

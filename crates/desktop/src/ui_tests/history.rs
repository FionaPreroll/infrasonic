// SPDX-License-Identifier: GPL-3.0-only
//! Back and forward through the pages visited (NAV-history), as the mouse's buttons ask for them.

use slint::{ComponentHandle, Model};

use super::clicks::with_stub;
use super::{Fixture, Screen, album_named, stub, with_test_music};
use crate::ui::{AlbumList, App, Ask, Folders, Library, Panel, Player, Queue, View, Visited};

fn library(ui: &App) -> Library<'_> {
    ui.global::<Library>()
}

/// The albums in the grid, in order.
fn albums(ui: &App) -> Vec<String> {
    let rows = library(ui).get_album_rows();
    rows.iter()
        .flat_map(|line| line.cards.iter().collect::<Vec<_>>())
        .map(|card| card.id.to_string())
        .collect()
}

/// Do what a click does, and let the window see it.
fn go(screen: &mut Screen, ui: &App, click: impl FnOnce(&App)) {
    click(ui);
    screen.settle(1280, 500);
}

#[test]
fn back_and_forward_through_the_pages_of_the_local_library() {
    with_test_music(|fx| {
        let waves = album_named(&fx.library, "Waves");
        let Fixture { screen, ui, .. } = fx;
        let lib = library(ui);
        let screen = &mut *screen;

        // Nothing before the first page.
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_view(), View::Albums);

        // A list scrolled, a short one, Random, songs, an album, its artist, and a page only the window knows of.
        let all = albums(ui).len();
        go(screen, ui, |ui| library(ui).set_albums_scroll(-120.0));
        go(screen, ui, |ui| {
            library(ui).invoke_show_list(AlbumList::Years)
        });
        assert_eq!(lib.get_albums_scroll(), 0.0);
        let decade = lib.get_decades().row_data(0).expect("a decade");
        go(screen, ui, |ui| library(ui).invoke_show_decade(decade));
        assert!(albums(ui).len() < all);
        go(screen, ui, |ui| {
            library(ui).invoke_show_list(AlbumList::Random)
        });
        let random = albums(ui);
        go(screen, ui, |ui| library(ui).invoke_show_songs());
        go(screen, ui, |ui| {
            library(ui).invoke_open(waves.id.as_str().into())
        });
        let artist = waves.artist_id.clone().expect("an artist");
        go(screen, ui, |ui| {
            library(ui).invoke_open_artist(artist.as_str().into())
        });
        go(screen, ui, |ui| library(ui).set_view(View::Settings));

        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_view(), View::Artist);
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_view(), View::Album);
        assert_eq!(lib.get_album().id, waves.id.as_str());
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_view(), View::Songs);
        assert!(lib.get_songs().row_count() > 0);
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(
            (lib.get_view(), lib.get_list()),
            (View::Albums, AlbumList::Random)
        );
        assert_eq!(albums(ui), random, "the same random albums");
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(
            (lib.get_list(), lib.get_decade()),
            (AlbumList::Years, decade)
        );
        assert!(albums(ui).len() < all);
        while lib.get_list() == AlbumList::Years {
            go(screen, ui, |ui| ui.invoke_step(-1));
        }
        assert_eq!(lib.get_list(), AlbumList::All);
        assert_eq!(lib.get_albums_scroll(), -120.0, "scrolled as it was");

        // Forward again to the end, and no further.
        while lib.get_list() != AlbumList::Random {
            go(screen, ui, |ui| ui.invoke_step(1));
        }
        for view in [
            View::Songs,
            View::Album,
            View::Artist,
            View::Settings,
            View::Settings,
        ] {
            go(screen, ui, |ui| ui.invoke_step(1));
            assert_eq!(lib.get_view(), view);
        }

        // Folders: back up, and down again.
        go(screen, ui, |ui| library(ui).invoke_show_folders());
        let folders = ui.global::<Folders>();
        let folder = folders.get_lines().row_data(0).expect("a folder").id;
        go(screen, ui, |ui| {
            ui.global::<Folders>().invoke_open(folder.clone())
        });
        let within = folders.get_crumbs().row_count();
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert!(folders.get_crumbs().row_count() < within);
        go(screen, ui, |ui| ui.invoke_step(1));
        assert_eq!(folders.get_crumbs().row_count(), within);
    });
}

/// What covers the page goes before the page does, and a dialog keeps it.
#[test]
fn back_closes_what_covers_the_page() {
    with_test_music(|fx| {
        let Fixture { screen, ui, .. } = fx;
        let lib = library(ui);
        go(screen, ui, |ui| library(ui).invoke_show_songs());

        go(screen, ui, |ui| ui.global::<Player>().set_visualizer(true));
        go(screen, ui, |ui| ui.invoke_step(1));
        assert!(ui.global::<Player>().get_visualizer());
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert!(!ui.global::<Player>().get_visualizer());
        assert_eq!(lib.get_view(), View::Songs);

        lib.set_zoom(true);
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert!(!lib.get_zoom());
        assert_eq!(lib.get_view(), View::Songs);

        // The queue lies over the page where there is no room beside it.
        let queue = ui.global::<Queue>();
        queue.set_panel(Panel::Queue);
        screen.settle(700, 800);
        ui.invoke_step(-1);
        assert_eq!(queue.get_panel(), Panel::Closed);
        assert_eq!(lib.get_view(), View::Songs);
        queue.set_panel(Panel::Queue);

        lib.set_ask(Ask::NameQueue);
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_view(), View::Songs);
        lib.set_ask(Ask::None);
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_view(), View::Albums);
        assert_eq!(queue.get_panel(), Panel::Queue, "beside the page it stays");
    });
}

/// A server's pages open once it answers: until then the one before stays, and of several steps only the last
/// counts. Its lists come back without being asked for again.
#[test]
fn back_and_forward_through_the_pages_of_a_server() {
    with_stub(|fx, server| {
        let first = stub::theirs(&album_named(&fx.library, "Waves").id);
        let second = stub::theirs(&album_named(&fx.library, "Sine Studies").id);
        let rt = fx.rt.clone();
        let Fixture { screen, ui, .. } = fx;
        let lib = library(ui);
        let asked = |endpoint: &str| {
            let requests = rt.block_on(server.received_requests()).unwrap_or_default();
            requests
                .iter()
                .filter(|r| r.url.path().contains(endpoint))
                .count()
        };

        go(screen, ui, |ui| {
            library(ui).invoke_show_list(AlbumList::Random)
        });
        screen.until("the random albums", || lib.get_album_count() > 0);
        let random = albums(ui);
        go(screen, ui, |ui| library(ui).invoke_show_songs());
        for id in [&first, &second] {
            lib.invoke_open(id.as_str().into());
            screen.until("the album", || lib.get_album().id == id.as_str());
        }
        assert_eq!(lib.get_album_from(), View::Songs);
        go(screen, ui, |ui| library(ui).set_view(View::Settings));

        // To the first album, which has to be asked for again, by way of the second.
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_album().id, second.as_str());
        ui.invoke_step(-1);
        assert_eq!(lib.get_album().id, second.as_str(), "not there yet");
        screen.until("the first album", || lib.get_album().id == first.as_str());
        assert_eq!(lib.get_album_from(), View::Songs, "its link back");

        // Two steps at once: the album on its way does not come over the page gone to.
        go(screen, ui, |ui| ui.invoke_step(1));
        screen.until("the second album", || lib.get_album().id == second.as_str());
        ui.invoke_step(-1);
        ui.invoke_step(-1);
        screen.settle(1280, 500);
        assert_eq!(lib.get_view(), View::Songs);

        // Random as it was, without another question.
        let before = asked("getAlbumList2");
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(albums(ui), random);
        assert_eq!(asked("getAlbumList2"), before);

        // The album's own link back is a step back: forward leads to the album again.
        go(screen, ui, |ui| {
            library(ui).invoke_open(first.as_str().into())
        });
        screen.until("the album", || lib.get_view() == View::Album);
        go(screen, ui, |ui| {
            ui.global::<Visited>().invoke_link_back();
            library(ui).set_view(library(ui).get_album_from());
        });
        assert_eq!(lib.get_view(), View::Albums);
        go(screen, ui, |ui| ui.invoke_step(1));
        assert_eq!(lib.get_view(), View::Album);

        // Without the server its pages are gone.
        screen.desktop.borrow_mut().choose(None);
        screen.settle(1280, 500);
        let view = lib.get_view();
        go(screen, ui, |ui| ui.invoke_step(-1));
        assert_eq!(lib.get_view(), view);
    });
}

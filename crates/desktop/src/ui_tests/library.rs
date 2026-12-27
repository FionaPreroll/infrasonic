// SPDX-License-Identifier: GPL-3.0-only
//! The library: the album grid and the player bar, the album page and the songs, artists and genres, local music
//! by folder, the tag editor.

use std::sync::Arc;

use infrasonic_core::Config;
use infrasonic_core::engine::PlayState;
use infrasonic_core::settings::Column;
use infrasonic_subsonic as ss;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Model};
use wiremock::matchers::{path, query_param};
use wiremock::{Mock, ResponseTemplate};

use super::clicks::with_stub;
use super::{Fixture, Waves, album_named, stub, with_test_music};
use crate::desktop::{AlbumMsg, Msg};
use crate::ui::{
    AlbumList, Columns, Folders, Group, Library, MbState, Panel, Player, Queue, Queued, Settings,
    TagProblem, Tags, View,
};

/// The library read from its folders and the album grid with covers; a song in the player bar, as it shows while
/// paused, and one that could not be played; a list scrolled, the random albums and the years.
#[test]
fn albums_and_the_player_bar() {
    with_test_music(|fx| {
        let Waves { album, playing, .. } = fx.waves(false);
        let Fixture {
            screen,
            ui,
            library,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        assert!(library.len() >= 9, "{} songs", library.len());
        assert_eq!(lib.get_view(), View::Albums);
        assert!(
            lib.get_album_count() >= 3,
            "{} albums",
            lib.get_album_count()
        );
        let first_line = lib.get_album_rows().row_data(0).expect("a line of albums");
        assert_eq!(
            first_line.cards.row_count(),
            5,
            "covers side by side at 1280 px"
        );

        // A song in the player bar, as it shows while paused.
        screen.shoot("albums", 1280, 800);
        // A song that could not be played: a note over the player, which counts the ones after it and goes.
        let player = ui.global::<Player>();
        screen
            .desktop
            .borrow_mut()
            .handle(Msg::Unplayable("Too Close".into(), true));
        assert_eq!(player.get_unplayable_count(), 1);
        assert_eq!(player.get_unplayable(), "Too Close");
        assert!(player.get_unplayable_damaged());
        screen.shoot("unplayable", 1280, 800);
        player.set_unplayable_count(0);
        for title in ["One", "Two", "Three"] {
            screen
                .desktop
                .borrow_mut()
                .handle(Msg::Unplayable(title.into(), false));
        }
        assert_eq!(player.get_unplayable_count(), 3);
        screen.until("the note goes", || player.get_unplayable_count() == 0);
        assert!(
            lib.get_album_rows()
                .iter()
                .flat_map(|line| line.cards.iter().collect::<Vec<_>>())
                .any(|card| card.cover.size().width > 0),
            "a cover in the grid"
        );

        // Moved to three quarters, the bar stays there while the engine still reports where it was.
        screen.desktop.borrow_mut().seek(0.75);
        screen.desktop.borrow_mut().follow(&playing);
        assert_eq!(ui.global::<Player>().get_progress(), 0.75);
        assert_eq!(ui.global::<Player>().get_position(), "0:03");

        // A list scrolled keeps its place while an album is open; a new selection starts at the top.
        lib.set_albums_scroll(-120.0);
        screen.desktop.borrow_mut().open(&album.id);
        lib.set_view(View::Albums);
        screen.settle(390, 844);
        assert_eq!(lib.get_albums_scroll(), -120.0);
        screen.desktop.borrow_mut().show_list(AlbumList::Random);
        assert_eq!(lib.get_albums_scroll(), 0.0);
        screen.shoot("random-compact", 390, 844);

        // Years: the decades the albums are of, each with its albums.
        screen.desktop.borrow_mut().show_list(AlbumList::Years);
        let decades: Vec<i32> = lib.get_decades().iter().collect();
        assert!(
            !decades.is_empty() && decades.windows(2).all(|w| w[0] > w[1]),
            "{decades:?}"
        );
        assert_eq!(lib.get_decade(), decades[0]);
        assert!(lib.get_album_count() > 0);
        let last = *decades.last().expect("a decade");
        screen.desktop.borrow_mut().show_decade(last);
        assert!(lib.get_album_count() > 0, "albums of the {last}s");
        screen.shoot("years", 1280, 800);
        screen.desktop.borrow_mut().show_list(AlbumList::All);
    });
}

/// The button on an album's cover adds the album to the end of the queue and says so until the pointer goes, without
/// opening it or changing what plays.
#[test]
fn an_album_queued_from_its_cover() {
    with_test_music(|fx| {
        let playing = album_named(&fx.library, "Sine Studies");
        let Fixture {
            screen,
            ui,
            library,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        screen.desktop.borrow_mut().play_album(&playing.id);
        let desktop = std::rc::Rc::clone(&screen.desktop);
        screen.until("the album plays", || {
            desktop.borrow().queued().len() == playing.song.len()
        });
        screen.settle(1280, 800);
        let card = lib
            .get_album_rows()
            .row_data(0)
            .and_then(|line| line.cards.row_data(0))
            .expect("an album");
        let button = || {
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(ui, "Add to queue")
                .next()
        };
        let dispatch = |event| ui.window().dispatch_event(event);
        assert!(button().is_none(), "only on hover");
        let position = slint::LogicalPosition::new(340.0, 180.0);
        dispatch(WindowEvent::PointerMoved { position });
        screen.settle(1280, 800);
        let (at, size) = {
            let b = button().expect("the button");
            (b.absolute_position(), b.size())
        };
        let position =
            slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        dispatch(WindowEvent::PointerMoved { position });
        screen.shoot("albums-hover", 1280, 800);
        let button = slint::platform::PointerEventButton::Left;
        dispatch(WindowEvent::PointerPressed { position, button });
        dispatch(WindowEvent::PointerReleased { position, button });
        let album = library.album(&card.id).expect("the album");
        let want: Vec<&str> = (playing.song.iter().chain(&album.song))
            .map(|s| s.id.as_str())
            .collect();
        screen.until("the album queued", || {
            desktop.borrow().queued().len() == want.len()
        });
        let queue = desktop.borrow().queued();
        let queue: Vec<&str> = queue.iter().map(|e| e.track.id.as_str()).collect();
        assert_eq!(queue, want);
        assert_eq!(lib.get_view(), View::Albums, "the album stays closed");
        assert_eq!(ui.global::<Queued>().get_album(), card.id);
        screen.shoot("albums-queued", 1280, 800);
        dispatch(WindowEvent::PointerExited);
        screen.settle(1280, 800);
        assert_eq!(ui.global::<Queued>().get_album(), "");
    });
}

/// The title of every page stands in the same place: with buttons beside it (Shuffle all, Shuffle), with chips
/// below it or with nothing else, and before the buttons come in as after.
#[test]
fn page_titles_stand_level() {
    with_test_music(|fx| {
        let Fixture { screen, ui, .. } = fx;
        let lib = ui.global::<Library>();
        // Where the first letter of the page's first text (in its first 100 rows), left in the content beside the
        // sidebar and `skip` more, begins: the top row of its strokes (faint edges aside).
        let title = |screen: &mut super::Screen, skip: u32| {
            let (width, height) = (1280u32, 800u32);
            let pixels = screen.settle(width, height);
            let at = |x: u32, y: u32| pixels[(y * width + x) as usize];
            let ground = at(width - 8, 8);
            let ink = |x: u32, y: u32| {
                let p = at(x, y);
                p.r.abs_diff(ground.r) as u32
                    + p.g.abs_diff(ground.g) as u32
                    + p.b.abs_diff(ground.b) as u32
                    > 200
            };
            let left = (0..width)
                .find(|&x| at(x, 8) == ground)
                .expect("the content")
                + skip;
            let first = (left..left + 200)
                .find(|&x| (0..100).any(|y| ink(x, y)))
                .expect("a title");
            (0..100)
                .find(|&y| (first..first + 16).any(|x| ink(x, y)))
                .expect("its letter")
        };
        let mut places = Vec::new();
        screen.desktop.borrow_mut().show_list(AlbumList::All);
        assert!(lib.get_album_count() > 0, "Shuffle all beside the title");
        places.push(("Albums", title(screen, 0)));
        lib.set_album_count(0);
        places.push(("Albums, still loading", title(screen, 0)));
        screen.desktop.borrow_mut().show_songs();
        places.push(("Songs", title(screen, 0)));
        screen.desktop.borrow_mut().show_artists();
        places.push(("Artists", title(screen, 0)));
        screen.desktop.borrow_mut().show_folders();
        places.push(("Folders", title(screen, 0)));
        // Settings has its groups at the left.
        lib.set_view(View::Settings);
        places.push(("Settings", title(screen, 221)));
        let (_, albums) = places[0];
        for (page, line) in &places {
            // Round letters (S, G) reach a pixel above the others.
            assert!(
                line.abs_diff(albums) <= 1,
                "{page}: the title stands at {line}, on Albums at {albums}"
            );
        }
    });
}

/// An album's page with its cover, its artist and the albums' names as links, a song's actions on hover, the album in the player bar as a link, the player's
/// song picked on its album and lit up in the queue, the cover as large as it is, and all songs with their letters.
#[test]
fn the_album_page_and_songs() {
    with_test_music(|fx| {
        let Waves {
            album,
            song,
            mut playing,
        } = fx.waves(true);
        let Fixture {
            screen,
            ui,
            library,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        screen.desktop.borrow_mut().open(&album.id);
        assert_eq!(lib.get_view(), View::Album);
        assert_eq!(
            lib.get_album_songs().row_count(),
            album.song_count.unwrap_or(0) as usize
        );
        screen.shoot("album", 1280, 800);
        assert!(lib.get_album().cover.size().width > 0, "the album's cover");
        screen.shoot("album-compact", 390, 844);

        // The album's artist opens the artist's page, which leads back to the album; a tile's title opens its
        // album, its artist the artist.
        let click = |x: f32, y: f32| {
            let position = slint::LogicalPosition::new(x, y);
            let button = slint::platform::PointerEventButton::Left;
            for event in [
                slint::platform::WindowEvent::PointerPressed { position, button },
                slint::platform::WindowEvent::PointerReleased { position, button },
            ] {
                ui.window().dispatch_event(event);
            }
        };
        screen.settle(1280, 800);
        click(563.0, 188.0);
        screen.settle(1280, 800);
        assert_eq!(lib.get_view(), View::Artist);
        assert_eq!(lib.get_artist().name, "Ada Sine");
        assert_eq!(lib.get_artist_from(), View::Album);
        assert_eq!(lib.invoke_back_name(View::Album), "Waves");
        click(300.0, 36.0);
        screen.settle(1280, 800);
        assert_eq!(lib.get_view(), View::Album);
        assert_eq!(lib.get_album().title, "Waves");
        screen.desktop.borrow_mut().show_list(AlbumList::All);
        screen.settle(1280, 800);
        let first = lib
            .get_album_rows()
            .row_data(0)
            .and_then(|line| line.cards.row_data(0))
            .expect("an album");
        click(290.0, 281.0);
        screen.settle(1280, 800);
        assert_eq!(
            (lib.get_view(), lib.get_album().title),
            (View::Album, first.title.clone())
        );
        screen.desktop.borrow_mut().show_list(AlbumList::All);
        screen.settle(1280, 800);
        click(300.0, 299.0);
        screen.settle(1280, 800);
        assert_eq!(
            (lib.get_view(), lib.get_artist().name),
            (View::Artist, first.artist.clone())
        );
        assert_eq!(lib.get_artist_from(), View::Albums);
        screen.desktop.borrow_mut().open(&album.id);

        // A song's actions on hover sit at the end of its row, before its length.
        let pointer = |x: f32, y: f32| {
            ui.window()
                .dispatch_event(slint::platform::WindowEvent::PointerMoved {
                    position: slint::LogicalPosition::new(x, y),
                });
        };
        screen.settle(1280, 800);
        pointer(600.0, 420.0);
        screen.shoot("album-hover", 1280, 800);
        // The album's name in the player bar, a link.
        pointer(160.0, 768.0);
        screen.shoot("player-link", 1280, 800);
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::PointerExited);

        // The player's song: its album opens with the song picked, its title lights it up in the queue.
        let now = ui.global::<Player>().get_now();
        assert_eq!(now.album_id, album.id.as_str());
        assert_eq!(
            (now.artist.as_str(), now.album.as_str()),
            (song.artist.as_deref().unwrap_or_default(), "Waves")
        );
        screen.desktop.borrow_mut().show_songs();
        screen.desktop.borrow_mut().open_at(&now.album_id, &now.id);
        assert_eq!(lib.get_view(), View::Album);
        let picked: Vec<bool> = lib.get_album_songs().iter().map(|s| s.selected).collect();
        assert_eq!(picked.iter().filter(|p| **p).count(), 1);
        assert!(picked[1], "the song playing is picked");
        screen.settle(1280, 800);
        assert_eq!(lib.get_album_reveal(), -1, "scrolled to it");
        let queue = ui.global::<Queue>();
        queue.set_panel(Panel::Queue);
        queue.set_flash(true);
        screen.settle(1280, 800);
        assert!(!queue.get_flash(), "lit up a moment");
        queue.set_panel(Panel::Closed);

        // The album's cover over the window, as large as it is.
        screen.desktop.borrow_mut().enlarge();
        assert!(lib.get_zoom());
        screen.settle(1280, 800);
        assert!(lib.get_zoom_cover().size().width > 0, "the whole cover");
        screen.shoot("album-cover", 1280, 800);
        lib.set_zoom(false);

        screen.desktop.borrow_mut().show_songs();
        assert_eq!(lib.get_songs().row_count(), library.len());
        playing.state = PlayState::Playing;
        screen.desktop.borrow_mut().follow(&playing);
        screen.shoot("songs-medium", 800, 1000);
        // The player bar ends inside the window: nothing of it reaches the right edge, with the volume's slider
        // and, in a narrower window, with its button alone.
        for width in [800, 700] {
            let pixels = screen.settle(width, 1000);
            let at = |x: u32, y: u32| pixels[(y * width + x) as usize];
            let ground = at(width - 4, 996);
            assert!(
                (926..996).all(|y| at(width - 4, y) == ground),
                "the player bar is cut off at {width} px"
            );
        }
        // The local songs are by title: the letters at the right begin where their first song is.
        let jumps: Vec<_> = lib.get_song_jumps().iter().collect();
        assert!(jumps.len() > 1, "{} letters", jumps.len());
        assert_eq!(jumps[0].y, 0.0);
        assert!(jumps.windows(2).all(|w| w[0].y < w[1].y));
        screen.shoot("songs", 1280, 800);
    });
}

/// `flac` as a server lists them that also has them as MP3 V2 and MP3 V0: by track.
fn in_three_formats(flac: &[ss::Child]) -> Vec<ss::Child> {
    flac.iter()
        .flat_map(|s| {
            let mp3 = |rate: u32| ss::Child {
                id: format!("{}-{rate}", s.id),
                suffix: Some("mp3".into()),
                bit_rate: Some(rate + s.track.unwrap_or(0)),
                ..s.clone()
            };
            [s.clone(), mp3(190), mp3(245)]
        })
        .collect()
}

/// An album in several formats plays and is queued from its cover in the order of its page, one format after the
/// other.
#[test]
fn an_album_in_several_formats_from_its_cover() {
    with_stub(|fx, server| {
        let mut album = album_named(&fx.library, "Sine Studies");
        album.id = "srv-formats".into();
        for s in &mut album.song {
            s.id = stub::theirs(&s.id);
        }
        let flac: Vec<String> = album.song.iter().map(|s| s.id.clone()).collect();
        album.song = in_three_formats(&album.song);
        let answer = serde_json::json!({"subsonic-response":
            {"status": "ok", "version": "1.16.1", "album": album}});
        fx.rt.block_on(
            Mock::given(path("/rest/getAlbum"))
                .and(query_param("id", "srv-formats"))
                .respond_with(ResponseTemplate::new(200).set_body_json(answer))
                .with_priority(1)
                .mount(server),
        );
        let once: Vec<String> = ["", "-245", "-190"]
            .iter()
            .flat_map(|format| flac.iter().map(move |id| format!("{id}{format}")))
            .collect();
        let desktop = std::rc::Rc::clone(&fx.screen.desktop);
        let queued = || -> Vec<String> {
            let queue = desktop.borrow().queued();
            queue.iter().map(|e| e.track.id.clone()).collect()
        };
        desktop.borrow_mut().play_album("srv-formats");
        fx.screen
            .until("the album plays", || queued().len() == once.len());
        assert_eq!(queued(), once);
        desktop.borrow_mut().enqueue_album("srv-formats");
        fx.screen
            .until("the album queued", || queued().len() == 2 * once.len());
        assert_eq!(queued()[once.len()..], once);
    });
}

/// An album the server holds in FLAC and in two MP3s lists each format under its name, one after the other.
#[test]
fn an_album_in_several_formats() {
    with_test_music(|fx| {
        let Fixture {
            screen,
            ui,
            library,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        let studies = library
            .albums(infrasonic_core::local::Order::Name)
            .into_iter()
            .find(|a| a.name == "Sine Studies")
            .expect("Sine Studies");
        let mut album = library.album(&studies.id).expect("album");
        let flac = album.song.clone();
        album.song = in_three_formats(&flac);
        // Nothing was asked of a server: the answer to question 0 is taken.
        screen
            .desktop
            .borrow_mut()
            .handle(Msg::Album(AlbumMsg::Open(0, Ok(album))));
        assert_eq!(lib.get_view(), View::Album);
        let rows: Vec<_> = lib.get_album_songs().iter().collect();
        let n = flac.len();
        assert_eq!(rows.len(), 3 * n);
        let groups: Vec<(usize, String)> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.group.is_empty())
            .map(|(i, r)| (i, r.group.to_string()))
            .collect();
        assert_eq!(
            groups,
            [
                (0, "FLAC".to_string()),
                (n, "MP3 · 247 kbps".to_string()),
                (2 * n, "MP3 · 192 kbps".to_string()),
            ]
        );
        let ids: Vec<String> = rows.iter().map(|r| r.id.to_string()).collect();
        assert_eq!(
            ids[..n],
            flac.iter().map(|s| s.id.clone()).collect::<Vec<_>>()
        );
        assert!(
            ids[n..2 * n].iter().all(|id| id.ends_with("-245")),
            "{ids:?}"
        );
        screen.shoot("album-formats", 1280, 800);
    });
}

/// Columns chosen for the album page and for the lists of songs (UI-columns): the menu at the end of the heads, the
/// columns side by side with their heads, as many as fit, kept in the configuration.
#[test]
fn columns_in_lists_of_songs() {
    with_test_music(|fx| {
        let Waves { album, .. } = fx.waves(true);
        let Fixture {
            screen,
            ui,
            config_path,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        let columns = ui.global::<Columns>();
        screen.desktop.borrow_mut().open(&album.id);
        screen.settle(1280, 800);
        // The button at the right end of the heads opens the album page's menu.
        let position = slint::LogicalPosition::new(1212.0, 328.0);
        let button = slint::platform::PointerEventButton::Left;
        for event in [
            slint::platform::WindowEvent::PointerPressed { position, button },
            slint::platform::WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        assert!(columns.get_menu() && columns.get_menu_album());
        assert_eq!(
            columns.get_album_choices().row_count(),
            9,
            "every column but the album"
        );
        columns.invoke_toggle(true, 4, true);
        columns.invoke_toggle(true, 5, true);
        screen.shoot("album-columns-menu", 1280, 800);
        columns.set_menu(false);
        let heads: Vec<i32> = columns.get_album().iter().map(|h| h.index).collect();
        assert_eq!(heads, [4, 5], "format and bit rate");
        let row = lib.get_album_songs().row_data(0).expect("a song");
        assert_eq!(row.format, "FLAC");
        screen.shoot("album-columns", 1280, 800);

        // The other lists: the artist in its column, not under the title.
        screen.desktop.borrow_mut().show_songs();
        for i in [0, 1, 2, 4] {
            columns.invoke_toggle(false, i, true);
        }
        assert!(columns.get_songs_artist());
        screen.shoot("songs-columns", 1280, 800);
        // Narrower, the columns at the right go first.
        screen.shoot("songs-columns-medium", 800, 1000);
        let saved = infrasonic_core::Config::load(config_path).expect("the configuration");
        let set = &saved.appearance.columns;
        assert_eq!(set.album, [Column::Format, Column::BitRate]);
        assert_eq!(
            set.songs,
            [Column::Artist, Column::Album, Column::Year, Column::Format]
        );
    });
}

/// Artists by letter, an artist with its albums and its biography, the genres and a genre's albums and songs.
#[test]
fn artists_and_genres() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            library,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        screen.desktop.borrow_mut().show_artists();
        let artists: usize = library.artists().iter().map(|g| g.artist.len()).sum();
        assert_eq!(lib.get_artist_count() as usize, artists);
        assert_eq!(lib.get_artist_jumps().row_count(), library.artists().len());
        screen.shoot("artists", 1280, 800);
        let named = library
            .artists()
            .into_iter()
            .flat_map(|g| g.artist)
            .find(|a| a.name == "The Codec Quartet")
            .expect("an artist");
        screen.desktop.borrow_mut().open_artist(&named.id);
        assert_eq!(lib.get_view(), View::Artist);
        assert_eq!(lib.get_artist().name, named.name.as_str());
        assert!(lib.get_artist_albums().row_count() > 0, "its albums");
        screen.shoot("artist", 1280, 800);
        // A long biography shows three lines, and all of it after "Whole biography".
        let mut head = lib.get_artist();
        head.biography = "The Codec Quartet began as four friends who recorded test tones in a garage. \
            Their first album held nothing but sine waves at every pitch a piano has, and their second \
            the same waves through every codec they could find. Critics called it a catalogue; listeners \
            played it to check their speakers, and some of them never stopped. Later albums added a \
            drum machine, a cello and, once, a whole choir that sang the frequencies of the first album."
            .into();
        lib.set_artist(head);
        screen.shoot("artist-biography", 1280, 800);
        let click = |x: f32, y: f32| {
            let position = slint::LogicalPosition::new(x, y);
            let button = slint::platform::PointerEventButton::Left;
            for event in [
                slint::platform::WindowEvent::PointerPressed { position, button },
                slint::platform::WindowEvent::PointerReleased { position, button },
            ] {
                ui.window().dispatch_event(event);
            }
        };
        click(834.0, 249.0);
        screen.shoot("artist-biography-whole", 1280, 800);
        screen.desktop.borrow_mut().show_genres();
        assert!(lib.get_genre_count() > 0, "genres");
        screen.shoot("genres", 1280, 800);
        let genre = lib
            .get_genre_lines()
            .row_data(0)
            .and_then(|line| line.genres.row_data(0))
            .expect("a genre");
        screen.desktop.borrow_mut().show_genre(&genre.name, false);
        assert_eq!(lib.get_view(), View::Genre);
        assert_eq!(lib.get_album_count(), genre.albums);
        screen.desktop.borrow_mut().genre_tab(true);
        assert_eq!(lib.get_song_count(), genre.songs);
        screen.shoot("genre-songs-compact", 390, 844);
    });
}

/// Settings › Local with both library folders; the library by folder: a folder in one with its own and its songs.
/// Leaving a folder out reads the library without it, and the file whose tags could not be read shows in
/// Settings; taking it back reads it with it.
#[test]
fn local_music_by_folder() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            library,
            config_path,
            testdata,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        lib.set_view(View::Settings);
        ui.global::<Settings>().set_group(Group::Local);
        screen.shoot("settings", 1280, 800);
        assert_eq!(ui.global::<Settings>().get_folders().row_count(), 2);
        screen.desktop.borrow_mut().show_folders();
        screen.settle(1280, 800);
        let folders = ui.global::<Folders>();
        assert_eq!(lib.get_view(), View::Folders);
        let line = |name: &str| {
            folders
                .get_lines()
                .iter()
                .find(|l| l.name == name)
                .unwrap_or_else(|| panic!("the folder {name}"))
        };
        assert_eq!(folders.get_lines().row_count(), 2, "the library folders");
        screen
            .desktop
            .borrow_mut()
            .show_folder(line("music").id.into());
        screen.settle(1280, 800);
        let ensemble = line("Infrasonic Test Ensemble");
        assert_eq!((ensemble.folders, ensemble.songs > 0), (1, true));
        folders.set_menu_id(ensemble.id.clone());
        folders.set_menu_x(1236.0);
        folders.set_menu_y(250.0);
        folders.set_menu(true);
        screen.shoot("folders-menu", 1280, 800);
        folders.set_menu(false);
        screen
            .desktop
            .borrow_mut()
            .show_folder(ensemble.id.to_string());
        screen.settle(1280, 800);
        screen
            .desktop
            .borrow_mut()
            .show_folder(line("Sine Studies (2024)").id.into());
        screen.settle(1280, 800);
        let crumbs: Vec<_> = folders.get_crumbs().iter().map(|c| c.name).collect();
        assert_eq!(crumbs.len(), 4, "{crumbs:?}");
        assert_eq!(lib.get_songs().row_count(), ensemble.songs as usize);
        assert!(folders.get_lines().iter().all(|l| l.kind == 2));
        screen.shoot("folders", 1280, 800);
        screen.desktop.borrow_mut().folder_play(&ensemble.id, false);
        let before = library.len();
        screen.desktop.borrow_mut().folder_exclude(&ensemble.id);
        // The scan runs in a thread, which on a slow runner takes longer than the window to settle.
        let left = before - ensemble.songs as usize;
        screen.until("the folder is left out", || library.len() == left);
        let excluded = Config::load(config_path).expect("config").local.excluded;
        assert_eq!(excluded, [testdata.join("music/Infrasonic Test Ensemble")]);
        ui.global::<Settings>().set_group(Group::Local);
        lib.set_view(View::Settings);
        screen.shoot("settings-local", 1280, 800);
        // Below the folders, the file whose tags could not be read (LOC-unreadable).
        let unreadable = ui
            .global::<Settings>()
            .get_unreadable()
            .row_data(0)
            .map(|u| u.location.to_string())
            .unwrap_or_default();
        assert!(unreadable.ends_with("not audio.mp3"), "{unreadable}");
        screen.shoot("settings-local-unreadable", 1280, 1300);
        screen.desktop.borrow_mut().include_folder(0);
        screen.until("the folder is back", || library.len() == before);
    });
}

/// The tags of a local album: what its songs share, each song, the pattern of the file names. Saving writes the
/// files and the album page shows them anew; undoing puts them back. Looked up on MusicBrainz (here a server of the
/// test's), it fills the editor, which writes nothing before Save.
#[test]
fn the_tag_editor_and_musicbrainz() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            library,
            testdata,
            rt,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        let waves = library
            .albums(infrasonic_core::local::Order::Name)
            .into_iter()
            .find(|a| a.name == "Waves")
            .expect("Waves");
        let first = library.album(&waves.id).expect("album").song[0]
            .title
            .clone();
        screen.desktop.borrow_mut().open(&waves.id);
        screen.desktop.borrow_mut().edit_album_tags();
        let tags = ui.global::<Tags>();
        assert!(tags.get_open());
        screen.until("the tags are read", || tags.get_lines().row_count() == 3);
        let shared = |i| tags.get_common().row_data(i).expect("field");
        assert_eq!(shared(0).text, "Waves");
        assert!(tags.get_cover().size().width > 0, "the album's cover");
        tags.invoke_set(3, "Ambient".into());
        tags.invoke_set_line(0, 1, "Erste Welle".into());
        assert_eq!(tags.get_changes(), 2);
        assert!(shared(3).changed);
        let year = shared(4).text;
        tags.invoke_set(4, "MMXXI".into());
        tags.invoke_save();
        assert_eq!(tags.get_problem(), TagProblem::Numbers);
        tags.invoke_set(4, year);
        screen.shoot("tags", 1280, 800);
        tags.set_naming(true);
        tags.invoke_name();
        assert!(
            tags.get_pattern().contains("%title%"),
            "{}",
            tags.get_pattern()
        );
        assert_eq!(tags.get_fitting(), 3);
        screen.shoot("tags-names", 1280, 800);
        tags.set_naming(false);
        tags.invoke_save();
        screen.until("the tags are written", || !tags.get_open());
        let titles = || -> Vec<String> {
            lib.get_album_songs()
                .iter()
                .map(|s| s.title.to_string())
                .collect()
        };
        assert_eq!(titles()[0], "Erste Welle");
        let genre = |id: &str| library.song(id).expect("song").genre;
        let id = library.album(&waves.id).expect("album").song[0].id.clone();
        assert_eq!(genre(&id).as_deref(), Some("Ambient"));
        // The note offers to undo for a while; the pictures take longer.
        tags.set_saved(3);
        screen.shoot("tags-saved", 1280, 800);
        tags.invoke_undo();
        screen.until("the tags are put back", || titles()[0] == first);
        assert_ne!(genre(&id).as_deref(), Some("Ambient"));

        // Looked up on MusicBrainz (here a server of the test's): the releases found, what the first gives the songs
        // and its cover. It fills the editor, which writes nothing before Save.
        let (_server, musicbrainz) = rt.block_on(stub::musicbrainz(testdata));
        screen.desktop.borrow_mut().musicbrainz = Arc::new(musicbrainz);
        screen.desktop.borrow_mut().edit_album_tags();
        screen.until("the tags are read", || tags.get_lines().row_count() == 3);
        tags.invoke_mb_open();
        screen.until("the release is read", || {
            tags.get_mb_lines().row_count() > 0 && tags.get_mb_state() == MbState::Idle
        });
        assert!(tags.get_mb_releases().row_count() > 0);
        assert_eq!((tags.get_mb_matched(), tags.get_mb_changed()), (3, 1));
        assert!(tags.get_mb_cover().size().width > 0, "the release's cover");
        screen.shoot("tags-musicbrainz", 1280, 800);
        tags.invoke_mb_apply();
        assert!(!tags.get_mb());
        let third = tags.get_lines().row_data(2).expect("third");
        assert_eq!(third.title, "Third Wave (Remix)");
        assert!(third.title_changed && tags.get_cover_changed());
        tags.invoke_cancel();
        screen.settle(1280, 800);
        assert!(!tags.get_open());
        assert_ne!(titles()[2], "Third Wave (Remix)", "nothing written");
    });
}

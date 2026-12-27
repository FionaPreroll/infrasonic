// SPDX-License-Identifier: GPL-3.0-only
//! The servers: those of the end-to-end tests, each added through the form with its library beside the local one;
//! the podcasts and radio stations of a server of the test's.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use infrasonic_core::Config;
use infrasonic_core::engine::Command;
use infrasonic_subsonic as ss;
use slint::{ComponentHandle, Model};

use super::{Fixture, e2e_servers, with_test_music};
use crate::ui::{
    AlbumCard, AlbumList, Ask, Comfort, EpisodeState, Folders, Group, Library, Offline, Pick,
    Player, Podcasts, Queue, Radio, Settings, Shares, Songs, Source, View,
};

/// With the servers of the end-to-end tests (`scripts/e2e-servers.sh`), one after the other in the same player: what
/// one step leaves on the server (ratings, offline songs, bookmarks, shares, playlists), the next one counts with, so
/// the steps run in order, in one test.
#[test]
fn servers_through_the_form() {
    let servers = e2e_servers();
    if servers.is_empty() {
        return;
    }
    with_test_music(|fx| {
        for (name, url) in servers {
            add_through_the_form(fx, &name, &url);
            let first = albums_and_ratings(fx, &name);
            offline_album(fx, &name, &first);
            bookmarks(fx, &name);
            server_folders(fx, &name);
            shares(fx, &name, &first);
            beside_the_local_library(fx, &name);
            playlists(fx, &name);
            back_to_the_local_library(fx);
        }
    });
}

/// The server added through the form, after a wrong password; its kind answered, the quality and format chosen for
/// it.
fn add_through_the_form(fx: &mut Fixture, name: &str, url: &str) {
    let Fixture {
        screen,
        ui,
        config_path,
        ..
    } = fx;
    let lib = ui.global::<Library>();
    let settings = ui.global::<Settings>();
    settings.set_group(Group::Servers);
    screen.desktop.borrow_mut().open_form(None);
    settings.set_form_url(url.into());
    settings.set_form_user("admin".into());
    settings.set_form_password("wrong".into());
    settings.set_form_name(name.into());
    screen.desktop.borrow_mut().check_form(true);
    screen.settle(1280, 800);
    assert_eq!(settings.get_form_problem(), 2, "{name}: a wrong password");
    assert!(settings.get_form_open());
    settings.set_form_password("admin".into());
    if name == "navidrome" {
        screen.shoot("server-form", 1280, 800);
    }
    screen.desktop.borrow_mut().check_form(true);
    screen.settle(1280, 800);
    assert!(!settings.get_form_open(), "{name}: kept");
    assert!(lib.get_server() && lib.get_server_name() == name);
    let kept = Config::load(config_path).expect("config");
    assert_eq!(kept.default_profile.as_deref(), Some(name));
    assert_eq!(kept.profiles[name].password.as_deref(), Some("admin"));
    assert!(settings.get_server_kind() != "", "{name}: answered");
    // Navidrome has no podcasts, gonic has.
    if name == "gonic" {
        screen.until("gonic: podcasts", || ui.global::<Podcasts>().get_can());
    }
    if name == "navidrome" {
        screen.shoot("settings-servers", 1280, 800);
        // A server streams in the quality chosen, and in the format chosen for it.
        assert!(settings.get_with_server());
        screen.desktop.borrow_mut().set_bit_rate(5);
        screen.desktop.borrow_mut().set_format(0);
        let kept = Config::load(config_path).expect("config");
        assert_eq!(
            (kept.playback.max_bit_rate, kept.playback.format.as_str()),
            (128, "opus")
        );
        settings.set_group(Group::Playback);
        screen.shoot("settings-playback-server", 1280, 800);
        screen.desktop.borrow_mut().set_bit_rate(0);
        settings.set_group(Group::Servers);
    }
}

/// Its albums, Top rated and Years from the server, all songs; ratings (LIB-rating): the album's on its page, a song's
/// in its menu, kept by the server. The album rated, the first of the grid.
fn albums_and_ratings(fx: &mut Fixture, name: &str) -> AlbumCard {
    let Fixture { screen, ui, .. } = fx;
    let lib = ui.global::<Library>();
    screen.desktop.borrow_mut().show_list(AlbumList::All);
    screen.settle(1280, 800);
    assert!(!lib.get_problem());
    assert!(
        lib.get_complete() && lib.get_album_count() >= 2,
        "{name}: {} albums",
        lib.get_album_count()
    );
    if name == "navidrome" {
        screen.shoot("server-albums", 1280, 800);
    }
    // Top rated and Years ask the server for their own lists.
    for list in [AlbumList::Highest, AlbumList::Years] {
        screen.desktop.borrow_mut().show_list(list);
        screen.settle(1280, 800);
        assert!(!lib.get_problem(), "{name}: {list:?}");
    }
    assert!(lib.get_decades().row_count() >= 8, "since the fifties");
    screen.desktop.borrow_mut().show_list(AlbumList::All);
    screen.settle(1280, 800);
    screen.desktop.borrow_mut().show_songs();
    screen.settle(1280, 800);
    assert_eq!(lib.get_song_count(), 9, "{name}: all songs");
    let first = lib
        .get_album_rows()
        .row_data(0)
        .expect("a line")
        .cards
        .row_data(0)
        .expect("an album");
    screen.desktop.borrow_mut().open(&first.id);
    screen.settle(1280, 800);
    assert_eq!(lib.get_view(), View::Album);
    assert_eq!(lib.get_album().id, first.id);
    // Ratings (LIB-rating): the album's on its page, a song's in its menu; the server keeps them.
    let songs = ui.global::<Songs>();
    assert_eq!(lib.get_album().rating, 0, "{name}: not rated yet");
    screen.desktop.borrow_mut().album_rate(4);
    assert_eq!(lib.get_album().rating, 4);
    screen.desktop.borrow_mut().context(Source::Album, 0);
    assert_eq!(songs.get_rating(), 0, "{name}: the song is not rated");
    screen.desktop.borrow_mut().rate_picked(3);
    songs.set_menu(false);
    let mut kept = false;
    for _ in 0..20 {
        screen.desktop.borrow_mut().open(&first.id);
        screen.settle(1280, 800);
        screen.desktop.borrow_mut().context(Source::Album, 0);
        songs.set_menu(false);
        if songs.get_rating() == 3 && (name != "navidrome" || lib.get_album().rating == 4) {
            kept = true;
            break;
        }
    }
    assert!(kept, "{name}: the server keeps the ratings");
    if name == "navidrome" {
        screen.shoot("album-rated", 1280, 800);
        songs.set_menu_x(600.0);
        songs.set_menu_y(420.0);
        songs.set_menu(true);
        screen.shoot("song-rating", 1280, 800);
        songs.set_menu(false);
    }
    screen.desktop.borrow_mut().album_rate(0);
    screen.desktop.borrow_mut().rate_picked(0);
    assert_eq!(lib.get_album().rating, 0);
    first
}

/// Offline: the album kept, its songs downloaded one after the other and marked, the Offline page and settings
/// showing them, only they playing in offline mode, and then removed again.
fn offline_album(fx: &mut Fixture, name: &str, first: &AlbumCard) {
    let Fixture {
        screen,
        ui,
        config_path,
        ..
    } = fx;
    let lib = ui.global::<Library>();
    let settings = ui.global::<Settings>();
    let album = lib.get_album();
    assert_eq!(album.offline, 0, "{name}: the album can be kept");
    let kept_page = ui.global::<Offline>();
    screen.desktop.borrow_mut().pause_downloads(true);
    screen.desktop.borrow_mut().album_keep();
    screen.settle(1280, 800);
    assert_eq!(lib.get_album().offline, 1, "{name}: waiting to download");
    assert_eq!(
        kept_page.get_loads().row_count(),
        1,
        "{name}: one album waits"
    );
    if name == "navidrome" {
        lib.set_view(View::Offline);
        screen.shoot("offline-paused", 1280, 800);
        screen.desktop.borrow_mut().open(&first.id);
        screen.settle(1280, 800);
    }
    screen.desktop.borrow_mut().pause_downloads(false);
    for _ in 0..60 {
        if lib.get_album().offline == 2 {
            break;
        }
        screen.settle(1280, 800);
    }
    assert_eq!(lib.get_album().kept, album.songs, "{name}: all songs kept");
    assert!(
        lib.get_album_songs().iter().all(|s| s.offline == 2),
        "{name}: the songs marked"
    );
    if name == "navidrome" {
        screen.shoot("album-offline", 1280, 800);
    }
    lib.set_view(View::Offline);
    screen.settle(1280, 800);
    if album.songs >= 2 {
        assert_eq!(kept_page.get_albums(), 1, "{name}: an album kept");
        // Its cover queues what is kept of it.
        let queued = screen.desktop.borrow().queued().len();
        kept_page.invoke_enqueue_album(album.id.clone());
        let desktop = std::rc::Rc::clone(&screen.desktop);
        screen.until("the kept album queued", || {
            desktop.borrow().queued().len() == queued + album.songs as usize
        });
    } else {
        assert_eq!(kept_page.get_singles(), 1, "{name}: a song kept");
    }
    assert!(kept_page.get_megabytes() >= 0 && kept_page.get_loads().row_count() == 0);
    if name == "navidrome" {
        screen.shoot("offline", 1280, 800);
        settings.set_group(Group::Offline);
        lib.set_view(View::Settings);
        screen.shoot("settings-offline", 1280, 800);
    }
    assert_eq!(settings.get_kept_songs(), album.songs);
    // Chosen as in the menus, which show what was chosen.
    settings.invoke_set_preload(4);
    settings.invoke_set_cache(1);
    settings.invoke_set_keep_quality(2);
    assert_eq!(
        (
            settings.get_preload(),
            settings.get_cache(),
            settings.get_keep_quality()
        ),
        (4, 1, 2)
    );
    screen.desktop.borrow_mut().set_keep_quality(0);
    screen.desktop.borrow_mut().set_offline_mode(true);
    let saved = Config::load(config_path).expect("config");
    assert_eq!(
        (saved.playback.preload_songs, saved.offline.cache_mb),
        (5, 512)
    );
    assert!(saved.offline.offline_mode);
    let songs: Vec<_> = {
        let d = screen.desktop.borrow();
        (0..9).filter_map(|i| d.song(i)).collect()
    };
    let (playable, start) = screen.desktop.borrow().playable(&songs, songs.len() - 1);
    assert_eq!(
        playable.len(),
        album.songs as usize,
        "{name}: only those kept play"
    );
    assert!(start <= playable.len());
    screen.desktop.borrow_mut().set_offline_mode(false);
    screen.desktop.borrow_mut().open(&first.id);
    screen.settle(1280, 800);
    screen.desktop.borrow_mut().album_keep();
    assert_eq!(lib.get_ask(), Ask::Unkeep);
    screen.desktop.borrow_mut().answer_ask(Ask::Unkeep, "");
    screen.settle(1280, 800);
    assert_eq!(lib.get_album().offline, 0, "{name}: no longer kept");
    assert_eq!(kept_page.get_albums() + kept_page.get_singles(), 0);
}

/// Bookmarks: one kept on the server, noted, and deleted; `b` asks to bookmark the playing song of the
/// server.
fn bookmarks(fx: &mut Fixture, name: &str) {
    let Fixture { screen, ui, .. } = fx;
    let lib = ui.global::<Library>();
    let song = lib.get_album_songs().row_data(0).expect("a song").id;
    screen.desktop.borrow_mut().show_bookmarks();
    screen.desktop.borrow_mut().bookmark(song.to_string(), 1500);
    let comfort = ui.global::<Comfort>();
    // The server answers in its own time, which on a busy runner can be after the window is quiet.
    screen.until(&format!("{name}: a bookmark"), || {
        comfort.get_bookmarks().row_count() == 1
    });
    assert_eq!(lib.get_view(), View::Bookmarks);
    screen.desktop.borrow_mut().edit_bookmark(0);
    assert_eq!(lib.get_ask(), Ask::NoteBookmark);
    screen
        .desktop
        .borrow_mut()
        .answer_ask(Ask::NoteBookmark, "Here it gets loud");
    screen.until(&format!("{name}: the bookmark noted"), || {
        comfort
            .get_bookmarks()
            .row_data(0)
            .is_some_and(|m| m.comment == "Here it gets loud")
    });
    let mark = comfort.get_bookmarks().row_data(0).expect("the bookmark");
    assert_eq!(
        (mark.comment.as_str(), mark.position.as_str(), mark.days),
        ("Here it gets loud", "0:01", 0),
        "{name}"
    );
    if name == "navidrome" {
        screen.shoot("bookmarks", 1280, 800);
    }
    screen.desktop.borrow_mut().remove_bookmark(0);
    screen.until(&format!("{name}: the bookmark deleted"), || {
        comfort.get_bookmarks().row_count() == 0
    });
    // `b` asks to bookmark the playing song, if it is the server's.
    let asked = Rc::new(Cell::new(0));
    comfort.on_bookmark({
        let asked = asked.clone();
        move || asked.set(asked.get() + 1)
    });
    let press_b = || {
        for event in [
            slint::platform::WindowEvent::KeyPressed { text: "b".into() },
            slint::platform::WindowEvent::KeyReleased { text: "b".into() },
        ] {
            ui.window().dispatch_event(event);
        }
    };
    press_b();
    assert_eq!(asked.get(), 0, "{name}: nothing plays to bookmark");
    let track = infrasonic_core::track_from_child(&ss::Child {
        id: song.into(),
        ..ss::Child::default()
    });
    let desktop = Rc::clone(&screen.desktop);
    desktop.borrow().send(Command::SetQueue {
        tracks: vec![track],
        start: 0,
        position: 0.0,
        play: false,
    });
    screen.until(&format!("{name}: a song to bookmark"), || {
        desktop.borrow_mut().tick();
        comfort.get_can_bookmark()
    });
    press_b();
    assert_eq!(asked.get(), 1, "{name}: bookmarked by key");
    desktop.borrow().send(Command::Clear);
    screen.until(&format!("{name}: the queue cleared"), || {
        desktop.borrow_mut().tick();
        !comfort.get_can_bookmark()
    });
}

/// The server's folders: the index of its music folder, an artist's folder, an album's folder with its songs, and
/// back up the way. Playing a folder gathers the songs below it.
fn server_folders(fx: &mut Fixture, name: &str) {
    let Fixture { screen, ui, .. } = fx;
    screen.desktop.borrow_mut().show_server_folders();
    let folders = ui.global::<Folders>();
    // The index: letters, folders and no way back up.
    screen.until(&format!("{name}: the folder index"), || {
        let lines = folders.get_lines();
        folders.get_crumbs().row_count() == 0
            && lines.iter().any(|l| l.kind == 3)
            && lines.iter().any(|l| l.kind == 0)
    });
    assert!(folders.get_server());
    let folder = |name: &str| {
        folders
            .get_lines()
            .iter()
            .find(|l| l.kind == 0 && l.name.contains(name))
            .map(|l| l.id.to_string())
    };
    if name == "navidrome" {
        screen.shoot("server-folders", 1280, 800);
    }
    let quartet = folder("Codec Quartet").expect("the quartet's folder");
    folders.invoke_open(quartet.as_str().into());
    screen.until(&format!("{name}: the quartet's folder"), || {
        folder("Formats Live").is_some()
    });
    let album = folder("Formats Live").expect("the album's folder");
    folders.invoke_open(album.as_str().into());
    screen.until(&format!("{name}: the album's songs"), || {
        folders.get_songs() == 4
    });
    assert_eq!(folders.get_crumbs().row_count(), 3, "{name}: the way down");
    if name == "navidrome" {
        screen.shoot("server-folder", 1280, 800);
    }
    folders.invoke_open(quartet.as_str().into());
    screen.until(&format!("{name}: back up"), || {
        folders.get_crumbs().row_count() == 2 && folder("Formats Live").is_some()
    });
    // Playing a folder gathers the songs below it.
    folders.invoke_play(quartet.as_str().into());
    let desktop = Rc::clone(&screen.desktop);
    screen.until(&format!("{name}: the quartet plays"), || {
        let queue = desktop.borrow().queued();
        // gonic names the album after its folder, "Formats Live (2025)".
        queue.len() == 4 && (queue.iter()).all(|e| e.track.album.starts_with("Formats Live"))
    });
}

/// Podcasts (gonic) and radio (both) can be asked for. Shares (Navidrome; gonic has none): an album shared and its
/// link copied, then changed and deleted.
fn shares(fx: &mut Fixture, name: &str, first: &AlbumCard) {
    let Fixture { screen, ui, .. } = fx;
    let lib = ui.global::<Library>();
    assert_eq!(
        ui.global::<Podcasts>().get_can(),
        name == "gonic",
        "{name}: podcasts"
    );
    assert!(ui.global::<Radio>().get_can(), "{name}: radio");
    // Shares (Navidrome; gonic has none): an album shared and its link copied, then changed and deleted.
    let shares = ui.global::<Shares>();
    assert_eq!(shares.get_can(), name == "navidrome", "{name}: shares");
    if shares.get_can() {
        screen.desktop.borrow_mut().open(&first.id);
        screen.until("navidrome: the album to share", || {
            lib.get_album().id == first.id
        });
        ui.global::<Songs>().invoke_share_album();
        screen.until("navidrome: shared", || shares.get_copied() != "");
        let url = shares.get_copied();
        assert!(url.starts_with("http"), "{url}");
        shares.invoke_show();
        screen.until("navidrome: the shares", || {
            shares.get_loaded() && shares.get_lines().row_count() == 1
        });
        let line = shares.get_lines().row_data(0).expect("a share");
        // Navidrome lets a share expire after a year unless told otherwise.
        assert_eq!((line.title.as_str(), line.days), (first.title.as_str(), 0));
        assert!(line.expires >= 0, "{}", line.expires);
        assert!(line.songs > 0 && line.album == first.title);
        shares.set_copied(url);
        screen.shoot("shares", 1280, 800);
        shares.invoke_edit(line.id.clone());
        assert_eq!(shares.get_editing(), line.id);
        shares.invoke_save("For Jonas".into(), 3);
        screen.until("navidrome: the share changed", || {
            shares
                .get_lines()
                .row_data(0)
                .is_some_and(|l| l.title == "For Jonas" && (6..=7).contains(&l.expires))
        });
        shares.invoke_delete(line.id);
        screen.until("navidrome: the share deleted", || {
            shares.get_lines().row_count() == 0
        });
    }
}

/// Local beside the server: its artists and songs are the local library's. The server's artists, genres and search,
/// which finds local songs too; Local's search button finds the local music alone, the scope the server's alone.
fn beside_the_local_library(fx: &mut Fixture, name: &str) {
    let Fixture {
        screen,
        ui,
        library,
        ..
    } = fx;
    let lib = ui.global::<Library>();
    screen.desktop.borrow_mut().show_local_artists();
    screen.settle(1280, 800);
    assert!(lib.get_artists_local());
    assert_eq!(
        lib.get_artist_count() as usize,
        library
            .artists()
            .iter()
            .map(|g| g.artist.len())
            .sum::<usize>()
    );
    if name == "navidrome" {
        screen.shoot("local-artists", 1280, 800);
    }
    // Its songs, by title, with the letters to jump to.
    screen.desktop.borrow_mut().show_local_songs();
    screen.settle(1280, 800);
    assert!(lib.get_songs_local() && !lib.get_artists_local());
    assert_eq!(lib.get_view(), View::Songs);
    assert_eq!(lib.get_song_count() as usize, library.len());
    assert!(lib.get_song_jumps().row_count() > 1);
    if name == "navidrome" {
        screen.shoot("local-songs", 1280, 800);
    }
    screen.desktop.borrow_mut().show_artists();
    screen.settle(1280, 800);
    assert!(lib.get_artist_count() >= 3, "{name}: artists");
    let first = lib
        .get_artist_lines()
        .iter()
        .find_map(|line| line.cards.row_data(0))
        .expect("an artist");
    screen.desktop.borrow_mut().open_artist(&first.id);
    screen.settle(1280, 800);
    assert_eq!(lib.get_view(), View::Artist, "{name}: the artist");
    assert!(
        lib.get_artist_albums().row_count() > 0,
        "{name}: its albums"
    );
    if name == "navidrome" {
        screen.shoot("server-artist", 1280, 800);
    }
    screen.desktop.borrow_mut().show_genres();
    screen.settle(1280, 800);
    assert!(lib.get_genre_count() > 0, "{name}: genres");
    let genre = lib
        .get_genre_lines()
        .row_data(0)
        .and_then(|line| line.genres.row_data(0))
        .expect("a genre");
    screen.desktop.borrow_mut().show_genre(&genre.name, false);
    screen.settle(1280, 800);
    assert!(lib.get_album_count() > 0, "{name}: the genre's albums");
    screen.desktop.borrow_mut().genre_tab(true);
    screen.settle(1280, 800);
    assert!(lib.get_song_count() > 0, "{name}: the genre's songs");
    screen.desktop.borrow_mut().search("black");
    screen.settle(1280, 800);
    let local = library.search("black").song.len();
    assert!(
        lib.get_found_songs().row_count() > local,
        "{name}: found on the server too"
    );
    // The local music alone, from Local's search button; and the server alone.
    lib.set_query("black".into());
    lib.invoke_search_local();
    screen.settle(1280, 800);
    assert_eq!(lib.get_view(), View::Search);
    let found: Vec<String> = lib
        .get_found_songs()
        .iter()
        .map(|s| s.id.to_string())
        .collect();
    assert_eq!(found.len(), local, "{name}: the local songs only");
    assert!(found.iter().all(|id| infrasonic_core::is_local(id)));
    if name == "navidrome" {
        screen.shoot("search-local", 1280, 800);
    }
    lib.set_search_scope(1);
    screen.desktop.borrow_mut().search("black");
    screen.settle(1280, 800);
    assert!(
        lib.get_found_songs()
            .iter()
            .all(|s| !infrasonic_core::is_local(&s.id)),
        "{name}: the server's only"
    );
    lib.set_search_scope(0);
}

/// Playlists: the queue saved as one, renamed, described, reordered and cut on the server, kept offline, songs added
/// through the menu to it and to a new one, a new empty one named in the grid, and all deleted.
fn playlists(fx: &mut Fixture, name: &str) {
    let Fixture { screen, ui, .. } = fx;
    let lib = ui.global::<Library>();
    screen.desktop.borrow_mut().show_songs();
    screen.settle(1280, 800);
    screen.desktop.borrow_mut().play_songs(0);
    screen.settle(1280, 800);
    assert!(ui.global::<Queue>().get_can_save());
    screen.desktop.borrow_mut().save_queue();
    assert_eq!(lib.get_ask(), Ask::NameQueue);
    if name == "navidrome" {
        lib.set_ask_text("Sunday morning".into());
        screen.shoot("playlist-save-queue", 1280, 800);
    }
    screen
        .desktop
        .borrow_mut()
        .answer_ask(Ask::NameQueue, "Sunday morning");
    screen.settle(1280, 800);
    assert_eq!(lib.get_ask(), Ask::None);
    assert_eq!(lib.get_view(), View::Playlist, "{name}: the queue saved");
    let playlist = lib.get_playlist();
    assert_eq!(playlist.songs, 9, "{name}: the whole queue");
    assert!(playlist.own);
    let songs_of = |lib: &Library| -> Vec<String> {
        lib.get_playlist_songs()
            .iter()
            .map(|s| s.id.to_string())
            .collect()
    };
    let mut kept = songs_of(&lib);
    screen
        .desktop
        .borrow_mut()
        .answer_ask(Ask::Rename, "Evening");
    screen
        .desktop
        .borrow_mut()
        .answer_ask(Ask::Describe, "Quiet ones");
    screen.desktop.borrow_mut().playlist_move(0, 2);
    screen.settle(1280, 800);
    screen.desktop.borrow_mut().playlist_remove(1);
    screen.settle(1280, 800);
    let first = kept.remove(0);
    kept.insert(2, first);
    kept.remove(1);
    screen.desktop.borrow_mut().open_playlist(&playlist.id);
    screen.settle(1280, 800);
    let again = lib.get_playlist();
    assert_eq!(
        (again.name.as_str(), again.comment.as_str(), songs_of(&lib)),
        ("Evening", "Quiet ones", kept.clone()),
        "{name}: kept on the server"
    );
    if name == "navidrome" {
        screen.shoot("playlist", 1280, 800);
    }
    // Kept offline: its songs downloaded, the playlist on the Offline page, and the songs added later
    // downloaded too once the playlist is seen again.
    assert_eq!(again.offline, 0, "{name}: the playlist can be kept");
    screen.desktop.borrow_mut().playlist_keep();
    macro_rules! kept_playlist {
        ($songs:expr) => {{
            let count = $songs
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len();
            for _ in 0..60 {
                let p = lib.get_playlist();
                if p.offline == 2 && p.kept as usize == count {
                    break;
                }
                screen.settle(1280, 800);
            }
            let p = lib.get_playlist();
            assert_eq!((p.offline, p.kept as usize), (2, count), "{name}: all kept");
            let lists = ui.global::<Offline>().get_playlists();
            assert_eq!(lists.row_count(), 1, "{name}: on the Offline page");
            let line = lists.row_data(0).expect("the playlist kept");
            assert_eq!((line.name.as_str(), line.kept as usize), ("Evening", count));
        }};
    }
    kept_playlist!(kept);
    if name == "navidrome" {
        lib.set_view(View::Offline);
        screen.shoot("offline-playlist", 1280, 800);
    }
    // Songs picked in a list and added through the menu: to this playlist, and to a new one.
    screen.desktop.borrow_mut().show_songs();
    screen.settle(1280, 800);
    {
        let mut d = screen.desktop.borrow_mut();
        d.pick(Source::Songs, 0, Pick::One);
        d.pick(Source::Songs, 2, Pick::Range);
        d.pick(Source::Songs, 1, Pick::Toggle);
    }
    let picked: Vec<String> = lib
        .get_songs()
        .iter()
        .filter(|s| s.selected)
        .map(|s| s.id.to_string())
        .collect();
    assert_eq!(picked.len(), 2, "{name}: the first and the third");
    screen.desktop.borrow_mut().context(Source::Songs, 2);
    let songs = ui.global::<Songs>();
    assert!(songs.get_menu() && songs.get_count() == 2);
    screen.settle(1280, 800);
    assert_eq!(
        songs.get_playlists().row_count(),
        1,
        "{name}: own playlists"
    );
    if name == "navidrome" {
        songs.set_menu_x(700.0);
        songs.set_menu_y(260.0);
        screen.shoot("song-menu", 1280, 800);
    }
    songs.set_menu(false);
    screen.desktop.borrow_mut().add_to_playlist(&playlist.id);
    screen.desktop.borrow_mut().new_playlist_of_picked();
    assert_eq!(lib.get_ask(), Ask::NameSongs);
    screen
        .desktop
        .borrow_mut()
        .answer_ask(Ask::NameSongs, "Picked");
    screen.settle(1280, 800);
    assert_eq!(lib.get_view(), View::Playlist);
    assert_eq!(
        (lib.get_playlist().name.as_str(), songs_of(&lib)),
        ("Picked", picked.clone())
    );
    screen.desktop.borrow_mut().open_playlist(&playlist.id);
    screen.settle(1280, 800);
    kept.extend(picked);
    assert_eq!(songs_of(&lib), kept, "{name}: added at the end");
    kept_playlist!(kept);
    screen.desktop.borrow_mut().unkeep_playlist(&playlist.id);
    assert_eq!(lib.get_ask(), Ask::Unkeep);
    screen.desktop.borrow_mut().answer_ask(Ask::Unkeep, "");
    screen.settle(1280, 800);
    assert_eq!(ui.global::<Offline>().get_playlists().row_count(), 0);
    assert_eq!(lib.get_playlist().offline, 0, "{name}: no longer kept");
    screen.desktop.borrow_mut().show_playlists();
    lib.set_naming(true);
    screen.desktop.borrow_mut().show_playlists();
    screen.settle(1280, 800);
    assert_eq!(lib.get_playlist_count(), 2, "{name}: two playlists");
    if name == "navidrome" {
        screen.shoot("playlists-new", 1280, 800);
    }
    screen.desktop.borrow_mut().name_playlist("Empty");
    screen.settle(1280, 800);
    assert!(!lib.get_naming());
    assert_eq!(lib.get_playlist_count(), 3, "{name}: a new playlist");
    if name == "navidrome" {
        screen.shoot("playlists", 1280, 800);
    }
    for _ in 0..3 {
        let id = lib
            .get_playlist_rows()
            .row_data(0)
            .and_then(|line| line.cards.row_data(0))
            .expect("a playlist")
            .id;
        screen.desktop.borrow_mut().open_playlist(&id);
        screen.settle(1280, 800);
        lib.set_ask(Ask::Delete);
        if name == "navidrome" && id == playlist.id {
            screen.shoot("playlist-delete", 1280, 800);
        }
        screen.desktop.borrow_mut().answer_ask(Ask::Delete, "");
        screen.settle(1280, 800);
    }
    assert_eq!(lib.get_view(), View::Playlists);
    assert_eq!(lib.get_playlist_count(), 0, "{name}: deleted");
    assert!(lib.get_playlists_loaded());
    screen
        .desktop
        .borrow()
        .send(infrasonic_core::engine::Command::Clear);
}

/// The local albums alone, and the server left for the local library, which is kept.
fn back_to_the_local_library(fx: &mut Fixture) {
    let Fixture {
        screen,
        ui,
        library,
        config_path,
        ..
    } = fx;
    let lib = ui.global::<Library>();
    screen.desktop.borrow_mut().show_list(AlbumList::Local);
    screen.settle(1280, 800);
    assert_eq!(
        lib.get_album_count() as usize,
        library.albums(infrasonic_core::local::Order::Name).len()
    );
    screen.desktop.borrow_mut().choose_server(-1);
    screen.settle(1280, 800);
    assert!(!lib.get_server());
    assert!(
        Config::load(config_path)
            .expect("config")
            .local
            .without_server
    );
}

/// The podcasts of a server of the test's: the newest episodes and those subscribed to, a podcast's page with where
/// an episode was left, Continue, fetching from the provider, adding and deleting. Then its radio stations: one
/// plays, live, from where it streams; one is changed and removed.
#[test]
fn podcasts_and_radio() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            testdata,
            rt,
            dir,
            ..
        } = fx;
        let data = dir.path().join("data");
        let data: &Path = &data;
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = rt.block_on(MockServer::start());
        let ok = |body: &str| {
            ResponseTemplate::new(200).set_body_raw(
                format!(r#"{{"subsonic-response":{{"status":"ok","version":"1.16.1"{body}}}}}"#),
                "application/json",
            )
        };
        let episode = |id: &str, channel: &str, title: &str, date: &str, status: &str| {
            let stream = match status {
                "completed" => format!(r#","streamId":"s{id}""#),
                _ => String::new(),
            };
            format!(
                r#"{{"id":"{id}","channelId":"{channel}","title":"{title}","publishDate":"{date}T06:00:00Z",
                    "status":"{status}","duration":3480,"coverArt":"pod-{channel}"{stream}}}"#
            )
        };
        let e = [
            ("e1", "ch1", "Old churches", "2026-12-12", "completed"),
            ("e2", "ch1", "Concert hall", "2026-12-05", "completed"),
            ("e3", "ch1", "Under the earth", "2026-11-21", "skipped"),
            ("e4", "ch1", "Cathedral", "2026-11-14", "downloading"),
            ("e5", "ch2", "A composer", "2026-12-08", "completed"),
        ]
        .map(|(id, channel, title, date, status)| episode(id, channel, title, date, status));
        let raumklang = format!(
            r#"{{"id":"ch1","url":"https://feeds.example.org/raumklang.xml","title":"Raumklang Radio",
                "description":"<p>Walks through churches, halls &amp; caves: how rooms sound, and why.</p>",
                "coverArt":"pod-ch1","status":"completed","episode":[{}]}}"#,
            e[..4].join(",")
        );
        let notenwerk = format!(
            r#"{{"id":"ch2","url":"https://feeds.example.org/notenwerk.xml","title":"Notenwerk",
                "coverArt":"pod-ch2","status":"completed","episode":[{}]}}"#,
            e[4]
        );
        let newest = [&e[0], &e[4], &e[1]].map(String::as_str).join(",");
        rt.block_on(async {
            Mock::given(path("/rest/ping"))
                .respond_with(ok(""))
                .mount(&server)
                .await;
            Mock::given(path("/rest/getPodcasts"))
                .and(query_param("id", "ch1"))
                .respond_with(ok(&format!(r#","podcasts":{{"channel":[{raumklang}]}}"#)))
                .with_priority(1)
                .mount(&server)
                .await;
            Mock::given(path("/rest/getPodcasts"))
                .respond_with(ok(&format!(
                    r#","podcasts":{{"channel":[{raumklang},{notenwerk}]}}"#
                )))
                .mount(&server)
                .await;
            Mock::given(path("/rest/getNewestPodcasts"))
                .respond_with(ok(&format!(r#","newestPodcasts":{{"episode":[{newest}]}}"#)))
                .mount(&server)
                .await;
            for done in ["downloadPodcastEpisode", "deletePodcastChannel", "refreshPodcasts"] {
                Mock::given(method("GET"))
                    .and(path(format!("/rest/{done}")))
                    .respond_with(ok(""))
                    .mount(&server)
                    .await;
            }
            let station = format!(
                r#","internetRadioStations":{{"internetRadioStation":[{{"id":"r1","name":"Sine Radio",
                    "streamUrl":"{}/live","homePageUrl":"https://radio.example.org/"}}]}}"#,
                server.uri()
            );
            Mock::given(path("/rest/getInternetRadioStations"))
                .respond_with(ok(&station))
                .mount(&server)
                .await;
            let song = std::fs::read(testdata.join("music/The Codec Quartet/Formats Live (2025)/01 - MP3 Song.mp3"))
                .expect("a song to stream");
            Mock::given(path("/live"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(song, "audio/mpeg"))
                .mount(&server)
                .await;
            for done in ["updateInternetRadioStation", "deleteInternetRadioStation"] {
                Mock::given(path(format!("/rest/{done}")))
                    .respond_with(ok(""))
                    .mount(&server)
                    .await;
            }
            Mock::given(path("/rest/createPodcastChannel"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(
                    r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":0,"message":"no feed"}}}"#,
                    "application/json",
                ))
                .mount(&server)
                .await;
        });
        // Where the second episode was left: ten minutes in.
        let key = infrasonic_core::cache::server_key(&server.uri(), "admin");
        std::fs::create_dir_all(data.join("resume")).expect("resume");
        std::fs::write(
            data.join("resume").join(format!("{key}.json")),
            r#"{"points":[["se2",600.0]]}"#,
        )
        .expect("resume point");

        let settings = ui.global::<Settings>();
        let lib = ui.global::<Library>();
        let podcasts = ui.global::<Podcasts>();
        settings.set_group(Group::Servers);
        screen.desktop.borrow_mut().open_form(None);
        settings.set_form_url(server.uri().into());
        settings.set_form_user("admin".into());
        settings.set_form_password("admin".into());
        settings.set_form_name("podcasts".into());
        screen.desktop.borrow_mut().check_form(true);
        screen.until("a server with podcasts", || podcasts.get_can());

        podcasts.invoke_show();
        screen.until("the podcasts", || {
            podcasts.get_loaded() && podcasts.get_count() == 2
        });
        assert_eq!(lib.get_view(), View::Podcasts);
        let newest: Vec<_> = podcasts.get_newest().iter().collect();
        assert_eq!(newest.len(), 3);
        assert_eq!(newest[1].podcast.as_str(), "Notenwerk");
        // 58 minutes long, left at 10.
        assert_eq!((newest[2].left, newest[0].left), (48, -1));
        screen.shoot("podcasts", 1280, 800);

        podcasts.invoke_open("ch1".into());
        screen.until("the podcast's episodes", || {
            podcasts.get_episodes().row_count() == 4
        });
        let head = podcasts.get_head();
        assert_eq!(
            (head.title.as_str(), head.episodes, head.ready),
            ("Raumklang Radio", 4, 2)
        );
        assert!(
            head.description
                .starts_with("Walks through churches, halls & caves")
        );
        let states: Vec<_> = podcasts.get_episodes().iter().map(|e| e.state).collect();
        assert_eq!(
            states,
            [
                EpisodeState::Ready,
                EpisodeState::Ready,
                EpisodeState::Remote,
                EpisodeState::Loading
            ]
        );
        podcasts.set_menu_x(700.0);
        podcasts.set_menu_y(262.0);
        podcasts.set_menu(true);
        screen.shoot("podcast", 1280, 800);
        podcasts.set_menu(false);

        // Continue: the episode begun.
        podcasts.invoke_continue();
        let desktop = Rc::clone(&screen.desktop);
        screen.until("the episode begun plays", || {
            desktop
                .borrow()
                .queued()
                .iter()
                .any(|e| e.track.id == "se2")
        });
        // An episode only at the provider is fetched.
        podcasts.invoke_fetch("e3".into());
        assert_eq!(
            podcasts.get_episodes().row_data(2).map(|e| e.state),
            Some(EpisodeState::Loading)
        );
        screen.settle(1280, 800);
        // A feed the server does not take.
        podcasts.invoke_add();
        assert_eq!(lib.get_ask(), Ask::AddPodcast);
        screen
            .desktop
            .borrow_mut()
            .answer_ask(Ask::AddPodcast, "https://feeds.example.org/none.xml");
        screen.until("not added", || podcasts.get_not_added());
        // Deleted, after asking.
        podcasts.invoke_open("ch1".into());
        screen.settle(1280, 800);
        podcasts.invoke_delete();
        assert_eq!(lib.get_ask(), Ask::DeletePodcast);
        screen
            .desktop
            .borrow_mut()
            .answer_ask(Ask::DeletePodcast, "");
        assert_eq!(lib.get_view(), View::Podcasts);
        screen.settle(1280, 800);

        // A station plays live: no previous, next or seeking, its line marked.
        let radio = ui.global::<Radio>();
        assert!(radio.get_can());
        radio.invoke_show();
        screen.until("the stations", || {
            radio.get_loaded() && radio.get_stations().row_count() == 1
        });
        assert_eq!(
            radio.get_stations().row_data(0).map(|s| s.home),
            Some("radio.example.org".into())
        );
        radio.invoke_play("r1".into());
        let player = ui.global::<Player>();
        let desktop = Rc::clone(&screen.desktop);
        screen.until("the station plays", || {
            desktop.borrow_mut().tick();
            player.get_live() && player.get_position() != "0:00"
        });
        assert!(radio.get_stations().row_data(0).is_some_and(|s| s.playing));
        radio.invoke_edit("r1".into());
        assert!(radio.get_form() && radio.get_form_name() == "Sine Radio");
        screen.shoot("radio", 1280, 800);
        radio.invoke_save("Sine Radio HQ".into(), "notanaddress".into());
        assert!(radio.get_refused() && radio.get_form());
        radio.invoke_save(
            "Sine Radio HQ".into(),
            format!("{}/live", server.uri()).into(),
        );
        screen.until("changed", || !radio.get_form());
        radio.invoke_remove("r1".into());
        assert_eq!(radio.get_stations().row_count(), 0);
        screen.settle(1280, 800);

        screen
            .desktop
            .borrow()
            .send(infrasonic_core::engine::Command::Clear);
        screen.desktop.borrow_mut().choose_server(-1);
        screen.settle(1280, 800);
        assert!(!podcasts.get_can() && !radio.get_can());
    });
}

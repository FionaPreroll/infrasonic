// SPDX-License-Identifier: GPL-3.0-only
//! The pages, menus and dialogs whose every control is clicked (`controls`).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use infrasonic_core::diagnostics::Line;
use infrasonic_core::engine::Command;
use infrasonic_core::local::{LocalLibrary, Order, root_folder_id};
use slint::{ComponentHandle, Model};

use super::controls::{Clicker, Scene};
use super::{Fixture, album_named, stub, with_test_music};
use crate::desktop::{Desktop, Msg};
use crate::ui::*;

pub(super) fn with_stub(test: impl FnOnce(&mut Fixture, &wiremock::MockServer)) {
    with_test_music(|fx| {
        let server = fx
            .rt
            .block_on(stub::start(fx.library.clone(), &fx.testdata));
        let settings = fx.ui.global::<Settings>();
        settings.set_group(Group::Servers);
        fx.screen.desktop.borrow_mut().open_form(None);
        settings.set_form_url(server.uri().into());
        settings.set_form_user("admin".into());
        settings.set_form_password("admin".into());
        settings.set_form_name("stub".into());
        fx.screen.desktop.borrow_mut().check_form(true);
        let ui = fx.ui.clone_strong();
        fx.screen.until("the server", || {
            ui.global::<Library>().get_server()
                && ui.global::<Podcasts>().get_can()
                && ui.global::<Radio>().get_can()
                && ui.global::<Shares>().get_can()
        });
        test(fx, &server);
    });
}

fn all(library: &LocalLibrary) -> Vec<String> {
    library
        .songs(Order::Name)
        .into_iter()
        .map(|s| s.id)
        .collect()
}

fn waves(library: &LocalLibrary) -> Vec<String> {
    album_named(library, "Waves")
        .song
        .into_iter()
        .map(|s| s.id)
        .collect()
}

/// The songs of the artist of "Waves".
fn ada(library: &LocalLibrary) -> Vec<String> {
    let artist = album_named(library, "Waves").artist_id.expect("an artist");
    let songs = library.artist_songs(&artist).expect("songs");
    songs.into_iter().map(|s| s.id).collect()
}

/// The songs of the albums that artist's page shows, which are not all the artist's.
fn on_adas_albums(library: &LocalLibrary) -> Vec<String> {
    let artist = album_named(library, "Waves").artist_id.expect("an artist");
    let albums = library.artist(&artist).expect("the artist").album;
    let songs = albums
        .iter()
        .flat_map(|a| library.album(&a.id).expect("album").song);
    songs.map(|s| s.id).collect()
}

fn in_music(library: &LocalLibrary) -> Vec<String> {
    let testdata = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata");
    let music = testdata
        .canonicalize()
        .expect("the test data")
        .join("music");
    let music = root_folder_id(&music.to_string_lossy());
    let songs = library.folder_songs(&music).expect("its songs");
    songs.into_iter().map(|s| s.id).collect()
}

fn ambient(library: &LocalLibrary) -> Vec<String> {
    let mut songs = library.songs(Order::Name);
    songs.retain(|s| s.genre.as_deref() == Some(GENRE));
    songs.into_iter().map(|s| s.id).collect()
}

const GENRE: &str = "Electronic";

/// `ids` as the server has them.
fn theirs(ids: Vec<String>) -> Vec<String> {
    ids.iter().map(|id| stub::theirs(id)).collect()
}

/// Opens "Waves" of the local library, or the server's.
fn open_waves(ui: &App, desktop: &RefCell<Desktop>, server: bool) {
    let id = album_named(&desktop.borrow().library(), "Waves").id;
    let id = if server { stub::theirs(&id) } else { id };
    ui.global::<Library>().invoke_open(id.into());
}

fn open_ada(ui: &App, desktop: &RefCell<Desktop>, server: bool) {
    let id = album_named(&desktop.borrow().library(), "Waves")
        .artist_id
        .expect("an artist");
    let id = if server { stub::theirs(&id) } else { id };
    ui.global::<Library>().invoke_open_artist(id.into());
}

fn at_the_middle(set_x: impl Fn(f32), set_y: impl Fn(f32)) {
    set_x(600.0);
    set_y(400.0);
}

fn song_menu(ui: &App, source: Source) {
    let songs = ui.global::<Songs>();
    at_the_middle(|x| songs.set_menu_x(x), |y| songs.set_menu_y(y));
    songs.invoke_context(source, 0);
}

/// Asks for something in the dialog over the window, with an answer typed.
fn ask(ui: &App, what: Ask) {
    ui.global::<Library>()
        .set_ask_text("https://example.org/something".into());
    ui.global::<Library>().set_ask(what);
}

/// Has the server's song of the title `title` downloaded anew, or one it does not have.
fn keep(desktop: &RefCell<Desktop>, title: &str) {
    let mut songs = desktop.borrow().library().songs(Order::Name);
    songs.retain(|s| s.title == title);
    let mut song = songs.pop().unwrap_or_default();
    song.id = if song.id.is_empty() {
        title.into()
    } else {
        stub::theirs(&song.id)
    };
    desktop.borrow_mut().unkeep(std::slice::from_ref(&song.id));
    desktop.borrow_mut().keep(vec![song]);
}

fn server_pages() -> Vec<Scene> {
    vec![
        Scene::new("albums", "AlbumsView", "Shuffle all", |ui, _| {
            ui.global::<Library>().invoke_show_list(AlbumList::Local);
            ui.global::<Library>().invoke_show_list(AlbumList::All);
        })
        .songs(|l| theirs(all(l))),
        Scene::new(
            "the server does not answer",
            "Problem",
            "Try again",
            |ui, _| {
                ui.global::<Library>().invoke_show_list(AlbumList::All);
            },
        )
        .over(|ui, _| ui.global::<Library>().set_problem(true)),
        Scene::new("random albums", "PageTitle", "New selection", |ui, _| {
            ui.global::<Library>().invoke_show_list(AlbumList::Random);
        }),
        Scene::new("years", "DecadeChips", "1960s", |ui, _| {
            ui.global::<Library>().invoke_show_list(AlbumList::Years);
        }),
        Scene::new("artists", "ArtistsPage", "Shuffle", |ui, _| {
            ui.global::<Library>().invoke_show_list(AlbumList::Local);
            ui.global::<Library>().invoke_show_artists();
        })
        .songs(|l| theirs(all(l))),
        Scene::new("an artist", "ArtistPage", "Shuffle", |ui, d| {
            ui.global::<Library>().invoke_show_artists();
            open_ada(ui, d, true);
        })
        .here(&["Ada Sine"])
        .songs(|l| theirs(on_adas_albums(l))),
        Scene::new("an album", "AlbumPage", "Shuffle", |ui, d| {
            ui.global::<Library>().invoke_show_list(AlbumList::All);
            open_waves(ui, d, true);
        })
        .songs(|l| theirs(waves(l))),
        Scene::new("songs", "SongsView", "Loud", |ui, _| {
            ui.global::<Library>().invoke_show_songs();
        })
        .songs(|l| theirs(all(l))),
        Scene::new("genres", "GenresPage", GENRE, |ui, _| {
            ui.global::<Library>().invoke_show_genres();
        }),
        Scene::new("a genre", "GenreView", "Shuffle", |ui, _| {
            ui.global::<Library>().invoke_open_genre(GENRE.into());
        })
        .songs(|l| theirs(ambient(l))),
        Scene::new("folders", "FoldersView", "Waves", |ui, _| {
            ui.global::<Library>().invoke_show_server_folders();
        })
        .songs(|l| theirs(all(l))),
        Scene::new("a folder", "FoldersView", "Shuffle", |ui, _| {
            ui.global::<Library>().invoke_show_server_folders();
            ui.global::<Folders>().invoke_open("d1".into());
        })
        .here(&["Waves"])
        .songs(|l| theirs(all(l))),
        Scene::new("found", "SearchPage", "Loud", |ui, _| {
            ui.global::<Library>().set_query("lou".into());
            ui.global::<Library>().set_search_scope(1);
            ui.global::<Library>().invoke_search("lou".into());
            ui.global::<Library>().set_view(View::Search);
        })
        .songs(|l| theirs(all(l))),
        Scene::new("the menu on a song", "SongMenu", "Share", |ui, d| {
            open_waves(ui, d, true)
        })
        .over(|ui, _| song_menu(ui, Source::Album))
        .on_hover(&["Add to playlist"])
        .songs(|l| theirs(waves(l))),
    ]
}

fn kept_on_the_server() -> Vec<Scene> {
    vec![
        Scene::new("playlists", "PlaylistsPage", "Evening", |ui, _| {
            ui.global::<Library>().invoke_show_playlists();
        })
        .songs(|l| theirs(all(l))),
        Scene::new("a playlist", "PlaylistPage", "Shuffle", |ui, _| {
            ui.global::<Library>().invoke_open_playlist("p1".into());
        })
        .songs(|l| theirs(all(l).into_iter().take(4).collect())),
        Scene::new("the name of a playlist", "Prompt", "Cancel", |ui, _| {
            ui.global::<Library>().invoke_open_playlist("p1".into());
        })
        .over(|ui, _| ui.global::<Library>().set_ask(Ask::Rename)),
        Scene::new("the queue as a playlist", "Prompt", "Create", show_nothing)
            .over(|ui, _| ask(ui, Ask::NameQueue)),
        Scene::new("a playlist deleted", "Prompt", "Delete", |ui, _| {
            ui.global::<Library>().invoke_open_playlist("p1".into());
        })
        .over(|ui, _| ask(ui, Ask::Delete)),
        Scene::new("a podcast added", "Prompt", "Add", |ui, _| {
            ui.global::<Podcasts>().invoke_show()
        })
        .over(|ui, _| ask(ui, Ask::AddPodcast)),
        Scene::new("a podcast deleted", "Prompt", "Delete", |ui, _| {
            ui.global::<Podcasts>().invoke_open("ch1".into());
        })
        .over(|ui, _| ask(ui, Ask::DeletePodcast)),
        Scene::new(
            "the menu on a playlist",
            "PlaylistHead",
            "Rename",
            |ui, _| {
                ui.global::<Library>().invoke_open_playlist("p1".into());
            },
        )
        .popup("Playlist menu")
        .only(|c| c.kind == "MenuLine"),
        Scene::new("bookmarks", "BookmarksPage", "AAC Song", |ui, _| {
            ui.global::<Library>().invoke_show_bookmarks();
        })
        .songs(|l| theirs(all(l))),
        Scene::new("shares", "SharesPage", "For Jonas", |ui, _| {
            ui.global::<Shares>().invoke_show()
        })
        .here(&["For Jonas"]),
        Scene::new("a share changed", "ShareDialog", "Save", |ui, _| {
            ui.global::<Shares>().invoke_show()
        })
        .over(|ui, _| ui.global::<Shares>().invoke_edit("s1".into())),
        Scene::new("podcasts", "PodcastsPage", "Raumklang Radio", |ui, _| {
            ui.global::<Podcasts>().invoke_show();
        }),
        Scene::new("a podcast", "PodcastPage", "Old churches", |ui, _| {
            ui.global::<Podcasts>().invoke_open("ch1".into());
        }),
        Scene::new(
            "the menu on a podcast",
            "PodcastMenu",
            "Copy feed address",
            |ui, _| {
                ui.global::<Podcasts>().invoke_open("ch1".into());
            },
        )
        .over(|ui, _| {
            let podcasts = ui.global::<Podcasts>();
            podcasts.set_menu_episode(EpisodeLine::default());
            podcasts.set_menu(true);
        }),
        Scene::new(
            "the menu on an episode",
            "PodcastMenu",
            "Play next",
            |ui, _| {
                ui.global::<Podcasts>().invoke_open("ch1".into());
            },
        )
        .over(|ui, _| {
            let podcasts = ui.global::<Podcasts>();
            podcasts.set_menu_episode(podcasts.get_episodes().row_data(0).unwrap_or_default());
            podcasts.set_menu(true);
        }),
        Scene::new(
            "an episode at the provider",
            "PodcastPage",
            "Under the earth",
            |ui, _| {
                ui.global::<Podcasts>().invoke_open("ch1".into());
            },
        )
        .only(|c| ["Under the earth", "Fetch onto the server"].contains(&c.label.as_str()))
        .here(&["Under the earth"]),
        Scene::new(
            "the menu on an episode at the provider",
            "PodcastMenu",
            "Go to podcast",
            |ui, _| {
                ui.global::<Podcasts>().invoke_show();
            },
        )
        .over(|ui, _| {
            let podcasts = ui.global::<Podcasts>();
            let episode = podcasts
                .get_newest()
                .iter()
                .find(|e| e.state == EpisodeState::Remote);
            podcasts.set_menu_episode(episode.expect("one at the provider"));
            podcasts.set_menu(true);
        }),
        Scene::new("radio", "RadioPage", "Sine Radio", |ui, _| {
            ui.global::<Radio>().invoke_show()
        }),
        Scene::new("a station changed", "StationForm", "Cancel", |ui, _| {
            ui.global::<Radio>().invoke_show()
        })
        .over(|ui, _| ui.global::<Radio>().invoke_edit("r1".into())),
        Scene::new("a station added", "StationForm", "Add", |ui, _| {
            ui.global::<Radio>().invoke_show()
        })
        .over(|ui, _| {
            ui.global::<Radio>().invoke_add();
            ui.global::<Radio>().set_form_name("Noise Radio".into());
            ui.global::<Radio>()
                .set_form_stream("https://radio.example.org/noise".into());
        }),
        Scene::new(
            "songs being downloaded",
            "OfflinePage",
            "Cancel all",
            |ui, d| {
                d.borrow_mut().pause_downloads(true);
                keep(d, "Loud");
                ui.global::<Library>().set_view(View::Offline);
            },
        )
        .only(|c| c.kind == "Button"),
        Scene::new(
            "a song that cannot be downloaded",
            "OfflinePage",
            "Try again",
            |ui, d| {
                d.borrow_mut().pause_downloads(false);
                keep(d, stub::GONE);
                ui.global::<Library>().set_view(View::Offline);
            },
        )
        .only(|c| c.label == "Try again"),
        Scene::new("offline", "OfflinePage", "Settings", |ui, d| {
            d.borrow_mut().cancel_downloads();
            ui.global::<Library>().set_view(View::Offline);
        }),
    ]
}

/// The pages of the local library, as the tabs of Local beside a server and as the sections without one.
fn local_pages(beside: bool) -> Vec<Scene> {
    let mut pages = vec![
        Scene::new("local albums", "AlbumsView", "Shuffle all", move |ui, _| {
            let list = if beside {
                AlbumList::Local
            } else {
                AlbumList::All
            };
            ui.global::<Library>().invoke_show_list(list);
        })
        .songs(all),
        Scene::new("local artists", "ArtistsPage", "Shuffle", move |ui, _| {
            ui.global::<Library>().invoke_show_list(AlbumList::All);
            if beside {
                ui.global::<Library>().invoke_show_local_artists();
            } else {
                ui.global::<Library>().invoke_show_artists();
            }
        })
        .songs(all),
        Scene::new("a local artist", "ArtistPage", "Shuffle", |ui, d| {
            open_ada(ui, d, false)
        })
        .here(&["Ada Sine"])
        .songs(ada),
        Scene::new("a local album", "AlbumPage", "Shuffle", |ui, d| {
            open_waves(ui, d, false)
        })
        .songs(waves),
        Scene::new("local songs", "SongsView", "Loud", move |ui, _| {
            if beside {
                ui.global::<Library>().invoke_show_local_songs();
            } else {
                ui.global::<Library>().invoke_show_songs();
            }
        })
        .songs(all),
        Scene::new(
            "the letters beside the songs",
            "JumpBar",
            "L",
            move |ui, _| {
                if beside {
                    ui.global::<Library>().invoke_show_local_songs();
                } else {
                    ui.global::<Library>().invoke_show_songs();
                }
            },
        )
        .only(|c| c.is_letter() && c.label != "A" && c.label != "1")
        .size(1280, 480),
        Scene::new("local folders", "FoldersView", "music", |ui, _| {
            ui.global::<Library>().invoke_show_folders();
        })
        .here(&["All folders"])
        .songs(all),
        Scene::new("a local folder", "FoldersView", "Shuffle", |ui, _| {
            ui.global::<Library>().invoke_show_folders();
            let music = ui
                .global::<Folders>()
                .get_lines()
                .iter()
                .find(|l| l.name == "music");
            ui.global::<Folders>()
                .invoke_open(music.expect("the folder").id);
        })
        .here(&["music"])
        .songs(in_music),
        Scene::new("found locally", "SearchPage", "Loud", |ui, _| {
            ui.global::<Library>().set_query("lou".into());
            ui.global::<Library>()
                .set_search_scope(if ui.global::<Library>().get_server() {
                    2
                } else {
                    0
                });
            ui.global::<Library>().invoke_search("lou".into());
            ui.global::<Library>().set_view(View::Search);
        })
        .songs(all),
        Scene::new(
            "the menu on a local song",
            "SongMenu",
            "Edit tags …",
            |ui, d| open_waves(ui, d, false),
        )
        .over(|ui, _| song_menu(ui, Source::Album))
        .on_hover(&["Add to playlist"])
        .songs(waves),
    ];
    if !beside {
        pages.push(Scene::new("local genres", "GenresPage", GENRE, |ui, _| {
            ui.global::<Library>().invoke_show_genres();
        }));
        pages.push(
            Scene::new("a local genre", "GenreView", "Shuffle", |ui, _| {
                ui.global::<Library>().invoke_open_genre(GENRE.into());
            })
            .songs(ambient),
        );
    }
    // Last, as its last line leaves the folder out.
    pages.push(
        Scene::new(
            "the menu on a local folder",
            "FolderMenu",
            "Shuffle",
            |ui, _| {
                ui.global::<Library>().invoke_show_folders();
            },
        )
        .over(|ui, _| {
            let folders = ui.global::<Folders>();
            folders.set_menu_id(folders.get_lines().row_data(0).unwrap_or_default().id);
            folders.set_menu(true);
        }),
    );
    pages
}

fn show_nothing(_: &App, _: &RefCell<Desktop>) {}

fn settings(ui: &App, group: Group) {
    ui.global::<Settings>().set_group(group);
    ui.global::<Library>().set_view(View::Settings);
}

/// The player's menu at the left edge, with its `sub`th menu beside it.
fn player_menu(ui: &App, sub: i32) {
    let menu = ui.global::<Comfort>();
    menu.set_menu_x(0.0);
    menu.set_sub(sub);
    menu.set_menu(true);
}

/// Around the pages, at the three widths, and the player with its menus and panels.
fn around_the_pages() -> Vec<Scene> {
    vec![
        Scene::new("the sidebar", "App", "Settings", |_, d| {
            d.borrow_mut().fold_lists(false)
        })
        .only(|c| c.x < 240.0 && c.y < 2300.0),
        Scene::new("the narrow sidebar", "App", "Settings", show_nothing)
            .only(|c| c.x < 88.0 && c.y < 2300.0)
            .size(1000, 2400),
        Scene::new("the tabs", "App", "More", show_nothing)
            .only(|c| c.kind == "Tab")
            .size(390, 2400),
        Scene::new("More", "MoreView", "Settings", show_nothing).size(390, 2400),
        Scene::new("the small player", "MiniPlayer", "Next", show_nothing).size(390, 2400),
        Scene::new("the player", "PlayerBar", "Shuffle the queue", |_, d| {
            d.borrow_mut().set_speed(3);
            d.borrow_mut().set_sleep(30);
        }),
        Scene::new(
            "the player's menu",
            "ComfortMenu",
            "Go to album",
            show_nothing,
        )
        .over(|ui, _| player_menu(ui, 0))
        .on_hover(&["Speed", "Sleep timer"]),
        Scene::new(
            "the player's menu on a server's song",
            "ComfortMenu",
            "Bookmark this position",
            |_, d| {
                let d = d.borrow();
                let mut song = album_named(&d.library(), "Waves").song.remove(0);
                song.id = stub::theirs(&song.id);
                let tracks = vec![infrasonic_core::track_from_child(&song)];
                d.send(Command::SetQueue {
                    tracks,
                    start: 0,
                    position: 1.0,
                    play: false,
                });
            },
        )
        .over(|ui, _| player_menu(ui, 0))
        .only(|c| c.label.starts_with("Bookmark")),
        Scene::new("the speeds", "ComfortMenu", "1.5×", |_, d| {
            d.borrow_mut().set_speed(1)
        })
        .over(|ui, _| player_menu(ui, 1))
        .only(|c| c.x > 240.0)
        .here(&["1×"]),
        Scene::new("the sleep timer", "ComfortMenu", "45 minutes", |_, d| {
            d.borrow_mut().set_sleep(45);
        })
        .over(|ui, _| player_menu(ui, 2))
        .only(|c| c.x > 240.0)
        .here(&["45 minutes"]),
        Scene::new("the queue", "SidePanel", "Clear", |ui, _| {
            ui.global::<Queue>().set_panel(Panel::Queue);
        }),
        Scene::new("the lyrics", "SidePanel", "Queue", |ui, _| {
            ui.global::<Queue>().invoke_toggle(Panel::Lyrics);
        }),
        Scene::new("the equalizer", "SidePanel", "Queue", |ui, d| {
            d.borrow_mut().set_eq_on(true);
            ui.global::<Queue>().set_panel(Panel::Equalizer);
        }),
        Scene::new(
            "the menu on the equalizer's presets",
            "EqPage",
            "Save as preset …",
            |ui, d| {
                let mut d = d.borrow_mut();
                d.set_eq_on(true);
                d.ask_preset(Ask::SavePreset);
                d.answer_ask(Ask::SavePreset, "Mine");
                ui.global::<Queue>().set_panel(Panel::Equalizer);
            },
        )
        .popup("Preset menu")
        .only(|c| c.kind == "MenuLine"),
        Scene::new(
            "songs that do not play",
            "UnplayableNote",
            "Show log",
            show_nothing,
        )
        .over(|_, d| {
            d.borrow_mut()
                .handle(Msg::Unplayable("Too Close".into(), true))
        }),
        Scene::new("the columns", "ColumnMenu", "Genre", |ui, _| {
            ui.global::<Library>().invoke_show_songs()
        })
        .over(|ui, _| ui.global::<Columns>().invoke_open(false, 600.0, 400.0)),
        Scene::new("a large cover", "CoverView", "Copy", |ui, d| {
            open_waves(ui, d, false)
        })
        .over(|ui, _| ui.global::<Library>().invoke_enlarge()),
        Scene::new(
            "servers to choose from",
            "ServerSwitch",
            "Choose server",
            |ui, _| {
                if !ui.global::<Library>().get_server() {
                    ui.global::<Settings>().invoke_choose_server(0);
                }
            },
        )
        .popup("Choose server")
        .only(|c| c.label != "Choose server"),
    ]
}

fn tag_editor() -> Vec<Scene> {
    let edit = |ui: &App, _: &RefCell<Desktop>| ui.global::<Library>().invoke_edit_album_tags();
    let saves = Cell::new(0);
    let look_up = |ui: &App, _: &RefCell<Desktop>| ui.global::<Tags>().invoke_mb_open();
    vec![
        Scene::new("the tag editor", "TagEditor", "Save", |ui, d| {
            open_waves(ui, d, false)
        })
        .over(edit)
        .then("Genre", |ui, _| {
            ui.global::<Tags>().invoke_set(3, "Ambient".into())
        }),
        Scene::new("tags from file names", "TagEditor", "Pattern", |ui, d| {
            open_waves(ui, d, false)
        })
        .over(edit)
        .then("Genre", |ui, _| {
            ui.global::<Tags>().invoke_set(3, "Drone".into());
            ui.global::<Tags>().set_naming(true);
            ui.global::<Tags>().invoke_name();
        }),
        Scene::new(
            "tags from MusicBrainz",
            "TagEditor",
            "Fill in the editor",
            |ui, d| open_waves(ui, d, false),
        )
        .over(edit)
        .then("Genre", look_up),
        Scene::new("tags saved", "App", "Undo", |ui, d| {
            open_waves(ui, d, false)
        })
        .over(edit)
        .then("Genre", move |ui, _| {
            saves.set(saves.get() + 1);
            ui.global::<Tags>()
                .invoke_set(3, format!("Noise {}", saves.get()).into());
            ui.global::<Tags>().invoke_save();
        })
        .only(|c| c.label == "Undo"),
    ]
}

fn settings_pages(song_cache: PathBuf) -> Vec<Scene> {
    vec![
        Scene::new(
            "the groups of settings",
            "Groups",
            "About infrasonic",
            |ui, _| settings(ui, Group::Playback),
        ),
        Scene::new("settings found", "SettingsPage", "ReplayGain", |ui, _| {
            settings(ui, Group::Playback);
            ui.global::<Settings>().set_query("replaygain".into());
            ui.global::<Settings>().invoke_search("replaygain".into());
        })
        .only(|c| c.kind == "FoundLine"),
        Scene::new("Playback", "Playback", "Prevent clipping", |ui, _| {
            settings(ui, Group::Playback)
        }),
        Scene::new("Keyboard", "Keyboard", "", |ui, d| {
            d.borrow_mut().bind_key(KeyAction::Help, "x", false);
            settings(ui, Group::Keyboard);
        }),
        Scene::new(
            "Offline and storage",
            "OfflineGroup",
            "Remove all …",
            move |ui, d| {
                keep(d, "Loud");
                std::fs::create_dir_all(&song_cache).expect("the song cache");
                std::fs::write(song_cache.join("played"), vec![0; 2 << 20]).expect("a song in it");
                // Shows what is in use.
                d.borrow_mut().set_auto_favorites(false);
                settings(ui, Group::Offline);
            },
        ),
        Scene::new(
            "Troubleshooting",
            "Troubleshooting",
            "Show the newest lines",
            |ui, _| {
                settings(ui, Group::Troubleshooting);
            },
        )
        .over(|_, d| {
            let line = Line::now(tracing::Level::INFO, "test", "something happened");
            d.borrow().journal.push(line);
        }),
        Scene::new(
            "an error report saved",
            "Troubleshooting",
            "Show folder",
            |ui, d| {
                d.borrow_mut().save_report();
                settings(ui, Group::Troubleshooting);
            },
        )
        .only(|c| c.label == "Show folder"),
        Scene::new("a new version", "About", "Download", |ui, _| {
            ui.global::<Settings>().set_updates(true);
            ui.global::<Settings>().set_update(Update::Newer);
            settings(ui, Group::About);
        }),
        Scene::new("About", "About", "Look for a new version now", |ui, _| {
            ui.global::<Settings>().set_updates(true);
            ui.global::<Settings>().set_update(Update::Idle);
            settings(ui, Group::About);
        }),
        Scene::new("a new server", "ServerForm", "Server address", |ui, d| {
            settings(ui, Group::Servers);
            d.borrow_mut().open_form(None);
        }),
        Scene::new(
            "a server changed",
            "ServerForm",
            "Server address",
            |ui, d| {
                settings(ui, Group::Servers);
                d.borrow_mut().open_form(Some(0));
            },
        ),
        Scene::new("Servers", "Servers", "", |ui, _| {
            if !ui.global::<Library>().get_server() {
                ui.global::<Settings>().invoke_choose_server(0);
            }
            settings(ui, Group::Servers);
        }),
        Scene::new("Appearance", "Appearance", "", |ui, d| {
            // One section always stays.
            (0..12).for_each(|i| d.borrow_mut().nav_shown(i, true));
            settings(ui, Group::Appearance);
        }),
        Scene::new("Local music", "Local", "", |ui, _| {
            settings(ui, Group::Local)
        }),
    ]
}

/// The visualizer with the presets beside it.
fn visualizer(own_presets: PathBuf) -> Vec<Scene> {
    fn show(ui: &App, d: &RefCell<Desktop>) {
        ui.global::<Player>().set_visualizer(true);
        ui.global::<Queue>().set_panel(Panel::Presets);
        ui.global::<Vis>().set_timeout(600);
        d.borrow_mut().play_presets_from(0);
        d.borrow_mut().search_presets("");
        // A favorite has more to click than the others.
        let first = ui.global::<Vis>().get_rows().row_data(0).expect("a preset");
        d.borrow_mut().favorite_preset(&first.id, true);
    }
    /// The first preset (0) or a scene, on screen as the renderer would report it.
    fn on_screen(ui: &App, scene: i32) -> PresetRow {
        let vis = ui.global::<Vis>();
        let row = vis
            .get_rows()
            .iter()
            .find(|p| p.scene == scene)
            .expect("a preset");
        vis.set_now(row.clone());
        row
    }
    /// A list of one's own that plays.
    fn show_own(ui: &App, d: &RefCell<Desktop>) {
        show(ui, d);
        let vis = ui.global::<Vis>();
        let mut d = d.borrow_mut();
        while vis.get_lists().row_count() < 2 {
            d.ask_list(Ask::NewList, &on_screen(ui, 0).id);
            d.answer_ask(Ask::NewList, "Calm");
        }
        let own = vis.get_sources().iter().position(|s| s.name == "Calm");
        d.play_presets_from(own.expect("the list"));
    }
    vec![
        Scene::new("the visualizer", "VisOverlay", "Presets", show).over(|ui, _| {
            on_screen(ui, 0);
        }),
        Scene::new(
            "the visualizer in full screen",
            "VisOverlay",
            "Leave full screen",
            show,
        )
        .over(|ui, d| {
            on_screen(ui, 0);
            d.borrow_mut().set_full(true);
        }),
        Scene::new("the presets", "SidePanel", "Hold", show).over(|ui, _| {
            on_screen(ui, 0);
        }),
        Scene::new("the oscilloscope's settings", "SceneSettings", "Grid", show).over(|ui, _| {
            on_screen(ui, 1);
        }),
        Scene::new("the waterfall's settings", "SceneSettings", "Fire", show).over(|ui, _| {
            on_screen(ui, 2);
        }),
        Scene::new("the lists of presets", "SidePanel", "Favorites", show)
            .popup("Plays from")
            .here(&["All presets"])
            .only(|c| c.kind == "MenuLine"),
        Scene::new("the menu on a preset", "PresetMenu", "Skip", show).over(|ui, _| {
            ui.global::<Vis>()
                .invoke_open_menu(on_screen(ui, 1), 600.0, 400.0)
        }),
        Scene::new("the menu on the lists", "ListMenu", "New list …", show)
            .over(|ui, _| ui.global::<Vis>().set_list_menu(true)),
        Scene::new(
            "the menu on a list of one's own",
            "ListMenu",
            "Delete the list",
            show_own,
        )
        .over(|ui, _| ui.global::<Vis>().set_list_menu(true)),
        Scene::new(
            "the menu on a preset of it",
            "PresetMenu",
            "Remove from this list",
            show_own,
        )
        .over(|ui, _| {
            ui.global::<Vis>()
                .invoke_open_menu(on_screen(ui, 0), 600.0, 400.0)
        })
        .only(|c| c.label == "Remove from this list"),
        Scene::new("a preset skipped", "VisOverlay", "Undo", show)
            .over(|ui, _| ui.global::<Vis>().invoke_skip(on_screen(ui, 0).id, true))
            .only(|c| c.label == "Undo"),
        Scene::new(
            "Visualizer",
            "VisualizerGroup",
            "Raise Blend",
            move |ui, d| {
                d.borrow_mut().set_vis(VisSetting::Delay, 1);
                d.borrow_mut().add_collection(own_presets.clone());
                settings(ui, Group::Visualizer);
            },
        ),
    ]
}

#[test]
fn local_pages_beside_a_server() {
    with_stub(|fx, server| Clicker::new(fx, Some(server)).click_all(&local_pages(true)));
}

#[test]
fn local_pages_without_a_server() {
    with_test_music(|fx| Clicker::new(fx, None).click_all(&local_pages(false)));
}

#[test]
fn pages_of_a_server() {
    with_stub(|fx, server| Clicker::new(fx, Some(server)).click_all(&server_pages()));
}

#[test]
fn lists_a_server_keeps() {
    with_stub(|fx, server| Clicker::new(fx, Some(server)).click_all(&kept_on_the_server()));
}

#[test]
fn around_the_pages_beside_a_server() {
    with_stub(|fx, server| Clicker::new(fx, Some(server)).click_all(&around_the_pages()));
}

#[test]
fn tags_of_local_files() {
    with_test_music(|fx| {
        let (_server, musicbrainz) = fx.rt.block_on(stub::musicbrainz(&fx.testdata));
        fx.screen.desktop.borrow_mut().musicbrainz = Arc::new(musicbrainz);
        Clicker::new(fx, None).click_all(&tag_editor());
    });
}

#[test]
fn the_settings() {
    with_stub(|fx, server| {
        let of_server = infrasonic_core::cache::server_key(&format!("{}/", server.uri()), "admin");
        let song_cache = fx.dir.path().join("cache/audio").join(of_server);
        Clicker::new(fx, Some(server)).click_all(&settings_pages(song_cache));
    });
}

#[test]
fn the_visualizer() {
    with_test_music(|fx| {
        super::player::attach_visualizer(fx);
        let presets = fx.dir.path().join("starter");
        Clicker::new(fx, None).click_all(&visualizer(presets));
    });
}

/// A page, menu or dialog added to the window or the settings has its scene here.
#[test]
fn every_page_has_its_scene() {
    let mut scenes = server_pages();
    for more in [
        kept_on_the_server(),
        around_the_pages(),
        tag_editor(),
        settings_pages("".into()),
        visualizer("".into()),
    ] {
        scenes.extend(more);
    }
    // Without controls, and those in the scenes of the whole window.
    let others = [
        "KeysHelp",
        "ShareNote",
        "NavItem",
        "SavedNote",
        "SearchField",
    ];
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    for (file, component) in [("app.slint", "App"), ("settings.slint", "SettingsPage")] {
        let source = std::fs::read_to_string(ui.join(file)).expect("the source");
        let start = source
            .find(&format!("component {component} "))
            .expect("the component");
        // `if Library.view == View.album: AlbumPage {`
        for line in source[start..].lines().take_while(|l| *l != "}") {
            let shown = line
                .trim()
                .strip_prefix("if ")
                .and_then(|l| l.strip_suffix(" {"));
            let shown = shown
                .and_then(|l| l.rsplit_once(": "))
                .map_or("", |(_, c)| c);
            let of_slint = [
                "",
                "Rectangle",
                "Text",
                "HorizontalLayout",
                "VerticalLayout",
            ];
            if !of_slint.contains(&shown) && !others.contains(&shown) {
                let clicked = scenes.iter().any(|s| s.component == shown);
                assert!(
                    clicked,
                    "no scene in clicks.rs clicks the controls of {shown}"
                );
            }
        }
    }
}

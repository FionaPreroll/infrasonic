// SPDX-License-Identifier: GPL-3.0-only
//! Around the player: the queue, lyrics, equalizer and the player menu; the visualizer with its presets, full
//! screen and settings; files the system opens with the player.

use std::rc::Rc;
use std::sync::Arc;

use infrasonic_core::Config;
use infrasonic_core::engine::QueueEntry;
use infrasonic_core::engine::scope::Scope;
use infrasonic_visualizer::Visualizer;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{Fixture, Waves, with_test_music};
use crate::desktop::Msg;
use crate::ui::{
    Ask, Comfort, EqPanel, Group, Library, Panel, Player, PresetRow, Queue, Settings, Tokens, View,
    Vis, VisSetting,
};
use crate::{battery, visualizer};

/// The queue beside the page: the song playing and those after it; the lyrics of a song with a `.lrc` file, the line
/// sung bright. The equalizer: a built-in preset, a band moved by hand, saved as one's own, kept per output device.
/// Speed and sleep timer: the ⋯ menu with its lists, and the chips while they are set.
#[test]
fn queue_lyrics_equalizer_and_player_menu() {
    with_test_music(|fx| {
        let Waves { playing, .. } = fx.waves(true);
        let Fixture {
            screen,
            ui,
            library,
            config_path,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        let queue = ui.global::<Queue>();
        queue.set_panel(Panel::Queue);
        assert_eq!(queue.get_next().row_count(), playing.queue.len() - 2);
        screen.shoot("queue", 1280, 800);
        let loud = library
            .songs(infrasonic_core::local::Order::Name)
            .into_iter()
            .find(|s| s.title == "Loud")
            .expect("the song with lyrics");
        let mut singing = playing.clone();
        singing.current = Some(QueueEntry {
            uid: 9,
            track: infrasonic_core::track_from_child(&loud),
        });
        singing.position = 0.7;
        queue.set_panel(Panel::Lyrics);
        screen.desktop.borrow_mut().follow(&singing);
        // Reading the lyrics runs on a thread, which slow runners finish after the window is quiet.
        screen.until("the lyrics are read", || !queue.get_loading());
        screen.desktop.borrow_mut().follow(&singing);
        assert!(queue.get_synced());
        assert_eq!(queue.get_lines().row_count(), 2);
        assert_eq!(queue.get_line(), 1, "the line sung at 0.7 s");
        screen.shoot("lyrics", 1280, 800);
        screen.shoot("lyrics-compact", 390, 844);
        // A server's song while no server is chosen: the lyrics panel stops loading and says there are none.
        let mut elsewhere = singing.clone();
        if let Some(e) = &mut elsewhere.current {
            e.uid = 10;
            e.track.id = "a-song-of-a-server".into();
        }
        screen.desktop.borrow_mut().follow(&elsewhere);
        screen.until("the lyrics are given up", || !queue.get_loading());
        assert_eq!(queue.get_lines().row_count(), 0);

        // The equalizer: a built-in preset, a band moved by hand, saved as one's own, kept per output device.
        queue.set_panel(Panel::Equalizer);
        let eq = ui.global::<EqPanel>();
        {
            let mut d = screen.desktop.borrow_mut();
            d.set_eq_on(true);
            d.choose_eq(1);
        }
        assert_eq!(
            eq.get_presets().row_data(1).map(|c| c.id),
            Some("bass".into())
        );
        assert_eq!(
            (eq.get_preset(), eq.get_gains().row_data(0)),
            (1, Some(6.0))
        );
        assert!(eq.get_headroom() < -5.9, "lowered by the boost");
        screen.desktop.borrow_mut().set_eq_gain(3, 4.0);
        assert_eq!(eq.get_preset(), -1, "by hand");
        screen.desktop.borrow_mut().ask_preset(Ask::SavePreset);
        assert_eq!(lib.get_ask(), Ask::SavePreset);
        screen
            .desktop
            .borrow_mut()
            .answer_ask(Ask::SavePreset, "Headphones at night");
        assert_eq!(eq.get_preset(), 0, "one's own first");
        assert!(eq.get_presets().row_data(0).is_some_and(|c| c.own));
        screen.desktop.borrow_mut().set_eq_spectrum(true);
        screen.desktop.borrow_mut().set_eq_per_device(true);
        eq.set_levels(ModelRc::new(VecModel::from(
            (0..40).map(|i| 0.75 - i as f32 / 80.0).collect::<Vec<_>>(),
        )));
        screen.desktop.borrow_mut().tick();
        let kept = Config::load(config_path).expect("config").equalizer;
        assert_eq!(kept.presets[0].name, "Headphones at night");
        assert!(kept.per_device && kept.of("").on && kept.of("").gains_db[3] == 4.0);
        screen.shoot("equalizer", 1280, 800);
        // Speed and sleep timer: the ⋯ menu with its lists, and the chips while they are set.
        let comfort = ui.global::<Comfort>();
        screen.desktop.borrow_mut().set_speed(3);
        assert_eq!(comfort.get_speed(), 3);
        assert_eq!(
            Config::load(config_path)
                .expect("config")
                .playback
                .speed_music,
            1.25
        );
        screen.desktop.borrow_mut().set_sleep(-1);
        assert!(comfort.get_sleep_end());
        screen.desktop.borrow_mut().set_sleep(30);
        assert!(!comfort.get_sleep_end() && comfort.get_sleep() == 30);
        comfort.set_menu_x(300.0);
        comfort.set_menu_y(740.0);
        comfort.set_sub(2);
        comfort.set_menu(true);
        screen.shoot("player-menu", 1280, 800);
        comfort.set_menu(false);
        screen.desktop.borrow_mut().set_sleep(0);
        screen.desktop.borrow_mut().set_speed(1);
        assert_eq!(comfort.get_sleep(), -1);
        screen.desktop.borrow_mut().set_eq_per_device(false);
        screen.desktop.borrow_mut().set_eq_on(false);

        // Play and the position stay in the middle of the player bar, however long the song's title is.
        let mut long = playing.clone();
        if let Some(e) = &mut long.current {
            e.track.title =
                "Concerto No 5 in E flat major RV253 'La tempesta di mare' - I. (Allegro e) Presto"
                    .into();
            e.track.artist = "Antonio Vivaldi".into();
            e.track.album =
                "Il cimento dell'armonia e dell'inventione (Baroque Masterpieces)".into();
        }
        long.position = 4.0;
        queue.set_panel(Panel::Closed);
        screen.desktop.borrow_mut().follow(&long);
        screen.shoot("player-bar-long-title", 1280, 800);
        let text = ui.global::<Tokens>().get_text();
        for width in [1280, 1000] {
            let height = 800;
            let pixels = screen.settle(width, height);
            // From the bar's middle outwards, as far as the pixels have the colour of the text: near the top of play's
            // circle, and along the position's slider, played to its end.
            let reach = |y: u32| {
                let lit = |x: u32| {
                    let p = pixels[(y * width + x) as usize];
                    (p.r, p.g, p.b) == (text.red(), text.green(), text.blue())
                };
                let middle = width / 2;
                assert!(
                    lit(middle),
                    "nothing in the middle of the bar at {width} px, row {y}"
                );
                let left = (0..middle).rev().find(|x| !lit(*x)).unwrap_or(0);
                let right = (middle..width).find(|x| !lit(*x)).unwrap_or(width);
                (middle - left, right - middle)
            };
            for (what, y) in [("play", height - 70), ("the position", height - 16)] {
                let (left, right) = reach(y);
                assert!(
                    left.abs_diff(right) <= 1,
                    "{what} is not in the middle at {width} px: {left} px to the left, {right} px to the right"
                );
            }
        }
    });
}

/// The visualizer's presets (it draws nothing here, without a GPU), full screen with a battery running low, the
/// Settings button of the sidebar leaving it, Settings › Visualizer and the collections of presets.
/// The visualizer with the starter presets and the scenes.
pub(super) fn attach_visualizer(fx: &Fixture) -> Arc<Visualizer> {
    let starter = fx.dir.path().join("starter");
    visualizer::unpack_starter(&starter).expect("starter presets");
    let engine = Arc::new(Visualizer::new(Scope::new()));
    engine.set_collections(infrasonic_visualizer::Collections::new(
        std::slice::from_ref(&starter),
        Vec::new(),
    ));
    let mut desktop = fx.screen.desktop.borrow_mut();
    desktop.attach_visualizer(Arc::clone(&engine));
    engine
}

#[test]
fn the_visualizer() {
    with_test_music(|fx| {
        let Waves { song, .. } = fx.waves(true);
        let engine = attach_visualizer(fx);
        let Fixture {
            screen,
            ui,
            config_path,
            dir,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        let queue = ui.global::<Queue>();
        // The visualizer's presets (it draws nothing here, without a GPU): the starter presets and the scenes, a
        // favorite, one skipped and taken back, a list of one's own, the song's preset, the favorites played, the
        // oscilloscope's view kept.
        ui.global::<Player>().set_visualizer(true);
        queue.set_panel(Panel::Presets);
        let vis = ui.global::<Vis>();
        assert_eq!(vis.get_total(), 26, "24 starter presets and 2 scenes");
        let id = |i: usize| vis.get_rows().row_data(i).expect("a preset").id.to_string();
        let (first, second) = (id(0), id(1));
        {
            let mut d = screen.desktop.borrow_mut();
            d.favorite_preset(&first, true);
            d.skip_preset(&second, true);
        }
        assert!(vis.get_rows().row_data(0).is_some_and(|p| p.favorite));
        assert!(vis.get_note() && vis.get_noted().id == second.as_str());
        assert_eq!(vis.get_skipped(), 1);
        screen.desktop.borrow_mut().undo_skip();
        assert_eq!(vis.get_skipped(), 0);
        {
            let mut d = screen.desktop.borrow_mut();
            d.ask_list(Ask::NewList, &second);
            d.answer_ask(Ask::NewList, "Calm");
            d.set_song_preset(&second, true);
        }
        assert_eq!(vis.get_lists().row_count(), 1);
        let kept = std::fs::read_to_string(dir.path().join("data/visualizer/presets.json"))
            .expect("the presets kept");
        let kept = infrasonic_visualizer::library::PresetLibrary::from_json(&kept);
        assert!(kept.favorites.contains(&first) && kept.skipped.is_empty());
        assert_eq!(kept.lists[0].presets, std::slice::from_ref(&second));
        assert_eq!(kept.songs.get(song.id.as_str()), Some(&second));
        screen.desktop.borrow_mut().search_presets("oscillo");
        assert_eq!(vis.get_rows().row_count(), 1);
        screen.desktop.borrow_mut().search_presets("");
        screen.desktop.borrow_mut().play_presets_from(1);
        assert_eq!((vis.get_source(), vis.get_total()), (1, 1), "the favorites");
        screen.desktop.borrow_mut().play_presets_from(0);
        screen
            .desktop
            .borrow_mut()
            .set_scene(|v, _| v.scope_view = infrasonic_core::settings::ScopeView::Stereo);
        let kept = Config::load(config_path).expect("config").visualizer;
        assert_eq!(
            kept.scope_view,
            infrasonic_core::settings::ScopeView::Stereo
        );
        assert_eq!(vis.get_scope_view(), 1);
        screen.shoot("visualizer", 1280, 800);
        // The oscilloscope on screen, as the renderer would report it.
        let mut scene = vis.get_rows().row_data(24).expect("the oscilloscope");
        assert_eq!(scene.scene, 1);
        scene.favorite = true;
        vis.set_now(scene);
        screen.shoot("visualizer-scene", 1280, 800);
        queue.set_panel(Panel::Closed);

        // Full screen: the picture fills the window, the bar has the player's controls; leaving the visualizer
        // leaves it.
        vis.set_timeout(60);
        screen.desktop.borrow_mut().set_full(true);
        assert!(vis.get_full() && vis.get_song_new());
        screen.settle(1280, 800);
        assert_eq!(
            (ui.get_picture_width(), ui.get_picture_height()),
            (1280.0, 800.0)
        );
        // A laptop's battery running low: shown at the top right, and the visualizer saves energy until it charges
        // or the leaf says otherwise. The volume slider shows the volume set.
        let low = battery::Level {
            percent: 15,
            charging: false,
        };
        screen.desktop.borrow_mut().battery(Some(low));
        assert_eq!(vis.get_battery(), 15);
        assert!(vis.get_saving() && !vis.get_saver());
        screen.desktop.borrow_mut().set_volume(0.7);
        // The settings shown again: the controls stay as the test wants them.
        vis.set_timeout(60);
        screen.shoot("visualizer-full", 1280, 800);
        // A long name does not widen the bar; it is cut short.
        let shown = vis.get_now();
        vis.set_now(PresetRow {
            name: "Geiss, Rovastar and Zylot – Reaction diffusion through a kaleidoscope of stars"
                .into(),
            scene: 0,
            ..shown.clone()
        });
        screen.shoot("visualizer-full-long-name", 1280, 800);
        vis.set_now(shown);
        screen.desktop.borrow_mut().set_vis(VisSetting::Saver, 0);
        assert!(!vis.get_saving(), "the leaf stops saving");
        screen
            .desktop
            .borrow_mut()
            .battery(Some(battery::Level { percent: 14, ..low }));
        assert!(!vis.get_saving(), "not again while it stays low");
        screen.desktop.borrow_mut().battery(Some(battery::Level {
            charging: true,
            ..low
        }));
        screen.desktop.borrow_mut().battery(Some(low));
        assert!(vis.get_saving(), "low again after charging");
        screen.desktop.borrow_mut().battery(Some(battery::Level {
            percent: 40,
            charging: true,
        }));
        assert!(!vis.get_saving());
        screen.desktop.borrow_mut().set_vis(VisSetting::Saver, 1);
        assert!(vis.get_saving() && vis.get_saver());
        screen.desktop.borrow_mut().set_vis(VisSetting::Saver, 0);
        screen.desktop.borrow_mut().set_full(false);
        screen.desktop.borrow_mut().set_full(true);
        ui.global::<Player>().set_visualizer(false);
        screen.settle(1280, 800);
        assert!(!vis.get_full());

        // Settings in the side bar leaves the visualizer for its page, as every section there does.
        ui.global::<Player>().set_visualizer(true);
        screen.settle(1280, 800);
        let position = slint::LogicalPosition::new(80.0, 682.0);
        let button = slint::platform::PointerEventButton::Left;
        for event in [
            slint::platform::WindowEvent::PointerPressed { position, button },
            slint::platform::WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        assert!(!ui.global::<Player>().get_visualizer());
        assert_eq!(lib.get_view(), View::Settings);

        // Settings › Visualizer: what is chosen is kept and shown.
        {
            let mut d = screen.desktop.borrow_mut();
            d.set_vis(VisSetting::Rate, 4);
            d.set_vis(VisSetting::Blend, 1);
            d.set_vis(VisSetting::Delay, -1);
            d.set_vis(VisSetting::Delay, 3);
            d.set_vis(VisSetting::Timeout, 0);
            d.set_vis(VisSetting::Title, 0);
            d.set_vis(VisSetting::Change, 0);
            d.set_vis(VisSetting::ScenesInAll, 0);
            d.set_vis(VisSetting::Battery, 2);
            d.set_vis(VisSetting::OverNotch, 0);
        }
        let kept = Config::load(config_path).expect("config").visualizer;
        assert_eq!(
            (
                kept.fps,
                kept.blend,
                kept.delay_ms,
                kept.timeout,
                kept.seconds
            ),
            (60, 30, 30, 2, 0)
        );
        assert_eq!(kept.screen_title, infrasonic_core::settings::Show::Always);
        assert_eq!(kept.battery, infrasonic_core::settings::Show::Always);
        assert!(!kept.over_notch && !kept.saver);
        assert!(!vis.get_over_notch() && vis.get_battery_shown() == 2);
        assert_eq!(
            (vis.get_rate(), vis.get_timeout(), vis.get_title_shown()),
            (4, 2, 0)
        );
        assert_eq!(
            vis.get_total(),
            24,
            "the scenes no longer among all presets"
        );
        screen.desktop.borrow_mut().set_vis(VisSetting::Rate, 0);
        assert_eq!(Config::load(config_path).expect("config").visualizer.fps, 0);
        // Measuring again is asked for, and Settings says so until it begins.
        screen.desktop.borrow_mut().remeasure();
        assert!(vis.get_remeasure_asked() && !vis.get_measuring());
        lib.set_view(View::Settings);
        ui.global::<Settings>().set_group(Group::Visualizer);
        screen.desktop.borrow_mut().find_screens();
        assert_eq!(vis.get_screens().row_count(), 1, "the window's screen");
        screen.shoot("settings-visualizer", 1280, 800);

        // The live wallpaper is macOS's: its settings come with the switch, and each is kept.
        assert_eq!(vis.get_mac(), cfg!(target_os = "macos"));
        {
            let mut d = screen.desktop.borrow_mut();
            d.set_vis(VisSetting::Wallpaper, 1);
            d.set_vis(VisSetting::WallpaperRate, 1);
            d.set_vis(VisSetting::WallpaperOnBattery, 1);
            d.set_vis(VisSetting::WallpaperStays, 0);
            d.set_vis(VisSetting::WallpaperScreen, 0);
        }
        let kept = Config::load(config_path).expect("config").visualizer;
        assert!(kept.wallpaper && kept.wallpaper_on_battery && !kept.wallpaper_keeps_running);
        assert_eq!(
            (kept.wallpaper_fps, kept.wallpaper_screen.as_str()),
            (20, "")
        );
        {
            let mut d = screen.desktop.borrow_mut();
            d.set_vis(VisSetting::WallpaperRate, 2);
            d.set_vis(VisSetting::WallpaperOnBattery, 0);
            d.set_vis(VisSetting::WallpaperStays, 1);
        }
        assert!(
            vis.get_wallpaper() && vis.get_wallpaper_stays() && !vis.get_wallpaper_on_battery()
        );
        assert_eq!(vis.get_wallpaper_rate(), 2);
        vis.set_mac(true);
        screen.shoot("settings-visualizer-wallpaper", 1280, 1900);
        screen
            .desktop
            .borrow_mut()
            .set_vis(VisSetting::Wallpaper, 0);

        // The collections: a full one kept (as if loaded), a folder and a ZIP file of one's own; and gone again.
        let own = dir.path().join("own");
        std::fs::create_dir_all(own.join("presets/Mine")).expect("mkdir");
        std::fs::write(own.join("presets/Mine/a.milk"), "[preset00]\n").expect("written");
        let zip = dir.path().join("more.zip");
        let files: &[(&str, &[u8])] = &[
            ("presets/More/b.milk", b"[preset00]\n"),
            ("presets/More/c.milk", b"[preset00]\n"),
        ];
        std::fs::write(&zip, infrasonic_visualizer::archive::write(files)).expect("written");
        let full: &[(&str, &[u8])] = &[("presets/Full/d.milk", b"[preset00]\n")];
        std::fs::write(
            dir.path().join("data/visualizer/lactea-presets-1.zip"),
            infrasonic_visualizer::archive::write(full),
        )
        .expect("written");
        {
            let mut d = screen.desktop.borrow_mut();
            d.presets.dirs = vec![dir.path().join("starter")];
            d.add_collection(own.clone());
            d.add_collection(zip.clone());
        }
        let rows = |v: &Vis| {
            let c = v.get_collections();
            (0..c.row_count())
                .filter_map(|i| c.row_data(i))
                .map(|r| r.presets)
                .collect::<Vec<_>>()
        };
        for _ in 0..20 {
            if rows(&vis) == [1, 2] {
                break;
            }
            screen.settle(1280, 800);
        }
        assert_eq!(rows(&vis), [1, 2]);
        assert_eq!((vis.get_installed(), vis.get_full_presets()), (1, 1));
        assert_eq!(vis.get_starter_presets(), 24);
        assert_eq!(engine.presets().len(), 24 + 1 + 3 + 2, "with the scenes");
        assert_eq!(
            Config::load(config_path).expect("config").presets.own,
            [own, zip]
        );
        screen.shoot("settings-visualizer-collections", 1280, 1400);
        {
            let mut d = screen.desktop.borrow_mut();
            d.remove_own_collection(1);
            d.remove_own_collection(0);
            d.remove_collection();
        }
        // Only the last of the reads counts.
        for _ in 0..20 {
            if engine.presets().len() == 26 && vis.get_collections().row_count() == 0 {
                break;
            }
            screen.settle(1280, 800);
        }
        assert_eq!(engine.presets().len(), 26);
        assert_eq!(vis.get_collections().row_count(), 0);
        assert_eq!(vis.get_installed(), 0);
        assert!(
            !dir.path()
                .join("data/visualizer/lactea-presets-1.zip")
                .exists()
        );
    });
}

/// Files the system opens with the player, handed over one by one as Explorer does: one from outside the library and
/// one of it play together, in the order of their paths.
#[test]
fn files_opened_with_the_player() {
    with_test_music(|fx| {
        let Fixture {
            screen,
            library,
            testdata,
            dir,
            ..
        } = fx;
        let downloads = dir.path().join("Downloads");
        std::fs::create_dir_all(&downloads).expect("folder");
        let single = downloads.join("Tagged Single.opus");
        std::fs::copy(testdata.join("local/Loose/Tagged Single.opus"), &single).expect("copy");
        let loud = dir
            .path()
            .join("files/local/Collection/Motortone/Noise/01 - Loud.mp3");
        screen.desktop.borrow_mut().handle(Msg::Open(vec![loud]));
        screen.desktop.borrow_mut().handle(Msg::Open(vec![single]));
        let desktop = Rc::clone(&screen.desktop);
        screen.until("the files opened play", || {
            let queue = desktop.borrow().queued();
            queue
                .iter()
                .map(|e| e.track.title.as_str())
                .eq(["Night Tone", "Loud"])
        });
        let outside = screen.desktop.borrow().queued()[0].track.id.clone();
        assert!(
            library
                .songs(infrasonic_core::local::Order::Name)
                .iter()
                .all(|s| s.id != outside),
            "played from outside the library"
        );
    });
}

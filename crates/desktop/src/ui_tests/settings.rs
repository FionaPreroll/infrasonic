// SPDX-License-Identifier: GPL-3.0-only
//! The sidebar as set in Settings and the settings search, the keys, Settings › Playback, Troubleshooting and
//! About.

use std::sync::Arc;

use infrasonic_core::Config;
use infrasonic_core::diagnostics;
use slint::{ComponentHandle, Model};

use super::{Fixture, with_test_music};
use crate::desktop;
use crate::ui::{
    AlbumList, Group, KeyAction, Keys, Library, Panel, Player, Queue, Settings, Update, View,
};

/// The sidebar as set in Settings › Appearance (NAV-config): Genres hidden, Songs first, the album lists folded away
/// and shown as chips on the albums page instead; the last section shown stays. The settings search (SET-search),
/// and each group keeping where it was scrolled to.
#[test]
fn the_sidebar_and_the_settings_search() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            config_path,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        ui.global::<Settings>().set_group(Group::Appearance);
        lib.set_view(View::Settings);
        screen.shoot("settings-appearance", 1280, 1100);
        let sections = |lib: &Library| lib.get_sections().iter().collect::<Vec<_>>();
        use crate::ui::Section;
        assert_eq!(
            sections(&lib),
            [
                Section::Albums,
                Section::Artists,
                Section::Songs,
                Section::Genres,
                Section::Folders
            ]
        );
        screen.desktop.borrow_mut().nav_shown(3, false);
        screen.desktop.borrow_mut().nav_move(2, -2);
        screen.desktop.borrow_mut().list_shown(1, false);
        screen.desktop.borrow_mut().fold_lists(true);
        assert_eq!(
            sections(&lib),
            [
                Section::Songs,
                Section::Albums,
                Section::Artists,
                Section::Folders
            ]
        );
        assert_eq!(lib.get_bar().row_count(), 3);
        assert_eq!(
            lib.get_rest().iter().collect::<Vec<_>>(),
            [Section::Folders]
        );
        assert!(lib.get_lists_folded());
        assert!(!lib.get_lists().iter().any(|l| l == AlbumList::Random));
        let nav = Config::load(&config_path)
            .expect("config")
            .appearance
            .navigation;
        assert!(nav.albums_folded);
        assert_eq!(
            nav.visible(|_| true)[..2],
            [
                infrasonic_core::settings::Section::Songs,
                infrasonic_core::settings::Section::Albums
            ]
        );
        screen.shoot("settings-navigation", 1280, 1100);
        // The settings search (SET-search): the names that hold the words, in any case; without a server not the
        // offline group's. A setting found opens its group, lights up and is scrolled to.
        let settings = ui.global::<Settings>();
        let found = |q: &str| {
            settings.set_query(q.into());
            screen.desktop.borrow().search_settings(q);
            settings
                .get_hits()
                .iter()
                .map(|h| h.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            found("replay"),
            [
                "ReplayGain",
                "ReplayGain preamp",
                "Songs without ReplayGain"
            ]
        );
        assert!(found("song cache").is_empty(), "offline is the server's");
        assert_eq!(
            found("notch").is_empty(),
            !cfg!(target_os = "macos"),
            "only macOS has a notch"
        );
        assert_eq!(
            found("FULL"),
            ["Full resolution", "Full screen", "Full collection"]
        );
        screen.shoot("settings-search", 1280, 800);
        let reveals = ui.global::<crate::ui::Find>().get_reveals();
        let hit = settings.get_hits().row_data(2).expect("a setting found");
        settings.invoke_go(hit);
        assert_eq!(settings.get_group(), Group::Visualizer);
        assert_eq!(settings.get_query(), "");
        assert_eq!(ui.global::<crate::ui::Find>().get_lit(), "Full collection");
        screen.settle(1280, 800);
        assert!(
            ui.global::<crate::ui::Find>().get_reveals() > reveals,
            "scrolled to"
        );
        assert_eq!(ui.global::<crate::ui::Find>().get_lit(), "", "lit a moment");
        // Each group keeps where it was scrolled to while the settings stay open; another one starts at the top.
        let down = screen.settle(1280, 800);
        settings.set_group(Group::Appearance);
        let appearance = screen.settle(1280, 800);
        settings.set_group(Group::Visualizer);
        assert!(
            screen.settle(1280, 800) == down,
            "the visualizer where it was"
        );
        lib.set_view(View::Albums);
        screen.settle(1280, 800);
        settings.set_group(Group::Appearance);
        lib.set_view(View::Settings);
        assert!(
            screen.settle(1280, 800) == appearance,
            "another group at the top"
        );
        settings.set_group(Group::Visualizer);
        assert!(
            screen.settle(1280, 800) != down,
            "reopened, the settings start at the top"
        );
        screen.desktop.borrow_mut().show_list(AlbumList::All);
        screen.shoot("albums-folded", 1280, 800);
        // The local albums have no lists to choose from: no empty line of chips takes the grid's room, the
        // covers begin below the title.
        screen.desktop.borrow_mut().show_list(AlbumList::Local);
        let pixels = screen.settle(1280, 800);
        let ground = pixels[1280 * 200 + 250];
        let covers = pixels[1280 * 120..1280 * 280]
            .chunks(1280)
            .flat_map(|line| &line[300..])
            .filter(|p| **p != ground)
            .count();
        assert!(
            covers > 10_000,
            "no covers below the title ({covers} pixels)"
        );
        screen.desktop.borrow_mut().show_list(AlbumList::All);
        for i in 0..4 {
            screen.desktop.borrow_mut().nav_shown(i, false);
        }
        assert_eq!(sections(&lib).len(), 1, "one stays");
        for i in 0..5 {
            screen.desktop.borrow_mut().nav_shown(i, true);
        }
        screen.desktop.borrow_mut().nav_move(0, 2);
        screen.desktop.borrow_mut().list_shown(1, true);
        screen.desktop.borrow_mut().fold_lists(false);
        assert_eq!(
            Config::load(&config_path)
                .expect("config")
                .appearance
                .navigation,
            infrasonic_core::settings::Navigation::default()
        );
    });
}

/// A search; the keys: Escape leaves the search field, `?` shows the keys, Escape closes them, `q` opens the queue
/// beside the page. Settings › Keyboard: the queue on `w` instead, kept in `[keys]` beside the terminal's; back to
/// the default. The seek step from Settings › Playback.
#[test]
fn search_and_keys() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            config_path,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        lib.set_query("sine".into());
        screen.desktop.borrow_mut().search("sine");
        assert!(lib.get_found_songs().row_count() > 0);
        screen.shoot("search-compact", 390, 844);

        // The keys: Escape leaves the search field, `?` shows the keys, Escape closes them, `q` opens the
        // queue beside the page.
        let key = |text: slint::SharedString| {
            for event in [
                slint::platform::WindowEvent::KeyPressed { text: text.clone() },
                slint::platform::WindowEvent::KeyReleased { text },
            ] {
                ui.window().dispatch_event(event);
            }
        };
        key(slint::platform::Key::Escape.into());
        key("?".into());
        assert_eq!(lib.get_query(), "sine");
        assert!(ui.get_keys_shown());
        screen.shoot("keys", 1280, 800);
        key(slint::platform::Key::Escape.into());
        assert!(!ui.get_keys_shown());
        key("q".into());
        assert_eq!(ui.global::<Queue>().get_panel(), Panel::Queue);
        key("q".into());
        assert_eq!(ui.global::<Queue>().get_panel(), Panel::Closed);

        // Settings › Keyboard: the queue on `w` instead, kept in `[keys]` beside the terminal's; `w` taken from
        // nobody, `q` no longer does anything; back to the default. The seek step from Settings › Playback.
        assert!(
            screen
                .desktop
                .borrow_mut()
                .bind_key(KeyAction::Queue, "w", false)
        );
        assert!(
            !screen.desktop.borrow_mut().bind_key(
                KeyAction::Queue,
                &slint::SharedString::from(slint::platform::Key::Escape),
                false
            ),
            "Esc stays Esc"
        );
        key("q".into());
        assert_eq!(ui.global::<Queue>().get_panel(), Panel::Closed);
        key("w".into());
        assert_eq!(ui.global::<Queue>().get_panel(), Panel::Queue);
        key("w".into());
        let kept = Config::load(&config_path).expect("config").keys;
        assert_eq!(
            kept.get("desktop.queue").map(|k| k.keys()),
            Some(vec!["w".to_string()])
        );
        let keys = ui.global::<Keys>();
        let row = |a: KeyAction| {
            keys.get_rows()
                .iter()
                .find(|r| r.action == a)
                .expect("a row")
        };
        assert!(row(KeyAction::Queue).changed && row(KeyAction::Queue).keys == "w");
        assert_eq!(row(KeyAction::Previous).keys, "Shift ←");
        assert_eq!(row(KeyAction::VolumeUp).keys, "+ / =");
        lib.set_view(View::Settings);
        ui.global::<Settings>().set_group(Group::Keyboard);
        keys.set_listening(KeyAction::Lyrics);
        screen.shoot("settings-keyboard", 1280, 800);
        keys.set_listening(KeyAction::None);
        screen.desktop.borrow_mut().reset_key(KeyAction::Queue);
        assert!(
            !Config::load(&config_path)
                .expect("config")
                .keys
                .contains_key("desktop.queue")
        );
        key("q".into());
        assert_eq!(ui.global::<Queue>().get_panel(), Panel::Queue);
        key("q".into());
        screen.desktop.borrow_mut().set_seek_step(3);
        assert_eq!(
            Config::load(&config_path)
                .expect("config")
                .playback
                .seek_step,
            30
        );
        assert_eq!(
            (
                ui.global::<Player>().get_seek_step(),
                ui.global::<Settings>().get_seek_step()
            ),
            (30, 3)
        );
        screen.desktop.borrow_mut().set_seek_step(1);
    });
}

/// Settings › Playback: the gains step by half a dB, a long track's minutes and a device are kept; the menus show
/// what was chosen in them.
#[test]
fn playback_settings() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            config_path,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        lib.set_view(View::Settings);
        let settings = ui.global::<Settings>();
        settings.set_group(Group::Playback);
        screen
            .desktop
            .borrow_mut()
            .handle(desktop::Msg::Devices(vec![
                "Built-in Audio Analog Stereo".into(),
                "USB Audio".into(),
            ]));
        assert_eq!(settings.get_devices().row_count(), 3);
        // The menus show what was chosen in them.
        let (gain_before, fade_before) = (settings.get_replay_gain(), settings.get_crossfade());
        settings.invoke_set_replay_gain(2);
        settings.invoke_set_crossfade(1);
        assert_eq!(
            (settings.get_replay_gain(), settings.get_crossfade()),
            (2, 1)
        );
        settings.invoke_set_replay_gain(gain_before);
        settings.invoke_set_crossfade(fade_before);
        assert_eq!(
            (settings.get_replay_gain(), settings.get_crossfade()),
            (gain_before, fade_before)
        );
        {
            let mut d = screen.desktop.borrow_mut();
            for _ in 0..3 {
                d.step_preamp(1);
            }
            d.step_fallback(-1);
            d.set_resume(2);
            d.set_device(2);
        }
        assert_eq!(settings.get_preamp(), "+1.5 dB");
        assert_eq!(settings.get_fallback(), "-0.5 dB");
        assert_eq!(settings.get_device(), 2);
        assert_eq!(settings.get_resume(), 2);
        let kept = Config::load(&config_path).expect("config");
        assert_eq!(kept.playback.replay_gain_preamp, 1.5);
        assert_eq!(kept.playback.resume_after_minutes, 10);
        assert_eq!(kept.playback.device.as_deref(), Some("USB Audio"));
        screen.shoot("settings-playback", 1280, 800);
        screen.desktop.borrow_mut().set_device(0);
        assert_eq!(
            Config::load(&config_path).expect("config").playback.device,
            None
        );
    });
}

/// Troubleshooting: the log, newest first, and the error report with it, also anonymized. About: a build of
/// desktop-latest that found a newer one.
#[test]
fn troubleshooting_and_about() {
    with_test_music(|fx| {
        fx.waves(true);
        let Fixture {
            screen,
            ui,
            config_path,
            ..
        } = fx;
        let lib = ui.global::<Library>();
        lib.set_view(View::Settings);

        // Troubleshooting: the log, newest first, and the error report with it.
        let journal = Arc::clone(&screen.desktop.borrow().journal);
        let line = |level, message: &str| {
            journal.push(diagnostics::Line::now(
                level,
                "infrasonic_core::http",
                message,
            ));
        };
        line(tracing::Level::INFO, "streaming Sine Studies");
        line(tracing::Level::WARN, "cannot stream: timed out");
        let settings = ui.global::<Settings>();
        settings.set_group(Group::Troubleshooting);
        screen.shoot("settings-troubleshooting", 1280, 800);
        let log = settings.get_log();
        assert_eq!(log.row_data(0).map(|l| l.level), Some(2));
        screen.desktop.borrow_mut().save_report();
        let report = settings.get_report().to_string();
        let text = std::fs::read_to_string(&report).unwrap();
        assert!(text.contains("(desktop player)") && text.contains("cannot stream: timed out"));
        screen.shoot("settings-troubleshooting-saved", 1280, 800);
        // Anonymized, the report names no file; the log keeps the paths.
        line(
            tracing::Level::WARN,
            "cannot read /Users/somebody/Music/a.mp3: bad",
        );
        settings.set_anonymize(true);
        settings.invoke_set_anonymize(true);
        screen.desktop.borrow().show_log();
        screen.desktop.borrow_mut().save_report();
        let text = std::fs::read_to_string(settings.get_report()).unwrap();
        assert!(text.contains("File names: anonymized") && !text.contains("somebody"));
        assert!(journal.text().contains("somebody"));
        assert!(
            Config::load(&config_path)
                .expect("config")
                .troubleshooting
                .anonymize_file_names
        );
        screen.shoot("settings-troubleshooting-anonymized", 1280, 800);

        // About: a build of desktop-latest that found a newer one (this build is none, so it says so itself).
        settings.set_group(Group::About);
        settings.set_updates(true);
        settings.set_update(Update::Newer);
        settings.set_update_build("1234".into());
        screen.shoot("settings-about", 1280, 800);
        settings.set_updates(false);
    });
}

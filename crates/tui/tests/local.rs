// SPDX-License-Identifier: GPL-3.0-only
//! The terminal player without a server: the local music of `testdata/local`, the player's
//! views and the settings. Runs everywhere, unlike `headless.rs`.

mod common;

use common::{Harness, local_folders};
use crossterm::event::KeyCode;
use infrasonic_core::config::Playback;
use infrasonic_core::diagnostics::Line;
use infrasonic_core::settings::Section;
use infrasonic_core::{Config, Profile, Session};
use infrasonic_tui::app::View;
use infrasonic_tui::pages::setting::Key;
use infrasonic_tui::pages::settings::Item;

#[tokio::test(flavor = "multi_thread")]
async fn local_music_without_a_server() {
    let playback = Playback {
        sync_queue: false,
        scrobble: false,
        ..Playback::default()
    };
    let profile = Profile {
        url: "http://127.0.0.1:9".into(),
        username: "nobody".into(),
        password: Some("x".into()),
        ..Profile::default()
    };
    let session = Session::offline(
        "none",
        &profile,
        playback.clone(),
        infrasonic_e2e::null_output(1.0),
    )
    .expect("session");
    let config = Config {
        playback,
        local: local_folders(),
        ..Config::default()
    };
    let mut h = Harness::new("local", session, config);

    // Without a server only Local is there, as section 1; it lists the albums of the folders.
    assert_eq!(h.app.sections(), vec![Section::Local]);
    assert_eq!(h.app.view, View::Section(Section::Local));
    let s = h.wait_for("Waves").await;
    assert!(s.contains("1 Local") && s.contains("Ada Sine"), "{s}");
    assert!(s.contains("/ search") && s.contains("F9 settings"), "{s}");

    // The album page, then play from its first song.
    h.app
        .browser(Section::Local)
        .items
        .select_where(|e| e.name() == "Waves");
    h.key(KeyCode::Enter);
    let s = h.wait_for("First Wave").await;
    assert!(
        s.contains("Second Wave") && s.contains("Waves  Ada Sine · 2021"),
        "{s}"
    );
    h.key(KeyCode::Enter);
    h.wait_for("▶ First Wave · Ada Sine").await;

    // A favourite of the local library is kept on this computer.
    h.key(KeyCode::Char('y'));
    h.settle().await;
    assert!(
        h.app.browser(Section::Local).stack[0].list.items()[0].starred(),
        "favourite"
    );
    // Ratings and playlists are the server's.
    h.key(KeyCode::Char('*'));
    h.wait_for("Only for songs from the server").await;
    assert!(h.app.overlay.is_none());

    // The other lists of the section: artists, folders.
    h.key(KeyCode::Esc);
    h.key(KeyCode::Char(']'));
    h.wait_for("Unknown artist").await;
    h.key(KeyCode::Char(']'));
    // The library folder, opened on the right whatever the length of its path.
    let s = h.wait_for("Collection/").await;
    assert!(
        s.contains("Folders  ‹ [ ] ›  1") && s.contains("Loose/"),
        "{s}"
    );

    // The queue and the lyrics are views of the player; the same key goes back.
    h.key(KeyCode::Char('w'));
    assert_eq!(h.app.view, View::Queue);
    h.wait_for("Queue · 3 songs").await;
    h.key(KeyCode::Char('w'));
    assert_eq!(h.app.view, View::Section(Section::Local));
    h.key(KeyCode::Char('L'));
    assert_eq!(h.app.view, View::Lyrics);
    h.key(KeyCode::Esc);
    assert_eq!(h.app.view, View::Section(Section::Local));

    // The equalizer: a preset, then the second band one dB down; saved and switched on.
    h.key(KeyCode::Char('E'));
    h.wait_for("○ Off").await;
    h.key(KeyCode::Char(']'));
    h.wait_for("Bass boost").await;
    h.key(KeyCode::Char('j'));
    h.key(KeyCode::Char('j'));
    h.key(KeyCode::Char('h'));
    h.wait_for("Custom").await;
    let saved = Config::load(&h.dir.path().join("config.toml")).expect("saved");
    assert!(saved.equalizer.on);
    assert_eq!(saved.equalizer.gains_db[..3], [6.0, 4.0, 4.0]);
    h.key(KeyCode::Esc);
    assert!(h.app.overlay.is_none());

    // Settings: the groups of SET-order the terminal player has.
    h.key(KeyCode::F(9));
    let s = h.wait_for("Playback").await;
    for g in [
        "Appearance",
        "Offline and storage",
        "Local music",
        "Servers",
        "Troubleshooting",
        "About infrasonic",
    ] {
        assert!(s.contains(g), "{g}:\n{s}");
    }
    // Playback: Enter and J step a value on, K back; each change is saved and played.
    h.key(KeyCode::Enter);
    h.wait_for("Original file").await;
    h.key(KeyCode::Enter);
    h.wait_for("320 kbit/s").await;
    let crossfade = h
        .app
        .settings
        .items
        .items()
        .iter()
        .position(|i| matches!(i, Item::Setting(Key::Crossfade, _)))
        .expect("Crossfade");
    h.app.settings.items.set_cursor(crossfade);
    h.key(KeyCode::Char('J'));
    h.key(KeyCode::Char('J'));
    h.key(KeyCode::Char('K'));
    h.wait_for("Crossfade                 2 s").await;
    let saved = Config::load(&h.dir.path().join("config.toml")).expect("saved");
    assert_eq!(saved.playback.max_bit_rate, 320);
    assert_eq!(saved.playback.crossfade_secs, 2.0);
    // Offline and storage, two groups down.
    h.key(KeyCode::Esc);
    h.key(KeyCode::Char('j'));
    h.key(KeyCode::Char('j'));
    h.wait_for("Download favorites").await;
    // The song cache stops at its largest size, and asks before it goes off.
    h.key(KeyCode::Enter);
    let cache = h
        .app
        .settings
        .items
        .items()
        .iter()
        .position(|i| matches!(i, Item::Setting(Key::SongCache, _)))
        .expect("Song cache");
    h.app.settings.items.set_cursor(cache);
    for _ in 0..5 {
        h.key(KeyCode::Char('J'));
    }
    h.wait_for("16 GB").await;
    for _ in 0..6 {
        h.key(KeyCode::Char('K'));
    }
    h.wait_for("Turn the song cache off?").await;
    // The keys that step the row on leave the question: only y turns it off.
    h.key(KeyCode::Char('J'));
    h.key(KeyCode::Char('K'));
    h.wait_for("Turn the song cache off?").await;
    h.key(KeyCode::Enter);
    assert!(h.app.overlay.is_none());
    let saved = Config::load(&h.dir.path().join("config.toml")).expect("saved");
    assert_eq!(saved.offline.cache_mb, 512);
    h.key(KeyCode::Char('K'));
    h.wait_for("Turn the song cache off?").await;
    h.key(KeyCode::Char('y'));
    h.settle().await;
    let saved = Config::load(&h.dir.path().join("config.toml")).expect("saved");
    assert_eq!(saved.offline.cache_mb, 0);
    h.key(KeyCode::Esc);
    h.key(KeyCode::Char('k'));

    // Hide Offline in Appearance and move Local to the top; both are saved.
    h.key(KeyCode::Enter);
    h.wait_for("● Albums").await;
    let offline = h
        .app
        .settings
        .items
        .items()
        .iter()
        .position(|i| *i == Item::Section(Section::Offline, true))
        .expect("Offline");
    h.app.settings.items.set_cursor(offline);
    h.key(KeyCode::Enter);
    h.wait_for("○ Offline").await;
    h.app.settings.items.set_cursor(7);
    for _ in 0..6 {
        h.key(KeyCode::Char('K'));
    }
    let saved = Config::load(&h.dir.path().join("config.toml")).expect("saved");
    let nav = &saved.appearance.navigation;
    assert_eq!(nav.sections[0].id, Section::Local, "{nav:?}");
    assert!(
        !nav.sections
            .iter()
            .any(|s| s.id == Section::Offline && s.shown)
    );

    // Local music: the folder and its songs; Troubleshooting: the log and the error report.
    h.key(KeyCode::Esc);
    h.key(KeyCode::Char('j'));
    h.key(KeyCode::Char('j'));
    let folder = local_folders().folders[0].display().to_string();
    h.wait_for(&folder).await;
    h.settle().await;
    let all = h.app.local.as_ref().expect("local").len();
    h.wait_for(&format!("{all} songs")).await;
    // The file whose tags could not be read, below the folders.
    h.wait_for("Unreadable files").await;
    let unreadable: Vec<_> = h
        .app
        .settings
        .items
        .items()
        .iter()
        .filter_map(|i| match i {
            Item::Unreadable(location, _) => Some(location.clone()),
            _ => None,
        })
        .collect();
    assert!(
        unreadable.len() == 1 && unreadable[0].ends_with("not audio.mp3"),
        "{unreadable:?}"
    );
    // Leave the loose files out.
    let loose = local_folders().folders[0].join("Loose");
    h.key(KeyCode::Enter);
    h.key(KeyCode::Char('x'));
    h.wait_for("Leave out a folder").await;
    h.chars(&loose.to_string_lossy());
    h.key(KeyCode::Enter);
    h.wait_for("Left out").await;
    h.settle().await;
    let fewer = h.app.local.as_ref().expect("local").len();
    assert_eq!(fewer, all - 3, "{all} songs before");
    let saved = Config::load(&h.dir.path().join("config.toml")).expect("saved");
    assert_eq!(saved.local.excluded, vec![loose]);
    h.key(KeyCode::Esc);
    h.key(KeyCode::Char('j'));
    h.key(KeyCode::Char('j'));
    h.wait_for("e saves an error report").await;
    h.key(KeyCode::Char('e'));
    h.wait_for("Error report saved to").await;
    // With the file names anonymized, the report shows no paths; the log keeps them.
    h.app.log.buffer.push(Line::now(
        tracing::Level::WARN,
        "test",
        format!("cannot read the tags of {folder}/Loose/x.mp3: bad"),
    ));
    h.key(KeyCode::Char('n'));
    h.wait_for("n file names in it: anonymized").await;
    let saved = Config::load(&h.dir.path().join("config.toml")).expect("saved");
    assert!(saved.troubleshooting.anonymize_file_names);
    h.key(KeyCode::Char('e'));
    h.wait_for("Error report saved to").await;
    // The newer report, or the one it replaced within the same second.
    let report = std::fs::read_dir(h.dir.path())
        .expect("dir")
        .flatten()
        .filter(|f| {
            f.file_name()
                .to_string_lossy()
                .starts_with("infrasonic-report")
        })
        .map(|f| std::fs::read_to_string(f.path()).expect("report"))
        .find(|r| r.contains("File names: anonymized"))
        .expect("an anonymous report");
    assert!(report.contains("<path "), "{report}");
    assert!(!report.contains(&folder), "{report}");
    assert!(h.app.log.buffer.text().contains(&folder));
    h.key(KeyCode::F(9));
    assert_eq!(h.app.view, View::Section(Section::Local));

    h.key(KeyCode::Char('q'));
    assert!(h.app.quit);
    h.app.session.finish().await.expect("finish");
}
